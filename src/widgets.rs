//! Stateful controls and common interactive patterns for `canvat`.
//!
//! These are deliberately lightweight: each control owns only its small state
//! (value/selection/hover/press/focus/enabled), handles mouse/keyboard input
//! against a caller-provided [`Rect`], and draws itself through [`View`]
//! primitives using a shared [`ControlStyle`]. There is no retained widget
//! tree; callers compose layout and focus order.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, ButtonState, Rect, Theme};
//!
//! let theme = Theme::roxy();
//! let mut button = ButtonState::new();
//! button.set_focused(true);
//!
//! let mut buf = Buffer::new(24, 3);
//! let mut view = buf.view();
//! let rect = Rect::new(2, 1, 12, 1);
//! button.render(&mut view, rect, "Apply", &theme.control);
//! assert_eq!(buf.cell(2, 1).style.bg, theme.control.focused.bg);
//! ```

use std::ops::Range;

use crate::app::{Key, MouseButton, MouseEvent, MouseKind};
use crate::bar::{BarOrientation, BarStyle};
use crate::buffer::{View, text_width};
use crate::rect::{Align, Rect};
use crate::scrollbar::ScrollbarStyle;
use crate::style::Style;
use crate::vector::{Fill, Stroke};

/// Rows/columns scrolled per mouse wheel notch by list, table and command
/// palette controls (`3`). Also available as [`ScrollState::WHEEL_STEP`].
pub const WHEEL_STEP: i32 = 3;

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
    /// Rows scrolled per mouse wheel notch by [`ScrollState::handle_wheel`]
    /// and by list/table/command-palette controls (`3`).
    pub const WHEEL_STEP: i32 = crate::widgets::WHEEL_STEP;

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

    /// Map a cell position inside the list viewport `rect` to the item index
    /// drawn on that row. Returns `None` outside `rect`, past the viewport or
    /// past the last item.
    pub fn hit(&self, rect: Rect, x: u16, y: u16) -> Option<usize> {
        if !rect.contains(x, y) || self.viewport == 0 {
            return None;
        }
        let row = (y - rect.y) as usize;
        if row >= self.viewport as usize {
            return None;
        }
        let index = self.offset + row;
        (index < self.len).then_some(index)
    }

    /// Handle a mouse wheel event: `ScrollUp` / `ScrollDown` scroll by
    /// [`ScrollState::WHEEL_STEP`] rows (`3`). Other event kinds return
    /// `false`. Returns `true` if the offset changed.
    pub fn handle_wheel(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseKind::ScrollUp => self.scroll_by(-Self::WHEEL_STEP),
            MouseKind::ScrollDown => self.scroll_by(Self::WHEEL_STEP),
            _ => false,
        }
    }

    /// Area-gated wheel handler for stateless list/popup viewports: handles
    /// `ScrollUp` / `ScrollDown` by [`ScrollState::WHEEL_STEP`] rows only when
    /// the pointer is inside `area`. Returns `true` if the offset changed.
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> bool {
        if !area.contains(event.x, event.y) {
            return false;
        }
        self.handle_wheel(event)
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

    fn scrollbar_geometry_frac(&self, rect: Rect) -> (f32, f32) {
        let track = rect.h as f64;
        let vp = if self.viewport > 0 {
            self.viewport as f64
        } else {
            track
        };
        let total = self.len as f64;
        if total <= vp || track <= 0.0 {
            return (0.0, 0.0);
        }
        let thumb = ((track * vp) / total).min(track).max(f64::EPSILON);
        let travel = (track - thumb).max(0.0);
        let max_off = (total - vp).max(0.0);
        let start = if max_off > 0.0 {
            ((self.offset as f64).min(max_off) * travel / max_off).clamp(0.0, travel)
        } else {
            0.0
        };
        (start as f32, thumb as f32)
    }

    /// Smooth (fractional-cell) scrollbar thumb geometry `(start_row, height)`
    /// relative to [`ScrollState::viewport`] rows. The thumb length is exactly
    /// `viewport / len` of the track length.
    pub fn scrollbar_thumb_frac(&self) -> Option<(f32, f32)> {
        if self.viewport == 0 || self.len <= self.viewport as usize {
            return None;
        }
        let track = self.viewport as f64;
        let total = self.len as f64;
        let vp = self.viewport as f64;
        let thumb = ((track * vp) / total).min(track).max(f64::EPSILON);
        let travel = (track - thumb).max(0.0);
        let max_off = (total - vp).max(0.0);
        let start = if max_off > 0.0 {
            ((self.offset as f64).min(max_off) * travel / max_off).clamp(0.0, travel)
        } else {
            0.0
        };
        Some((start as f32, thumb as f32))
    }

    /// Draw a traditional rectangular pixel-vector vertical scrollbar into
    /// `rect` (normally one cell wide, with `rect.h` rows).
    ///
    /// `style` controls the lane track/thumb fills and optional outer border
    /// ([`ScrollbarStyle`]); lane cells are cleared to the track background and
    /// the thumb height is proportional to `viewport / len`. Use
    /// [`Theme::scrollbar_style`](crate::Theme::scrollbar_style) /
    /// [`ThemePalette::scrollbar_style`](crate::ThemePalette::scrollbar_style)
    /// for the active theme. The native window backend renders the vector
    /// layers anti-aliased; call [`ScrollState::draw_scrollbar_chars`] when
    /// character-cell scrollbars are desired.
    pub fn draw_scrollbar(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        if rect.is_empty() || rect.w == 0 {
            return;
        }
        let (start, size) = self.scrollbar_geometry_frac(rect);
        style.draw_vertical(view, rect, start, size);
    }

    /// Character-cell variant of [`ScrollState::draw_scrollbar`]: the track
    /// uses `│` and the thumb uses `█`, derived from the
    /// [`ScrollbarStyle`]'s thumb/track colors.
    pub fn draw_scrollbar_chars(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        if rect.is_empty() || rect.w == 0 {
            return;
        }
        let track = style.char_track_style();
        let thumb = style.char_thumb_style();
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

/// Two-dimensional scroll state for wide forms, documents and custom
/// viewports measured in character cells.
///
/// Unlike [`ScrollState`] (which indexes a list of rows), `ScrollAreaState`
/// tracks horizontal and vertical pixel-free cell offsets against content and
/// viewport sizes, supports `Shift+wheel` horizontal scrolling, scrollbar
/// thumb geometry/rendering for both axes, and mouse dragging of either
/// scrollbar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollAreaState {
    offset_x: u32,
    offset_y: u32,
    content_w: u32,
    content_h: u32,
    viewport_w: u16,
    viewport_h: u16,
    drag: Option<ScrollAreaDrag>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollAreaAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ScrollAreaDrag {
    axis: ScrollAreaAxis,
    /// Pointer offset from the thumb start, as a fraction of the lane length.
    grab: f32,
}

fn scroll_thumb(
    total: u32,
    viewport: u16,
    offset: u32,
    track_len: usize,
) -> Option<(usize, usize)> {
    let total = total as usize;
    let vp = viewport as usize;
    if vp == 0 || track_len == 0 || total <= vp {
        return None;
    }
    let thumb = ((track_len as u128 * vp as u128) / total as u128).max(1) as usize;
    let thumb = thumb.min(track_len);
    let travel = track_len - thumb;
    let max_off = total - vp;
    let start = ((offset as usize).min(max_off) * travel)
        .checked_div(max_off)
        .unwrap_or(0);
    Some((start, thumb))
}

/// Fractional-cell counterpart of [`scroll_thumb`] used by vector scrollbar
/// rendering so the thumb glides smoothly instead of snapping to whole cells.
fn scroll_thumb_frac(
    total: u32,
    viewport: u16,
    offset: u32,
    track_len: usize,
) -> Option<(f32, f32)> {
    let total = total as f64;
    let vp = viewport as f64;
    let track = track_len as f64;
    if vp <= 0.0 || track <= 0.0 || total <= vp {
        return None;
    }
    let thumb = ((track * vp) / total).min(track).max(f64::EPSILON);
    let travel = (track - thumb).max(0.0);
    let max_off = (total - vp).max(0.0);
    let start = if max_off > 0.0 {
        ((offset as f64).min(max_off) * travel / max_off).clamp(0.0, travel)
    } else {
        0.0
    };
    Some((start as f32, thumb as f32))
}

impl ScrollAreaState {
    /// Create an empty scroll area state.
    pub const fn new() -> Self {
        Self {
            offset_x: 0,
            offset_y: 0,
            content_w: 0,
            content_h: 0,
            viewport_w: 0,
            viewport_h: 0,
            drag: None,
        }
    }

    /// Create a scroll state for content of `content_w × content_h` cells.
    pub const fn with_content(content_w: u32, content_h: u32) -> Self {
        Self {
            offset_x: 0,
            offset_y: 0,
            content_w,
            content_h,
            viewport_w: 0,
            viewport_h: 0,
            drag: None,
        }
    }

    /// Content size in cells.
    pub const fn content_size(&self) -> (u32, u32) {
        (self.content_w, self.content_h)
    }

    /// Viewport size in cells.
    pub const fn viewport_size(&self) -> (u16, u16) {
        (self.viewport_w, self.viewport_h)
    }

    /// Current scroll offset `(x, y)` in cells.
    pub const fn offset(&self) -> (u32, u32) {
        (self.offset_x, self.offset_y)
    }

    /// Current horizontal scroll offset in cells.
    pub const fn offset_x(&self) -> u32 {
        self.offset_x
    }

    /// Current vertical scroll offset in cells.
    pub const fn offset_y(&self) -> u32 {
        self.offset_y
    }

    /// Largest valid horizontal offset.
    pub const fn max_offset_x(&self) -> u32 {
        self.content_w.saturating_sub(self.viewport_w as u32)
    }

    /// Largest valid vertical offset.
    pub const fn max_offset_y(&self) -> u32 {
        self.content_h.saturating_sub(self.viewport_h as u32)
    }

    /// Update content dimensions, clamping offsets if needed.
    pub fn set_content(&mut self, content_w: u32, content_h: u32) {
        self.content_w = content_w;
        self.content_h = content_h;
        self.clamp_offsets();
    }

    /// Update viewport dimensions, clamping offsets if needed.
    pub fn set_viewport(&mut self, viewport_w: u16, viewport_h: u16) {
        self.viewport_w = viewport_w;
        self.viewport_h = viewport_h;
        self.clamp_offsets();
    }

    fn clamp_offsets(&mut self) {
        self.offset_x = self.offset_x.min(self.max_offset_x());
        self.offset_y = self.offset_y.min(self.max_offset_y());
    }

    /// Scroll to `(x, y)`, clamped. Returns `true` if either offset changed.
    pub fn scroll_to(&mut self, x: u32, y: u32) -> bool {
        let next_x = x.min(self.max_offset_x());
        let next_y = y.min(self.max_offset_y());
        let changed = next_x != self.offset_x || next_y != self.offset_y;
        self.offset_x = next_x;
        self.offset_y = next_y;
        changed
    }

    /// Scroll horizontally to `x`, clamped. Returns `true` if changed.
    pub fn scroll_x_to(&mut self, x: u32) -> bool {
        self.scroll_to(x, self.offset_y)
    }

    /// Scroll vertically to `y`, clamped. Returns `true` if changed.
    pub fn scroll_y_to(&mut self, y: u32) -> bool {
        self.scroll_to(self.offset_x, y)
    }

    /// Scroll by `(dx, dy)` cells. Returns `true` if either offset changed.
    pub fn scroll_by(&mut self, dx: i32, dy: i32) -> bool {
        let next_x = (self.offset_x as i64 + dx as i64).clamp(0, self.max_offset_x() as i64) as u32;
        let next_y = (self.offset_y as i64 + dy as i64).clamp(0, self.max_offset_y() as i64) as u32;
        let changed = next_x != self.offset_x || next_y != self.offset_y;
        self.offset_x = next_x;
        self.offset_y = next_y;
        changed
    }

    /// Scroll horizontally by `dx` cells. Returns `true` if changed.
    pub fn scroll_x_by(&mut self, dx: i32) -> bool {
        self.scroll_by(dx, 0)
    }

    /// Scroll vertically by `dy` cells. Returns `true` if changed.
    pub fn scroll_y_by(&mut self, dy: i32) -> bool {
        self.scroll_by(0, dy)
    }

    /// True if content exceeds the viewport horizontally.
    pub const fn can_scroll_x(&self) -> bool {
        self.content_w > self.viewport_w as u32
    }

    /// True if content exceeds the viewport vertically.
    pub const fn can_scroll_y(&self) -> bool {
        self.content_h > self.viewport_h as u32
    }

    /// True if content exceeds the viewport in either axis.
    pub const fn can_scroll(&self) -> bool {
        self.can_scroll_x() || self.can_scroll_y()
    }

    /// True while a scrollbar drag is in progress. While this is set the
    /// caller must keep forwarding `MouseKind::Drag` / `Up` events to
    /// [`ScrollAreaState::handle_mouse`] even when the pointer leaves `area`
    /// so the drag continues under the window's mouse capture.
    pub const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Visible content X range `offset_x..offset_x + viewport_w`.
    pub fn visible_x_range(&self) -> Range<u32> {
        let start = self.offset_x.min(self.content_w);
        start
            ..start
                .saturating_add(self.viewport_w as u32)
                .min(self.content_w)
    }

    /// Visible content Y range `offset_y..offset_y + viewport_h`.
    pub fn visible_y_range(&self) -> Range<u32> {
        let start = self.offset_y.min(self.content_h);
        start
            ..start
                .saturating_add(self.viewport_h as u32)
                .min(self.content_h)
    }

    /// Adjust offsets so the content rectangle `(x, y, w, h)` becomes visible.
    /// Returns `true` if either offset changed.
    pub fn ensure_visible(&mut self, x: u32, y: u32, w: u32, h: u32) -> bool {
        if self.viewport_w == 0 && self.viewport_h == 0 {
            return false;
        }
        let mut next_x = self.offset_x;
        let mut next_y = self.offset_y;
        if self.viewport_w > 0 {
            let vw = self.viewport_w as u32;
            if w >= vw || x < next_x {
                next_x = x;
            } else if x.saturating_add(w) > next_x.saturating_add(vw) {
                next_x = x.saturating_add(w).saturating_sub(vw);
            }
            next_x = next_x.min(self.max_offset_x());
        }
        if self.viewport_h > 0 {
            let vh = self.viewport_h as u32;
            if h >= vh || y < next_y {
                next_y = y;
            } else if y.saturating_add(h) > next_y.saturating_add(vh) {
                next_y = y.saturating_add(h).saturating_sub(vh);
            }
            next_y = next_y.min(self.max_offset_y());
        }
        let changed = next_x != self.offset_x || next_y != self.offset_y;
        self.offset_x = next_x;
        self.offset_y = next_y;
        changed
    }

    /// Map a screen cell inside `area` to content coordinates.
    pub fn to_content(&self, area: Rect, x: u16, y: u16) -> (u32, u32) {
        let cx = self
            .offset_x
            .saturating_add(x.saturating_sub(area.x) as u32);
        let cy = self
            .offset_y
            .saturating_add(y.saturating_sub(area.y) as u32);
        (cx, cy)
    }

    /// Vertical scrollbar thumb `(start_row, height)` relative to the viewport
    /// height, or `None` when scrolling is not needed.
    pub fn v_scrollbar_thumb(&self) -> Option<(u16, u16)> {
        let (start, size) = scroll_thumb(
            self.content_h,
            self.viewport_h,
            self.offset_y,
            self.viewport_h as usize,
        )?;
        Some((start as u16, size as u16))
    }

    /// Smooth (fractional-cell) vertical scrollbar thumb
    /// `(start_row, height)` relative to the viewport height.
    pub fn v_scrollbar_thumb_frac(&self) -> Option<(f32, f32)> {
        scroll_thumb_frac(
            self.content_h,
            self.viewport_h,
            self.offset_y,
            self.viewport_h as usize,
        )
    }

    /// Horizontal scrollbar thumb `(start_col, width)` relative to the viewport
    /// width, or `None` when scrolling is not needed.
    pub fn h_scrollbar_thumb(&self) -> Option<(u16, u16)> {
        let (start, size) = scroll_thumb(
            self.content_w,
            self.viewport_w,
            self.offset_x,
            self.viewport_w as usize,
        )?;
        Some((start as u16, size as u16))
    }

    /// Smooth (fractional-cell) horizontal scrollbar thumb
    /// `(start_col, width)` relative to the viewport width.
    pub fn h_scrollbar_thumb_frac(&self) -> Option<(f32, f32)> {
        scroll_thumb_frac(
            self.content_w,
            self.viewport_w,
            self.offset_x,
            self.viewport_w as usize,
        )
    }

    /// Rectangle of the vertical scrollbar lane inside `area` (one cell on
    /// the right edge; one cell shorter when a horizontal bar is also shown).
    pub fn v_scrollbar_rect(&self, area: Rect) -> Rect {
        if area.is_empty() {
            return Rect::new(area.x, area.y, 0, 0);
        }
        let reserve_bottom = u16::from(self.can_scroll_x() && area.h > 1);
        Rect::new(
            area.right() - 1,
            area.y,
            1,
            area.h.saturating_sub(reserve_bottom),
        )
    }

    /// Rectangle of the horizontal scrollbar lane inside `area` (one cell on
    /// the bottom edge; one cell narrower when a vertical bar is also shown).
    pub fn h_scrollbar_rect(&self, area: Rect) -> Rect {
        if area.is_empty() {
            return Rect::new(area.x, area.y, 0, 0);
        }
        let reserve_right = u16::from(self.can_scroll_y() && area.w > 1);
        Rect::new(
            area.x,
            area.bottom() - 1,
            area.w.saturating_sub(reserve_right),
            1,
        )
    }

    /// Draw the traditional rectangular vertical pixel-vector scrollbar into
    /// `rect` (normally one column wide). `style` controls the track/thumb fills
    /// and optional lane border ([`ScrollbarStyle`]); lane cells are cleared to
    /// the track background, and thumb length is proportional to
    /// `viewport / content`. Use
    /// [`ScrollAreaState::draw_v_scrollbar_chars`] for a character-cell variant.
    pub fn draw_v_scrollbar(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        if rect.is_empty() || rect.w == 0 {
            return;
        }
        let geom = scroll_thumb_frac(
            self.content_h,
            self.viewport_h,
            self.offset_y,
            rect.h as usize,
        );
        let (start, size) = geom.unwrap_or((0.0, 0.0));
        style.draw_vertical(view, rect, start, size);
    }

    /// Draw the traditional rectangular horizontal pixel-vector scrollbar into
    /// `rect` (normally one row high). `style` controls the track/thumb fills
    /// and optional lane border ([`ScrollbarStyle`]); lane cells are cleared to
    /// the track background, and thumb width is proportional to
    /// `viewport / content`. Use
    /// [`ScrollAreaState::draw_h_scrollbar_chars`] for a character-cell variant.
    pub fn draw_h_scrollbar(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        if rect.is_empty() || rect.h == 0 {
            return;
        }
        let geom = scroll_thumb_frac(
            self.content_w,
            self.viewport_w,
            self.offset_x,
            rect.w as usize,
        );
        let (start, size) = geom.unwrap_or((0.0, 0.0));
        style.draw_horizontal(view, rect, start, size);
    }

    /// Character fallback for [`ScrollAreaState::draw_v_scrollbar`]: track
    /// cells use `│`, thumb cells use `█`.
    pub fn draw_v_scrollbar_chars(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        if rect.is_empty() || rect.w == 0 {
            return;
        }
        let track = style.char_track_style();
        let thumb = style.char_thumb_style();
        let len = rect.h as usize;
        let geom = scroll_thumb(self.content_h, self.viewport_h, self.offset_y, len);
        for row in 0..len {
            let (ch, style) = match geom {
                Some((start, size)) if row >= start && row < start + size => ('█', thumb),
                _ => ('│', track),
            };
            let mut buf = [0u8; 4];
            let text = ch.encode_utf8(&mut buf);
            view.print(rect.x, rect.y + row as u16, text, style);
        }
    }

    /// Character fallback for [`ScrollAreaState::draw_h_scrollbar`]: track
    /// cells use `─`, thumb cells use `█`.
    pub fn draw_h_scrollbar_chars(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        if rect.is_empty() || rect.h == 0 {
            return;
        }
        let track = style.char_track_style();
        let thumb = style.char_thumb_style();
        let len = rect.w as usize;
        let geom = scroll_thumb(self.content_w, self.viewport_w, self.offset_x, len);
        for col in 0..len {
            let (ch, style) = match geom {
                Some((start, size)) if col >= start && col < start + size => ('█', thumb),
                _ => ('─', track),
            };
            let mut buf = [0u8; 4];
            let text = ch.encode_utf8(&mut buf);
            view.print(rect.x + col as u16, rect.y, text, style);
        }
    }

    /// Draw both pixel-vector scrollbars for `area` when needed using one
    /// shared [`ScrollbarStyle`]. Lane cells are cleared to the track
    /// background; when both axes are active the remaining bottom-right corner
    /// cell (excluded from both lanes) is cleared to the track background too
    /// so horizontal/vertical scrollbars never leave stale content there.
    /// Drag/hit geometry is unchanged by the purely visual lane border.
    pub fn render_scrollbars(&self, view: &mut View<'_>, area: Rect, style: &ScrollbarStyle) {
        let draw_v = self.can_scroll_y();
        let draw_h = self.can_scroll_x();
        if draw_v {
            self.draw_v_scrollbar(view, self.v_scrollbar_rect(area), style);
        }
        if draw_h {
            self.draw_h_scrollbar(view, self.h_scrollbar_rect(area), style);
        }
        if draw_v && draw_h && !area.is_empty() {
            view.fill_char(
                Rect::new(area.right() - 1, area.bottom() - 1, 1, 1),
                ' ',
                Style::new().bg(style.track.color),
            );
        }
    }

    /// Draw both scrollbars using character glyphs (`│`/`─`/`█`) derived from
    /// [`ScrollbarStyle`].
    pub fn render_scrollbars_chars(&self, view: &mut View<'_>, area: Rect, style: &ScrollbarStyle) {
        let draw_v = self.can_scroll_y();
        let draw_h = self.can_scroll_x();
        if draw_v {
            self.draw_v_scrollbar_chars(view, self.v_scrollbar_rect(area), style);
        }
        if draw_h {
            self.draw_h_scrollbar_chars(view, self.h_scrollbar_rect(area), style);
        }
        if draw_v && draw_h && !area.is_empty() {
            view.fill_char(
                Rect::new(area.right() - 1, area.bottom() - 1, 1, 1),
                ' ',
                Style::new().bg(style.track.color),
            );
        }
    }

    /// Scroll from a wheel event: `ScrollUp`/`ScrollDown` scroll vertically by
    /// `step` cells, or horizontally when `Shift` is held; `ScrollLeft` /
    /// `ScrollRight` scroll horizontally. Returns `true` if either offset
    /// changed. [`ScrollAreaState::handle_mouse`] uses the unified
    /// [`WHEEL_STEP`] (3) when no explicit step is needed.
    pub fn handle_wheel(&mut self, event: MouseEvent, step: u16) -> bool {
        let step = step.max(1) as i32;
        match event.kind {
            MouseKind::ScrollUp if event.shift => self.scroll_x_by(-step),
            MouseKind::ScrollDown if event.shift => self.scroll_x_by(step),
            MouseKind::ScrollUp => self.scroll_y_by(-step),
            MouseKind::ScrollDown => self.scroll_y_by(step),
            MouseKind::ScrollLeft => self.scroll_x_by(-step),
            MouseKind::ScrollRight => self.scroll_x_by(step),
            _ => false,
        }
    }

    fn axis_drag_metrics(&self, axis: ScrollAreaAxis, area: Rect) -> (Rect, u32, f32, u32) {
        match axis {
            ScrollAreaAxis::Vertical => {
                let rect = self.v_scrollbar_rect(area);
                let max = self.max_offset_y();
                let total = self.content_h.max(1) as f32;
                let thumb_frac = (self.viewport_h as f32 / total).clamp(0.0, 1.0);
                (rect, max, thumb_frac, self.offset_y)
            }
            ScrollAreaAxis::Horizontal => {
                let rect = self.h_scrollbar_rect(area);
                let max = self.max_offset_x();
                let total = self.content_w.max(1) as f32;
                let thumb_frac = (self.viewport_w as f32 / total).clamp(0.0, 1.0);
                (rect, max, thumb_frac, self.offset_x)
            }
        }
    }

    fn begin_drag(&mut self, area: Rect, axis: ScrollAreaAxis, fx: f32, fy: f32) -> bool {
        let (rect, max, thumb_frac, offset) = self.axis_drag_metrics(axis, area);
        let lane = match axis {
            ScrollAreaAxis::Vertical => rect.h,
            ScrollAreaAxis::Horizontal => rect.w,
        } as f32;
        if lane <= 0.0 || max == 0 {
            return false;
        }
        let pointer = match axis {
            ScrollAreaAxis::Vertical => (fy - rect.y as f32) / lane,
            ScrollAreaAxis::Horizontal => (fx - rect.x as f32) / lane,
        }
        .clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let current_start = if travel > 0.0 && max > 0 {
            (offset as f32 / max as f32).clamp(0.0, 1.0) * travel
        } else {
            0.0
        };
        let grab = if pointer >= current_start && pointer <= current_start + thumb_frac {
            (pointer - current_start).clamp(0.0, thumb_frac)
        } else {
            thumb_frac * 0.5
        };
        self.drag = Some(ScrollAreaDrag { axis, grab });
        self.drag_to(area, axis, grab, fx, fy)
    }

    fn drag_to(&mut self, area: Rect, axis: ScrollAreaAxis, grab: f32, fx: f32, fy: f32) -> bool {
        let (rect, max, thumb_frac, _) = self.axis_drag_metrics(axis, area);
        let lane = match axis {
            ScrollAreaAxis::Vertical => rect.h,
            ScrollAreaAxis::Horizontal => rect.w,
        } as f32;
        if lane <= 0.0 {
            return false;
        }
        let pointer = match axis {
            ScrollAreaAxis::Vertical => (fy - rect.y as f32) / lane,
            ScrollAreaAxis::Horizontal => (fx - rect.x as f32) / lane,
        }
        .clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let start = (pointer - grab).clamp(0.0, travel);
        let target = if travel > 0.0 && max > 0 {
            ((start / travel) * max as f32)
                .round()
                .clamp(0.0, max as f32) as u32
        } else {
            0
        };
        match axis {
            ScrollAreaAxis::Vertical => {
                let changed = target != self.offset_y;
                self.offset_y = target;
                changed
            }
            ScrollAreaAxis::Horizontal => {
                let changed = target != self.offset_x;
                self.offset_x = target;
                changed
            }
        }
    }

    /// Handle mouse wheel and scrollbar click/drag interactions inside `area`.
    ///
    /// Scrollbar dragging uses the sub-cell pointer precision of
    /// [`MouseEvent::fx`] / [`MouseEvent::fy`] (populated from pixels by the
    /// native window backend), preserves the grab offset when dragging the
    /// thumb, and centres the thumb on the pointer when clicking the track.
    /// Wheel events inside `area` scroll by [`WHEEL_STEP`] (3) cells per notch
    /// (vertical, or horizontal with `Shift`); use
    /// [`ScrollAreaState::handle_wheel`] for a custom step.
    /// Once a drag starts, keep calling this method for `Drag`/`Up` events even
    /// when the pointer is outside `area` (see [`ScrollAreaState::is_dragging`])
    /// so the drag continues while the window holds mouse capture. `area` is
    /// the full viewport rectangle including the scrollbar lanes returned by
    /// [`v_scrollbar_rect`](Self::v_scrollbar_rect) and
    /// [`h_scrollbar_rect`](Self::h_scrollbar_rect). Returns `true` when an
    /// offset changed.
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> bool {
        if let Some(drag) = self.drag {
            match event.kind {
                MouseKind::Drag(MouseButton::Left) => {
                    return self.drag_to(area, drag.axis, drag.grab, event.fx(), event.fy());
                }
                MouseKind::Up(MouseButton::Left) => {
                    self.drag = None;
                    return false;
                }
                _ => {}
            }
        }
        if area.contains(event.x, event.y) {
            if matches!(
                event.kind,
                MouseKind::ScrollUp
                    | MouseKind::ScrollDown
                    | MouseKind::ScrollLeft
                    | MouseKind::ScrollRight
            ) {
                return self.handle_wheel(event, WHEEL_STEP as u16);
            }
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                if self.can_scroll_y() && self.v_scrollbar_rect(area).contains(event.x, event.y) {
                    return self.begin_drag(area, ScrollAreaAxis::Vertical, event.fx(), event.fy());
                }
                if self.can_scroll_x() && self.h_scrollbar_rect(area).contains(event.x, event.y) {
                    return self.begin_drag(
                        area,
                        ScrollAreaAxis::Horizontal,
                        event.fx(),
                        event.fy(),
                    );
                }
            }
        }
        false
    }

    /// Handle arrow/Page/Home/End navigation keys. Up/Down scroll vertically,
    /// Left/Right horizontally, PageUp/PageDown by a viewport height and
    /// Home/End jump to the start/end vertically. Returns `true` if changed.
    pub fn handle_key(&mut self, key: Key) -> bool {
        let page = self.viewport_h.max(1) as i32;
        match key {
            Key::Up => self.scroll_y_by(-1),
            Key::Down => self.scroll_y_by(1),
            Key::Left => self.scroll_x_by(-1),
            Key::Right => self.scroll_x_by(1),
            Key::PageUp => self.scroll_y_by(-page),
            Key::PageDown => self.scroll_y_by(page),
            Key::Home => self.scroll_to(self.offset_x, 0),
            Key::End => self.scroll_to(self.offset_x, self.max_offset_y()),
            _ => false,
        }
    }
}

/// Event produced by [`ListState::handle_mouse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListEvent {
    /// Mouse wheel scrolled the viewport (and kept the selection visible).
    Scrolled,
    /// A left click selected the hit item.
    Selected(usize),
    /// A left double-click activated the hit item.
    Activated(usize),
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
    /// Rows scrolled per mouse wheel notch (`3`).
    pub const WHEEL_STEP: i32 = ScrollState::WHEEL_STEP;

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

    fn keep_selection_visible_after_scroll(&mut self) {
        if self.len == 0 {
            return;
        }
        let visible = self.scroll.visible_range();
        if visible.is_empty() {
            return;
        }
        if self.selected < visible.start {
            self.selected = visible.start.min(self.len - 1);
        } else if self.selected >= visible.end {
            self.selected = visible.end.saturating_sub(1);
        }
    }

    /// Scroll the viewport to `offset` (clamped) and keep the selection inside
    /// the visible range, adjusting it to the nearest visible row when needed.
    /// Returns `true` if the offset or selection changed.
    pub fn scroll_to(&mut self, offset: usize) -> bool {
        let offset_changed = self.scroll.scroll_to(offset);
        let before = self.selected;
        self.keep_selection_visible_after_scroll();
        offset_changed || before != self.selected
    }

    /// Scroll the viewport by `delta` rows (clamped) and keep the selection
    /// inside the visible range, adjusting it to the nearest visible row when
    /// needed. Returns `true` if the offset or selection changed.
    pub fn scroll_by(&mut self, delta: i32) -> bool {
        let offset_changed = self.scroll.scroll_by(delta);
        let before = self.selected;
        self.keep_selection_visible_after_scroll();
        offset_changed || before != self.selected
    }

    /// Handle a mouse wheel event: `ScrollUp` / `ScrollDown` scroll by
    /// [`ListState::WHEEL_STEP`] rows (`3`), keeping the selection visible.
    /// Returns `true` if the offset or selection changed.
    pub fn handle_wheel(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseKind::ScrollUp => self.scroll_by(-Self::WHEEL_STEP),
            MouseKind::ScrollDown => self.scroll_by(Self::WHEEL_STEP),
            _ => false,
        }
    }

    /// Handle mouse events aimed at the list viewport `rect`: wheel scrolling
    /// (`ScrollUp` / `ScrollDown`, [`ListState::WHEEL_STEP`] rows), left-click
    /// selection and left double-click activation.
    ///
    /// Returns `Some(ListEvent::Scrolled)` when the wheel changed the scroll
    /// offset or selection, `Some(ListEvent::Selected(index))` on a single
    /// left click and `Some(ListEvent::Activated(index))` on a left
    /// double-click (`MouseEvent::clicks >= 2`). Events outside `rect`, on an
    /// empty list or with no state change return `None`.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> Option<ListEvent> {
        if !rect.contains(event.x, event.y) || self.len == 0 {
            return None;
        }
        match event.kind {
            MouseKind::ScrollUp | MouseKind::ScrollDown => {
                self.handle_wheel(event).then_some(ListEvent::Scrolled)
            }
            MouseKind::Down(MouseButton::Left) => {
                let index = self.hit(rect, event.x, event.y)?;
                self.select(index);
                if event.clicks >= 2 {
                    Some(ListEvent::Activated(index))
                } else {
                    Some(ListEvent::Selected(index))
                }
            }
            _ => None,
        }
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

    /// Draw the list's vertical pixel-vector scrollbar into `rect` with a
    /// [`ScrollbarStyle`] (track background, thumb, optional lane border).
    pub fn draw_scrollbar(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        self.scroll.draw_scrollbar(view, rect, style);
    }

    /// Draw the list's vertical scrollbar using character glyphs (`│`/`█`)
    /// derived from [`ScrollbarStyle`].
    pub fn draw_scrollbar_chars(&self, view: &mut View<'_>, rect: Rect, style: &ScrollbarStyle) {
        self.scroll.draw_scrollbar_chars(view, rect, style);
    }

    /// Access the underlying scroll state.
    pub const fn scroll(&self) -> &ScrollState {
        &self.scroll
    }
}

/// Visual styles for interactive controls in their normal, hovered, pressed,
/// focused and disabled states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlStyle {
    /// Normal enabled state.
    pub normal: Style,
    /// Mouse hovering.
    pub hover: Style,
    /// Pressed / active (also used for highlighted selections such as the
    /// selected tab).
    pub active: Style,
    /// Keyboard focus.
    pub focused: Style,
    /// Disabled state.
    pub disabled: Style,
}

impl ControlStyle {
    /// Create a style set with `normal` and the standard neutral defaults for
    /// hover (`reversed`), active (`reversed + bold`), focused (`bold +
    /// underline`) and disabled (`dim`).
    pub const fn new(normal: Style) -> Self {
        Self {
            normal,
            hover: Style::new().reversed(),
            active: Style::new().reversed().bold(),
            focused: Style::new().bold().underline(),
            disabled: Style::new().dim(),
        }
    }

    /// Set the hover style.
    pub const fn hover(mut self, style: Style) -> Self {
        self.hover = style;
        self
    }

    /// Set the active / selected style.
    pub const fn active(mut self, style: Style) -> Self {
        self.active = style;
        self
    }

    /// Set the focused style.
    pub const fn focused(mut self, style: Style) -> Self {
        self.focused = style;
        self
    }

    /// Set the disabled style.
    pub const fn disabled(mut self, style: Style) -> Self {
        self.disabled = style;
        self
    }

    /// Resolve the effective style. Disabled wins over everything, then
    /// pressed, hovered, focused and finally normal.
    pub const fn resolve(
        &self,
        enabled: bool,
        hovered: bool,
        pressed: bool,
        focused: bool,
    ) -> Style {
        if !enabled {
            self.disabled
        } else if pressed {
            self.active
        } else if hovered {
            self.hover
        } else if focused {
            self.focused
        } else {
            self.normal
        }
    }
}

impl Default for ControlStyle {
    fn default() -> Self {
        Self::new(Style::DEFAULT)
    }
}

/// State for a push button (hover, press, focus and enabled flags).
///
/// The application owns layout and focus routing; call [`ButtonState::hit`] /
/// [`ButtonState::handle_mouse`] with the button's rectangle and render with
/// [`ButtonState::render`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonState {
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl Default for ButtonState {
    fn default() -> Self {
        Self::new()
    }
}

impl ButtonState {
    /// Create an enabled, unfocused button.
    pub const fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            focused: false,
            enabled: true,
        }
    }

    /// Whether the button accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the button (disabling clears hover/pressed).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Whether the pointer is over the button.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the left button is currently held down on the button.
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether the button has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// True if `(x, y)` is inside `rect`.
    pub const fn hit(&self, rect: Rect, x: u16, y: u16) -> bool {
        rect.contains(x, y)
    }

    /// Update hover/pressed state from a mouse event. Returns `true` when the
    /// left button is released inside the button after being pressed there
    /// (a click).
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = false;
            self.pressed = false;
            return false;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                self.hovered = inside;
                false
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = inside;
                if inside {
                    self.pressed = true;
                }
                false
            }
            MouseKind::Up(MouseButton::Left) => {
                let clicked = self.pressed && inside;
                self.pressed = false;
                self.hovered = inside;
                clicked
            }
            _ => false,
        }
    }

    /// Handle an activation key (`Enter` or `Space`) for a focused button.
    /// Returns `true` when activated.
    pub fn handle_key(&mut self, key: Key) -> bool {
        self.enabled && matches!(key, Key::Enter | Key::Char(' '))
    }

    /// Draw the button filling `rect` with its state style and centering
    /// `label` horizontally and vertically.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, label: &str, style: &ControlStyle) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(self.enabled, self.hovered, self.pressed, self.focused);
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', effective);
        let y = field.height() / 2;
        field.print_aligned(0, y, field.width(), label, Align::Center, effective);
    }
}

/// Width in cells of the shared checkbox/radio glyph slot: 2 cells wide by
/// one row high (approximately square with the default 1:2 cell aspect).
pub const CHOICE_GLYPH_WIDTH: u16 = 2;

/// Column where the label starts after the shared 2-cell glyph slot plus one
/// separating cell.
pub const CHOICE_LABEL_X: u16 = CHOICE_GLYPH_WIDTH + 1;

#[derive(Clone, Copy)]
pub(crate) enum ChoiceGlyph {
    Checkbox { checked: bool },
    Radio { selected: bool },
}

/// Draw a unified checkbox/radio glyph in the 2×1-cell slot at `(x, row)`.
///
/// All views draw real vector shapes through `View::vector_with_viewbox`:
/// a sharp-cornered square/check for checkboxes or a ring/dot for radios.
/// There is no character fallback branch.
pub(crate) fn draw_choice_glyph(
    view: &mut View<'_>,
    x: u16,
    row: u16,
    glyph: ChoiceGlyph,
    style: Style,
) {
    let slot = Rect::new(x, row, CHOICE_GLYPH_WIDTH, 1);
    let mut canvas = view.vector_with_viewbox(slot, 1.0, 1.0);
    let outline = Stroke::new(style.fg, 1.5);
    match glyph {
        ChoiceGlyph::Checkbox { checked } => {
            // Sharp-cornered axis-aligned frame (no corner radius) to
            // match the framework's square/rectangular visual style.
            canvas.stroke_rect(0.15, 0.15, 0.70, 0.70, outline);
            if checked {
                canvas.polyline(
                    &[(0.28, 0.52), (0.44, 0.68), (0.74, 0.32)],
                    Stroke::new(style.fg, 2.0),
                );
            }
        }
        ChoiceGlyph::Radio { selected } => {
            canvas.stroke_ellipse(0.5, 0.5, 0.35, 0.35, outline);
            if selected {
                canvas.fill_ellipse(0.5, 0.5, 0.16, 0.16, Fill::new(style.fg));
            }
        }
    }
}

/// State for a checkbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckboxState {
    checked: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl Default for CheckboxState {
    fn default() -> Self {
        Self::new()
    }
}

impl CheckboxState {
    /// Create an unchecked, enabled checkbox.
    pub const fn new() -> Self {
        Self {
            checked: false,
            hovered: false,
            pressed: false,
            focused: false,
            enabled: true,
        }
    }

    /// Whether the checkbox is checked.
    pub const fn is_checked(&self) -> bool {
        self.checked
    }

    /// Set the checked state. Returns `true` if it changed.
    pub fn set_checked(&mut self, checked: bool) -> bool {
        let changed = checked != self.checked;
        self.checked = checked;
        changed
    }

    /// Toggle the checked state. Returns `true` if it changed.
    pub fn toggle(&mut self) -> bool {
        self.checked = !self.checked;
        true
    }

    /// Whether the checkbox accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the checkbox.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Whether the pointer is over the checkbox.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the left button is held down on the checkbox.
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether the checkbox has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// True if `(x, y)` is inside `rect`.
    pub const fn hit(&self, rect: Rect, x: u16, y: u16) -> bool {
        rect.contains(x, y)
    }

    /// Update hover/pressed state from a mouse event. Returns `true` when the
    /// checkbox is toggled by a left click.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = false;
            self.pressed = false;
            return false;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                self.hovered = inside;
                false
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = inside;
                if inside {
                    self.pressed = true;
                }
                false
            }
            MouseKind::Up(MouseButton::Left) => {
                let clicked = self.pressed && inside;
                self.pressed = false;
                self.hovered = inside;
                if clicked { self.toggle() } else { false }
            }
            _ => false,
        }
    }

    /// Handle `Enter` or `Space` for a focused checkbox. Returns `true` when
    /// toggled.
    pub fn handle_key(&mut self, key: Key) -> bool {
        if self.enabled && matches!(key, Key::Enter | Key::Char(' ')) {
            self.toggle()
        } else {
            false
        }
    }

    /// Draw the checkbox glyph followed by `label` on the first row of `rect`.
    ///
    /// All views draw a sharp-cornered square with an axis-aligned rectangular
    /// outline (plus a checkmark when checked) in the shared 2-cell slot via
    /// [`View::vector_with_viewbox`]; there is no character fallback. The label
    /// starts at [`CHOICE_LABEL_X`].
    pub fn render(&self, view: &mut View<'_>, rect: Rect, label: &str, style: &ControlStyle) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(self.enabled, self.hovered, self.pressed, self.focused);
        let mut field = view.region(rect);
        let clear_w = CHOICE_LABEL_X.min(field.width());
        field.fill_char(Rect::new(0, 0, clear_w, 1), ' ', effective);
        draw_choice_glyph(
            &mut field,
            0,
            0,
            ChoiceGlyph::Checkbox {
                checked: self.checked,
            },
            effective,
        );
        field.print(CHOICE_LABEL_X, 0, label, effective);
    }
}

/// State for an on/off switch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchState {
    on: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl Default for SwitchState {
    fn default() -> Self {
        Self::new()
    }
}

impl SwitchState {
    /// Create an off, enabled switch.
    pub const fn new() -> Self {
        Self {
            on: false,
            hovered: false,
            pressed: false,
            focused: false,
            enabled: true,
        }
    }

    /// Whether the switch is on.
    pub const fn is_on(&self) -> bool {
        self.on
    }

    /// Set the on/off state. Returns `true` if it changed.
    pub fn set_on(&mut self, on: bool) -> bool {
        let changed = on != self.on;
        self.on = on;
        changed
    }

    /// Toggle the switch. Returns `true` if it changed.
    pub fn toggle(&mut self) -> bool {
        self.on = !self.on;
        true
    }

    /// Whether the switch accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the switch.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Whether the pointer is over the switch.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the left button is held down on the switch.
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether the switch has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// True if `(x, y)` is inside `rect`.
    pub const fn hit(&self, rect: Rect, x: u16, y: u16) -> bool {
        rect.contains(x, y)
    }

    /// Update hover/pressed state from a mouse event. Returns `true` when the
    /// switch is toggled by a left click.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = false;
            self.pressed = false;
            return false;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                self.hovered = inside;
                false
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = inside;
                if inside {
                    self.pressed = true;
                }
                false
            }
            MouseKind::Up(MouseButton::Left) => {
                let clicked = self.pressed && inside;
                self.pressed = false;
                self.hovered = inside;
                if clicked { self.toggle() } else { false }
            }
            _ => false,
        }
    }

    /// Handle `Enter` or `Space` for a focused switch. Returns `true` when
    /// toggled.
    pub fn handle_key(&mut self, key: Key) -> bool {
        if self.enabled && matches!(key, Key::Enter | Key::Char(' ')) {
            self.toggle()
        } else {
            false
        }
    }

    /// Draw `[ ON ]` / `[ OFF]` followed by `label` on the first row of `rect`.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, label: &str, style: &ControlStyle) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(self.enabled, self.hovered, self.pressed, self.focused);
        let mut field = view.region(rect);
        let prefix = if self.on { "[ ON ]" } else { "[ OFF]" };
        field.print(0, 0, prefix, effective);
        field.print(7, 0, label, effective);
    }
}

/// Radio-button group state for a vertical column of options.
///
/// Each option occupies one row of `rect` (`labels[i]` on row `i`). The
/// selected option draws a vector ring with a center dot and unselected
/// options an empty vector ring; there is no character fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioGroupState {
    len: usize,
    selected: usize,
    hovered: Option<usize>,
    focused: bool,
    enabled: bool,
}

impl RadioGroupState {
    /// Create a group of `len` options with option 0 selected.
    pub fn new(len: usize) -> Self {
        Self {
            len,
            selected: 0,
            hovered: None,
            focused: false,
            enabled: true,
        }
    }

    /// Number of options.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// True if there are no options.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Index of the selected option.
    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// Update the number of options, clamping the selection.
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
        if len == 0 {
            self.selected = 0;
            self.hovered = None;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
        if self.hovered.is_some_and(|i| i >= len) {
            self.hovered = None;
        }
    }

    /// Select `index` (clamped). Returns `true` if it changed.
    pub fn select(&mut self, index: usize) -> bool {
        if self.len == 0 {
            return false;
        }
        let next = index.min(self.len - 1);
        let changed = next != self.selected;
        self.selected = next;
        changed
    }

    /// Move selection by `delta`, optionally wrapping.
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
        let changed = next as usize != self.selected;
        self.selected = next as usize;
        changed
    }

    /// Handle arrow/Home/End keys. Returns `true` if selection changed.
    pub fn handle_key(&mut self, key: Key) -> bool {
        match key {
            Key::Up | Key::Left => self.move_by(-1, true),
            Key::Down | Key::Right => self.move_by(1, true),
            Key::Home => self.select(0),
            Key::End => {
                if self.len == 0 {
                    false
                } else {
                    self.select(self.len - 1)
                }
            }
            _ => false,
        }
    }

    /// Whether the group accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the group.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = None;
        }
    }

    /// Whether the group has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Map a cell position inside `rect` to an option index.
    pub fn hit(&self, rect: Rect, x: u16, y: u16) -> Option<usize> {
        if !rect.contains(x, y) {
            return None;
        }
        let row = (y - rect.y) as usize;
        (row < self.len).then_some(row)
    }

    /// Update hover from a mouse event; returns `true` when an option is
    /// selected by a left click.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = None;
            return false;
        }
        let hit = self.hit(rect, event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                self.hovered = hit;
                false
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = hit;
                if let Some(i) = hit {
                    self.select(i)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Draw every option vertically inside `rect`.
    ///
    /// All views draw a vector ring with a filled center dot for the selected
    /// option and an empty vector ring for the others through the shared
    /// 2-cell slot; there is no character fallback. Labels start at
    /// [`CHOICE_LABEL_X`].
    pub fn render(&self, view: &mut View<'_>, rect: Rect, labels: &[&str], style: &ControlStyle) {
        if rect.is_empty() || self.len == 0 {
            return;
        }
        let mut field = view.region(rect);
        let rows = (self.len.min(labels.len())).min(field.height() as usize);
        let clear_w = CHOICE_LABEL_X.min(field.width());
        for (i, label) in labels.iter().enumerate().take(rows) {
            let selected = i == self.selected;
            let effective = if !self.enabled {
                style.disabled
            } else if self.hovered == Some(i) {
                style.hover
            } else if self.focused && selected {
                style.focused
            } else {
                style.normal
            };
            let y = i as u16;
            field.fill_char(Rect::new(0, y, clear_w, 1), ' ', effective);
            draw_choice_glyph(&mut field, 0, y, ChoiceGlyph::Radio { selected }, effective);
            field.print(CHOICE_LABEL_X, y, label, effective);
        }
    }
}

/// State for a horizontal slider with a numeric value.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderState {
    min: f64,
    max: f64,
    step: f64,
    value: f64,
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl Default for SliderState {
    fn default() -> Self {
        Self::new(0.0, 100.0)
    }
}

impl SliderState {
    /// Create a slider spanning `min..=max` with the value at `min`.
    ///
    /// `max` is normalized to be greater than `min`; the default step is
    /// `(max - min) / 100`.
    pub fn new(min: f64, max: f64) -> Self {
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        let max = if max > min { max } else { min + 1.0 };
        Self {
            min,
            max,
            step: (max - min) / 100.0,
            value: min,
            hovered: false,
            pressed: false,
            focused: false,
            enabled: true,
        }
    }

    /// Minimum value.
    pub const fn min(&self) -> f64 {
        self.min
    }

    /// Maximum value.
    pub const fn max(&self) -> f64 {
        self.max
    }

    /// Step size used by keyboard/mouse changes.
    pub const fn step(&self) -> f64 {
        self.step
    }

    /// Current value.
    pub const fn value(&self) -> f64 {
        self.value
    }

    /// Position of the current value in `0.0..=1.0`.
    pub fn ratio(&self) -> f64 {
        let span = self.max - self.min;
        if span > 0.0 {
            ((self.value - self.min) / span).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Set the step size (non-positive/non-finite values are ignored).
    pub fn set_step(&mut self, step: f64) {
        if step.is_finite() && step > 0.0 {
            self.step = step;
            self.value = self.snap(self.value);
        }
    }

    fn snap(&self, value: f64) -> f64 {
        let v = if value.is_finite() { value } else { self.min };
        let v = v.clamp(self.min, self.max);
        if self.step.is_finite() && self.step > 0.0 {
            let steps = ((v - self.min) / self.step).round();
            (self.min + steps * self.step).clamp(self.min, self.max)
        } else {
            v
        }
    }

    /// Set the current value (clamped and snapped to the step). Returns `true`
    /// if it changed.
    pub fn set_value(&mut self, value: f64) -> bool {
        let next = self.snap(value);
        let changed = next != self.value;
        self.value = next;
        changed
    }

    /// Set the value from a ratio in `0.0..=1.0`. Returns `true` if changed.
    pub fn set_ratio(&mut self, ratio: f64) -> bool {
        let r = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.set_value(self.min + r * (self.max - self.min))
    }

    /// Move by `steps` increments (negative decreases). Returns `true` if
    /// changed.
    pub fn increment(&mut self, steps: i32) -> bool {
        self.set_value(self.value + self.step * steps as f64)
    }

    /// Whether the slider accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the slider.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Whether the pointer is over the slider.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the slider is being dragged.
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether the slider has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Handle arrow/Page/Home/End keys. Returns `true` if value changed.
    pub fn handle_key(&mut self, key: Key) -> bool {
        if !self.enabled {
            return false;
        }
        match key {
            Key::Left | Key::Down => self.increment(-1),
            Key::Right | Key::Up => self.increment(1),
            Key::PageDown => self.increment(-10),
            Key::PageUp => self.increment(10),
            Key::Home => self.set_value(self.min),
            Key::End => self.set_value(self.max),
            _ => false,
        }
    }

    fn ratio_at_x(&self, rect: Rect, x: u16) -> f64 {
        if rect.w <= 1 {
            return 0.0;
        }
        let rel = x.saturating_sub(rect.x).min(rect.w - 1);
        rel as f64 / (rect.w - 1) as f64
    }

    /// Update the value from a mouse event. Clicking or dragging on the track
    /// moves the thumb to the pointer; returns `true` when the value changed.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled || rect.is_empty() {
            self.hovered = false;
            self.pressed = false;
            return false;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move => {
                self.hovered = inside;
                false
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = inside;
                if inside {
                    self.pressed = true;
                    return self.set_ratio(self.ratio_at_x(rect, event.x));
                }
                false
            }
            MouseKind::Drag(MouseButton::Left) => {
                if self.pressed {
                    self.hovered = inside;
                    self.set_ratio(self.ratio_at_x(rect, event.x))
                } else {
                    false
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                self.pressed = false;
                self.hovered = inside;
                false
            }
            _ => false,
        }
    }

    /// Draw the slider track across `rect`: `━` filled, `─` remaining and `●`
    /// for the thumb. The slider's value/ratio is available via
    /// [`SliderState::value`] / [`SliderState::ratio`] for an external label.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &ControlStyle) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(self.enabled, self.hovered, self.pressed, self.focused);
        let mut field = view.region(rect);
        let w = field.width();
        if w == 0 {
            return;
        }
        let thumb = ((self.ratio() * (w.saturating_sub(1)) as f64).round() as u16).min(w - 1);
        for x in 0..w {
            let ch = if x < thumb {
                '━'
            } else if x == thumb {
                '●'
            } else {
                '─'
            };
            let mut buf = [0u8; 4];
            field.print(x, 0, ch.encode_utf8(&mut buf), effective);
        }
    }
}

/// Progress bar state (a value in `0..=max`).
///
/// This is the character-cell progress control: [`ProgressState::render`]
/// draws filled/track cells with glyphs and an optional centered percentage
/// label. For a pixel-smooth vector bar with fractional-cell fill, use
/// [`BarStyle::draw_progress`] / [`BarStyle::draw_progress_value`], or call
/// [`ProgressState::render_vector`] to render this state's ratio with a
/// [`BarStyle`].
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressState {
    max: f64,
    value: f64,
}

impl Default for ProgressState {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl ProgressState {
    /// Create a progress state in `0..=max` with value 0.
    pub fn new(max: f64) -> Self {
        let max = if max.is_finite() && max > 0.0 {
            max
        } else {
            1.0
        };
        Self { max, value: 0.0 }
    }

    /// Maximum value.
    pub const fn max(&self) -> f64 {
        self.max
    }

    /// Current value.
    pub const fn value(&self) -> f64 {
        self.value
    }

    /// Update the maximum (the value is clamped).
    pub fn set_max(&mut self, max: f64) {
        if max.is_finite() && max > 0.0 {
            self.max = max;
            self.value = self.value.clamp(0.0, self.max);
        }
    }

    /// Set the current value (clamped to `0..=max`). Returns `true` if changed.
    pub fn set_value(&mut self, value: f64) -> bool {
        let v = if value.is_finite() {
            value.clamp(0.0, self.max)
        } else {
            0.0
        };
        let changed = v != self.value;
        self.value = v;
        changed
    }

    /// Set the value from a ratio in `0.0..=1.0`. Returns `true` if changed.
    pub fn set_ratio(&mut self, ratio: f64) -> bool {
        let r = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.set_value(r * self.max)
    }

    /// Current ratio in `0.0..=1.0`.
    pub fn ratio(&self) -> f64 {
        if self.max > 0.0 {
            (self.value / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Rounded percentage in `0..=100`.
    pub fn percent(&self) -> u16 {
        (self.ratio() * 100.0).round().clamp(0.0, 100.0) as u16
    }

    /// Draw this progress state as a pixel-vector [`BarStyle`] bar filling
    /// `rect` in the given orientation.
    ///
    /// The ratio is derived from [`ProgressState::ratio`] (clamped to
    /// `0.0..=1.0`) and passed to [`BarStyle::draw_progress`]. Bars are
    /// vector-only; use [`ProgressState::render`] for character-cell output.
    pub fn render_vector(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        orientation: BarOrientation,
        style: &BarStyle,
    ) {
        style.draw_progress(view, rect, orientation, self.ratio() as f32);
    }

    /// Draw the progress bar filling `rect`. Filled cells use
    /// [`ProgressOptions::filled_char`] / `filled_style`, remaining cells use
    /// `track_char` / `track_style`, and the optional centered percentage uses
    /// `label_style`.
    ///
    /// This is the character-cell renderer (see [`ProgressState`] for how it
    /// relates to the pixel-vector [`BarStyle`]).
    pub fn render(&self, view: &mut View<'_>, rect: Rect, options: &ProgressOptions) {
        if rect.is_empty() {
            return;
        }
        debug_assert!(crate::buffer::char_width(options.filled_char) <= 1);
        debug_assert!(crate::buffer::char_width(options.track_char) <= 1);
        let mut field = view.region(rect);
        let w = field.width();
        if w == 0 {
            return;
        }
        let filled = (self.ratio() * w as f64).round().clamp(0.0, w as f64) as u16;
        let mut fbuf = [0u8; 4];
        let filled_str = options.filled_char.encode_utf8(&mut fbuf);
        let mut tbuf = [0u8; 4];
        let track_str = options.track_char.encode_utf8(&mut tbuf);
        for x in 0..w {
            if x < filled {
                field.print(x, 0, filled_str, options.filled_style);
            } else {
                field.print(x, 0, track_str, options.track_style);
            }
        }
        if options.show_percent {
            let text = format!("{:>3}%", self.percent());
            let tw = text_width(&text);
            if tw <= w {
                let x = (w - tw) / 2;
                field.print(x, 0, &text, options.label_style);
            }
        }
    }
}

/// Visual options for [`ProgressState::render`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressOptions {
    /// Style for filled cells.
    pub filled_style: Style,
    /// Style for the unfilled track.
    pub track_style: Style,
    /// Style for the percentage label.
    pub label_style: Style,
    /// Character used for filled cells (single-width glyph).
    pub filled_char: char,
    /// Character used for the unfilled track (single-width glyph).
    pub track_char: char,
    /// Show the centered percentage label.
    pub show_percent: bool,
}

impl Default for ProgressOptions {
    fn default() -> Self {
        Self {
            filled_style: Style::new().bold(),
            track_style: Style::new().dim(),
            label_style: Style::new().bold(),
            filled_char: '█',
            track_char: '░',
            show_percent: true,
        }
    }
}

impl ProgressOptions {
    /// Set styles for filled, track and label cells.
    pub const fn styles(mut self, filled: Style, track: Style, label: Style) -> Self {
        self.filled_style = filled;
        self.track_style = track;
        self.label_style = label;
        self
    }

    /// Set the filled and track glyphs.
    pub const fn chars(mut self, filled: char, track: char) -> Self {
        self.filled_char = filled;
        self.track_char = track;
        self
    }

    /// Show or hide the percentage label.
    pub const fn show_percent(mut self, show: bool) -> Self {
        self.show_percent = show;
        self
    }
}

/// Tab bar state with selectable labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabsState {
    labels: Vec<String>,
    selected: usize,
    hovered: Option<usize>,
    focused: bool,
    enabled: bool,
}

impl Default for TabsState {
    fn default() -> Self {
        Self {
            labels: Vec::new(),
            selected: 0,
            hovered: None,
            focused: false,
            enabled: true,
        }
    }
}

impl TabsState {
    /// Create a tab bar with the given labels and tab 0 selected.
    pub fn new<I, S>(labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let labels: Vec<String> = labels.into_iter().map(Into::into).collect();
        Self {
            labels,
            selected: 0,
            hovered: None,
            focused: false,
            enabled: true,
        }
    }

    /// Tab labels.
    pub fn tabs(&self) -> &[String] {
        &self.labels
    }

    /// Replace the tab labels, keeping/clamping the selection.
    pub fn set_tabs<I, S>(&mut self, labels: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.labels = labels.into_iter().map(Into::into).collect();
        if self.labels.is_empty() {
            self.selected = 0;
            self.hovered = None;
        } else {
            self.selected = self.selected.min(self.labels.len() - 1);
            if self.hovered.is_some_and(|i| i >= self.labels.len()) {
                self.hovered = None;
            }
        }
    }

    /// Number of tabs.
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// True if there are no tabs.
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// Index of the selected tab.
    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// Select a tab index (clamped). Returns `true` if it changed.
    pub fn select(&mut self, index: usize) -> bool {
        if self.labels.is_empty() {
            return false;
        }
        let next = index.min(self.labels.len() - 1);
        let changed = next != self.selected;
        self.selected = next;
        changed
    }

    /// Move the selection by `delta`, optionally wrapping.
    pub fn move_by(&mut self, delta: i32, wrap: bool) -> bool {
        if self.labels.is_empty() {
            return false;
        }
        let n = self.labels.len() as i64;
        let mut next = self.selected as i64 + delta as i64;
        if wrap {
            next = next.rem_euclid(n);
        } else {
            next = next.clamp(0, n - 1);
        }
        let changed = next as usize != self.selected;
        self.selected = next as usize;
        changed
    }

    /// Handle Left/Right/Home/End keys. Returns `true` if selection changed.
    pub fn handle_key(&mut self, key: Key, wrap: bool) -> bool {
        match key {
            Key::Left => self.move_by(-1, wrap),
            Key::Right => self.move_by(1, wrap),
            Key::Home => self.select(0),
            Key::End => {
                if self.labels.is_empty() {
                    false
                } else {
                    self.select(self.labels.len() - 1)
                }
            }
            _ => false,
        }
    }

    /// Whether the tab bar accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the tab bar.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = None;
        }
    }

    /// Whether the tab bar has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Compute `(start, width)` offsets for each tab within the first row of
    /// `rect` (includes one-cell padding on both sides and one-cell gaps).
    fn layout(&self, rect: Rect) -> Vec<(u16, u16)> {
        let mut out = Vec::with_capacity(self.labels.len());
        let mut x: u16 = 0;
        for label in &self.labels {
            let w = text_width(label).saturating_add(2);
            if x >= rect.w {
                break;
            }
            let visible_w = w.min(rect.w - x);
            out.push((x, visible_w));
            x = x.saturating_add(w).saturating_add(1);
        }
        out
    }

    /// Map a cell position inside `rect` (first row) to a tab index.
    pub fn hit(&self, rect: Rect, x: u16, y: u16) -> Option<usize> {
        if y != rect.y || x < rect.x || x >= rect.right() {
            return None;
        }
        let rel = x - rect.x;
        for (i, (start, width)) in self.layout(rect).into_iter().enumerate() {
            if rel >= start && rel < start.saturating_add(width) {
                return Some(i);
            }
            if rel < start {
                break;
            }
        }
        None
    }

    /// Update hover from a mouse event; returns `true` when a tab is selected
    /// by a left click.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = None;
            return false;
        }
        let hit = self.hit(rect, event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                self.hovered = hit;
                false
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = hit;
                if let Some(i) = hit {
                    self.select(i)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Draw the tab bar on the first row of `rect`. Tabs are padded with one
    /// space on each side and separated by one cell; the selected tab uses the
    /// active (or focused) style.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &ControlStyle) {
        if rect.is_empty() || self.labels.is_empty() {
            return;
        }
        let mut field = view.region(rect);
        for (i, (start, width)) in self.layout(rect).into_iter().enumerate() {
            if start >= field.width() || width == 0 {
                break;
            }
            let effective = if !self.enabled {
                style.disabled
            } else if self.selected == i {
                if self.focused {
                    style.focused
                } else {
                    style.active
                }
            } else if self.hovered == Some(i) {
                style.hover
            } else {
                style.normal
            };
            let text = format!(" {} ", self.labels[i]);
            field
                .region(Rect::new(start, 0, width, 1))
                .print(0, 0, &text, effective);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::style::Mods;
    use crate::vector::{PathCmd, VectorOp};

    fn mouse(x: u16, y: u16, kind: MouseKind) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac: 0,
            y_frac: 0,
            kind,
            clicks: match kind {
                MouseKind::Down(_) => 1,
                _ => 0,
            },
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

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
        // Fractional geometry glides sub-cell as the offset changes by one row.
        let (start4, size) = s.scrollbar_thumb_frac().unwrap();
        assert!((start4 - 1.6).abs() < 1e-5);
        assert!((size - 1.6).abs() < 1e-5);
        s.scroll_to(5);
        let (start5, _) = s.scrollbar_thumb_frac().unwrap();
        assert!(start5 > start4 && start5 - start4 < 1.0);
        s.set_len(3);
        assert_eq!(s.offset(), 0);
        assert_eq!(s.scrollbar_thumb(), None);
    }

    #[test]
    fn scroll_state_wheel_step_hit_and_area_gating() {
        assert_eq!(WHEEL_STEP, 3);
        assert_eq!(ScrollState::WHEEL_STEP, 3);
        let mut s = ScrollState::with_len(20);
        s.set_viewport(6);
        let area = Rect::new(2, 3, 10, 6);
        let mut wheel = mouse(4, 5, MouseKind::ScrollDown);
        // handle_wheel scrolls 3 rows per notch.
        assert!(s.handle_wheel(wheel));
        assert_eq!(s.offset(), 3);
        // handle_mouse handles wheel only inside area.
        assert!(s.handle_mouse(area, wheel));
        assert_eq!(s.offset(), 6);
        assert!(!s.handle_mouse(Rect::new(30, 30, 5, 5), wheel));
        assert_eq!(s.offset(), 6);
        wheel.kind = MouseKind::ScrollUp;
        assert!(s.handle_mouse(area, wheel));
        assert_eq!(s.offset(), 3);
        // Non-wheel events are ignored.
        assert!(!s.handle_wheel(mouse(4, 5, MouseKind::Move)));
        assert!(!s.handle_mouse(area, mouse(4, 5, MouseKind::Down(MouseButton::Left))));
        // Hit maps visible rows to item indices.
        assert_eq!(s.hit(area, area.x, area.y), Some(3));
        assert_eq!(s.hit(area, area.x + 2, area.y + 5), Some(8));
        assert_eq!(s.hit(area, area.x, area.y + 6), None);
        assert_eq!(s.hit(area, area.x - 1, area.y), None);
        // Clamped at both boundaries -> no change.
        s.scroll_to(0);
        wheel.kind = MouseKind::ScrollUp;
        assert!(!s.handle_wheel(wheel));
        s.scroll_to(s.max_offset());
        wheel.kind = MouseKind::ScrollDown;
        assert!(!s.handle_wheel(wheel));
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
    fn list_state_wheel_click_double_click_and_scroll_clamping() {
        assert_eq!(ListState::WHEEL_STEP, 3);
        let mut list = ListState::new(12);
        list.set_viewport(4);
        let rect = Rect::new(1, 2, 10, 4);

        // Wheel scrolling moves 3 rows and keeps selection visible.
        let wheel = mouse(3, 4, MouseKind::ScrollDown);
        assert_eq!(list.handle_mouse(rect, wheel), Some(ListEvent::Scrolled));
        assert_eq!(list.offset(), 3);
        assert_eq!(list.selected(), 3);
        assert!(list.visible_range().contains(&list.selected()));
        assert_eq!(list.handle_mouse(rect, wheel), Some(ListEvent::Scrolled));
        assert_eq!(list.offset(), 6);
        assert_eq!(list.selected(), 6);
        assert!(list.visible_range().contains(&list.selected()));
        // Wheel outside rect is ignored.
        assert_eq!(list.handle_mouse(Rect::new(50, 50, 4, 4), wheel), None);
        assert_eq!(list.offset(), 6);
        // Scroll up clamps at 0 and keeps selection visible.
        let up = mouse(3, 4, MouseKind::ScrollUp);
        assert_eq!(list.handle_mouse(rect, up), Some(ListEvent::Scrolled));
        assert_eq!(list.offset(), 3);
        assert_eq!(list.selected(), 6); // still visible in 3..7
        assert_eq!(list.handle_mouse(rect, up), Some(ListEvent::Scrolled));
        assert_eq!(list.offset(), 0);
        assert_eq!(list.selected(), 3); // clamped into 0..4
        assert_eq!(list.handle_mouse(rect, up), None);

        // scroll_by / scroll_to clamp offsets and keep selection visible.
        assert!(list.scroll_by(100));
        assert_eq!(list.offset(), 8);
        assert!(list.visible_range().contains(&list.selected()));
        assert!(!list.scroll_by(100));
        assert!(list.scroll_to(0));
        assert_eq!(list.offset(), 0);
        assert!(list.visible_range().contains(&list.selected()));
        assert!(list.scroll_to(5));
        assert_eq!(list.offset(), 5);
        assert!(list.visible_range().contains(&list.selected()));
        assert_eq!(list.selected(), 5);

        // Single click selects the hit row; double click activates it.
        list.scroll_to(0);
        let click = mouse(rect.x + 1, rect.y + 2, MouseKind::Down(MouseButton::Left));
        assert_eq!(list.handle_mouse(rect, click), Some(ListEvent::Selected(2)));
        assert_eq!(list.selected(), 2);
        let mut dbl = mouse(rect.x + 1, rect.y + 1, MouseKind::Down(MouseButton::Left));
        dbl.clicks = 2;
        assert_eq!(list.handle_mouse(rect, dbl), Some(ListEvent::Activated(1)));
        assert_eq!(list.selected(), 1);
        // Click outside rect or on an empty list is ignored.
        assert_eq!(
            list.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 10, MouseKind::Down(MouseButton::Left))
            ),
            None
        );
        let mut empty = ListState::new(0);
        empty.set_viewport(4);
        assert_eq!(empty.handle_mouse(rect, click), None);
        assert_eq!(empty.handle_mouse(rect, wheel), None);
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

        let style = ScrollbarStyle::default();
        let mut buf = Buffer::new(4, 4);
        {
            let mut v = buf.view();
            list.draw_scrollbar(&mut v, Rect::new(0, 0, 1, 4), &style);
        }
        // Default drawing is a pixel-vector layer; the lane cells stay blank.
        assert_eq!(buf.vectors().len(), 1);
        assert_eq!(buf.vectors()[0].rect(), Rect::new(0, 0, 1, 4));
        assert_eq!(buf.cell(0, 0).ch, ' ');

        let mut buf = Buffer::new(4, 4);
        {
            let mut v = buf.view();
            list.draw_scrollbar_chars(&mut v, Rect::new(0, 0, 1, 4), &style);
        }
        assert_eq!(buf.cell(0, 0).ch, '│');
        assert_eq!(buf.cell(0, 2).ch, '█');
    }

    #[test]
    fn control_style_resolves_state_precedence() {
        let s = ControlStyle::new(Style::new().bold())
            .hover(Style::new().italic())
            .active(Style::new().underline())
            .focused(Style::new().dim())
            .disabled(Style::new().reversed());
        assert_eq!(s.resolve(true, false, false, false), Style::new().bold());
        assert_eq!(s.resolve(true, true, false, false), Style::new().italic());
        assert_eq!(s.resolve(true, true, true, false), Style::new().underline());
        assert_eq!(s.resolve(true, false, false, true), Style::new().dim());
        assert_eq!(s.resolve(false, true, true, true), Style::new().reversed());
    }

    #[test]
    fn button_click_keyboard_and_render() {
        let mut b = ButtonState::new();
        let r = Rect::new(1, 1, 10, 1);
        assert!(b.hit(r, 3, 1));
        assert!(!b.hit(r, 11, 1));
        assert!(!b.handle_mouse(r, mouse(3, 1, MouseKind::Move)));
        assert!(b.is_hovered());
        assert!(!b.handle_mouse(r, mouse(3, 1, MouseKind::Down(MouseButton::Left))));
        assert!(b.is_pressed());
        assert!(b.handle_mouse(r, mouse(3, 1, MouseKind::Up(MouseButton::Left))));
        assert!(!b.is_pressed());
        // A press released outside does not click.
        assert!(!b.handle_mouse(r, mouse(3, 1, MouseKind::Down(MouseButton::Left))));
        assert!(!b.handle_mouse(r, mouse(30, 1, MouseKind::Up(MouseButton::Left))));
        assert!(!b.handle_key(Key::Char('x')));
        assert!(b.handle_key(Key::Enter));
        assert!(b.handle_key(Key::Char(' ')));
        b.set_enabled(false);
        assert!(!b.handle_key(Key::Enter));
        assert!(!b.handle_mouse(r, mouse(3, 1, MouseKind::Down(MouseButton::Left))));

        let mut buf = Buffer::new(15, 3);
        b.set_enabled(true);
        let style = ControlStyle::new(Style::new().bold());
        {
            let mut v = buf.view();
            b.render(&mut v, Rect::new(0, 0, 13, 3), "OK", &style);
        }
        let row: String = (0..13).map(|x| buf.cell(x, 1).ch).collect();
        assert!(row.contains("OK"));
        assert!(buf.cell(0, 0).style.mods.contains(Mods::BOLD));
    }

    #[test]
    fn checkbox_key_mouse_and_render() {
        let mut c = CheckboxState::new();
        let r = Rect::new(0, 0, 16, 1);

        // Native/vector path: 2×1-cell slot with an empty sharp-cornered square.
        let mut vec_buf = Buffer::new(16, 1);
        {
            let mut v = vec_buf.view();
            c.render(&mut v, r, "Enable", &ControlStyle::default());
        }
        assert_eq!(vec_buf.vectors().len(), 1);
        assert_eq!(vec_buf.vectors()[0].rect(), Rect::new(0, 0, 2, 1));
        assert_eq!(vec_buf.vectors()[0].op_count(), 1);
        // The outline must be a straight-edged rectangular frame (no rounded
        // corner Bézier/quadratic segments).
        match &vec_buf.vectors()[0].ops[0] {
            VectorOp::Stroke { path, .. } => {
                assert!(path.cmds.iter().all(|cmd| matches!(
                    cmd,
                    PathCmd::MoveTo(..) | PathCmd::LineTo(..) | PathCmd::Close
                )));
                assert_eq!(
                    path.cmds
                        .iter()
                        .filter(|cmd| matches!(cmd, PathCmd::LineTo(..)))
                        .count(),
                    3
                );
            }
            other => panic!("expected checkbox frame stroke, got {other:?}"),
        }
        assert_eq!(vec_buf.cell(0, 0).ch, ' ');
        assert_eq!(vec_buf.cell(CHOICE_LABEL_X, 0).ch, 'E');

        assert!(c.handle_key(Key::Char(' ')));
        assert!(c.is_checked());
        {
            let mut v = vec_buf.view();
            c.render(&mut v, r, "Enable", &ControlStyle::default());
        }
        assert_eq!(vec_buf.vectors().len(), 2);
        assert_eq!(vec_buf.vectors()[1].rect(), Rect::new(0, 0, 2, 1));
        // Checked adds the straight-segment checkmark polyline after the box
        // stroke.
        assert_eq!(vec_buf.vectors()[1].op_count(), 2);
        match &vec_buf.vectors()[1].ops[1] {
            VectorOp::Stroke { path, .. } => {
                assert!(
                    path.cmds
                        .iter()
                        .all(|cmd| matches!(cmd, PathCmd::MoveTo(..) | PathCmd::LineTo(..)))
                );
            }
            other => panic!("expected checkbox checkmark stroke, got {other:?}"),
        }

        // Mouse click unchecks; every render always emits vector output and
        // leaves the choice-slot cells blank in the character layer.
        assert!(!c.handle_mouse(r, mouse(1, 0, MouseKind::Down(MouseButton::Left))));
        assert!(c.handle_mouse(r, mouse(1, 0, MouseKind::Up(MouseButton::Left))));
        assert!(!c.is_checked());
        let mut buf = Buffer::new(16, 1);
        {
            let mut v = buf.view();
            c.render(&mut v, r, "Enable", &ControlStyle::default());
        }
        assert_eq!(buf.vectors().len(), 1);
        assert_eq!(buf.vectors()[0].op_count(), 1);
        assert_eq!(buf.cell(0, 0).ch, ' ');
        assert_eq!(buf.cell(CHOICE_LABEL_X, 0).ch, 'E');
        c.set_enabled(false);
        assert!(!c.handle_key(Key::Enter));
        assert!(!c.handle_mouse(r, mouse(1, 0, MouseKind::Down(MouseButton::Left))));
    }

    #[test]
    fn switch_toggles_and_renders_labels() {
        let mut s = SwitchState::new();
        let r = Rect::new(0, 0, 20, 1);
        assert!(!s.is_on());
        assert!(!s.handle_mouse(r, mouse(2, 0, MouseKind::Down(MouseButton::Left))));
        assert!(s.handle_mouse(r, mouse(2, 0, MouseKind::Up(MouseButton::Left))));
        assert!(s.is_on());
        let mut buf = Buffer::new(20, 1);
        {
            let mut v = buf.view();
            s.render(&mut v, r, "Wifi", &ControlStyle::default());
        }
        let row: String = (0..20).map(|x| buf.cell(x, 0).ch).collect();
        assert!(row.starts_with("[ ON ] Wifi"));
        assert!(s.handle_key(Key::Enter));
        assert!(!s.is_on());
        let mut buf = Buffer::new(20, 1);
        {
            let mut v = buf.view();
            s.render(&mut v, r, "Wifi", &ControlStyle::default());
        }
        let row: String = (0..20).map(|x| buf.cell(x, 0).ch).collect();
        assert!(row.starts_with("[ OFF] Wifi"));
    }

    #[test]
    fn radio_group_selection_hit_and_render() {
        let mut g = RadioGroupState::new(3);
        let r = Rect::new(0, 0, 12, 3);
        assert_eq!(g.selected(), 0);
        assert!(g.handle_key(Key::Down));
        assert_eq!(g.selected(), 1);
        assert!(g.handle_key(Key::Up));
        assert!(g.handle_key(Key::Up));
        assert_eq!(g.selected(), 2); // wraps
        assert!(g.handle_key(Key::Home));
        assert_eq!(g.selected(), 0);
        assert!(g.handle_key(Key::End));
        assert_eq!(g.selected(), 2);
        assert_eq!(g.hit(r, 3, 1), Some(1));
        assert_eq!(g.hit(r, 3, 3), None);
        assert_eq!(g.hit(r, 20, 1), None);
        assert!(g.handle_mouse(r, mouse(3, 0, MouseKind::Down(MouseButton::Left))));
        assert_eq!(g.selected(), 0);
        assert!(g.handle_mouse(r, mouse(3, 1, MouseKind::Down(MouseButton::Left))));
        assert_eq!(g.selected(), 1);
        assert!(!g.handle_mouse(r, mouse(3, 1, MouseKind::Down(MouseButton::Left))));
        assert!(!g.handle_mouse(r, mouse(3, 0, MouseKind::Move)));
        assert_eq!(g.hovered, Some(0));

        // Native/vector path: one 2×1-cell layer per option row; the selected
        // row has both ring stroke and center dot fill.
        let mut vec_buf = Buffer::new(12, 3);
        {
            let mut v = vec_buf.view();
            g.render(&mut v, r, &["A", "B", "C"], &ControlStyle::default());
        }
        assert_eq!(vec_buf.vectors().len(), 3);
        for (i, layer) in vec_buf.vectors().iter().enumerate() {
            assert_eq!(layer.rect(), Rect::new(0, i as u16, 2, 1));
            assert_eq!(layer.op_count(), if i == 1 { 2 } else { 1 });
            // Radio rings remain circular (curved ellipse path, unaffected by
            // the square checkbox frame).
            if let VectorOp::Stroke { path, .. } = &layer.ops[0] {
                assert!(
                    path.cmds
                        .iter()
                        .any(|cmd| matches!(cmd, PathCmd::CubicTo(..)))
                );
            } else {
                panic!("expected radio ring stroke");
            }
        }
        assert_eq!(vec_buf.cell(CHOICE_LABEL_X, 0).ch, 'A');
        assert_eq!(vec_buf.cell(CHOICE_LABEL_X, 1).ch, 'B');

        // No character fallback: every render always produces vector layers
        // and leaves the choice-slot cells blank in the character layer.
        let mut buf = Buffer::new(12, 3);
        {
            let mut v = buf.view();
            g.render(&mut v, r, &["A", "B", "C"], &ControlStyle::default());
        }
        assert_eq!(buf.vectors().len(), 3);
        for y in 0..3 {
            assert_eq!(buf.cell(0, y).ch, ' ');
        }
        assert_eq!(buf.cell(CHOICE_LABEL_X, 0).ch, 'A');
        assert_eq!(buf.cell(CHOICE_LABEL_X, 1).ch, 'B');
        assert_eq!(buf.cell(CHOICE_LABEL_X, 2).ch, 'C');
        g.set_len(0);
        assert_eq!(g.selected(), 0);
        assert!(!g.handle_key(Key::Down));
    }

    #[test]
    fn slider_keyboard_mouse_and_render() {
        let mut s = SliderState::new(0.0, 100.0);
        s.set_step(5.0);
        assert!(s.set_value(25.0));
        assert_eq!(s.value(), 25.0);
        assert!((s.ratio() - 0.25).abs() < 1e-9);
        assert!(s.handle_key(Key::Right));
        assert_eq!(s.value(), 30.0);
        assert!(s.handle_key(Key::PageUp));
        assert_eq!(s.value(), 80.0);
        assert!(s.handle_key(Key::Left));
        assert_eq!(s.value(), 75.0);
        assert!(s.handle_key(Key::Home));
        assert_eq!(s.value(), 0.0);
        assert!(s.handle_key(Key::End));
        assert_eq!(s.value(), 100.0);

        let r = Rect::new(0, 0, 11, 1);
        assert!(s.handle_mouse(r, mouse(5, 0, MouseKind::Down(MouseButton::Left))));
        assert_eq!(s.value(), 50.0);
        assert!(s.is_pressed());
        assert!(s.handle_mouse(r, mouse(10, 0, MouseKind::Drag(MouseButton::Left))));
        assert_eq!(s.value(), 100.0);
        assert!(!s.handle_mouse(r, mouse(10, 0, MouseKind::Up(MouseButton::Left))));
        assert!(!s.is_pressed());

        s.set_value(50.0);
        let mut buf = Buffer::new(11, 1);
        {
            let mut v = buf.view();
            s.render(&mut v, r, &ControlStyle::default());
        }
        assert_eq!(buf.cell(4, 0).ch, '━');
        assert_eq!(buf.cell(5, 0).ch, '●');
        assert_eq!(buf.cell(6, 0).ch, '─');
        s.set_enabled(false);
        assert!(!s.handle_key(Key::Home));
        assert!(!s.handle_mouse(r, mouse(5, 0, MouseKind::Down(MouseButton::Left))));
    }

    #[test]
    fn progress_state_and_render() {
        let mut p = ProgressState::new(100.0);
        assert_eq!(p.ratio(), 0.0);
        assert!(p.set_value(25.0));
        assert_eq!(p.percent(), 25);
        assert!(p.set_ratio(0.5));
        assert_eq!(p.value(), 50.0);
        assert!(p.set_value(500.0));
        assert_eq!(p.value(), 100.0);
        p.set_value(50.0);

        let mut buf = Buffer::new(10, 1);
        let opts = ProgressOptions::default().show_percent(false);
        {
            let mut v = buf.view();
            p.render(&mut v, Rect::new(0, 0, 10, 1), &opts);
        }
        assert_eq!(buf.cell(0, 0).ch, '█');
        assert_eq!(buf.cell(4, 0).ch, '█');
        assert_eq!(buf.cell(5, 0).ch, '░');
        assert_eq!(buf.cell(9, 0).ch, '░');

        let mut buf = Buffer::new(10, 1);
        {
            let mut v = buf.view();
            p.render(&mut v, Rect::new(0, 0, 10, 1), &ProgressOptions::default());
        }
        let row: String = (0..10).map(|x| buf.cell(x, 0).ch).collect();
        assert!(row.contains("50%"));

        // Vector bar render helper uses the same ratio and draws a vector layer
        // with track + fill ops.
        let mut vbuf = Buffer::new(10, 3);
        {
            let mut v = vbuf.view();
            p.render_vector(
                &mut v,
                Rect::new(0, 0, 10, 1),
                BarOrientation::Horizontal,
                &BarStyle::default(),
            );
            p.render_vector(
                &mut v,
                Rect::new(2, 0, 1, 3),
                BarOrientation::Vertical,
                &BarStyle::default(),
            );
        }
        assert_eq!(vbuf.vectors().len(), 2);
        assert_eq!(vbuf.vectors()[0].op_count(), 2);
        assert_eq!(vbuf.vectors()[1].op_count(), 2);
        assert_eq!(vbuf.cell(0, 0).ch, ' ');
    }

    #[test]
    fn tabs_selection_hit_keyboard_and_render() {
        let mut t = TabsState::new(["One", "Two", "Three"]);
        assert_eq!(t.len(), 3);
        let r = Rect::new(0, 0, 30, 1);
        // " One " = 5 cols, gap 1, " Two " starts at 6, " Three " at 12.
        assert_eq!(t.hit(r, 0, 0), Some(0));
        assert_eq!(t.hit(r, 5, 0), None);
        assert_eq!(t.hit(r, 6, 0), Some(1));
        assert_eq!(t.hit(r, 12, 0), Some(2));
        assert_eq!(t.hit(r, 2, 1), None);
        assert!(t.handle_key(Key::Right, true));
        assert_eq!(t.selected(), 1);
        assert!(t.handle_key(Key::Left, true));
        assert!(t.handle_key(Key::Left, true));
        assert_eq!(t.selected(), 2);
        assert!(t.handle_key(Key::Home, true));
        assert_eq!(t.selected(), 0);
        assert!(!t.handle_key(Key::Left, false));
        assert!(t.handle_key(Key::End, true));
        assert_eq!(t.selected(), 2);

        assert!(t.handle_mouse(r, mouse(7, 0, MouseKind::Down(MouseButton::Left))));
        assert_eq!(t.selected(), 1);
        assert!(!t.handle_mouse(r, mouse(7, 0, MouseKind::Down(MouseButton::Left))));
        assert!(!t.handle_mouse(r, mouse(20, 0, MouseKind::Move)));
        assert_eq!(t.hovered, None);

        let style = ControlStyle::new(Style::new().bold()).active(Style::new().reversed());
        let mut buf = Buffer::new(30, 1);
        {
            let mut v = buf.view();
            t.render(&mut v, r, &style);
        }
        assert_eq!(buf.cell(1, 0).ch, 'O');
        assert_eq!(buf.cell(7, 0).ch, 'T');
        assert_eq!(buf.cell(7, 0).style.mods, Style::new().reversed().mods);
        t.set_tabs(["A"]);
        assert_eq!(t.selected(), 0);
        assert_eq!(t.len(), 1);
        t.set_tabs(Vec::<String>::new());
        assert!(t.is_empty());
        assert!(!t.handle_key(Key::Right, true));
    }

    #[test]
    fn scroll_area_state_clamps_ranges_ensure_and_keys() {
        let mut s = ScrollAreaState::with_content(80, 20);
        s.set_viewport(20, 5);
        assert_eq!(s.max_offset_x(), 60);
        assert_eq!(s.max_offset_y(), 15);
        assert!(s.can_scroll_x() && s.can_scroll_y() && s.can_scroll());
        assert_eq!(s.visible_x_range(), 0..20);
        assert_eq!(s.visible_y_range(), 0..5);

        assert!(s.scroll_to(100, 100));
        assert_eq!(s.offset(), (60, 15));
        assert_eq!(s.visible_x_range(), 60..80);
        assert_eq!(s.visible_y_range(), 15..20);
        assert!(!s.scroll_to(60, 15));

        assert!(s.scroll_to(0, 0));
        assert!(s.ensure_visible(30, 8, 4, 2));
        assert_eq!(s.offset(), (14, 5));
        assert!(s.ensure_visible(10, 2, 4, 2));
        assert_eq!(s.offset(), (10, 2));
        assert_eq!(s.to_content(Rect::new(5, 1, 20, 5), 7, 3), (12, 4));

        assert!(s.scroll_x_to(60));
        assert!(s.scroll_y_to(15));
        assert!(s.scroll_by(-10, -5));
        assert_eq!(s.offset(), (50, 10));
        assert!(s.handle_key(Key::Left));
        assert!(s.handle_key(Key::Down));
        assert_eq!(s.offset(), (49, 11));
        assert!(s.handle_key(Key::Home));
        assert_eq!(s.offset_y(), 0);

        s.set_content(10, 3);
        assert_eq!(s.offset(), (0, 0));
        assert!(!s.can_scroll());
        assert_eq!(s.v_scrollbar_thumb(), None);
        assert_eq!(s.h_scrollbar_thumb(), None);
    }

    #[test]
    fn scroll_area_wheel_shift_scrollbars_and_drag() {
        let mut s = ScrollAreaState::with_content(80, 20);
        s.set_viewport(20, 5);
        let area = Rect::new(0, 0, 20, 5);
        assert_eq!(s.v_scrollbar_rect(area), Rect::new(19, 0, 1, 4));
        assert_eq!(s.h_scrollbar_rect(area), Rect::new(0, 4, 19, 1));

        let mut wheel = mouse(5, 2, MouseKind::ScrollDown);
        assert!(s.handle_mouse(area, wheel));
        assert_eq!(s.offset(), (0, WHEEL_STEP as u32));
        wheel.shift = true;
        assert!(s.handle_wheel(wheel, 3));
        assert_eq!(s.offset(), (3, WHEEL_STEP as u32));
        // Horizontal wheel events scroll directly by the unified step.
        let mut hwheel = mouse(5, 2, MouseKind::ScrollRight);
        assert!(s.handle_mouse(area, hwheel));
        assert_eq!(s.offset(), (6, WHEEL_STEP as u32));
        hwheel.kind = MouseKind::ScrollLeft;
        assert!(s.handle_wheel(hwheel, 2));
        assert_eq!(s.offset(), (4, WHEEL_STEP as u32));
        assert!(!s.handle_mouse(Rect::new(30, 30, 5, 5), wheel));

        assert!(s.scroll_to(30, 10));
        assert_eq!(s.v_scrollbar_thumb(), Some((2, 1)));
        assert_eq!(s.h_scrollbar_thumb(), Some((7, 5)));
        let (v_start, v_size) = s.v_scrollbar_thumb_frac().unwrap();
        assert!((v_start - 2.5).abs() < 1e-5);
        assert!((v_size - 1.25).abs() < 1e-5);
        // One row of vertical scroll moves the vector thumb sub-cell.
        s.scroll_y_to(11);
        let (v_start_next, _) = s.v_scrollbar_thumb_frac().unwrap();
        assert!(v_start_next > v_start && v_start_next - v_start < 1.0);
        let (h_start, h_size) = s.h_scrollbar_thumb_frac().unwrap();
        assert!((h_start - 7.5).abs() < 1e-5);
        assert!((h_size - 5.0).abs() < 1e-5);
        s.scroll_to(30, 10);
        let style = ScrollbarStyle::default();
        let mut buf = Buffer::new(20, 5);
        {
            let mut view = buf.view();
            s.render_scrollbars(&mut view, area, &style);
        }
        // Both scrollbars are pixel-vector layers; lane cells are cleared.
        assert_eq!(buf.vectors().len(), 2);
        assert_eq!(buf.cell(19, 0).ch, ' ');
        assert_eq!(buf.cell(0, 4).ch, ' ');
        {
            let mut view = buf.view();
            s.render_scrollbars_chars(&mut view, area, &style);
        }
        assert!(matches!(buf.cell(19, 1).ch, '│' | '█'));
        assert!(matches!(buf.cell(5, 4).ch, '─' | '█'));

        // Drag the vertical scrollbar: grabbing the thumb preserves the grab
        // offset and moving to the top clamps the scroll to 0.
        assert!(!s.handle_mouse(area, mouse(19, 3, MouseKind::Down(MouseButton::Left))));
        assert_eq!(s.offset_y(), 10);
        assert!(s.handle_mouse(area, mouse(19, 0, MouseKind::Drag(MouseButton::Left))));
        assert_eq!(s.offset_y(), 0);
        assert!(!s.handle_mouse(area, mouse(0, 0, MouseKind::Up(MouseButton::Left))));

        // Sub-cell pointer precision drives fractional thumb drag smoothly:
        // two drags 1/8 cell apart advance the offset by one row, not a cell
        // jump.
        s.scroll_to(30, 10);
        let mut down = mouse(19, 1, MouseKind::Down(MouseButton::Left));
        down.y_frac = 128;
        assert!(s.handle_mouse(area, down));
        assert_eq!(s.offset_y(), 5);
        let mut drag = mouse(100, 1, MouseKind::Drag(MouseButton::Left));
        drag.y_frac = 160;
        assert!(s.handle_mouse(area, drag));
        assert_eq!(s.offset_y(), 6);
        assert!(!s.handle_mouse(area, mouse(19, 1, MouseKind::Up(MouseButton::Left))));

        // Horizontal scrollbar click/drag to the end.
        assert!(s.handle_mouse(area, mouse(18, 4, MouseKind::Down(MouseButton::Left))));
        assert_eq!(s.offset_x(), 60);
        assert!(!s.handle_mouse(area, mouse(0, 0, MouseKind::Up(MouseButton::Left))));
    }
}
