//! Resizable split panes and divider drag state.
//!
//! A [`SplitState`] divides a rectangle into two panes with a one-cell divider.
//! It tracks a preferred pane size (clamped to configured bounds), supports
//! dragging the divider, double-click reset, keyboard resizing, and
//! collapsing/expanding. The application keeps its focus/layout logic and uses
//! [`SplitState::layout`] for geometry and [`SplitState::render_divider`] for
//! the resize handle.

use crate::app::{Key, MouseButton, MouseEvent, MouseKind};
use crate::buffer::View;
use crate::rect::Rect;
use crate::style::Style;

/// Which axis a split divides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SplitOrientation {
    /// Panes are laid out left-to-right and share the available width; the
    /// divider is a vertical column.
    Horizontal,
    /// Panes are laid out top-to-bottom and share the available height; the
    /// divider is a horizontal row.
    Vertical,
}

/// Which pane the tracked size belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SplitAnchor {
    /// The tracked size is the first (left/top) pane.
    Start,
    /// The tracked size is the second (right/bottom) pane.
    End,
}

/// Geometry produced by [`SplitState::layout`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SplitLayout {
    /// The original input rectangle.
    pub area: Rect,
    /// First pane (left for horizontal, top for vertical).
    pub first: Rect,
    /// One-cell resize handle between the panes.
    pub divider: Rect,
    /// Second pane (right for horizontal, bottom for vertical).
    pub second: Rect,
}

/// Result of handling an interaction on a [`SplitState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitEvent {
    /// The divider was dragged or resized and the pane size changed.
    Resized,
    /// A double-click reset the divider to its initial size and expanded it.
    Reset,
    /// The collapsed state changed.
    Collapsed(bool),
}

/// Visual styles for the split divider in idle, hovered and dragging states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitStyle {
    /// Idle divider style.
    pub normal: Style,
    /// Pointer hovering over the divider.
    pub hovered: Style,
    /// Divider currently being dragged.
    pub dragging: Style,
}

impl Default for SplitStyle {
    fn default() -> Self {
        Self {
            normal: Style::new().dim(),
            hovered: Style::new().bold(),
            dragging: Style::new().bold().reversed(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SplitDrag {
    start_pos: u16,
    start_size: u16,
}

/// Resizable two-pane split state with a one-cell divider.
///
/// The tracked axis size belongs to the first pane for start-anchored splits
/// ([`SplitState::horizontal`] / [`SplitState::vertical`]) and to the second
/// pane for end-anchored splits ([`SplitState::horizontal_end`] /
/// [`SplitState::vertical_end`], e.g. a right inspector or bottom report).
/// `min_size` / `max_size` bound the tracked pane, while `min_other` reserves
/// space for the flexible pane. The preferred size is kept when the container
/// shrinks, so the pane grows back when space returns.
#[derive(Clone, Debug)]
pub struct SplitState {
    orientation: SplitOrientation,
    anchor: SplitAnchor,
    size: u16,
    initial: u16,
    min_size: u16,
    max_size: u16,
    min_other: u16,
    collapsed: bool,
    hovered: bool,
    drag: Option<SplitDrag>,
}

impl Default for SplitState {
    fn default() -> Self {
        Self::horizontal(1)
    }
}

impl SplitState {
    /// Create a split state with explicit orientation, anchor and initial
    /// tracked pane size.
    pub fn new(orientation: SplitOrientation, anchor: SplitAnchor, initial: u16) -> Self {
        Self {
            orientation,
            anchor,
            size: initial,
            initial,
            min_size: 0,
            max_size: u16::MAX,
            min_other: 0,
            collapsed: false,
            hovered: false,
            drag: None,
        }
    }

    /// Horizontal split where the first (left) pane has `initial` cells width.
    pub fn horizontal(initial: u16) -> Self {
        Self::new(SplitOrientation::Horizontal, SplitAnchor::Start, initial)
    }

    /// Horizontal split where the second (right) pane has `initial` cells
    /// width (for example a right inspector panel).
    pub fn horizontal_end(initial: u16) -> Self {
        Self::new(SplitOrientation::Horizontal, SplitAnchor::End, initial)
    }

    /// Vertical split where the first (top) pane has `initial` cells height.
    pub fn vertical(initial: u16) -> Self {
        Self::new(SplitOrientation::Vertical, SplitAnchor::Start, initial)
    }

    /// Vertical split where the second (bottom) pane has `initial` cells
    /// height (for example a bottom report panel).
    pub fn vertical_end(initial: u16) -> Self {
        Self::new(SplitOrientation::Vertical, SplitAnchor::End, initial)
    }

    /// Set the minimum size of the tracked pane.
    pub fn min_size(mut self, min: u16) -> Self {
        self.min_size = min;
        if self.max_size < min {
            self.max_size = min;
        }
        self.size = self.size.max(min).min(self.max_size);
        self.initial = self.initial.max(min).min(self.max_size);
        self
    }

    /// Set the maximum size of the tracked pane.
    pub fn max_size(mut self, max: u16) -> Self {
        self.max_size = max.max(self.min_size);
        self.size = self.size.min(self.max_size);
        self.initial = self.initial.min(self.max_size);
        self
    }

    /// Reserve at least `min_other` cells for the non-tracked (flexible) pane.
    pub fn min_other(mut self, min_other: u16) -> Self {
        self.min_other = min_other;
        self
    }

    /// Split orientation.
    pub const fn orientation(&self) -> SplitOrientation {
        self.orientation
    }

    /// Which pane the tracked size belongs to.
    pub const fn anchor(&self) -> SplitAnchor {
        self.anchor
    }

    /// Preferred tracked pane size (without the current container clamp).
    pub const fn size(&self) -> u16 {
        self.size
    }

    /// Initial tracked pane size restored by double-click reset.
    pub const fn initial_size(&self) -> u16 {
        self.initial
    }

    /// Configured minimum tracked pane size.
    pub const fn min(&self) -> u16 {
        self.min_size
    }

    /// Configured maximum tracked pane size.
    pub const fn max(&self) -> u16 {
        self.max_size
    }

    /// Configured minimum size reserved for the flexible pane.
    pub const fn other_min(&self) -> u16 {
        self.min_other
    }

    /// Whether the tracked pane is currently collapsed to zero cells.
    pub const fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Whether the pointer is hovering over the divider.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the divider is being dragged.
    pub const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Set the preferred tracked pane size (clamped to configured bounds).
    /// Returns `true` if it changed.
    pub fn set_size(&mut self, size: u16) -> bool {
        let next = size.clamp(self.min_size, self.max_size);
        let changed = next != self.size;
        self.size = next;
        changed
    }

    /// Restore the initial size and expand the pane. Returns `true` if the
    /// effective state changed.
    pub fn reset(&mut self) -> bool {
        let changed = self.size != self.initial || self.collapsed;
        self.size = self.initial;
        self.collapsed = false;
        self.drag = None;
        changed
    }

    /// Collapse or expand the tracked pane. Returns `true` if the state
    /// changed.
    pub fn set_collapsed(&mut self, collapsed: bool) -> bool {
        if self.collapsed == collapsed {
            return false;
        }
        self.collapsed = collapsed;
        self.drag = None;
        true
    }

    /// Toggle the collapsed state. Returns `true` if it changed.
    pub fn toggle_collapsed(&mut self) -> bool {
        self.set_collapsed(!self.collapsed)
    }

    /// Compute pane and divider geometry inside `area`.
    ///
    /// The returned rectangles always tile `area` minus the one-cell divider
    /// (when the area is non-empty). If space is tight, `min_other` wins over
    /// the tracked pane's preferred/minimum size.
    pub fn layout(&self, area: Rect) -> SplitLayout {
        let empty = |rect: Rect| SplitLayout {
            area: rect,
            first: Rect::new(rect.x, rect.y, 0, 0),
            divider: Rect::new(rect.x, rect.y, 0, 0),
            second: Rect::new(rect.x, rect.y, 0, 0),
        };
        if area.is_empty() {
            return empty(area);
        }
        let axis_len = match self.orientation {
            SplitOrientation::Horizontal => area.w,
            SplitOrientation::Vertical => area.h,
        };
        if axis_len == 0 {
            return empty(area);
        }
        let divider_len = 1u16.min(axis_len);
        let room = axis_len - divider_len;
        let sized = if self.collapsed {
            0
        } else {
            let preferred = self.size.clamp(self.min_size, self.max_size);
            preferred.min(room.saturating_sub(self.min_other))
        };
        let other = room - sized;
        let (first_len, second_len) = match self.anchor {
            SplitAnchor::Start => (sized, other),
            SplitAnchor::End => (other, sized),
        };
        match self.orientation {
            SplitOrientation::Horizontal => {
                let first = Rect::new(area.x, area.y, first_len, area.h);
                let divider = Rect::new(area.x + first_len, area.y, divider_len, area.h);
                let second = Rect::new(
                    area.x + first_len + divider_len,
                    area.y,
                    second_len,
                    area.h,
                );
                SplitLayout {
                    area,
                    first,
                    divider,
                    second,
                }
            }
            SplitOrientation::Vertical => {
                let first = Rect::new(area.x, area.y, area.w, first_len);
                let divider = Rect::new(area.x, area.y + first_len, area.w, divider_len);
                let second = Rect::new(
                    area.x,
                    area.y + first_len + divider_len,
                    area.w,
                    second_len,
                );
                SplitLayout {
                    area,
                    first,
                    divider,
                    second,
                }
            }
        }
    }

    /// Split `area` and return only the two pane rectangles.
    pub fn split(&self, area: Rect) -> (Rect, Rect) {
        let layout = self.layout(area);
        (layout.first, layout.second)
    }

    /// Effective tracked pane size inside `area` (respects container and
    /// collapse clamping).
    pub fn effective_size(&self, area: Rect) -> u16 {
        let layout = self.layout(area);
        match self.anchor {
            SplitAnchor::Start => match self.orientation {
                SplitOrientation::Horizontal => layout.first.w,
                SplitOrientation::Vertical => layout.first.h,
            },
            SplitAnchor::End => match self.orientation {
                SplitOrientation::Horizontal => layout.second.w,
                SplitOrientation::Vertical => layout.second.h,
            },
        }
    }

    /// True if `(x, y)` lies on the divider inside `area`.
    pub fn hit_divider(&self, area: Rect, x: u16, y: u16) -> bool {
        let layout = self.layout(area);
        !layout.divider.is_empty() && layout.divider.contains(x, y)
    }

    fn pointer_axis(&self, event: MouseEvent) -> u16 {
        match self.orientation {
            SplitOrientation::Horizontal => event.x,
            SplitOrientation::Vertical => event.y,
        }
    }

    /// Handle a mouse event against `area`.
    ///
    /// A single left press on the divider starts a drag (continued across
    /// subsequent `Drag` events even outside `area` and ended by `Up`); a
    /// double-click resets the divider to its initial size. Returns a
    /// [`SplitEvent`] when the divider or pane size changed.
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> Option<SplitEvent> {
        let layout = self.layout(area);
        let on_divider = !layout.divider.is_empty() && layout.divider.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move => {
                self.hovered = on_divider;
                None
            }
            MouseKind::Drag(MouseButton::Left) => {
                let drag = self.drag?;
                let delta = self.pointer_axis(event) as i64 - drag.start_pos as i64;
                let axis_delta = match self.anchor {
                    SplitAnchor::Start => delta,
                    SplitAnchor::End => -delta,
                };
                let target = (drag.start_size as i64 + axis_delta).clamp(0, u16::MAX as i64) as u16;
                let axis_len = match self.orientation {
                    SplitOrientation::Horizontal => area.w,
                    SplitOrientation::Vertical => area.h,
                };
                let max_available = axis_len
                    .saturating_sub(1)
                    .saturating_sub(self.min_other);
                let max_size = self.max_size.min(max_available);
                let min_size = self.min_size.min(max_size);
                let next = target.clamp(min_size, max_size);
                let changed = self.collapsed || self.size != next;
                self.collapsed = false;
                self.size = next;
                changed.then_some(SplitEvent::Resized)
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = on_divider;
                if !on_divider {
                    return None;
                }
                if event.clicks >= 2 {
                    self.reset();
                    Some(SplitEvent::Reset)
                } else {
                    self.drag = Some(SplitDrag {
                        start_pos: self.pointer_axis(event),
                        start_size: if self.collapsed {
                            0
                        } else {
                            self.effective_size(area)
                        },
                    });
                    None
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                self.drag = None;
                self.hovered = on_divider;
                None
            }
            _ => None,
        }
    }

    /// Handle resize keys for a focused divider.
    ///
    /// Left/Up and Right/Down move the divider by one cell in the matching
    /// orientation (`Left`/`Right` for horizontal splits, `Up`/`Down` for
    /// vertical splits), `PageUp`/`PageDown` move it by 10 cells, and
    /// `Home`/`End` jump to the configured minimum/maximum. Returns `true`
    /// when the pane size changed.
    pub fn handle_key(&mut self, key: Key) -> bool {
        let (movement, magnitude) = match (self.orientation, key) {
            (SplitOrientation::Horizontal, Key::Left)
            | (SplitOrientation::Vertical, Key::Up) => (-1i32, 1i32),
            (SplitOrientation::Horizontal, Key::Right)
            | (SplitOrientation::Vertical, Key::Down) => (1, 1),
            (SplitOrientation::Horizontal, Key::PageUp)
            | (SplitOrientation::Vertical, Key::PageUp) => (-1, 10),
            (SplitOrientation::Horizontal, Key::PageDown)
            | (SplitOrientation::Vertical, Key::PageDown) => (1, 10),
            (SplitOrientation::Horizontal, Key::Home) => (-1, i32::MAX / 2),
            (SplitOrientation::Horizontal, Key::End) => (1, i32::MAX / 2),
            (SplitOrientation::Vertical, Key::Home) => (-1, i32::MAX / 2),
            (SplitOrientation::Vertical, Key::End) => (1, i32::MAX / 2),
            _ => return false,
        };
        let delta = movement.saturating_mul(magnitude);
        let size_delta = match self.anchor {
            SplitAnchor::Start => delta,
            SplitAnchor::End => -delta,
        };
        let current = if self.collapsed {
            0i64
        } else {
            self.size as i64
        };
        let next = (current + size_delta as i64)
            .clamp(self.min_size as i64, self.max_size as i64) as u16;
        let changed = self.collapsed || self.size != next;
        self.collapsed = false;
        self.size = next;
        changed
    }

    /// Draw the divider line into `layout.divider` using `│` for horizontal
    /// splits and `─` for vertical splits.
    pub fn render_divider(&self, view: &mut View<'_>, layout: &SplitLayout, style: &SplitStyle) {
        if layout.divider.is_empty() {
            return;
        }
        let effective = if self.drag.is_some() {
            style.dragging
        } else if self.hovered {
            style.hovered
        } else {
            style.normal
        };
        match self.orientation {
            SplitOrientation::Horizontal => {
                for y in layout.divider.y..layout.divider.bottom() {
                    view.print(layout.divider.x, y, "│", effective);
                }
            }
            SplitOrientation::Vertical => {
                for x in layout.divider.x..layout.divider.right() {
                    view.print(x, layout.divider.y, "─", effective);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn mouse(x: u16, y: u16, kind: MouseKind, clicks: u8) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac: 0,
            y_frac: 0,
            kind,
            clicks,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    #[test]
    fn horizontal_split_clamps_and_resets() {
        let mut split = SplitState::horizontal(20).min_size(10).max_size(40);
        let area = Rect::new(1, 1, 50, 10);
        let layout = split.layout(area);
        assert_eq!(layout.first, Rect::new(1, 1, 20, 10));
        assert_eq!(layout.divider, Rect::new(21, 1, 1, 10));
        assert_eq!(layout.second, Rect::new(22, 1, 29, 10));

        // Drag the divider right by 5 cells.
        assert_eq!(
            split.handle_mouse(area, mouse(21, 3, MouseKind::Down(MouseButton::Left), 1)),
            None
        );
        assert_eq!(
            split.handle_mouse(area, mouse(26, 3, MouseKind::Drag(MouseButton::Left), 0)),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 25);
        // Dragging outside the pane still continues, clamped to bounds.
        assert_eq!(
            split.handle_mouse(area, mouse(200, 3, MouseKind::Drag(MouseButton::Left), 0)),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 40);
        assert_eq!(
            split.handle_mouse(area, mouse(200, 3, MouseKind::Up(MouseButton::Left), 0)),
            None
        );
        assert!(!split.is_dragging());

        // Double-click restores the initial size.
        assert_eq!(split.size(), 40);
        assert_eq!(
            split.handle_mouse(area, mouse(41, 3, MouseKind::Down(MouseButton::Left), 2)),
            Some(SplitEvent::Reset)
        );
        assert_eq!(split.size(), 20);
        assert_eq!(split.layout(area).first.w, 20);
    }

    #[test]
    fn end_anchored_split_collapses_and_keyboard_resizes() {
        let mut split = SplitState::horizontal_end(24)
            .min_size(16)
            .max_size(40)
            .min_other(20);
        let area = Rect::new(0, 0, 60, 8);
        let layout = split.layout(area);
        assert_eq!(layout.first.w, 35);
        assert_eq!(layout.divider, Rect::new(35, 0, 1, 8));
        assert_eq!(layout.second, Rect::new(36, 0, 24, 8));

        // Left arrow moves the divider left, increasing the right pane.
        assert!(split.handle_key(Key::Left));
        assert_eq!(split.size(), 25);
        assert!(split.handle_key(Key::Right));
        assert_eq!(split.size(), 24);
        // Home jumps to the maximum tracked size for a right-anchored split.
        assert!(split.handle_key(Key::Home));
        assert_eq!(split.size(), 40);
        assert!(split.handle_key(Key::End));
        assert_eq!(split.size(), 16);

        assert!(split.toggle_collapsed());
        assert!(split.is_collapsed());
        let layout = split.layout(area);
        assert_eq!(layout.second.w, 0);
        assert_eq!(layout.divider.x, 59);
        assert_eq!(layout.first.w, 59);
        assert!(split.toggle_collapsed());
        assert!(!split.is_collapsed());
        assert_eq!(split.layout(area).second.w, 16);

        // Container constraint: min_other reserves 20 cells.
        split.set_size(40);
        let narrow = Rect::new(0, 0, 42, 8);
        assert_eq!(split.layout(narrow).second.w, 21);
    }

    #[test]
    fn vertical_end_split_and_divider_rendering() {
        let split = SplitState::vertical_end(8).min_size(4).max_size(12);
        let area = Rect::new(0, 0, 20, 30);
        let layout = split.layout(area);
        assert_eq!(layout.first, Rect::new(0, 0, 20, 21));
        assert_eq!(layout.divider, Rect::new(0, 21, 20, 1));
        assert_eq!(layout.second, Rect::new(0, 22, 20, 8));

        let mut buf = Buffer::new(20, 30);
        {
            let mut view = buf.view();
            split.render_divider(&mut view, &layout, &SplitStyle::default());
        }
        assert_eq!(buf.cell(0, 21).ch, '─');
        assert_eq!(buf.cell(19, 21).ch, '─');
    }
}
