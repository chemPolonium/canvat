//! Editable text input state with Unicode-aware cursor movement, selection,
//! viewport scrolling, mouse selection, focus state and blink timing.
//!
//! Focused inputs (`set_focused(true)` / default) draw the configured blinking
//! cursor; unfocused inputs automatically draw a static muted/gray cursor
//! derived from the render options (overridable via
//! [`TextInputOptions::unfocused_cursor_style`]), so multiple inputs rendered
//! side by side clearly show which one is active.
//!
//! Cursor positions and selection ranges are expressed in **char indices**
//! (Unicode scalar values), never byte offsets. Editing operations handle
//! combining marks, ZWJ sequences, CJK wide characters and non-BMP characters
//! as single clusters.
//!
//! Mouse support is available through [`TextInputState::handle_mouse`] (or
//! [`TextInputState::handle_mouse_rendered`] using the rectangle recorded by
//! [`TextInputState::render`]): left click positions the caret, drag selects,
//! double-click selects a word, and [`TextInputState::index_at_point`] maps
//! cell coordinates to cluster boundaries accounting for wrapping and
//! scrolling.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Color, Rect, Style, TextInputOptions, TextInputState};
//!
//! let text = Style::new().fg(Color::hex(0x1B2233));
//! let placeholder = Style::new().fg(Color::hex(0x8A93A6));
//! let cursor = Style::new()
//!     .fg(Color::hex(0xFFFFFF))
//!     .bg(Color::hex(0x5D6BA8));
//! let opts = TextInputOptions::default()
//!     .styles(text, Style::new().reversed(), placeholder, cursor)
//!     .background(Style::new().bg(Color::hex(0xF4F6FB)));
//!
//! let mut active = TextInputState::new().focused(true);
//! let mut inactive = TextInputState::new().focused(false);
//! active.insert("EngineSpeed");
//! inactive.insert("VehicleSpeed");
//!
//! let mut buf = Buffer::new(24, 2);
//! {
//!     let mut view = buf.view();
//!     active.render(&mut view, Rect::new(0, 0, 16, 1), 0, &opts);
//!     inactive.render(&mut view, Rect::new(0, 1, 16, 1), 0, &opts);
//! }
//! // The focused input uses the configured cursor style and blinks; the
//! // unfocused input automatically uses a static muted style instead.
//! assert_eq!(buf.cell(11, 0).style, cursor);
//! assert_ne!(buf.cell(12, 1).style, cursor);
//! ```

use crate::app::{Key, KeyEvent, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, char_width, text_width};
use crate::color::Color;
use crate::rect::Rect;
use crate::style::Style;

fn char_count(s: &str) -> usize {
    s.chars().count()
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn is_cluster_extend(ch: char) -> bool {
    let c = ch as u32;
    ch == '\u{200D}'
        || (0x1F3FB..=0x1F3FF).contains(&c)
        || (0xE0020..=0xE007F).contains(&c)
        || (ch != '\n' && ch != '\r' && ch != '\t' && char_width(ch) == 0)
}

/// Cluster boundaries of `s` as `(start_char, end_char)` pairs.
fn clusters(s: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let start = i;
        i += 1;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '\n' {
                break;
            }
            if is_cluster_extend(ch) || chars[i - 1] == '\u{200D}' {
                i += 1;
            } else {
                break;
            }
        }
        out.push((start, i));
    }
    out
}

fn cluster_before(s: &str, char_idx: usize) -> usize {
    let cl = clusters(s);
    for (start, end) in cl {
        if end >= char_idx {
            return if start < char_idx { start } else { char_idx };
        }
    }
    char_idx
}

fn cluster_after(s: &str, char_idx: usize) -> usize {
    let cl = clusters(s);
    for (start, end) in cl {
        if end > char_idx {
            return if start <= char_idx { end } else { start };
        }
    }
    char_idx
}

fn is_ascii_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn line_clusters(chars: &[char], start: usize, end: usize) -> Vec<(usize, usize, u16)> {
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        let s = i;
        i += 1;
        while i < end && (is_cluster_extend(chars[i]) || chars[i - 1] == '\u{200D}') {
            i += 1;
        }
        let w: u16 = chars[s..i].iter().map(|&c| char_width(c)).sum();
        out.push((s, i, w));
    }
    out
}

struct WrapTok {
    is_word: bool,
    cl_start: usize,
    cl_end: usize,
    start: usize,
    end: usize,
    width: usize,
}

fn wrap_input_line(
    chars: &[char],
    start: usize,
    end: usize,
    max: usize,
    out: &mut Vec<VisualLine>,
) {
    if start == end {
        out.push(VisualLine { start, end });
        return;
    }
    let cl = line_clusters(chars, start, end);
    let mut toks: Vec<WrapTok> = Vec::new();
    let mut i = 0usize;
    while i < cl.len() {
        let (s, e, w) = cl[i];
        if chars[s] == ' ' || w > 1 || e - s > 1 {
            toks.push(WrapTok {
                is_word: false,
                cl_start: i,
                cl_end: i + 1,
                start: s,
                end: e,
                width: w as usize,
            });
            i += 1;
        } else {
            let cs = i;
            let ts = s;
            let mut te = e;
            let mut tw = w as usize;
            i += 1;
            while i < cl.len() {
                let (s2, e2, w2) = cl[i];
                if chars[s2] != ' ' && w2 == 1 && e2 - s2 == 1 {
                    te = e2;
                    tw += w2 as usize;
                    i += 1;
                } else {
                    break;
                }
            }
            toks.push(WrapTok {
                is_word: true,
                cl_start: cs,
                cl_end: i,
                start: ts,
                end: te,
                width: tw,
            });
        }
    }
    let mut cur_start = start;
    let mut cur_end = start;
    let mut cur_w = 0usize;
    for tok in toks {
        if cur_w > 0 && cur_w + tok.width > max {
            out.push(VisualLine {
                start: cur_start,
                end: cur_end,
            });
            cur_start = tok.start;
            cur_end = tok.start;
            cur_w = 0;
        }
        if tok.is_word && tok.width > max {
            for (cs, ce, cw) in &cl[tok.cl_start..tok.cl_end] {
                let cw = *cw as usize;
                if cur_w > 0 && cur_w + cw > max {
                    out.push(VisualLine {
                        start: cur_start,
                        end: cur_end,
                    });
                    cur_start = *cs;
                    cur_w = 0;
                }
                if cur_w == 0 {
                    cur_start = *cs;
                }
                cur_end = *ce;
                cur_w += cw;
            }
            continue;
        }
        if cur_w == 0 {
            cur_start = tok.start;
        }
        cur_end = tok.end;
        cur_w += tok.width;
    }
    out.push(VisualLine {
        start: cur_start,
        end: cur_end,
    });
}

fn visual_lines(chars: &[char], width: u16, soft_wrap: bool) -> Vec<VisualLine> {
    let mut out = Vec::new();
    if !soft_wrap || width == 0 {
        let mut start = 0usize;
        for (i, &ch) in chars.iter().enumerate() {
            if ch == '\n' {
                out.push(VisualLine { start, end: i });
                start = i + 1;
            }
        }
        out.push(VisualLine {
            start,
            end: chars.len(),
        });
        return out;
    }
    let max = width as usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\n' {
            wrap_input_line(chars, start, i, max, &mut out);
            start = i + 1;
        }
        i += 1;
    }
    wrap_input_line(chars, start, chars.len(), max, &mut out);
    out
}

/// Rendered cell width of the text cluster under `cursor` on `line_idx`, or
/// `None` when the cursor sits on blank space / an empty line.
fn cursor_cluster_width(
    chars: &[char],
    lines: &[VisualLine],
    cursor: usize,
    line_idx: usize,
) -> Option<u16> {
    let line = *lines.get(line_idx)?;
    if cursor < line.start || cursor >= line.end {
        return None;
    }
    for (cs, ce, cw) in line_clusters(chars, line.start, line.end) {
        if cursor >= cs && cursor < ce && cw > 0 {
            return Some(cw);
        }
    }
    None
}

fn layout_cursor(
    chars: &[char],
    cursor: usize,
    width: u16,
    soft_wrap: bool,
    affinity_up: bool,
) -> (usize, usize, u16) {
    let lines = visual_lines(chars, width, soft_wrap);
    let cursor = cursor.min(chars.len());
    let mut chosen = lines.len().saturating_sub(1);
    for (i, line) in lines.iter().enumerate() {
        if cursor < line.end {
            chosen = i;
            break;
        }
        if cursor == line.end {
            if i + 1 < lines.len() && lines[i + 1].start == cursor && lines[i + 1].end > cursor {
                if affinity_up {
                    chosen = i;
                    break;
                }
                continue;
            }
            chosen = i;
            break;
        }
    }
    let line = lines[chosen];
    let from = line.start.min(cursor);
    let to = cursor.min(line.end).max(from);
    let col: u16 = chars[from..to]
        .iter()
        .map(|&c| char_width(c))
        .fold(0u16, |a, b| a.saturating_add(b));
    (chosen, chosen, col)
}

/// Cursor drawing style for [`TextInputState::render`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    /// Solid block highlighting the glyph under the cursor cell. The block
    /// preserves the character (including masked glyphs and whole wide
    /// characters); blank cells are drawn as a space block.
    #[default]
    Block,
    /// Thin vertical bar glyph (`▏`).
    Bar,
    /// Underline glyph (`▁`).
    Underline,
}

/// Options for [`TextInputState::render`].
#[derive(Clone, Debug)]
pub struct TextInputOptions<'a> {
    /// Style for normal text.
    pub text_style: Style,
    /// Style for selected text.
    pub selection_style: Style,
    /// Style for placeholder text (shown when the input is empty).
    pub placeholder_style: Style,
    /// Style for the focused cursor (foreground/background colors, modifiers).
    /// Applied with overlay semantics: `Reset` colors inherit the underlying
    /// cell colors, and the block shape preserves the glyph under the cursor.
    pub cursor_style: Style,
    /// Optional style for an unfocused input's cursor. `None` automatically
    /// derives a muted/gray, static cursor from [`placeholder_style`],
    /// [`text_style`] and [`background`]; set this to override that derivation.
    ///
    /// [`placeholder_style`]: Self::placeholder_style
    /// [`text_style`]: Self::text_style
    /// [`background`]: Self::background
    pub unfocused_cursor_style: Option<Style>,
    /// Cursor shape.
    pub cursor_shape: CursorShape,
    /// Optional placeholder text.
    pub placeholder: Option<&'a str>,
    /// Optional password mask character. Each cell of the original glyph is
    /// drawn as one mask character.
    pub mask: Option<char>,
    /// Cursor blink half-period in ticks (`0` disables blinking).
    pub blink_half_period: u32,
    /// Optional background style; when set, the whole input rectangle is
    /// cleared with spaces in this style before drawing.
    pub background: Option<Style>,
    /// Style for IME composition (preedit) text drawn inline at the caret.
    /// `None` uses `text_style` with an underline.
    pub composition_style: Option<Style>,
    /// Whether to draw the cursor cell. Default: `true`. Focused inputs draw
    /// the configured blinking cursor; unfocused inputs draw a static muted
    /// cursor. Set to `false` to hide the cursor completely.
    pub show_cursor: bool,
}

impl Default for TextInputOptions<'_> {
    fn default() -> Self {
        Self {
            text_style: Style::DEFAULT,
            selection_style: Style::new().reversed(),
            placeholder_style: Style::new().dim(),
            cursor_style: Style::new().reversed(),
            unfocused_cursor_style: None,
            cursor_shape: CursorShape::Block,
            placeholder: None,
            mask: None,
            blink_half_period: 5,
            background: None,
            composition_style: None,
            show_cursor: true,
        }
    }
}

impl<'a> TextInputOptions<'a> {
    /// Set styles for text, selection, placeholder and cursor.
    pub fn styles(
        mut self,
        text: Style,
        selection: Style,
        placeholder: Style,
        cursor: Style,
    ) -> Self {
        self.text_style = text;
        self.selection_style = selection;
        self.placeholder_style = placeholder;
        self.cursor_style = cursor;
        self
    }

    /// Set the cursor shape.
    pub const fn cursor_shape(mut self, shape: CursorShape) -> Self {
        self.cursor_shape = shape;
        self
    }

    /// Set a custom style for the cursor while the input is unfocused.
    /// Without an override, unfocused cursors derive a muted/gray static style
    /// from the placeholder, text and background styles.
    ///
    /// # Example
    ///
    /// ```
    /// use canvat::{Color, Style, TextInputOptions};
    ///
    /// let opts = TextInputOptions::default().unfocused_cursor_style(
    ///     Style::new().fg(Color::hex(0xF4F6FB)).bg(Color::hex(0x8A93A6)),
    /// );
    /// assert!(opts.unfocused_cursor_style.is_some());
    /// ```
    pub const fn unfocused_cursor_style(mut self, style: Style) -> Self {
        self.unfocused_cursor_style = Some(style);
        self
    }

    /// Set placeholder text.
    pub const fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = Some(placeholder);
        self
    }

    /// Set a password mask character.
    pub const fn mask(mut self, mask: char) -> Self {
        self.mask = Some(mask);
        self
    }

    /// Set the cursor blink half-period in ticks (`0` = always visible).
    pub const fn blink_half_period(mut self, ticks: u32) -> Self {
        self.blink_half_period = ticks;
        self
    }

    /// Clear `rect` with spaces in `style` before drawing.
    pub const fn background(mut self, style: Style) -> Self {
        self.background = Some(style);
        self
    }

    /// Set a custom style for IME composition (preedit) text.
    pub const fn composition_style(mut self, style: Style) -> Self {
        self.composition_style = Some(style);
        self
    }

    /// Show or hide the cursor cell.
    pub const fn show_cursor(mut self, show: bool) -> Self {
        self.show_cursor = show;
        self
    }

    /// Resolve the unfocused cursor style: use the explicit override when set,
    /// otherwise derive a muted/gray style from the placeholder/text/background
    /// styles. Block cursors become a soft filled block (muted background,
    /// surface-colored glyph); `Bar` / `Underline` cursors use the muted ink
    /// directly (dimmed when derived from regular text ink).
    fn resolved_unfocused_cursor_style(&self) -> Style {
        if let Some(style) = self.unfocused_cursor_style {
            return style;
        }
        let (mut muted, derived_from_text) = if self.placeholder_style.fg != Color::Reset {
            (self.placeholder_style.fg, false)
        } else if self.text_style.fg != Color::Reset {
            (self.text_style.fg, true)
        } else {
            (Color::rgb(128, 128, 128), false)
        };
        if derived_from_text {
            // Mirror renderer DIM (55% foreground) instead of using regular
            // text ink as a full-strength filled cursor block.
            let (r, g, b) = muted.resolve((128, 128, 128));
            muted = Color::rgb(
                (r as f32 * 0.55) as u8,
                (g as f32 * 0.55) as u8,
                (b as f32 * 0.55) as u8,
            );
        }
        let surface = self
            .background
            .map(|style| style.bg)
            .filter(|color| *color != Color::Reset)
            .or_else(|| (self.text_style.bg != Color::Reset).then_some(self.text_style.bg))
            .unwrap_or(Color::Reset);
        match self.cursor_shape {
            CursorShape::Block => Style::new().fg(surface).bg(muted),
            CursorShape::Bar | CursorShape::Underline => Style::new().fg(muted).bg(surface),
        }
    }
}

/// Metrics returned by [`TextInputState::render`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputMetrics {
    /// Cursor row relative to the top of the input rectangle.
    pub cursor_row: u16,
    /// Cursor column in cells relative to the left of the input rectangle.
    pub cursor_col: u16,
    /// First visible row (visual/logical depending on soft wrap).
    pub scroll_row: usize,
    /// First visible column in cells.
    pub scroll_col: u16,
}

#[derive(Clone, Copy)]
struct VisualLine {
    start: usize,
    end: usize,
}

#[derive(Clone, Copy)]
struct HitPoint {
    index: usize,
    affinity_up: bool,
    /// Character index of the cluster under the pointer, if any.
    char_index: Option<usize>,
}

/// Editable text input state.
///
/// # Example
///
/// ```
/// use canvat::{Buffer, Color, Rect, Style, TextInputOptions, TextInputState};
///
/// let mut active = TextInputState::new(); // focused by default
/// let mut inactive = TextInputState::new().focused(false);
/// active.insert("EngineSpeed");
/// inactive.insert("VehicleSpeed");
///
/// let opts = TextInputOptions::default()
///     .styles(
///         Style::new().fg(Color::hex(0x1B2233)),
///         Style::new().reversed(),
///         Style::new().fg(Color::hex(0x8A93A6)),
///         Style::new().fg(Color::hex(0xFFFFFF)).bg(Color::hex(0x5D6BA8)),
///     )
///     .background(Style::new().bg(Color::hex(0xF4F6FB)));
/// let mut buf = Buffer::new(24, 2);
/// let mut view = buf.view();
/// active.render(&mut view, Rect::new(0, 0, 16, 1), 0, &opts);
/// inactive.render(&mut view, Rect::new(0, 1, 16, 1), 0, &opts);
/// assert!(active.is_focused());
/// assert!(!inactive.is_focused());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputState {
    text: String,
    /// Cursor position in Unicode scalar values (`0..=char_count`).
    cursor: usize,
    /// Selection anchor in char indices; `None` when there is no selection.
    anchor: Option<usize>,
    multiline: bool,
    soft_wrap: bool,
    /// When the cursor sits on a soft-wrap boundary, show it at the end of the
    /// previous visual line (upstream) instead of the start of the next one.
    wrap_affinity_up: bool,
    scroll_row: usize,
    scroll_col: u16,
    viewport_w: u16,
    viewport_h: u16,
    last_activity_tick: u64,
    /// Active IME composition (preedit) drawn inline at the caret; empty when
    /// not composing.
    composition: String,
    /// Last non-empty rectangle passed to [`TextInputState::render`].
    last_rect: Option<Rect>,
    /// True while a left-button press/drag selection is in progress.
    mouse_dragging: bool,
    /// Whether this input is focused/active. Focused inputs use the configured
    /// blinking cursor; unfocused inputs use a static muted cursor.
    focused: bool,
    /// Set when focus transitions to focused so the next render starts a fresh
    /// visible blink phase instead of inheriting a stale hidden phase.
    blink_reset_pending: bool,
}

impl Default for TextInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl TextInputState {
    /// Create an empty single-line, focused input state.
    ///
    /// Focused inputs keep the configured blinking cursor. Call
    /// [`set_focused(false)`](Self::set_focused) (or use
    /// [`focused(false)`](Self::focused)) for an inactive input, which draws a
    /// static muted/gray cursor automatically.
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            anchor: None,
            multiline: false,
            soft_wrap: false,
            wrap_affinity_up: false,
            scroll_row: 0,
            scroll_col: 0,
            viewport_w: 0,
            viewport_h: 0,
            last_activity_tick: 0,
            composition: String::new(),
            last_rect: None,
            mouse_dragging: false,
            focused: true,
            blink_reset_pending: false,
        }
    }

    /// Create an input state prefilled with `text` and the cursor at the end.
    pub fn with_text(text: impl AsRef<str>) -> Self {
        let mut state = Self::new();
        state.set_text(text.as_ref());
        state
    }

    /// Enable or disable multi-line editing (default: single-line).
    pub fn multiline(mut self, enabled: bool) -> Self {
        self.multiline = enabled;
        if !enabled {
            self.text = self.text.replace('\n', " ");
            self.cursor = self.cursor.min(char_count(&self.text));
            self.anchor = None;
            self.scroll_row = 0;
            self.viewport_h = self.viewport_h.min(1);
            self.ensure_cursor_visible();
        }
        self
    }

    /// Enable or disable soft wrapping in multi-line mode. When enabled,
    /// long logical lines wrap at the viewport width and vertical movement
    /// (Up/Down) operates on visual rows.
    pub fn soft_wrap(mut self, enabled: bool) -> Self {
        self.soft_wrap = enabled;
        self.scroll_col = 0;
        self.ensure_cursor_visible();
        self
    }

    /// True if multi-line mode is enabled.
    pub const fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// True if soft wrapping is enabled.
    pub const fn is_soft_wrap(&self) -> bool {
        self.soft_wrap
    }

    /// Whether this input is currently focused/active.
    ///
    /// Focused inputs draw [`TextInputOptions::cursor_style`] and blink;
    /// unfocused inputs draw a static muted/gray cursor.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set focus state.
    ///
    /// Transitioning from unfocused to focused schedules a fresh visible blink
    /// phase on the next [`render`](Self::render) call (avoiding a stale hidden
    /// phase). Focus changes do not require re-creating the input state.
    pub fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            if focused {
                self.blink_reset_pending = true;
            }
        }
    }

    /// Builder-style variant of [`set_focused`](Self::set_focused).
    pub fn focused(mut self, focused: bool) -> Self {
        self.set_focused(focused);
        self
    }

    /// Current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the text (normalized for the current input mode), clear the
    /// selection and IME composition, and move the cursor to the end.
    pub fn set_text(&mut self, text: impl AsRef<str>) {
        self.text = self.normalize(text.as_ref());
        self.cursor = char_count(&self.text);
        self.anchor = None;
        self.mouse_dragging = false;
        self.scroll_row = 0;
        self.scroll_col = 0;
        self.composition.clear();
        self.ensure_cursor_visible();
    }

    /// Set the IME composition (preedit) text shown inline at the caret
    /// without modifying [`text`](Self::text). An empty string clears it.
    ///
    /// Usually called from an [`Event::Composition`](crate::Event::Composition)
    /// handler; [`TextInputState::render`] draws it at the cursor using
    /// [`TextInputOptions::composition_style`] (by default the text style with
    /// an underline) and keeps the candidate window beside it.
    pub fn set_composition(&mut self, text: impl Into<String>) {
        self.composition = text.into();
    }

    /// Clear the IME composition (preedit) text.
    pub fn clear_composition(&mut self) {
        self.composition.clear();
    }

    /// Active IME composition (preedit) text, if any.
    pub fn composition(&self) -> Option<&str> {
        if self.composition.is_empty() {
            None
        } else {
            Some(&self.composition)
        }
    }

    /// Cursor position as a Unicode scalar index (`0..=char_count`).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Current selection as normalized char index range `(start, end)`.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            None
        } else if anchor < self.cursor {
            Some((anchor, self.cursor))
        } else {
            Some((self.cursor, anchor))
        }
    }

    /// Text of the current selection.
    pub fn selected_text(&self) -> Option<&str> {
        let (start, end) = self.selection()?;
        let a = char_to_byte(&self.text, start);
        let b = char_to_byte(&self.text, end);
        self.text.get(a..b)
    }

    /// Select the entire text.
    pub fn select_all(&mut self) {
        let n = char_count(&self.text);
        if n == 0 {
            self.anchor = None;
            self.cursor = 0;
        } else {
            self.anchor = Some(0);
            self.cursor = n;
        }
        self.mouse_dragging = false;
    }

    /// Select the char index range `start..end` (clamped and reordered as
    /// needed). An empty range clears the selection and places the cursor at
    /// `start`.
    pub fn select_range(&mut self, start: usize, end: usize) {
        let n = char_count(&self.text);
        let start = start.min(n);
        let end = end.min(n);
        self.mouse_dragging = false;
        if start == end {
            self.cursor = start;
            self.anchor = None;
        } else {
            let (lo, hi) = if start < end {
                (start, end)
            } else {
                (end, start)
            };
            self.anchor = Some(lo);
            self.cursor = hi;
        }
        self.ensure_cursor_visible();
    }

    /// Copy the selected text (returns `None` when nothing is selected).
    pub fn copy_selection(&self) -> Option<String> {
        self.selected_text().map(str::to_string)
    }

    /// Cut the selected text: returns the removed text (and clears it from the
    /// buffer) or `None` when nothing is selected.
    pub fn cut_selection(&mut self) -> Option<String> {
        let text = self.selected_text()?.to_string();
        self.delete_selection();
        Some(text)
    }

    /// Clear the selection (cursor stays in place). Also ends any active
    /// mouse drag selection.
    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.mouse_dragging = false;
    }

    /// Insert text at the cursor (or replace the selection).
    ///
    /// In single-line mode newlines are converted to spaces and tabs to four
    /// spaces; in multi-line mode `\r\n` / `\r` are normalized to `\n`.
    pub fn insert(&mut self, text: &str) {
        let insert = self.normalize(text);
        self.composition.clear();
        if insert.is_empty() {
            self.delete_selection();
            return;
        }
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        let start_b = char_to_byte(&self.text, start);
        let end_b = char_to_byte(&self.text, end);
        self.text.replace_range(start_b..end_b, &insert);
        self.cursor = start + char_count(&insert);
        self.anchor = None;
        self.mouse_dragging = false;
        self.ensure_cursor_visible();
    }

    /// Paste text (same as [`TextInputState::insert`]).
    pub fn paste(&mut self, text: &str) {
        self.insert(text);
    }

    /// Delete the current selection if any. Returns `true` if something was
    /// removed.
    pub fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        let a = char_to_byte(&self.text, start);
        let b = char_to_byte(&self.text, end);
        self.text.replace_range(a..b, "");
        self.cursor = start;
        self.anchor = None;
        self.mouse_dragging = false;
        self.ensure_cursor_visible();
        true
    }

    /// Delete the character (cluster) before the cursor or the selection.
    pub fn backspace(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = cluster_before(&self.text, self.cursor);
        let a = char_to_byte(&self.text, start);
        let b = char_to_byte(&self.text, self.cursor);
        self.text.replace_range(a..b, "");
        self.cursor = start;
        self.ensure_cursor_visible();
        true
    }

    /// Delete the character (cluster) after the cursor or the selection.
    pub fn delete(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        let n = char_count(&self.text);
        if self.cursor >= n {
            return false;
        }
        let end = cluster_after(&self.text, self.cursor);
        let a = char_to_byte(&self.text, self.cursor);
        let b = char_to_byte(&self.text, end);
        self.text.replace_range(a..b, "");
        self.ensure_cursor_visible();
        true
    }

    /// Delete the ASCII word (or one cluster) before the cursor.
    pub fn delete_word_left(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        if i > 0 && is_ascii_word_char(chars[i - 1]) {
            while i > 0 && is_ascii_word_char(chars[i - 1]) {
                i -= 1;
            }
        } else if i > 0 {
            i = cluster_before(&self.text, i);
        }
        let a = char_to_byte(&self.text, i);
        let b = char_to_byte(&self.text, self.cursor);
        self.text.replace_range(a..b, "");
        self.cursor = i;
        self.ensure_cursor_visible();
        true
    }

    /// Delete the ASCII word (or one cluster) after the cursor.
    pub fn delete_word_right(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        if self.cursor >= n {
            return false;
        }
        let mut i = self.cursor;
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        if i < n && is_ascii_word_char(chars[i]) {
            while i < n && is_ascii_word_char(chars[i]) {
                i += 1;
            }
        } else if i < n {
            i = cluster_after(&self.text, i);
        }
        let a = char_to_byte(&self.text, self.cursor);
        let b = char_to_byte(&self.text, i);
        self.text.replace_range(a..b, "");
        self.ensure_cursor_visible();
        true
    }

    fn set_cursor_with(&mut self, next: usize, extend: bool, affinity_up: bool) {
        let next = next.min(char_count(&self.text));
        self.wrap_affinity_up = affinity_up;
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
            self.cursor = next;
            if self.anchor == Some(next) {
                self.anchor = None;
            }
        } else {
            self.cursor = next;
            self.anchor = None;
        }
        self.ensure_cursor_visible();
    }

    fn set_cursor(&mut self, next: usize, extend: bool) {
        self.set_cursor_with(next, extend, false);
    }

    /// Move left one cluster. Without Shift, collapses a selection to its
    /// start.
    pub fn move_left(&mut self, extend: bool) -> bool {
        if !extend && let Some((start, _)) = self.selection() {
            self.set_cursor(start, false);
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let next = cluster_before(&self.text, self.cursor);
        if next == self.cursor {
            return false;
        }
        self.set_cursor(next, extend);
        true
    }

    /// Move right one cluster. Without Shift, collapses a selection to its
    /// end.
    pub fn move_right(&mut self, extend: bool) -> bool {
        if !extend && let Some((_, end)) = self.selection() {
            self.set_cursor(end, false);
            return true;
        }
        let n = char_count(&self.text);
        if self.cursor >= n {
            return false;
        }
        let next = cluster_after(&self.text, self.cursor);
        if next == self.cursor {
            return false;
        }
        self.set_cursor(next, extend);
        true
    }

    /// Move by ASCII words (Ctrl+Left/Right).
    pub fn move_word(&mut self, direction: i32, extend: bool) -> bool {
        if direction == 0 {
            return false;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        let mut i = self.cursor;
        if direction < 0 {
            while i > 0 && chars[i - 1].is_whitespace() {
                i -= 1;
            }
            if i > 0 && is_ascii_word_char(chars[i - 1]) {
                while i > 0 && is_ascii_word_char(chars[i - 1]) {
                    i -= 1;
                }
            } else if i > 0 {
                i = cluster_before(&self.text, i);
            }
        } else {
            while i < n && chars[i].is_whitespace() {
                i += 1;
            }
            if i < n && is_ascii_word_char(chars[i]) {
                while i < n && is_ascii_word_char(chars[i]) {
                    i += 1;
                }
            } else if i < n {
                i = cluster_after(&self.text, i);
            }
        }
        if i == self.cursor {
            return false;
        }
        self.set_cursor(i, extend);
        true
    }

    /// Effective soft-wrap mode and width (`None` when wrapping is disabled).
    fn effective_wrap(&self) -> (bool, u16) {
        if self.soft_wrap && self.multiline && self.viewport_w > 0 {
            (true, self.viewport_w)
        } else {
            (false, 0)
        }
    }

    /// Move to the start (`direction < 0`) or end of the current visual/logical
    /// line. With `whole_text`, move to the start/end of the whole document.
    pub fn move_line_edge(&mut self, direction: i32, whole_text: bool, extend: bool) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        let (soft, width) = self.effective_wrap();
        let lines = visual_lines(&chars, width, soft);
        let (line_idx, _, _) =
            layout_cursor(&chars, self.cursor, width, soft, self.wrap_affinity_up);
        let line = lines[line_idx.min(lines.len().saturating_sub(1))];
        let (line_start, line_end) = if whole_text {
            (0, chars.len())
        } else {
            (line.start, line.end)
        };
        let target = if direction < 0 { line_start } else { line_end };
        if target == self.cursor && self.anchor.is_none() {
            return false;
        }
        let upstream =
            direction > 0 && !whole_text && line.end < chars.len() && chars[line.end] != '\n';
        self.set_cursor_with(target, extend, upstream);
        true
    }

    /// Move vertically by `delta` visual/logical lines in multi-line mode while
    /// preserving the display column as closely as possible. With soft wrap
    /// enabled this moves between wrapped visual rows.
    pub fn move_vertical(&mut self, delta: i32, extend: bool) -> bool {
        if !self.multiline || delta == 0 {
            return false;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let (soft, width) = self.effective_wrap();
        let lines = visual_lines(&chars, width, soft);
        let (line_idx, _, col) =
            layout_cursor(&chars, self.cursor, width, soft, self.wrap_affinity_up);
        let target_row = (line_idx as i64 + delta as i64).clamp(0, lines.len() as i64 - 1) as usize;
        if target_row == line_idx {
            return false;
        }
        let target_line = lines[target_row];
        let mut target = target_line.start;
        let mut col_w = 0u16;
        for (_, e, w) in line_clusters(&chars, target_line.start, target_line.end) {
            if col_w.saturating_add(w) > col {
                break;
            }
            col_w = col_w.saturating_add(w);
            target = e;
        }
        let upstream = target == target_line.end
            && target_line.end < chars.len()
            && chars[target_line.end] != '\n';
        self.set_cursor_with(target, extend, upstream);
        true
    }

    /// Update the viewport size in cells and keep the cursor visible.
    pub fn set_viewport(&mut self, width: u16, height: u16) {
        self.viewport_w = width;
        self.viewport_h = if self.multiline { height.max(1) } else { 1 };
        self.ensure_cursor_visible();
    }

    /// Cursor row (visual row when soft wrap is active, otherwise logical
    /// line index).
    pub fn cursor_row(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let (soft, width) = self.effective_wrap();
        layout_cursor(&chars, self.cursor, width, soft, self.wrap_affinity_up).0
    }

    /// Display column (in cells) of the cursor within its current visual/logical
    /// line.
    pub fn cursor_col(&self) -> u16 {
        let chars: Vec<char> = self.text.chars().collect();
        let (soft, width) = self.effective_wrap();
        layout_cursor(&chars, self.cursor, width, soft, self.wrap_affinity_up).2
    }

    /// First visible row.
    pub const fn scroll_row(&self) -> usize {
        self.scroll_row
    }

    /// First visible column in cells.
    pub const fn scroll_col(&self) -> u16 {
        self.scroll_col
    }

    /// Keep the cursor inside the configured viewport (if any).
    pub fn ensure_cursor_visible(&mut self) {
        if self.viewport_w == 0 || self.viewport_h == 0 {
            self.scroll_row = 0;
            self.scroll_col = 0;
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let (soft, width) = self.effective_wrap();
        let lines = visual_lines(&chars, width, soft);
        let (row, _, col) = layout_cursor(&chars, self.cursor, width, soft, self.wrap_affinity_up);
        let vh = self.viewport_h as usize;
        if lines.len() <= vh {
            self.scroll_row = 0;
        } else if row < self.scroll_row {
            self.scroll_row = row;
        } else if row >= self.scroll_row + vh {
            self.scroll_row = row + 1 - vh;
        }
        if soft {
            self.scroll_col = 0;
            return;
        }
        let vw = self.viewport_w;
        let line = lines[row.min(lines.len().saturating_sub(1))];
        let line_w: u16 = chars[line.start..line.end]
            .iter()
            .map(|&c| char_width(c))
            .fold(0u16, |a, b| a.saturating_add(b));
        if line_w < vw {
            self.scroll_col = 0;
        } else if col < self.scroll_col {
            self.scroll_col = col;
        } else if col >= self.scroll_col + vw {
            // Align the scroll offset to a cluster boundary so wide glyphs
            // are never cut in half.
            let target = col + 1 - vw;
            let mut boundary = 0u16;
            for (_, e, w) in line_clusters(&chars, line.start, line.end) {
                if boundary >= target {
                    break;
                }
                if boundary.saturating_add(w) > col {
                    break;
                }
                boundary = boundary.saturating_add(w);
                let _ = e;
            }
            self.scroll_col = boundary.min(col);
        }
    }

    /// Reset the blink timer (usually called from input events).
    pub fn touch(&mut self, ticks: u64) {
        self.last_activity_tick = ticks;
        self.blink_reset_pending = false;
    }

    /// Whether the cursor should be visible at `ticks`.
    ///
    /// Unfocused inputs always return `true` (the muted cursor is static and
    /// does not blink) as long as the cursor is shown. Focused cursors start
    /// visible and toggle every `half_period` ticks; a pending focus transition
    /// resets the phase to visible until the next render.
    pub fn cursor_visible(&self, ticks: u64, half_period: u32) -> bool {
        if !self.focused || half_period == 0 || self.blink_reset_pending {
            return true;
        }
        let elapsed = ticks.saturating_sub(self.last_activity_tick);
        (elapsed / half_period as u64).is_multiple_of(2)
    }

    /// Last non-empty rectangle passed to [`TextInputState::render`].
    ///
    /// Returns `None` before the first render or after rendering an empty
    /// rectangle.
    pub const fn last_rect(&self) -> Option<Rect> {
        self.last_rect
    }

    /// True while a left-button press/drag selection is in progress.
    pub const fn is_mouse_dragging(&self) -> bool {
        self.mouse_dragging
    }

    fn line_end_affinity(&self, chars: &[char], soft: bool, line: VisualLine) -> bool {
        soft && line.end < chars.len() && chars[line.end] != '\n'
    }

    fn hit_point(&self, rect: Rect, x: f32, y: f32) -> HitPoint {
        if rect.is_empty() {
            return HitPoint {
                index: 0,
                affinity_up: false,
                char_index: None,
            };
        }
        let chars: Vec<char> = self.text.chars().collect();
        let soft = self.soft_wrap && self.multiline && rect.w > 0;
        let width = if soft { rect.w } else { 0 };
        let lines = visual_lines(&chars, width, soft);
        let last_line = lines.len().saturating_sub(1);
        let line_idx = if y < rect.y as f32 {
            // Dragging above the render rectangle clamps to the first line.
            0
        } else if y >= rect.bottom() as f32 {
            // Dragging below clamps to the last line.
            last_line
        } else {
            let rel_row = ((y - rect.y as f32).floor() as usize).min(rect.h as usize - 1);
            self.scroll_row.saturating_add(rel_row).min(last_line)
        };
        let line = lines[line_idx];
        let soft_end_affinity = self.line_end_affinity(&chars, soft, line);
        if x < rect.x as f32 {
            return HitPoint {
                index: line.start,
                affinity_up: false,
                char_index: None,
            };
        }
        if x >= rect.right() as f32 {
            return HitPoint {
                index: line.end,
                affinity_up: soft_end_affinity,
                char_index: None,
            };
        }
        let rel_x = (x - rect.x as f32).max(0.0);
        let line_col = if soft {
            rel_x
        } else {
            rel_x + self.scroll_col as f32
        };
        let mut col = 0u16;
        for (cs, ce, cw) in line_clusters(&chars, line.start, line.end) {
            if cw == 0 {
                continue;
            }
            let start = col as f32;
            let end = start + cw as f32;
            let mid = start + cw as f32 * 0.5;
            if line_col < mid {
                return HitPoint {
                    index: cs,
                    affinity_up: false,
                    char_index: Some(cs),
                };
            }
            if line_col < end {
                return HitPoint {
                    index: ce,
                    affinity_up: ce == line.end && soft_end_affinity,
                    char_index: Some(cs),
                };
            }
            col = col.saturating_add(cw);
        }
        HitPoint {
            index: line.end,
            affinity_up: soft_end_affinity,
            char_index: None,
        }
    }

    /// Map a cell-space point to the nearest cursor char index inside `rect`.
    ///
    /// Accounts for single-line/multi-line mode, soft wrapping, horizontal and
    /// vertical scrolling, wide characters and cluster boundaries. Clicks on
    /// the left/right half of a cell (or wide glyph) choose the boundary
    /// before/after that cluster and never split a wide character or cluster.
    /// Points outside `rect` clamp safely: left to the line start, right to the
    /// line end, above to the first line and below to the last line.
    pub fn index_at_point(&self, rect: Rect, x: f32, y: f32) -> usize {
        self.hit_point(rect, x, y).index
    }

    /// Map an integer cell coordinate to the nearest cursor char index.
    pub fn index_at(&self, rect: Rect, x: u16, y: u16) -> usize {
        self.index_at_point(rect, x as f32, y as f32)
    }

    /// Map a [`MouseEvent`] position (including fractional `x_frac` /`y_frac`)
    /// to the nearest cursor char index inside `rect`.
    pub fn index_at_mouse(&self, rect: Rect, event: &MouseEvent) -> usize {
        self.index_at_point(rect, event.fx(), event.fy())
    }

    fn word_range_at(&self, hit: HitPoint) -> (usize, usize) {
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        if n == 0 {
            return (0, 0);
        }
        let probe = hit.char_index.or_else(|| {
            if hit.index < n && chars[hit.index] != '\n' {
                Some(hit.index)
            } else if hit.index > 0 && chars[hit.index - 1] != '\n' {
                Some(hit.index - 1)
            } else if hit.index < n {
                Some(hit.index)
            } else {
                None
            }
        });
        let Some(probe) = probe else {
            let at = hit.index.min(n);
            return (at, at);
        };
        let cls = clusters(&self.text);
        let Some(ci) = cls.iter().position(|&(s, e)| probe >= s && probe < e) else {
            return (probe, probe);
        };
        let first = chars[cls[ci].0];
        if first == '\n' {
            return (cls[ci].0, cls[ci].0);
        }
        if is_ascii_word_char(first) {
            let mut lo = ci;
            while lo > 0 && is_ascii_word_char(chars[cls[lo - 1].0]) {
                lo -= 1;
            }
            let mut hi = ci;
            while hi + 1 < cls.len() && is_ascii_word_char(chars[cls[hi + 1].0]) {
                hi += 1;
            }
            return (cls[lo].0, cls[hi].1);
        }
        if first.is_whitespace() {
            let mut lo = ci;
            while lo > 0 && chars[cls[lo - 1].0].is_whitespace() && chars[cls[lo - 1].0] != '\n' {
                lo -= 1;
            }
            let mut hi = ci;
            while hi + 1 < cls.len()
                && chars[cls[hi + 1].0].is_whitespace()
                && chars[cls[hi + 1].0] != '\n'
            {
                hi += 1;
            }
            return (cls[lo].0, cls[hi].1);
        }
        // CJK and other non-ASCII characters select the cluster under the
        // pointer (wide glyphs are never split).
        (cls[ci].0, cls[ci].1)
    }

    fn update_mouse_drag(&mut self, rect: Rect, event: MouseEvent, ticks: u64) {
        let hit = self.hit_point(rect, event.fx(), event.fy());
        let n = char_count(&self.text);
        let anchor = self.anchor.unwrap_or(self.cursor).min(n);
        self.anchor = Some(anchor);
        self.wrap_affinity_up = hit.affinity_up;
        self.cursor = hit.index.min(n);
        self.touch(ticks);
        self.ensure_cursor_visible();
    }

    /// Handle a mouse event for an input rendered into `rect`.
    ///
    /// * `Down(Left)` positions the cursor, clears the old selection, records
    ///   the drag anchor, enters drag-selection mode and resets blink timing.
    ///   `clicks >= 2` selects the ASCII word / whitespace run / Unicode
    ///   cluster under the pointer; `clicks >= 3` selects the whole text.
    /// * `Drag(Left)` and `Move` while dragging update the selection with the
    ///   anchor fixed at the press position. Coordinates outside `rect` clamp
    ///   safely and the cursor is kept visible.
    /// * `Up(Left)` ends drag mode while preserving the selection.
    /// * Right/middle clicks and wheel events are ignored (`false`).
    ///
    /// Returns `true` when the event was handled.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent, ticks: u64) -> bool {
        if rect.is_empty() {
            if matches!(event.kind, MouseKind::Up(MouseButton::Left)) && self.mouse_dragging {
                self.mouse_dragging = false;
                return true;
            }
            return false;
        }
        match event.kind {
            MouseKind::Down(MouseButton::Left) => {
                let hit = self.hit_point(rect, event.fx(), event.fy());
                self.mouse_dragging = true;
                self.wrap_affinity_up = hit.affinity_up;
                let n = char_count(&self.text);
                if event.clicks >= 3 {
                    self.select_all();
                    self.mouse_dragging = true;
                    if self.anchor.is_none() {
                        let at = hit.index.min(n);
                        self.anchor = Some(at);
                        self.cursor = at;
                    }
                } else if event.clicks >= 2 {
                    let (start, end) = self.word_range_at(hit);
                    let start = start.min(n);
                    let end = end.min(n);
                    self.anchor = Some(start);
                    self.cursor = end.max(start);
                } else {
                    let at = hit.index.min(n);
                    self.anchor = Some(at);
                    self.cursor = at;
                }
                self.touch(ticks);
                self.ensure_cursor_visible();
                true
            }
            MouseKind::Drag(MouseButton::Left) | MouseKind::Move if self.mouse_dragging => {
                self.update_mouse_drag(rect, event, ticks);
                true
            }
            MouseKind::Up(MouseButton::Left) if self.mouse_dragging => {
                self.mouse_dragging = false;
                true
            }
            _ => false,
        }
    }

    /// Convenience wrapper for [`TextInputState::handle_mouse`] using the
    /// rectangle recorded by the last [`TextInputState::render`] call.
    /// Returns `false` if the input has not been rendered into a non-empty
    /// rectangle yet.
    pub fn handle_mouse_rendered(&mut self, event: MouseEvent, ticks: u64) -> bool {
        let Some(rect) = self.last_rect else {
            return false;
        };
        self.handle_mouse(rect, event, ticks)
    }

    /// Number of logical lines (`\n`-separated).
    pub fn line_count(&self) -> usize {
        1 + self.text.chars().filter(|&c| c == '\n').count()
    }

    /// Text of logical line `row` (without its trailing newline).
    pub fn line(&self, row: usize) -> Option<&str> {
        self.text.split('\n').nth(row)
    }

    /// Render the input into `rect` using `options`, updating the viewport and
    /// scroll offsets automatically.
    ///
    /// Draws active IME composition text inline at the caret using
    /// [`TextInputOptions::composition_style`] (default: text style with an
    /// underline), shifting the remaining text to the right, and reports the
    /// preedit end (or caret) through [`View::set_ime_position`] so the native
    /// window backend keeps the IME candidate window beside it.
    ///
    /// [`CursorShape::Block`] overlays `cursor_style` on the already rendered
    /// glyph under the caret instead of blanking it (preserving ASCII,
    /// selected, masked, placeholder and whole wide/cluster glyphs, including
    /// the continuation cell of wide characters); blank cells draw a space
    /// block.
    ///
    /// When focused (default), the cursor uses [`TextInputOptions::cursor_style`]
    /// and blinks according to [`TextInputOptions::blink_half_period`]. When
    /// unfocused, the cursor uses
    /// [`TextInputOptions::unfocused_cursor_style`] when set, otherwise a muted
    /// gray style derived from the placeholder/text/background styles, and stays
    /// statically visible (no blink) as long as
    /// [`TextInputOptions::show_cursor`] is enabled.
    ///
    /// Returns cursor position (relative to `rect`) and scroll metrics.
    pub fn render(
        &mut self,
        view: &mut View<'_>,
        rect: Rect,
        ticks: u64,
        options: &TextInputOptions<'_>,
    ) -> InputMetrics {
        self.last_rect = if rect.is_empty() { None } else { Some(rect) };
        if rect.is_empty() {
            return InputMetrics {
                cursor_row: 0,
                cursor_col: 0,
                scroll_row: self.scroll_row,
                scroll_col: self.scroll_col,
            };
        }
        if self.focused && self.blink_reset_pending {
            self.last_activity_tick = ticks;
            self.blink_reset_pending = false;
        }
        let mut field = view.region(rect);
        if let Some(bg) = options.background {
            field.fill_char(field.rect(), ' ', bg);
        }
        self.set_viewport(field.width(), field.height());

        let chars: Vec<char> = self.text.chars().collect();
        let (soft, width) = self.effective_wrap();
        let lines = visual_lines(&chars, width, soft);
        let selection = self.selection();
        let composition = self.composition.clone();
        let (line_idx, _, col) =
            layout_cursor(&chars, self.cursor, width, soft, self.wrap_affinity_up);
        let cursor_row = line_idx.saturating_sub(self.scroll_row);
        let cursor_col = if soft {
            col
        } else {
            col.saturating_sub(self.scroll_col)
        };
        let cursor_row_u16 = cursor_row.min(u16::MAX as usize) as u16;

        if self.text.is_empty() && composition.is_empty() {
            if let Some(placeholder) = options.placeholder {
                let px = if field.width() > 1 { 1 } else { 0 };
                field.print(px, 0, placeholder, options.placeholder_style);
            }
        } else {
            let preedit_style = options
                .composition_style
                .unwrap_or_else(|| options.text_style.underline());
            let visible_h = field.height() as usize;
            for row in 0..visible_h {
                let abs_line = self.scroll_row + row;
                let Some(line) = lines.get(abs_line) else {
                    break;
                };
                let preedit = if !composition.is_empty() && abs_line == line_idx {
                    Some((self.cursor, composition.as_str(), preedit_style))
                } else {
                    None
                };
                render_input_line(
                    &mut field,
                    row as u16,
                    *line,
                    &chars,
                    selection,
                    if soft { 0 } else { self.scroll_col },
                    options,
                    preedit,
                );
            }
        }

        // Anchor the IME candidate window at the end of the inline preedit
        // (or the caret when not composing).
        let comp_w = if composition.is_empty() {
            0
        } else {
            text_width(&composition)
        };
        field.set_ime_position(cursor_col.saturating_add(comp_w), cursor_row_u16);
        let cursor_style = if self.focused {
            options.cursor_style
        } else {
            options.resolved_unfocused_cursor_style()
        };
        if options.show_cursor
            && composition.is_empty()
            && self.cursor_visible(ticks, options.blink_half_period)
            && cursor_row < field.height() as usize
            && cursor_col < field.width()
        {
            match options.cursor_shape {
                CursorShape::Block => {
                    // Re-draw the already rendered glyph(s) with the cursor
                    // style instead of replacing them with a blank space. This
                    // preserves ASCII, masked glyphs (only the mask is drawn),
                    // selection glyphs, placeholders and whole wide/cluster
                    // glyphs (styling every cell of the cluster).
                    let placeholder_x = u16::from(field.width() > 1);
                    let placeholder_at_cursor = self.text.is_empty()
                        && options.placeholder.is_some_and(|p| !p.is_empty())
                        && placeholder_x == cursor_col;
                    if let Some(span) = cursor_cluster_width(&chars, &lines, self.cursor, line_idx)
                    {
                        let mut pos = 0u16;
                        while pos < span {
                            let x = cursor_col.saturating_add(pos);
                            if x >= field.width() {
                                break;
                            }
                            let cell = field.cell_at(x, cursor_row_u16);
                            if cell.ch == '\0' {
                                pos = pos.saturating_add(1);
                                continue;
                            }
                            let mut buf = [0u8; 4];
                            let glyph = cell.ch.encode_utf8(&mut buf);
                            field.print(x, cursor_row_u16, glyph, cursor_style);
                            pos = pos.saturating_add(char_width(cell.ch).max(1));
                        }
                    } else if placeholder_at_cursor {
                        let cell = field.cell_at(cursor_col, cursor_row_u16);
                        let glyph = if cell.ch == '\0' { ' ' } else { cell.ch };
                        let mut buf = [0u8; 4];
                        field.print(
                            cursor_col,
                            cursor_row_u16,
                            glyph.encode_utf8(&mut buf),
                            cursor_style,
                        );
                    } else {
                        // Blank cell at line end / empty input: draw a space
                        // block (also clears any stale host cell behind it).
                        field.print(cursor_col, cursor_row_u16, " ", cursor_style);
                    }
                }
                CursorShape::Bar => {
                    field.print(cursor_col, cursor_row_u16, "▏", cursor_style);
                }
                CursorShape::Underline => {
                    field.print(cursor_col, cursor_row_u16, "▁", cursor_style);
                }
            }
        }
        InputMetrics {
            cursor_row: cursor_row_u16,
            cursor_col,
            scroll_row: self.scroll_row,
            scroll_col: self.scroll_col,
        }
    }

    /// Handle a key event. Returns `true` if the key was consumed and the
    /// input changed/moved. `ticks` is used to reset cursor blinking.
    ///
    /// Handled keys: printable characters, Backspace/Delete (with Ctrl for
    /// word deletion), Left/Right/Home/End (with Shift selection, Ctrl for
    /// word/whole-document movement), Up/Down/PageUp/PageDown in multi-line
    /// mode, Enter in multi-line mode and Ctrl+A (select all). Paste is
    /// delivered separately through [`Event::Paste`](crate::Event::Paste) and
    /// [`TextInputState::insert`].
    pub fn handle_key(&mut self, key: KeyEvent, ticks: u64) -> bool {
        let handled = if key.ctrl && !key.alt {
            if key.is_ctrl('a') {
                self.select_all();
                true
            } else {
                match key.key {
                    Key::Left => self.move_word(-1, key.shift),
                    Key::Right => self.move_word(1, key.shift),
                    Key::Backspace => self.delete_word_left(),
                    Key::Delete => self.delete_word_right(),
                    Key::Home => self.move_line_edge(-1, true, key.shift),
                    Key::End => self.move_line_edge(1, true, key.shift),
                    _ => false,
                }
            }
        } else if !key.ctrl && !key.alt {
            match key.key {
                Key::Char(ch) if ch >= ' ' && ch != '\x7f' && ch != '\t' => {
                    let mut buf = [0u8; 4];
                    self.insert(ch.encode_utf8(&mut buf));
                    true
                }
                Key::Enter if self.multiline => {
                    self.insert("\n");
                    true
                }
                Key::Backspace => self.backspace(),
                Key::Delete => self.delete(),
                Key::Left => self.move_left(key.shift),
                Key::Right => self.move_right(key.shift),
                Key::Up if self.multiline => self.move_vertical(-1, key.shift),
                Key::Down if self.multiline => self.move_vertical(1, key.shift),
                Key::PageUp if self.multiline => {
                    let step = self.viewport_h.max(1) as i32;
                    self.move_vertical(-step, key.shift)
                }
                Key::PageDown if self.multiline => {
                    let step = self.viewport_h.max(1) as i32;
                    self.move_vertical(step, key.shift)
                }
                Key::Home => self.move_line_edge(-1, false, key.shift),
                Key::End => self.move_line_edge(1, false, key.shift),
                _ => false,
            }
        } else {
            false
        };
        if handled {
            self.mouse_dragging = false;
            self.touch(ticks);
            self.ensure_cursor_visible();
        }
        handled
    }

    fn normalize(&self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push(if self.multiline { '\n' } else { ' ' });
                }
                '\n' => out.push(if self.multiline { '\n' } else { ' ' }),
                '\t' => out.push_str("    "),
                c if c < ' ' => {}
                '\x7f' => {}
                c => out.push(c),
            }
        }
        out
    }
}

fn push_run(runs: &mut Vec<(String, Style)>, ch: char, style: Style) {
    if let Some((text, st)) = runs.last_mut()
        && *st == style
    {
        text.push(ch);
    } else {
        let mut s = String::new();
        s.push(ch);
        runs.push((s, style));
    }
}

fn emit_cluster<I>(
    runs: &mut Vec<(String, Style)>,
    start_x: &mut u16,
    col: &mut u16,
    scroll: u16,
    width: u16,
    style: Style,
    glyphs: I,
) where
    I: IntoIterator<Item = char>,
{
    if width == 0 {
        return;
    }
    let next = col.saturating_add(width);
    if *col < scroll {
        if next > scroll {
            // A wide cluster partially scrolled out; start subsequent runs
            // at the correct horizontal offset, leaving its clipped part
            // blank.
            *start_x = next - scroll;
        }
        *col = next;
        return;
    }
    for ch in glyphs {
        push_run(runs, ch, style);
    }
    *col = next;
}

fn render_preedit(
    runs: &mut Vec<(String, Style)>,
    start_x: &mut u16,
    col: &mut u16,
    scroll: u16,
    text: &str,
    style: Style,
) {
    for ch in text.chars() {
        let width = char_width(ch);
        if width == 0 {
            continue;
        }
        emit_cluster(
            runs,
            start_x,
            col,
            scroll,
            width,
            style,
            std::iter::once(ch),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_input_line(
    field: &mut View<'_>,
    row_y: u16,
    line: VisualLine,
    chars: &[char],
    selection: Option<(usize, usize)>,
    scroll: u16,
    options: &TextInputOptions<'_>,
    preedit: Option<(usize, &str, Style)>,
) {
    let mut runs: Vec<(String, Style)> = Vec::new();
    let mut col = 0u16;
    let mut start_x = 0u16;
    let mut preedit_done = false;
    for (cs, ce, cw) in line_clusters(chars, line.start, line.end) {
        if cw == 0 {
            continue;
        }
        if let Some((at, text, style)) = preedit
            && !preedit_done
            && cs >= at
        {
            render_preedit(&mut runs, &mut start_x, &mut col, scroll, text, style);
            preedit_done = true;
        }
        let selected = selection.is_some_and(|(a, b)| cs < b && ce > a);
        let style = if selected {
            options.selection_style
        } else {
            options.text_style
        };
        if let Some(mask) = options.mask {
            emit_cluster(
                &mut runs,
                &mut start_x,
                &mut col,
                scroll,
                cw,
                style,
                std::iter::repeat_n(mask, cw as usize),
            );
        } else {
            emit_cluster(
                &mut runs,
                &mut start_x,
                &mut col,
                scroll,
                cw,
                style,
                chars[cs..ce].iter().copied(),
            );
        }
    }
    if let Some((_, text, style)) = preedit
        && !preedit_done
    {
        render_preedit(&mut runs, &mut start_x, &mut col, scroll, text, style);
    }
    let refs: Vec<(&str, Style)> = runs.iter().map(|(s, st)| (s.as_str(), *st)).collect();
    if !refs.is_empty() {
        field.print_spans(start_x, row_y, &refs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    fn ctrl(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: true,
            alt: false,
            shift: false,
        }
    }

    fn shift(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: false,
            shift: true,
        }
    }

    #[test]
    fn insert_move_backspace_and_clusters() {
        let mut input = TextInputState::new();
        input.insert("a中e\u{301}\u{1F469}\u{200D}\u{1F4BB}");
        let n = char_count(input.text());
        assert_eq!(input.cursor(), n);
        assert_eq!(input.cursor_col(), 1 + 2 + 1 + 4);
        // Backspace removes the whole ZWJ cluster.
        assert!(input.backspace());
        assert_eq!(input.text(), "a中e\u{301}");
        // Backspace removes the combining mark with its base.
        assert!(input.backspace());
        assert_eq!(input.text(), "a中");
        assert_eq!(input.cursor(), 2);
        // Move left over the CJK character.
        assert!(input.move_left(false));
        assert_eq!(input.cursor(), 1);
        assert_eq!(input.cursor_col(), 1);
        // Delete right removes the CJK character.
        assert!(input.delete());
        assert_eq!(input.text(), "a");
    }

    #[test]
    fn paste_replaces_selection_and_normalizes_newlines() {
        let mut input = TextInputState::with_text("hello world");
        // Select "world" with Shift+Home then Shift+Right? Use keyboard nav.
        input.set_text("abc");
        assert!(input.move_left(false));
        assert!(input.move_left(true));
        assert_eq!(input.selected_text(), Some("b"));
        input.paste("X\nY");
        assert_eq!(input.text(), "aX Yc");
        assert_eq!(input.cursor(), 4);
        assert!(input.selection().is_none());

        // Multi-line mode preserves newlines and normalizes CRLF.
        let mut multi = TextInputState::new().multiline(true);
        multi.insert("一\r\n二\t三");
        assert_eq!(multi.text(), "一\n二    三");
        assert_eq!(multi.line_count(), 2);
        assert_eq!(multi.line(1), Some("二    三"));
    }

    #[test]
    fn selection_and_keyboard_editing() {
        let mut input = TextInputState::with_text("abc 中文 def");
        assert!(input.handle_key(ctrl(Key::Home), 1));
        assert_eq!(input.cursor(), 0);
        assert!(input.handle_key(
            KeyEvent {
                key: Key::Right,
                ctrl: false,
                alt: false,
                shift: true,
            },
            2
        ));
        assert_eq!(input.selection(), Some((0, 1)));
        assert_eq!(input.selected_text(), Some("a"));
        assert!(input.handle_key(key(Key::Char('Z')), 3));
        assert_eq!(input.text(), "Zbc 中文 def");
        assert_eq!(input.cursor(), 1);
        assert!(input.handle_key(ctrl(Key::End), 4));
        assert_eq!(input.cursor(), char_count(input.text()));
        assert!(input.handle_key(ctrl(Key::Backspace), 5));
        assert_eq!(input.text(), "Zbc 中文 ");
        assert!(input.handle_key(shift(Key::Left), 6));
        assert!(input.handle_key(shift(Key::Left), 7));
        assert_eq!(input.selected_text(), Some("文 "));
        assert!(input.handle_key(key(Key::Backspace), 8));
        assert_eq!(input.text(), "Zbc 中");
        assert!(input.handle_key(ctrl(Key::Char('a')), 9));
        assert_eq!(input.selected_text(), Some("Zbc 中"));
        assert_eq!(input.copy_selection().as_deref(), Some("Zbc 中"));
        assert_eq!(input.cut_selection().as_deref(), Some("Zbc 中"));
        assert_eq!(input.text(), "");
        assert!(input.cut_selection().is_none());
    }

    #[test]
    fn multiline_vertical_movement_and_viewport_scroll() {
        let mut input = TextInputState::new().multiline(true);
        input.insert("中ab\nx\n世界yp");
        input.set_viewport(4, 2);
        assert!(input.handle_key(ctrl(Key::Home), 1));
        // Move right to column 3 (after "中" width 2 + "a" width 1).
        input.handle_key(key(Key::Right), 2);
        input.handle_key(key(Key::Right), 3);
        assert_eq!(input.cursor_row(), 0);
        assert_eq!(input.cursor_col(), 3);
        // Down to line 1: "x" is only 1 cell wide, cursor clamps to its end.
        assert!(input.move_vertical(1, false));
        assert_eq!(input.cursor_row(), 1);
        assert_eq!(input.cursor_col(), 1);
        // Down to line 2 and ensure the viewport follows the cursor.
        assert!(input.move_vertical(2, false));
        assert_eq!(input.cursor_row(), 2);
        assert_eq!(input.scroll_row(), 1);
        // Home/End and Ctrl+Home/End.
        assert!(input.move_line_edge(1, false, false));
        assert_eq!(input.cursor(), char_count(input.text()));
        assert!(input.move_line_edge(-1, true, false));
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn horizontal_scroll_and_blink() {
        let mut input = TextInputState::new();
        input.insert("中文abcdefghij");
        input.set_viewport(6, 1);
        // Cursor at end is column 14; viewport shows 6 cells ending at col 14.
        assert_eq!(input.cursor_col(), 14);
        assert_eq!(input.scroll_col(), 9);

        // Wide glyphs are not cut in half when scrolling.
        let mut wide = TextInputState::new();
        wide.insert("中文a");
        wide.set_viewport(3, 1);
        assert_eq!(wide.cursor_col(), 5);
        assert_eq!(wide.scroll_col(), 4);
        wide.set_viewport(10, 1);
        assert_eq!(wide.scroll_col(), 0);

        input.set_text("abc");
        assert_eq!(input.scroll_col(), 0);
        input.touch(10);
        assert!(input.cursor_visible(10, 5));
        assert!(input.cursor_visible(14, 5));
        assert!(!input.cursor_visible(15, 5));
        assert!(input.cursor_visible(20, 5));
        assert!(input.cursor_visible(20, 0));
    }

    #[test]
    fn soft_wrap_visual_rows_and_vertical_movement() {
        let mut input = TextInputState::new().multiline(true).soft_wrap(true);
        input.insert("一二三四五六");
        input.set_viewport(4, 2);
        // 2 wide chars fit per row; cursor at end is row 2, col 4; viewport
        // height 2 scrolls so the cursor row is visible.
        assert_eq!(input.cursor_row(), 2);
        assert_eq!(input.cursor_col(), 4);
        assert_eq!(input.scroll_row(), 1);
        assert_eq!(input.scroll_col(), 0);
        assert!(input.move_vertical(-1, false));
        assert_eq!(input.cursor_row(), 1);
        assert_eq!(input.cursor_col(), 4);
        assert_eq!(input.cursor(), 4);
        assert!(input.move_line_edge(-1, false, false));
        assert_eq!(input.cursor(), 2);

        // English words prefer wrapping before the word.
        let mut en = TextInputState::new().multiline(true).soft_wrap(true);
        en.insert("abc def");
        en.set_viewport(4, 2);
        assert_eq!(en.cursor_row(), 1);
        assert_eq!(en.cursor_col(), 3);
        assert!(en.move_vertical(-1, false));
        assert_eq!(en.cursor_row(), 0);
        assert_eq!(en.cursor_col(), 3);
    }

    #[test]
    fn render_helper_draws_text_selection_cursor_mask_and_placeholder() {
        use crate::buffer::Buffer;
        use crate::color::Color;
        use crate::rect::Rect;

        let text_style = Style::new().fg(Color::rgb(1, 2, 3));
        let sel_style = Style::new().fg(Color::rgb(4, 5, 6)).bg(Color::rgb(7, 8, 9));
        let ph_style = Style::new().fg(Color::rgb(10, 11, 12));
        let cur_style = Style::new()
            .fg(Color::rgb(13, 14, 15))
            .bg(Color::rgb(30, 31, 32));
        let bg = Style::new().bg(Color::rgb(20, 21, 22));
        let opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, cur_style)
            .background(bg)
            .placeholder("hint")
            .blink_half_period(5);

        let mut buf = Buffer::new(10, 2);
        let mut input = TextInputState::new();
        {
            let mut v = buf.view();
            let m = input.render(&mut v, Rect::new(0, 0, 8, 1), 0, &opts);
            assert_eq!(m.cursor_row, 0);
            assert_eq!(m.cursor_col, 0);
        }
        assert_eq!(buf.cell(0, 0).style, cur_style);
        assert_eq!(buf.cell(1, 0).ch, 'h');
        assert_eq!(buf.cell(1, 0).style.fg, ph_style.fg);
        assert_eq!(buf.cell(1, 0).style.bg, bg.bg);
        assert_eq!(buf.ime_position(), Some((0, 0)));

        input.insert("中a");
        input.select_range(0, 1);
        let mut buf = Buffer::new(10, 2);
        {
            let mut v = buf.view();
            input.render(&mut v, Rect::new(0, 0, 8, 1), 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '中');
        assert_eq!(buf.cell(0, 0).style, sel_style);
        assert_eq!(buf.cell(1, 0).style, sel_style);
        // Selection cursor sits at the selection end (col 2) on 'a'; the block
        // cursor preserves the glyph and applies the cursor style.
        assert_eq!(buf.cell(2, 0).ch, 'a');
        assert_eq!(buf.cell(2, 0).style, cur_style);
        assert_eq!(buf.ime_position(), Some((2, 0)));

        // The IME anchor follows the render rectangle's absolute position.
        let mut offset_buf = Buffer::new(12, 3);
        {
            let mut v = offset_buf.view();
            input.render(&mut v, Rect::new(2, 1, 8, 1), 0, &opts);
        }
        assert_eq!(offset_buf.ime_position(), Some((4, 1)));

        // Mask draws one mask character per cell of the original glyph.
        let mask_opts = TextInputOptions::default()
            .background(bg)
            .styles(text_style, sel_style, ph_style, cur_style)
            .mask('*');
        let mut buf = Buffer::new(10, 2);
        input.clear_selection();
        input.move_line_edge(1, false, false);
        {
            let mut v = buf.view();
            input.render(&mut v, Rect::new(0, 0, 8, 1), 0, &mask_opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '*');
        assert_eq!(buf.cell(1, 0).ch, '*');
        assert_eq!(buf.cell(2, 0).ch, '*');
        assert_eq!(buf.cell(3, 0).style, cur_style);
        assert_eq!(buf.ime_position(), Some((3, 0)));

        // Cursor hides in the second half of its blink period; the IME anchor
        // stays at the caret regardless of blink visibility.
        let mut buf = Buffer::new(10, 2);
        {
            let mut v = buf.view();
            input.render(&mut v, Rect::new(0, 0, 8, 1), 5, &opts);
        }
        assert_ne!(buf.cell(3, 0).style, cur_style);
    }

    #[test]
    fn render_draws_inline_composition_and_shifts_suffix() {
        use crate::buffer::Buffer;
        use crate::color::Color;
        use crate::rect::Rect;
        use crate::style::Mods;

        let text_style = Style::new().fg(Color::rgb(1, 2, 3));
        let sel_style = Style::new().fg(Color::rgb(4, 5, 6)).bg(Color::rgb(7, 8, 9));
        let ph_style = Style::new().fg(Color::rgb(10, 11, 12));
        let cur_style = Style::new()
            .fg(Color::rgb(13, 14, 15))
            .bg(Color::rgb(30, 31, 32));
        let bg = Style::new().bg(Color::rgb(20, 21, 22));
        let opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, cur_style)
            .background(bg)
            .placeholder("hint")
            .blink_half_period(0);

        // Empty input with active composition: placeholder is hidden, the
        // preedit uses the text style with an underline, and the candidate
        // anchor sits after the preedit.
        let mut input = TextInputState::new();
        input.set_composition("ni'hao");
        assert_eq!(input.composition(), Some("ni'hao"));
        let mut buf = Buffer::new(12, 1);
        {
            let mut v = buf.view();
            let m = input.render(&mut v, Rect::new(0, 0, 10, 1), 0, &opts);
            assert_eq!(m.cursor_row, 0);
            assert_eq!(m.cursor_col, 0);
        }
        for (i, ch) in "ni'hao".chars().enumerate() {
            let cell = buf.cell(i as u16, 0);
            assert_eq!(cell.ch, ch);
            assert_eq!(cell.style.fg, text_style.fg);
            assert_eq!(cell.style.bg, bg.bg);
            assert!(cell.style.mods.contains(Mods::UNDERLINE));
        }
        assert_eq!(buf.cell(6, 0).ch, ' ');
        assert_ne!(buf.cell(6, 0).style.bg, cur_style.bg); // no block cursor
        assert_eq!(buf.ime_position(), Some((6, 0)));

        // Composition inserted mid-text shifts the remaining text and can use
        // a custom composition style.
        let custom = Style::new()
            .fg(Color::rgb(40, 41, 42))
            .bg(Color::rgb(50, 51, 52))
            .italic();
        input.set_text("abcd");
        assert_eq!(input.composition(), None);
        assert!(input.move_left(false));
        assert!(input.move_left(false));
        assert_eq!(input.cursor(), 2);
        input.set_composition("XY");
        let opts2 = opts.clone().composition_style(custom);
        let mut buf = Buffer::new(12, 1);
        {
            let mut v = buf.view();
            let m = input.render(&mut v, Rect::new(0, 0, 10, 1), 0, &opts2);
            assert_eq!(m.cursor_col, 2);
        }
        let row: Vec<char> = (0..6).map(|x| buf.cell(x, 0).ch).collect();
        assert_eq!(row, ['a', 'b', 'X', 'Y', 'c', 'd']);
        assert_eq!(buf.cell(2, 0).style.fg, custom.fg);
        assert_eq!(buf.cell(2, 0).style.bg, custom.bg);
        assert!(buf.cell(2, 0).style.mods.contains(Mods::ITALIC));
        assert_eq!(buf.ime_position(), Some((4, 0)));

        // Clearing composition restores the original rendering and anchor.
        input.clear_composition();
        let mut buf = Buffer::new(12, 1);
        {
            let mut v = buf.view();
            input.render(&mut v, Rect::new(0, 0, 10, 1), 0, &opts);
        }
        assert_eq!(buf.cell(1, 0).ch, 'b');
        assert_eq!(buf.cell(2, 0).ch, 'c'); // block cursor preserves 'c'
        assert_eq!(buf.cell(2, 0).style, cur_style);
        assert_eq!(buf.cell(3, 0).ch, 'd');
        assert_eq!(buf.ime_position(), Some((2, 0)));
    }

    #[test]
    fn render_block_cursor_preserves_glyphs_and_blink_off_restores_them() {
        use crate::buffer::Buffer;
        use crate::color::Color;
        use crate::rect::Rect;
        use crate::style::Mods;

        let text_style = Style::new()
            .fg(Color::rgb(1, 2, 3))
            .bg(Color::rgb(4, 5, 6))
            .bold();
        let sel_style = Style::new()
            .fg(Color::rgb(7, 8, 9))
            .bg(Color::rgb(10, 11, 12));
        let ph_style = Style::new().fg(Color::rgb(13, 14, 15));
        let cur_style = Style::new()
            .fg(Color::rgb(20, 21, 22))
            .bg(Color::rgb(30, 31, 32));
        let opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, cur_style)
            .blink_half_period(5);
        let rect = Rect::new(0, 0, 8, 1);

        // ASCII: the block cursor keeps 'b' and styles only the cursor cell.
        let mut input = TextInputState::with_text("abc");
        input.select_range(1, 1);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            input.render(&mut v, rect, 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, 'a');
        assert_eq!(buf.cell(0, 0).style, text_style);
        assert_eq!(buf.cell(1, 0).ch, 'b');
        assert_eq!(buf.cell(1, 0).style, cur_style);
        assert_eq!(buf.cell(2, 0).ch, 'c');
        assert_eq!(buf.cell(2, 0).style, text_style);

        // Blink off restores the original glyph and style.
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            input.render(&mut v, rect, 5, &opts);
        }
        assert_eq!(buf.cell(1, 0).ch, 'b');
        assert_eq!(buf.cell(1, 0).style, text_style);

        // Default reversed cursor preserves readability via Reset colors.
        let reversed_opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, Style::new().reversed())
            .blink_half_period(0);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            input.render(&mut v, rect, 0, &reversed_opts);
        }
        let cell = buf.cell(1, 0);
        assert_eq!(cell.ch, 'b');
        assert_eq!(cell.style.fg, text_style.fg);
        assert_eq!(cell.style.bg, text_style.bg);
        assert!(cell.style.mods.contains(Mods::REVERSED));

        // CJK wide glyph: both the glyph and its '\0' continuation cell use
        // the cursor style; blink off restores both cells.
        let mut wide = TextInputState::with_text("中a");
        wide.select_range(0, 0);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            wide.render(&mut v, rect, 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '中');
        assert_eq!(buf.cell(0, 0).style, cur_style);
        assert_eq!(buf.cell(1, 0).ch, '\0');
        assert_eq!(buf.cell(1, 0).style, cur_style);
        assert_eq!(buf.cell(2, 0).ch, 'a');
        assert_eq!(buf.cell(2, 0).style, text_style);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            wide.render(&mut v, rect, 5, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '中');
        assert_eq!(buf.cell(0, 0).style, text_style);
        assert_eq!(buf.cell(1, 0).ch, '\0');
        assert_eq!(buf.cell(1, 0).style, text_style);

        // Unicode cluster (emoji ZWJ) spanning multiple glyphs is styled
        // whole, without leaving the second half unstyled.
        let mut emoji = TextInputState::with_text("\u{1F469}\u{200D}\u{1F4BB}x");
        emoji.select_range(0, 0);
        let mut buf = Buffer::new(12, 1);
        {
            let mut v = buf.view();
            emoji.render(&mut v, rect, 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '\u{1F469}');
        assert_eq!(buf.cell(0, 0).style, cur_style);
        assert_eq!(buf.cell(1, 0).ch, '\0');
        assert_eq!(buf.cell(1, 0).style, cur_style);
        assert_eq!(buf.cell(2, 0).ch, '\u{1F4BB}');
        assert_eq!(buf.cell(2, 0).style, cur_style);
        assert_eq!(buf.cell(3, 0).ch, '\0');
        assert_eq!(buf.cell(3, 0).style, cur_style);
        assert_eq!(buf.cell(4, 0).ch, 'x');
        assert_eq!(buf.cell(4, 0).style, text_style);

        // Selection glyph under the cursor is preserved too.
        let mut selected = TextInputState::with_text("abc");
        selected.select_range(2, 2);
        selected.move_left(true);
        assert_eq!(selected.selection(), Some((1, 2)));
        assert_eq!(selected.cursor(), 1);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            selected.render(&mut v, rect, 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, 'a');
        assert_eq!(buf.cell(0, 0).style, text_style);
        assert_eq!(buf.cell(1, 0).ch, 'b');
        assert_eq!(buf.cell(1, 0).style, cur_style);
        assert_eq!(buf.cell(2, 0).ch, 'c');

        // Password mask: preserve '*' and never expose the original glyph.
        let mask_opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, cur_style)
            .mask('*')
            .blink_half_period(5);
        let mut masked = TextInputState::with_text("secret");
        masked.select_range(2, 2);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            masked.render(&mut v, rect, 0, &mask_opts);
        }
        for x in 0..6 {
            assert_eq!(buf.cell(x, 0).ch, '*');
        }
        assert_eq!(buf.cell(2, 0).style, cur_style);
        assert_eq!(buf.cell(1, 0).style, text_style);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            masked.render(&mut v, rect, 5, &mask_opts);
        }
        assert_eq!(buf.cell(2, 0).ch, '*');
        assert_eq!(buf.cell(2, 0).style, text_style);
        // Masked wide glyph: both mask cells under the cursor are styled and
        // the original wide character is never shown.
        let mut masked_wide = TextInputState::with_text("中a");
        masked_wide.select_range(0, 0);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            masked_wide.render(&mut v, rect, 0, &mask_opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '*');
        assert_eq!(buf.cell(0, 0).style, cur_style);
        assert_eq!(buf.cell(1, 0).ch, '*');
        assert_eq!(buf.cell(1, 0).style, cur_style);
        assert_eq!(buf.cell(2, 0).ch, '*');
        assert_eq!(buf.cell(2, 0).style, text_style);
        assert!((0..3).all(|x| buf.cell(x, 0).ch != '中'));

        // Line end and empty input draw a blank space block.
        let mut end = TextInputState::with_text("ab");
        end.select_range(2, 2);
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            end.render(&mut v, rect, 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, 'a');
        assert_eq!(buf.cell(1, 0).ch, 'b');
        assert_eq!(buf.cell(2, 0).ch, ' ');
        assert_eq!(buf.cell(2, 0).style, cur_style);
        let mut empty = TextInputState::new();
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            empty.render(&mut v, rect, 0, &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, ' ');
        assert_eq!(buf.cell(0, 0).style, cur_style);

        // Placeholder is not blanked: with width > 1 the cursor block sits at
        // col 0 and the placeholder at col 1 stays intact; with width 1 the
        // placeholder glyph under the cursor is preserved.
        let ph_opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, cur_style)
            .placeholder("hint")
            .blink_half_period(0);
        let mut empty = TextInputState::new();
        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            empty.render(&mut v, rect, 0, &ph_opts);
        }
        assert_eq!(buf.cell(0, 0).ch, ' ');
        assert_eq!(buf.cell(0, 0).style, cur_style);
        assert_eq!(buf.cell(1, 0).ch, 'h');
        assert_eq!(buf.cell(1, 0).style, ph_style);
        let mut narrow = Buffer::new(1, 1);
        {
            let mut v = narrow.view();
            empty.render(&mut v, Rect::new(0, 0, 1, 1), 0, &ph_opts);
        }
        assert_eq!(narrow.cell(0, 0).ch, 'h');
        assert_eq!(narrow.cell(0, 0).style, cur_style);
    }

    #[test]
    fn focus_state_switches_between_blinking_and_static_muted_cursor() {
        use crate::buffer::Buffer;
        use crate::color::Color;
        use crate::rect::Rect;
        use crate::style::Mods;

        let text_style = Style::new()
            .fg(Color::rgb(20, 30, 40))
            .bg(Color::rgb(245, 246, 247));
        let sel_style = Style::new().fg(Color::rgb(1, 2, 3)).bg(Color::rgb(4, 5, 6));
        let ph_style = Style::new().fg(Color::rgb(140, 145, 150));
        let cur_style = Style::new()
            .fg(Color::rgb(255, 255, 255))
            .bg(Color::rgb(70, 110, 200));
        let bg = Style::new().bg(Color::rgb(245, 246, 247));
        let opts = TextInputOptions::default()
            .styles(text_style, sel_style, ph_style, cur_style)
            .background(bg)
            .blink_half_period(5);

        fn render_cell(
            input: &mut TextInputState,
            ticks: u64,
            opts: &TextInputOptions<'_>,
        ) -> (char, Style) {
            let mut buf = Buffer::new(8, 1);
            {
                let mut view = buf.view();
                input.render(&mut view, Rect::new(0, 0, 8, 1), ticks, opts);
            }
            let cell = buf.cell(1, 0);
            (cell.ch, cell.style)
        }

        // Focused by default: configured cursor style, blinking at half-period.
        let mut input = TextInputState::with_text("abc");
        input.select_range(1, 1);
        assert!(input.is_focused());
        let (ch, style) = render_cell(&mut input, 0, &opts);
        assert_eq!(ch, 'b');
        assert_eq!(style, cur_style);
        let (ch, style) = render_cell(&mut input, 5, &opts);
        assert_eq!(ch, 'b');
        assert_eq!(style, text_style);

        // Unfocused: automatic muted gray block cursor derived from the
        // placeholder ink + input background, static across blink ticks.
        input.set_focused(false);
        assert!(!input.is_focused());
        assert!(input.cursor_visible(5, 5));
        let expected_unfocused = Style::new().fg(bg.bg).bg(ph_style.fg);
        assert_ne!(expected_unfocused, cur_style);
        for ticks in [0, 5, 25, 500] {
            let (ch, style) = render_cell(&mut input, ticks, &opts);
            assert_eq!(ch, 'b');
            assert_eq!(style, expected_unfocused, "ticks={ticks}");
            assert_ne!(style, cur_style);
        }

        // Explicit show_cursor(false) still hides the cursor entirely.
        let hidden = opts.clone().show_cursor(false);
        for ticks in [0, 5] {
            let (ch, style) = render_cell(&mut input, ticks, &hidden);
            assert_eq!(ch, 'b');
            assert_eq!(style, text_style);
        }

        // Optional unfocused cursor override wins over the automatic style.
        let override_style = Style::new()
            .fg(Color::rgb(9, 9, 9))
            .bg(Color::rgb(180, 180, 180));
        let custom = opts.clone().unfocused_cursor_style(override_style);
        let (ch, style) = render_cell(&mut input, 5, &custom);
        assert_eq!(ch, 'b');
        assert_eq!(style, override_style);

        // Bar/Underline derive a muted ink glyph over the surface background.
        let bar_opts = opts.clone().cursor_shape(CursorShape::Bar);
        let (ch, style) = render_cell(&mut input, 5, &bar_opts);
        assert_eq!(ch, '▏');
        assert_eq!(style, Style::new().fg(ph_style.fg).bg(bg.bg));
        assert!(!style.mods.contains(Mods::REVERSED));

        // Text-only fallback (no explicit placeholder ink) dims the text ink
        // instead of painting a full-strength block.
        let text_only = opts
            .clone()
            .styles(text_style, sel_style, Style::new().dim(), cur_style);
        let (r, g, b) = text_style.fg.resolve((128, 128, 128));
        let muted_text = Color::rgb(
            (r as f32 * 0.55) as u8,
            (g as f32 * 0.55) as u8,
            (b as f32 * 0.55) as u8,
        );
        assert_ne!(muted_text, text_style.fg);
        let (_, style) = render_cell(&mut input, 5, &text_only);
        assert_eq!(style, Style::new().fg(bg.bg).bg(muted_text));
        let (ch, style) = render_cell(
            &mut input,
            5,
            &text_only.clone().cursor_shape(CursorShape::Underline),
        );
        assert_eq!(ch, '▁');
        assert_eq!(style, Style::new().fg(muted_text).bg(bg.bg));

        // Refocusing resets any stale blink phase: the first focused render is
        // visible again, then blinks normally from that tick.
        let mut focus = TextInputState::with_text("abc");
        focus.select_range(1, 1);
        let (_, style) = render_cell(&mut focus, 5, &opts);
        assert_eq!(style, text_style); // hidden stale phase
        focus.set_focused(false);
        let (_, style) = render_cell(&mut focus, 5, &opts);
        assert_eq!(style, expected_unfocused);
        focus.set_focused(true);
        assert!(focus.cursor_visible(5, 5));
        let (_, style) = render_cell(&mut focus, 5, &opts);
        assert_eq!(style, cur_style, "focus transition resets blink to visible");
        let (_, style) = render_cell(&mut focus, 10, &opts);
        assert_eq!(style, text_style, "still blinks after focus reset");
        let (_, style) = render_cell(&mut focus, 15, &opts);
        assert_eq!(style, cur_style);

        // Builder defaults/falsy fallback: an unfocused input with default
        // style options still differs from the focused reversed cursor and
        // remains visible across blink ticks.
        let mut plain = TextInputState::new().focused(false);
        assert!(!plain.is_focused());
        let plain_opts = TextInputOptions::default().blink_half_period(5);
        let mut buf = Buffer::new(2, 1);
        {
            let mut view = buf.view();
            plain.render(&mut view, Rect::new(0, 0, 2, 1), 5, &plain_opts);
        }
        let unfocused = buf.cell(0, 0).style;
        assert_eq!(unfocused.bg, Color::rgb(128, 128, 128));
        assert!(!unfocused.mods.contains(Mods::REVERSED));
        let mut focused = TextInputState::new();
        let mut buf = Buffer::new(2, 1);
        {
            let mut view = buf.view();
            focused.render(&mut view, Rect::new(0, 0, 2, 1), 0, &plain_opts);
        }
        assert_ne!(unfocused, buf.cell(0, 0).style);
    }

    fn mouse_event(
        x: u16,
        y: u16,
        x_frac: u8,
        y_frac: u8,
        kind: MouseKind,
        clicks: u8,
    ) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac,
            y_frac,
            kind,
            clicks,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    fn mouse(x: u16, y: u16, kind: MouseKind) -> MouseEvent {
        mouse_event(x, y, 0, 0, kind, 0)
    }

    fn mouse_point(x: f32, y: f32, kind: MouseKind, clicks: u8) -> MouseEvent {
        let x = x.max(0.0);
        let y = y.max(0.0);
        let xi = x.floor().min(u16::MAX as f32) as u16;
        let yi = y.floor().min(u16::MAX as f32) as u16;
        let xf = ((x - xi as f32) * 256.0).round().clamp(0.0, 255.0) as u8;
        let yf = ((y - yi as f32) * 256.0).round().clamp(0.0, 255.0) as u8;
        mouse_event(xi, yi, xf, yf, kind, clicks)
    }

    #[test]
    fn render_records_last_rect() {
        use crate::buffer::Buffer;
        use crate::rect::Rect;

        let mut input = TextInputState::with_text("abc");
        assert_eq!(input.last_rect(), None);
        let mut buf = Buffer::new(12, 3);
        let rect = Rect::new(2, 1, 6, 1);
        {
            let mut v = buf.view();
            input.render(&mut v, rect, 0, &TextInputOptions::default());
        }
        assert_eq!(input.last_rect(), Some(rect));
        {
            let mut v = buf.view();
            input.render(
                &mut v,
                Rect::new(0, 0, 0, 0),
                0,
                &TextInputOptions::default(),
            );
        }
        assert_eq!(input.last_rect(), None);
    }

    #[test]
    fn mouse_click_positions_cursor_on_half_cells_and_empty_text() {
        let rect = Rect::new(2, 3, 10, 1);
        let mut input = TextInputState::new();
        assert_eq!(input.index_at_point(rect, 7.5, 3.0), 0);
        assert!(input.handle_mouse(rect, mouse(8, 3, MouseKind::Down(MouseButton::Left)), 4));
        assert_eq!(input.cursor(), 0);
        assert!(input.selection().is_none());
        assert!(input.is_mouse_dragging());
        assert!(input.cursor_visible(4, 5));
        assert!(input.handle_mouse(rect, mouse(8, 3, MouseKind::Up(MouseButton::Left)), 5));
        assert!(!input.is_mouse_dragging());

        let mut input = TextInputState::with_text("abcdef");
        // Col 2 of the rect is 'c' (x = 4). Left half -> before 'c' (2),
        // right half -> after 'c' (3).
        assert_eq!(input.index_at_point(rect, 4.2, 3.0), 2);
        assert_eq!(input.index_at_point(rect, 4.5, 3.0), 3);
        assert_eq!(input.index_at_point(rect, 4.8, 3.0), 3);
        assert!(input.handle_mouse(
            rect,
            mouse_event(4, 3, 64, 0, MouseKind::Down(MouseButton::Left), 1),
            6
        ));
        assert_eq!(input.cursor(), 2);
        assert!(input.selection().is_none());
        assert!(input.is_mouse_dragging());
        assert!(input.handle_mouse(
            rect,
            mouse_event(4, 3, 192, 0, MouseKind::Down(MouseButton::Left), 1),
            7
        ));
        assert_eq!(input.cursor(), 3);
        // Integer helper and MouseEvent helper agree.
        assert_eq!(input.index_at(rect, 6, 3), 4);
        let m = mouse_event(6, 3, 128, 0, MouseKind::Move, 0);
        assert_eq!(input.index_at_mouse(rect, &m), 5);
        // Outside clicks clamp to line edges.
        assert_eq!(input.index_at_point(rect, 0.0, 3.0), 0);
        assert_eq!(input.index_at_point(rect, 99.0, 3.0), 6);
    }

    #[test]
    fn mouse_hit_mapping_handles_wide_and_cluster_boundaries() {
        let rect = Rect::new(0, 0, 10, 1);
        let input = TextInputState::with_text("a中b");
        // 'a' [0,1), '中' [1,3), 'b' [3,4).
        assert_eq!(input.index_at_point(rect, 0.2, 0.0), 0);
        assert_eq!(input.index_at_point(rect, 0.7, 0.0), 1);
        assert_eq!(input.index_at_point(rect, 1.2, 0.0), 1);
        assert_eq!(input.index_at_point(rect, 1.8, 0.0), 1);
        assert_eq!(input.index_at_point(rect, 2.0, 0.0), 2);
        assert_eq!(input.index_at_point(rect, 2.8, 0.0), 2);
        assert_eq!(input.index_at_point(rect, 3.2, 0.0), 2);
        assert_eq!(input.index_at_point(rect, 3.8, 0.0), 3);

        let cluster = TextInputState::with_text("e\u{301}x");
        assert_eq!(cluster.index_at_point(rect, 0.2, 0.0), 0);
        assert_eq!(cluster.index_at_point(rect, 0.8, 0.0), 2);
        assert_eq!(cluster.index_at_point(rect, 1.2, 0.0), 2);
        assert_eq!(cluster.index_at_point(rect, 1.8, 0.0), 3);

        let mut drag = TextInputState::with_text("a中b");
        let drag_rect = Rect::new(5, 1, 10, 1);
        assert!(drag.handle_mouse(
            drag_rect,
            mouse_point(5.2, 1.0, MouseKind::Down(MouseButton::Left), 1),
            1
        ));
        assert_eq!(drag.cursor(), 0);
        assert!(drag.handle_mouse(
            drag_rect,
            mouse_point(7.2, 1.0, MouseKind::Drag(MouseButton::Left), 0),
            2
        ));
        // Dragging across the second half of '中' lands after the whole wide
        // cluster rather than inside it.
        assert_eq!(drag.cursor(), 2);
        assert_eq!(drag.selection(), Some((0, 2)));
        assert_eq!(drag.selected_text(), Some("a中"));
        assert!(drag.handle_mouse(
            drag_rect,
            mouse_point(0.0, 1.0, MouseKind::Drag(MouseButton::Left), 0),
            3
        ));
        assert_eq!(drag.cursor(), 0);
        assert!(drag.handle_mouse(drag_rect, mouse(0, 1, MouseKind::Up(MouseButton::Left)), 4));
    }

    #[test]
    fn mouse_drag_selects_forward_reverse_multiline_and_clamps_outside() {
        let rect = Rect::new(5, 2, 10, 1);
        let mut input = TextInputState::with_text("hello");
        assert!(input.handle_mouse(
            rect,
            mouse_point(6.2, 2.0, MouseKind::Down(MouseButton::Left), 1),
            1
        ));
        assert_eq!(input.cursor(), 1);
        assert!(input.handle_mouse(
            rect,
            mouse_point(9.2, 2.0, MouseKind::Drag(MouseButton::Left), 0),
            2
        ));
        assert_eq!(input.selection(), Some((1, 4)));
        assert_eq!(input.selected_text(), Some("ell"));
        assert_eq!(input.copy_selection().as_deref(), Some("ell"));
        // Move events update the selection while dragging.
        assert!(input.handle_mouse(rect, mouse_point(7.2, 2.0, MouseKind::Move, 0), 3));
        assert_eq!(input.selection(), Some((1, 2)));
        // Reverse drag past the left edge clamps to the line start.
        assert!(input.handle_mouse(
            rect,
            mouse_point(0.0, 2.0, MouseKind::Drag(MouseButton::Left), 0),
            4
        ));
        assert_eq!(input.selection(), Some((0, 1)));
        assert_eq!(input.cursor(), 0);
        assert!(input.handle_mouse(rect, mouse(0, 2, MouseKind::Up(MouseButton::Left)), 5));
        assert!(!input.is_mouse_dragging());
        assert_eq!(input.selection(), Some((0, 1)));
        // Post-release Move does not change cursor or selection.
        let before = (input.cursor(), input.selection());
        assert!(!input.handle_mouse(rect, mouse_point(9.2, 2.0, MouseKind::Move, 0), 6));
        assert_eq!((input.cursor(), input.selection()), before);

        // Drag past the right edge clamps to the line end.
        assert!(input.handle_mouse(
            rect,
            mouse_point(6.2, 2.0, MouseKind::Down(MouseButton::Left), 1),
            7
        ));
        assert!(input.handle_mouse(
            rect,
            mouse(rect.right() + 5, 2, MouseKind::Drag(MouseButton::Left)),
            8
        ));
        assert_eq!(input.selection(), Some((1, 5)));
        assert_eq!(input.selected_text(), Some("ello"));
        assert!(input.handle_mouse(rect, mouse(0, 0, MouseKind::Up(MouseButton::Left)), 9));

        // Multi-line: forward, reverse and vertical outside clamps.
        let multi_rect = Rect::new(5, 2, 10, 3);
        let mut multi = TextInputState::new().multiline(true);
        multi.set_text("abc\ndef\nghi");
        assert!(multi.handle_mouse(
            multi_rect,
            mouse_point(6.2, 2.0, MouseKind::Down(MouseButton::Left), 1),
            1
        ));
        assert_eq!(multi.cursor(), 1);
        assert!(multi.handle_mouse(
            multi_rect,
            mouse_point(7.2, 4.0, MouseKind::Drag(MouseButton::Left), 0),
            2
        ));
        assert_eq!(multi.selection(), Some((1, 10)));
        assert_eq!(multi.selected_text(), Some("bc\ndef\ngh"));
        assert!(multi.handle_mouse(
            multi_rect,
            mouse_point(7.2, 4.0, MouseKind::Down(MouseButton::Left), 1),
            3
        ));
        assert!(multi.handle_mouse(
            multi_rect,
            mouse_point(6.2, 2.0, MouseKind::Drag(MouseButton::Left), 0),
            4
        ));
        assert_eq!(multi.selection(), Some((1, 10)));
        assert_eq!(multi.copy_selection().as_deref(), Some("bc\ndef\ngh"));
        assert!(multi.handle_mouse(
            multi_rect,
            mouse_point(6.2, 3.0, MouseKind::Down(MouseButton::Left), 1),
            5
        ));
        assert_eq!(multi.cursor(), 5);
        // Above the rect clamps to the first line; left edge to its start.
        assert!(multi.handle_mouse(
            multi_rect,
            mouse(0, 0, MouseKind::Drag(MouseButton::Left)),
            6
        ));
        assert_eq!(multi.cursor(), 0);
        // Below + right clamps to the last line end.
        assert!(multi.handle_mouse(
            multi_rect,
            mouse(
                multi_rect.right() + 5,
                multi_rect.bottom() + 5,
                MouseKind::Drag(MouseButton::Left)
            ),
            7
        ));
        assert_eq!(multi.cursor(), 11);
        assert!(multi.handle_mouse(multi_rect, mouse(0, 0, MouseKind::Up(MouseButton::Left)), 8));
    }

    #[test]
    fn mouse_double_click_selects_words_clusters_and_triple_selects_all() {
        let rect = Rect::new(0, 0, 30, 1);
        let mut input = TextInputState::with_text("foo_bar-123 baz");
        assert!(input.handle_mouse(
            rect,
            mouse_point(1.2, 0.0, MouseKind::Down(MouseButton::Left), 2),
            1
        ));
        assert_eq!(input.selection(), Some((0, 7)));
        assert_eq!(input.selected_text(), Some("foo_bar"));
        assert!(input.is_mouse_dragging());
        assert!(input.handle_mouse(rect, mouse(1, 0, MouseKind::Up(MouseButton::Left)), 2));
        assert_eq!(input.selected_text(), Some("foo_bar"));
        // Right half of a word character still selects the whole word.
        assert!(input.handle_mouse(
            rect,
            mouse_point(1.9, 0.0, MouseKind::Down(MouseButton::Left), 2),
            3
        ));
        assert_eq!(input.selection(), Some((0, 7)));
        // Punctuation selects its cluster.
        assert!(input.handle_mouse(
            rect,
            mouse_point(7.2, 0.0, MouseKind::Down(MouseButton::Left), 2),
            4
        ));
        assert_eq!(input.selection(), Some((7, 8)));
        assert_eq!(input.selected_text(), Some("-"));
        assert!(input.handle_mouse(
            rect,
            mouse_point(9.2, 0.0, MouseKind::Down(MouseButton::Left), 2),
            5
        ));
        assert_eq!(input.selected_text(), Some("123"));
        // Triple click selects the whole text.
        assert!(input.handle_mouse(
            rect,
            mouse_point(1.2, 0.0, MouseKind::Down(MouseButton::Left), 3),
            6
        ));
        assert_eq!(input.selection(), Some((0, 15)));
        assert_eq!(input.selected_text(), Some("foo_bar-123 baz"));

        let mut cjk = TextInputState::with_text("中a中");
        let r = Rect::new(0, 0, 10, 1);
        assert!(cjk.handle_mouse(
            r,
            mouse_point(0.2, 0.0, MouseKind::Down(MouseButton::Left), 2),
            1
        ));
        assert_eq!(cjk.selection(), Some((0, 1)));
        assert_eq!(cjk.selected_text(), Some("中"));
        assert!(cjk.handle_mouse(
            r,
            mouse_point(2.2, 0.0, MouseKind::Down(MouseButton::Left), 2),
            2
        ));
        assert_eq!(cjk.selection(), Some((1, 2)));
        assert_eq!(cjk.selected_text(), Some("a"));

        let mut cluster = TextInputState::with_text(" e\u{301} ");
        assert!(cluster.handle_mouse(
            r,
            mouse_point(1.2, 0.0, MouseKind::Down(MouseButton::Left), 2),
            1
        ));
        assert_eq!(cluster.selection(), Some((1, 3)));
        assert_eq!(cluster.selected_text(), Some("e\u{301}"));
    }

    #[test]
    fn mouse_mapping_respects_scroll_soft_wrap_and_cleans_up_after_up() {
        let mut input = TextInputState::with_text("0123456789");
        let rect = Rect::new(3, 4, 5, 1);
        input.set_viewport(5, 1);
        assert_eq!(input.scroll_col(), 6);
        // Rendered columns are content columns 6..11.
        assert_eq!(input.index_at_point(rect, 3.2, 4.0), 6);
        assert_eq!(input.index_at_point(rect, 3.8, 4.0), 7);
        assert_eq!(input.index_at_point(rect, 4.2, 4.0), 7);
        assert!(input.handle_mouse(
            rect,
            mouse_point(3.8, 4.0, MouseKind::Down(MouseButton::Left), 1),
            1
        ));
        assert_eq!(input.cursor(), 7);
        // Dragging to the right edge/end auto-keeps the cursor visible.
        assert!(input.handle_mouse(
            rect,
            mouse_point(
                rect.right() as f32 + 2.0,
                4.0,
                MouseKind::Drag(MouseButton::Left),
                0
            ),
            2
        ));
        assert_eq!(input.cursor(), 10);
        assert_eq!(input.scroll_col(), 6);
        assert!(input.handle_mouse(rect, mouse(0, 0, MouseKind::Up(MouseButton::Left)), 3));

        let mut multi = TextInputState::new().multiline(true);
        multi.set_text("l0\nl1\nl2\nl3\nl4");
        multi.set_viewport(4, 2);
        assert_eq!(multi.scroll_row(), 3);
        let mrect = Rect::new(2, 1, 4, 2);
        // Visible rows are logical lines 3 and 4.
        assert_eq!(multi.index_at_point(mrect, 2.2, 1.0), 9);
        assert_eq!(multi.index_at_point(mrect, 3.2, 1.0), 10);
        assert_eq!(multi.index_at_point(mrect, 2.2, 2.0), 12);
        assert!(multi.handle_mouse(
            mrect,
            mouse_point(3.2, 1.0, MouseKind::Down(MouseButton::Left), 1),
            4
        ));
        assert_eq!(multi.cursor(), 10);
        assert!(multi.handle_mouse(
            mrect,
            mouse_point(4.2, 2.0, MouseKind::Drag(MouseButton::Left), 0),
            5
        ));
        assert_eq!(multi.cursor(), 14);
        assert!(multi.handle_mouse(mrect, mouse(0, 0, MouseKind::Up(MouseButton::Left)), 6));

        let mut wrap = TextInputState::new().multiline(true).soft_wrap(true);
        wrap.set_text("一二三四五六");
        wrap.set_viewport(4, 2);
        assert_eq!(wrap.scroll_row(), 1);
        let wrect = Rect::new(1, 0, 4, 2);
        // Visible row 0 is wrapped line "三四" (chars 2..4), row 1 is "五六".
        assert_eq!(wrap.index_at_point(wrect, 1.2, 0.0), 2);
        assert_eq!(wrap.index_at_point(wrect, 2.2, 0.0), 3);
        assert_eq!(wrap.index_at_point(wrect, 1.2, 1.0), 4);
        assert_eq!(wrap.index_at_point(wrect, 2.2, 1.0), 5);
        assert!(wrap.handle_mouse(
            wrect,
            mouse_point(2.2, 0.0, MouseKind::Down(MouseButton::Left), 1),
            7
        ));
        assert_eq!(wrap.cursor(), 3);
        assert!(wrap.handle_mouse(
            wrect,
            mouse_point(2.2, 1.0, MouseKind::Drag(MouseButton::Left), 0),
            8
        ));
        assert_eq!(wrap.selection(), Some((3, 5)));
        assert_eq!(wrap.selected_text(), Some("四五"));
        assert!(wrap.handle_mouse(wrect, mouse(0, 0, MouseKind::Up(MouseButton::Left)), 9));

        // Right click is ignored; Up without dragging is not consumed.
        let before = (input.cursor(), input.selection());
        assert!(!input.handle_mouse(rect, mouse(4, 4, MouseKind::Down(MouseButton::Right)), 10));
        assert_eq!((input.cursor(), input.selection()), before);
        assert!(!input.is_mouse_dragging());
        assert!(!input.handle_mouse(rect, mouse(4, 4, MouseKind::Up(MouseButton::Left)), 11));
    }

    #[test]
    fn mouse_handle_rendered_uses_saved_rect() {
        use crate::buffer::Buffer;
        use crate::rect::Rect;

        let mut input = TextInputState::with_text("hello");
        let rect = Rect::new(1, 1, 8, 1);
        // No render yet: convenience helper ignores events.
        assert!(!input.handle_mouse_rendered(
            mouse_point(1.0, 1.0, MouseKind::Down(MouseButton::Left), 1),
            1
        ));
        let mut buf = Buffer::new(12, 3);
        {
            let mut v = buf.view();
            input.render(&mut v, rect, 0, &TextInputOptions::default());
        }
        assert!(input.handle_mouse_rendered(
            mouse_point(1.0, 1.0, MouseKind::Down(MouseButton::Left), 1),
            2
        ));
        assert_eq!(input.cursor(), 0);
        assert!(input.handle_mouse_rendered(
            mouse_point(3.8, 1.0, MouseKind::Drag(MouseButton::Left), 0),
            3
        ));
        assert_eq!(input.selection(), Some((0, 3)));
        assert_eq!(input.selected_text(), Some("hel"));
        assert!(input.handle_mouse_rendered(mouse(3, 1, MouseKind::Up(MouseButton::Left)), 4));
        assert!(!input.is_mouse_dragging());
        assert_eq!(input.selection(), Some((0, 3)));
        assert_eq!(input.copy_selection().as_deref(), Some("hel"));
        assert_eq!(input.cut_selection().as_deref(), Some("hel"));
        assert_eq!(input.text(), "lo");
        input.paste("HELLO");
        assert_eq!(input.text(), "HELLOlo");
    }
}
