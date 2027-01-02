# canvat

> **Alpha**：公开 API 尚不稳定，可能随时发生破坏性变更，不保留历史兼容层。详见仓库根目录 [`AGENTS.md`](AGENTS.md)。 English: [`README.en.md`](README.en.md).

`canvat` 是一个**以字符网格为唯一坐标系**的轻量 GUI 框架，设计上受 TUI 启发：所有位置和尺寸都是字符格（cell），没有像素坐标，也没有复杂的控件树。核心库零第三方依赖；原生窗口后端使用 Direct2D + DirectWrite。

框架目标是用少量原语组合出高密度终端风格界面（例如金融终端）：字符区域、背景、文字、中英混排、边界网格线、真正的矢量图和图片都落在同一张 `W × H` 字符网格上。

## 特性概览

- **字符网格与区域**：`Buffer` 是整屏字符网格，`View` 是带裁剪的绘制区域；`View::region(rect)` 可继续划分子区域，坐标自动相对且不会越界绘制。
- **文字与中英混排**：`print` / `print_spans` / `print_clipped` / `print_aligned`，支持 CJK 宽字符（占两格）、宽字符覆盖清理和按显示宽度计算（`char_width` / `text_width`）；`■`（U+25A0）与 `◼`（U+25FC）在普通文本中仍按 1 格普通字形处理（仅 resize grip 专用 helper 把 `◼` 以 2 格方块绘制）。
- **自动换行与文本测量**：`print_wrapped` / `print_wrapped_spans` 支持中文按字换行、英文按词换行、CJK 禁则标点、`TextSpan` 多样式片段、最大行数与省略号截断（可指定样式）、空白策略（保留/折叠/忽略）、可配置制表位、零宽组合字符与 ZWJ 序列保持成簇；提供 `wrap_text` / `wrap_text_with` / `wrap_line_count` / `wrap_spans_line_count` 等测量函数。
- **轻量状态原语与输入**：`ScrollState` / `ListState` 提供滚动偏移、选择移动（支持环绕）、可见窗口、鼠标命中、滚动条绘制，`ScrollAreaState` 提供横向/纵向二维滚动（`Shift+滚轮`、双轴滚动条绘制与拖拽、`ensure_visible`）；内置滚动条通过 `ScrollbarStyle` + `View::vector` 绘制传统矩形滚动条（轨道填满车道并按主题页面背景 `ThemePalette::background` 清除车道格，滑块为等宽长方形且使用旧轨道色 `muted`/`dim` 的 40% 不透明度（`Fill::new(p.scrollbar_thumb).alpha(0.40)`，叠在页面背景上比旧 0.65 轨道更淡、更轻），外层车道可选 1px 主题 `border` 描边；滑块长度严格按视口/列表总长比例；原生窗口 Direct2D 像素渲染），主题提供 `Theme::scrollbar_style()` / `ThemePalette::scrollbar_style()`，同时保留 `*_chars` 字符滚动条辅助；`SplitState` 提供可拖拽分栏/分隔条（双击重置、键盘调整、折叠/展开、尺寸持久化；`.overlay_divider(true)` 零厚度覆盖分隔条，让面板无缝铺满并用细矢量线沿边界绘制，`.resize_grip(true)` 在固定右上角提供 2×1 格 `◼` 把手（U+25FC，由 `render_resize_grip` 按 2 格方块绘制，透明底色保留页眉背景，仅改前景色/加粗，固定高对比前景），并公开 `render_resize_grip` / `ResizeGripState` / `RESIZE_GRIP_GLYPH` / `RESIZE_GRIP_WIDTH` 供宿主自管 grip 复用；可配 `.grip_menu(...)` 右键菜单与 `grip_pointer_shape` 光标 helper）；`TextFieldState` / `NumericFieldState` 在 `TextInputState` 上封装标签、placeholder、help/error 行、禁用/焦点样式、数值过滤/范围/步长/实时校验；`TextInputState` 提供单行/多行编辑、Unicode 簇光标移动、选区、复制/剪切/粘贴、IME 组合文本（preedit）、软换行、视口滚动、焦点状态（`set_focused(bool)` / `is_focused()` / `.focused(bool)`：聚焦时配置的闪烁光标，失焦时自动灰色静态光标）、光标闪烁与鼠标选择交互（`handle_mouse` / `handle_mouse_rendered` 单击定位、拖动选区、双击选词、三击全选，`last_rect` 记录最近渲染矩形，`index_at_point` / `index_at` / `index_at_mouse` 将坐标映射到簇边界，`is_mouse_dragging` 查询拖选状态）；`TextInputState::render` + `TextInputOptions` 提供开箱即用的输入框绘制（选区、placeholder、密码掩码、光标形状、背景清除、可选隐藏光标，以及与应用相同字体绘制的内联 IME 组合文本）。
- **代码编辑器**：`CodeEditorState` 提供字符网格优先的多行代码编辑：行号/断点/折叠 gutter、当前行、调试行/诊断行、语法高亮 span、多光标（`Alt+Click` 切换光标、`Ctrl+D` 选下一个相同词、`Ctrl+Alt+↑/↓` 上/下加行同列光标、所有光标同步插入/删除/替换选区且单次编辑为一个 undo 组；`EditorCursor` / `cursors()` / `extra_cursors()` / `set_cursors()` / `add_cursor(_selection)` / `toggle_cursor`）、可选软换行（`CodeEditorOptions::soft_wrap`，默认关闭；按可用列宽折成视觉行并映射垂直移动/鼠标/拖选/滚动/reveal/gutter/高亮）、字面量或内置零依赖正则搜索替换（`SearchOptions::regex`，支持 `. * + ? [] () | ^ $`、捕获组 `$1`/`${1}`/`$0`/`$&`/`$$`，非法正则保留旧匹配并在搜索栏显示错误）、补全弹窗、函数签名提示、撤销/重做、自动缩进/括号配对、`Ctrl+/` 注释、移动/复制行、鼠标点击/拖拽/双击选词、滚轮滚动与 `reveal(line, col)`；语言能力通过 `CodeLanguage` trait 注入（`SimpleLanguage` 内置 C 类词法高亮与花括号折叠；可选 `CodeLanguage::newline_edit` 返回 `NewlineEdit` 替换范围/插入文本/相对光标位置，用于语言自定义 Enter 换行规则，未实现时使用通用自动缩进行为且 canvat 不内置任何花括号专属 Enter 规则），`CodeEditorStyle::{from_theme, from_palette}`（及 `SyntaxStyles` 同名方法）从当前 `ThemePalette` 派生全部编辑器颜色，`dark` / `orange` / `roxy` 便捷方法等价于对应 `Theme::dark()` / `Theme::orange()` / `Theme::roxy()`，示例见 `examples/editor.rs`。
- **可复用补全弹层**：`CompletionPopupState` / `CompletionPopupLayout` / `CompletionPopupStyle` / `CompletionOutcome` 提供独立于 `CodeEditorState` 的单行 IDE 风格候选弹层：调用方控制过滤/候选/开关，状态管理选中项、滚动窗口、自适应宽度与锚定/边界夹取布局、背景/选中行/detail/边界线绘制、`Up/Down/PageUp/PageDown/Enter/Tab/Esc` 与鼠标 hover/click/滚轮（滚轮滚动候选窗口并保持选中项不变）；`CompletionPopupStyle` 含独立的 `selected_detail` 样式确保选中行 detail 在深色背景上仍可读且与 label 有层次差异；`CodeEditorState` 内部补全弹层已复用它（现有编辑器 API/样式/快捷键/测试保持兼容）。
- **内置图形控件**：`ButtonState`、`CheckboxState`、`SwitchState`、`RadioGroupState`、`SliderState`、`ProgressState`（配合 `ProgressOptions`）与 `TabsState`，统一由 `ControlStyle` 定义 normal / hover / active / focused / disabled 样式；每个控件提供状态变更、鼠标悬停/点击/拖拽、键盘处理、命中测试与 `View` 渲染辅助。
- **浮层、菜单与选择控件**：`LayerStack` / `OverlaySpec` / `OverlayPolicy` 管理 modal / popup / tooltip 层栈、最上层事件路由、点击外部与 `Esc` 关闭、锚点自动翻转并夹取到窗口、每层可配置背景遮罩 `Backdrop::{None, Dim(f32), Opaque(Style), OpaqueLocal(Style)}`（`Opaque` 覆盖整个 bounds，`OpaqueLocal` / `.local()` 只覆盖图层自身 `layer.rect`，通过 `View::cover` 完全清除底层单元格/规则线/矢量片段；modal 默认全屏不透明，模态自身内容保持正常亮度）和关闭后焦点恢复；`OverlayPolicy::pass_through` + `OverlayRoute::ClosedPassThrough` 让 tooltip 外部点击/滚轮/拖拽先关闭 tooltip 再透传同一事件，首次点击不会丢失；`TooltipState` 提供悬停延迟、多行自动换行、正常字重文本、外框、锚点更新、点击/移动/失焦消失并接入 overlay 层；`ConfirmDialog` 提供轻量确认框（标题、换行正文、任意按钮、danger 样式、焦点循环、`Enter`/`Space`/`Esc`/外部点击、尺寸/布局/渲染辅助）；`SelectState`（可搜索单选下拉）、`MultiSelectState`（可搜索多选清单）、`MenuState` / `MenuItem`（下拉与右键菜单，支持快捷键提示、分组标题 `MenuItem::section`/`heading`、分隔线、禁用和 danger 项、递归级联子菜单（`MenuItem::submenu(label, items)`，任意层级，右侧 `▸` 展开箭头，右侧不足自动翻左并夹取在 bounds 内，每层独立 `ScrollState`，禁用子菜单不可展开）；原生风格按下-拖动-释放选择（`MenuState::handle_mouse` 命中覆盖所有已展开层级，悬停/按下/拖动子菜单项展开且不激活父项，移入子菜单不误关，移到兄弟项切换/关闭旧子树，仅叶子 action 激活关闭整棵链并返回完整 `MenuOutcome::Activate(MenuPath)`，菜单链外释放关闭，滚轮滚动当前悬停层级）：`handle_mouse` 的 `Down(Left)` 只进入按下态并高亮不激活（子菜单项同时展开子菜单），`Move`/`Drag(Left)` 高亮/展开当前层级并在移出全部已展开层级时清除/收起，`Up(Left)` 在启用叶子 action 激活一次并关闭整条链（返回 `MenuOutcome::Activate(MenuPath)`）、在启用子菜单展开并保持打开、在菜单链外释放返回 `MenuOutcome::Close` 取消关闭，由外部触发按钮按下后打开菜单、未向菜单投递 `Down` 时转发 `Drag`/`Up` 同样可用，`is_pressed()` 查询按下态；选中/高亮行绘制连续整行背景，分组标题和分隔线不可选且跳过键盘/typeahead/鼠标激活）与 **`DropdownButton` / `DropdownOutcome`**（完整封装触发区 + 弹窗交互的可复用下拉菜单按钮：宿主只需提供完整触发命中矩形与布局 bounds，canvat 通过 `layout(trigger, bounds, max_width, max_rows, placement, gap)` / `layout_with_anchor` 保存并计算弹窗几何；`Down(Left)` 在触发区打开，`Up(Left)` 仍在完整触发矩形内或落在与触发区重叠的弹窗上则保持打开且不激活光标下菜单项（长菜单贴边夹取回归测试；仅显式 `Drag(Left)` 在离开触发区进入弹窗后驱动高亮/选择，`Move` 不会因弹窗在指针下展开而高亮/激活），支持从触发区按下后拖离触发区再拖到任意可见弹窗项（含先拖走再拖回与触发区重叠处）释放选择、拖离后不在弹窗内释放（含触发区未被弹窗覆盖处）取消、仅在触发区内抖动不触发选择、外部点击/再次点击触发区切换关闭、右键忽略、键盘 `Down/Enter/Space` 打开与 `Up/Down/Home/End/PgUp/PgDn/Enter/Esc` 导航、滚轮滚动，触发按钮可由宿主自定义绘制并用 `is_open()` / `is_trigger_pressed()` / `menu()` / `render()` 获取状态，返回 `DropdownOutcome::{Ignored, Open, Changed, Activate(MenuPath), Close}`）、`MenuBarState`（顶部菜单栏）与 `CommandPaletteState`（命令面板）。
- **通用树形原语**：`TreeState` / `TreeNode` / `TreeRow` / `TreeStyle` / `TreeLayout` / `TreeRowLayout` / `TreeHit` / `TreeEvent` / `TreeDrag` / `TreeDrop` 提供领域无关的树形控件状态：稳定 `TreeKey`（`u64`）与 `parent` 链接支持任意深度森林/根行、`has_children` 支持懒加载子节点；展开/折叠并扁平化可见行（含深度、兄弟末位、`├─ ` / `└─ ` / `│  ` 盒线前缀与 `▾`/`▸` 展开标记）、按 key 选择、滚轮每格 3 行滚动、`Up/Down/PgUp/PgDn/Home/End` 与 `Left/Right`（折叠/展开或父/首子导航）、选中可见化、整行跨窗格宽度命中（窗格内垂直空白按最近可见行处理）、矢量滚动条与 `render_scrollbar_chars` 字符回退；拖放悬停为一等状态（`begin_drag` / `update_drag` / `end_drag` / `cancel_drag`、靠近上下边缘自动滚动、`set_drag_valid`、有效/无效悬停底色与下划线样式 + `View::outline` 粗线强调）；`render_rows` / `render_prefixes` / `render_drop_outline` / `render_scrollbar` 负责背景、前缀与拖放描边，应用通过 `TreeRowLayout::{content_rect, prefix_rect, marker_rect, hit_rect}` 在之上自绘标签、徽标、复选框和任意装饰；`Theme` 新增 `tree: TreeStyle`。
- **数据表格原语**：`TableState` / `TableColumn` / `TableStyle` / `TableLayout` / `TableHit` / `TableEvent` 提供列定义（宽度、对齐、最小/最大宽度、可排序/可调宽）、虚拟化可见行/列、固定表头与固定首列、按字符格连续横向滚动与纵向滚动、内置滚动条、行/单元格选择、三态排序（不排序 → 升序 → 降序 → 不排序，`clear_sort_on_third_click` 可禁用第三次取消）、表头 `↑` / `↓` 排序指示符、单击/双击/右键、滚轮（统一每格 3 行，`Shift+滚轮` / 横向滚轮每格 3 列）、列宽拖拽、表头分隔线双击自动适配左侧列宽、宿主内容宽度自动适配（`set_column_content_width` / `set_column_content_widths` / `clear_column_content_width` / `clear_column_content_widths` / `column_content_width`、`auto_fit_column_width` / `auto_fit_column` / `auto_fit_columns`，按最大内容宽度与表头标题（含 ` ↑`/` ↓` 排序指示符）宽度并夹取 `min_width`/`max_width`）和键盘导航；`TableStyle::row_style` / `row_alt_style` 定义整行交替底色，`TableState::render_rows` 按可见行绘制覆盖整个表格宽度（含滚动条轨道外侧）的底色并先清除可见 body/hbar 区域字符（保留原样式、避免横向滚动残留旧列），选中行（`selected_row_style`）优先级高于条纹，`cell_style` 同步应用同一底色；单元格内容由应用自绘：`cell_span` / `column_span` / `header_cell_span` 返回 `TableColumnSpan { visible, full_x, full_width, clip_left, clip_right }`，`render_cell_text` / `render_cell_text_ellipsis`（或 `TableColumnSpan::render_text` / `render_text_ellipsis`）按完整列宽对齐、左右裁剪（含固定列边界）、可选省略号并默认清空当前可见单元格字符，无需复制内部 `column_span` 计算。
- **原生文件对话框、拖放、窗口生命周期与后台唤醒**：`OpenFileDialog` / `SaveFileDialog` / `SelectFolderDialog` / `FileDialogFilter`（Windows 原生打开/保存/选择文件夹对话框，多选、过滤、默认扩展名、覆盖确认；`SelectFolderDialog` 使用 `IFileOpenDialog` + `FOS_PICKFOLDERS` / `FOS_FORCEFILESYSTEM` / `FOS_PATHMUSTEXIST` 选择真实文件系统文件夹，默认 `must_exist(true)`，取消返回 `Ok(None)`）；`Event::FilesDropped`（`WM_DROPFILES`）；`Context::set_title` 动态标题、`Context::set_background_color(Color)` 运行时设置窗口清屏/留白背景色、`WindowConfig::background(Color)` 初始清屏/留白背景色（默认 `Color::Reset` 即框架默认背景；用于全屏/最大化/非整格客户区网格外余白，改色触发全量重绘）、`Event::CloseRequested` + `Context::cancel_close` 关闭确认、`WindowConfig::borderless(true)` 默认采用**集成无边框模式**（不额外占用行，`Context::titlebar_rows() == 0`，应用网格与行 0 菜单保持不变）：右上角覆盖最小化 / 最大化-还原 / 关闭矢量按钮，按钮正常态保留应用自绘行 0 背景并采样其前景/背景色派生悬停/按下反馈；应用通过 `Context::window_controls_rect()` / `Context::window_controls_width()` 或 `View::window_controls_rect()` 查询预留控制区并布局，空行 0 区域用 `View::add_window_drag_rect()` / `View::set_window_drag_rect()` 注册为可拖动标题栏（保留原生 `WS_OVERLAPPEDWINDOW` 顶层样式与 DWM 非客户区渲染，仅用 `WM_NCCALCSIZE` 隐藏原生标题栏并让客户区覆盖整窗，配合 `DWMWA_NCRENDERING_POLICY`、Win11 `DWMWA_WINDOW_CORNER_PREFERENCE` 圆角偏好与 `DwmExtendFrameIntoClientArea` 保留圆角/细边框/阴影及原生拖动/贴靠/最大化动画），未注册菜单单元格仍正常点击悬停；`WindowConfig::borderless_chrome(BorderlessChrome::{Integrated, Standalone, None})` 可选择集成（默认）、独立 1 行标题栏或关闭框架按钮，全屏时自动隐藏按钮；`Context::titlebar_rows()` 查询保留行数；`WindowConfig::maximized` 初始最大化、`WindowPlacement` + `PersistedState` + `WindowConfig::placement` / `state_path` 同一 `key=value` 状态文件同时持久化窗口位置/整格尺寸/最大化状态与应用自定义键（`PersistedState::load` 可在构造/运行前读取如 `theme`，`Context::state_value` / `Context::set_state_value` 在运行中查询/更新，正常退出时与应用键一起写回并保留未知键；旧版仅几何文件兼容）、`WindowConfig::icon_path` / `icon_resource` 图标；`Context::repaint_handle()` / `RepaintHandle::request_repaint()` 从任意线程唤醒并请求重绘（`Event::Wake`）；`MouseEvent::clicks`（双击）与鼠标捕获；`Event::Blur`。
- **富文本与 Markdown**：`MarkdownDocument::parse` / `MarkdownStyle` / `render_markdown` 支持 1–6 级标题格式、段落自动换行（复用 CJK/Latin 换行规则）、粗体、斜体、行内代码、`[文本](目标)` 超链接（链接样式 + 可点击 `LinkRegion`）、无序/有序列表、引用块、围栏代码块和水平规则线；`MarkdownLayout` 提供总高度与 `link_at(x, y)` 命中目标。
- **主题预设**：`Theme::dark()` / `Theme::orange()` / `Theme::roxy()` 一键提供高对比深色、实际 Claude/Anthropic 暖纸面 Orange 浅色与受 Roxy 启发的低饱和冷蓝 Roxy 浅色组合（Orange：Ivory `#FAF9F5` 页面、White `#FFFFFF` 卡片/输入/弹窗、Cream/Parchment/Oat/Sand 中性面、边框 `#D1CFC5`/`#DEDCD1`、Ink `#141413` 正文与主按钮底色配 Ivory 文字、`#5E5D59` 可读次要文字、`#87867F` 仅装饰、Clay `#D97757` 仅小面积 accent（hover `#C6613F`/focus `#C46849`）、muted Olive `#788C5D` success、Sky `#6A9BCC` info、Error `#BF4D43` 及柔和 pastel；Roxy：受角色蓬松紫蓝发、灰蓝眼、白衬衫、冷色领口与深色缎带启发的低饱和 periwinkle 冷蓝配色——`#F4F6FB` 雾蓝页面、`#FFFFFF` 卡片/输入/弹窗、`#E9EDF6`/`#EDF0F7`/`#DDE3F0` 冷中性面、`#C9D2E5` periwinkle 选区、边框 `#B9C3D6`/`#D8DEEA`、`#1B2233`/`#121826` 墨色正文、深海军蓝 `#1E2840` 主按钮配 `#F4F6FB` 浅字、`#5D6BA8` 柔和 periwinkle accent（hover `#4E5C93`/focus `#56649E`/tint `#DCE2F3`，绝不做大面积亮蓝填充）、`#4E586C` 可读 muted（略深于建议 `#5B657A` 以保证选区上仍 AA）、`#8A93A6` 仅装饰、语义 warning `#9A6A45`/error `#A84E55`/success `#557D6E`/info `#5878A8` 与柔和 tint；两套浅色禁用控件均为浅中性底 + 可读 muted 且不使用压暗修饰）；`CodeEditorStyle::from_theme(&theme)` / `SyntaxStyles::from_theme(&theme)`（以及 `from_palette`、`dark` / `orange` / `roxy` 便捷方法）真正从当前主题调色板派生编辑器背景/文字/选区/光标/弹层/诊断/语法样式，三套预设各自跟随自己的 `ThemePalette`；含 `palette: ThemePalette`（原始调色板 token，含 `primary`/`secondary`/`accent_hover`/`accent_focus`）、`control: ControlStyle`、`table: TableStyle`、`tree: TreeStyle`、`dialog: DialogStyle`、`tooltip: TooltipStyle`、`field: FieldStyle`、`popup: PopupStyle`、`backdrop: Backdrop` 与 `markdown: MarkdownStyle`；所有框架样式均由同一套 `ThemePalette` 构建，应用可直接复用 token 自绘面板/按钮/图表，或覆盖单个字段。
- **样式与背景**：前景色、背景色和 `Bold / Dim / Italic / Underline / Reversed` 修饰符；`fill_bg` / `fill_style` / `fill_char` / `fill_with` 以及水平、垂直背景渐变。
- **边界规则线**：`Line`（颜色 + 1/2/3 px 粗细），通过 `hline` / `vline` / `outline` / `grid` 画在字符格之间，**不占用任何字符格**。
- **真正的矢量区域**：`View::vector(rect)` 创建矢量画布，支持直线、折线、虚线、多边形、矩形、圆角矩形、圆、椭圆及自定义贝塞尔 `Path`，在原生窗口后端以 Direct2D `ID2D1PathGeometry` 抗锯齿渲染。
- **大字图层**：`View::big_text(rect, text, style, &BigTextOptions)` / `View::big_text_scaled(x, y, text, scale, style)` 创建覆盖指定字符格矩形（例如 2×2、3×3 格/字）的独立 `BigTextLayer`；原生窗口后端用 DirectWrite 按像素缩放渲染（`BigTextFit::Fit` 等比适配并支持 `Align` / `VAlign`，`BigTextFit::Stretch` 双轴拉伸，可选背景色，支持粗体/斜体/下划线及 CJK 字符），不修改底层字符格，规则线仍绘制在大字之上；`View::darken` / `View::cover` 会同步压暗或裁剪大字图层。
- **像素定位文字层**：`View::vector_text(x, y, text, style, &TextLayerOptions)` 在浮点字符格坐标处添加 `TextLayer`，支持字号（设备像素，默认 10px）、粗体、`Align` 对齐、前景色与可选底色；由 DirectWrite 直接按像素渲染，不占用或修改字符格，适合密集图表刻度/游标读数。
- **离屏渲染与 PNG 导出**：`render_buffer(&Buffer, &RenderOptions)` 在无窗口情况下复用 Direct2D + DirectWrite 绘制路径，把完整 `Buffer`（字符格、矢量层、BigText、像素文字层、规则线与已写入格子的图片）渲染为 RGBA `Image`；`render_buffer_rgba` 返回原始 RGBA 字节；启用 `image` feature 时 `render_buffer_png` / `save_buffer_png` 以及 `Image::encode_png` / `Image::save_png` 可编码并写出 PNG。
- **图片与盲文点阵**：`Image` 支持半块字符、ASCII、盲文三种字符网格渲染模式；`BrailleCanvas` 提供 2×4 点/格的字符层绘图。
- **布局**：`Rect`、`Align`、`VAlign`、`Constraint`、`layout_h` / `layout_v`。
- **应用模型与原生窗口后端**：`App` / `Context` / `Event`；原生 Win32 窗口后端（Direct2D + DirectWrite，整格吸附、DPI 感知、增量重绘）。
- **统一错误类型**：可失败 API 返回 `canvat::Result<T>` / `canvat::Error`。

## 快速开始

```rust
use canvat::{App, Color, Context, Event, Key, Line, Rect, Style, View, WindowConfig};

struct MyApp;

impl App for MyApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        if let Event::Key(k) = event
            && (k.is_char('q') || matches!(k.key, Key::Esc))
        {
            ctx.quit();
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        let w = view.width();
        let h = view.height();
        view.fill_gradient_v(view.rect(), Color::hex(0x05070B), Color::hex(0x0A111F));
        view.print(2, 1, "HELLO GRID", Style::new().fg(Color::hex(0xFF9F1C)).bold());
        view.print(2, 2, "你好，字符网格！", Style::new().fg(Color::hex(0xD7DEE9)));

        let table = Rect::new(1, 4, w.saturating_sub(2), h.saturating_sub(6));
        view.grid(
            table,
            &[0, (w / 3).max(10), (w * 2 / 3).max(20), table.w],
            &[0, 1, 2, 3],
            Line::thin(Color::hex(0x2A3E5E)),
        );
    }
}

fn main() -> canvat::Result<()> {
    let cfg = WindowConfig::new("My App", 80, 24);
    canvat::run_window_with(MyApp, cfg)
}
```

## 示例程序

仓库提供以下只使用 `canvat` 公开 API 的示例：

### CANVAT PRO — 彭博终端风格（`examples/bloomberg.rs`）

![CANVAT PRO demo](assets/screenshot.png)

包含自选行情表、实时矢量走势图、订单簿、程序生成的热力地球图片、新闻列表、命令栏、功能键栏和状态栏。

```powershell
cargo run --example bloomberg
cargo run --example bloomberg -- --size=100x30
```

控制：`↑`/`↓` 或 `J`/`K` 切换标的，`M`/`Tab` 切换图片模式，`P` 暂停行情模拟，`Q`/`Esc` 退出；鼠标左键点击自选表行可选中标的。默认尺寸 120×36 格，最低建议 100×30 格。

### 中英文混排 — Bilingual Typesetting（`examples/bilingual.rs`）

![Bilingual typesetting demo](assets/bilingual.png)

专注展示 CJK 与 Latin 文本在字符网格上的混排：左/中/右对齐、带边界规则线的中英混排表格、按显示宽度自动换行（中文按字、英文按词）、术语列表与双语说明框、样式样例（常规/加粗/斜体/下划线/反色）、字符宽度对比和刷新进度条。

```powershell
cargo run --example bilingual
cargo run --example bilingual -- --window --size=112x32
```

控制：`↑`/`↓` 或 `J`/`K` 选择术语，鼠标点击列表条目，`P` 暂停/继续刷新，`Q`/`Esc` 退出。默认尺寸 112×32 格，最低 90×26 格。

### 交互式输入 — Interactive Input（`examples/input.rs`）

![Interactive input demo](assets/input.png)

演示 `TextInputState` + `ListState`：

```powershell
cargo run --example input
cargo run --example input -- --window --size=96x22
```

- 可编辑搜索框：支持中文 / English / Emoji、选择与光标闪烁、横向滚动；鼠标点击定位光标、拖动选区、双击选词；
- 根据输入实时过滤右侧中英命令列表（匹配中文、English 或描述）；
- `↑`/`↓`、`PageUp`/`PageDown` 选择结果，`Enter` 执行所选条目；
- `Ctrl+A` 全选、`Ctrl+C` 复制选区（无选区时退出）、`Ctrl+X` 剪切选区、`Ctrl+U` 清空输入；
- `Ctrl+V` 或 `WM_PASTE` 粘贴剪贴板文本，`Esc` 清空输入/为空时退出；鼠标悬停输入框时切换 I-beam 指针，输入框支持点击定位光标、拖动选区与双击选词；
- `F11` 切换无边框全屏；鼠标点击选中结果；结果超出视口时显示并绘制滚动条。

默认尺寸 96×22 格并通过 `WindowConfig::min_size` 限制最小 72×18 格。

### 控件画廊 — Widget Gallery（`examples/widgets.rs`）

![Widget gallery demo](assets/widgets.png)

展示框架内置控件：可点击按钮（含禁用态）、复选框、开关、单选组、滑块、进度条、标签页与文本输入；复选框和单选组统一使用 2×1 格槽位（所有视图/离屏统一绘制矢量直角方框/对勾与圆环/圆点，无字符回退），文本输入支持鼠标点击定位、拖动选区与双击选词，支持鼠标悬停/点击/拖拽、`Tab`/`Shift+Tab` 焦点切换、`Enter`/`Space` 激活、方向键/`Home`/`End`/`PageUp`/`PageDown` 调整以及 I-beam / 手型指针切换。

```powershell
cargo run --example widgets
cargo run --example widgets -- --window --size=100x30
```

默认尺寸 100×30 格，最小 84×26 格。

### 特性展示 — Feature Showcase（`examples/showcase.rs`）

综合展示近期新增原语：零厚度覆盖分隔条与固定右上角 2×1 格 grip 方块（`SplitState::overlay_divider(true).resize_grip(true)`，面板无缝铺满并以 1px 矢量线绘制；仅固定右上角 2×1 格把手响应左键悬停/拖动/双击重置，分隔线不拦截鼠标；把手由 `render_resize_grip` 在 2×1 位置绘制单个 `◼`（U+25FC，lead `'◼'` + 续格 `'\0'` 的强制宽字符对，原生/离屏绘制为跨 2 格方块；普通文本中的 `◼`/`■` 仍为 1 格普通字形），不创建矢量层，透明底色保留底层页眉背景，仅修改前景色（normal `#CBD5E1`、hovered 青色 `#56CCF2`、dragging 琥珀色 `#FFD166`，active 加粗），不依赖 `SplitStyle`；`grip_pointer_shape` 返回横/竖调整光标，并提供四向 `ResizeAll` 与 `ResizeAxes`/`pointer_shape` helper；`grip_menu` 提供可选右键 `MenuState` 菜单）；低优先级路由（`handle_mouse_low_priority` 在把手内或菜单打开时忽略 `content_claimed`，让显式把手与菜单优先；把手外仍先让 Tabs / 重置按钮 / 下拉触发区命中，拖动期间持续捕获至松开）；`DropdownButton` 自定义绘制触发区、长菜单贴边夹取重叠、按下拖动/拖走拖回选择与键盘导航；以及虚拟化 `TableState`（三态排序、字符/矢量滚动条、表头分隔线左右各 0.5 格列宽拖拽与 `pointer_shape_at_mouse` 光标、按行内容宽度自动适配列宽与双击表头分隔线自动适配左侧列）。

```powershell
cargo run --example showcase
cargo run --example showcase -- --window --size=120x34
```

默认尺寸 120×34 格，最小 86×26 格。鼠标拖动分隔条右上角把手或表头分隔线调整大小、双击把手重置、右键把手打开菜单（可配置动作，选中项索引交宿主处理）、点击 Tabs / 按钮 / 下拉菜单；`R` 重置布局，`Esc` 关闭菜单或退出；菜单打开时可用 `Up`/`Down`/`Home`/`End`/`Enter`/`Esc`。

### 代码编辑器 — Code Editor（`examples/editor.rs`）

![Code editor demo](assets/editor.png)

展示 `CodeEditorState` + `CodeLanguage` 的字符网格代码编辑器：行号/断点/折叠 gutter、语法高亮、当前行/诊断行、搜索替换栏、补全弹窗、签名提示、自动缩进/括号配对、行操作、撤销/重做和鼠标选择。

```powershell
cargo run --example editor
cargo run --example editor -- --window --size=110x32
```

默认尺寸 110×32 格。`Ctrl+S` 产生保存事件，`Ctrl+F`/`Ctrl+H` 搜索/替换，`F3`/`Shift+F3` 下一个/上一个匹配，`Ctrl+Z`/`Ctrl+Y` 撤销/重做，`Ctrl+/` 注释，`Alt+↑/↓` 移动行，`Shift+Alt+↓` 复制行，`Alt+/` 补全，`F9` 断点，`Tab`/`Shift+Tab` 缩进，`Esc` 关闭浮层或退出。

### 离屏 PNG 导出 — Off-screen Export（`examples/export_png.rs`）

演示不打开窗口把 `Buffer`（字符格、矢量图表、BigText、像素文字层与规则线）直接渲染并保存为 PNG：

```powershell
cargo run --features image --example export_png -- export.png
```

需要 Windows、`window` 与 `image` feature（默认 feature 不包含 `image`，需加 `--features image`）。

所有示例都支持：

- `--window` / `-w`：原生窗口后端（默认，可用时）；
- `--size=W×H`：指定窗口网格尺寸；
- `--help` / `-h`：帮助。

启用 `window` feature 时，示例在 Windows 上链接为 GUI 子系统程序：双击或从资源管理器启动原生窗口不会弹出控制台窗口；从命令行运行 `--help` 时，`canvat::attach_parent_console()` 会附着到父控制台并保留原有输出重定向。自定义控制台子系统程序调用 `run_window` 时，后端也会在控制台窗口仅属于本进程时自动分离并关闭它。

## 核心概念

### 网格、区域与裁剪

`Rect::new(x, y, w, h)` 的四项单位都是字符格。`Buffer::view()` 获取整屏视图，`View::region(rect)` 获取子视图：

```rust
let mut buf = Buffer::new(120, 36);
let mut root = buf.view();
let mut left = root.region(Rect::new(0, 1, 45, 32));
let mut right = root.region(Rect::new(45, 1, 75, 32));
```

子区域使用自己的局部坐标（左上角为 `(0, 0)`），所有绘制自动裁剪到区域边界内。

### 单元格、样式与背景

```rust
let accent = Style::new().fg(Color::hex(0xFF9F1C)).bg(Color::hex(0x0B1220)).bold();
view.fill_bg(Rect::new(0, 0, 20, 1), Color::hex(0x14213A)); // 仅改背景
view.fill_style(Rect::new(0, 0, 20, 1), Style::new().bg(Color::hex(0x14213A))); // 整格样式
view.fill_char(Rect::new(0, 2, 20, 1), ' ', Style::new().bg(Color::hex(0x0E1729)));
view.print(1, 0, "标题 Title", accent);
```

叠加绘制（`print` 等）使用覆盖样式语义：`Color::Reset` 的含义是继承目标单元格已有颜色，因此先 `fill_bg` 再 `print` 不会破坏背景。

### 字符格边界规则线

规则线位于字符网格自身的边界上，坐标范围是：

- 垂直边界 `x ∈ 0..=width`：`x` 分隔第 `x-1` 列与第 `x` 列；
- 水平边界 `y ∈ 0..=height`：`y` 分隔第 `y-1` 行与第 `y` 行。

```rust
let table = Rect::new(1, 4, 40, 10);
view.outline(table, Line::thin(Color::hex(0x2A3E5E)));                 // 矩形外框
view.hline(1, 5, 40, Line::thin(Color::hex(0x17243A)));                // 水平分隔线
view.vline(12, 4, 10, Line::medium(Color::hex(0x364863)));             // 垂直分隔线
view.grid(
    table,
    &[0, 10, 24, 40],              // 相对 table.x 的垂直边界偏移
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], // 相对 table.y 的水平边界偏移
    Line::thin(Color::hex(0x2A3E5E)),
);
```

规则层与字符层分离，绘制在字符格之间，因此不会覆盖或占用任何字符；同一段边界后画的规则覆盖先画的规则。

### 真正的矢量区域

`View::vector(rect)` 创建一个覆盖 `rect` 个字符格的矢量图层，默认逻辑坐标（viewbox）与字符格一一对应；也可以使用 `View::vector_with_viewbox(rect, vw, vh)` 指定任意逻辑坐标系。

```rust
let plot = Rect::new(46, 2, 64, 15);
let mut chart = view.vector(plot); // 逻辑坐标：x ∈ 0..64, y ∈ 0..15
chart.fill_rect(0.0, 0.0, 64.0, 15.0, Fill::new(Color::hex(0x0B0F17)));
chart.polygon(&area_points, Fill::new(Color::hex(0xFF9F1C)).alpha(0.10));
chart.polyline(&price_points, Stroke::new(Color::hex(0xFF9F1C), 1.6));
chart.dashed_line(0.0, 5.0, 64.0, 5.0, 1.0, 0.8, Stroke::new(Color::hex(0x5A6B84), 1.0));
chart.fill_circle(last_x, last_y, 0.35, Fill::new(Color::hex(0x3DD68C)));
```

- 图元：`line`、`polyline`、`dashed_line`、`polygon` / `stroke_polygon`、`fill_rect` / `stroke_rect`、`fill_rounded_rect` / `stroke_rounded_rect`、`fill_circle` / `stroke_circle`、`fill_ellipse` / `stroke_ellipse`；
- 通用路径：`Path::new().move_to(..).line_to(..).quad_to(..).cubic_to(..).close()`，配合 `fill_path` / `stroke_path`；
- 画刷：`Fill::new(color).alpha(..)`、`Stroke::new(color, width_px).alpha(..)`；
- `Stroke::width` 以设备像素为单位（支持小数），不随 viewbox 缩放；
- 绘制顺序：单元格背景 → 矢量图层 → 字符字形（含盲文/半块字符）→ 边界规则线。因此可以在矢量图上直接 `print` 文字标签。

在原生窗口后端，每个矢量图元会转换为 Direct2D `ID2D1PathGeometry`（保留二次/三次贝塞尔），使用 `FillGeometry` / `DrawGeometry` 抗锯齿渲染。

### 大字图层

`View::big_text(rect, text, style, &BigTextOptions)` 在指定字符格矩形内绘制按像素缩放的大字，不占用或修改普通字符格：

```rust
let opts = BigTextOptions::new()
    .align(Align::Center)
    .valign(VAlign::Middle)
    .fit(BigTextFit::Fit) // Fit（默认，等比适配） / Stretch（双轴拉伸）
    .background(Style::new().bg(Color::hex(0x1B2A44)));

view.big_text(
    Rect::new(2, 1, 16, 4),
    "42",
    Style::new().fg(Color::hex(0xFFC857)).bold(),
    &opts,
);

// 或者按倍率直接占格：每个普通字符格变为 scale × scale 格（例如 2×2 / 3×3）
view.big_text_scaled(20, 1, "OK", 2, Style::new().fg(Color::hex(0x4EDD96)));
```

- 图层记录 `rect`（目标矩形）、`clip`（裁剪后的可见部分）、文本、样式和选项，可通过 `Buffer::big_texts()` 遍历；
- 原生窗口后端用 DirectWrite 按矩形像素尺寸缩放渲染，支持粗体/斜体/下划线、CJK 字符和可选背景；绘制顺序为 单元格背景 → 矢量图层 → 普通字符 → 大字图层 → 边界规则线，因此规则线仍可压在大字上；
- 坐标仍以字符格为单位；`Fit` 保持字体宽高比并在剩余空间内按 `Align` / `VAlign` 对齐，`Stretch` 分别横向/纵向填满矩形；
- `View::darken` / `View::cover` 会压暗或裁剪/移除被遮罩的大字图层片段；
- 示例见 `examples/big_text.rs`。

### 像素定位文字层

`View::vector_text` 在浮点字符格坐标处绘制不参与字符格排版的单行像素文字：

```rust
use canvat::{Align, Buffer, Color, Style, TextLayerOptions};

let mut buf = Buffer::new(40, 12);
let mut view = buf.view();
view.vector_text(
    8.0,
    2.25,
    "4,280",
    Style::new().fg(Color::hex(0x97ADC7)),
    &TextLayerOptions::new()
        .size(9.0)                // 设备像素字号
        .bold(true)
        .align(Align::Right)      // 以 x 为锚点左/中/右对齐
        .background(Style::new().bg(Color::hex(0x111A28))),
);
```

- `TextLayer` 记录绝对浮点锚点、裁剪格矩形、文本、样式与选项，可通过 `Buffer::text_layers()` 遍历；
- 原生窗口与离屏渲染在普通字符和大字之后、边界规则之前用 DirectWrite 绘制（粗体也可由样式 `BOLD` 开启）；
- `View::darken` / `View::cover` 会按格子裁剪/压暗文字层片段。

### 离屏渲染与 PNG 导出

无需创建窗口即可把已绘制的 `Buffer` 渲染为像素图像并导出 PNG（Windows 原生 Direct2D + DirectWrite 路径，`window` feature）：

```rust
use canvat::{Buffer, Color, Rect, RenderOptions, Style};

let mut buf = Buffer::new(64, 18);
{
    let mut view = buf.view();
    view.fill_bg(view.rect(), Color::hex(0x070B12));
    view.print(2, 1, "export me", Style::new().fg(Color::hex(0xE8EEF7)).bold());
}

let options = RenderOptions::new().font_height(14).background(Color::hex(0x070B12));
let image = canvat::render_buffer(&buf, &options)?;      // RGBA Image
let rgba = canvat::render_buffer_rgba(&buf, &options)?;  // raw RGBA bytes
// `image` feature:
let png = canvat::render_buffer_png(&buf, &options)?;    // PNG bytes
canvat::save_buffer_png(&buf, &options, "export.png")?;  // write file
```

- `RenderOptions` 镜像 `WindowConfig` 的字体/DPI 配置：`font_height`（默认 14）、`font_family`、`dpi`（默认 96）、`dpi_aware`（默认开启）、`background`，并提供 `RenderOptions::from_window_config(&cfg)`；
- 图像尺寸为 `buffer.width() × cell_w` 与 `buffer.height() × cell_h`，其中字符格度量按所选字体计算，与原生窗口一致；
- 渲染顺序与窗口后端一致：单元格背景 → 矢量层 → 字符/半块/盲文 → BigText → 像素文字层 → 边界规则线；输出为不透明 RGBA；
- `Image::to_rgba` 可随时取得原始 RGBA 字节，`Image::encode_png` / `Image::save_png` 在启用 `image` feature 时编码/写出 PNG；示例见 `examples/export_png.rs`。

### 图片与盲文画布

图片渲染到字符网格中，而不是以像素贴到窗口上：

```rust
let img = Image::from_fn(64, 48, |x, y| [r, g, b, 255]);
view.image(
    Rect::new(4, 4, 24, 14),
    &img,
    ImageOptions::default()
        .mode(ImageMode::HalfBlock) // HalfBlock / Ascii / BrailleMono
        .fit(ImageFit::Contain)     // Contain / Cover / Stretch
        .bg(Color::hex(0x050810)),
);
```

启用可选 `image` feature 后可用 `Image::open(path)` / `Image::decode(bytes)` 读取 PNG / JPEG / GIF，并可用 `Image::encode_png` / `Image::save_png` 输出 PNG；`Image::to_rgba` 始终返回非预乘 RGBA 字节。

`BrailleCanvas` 是另一种“在单元格内用盲文点阵近似矢量”的工具（2×4 点/格，输出为普通字符层）：

```rust
let mut canvas = BrailleCanvas::new(20, 6);
canvas.polyline(&points);
canvas.render(&mut view, Rect::new(2, 2, 20, 6), Style::new().fg(Color::hex(0x56CCF2)));
```

### 自动换行、样式片段与测量

```rust
use canvat::{TextSpan, WrapOptions};

// 单一样式：中文按字换行、英文按词换行，最多 3 行，超出显示省略号
let rows = view.print_wrapped(
    2, 4, 40,
    "canvat 把界面看作字符网格：中文与 English 混排。",
    Style::new().fg(Color::hex(0xD9E2F0)),
    WrapOptions::new().max_lines(3).ellipsis("…"),
);

// 多样式片段（同一行内可混合颜色/粗体等）
let spans = [
    TextSpan::new("提示 ", Style::new().fg(Color::hex(0xFFD166)).bold()),
    TextSpan::new("Details ", Style::new().fg(Color::hex(0x56CCF2))),
    TextSpan::new("详情", Style::new().fg(Color::hex(0xD9E2F0))),
];
let rows = view.print_wrapped_spans(2, 8, 40, &spans, WrapOptions::new());

// 仅测量
let line_count = canvat::wrap_line_count("中英文混排测试", 12);
```

- 宽字符（CJK）可在任意两个字之间换行；拉丁单词尽量整体换到下一行，超长单词才强制拆分。
- **CJK 禁则**：常见闭标点（`。，、；：！？）》」』` 等）不会出现在行首，开标点（`（《「『` 等）不会留在行尾，会连同相邻字符一起移到下一行。
- `WhitespaceMode`：`Preserve`（保留行内空格）、`Collapse`（连续空格/制表符折叠为一个空格）、`Ignore`（忽略所有空白）。
- `tab_width`：制表位宽度（默认 4 格，`0` 忽略制表符），`\t` 按当前列展开到下一个制表位。
- `ellipsis_style`：省略号可继承最后一个保留字符的样式，也可显式指定样式。
- 组合字符（combining marks）、变体选择符、emoji 修饰符与 ZWJ 序列会作为完整簇保留，不会被拆行或单独丢弃。
- 超出 `max_lines` 时截断并追加 `ellipsis`（如 `"…"`）；`wrap_text_with` / `wrap_line_count_with` 可使用相同 `WrapOptions` 进行测量。
- 返回实际打印的行数，并受 `max_lines` 与视图剩余高度限制。

### 文本输入状态（`TextInputState`）

`TextInputState` 提供单行 / 多行输入框所需的编辑状态，不绑定具体绘制样式：

```rust
use canvat::{KeyEvent, TextInputState};

let mut input = TextInputState::new();       // 默认单行；.multiline(true) 启用多行
let handled = input.handle_key(key_event, ticks); // 字符输入、方向键、Home/End、删除、Ctrl+A 等
input.insert("粘贴的文本");                    // 或 Event::Paste 中调用 input.paste(&text)
input.set_viewport(40, 1);                    // 视口尺寸（字符格），自动滚动保持光标可见
// 鼠标：render 记录 last_rect()；也可用 handle_mouse_rendered(event, ticks)
let handled = input.handle_mouse(input_rect, mouse_event, ticks); // 单击定位、拖动选区、双击选词
let index = input.index_at_point(input_rect, x, y);               // 含小数坐标 -> 最近簇边界索引
if input.is_mouse_dragging() { /* 继续转发 Drag(Left)/Move/Up(Left) */ }
```

- 光标与选区以 **字符索引** 表示：`cursor()`、`selection()`、`selected_text()`、`select_all()`、`select_range(start, end)`、`copy_selection()`、`cut_selection()`。
- 鼠标选择：`render` 保存最近非空矩形 `last_rect() -> Option<Rect>`（空矩形时清为 `None`）；`handle_mouse(rect, event, ticks)` 或使用已存矩形的 `handle_mouse_rendered(event, ticks)` 直接转发 `MouseEvent`。左键 `Down` 定位光标、清除旧选区、记录拖选 anchor、进入拖选状态并重置闪烁/`touch(ticks)`；`clicks >= 2` 双击选择 ASCII 词（标识符字母数字下划线；空白连续段与 CJK/其他按完整 Unicode 簇选择），`clicks >= 3` 三击全选；`Drag(Left)` 及拖选期间的 `Move` 以固定 anchor 更新选区、`ensure_cursor_visible()`；`Up(Left)` 结束拖选并保留选区；`is_mouse_dragging()` 查询当前拖选状态；右键/中键/滚轮忽略并返回 `false`。拖出 `rect` 安全夹取（左外到行首、右外到行尾、上外到首行、下外到末行），多行跨行按行计算，单行/多行/`soft_wrap`、`scroll_row`/`scroll_col` 均参与映射，宽字符/组合簇绝不切开。`index_at_point(rect, x, y)`（小数坐标）、`index_at(rect, x, y)`（整数格）与 `index_at_mouse(rect, &event)` 可按当前状态查询命中索引；鼠标选区与现有 `copy_selection` / `cut_selection` / `paste` / `select_all` 直接配合。
- 编辑：`insert` / `paste` / `backspace` / `delete` / `delete_word_left` / `delete_word_right`（支持选区替换）。
- 移动：`move_left` / `move_right` / `move_word` / `move_line_edge` / `move_vertical`，以及 `handle_key` 键盘映射。
- Unicode 簇处理：CJK 宽字符、组合字符、emoji 修饰符、ZWJ 序列整体移动/删除；多行模式支持逻辑行上下移动并保持显示列；开启 `.soft_wrap(true)` 后按视口宽度软换行，上下移动与 Home/End 基于视觉行，并在折行边界维护光标亲和性。
- 视口：`set_viewport(width, height)`、`ensure_cursor_visible()`、`scroll_row()`、`scroll_col()`、`cursor_row()`、`cursor_col()`；横向滚动对齐到字符簇边界，不截断宽字形。
- 光标闪烁与焦点：`touch(ticks)` 重置计时，`cursor_visible(ticks, half_period)` 返回当前是否显示；编辑操作自动处理选区与视口。`set_focused(bool)` / `is_focused()` 与 builder `.focused(bool)` 提供一等焦点状态（`TextInputState::new()` 默认聚焦；`TextFieldState::new()` 初始化为失焦）：聚焦时按 `TextInputOptions::cursor_style` 与 `blink_half_period` 闪烁；失焦时自动从 `placeholder_style` / `text_style` / `background` 推导柔和的灰色静态光标（Block 为灰色块、Bar/Underline 为灰色墨色；`TextInputOptions::unfocused_cursor_style(style)` 可覆写），不闪烁、跨 tick 始终可见；显式 `show_cursor(false)` 仍完全隐藏光标。焦点从失焦切回聚焦时下次 `render` 以当前 ticks 重置闪烁相位，避免停留在旧隐藏半周期。
- 渲染辅助：`TextInputState::render(view, rect, ticks, &TextInputOptions::default()...)` 自动设置视口、清除背景（可选）、绘制文本/选区/placeholder/密码掩码、绘制 `CursorShape::{Block, Bar, Underline}` 闪烁光标，返回 `InputMetrics`（光标相对行/列与滚动偏移），并通过 `View::set_ime_position` 上报光标格，使中文等 IME 候选框跟随光标（自定义输入控件也可直接调用 `View::set_ime_position(col, row)`）。`CursorShape::Block` 用 `cursor_style` 覆盖重绘光标下已渲染字形（走 overlay 语义：显式 fg/bg 或 `Reset` 继承下层颜色、默认 `reversed()` 保持可读），保留 ASCII、选区字形、密码掩码（只显示 `*`）、placeholder 以及完整 CJK 宽字符/Unicode 簇（宽字符两格含 `\0` 延续格都以光标样式重绘并保留字形）；只有行尾/空输入等空白格才绘制空格块，闪烁关闭时恢复原字形与样式，`Bar`/`Underline` 行为保持不变。
- IME 组合文本（preedit）：`set_composition(text)` / `clear_composition()` / `composition()` 在光标处内联显示输入法原始输入（不修改 `text()`），`TextInputOptions::composition_style` 默认为正文样式加下划线；组合期间隐藏 placeholder 与块光标，剩余文本右移，候选框锚定在组合文本末尾。原生窗口后端把 `GCS_COMPSTR` 作为 `Event::Composition(Some(text))` 投递、结束/清空投递 `None`，提交结果（`GCS_RESULTSTR`）转为普通 `Key::Char` 事件；示例 `examples/input.rs` 在 `Event::Composition` 中调用 `set_composition`。

### 代码编辑器（`CodeEditorState`）

`CodeEditorState` 是面向脚本编辑的字符网格编辑器状态与渲染器，不依赖第三方库，也不硬编码具体脚本语言：

```rust
use canvat::{CodeEditorOptions, CodeEditorState, CodeEditorStyle, SimpleLanguage, Theme};

let mut editor = CodeEditorState::with_text("on start {\n    print(1);\n}\n");
let lang = SimpleLanguage::new(["on", "start", "print"]).with_name("rxcan");
let theme = Theme::orange(); // 或 Theme::roxy() / Theme::dark()
let style = CodeEditorStyle::from_theme(&theme);
// 在 App::draw 中：
// let metrics = editor.render(view, area, &lang, &style, ticks);
```

- 编辑：多行文本、Unicode/CJK 光标、选区、复制/剪切/粘贴、IME 组合文本、撤销/重做（连续输入合并为同一组）、自动缩进、括号/引号自动配对与跳过、`Ctrl+/` 注释切换、`Alt+↑/↓` 移动行、`Shift+Alt+↓` 复制行、`Tab`/`Shift+Tab` 缩进/反缩进、`Home` 智能行首、`PageUp`/`PageDown` 等；
- 多光标：`Alt+Click` 添加/移除额外光标，`Ctrl+D` 选择下一个相同词/选区，`Ctrl+Alt+↑/↓` 在上/下一行同列添加光标，`Esc` 清除额外光标；所有光标同步插入、粘贴、删除、退格和替换选区，一次编辑作为一个 undo 组（撤销/重做恢复文本与全部光标/选区）。`EditorCursor { cursor, anchor }` 通过 `cursors()` / `extra_cursors()` / `cursor_count()` 查询，`set_cursors(&[...])` / `add_cursor(index)` / `add_cursor_selection(anchor, cursor)` / `toggle_cursor(index)` / `clear_extra_cursors()` 配置；`selected_texts()` 返回全部选区，`copy_selection()` 用换行连接多个选区；`render` 绘制所有光标与选区，`cursor_screen_rect_at(rect, index)` 查询任意光标的屏幕矩形；
- 软换行：`CodeEditorOptions::soft_wrap`（默认 `false`）。开启后按代码视口可用列宽将逻辑行折成多个视觉行（CJK 宽字符/Unicode 簇不拆开、tab 按视觉行局部列展开），长行不横向滚动（`scroll_col` 恒为 0，Shift/横向滚轮不滚动）；上/下/PageUp/PageDown、Home/End、鼠标点击/拖选、滚轮/`scroll_row`、`reveal`、搜索高亮、断点/debug/issue 行背景与行号 gutter 都映射到正确逻辑行列（行号/断点/折叠标记仅显示在该逻辑行首个视觉行，背景覆盖其全部视觉行）；切换 `soft_wrap` 时保持顶部可见逻辑行并重置横向滚动；
- 搜索/替换：`open_search(false/true)`（`Ctrl+F`/`Ctrl+H`）、查询/替换输入、`SearchOptions { case_sensitive, whole_word, regex }`（默认字面量匹配；`regex: true` 使用内置零依赖 Thompson NFA 正则，线性时间无灾难性回溯，支持 `. * + ?`（含惰性 `*?`/`+?`/`??`）`[]` 字符类与 `[^]`/范围/`\d\w\s` 及大写取反、`(...)` 捕获组/`(?:...)`、`|`、行感知 `^`/`$`、转义与 `\n\r\t`；`.` 不匹配换行）、`search_next`/`search_prev`、`replace_current`/`replace_all`，搜索栏可鼠标点击 `.*` 按钮或 `Alt+R` 切换 regex；正则替换支持捕获组展开 `$1`、`${1}`、`$0`/`$&`（整段匹配）与 `$$`（字面 `$`）；非法正则不 panic、不破坏旧匹配/当前选择，通过 `search_error() -> Option<&str>` 暴露并在搜索栏追加错误行显示；
- 视图：行号、当前行、断点 `●`、折叠 `▾`/`▸` 与 `…` 占位、调试行/诊断行背景、语法高亮、选区、闪烁光标、搜索匹配高亮、补全弹窗和签名提示；`render` 返回 `EditorMetrics`（gutter/code/cursor 矩形、滚动偏移、行列）；
- 折叠/诊断/断点：`toggle_fold`、`set_breakpoints`（`F9`/gutter 点击产生 `EditorEvent::BreakpointToggled`）、`set_diagnostics`、`set_debug_line`、`set_issue_line`、`reveal(line, col)`；
- 语言适配：实现 `CodeLanguage` 提供 `highlight`（按行 `SyntaxSpan`）、`fold_range`（默认 `brace_fold_range` 花括号匹配）、`indent_for`、`comment_tokens`、`completions`（`CompletionContext` → `CompletionResult`）、`signature`、`outline`、`snippets`，以及可选 Enter 钩子 `newline_edit(&self, text, caret, tab_width) -> Option<NewlineEdit>`；`NewlineEdit { start, end, insert, caret }` 表示替换字符范围、插入文本和相对插入起点的光标位置（`NewlineEdit::insert` / `NewlineEdit::replace` 构造），单光标 Enter 优先应用该钩子返回值（可替换选区/任意范围），返回 `None` 时回退到通用换行、自动缩进、选区替换与多光标行为；编辑器不内置任何语言专属括号展开规则，由应用语言适配器（例如 roxy-can 的 `RxcanLanguage`）决定；`SimpleLanguage` 可直接用于 C 类脚本；
- 事件：`handle_key` / `handle_mouse` 返回 `EditorOutcome`，通过 `drain_events()` 获取 `EditorEvent::{Changed, CursorMoved, SaveRequested, BreakpointToggled, CompletionAccepted, SearchChanged, FoldChanged}`；`has_popup()` 用于 `Esc`/`Tab` 优先级判断，`cursor_rect(rect)` 供应用绘制自定义签名/提示浮层；
- 鼠标：点击定位、拖拽选区（`is_dragging()`）、双击选词、gutter 断点/折叠/行号点击、滚轮/横向滚轮滚动；
- 样式：`CodeEditorStyle::from_theme(&theme)` / `from_palette(&palette)` 从当前 `ThemePalette` 派生 gutter、当前行、选区、光标、调试/诊断、搜索、补全/签名及 `SyntaxStyles` 全部语法颜色；`CodeEditorStyle::dark()` / `orange()` / `roxy()` 与 `SyntaxStyles::{dark, orange, roxy}()` 分别调用 `Theme::dark()` / `Theme::orange()` / `Theme::roxy()` 的派生结果。Orange 下背景 Ivory `#FAF9F5`、gutter/popup White `#FFFFFF`、active gutter/debug line Parchment `#F0EEE6`、选区 Sand `#DEDCD1`、搜索/错误行 pastel `#EBC9B7`、语法 Ink `#141413`（Clay accent 因对比度不足回退 Ink）、光标/当前匹配/选中弹层项 Ink 配 Ivory、选中 detail Parchment（15.87:1）、断点 Error `#BF4D43`；Roxy 下背景 `#F4F6FB`、gutter/popup White、active gutter/debug line `#EDF0F7`、选区 `#C9D2E5`、搜索/错误行 `#DCE2F3`/`#F2D9DC`、语法 Ink `#1B2233`（periwinkle accent 在 tint/选区上不足 AA 故回退 Ink）、光标/当前匹配/选中弹层项深海军蓝 `#1E2840` 配 `#F4F6FB`、选中 detail `#EDF0F7`（12.85:1）、断点 `#A84E55`；深色主题也使用各自 `ThemePalette` 而非独立蓝色色板；示例见 `examples/editor.rs`。
- 单行模式下粘贴的换行转为空格，制表符转为 4 个空格；多行模式 `\r\n` / `\r` 归一为 `\n`。

### 补全弹层（`CompletionPopupState`）

`CompletionPopupState` 是可复用的单行 IDE 风格候选弹层原语，不依赖 `CodeEditorState`，可直接配合 `TextInputState`、命令面板或自定义过滤的 Signal Picker：

```rust
use canvat::{
    CompletionItem, CompletionOutcome, CompletionPopupState, CompletionPopupStyle,
    KeyEvent, MouseEvent, Rect, View,
};

let mut popup = CompletionPopupState::new();
popup.set_max_rows(8); // 默认 8 行可见

// 调用方负责过滤候选并决定何时打开/更新
popup.open(vec![
    CompletionItem::new("EngineSpeed", "EngineSpeed").detail("RPM"),
    CompletionItem::new("VehicleSpeed", "VehicleSpeed").detail("km/h"),
]);
// 或保留选中/打开状态更新过滤结果：popup.set_items(filtered);

// 通常 anchor 为输入框光标格 Rect(x, y, 1, 1)，bounds 为窗口/面板区域
let anchor = Rect::new(10, 2, 1, 1);
let bounds = Rect::new(0, 0, 80, 24);

// 键盘：仅在 popup.is_open() 时优先转发
match popup.handle_key(key_event) {
    CompletionOutcome::Accept(index) => {
        let item = popup.item(index).unwrap();
        // 调用方自行替换 TextInputState 文本：使用 item.insert / item.caret
        let _ = (&item.insert, item.caret);
    }
    CompletionOutcome::Close => {}
    CompletionOutcome::Changed | CompletionOutcome::Ignored => {}
}

// 鼠标：hover 选中、左键点击接受、滚轮按 3 行滚动候选窗口且选中项不变（popup 外返回 Ignored）
let outcome = popup.handle_mouse(anchor, bounds, mouse_event);

// 绘制：返回解析后的布局并绘制背景/候选/选中行/detail/边界线
// let layout = popup.render(view, anchor, bounds, &CompletionPopupStyle::default());

// 几何与命中：供宿主做外部点击关闭或自定义命中
let rect: Option<Rect> = popup.popup_rect(anchor, bounds);
let hit: Option<usize> = popup.hit(anchor, bounds, x, y);
```

- `CompletionOutcome::{Ignored, Changed, Accept(index), Close}`；接受/关闭后弹层自动关闭，`items()`/`item(index)`/`selected()` 仍可查询。
- `CompletionPopupLayout { rect, first_visible, visible_rows, label_width }` 提供 `row_rect(row)`、`item_index_at(x, y)`；`render` 返回该布局。弹层默认在 anchor 下方，放不下时自动翻到上方；水平/垂直夹取在 bounds 内；宽度按最宽 label + detail 自适应并夹取到 bounds；候选超出可见行时键盘/选择导航自动滚动且保持选中项可见；鼠标滚轮则滚动可见候选窗口（每次 3 行、夹取到列表范围）并保持选中索引不变。
- `CompletionPopupStyle { background, border, selected, selected_detail, detail }`：`selected_detail` 专门绘制选中行 detail，避免把未选中行的 `detail`（如浅色主题的 `#5E5D59`）压在选中行近黑底上；默认 `selected` 为 reversed 时默认 `selected_detail` 为 reversed+italic，`CodeEditorStyle` 则从 palette 派生 `popup_selected_detail`（浅色 Parchment on Ink，深色 navy on cyan，均满足 WCAG AA 且与选中 label 有层次差异）；未选中行 detail 仍用 `detail`（对弹层背景 AA）。边框通过 `View::outline` 绘制在 cell 边界规则层，不占用候选格。
- `CodeEditorState` 内部补全弹层复用同一原语（共享绘制、导航、鼠标命中/悬停/滚轮），公开 API、样式字段、快捷键和既有行为不变。

### 布局与辅助类型

```rust
let cols = canvat::layout_h(
    view.rect(),
    &[
        Constraint::Length(24),
        Constraint::Fill(1),
        Constraint::Fill(2),
    ],
    1, // 列间距（字符格）
);
```

`Rect` 提供 `right`、`bottom`、`is_empty`、`area`、`contains`、`intersect`、`inset`、`inset_margins`、`offset` 等网格几何操作。

### 列表与滚动状态原语

`ListState` 与 `ScrollState` 只负责状态计算，不绑定具体绘制样式：

```rust
use canvat::{Key, ListEvent, ListState, Rect, Theme};

let mut list = ListState::new(12); // 12 个条目
list.set_viewport(4);              // 列表区域高度 4 行
list.move_by(1, true);             // 向下移动，末尾环绕
list.handle_key(Key::End, false);  // 支持 Up/Down/PageUp/PageDown/Home/End

let list_rect = Rect::new(0, 2, 30, 4);
for index in list.visible_range() {
    let row_y = list_rect.y + (index - list.offset()) as u16;
    // 用 index 绘制对应行，例如：
    view.print(1, row_y, &items[index], Style::new());
}

// 统一滚轮（3 行/格）、左键选中、双击激活；滚轮滚动会保持 selected 可见
match list.handle_mouse(list_rect, mouse) {
    Some(ListEvent::Scrolled) => {}
    Some(ListEvent::Selected(i)) => {}
    Some(ListEvent::Activated(i)) => {}
    None => {}
}

// 鼠标命中与滚动条
if let Some(index) = list.hit(list_rect, mouse.x, mouse.y) {
    list.select(index);
}
if list.scrollbar_thumb().is_some() {
    let scrollbar = Theme::roxy().scrollbar_style(); // 或 ThemePalette::roxy().scrollbar_style()
    list.draw_scrollbar(view, scrollbar_rect, &scrollbar);
}
```

`ScrollState` 可单独用于文档/无选中态弹窗列表：`scroll_to`、`scroll_by`、`ensure_visible`、`visible_range`、`hit(rect, x, y)`、`handle_wheel(mouse)` / `handle_mouse(area, mouse)`（统一 `ScrollState::WHEEL_STEP = 3` 行/格，仅区域命中时滚动）、`scrollbar_thumb` 和 `draw_scrollbar`。`ListState` 额外提供 `scroll_to` / `scroll_by`（夹取偏移并保持 `selected` 可见）与 `handle_mouse` 的 `ListEvent::{Scrolled, Selected(usize), Activated(usize)}`；公开常量 `canvat::WHEEL_STEP = 3`（同 `ScrollState::WHEEL_STEP` / `ListState::WHEEL_STEP`）。

宽表单/二维内容使用 `ScrollAreaState`：按字符格记录内容尺寸与视口尺寸，提供 `scroll_to` / `scroll_x_to` / `scroll_y_to` / `scroll_by` / `ensure_visible` / `visible_x_range` / `visible_y_range` / `to_content`、双轴 `v_scrollbar_thumb` / `h_scrollbar_thumb` / `draw_v_scrollbar` / `draw_h_scrollbar` / `render_scrollbars`，`handle_wheel(event, step)` 按指定步长滚动（按住 `Shift` 将纵向滚轮映射到横轴，并处理 `ScrollLeft` / `ScrollRight`），`handle_mouse(area, event)` 默认滚轮步长为 3 格并处理滚轮与滚动条点击/拖拽，`handle_key` 支持方向键/Page/Home/End。`TableState` 自身也内置按**字符格连续**横向滚动（`h_scroll` / `h_scroll_max` / `scroll_h_by` / `scroll_h_to`），滚轮统一为每格 3 行（垂直）、`Shift+滚轮` / 横向滚轮每格 3 列；最大偏移为可滚列总宽减去可滚视口宽；拖拽/点击滚动条与内容逐格连续移动，左右边缘列按视口裁剪绘制，固定列保持不动。`TableState::layout` 在 `reserve_scrollbars` 开启时仅当可滚列实际发生横向溢出（含 `fixed_columns` 语义）才预留/绘制底部 `hbar`，列宽装得下时 `hbar` 为空并把该行还给 `body`/`vbar`；`reserve_scrollbars(false)` 保持两者都不预留。

- **表头与表格竖线**：`TableStyle` 新增 `vertical_lines: bool`（默认 `true`，总开关/表头竖线）、`vertical_body_lines: bool`（默认 `false`，是否也在数据区绘制竖线）与 `vertical_line: Line`（默认 `Line::thin(Color::Reset)`，`Theme::dark()` / `Theme::orange()` / `Theme::roxy()` 使用 `palette.border_soft`）；默认只在表头绘制竖线（表头列边界与左右边缘），数据区默认不画任何列内/外竖线。竖线通过边界规则层（`View::vline`，不占用字符格、不改变列宽/文本位置）绘制，遵循固定列与连续横向滚动裁剪，不覆盖纵向滚动条车道。`render_header` 绘制表头竖线，`render_rows` 只在 `vertical_lines && vertical_body_lines` 时绘制数据区竖线；也可直接调用 `TableState::render_vertical_lines(view, &layout, &style)`。将 `vertical_lines` 设为 `false` 可关闭全部竖线。

滚动条默认使用传统矩形矢量样式：`ScrollbarStyle { track: Fill, thumb: Fill, border: Option<Fill> }`（`ScrollbarStyle::new(track, thumb)` 无边框，`bordered(track, thumb, border)` / `with_border(border)` 加车道边框，`without_border()` 移除；或 `from_styles(track, thumb)` 从旧 `Style` 前景色推导且默认无边框）。主题入口为 `Theme::scrollbar_style()` / `ThemePalette::scrollbar_style()`：`track` = 当前主题页面背景 `p.background`，`thumb` = 旧滚动条轨道前景色（Orange/Roxy 可读 `muted`、Dark `dim`，对应新公开 token `p.scrollbar_thumb`）以 40% 不透明度填充（`Fill::new(p.scrollbar_thumb).alpha(0.40)`，比旧 `BarStyle` 的 0.65 半透明轨道更淡、更轻，避免滑块过强），`border` = 主题 `p.border`。`draw_vertical` / `draw_horizontal` 先将车道字符格清为 `track.color`（页面背景），再在同一矢量层内用 `View::vector` 画轨道矩形、等宽滑块矩形（fractional `start`/`size` 亚字符定位与缩放，无圆角）及可选 1px 外层边框描边；边框纯视觉，不改变任何命中/拖拽几何。`ScrollState::draw_scrollbar`、`ListState::draw_scrollbar`、`ScrollAreaState::{draw_v_scrollbar, draw_h_scrollbar, render_scrollbars}`、`TableState::render_scrollbars`（使用 `TableStyle::scrollbar_style`）与 `TreeState::render_scrollbar`（使用 `TreeStyle::scrollbar_style`）统一接收 `&ScrollbarStyle`；自定义滚动条（例如 roxy-can 的 `ScrollState`）直接调用 `let sb = theme.scrollbar_style(); scroll.draw_scrollbar(view, rect, &sb);` 或 `sb.draw_vertical(...)`/`sb.draw_horizontal(...)`。`ScrollAreaState` 与 `TableState` 同时显示横+竖滚动条时还会把共享右下角格清为 `track.color`，避免残留旧内容。滑块起点与长度继续使用**亚字符（fractional cell）浮点坐标**（`ScrollState::scrollbar_thumb_frac`、`ScrollAreaState::{v_scrollbar_thumb_frac, h_scrollbar_thumb_frac}`）；`MouseEvent` 的 `x_frac`/`y_frac`（1/256 格）与 `fx()`/`fy()` 使 `ScrollAreaState` 与 `TableState` 拖动仍按像素平滑、抓取偏移保持不变、点击轨道居中；`wheel_x`/`wheel_y`、`WindowConfig::wheel_lines_per_notch`、`ScrollAreaState::is_dragging` / `TableState::is_dragging` 等行为不变。字符格回退 `draw_scrollbar_chars` / `draw_v_scrollbar_chars` / `draw_h_scrollbar_chars` / `render_scrollbars_chars` 也改为接收 `&ScrollbarStyle`，从 `char_track_style()` / `char_thumb_style()` 推导 `│`/`─`/`█` 配色。

### 通用树形控件（`TreeState`）

`TreeState` 只负责通用的树结构、展开/选择、滚动、命中与拖放悬停状态；节点业务含义（筛选器、级联 AND、分配、环校验等）完全留给应用。节点以稳定 `TreeKey`（`u64`）识别，通过 `parent` 链接支持任意深度与多个根行；`has_children` 可先于子节点存在，便于懒加载。`set_nodes` 会保留仍存在 key 的展开状态，选中的节点若被折叠隐藏则回退到最近可见祖先。

```rust
use canvat::{Key, Rect, TreeNode, TreeState, TreeStyle};

let mut tree = TreeState::new();
tree.set_nodes(vec![
    TreeNode::new(1).has_children(true),        // 根行
    TreeNode::child(2, 1).has_children(true),   // 子节点（懒加载也可先标 has_children）
    TreeNode::child(3, 2),                      // 孙节点
    TreeNode::new(4),                           // 另一个根行
]);
tree.expand(1);                                 // 行 [1, 2, 4]，2 仍折叠
tree.expand(2);                                 // 行 [1, 2, 3, 4]

let area = Rect::new(0, 2, 40, 12);
let layout = tree.layout(area);                 // body / vbar 几何，更新视口行数
let style = TreeStyle::default();               // 或 theme.tree

// 绘制（应用内容自绘，其他由控件提供）：
// tree.render(&mut view, &layout, &style);    // 行底色/交替条纹/选中/拖放悬停 + 前缀/▾▸ + 拖放描边 + 矢量滚动条
// for row_layout in tree.visible_row_layouts(&layout) {
//     let row = &tree.visible_rows()[row_layout.index];
//     // 在 row_layout.content_rect 中绘制标签/复选框/右侧徽标；
//     // row_layout.prefix_rect / marker_rect / row_layout.prefix_width 给出前缀与展开标记区域，
//     // row_layout.hit_rect 是整行窗格宽度命中区。
// }

// 输入：
let _ = tree.handle_key(Key::Down);             // Up/Down/PgUp/PgDn/Home/End/Left/Right/Enter/Space/Esc
let _ = tree.handle_mouse(area, wheel_event);   // 滚轮 3 行/格、整行选择/双击/右键、展开标记点击、滚动条点击/拖拽
let _ = tree.hit_row(&layout, mouse.x, mouse.y); // 窗格内任意 x 命中该行；垂直空白按最近行；滚动条车道单独命中
```

- **前缀与扁平行**：`rows()` / `visible_rows()` 返回展开可见的扁平行 `TreeRow`（`key`、`parent`、`depth`、`has_children`、`expanded`、`is_last`、`prefix`），根行前缀为空，子行使用 `├─ ` / `└─ ` 与祖先 `│  ` / `   ` 引导线；`TreeRow::disclosure()` 给出 `▾`/`▸`。`expand` / `collapse` / `toggle_expanded` / `set_expanded` / `expand_all` / `collapse_all` 维护展开状态。缺少父节点、自引用与父链成环都会安全降级为根行/单次展开，不会无限递归。
- **选择与键盘**：`selected_key` / `selected_index` / `select_key` / `select_index` / `clear_selection` / `ensure_selected_visible`；所有选择与键盘移动都会保证选中行可见。`handle_key` 的 `Left` 展开节点先折叠、否则跳到父行；`Right` 折叠节点先展开、已展开则跳到首个可见子行；产生 `TreeEvent::{Select, Activate, Expanded, Collapsed, ContextMenu, Scrolled, Cancel}`。
- **整行命中与布局**：`layout(area)` 计算 `body` 与 `vbar`（内容溢出时保留 1 列滚动条），`row_rect` / `row_layout` / `visible_row_layouts` 给出 `row_rect`、`hit_rect`（整行 body 宽度）、`prefix_rect`、`prefix_width`、`marker_rect`、`content_rect` 与 `right_rect(width)`；`hit` 返回 `TreeHit::Row { index, key }` 或 `TreeHit::Scrollbar`。在 body 内任意 x 都命中对应行，body 下方空白按最近可见行处理；支持 `row_height` 多行行高。
- **滚动与滚动条**：`scroll_offset` / `viewport_rows` / `scroll_to` / `scroll_by` / `scrollbar_thumb` / `scrollbar_thumb_frac`；`render_scrollbar` 走 `ScrollState` 的像素矢量矩形滚动条并使用 `TreeStyle::scrollbar_style`，`render_scrollbar_chars` 提供 `│`/`█` 字符回退；滚轮统一每格 3 行（`TreeState::WHEEL_STEP`），滚动不强行把选中行拉回视口（选择/键盘导航才会 `ensure_selected_visible`）。`handle_mouse` 也支持滚动条点击/拖拽，`is_scrollbar_dragging()` 提示调用方在指针离开区域时继续转发事件。
- **拖放悬停**：`begin_drag(source)` 开始拖拽（要求源行当前可见），`update_drag(area, x, y)` 按整行几何计算悬停目标并返回（`drag_target()` 可查询），靠近 body 上/下边缘时每次更新自动滚动 1 行；`set_drag_valid(valid)` / `update_drag_valid(area, x, y, valid)` 由应用注入业务合法性（是否允许放置、是否成环等）。`end_drag()` 返回 `TreeDrop { source, target, valid }` 并清空状态，`cancel_drag()` 丢弃；`Esc` 也会取消。`row_style_for` 让拖放悬停样式优先于选中/交替条纹；`drop_target_style` / `drop_target_line` 分别返回有效（`drop_valid_style` 强调填充+下划线、`drop_valid_line` 粗强调线）或无效（`drop_invalid_style` + `drop_invalid_line` 错误描边）样式；`render_drop_outline` 通过 `View::outline` 在目标行四周画粗线。

### 像素矢量条 `BarStyle`

`BarStyle` 是通用、可复用的方角像素矢量条原语（`src/bar.rs`，通过 `View::vector` 绘制），统一覆盖进度条、滚动条滑块与多段条形图。几何全部使用**亚字符（fractional cell）浮点坐标**，原生窗口/离屏 Direct2D 后端按像素抗锯齿渲染，运动/缩放平滑不跳格；矢量条为**仅矢量**渲染，需要字符格渲染时使用 `ProgressState::render` 或 `*_chars` 辅助。

- **方向**：`BarOrientation::{Horizontal, Vertical}`，两种方向共享同一套样式与几何代码。
- **样式**：`BarStyle { track: Fill, fill: Fill, inset: f32, end_padding: f32 }`；`BarStyle::new(track, fill)` 或 `BarStyle::from_styles(track_style, fill_style)`（与 `ScrollbarStyle::from_styles` 相同的 `Reset`/`DIM` 规则）。默认颜色与 `ScrollbarStyle::default` 一致：半透明蓝灰轨道 + 不透明浅蓝填充。`inset` 在交叉轴两侧收缩（在 1 格宽车道内画更细的条），`end_padding` 在主轴向两端留白；无渐变、无圆角、无卡片装饰。`ScrollbarStyle::bar_style()` / `From<ScrollbarStyle> for BarStyle` 可转换（转换后的 `BarStyle` 不含可选车道边框；滚动条专用清格和边框由 `ScrollbarStyle` 绘制）。
- **进度模式**：`draw_progress(view, rect, orientation, ratio)`（`ratio` 夹取到 `0.0..=1.0`，非有限值为 0）；`draw_progress_value(view, rect, orientation, value, max)`（与 `ProgressState` 相同的 `0..=max` 夹取语义）；独立辅助 `progress_ratio(value, max) -> f32`。`ProgressState::render_vector(view, rect, orientation, &BarStyle)` 可用 `ProgressState` 的比值绘制矢量条。
- **滚动条/滑块模式**：`draw_thumb(view, rect, orientation, start, len)`，`start`/`len` 为相对车道起点的亚字符单位，自动夹取到内层车道；`len <= 0.0` 只画轨道，非有限值安全处理。
- **多段模式**：`draw_segments(view, rect, orientation, &[BarSegment::new(start, len, fill)])` 在轨道上按顺序绘制任意多段（回放标记、阶段配色、播放头等），每段独立夹取、不会超出车道/图层范围。
- **关系**：`ScrollbarStyle::draw_vertical` / `draw_horizontal` 复用与 `BarStyle::draw_thumb` 相同的 fractional-cell 几何，并额外提供清格、主题边框与主题 `scrollbar_style()`；`ScrollState` / `ListState` / `ScrollAreaState` / `TableState` / `TreeState` 内置滚动条均使用 `&ScrollbarStyle`。`ProgressState` / `ProgressOptions` 字符格进度条保持可用，适合需要字符格进度条或居中百分比文字的场景；像素平滑进度条用 `BarStyle`。示例见 `examples/vector_bar.rs`。

### 富文本与 Markdown

`MarkdownDocument` 解析常用 Markdown 子集并由 `MarkdownStyle` 控制格式（标题、链接、粗体、斜体、代码、引用、列表、规则线）：

```rust
use canvat::{MarkdownDocument, MarkdownStyle, Rect};

let doc = MarkdownDocument::parse("# 标题标题\n\n正文 **粗体**、*斜体*、`code` 与 [文档](https://example.com)。\n\n- 条目\n> 引用");
let style = MarkdownStyle::default();
let layout = doc.render(view, Rect::new(2, 2, 60, 20), &style);
let total_height = layout.height;
if let Some(url) = layout.link_at(mouse.x, mouse.y) {
    // 应用层打开/复制 url
}
```

- 标题使用 `MarkdownStyle::headings[0..6]`，超链接使用 `MarkdownStyle::link`，列表标记/引用/代码块分别由 `bullet` / `quote` / `code` / `code_block` 控制。
- 链接渲染为 `LinkRegion { rect, destination }`，点击命中可用 `MarkdownLayout::link_at(x, y)`；应用负责打开目标或复制到剪贴板。
- 换行复用 `crate::text` 的 CJK/Latin 布局、禁则与空白处理，长链接/粗体片段可跨行拆分并保持各自样式。

### 主题预设与调色板

`Theme::dark()` / `Theme::orange()` / `Theme::roxy()` 提供高对比深色、Orange 暖纸面与 Roxy 低饱和冷蓝三套样式组合：Orange 以 Ivory `#FAF9F5` 为页面背景、White `#FFFFFF` 为卡片/输入/弹窗/对话框/tooltip 等抬升容器，Cream/Parchment/Oat/Sand 为中性层级面，Ink `#141413` 为正文和主按钮底色（配 Ivory 文字，绝不使用 Clay 大底），`#5E5D59` 为可读次要/标签/placeholder/禁用文本，`#87867F` 仅作装饰，Clay `#D97757` 只用于小面积 accent/focus（hover `#C6613F`/focus `#C46849`），muted Olive `#788C5D` success、Sky `#6A9BCC` info、Error `#BF4D43`。Roxy 以 `#F4F6FB` 雾蓝为页面、White 为卡片/输入/弹窗/tooltip、`#E9EDF6`/`#EDF0F7`/`#DDE3F0` 为冷中性层级、`#C9D2E5` 为 periwinkle 选区、`#1B2233`/`#121826` 为墨色正文、深海军蓝 `#1E2840` 为主按钮底配 `#F4F6FB` 浅字、柔和 periwinkle `#5D6BA8` 仅作小面积 accent（hover `#4E5C93`/focus `#56649E`/tint `#DCE2F3`）、`#4E586C` 为可读 muted（略深于建议值以保证选区上 AA）、`#8A93A6` 仅装饰，语义色 warning `#9A6A45`/error `#A84E55`/success `#557D6E`/info `#5878A8` 均保持柔和克制。`Theme::default()` 仍为深色。`CodeEditorStyle::from_theme(&theme)` / `SyntaxStyles::from_theme(&theme)` 也从同一 `ThemePalette` 派生编辑器样式，三套主题各自一致。包含原始调色板 `palette: ThemePalette`（含 `primary` / `secondary` / `accent_hover` / `accent_focus`）以及 `control: ControlStyle`、`table: TableStyle`、`tree: TreeStyle`、`dialog: DialogStyle`、`tooltip: TooltipStyle`、`field: FieldStyle`、`popup: PopupStyle`、`backdrop: Backdrop` 与 `markdown: MarkdownStyle`。所有框架样式字段都从同一套 `ThemePalette` token 派生，应用只需选择 `Theme::dark()` / `Theme::orange()` / `Theme::roxy()`，即可用同一组 token 自绘面板、按钮、状态栏、弹窗和图表，不再维护自己的 hex 调色板。

```rust
use canvat::{Style, Theme};

let theme = Theme::dark();
let p = theme.palette;

// 框架样式直接可用：
button.render(view, rect, "OK", &theme.control);
table.render_header(view, &layout, &theme.table);
tooltip.render(view, &theme.tooltip);
let layout = doc.render(view, rect, &theme.markdown);
let modal_policy = OverlayPolicy::modal().backdrop(theme.backdrop);

// 自绘界面复用同一套原始 token：
view.fill_bg(panel_rect, p.panel);
view.fill_bg(status_rect, p.status_bar);
view.fill_bg(button_rect, p.button);
view.print(2, 1, "VALUES", Style::new().fg(p.strong).bg(p.panel).bold());
view.print(2, 2, "muted", Style::new().fg(p.muted).bg(p.panel));
let border = p.border;        // 外框/分隔线颜色
let soft = p.border_soft;     // 柔和网格线颜色
let selected = p.selection_row_style();
let chart_grid = p.chart_grid;
let series = p.series[0];     // 8 色图表系列（series[8]）
let run_state = p.state_series[0]; // 8 色状态系列（state_series[8]）
```

- **背景层级**：`background`（应用背景）、`status_bar`、`panel`、`panel_alt`、`header`、`input`、`popup`、`table_row`、`table_alt`、`button`、`selection_row`。
- **边框**：`border`（强边框/弹窗/浮层）、`border_soft`（柔和分隔线/规则线）。
- **文本**：`text` / `strong`（正文/标题，Ink `#141413`）、`muted`（可读次要/标签/placeholder/禁用文本，`#5E5D59` 满足 WCAG AA；同时作为 Orange/Roxy 滚动条滑块基色，按 0.40 不透明度绘制）、`dim`（仅装饰/非关键，`#87867F`，不用于可读或禁用文本；Dark 滚动条滑块基色，按 0.40 不透明度绘制），另新增 `scrollbar_thumb` 保存各主题的旧轨道前景色。
- **主/辅/强调**：Orange 下 `primary` Ink `#141413`（主按钮/激活态配 Ivory 文字）、`secondary`/`button` Oat `#E8E6DC`、`accent` Clay `#D97757` 仅小面积 accent（hover `#C6613F`/focus `#C46849`/tint `#EBC9B7`）；Roxy 下 `primary` 深海军蓝 `#1E2840`（配 `#F4F6FB` 浅字）、`secondary`/`button` `#DDE3F0`、`accent` 柔和 periwinkle `#5D6BA8`（hover `#4E5C93`/focus `#56649E`/tint `#DCE2F3`）。
- **语义色**：Orange 为 `warning`/`warning_bg` `#C6613F`/`#EBC9B7`、`error`/`error_bg` `#BF4D43`/`#EBC9B7`、`success`/`success_bg` muted Olive `#788C5D`/`#BCD1CA`（绝不使用亮绿 `#3AA76D`）、`info`/`info_bg` Sky `#6A9BCC`/`#CBCADB`；Roxy 为 `#9A6A45`/`#F1DED1`、`#A84E55`/`#F2D9DC`、`#557D6E`/`#D5E5DF`、`#5878A8`/`#D8E1F2`；两套浅色均严格保持语义用途与克制填充。
- **数据/图表**：`chart_grid`（Orange `#DEDCD1` / Roxy `#DCE1EC`）、`series: [Color; 8]`（深色按感知间距排布并对 `table_row` 保持高对比；Orange 取实测 Claude 色、Roxy 取建议的蓝 `#4C6FA8`/绿 `#5C8874`/琥珀 `#A07A45`/红 `#A8545B`/紫 `#7A6CA8`/青 `#4F8996`/品红 `#9A6289`/石板 `#5A6477`，两者均对 White 行 ≥3:1 且 OKLab 间距 ≥0.05）、`state_series: [Color; 8]`、`state_bg`、`state_neutral`（Orange Mid Gray `#B0AEA5` / Roxy `#8A93A6`）、`state_label: Style`。
- **便捷 Style helper**：`ThemePalette::{surface, background_style, status_bar_style, panel_style, panel_alt_style, header_style, input_style, popup_style, table_row_style, table_alt_style, button_style, selection_row_style, scrollbar_style}`；`ThemePalette::dark()` / `orange()` / `roxy()` 也可单独取得原始调色板，`Theme::scrollbar_style()` / `ThemePalette::scrollbar_style()` 返回 `ScrollbarStyle { track = 不透明 background, thumb = scrollbar_thumb 以 0.40 透明度填充, border = Some(border) }`（Orange/Roxy 滑块基色为 muted、Dark 为 dim，叠在页面背景上更轻更淡）。Orange 映射：`background #FAF9F5`、`panel/input/popup/table_row #FFFFFF`、`status_bar/table_alt #F5F4ED`、`panel_alt/state_bg #F0EEE6`、`header/button/secondary #E8E6DC`、`selection_row/border_soft/chart_grid #DEDCD1`、`border #D1CFC5`、`text/strong/primary #141413`、`muted #5E5D59`、`dim #87867F`、`accent #D97757`/`accent_hover #C6613F`/`accent_focus #C46849`/`accent_bg #EBC9B7`、`success #788C5D`/`success_bg #BCD1CA`、`info #6A9BCC`/`info_bg #CBCADB`、`error #BF4D43`/`error_bg #EBC9B7`、`warning #C6613F`/`warning_bg #EBC9B7`；主按钮 Ink 底 + Ivory 文字，hover/focus 小面积 Clay + Ink 文字，禁用 Parchment 底 + `#5E5D59` 无压暗修饰。Roxy 映射：`background #F4F6FB`、`status_bar/state_bg #E9EDF6`、`panel/input/popup/table_row #FFFFFF`、`panel_alt #EDF0F7`、`header/button/secondary #DDE3F0`、`selection_row #C9D2E5`、`border #B9C3D6`、`border_soft #D8DEEA`、`table_alt #F4F6FB`、`text #1B2233`、`strong #121826`、`muted #4E586C`、`dim #8A93A6`、`accent #5D6BA8`/`accent_hover #4E5C93`/`accent_focus #56649E`/`accent_bg #DCE2F3`、`primary #1E2840`、`warning #9A6A45`/`warning_bg #F1DED1`、`error #A84E55`/`error_bg #F2D9DC`、`success #557D6E`/`success_bg #D5E5DF`、`info #5878A8`/`info_bg #D8E1F2`、`chart_grid #DCE1EC`、`state_neutral #8A93A6`；主按钮 `control.normal` 深海军蓝配 `#F4F6FB` 浅字，hover/focus 才用 periwinkle hover/focus + 浅字，禁用 `#EDF0F7` 底 + `#4E586C` 无压暗修饰。两套浅色所有框架样式（表格/树/下拉/弹窗/字段/tooltip/滚动条/Markdown），以及 `CodeEditorStyle::from_theme(&Theme::orange())` / `from_theme(&Theme::roxy())`，均复用各自映射。
- 可直接传给按钮、表格、确认框、tooltip、表单字段、模态遮罩与 Markdown 渲染器，也可以从预设开始修改 `theme.palette` 或单个样式字段。

### 图形控件状态与渲染

控件保持“状态 + 渲染辅助”的轻量模型，不引入保留式控件树；应用负责布局与焦点顺序，控件负责状态、鼠标/键盘交互、命中测试与单元格绘制：

```rust
use canvat::{
    ButtonState, CheckboxState, ControlStyle, MouseButton, MouseKind, ProgressOptions,
    ProgressState, RadioGroupState, Rect, SliderState, Style, SwitchState, TabsState,
};

let form = ControlStyle::new(Style::new().fg(canvat::Color::Reset))
    .hover(Style::new().reversed())
    .active(Style::new().reversed().bold())
    .focused(Style::new().bold().underline())
    .disabled(Style::new().dim());

let mut button = ButtonState::new();
let mut check = CheckboxState::new();
let mut switch = SwitchState::new();
let mut radio = RadioGroupState::new(3);        // 垂直单选组
let mut slider = SliderState::new(0.0, 100.0);  // 可设 set_step / set_value
let mut tabs = TabsState::new(["One", "Two", "Three"]);
let mut progress = ProgressState::new(100.0);   // 0..=max
```

- **按钮** `ButtonState`：`handle_mouse(rect, event)`（左键按下抬起算点击）、`handle_key(Key::Enter | Key::Char(' '))`、`set_enabled`、`set_focused`、`render(view, rect, label, &ControlStyle)`。
- **复选框 / 开关** `CheckboxState` / `SwitchState`：`is_checked` / `is_on`、`set_*`、`toggle`、鼠标点击或 `Enter`/`Space` 切换。复选框在统一的 2×1 格槽位（`CHOICE_GLYPH_WIDTH`）及 1 格间距（标签从 `CHOICE_LABEL_X` 开始）中绘制：所有视图/离屏统一用 `View::vector_with_viewbox` 绘制矢量直角方框与对勾（`stroke_rect`，无圆角），没有字符回退分支；`MultiSelectState` 弹窗勾选行复用同一路径。开关继续绘制 `[ ON ]`/`[ OFF]` + 标签。
- **单选组** `RadioGroupState`：`selected`、`select`、`move_by`、`handle_key`（方向键环绕、Home/End）、`hit`、`handle_mouse`，使用与复选框相同的 2×1 槽位：所有视图/离屏统一绘制矢量圆环和选中时的中心圆点，没有字符回退分支；`MultiSelectState` 弹窗清单也复用同一勾选图形。
- **滑块** `SliderState`：支持单击/拖拽定位、方向键/PageUp/PageDown/Home/End、`set_value` / `set_ratio` / `increment`、`value()` / `ratio()`，绘制 `━` 填充、`●` 滑块与 `─` 轨道。
- **进度条** `ProgressState` + `ProgressOptions`：`set_value` / `set_ratio`、`ratio()` / `percent()`、`render(view, rect, &ProgressOptions)`（字符格填充/轨道/居中百分比，可配置字符与样式）；像素平滑矢量进度条使用 `BarStyle::draw_progress` / `draw_progress_value`，或 `ProgressState::render_vector(view, rect, orientation, &BarStyle)`，详见上文“像素矢量条 `BarStyle`”。
- **标签页** `TabsState`：`new` / `set_tabs`、`selected` / `select` / `move_by`、`handle_key`、`hit`、`handle_mouse`、`render(view, rect, &ControlStyle)`。
- **统一状态样式** `ControlStyle`：normal / hover / active / focused / disabled，`resolve` 按 disabled → active → hover → focused → normal 顺序解析。

### 浮层、菜单、选择控件与数据表格

- **浮层栈** `LayerStack<F>`：`open(bounds, OverlaySpec::modal/popup/tooltip, restore_focus)` 按打开顺序叠放，`route_key` / `route_mouse` 只让最上层接收事件并处理 `Esc`、外部点击关闭（`OverlayPolicy` 同时可配置 resize/blur/`pass_through`/`backdrop` 策略）；`OverlayRoute::{Closed, ClosedPassThrough}` 区分“关闭并消费”与“关闭后透传同一事件”，popup/modal 保持消费、tooltip 默认透传；`on_resize` / `on_blur` 返回被关闭层及 `restore_focus`；`place_overlay` 自动上下/左右翻转并夹取到窗口；每层在绘制前应用 `policy.backdrop`：`Backdrop::None` 无遮罩、`Backdrop::Dim(alpha)` 压暗（`View::darken`，覆盖单元格、规则线与矢量图层），`Backdrop::Opaque(style)` 通过 `View::cover` 以不透明样式完全清除整个 bounds 内的单元格、规则线和矢量部分，`Backdrop::OpaqueLocal(style)`（可由 `Backdrop::local()` 从 `Opaque` 转换）只清除 `layer.rect` 内的内容、窗口其余部分保持不变；`LayerStack::paint(view, bounds, draw)`（或应用自行遍历 `layers()` 调用 `layer.policy.backdrop.apply_for_layer(view, bounds, layer.rect)`）保证模态自身内容不受影响。
- **下拉与清单** `SelectState` / `MultiSelectState`：`handle_mouse_field`、`handle_key`（输入过滤、`Up/Down/Home/End/PageUp/PageDown`、`Enter` 选择/勾选、`Esc`）、`handle_mouse_popup`、`popup_layout`（复用 `place_overlay`，靠底部自动上翻）与 `render_field` / `render_popup`；弹层每行先用行样式背景填满整行宽度（`Color::Reset` 背景回退到弹层背景）再绘制标记/复选框/文字，选中、悬停与普通行均为整行背景高亮；多选带 `summary(empty, all)` 摘要文本和 `checked_indices`。
- **菜单** `MenuState`：`MenuItem::action(label).hint(...).disabled().danger()`；级联子菜单用 `MenuItem::submenu(label, items)`（递归 owned 子项，支持任意层级；父项右侧显示 `▸` 展开箭头，禁用子菜单不可展开；`MenuItem::is_submenu` / `is_submenu_enabled` / `submenu_items` / `is_selectable`，`selectable_count` 计入启用的 action 与 submenu）；分组标题用 `MenuItem::section(label)`（别名 `heading`，不可选、键盘/typeahead/鼠标跳过、不参与 `selectable_count`，使用 `PopupStyle::section` 样式），分隔线用 `MenuItem::separator()`（整行内宽 `─` 规则，使用 `PopupStyle::separator` 样式）；选中/高亮行（键盘、鼠标 hover、danger 项）填充连续整行背景，label 与右对齐 hint 之间不再断色。`layout` 自动边缘翻转并计入分组/分隔行，同时为已展开的子菜单计算几何：子菜单相对父项右侧弹出并与父项行对齐，右侧不足翻到左侧，上下左右夹取在 bounds 内，必要时每层用独立 `ScrollState` 滚动，调用方每帧先 `layout` 再 `render`/`handle_mouse` 即可；`render` 按同一 `PopupStyle` 逐层绘制边框/高亮/箭头；`handle_key` 在活动层级操作（`Up/Down/Home/End/PageUp/PageDown`、typeahead 跳过不可用项；`Right`/`Enter`/`Space` 展开并进入子菜单，`Left` 返回父层级，`Esc` 逐层关闭子菜单最后返回 `Close` 关闭根菜单；叶子 action 返回完整 `MenuOutcome::Activate(MenuPath)`，可用 `MenuPath::{indices,root_index,leaf_index}` 与 `MenuState::item_at_path` 解析）；`handle_mouse` 命中覆盖所有已展开层级（`MenuState::contains_point`），悬停/按下/拖动子菜单项展开且不激活父项，指针从父项移入子菜单不关闭，移动到兄弟项切换/关闭旧子树，仅叶子 action 激活并关闭整条链，禁用/分隔线/section 不响应，滚轮滚动当前悬停层级。**`DropdownButton` / `DropdownOutcome`**：完整封装触发区 + 弹窗交互的可复用下拉菜单按钮（支持自定义绘制触发区），宿主提供完整触发命中矩形而不是 1×1 anchor：`layout(trigger, bounds, max_width, max_rows, placement, gap)`（或 `layout_with_anchor(trigger, anchor, ...)`）保存 `trigger_rect` / `popup_rect` 并返回弹窗矩形；`handle_mouse(event)` 负责 `Down(Left)` 打开菜单（`DropdownOutcome::Open`）、在完整触发区或与触发区重叠的弹窗上释放保持打开且不激活光标下菜单项（`Changed`，回归测试覆盖 1×1 anchor 与长菜单夹取重叠 bug；触发按下期间 `Move` 忽略，仅 `Drag(Left)` 离开触发区才记为显式拖动，限制在触发区内的抖动 `Drag` 不激活；打开后点击弹窗与触发区重叠处的可见菜单项仍优先命中菜单项并激活）、显式拖动后可在弹窗/已展开子菜单内（包括先拖离再拖回与触发区重叠的可见菜单项）释放激活（`Activate(MenuPath)`，完整根→叶路径）、拖离后释放于弹窗之外取消（`Close`，含触发区未被弹窗覆盖处）、再次点击触发区（不在可见弹窗内）或外部左键关闭、右键/中键忽略不影响上下文菜单、滚轮仅在弹窗内滚动；`handle_key(key)` 在打开时委托 `MenuState`（`Up/Down/Home/End/PageUp/PageDown/Enter/Esc`、typeahead），关闭时 `Down/Enter/Space` 打开；`menu()/menu_mut()/set_items/items/open/close/toggle_open/highlighted/scroll_offset/is_open/is_trigger_pressed/trigger_rect/popup_rect/render(view, &PopupStyle)` 暴露状态供宿主自定义触发绘制与弹窗渲染（`menu()` 还可查询 `active_level` / `active_highlighted` / `active_scroll_offset` / `level_rect` / `open_submenu_path` / `active_path` / `contains_point` / `item_at_path`）；子菜单命中使用 `MenuState::contains_point` 覆盖所有已展开层级；同时支持 `DropdownButton::new(items)` 与 `with_menu(MenuState)`。`MenuState::handle_mouse` 采用原生按下-拖动-释放语义并覆盖级联链：`Down(Left)` 进入按下态并高亮启用行但不激活（在子菜单项上同时展开子菜单）；`Move`/`Drag(Left)` 高亮/展开当前层级并关闭旧子树、移出所有已展开层级矩形时清除高亮并收起子菜单；`Up(Left)` 在启用叶子 action 上激活并关闭整条链（返回完整 `MenuOutcome::Activate(MenuPath)`），在启用子菜单上展开并保持打开，在全部层级矩形外释放关闭菜单并返回 `MenuOutcome::Close`，在不可选/禁用行释放返回 `Ignored` 且不关闭；`Esc` 逐层关闭子菜单，子菜单先关、最后才关闭根菜单。宿主应把 `rect` 内所有鼠标事件以及菜单打开期间（含由触发按钮按下后打开菜单、按下起点在菜单外）的 `Drag(Left)`/`Up(Left)` 都转发给 `MenuState::handle_mouse`；`is_pressed()` 可查询按下态，`open`/`close`/`Up` 会清除。`CommandPaletteState` 使用同样的整行选中背景；`handle_mouse` 在列表 `rect` 内支持 `ScrollUp`/`ScrollDown`（统一 3 行/格）并保持选中项可见，`input_mut()` 直接编辑后调用公开的 `refilter()` 即可重新过滤且保留输入光标/选区（`set_query` 行为不变）。`MenuBarState` 管理顶部标题点击/悬停切换，`CommandPaletteState` 组合 `TextInputState` 查询与过滤命令行。
- **表格** `TableState`：`TableColumn::new(title, width).align(...).right().min_width(...).max_width(...).sortable(...).resizable(...)`；表头列宽拖拽区为分隔线左右各 0.5 格，通过 `hit_mouse(&layout, event)` / `pointer_shape_at_mouse(&layout, event)` 使用 `MouseEvent::fx` 亚格精度，`apply_pointer_shape_mouse(ctx, &layout, event)` 直接设置光标请求（整数版 `pointer_shape_at(&layout, x, y)` / `apply_pointer_shape` 仍可用，以分隔线右侧首格近似），拖拽进行中保持 `PointerShape::ResizeHorizontal`，其余 `PointerShape::Arrow`，`cancel_drag()` / `Esc` 取消拖拽；`TableStyle::vertical_lines`（默认 `true`，总开关/表头竖线）与 `vertical_body_lines: bool`（默认 `false`，开启后在数据区也绘制竖线）、`vertical_line: Line` 通过边界规则层在表头（默认仅表头）与可见数据行绘制列/表格边缘竖线（`render_header` 画表头、`render_rows` 仅在显式开启 body 竖线时画数据区，或 `render_vertical_lines` 手动调用；不占字符格、不改列宽，Theme 用 `border_soft`）；`layout(area)` 返回 `header / body / vbar / hbar`（`reserve_scrollbars` 开启时纵向 `vbar` 照旧预留；底部 `hbar` 只在可滚列实际超出 `body_w` 时预留并绘制，列宽全部装得下时 `hbar` 为空且该行还给 `body`/`vbar`，`reserve_scrollbars(false)` 不预留；溢出判定直接由当前 `area`、列宽与 `fixed_columns` 计算，不依赖上一次 layout），`visible_rows()` 做纵向虚拟化、`visible_columns(&layout)` / `cell_rect` / `header_cell_rect` / `row_rect` / `row_span_rect`（跨可见列整行矩形，用于展开/详情子行整行文本，排除滚动条车道、含固定列与横向滚动裁剪）/ `column_rect` 给几何，`handle_mouse(area, event)` 返回 `TableEvent::{SelectCell, ActivateCell, ContextMenu, SortChanged, SortCleared, ColumnResized, HeaderClick, Scrolled}`，`handle_key` 支持 `Up/Down/PageUp/PageDown/Home/End/Left/Right/Enter/Esc`；`render_rows` 负责按可见行绘制整表格宽度的交替底色（`TableStyle::row_style` / `row_alt_style`，选中行 `selected_row_style` 覆盖条纹），`render_header` / `render_scrollbars` 负责表头（当前排序列标题追加 ` ↑` / ` ↓` 指示符）与滚动条，`set_fixed_columns(n)` 固定首列。排序默认三态循环：不排序 → 升序（`SortChanged`）→ 降序（`SortChanged`）→ 取消排序（`SortCleared`，应用据此恢复原始顺序），`set_clear_sort_on_third_click(false)` / `.clear_sort_on_third_click(false)` 可改为仅升序/降序两态，`set_sort(None)` 仍可显式清除排序；实际比较规则与数据行重排由应用负责。横向滚动按连续字符格偏移（`h_scroll()` / `h_scroll_max()` / `scroll_h_by(cells)` / `scroll_h_to(cells)`）工作，`column_rect` / `header_cell_rect` / `cell_rect` 会在视口两侧裁剪被部分遮挡的列，`ensure_col_visible` 按连续偏移把选中列滚入视口，横向滚动条 thumb 长度与拖动/滚轮都使用同一偏移比例。`MouseEvent::clicks` 为 `2` 表示双击（窗口 `WM_*DBLCLK` / 终端时间合成）。**横向滚动裁剪与文本渲染**：`cell_rect` / `column_rect` / `header_cell_rect` 返回裁剪后的可见矩形；当列宽超过视口或位于固定列边界时，直接以裁剪后的 `x/w` 对齐/截断文字会导致列开始滚动后文字钉在视口左缘、表头重新对齐到裁剪边或看似相邻列叠加。新增 `TableColumnSpan { visible: Rect, full_x: i32, full_width: u16, clip_left: u16, clip_right: u16 }`（`full_x` 可为负或位于固定列下方，`full_right()` 返回完整右边界，`clip_left + visible.w + clip_right == full_width`），由 `column_span(&layout, col)`（body 列）、`header_cell_span(&layout, col)`（表头格）与 `cell_span(&layout, row, col)`（数据单元格）查询；`column_rect` / `header_cell_rect` / `cell_rect` 分别等价于对应 span 的 `visible`。`TableColumnSpan::render_text(view, text, align, style)` / `render_text_ellipsis(..., ellipsis)` 按 `full_width` 计算对齐（Left/Center/Right），把可见首行先清为空格并保留原样式，再按 `clip_left`/`clip_right` 截断文本（宽字符跨越裁剪边界时整字跳过，不画半字），并裁剪到 `visible`（固定列边界不会覆盖固定列）；`render_text_ellipsis` 在文本超过完整列宽时把省略号放在完整列右边界（随列一起裁剪）。`TableState::render_cell_text(view, layout, row, col, text, style) -> Option<Rect>` / `render_cell_text_ellipsis(..., ellipsis) -> Option<Rect>` 直接按该列 `align` 完成上述绘制并返回可见矩形（行/列不可见返回 `None`）；`render_header` 内部也改用 `header_cell_span` + `full_width` 对齐后按左右裁剪偏移绘制标题（含排序箭头）。`render_rows` 先调用内部 `clear_glyphs` 清除可见 body + `hbar` 区域全部字符（保留已有样式）再应用行底色，因此即使复用同一 `Buffer` 逐帧重绘，滚动后也不会残留上一帧列文字；`render_cell_text` 也会清除它绘制的可见单元格行。示例 `examples/showcase.rs` 已改用 `render_cell_text_ellipsis(..., "…")`。**列宽自动适配**：宿主按应用自绘单元格（含 padding，宽字符用 `text_width`）测量每列最大内容宽度，通过 `set_column_content_width(col, width)` 或 `set_column_content_widths(iter)` 存入 `TableState`（`column_content_width(col)` 查询、`clear_column_content_width(col)` / `clear_column_content_widths()` 清除）；`auto_fit_column_width(col) -> Option<u16>` 仅计算目标宽度，`auto_fit_column(col) -> bool` / `auto_fit_columns() -> bool` 应用并返回是否有列宽变化。目标宽度取存储的内容宽度与表头标题宽度（当前排序列额外加 ` ↑`/` ↓` 的 2 格）的较大值，再夹取到该列 `min_width..=max_width`（若范围倒置以 `min_width` 为准）；列宽变化通过 `set_column_width` 同步夹取横向滚动偏移。未设置内容宽度的列按表头宽度适配。双击可调宽表头列的分隔线（`HeaderResize { col }`，即该列右侧边界）会取消拖拽并按上述规则自动适配 `col`（分隔线左侧列），仅当列宽实际变化时返回 `TableEvent::ColumnResized { col, width }`，不会开始拖拽、切换排序或改变单元格选择；单次按下/拖动仍保持原有拖拽行为。`set_columns` 会重置所有存储的内容宽度为未设置。roxy-arxml 在 `reload_table` 构建 `TableData`（列定义 + 行文本）后，按各列最大 `text_width` 调用 `set_column_content_widths` 再调用 `auto_fit_columns()` 即可；之后行数据变化时重新测量并再次调用 `auto_fit_columns()`，用户双击表头分隔线时 `TableState` 使用最近一次存储的内容宽度。
- **树形控件** `TreeState` / `TreeNode` / `TreeStyle` / `TreeLayout` / `TreeRowLayout` / `TreeHit` / `TreeEvent`：`TreeNode::new(key)` / `TreeNode::child(key, parent)` 链接父节点并可 `.has_children(true)`；`set_nodes` / `expand` / `collapse` / `toggle_expanded` / `expand_all` / `collapse_all` / `is_expanded` / `expand_all` / `collapse_all` 维护森林与懒加载展开；`visible_rows()` 返回带 `prefix`（`├─ ` / `└─ ` / `│  `）的扁平可见行，`visible_row_layouts(&layout)` 提供每行 `row_rect` / `hit_rect` / `prefix_rect` / `prefix_width` / `marker_rect` / `content_rect`；`selected_key` / `select_key` / `select_index` / `handle_key` / `handle_mouse` 支持完整导航、滚轮 3 行、整行窗格宽度命中、展开标记点击与 `TreeEvent`；`render_rows` / `render_prefixes` / `render_drop_outline` / `render_scrollbar`（及 `render_scrollbar_chars`）负责树形底图；`begin_drag` / `update_drag` / `set_drag_valid` / `end_drag` / `cancel_drag` 配合 `TreeDrag` / `TreeDrop`、自动边缘滚动与 `TreeStyle` 的拖放有效/无效样式（`View::outline` 粗线）实现通用拖放悬停。
- **文件对话框与窗口生命周期**（`window` feature，Windows）：`OpenFileDialog::new().filter(...).multiple(true).show(ctx.raw_window_handle())` 返回 `Ok(Option<Vec<PathBuf>>)`，`SaveFileDialog` 支持 `default_extension` 与 `overwrite_prompt`；`SelectFolderDialog::new().title(...).initial_dir(...).must_exist(true).show(ctx.raw_window_handle())` 选择真实文件系统文件夹（`IFileOpenDialog` + `FOS_PICKFOLDERS` / `FOS_FORCEFILESYSTEM` / `FOS_PATHMUSTEXIST`），返回 `Ok(Option<PathBuf>)`，取消返回 `None`。`Context::set_title`、`Event::CloseRequested` + `Context::cancel_close()`、`WindowConfig::{icon_path, icon_resource}`、`Event::FilesDropped(Vec<PathBuf>)` 与 `Event::Blur`。`file_dialog` 模块与上述对话框类型仅在 `window` feature + Windows 下编译导出（与既有 `OpenFileDialog` / `SaveFileDialog` 约定一致）。
- **后台唤醒**：`let wake = ctx.repaint_handle();` 可跨线程克隆；后台线程调用 `wake.request_repaint()` 后原生窗口立即收到 `Event::Wake` 并重绘，应用在 `Event::Wake` 中读取自己的结果通道即可，无需靠周期 `Tick` 轮询。

- **分栏与分隔条** `SplitState` / `SplitOrientation` / `SplitAnchor` / `SplitLayout` / `SplitEvent` / `SplitStyle`：`SplitState::horizontal(w)` / `horizontal_end(w)` / `vertical(h)` / `vertical_end(h)` 配置 `.min_size` / `.max_size` / `.min_other`；`.overlay_divider(true)`（`is_overlay_divider()` 查询）启用零厚度覆盖分隔条：`layout(area)` 让 `first` / `second` 直接无缝铺满 `area`（不占 1 格行/列，`divider` 为零厚度边界矩形），`render_divider(view, &layout, &SplitStyle)` 用 `View::hline` / `View::vline` 在边界绘制 1px 细矢量线并使用 `normal` / `hovered` / `dragging` 前景色（不写 `─`/`│` 字符、不占字符行）；覆盖分隔线本身只负责显示、不拦截鼠标，没有两侧容差命中区（已移除 `overlay_divider_hit_tolerance` / `overlay_hit_tolerance`），悬停、拖动和双击重置仅由固定右上角把手触发。`.resize_grip(true)`（默认关闭，`has_resize_grip()` 查询）为覆盖分隔条启用 2×1 格右上角把手：水平 split 固定在第一面板右上角两格 `(layout.first.right() - 2, layout.first.y, 2, 1)`（竖分隔线顶端左侧两格），垂直 split 固定在第二面板右上角两格 `(layout.second.right() - 2, layout.second.y, 2, 1)`（横分隔线右端两格）；面板为空、collapsed 或锚定面板宽不足 2 格时 `grip_rect` 返回 `None`。把手图标为固定右上角 2×1 格内的单个 `◼`（U+25FC，`char_width('◼') == 1` 普通文本仍为 1 格；仅 `render_resize_grip` 把该 2×1 位置写成 lead `'◼'` + 续格 `'\0'` 的强制宽字符对，由原生/离屏渲染器绘制为跨 2 格方块，不创建矢量层或多层图形）：背景透明（不写固定底色，保持底层页眉/单元格背景不变），仅按状态覆盖前景色和粗体，固定高对比且不依赖 `SplitStyle`（`normal` 银灰 `#CBD5E1`，`hovered` 青色 `#56CCF2` 加粗，`dragging` 琥珀色 `#FFD166` 加粗）；公开 helper `render_resize_grip(view, grip, ResizeGripState)`（及 `RESIZE_GRIP_GLYPH = '◼'`、`RESIZE_GRIP_WIDTH = 2`、`ResizeGripState::{Normal, Hovered, Dragging}`）与 `SplitState` 默认实现完全一致，供宿主自管 grip（DockLayout 槽位/列头方块）直接调用；边界规则线仍使用 `SplitStyle` 的有效前景色。`grip_rect(&layout) -> Option<Rect>` 返回 2×1 把手矩形，`hit_grip(&layout, event)` 与 `hit_divider` / `hit_divider_mouse` 在覆盖模式下命中整个 2×1 把手（两格均含任意小数坐标；关闭把手时均不命中），`handle_mouse` 支持悬停/拖动/双击重置并持续捕获拖动直到松开；`handle_mouse_low_priority(area, event, content_claimed)` 在把手内或菜单打开时忽略 `content_claimed`（显式把手与菜单优先），把手外仍保持可点击内容优先（认领时清除悬停并忽略事件），已拖动时无论是否认领都继续捕获。光标查询：`grip_pointer_shape(ctrl, shift)` 在把手悬停或拖动中时，水平 split 返回 `PointerShape::ResizeHorizontal`、垂直 split 返回 `PointerShape::ResizeVertical`（单轴不受 Ctrl/Shift 影响），未悬停/未拖动或右键菜单打开时返回 `Arrow`；通用 helper `ResizeAxes::{Horizontal, Vertical, Both}` + `pointer_shape(axes, ctrl, shift)`（或 `PointerShape::for_resize_axes`）支持四向 `PointerShape::ResizeAll`：`Both` 无修饰返回 `ResizeAll`，按 Ctrl 返回 `ResizeVertical`（锁定横向），按 Shift 返回 `ResizeHorizontal`（锁定纵向），Ctrl+Shift 同时按下时约束抵消返回 `ResizeAll`；Windows 后端将 `ResizeHorizontal` / `ResizeVertical` / `ResizeAll` 分别映射 `IDC_SIZEWE` / `IDC_SIZENS` / `IDC_SIZEALL`。可选右键菜单默认关闭：`.grip_menu(Vec<MenuItem>)` / `set_grip_menu(items)` 配置（空列表禁用；复用 `MenuState` / `MenuItem` 的分组、提示、禁用/danger、按下拖动释放选择与键盘导航），`is_grip_menu_enabled()` / `is_grip_menu_open()` / `grip_menu_state()` / `grip_menu_state_mut()` 查询或修改状态，`open_grip_menu(area)` / `close_grip_menu()` / `layout_grip_menu(area)` 控制与刷新弹窗几何（默认最大 32×8、`PopupPlacement::Below`、gap 0，可用 `.grip_menu_max_width` / `.grip_menu_max_rows` / `.grip_menu_placement` / `.grip_menu_gap` 调整），`grip_menu_rect()` 返回打开中的弹窗矩形，`render_grip_menu(view, &PopupStyle)` 在宿主内容之上绘制。右键按下把手（`Down(Right)`）打开菜单且不开始拖动；菜单打开期间鼠标事件经 `handle_mouse` / `handle_mouse_low_priority` 路由到 `MenuState`，`Esc`/点击外部关闭，左键拖动与双击重置在菜单关闭时不受影响；选中动作返回 `SplitEvent::GripMenuAction(MenuPath)`，`handle_grip_menu_key(key) -> Option<MenuPath>` 处理键盘并返回完整根→叶路径（单级菜单可用 `path.root_index()`；菜单打开时 `handle_key` 调整快捷键被忽略）；grip 菜单同样支持级联子菜单，鼠标命中覆盖所有已展开子菜单矩形。普通 1 格分隔条保留原有字符绘制与整格命中行为。`layout(area)` / `split(area)` 返回 `first / divider / second`；`handle_mouse(area, event)` 支持拖动分隔条（拖出区域直到释放仍继续）、双击重置并返回 `SplitEvent`；`handle_key` 方向键/Page/Home/End 调整；`set_collapsed` / `toggle_collapsed` 折叠展开；`size()` / `set_size()` 用于持久化偏好尺寸；`render_divider(view, &layout, &SplitStyle)` 绘制一致的 resize handle。端锚定（`*_end`）用于右侧 Inspector 与底部报告面板，窗口缩小时保留偏好尺寸并在空间恢复后还原。
- **Tooltip 状态** `TooltipState` / `TooltipStyle`：`hover(target_id, anchor, text, ticks)` 记录悬停目标（同一目标内移动不重置延迟，切换目标重新计时），`clear()` 在点击/滚动/`Esc`/失焦时立即隐藏，`sync(ticks, bounds, &mut LayerStack)` 在延迟到达后打开/更新/关闭 `OverlayKind::Tooltip` 层（自动翻转/夹取，外部点击或 resize/blur 关闭时同步清除 hover 防止重开），`OverlayPolicy::tooltip()` 默认 `pass_through = true`，因此外部按下/滚轮/拖拽关闭 tooltip 后同一事件会透传给下层/base，而点击 tooltip 本身只关闭 tooltip；`lines()` / `rect()` / `layer()` 提供布局信息，`render(view, &TooltipStyle)` 绘制背景、外框（`TooltipStyle::border` 边界规则线）与换行文本（文本固定为常规字重，`BOLD` 修饰符会被移除）；`delay_ticks` / `max_width` / `max_lines` / `gap` / `placement` 可配置。
- **表单与数值字段** `TextFieldState` / `NumericFieldState` / `FieldStyle` / `FieldLayout` / `NumericError`：`TextFieldState::new().label(...).placeholder(...).help(...)` 包装 `TextInputState`，`set_error` / `clear_error`、`set_focused` / `set_enabled`、`layout(area)` 返回标签/输入/提示行几何，`handle_mouse(area, event, ticks)` 按布局把输入框内鼠标事件（或进行中的拖选）委托给内部 `TextInputState`，`render(view, area, ticks, &FieldStyle)` 统一绘制标签、输入、help/error 行及 normal/focused/disabled/error 样式（焦点同步到内部 `TextInputState`：启用但未聚焦显示自动灰色静态光标，聚焦按 `FieldStyle::cursor` 闪烁，禁用时隐藏光标）。`NumericFieldState::new()` / `with_value(v)` 支持 `.range(min, max)` / `.min_value` / `.max_value` / `.step` / `.allow_negative` / `.allow_empty` / `.filter_input` / `.live_validate`，`parse()` / `error()` / `value()` / `is_valid()` / `validate()`、`step_up` / `step_down` / `increment`、`set_value`（范围夹取与格式化）、`insert` 过滤粘贴字符、`handle_key`（字符过滤与 `Up`/`Down` 步进）、`handle_mouse`（委托内部字段）；非法值实时高亮并在错误行显示 `NumericError` 文本。
- **确认框** `ConfirmDialog` / `DialogOutcome` / `DialogLayout` / `DialogStyle`：`ConfirmDialog::new(title, message).buttons([...]).danger(index).max_width(w)`；`size(bounds)` 计算换行后的居中弹层尺寸（配合 `OverlaySpec::modal`），`layout(rect)` 返回标题/正文/按钮矩形，`render(view, rect, &DialogStyle)` 绘制背景、边框、标题、换行消息与按钮（复用 `ButtonState`）；`handle_key(KeyEvent)` 返回 `DialogOutcome::{Ignored, Changed, Selected(i), Dismissed}`（`Esc` 关闭、`Tab`/`Shift+Tab`/方向键/`Home`/`End` 循环、`Enter`/`Space` 激活），`handle_mouse(rect, event)` 处理悬停、聚焦、按下释放激活及外部按下取消。

完整用法见 `examples/showcase.rs` 与各状态 API 的 rustdoc。

## 后端与渲染

### 原生窗口后端（`window` feature，Windows）

- **Direct2D + DirectWrite**：使用 `ID2D1HwndRenderTarget`（硬件加速，不可用时回退 WARP），不调用 GDI 绘制 API。离屏导出使用同一套 Direct2D/DirectWrite 绘制路径与 `ID2D1DCRenderTarget` 内存位图后备存储（同样不进行 GDI 绘制）。
  - 单元格背景、边界规则、半块/方块字符、盲文点：Direct2D 填充矩形/圆点；
  - 文字：DirectWrite 排版，按字体变体与颜色批量 `DrawGlyphRun` 保持字符格对齐；缺少主字体字形的字符（以及宽字符、非 BMP 字符、带下划线的单元格）按单格锚定使用缓存的 `IDWriteTextLayout` 回退，不会带动相邻文字偏离字符格；
  - 矢量图层：转换为 `ID2D1PathGeometry`，原生抗锯齿填充/描边。
- **字体**：默认主字体链 `Sarasa Fixed SC` → `SimHei` → `Consolas`（更纱黑体/黑体同时含拉丁与 CJK 字符，字符格宽高比稳定；在没有 `SimHei` 的外国 Windows 机器上回退到系统自带的 `Consolas` 等宽字体，仍保持整数像素等宽 advance）；缺失符号与 CJK 缺字继续交给 DirectWrite 系统 fallback（如 Segoe UI Symbol），不再继续显式回退到 Cascadia 等。字号会微调为整像素字符宽度，使字符格严格对齐。
  - `WindowConfig` 可配置：
    - `font_family`（`.font_family("Consolas")`）：首选主字体；不可用时按内置候选链 `Sarasa Fixed SC` → `SimHei` → `Consolas` 回退；
    - `min_size(cols, rows)`：最小整格客户区尺寸（`WM_GETMINMAXINFO` + `WM_SIZING`/`WM_SIZE` 吸附均会遵守）；
    - `borderless(bool)` / `borderless_chrome(BorderlessChrome)` / `fullscreen(bool)`：无边框窗口、无边框 chrome 模式（默认 `BorderlessChrome::Integrated` 集成模式，可选 `Standalone` 独立 1 行标题栏或 `None`）与启动时无边框全屏。无边框底层**保留原生 `WS_OVERLAPPEDWINDOW` 顶层样式**（`WS_CAPTION` / `WS_THICKFRAME` / min/max / sysmenu），通过 `WM_NCCALCSIZE` 返回 0 隐藏原生标题栏并让客户区覆盖整窗，同时调用 DWM（`DwmSetWindowAttribute(DWMWA_NCRENDERING_POLICY, DWMNCRP_ENABLED)`、Win11 `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`、`DwmExtendFrameIntoClientArea` 1px 边框扩展）保留 Windows 10/11 原生圆角、细边框、阴影、缩放边框及最小化/最大化/贴靠动画；配合自定义 `WM_NCHITTEST` 提供可靠的原生拖动/拖到屏幕顶部最大化/左右贴靠/双击标题栏最大化还原与四边四角整格缩放（最大化与全屏切为方角，最大化仍可用按钮和还原拖动，最小尺寸由 `WM_GETMINMAXINFO` 保证）；最大化时 `WM_NCCALCSIZE` 将客户区精确固定到当前显示器工作区（抵消原生最大化窗口不可见的缩放边框外扩），应用行 0、窗口按钮、底部行与任务栏完整可见，还原回到之前的正常几何与圆角；`Context::set_background_color` 只改渲染背景和缓冲清屏，不触碰窗口样式/DWM，因此切换主题/背景不会丢失圆角或阴影。**集成模式**不保留额外行（`Context::titlebar_rows() == 0`），应用 `Context`/`View` 网格与行 0 原样作为窗口顶行；右上角最右 `BORDERLESS_CONTROLS_WIDTH = 9` 格由框架覆盖最小化 / 最大化-还原（图标随 `IsZoomed` 变化）/ 关闭矢量按钮，应用通过 `Context::window_controls_rect()` / `Context::window_controls_width()`（`update`）或 `View::window_controls_rect()`（`draw`）获取预留矩形并避开布局；按钮正常态不覆盖应用自绘的单元格背景，采用控件区行 0 的单元格前景/背景色并在其上派生悬停/按下底色（关闭悬停为红色），与宿主菜单栏融为一体，点击由框架消费不透传；应用将行 0 空白区域用 `View::add_window_drag_rect(rect)`（可在当前帧多次调用）或 `View::set_window_drag_rect(rect)` 注册为标题栏拖动区（按当前帧生效；窗口按钮与边缘缩放优先，未注册的菜单标题仍为普通应用单元格可悬停/点击）。**独立模式** `BorderlessChrome::Standalone` 在应用网格上方额外保留 `BORDERLESS_TITLEBAR_ROWS = 1` 行框架标题栏（标题、底色、分隔线与三按钮）；`BorderlessChrome::None` 不绘制/命中框架按钮但保留边缘缩放。关闭走 `WM_CLOSE`（保留 `Event::CloseRequested` / `Context::cancel_close()` 未保存确认），最小化走系统最小化，最大化/还原走原生最大化状态与显示器工作区；全屏隐藏 chrome 与三按钮（`titlebar_rows() == 0`、`window_controls_rect() == None`）并让应用铺满整屏，退出全屏恢复；
    - `maximized(bool)`：启动时最大化；`placement(WindowPlacement)`：显式初始位置/整格尺寸/最大化状态；`state_path(path)`：共享 `key=value` 状态文件（与 `WindowPlacement` 同一文件，自动创建父目录；恢复位置会夹取回主显示器工作区）。除保留的几何键 `x/y/cols/rows/maximized` 外，其他键作为应用持久状态保存并保留未知键；退出时随 placement 一起写回（旧版仅几何文件与 `WindowPlacement::load/save/parse` 保持兼容）。启动前可用 `PersistedState::load(path)` 读取键（如 `theme`）并在构造/首帧前应用；运行中通过 `Context::state_value(key)` 读取、`Context::set_state_value(key, value)` 设置/更新（`remove_state_value` / `state_values` 辅助），均在同一状态文件持久化；缺失或损坏的文件会安全回退默认值而不阻止窗口打开；
    - `background(Color)`：初始窗口清屏/留白背景色（默认 `Color::Reset` 即框架默认背景）；全屏/最大化/整格尺寸与窗口像素不整除时，字符网格之外的剩余区域使用该颜色清屏。可在运行时通过 `Context::set_background_color(color)` 动态更新（例如切换 light/dark 主题），改色会使帧历史失效并强制全量清屏重绘，不会残留旧色黑条；
    - `wheel_lines_per_notch(f32)`：每标准滚轮格（120 delta）发出的滚动步数（默认 `1.0`，限制在 `0.01..=16.0`）；精确式触控板的小 delta 会先累积到整步再发出，余数保留，解决触控板滚动过快的问题。
  - CJK 字形基线与主字体基线对齐。
- **DPI 感知**：默认开启 Per-Monitor V2（`WindowConfig::dpi_aware = true`）。`font_height`（默认 14）是 96 DPI 下的逻辑像素字号，按显示器 DPI 缩放；跨显示器 DPI 变化时处理 `WM_DPICHANGED` 重建字体与格尺寸。设为 `false` 时使用原始物理像素字号。
- **整格窗口**：非最大化时客户区始终是 `cols × cell_w` 与 `rows × cell_h` 的整数倍（仅 `BorderlessChrome::Standalone` 额外加 1 行标题栏；`Integrated` 不额外占行），拖拽或程序改尺寸都会吸附到最近整格；最大化/全屏时铺满屏幕并用当前窗口背景色（`WindowConfig::background`，默认框架默认背景；或运行时 `Context::set_background_color(Color)`）填充网格之外的多余边缘像素，改色/尺寸变化触发全量清屏重绘。初始窗口会按主显示器工作区裁剪到能完整容纳的整格数。`WindowPlacement` / `state_path` 保存的仍是应用网格 `cols × rows` 与正常窗口外框位置，独立标题栏模式恢复时自动重新加上其高度；独立标题栏底色随窗口背景色自动派生，运行时切换深浅背景也会重绘。
- **增量渲染**：`App::draw` 延迟到 `WM_PAINT`，多个事件合并为一帧；渲染目标保留上一帧内容，与上一帧 `Buffer` 差分后将变化区域合并为少量脏矩形局部重绘；无变化帧跳过绘制。首帧、尺寸/DPI 变化、规则变化、遮挡暴露、设备丢失或大部分网格变化时回退全量重绘。
- **输入与窗口交互**：键盘（`WM_CHAR` / `WM_IME_CHAR` / `WM_UNICHAR` 文本输入支持当前键盘布局、IME 字符与 UTF-16 代理对；虚拟键处理功能键/方向键/控制键）、鼠标按键/移动/拖拽（单元格坐标 + 像素换算的 `x_frac`/`y_frac` 亚格优先级，用于平滑滚动条拖动）、滚轮（`WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL`，高精度小 delta 累积与可配置灵敏度，产生 `MouseKind::{ScrollUp, ScrollDown, ScrollLeft, ScrollRight}` 与 `wheel_x`/`wheel_y`）、剪贴板粘贴（`WM_PASTE` 与 `Ctrl+V` 投递 `Event::Paste(String)`）与复制（`Context::set_clipboard` 写入 `CF_UNICODETEXT`）。**IME 内联组合**：在 `WM_IME_SETCONTEXT` 中隐藏默认组合窗口，处理 `WM_IME_STARTCOMPOSITION` / `WM_IME_COMPOSITION` / `WM_IME_ENDCOMPOSITION`，读取 `GCS_COMPSTR` 投递 `Event::Composition(Some(text))` / `None`，读取 `GCS_RESULTSTR` 转为普通字符事件提交；应用用 `TextInputState::set_composition` + `render` 即可按界面字体内联绘制拼音/原始输入，原生候选列表通过 `ImmSetCompositionWindow` + `ImmSetCandidateWindow` 锚定到 `View::set_ime_position` 上报的光标格（`TextInputState::render` 自动上报组合文本末尾；滚动/折行后仍跟随）。`Context::set_cursor(PointerShape)` 可切换指针形状（Arrow / IBeam / Hand / Crosshair / Wait / ResizeHorizontal / ResizeVertical / ResizeAll / Hidden；后三者映射 `IDC_SIZEWE` / `IDC_SIZENS` / `IDC_SIZEALL`，适用于分栏分隔条、四向 2D/角落把手与表头列宽拖拽），`Context::reset_cursor()` 恢复默认箭头；`Context::set_background_color(Color)` 动态更新窗口清屏/留白背景色（全屏/最大化/非整格客户区网格外余白与 `Color::Reset` 单元格使用该色；改色触发全量重绘，`Color::Reset` 恢复框架默认背景）；`TableState::pointer_shape_at(&layout, x, y)` 在表头列宽拖拽命中区或进行中的列宽拖拽返回 `PointerShape::ResizeHorizontal`，其余返回 `PointerShape::Arrow`，`TableState::apply_pointer_shape(ctx, &layout, x, y)` 可直接写入光标请求，`TableState::cancel_drag()` / `Esc` 取消拖拽；窗口失焦时原生后端自动重置为箭头光标。`Context::set_fullscreen(bool)` 可运行时切换无边框全屏。`Ctrl+C` 作为普通 `KeyEvent` 投递给应用，不强制退出。
- 设置环境变量 `CANVAT_PROFILE=1` 可每 40 帧向 stderr 输出平均耗时统计（plan / draw / update、full / regions / skip 次数）。

### 错误类型

可失败 API（后端启动、图片加载/校验等）统一返回 `canvat::Result<T>`：

```rust
pub enum Error {
    Io(std::io::Error),
    Message(String),
}
```

`Error` 实现了 `Display` 与 `std::error::Error`。

## Feature 开关与依赖

核心库零第三方依赖；后端与图片解码均为可选 feature：

| feature | 内容 | 默认 |
| --- | --- | --- |
| `window` | Win32 原生窗口后端（`windows-sys` + `windows`：Direct2D / DirectWrite） | 开启 |
| `image` | PNG / JPEG / GIF 文件解码（`image` crate，关闭默认特性） | 关闭 |

```toml
# 只使用核心（在测试中生成 Buffer 或自定义后端）
canvat = { path = "...", default-features = false }

# 仅原生窗口
canvat = { path = "...", default-features = false, features = ["window"] }
```

## 目录结构

```
src/
  lib.rs       公共导出与 crate 文档
  color.rs     颜色（Reset / Indexed / Rgb）与 xterm-256 调色板
  style.rs     Style 与 Mods
  rect.rs      Rect、Align、Constraint、layout_h / layout_v
  buffer.rs    Buffer、Cell、View 绘制 API、宽字符处理
  text.rs      自动换行、TextSpan、WrapOptions、CJK 禁则、制表位、测量
  widgets.rs   ScrollState / ScrollAreaState / ListState 与控件状态（按钮/复选框/开关/单选/滑块/进度/标签页）
  controls.rs  SelectState / MultiSelectState / PopupStyle 可搜索下拉与多选
  menu.rs      MenuItem / MenuState / MenuBarState / CommandPaletteState
  overlay.rs   LayerStack 浮层栈、Backdrop/OverlayPolicy、place_overlay 定位
  markdown.rs  MarkdownDocument / MarkdownStyle / LinkRegion 富文本渲染
  bar.rs       像素矢量条原语 BarStyle / BarOrientation / BarSegment（进度条/滚动条/多段条）
  scrollbar.rs ScrollbarStyle 矢量滚动条绘制辅助（轨道/滑块/边框；共享 fractional-cell 几何）
  theme.rs     Theme / ThemePalette 高对比深色、Orange 暖纸面与 Roxy 冷蓝浅色预设及原始调色板
  tooltip.rs   TooltipState 延迟换行 tooltip 与 overlay 集成
  split.rs     SplitState 可拖拽分栏/分隔条
  field.rs     TextFieldState / NumericFieldState 表单与数值字段辅助
  dialog.rs    ConfirmDialog 轻量确认框辅助
  table.rs     TableState / TableColumn / TableStyle 虚拟化表格原语
  tree.rs      TreeState / TreeNode / TreeRow / TreeStyle 通用树形控件原语
  input.rs     TextInputState 文本输入/编辑状态
  editor.rs    CodeEditorState 代码编辑器状态、语言适配与渲染
  error.rs     Error / Result
  lines.rs     边界规则线 API
  vector.rs    矢量区域 API（VectorCanvas / Path / Fill / Stroke）
  big_text.rs  大字图层 API（BigTextLayer / BigTextOptions / BigTextFit）
  braille.rs   BrailleCanvas 盲文点阵画布
  image.rs     Image 与字符网格图片渲染
  app.rs       App trait、Context、Event
  file_dialog.rs 原生打开/保存文件与选择文件夹对话框（comdlg32 / IFileOpenDialog）
  window.rs    Direct2D + DirectWrite 原生窗口后端
examples/
  bloomberg.rs CANVAT PRO 彭博终端风格演示
  bilingual.rs 中英文混排演示
  input.rs     交互式文本输入与过滤列表演示
  widgets.rs   控件画廊演示（按钮/复选框/开关/单选/滑块/进度/标签页）
  showcase.rs  特性展示（覆盖分隔条/低优先级路由/下拉按钮/表格半格列宽拖拽）
  big_text.rs  大字图层演示（Fit/Stretch/CJK/背景/规则线覆盖）
  editor.rs    代码编辑器演示（语法高亮/折叠/断点/搜索/补全/签名）
  vector_bar.rs 像素矢量条演示（进度条/多段回放时间轴/纵向滑块）
assets/
  screenshot.png
  bilingual.png
  input.png
  widgets.png
  editor.png
```

## 已知限制与注意事项

- 规则线与矢量图层只在原生窗口后端/离屏 Direct2D 后端渲染；`BarStyle` 矢量条同样仅由原生窗口/离屏 Direct2D 后端渲染；内置滚动条默认使用传统矩形矢量样式，如需字符格滚动条可调用 `*_chars` 辅助，进度条可用 `ProgressState::render` 字符渲染。
- 默认 viewbox 以字符格为单位；由于字符格通常不是正方形，默认坐标空间中的“圆”会被纵向拉伸。需要屏幕比例正确的圆形/曲线时，用 `vector_with_viewbox` 传入与像素宽高比匹配的 viewbox，或使用 `fill_ellipse`。
- 矢量描边宽度 `Stroke::width` 为设备像素单位，不随 viewbox 缩放。
- `fill_char` / `fill_with` 用于单格宽字符；CJK 宽字符请使用 `print` / `print_spans` 系列（会自动占两格并清理被覆盖的半格）。`■`（U+25A0）与 `◼`（U+25FC）在普通文本中默认都是 1 格普通字形；需要 2×1 grip 方块时调用 `render_resize_grip`（或启用 `SplitState::resize_grip`）。
- `View::clear` 只重置视图内的字符层；`Buffer::clear` 清空整屏字符、规则、矢量图层与大字图层；`Buffer::fill` 用指定字符样式整体替换缓冲区（同时清空规则、矢量层与大字层）。
- `Buffer::resize` 保留重叠区域的字符与规则；矢量图层与大字图层保持绝对单元格坐标，由后端在渲染时裁剪。
- 窗口后端仅在 Windows 上可用；默认字体链为 `Sarasa Fixed SC` → `SimHei` → `Consolas`（Sarasa/SimHei 均覆盖拉丁与 CJK；缺少 SimHei 的外国 Windows 机器回退到 Consolas，缺失符号/CJK 走 DirectWrite 系统 fallback 如 Segoe UI Symbol）。
- 不提供保留式控件树/DOM；框架提供轻量控件状态与渲染辅助（按钮、复选框、开关、单选组、滑块、进度条、标签页、输入框、文本/数值字段、列表/二维滚动、可拖拽分栏、tooltip、确认框、浮层栈、下拉/多选、菜单/命令面板、虚拟化表格），布局与焦点顺序由应用组合。
- 原生文件对话框、系统图标加载、文件拖放仅原生 Windows 窗口后端支持。
- 原生窗口鼠标事件带亚格精度（`MouseEvent::x_frac` / `y_frac`），像素级平滑滚动条拖动在原生窗口后端可用。精确式触控板滚轮目前通过累积小 delta 为整步滚动并支持灵敏度配置，尚未提供亚字符平滑滚动/惯性或 `WM_POINTERWHEEL`/手势路径。
- `Backdrop::Dim(alpha)` / `View::darken` 按比例压暗 RGB 颜色（不是逐像素 alpha 混合），覆盖单元格样式、边界规则线、矢量图层与大字图层在遮罩区域内的部分（部分覆盖的图层会拆分为裁剪片段）；需要完全不透明遮盖时使用 `Backdrop::Opaque(style)` / `Backdrop::OpaqueLocal(style)` / `View::cover`，它会清除遮罩内底层 cells、规则线、矢量与大字片段并用指定样式填充，随后绘制的模态内容不受影响；`OpaqueLocal` 只覆盖弹窗自身矩形，窗口外界面保持原色。
- 代码编辑器 `CodeEditorState` 已支持多光标、可选软换行与零依赖正则搜索替换；尚未内置迷你地图或 LSP，多行编辑、语言高亮、折叠、补全、签名、诊断和断点由应用通过 `CodeLanguage` 适配。
- `App::draw` 在窗口后端可能被延迟/合并到 `WM_PAINT`，且未变化的帧可能被跳过，不应假设 `update` 后立即调用 `draw`。

## 测试与开发

```powershell
cargo test --all-features --all-targets
cargo clippy --all-targets --all-features
cargo doc --no-deps --all-features
```

测试覆盖：宽字符占格与覆盖清理、区域裁剪、文字对齐、背景与渐变、边界规则的定位/覆盖/裁剪/resize、盲文画布几何与越界裁剪、图片三种模式/alpha/适配/裁剪、可选 PNG 解码、终端增量输出与宽字符延续格、窗口整格吸附/DPI 缩放/CJK 分类、布局求解、二维滚动/分栏拖拽与重置、tooltip 延迟换行与外部关闭、表单/数值校验与步进、确认框键盘鼠标结果、浮层路由、表格/选择/菜单等。原生窗口后端的渲染、输入与增量重绘通过实际运行示例并截帧/发送窗口消息验证。

## License

MIT（见 [`LICENSE`](LICENSE)）。版本变更记录见 [`CHANGELOG.md`](CHANGELOG.md)。
