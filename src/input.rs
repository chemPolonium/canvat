//! Editable text input state with Unicode-aware cursor movement, selection,
//! viewport scrolling and blink timing.
//!
//! Cursor positions and selection ranges are expressed in **char indices**
//! (Unicode scalar values), never byte offsets. Editing operations handle
//! combining marks, ZWJ sequences, CJK wide characters and non-BMP characters
//! as single clusters.

use crate::app::{Key, KeyEvent};
use crate::buffer::char_width;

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

/// Editable text input state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputState {
    text: String,
    /// Cursor position in Unicode scalar values (`0..=char_count`).
    cursor: usize,
    /// Selection anchor in char indices; `None` when there is no selection.
    anchor: Option<usize>,
    multiline: bool,
    scroll_row: usize,
    scroll_col: u16,
    viewport_w: u16,
    viewport_h: u16,
    last_activity_tick: u64,
}

impl Default for TextInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl TextInputState {
    /// Create an empty single-line input state.
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            anchor: None,
            multiline: false,
            scroll_row: 0,
            scroll_col: 0,
            viewport_w: 0,
            viewport_h: 0,
            last_activity_tick: 0,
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

    /// True if multi-line mode is enabled.
    pub const fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// Current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the text (normalized for the current input mode), clear the
    /// selection and move the cursor to the end.
    pub fn set_text(&mut self, text: impl AsRef<str>) {
        self.text = self.normalize(text.as_ref());
        self.cursor = char_count(&self.text);
        self.anchor = None;
        self.scroll_row = 0;
        self.scroll_col = 0;
        self.ensure_cursor_visible();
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
    }

    /// Select the char index range `start..end` (clamped and reordered as
    /// needed). An empty range clears the selection and places the cursor at
    /// `start`.
    pub fn select_range(&mut self, start: usize, end: usize) {
        let n = char_count(&self.text);
        let start = start.min(n);
        let end = end.min(n);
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

    /// Clear the selection (cursor stays in place).
    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    /// Insert text at the cursor (or replace the selection).
    ///
    /// In single-line mode newlines are converted to spaces and tabs to four
    /// spaces; in multi-line mode `\r\n` / `\r` are normalized to `\n`.
    pub fn insert(&mut self, text: &str) {
        let insert = self.normalize(text);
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

    fn set_cursor(&mut self, next: usize, extend: bool) {
        let next = next.min(char_count(&self.text));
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

    /// Move to the start (`direction < 0`) or end of the current line. With
    /// `whole_text`, move to the start/end of the whole document instead.
    pub fn move_line_edge(&mut self, direction: i32, whole_text: bool, extend: bool) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        let (line_start, line_end, _, _) = line_metrics(&chars, self.cursor);
        let target = match (direction < 0, whole_text) {
            (true, false) => line_start,
            (true, true) => 0,
            (false, false) => line_end,
            (false, true) => chars.len(),
        };
        if target == self.cursor && self.anchor.is_none() {
            return false;
        }
        self.set_cursor(target, extend);
        true
    }

    /// Move vertically by `delta` lines in multi-line mode while preserving
    /// the display column as closely as possible.
    pub fn move_vertical(&mut self, delta: i32, extend: bool) -> bool {
        if !self.multiline || delta == 0 {
            return false;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let (_, _, row, col) = line_metrics(&chars, self.cursor);
        let line_count = 1 + chars.iter().filter(|&&c| c == '\n').count();
        let target_row = (row as i64 + delta as i64).clamp(0, line_count as i64 - 1) as usize;
        if target_row == row {
            return false;
        }
        let (start, end) = line_bounds(&chars, target_row);
        // Walk clusters of the target line until the display column is reached.
        let line_text: String = chars[start..end].iter().collect();
        let mut target_col = 0u16;
        let mut target = start;
        for (s, e) in clusters(&line_text) {
            let cluster_w: u16 = line_text.chars().skip(s).take(e - s).map(char_width).sum();
            if target_col + cluster_w > col {
                break;
            }
            target_col += cluster_w;
            target = start + e;
        }
        self.set_cursor(target, extend);
        true
    }

    /// Update the viewport size in cells and keep the cursor visible.
    pub fn set_viewport(&mut self, width: u16, height: u16) {
        self.viewport_w = width;
        self.viewport_h = if self.multiline { height.max(1) } else { 1 };
        self.ensure_cursor_visible();
    }

    /// Logical row (0-based line index) of the cursor.
    pub fn cursor_row(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        line_metrics(&chars, self.cursor).2
    }

    /// Display column (in cells) of the cursor within its current line.
    pub fn cursor_col(&self) -> u16 {
        let chars: Vec<char> = self.text.chars().collect();
        line_metrics(&chars, self.cursor).3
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
        let (line_start, line_end, row, col) = line_metrics(&chars, self.cursor);
        let vh = self.viewport_h as usize;
        let line_count = 1 + chars.iter().filter(|&&c| c == '\n').count();
        if line_count <= vh {
            self.scroll_row = 0;
        } else if row < self.scroll_row {
            self.scroll_row = row;
        } else if row >= self.scroll_row + vh {
            self.scroll_row = row + 1 - vh;
        }
        let vw = self.viewport_w;
        let line_w: usize = chars[line_start..line_end]
            .iter()
            .map(|&c| char_width(c) as usize)
            .sum();
        if line_w < vw as usize {
            self.scroll_col = 0;
        } else if col < self.scroll_col {
            self.scroll_col = col;
        } else if col >= self.scroll_col + vw {
            // Align the scroll offset to a cluster boundary so wide glyphs
            // are never cut in half.
            let target = col + 1 - vw;
            let line_text: String = chars[line_start..line_end].iter().collect();
            let mut boundary = 0u16;
            for (s, e) in clusters(&line_text) {
                if boundary >= target {
                    break;
                }
                let cw: u16 = line_text.chars().skip(s).take(e - s).map(char_width).sum();
                if boundary + cw > col {
                    break;
                }
                boundary += cw;
            }
            self.scroll_col = boundary.min(col);
        }
    }

    /// Reset the blink timer (usually called from input events).
    pub fn touch(&mut self, ticks: u64) {
        self.last_activity_tick = ticks;
    }

    /// Whether the blinking cursor should be visible at `ticks`. The cursor
    /// starts visible and toggles every `half_period` ticks.
    pub fn cursor_visible(&self, ticks: u64, half_period: u32) -> bool {
        if half_period == 0 {
            return true;
        }
        let elapsed = ticks.saturating_sub(self.last_activity_tick);
        (elapsed / half_period as u64).is_multiple_of(2)
    }

    /// Number of logical lines (`\n`-separated).
    pub fn line_count(&self) -> usize {
        1 + self.text.chars().filter(|&c| c == '\n').count()
    }

    /// Text of logical line `row` (without its trailing newline).
    pub fn line(&self, row: usize) -> Option<&str> {
        self.text.split('\n').nth(row)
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

fn line_bounds(chars: &[char], row: usize) -> (usize, usize) {
    let mut current = 0usize;
    let mut start = 0usize;
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '\n' {
            if current == row {
                return (start, i);
            }
            current += 1;
            start = i + 1;
        }
    }
    (start, chars.len())
}

fn line_metrics(chars: &[char], cursor: usize) -> (usize, usize, usize, u16) {
    let mut row = 0usize;
    let mut line_start = 0usize;
    let cursor = cursor.min(chars.len());
    for (i, &ch) in chars.iter().enumerate() {
        if i == cursor {
            let end = chars[i..]
                .iter()
                .position(|&c| c == '\n')
                .map(|p| i + p)
                .unwrap_or(chars.len());
            let col: u16 = chars[line_start..cursor]
                .iter()
                .map(|&c| char_width(c))
                .fold(0u16, |a, b| a.saturating_add(b));
            return (line_start, end, row, col);
        }
        if ch == '\n' {
            row += 1;
            line_start = i + 1;
        }
    }
    let col: u16 = chars[line_start..cursor]
        .iter()
        .map(|&c| char_width(c))
        .fold(0u16, |a, b| a.saturating_add(b));
    (line_start, chars.len(), row, col)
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
}
