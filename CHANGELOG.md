# Changelog

All notable changes to `canvat`. The project is in **alpha**: breaking changes
are allowed and expected between releases.

## Unreleased

### Added
- **TableState clipping-aware spans and cell text helpers (horizontal-scroll
  rendering fix)**: added public `TableColumnSpan { visible: Rect, full_x: i32,
  full_width: u16, clip_left: u16, clip_right: u16 }` with `full_right()`, plus
  `TableState::column_span(layout, col)`, `header_cell_span(layout, col)` and
  `cell_span(layout, row, col)` exposing the unclipped full column origin/width
  and left/right clip offsets alongside the clipped visible rectangle
  (`full_x` may be negative or lie under fixed columns;
  `clip_left + visible.w + clip_right == full_width`). Added aligned/clipped
  text renderers `TableColumnSpan::render_text(view, text, align, style)` /
  `render_text_ellipsis(..., ellipsis)` and `TableState::render_cell_text(view,
  layout, row, col, text, style) -> Option<Rect>` /
  `render_cell_text_ellipsis(..., ellipsis) -> Option<Rect>`. Text is aligned
  against the full unclipped column width, the visible first line is cleared to
  spaces preserving existing cell style, text is clipped by `clip_left` /
  `clip_right` (wide characters straddling a boundary are skipped, fixed
  columns are never overwritten), and optional ellipsis is placed at the full
  column's right edge. `TableState::render_header` now draws titles (including
  ` ↑` / ` ↓`) through `header_cell_span` with the same full-width alignment
  and left/right clipping instead of re-aligning to the clipped header rect;
  `examples/showcase.rs` uses `render_cell_text_ellipsis(..., "…")`.

### Changed
- **`■` (U+25A0 BLACK SQUARE) is now a fullwidth 2-cell character**:
  `char_width('■')` and `text_width("■")` return `2` (and `text_width("a■b")`
  is `4`); `View::print` / `print_spans` write the leader glyph `■` in one
  cell plus the `'\0'` continuation in the next (both styled), drop it when it
  does not fit at a right clip/view edge, clean up either half on overwrite and
  preserve styles, and alignment/wrapping/table auto-fit/`TableColumnSpan`
  clipping all use the 2-cell width. The native/off-screen Direct2D renderer
  now draws `■` geometrically as a square spanning both cells (centered in the
  cell height, same path for off-screen `render_buffer` and native windows),
  without font-fallback glyph bleed into neighboring cells. Added buffer tests
  for width/continuation/overwrite/edge-drop/alignment and an off-screen render
  test asserting both cells of the square have ink while neighboring cells
  stay blank. README/README.en, rustdoc and `ROXY_CAN_UI_REQUIREMENTS.md`
  updated. (The `SplitState::resize_grip` default was subsequently synced to
  the same 2×1 `■` grip — see the next entry.)

- **`SplitState::resize_grip` default is now a 2×1 fullwidth `■` grip without a
  fixed background**: `grip_rect` and its hit span now occupy two cells at the
  top-right corner (`(layout.first.right() - 2, layout.first.y, 2, 1)` for
  horizontal splits, `(layout.second.right() - 2, layout.second.y, 2, 1)` for
  vertical splits), returning `None` for collapsed/empty anchors and anchor
  panes narrower than two cells; both cells hit via `hit_grip` /
  `hit_divider` / `hit_divider_mouse`. The grip renders one fullwidth `■`
  (U+25A0, `char_width == 2`, leader `'■'` + `'\0'` continuation) through
  `View::print` overlay semantics with a transparent background so the
  underlying header background is preserved (the fixed `#0F172A` plate is
  removed); normal/hovered/dragging change only foreground color and bold
  (`#CBD5E1` normal, `#56CCF2` hovered bold, `#FFD166` dragging bold). Updated
  geometry/hit/render tests (including both cells of the 2×1 span and
  preserved header backgrounds), `examples/showcase.rs` labels/docs, rustdoc
  and README/README.en.

### Fixed
- **TableState horizontal scroll no longer pins text to the viewport edge or
  stacks/overlaps columns**: wide columns and partially clipped columns now
  move smoothly with `h_scroll`, align correctly for Left/Center/Right in both
  header and body, and clip at the fixed-column boundary without overwriting or
  overlapping fixed/neighboring columns. `TableState::render_rows` now clears
  characters in the visible body/`hbar` region (preserving existing styles via
  internal `View::clear_glyphs`) before painting row backgrounds, and
  `render_cell_text` clears the visible cell row it draws, preventing stale
  glyph remnants when re-rendering into a reused buffer across scroll steps.
  Added regression tests for wide-column spans/clip offsets at successive
  scroll offsets, contiguous non-overlapping fixed+scrollable column tiling
  and header/body span parity, scrolling text/header movement and full-width
  alignment, ellipsis/wide-char clipping, fixed-boundary isolation, and
  re-rendering the same buffer without clearing across scroll frames; updated
  rustdoc (including a `TableColumnSpan` doctest), README/README.en and
  `ROXY_CAN_UI_REQUIREMENTS.md`.

- **TableState content-width auto-fit and double-click divider auto-fit**:
  hosts can store measured per-column cell widths with
  `TableState::set_column_content_width(col, width)` or
  `set_column_content_widths(iter)`, query/clear them with
  `column_content_width`, `clear_column_content_width` and
  `clear_column_content_widths`, and apply fitting with
  `auto_fit_column_width(col) -> Option<u16>` (preview without mutation),
  `auto_fit_column(col) -> bool` and `auto_fit_columns() -> bool`. The target
  width is `max(stored content width, header title width)` (adding the 2-cell
  ` ↑` / ` ↓` sort arrow when that column is currently sorted), clamped to the
  column's `min_width..=max_width` (an inverted range lets `min_width` win);
  unset content widths fit to the header title. `auto_fit_*` reuses
  `set_column_width`, so horizontal scroll offsets are re-clamped. Double-click
  (`MouseEvent::clicks >= 2`) on a resizable header divider (`HeaderResize
  { col }`) now auto-fits that divider's left column (`col`) using the stored
  content widths and header title, cancels any drag, and returns
  `TableEvent::ColumnResized { col, width }` only when the width changes; it
  does not start a drag, toggle sorting or change cell selection, while
  single-press drag-resize remains unchanged. `set_columns` resets stored
  content widths; `examples/showcase.rs` measures its sample rows and
  auto-fits columns. Added tests for header/content/min/max/inverted-range
  clamping, single vs all-column fit, repeated auto-fit after content width
  changes, clearing widths, sort-arrow width, `set_columns` reset, horizontal
  scroll clamping, and double-click divider auto-fit (fit/no-op/last column,
  no drag/sort/selection side effects, drag-resize still working). README,
  README.en, rustdoc and `ROXY_CAN_UI_REQUIREMENTS.md` updated.

## v0.14.0

### Changed
- **Default primary font chain now appends `Consolas`**: `FONT_CANDIDATES`
  is `["Sarasa Fixed SC", "SimHei", "Consolas"]`; `WindowConfig::font_family`
  docs and README/README.en updated. Sarasa Fixed SC and SimHei still cover
  Latin + CJK with a stable cell aspect ratio, while systems without SimHei
  (non-Chinese Windows) fall back to Consolas so the grid remains usable;
  missing glyphs/CJK still use DirectWrite system fallback (e.g. Segoe UI
  Symbol), and cell metrics remain whole-pixel integer monospace advances
  (`create_text_formats` nudge). Added assertions for the 3-entry candidate
  order and integer cell metrics, while keeping the existing Consolas
  missing-glyph grid-alignment test.

### Added
- **Cascading submenus for menus, dropdown buttons and grip menus (breaking
  result API)**: `MenuItem` gains recursive
  `Submenu { label, items: Vec<MenuItem>, disabled }` plus
  `MenuItem::submenu(label, items)`, `submenu_items`, `is_submenu`,
  `is_submenu_enabled` and `is_selectable`; `.disabled()` works on actions and
  submenus, and `selectable_count` counts enabled actions/submenus.
  `MenuState` now tracks an open level chain (root plus arbitrary-depth
  submenus), an active keyboard level and one `ScrollState` per level.
  `layout(anchor, bounds, max_width, max_rows, placement, gap)` lays out every
  open submenu attached to its parent item row, expands right, flips left when
  the right side lacks room, clamps horizontally/vertically inside bounds and
  limits each level to `max_rows` independently. `render(view, root_rect,
  &PopupStyle)` draws root + all open levels with animated `▸` arrows on
  submenu rows, full-row highlights (parents remain highlighted while their
  child is open), borders and per-level scrolling.
  Mouse `handle_mouse` hit-tests every expanded level (`MenuState::contains_point`);
  hovering/pressing/dragging an enabled submenu expands it without activating
  the parent, moving to a sibling switches/closes old subtrees, moving from a
  parent into its child does not dismiss it, wheel scrolls the hovered level,
  releasing a leaf action closes the whole chain, releasing outside the chain
  closes, and disabled/section/separator rows never activate. Keyboard
  Right/Enter/Space expand and enter submenus, Left returns to the parent,
  Esc closes submenus one level at a time before the root, and
  Up/Down/Home/End/PageUp/PageDown/typeahead act only on the active level while
  skipping unavailable items. New `MenuPath { root_index, leaf_index, indices,
  into_indices, ... }` identifies full root→leaf paths and
  `MenuState::{active_level, active_highlighted, active_scroll_offset,
  highlighted_at, scroll_offset_at, level_rect, open_submenu_path,
  active_path, item_at_path}` inspect the cascade. **Breaking outcome
  payloads**: `MenuOutcome::Activate(MenuPath)`,
  `DropdownOutcome::Activate(MenuPath)`, `SplitEvent::GripMenuAction(MenuPath)`
  and `SplitState::handle_grip_menu_key -> Option<MenuPath>` replace root-only
  indices (single-level callers use `MenuPath::root_index`); `DropdownButton`
  and `SplitState` hit-testing/rendering cover all expanded submenu rects.
  Added tests for layout flip/clamp, 3+-level rendering/arrows/highlights,
  keyboard paths/Esc layering/typeahead, mouse hover/press/drag/release/outside
  close, independent per-level wheel scrolling with stable re-layout, exposed
  disabled submenus, full nested paths through `DropdownButton`/grip menus, and
  all existing single-level menu/dropdown/split behavior. Updated rustdoc,
  README/README.en and ROXY requirements; examples/showcase updated for
  `MenuPath`.

### Documentation
- Expanded rustdoc coverage with a new crate-level "Core concepts", "Module
  map" and "Testing & off-screen rendering" guide, added runnable examples to
  the remaining main modules (`rect`, `color`, `style`, `lines`, `text`,
  `braille`, `dialog`, `split`, `tooltip`, `menu`) and key public types
  (`ScrollbarStyle`, `ThemePalette::scrollbar_style`,
  `CompletionPopupState` including mouse-wheel scrolling semantics,
  `TextInputState`, `TextInputOptions::unfocused_cursor_style`). Doctests now
  cover 40 examples and `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
  --all-features` stays clean.

### Changed
- **Default font height is now 14 logical pixels** (was 16):
  `WindowConfig::new` / `WindowConfig::font_height` and
  `RenderOptions::new` / `RenderOptions::font_height` default to `14` logical
  px at 96 DPI (still scaled by display DPI when DPI-aware). Actual character
  cell metrics remain derived from the font metrics (integer cell width,
  `ceil(line_h) + 2` cell height) and can still be overridden per config.
  Tests now assert the 14 px defaults; rustdoc and README/README.en updated.

### Fixed
- **CompletionPopupState mouse wheel scrolls candidates instead of moving
  selection**: `CompletionPopupState::handle_mouse` `ScrollUp` / `ScrollDown`
  over the popup now scrolls the visible candidate window by `WHEEL_STEP`
  (3 rows, clamped to `0..=items.len() - visible_rows`) while keeping the
  selected index unchanged. A `scroll_detached` flag lets `layout` / `render`
  honor the wheel-scrolled window even when the selected candidate is outside
  it; keyboard/hover/click/`select` navigation clears the flag and keeps the
  selected item visible again. Outside-popup wheel events remain `Ignored`;
  wheel events over the popup remain `Changed` even at clamp boundaries.
  Updated rustdoc, README/README.en and ROXY requirements; tests assert
  selection stays put, offsets step by 3 and clamp at both ends, rendered first
  row follows the scrolled window, hover in the scrolled window selects the
  visible item, keyboard navigation snaps back to selection, and short lists
  clamp at offset 0.

- **TableState horizontal scrollbar lane only reserved on real overflow**:
  `TableState::layout` with `reserve_scrollbars(true)` no longer always
  reserves a bottom `hbar` row when all columns fit. The vertical lane
  reservation is unchanged; the horizontal lane height/rect is now enabled
  only when scrollable columns overflow `body_w` under existing
  `fixed_columns` / scrollable-column semantics. When content fits, `hbar` is
  empty and the recovered row is included in `body`/`vbar`;
  `reserve_scrollbars(false)` still reserves neither lane. Overflow is
  computed directly from the current `area`, columns and `fixed_columns` (no
  dependence on `last_layout`), so column/area changes take effect on the very
  next layout without lag or oscillation. `TableLayout::hbar`,
  `set_reserve_scrollbars` and `layout` rustdocs plus README/README.en and
  ROXY requirements updated; tests cover fitting columns with reclaimed rows
  and vector rendering (vbar only), fixed-column exact-fit/overflow boundary,
  fixed columns filling `body_w`, `reserve_scrollbars(false)`, short-height
  guard, and immediate overflow/fit toggling on column resize without stale
  layout state.

## v0.13.0

### Added
- **Documentation & docs.rs metadata**: `Cargo.toml` now declares
  `documentation = "https://docs.rs/canvat"` and
  `[package.metadata.docs.rs] all-features = true`; `src/lib.rs` enables
  `#![warn(missing_docs)]`, adds a minimal native-window example, feature-flag
  guide and examples overview; added tested `# Example` doctests to the main
  modules (`buffer`, `app`, `window`, `input`, `field`, `table`, `controls`,
  `widgets`, `scrollbar`, `overlay`, `markdown`, `image`) and fixed the
  remaining rustdoc intra-doc warnings. `RUSTDOCFLAGS="-D warnings" cargo doc
  --no-deps --all-features` is clean and doctests now cover 25 examples.
- **TextInputState focus state and static muted unfocused cursor**:
  `TextInputState` gains `set_focused(bool)`, `is_focused()` and builder
  `focused(bool)` (`TextInputState::new()` remains focused by default;
  `TextFieldState::new()` initializes its inner input unfocused). Focused
  inputs keep `TextInputOptions::cursor_style` and blink timing unchanged.
  Unfocused inputs draw a static muted/gray cursor that never blinks, derived
  automatically from `placeholder_style` / `text_style` / `background` (Block
  becomes a soft gray block; `Bar`/`Underline` use muted ink; neutral fallback
  gray when no colors are provided), with optional
  `TextInputOptions::unfocused_cursor_style(style)` override. Explicit
  `show_cursor(false)` still hides the cursor completely. Transitioning from
  unfocused to focused resets the blink phase on the next render so it starts
  visible instead of inheriting a stale hidden half-period. `TextFieldState`
  propagates focus to its inner `TextInputState`, so enabled unfocused fields
  show the gray static caret, focused fields blink with `FieldStyle::cursor`,
  and disabled fields clear focus/hide the caret; `NumericFieldState` delegates
  the same behavior. Added Buffer rendering tests covering focused blinking,
  static muted unfocused cursor across ticks, derived vs overridden styles,
  `Bar` shape, explicit hide, focus-transition blink reset, and field/disabled
  rendering; updated docs/ROXY requirements and the widgets example.
- **Reusable completion popup (`completion` module)**: `CompletionPopupState`,
  `CompletionPopupLayout`, `CompletionPopupStyle`, `CompletionOutcome`,
  `COMPLETION_MAX_ROWS` (8) and `COMPLETION_MIN_WIDTH` (10) provide a
  standalone single-line IDE-style completion popup for `TextInputState`,
  command palettes and custom pickers without creating a `CodeEditorState`.
  Callers own candidates/filtering and opening (`open`, `set_items`,
  `set_items_open`, `with_items`, `close`); state owns selected index, scroll
  window, `max_rows` (default 8), `select`/`selected`/`selected_item`/
  `scroll_offset`, adaptive anchored `layout`/`popup_rect`/`hit` clamped to
  bounds, `render` (background, selected row, selected-row detail via
  `selected_detail`, unselected detail, boundary rule border),
  `handle_key` (`Up/Down/PageUp/PageDown/Enter/Tab/Esc` ->
  `Ignored/Changed/Accept(index)/Close`) and `handle_mouse` (hover selection,
  left-click accept, wheel scrolling, hit testing). `CompletionItem` is
  re-exported by the module. `CodeEditorState`'s internal completion popup now
  uses this shared primitive for drawing, navigation and mouse hit/hover/wheel
  handling while preserving its existing public API, style fields, shortcuts
  and tests.
- **Theme-derived editor styles**: `CodeEditorStyle::{from_theme, from_palette}`
  and `SyntaxStyles::{from_theme, from_palette}` derive editor backgrounds,
  gutter, active line/gutter, current-line number, selection, cursor, debug/
  issue lines, breakpoint, fold markers/placeholder, search highlights,
  completion popup/signature/detail, diagnostic error and all syntax category
  colors directly from `Theme::palette` / `ThemePalette`. `dark()` / `orange()` /
  `roxy()` (and matching `SyntaxStyles` methods) are convenience wrappers for
  the corresponding `Theme::dark()` / `Theme::orange()` / `Theme::roxy()`
  derivation, so custom palette overrides automatically propagate and no
  preset keeps a separate hardcoded color set. Primary states (cursor,
  selected popup row, current search match) pick the higher-contrast palette
  foreground against `palette.primary` to keep WCAG AA across dark, Orange and
  Roxy; syntax uses `accent` only when it remains AA-readable on every editor
  surface and otherwise falls back to `text` (Orange Clay and Roxy periwinkle
  are small accents, so tinted/selection backgrounds use readable Ink). Error/
  popup/selection/syntax tokens follow the same semantic rules as the theme.

- **Roxy theme preset**: `Theme::roxy()` / `ThemePalette::roxy()` add a
  restrained, low-saturation periwinkle-blue light preset inspired by Roxy's
  soft violet-blue hair, muted blue eyes, white blouse, cool pale collar and
  dark ribbons. It uses `#F4F6FB` mist page, `#FFFFFF` raised cards/inputs/
  popups, `#E9EDF6`/`#EDF0F7`/`#DDE3F0` cool neutral surfaces, `#C9D2E5`
  periwinkle selection, borders `#B9C3D6`/`#D8DEEA`, `#1B2233`/`#121826` ink
  text, deep desaturated navy `#1E2840` primary buttons with pale `#F4F6FB`
  text, soft periwinkle `#5D6BA8` accents (`accent_hover #4E5C93`,
  `accent_focus #56649E`, `accent_bg #DCE2F3`), readable muted `#4E586C`
  (slightly refined from suggested `#5B657A` so secondary/disabled/placeholder
  text stays AA on `#C9D2E5` and semantic tints), decorative-only `#8A93A6`,
  and restrained warning `#9A6A45`/error `#A84E55`/success `#557D6E`/info
  `#5878A8` over soft `#F1DED1`/`#F2D9DC`/`#D5E5DF`/`#D8E1F2` tints. Its
  eight-color series (`#4C6FA8`, `#5C8874`, `#A07A45`, `#A8545B`, `#7A6CA8`,
  `#4F8996`, `#9A6289`, `#5A6477`) keeps >=3:1 contrast on White rows and
  OKLab spacing >=0.05. `CodeEditorStyle::roxy()` / `SyntaxStyles::roxy()` and
  `from_theme(&Theme::roxy())` derive editor colors (periwinkle accent falls
  back to readable Ink for syntax where tint/selection backgrounds need AA).
  Added tests for exact Roxy tokens, low-saturation OKLab chroma, allowed-color
  membership, disabled/placeholder/button/tooltip/popup/field/Markdown/editor
  AA readability, restrained primary/focus styling, semantic distinctions,
  series spacing/contrast and editor derivation.

- **Language-driven Enter/newline hook**: `CodeLanguage` gains an optional
  `newline_edit(&self, text: &str, caret: usize, tab_width: u16) ->
  Option<NewlineEdit>` method (default `None`), and `NewlineEdit` is exported
  with public `start`/`end`/`insert`/`caret` fields plus `insert(...)` and
  `replace(...)` constructors; `start..end` is a char-index replacement range
  and `caret` is the cursor offset relative to `start` inside `insert`.
  `CodeEditorState`'s Enter handler consults the active language hook for
  single-cursor edits before the generic newline path, applying the returned
  replacement range/text/caret (including selection replacement); when the
  hook returns `None` (or with multiple cursors), existing generic newline,
  auto-indent, selection and multi-cursor behavior is unchanged. The editor
  contains no hardcoded brace/bracket Enter expansion — language-specific
  rules such as roxy-can's `on message BrakeInfo {|}` expansion belong in the
  application's `CodeLanguage` adapter. Added unit tests with test languages
  covering hook insertion/caret placement, replacement range over a selection,
  default fallback without a hook, no built-in bracket expansion, and
  multi-cursor fallback.

### Changed
- **Themed scrollbar track/thumb/border and lane clearing (breaking, alpha)**:
  `ScrollbarStyle` gains public `border: Option<Fill>` with
  `bordered(track, thumb, border)`, `with_border(border)` and
  `without_border()`; `draw_vertical` / `draw_horizontal` now clear lane cells
  to the track color, draw the track + fractional-cell thumb in one vector
  layer, and stroke the outer lane rectangle with a 1 px border when set (purely
  visual; hit/drag geometry unchanged). New `ThemePalette::scrollbar_style()` /
  `Theme::scrollbar_style()` return track = opaque page `background`, thumb =
  previous readable track color (`ThemePalette::scrollbar_thumb`: Orange/Roxy
  `muted`, dark `dim`) at 40% opacity (`Fill::new(scrollbar_thumb).alpha(0.40)`,
  lighter/fainter than the legacy 0.65 track and replacing the earlier dark
  opaque thumb), border = theme `border`. `TableStyle` / `TreeStyle` replace
  `scrollbar_track_style` / `scrollbar_thumb_style` with
  `scrollbar_style: ScrollbarStyle`; `ScrollState`, `ListState`,
  `ScrollAreaState` (vector + `*_chars`) and `TableState` / `TreeState` scroll
  methods now take `&ScrollbarStyle` (no legacy style-pair signatures). The
  vector/chars helpers share the new style, clearing lanes to the track
  background and (for two-axis `ScrollAreaState` / `TableState`) the shared
  bottom-right corner cell; custom scrollbars call
  `let sb = theme.scrollbar_style(); scroll.draw_scrollbar(view, rect, &sb);`
  or `sb.draw_vertical` / `sb.draw_horizontal`. Updated examples, README and
  ROXY requirements; added tests for border stroke path/width/color, lane cell
  clearing, track = `p.background`, thumb = previous track color at `0.40`
  alpha plus exact expected Fill and composited RGB over the page background
  (Roxy `(178,183,194)`, Orange `(188,187,183)`, Dark `(43,51,66)`),
  border = `p.border`, fractional thumb geometry, corner clearing and rendered
  cells/vector layers across Orange, Roxy and dark.
- **Light theme renamed to Orange (breaking, alpha)**: removed
  `Theme::light()` / `ThemePalette::light()` and the matching
  `CodeEditorStyle::light()` / `SyntaxStyles::light()` wrappers with no
  compatibility aliases; all in-repo callers, examples, tests and docs now use
  `Theme::orange()` / `ThemePalette::orange()` / `CodeEditorStyle::orange()` /
  `SyntaxStyles::orange()`. `Theme::default()` and `ThemePalette::default()`
  remain dark, and the new `roxy()` wrappers sit alongside `orange()` / `dark()`.
- **Actual Claude/Anthropic `Theme::orange()` / `ThemePalette::orange()`**
  (reworked from the earlier off-palette approximation): the light preset now
  uses measured Claude UI colors — Ivory `#FAF9F5` page, White `#FFFFFF`
  raised cards/inputs/popups/tooltips, Cream `#F5F4ED`, Parchment `#F0EEE6`,
  Oat `#E8E6DC`, Sand `#DEDCD1`, borders `#D1CFC5`/`#DEDCD1`, Ink `#141413`
  body text and primary buttons with Ivory `#FAF9F5` button text, readable
  secondary/placeholder/disabled text `#5E5D59`, Graphite `#30302E`, subtle
  `#87867F` decorative-only, and Mid Gray `#B0AEA5`. Clay `#D97757` is now a
  small accent only (`accent_hover` `#C6613F`, `accent_focus` `#C46849`), never
  a large button fill; success uses muted Olive `#788C5D` (bright `#3AA76D`
  removed), info is Sky `#6A9BCC`, error is `#BF4D43`, switch blue is
  `#2C84DB`, and approved pastels `#EBC9B7`/`#BCD1CA`/`#CBCADB`/`#827DBD`/
  `#629987` provide gentle semantic/state tints. `ThemePalette` gains public
  `accent_hover` and `accent_focus` tokens alongside `primary`/`secondary`.
  `Theme::orange()`'s controls use Ink + Ivory primary buttons, small Clay
  hover/focus accents with Ink text and readable Parchment + `#5E5D59`
  disabled styles (no `DIM` modifier); tables, trees, dialogs, tooltips,
  fields, popups, markdown and dropdown/select rows all use readable text
  pairs on their actual backgrounds, with links/selected cells using Ink
  rather than low-contrast Clay text. `CodeEditorStyle::from_theme` /
  `SyntaxStyles::from_theme` (and `dark()`/`orange()`/`roxy()` wrappers)
  automatically follow the selected palette: Ivory editor background, White gutter/active/
  popup surfaces, Parchment active gutter/debug line, Sand selection, pastel
  `#EBC9B7` search match/error line, Ink primary cursor/current selection and
  Ink syntax text (Clay falls back to Ink because it is not AA on light fills),
  with Error `#BF4D43` only for the breakpoint marker. Orange series/state-series
  stay within the measured Claude color set, are perceptually spaced, and
  chart series keep >=3:1 contrast against White table rows. Added tests assert
  exact palette values, allowed-color membership, AA contrast for body/muted/
  disabled/placeholder/button/tooltip/popup/editor/syntax text, rendered
  disabled button colors, flat Clay usage (no orange primary fill), muted
  Olive success (no neon green), surface separation suited to Claude's subtle
  neutrals, and dark/Orange/Roxy editor derivation/custom palette propagation. The
  dark preset palette remains unchanged and `Theme::default()` stays dark.

### Fixed
- **Completion popup selected-row detail readability**: `CompletionPopupStyle`
  gains a public `selected_detail: Style` field (default reversed + italic to
  match the default reversed selected style), and `CompletionPopupState::render`
  now uses it instead of the unselected `detail` style when drawing detail text
  on the selected row. This fixes Orange light-theme selected rows where Ink
  `#141413` background + Ivory label previously rendered the detail in
  `p.muted` `#5E5D59` (near-invisible on the dark selection background).
  `CodeEditorStyle` gains a palette-derived `popup_selected_detail` field
  (`Parchment #F0EEE6` on Ink in Orange, AA 15.87:1; `#EDF0F7` on navy
  `#1E2840` in Roxy, AA 12.85:1; `#162234` on cyan in dark, AA 8.68:1) distinct from both the selected label foreground
  and the unselected `popup_detail`, wired through
  `editor_completion_popup_style`; unselected detail stays readable via
  `popup_detail` on the popup surface. Added offscreen `Buffer` regression
  tests asserting the selected-row detail cell contrast is >= 4.5, differs
  from the label and old muted detail color, never uses the semantic error
  color, and unselected detail remains readable in both themes. Updated all
  `CompletionPopupStyle` constructors/tests and docs for the new field.

## v0.12.0

### Added
- **`CodeEditorState` multi-cursor, soft wrap and regex search**:
  - **Multi-cursor**: `EditorCursor { cursor, anchor }` and public
    `cursors()`, `extra_cursors()`, `cursor_count()`, `set_cursors(&[...])`,
    `add_cursor(index)`, `add_cursor_selection(anchor, cursor)`,
    `toggle_cursor(index)`, `clear_extra_cursors()` and `selected_texts()`.
    `Alt+Click` in the code area toggles an extra cursor, `Ctrl+D` selects the
    next occurrence of the current word/selection, `Ctrl+Alt+↑/↓` adds cursors
    on the adjacent line at the same display column and `Esc` clears extras.
    Typing, paste/insert, Backspace/Delete, Enter, word/range deletion and
    selection replacement edit every cursor/selection in one undo group;
    undo/redo restores text and all cursors/selections. `copy_selection()`
    joins multiple selection texts with `\n`, `cut_selection()` removes all
    selections atomically, and `render` draws all selections and extra cursor
    cells (`cursor_screen_rect_at(rect, index)` reports their geometry).
  - **Soft wrap**: `CodeEditorOptions::soft_wrap` (default `false`) wraps each
    logical line into visual rows at the available code viewport width,
    keeping wide/CJK glyphs and Unicode clusters intact with per-row tab
    stops. Vertical motion/Page keys, Home/End, mouse clicks and drag
    selection, wheel/`scroll_row`, `reveal`, search highlights, debug/issue
    backgrounds, breakpoint/fold markers and line numbers map to the correct
    logical lines/visual rows (line number/breakpoint/fold marker only on the
    first row, row backgrounds on every row). Horizontal scrolling is
    disabled (`scroll_col == 0`), and toggling soft wrap preserves the top
    visible logical line.
  - **Regex search/replace**: `SearchOptions::regex` (default `false`) selects
    the built-in zero-dependency Thompson-NFA engine (linear time, no
    catastrophic backtracking): literals, `.` (non-newline), character
    classes `[...]`/`[^...]`/ranges/`\d\w\s` and uppercase negations,
    `(...)` capture groups and `(?:...)`, alternation `|`, line-aware `^`/`$`,
    quantifiers `* + ?` with lazy variants, escapes and `\n\r\t`.
    Replacement expands captures via `$1`, `${1}`, `$0`/`$&` and `$$`; literal
    mode remains literal text. Invalid patterns never panic, keep the previous
    matches/current selection intact, expose `search_error() -> Option<&str>`,
    render an error row in the search bar, and refuse replacement until fixed.
    The search bar gains a clickable `.*` regex toggle (also `Alt+R`).
- **`TextInputState` mouse selection**: `render` now records the last non-empty
  rectangle (`last_rect() -> Option<Rect>`, cleared by an empty render), and
  added `handle_mouse(rect, event, ticks) -> bool`,
  `handle_mouse_rendered(event, ticks) -> bool`,
  `is_mouse_dragging() -> bool`, plus coordinate mapping helpers
  `index_at_point(rect, x, y)`, `index_at(rect, x, y)` and
  `index_at_mouse(rect, &event)`. Left `Down` positions the caret, clears the
  old selection, records the drag anchor, enters drag mode, resets blink timing
  and keeps the cursor visible; double-click selects the ASCII word
  (letters/digits/underscore), contiguous whitespace or Unicode cluster under
  the pointer, and triple-click selects all text. `Drag(Left)` and `Move` while
  dragging update the selection with the anchor fixed (forward, reverse and
  cross-line), clamp safely outside the rectangle (left to line start, right to
  line end, above to first line, below to last line) and never split wide
  characters or clusters, respecting single/multi-line mode, `soft_wrap`,
  `scroll_row` and `scroll_col`. `Up(Left)` ends drag mode while preserving the
  selection; right/middle clicks and wheel events are ignored. Mouse selections
  work directly with `copy_selection` / `cut_selection` / `paste` /
  `select_all`. `TextFieldState::handle_mouse` and
  `NumericFieldState::handle_mouse` delegate events inside the field input
  rect (or an active drag) to the inner `TextInputState`. The `input` and
  `widgets` examples forward mouse events for caret placement, drag selection
  and double-click word selection.

### Fixed
- **`TextInputState` block cursor preserves glyphs**: `CursorShape::Block` no
  longer overwrites the cursor cell with a blank space. It re-draws the
  already rendered glyph with `options.cursor_style` using overlay semantics
  (explicit fg/bg or `Color::Reset` inheriting the underlying text/selection/
  background colors; default reversed cursor stays readable) while preserving
  ASCII, selected glyphs, password-mask glyphs (showing `*` without exposing
  the original), placeholders and whole wide/Unicode-cluster glyphs — both
  cells of a CJK wide character, including its `'\0'` continuation cell, use
  the cursor style. Only blank cells (line end, empty input) draw a space
  block; blink-off restores the original glyphs and styles; `Bar` and
  `Underline` shapes are unchanged. Added unit tests covering ASCII, CJK wide
  characters, emoji ZWJ clusters, selection, masking (narrow and wide),
  line-end/empty/placeholder blocks, default reversed cursor colors and
  blink-off restoration.

## v0.11.0

### Added
- **`DropdownButton` / `DropdownOutcome`**: complete reusable trigger + popup
  menu-button controller around `MenuState`. The host supplies the full trigger
  hit rectangle and bounds via `layout` / `layout_with_anchor`; the controller
  owns trigger press/open, plain-click release keep-open over the full trigger
  rect or an overlapping clamped popup, click-item activation, explicit
  press-drag-release selection (including dragging away and back onto any
  visible popup item, even overlapping the trigger), trigger-confined jitter
  rejection, drag-out/outside-release cancel, trigger toggle outside the visible
  popup, right/middle click ignoring, wheel scrolling and keyboard navigation.
  Exposes `menu`/`menu_mut`/`set_items`/`items`/`open`/`close`/`toggle_open`/
  `is_open`/`is_trigger_pressed`/`highlighted`/`scroll_offset`/`trigger_rect`/
  `popup_rect`/`render`.
- **Zero-cell overlay split dividers with fixed top-right grips and
  right-click menus**: `SplitState::overlay_divider(true)` makes `layout` tile
  `first`/`second` directly without a gap and renders a thin 1px vector
  boundary rule via `View::hline` / `View::vline` using `SplitStyle`
  foreground colors (no divider character row). The overlay rule is
  display-only and intercepts no mouse input. Opt-in
  `SplitState::resize_grip(true)` (default off, queried with
  `has_resize_grip()`) adds a 1×1-cell grip fixed at the top-right corner:
  for `SplitOrientation::Horizontal` it is the first pane's top-right
  `(layout.first.right() - 1, layout.first.y)` (one cell left of the vertical
  boundary's top), and for `SplitOrientation::Vertical` the second pane's
  top-right `(layout.second.right() - 1, layout.second.y)` (right end of the
  horizontal boundary). Collapsed splits and empty panes return no grip. The
  grip is a single ordinary `█` character (U+2588 FULL BLOCK, naturally tall in
  a character cell) with no vector layer or multi-layer graphic, drawn with an
  explicit fixed opaque background `#0F172A` and fixed
  high-contrast foreground independent of cell backgrounds and `SplitStyle`
  (`#CBD5E1` normal, `#56CCF2` hovered, `#FFD166` dragging; active states
  bold), so it stays visible over any header fill/theme with clear state
  highlights. Added `grip_rect(&layout) -> Option<Rect>` and
  `hit_grip(&layout, event)`; whole-cell grip hits (including fractional
  coordinates) drive hover, drag and double-click reset with active drag
  capture until release. `hit_divider` / `hit_divider_mouse` match the grip
  on overlay dividers (and return false when the grip is disabled) while
  ordinary one-cell dividers are unchanged.
  `handle_mouse_low_priority(area, event, content_claimed)` ignores
  `content_claimed` inside the grip so the explicit handle wins over header
  controls, keeps claimed-content priority outside the grip, and continues
  active drags regardless of claims.
- **Resize pointer shapes & cursor helpers**: added
  `PointerShape::ResizeAll` (four-way resize, mapped to Windows
  `IDC_SIZEALL`), `ResizeAxes::{Horizontal, Vertical, Both}`, and
  `pointer_shape(axes, ctrl, shift)` / `PointerShape::for_resize_axes`
  (single-axis handles ignore `ctrl`/`shift`; `Both` yields `ResizeAll`, `Ctrl`
  yields `ResizeVertical`, `Shift` yields `ResizeHorizontal`, and `Ctrl+Shift`
  yields `ResizeAll`). Added `SplitState::grip_pointer_shape(ctrl, shift)`,
  returning `ResizeHorizontal` for hovered/dragged horizontal splits,
  `ResizeVertical` for vertical splits, and `Arrow` when inactive or while the
  grip menu is open; the showcase demo uses it for `Context::set_cursor`.
- **Opt-in grip context menus**: `.grip_menu(items: Vec<MenuItem>)` /
  `set_grip_menu(items)` configure a `MenuState`-backed right-click menu on
  the overlay grip (default disabled/empty; same items, sections, separators,
  hints, disabled/danger styling, press-drag-release and keyboard navigation
  as menus/dropdowns). Right-clicking the grip opens the context menu without
  starting a drag; left drag/double-click reset still work while it is closed.
  While open, mouse events route through `handle_mouse` /
  `handle_mouse_low_priority` (`MenuState` clicks/drags/releases, outside
  clicks and `Esc` close it); an activated item returns
  `SplitEvent::GripMenuAction(usize)` and `handle_grip_menu_key(key)` returns
  the selected index for keyboard use (`handle_key` resize keys are ignored
  while open). Added `render_grip_menu(view, &PopupStyle)`,
  `layout_grip_menu(area)`, `grip_menu_rect()`, `is_grip_menu_enabled()`,
  `is_grip_menu_open()`, `open_grip_menu(area)`, `close_grip_menu()`,
  `grip_menu_state()` / `grip_menu_state_mut()`, and layout configuration
  `grip_menu_max_width` / `grip_menu_max_rows` / `grip_menu_placement` /
  `grip_menu_gap` (defaults 32×8, `PopupPlacement::Below`, gap 0).
- **Unified choice glyphs**: `CheckboxState`, `RadioGroupState` and
  `MultiSelectState` popup rows share a 2×1-cell glyph slot
  (`CHOICE_GLYPH_WIDTH`, label at `CHOICE_LABEL_X`). All views and off-screen
  buffers draw vector sharp-cornered square/check and ring/center-dot shapes
  through `View::vector_with_viewbox` with no character fallback branch. The
  checkbox frame is drawn with `stroke_rect` (straight axis-aligned edges, no
  corner radius) across both `CheckboxState` and `MultiSelectState`; radio
  rings remain circular.
- **Sharp-cornered checkbox glyphs**: replaced the rounded-square vector
  outline in the shared `ChoiceGlyph::Checkbox` path with an axis-aligned
  `stroke_rect` frame (checkmark, 2×1-cell slot, centering and circular radio
  glyphs unchanged; Unicode character fallback removed).
- **Fractional table header resize zones**: `TableState` header column resize
  handles now cover ±1/2 character cell around each column divider line instead
  of only the last cell. Added `hit_mouse`, `pointer_shape_at_mouse` and
  `apply_pointer_shape_mouse` using `MouseEvent::fx` / `fy`; integer
  `hit` / `pointer_shape_at` remain as cell-center approximations.
- **Feature showcase example**: `examples/showcase.rs` demonstrates overlay
  splits with low-priority tabs/buttons, `DropdownButton` with a custom trigger
  and clamped overlapping popup, and virtualized `TableState` with half-cell
  header resize.

### Changed
- **Font chain simplified**: the native window default primary chain is now
  `Sarasa Fixed SC` → `SimHei` (both cover Latin and CJK, keeping the cell
  aspect ratio stable on Windows); missing symbols use DirectWrite system
  fallback such as Segoe UI Symbol. Removed the separate CJK fallback
  configuration and mapping (`WindowConfig::cjk_font_family`,
  `WindowConfig::cjk_sizing`, `RenderOptions::cjk_font_family`,
  `RenderOptions::cjk_sizing`, `CjkSizing`).
- **Feature showcase example**: updated to reflect unified choice glyphs and
  current docs while keeping the overlay split/low-priority routing examples.

### Removed
- **Overlay divider near-boundary hit bands**: removed
  `overlay_divider_hit_tolerance(f32)` / `overlay_hit_tolerance()`;
  overlay dividers are display-only (no near-boundary or along-line mouse
  capture) and interaction is exclusively via opt-in `resize_grip(true)`.
- **ANSI terminal backend removed**: dropped the `term` feature, `crossterm`
  dependency, `src/term.rs`, `run_terminal` / `run_terminal_with`,
  `RuntimeConfig`, `--terminal` example modes and the terminal backend
  documentation.
- **Plain-text dump mode and choice-glyph character fallbacks removed**:
  removed `--dump` / `run_dump` modes and related documentation from all
  examples, plus `Buffer::set_vector_glyphs`, `Buffer::vector_glyphs` and
  `View::vector_glyphs`; checkboxes/radios always render vectors with no
  Unicode `☐`/`☑`/`○`/`◉` cell fallback.
- Removed obsolete P0/P1 acceptance demos (`examples/roxy_like.rs`,
  `examples/p1.rs` and their assets); `examples/showcase.rs` replaces them as
  the focused demonstration of the newer primitives.

## v0.10.13

### Added
- **Generic tree widget**: `TreeState` / `TreeNode` / `TreeRow` / `TreeStyle` /
  `TreeLayout` / `TreeRowLayout` / `TreeHit` / `TreeEvent` / `TreeDrag` /
  `TreeDrop` provide stable `TreeKey` nodes with parent links, arbitrary
  nesting, root rows, lazy `has_children`, expand/collapse, flattened visible
  rows with depth and box-drawing prefixes (`├─ ` / `└─ ` / `│  `), selection,
  3-row wheel scrolling, keyboard navigation, whole-row hit testing, vector /
  character scrollbars, native-style drag/drop hover with auto-scroll and
  valid/invalid drop styling (`View::outline`), plus caller-drawn row content
  geometry and `Theme::tree`.
- **Native-style menu press/drag/release selection**: `MenuState::handle_mouse`
  now arms presses, highlights on `Move`/`Drag`, activates on `Up(Left)` over
  enabled rows, dismisses on release outside, supports trigger-opened drags
  without a `Down` inside the menu, adds `is_pressed()`, and preserves plain
  clicks/keyboard navigation.
- **Complete borderless window support**: `WindowConfig::borderless(true)`
  with `BorderlessChrome::{Integrated, Standalone, None}` keeps the native
  `WS_OVERLAPPEDWINDOW` frame and DWM rendering (rounded corners, thin border,
  shadow, snap/minimize/maximize animations via `DWMWA_NCRENDERING_POLICY`,
  `DWMWA_WINDOW_CORNER_PREFERENCE`, `DwmExtendFrameIntoClientArea`), hides the
  native caption via `WM_NCCALCSIZE`, pins the maximized client area to the
  monitor work area, and uses custom `WM_NCHITTEST` caption/resize regions for
  native move, drag-to-top maximize, edge snap, double-click maximize/restore
  and whole-cell edge/corner resizing. Integrated mode overlays vector
  Minimize / Maximize-Restore / Close controls on the top-right 9 cells of app
  row 0 with no extra row (`Context::titlebar_rows() == 0`,
  `Context::window_controls_rect()` / `View::window_controls_rect()`), blends
  with app row-0 background/foreground styles, and lets apps mark draggable
  caption regions via `View::add_window_drag_rect()` /
  `View::set_window_drag_rect()`. Standalone mode retains the optional 1-row
  framework titlebar strip; fullscreen hides controls; close uses `WM_CLOSE` /
  `Event::CloseRequested` / `Context::cancel_close()`.
- **Shared persisted window + app state**: `PersistedState` loads/saves
  `WindowPlacement` geometry and application `key=value` state in the same
  `WindowConfig::state_path` file while preserving unknown keys legacy
  placement-only files. `PersistedState::load(path)` is available before
  app construction (e.g. restore `theme` before first frame);
  `Context::state_value` / `set_state_value` / `remove_state_value` query and
  update values at runtime, saved with placement on normal exit.
- **Perceptually spaced chart palette**: `ThemePalette::series` colors for dark
  and light themes reworked in OKLab for clear separation between adjacent
  hues (blue/cyan/green, purple/pink/red) while keeping strong contrast
  against `table_row`, with regression tests.
- **`MenuState::clear_highlight()`**: clears the current highlight without
  closing the menu and returns `true` if an item was highlighted; the next
  `Key::Down` still highlights the first enabled action.

### Fixed
- **Missing-glyph fallback alignment**: using the cached `IDWriteTextLayout`
  fallback for missing primary-font glyphs now anchors each glyph/run to its
  cell grid without shifting neighboring text.
- **Stale menu hover highlights / `MenuState::clear_highlight` interaction**
  updated for the press/drag/release mouse model.
- **Borderless maximized clipping**: maximized borderless client rect is pinned
  to the monitor work area so row 0, controls, bottom row and taskbar remain
  fully visible; restoring returns to the saved normal geometry with native
  rounded corners/shadow.

## v0.10.12

### Fixed
- **SelectState placeholder background**: `SelectState::render_field` now keeps
  the effective field background (normal/hover/active/focused/disabled state)
  for placeholder text while preserving `style.disabled` foreground/modifiers,
  instead of using `style.disabled.bg` and drawing a mismatched strip inside
  the field. Selected text continues to use the effective style unchanged.
  Added a unit test covering normal, hovered, focused, disabled and selected
  field rendering with differing control backgrounds.

## v0.10.11

### Fixed
- **Stale menu hover highlights**: `MenuState::handle_mouse` now clears
  `highlighted` when an open menu receives `MouseKind::Move` outside its
  rect (returning `MenuOutcome::Changed` when a highlight was set; scroll and
  click behavior outside the rect is unchanged). `MenuBarState::close` now
  clears both `active` and `hovered` and returns `true` if either was set, so
  closing a menu never leaves a stale title highlight. Added unit tests for
  both cases.

## v0.10.10

### Added
- **Cross-column row text rect**: `TableState::row_span_rect(&self, layout: &TableLayout, row: usize) -> Option<Rect>`
  returns the full visible-body-width rectangle for a visible data row (same
  geometry as `row_rect`), intended for rendering expanded/detail rows (for
  example Trace signal sub-rows) as one text line across fixed and scrolled
  visible columns. It respects vertical scroll/row height/body clipping,
  excludes the vertical and horizontal scrollbar lanes, and returns `None`
  for hidden rows. Added tests for fixed columns, horizontal scrolling,
  scrollbar-lane exclusion, row height and hidden rows.

## v0.10.9

### Fixed
- **`TableState::set_row_count` no longer pins scrolling to the selected
  row**: it still updates the row count/scroll length, clears selection when
  `len == 0`, and clamps a selected row that is now out of range, but only
  calls `ensure_visible` when the selection was actually clamped. Repeated
  calls with the same or a larger row count (for example while a live Trace
  stream grows each frame) preserve the user's wheel/scrollbar offset even
  when the selected row has been scrolled out of view. Added regression test
  `selected_row_not_pinned_by_repeated_set_row_count`.

## v0.10.8

### Added
- **Configurable window clear / letterbox background**: `WindowConfig::background(Color)`
  (field `WindowConfig::background`, default `Color::Reset` = framework
  default background) sets the initial color used to clear the full client
  area, including pixel margins outside the whole-cell grid on
  fullscreen/maximized/non-integer-fits. `Context::set_background_color(Color)`
  updates it at runtime (dynamic light/dark theme switches); changing the
  color invalidates frame history and triggers a full clear/redraw so exposed
  margins never retain the old color. `Color::Reset` cells also resolve to this
  color, and `RenderOptions::from_window_config` copies it. `Gfx` now bumps its
  target generation on client pixel-size changes so fullscreen/maximized
  resizes clear the newly exposed margins with the background color instead of
  black. Default behavior (unset/`Color::Reset`) is unchanged.

## v0.10.7

### Changed
- **Table vertical rules default to header-only**: `TableStyle` gains
  `vertical_body_lines: bool` (default `false`). `vertical_lines` remains the
  master/header switch (default `true`); header column boundaries and
  left/right edges are drawn by `render_header` / `render_vertical_lines`,
  while data-body vertical rules are drawn by `render_rows` /
  `render_vertical_lines` only when `vertical_body_lines` is explicitly set
  to `true` (behind `vertical_lines`). Default table body has no vertical
  rules. `Theme::dark()` / `Theme::orange()` keep `vertical_lines: true`,
  `vertical_body_lines: false`, `vertical_line: Line::thin(p.border_soft)`.
  Rules still use the boundary-rule layer (`View::vline`), never occupy cells,
  and preserve column widths/text positions, fixed columns, horizontal-scroll
  clipping, and scrollbar lanes. Updated examples/tests/docs.

## v0.10.6

### Added
- **Table resize pointer shape API**: `TableState::pointer_shape_at(layout, x, y) -> PointerShape`
  returns `PointerShape::ResizeHorizontal` over resizable header column
  boundaries (`TableHit::HeaderResize`) or while a column-resize drag is
  active (even outside the table under mouse capture), and
  `PointerShape::Arrow` elsewhere. `TableState::apply_pointer_shape(ctx, layout, x, y)`
  sets the cursor request directly; `TableState::cancel_drag()` clears an
  active drag (also cleared by `Esc` in `TableState::handle_key`).
- **`Context::reset_cursor()`** convenience method resetting the requested
  pointer shape to `PointerShape::Arrow` (use on blur, drag cancel or when
  closing a table/popup). The native Windows backend maps
  `PointerShape::ResizeHorizontal` to `IDC_SIZEWE` and now resets the cursor
  to default arrow on window deactivation (`WM_ACTIVATE` inactive /
  `Event::Blur`) so a resize cursor cannot get stuck.

### Changed
- Updated `examples/p1.rs` and `examples/roxy_like.rs` to use
  `TableState::pointer_shape_at` for table column-resize hover, keep the
  resize cursor during drags, and reset drag/cursor on blur.

## v0.10.5

### Added
- **Table vertical column rules**: `TableStyle` gains `vertical_lines: bool`
  (default `true`) and `vertical_line: Line` (default
  `Line::thin(Color::Reset)`; `Theme::dark()` / `Theme::orange()` use
  `Line::thin(palette.border_soft)`). `TableState::render_vertical_lines`
  draws the left/right table edges and every visible column boundary on cell
  boundaries through the boundary-rule layer (`View::vline`), spanning the
  header and visible body rows, following fixed columns and continuous
  horizontal-scroll clipping without covering scrollbar lanes. Rules never
  occupy cells or change column widths/text positions.
- `TableState::render_rows` and `TableState::render_header` call
  `render_vertical_lines` automatically, so existing table renderers get
  default-on vertical lines without changing call sites; set
  `TableStyle::vertical_lines = false` to disable them. Updated examples,
  `Theme`, README and tests (including rules-layer vs cell-layer assertions).

## v0.10.4

### Added
- **`SelectFolderDialog`** (`file_dialog.rs`, `window` feature on Windows):
  native Windows folder picker built on the shell `IFileOpenDialog` with
  `FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM` (and `FOS_PATHMUSTEXIST` by default)
  so only real filesystem folders are selected. Builder API:
  `SelectFolderDialog::new()` / `Default`,
  `.title(impl Into<String>)`, `.initial_dir(impl Into<PathBuf>)`,
  `.must_exist(bool)` (default `true`),
  `.show(owner: Option<usize>) -> crate::Result<Option<PathBuf>>`; cancelled
  dialogs return `Ok(None)`. Exported from the crate root alongside
  `OpenFileDialog` / `SaveFileDialog`; the `windows` crate now enables
  `Win32_System_Com` and `Win32_UI_Shell` for the shell item dialog.

## v0.10.3

### Added
- **Unified wheel step** (`canvat::WHEEL_STEP` / `ScrollState::WHEEL_STEP` /
  `ListState::WHEEL_STEP = 3` rows/columns per wheel notch).
- **`ScrollState` mouse helpers**: `hit(rect, x, y) -> Option<usize>`,
  `handle_wheel(MouseEvent) -> bool` (vertical `ScrollUp`/`ScrollDown` by 3
  rows), and `handle_mouse(area, MouseEvent) -> bool` (area-gated wheel) for
  stateless popup/document lists.
- **`ListState` mouse control**: `ListEvent::{Scrolled, Selected(usize),
  Activated(usize)}`, `handle_mouse(rect, MouseEvent) -> Option<ListEvent>`
  (3-row wheel scrolling keeping the selection visible, left-click selection,
  left double-click activation via `MouseEvent::clicks`), `handle_wheel`,
  and `scroll_to` / `scroll_by` with clamping and selection visibility.

### Changed
- **Wheel scrolling is 3 rows/columns per notch across canvat list controls**:
  `TableState` vertical wheel (3 rows), `Shift+wheel` / horizontal wheel
  (3 columns), `CommandPaletteState` result-list wheel (3 rows, keeping the
  selection visible), `ListState` wheel (3 rows), and `ScrollAreaState`
  `handle_mouse` wheel default (`handle_wheel(event, step)` still accepts an
  explicit step). `MenuState` keeps its 1-row context-menu wheel behavior.
- Updated README/rustdoc and tests for the unified wheel step, list events and
  ScrollAreaState default.

## v0.10.2

### Added
- **`CommandPaletteState::refilter()`** is now public: re-runs filtering from
  the current `TextInputState` text without replacing the text or resetting
  the input cursor/selection/composition, so callers can edit through
  `input_mut()` and then refresh results. `set_query()` keeps its existing
  behavior (replaces text, moves cursor to end, then refilters).
- **Command palette mouse wheel scrolling**: `CommandPaletteState::handle_mouse`
  handles `MouseKind::ScrollUp` / `ScrollDown` inside the result list rect,
  scrolling one row per event and keeping the selection visible (selection
  stays put while visible and moves to the nearest enabled visible row when
  the viewport scroll would hide it). Returns `PaletteOutcome::Changed` only
  when scroll offset/selection actually changed; boundary/outside/empty-list
  scrolls return `Ignored`; hover and click behavior is unchanged.

## v0.10.1

### Added
- **Menu section/group headings**: `MenuItem::Section { label }` (constructors
  `MenuItem::section(label)` and alias `MenuItem::heading(label)`;
  `MenuItem::is_section`, `MenuItem::label` now returns section labels).
  Sections are non-selectable, skipped by keyboard navigation, typeahead, mouse
  hover/click and `Enter`/`Space` activation, do not count toward
  `MenuState::selectable_count`, and render with their own
  `PopupStyle::section` style (`Theme` uses accent + bold).
- **`PopupStyle` grouping fields**: `section: Style` and `separator: Style`
  (with defaults and `Theme` palette-derived presets) so menus can style group
  headings and separator rules independently.

### Changed
- **Continuous full-row menu highlight**: `MenuState::render` now fills the
  entire selected/highlighted row background (covering the gap between label
  and hint) before drawing label and hint text with selected foreground, for
  mouse hover, keyboard highlight and danger items; `hover`/`selected` style
  semantics (including default reversed styles) are preserved.
  `CommandPaletteState::render` applies the same continuous selected row fill.
- **Clearer menu grouping**: `MenuItem::Separator` now renders with the
  dedicated `separator` style (theme border color) across the inner menu width;
  section headings use the dedicated `section` style. Layout, max-row,
  scrolling, hit testing and keyboard navigation keep sections/separators as
  non-selectable rows. Updated all in-repo `PopupStyle` literals
  (`examples/roxy_like.rs` now demonstrates section headings and separators).

## v0.10.0

### Added
- **Theme palette (`ThemePalette`)** (`theme.rs`): `Theme` gains a public
  `palette: ThemePalette` field with domain-neutral raw tokens shared by the
  framework styles and app-drawn UI: surface hierarchy (`background`,
  `status_bar`, `panel`, `panel_alt`, `header`, `input`, `popup`, `table_row`,
  `table_alt`, `button`, `selection_row`), borders (`border`, `border_soft`),
  text (`text`, `strong`, `muted`, `dim`), semantic colors (`accent`,
  `accent_bg`, `warning`, `warning_bg`, `error`, `error_bg`, `success`,
  `success_bg`, `info`, `info_bg`) and data/chart tokens (`chart_grid`,
  `series: [Color; 8]`, `state_series: [Color; 8]`, `state_bg`,
  `state_neutral`, `state_label: Style`). `ThemePalette::dark()` /
  `ThemePalette::orange()` provide the raw palettes; style helpers
  (`surface`, `background_style`, `status_bar_style`, `panel_style`,
  `panel_alt_style`, `header_style`, `input_style`, `popup_style`,
  `table_row_style`, `table_alt_style`, `button_style`,
  `selection_row_style`) return ready-made `Style`s. Re-exported as
  `canvat::ThemePalette`.

### Changed
- **All `Theme` framework styles derive from `ThemePalette`**:
  `Theme::dark()` / `Theme::orange()` build `control`, `table`, `dialog`,
  `tooltip`, `field`, `popup`, `backdrop` and `markdown` from the same raw
  tokens. Light/dark buttons now use a distinct `palette.button` surface with
  clear contrast against `panel` / table rows (light buttons are no longer
  near-white on white panels), and danger buttons/popups/fields/table
  selection share the semantic palette tokens. Added tests asserting palette
  token consistency and light/dark surface contrast.

## v0.9.0

### Added
- **Pixel-vector bar primitive** (`bar.rs`): `BarStyle` /
  `BarOrientation::{Horizontal, Vertical}` / `BarSegment` draw square,
  flat-filled vector bars through `View::vector` with fractional-cell
  geometry (smooth at pixel resolution on the native Direct2D and off-screen
  backends). Styles hold `track: Fill`, `fill: Fill`, cross-axis `inset` and
  main-axis `end_padding` (no gradients or rounded chrome); defaults match
  `ScrollbarStyle::default`. One implementation covers progress meters
  (`draw_progress(ratio)`, `draw_progress_value(value, max)`, standalone
  `progress_ratio`), scrollbar/drag thumbs (`draw_thumb(start, len)` in lane
  cells), and multi-segment bars (`draw_segments(&[BarSegment])`, each segment
  clamped independently to the inner lane). `BarStyle::from_styles` mirrors
  `ScrollbarStyle::from_styles`. Added `ProgressState::render_vector` to draw
  a progress state as a vector bar; `ProgressState::render` /
  `ProgressOptions` remain the character-cell progress renderer for centered
  labels or character-grid rendering. Bars are vector-only. Added
  `examples/vector_bar.rs`.

### Changed
- **Scrollbar rendering delegates to `BarStyle`**: `ScrollbarStyle` now wraps
  the shared bar primitive (`ScrollbarStyle::bar_style()`,
  `From<ScrollbarStyle> for BarStyle`) and its `draw_vertical` /
  `draw_horizontal` methods call `BarStyle::draw_thumb`. All built-in
  `ScrollState` / `ListState` / `ScrollAreaState` / `TableState` scrollbars use
  the new control while the existing `ScrollbarStyle` public API and behavior
  stay backward compatible.

## v0.8.0

### Added
- **Off-screen rendering & PNG export** (`window` feature, Windows):
  `render_buffer(&Buffer, &RenderOptions) -> Result<Image>` renders any
  `Buffer` off-screen with the same Direct2D + DirectWrite path as the native
  window backend (cell backgrounds, vectors, cell glyphs, BigText, pixel text
  layers and boundary rules) using an `ID2D1DCRenderTarget` backed by a memory
  DIB. `RenderOptions` mirrors `WindowConfig` font settings (`font_height`,
  `font_family`, `cjk_font_family`, `cjk_sizing`, `dpi`, `dpi_aware`,
  `background`) and provides `RenderOptions::from_window_config`.
  `render_buffer_rgba` returns raw RGBA bytes; with the `image` feature
  `render_buffer_png` / `save_buffer_png` encode and save PNG files.
  `Image` gains `to_rgba`, plus `encode_png` / `save_png` under the `image`
  feature. Added `examples/export_png.rs`.
- **Table alternating row stripes**: `TableStyle` gains `row_style` (even
  rows) and `row_alt_style` (odd rows). `TableState::render_rows` paints full
  table-width row backgrounds for visible data rows (including the vertical
  scrollbar lane), with `selected_row_style` taking precedence over the stripe;
  `TableState::row_style_for` resolves the per-row style and `cell_style`
  carries the stripe background for custom cell renderers. `Theme::dark` /
  `Theme::orange` include matching stripe presets; `examples/p1.rs` and
  `examples/roxy_like.rs` use `render_rows` instead of hand-written row fills.
- **Pixel-positioned text layers** (`text_layer.rs`): `TextLayer`,
  `TextLayerOptions` (device-pixel `size`, `bold`, `Align`, optional
  `background`) and `View::vector_text(x, y, text, style, &options)` add
  single-line DirectWrite text anchored at fractional cell coordinates without
  touching the cell grid; `Buffer::text_layers()` exposes them, and
  `View::darken` / `View::cover` clip/dim pieces.

### Changed
- Native window drawing internals now target `ID2D1RenderTarget`, shared by
  the window render target and the off-screen DC render target. The `window`
  feature enables Windows GDI bindings for the off-screen DIB memory surface
  (no GDI drawing APIs are used).

## v0.7.0

### Added
- **Code editor** (`editor.rs`): `CodeEditorState` / `CodeEditorOptions` /
  `CodeEditorStyle` provide a zero-dependency grid-first script editor with
  line-number, breakpoint and fold gutters, current/debug/issue lines,
  syntax-highlight spans, search/replace bar (`Ctrl+F`/`Ctrl+H`, literal
  case/whole-word matching, replace current/all), completion popup (`Alt+/`,
  arrow/Enter/Tab/Esc), signature hints, undo/redo with typing coalescing,
  auto-indent, bracket/quote pairing and skip-over, `Ctrl+/` comment toggle,
  `Tab`/`Shift+Tab` indentation, `Alt+↑/↓` move line, `Shift+Alt+↓` duplicate
  line, mouse click/drag/double-click selection, wheel scrolling, IME preedit
  rendering and `reveal(line, col)`. Language behaviour is injected through
  `CodeLanguage` (`highlight`, `indent_for`, `fold_range`, `comment_tokens`,
  `completions`, `signature`, `outline`, `snippets`); `SimpleLanguage`
  implements C-like highlighting and `brace_fold_range`; `SyntaxKind` /
  `SyntaxSpan` / `SyntaxStyles` model token categories; `EditorEvent` /
  `EditorOutcome` / `EditorMetrics` expose editor events and geometry; added
  `examples/editor.rs` and `assets/editor.png`.

### Changed
- **BigText layout cache LRU**: the native window backend now keeps a bounded
  LRU (512 entries) for cached `IDWriteTextLayout` big-text layouts instead of
  clearing the whole cache when full. Cache hits refresh recency, and only the
  least-recently-used layout is evicted on insertion, so rapidly changing
  numeric labels no longer thrash static unit/title layouts. Public
  `View::big_text` / `BigTextOptions` / `Buffer::big_texts` semantics are
  unchanged; DPI/font format rebuilds still clear the cache.

## v0.6.0

### Added
- **Table sorting three-state cycle & arrow indicators**: `TableState` now
  cycles header clicks through none → ascending → descending → none by default
  (`toggle_sort` returns `None` when sorting is cleared; `TableEvent::SortCleared
  { col }` notifies applications to restore original row order). Use
  `set_clear_sort_on_third_click(false)` / `.clear_sort_on_third_click(false)`
  for the previous two-state toggle; `set_sort(None)` still clears explicitly.
  `TableState::render_header` now appends ` ↑` / ` ↓` instead of ` ^` / ` v`.
- **Precision-touchpad wheel input**: the window backend now handles `WM_MOUSEWHEEL` and `WM_MOUSEHWHEEL`, accumulates high-resolution small wheel deltas into whole scroll steps (preserving the fractional remainder) and supports configurable sensitivity via `WindowConfig::wheel_lines_per_notch(f32)` (default `1.0`, clamped `0.01..=16.0`). `MouseKind` gains `ScrollLeft` / `ScrollRight`; `MouseEvent` gains `wheel_x` / `wheel_y` (standard 120-unit wheel deltas) and `wheel_notches_x()` / `wheel_notches_y()`. `ScrollAreaState` and `TableState` handle horizontal wheel events, and the terminal backend maps crossterm horizontal scroll events to `ScrollLeft` / `ScrollRight`.
- **Big-text layers** (`big_text.rs`): `View::big_text(rect, text, style,
  &BigTextOptions)` and `View::big_text_scaled(x, y, text, scale, style)` add
  grid-anchored `BigTextLayer`s covering an explicit cell rectangle (for
  example 2×2 or 3×3 cells per glyph) without modifying the cell grid.
  `BigTextOptions` controls horizontal/vertical alignment (`Align` / new
  `VAlign`), `BigTextFit::{Fit, Stretch}` and an optional background style.
  The native window backend renders layers at pixel resolution with DirectWrite
  layouts scaled by a Direct2D transform (bold/italic/underline, CJK fallback,
  cached layouts, dirty-region tracking), drawn after cell glyphs and before
  boundary rules. `Buffer::big_texts()` exposes layers; `View::darken` /
  `View::cover` darken or clip big-text pieces; `Buffer::clear` / `fill` clear
  them. Added the `examples/big_text.rs` showcase.
- **Window geometry & startup state**: `WindowConfig::maximized(bool)`,
  `WindowConfig::placement(WindowPlacement)` and
  `WindowConfig::state_path(path)`; `WindowPlacement` stores screen x/y,
  whole-cell cols/rows and maximized state with `parse` / `Display` /
  `load` / `save` helpers. Saved placements are clamped into the primary work
  area on startup, and the last normal geometry + maximized state are saved on
  exit (moving/resizing updates the saved normal rect; fullscreen/minimized
  states do not overwrite it).
- **Layer-local opaque backdrop**: `Backdrop::OpaqueLocal(Style)` and
  `Backdrop::local()` cover only the overlay layer's own rectangle, leaving
  the surrounding base UI untouched; `Backdrop::apply_for_layer(view, bounds,
  layer_rect)` and `LayerStack::paint` use it.

## v0.5.0

### Added
- **Opaque modal backdrops**: `Backdrop::{None, Dim(f32), Opaque(Style)}`
  on `OverlayPolicy` (builder `.backdrop(...)`; modals default to opaque black,
  popups/tooltips to `None`). `View::cover(rect, style)` clears cells, rules and
  vector-layer pieces inside the rect and fills an opaque style; `View::darken`
  remains for translucent dimming. `LayerStack::paint` now applies each layer's
  configured backdrop and no longer takes a global `mask_alpha` parameter;
  examples use the policy backdrop.
- **Rich text / Markdown** (`markdown.rs`): `MarkdownDocument::parse` / `new`,
  `MarkdownStyle`, `MarkdownLayout`, `LinkRegion`, `render_markdown`, and
  `MarkdownLayout::link_at`. Parses headings (`#`–`######`), paragraphs with
  CJK/Latin wrapping, bold/italic (`**`/`__`, `*`/`_`), inline code,
  `[label](url)` links with clickable hit regions, bullet/ordered lists,
  blockquotes, fenced code blocks, horizontal rules and backslash escapes.
  `Theme` gains `backdrop: Backdrop` and `markdown: MarkdownStyle` presets.
- `examples/p1.rs` uses an opaque theme-colored backdrop for its confirm modal;
  `examples/roxy_like.rs` uses the modal policy backdrop.

### Changed
- `OverlayPolicy` / `OverlaySpec` / `OverlayLayer` / `Theme` now compare with
  `PartialEq` (removed `Eq`/`Hash` where `Backdrop::Dim(f32)` is involved).
- `LayerStack::paint` signature is now `paint(view, bounds, draw)`.

## v0.4.0

### Added
- **Theme presets** (`theme.rs`): `Theme::dark()` / `Theme::orange()` bundle
  high-contrast light/dark `ControlStyle`, `TableStyle`, `DialogStyle`,
  `TooltipStyle`, `FieldStyle` and `PopupStyle` presets; `Theme::default()`
  is the dark preset. Tooltip presets keep normal-weight text.

### Changed
- **Continuous table horizontal scrolling**: `TableState` now tracks a
  continuous cell offset (`h_offset`) with `h_scroll()` / `h_scroll_max()`
  (exact overflow `total_scrollable_width - scrollable_view_width`),
  `scroll_h_by(cells)` and `scroll_h_to(cells)`; removed column-snapped
  `scroll_h_columns` / `h_scroll_columns`. `column_span` / `column_rect` /
  `header_cell_rect` / `cell_rect` clip partially visible columns at both
  viewport edges while keeping fixed columns static; `ensure_col_visible`
  scrolls continuously; Shift+wheel scrolls by cells; horizontal scrollbar
  drag/render and character fallback map the same continuous offset to the
  thumb length/movement.

## v0.3.1

### Added
- **Modal masks cover rules and vector layers**: `View::darken` now scales
  cell foreground/background colors, boundary rule colors (`h_rules` /
  `v_rules`) and existing vector layer fills/strokes covered by the mask
  rectangle. Partially covered vector layers are split into clipped pieces so
  only the intersection is darkened; content drawn after `darken` (such as
  the modal's own scrollbars/rules/vectors) keeps full brightness. `Color`
  default constants are centralized for cells, rules and vectors.
- **Tooltip pass-through**: `OverlayPolicy::pass_through` (default `true` for
  `OverlayPolicy::tooltip()`, `false` for popups/modals) and
  `OverlayRoute::ClosedPassThrough(ClosedLayer)` let the dismissing outside
  Down/wheel/Drag event continue to lower layers/base after closing a
  tooltip, so the first click selects the target row. Inside-tooltip clicks
  still route only to the tooltip layer; popups/menus keep consuming outside
  clicks. `examples/p1.rs` and `examples/roxy_like.rs` route through remaining
  layers/base after pass-through closes.
- **Resize pointer shapes**: `PointerShape::ResizeHorizontal` / `ResizeVertical`
  mapped to Win32 `IDC_SIZEWE` / `IDC_SIZENS` for splitters and column
  resizing; `examples/p1.rs` uses them over dividers and header resize handles.

### Changed
- `TooltipStyle` gains `border: Line`; `TooltipState::render` draws an outer
  boundary rule around the tooltip and always renders tooltip text in normal
  weight (the `BOLD` modifier is stripped). `Mods::without` removes modifiers
  from a set. `examples/p1.rs` uses a medium amber tooltip border.

## v0.3.0

### Added
- **Pixel-vector scrollbars** (`scrollbar.rs`): `ScrollbarStyle` draws
  traditional rectangular track/thumb bars through `View::vector` instead of
  character glyphs (the track fills the whole lane rectangle and the thumb is
  a rectangle whose length is exactly proportional to viewport/content).
  `ScrollState::draw_scrollbar`, `ListState::draw_scrollbar`,
  `ScrollAreaState::{draw_v_scrollbar, draw_h_scrollbar, render_scrollbars}`
  and `TableState::render_scrollbars` now clear the lane and draw vector
  scrollbars by default; `ScrollbarStyle::draw_vertical` /
  `draw_horizontal`, `from_styles` and custom fills are public. Thumb geometry
  uses fractional cell coordinates
  (`ScrollState::scrollbar_thumb_frac`,
  `ScrollAreaState::{v_scrollbar_thumb_frac, h_scrollbar_thumb_frac}`) so the
  vector thumb glides smoothly at pixel resolution instead of snapping to
  whole character cells as content scrolls. Character fallbacks remain as
  `draw_scrollbar_chars`,
  `draw_v_scrollbar_chars`, `draw_h_scrollbar_chars`,
  `render_scrollbars_chars` as optional character-cell helpers.
- **Sub-cell mouse precision & smooth scrollbar drag**: `MouseEvent` gains
  `x_frac` / `y_frac` (`1/256` cell, populated from the window backend's
  pixel position) plus `fx()` / `fy()`; the terminal backend reports integer
  cells with zero fractions. `ScrollAreaState` scrollbar dragging and
  `TableState` vertical/horizontal scrollbar dragging now use sub-cell
  pointer positions (preserving the thumb grab offset when dragging the thumb
  and centering the thumb on track clicks), so dragging moves smoothly at
  pixel resolution instead of jumping by whole character cells.
  `ScrollAreaState::is_dragging` / `TableState::is_dragging` expose active
  drags so callers keep forwarding `Drag`/`Up` events outside the widget
  area; the `p1` and `roxy_like` demos now keep scrollbar/column-resize drags
  alive when the pointer leaves the widget.
- **P1 interaction helpers**:
  - `ScrollAreaState` (`widgets.rs`): 2D cell-based scroll state for wide forms
    and documents — horizontal/vertical offsets, `scroll_to` / `scroll_by` /
    `ensure_visible`, visible ranges, scrollbar thumb geometry/rendering for
    both axes, mouse scrollbar drag and wheel scrolling with `Shift+wheel`
    mapped to the horizontal axis.
  - `SplitState` / `SplitOrientation` / `SplitAnchor` / `SplitLayout` /
    `SplitEvent` / `SplitStyle` (`split.rs`): resizable two-pane splits with a
    one-cell divider; start/end-anchored tracked pane size, min/max and
    `min_other` constraints, divider drag (continues outside the area until
    release), double-click reset, keyboard resizing, collapse/expand,
    persisted preferred size and divider rendering.
  - `TooltipState` / `TooltipStyle` (`tooltip.rs`): target-identified hover
    delay, multiline wrapping with max width/lines/ellipsis, follow-updates of
    anchor/text, overlay layer integration (`OverlayKind::Tooltip` +
    `OverlayPolicy::tooltip`), edge flip/clamp, dismissal on clear/click/Esc
    and clearing when the layer is closed externally.
  - `TextFieldState` / `NumericFieldState` / `FieldStyle` / `FieldLayout` /
    `NumericError` (`field.rs`): form field wrapper around `TextInputState`
    with label, placeholder, help/error row, disabled/focused transitions,
    validation error highlight, numeric character filtering, `min`/`max`/`step`
    validation, incremental stepping, paste filtering and live validation.
  - `ConfirmDialog` / `DialogOutcome` / `DialogLayout` / `DialogStyle`
    (`dialog.rs`): lightweight confirm/message dialog helper with wrapped text,
    arbitrary button labels, danger button styling, focus cycling
    (`Tab`/`Shift+Tab`/arrows/`Home`/`End`), `Enter`/`Space` activation,
    `Esc`/outside-press dismissal and size/layout/render helpers.
  - `TextInputOptions::show_cursor(bool)` to hide the cursor cell in unfocused
    wrapper fields.
- **Demo**: `examples/p1.rs` P1 acceptance workbench showing resizable
  three-pane splits with a bottom report, table-cell and help-marker tooltips,
  2D-scrolled event log (`Shift+wheel`), `TextFieldState` /
  `NumericFieldState` validation and a `ConfirmDialog` modal.
- README / README.en documentation for all P1 helpers.

### Fixed
- `TableState::layout` no longer force-scrolls the selected row back into
  view on every layout call; wheel, scrollbar drag and `scroll_rows_by` /
  `scroll_rows_to` can now scroll beyond the selected row while keeping the
  selection intact.

## v0.2.0-alpha.7

### Added
- **Overlay / layer stack** (`overlay.rs`): `LayerStack<F>`,
  `OverlaySpec` (`modal` / `popup` / `tooltip`), `OverlayPolicy`
  (outside click, `Esc`, resize, blur), `OverlayLayer`,
  `OverlayRoute::{Base, Layer, Consumed, Closed}`, `ClosedLayer`,
  `PopupPlacement` including automatic flip/clamp via `place_overlay`,
  `on_resize` / `on_blur` dismissal, `restore_focus` tokens, and
  `View::darken` for modal modal-dimming masks. Presses/wheel outside dismiss
  popups; the matching button release does not.
- **Selectors** (`controls.rs`): `PopupStyle`, `SelectState` (searchable
  single-select with 100+ option filtering, keyboard navigation, mouse
  commit, column/row layout flipping near edges) and `MultiSelectState`
  (searchable checklist, `[x]`/`[ ]`, checked summary, stays open on toggle).
- **Menus & palette** (`menu.rs`): `MenuItem` (label, hint, separator,
  disabled, danger), `MenuState` (shared dropdown + context menu interaction,
  edge layout, keyboard/mouse/typeahead), `MenuBarState` (top bar hit/hover/
  click/switch), `CommandPaletteState` + `CommandItem` (query input, filtered
  command list, keyboard/mouse activation) and `PaletteOutcome`.
- **Virtualized table** (`table.rs`): `TableColumn` (width, min/max,
  alignment, sortable, resizable), `TableStyle`, `TableLayout`, `TableHit`,
  `TableEvent`, `TableState` with 10,000-row virtualization, fixed header and
  fixed leading columns, horizontal (column-snapped) + vertical scrolling and
  scrollbar rendering, row/cell selection, sort state/toggle, mouse click,
  double-click, right-click, wheel/Shift+wheel, scrollbar drag, header column
  resize drag, keyboard navigation and app-drawn cell styles.
- **File dialogs & drag-drop**: `OpenFileDialog` / `SaveFileDialog` /
  `FileDialogFilter` (Windows `comdlg32`, modal owned dialogs, multi-select,
  filters, initial dir/file, default extension, overwrite prompt, cancel
  returns `Ok(None)`); `Event::FilesDropped(Vec<PathBuf>)` via
  `WM_DROPFILES` + `DragAcceptFiles`.
- **Window lifecycle**: `Context::set_title` / `Event::CloseRequested` +
  `Context::cancel_close`; `WindowConfig::icon_path` / `icon_resource`;
  `Context::raw_window_handle`; `MouseEvent::clicks` with `WM_*DBLCLK` and
  terminal double-click synthesis; mouse capture on button down/up.
- **Background wake**: `RepaintHandle` / `Context::repaint_handle` /
  `request_repaint` and `Event::Wake` (coalesced `PostMessage` on the window
  backend; bounded poll on the terminal backend) plus `Event::Blur` on window
  deactivation.
- **Demo**: `examples/roxy_like.rs` ROXY-like AUTOSAR workbench P0 acceptance
  demo (menus, context menu, palette, selectors, virtual table, modal editor
  with nested popups, tooltip, file dialogs, drop, dirty title, close
  confirmation, icon, background wake) + `assets/roxy_like.png` and
  `assets/roxy_like.ico`; README/README.en documentation for all new APIs.

### Changed
- Default primary font now prefers `Sarasa Fixed SC` (Latin + CJK from one
  family). If unavailable, the existing `Consolas` → `Cascadia Mono` →
  `Cascadia Code` → `JetBrains Mono` → `Courier New` chain with the
  `SimHei` → `Microsoft YaHei` → `NSimSun` → `SimSun` → `MS Gothic` CJK
  fallback is used unchanged.

## v0.2.0-alpha.6

### Added
- Widget/control states + render helpers in `widgets.rs`:
  - `ControlStyle` (normal / hover / active / focused / disabled).
  - `ButtonState`: hover/press/focus/enabled, click via mouse, `Enter`/`Space` activation, centered label rendering.
  - `CheckboxState`: checked toggle via mouse or keyboard, `[x]` / `[ ]` rendering.
  - `SwitchState`: on/off toggle, `[ ON ]` / `[ OFF]` rendering.
  - `RadioGroupState`: vertical option column with wrapping arrow/Home/End navigation, hit testing, mouse selection and `(*)` / `( )` rendering.
  - `SliderState`: min/max/step/value, keyboard increments/pages/Home/End, click/drag positioning, `━`/`●`/`─` bar rendering.
  - `ProgressState` + `ProgressOptions`: value/ratio/percent, configurable filled/track characters and styles, centered percentage label.
  - `TabsState`: owned tab labels, selection/move/keyboard/mouse handling, hit testing and padded tab rendering.
- `examples/widgets.rs` widget gallery demo (native window mode) and
  `assets/widgets.png` screenshot, exercising mouse hover/click/drag, focus
  cycling, keyboard activation/adjustment and pointer shapes.
- README / README.en control API overview and gallery documentation.

## v0.2.0-alpha.5

### Added
- `attach_parent_console()`: helper for Windows GUI-subsystem binaries that
  also support CLI modes; attaches only when standard output/error handles are
  missing, so terminal output works while redirected handles are preserved.
- Demo examples (`input`, `bilingual`, `bloomberg`) are linked with
  `windows_subsystem = "windows"` when the `window` feature is enabled on
  Windows, so launching the native window never opens a console window.
- `run_window` detaches and closes a console window owned solely by the
  process (for example a console-subsystem app started from Explorer), while
  leaving a console shared with a parent shell untouched.
- `Event::Composition(Option<String>)`: IME preedit updates delivered by the
  native window backend (`Some` while composing, `None` when cleared/ended).
- `TextInputState::{set_composition, clear_composition, composition}` and
  `TextInputOptions::composition_style`: inline IME preedit drawn at the caret
  in the application's own font (default style: text style + underline). The
  suffix shifts right, placeholder/cursor are hidden while composing, and
  `TextInputState::render` anchors the candidate window at the end of the
  preedit.
- `View::set_ime_position(col, row)` and `Buffer::ime_position()`: frame
  metadata reporting the caret cell for the IME anchor (reset by
  `Buffer::clear`/`Buffer::fill`).
- Native window backend anchors the candidate window to that cell via
  `ImmSetCompositionWindow` + `ImmSetCandidateWindow`, so Chinese/CJK candidate
  windows follow the caret while editing, scrolling and soft-wrapping.
- Interactive input demo handles `Event::Composition` so Chinese/Japanese/Korean
  IME raw input (pinyin, shuangpin, ...) appears inline in the search field.

### Changed
- The native window backend hides the default small IME composition window
  (`WM_IME_SETCONTEXT` clears `ISC_SHOWUICOMPOSITIONWINDOW`), reads
  `GCS_COMPSTR`/`GCS_RESULTSTR` on `WM_IME_COMPOSITION`, and commits result
  strings as normal character events.

## v0.2.0-alpha.4

### Added
- `TextInputState::render` with `TextInputOptions` (`CursorShape`, placeholder,
  password mask, selection styles, cursor blink, optional background clearing)
  and `InputMetrics` return value.
- Soft wrapping for multi-line inputs (`TextInputState::soft_wrap(true)`):
  visual-line cursor movement, wrap affinity at line boundaries, and wrapped
  rendering.
- Clipboard copy/cut for text input: `TextInputState::copy_selection`,
  `cut_selection`, and `Context::set_clipboard(text)`.
  - Window backend writes `CF_UNICODETEXT` (`SetClipboardData`).
  - Terminal backend emits best-effort OSC 52 sequences.
- Window configuration: `WindowConfig::min_size(cols, rows)` (enforced via
  `WM_GETMINMAXINFO`, `WM_SIZING` and `WM_SIZE`), `.borderless(bool)` and
  `.fullscreen(bool)`.
- Runtime window controls: `Context::set_cursor(PointerShape)` (arrow / I-beam /
  hand / crosshair / wait / hidden) and `Context::set_fullscreen(bool)`.
- Interactive input demo updated to use the framework render helper, copy/cut
  shortcuts, minimum window size, pointer shape switching and F11 fullscreen.

### Changed
- `Ctrl+C` is no longer force-treated as quit by the terminal/window backends;
  it is delivered as a normal `KeyEvent` so applications can implement copy
  behavior (the demos still quit via `Esc`/`Q` or when nothing is selected).
- `Context` gained private command fields for clipboard, pointer shape and
  fullscreen requests (constructed only through the backend).

## v0.2.0-alpha.3

### Added
- `TextInputState` (`src/input.rs`): single/multi-line editing, Unicode cluster
  cursor movement, selection, paste, horizontal/vertical viewport scrolling,
  blink timing and keyboard handling.
- `examples/input.rs` interactive input/filter demo and screenshot.
- Wrapping polish: CJK kinsoku punctuation rules, `WhitespaceMode`
  (`Preserve`/`Collapse`/`Ignore`), configurable tab stops, styled ellipsis,
  combining-mark/ZWJ cluster preservation, `wrap_text_with` and
  `wrap_line_count_with`.

### Fixed
- Text wrapping keeps combining marks and ZWJ sequences attached to their base
  characters.

## v0.2.0-alpha.2

### Added
- Configurable window fonts: `WindowConfig::font_family`,
  `cjk_font_family` and `cjk_sizing(CjkSizing::{Fill, Center, Natural})`.
- Framework text wrapping APIs: `TextSpan`, `WrapOptions`,
  `View::print_wrapped`, `View::print_wrapped_spans`, `wrap_text`,
  `wrap_line_count`, `wrap_spans_line_count`.
- `ListState` and `ScrollState` primitives (selection, viewport, hit testing,
  scrollbar drawing).
- Window clipboard paste (`WM_PASTE` / `Ctrl+V` -> `Event::Paste`),
  `WM_IME_CHAR` and `WM_UNICHAR` text input.
- Cargo metadata (`repository`, `homepage`, `keywords`, `categories`, `readme`)
  and English README.

## v0.2.0-alpha.1

### Added
- Initial public alpha release.
- Core: grid-first `Buffer`/`View` drawing API, `Cell`, `Style`, `Color`,
  `Rect`, layout solver, boundary grid rules, vector regions, images and
  `BrailleCanvas`.
- Direct2D + DirectWrite native window backend with DPI awareness, whole-cell
  sizing, dirty-region incremental rendering and batched glyph runs.
- Crossterm ANSI terminal backend with incremental cell diff output.
- Unified `Error` / `Result` types.
- Examples: `bloomberg.rs` (CANVAT PRO) and `bilingual.rs` (CJK/Latin
  typesetting demo).
