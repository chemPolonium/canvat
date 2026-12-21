# Changelog

All notable changes to `canvat`. The project is in **alpha**: breaking changes
are allowed and expected between releases.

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
- `examples/widgets.rs` widget gallery demo (window/terminal/dump modes) and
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
