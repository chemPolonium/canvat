//! # canvat
//!
//! **Alpha stage:** the public API is unstable and breaking changes are
//! expected; backward compatibility is not preserved. See `AGENTS.md` in the
//! repository root for the compatibility policy.
//!
//! A tiny, grid-first character GUI framework, strongly inspired by TUIs.
//!
//! Everything on screen is a grid of character [`Cell`]s; all positions and
//! sizes are in cells, never pixels. A [`Buffer`] is the screen, a [`View`]
//! is a clipped sub-region you draw into. The core has **zero dependencies**
//! and provides:
//!
//! * **Regions** — [`View::region`] creates any `w × h` character sub-region;
//!   drawing is automatically clipped to it.
//! * **Backgrounds** — [`View::fill_bg`], [`View::fill_style`],
//!   [`View::fill_char`], [`View::fill_with`] (arbitrary per-cell backgrounds),
//!   and horizontal/vertical background gradients.
//! * **Text** — [`View::print`], [`View::print_spans`], [`View::print_clipped`],
//!   [`View::print_aligned`], plus [`View::print_wrapped`] /
//!   [`View::print_wrapped_spans`] for CJK/Latin wrapping with
//!   [`TextSpan`], [`WrapOptions`] (line limits and ellipsis) and
//!   [`wrap_text`] / [`wrap_line_count`] measurement helpers.
//! * **List/scroll state** — [`ScrollState`] and [`ListState`] for selection,
//!   viewport ranges, scrolling, mouse hit testing and scrollbar drawing, plus
//!   [`ScrollAreaState`] for horizontal/vertical 2D scrolling (`Shift+wheel`,
//!   horizontal wheel, scrollbar dragging and rendering on both axes). Built-in scrollbar
//!   rendering uses traditional rectangular pixel-vector scrollbars
//!   ([`ScrollbarStyle`], [`View::vector`]) whose thumb proportion matches
//!   viewport/content on the native window backend; the lane is cleared to the
//!   track background fill, the thumb uses the previous readable track color at
//!   40% opacity (faint translucent), and an optional themed border strokes the
//!   outer lane rectangle. Themes expose
//!   [`Theme::scrollbar_style`] / [`ThemePalette::scrollbar_style`] with
//!   `track = opaque page background`,
//!   `thumb = previous readable track color at 0.40 alpha` and
//!   `border = theme border`; `*_chars` helpers derive optional character-cell
//!   scrollbars from the same style.
//! * **Bar control** — [`BarStyle`] / [`BarOrientation`] / [`BarSegment`] draw
//!   square pixel-vector bars (track + fractional-cell fill/thumb segments)
//!   through [`View::vector`]: horizontal or vertical progress meters
//!   (`draw_progress`, `draw_progress_value`, [`progress_ratio`]),
//!   scrollbar-style thumbs (`draw_thumb`) and multi-segment bars
//!   (`draw_segments`), with optional cross-axis `inset` and main-axis
//!   `end_padding`. [`ScrollbarStyle`] shares the same fractional-cell geometry
//!   and additionally supports a lane outline and cell clearing. Bars are
//!   vector-only; use character-cell helpers such as
//!   `ScrollState::draw_scrollbar_chars` or [`ProgressState::render`] when
//!   character-grid rendering is desired.
//! * **Controls** — [`ControlStyle`] (normal / hover / active / focused /
//!   disabled) plus [`ButtonState`], [`CheckboxState`], [`SwitchState`],
//!   [`RadioGroupState`], [`SliderState`], [`ProgressState`] /
//!   [`ProgressOptions`] and [`TabsState`]: stateful controls with mouse
//!   hover/click/drag and keyboard handling, hit testing and grid rendering
//!   helpers (no retained widget tree). [`ProgressState::render_vector`] draws
//!   a progress state with a [`BarStyle`] vector bar.
//! * **Splits & tooltips** — [`SplitState`] resizable two-pane dividers with
//!   drag, double-click reset, keyboard resizing, collapse/expand and
//!   zero-cell `.overlay_divider(true)` thin vector separators; the overlay
//!   rule is display-only and `.resize_grip(true)` adds an opt-in 3×1-cell
//!   top-right corner grip strip (first pane for horizontal splits, second
//!   pane for vertical splits; slightly contrasting backing background, spaces
//!   in the left/right cells, and a normal single-cell `■` U+25A0 in the
//!   center with a high-contrast foreground) as its exclusive mouse handle, and
//!   [`render_resize_grip`] / [`ResizeGripState`] expose the same grip drawing
//!   for custom host-managed grips,
//!   with [`SplitState::grip_pointer_shape`] / [`pointer_shape`] /
//!   [`ResizeAxes`] cursor helpers and an optional `MenuState`-backed
//!   right-click context menu (`.grip_menu(...)`);
//!   [`TooltipState`] hover-delayed, wrapped tooltips placed on the overlay
//!   layer stack.
//! * **Form fields & dialogs** — [`TextFieldState`] /
//!   [`NumericFieldState`] label/help/error/disabled/focus wrappers over
//!   `TextInputState` (numeric filtering, bounds, steps and live validation);
//!   [`ConfirmDialog`] lightweight modal confirm/message helper with focus
//!   cycling, danger buttons and size/layout/render helpers.
//! * **Rich text / Markdown & themes** — [`MarkdownDocument`] /
//!   [`MarkdownStyle`] / [`render_markdown`] render headings, links, bold,
//!   italic, inline/fenced code, quotes, lists and horizontal rules with link
//!   hit rectangles ([`MarkdownLayout`] / [`LinkRegion`]); [`Theme`] provides
//!   high-contrast dark, Orange (Claude/Anthropic warm paper) and Roxy
//!   (restrained periwinkle-blue) light presets including control, table,
//!   tree, dialog,
//!   tooltip, field, popup, backdrop and markdown styles, all derived from its
//!   public [`ThemePalette`] raw tokens (backgrounds, panels, borders, text,
//!   semantic colors, chart grid, eight-color data/state series) so
//!   application-drawn panels, buttons and charts reuse the same colors;
//!   [`CodeEditorStyle::from_theme`] / [`SyntaxStyles::from_theme`] derive the
//!   code editor's complete styling from the same palette.
//! * **Overlays, menus & selectors** — [`LayerStack`] / [`OverlaySpec`] /
//!   [`OverlayPolicy`] for modal/popup/tooltip z-order, topmost routing,
//!   outside-click/Esc dismissal, anchor flip/clamp, per-layer backdrops
//!   ([`Backdrop`] none/dim/opaque/full or layer-local opaque,
//!   [`View::cover`]) and focus restoration;
//!   [`SelectState`] / [`MultiSelectState`] searchable
//!   dropdown/checklist; [`MenuState`] / [`MenuItem`] (native-style
//!   press/drag/release selection with `is_pressed`, release outside
//!   dismissal, trigger-opened drag capture and arbitrary-depth cascading
//!   submenus via [`MenuItem::submenu`]: arrows, right/left flip + bounds
//!   clamping, per-level scrolling and full root→leaf [`MenuPath`] results),
//!   [`DropdownButton`] / [`DropdownOutcome`] (complete reusable trigger +
//!   popup menu-button interaction with full trigger-hit rect, plain-click
//!   release keep-open, nested press-drag-release item selection including
//!   drag-away/back-to-item and outside-cancel), [`MenuBarState`] and
//!   [`CommandPaletteState`].
//! * **Virtualized tables** — [`TableState`] / [`TableColumn`] /
//!   [`TableColumnSpan`] / [`TableStyle`] for column geometry, fixed
//!   header/leading columns, continuous cell-based horizontal scrolling and
//!   vertical scrollbars, three-state sorting (`SortChanged` / `SortCleared`,
//!   configurable via `clear_sort_on_third_click`) with `↑` / `↓` header
//!   indicators, selection/sorting, hit-testing and mouse/keyboard events
//!   while the application draws cell contents. [`TableStyle::row_style`] /
//!   [`TableStyle::row_alt_style`] define alternating full-width row stripes
//!   painted by [`TableState::render_rows`] (selected rows override stripes),
//!   [`TableState::cell_style`] applies the same backgrounds per cell, and
//!   [`TableState::cell_span`] / [`TableState::render_cell_text`] provide
//!   clipping-aware full-width geometry and aligned/clipped text rendering
//!   (fixed columns, partial columns and optional ellipsis).
//! * **Generic tree widgets** — [`TreeState`] / [`TreeNode`] / [`TreeRow`] /
//!   [`TreeStyle`] / [`TreeLayout`] / [`TreeRowLayout`] / [`TreeHit`] /
//!   [`TreeEvent`] flatten arbitrary-depth parent-linked nodes (stable
//!   [`TreeKey`]s, root rows, `has_children`, expand/collapse) into visible
//!   rows with depths and box-drawing prefixes (`├─ ` / `└─ ` / `│  `), with
//!   selection, 3-row wheel scrolling, keyboard navigation
//!   (`Up/Down/PgUp/PgDn/Home/End/Left/Right`), whole-pane-row hit testing,
//!   vector/character scrollbars and first-class drag/drop hover
//!   (`begin_drag` / `update_drag` / `end_drag` / `cancel_drag`, auto-scroll
//!   near pane edges, valid/invalid drop fill and thick `View::outline`
//!   styles). Row labels/badges/decorations remain caller-drawn through
//!   [`TreeRowLayout`] geometry.
//! * **Dialogs, drag-drop & lifecycle** — `OpenFileDialog` /
//!   `SaveFileDialog` / `SelectFolderDialog` (Windows shell folder picker via
//!   `FOS_PICKFOLDERS`) on the native Windows backend,
//!   [`Event::FilesDropped`],
//!   dynamic titles (`Context::set_title`), close interception
//!   (`Event::CloseRequested` + `Context::cancel_close`), borderless windows
//!   (`WindowConfig::borderless(true)` defaults to integrated chrome overlaid
//!   on the app's own row 0 with no extra reserved row: query
//!   [`Context::window_controls_rect`] / [`View::window_controls_rect`],
//!   register draggable empty regions with [`View::add_window_drag_rect`] /
//!   [`View::set_window_drag_rect`], while Minimize / Maximize-Restore /
//!   Close vector controls blend with app row-0 styling; the window keeps the
//!   native `WS_OVERLAPPEDWINDOW` style plus DWM non-client rendering
//!   (`DWMWA_NCRENDERING_POLICY`, Win11 `DWMWA_WINDOW_CORNER_PREFERENCE`,
//!   `DwmExtendFrameIntoClientArea`) so shadow/rounded corners stay native
//!   while native caption drag supplies drag-to-top maximize / edge snap /
//!   double-click maximize; standalone strip and none modes available via
//!   [`BorderlessChrome`]), window icons,
//!   startup maximized / geometry persistence ([`WindowPlacement`],
//!   `WindowConfig::{maximized, placement, state_path}`) sharing one
//!   `key=value` state file with application keys ([`PersistedState`] for
//!   pre-run loading, [`Context::state_value`] / `set_state_value` at
//!   runtime, saved with placement on exit), high-resolution
//!   wheel accumulation (`WindowConfig::wheel_lines_per_notch`, horizontal
//!   [`MouseKind::ScrollLeft`] / [`MouseKind::ScrollRight`],
//!   [`MouseEvent::wheel_x`] / [`MouseEvent::wheel_y`]),
//!   thread-safe wake/repaint handles ([`RepaintHandle`] / [`Event::Wake`]) and
//!   double-click click counts (`MouseEvent::clicks`).
//! * **Text input state** — [`TextInputState`] for single-line and multi-line
//!   editing with Unicode clusters (CJK, combining marks, ZWJ sequences),
//!   selection, copy/cut, cursor movement, IME composition preedit, soft
//!   wrapping, viewport scrolling, blink timing, focus state
//!   ([`TextInputState::set_focused`] / [`TextInputState::is_focused`] /
//!   builder `focused(bool)`: focused inputs use the configured blinking
//!   cursor; unfocused inputs automatically draw a static muted/gray cursor,
//!   overridable with [`TextInputOptions::unfocused_cursor_style`]; explicit
//!   `show_cursor(false)` hides it), mouse selection
//!   ([`TextInputState::handle_mouse`], [`TextInputState::last_rect`],
//!   [`TextInputState::index_at_point`]: click/drag/double-click word
//!   selection with safe outside clamping) and a render helper
//!   ([`TextInputOptions`], [`CursorShape`], [`InputMetrics`]); the render
//!   helper draws preedit inline at the caret and reports its anchor via
//!   [`View::set_ime_position`] so IME candidate windows follow it.
//! * **Reusable completion popup** — [`CompletionPopupState`] /
//!   [`CompletionPopupStyle`] / [`CompletionPopupLayout`] /
//!   [`CompletionOutcome`] provide an IDE-style single-line completion popup
//!   independent of the code editor (for `TextInputState`, command palettes
//!   and custom pickers): caller-owned filtering/candidates, selected index and
//!   scroll window, adaptive anchored layout clamped to bounds, border/
//!   background/selected-row rendering (with a readable `selected_detail`
//!   style for detail text on the selected row), Up/Down/PageUp/PageDown/Enter/
//!   Tab/Esc keys and mouse hover/click/wheel handling.
//! * **Code editor** — [`CodeEditorState`] is a grid-first script editor with
//!   line numbers/gutters, breakpoints, diagnostics/debug lines, folding,
//!   syntax highlighting spans, search/replace, completion popups, signature
//!   hints, undo/redo, line operations, auto-indent/auto-pair, mouse
//!   selection and `reveal(line, col)`. Language behaviour is injected via
//!   [`CodeLanguage`]; [`SimpleLanguage`] covers C-like scripts with comments,
//!   strings, numbers, keywords, function calls and brace folding.
//! * **Excel-style grid lines** — [`View::hline`], [`View::vline`],
//!   [`View::outline`], [`View::grid`]. Rules live on **cell boundaries**
//!   (between characters), never inside cells and never consuming a cell, and
//!   have a color + [`LineWeight`]. The native window backend draws them as
//!   thin pixel lines between characters.
//! * **Real vector graphics regions** — [`View::vector`] /
//!   [`View::vector_with_viewbox`] create a [`VectorCanvas`] anchored to an
//!   exact integer rectangle of character cells. Inside it you draw real
//!   vector graphics ([`Path`] lines, quadratic/cubic Bézier curves,
//!   polygons, rectangles, rounded rectangles, circles, ellipses;
//!   [`Fill`] / [`Stroke`] with alpha) that the Direct2D window backend turns
//!   into native path geometries rendered with hardware anti-aliasing — not
//!   with cell glyphs. Layers are drawn between cell backgrounds and cell
//!   glyphs, so cell text can be printed on top.
//! * **Big text layers** — [`View::big_text`] / [`View::big_text_scaled`]
//!   create grid-anchored [`BigTextLayer`]s covering an explicit cell
//!   rectangle (for example 2×2 or 3×3 cells per glyph) rendered at pixel
//!   resolution by DirectWrite with [`BigTextOptions`] (alignment,
//!   [`BigTextFit::Fit`] / [`BigTextFit::Stretch`], optional background);
//!   the cell grid is untouched.
//! * **Pixel text layers** — [`View::vector_text`] adds [`TextLayer`]s at
//!   fractional cell coordinates with an explicit pixel font size
//!   ([`TextLayerOptions`]: size, bold, alignment, optional background) for
//!   dense chart annotations such as Y-axis ticks; rendered by DirectWrite
//!   without touching the character grid.
//! * **Braille dot canvas** — [`BrailleCanvas`]: 2×4 dots per cell, lines,
//!   polylines, rectangles, circles, polygons (outline + fill). A cell-level
//!   helper; prefer [`View::vector`] for true pixel vector output.
//! * **Images** — [`Image`] rendered into a region with [`View::image`] using
//!   half-block, colored ASCII or braille thresholds; alpha blending + fit
//!   modes (`Contain` / `Cover` / `Stretch`). With the optional `image`
//!   feature, [`Image::encode_png`] / [`Image::save_png`] encode PNG files
//!   and [`Image::open`] / [`Image::decode`] read PNG / JPEG / GIF.
//! * **Off-screen rendering & PNG export** — [`render_buffer`] renders any
//!   [`Buffer`] (cells, vectors, big text, pixel text, rules and embedded
//!   images) off-screen with Direct2D + DirectWrite into an [`Image`] using
//!   [`RenderOptions`] (font family/height, DPI, background);
//!   [`render_buffer_rgba`] returns raw RGBA bytes and (with the `image`
//!   feature) [`render_buffer_png`] / [`save_buffer_png`] export PNG files
//!   without opening a window.
//! * **Layout** — [`layout_h`] / [`layout_v`] with [`Constraint`]s.
//! * **Runtime** — the [`App`] trait, backend-independent [`Event`]s, and a
//!   native Win32 **Direct2D + DirectWrite** window backend ([`run_window`],
//!   feature `window`). The window backend coalesces `App::draw` into
//!   `WM_PAINT` and repaints only dirty rectangles on a retained Direct2D
//!   target (skipping unchanged frames).
//! * **Errors** — fallible APIs (backend startup, image loading/validation)
//!   return [`Result<T>`] with the unified [`Error`] type (`Io` or `Message`).
//!
//! The native window backend is configured with [`WindowConfig`], including
//! font family/height and DPI behavior. GUI-subsystem binaries that also
//! support CLI output such as `--help` can call
//! [`attach_parent_console`] at startup; [`run_window`] also closes a console
//! window owned solely by the process so it does not pop up over the GUI.
//!
//! ## Core concepts
//!
//! canvat follows a **state + render helper** model: the library owns editing,
//! scrolling, selection, focus and geometry state plus plain rendering helpers,
//! while the application owns layout, focus routing and the frame loop. There
//! is no retained widget tree and no hidden global state.
//!
//! * **Cells, buffers and views** — a [`Buffer`] is the screen (a grid of
//!   [`Cell`]s with style, rules, vectors, big text, text layers and images);
//!   a [`View`] is a clipped window into it. All coordinates and sizes are
//!   character cells, never pixels. See [`buffer`].
//! * **Text and wrapping** — [`View::print`] handles overlay styles and wide
//!   CJK glyphs; [`View::print_wrapped`] and [`wrap_text`] wrap CJK/Latin text
//!   with kinsoku rules, [`TextSpan`] and ellipsis limits. See [`text`].
//! * **Boundaries vs cells** — grid rules ([`View::hline`], [`View::vline`],
//!   [`View::outline`], [`View::grid`]) live on cell boundaries and never
//!   consume a character cell. See [`lines`].
//! * **Vectors and rich layers** — [`View::vector`] creates real pixel-vector
//!   layers (paths, lines, circles, fills/strokes) anchored to cells;
//!   [`View::big_text`] and [`View::vector_text`] add pixel-rendered text
//!   layers without touching the grid. See [`vector`], [`big_text`],
//!   [`text_layer`].
//! * **Stateful widgets** — controls, lists, tables, trees, split panes,
//!   menus, overlays, text inputs and fields each expose `handle_key` /
//!   `handle_mouse` / `render`-style methods. See [`widgets`], [`controls`],
//!   [`menu`], [`table`], [`tree`], [`split`], [`overlay`], [`tooltip`],
//!   [`dialog`], [`input`], [`field`], [`completion`] and [`editor`].
//! * **Themes** — [`Theme::dark`], [`Theme::orange`] and [`Theme::roxy`]
//!   bundle matching control/table/tree/dialog/tooltip/field/popup/markdown
//!   styles and expose raw [`ThemePalette`] tokens, editor derivations and
//!   [`Theme::scrollbar_style`] for custom-drawn chrome. See [`theme`].
//! * **Runtime** — implement [`App`] and run [`run_window_with`] on Windows
//!   (feature `window`), or use the same buffer/state APIs headlessly. See
//!   [`app`] and [`window`].
//!
//! ## Module map
//!
//! * **Drawing & data**: [`buffer`], [`text`], [`lines`], [`vector`],
//!   [`big_text`], [`text_layer`], [`image`], [`braille`], [`bar`],
//!   [`scrollbar`], [`markdown`]
//! * **Widgets & interaction**: [`widgets`], [`controls`], [`menu`],
//!   [`split`], [`overlay`], [`tooltip`], [`dialog`], [`table`], [`tree`],
//!   [`input`], [`field`], [`completion`], [`editor`]
//! * **Styling & theme**: [`theme`], [`style`], [`color`], [`rect`]
//! * **Runtime & platform**: [`app`], [`window`] (feature `window`),
//!   [`error`]
//!
//! ## Testing & off-screen rendering
//!
//! State and render helpers write into a [`Buffer`] through a [`View`], so
//! behavior can be asserted directly on [`Buffer::cell`] values, boundary rules
//! ([`Buffer::horizontal_rule`] / [`Buffer::vertical_rule`]) and vector layers
//! ([`Buffer::vectors`]). With the `window` feature, [`render_buffer`] and
//! [`RenderOptions`] run the same Direct2D + DirectWrite drawing path
//! off-screen (and [`save_buffer_png`] with `image`) for snapshots and visual
//! regression checks without opening a window.
//!
//! ## Quick start
//!
//! ```
//! use canvat::{Align, Buffer, Color, Line, Rect, Style};
//!
//! let mut buf = Buffer::new(30, 8);
//! {
//!     let mut v = buf.view();
//!     v.fill_bg(v.rect(), Color::hex(0x0B0E14));
//!     let table = Rect::new(1, 1, 28, 6);
//!     // Boundary rules: outer border + two column separators + every row.
//!     v.grid(table, &[0, 10, 20, 28], &[0, 1, 2, 3, 4, 5, 6], Line::thin(Color::hex(0x2E3A50)));
//!     v.print(2, 2, "SPX", Style::new().fg(Color::hex(0xF5A623)).bold());
//!     v.print_aligned(12, 2, 6, "6,832.18", Align::Right, Style::new().fg(Color::hex(0x3DD68C)));
//! }
//! assert_eq!(buf.cell(2, 2).ch, 'S');
//! // The rule sits on a boundary, not in a cell.
//! assert!(buf.horizontal_rule(2, 1).is_some());
//! ```
//!
//! ## Minimal native window
//!
//! Enable the default `window` feature (Windows) and implement [`App`]. The
//! backend supplies a whole-cell [`Context`] grid and a fresh [`View`] for each
//! frame; all state and event handling stay in the application.
//!
//! ```no_run
//! use canvat::{App, Color, Context, Event, Key, Style, View, WindowConfig, run_window_with};
//!
//! struct Demo {
//!     ticks: u64,
//! }
//!
//! impl App for Demo {
//!     fn update(&mut self, ctx: &mut Context, event: Event) {
//!         match event {
//!             Event::Tick => {
//!                 self.ticks += 1;
//!                 ctx.repaint_handle().request_repaint();
//!             }
//!             Event::Key(key) if key.key == Key::Esc => ctx.quit(),
//!             _ => {}
//!         }
//!     }
//!
//!     fn draw(&mut self, view: &mut View<'_>) {
//!         view.fill_bg(view.rect(), Color::hex(0x0B0E14));
//!         view.print(
//!             1,
//!             0,
//!             &format!("Hello, canvat! ticks={}", self.ticks),
//!             Style::new().fg(Color::hex(0x3DD68C)).bold(),
//!         );
//!     }
//! }
//!
//! // In main():
//! // run_window_with(Demo { ticks: 0 }, WindowConfig::new("Demo", 60, 16))?;
//! ```
//!
//! ## Feature flags
//!
//! * `window` (default) — native Win32 Direct2D + DirectWrite window backend,
//!   off-screen rendering, dialogs and Windows integration. The cross-platform
//!   core and all buffer/state/widget primitives compile without it; on
//!   non-Windows targets the Windows-only modules are compiled out.
//!   Use `default-features = false` for a zero-dependency core.
//! * `image` — PNG / JPEG / GIF decoding and PNG encoding for [`Image`] via the
//!   optional `image` crate. Procedural/raw RGBA [`Image`]s always work.
//!
//! ## Examples
//!
//! The repository ships runnable demos: `showcase` (tables, splits, overlays,
//! themes), `widgets` (controls + focus), `input` (text input, CJK and IME),
//! `editor` (code editor), `bloomberg` (dense market dashboard), `bilingual`
//! (CJK/Latin typesetting), `vector_bar` and `export_png` (off-screen PNG
//! export). Run one with `cargo run --example showcase`.

#![warn(missing_docs)]

pub mod vector;

pub mod app;
pub mod bar;
pub mod big_text;
pub mod braille;
pub mod buffer;
pub mod color;
pub mod completion;
pub mod controls;
pub mod dialog;
pub mod editor;
pub mod error;
pub mod field;
pub mod image;
pub mod input;
pub mod lines;
pub mod markdown;
pub mod menu;
pub mod overlay;
pub mod rect;
pub mod scrollbar;
pub mod split;
pub mod style;
pub mod table;
pub mod text;
pub mod text_layer;
pub mod theme;
pub mod tooltip;
pub mod tree;
pub mod widgets;

#[cfg(all(feature = "window", windows))]
pub mod file_dialog;
#[cfg(all(feature = "window", windows))]
pub mod window;

pub use app::{
    App, Context, Event, Key, KeyEvent, MouseButton, MouseEvent, MouseKind, PointerShape,
    RepaintHandle, ResizeAxes, attach_parent_console, pointer_shape,
};
pub use bar::{BarOrientation, BarSegment, BarStyle, progress_ratio};
pub use big_text::{BigTextFit, BigTextLayer, BigTextOptions};
pub use braille::BrailleCanvas;
pub use buffer::{Buffer, Cell, View, char_width, text_width};
pub use color::Color;
pub use completion::{
    COMPLETION_MAX_ROWS, COMPLETION_MIN_WIDTH, CompletionOutcome, CompletionPopupLayout,
    CompletionPopupState, CompletionPopupStyle,
};
pub use controls::{MultiSelectState, PopupStyle, SelectPopupLayout, SelectState};
pub use dialog::{ConfirmDialog, DialogLayout, DialogOutcome, DialogStyle};
pub use editor::{
    CodeEditorOptions, CodeEditorState, CodeEditorStyle, CodeLanguage, CommentTokens,
    CompletionContext, CompletionItem, CompletionResult, Diagnostic, DiagnosticSeverity,
    EditorCursor, EditorEvent, EditorMetrics, EditorOutcome, LineCol, NewlineEdit, OutlineItem,
    OutlineKind, SearchMatch, SearchOptions, SignatureContext, SignatureHelp, SimpleLanguage,
    Snippet, SyntaxKind, SyntaxSpan, SyntaxStyles, brace_fold_range,
};
pub use error::{Error, Result};
pub use field::{FieldLayout, FieldStyle, NumericError, NumericFieldState, TextFieldState};
pub use image::{Image, ImageFit, ImageMode, ImageOptions};
pub use input::{CursorShape, InputMetrics, TextInputOptions, TextInputState};
pub use lines::{Line, LineWeight};
pub use markdown::{LinkRegion, MarkdownDocument, MarkdownLayout, MarkdownStyle, render_markdown};
pub use menu::{
    CommandItem, CommandPaletteState, DropdownButton, DropdownOutcome, MenuBarOutcome,
    MenuBarState, MenuItem, MenuOutcome, MenuPath, MenuState, PaletteOutcome,
};
pub use overlay::{
    Backdrop, ClosedLayer, LayerId, LayerStack, OverlayKind, OverlayLayer, OverlayPolicy,
    OverlayRoute, OverlaySpec, PopupPlacement, place_overlay,
};
pub use rect::{Align, Constraint, Rect, VAlign, layout_h, layout_v};
pub use scrollbar::ScrollbarStyle;
pub use split::{
    RESIZE_GRIP_GLYPH, RESIZE_GRIP_WIDTH, ResizeGripState, SplitAnchor, SplitEvent, SplitLayout,
    SplitOrientation, SplitState, SplitStyle, render_resize_grip,
};
pub use style::{Mods, Style};
pub use table::{
    SortState, TableColumn, TableColumnSpan, TableEvent, TableHit, TableLayout, TableState,
    TableStyle,
};
pub use text::{
    TextSpan, WhitespaceMode, WrapOptions, wrap_line_count, wrap_line_count_with,
    wrap_spans_line_count, wrap_text, wrap_text_with,
};
pub use text_layer::{TextLayer, TextLayerOptions};
pub use theme::{Theme, ThemePalette};
pub use tooltip::{TooltipState, TooltipStyle};
pub use tree::{
    TREE_PREFIX_STEP, TreeDrag, TreeDrop, TreeEvent, TreeHit, TreeKey, TreeLayout, TreeNode,
    TreeRow, TreeRowLayout, TreeState, TreeStyle,
};
pub use vector::{Fill, Path, Stroke, VectorCanvas, VectorLayer};
pub use widgets::{
    ButtonState, CHOICE_GLYPH_WIDTH, CHOICE_LABEL_X, CheckboxState, ControlStyle, ListEvent,
    ListState, ProgressOptions, ProgressState, RadioGroupState, ScrollAreaState, ScrollState,
    SliderState, SwitchState, TabsState, WHEEL_STEP,
};

#[cfg(all(feature = "window", windows))]
pub use file_dialog::{FileDialogFilter, OpenFileDialog, SaveFileDialog, SelectFolderDialog};
#[cfg(all(feature = "window", windows))]
pub use window::{
    BORDERLESS_CONTROL_CELLS, BORDERLESS_CONTROLS_WIDTH, BORDERLESS_TITLEBAR_ROWS,
    BorderlessChrome, PersistedState, RenderOptions, WindowConfig, WindowPlacement, render_buffer,
    render_buffer_rgba, run_window, run_window_with,
};
#[cfg(all(feature = "window", feature = "image", windows))]
pub use window::{render_buffer_png, save_buffer_png};
