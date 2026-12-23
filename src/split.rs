//! Resizable split panes and divider drag state.
//!
//! A [`SplitState`] divides a rectangle into two panes, by default with a
//! one-cell divider. [`SplitState::overlay_divider`] opts into a zero-cell
//! divider: the panes tile directly and [`SplitState::render_divider`] draws a
//! thin vector rule on their boundary instead of consuming a character row or
//! column. It tracks a preferred pane size (clamped to configured bounds),
//! supports dragging the divider, double-click reset, keyboard resizing, and
//! collapsing/expanding. The application keeps its focus/layout logic and uses
//! [`SplitState::layout`] for geometry and [`SplitState::render_divider`] for
//! the resize handle.

use crate::app::{Key, MouseButton, MouseEvent, MouseKind};
use crate::buffer::View;
use crate::lines::Line;
use crate::rect::Rect;
use crate::style::Style;

const DEFAULT_OVERLAY_DIVIDER_HIT_TOLERANCE_HORIZONTAL: f32 = 0.5;
const DEFAULT_OVERLAY_DIVIDER_HIT_TOLERANCE_VERTICAL: f32 = 0.25;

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
    /// Resize handle between the panes.
    ///
    /// By default this is a one-cell row/column between `first` and `second`.
    /// With [`SplitState::overlay_divider`] enabled it is a zero-thickness
    /// boundary rectangle (`w == 0` for horizontal splits, `h == 0` for
    /// vertical splits) positioned on the boundary, while `first` and `second`
    /// tile `area` directly without a gap.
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

/// Resizable two-pane split state.
///
/// The tracked axis size belongs to the first pane for start-anchored splits
/// ([`SplitState::horizontal`] / [`SplitState::vertical`]) and to the second
/// pane for end-anchored splits ([`SplitState::horizontal_end`] /
/// [`SplitState::vertical_end`], e.g. a right inspector or bottom report).
/// `min_size` / `max_size` bound the tracked pane, while `min_other` reserves
/// space for the flexible pane. The preferred size is kept when the container
/// shrinks, so the pane grows back when space returns.
///
/// By default the divider consumes one character cell (a row for vertical
/// splits and a column for horizontal splits). Call
/// [`SplitState::overlay_divider`] to tile the panes without a gap and render
/// a thin vector rule on their shared boundary instead.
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
    overlay_divider: bool,
    overlay_hit_tolerance: f32,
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
        let overlay_hit_tolerance = match orientation {
            SplitOrientation::Horizontal => DEFAULT_OVERLAY_DIVIDER_HIT_TOLERANCE_HORIZONTAL,
            SplitOrientation::Vertical => DEFAULT_OVERLAY_DIVIDER_HIT_TOLERANCE_VERTICAL,
        };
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
            overlay_divider: false,
            overlay_hit_tolerance,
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

    /// Use a zero-cell overlay divider instead of a one-cell row/column.
    ///
    /// When enabled, [`SplitState::layout`] tiles `first` and `second` directly
    /// without a gap (`first + second == area` along the split axis), and
    /// [`SplitState::render_divider`] draws a thin 1px vector rule on the pane
    /// boundary using the effective [`SplitStyle`] foreground color. No
    /// character cell or glyph row is occupied, so the adjacent panes keep
    /// their full content area.
    ///
    /// Hit testing for hover/drag/double-click-reset uses a near-boundary band
    /// around the exact boundary via [`MouseEvent::fx`] / [`MouseEvent::fy`],
    /// configurable with [`SplitState::overlay_divider_hit_tolerance`]. The
    /// default is 1/2 cell left/right for horizontal splits (a vertical
    /// divider) and 1/4 cell up/down for vertical splits (a horizontal
    /// divider). [`SplitState::hit_divider`] uses integer cell coordinates and
    /// therefore matches the boundary cell itself.
    ///
    /// Divider adjustment is intentionally low priority: hosts should let
    /// clickable content (tabs, buttons, table headers, ...) test and consume
    /// the pointer first, then forward unclaimed events with
    /// [`SplitState::handle_mouse_low_priority`] (or guard calls to
    /// [`SplitState::handle_mouse`] themselves).
    pub fn overlay_divider(mut self, enabled: bool) -> Self {
        self.overlay_divider = enabled;
        self
    }

    /// Configure the near-boundary hit band for overlay dividers, in cells on
    /// each side of the exact boundary.
    ///
    /// Defaults: `0.5` (1/2 cell left and right) for [`SplitOrientation::Horizontal`]
    /// (a vertical divider line), and `0.25` (1/4 cell up and down) for
    /// [`SplitOrientation::Vertical`] (a horizontal divider line).
    ///
    /// Non-finite or negative values are treated as `0.0` (exact boundary
    /// only).
    pub fn overlay_divider_hit_tolerance(mut self, tolerance: f32) -> Self {
        self.overlay_hit_tolerance = if tolerance.is_finite() {
            tolerance.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Configured near-boundary hit band for overlay dividers, in cells on
    /// each side of the boundary (default `0.5` horizontal / `0.25` vertical).
    pub const fn overlay_hit_tolerance(&self) -> f32 {
        self.overlay_hit_tolerance
    }

    /// Whether the split uses a zero-cell overlay divider.
    pub const fn is_overlay_divider(&self) -> bool {
        self.overlay_divider
    }

    fn divider_cells(&self) -> u16 {
        if self.overlay_divider { 0 } else { 1 }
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
    /// By default the returned rectangles tile `area` minus a one-cell
    /// divider. With [`SplitState::overlay_divider`] enabled there is no
    /// divider cell: `first` and `second` tile `area` directly and `divider`
    /// is a zero-thickness boundary rectangle (`w == 0` for horizontal splits,
    /// `h == 0` for vertical splits). If space is tight, `min_other` wins over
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
        let divider_len = self.divider_cells().min(axis_len);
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
                let second =
                    Rect::new(area.x + first_len + divider_len, area.y, second_len, area.h);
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
                let second =
                    Rect::new(area.x, area.y + first_len + divider_len, area.w, second_len);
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

    fn hit_point(&self, layout: &SplitLayout, x: u16, y: u16, fx: f32, fy: f32) -> bool {
        if !self.overlay_divider {
            return !layout.divider.is_empty() && layout.divider.contains(x, y);
        }
        let area = layout.area;
        if area.is_empty() {
            return false;
        }
        match self.orientation {
            SplitOrientation::Horizontal => {
                y >= area.y
                    && y < area.bottom()
                    && (fx - layout.divider.x as f32).abs() <= self.overlay_hit_tolerance
            }
            SplitOrientation::Vertical => {
                x >= area.x
                    && x < area.right()
                    && (fy - layout.divider.y as f32).abs() <= self.overlay_hit_tolerance
            }
        }
    }

    /// True if `(x, y)` lies on the divider inside `area`.
    ///
    /// For one-cell dividers this checks the divider cell rectangle. For
    /// overlay dividers it matches the exact boundary cell (integer
    /// coordinates); use [`SplitState::hit_divider_mouse`] or
    /// [`SplitState::handle_mouse`] for fractional near-boundary hit testing.
    pub fn hit_divider(&self, area: Rect, x: u16, y: u16) -> bool {
        let layout = self.layout(area);
        self.hit_point(&layout, x, y, x as f32, y as f32)
    }

    /// True if `event` would hit the divider inside `area`, including
    /// fractional sub-cell coordinates for overlay dividers.
    pub fn hit_divider_mouse(&self, area: Rect, event: MouseEvent) -> bool {
        let layout = self.layout(area);
        self.hit_point(&layout, event.x, event.y, event.fx(), event.fy())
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
    /// double-click resets the divider to its initial size. For overlay
    /// dividers the pointer only needs to be within the configured hit
    /// tolerance (default 1/2 cell left/right, 1/4 cell up/down; see
    /// [`SplitState::overlay_divider_hit_tolerance`]) of the exact boundary
    /// (using [`MouseEvent::fx`] / [`MouseEvent::fy`]). Returns a
    /// [`SplitEvent`] when the divider or pane size changed.
    ///
    /// This method assumes the divider already owns the pointer. For low
    /// priority routing below tabs/buttons, use
    /// [`SplitState::handle_mouse_low_priority`].
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> Option<SplitEvent> {
        let layout = self.layout(area);
        let on_divider = self.hit_point(&layout, event.x, event.y, event.fx(), event.fy());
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
                    .saturating_sub(self.divider_cells())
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

    /// Low-priority variant of [`SplitState::handle_mouse`] for routing
    /// divider adjustment below clickable content.
    ///
    /// Give interactive widgets (tabs, buttons, table headers, ...) the first
    /// chance to handle the event and pass `content_claimed = true` when they
    /// took it. Claim only the actual clickable hit region (for example
    /// `TabsState::hit(rect, x, y).is_some()` or a button rectangle), not the
    /// whole surrounding container row: gaps between controls remain
    /// unclaimed so the divider can still be dragged there. While the split is
    /// not already dragging, a claimed event clears hover state and is
    /// ignored, so the divider never steals a click, hover or focus from
    /// content inside its near-boundary band. While
    /// [`SplitState::is_dragging`] is true events still continue the active
    /// drag regardless of `content_claimed`.
    pub fn handle_mouse_low_priority(
        &mut self,
        area: Rect,
        event: MouseEvent,
        content_claimed: bool,
    ) -> Option<SplitEvent> {
        if content_claimed && !self.is_dragging() {
            self.hovered = false;
            return None;
        }
        self.handle_mouse(area, event)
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
            (SplitOrientation::Horizontal, Key::Left) | (SplitOrientation::Vertical, Key::Up) => {
                (-1i32, 1i32)
            }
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
        let next =
            (current + size_delta as i64).clamp(self.min_size as i64, self.max_size as i64) as u16;
        let changed = self.collapsed || self.size != next;
        self.collapsed = false;
        self.size = next;
        changed
    }

    /// Draw the divider.
    ///
    /// By default this writes `│` for horizontal splits and `─` for vertical
    /// splits into `layout.divider`. With [`SplitState::overlay_divider`]
    /// enabled it instead draws a thin 1px vector rule on the pane boundary
    /// using [`View::hline`] / [`View::vline`] and the effective
    /// [`SplitStyle`] foreground color (`normal`, `hovered` or `dragging`),
    /// without touching any character cell.
    pub fn render_divider(&self, view: &mut View<'_>, layout: &SplitLayout, style: &SplitStyle) {
        let effective = if self.drag.is_some() {
            style.dragging
        } else if self.hovered {
            style.hovered
        } else {
            style.normal
        };
        if self.overlay_divider {
            if layout.area.is_empty() {
                return;
            }
            let line = Line::thin(effective.fg);
            match self.orientation {
                SplitOrientation::Horizontal => {
                    view.vline(layout.divider.x, layout.area.y, layout.area.h, line);
                }
                SplitOrientation::Vertical => {
                    view.hline(layout.area.x, layout.divider.y, layout.area.w, line);
                }
            }
            return;
        }
        if layout.divider.is_empty() {
            return;
        }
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
    use crate::color::Color;
    use crate::widgets::TabsState;

    fn mouse_frac(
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

    fn mouse(x: u16, y: u16, kind: MouseKind, clicks: u8) -> MouseEvent {
        mouse_frac(x, y, 0, 0, kind, clicks)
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

    #[test]
    fn overlay_divider_tiles_without_gap_and_renders_vector_rule() {
        let area = Rect::new(0, 0, 20, 30);
        let split = SplitState::vertical(8).overlay_divider(true);
        assert!(split.is_overlay_divider());
        let layout = split.layout(area);
        assert_eq!(layout.first, Rect::new(0, 0, 20, 8));
        assert_eq!(layout.divider, Rect::new(0, 8, 20, 0));
        assert_eq!(layout.second, Rect::new(0, 8, 20, 22));
        assert_eq!(layout.first.h + layout.second.h, area.h);
        assert_eq!(layout.first.bottom(), layout.second.y);

        // Default behavior still reserves the one-cell divider row.
        let default_layout = SplitState::vertical(8).layout(area);
        assert_eq!(default_layout.first, Rect::new(0, 0, 20, 8));
        assert_eq!(default_layout.divider, Rect::new(0, 8, 20, 1));
        assert_eq!(default_layout.second, Rect::new(0, 9, 20, 21));

        // Horizontal orientation also opts into a zero-cell column.
        let h_area = Rect::new(2, 3, 30, 5);
        let split_h = SplitState::horizontal(10).overlay_divider(true);
        let h_layout = split_h.layout(h_area);
        assert_eq!(h_layout.first, Rect::new(2, 3, 10, 5));
        assert_eq!(h_layout.divider, Rect::new(12, 3, 0, 5));
        assert_eq!(h_layout.second, Rect::new(12, 3, 20, 5));
        assert_eq!(h_layout.first.w + h_layout.second.w, h_area.w);
        assert_eq!(h_layout.first.right(), h_layout.second.x);

        let style = SplitStyle {
            normal: Style::new().fg(Color::rgb(10, 20, 30)),
            hovered: Style::new().fg(Color::rgb(40, 50, 60)),
            dragging: Style::new().fg(Color::rgb(70, 80, 90)),
        };

        // Vertical split (horizontal separator): cells untouched, rule on the
        // boundary between rows 7 and 8.
        let mut buf = Buffer::new(20, 30);
        {
            let mut view = buf.view();
            view.fill_char(view.rect(), '#', Style::new());
            split.render_divider(&mut view, &layout, &style);
        }
        for y in 0..30 {
            for x in 0..20 {
                assert_eq!(buf.cell(x, y).ch, '#');
            }
        }
        assert_eq!(buf.horizontal_rule(0, 8), Some(Line::thin(style.normal.fg)));
        assert_eq!(
            buf.horizontal_rule(19, 8),
            Some(Line::thin(style.normal.fg))
        );
        assert_eq!(buf.horizontal_rule(0, 7), None);

        // Horizontal split (vertical separator): cells untouched, rule on the
        // boundary between columns 11 and 12.
        let mut buf_h = Buffer::new(32, 8);
        {
            let mut view = buf_h.view();
            view.fill_char(view.rect(), '#', Style::new());
            split_h.render_divider(&mut view, &h_layout, &style);
        }
        for y in 0..8 {
            for x in 0..32 {
                assert_eq!(buf_h.cell(x, y).ch, '#');
            }
        }
        assert_eq!(
            buf_h.vertical_rule(12, 3),
            Some(Line::thin(style.normal.fg))
        );
        assert_eq!(
            buf_h.vertical_rule(12, 7),
            Some(Line::thin(style.normal.fg))
        );
        assert_eq!(buf_h.vertical_rule(12, 2), None);
    }

    #[test]
    fn overlay_divider_hover_drag_and_reset_near_boundary() {
        let area = Rect::new(0, 0, 20, 30);
        let style = SplitStyle {
            normal: Style::new().fg(Color::rgb(10, 20, 30)),
            hovered: Style::new().fg(Color::rgb(40, 50, 60)),
            dragging: Style::new().fg(Color::rgb(70, 80, 90)),
        };
        let mut split = SplitState::vertical(8)
            .min_size(4)
            .max_size(12)
            .overlay_divider(true);

        // Hover just above the boundary (row 7 near its bottom edge).
        assert_eq!(
            split.handle_mouse(area, mouse_frac(5, 7, 128, 240, MouseKind::Move, 0)),
            None
        );
        assert!(split.is_hovered());

        // Away from the boundary the adjacent pane/header row stays clickable
        // and is not swallowed by a full one-cell hit row.
        assert_eq!(
            split.handle_mouse(area, mouse_frac(5, 8, 128, 150, MouseKind::Move, 0)),
            None
        );
        assert!(!split.is_hovered());
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(5, 8, 128, 150, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(!split.is_dragging());
        assert!(!split.hit_divider(area, 5, 7));
        assert!(split.hit_divider(area, 5, 8));
        assert!(!split.hit_divider(area, 5, 9));

        // Hover just below the boundary also hits.
        assert_eq!(
            split.handle_mouse(area, mouse_frac(5, 8, 0, 16, MouseKind::Move, 0)),
            None
        );
        assert!(split.is_hovered());

        // Hovered state uses the hovered style color for the vector rule.
        let layout = split.layout(area);
        let mut buf = Buffer::new(20, 30);
        {
            let mut view = buf.view();
            split.render_divider(&mut view, &layout, &style);
        }
        assert_eq!(
            buf.horizontal_rule(0, 8),
            Some(Line::thin(style.hovered.fg))
        );

        // Press near the boundary and drag down: resizes while using the
        // dragging style color.
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(5, 7, 0, 240, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(split.is_dragging());
        {
            let mut view = buf.view();
            split.render_divider(&mut view, &layout, &style);
        }
        assert_eq!(
            buf.horizontal_rule(0, 8),
            Some(Line::thin(style.dragging.fg))
        );
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(5, 10, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 11);
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(5, 10, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert!(!split.is_dragging());

        // Double-click near the new boundary restores the initial size.
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(5, 10, 0, 240, MouseKind::Down(MouseButton::Left), 2)
            ),
            Some(SplitEvent::Reset)
        );
        assert_eq!(split.size(), 8);
        assert_eq!(split.layout(area).first.h, 8);

        // Horizontal overlay divider uses x_frac for the equivalent vertical
        // boundary hit/drag behavior.
        let h_area = Rect::new(0, 0, 30, 10);
        let mut hsplit = SplitState::horizontal(10).overlay_divider(true);
        assert_eq!(
            hsplit.handle_mouse(h_area, mouse_frac(9, 2, 240, 0, MouseKind::Move, 0)),
            None
        );
        assert!(hsplit.is_hovered());
        assert_eq!(
            hsplit.handle_mouse(h_area, mouse_frac(10, 2, 150, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!hsplit.is_hovered());
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(9, 2, 240, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(13, 2, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(hsplit.size(), 14);
    }

    #[test]
    fn overlay_divider_hit_tolerance_defaults_to_half_cell_and_is_configurable() {
        let area = Rect::new(0, 0, 30, 10);
        let mut split = SplitState::horizontal(10).overlay_divider(true);
        assert_eq!(split.overlay_hit_tolerance(), 0.5);

        // Boundary is x = 10. Both exactly -0.5 and +0.5 cells hit.
        assert_eq!(
            split.handle_mouse(area, mouse_frac(9, 2, 128, 0, MouseKind::Move, 0)),
            None
        );
        assert!(split.is_hovered());
        assert_eq!(
            split.handle_mouse(area, mouse_frac(10, 2, 128, 0, MouseKind::Move, 0)),
            None
        );
        assert!(split.is_hovered());

        // Just beyond half a cell on either side misses, keeping adjacent
        // panel content clickable.
        assert_eq!(
            split.handle_mouse(area, mouse_frac(9, 2, 127, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!split.is_hovered());
        assert_eq!(
            split.handle_mouse(area, mouse_frac(10, 2, 129, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!split.is_hovered());
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(10, 2, 200, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(!split.is_dragging());

        // Dragging can start from either edge of the default half-cell band.
        let mut plus = SplitState::horizontal(10).overlay_divider(true);
        assert_eq!(
            plus.handle_mouse(
                area,
                mouse_frac(10, 2, 128, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(plus.is_dragging());
        assert_eq!(
            plus.handle_mouse(
                area,
                mouse_frac(13, 2, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(plus.size(), 13);

        let mut minus = SplitState::horizontal(10).overlay_divider(true);
        assert_eq!(
            minus.handle_mouse(
                area,
                mouse_frac(9, 2, 128, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(minus.is_dragging());
        assert_eq!(
            minus.handle_mouse(
                area,
                mouse_frac(13, 2, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(minus.size(), 14);

        // The builder can still narrow the band to 1/4 cell.
        let mut custom = SplitState::horizontal(10)
            .overlay_divider(true)
            .overlay_divider_hit_tolerance(0.25);
        assert_eq!(custom.overlay_hit_tolerance(), 0.25);
        assert_eq!(
            custom.handle_mouse(area, mouse_frac(10, 2, 64, 0, MouseKind::Move, 0)),
            None
        );
        assert!(custom.is_hovered());
        assert_eq!(
            custom.handle_mouse(area, mouse_frac(10, 2, 65, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!custom.is_hovered());
        assert_eq!(
            custom.handle_mouse(area, mouse_frac(9, 2, 192, 0, MouseKind::Move, 0)),
            None
        );
        assert!(custom.is_hovered());
        assert_eq!(
            custom.handle_mouse(area, mouse_frac(9, 2, 191, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!custom.is_hovered());

        // Invalid tolerances become 0 (exact boundary only).
        for invalid in [-1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let sanitized = SplitState::horizontal(10)
                .overlay_divider(true)
                .overlay_divider_hit_tolerance(invalid);
            assert_eq!(sanitized.overlay_hit_tolerance(), 0.0);
        }
        let mut exact = SplitState::horizontal(10)
            .overlay_divider(true)
            .overlay_divider_hit_tolerance(0.0);
        assert_eq!(
            exact.handle_mouse(area, mouse_frac(10, 2, 0, 0, MouseKind::Move, 0)),
            None
        );
        assert!(exact.is_hovered());
        assert_eq!(
            exact.handle_mouse(area, mouse_frac(10, 2, 1, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!exact.is_hovered());
    }

    #[test]
    fn overlay_divider_orientation_defaults_and_low_priority_content_routing() {
        let v_area = Rect::new(0, 0, 20, 10);
        let mut vsplit = SplitState::vertical_end(4).overlay_divider(true);
        assert_eq!(vsplit.overlay_hit_tolerance(), 0.25);
        let vlayout = vsplit.layout(v_area);
        assert_eq!(vlayout.divider.y, 6);

        // Vertical split (horizontal divider): default ±1/4 cell up/down.
        assert!(vsplit.hit_divider_mouse(v_area, mouse_frac(5, 5, 0, 192, MouseKind::Move, 0)));
        assert!(vsplit.hit_divider_mouse(v_area, mouse_frac(5, 6, 0, 64, MouseKind::Move, 0)));
        assert!(!vsplit.hit_divider_mouse(v_area, mouse_frac(5, 5, 0, 191, MouseKind::Move, 0)));
        assert!(!vsplit.hit_divider_mouse(v_area, mouse_frac(5, 6, 0, 65, MouseKind::Move, 0)));

        // Horizontal split (vertical divider): default ±1/2 cell left/right.
        let h_area = Rect::new(0, 0, 30, 10);
        let mut hsplit = SplitState::horizontal(10).overlay_divider(true);
        assert_eq!(hsplit.overlay_hit_tolerance(), 0.5);

        // Clickable tabs in the second pane's first row share `divider.y`.
        // Content is offered the event first; the low-priority split path
        // ignores claimed events even inside its near-boundary band.
        let mut tabs = TabsState::new(["A", "B"]);
        let tabs_rect = Rect::new(1, vlayout.divider.y, 12, 1);
        let tab_event = mouse_frac(
            tabs_rect.x + 4,
            tabs_rect.y,
            64,
            16,
            MouseKind::Down(MouseButton::Left),
            1,
        );
        assert!(vsplit.hit_divider_mouse(v_area, tab_event));
        let claimed = tabs.hit(tabs_rect, tab_event.x, tab_event.y).is_some();
        assert!(claimed);
        assert!(tabs.handle_mouse(tabs_rect, tab_event));
        assert_eq!(tabs.selected(), 1);
        assert_eq!(
            vsplit.handle_mouse_low_priority(v_area, tab_event, claimed),
            None
        );
        assert!(!vsplit.is_dragging());
        assert!(!vsplit.is_hovered());

        // The claimed hover clears the divider hover state.
        let near_first_side = mouse_frac(5, 5, 0, 240, MouseKind::Move, 0);
        assert_eq!(vsplit.handle_mouse(v_area, near_first_side), None);
        assert!(vsplit.is_hovered());
        assert_eq!(
            vsplit.handle_mouse_low_priority(v_area, tab_event, true),
            None
        );
        assert!(!vsplit.is_hovered());
        assert!(!vsplit.is_dragging());

        // Gaps between clickable tabs are unclaimed and remain draggable for
        // the low-priority overlay divider on the shared boundary row.
        let gap_event = mouse_frac(
            tabs_rect.x + 3,
            tabs_rect.y,
            0,
            16,
            MouseKind::Down(MouseButton::Left),
            1,
        );
        assert!(tabs.hit(tabs_rect, gap_event.x, gap_event.y).is_none());
        assert!(!tabs.handle_mouse(tabs_rect, gap_event));
        assert_eq!(
            vsplit.handle_mouse_low_priority(v_area, gap_event, false),
            None
        );
        assert!(vsplit.is_dragging());
        assert_eq!(
            vsplit.handle_mouse_low_priority(
                v_area,
                mouse_frac(5, 6, 0, 16, MouseKind::Up(MouseButton::Left), 0),
                false
            ),
            None
        );
        assert!(!vsplit.is_dragging());

        // Unclaimed divider interaction still hover/drag/resets normally.
        assert_eq!(
            vsplit.handle_mouse_low_priority(v_area, near_first_side, false),
            None
        );
        assert!(vsplit.is_hovered());
        let press = mouse_frac(5, 5, 0, 240, MouseKind::Down(MouseButton::Left), 1);
        assert_eq!(vsplit.handle_mouse_low_priority(v_area, press, false), None);
        assert!(vsplit.is_dragging());
        let up = mouse_frac(5, 5, 0, 0, MouseKind::Up(MouseButton::Left), 0);
        assert_eq!(vsplit.handle_mouse_low_priority(v_area, up, true), None);
        assert!(!vsplit.is_dragging());

        // The same claimed-hit priority applies to the vertical divider's
        // second-pane first column.
        let h_event = mouse_frac(10, 2, 16, 0, MouseKind::Down(MouseButton::Left), 1);
        assert!(hsplit.hit_divider_mouse(h_area, h_event));
        assert_eq!(
            hsplit.handle_mouse_low_priority(h_area, h_event, true),
            None
        );
        assert!(!hsplit.is_dragging());
        assert!(!hsplit.is_hovered());
    }
}
