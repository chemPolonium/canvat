//! Stateful controls and common interactive patterns for `canvat`.
//!
//! These are deliberately lightweight: each control owns only its small state
//! (value/selection/hover/press/focus/enabled), handles mouse/keyboard input
//! against a caller-provided [`Rect`], and draws itself through [`View`]
//! primitives using a shared [`ControlStyle`]. There is no retained widget
//! tree; callers compose layout and focus order.

use std::ops::Range;

use crate::app::{Key, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, text_width};
use crate::rect::{Align, Rect};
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

    /// Draw `[x]` / `[ ]` followed by `label` on the first row of `rect`.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, label: &str, style: &ControlStyle) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(self.enabled, self.hovered, self.pressed, self.focused);
        let mut field = view.region(rect);
        let prefix = if self.checked { "[x] " } else { "[ ] " };
        field.print(0, 0, prefix, effective);
        field.print(4, 0, label, effective);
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
/// selected option is rendered with `(*)`, unselected options with `( )`.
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

    /// Draw every option vertically inside `rect` as `(*) label` / `( ) label`.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, labels: &[&str], style: &ControlStyle) {
        if rect.is_empty() || self.len == 0 {
            return;
        }
        let mut field = view.region(rect);
        let rows = (self.len.min(labels.len())).min(field.height() as usize);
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
            let prefix = if selected { "(*) " } else { "( ) " };
            field.print(0, i as u16, prefix, effective);
            field.print(4, i as u16, label, effective);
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

    /// Draw the progress bar filling `rect`. Filled cells use
    /// [`ProgressOptions::filled_char`] / `filled_style`, remaining cells use
    /// `track_char` / `track_style`, and the optional centered percentage uses
    /// `label_style`.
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

    fn mouse(x: u16, y: u16, kind: MouseKind) -> MouseEvent {
        MouseEvent {
            x,
            y,
            kind,
            clicks: match kind {
                MouseKind::Down(_) => 1,
                _ => 0,
            },
            ctrl: false,
            alt: false,
            shift: false,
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
        assert!(c.handle_key(Key::Char(' ')));
        assert!(c.is_checked());
        let mut buf = Buffer::new(16, 1);
        {
            let mut v = buf.view();
            c.render(&mut v, r, "Enable", &ControlStyle::default());
        }
        assert_eq!(buf.cell(0, 0).ch, '[');
        assert_eq!(buf.cell(1, 0).ch, 'x');
        assert_eq!(buf.cell(2, 0).ch, ']');
        assert_eq!(buf.cell(4, 0).ch, 'E');

        assert!(!c.handle_mouse(r, mouse(1, 0, MouseKind::Down(MouseButton::Left))));
        assert!(c.handle_mouse(r, mouse(1, 0, MouseKind::Up(MouseButton::Left))));
        assert!(!c.is_checked());
        let mut buf = Buffer::new(16, 1);
        {
            let mut v = buf.view();
            c.render(&mut v, r, "Enable", &ControlStyle::default());
        }
        assert_eq!(buf.cell(1, 0).ch, ' ');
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

        let mut buf = Buffer::new(12, 3);
        {
            let mut v = buf.view();
            g.render(&mut v, r, &["A", "B", "C"], &ControlStyle::default());
        }
        assert_eq!(buf.cell(0, 0).ch, '(');
        assert_eq!(buf.cell(1, 0).ch, ' ');
        assert_eq!(buf.cell(0, 1).ch, '(');
        assert_eq!(buf.cell(1, 1).ch, '*');
        assert_eq!(buf.cell(4, 1).ch, 'B');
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
}
