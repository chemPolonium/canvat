# canvat

[中文 README](README.md)

> **Alpha**: the public API is unstable and may change without backward compatibility. See [`AGENTS.md`](AGENTS.md).

`canvat` is a lightweight, grid-first character GUI framework inspired by TUIs. Every position and size is expressed in character cells; there are no pixel coordinates in the core. The core has zero third-party dependencies, with an optional Win32 **Direct2D + DirectWrite** window backend.

## Highlights

- **Character grid & regions**: `Buffer` holds the screen, `View` is a clipped drawing surface; `View::region(rect)` creates sub-regions with local coordinates and automatic clipping.
- **Text & CJK**: `print`, `print_spans`, `print_clipped`, `print_aligned`; CJK wide characters occupy two cells; `char_width` / `text_width` measure display widths.
- **Wrapping & measurement**: `print_wrapped` / `print_wrapped_spans` wrap CJK per character and Latin per word, with CJK kinsoku punctuation rules, styled `TextSpan`, `max_lines` and styled ellipsis truncation, `WhitespaceMode` (`Preserve` / `Collapse` / `Ignore`), configurable tab stops, and combining-mark / ZWJ cluster preservation; `wrap_text` / `wrap_text_with` / `wrap_line_count` / `wrap_line_count_with` measure without drawing.
- **Code editor**: `CodeEditorState` is a grid-first multi-line script editor with line-number/breakpoint/fold gutters, current/debug/issue lines, syntax-highlight spans, search/replace, completion popups, signature hints, undo/redo, auto-indent/auto-pair, `Ctrl+/` comment toggle, move/duplicate line, mouse click/drag/double-click selection, wheel scrolling and `reveal(line, col)`. Language behaviour is injected via `CodeLanguage` (`SimpleLanguage` includes C-like highlighting and brace folding); `CodeEditorStyle::{dark, light}` provide palettes; see `examples/editor.rs`.
- **Text input state**: `TextInputState` for single-line and multi-line editing with Unicode cluster cursor movement (CJK, combining marks, emoji ZWJ), selection and copy/cut (`selection`, `selected_text`, `select_all`, `select_range`, `copy_selection`, `cut_selection`), paste, IME composition preedit (`set_composition`, `clear_composition`, `composition`), soft wrapping (`soft_wrap(true)`), horizontal/vertical viewport scrolling, blink timing and a framework render helper (`render`, `TextInputOptions`, `CursorShape`, placeholder, password mask, `composition_style`, `InputMetrics`). `render` draws the preedit inline at the caret in the app's own font (default: text style + underline), reports the anchor cell through `View::set_ime_position(col, row)` so the native candidate window follows the preedit, and the native window backend delivers `Event::Composition(Some(text))` / `None` from `GCS_COMPSTR` while committing `GCS_RESULTSTR` as character events.
- **Interaction helpers**: `Context::set_clipboard` (window `CF_UNICODETEXT`), `Context::set_cursor(PointerShape)` / `Context::reset_cursor()` including `ResizeHorizontal` / `ResizeVertical` / `ResizeAll` (`IDC_SIZEWE` / `IDC_SIZENS` / `IDC_SIZEALL`), `ResizeAxes::{Horizontal, Vertical, Both}` + `pointer_shape(axes, ctrl, shift)` / `PointerShape::for_resize_axes` for four-way resize cursor resolution (`Both` → `ResizeAll`; Ctrl → `ResizeVertical`; Shift → `ResizeHorizontal`; Ctrl+Shift cancels back to `ResizeAll`; single-axis handles ignore modifiers), `Context::set_fullscreen(bool)`, and `Context::set_background_color(Color)` for runtime window clear/letterbox background updates (triggers a full clear/redraw; `Color::Reset` restores the framework default).
- **Styles & backgrounds**: foreground/background colors, bold/dim/italic/underline/reversed, `fill_bg`, `fill_style`, `fill_char`, `fill_with`, horizontal/vertical gradients.
- **Boundary grid rules**: `hline`, `vline`, `outline`, `grid` draw 1/2/3 px rules **on cell boundaries**, never consuming character cells.
- **Real vector regions**: `View::vector(rect)` gives a vector canvas with lines, polylines, dashed lines, polygons, rectangles, rounded rectangles, circles, ellipses and custom Bézier `Path`s, rendered natively by Direct2D path geometries.
- **Big text layers**: `View::big_text(rect, text, style, &BigTextOptions)` / `View::big_text_scaled(x, y, text, scale, style)` add grid-anchored `BigTextLayer`s covering an explicit cell rectangle (for example 2×2 or 3×3 cells per glyph) rendered at pixel resolution by DirectWrite with `BigTextFit::{Fit, Stretch}`, `Align` / `VAlign`, optional background and CJK support; the cell grid is untouched, rules draw above big text, `View::darken` / `View::cover` apply to layers, and `--dump` ignores big-text layers.
- **Pixel text layers**: `View::vector_text(x, y, text, style, &TextLayerOptions)` adds `TextLayer`s at fractional cell coordinates with an explicit device-pixel font size (default 10 px), bold, `Align` alignment, foreground color and optional background for dense chart annotations; rendered by DirectWrite without touching the character grid.
- **Pixel-vector bars**: `BarStyle` / `BarOrientation::{Horizontal, Vertical}` / `BarSegment` draw flat square vector bars through `View::vector` with fractional-cell geometry: progress meters (`draw_progress`, `draw_progress_value`, `progress_ratio`), scrollbar/drag thumbs (`draw_thumb(start, len)` in lane cells), and multi-segment bars (`draw_segments(&[BarSegment])`); optional `inset` (cross-axis) and `end_padding` (main-axis), no gradients or rounded chrome. `ScrollbarStyle` delegates to `BarStyle` and `ProgressState::render_vector` bridges progress state to vector bars; bars are vector-only (`--dump` needs character fallbacks).
- **Off-screen rendering & PNG export**: `render_buffer(&Buffer, &RenderOptions)` renders a complete `Buffer` (cells, vectors, BigText, pixel text, rules and images already drawn into cells) off-screen through the same Direct2D + DirectWrite path into an RGBA `Image`; `render_buffer_rgba` returns raw RGBA bytes; with the `image` feature, `render_buffer_png` / `save_buffer_png` and `Image::encode_png` / `Image::save_png` encode/write PNG files.
- **Images & braille**: `Image` rendered to cells in half-block, ASCII or braille modes; `BrailleCanvas` for 2×4-dot cell graphics.
- **State primitives & controls**: `WHEEL_STEP = 3` (also `ScrollState::WHEEL_STEP` / `ListState::WHEEL_STEP`) is the unified rows/columns scrolled per wheel notch; `ScrollState` and `ListState` for selection, scrolling, viewport ranges, wheel/mouse handling, hit testing and scrollbar drawing (`ScrollState::{hit, handle_wheel, handle_mouse}` for stateless popup lists; `ListState::{handle_mouse, handle_wheel, scroll_to, scroll_by}` with `ListEvent::{Scrolled, Selected, Activated}` for wheel scrolling, click selection and double-click activation); `ScrollAreaState` for 2D horizontal/vertical scrolling (`Shift+wheel`, horizontal wheel, dual scrollbar rendering/dragging, `ensure_visible`, visible ranges; `handle_mouse` wheel default 3 cells); built-in scrollbars draw traditional rectangular pixel-vector bars via `ScrollbarStyle` + `View::vector` on the native window backend (track fills the lane rectangle, thumb is a rectangle whose length is exactly proportional to viewport/content), with fractional-cell thumb geometry (`scrollbar_thumb_frac`, `v_scrollbar_thumb_frac`, `h_scrollbar_thumb_frac`) so the thumb glides smoothly at pixel resolution while content scrolls by cells, and `*_chars` character fallbacks for `--dump` output; `MouseEvent` carries `x_frac` / `y_frac` (`1/256` cell) and `fx()` / `fy()` from the window backend's pixel position so scrollbar dragging is pixel-smooth (grab offset preserved, track clicks center the thumb), plus `wheel_x` / `wheel_y` (standard wheel units, `120` per notch, positive right/up) and `wheel_notches_x()` / `wheel_notches_y()`; the window backend accumulates high-resolution precision-touchpad deltas into whole scroll steps with a configurable `WindowConfig::wheel_lines_per_notch` rate (default `1.0`) and maps horizontal wheel messages to `MouseKind::{ScrollLeft, ScrollRight}`; `ScrollAreaState::is_dragging` / `TableState::is_dragging` let callers keep forwarding `Drag`/`Up` events while the pointer leaves the widget area under mouse capture (wired in the `showcase` demo); `SplitState` resizable two-pane dividers (drag including outside the area until release, double-click reset, keyboard resize, collapse/expand, persisted preferred size, divider rendering; `.overlay_divider(true)` tiles the panes without a gap and renders a thin 1px vector boundary rule from `SplitStyle` foreground colors — the overlay rule is display-only and intercepts no mouse input; `.resize_grip(true)` (default off, queried with `has_resize_grip()`) adds the opt-in 1×1-cell top-right corner grip fixed at the first pane's top-right `(layout.first.right() - 1, layout.first.y)` for horizontal splits (one cell left of the vertical boundary's top) and the second pane's top-right `(layout.second.right() - 1, layout.second.y)` for vertical splits (right end of the horizontal boundary), returning no grip when collapsed or panes are empty; it renders a fixed framed-square icon (opaque dark backing plate, bright border and centered solid inner square drawn as real vectors via `View::vector_with_viewbox` in a 0.5×1 roughly isotropic logical viewbox, using built-in high-contrast colors independent of cell background/`SplitStyle`; normal/hovered/dragging differ in color and stroke width; plain-text/`--dump` buffers with `Buffer::set_vector_glyphs(false)` fall back to the framed-square character `▣` with explicit fixed foreground/background colors); `grip_rect(&layout) -> Option<Rect>` exposes the cell, `hit_grip(&layout, event)` / `hit_divider` / `hit_divider_mouse` hit the whole grip cell including fractional coordinates, and hover/drag/double-click reset are triggered only from the grip with active drag capture until release; `handle_mouse_low_priority(area, event, content_claimed)` ignores `content_claimed` inside the grip (or while its menu is open) so the explicit handle/menu wins over header controls, while outside the grip claimed content keeps priority and active drags still continue; `grip_pointer_shape(ctrl, shift)` returns `ResizeHorizontal` / `ResizeVertical` for hovered/dragged horizontal/vertical splits (single-axis handles ignore modifiers) and `Arrow` when inactive or while the grip menu is open, using the generic `ResizeAxes` / `pointer_shape` helpers; an optional right-click context menu — disabled by default — is configured with `.grip_menu(items: Vec<MenuItem>)` / `set_grip_menu(items)` and reuses `MenuState` / `MenuItem` semantics (sections, hints, disabled/danger items, press-drag-release, keyboard navigation), opening on `Down(Right)` over the grip without starting a drag; while open `handle_mouse` / `handle_mouse_low_priority` route events to the menu, outside clicks and `Esc` close it, actions return `SplitEvent::GripMenuAction(usize)`, `handle_grip_menu_key(key) -> Option<usize>` returns keyboard-selected indices, `render_grip_menu(view, &PopupStyle)` draws it above host content, and `layout_grip_menu(area)` / `grip_menu_rect()` / `is_grip_menu_open()` / `open_grip_menu(area)` / `close_grip_menu()` / `is_grip_menu_enabled()` / `grip_menu_state()` / `grip_menu_state_mut()` plus `grip_menu_max_width` / `grip_menu_max_rows` / `grip_menu_placement` / `grip_menu_gap` control and query it; ordinary one-cell dividers are unchanged); `TextFieldState` / `NumericFieldState` form wrappers over `TextInputState` (label, placeholder, help/error rows, disabled/focus styles, numeric filtering, min/max/step validation, live invalid highlighting); `ButtonState`, `CheckboxState`, `SwitchState`, `RadioGroupState`, `SliderState`, `ProgressState` + `ProgressOptions` and `TabsState` for hover/click/drag, keyboard editing, hit testing and cell rendering, styled uniformly with `ControlStyle` (normal / hover / active / focused / disabled). `CheckboxState` / `RadioGroupState` share a 2×1-cell glyph slot (`CHOICE_GLYPH_WIDTH`, label at `CHOICE_LABEL_X`): native/off-screen buffers draw vector rounded-square/check and ring/dot shapes, while `--dump` buffers with `Buffer::set_vector_glyphs(false)` emit Unicode `☐`/`☑` and `○`/`◉`; `MultiSelectState` popup rows reuse the same checkbox glyph. `TextInputOptions::show_cursor(bool)` can hide the cursor cell in unfocused fields.
- **Overlays, menus & selectors**: `LayerStack<F>` / `OverlaySpec` / `OverlayPolicy` manage modal, popup and tooltip z-order, topmost key/mouse routing, outside-click and `Esc` dismissal, anchor flip/clamp placement, per-layer `Backdrop::{None, Dim(f32), Opaque(Style), OpaqueLocal(Style)}` masks (`Dim` via `View::darken` covering cells/rules/vectors; `Opaque` via `View::cover` erasing underlying cells/rules/vector pieces across the whole bounds; `OpaqueLocal` / `.local()` covering only `layer.rect` while leaving surroundings untouched; modals default to full opaque) and restore-focus tokens (`on_resize` / `on_blur` / `pass_through` policies, `OverlayRoute::ClosedPassThrough`, `place_overlay`, `LayerStack::paint` applying each layer's backdrop); `TooltipState` hover-delayed wrapped tooltips integrated with the overlay layer stack (normal-weight text, a `TooltipStyle::border` boundary rule frame, and pass-through outside click/wheel/drag so the first click reaches the target row); `ConfirmDialog` lightweight modal confirm/message helper (wrapped text, arbitrary buttons, danger styling, focus cycling, `Enter`/`Space`/`Esc`/outside-press outcomes, size/layout/render helpers); `SelectState` (searchable single-select), `MultiSelectState` (searchable checklist with summary), `MenuState` / `MenuItem` (dropdowns and context menus with hints, section/group headings, separators, disabled/danger items; native-style press-drag-release selection via `handle_mouse`: `Down(Left)` arms the press without activating, `Move`/`Drag(Left)` highlight enabled rows and clear outside, `Up(Left)` over an enabled row activates once and closes, release outside dismisses with `MenuOutcome::Close`, triggers opened outside the menu rect work with forwarded `Drag`/`Up`, and `is_pressed()` queries the tracked press; highlighted rows fill one continuous full-row background across label and hint, sections/separators are non-selectable and skipped by keyboard/typeahead/mouse activation), **`DropdownButton` / `DropdownOutcome`** (complete reusable trigger + popup menu-button controller for custom-drawn triggers: host supplies the full trigger hit rect and bounds via `layout(trigger, bounds, max_width, max_rows, placement, gap)` / `layout_with_anchor`; canvat owns opening on trigger press, keeping the menu open on plain click release over the full trigger rect or a clamped popup overlapping the trigger without activating the item under the cursor (`Move` is ignored while trigger-pressed; a `Drag(Left)` counts as an explicit drag only once it leaves the full trigger rect, so trigger-confined jitter does not select), then clicking an overlapping popup item after opening activates it because visible popup hits take precedence over the trigger toggle, press-drag-release item activation (after an explicit drag leaves the trigger, dragging away and back onto any visible popup item — including an overlap with the trigger — activates on release), releasing outside the popup after an explicit drag cancels (including trigger area not covered by the popup), trigger-toggle only outside the visible popup/outside-left close, ignored right/middle clicks for host context menus, scroll inside popup, and keyboard open/navigation/Esc; exposes `menu`/`menu_mut`/`set_items`/`open`/`close`/`toggle_open`/`is_open`/`is_trigger_pressed`/`highlighted`/`scroll_offset`/`trigger_rect`/`popup_rect`/`render` and returns `DropdownOutcome::{Ignored, Open, Changed, Activate(index), Close}`), `MenuBarState` and `CommandPaletteState` (query input, filtering, keyboard navigation, `input_mut()` + public `refilter()` to re-filter without resetting the input cursor, and 3-row wheel scrolling in the result list via `handle_mouse` `ScrollUp`/`ScrollDown` keeping the selection visible).
- **Virtualized tables**: `TableState` / `TableColumn` / `TableStyle` / `TableLayout` / `TableHit` / `TableEvent` for column definitions (width/alignment/min/max/sortable/resizable), visible-row virtualization, fixed header and fixed leading columns, vertical scrolling plus continuous cell-based horizontal scrolling (`h_scroll`, `h_scroll_max`, `scroll_h_by`, `scroll_h_to`) with partial column clipping at viewport edges and scrollbars whose thumb size/movement match the same continuous offset, row/cell selection, `row_span_rect(layout, row)` for full-width cross-column detail/expanded row text (fixed + scrolled visible columns, excludes scrollbar lanes), three-state sorting (none → ascending → descending → none, with `clear_sort_on_third_click(false)` to toggle only between ascending/descending), `↑` / `↓` header sort indicators, click/double-click/right-click, 3-row vertical wheel / 3-column Shift+wheel and horizontal wheel, header column resize drag and keyboard navigation; `TableStyle::row_style` / `row_alt_style` define alternating full-width row backgrounds painted by `TableState::render_rows` (selected rows override stripes) and mirrored by `cell_style`; `TableStyle::vertical_lines` (default `true`, master/header switch), `vertical_body_lines: bool` (default `false`; set `true` to also draw body rules), and `vertical_line: Line` draw vertical column/edge rules on cell boundaries via the rule layer (`render_header` draws header rules, `render_rows` draws body rules only when `vertical_body_lines` is enabled, or call `TableState::render_vertical_lines`; Theme uses `palette.border_soft`); `TableState::pointer_shape_at_mouse` (with `hit_mouse`) returns `PointerShape::ResizeHorizontal` over resizable header column boundaries covering ±1/2 character cell around each divider line and during active column-resize drags (else `Arrow`), the integer `pointer_shape_at` approximates using the first cell right of a boundary, `apply_pointer_shape_mouse` / `apply_pointer_shape` set the context cursor request, and `cancel_drag` (or `Esc`) cancels drags; cell contents are app-drawn via `cell_rect`.
- **Tree widgets**: `TreeState` / `TreeNode` / `TreeRow` / `TreeStyle` / `TreeLayout` / `TreeRowLayout` / `TreeHit` / `TreeEvent` / `TreeDrag` / `TreeDrop` provide domain-neutral hierarchical state: stable `TreeKey` (`u64`) keys with `parent` links for arbitrary-depth forests and root rows, `has_children` for lazy expansion, expand/collapse with flattened visible rows carrying depth, sibling-last flags and box-drawing prefixes (`├─ ` / `└─ ` / `│  ` plus `▾`/`▸` disclosure markers), selection by key, 3-row wheel scrolling, keyboard navigation (`Up/Down/PgUp/PgDn/Home/End` and `Left/Right` collapse/expand or parent/first-child movement) with ensure-visible, whole-pane-width row hit testing (blank vertical space inside the pane resolves to the nearest visible row; scrollbar lane hits separately), pixel-vector scrollbars plus `render_scrollbar_chars` fallback, and first-class drag/drop hover (`begin_drag` / `update_drag` / `end_drag` / `cancel_drag`, near-edge auto-scroll, `set_drag_valid`, valid/invalid drop fill/underline styles and thick `View::outline` rules). The widget owns row backgrounds, prefixes, markers and hit regions while callers draw labels/badges/checkboxes/decorations on top via `TreeRowLayout` (`content_rect`, `prefix_rect`, `prefix_width`, `marker_rect`, `hit_rect`, `right_rect`). `Theme` includes `tree: TreeStyle`.
- **Rich text / Markdown**: `MarkdownDocument::parse` / `MarkdownStyle` / `render_markdown` render ATX headings (six styles), wrapped paragraphs reusing CJK/Latin text layout, bold, italic, inline code, `[label](destination)` links (link style plus clickable `LinkRegion`s), bullet/ordered lists, blockquotes, fenced code blocks and horizontal rules; `MarkdownLayout` reports total height and `link_at(x, y)`.
- **Theme presets**: `Theme::dark()` / `Theme::light()` provide coherent high-contrast dark and light bundles with a public `palette: ThemePalette` of domain-neutral raw tokens (app/status/panel/panel_alt/header/input/popup/table row/table alt/button/selection row backgrounds, `border` / `border_soft`, `text` / `strong` / `muted` / `dim`, semantic `accent` / `warning` / `error` / `success` / `info` with `*_bg` surfaces, `chart_grid`, eight-color `series: [Color; 8]`, `state_series: [Color; 8]`, `state_bg` / `state_neutral` / `state_label`). All framework styles (`control: ControlStyle`, `table: TableStyle`, `tree: TreeStyle`, `dialog: DialogStyle`, `tooltip: TooltipStyle`, `field: FieldStyle`, `popup: PopupStyle`, `backdrop: Backdrop`, `markdown: MarkdownStyle`) are derived from that palette, and `ThemePalette` exposes `*_style` helpers (`panel_style`, `button_style`, `table_row_style`, `selection_row_style`, ...) so application-drawn panels, buttons and charts reuse the same tokens. `Theme::dark()` / `Theme::light()` bundle all of those styles with the public raw `palette: ThemePalette`; applications choose one theme and paint their own panels, buttons, status bars, dialogs and charts with matching tokens instead of maintaining a separate hex palette.
- **Native dialogs, drag-drop, lifecycle & wakeups**: `OpenFileDialog` / `SaveFileDialog` / `SelectFolderDialog` / `FileDialogFilter` (Windows modal open/save/folder dialogs, multi-select, filters, default extension, overwrite prompt; `SelectFolderDialog` uses `IFileOpenDialog` with `FOS_PICKFOLDERS` / `FOS_FORCEFILESYSTEM` / `FOS_PATHMUSTEXIST`, default `must_exist(true)`, cancel returns `Ok(None)`); `Event::FilesDropped`; `Context::set_title`, `Event::CloseRequested` + `Context::cancel_close`, `WindowConfig::borderless(true)` (default integrated chrome overlaid on the app's own row 0 with no extra row: query `Context::window_controls_rect()` / `window_controls_width()` / `View::window_controls_rect()` for the rightmost 9-cell control area, register empty caption areas with `View::add_window_drag_rect()` / `set_window_drag_rect()`, blend controls with app row-0 background/foreground, native `WS_OVERLAPPEDWINDOW` + DWM rendering (rounded corners/shadow preserved), native caption drag/drag-to-top maximize/edge snap/double-click maximize, fullscreen hides controls; `.borderless_chrome(BorderlessChrome::{Integrated, Standalone, None})` selects modes), `WindowConfig::{maximized, placement, state_path}` with `WindowPlacement` geometry/maximized-state persistence and restore plus shared `PersistedState` app keys in the same `key=value` file (`PersistedState::load` pre-run for values like `theme`, `Context::state_value` / `set_state_value` / `remove_state_value` at runtime, saved together with placement on exit; legacy placement-only files and malformed/missing files handled gracefully), `WindowConfig::{icon_path, icon_resource}`; `Context::repaint_handle()` / `RepaintHandle::request_repaint()` (thread-safe wake + repaint as `Event::Wake`); `MouseEvent::clicks` (double-click) and mouse capture; `Event::Blur`.
- **Layout**: `Rect`, `Align`, `VAlign`, `Constraint`, `layout_h`, `layout_v`.
- **Errors**: fallible APIs return `canvat::Result<T>` with `canvat::Error::{Io, Message}`.

## Quick start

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
        view.fill_gradient_v(view.rect(), Color::hex(0x05070B), Color::hex(0x0A111F));
        view.print(2, 1, "HELLO GRID", Style::new().fg(Color::hex(0xFF9F1C)).bold());
        view.print(2, 2, "你好，字符网格！", Style::new().fg(Color::hex(0xD7DEE9)));
        let table = Rect::new(1, 4, w.saturating_sub(2), 10);
        view.grid(table, &[0, 12, 24, table.w], &[0, 1, 2, 3], Line::thin(Color::hex(0x2A3E5E)));
    }
}

fn main() -> canvat::Result<()> {
    canvat::run_window_with(MyApp, WindowConfig::new("My App", 80, 24))
}
```

## Theme palettes

`Theme::dark()` / `Theme::light()` bundle framework styles with a public raw `palette: ThemePalette`. Every framework style (`control`, `table`, `tree`, `dialog`, `tooltip`, `field`, `popup`, `backdrop`, `markdown`) is derived from the same palette, so applications can choose one theme and paint their own panels, buttons, status bars, dialogs and charts with matching tokens instead of maintaining a separate hex palette.

```rust
use canvat::{Style, Theme};

let theme = Theme::dark();
let p = theme.palette;

// Framework styles:
button.render(view, rect, "OK", &theme.control);
table.render_header(view, &layout, &theme.table);
let modal_policy = OverlayPolicy::modal().backdrop(theme.backdrop);

// Application-drawn surfaces:
view.fill_bg(panel_rect, p.panel);
view.fill_bg(status_rect, p.status_bar);
view.fill_bg(button_rect, p.button);
view.print(2, 1, "VALUES", Style::new().fg(p.strong).bg(p.panel).bold());
view.print(2, 2, "muted", Style::new().fg(p.muted).bg(p.panel));
let border = p.border;
let soft = p.border_soft;
let series = p.series[0];
let state = p.state_series[0];
```

- **Backgrounds**: `background`, `status_bar`, `panel`, `panel_alt`, `header`, `input`, `popup`, `table_row`, `table_alt`, `button`, `selection_row`.
- **Borders**: `border`, `border_soft`.
- **Text**: `text`, `strong`, `muted`, `dim`.
- **Semantic**: `accent` / `accent_bg`, `warning` / `warning_bg`, `error` / `error_bg`, `success` / `success_bg`, `info` / `info_bg`.
- **Data/chart**: `chart_grid`, `series: [Color; 8]` (perceptually spaced, high-contrast against `table_row` in both themes), `state_series: [Color; 8]`, `state_bg`, `state_neutral`, `state_label: Style`.
- **Helpers**: `ThemePalette::{surface, background_style, status_bar_style, panel_style, panel_alt_style, header_style, input_style, popup_style, table_row_style, table_alt_style, button_style, selection_row_style}`; `ThemePalette::dark()` / `ThemePalette::light()` return the raw palettes directly. Light-theme buttons use a distinct blue-gray `button` surface against pale `panel` / table rows, and danger controls, error fields and selection rows share semantic tokens.

## Tree widget

`TreeState` is a reusable, domain-neutral tree structure/navigation/drag-drop primitive. Nodes use stable `u64` (`TreeKey`) keys linked by `parent` for arbitrary nesting and multiple root rows; `has_children` supports lazy children. Business rules (filter cascading, allowed drops, cycle validation, assignments) stay in the application.

```rust
use canvat::{Key, Rect, TreeNode, TreeState, TreeStyle};

let mut tree = TreeState::new();
tree.set_nodes(vec![
    TreeNode::new(1).has_children(true),
    TreeNode::child(2, 1).has_children(true),
    TreeNode::child(3, 2),
    TreeNode::new(4),
]);
tree.expand(1);
tree.expand(2); // flattened visible rows: [1, 2, 3, 4]

let area = Rect::new(0, 2, 40, 12);
let layout = tree.layout(area); // body / vbar, sets viewport rows
let style = TreeStyle::default(); // or theme.tree

// Owned chrome: row backgrounds/stripes/selection/drop hover, prefixes,
// disclosure markers, drop outline and vector scrollbar:
// tree.render(&mut view, &layout, &style);
// Caller-drawn rows:
// for row_layout in tree.visible_row_layouts(&layout) {
//     // draw labels / right badges / checkboxes / decorations inside row_layout.content_rect
// }

let _ = tree.handle_key(Key::Down); // Up/Down/PgUp/PgDn/Home/End/Left/Right/Enter/Space/Esc
let _ = tree.hit_row(&layout, mouse.x, mouse.y); // whole-row hit across pane width
```

- **Rows & prefixes**: `rows()` / `visible_rows()` yield flattened expanded rows with `key`, `parent`, `depth`, `has_children`, `expanded`, `is_last` and `prefix` (`""` for roots, `├─ `/`└─ ` branches, `│  `/`   ` ancestor guides). `expand`, `collapse`, `toggle_expanded`, `set_expanded`, `expand_all`, `collapse_all` manage expansion; missing parents and cycles resolve safely. `set_nodes` preserves expansion and moves selection to the nearest visible ancestor when a selected descendant is hidden.
- **Selection & keys**: `selected_key`, `selected_index`, `select_key`, `select_index`, `clear_selection`, `ensure_selected_visible`. `handle_key` moves with ensure-visible and returns `TreeEvent::{Select, Activate, Expanded, Collapsed, ContextMenu, Scrolled, Cancel}`; `Left` collapses an expanded node or moves to its parent, `Right` expands a collapsed node or moves to its first visible child.
- **Layout & hit testing**: `layout(area)` gives `TreeLayout::{area, body, vbar}`; `row_rect`, `row_layout` and `visible_row_layouts` expose `row_rect`, `hit_rect` (full body width), `prefix_rect`, `prefix_width`, `marker_rect`, `content_rect` and `right_rect(width)`. `hit` returns `TreeHit::Row { index, key }` or `TreeHit::Scrollbar`; any x across the body width targets the row at y and blank space below the last row resolves to the nearest visible row. `row_height` supports multi-line rows.
- **Scrolling**: 3-row wheel step (`TreeState::WHEEL_STEP`), `scroll_offset`, `viewport_rows`, `scroll_to`, `scroll_by`, `ensure_selected_visible`; `render_scrollbar` draws the pixel-vector scrollbar and `render_scrollbar_chars` the `│`/`█` `--dump` fallback. `handle_mouse` handles wheel, row click/double-click/right-click, disclosure marker toggling and scrollbar click/drag (`is_scrollbar_dragging`).
- **Drag/drop hover**: `begin_drag(source)`, `update_drag(area, x, y)` (full-row geometry and near-top/bottom auto-scroll by one row per update), `set_drag_valid` / `update_drag_valid` for caller-determined validity, `end_drag() -> Option<TreeDrop { source, target, valid }>`, `cancel_drag()` (also via `Esc`). `row_style_for` prioritizes drop hover over selection/stripes; `drop_target_style` / `drop_target_line` return valid/invalid styles; `TreeStyle` carries `drop_valid_style` (emphasized fill/underline) + `drop_valid_line` (thick accent) and `drop_invalid_style` + `drop_invalid_line` (error outline), and `render_drop_outline` draws it through `View::outline`.

## Pixel-vector bars

`BarStyle` (re-exported from `canvat::bar`) is the reusable square vector bar primitive shared by progress meters, custom scrollbars/thumbs and multi-segment duration/replay bars. It draws through `View::vector` with flat rectangular fills only (no gradients, rounded corners or card chrome) and fractional-cell geometry, so motion and resizing are pixel-smooth on the native Direct2D and off-screen backends.

- **Orientation**: `BarOrientation::Horizontal` / `BarOrientation::Vertical` share one style and geometry implementation.
- **Style**: `BarStyle { track: Fill, fill: Fill, inset: f32, end_padding: f32 }`; `BarStyle::new(track, fill)` or `BarStyle::from_styles(track_style, fill_style)` (same `Color::Reset` / `DIM` rules as `ScrollbarStyle::from_styles`). Defaults match `ScrollbarStyle::default` (translucent blue-gray track, opaque light-blue fill). `inset` shrinks the bar on the cross axis (slim bar inside a one-cell lane) and `end_padding` leaves space at both main-axis ends. `ScrollbarStyle::bar_style()` / `From<ScrollbarStyle> for BarStyle` convert scrollbar styles.
- **Progress mode**: `draw_progress(view, rect, orientation, ratio)` clamps `ratio` to `0.0..=1.0` (non-finite → `0.0`); `draw_progress_value(view, rect, orientation, value, max)` uses `0..=max` clamping; `progress_ratio(value, max) -> f32` is the standalone helper. `ProgressState::render_vector(view, rect, orientation, &BarStyle)` renders an existing `ProgressState` through the vector bar.
- **Thumb/scrollbar mode**: `draw_thumb(view, rect, orientation, start, len)` takes fractional lane-cell `start` and `len`, clamps to the inner lane, draws only the track when `len <= 0.0`, and sanitizes non-finite values.
- **Multi-segment mode**: `draw_segments(view, rect, orientation, &[BarSegment::new(start, len, fill)])` paints any number of independently clamped segments over the track (replay markers, phase colors, playhead, etc.).
- **Relationship to existing APIs**: `ScrollbarStyle::draw_vertical` / `draw_horizontal` delegate to `BarStyle::draw_thumb`, so `ScrollState` / `ListState` / `ScrollAreaState` / `TableState` scrollbars all use this primitive while the public `ScrollbarStyle` API and behavior stay backward compatible. `ProgressState` / `ProgressOptions` remain the character-cell progress renderer (useful for `--dump` and centered percent labels); use `BarStyle` when pixel-smooth vector rendering is available.
- **Plain-text fallback**: bars are **vector-only** and ignored by `--dump`. Draw a character fallback (`ProgressState::render` or the `*_chars` scrollbar helpers) there.
- **Example**: `examples/vector_bar.rs` draws a progress meter, a replay timeline with several segments, and a vertical thumb.

## Examples

```powershell
# CANVAT PRO — Bloomberg-terminal style dashboard
cargo run --example bloomberg
cargo run --example bloomberg -- --dump

# Bilingual typesetting demo (CJK + Latin mixed layout)
cargo run --example bilingual
cargo run --example bilingual -- --dump --size=112x32

# Widget gallery (buttons, checkboxes, switch, radio, slider, progress, tabs, input)
cargo run --example widgets
cargo run --example widgets -- --dump --size=100x30

# Feature showcase (overlay SplitState dividers, low-priority content routing,
# DropdownButton with clamped popup and drag selection, TableState ±0.5 header resize)
cargo run --example showcase
cargo run --example showcase -- --dump --size=120x34

# Big-text layers (Fit / Stretch / CJK / background / rules over text)
cargo run --example big_text
cargo run --example big_text -- --dump --size=90x26

# Code editor (syntax highlighting, folding, diagnostics, search/replace, completion)
cargo run --example editor
cargo run --example editor -- --dump --size=110x32

# Off-screen Buffer → PNG export (Windows, requires window + image features)
cargo run --features image --example export_png -- export.png

# Pixel-vector bars (progress meter, replay timeline, vertical thumb)
cargo run --example vector_bar
cargo run --features image --example vector_bar -- bars.png

# Common flags: --window / --dump / --size=WxH
```

With the `window` feature enabled the examples are linked as GUI-subsystem programs on Windows: double-clicking or launching the native window from Explorer shows **no console window**. When run from a command line for `--help` or `--dump`, `canvat::attach_parent_console()` attaches to the parent console while preserving output redirection. Console-subsystem applications that call `run_window` directly also have a private console window detached and closed automatically.

- **CANVAT PRO** (`examples/bloomberg.rs`, default 120×36): watchlist, real vector chart, order book, generated globe image, news, function keys and status bar. Keys: `↑/↓`/`J/K` select, `M`/`Tab` cycle image mode, `P` pause, `Q`/`Esc` quit; clicking a watchlist row selects it.
- **Bilingual typesetting** (`examples/bilingual.rs`, default 112×32, minimum 90×26): mixed-width alignment, boundary-rule table, CJK/Latin word wrapping, term list + bilingual detail box, style samples, width examples and refresh meter. Keys: `↑/↓`/`J/K` select, `P` pause, `Q`/`Esc` quit; clicking a list row selects it.
- **Interactive input** (`examples/input.rs`, default 96×22, minimum 72×18): editable search field with Chinese/English/emoji editing, cursor blink, selection and horizontal scrolling; live filtering of a bilingual command list; keyboard/mouse navigation, scrolling and scrollbar; clipboard paste (`Ctrl+V` / `WM_PASTE`), copy/cut (`Ctrl+C`/`Ctrl+X`), pointer shape switching on hover, `F11` fullscreen and `Enter` to run the selected command. Keys: type to filter, `↑/↓`/`PageUp`/`PageDown` select, `Enter` run, `Ctrl+U` clear, `Esc` clear or quit.
- **Widget gallery** (`examples/widgets.rs`, default 100×30, minimum 84×26): buttons (enabled/disabled), checkboxes, on/off switch, vertical radio group, slider, progress bars, tabs and a text input with mouse hover/click/drag, `Tab`/`Shift+Tab` focus cycling, `Enter`/`Space` activation, arrow/`Home`/`End`/`PageUp`/`PageDown` adjustment and pointer-shape switching. Checkboxes and radios use unified 2-cell slots (vector shapes on native/off-screen, Unicode fallback in `--dump`).
- **Feature showcase** (`examples/showcase.rs`, default 120×34, minimum 86×26): zero-cell overlay `SplitState` panes with thin vector dividers and fixed 1×1-cell top-right framed-square resize grips (`overlay_divider(true).resize_grip(true)`, real vector icon with fixed high-contrast colors and `▣` dump fallback, whole-cell hit, hover/drag/double-click reset, cursor via `grip_pointer_shape`; the divider line itself is display-only), low-priority routing via `handle_mouse_low_priority` (grips and open grip menus ignore `content_claimed` and win over header controls, while outside the grip actual boundary-row `TabsState` hits, a custom-drawn `DropdownButton` trigger and buttons keep clicks/focus/cursor and active drags stay captured until release), optional right-click grip context menus backed by `MenuState` with host-handled demo actions (Reset split / Minimize / Maximize / Close), a virtualized `TableState` with three-state sorting, scrollbars and ±0.5-cell header column resize (`hit_mouse` / `pointer_shape_at_mouse`), plus a long clamped dropdown popup showing press-drag-release selection and keyboard navigation. Mouse drag divider top-right grips or table header boundaries, double-click a divider grip to reset, right-click a grip for its context menu, click tabs/button/dropdown; `R` resets layout, `Esc` closes menus or quits.
- **Big text** (`examples/big_text.rs`, default 90×26): big-text layers with explicit rectangles, `big_text_scaled` digit counter, CJK glyphs with layer background, `BigTextFit::Stretch`, and boundary rules drawn over big text. `Esc`/`Q` quits.
- **Code editor** (`examples/editor.rs`, default 110×32): grid-first `CodeEditorState` demo with line numbers, breakpoint/fold gutters, syntax highlighting, diagnostics, search/replace bar, completion popup, signature hint, auto-indent/auto-pair, line operations, undo/redo and mouse selection. `Ctrl+S` emits a save event, `Ctrl+F`/`Ctrl+H` find/replace, `F3`/`Shift+F3` match navigation, `Ctrl+Z`/`Ctrl+Y` undo/redo, `Ctrl+/` comment, `Alt+↑/↓` move line, `Shift+Alt+↓` duplicate line, `Alt+/` completions, `F9` breakpoint, `Esc` closes popups or quits.

## Backends

### Window backend (`window` feature, Windows)

- **Direct2D + DirectWrite** via `ID2D1HwndRenderTarget` (hardware acceleration with WARP fallback); no GDI drawing APIs. Off-screen export reuses the same drawing path with an `ID2D1DCRenderTarget` backed by a memory DIB (also no GDI drawing).
  - Cell backgrounds, boundary rules, block elements and braille dots are Direct2D filled rectangles/dots.
  - Text uses DirectWrite; grid-aligned glyph runs are batched by font variant and color, while individual characters missing from the primary face (plus wide, non-BMP and underlined cells) use cached `IDWriteTextLayout` fallback anchored at their own cell so surrounding text never reflows off the cell grid.
  - Vector layers become native `ID2D1PathGeometry` with anti-aliased fill/stroke.
  - Big-text layers become DirectWrite layouts scaled by a Direct2D transform into their cell rectangles (drawn after cell glyphs and before boundary rules), with CJK glyphs supplied by the primary family (Sarasa Fixed SC / SimHei) or system fallback.
  - Pixel text layers (`View::vector_text` / `TextLayerOptions`) become DirectWrite layouts at their explicit pixel size anchored at fractional cell coordinates, with optional background and alignment (drawn after big text and before boundary rules).
  - Off-screen rendering (`render_buffer`, `RenderOptions`) and PNG export (`render_buffer_png`, `save_buffer_png` with the `image` feature) use the same path without opening a window; `Image::to_rgba` / `Image::encode_png` / `Image::save_png` expose raw pixels and PNG output.
- **Fonts**:
  - Primary candidates: `Sarasa Fixed SC` → `SimHei` (both include Latin and CJK with a stable cell aspect ratio; no separate CJK fallback chain). Windows always ships `SimHei`; missing symbols use DirectWrite system fallback (for example Segoe UI Symbol) instead of further explicit primary fonts.
  - `WindowConfig` exposes `.font_family(..)`. Font size is adjusted so the primary monospace advance is an integer number of pixels, keeping text on the cell grid.
- **DPI awareness**: Per-Monitor V2 by default (`dpi_aware = true`); `font_height` is in logical pixels at 96 DPI and scales with display DPI; `WM_DPICHANGED` rebuilds formats and metrics.
- **Window options**: `.min_size(cols, rows)` (enforced via `WM_GETMINMAXINFO` and snapping), `.borderless(bool)` with `.borderless_chrome(BorderlessChrome::{Integrated, Standalone, None})` (default `Integrated`: normal native `WS_OVERLAPPEDWINDOW` + DWM non-client rendering with the caption hidden via `WM_NCCALCSIZE`, controls overlaid on app row 0 and no extra row), `.fullscreen(bool)`, `.maximized(bool)`, `.placement(WindowPlacement)` and `.state_path(path)` (one shared `key=value` file: `WindowPlacement` geometry/restore clamped to the primary work area plus application keys preserved/persisted alongside it; pre-run loading via `PersistedState::load(path)` and runtime `Context::state_value(key)` / `Context::set_state_value(key, value)`; legacy placement-only files remain compatible and missing/malformed files fall back gracefully), `.wheel_lines_per_notch(f32)` (scroll steps per 120-unit wheel notch, default `1.0`, clamped `0.01..=16.0`; precision-touchpad small deltas accumulate into whole steps with the fractional remainder preserved), `.background(Color)` (initial window clear/letterbox background for pixels outside the cell grid on fullscreen/maximized/non-integer fits; default `Color::Reset` = framework default; can be updated at runtime with `Context::set_background_color(Color)`, which triggers a full clear/redraw so exposed margins never keep stale colors).
- **Borderless chrome**: `.borderless(true)` defaults to `BorderlessChrome::Integrated`, which reserves **no** extra row (`Context::titlebar_rows() == 0`; the app `Context`/`View` grid and row `0` are the window's top row). The window keeps the native `WS_OVERLAPPEDWINDOW` top-level style (`WS_CAPTION` / `WS_THICKFRAME` / min/max / sysmenu) and DWM non-client rendering: `WM_NCCALCSIZE` returns 0 so the client covers the window and hides the native caption, while `DwmSetWindowAttribute(DWMWA_NCRENDERING_POLICY)` + Win11 `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND` + `DwmExtendFrameIntoClientArea(1px margins)` preserve native Windows 10/11 rounded corners, thin border, drop shadow and snap/minimize/maximize animations. Custom `WM_NCHITTEST` supplies caption regions (native move, drag-to-top maximize, left/right edge snapping, double-click maximize/restore, restore-drag from maximized) and edge/corner resizing with whole-cell snapping and `WM_GETMINMAXINFO` minimum size; maximized/fullscreen request square corners (`DWMWCP_DONOTROUND`). While maximized, `WM_NCCALCSIZE` pins the client rectangle to the monitor work area (compensating the maximized frame's invisible resize-border overhang) so app row 0, the window controls, the bottom row and the taskbar remain fully visible; restoring returns to the saved normal geometry and rounded native frame. `Context::set_background_color` only updates render/clear colors and never touches window style/DWM attributes, so theme/background switching keeps corners and shadow. The framework overlays vector Minimize / Maximize-Restore (glyph follows `IsZoomed`) / Close controls in the top-right `BORDERLESS_CONTROLS_WIDTH = 9` cells of app row 0; query the reserved rect with `Context::window_controls_rect()` / `window_controls_width()` (in `update`) or `View::window_controls_rect()` (in `draw`). Normal-state controls leave the app's row-0 cells intact and sample the row-0 cell background/foreground style to derive hover/pressed feedback (close hover uses a red accent), so they merge cleanly with an app menu bar; clicks are consumed before the app. Mark empty row-0 areas as caption drag regions with `View::add_window_drag_rect(rect)` (accumulates for the current frame) or `View::set_window_drag_rect(rect)`; controls and resize edges take precedence and unregistered cells remain normal interactive app cells (menus keep hover/click). Close posts `WM_CLOSE` (so `Event::CloseRequested` + `Context::cancel_close` still work), Minimize uses OS minimize, Maximize/Restore uses the native maximized state and monitor work area. `BorderlessChrome::Standalone` keeps the optional framework caption strip above the app grid (`titlebar_rows() == 1`); `BorderlessChrome::None` draws no framework controls but keeps borderless resize edges. Fullscreen hides chrome and controls (`titlebar_rows() == 0`, `window_controls_rect() == None`) and gives the app the full monitor grid; exiting fullscreen restores them.
- **Whole-cell window**: non-maximized client area is always an integer multiple of `cell_w × cell_h` (plus the standalone titlebar row when `BorderlessChrome::Standalone` is used); resizing snaps to whole cells; maximized and fullscreen windows fill the screen with whole cells, and any leftover edge pixels are cleared with the current window background color (`WindowConfig::background` / `Context::set_background_color`) instead of black. Pixel-size changes and background-color changes force a full clear/redraw. `WindowPlacement` / `state_path` continue to store application content `cols × rows` and normal outer position; standalone titlebar height is added back automatically on restore.
- **Incremental rendering**: `App::draw` is deferred to `WM_PAINT`; a retained target is diffed against the previous `Buffer` and only padded dirty rectangles are repainted; unchanged frames are skipped.
- **Input**: Unicode text via `WM_CHAR` / `WM_IME_CHAR` / `WM_UNICHAR`, function/navigation keys via virtual keys, mouse buttons/move/drag (cell coordinates plus pixel-derived `x_frac`/`y_frac` sub-cell precision for smooth scrollbar dragging), wheel (`WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` with high-resolution delta accumulation and configurable sensitivity, emitting `MouseKind::{ScrollUp, ScrollDown, ScrollLeft, ScrollRight}` with `wheel_x`/`wheel_y`), clipboard paste (`WM_PASTE` / `Ctrl+V` → `Event::Paste(String)`) and copy (`Context::set_clipboard` → `CF_UNICODETEXT`), runtime pointer shapes (`Context::set_cursor` / `Context::reset_cursor`), runtime background color (`Context::set_background_color`) and fullscreen toggle (`Context::set_fullscreen`). **Inline IME composition**: the window backend hides the default IME composition window (`WM_IME_SETCONTEXT` clears `ISC_SHOWUICOMPOSITIONWINDOW`), reads `GCS_COMPSTR` and emits `Event::Composition(Some(text))` / `None` (`WM_IME_STARTCOMPOSITION` / `WM_IME_COMPOSITION` / `WM_IME_ENDCOMPOSITION`), and commits `GCS_RESULTSTR` as normal character events. `TextInputState::set_composition` + `render` draw the raw pinyin/preedit inline at the caret in the app's own font and style, and the native candidate list stays anchored to the reported cell via `ImmSetCompositionWindow` + `ImmSetCandidateWindow` (`View::set_ime_position`; `TextInputState::render` reports the end of the preedit automatically), following the caret while editing, scrolling and soft-wrapping. `Ctrl+C` is delivered as a normal `KeyEvent`.
- Set `CANVAT_PROFILE=1` to print average frame timings every 40 frames to stderr.

## Feature flags

| feature | contents | default |
| --- | --- | --- |
| `window` | Win32 window backend (`windows-sys` + `windows`: Direct2D / DirectWrite) | yes |
| `image` | PNG / JPEG / GIF decoding and PNG encoding via `image` crate (default features off) | no |

The core library has no third-party dependencies:

```toml
canvat = { path = "...", default-features = false }
canvat = { path = "...", default-features = false, features = ["window"] }
```

## Known limitations

- Boundary rules, vector layers, big text and pixel text layers are rendered only by the native window and off-screen Direct2D backends; `--dump` shows only the character layer and ignores big-text and pixel text layers. `BarStyle` vector bars (including `ScrollbarStyle` and `ProgressState::render_vector`) are vector-only and invisible in `--dump`; draw character fallbacks there (`ProgressState::render`, `draw_scrollbar_chars`, `ScrollAreaState::render_scrollbars_chars`, `TableState::render_scrollbars_chars`, `TreeState::render_scrollbar_chars`).
- The default vector viewbox uses cell units; because cells are not square, use `vector_with_viewbox` for isotropic coordinates.
- `Stroke::width` is in device pixels and does not scale with the viewbox.
- `fill_char` / `fill_with` accept single-width characters; use `print` / `print_spans` for CJK wide characters.
- `View::clear` clears cells only; `Buffer::clear` clears cells, rules, vector layers, big-text layers and pixel text layers; `Buffer::fill` replaces the whole buffer (cells, rules, vectors, big text, pixel text).
- `Buffer::resize` keeps overlapping cells/rules; vector and big-text layers keep absolute cell coordinates and are clipped by the backend.
- The window backend is Windows-only and uses the `Sarasa Fixed SC` → `SimHei` primary chain (both cover Latin and CJK with a stable cell aspect ratio; missing symbols use DirectWrite system fallback such as Segoe UI Symbol).
- No retained widget tree/DOM: the framework provides lightweight control/state primitives and render helpers (button, checkbox, switch, radio group, slider, progress bar, tabs, text input, text/numeric fields, list/2D scroll, resizable splits, tooltip, confirm dialog, overlay layer stack, searchable select/multi-select, menus/menu bar/command palette, virtualized table, tree); the application composes layout and focus order.
- Native file dialogs, embedded/path window icons, file drop, IME inline composition, mouse capture/double-click and sub-cell mouse precision (`MouseEvent::x_frac` / `y_frac` for pixel-smooth scrollbar dragging) are native-window features. Precision-touchpad wheel input currently accumulates small deltas into whole scroll steps with configurable sensitivity; sub-cell smooth scrolling/inertia and `WM_POINTERWHEEL`/gesture paths are not implemented yet.
- `Backdrop::Dim(alpha)` / `View::darken` scale RGB colors (rather than per-pixel alpha blending) across cell styles, boundary rules, vector layers, big-text layers and pixel text layers in the masked rect (partially covered layers are split into clipped pieces); use `Backdrop::Opaque(style)` / `View::cover` to erase underlying cells, rules, vector pieces, big-text pieces and pixel text pieces and fill an opaque style before drawing the modal so modal-owned content stays at full brightness.
- The code editor (`CodeEditorState`) currently supports a single selection/cursor (no multi-cursor, soft wrap, regex search, minimap or LSP yet); language highlighting, folding, completions, signatures, diagnostics and breakpoints are supplied by the application via `CodeLanguage`.
- The window backend may defer/coalesce `App::draw` to `WM_PAINT` and skip unchanged frames.

## Development

```powershell
cargo test --all-features --all-targets
cargo clippy --all-targets --all-features
cargo doc --no-deps --all-features
```

## License

MIT — see [`LICENSE`](LICENSE).
