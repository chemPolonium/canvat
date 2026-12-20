//! Small state helpers for common interactive patterns.
//!
//! These are deliberately lightweight and drawing-agnostic: they track scroll
//! offsets, selection and viewport windows, while callers keep full control
//! over rendering with [`View`] primitives.

use std::ops::Range;

use crate::app::Key;
use crate::buffer::View;
use crate::rect::Rect;
use crate::style::Style;

/// Vertical scroll state for a list or document of `len` items.
///
/// `offset` is the first visible item and `viewport` is the number of visible
/// rows in cells. All operations clamp to valid ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScrollState {
    offset: usize,
    len: usize,
    viewport: u16,
}

impl ScrollState {
    /// Create an empty scroll state.
    pub const fn new() -> Self {
        Self {
            offset: 0,
            len: 0,
            viewport: 0,
        }
    }

    /// Create a scroll state with `len` items.
    pub const fn with_len(len: usize) -> Self {
        Self {
            offset: 0,
            len,
            viewport: 0,
        }
    }

    /// Number of items.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// True if there are no items.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Index of the first visible item.
    pub const fn offset(&self) -> usize {
        self.offset
    }

    /// Number of visible rows.
    pub const fn viewport(&self) -> u16 {
        self.viewport
    }

    /// Largest valid offset.
    pub fn max_offset(&self) -> usize {
        self.len.saturating_sub(self.viewport as usize)
    }

    /// Update the number of items, clamping the offset if needed.
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
        self.offset = self.offset.min(self.max_offset());
    }

    /// Update the visible row count, clamping the offset if needed.
    pub fn set_viewport(&mut self, rows: u16) {
        self.viewport = rows;
        self.offset = self.offset.min(self.max_offset());
    }

    /// Scroll to `offset` (clamped). Returns `true` if the offset changed.
    pub fn scroll_to(&mut self, offset: usize) -> bool {
        let next = offset.min(self.max_offset());
        let changed = next != self.offset;
        self.offset = next;
        changed
    }

    /// Scroll by `delta` rows (signed, clamped). Returns `true` if changed.
    pub fn scroll_by(&mut self, delta: i32) -> bool {
        let next = (self.offset as i64 + delta as i64).clamp(0, self.max_offset() as i64) as usize;
        self.scroll_to(next)
    }

    /// Adjust the offset so item `index` is visible (when the viewport is
    /// non-empty and the item exists).
    pub fn ensure_visible(&mut self, index: usize) {
        if self.viewport == 0 || index >= self.len {
            return;
        }
        let vp = self.viewport as usize;
        let mut offset = self.offset;
        if index < offset {
            offset = index;
        } else if index >= offset + vp {
            offset = index + 1 - vp;
        }
        self.offset = offset.min(self.max_offset());
    }

    /// Range of item indices currently visible.
    pub fn visible_range(&self) -> Range<usize> {
        let start = self.offset.min(self.len);
        let end = start.saturating_add(self.viewport as usize).min(self.len);
        start..end
    }

    /// True if content exceeds the viewport.
    pub fn can_scroll(&self) -> bool {
        self.len > self.viewport as usize
    }

    /// Scrollbar thumb geometry `(start_row, height)` within the viewport, or
    /// `None` when no scrolling is needed.
    pub fn scrollbar_thumb(&self) -> Option<(u16, u16)> {
        let vp = self.viewport as usize;
        if vp == 0 || self.len <= vp {
            return None;
        }
        let thumb_h = ((vp * vp) / self.len).max(1).min(vp);
        let travel = vp - thumb_h;
        let max_off = self.len - vp;
        let start = (self.offset * travel).checked_div(max_off).unwrap_or(0);
        Some((start as u16, thumb_h as u16))
    }

    /// Draw a vertical scrollbar into `rect` (normally one cell wide, with
    /// `rect.h` rows). The track uses `│` in `track` style and the thumb uses
    /// `█` in `thumb` style.
    pub fn draw_scrollbar(&self, view: &mut View<'_>, rect: Rect, track: Style, thumb: Style) {
        if rect.is_empty() || rect.w == 0 {
            return;
        }
        let h = rect.h as usize;
        let thumb_geom = if self.len > h {
            let thumb_h = ((h * h) / self.len).max(1).min(h);
            let travel = h - thumb_h;
            let max_off = self.max_offset();
            let start = (self.offset.min(max_off) * travel)
                .checked_div(max_off)
                .unwrap_or(0);
            Some((start, thumb_h))
        } else {
            None
        };
        for row in 0..h {
            let (ch, style) = match thumb_geom {
                Some((start, size)) if row >= start && row < start + size => ('█', thumb),
                Some(_) => ('│', track),
                None => ('│', track),
            };
            let mut buf = [0u8; 4];
            let text = ch.encode_utf8(&mut buf);
            view.print(rect.x, rect.y + row as u16, text, style);
        }
    }
}

/// Selection + viewport state for a vertical list of `len` items.
///
/// The selected item is always kept inside the visible range when the
/// viewport is non-empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListState {
    len: usize,
    selected: usize,
    scroll: ScrollState,
}

impl ListState {
    /// Create a list state for `len` items with item 0 selected.
    pub fn new(len: usize) -> Self {
        let mut state = Self {
            len,
            selected: 0,
            scroll: ScrollState::with_len(len),
        };
        state.ensure_visible();
        state
    }

    /// Number of items.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// True if the list has no items.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Currently selected item index.
    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// Index of the first visible item.
    pub const fn offset(&self) -> usize {
        self.scroll.offset()
    }

    /// Number of visible rows.
    pub const fn viewport(&self) -> u16 {
        self.scroll.viewport()
    }

    /// Visible item index range.
    pub fn visible_range(&self) -> Range<usize> {
        self.scroll.visible_range()
    }

    /// Update the number of items, clamping selection and scroll offset.
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
        self.scroll.set_len(len);
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
        self.ensure_visible();
    }

    /// Set the visible row count and keep the selection visible.
    pub fn set_viewport(&mut self, rows: u16) {
        self.scroll.set_viewport(rows);
        self.ensure_visible();
    }

    /// Select `index` (clamped to the list). Returns `true` if it changed.
    pub fn select(&mut self, index: usize) -> bool {
        if self.len == 0 {
            return false;
        }
        let next = index.min(self.len - 1);
        let changed = next != self.selected;
        self.selected = next;
        self.ensure_visible();
        changed
    }

    /// Select `index` modulo the list length (useful for wrapping lists).
    pub fn select_wrapping(&mut self, index: usize) -> bool {
        if self.len == 0 {
            return false;
        }
        let next = index % self.len;
        let changed = next != self.selected;
        self.selected = next;
        self.ensure_visible();
        changed
    }

    /// Move selection by `delta` items, optionally wrapping at the ends.
    pub fn move_by(&mut self, delta: i32, wrap: bool) -> bool {
        if self.len == 0 {
            return false;
        }
        let n = self.len as i64;
        let mut next = self.selected as i64 + delta as i64;
        if wrap {
            next = next.rem_euclid(n);
        } else {
            next = next.clamp(0, n - 1);
        }
        let next = next as usize;
        let changed = next != self.selected;
        self.selected = next;
        self.ensure_visible();
        changed
    }

    /// Move by pages of the current viewport height.
    pub fn page_by(&mut self, pages: i32) -> bool {
        let step = self.scroll.viewport().max(1) as i32;
        self.move_by(pages.saturating_mul(step), false)
    }

    /// Handle common navigation keys (`Up`, `Down`, `PageUp`, `PageDown`,
    /// `Home`, `End`). Returns `true` if the selection or scroll changed.
    pub fn handle_key(&mut self, key: Key, wrap: bool) -> bool {
        match key {
            Key::Up => self.move_by(-1, wrap),
            Key::Down => self.move_by(1, wrap),
            Key::PageUp => self.page_by(-1),
            Key::PageDown => self.page_by(1),
            Key::Home => self.select(0),
            Key::End => self.select(self.len.saturating_sub(1)),
            _ => false,
        }
    }

    /// Keep the selected item visible in the viewport.
    pub fn ensure_visible(&mut self) {
        self.scroll.ensure_visible(self.selected);
    }

    /// Map a cell position inside `rect` to the item index drawn on that row.
    ///
    /// `rect` is the list viewport (its height should match
    /// [`ListState::set_viewport`]); returns `None` outside the rect or past
    /// the last item.
    pub fn hit(&self, rect: Rect, x: u16, y: u16) -> Option<usize> {
        if !rect.contains(x, y) || self.scroll.viewport() == 0 {
            return None;
        }
        let row = (y - rect.y) as usize;
        if row >= self.scroll.viewport() as usize {
            return None;
        }
        let index = self.scroll.offset() + row;
        (index < self.len).then_some(index)
    }

    /// Scrollbar thumb geometry relative to the viewport.
    pub fn scrollbar_thumb(&self) -> Option<(u16, u16)> {
        self.scroll.scrollbar_thumb()
    }

    /// Draw the list's vertical scrollbar into `rect`.
    pub fn draw_scrollbar(&self, view: &mut View<'_>, rect: Rect, track: Style, thumb: Style) {
        self.scroll.draw_scrollbar(view, rect, track, thumb);
    }

    /// Access the underlying scroll state.
    pub const fn scroll(&self) -> &ScrollState {
        &self.scroll
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    #[test]
    fn scroll_state_clamps_and_tracks_visible_range() {
        let mut s = ScrollState::with_len(10);
        s.set_viewport(4);
        assert_eq!(s.visible_range(), 0..4);
        assert_eq!(s.max_offset(), 6);
        assert!(s.scroll_by(100));
        assert_eq!(s.offset(), 6);
        assert_eq!(s.visible_range(), 6..10);
        assert!(s.scroll_by(-100));
        assert_eq!(s.offset(), 0);
        s.ensure_visible(7);
        assert_eq!(s.offset(), 4);
        assert_eq!(s.visible_range(), 4..8);
        s.ensure_visible(1);
        assert_eq!(s.offset(), 1);
        assert_eq!(s.scrollbar_thumb(), Some((0, 1)));
        s.scroll_to(4);
        assert_eq!(s.scrollbar_thumb(), Some((2, 1)));
        s.set_len(3);
        assert_eq!(s.offset(), 0);
        assert_eq!(s.scrollbar_thumb(), None);
    }

    #[test]
    fn list_state_selection_and_viewport_work() {
        let mut list = ListState::new(12);
        list.set_viewport(4);
        assert_eq!(list.visible_range(), 0..4);
        assert!(list.move_by(-1, true));
        assert_eq!(list.selected(), 11);
        assert_eq!(list.offset(), 8);
        assert_eq!(list.visible_range(), 8..12);
        assert!(list.move_by(1, true));
        assert_eq!(list.selected(), 0);
        assert_eq!(list.offset(), 0);
        assert!(list.page_by(1));
        assert_eq!(list.selected(), 4);
        assert_eq!(list.offset(), 1);
        assert!(list.handle_key(Key::End, false));
        assert_eq!(list.selected(), 11);
        assert_eq!(list.offset(), 8);
        assert!(list.select(2));
        assert_eq!(list.offset(), 2);
        list.set_len(2);
        assert_eq!(list.selected(), 1);
        assert_eq!(list.offset(), 0);
        list.set_len(0);
        assert_eq!(list.selected(), 0);
        assert!(!list.move_by(1, true));
    }

    #[test]
    fn list_hit_test_and_scrollbar_draw() {
        let mut list = ListState::new(10);
        list.set_viewport(4);
        list.select(8);
        let rect = Rect::new(2, 1, 5, 4);
        assert_eq!(list.hit(rect, 3, 1), Some(5));
        assert_eq!(list.hit(rect, 3, 4), Some(8));
        assert_eq!(list.hit(rect, 3, 5), None);
        assert_eq!(list.hit(Rect::new(0, 0, 1, 4), 5, 0), None);

        let mut buf = Buffer::new(4, 4);
        {
            let mut v = buf.view();
            list.draw_scrollbar(
                &mut v,
                Rect::new(0, 0, 1, 4),
                Style::new(),
                Style::new().bold(),
            );
        }
        assert_eq!(buf.cell(0, 0).ch, '│');
        assert_eq!(buf.cell(0, 2).ch, '█');
    }
}
