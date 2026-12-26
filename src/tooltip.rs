//! Hover-delayed tooltip state integrated with [`LayerStack`].
//!
//! The application reports the currently hovered hotspot with
//! [`TooltipState::hover`] (or clears it with [`TooltipState::clear`]), calls
//! [`TooltipState::sync`] after input/tick updates, and draws the visible
//! tooltip using [`TooltipState::render`]. Tooltip placement, edge
//! flipping/clamping and outside-click/Esc dismissal are handled by
//! [`OverlaySpec::tooltip`] / [`OverlayPolicy::tooltip`].
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, LayerStack, Rect, TooltipState, TooltipStyle};
//!
//! let bounds = Rect::new(0, 0, 40, 10);
//! let mut stack = LayerStack::<()>::new();
//! let mut tip = TooltipState::new().delay_ticks(2).max_width(14);
//! assert!(tip.hover(1, Rect::new(2, 2, 4, 1), "A helpful tooltip", 10));
//! assert!(!tip.sync(11, bounds, &mut stack)); // still inside the delay
//! assert!(tip.sync(12, bounds, &mut stack)); // now visible
//! assert!(tip.is_visible());
//! assert!(tip.layer().and_then(|id| stack.get(id)).is_some());
//!
//! let mut buf = Buffer::new(40, 10);
//! let mut view = buf.view();
//! tip.render(&mut view, &TooltipStyle::default());
//!
//! assert!(tip.clear());
//! assert!(tip.sync(13, bounds, &mut stack));
//! assert!(!tip.is_visible());
//! ```

use crate::buffer::{View, text_width};
use crate::lines::Line;
use crate::overlay::{
    LayerId, LayerStack, OverlayKind, OverlayPolicy, OverlaySpec, PopupPlacement,
};
use crate::rect::Rect;
use crate::style::{Mods, Style};
use crate::text::{WrapOptions, wrap_text_with};

/// Text/background/border style for [`TooltipState::render`].
///
/// Tooltip text is drawn in normal weight: any [`Mods::BOLD`] flag in
/// [`TooltipStyle::text`] is removed by [`TooltipState::render`]. The outer
/// frame is drawn as a boundary rule with [`TooltipStyle::border`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipStyle {
    /// Background fill for the tooltip rectangle.
    pub background: Style,
    /// Text style (bold is stripped; other modifiers are kept).
    pub text: Style,
    /// Boundary rule around the tooltip rectangle.
    pub border: Line,
}

impl Default for TooltipStyle {
    fn default() -> Self {
        Self {
            background: Style::new(),
            text: Style::new(),
            border: Line::thin(crate::color::Color::Reset),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Hover {
    target: u64,
    anchor: Rect,
    text: String,
    since: u64,
}

/// Hover-delay, wrapping and overlay state for a single tooltip.
///
/// The state is target-identified (`u64` opaque id supplied by the caller):
/// moving within the same target keeps the hover delay running, switching to
/// another target restarts it, and clearing/dismissing hides the tooltip.
/// Visible tooltips open an overlay layer with
/// [`OverlayKind::Tooltip`] and [`OverlayPolicy::tooltip`] so edge
/// flipping/clamping, outside clicks, `Esc`, resize and blur handling follow
/// the normal [`LayerStack`] rules. If the layer is closed externally (for
/// example by an outside click), the next [`TooltipState::sync`] also clears
/// the hover target so the tooltip does not immediately reopen.
#[derive(Clone, Debug)]
pub struct TooltipState {
    delay_ticks: u64,
    max_width: u16,
    max_lines: u16,
    gap: u16,
    placement: PopupPlacement,
    hover: Option<Hover>,
    layer: Option<LayerId>,
    lines: Vec<String>,
    rect: Rect,
    shown_target: Option<u64>,
}

impl Default for TooltipState {
    fn default() -> Self {
        Self::new()
    }
}

impl TooltipState {
    /// Create a tooltip state with a 5-tick hover delay, 40-cell maximum
    /// width, 6-line maximum, 1-cell gap and placement below the anchor.
    pub fn new() -> Self {
        Self {
            delay_ticks: 5,
            max_width: 40,
            max_lines: 6,
            gap: 1,
            placement: PopupPlacement::Below,
            hover: None,
            layer: None,
            lines: Vec::new(),
            rect: Rect::default(),
            shown_target: None,
        }
    }

    /// Set the hover delay in ticks before the tooltip appears (`0` shows on
    /// the next [`TooltipState::sync`]).
    pub const fn delay_ticks(mut self, ticks: u64) -> Self {
        self.delay_ticks = ticks;
        self
    }

    /// Set the maximum tooltip text width in cells (wrapping wraps to this
    /// width, further clamped to the window width).
    pub const fn max_width(mut self, width: u16) -> Self {
        self.max_width = if width == 0 { 1 } else { width };
        self
    }

    /// Set the maximum number of wrapped text lines (`…` marks truncation).
    pub const fn max_lines(mut self, lines: u16) -> Self {
        self.max_lines = if lines == 0 { 1 } else { lines };
        self
    }

    /// Set the gap between the anchor rectangle and the tooltip in cells.
    pub const fn gap(mut self, gap: u16) -> Self {
        self.gap = gap;
        self
    }

    /// Set the preferred placement relative to the anchor.
    pub const fn placement(mut self, placement: PopupPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// Report that the pointer is hovering `target` with its `anchor`
    /// rectangle and tooltip `text` at `ticks`.
    ///
    /// Repeating the same target keeps the original hover start time so
    /// pointer motion inside a hotspot does not restart the delay; a different
    /// target restarts it. Returns `true` if the tracked hover state changed.
    pub fn hover(
        &mut self,
        target: u64,
        anchor: Rect,
        text: impl Into<String>,
        ticks: u64,
    ) -> bool {
        let text = text.into();
        match &mut self.hover {
            Some(current) if current.target == target => {
                let mut changed = false;
                if current.anchor != anchor {
                    current.anchor = anchor;
                    changed = true;
                }
                if current.text != text {
                    current.text = text;
                    changed = true;
                }
                changed
            }
            _ => {
                let had_layer = self.layer.is_some();
                self.hover = Some(Hover {
                    target,
                    anchor,
                    text,
                    since: ticks,
                });
                let _ = had_layer;
                true
            }
        }
    }

    /// Clear the hover target because the pointer left the hotspot or an
    /// interaction (click, scroll, `Esc`, blur) should dismiss the tooltip.
    /// The layer itself is closed by the next [`TooltipState::sync`]. Returns
    /// `true` if a hover target or visible tooltip existed.
    pub fn clear(&mut self) -> bool {
        self.hover.take().is_some() || self.layer.is_some()
    }

    /// Current hover target id (pending or shown), if any.
    pub fn target(&self) -> Option<u64> {
        self.hover.as_ref().map(|h| h.target)
    }

    /// Whether the tooltip layer is currently shown.
    pub const fn is_visible(&self) -> bool {
        self.layer.is_some()
    }

    /// Current tooltip layer id, if shown.
    pub const fn layer(&self) -> Option<LayerId> {
        self.layer
    }

    /// Wrapped lines of the shown tooltip.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Resolved screen rectangle of the shown tooltip, if visible.
    pub const fn rect(&self) -> Option<Rect> {
        if self.layer.is_some() && self.shown_target.is_some() {
            Some(self.rect)
        } else {
            None
        }
    }

    fn wrapped_lines(&self, text: &str, bounds: Rect) -> Vec<String> {
        let width = self.max_width.max(1).min(bounds.w.max(1));
        let max_lines = self.max_lines.max(1).min(bounds.h.max(1));
        let options = WrapOptions::new().max_lines(max_lines).ellipsis("…");
        wrap_text_with(text, width, options)
    }

    /// Synchronize the tooltip's overlay layer with the current hover/tick
    /// state and window `bounds`. Opens, updates or closes the layer as
    /// needed. Returns `true` when the layer was opened, closed or changed
    /// geometry/content (the caller should repaint).
    pub fn sync<F>(&mut self, ticks: u64, bounds: Rect, stack: &mut LayerStack<F>) -> bool {
        // If the layer was dismissed externally (outside click, Esc, resize,
        // blur via LayerStack policies), drop the hover target as well.
        if let Some(id) = self.layer
            && stack.get(id).is_none()
        {
            self.layer = None;
            self.hover = None;
            self.shown_target = None;
            self.lines.clear();
            return true;
        }

        let close_layer = |layer: &mut Option<LayerId>,
                           lines: &mut Vec<String>,
                           shown: &mut Option<u64>,
                           stack: &mut LayerStack<F>|
         -> bool {
            if let Some(id) = layer.take() {
                let _ = stack.close(id);
                lines.clear();
                *shown = None;
                true
            } else {
                false
            }
        };

        let Some(hover) = self.hover.clone() else {
            return close_layer(
                &mut self.layer,
                &mut self.lines,
                &mut self.shown_target,
                stack,
            );
        };
        let due = ticks.saturating_sub(hover.since) >= self.delay_ticks;
        if !due {
            return close_layer(
                &mut self.layer,
                &mut self.lines,
                &mut self.shown_target,
                stack,
            );
        }
        if hover.text.is_empty() || bounds.is_empty() {
            return close_layer(
                &mut self.layer,
                &mut self.lines,
                &mut self.shown_target,
                stack,
            );
        }

        let lines = self.wrapped_lines(&hover.text, bounds);
        if lines.is_empty() {
            return close_layer(
                &mut self.layer,
                &mut self.lines,
                &mut self.shown_target,
                stack,
            );
        }
        let text_w = lines
            .iter()
            .map(|line| text_width(line))
            .max()
            .unwrap_or(0)
            .max(1);
        let size = (
            text_w.min(self.max_width.max(1)).min(bounds.w),
            (lines.len().min(u16::MAX as usize) as u16).min(bounds.h),
        );
        if size.0 == 0 || size.1 == 0 {
            return close_layer(
                &mut self.layer,
                &mut self.lines,
                &mut self.shown_target,
                stack,
            );
        }

        let mut changed = false;
        if let Some(id) = self.layer {
            if let Some(layer) = stack.get_mut(id) {
                let new_rect = crate::overlay::place_overlay(
                    hover.anchor,
                    size,
                    bounds,
                    self.placement,
                    self.gap,
                );
                let geometry_changed = layer.rect != new_rect
                    || layer.anchor != hover.anchor
                    || layer.placement != self.placement
                    || layer.gap != self.gap;
                let content_changed = self.lines != lines
                    || self.shown_target != Some(hover.target)
                    || self.rect != new_rect;
                if geometry_changed {
                    layer.rect = new_rect;
                    layer.anchor = hover.anchor;
                    layer.placement = self.placement;
                    layer.gap = self.gap;
                    layer.kind = OverlayKind::Tooltip;
                    layer.policy = OverlayPolicy::tooltip();
                }
                changed = geometry_changed || content_changed;
                self.rect = new_rect;
            }
            self.lines = lines;
            self.shown_target = Some(hover.target);
        } else {
            let spec = OverlaySpec::tooltip(hover.anchor, size, self.placement).gap(self.gap);
            let id = stack.open(bounds, spec, None);
            self.rect = stack
                .get(id)
                .map(|layer| layer.rect)
                .unwrap_or(Rect::new(0, 0, 0, 0));
            self.layer = Some(id);
            self.lines = lines;
            self.shown_target = Some(hover.target);
            changed = true;
        }
        changed
    }

    /// Draw the visible tooltip background and wrapped lines with `style`.
    pub fn render(&self, view: &mut View<'_>, style: &TooltipStyle) {
        let Some(rect) = self.rect() else {
            return;
        };
        if rect.is_empty() {
            return;
        }
        view.fill_char(rect, ' ', style.background);
        view.outline(rect, style.border);
        let text_style = Style {
            mods: style.text.mods.without(Mods::BOLD),
            ..style.text
        };
        for (i, line) in self.lines.iter().enumerate() {
            let y = rect.y.saturating_add(i as u16);
            if y >= rect.bottom() {
                break;
            }
            view.print_clipped(rect.x, y, rect.w, line, text_style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{OverlayPolicy, OverlayRoute};

    #[test]
    fn tooltip_delays_wraps_clamps_and_dismisses() {
        let bounds = Rect::new(0, 0, 24, 8);
        let mut stack: LayerStack<()> = LayerStack::new();
        let mut tip = TooltipState::new()
            .delay_ticks(3)
            .max_width(12)
            .max_lines(4)
            .gap(1);
        let anchor = Rect::new(20, 6, 4, 1);

        assert!(tip.hover(1, anchor, "A fairly long tooltip text", 10));
        // Same target within delay doesn't reset the timer.
        assert!(!tip.hover(1, anchor, "A fairly long tooltip text", 11));
        assert!(!tip.sync(12, bounds, &mut stack));
        assert!(!tip.is_visible());

        // Due at 13: opens a tooltip layer, flips above the anchor near the
        // bottom edge, wraps and clamps inside bounds.
        assert!(tip.sync(13, bounds, &mut stack));
        assert!(tip.is_visible());
        let rect = tip.rect().unwrap();
        assert!(rect.right() <= bounds.right());
        assert!(rect.bottom() <= bounds.bottom());
        assert!(rect.y < anchor.y || rect.y + rect.h <= anchor.y);
        assert!(rect.w <= 12);
        assert!(tip.lines().len() >= 2);
        assert!(tip.lines().len() <= 4);
        assert_eq!(
            tip.lines().iter().map(|l| text_width(l)).max(),
            Some(rect.w)
        );
        let layer = stack.get(tip.layer().unwrap()).unwrap();
        assert_eq!(layer.kind, OverlayKind::Tooltip);
        assert_eq!(layer.policy, OverlayPolicy::tooltip());

        // Rendering fills background, draws the border rule and prints wrapped
        // lines in normal weight even if the supplied text style is bold.
        let border = Line::thin(crate::color::Color::rgb(255, 200, 87));
        let style = TooltipStyle {
            background: Style::new(),
            text: Style::new().bold(),
            border,
        };
        let mut buf = crate::buffer::Buffer::new(24, 8);
        {
            let mut view = buf.view();
            tip.render(&mut view, &style);
        }
        assert_ne!(buf.cell(rect.x, rect.y).ch, ' ');
        assert_eq!(buf.horizontal_rule(rect.x, rect.y), Some(border));
        assert_eq!(buf.vertical_rule(rect.x, rect.y), Some(border));
        assert_eq!(buf.horizontal_rule(rect.x, rect.bottom()), Some(border));
        assert!(!buf.cell(rect.x, rect.y).style.mods.contains(Mods::BOLD));

        // Switching targets resets the delay and closes the previous layer.
        assert!(tip.hover(2, Rect::new(1, 1, 4, 1), "Second", 20));
        assert!(tip.sync(21, bounds, &mut stack));
        assert!(!tip.is_visible());
        assert!(stack.is_empty());

        // Show the second tooltip when the delay has elapsed.
        assert!(tip.sync(25, bounds, &mut stack));
        assert!(tip.is_visible());
        assert_eq!(tip.target(), Some(2));
        assert_eq!(tip.lines().len(), 1);
        assert_eq!(tip.lines()[0], "Second");
        // Keep the same state across repeated syncs.
        assert!(!tip.sync(25, bounds, &mut stack));

        // Clear closes the layer on the next sync.
        assert!(tip.clear());
        assert!(tip.sync(25, bounds, &mut stack));
        assert!(!tip.is_visible());
        assert!(stack.is_empty());
    }

    #[test]
    fn external_layer_close_clears_hover() {
        let bounds = Rect::new(0, 0, 30, 10);
        let mut stack: LayerStack<()> = LayerStack::new();
        let mut tip = TooltipState::new().delay_ticks(0).max_width(20);
        tip.hover(7, Rect::new(1, 1, 3, 1), "Hint", 0);
        assert!(tip.sync(0, bounds, &mut stack));
        assert!(tip.is_visible());
        assert!(tip.rect().is_some());

        // Simulate a click outside the tooltip routed through the layer stack.
        let outside = crate::app::MouseEvent {
            x: 0,
            y: 0,
            x_frac: 0,
            y_frac: 0,
            kind: crate::app::MouseKind::Down(crate::app::MouseButton::Left),
            clicks: 1,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        };
        assert!(matches!(
            stack.route_mouse(outside),
            OverlayRoute::ClosedPassThrough(_)
        ));
        assert!(tip.sync(1, bounds, &mut stack));
        assert!(!tip.is_visible());
        assert_eq!(tip.target(), None);
        assert!(tip.rect().is_none());
        // Does not immediately reopen even though ticks are past the delay.
        assert!(!tip.sync(100, bounds, &mut stack));
        assert!(!tip.is_visible());
    }
}
