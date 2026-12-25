//! Reusable pixel-vector bar control.
//!
//! [`BarStyle`] draws a square, minimal bar primitive through [`View::vector`]:
//! a full-lane track rectangle plus one or more solid fill/thumb rectangles.
//! All geometry is expressed in **fractional cells**, so a progress fill or
//! scrollbar thumb moves and resizes smoothly at pixel resolution on the native
//! Direct2D window backend instead of snapping to whole character cells.
//!
//! One implementation covers three common uses:
//!
//! * **Progress meters** — [`BarStyle::draw_progress`] takes a `0..=1` ratio and
//!   [`BarStyle::draw_progress_value`] derives it from a `value` / `max` pair.
//! * **Scrollbars / drag thumbs** — [`BarStyle::draw_thumb`] takes an explicit
//!   fractional `start` and `len` in lane cells.
//! * **Multi-segment bars** — [`BarStyle::draw_segments`] draws any number of
//!   [`BarSegment`]s over the track (for example replay markers, phase
//!   coloring, or a fill plus a playhead segment).
//!
//! [`BarOrientation::Horizontal`] and [`BarOrientation::Vertical`] share the
//! same style and geometry code. [`BarStyle::inset`] shrinks the bar on the
//! cross axis (a thinner bar inside a one-cell lane), and
//! [`BarStyle::end_padding`] reserves space at both ends of the main axis.
//! There are no gradients, rounded corners or card chrome: a bar is always a
//! flat rectangular track with flat rectangular fills, matching
//! [`ScrollbarStyle`](crate::ScrollbarStyle).
//!
//! # Character-cell fallback
//!
//! Bars are **vector-only**. Applications that also want character-cell bars
//! can use the character-cell helpers (for example
//! `ScrollState::draw_scrollbar_chars` or the older
//! [`ProgressState`](crate::ProgressState) cell renderer). The default [`BarStyle`] colors match
//! [`ScrollbarStyle::default`](crate::ScrollbarStyle::default) track/thumb
//! fills; use [`BarStyle::from_styles`] to derive fills from foreground
//! [`Style`] values. Scrollbar-specific cell clearing and the optional outer
//! lane border live on [`ScrollbarStyle`](crate::ScrollbarStyle).
//!
//! ```
//! use canvat::{BarOrientation, BarStyle, Buffer, Fill, Color, Rect};
//!
//! let mut buf = Buffer::new(20, 4);
//! let style = BarStyle::new(
//!     Fill::new(Color::rgb(70, 86, 108)).alpha(0.65),
//!     Fill::new(Color::rgb(126, 176, 232)),
//! );
//! {
//!     let mut view = buf.view();
//!     // Half-filled horizontal progress meter.
//!     style.draw_progress(&mut view, Rect::new(0, 0, 20, 1), BarOrientation::Horizontal, 0.5);
//!     // Scrollbar-style thumb in a vertical lane.
//!     style.draw_thumb(&mut view, Rect::new(2, 1, 1, 3), BarOrientation::Vertical, 0.5, 1.5);
//! }
//! assert_eq!(buf.vectors().len(), 2);
//! ```

use crate::buffer::View;
use crate::color::Color;
use crate::rect::Rect;
use crate::style::{Mods, Style};
use crate::vector::Fill;

/// Orientation of a [`BarStyle`] lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarOrientation {
    /// Bar runs left to right; main axis is X, cross axis is Y.
    Horizontal,
    /// Bar runs top to bottom; main axis is Y, cross axis is X.
    Vertical,
}

impl BarOrientation {
    /// True for [`BarOrientation::Horizontal`].
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Horizontal)
    }

    /// True for [`BarOrientation::Vertical`].
    pub const fn is_vertical(self) -> bool {
        matches!(self, Self::Vertical)
    }

    const fn cross_len(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.h as f32,
            Self::Vertical => rect.w as f32,
        }
    }

    const fn main_len(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.w as f32,
            Self::Vertical => rect.h as f32,
        }
    }
}

/// One solid fill/thumb segment of a [`BarStyle`] lane.
///
/// `start` and `len` are measured in fractional character cells from the start
/// of the lane rectangle (left edge for horizontal bars, top edge for vertical
/// bars). Non-finite or out-of-range values are clamped into the lane's inner
/// span (after [`BarStyle::end_padding`]), and `len <= 0.0` draws nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarSegment {
    /// Segment start along the main axis, in fractional lane cells.
    pub start: f32,
    /// Segment length along the main axis, in fractional lane cells.
    pub len: f32,
    /// Segment fill.
    pub fill: Fill,
}

impl BarSegment {
    /// Create a bar segment with an explicit fractional start, length and fill.
    pub const fn new(start: f32, len: f32, fill: Fill) -> Self {
        Self { start, len, fill }
    }
}

/// Style and geometry for a pixel-vector bar drawn by [`BarStyle`].
///
/// Track and fill are plain rectangular vector fills (no gradients or rounded
/// corners), rendered via [`View::vector`]. Defaults match
/// [`ScrollbarStyle`](crate::ScrollbarStyle): a translucent blue-gray track and
/// an opaque light-blue fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarStyle {
    /// Track rectangle fill (spans the inner lane).
    pub track: Fill,
    /// Primary fill used by [`BarStyle::draw_progress`],
    /// [`BarStyle::draw_progress_value`] and [`BarStyle::draw_thumb`].
    pub fill: Fill,
    /// Symmetric inset on the cross axis, in cells (makes the bar thinner
    /// than its lane). Clamped to half the cross-axis lane size; non-finite or
    /// negative values are treated as `0.0`.
    pub inset: f32,
    /// Symmetric padding at both ends of the main axis, in cells. Clamped to
    /// half the main-axis lane size; non-finite or negative values are treated
    /// as `0.0`.
    pub end_padding: f32,
}

impl Default for BarStyle {
    fn default() -> Self {
        Self::new(
            Fill::new(Color::rgb(70, 86, 108)).alpha(0.65),
            Fill::new(Color::rgb(126, 176, 232)),
        )
    }
}

impl BarStyle {
    /// Create a bar style with explicit track and fill paints and no inset or
    /// end padding.
    pub const fn new(track: Fill, fill: Fill) -> Self {
        Self {
            track,
            fill,
            inset: 0.0,
            end_padding: 0.0,
        }
    }

    /// Set the symmetric cross-axis inset (in cells).
    pub const fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    /// Set the symmetric main-axis end padding (in cells).
    pub const fn end_padding(mut self, padding: f32) -> Self {
        self.end_padding = padding;
        self
    }

    /// Derive a bar style from foreground [`Style`] values, matching
    /// [`ScrollbarStyle::from_styles`](crate::ScrollbarStyle::from_styles).
    /// Explicit foreground colors are used directly; `Color::Reset` falls back
    /// to the default track/fill colors, `DIM` reduces opacity, and the track
    /// uses the default translucent opacity.
    pub fn from_styles(track: Style, fill: Style) -> Self {
        let default = Self::default();
        Self {
            track: fill_from_style(track, default.track, default.track.alpha),
            fill: fill_from_style(fill, default.fill, default.fill.alpha),
            inset: 0.0,
            end_padding: 0.0,
        }
    }

    /// Draw a bar over `rect` with the given orientation and explicit
    /// [`BarSegment`]s.
    ///
    /// The entire inner lane (after `inset` / `end_padding`) is painted with
    /// `track` when its alpha is positive, then each segment is painted in
    /// order with its own fill. Segment coordinates are fractional cells;
    /// non-finite values are sanitized and every segment is clamped to the
    /// inner lane so it can never draw outside `rect`'s vector layer.
    pub fn draw_segments(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        orientation: BarOrientation,
        segments: &[BarSegment],
    ) {
        if rect.is_empty() {
            return;
        }
        let Some(inner) = InnerLane::new(rect, orientation, self.inset, self.end_padding) else {
            return;
        };
        let track_visible = self.track.alpha > 0.0;
        let segment_visible = segments.iter().any(|segment| {
            segment.fill.alpha > 0.0 && segment.len.is_finite() && segment.len > 0.0
        });
        if !track_visible && !segment_visible {
            return;
        }
        let mut canvas = view.vector(rect);
        if self.track.alpha > 0.0 {
            fill_lane_rect(
                &mut canvas,
                orientation,
                inner.cross_pad,
                inner.main_pad,
                inner.cross_len,
                inner.main_len,
                self.track,
            );
        }
        for segment in segments {
            if segment.fill.alpha <= 0.0 {
                continue;
            }
            let len = if segment.len.is_finite() {
                segment.len.clamp(0.0, inner.main_len)
            } else {
                0.0
            };
            if len <= 0.0 {
                continue;
            }
            let start = if segment.start.is_finite() {
                segment.start
            } else {
                0.0
            };
            let start = start.clamp(inner.main_pad, inner.main_pad + (inner.main_len - len));
            fill_lane_rect(
                &mut canvas,
                orientation,
                inner.cross_pad,
                start,
                inner.cross_len,
                len,
                segment.fill,
            );
        }
    }

    /// Draw a progress bar in `rect` with a ratio clamped to `0.0..=1.0`.
    ///
    /// Non-finite ratios are treated as `0.0`. The fill spans `ratio` of the
    /// inner lane length from its start; a ratio of `0.0` draws only the track.
    /// Use [`BarStyle::draw_progress_value`] for a `value` / `max` pair.
    pub fn draw_progress(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        orientation: BarOrientation,
        ratio: f32,
    ) {
        let ratio = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let inner_len = InnerLane::new(rect, orientation, self.inset, self.end_padding)
            .map(|inner| inner.main_len)
            .unwrap_or(0.0);
        let segment = BarSegment::new(0.0, ratio * inner_len, self.fill);
        self.draw_segments(view, rect, orientation, &[segment]);
    }

    /// Draw a progress bar from a `value` in `0..=max`.
    ///
    /// Non-finite or non-positive `max` values and non-finite `value`s yield a
    /// `0.0` ratio, matching
    /// [`ProgressState`](crate::ProgressState) clamping semantics.
    pub fn draw_progress_value(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        orientation: BarOrientation,
        value: f64,
        max: f64,
    ) {
        self.draw_progress(view, rect, orientation, progress_ratio(value, max));
    }

    /// Draw a scrollbar-style thumb in `rect` with an explicit fractional
    /// `start` and `len` in lane cells.
    ///
    /// `start` is clamped so the thumb stays inside the inner lane, and `len`
    /// is clamped to the inner lane length; non-finite values are sanitized
    /// (`len` becomes `0.0`, `start` becomes `0.0`). `len <= 0.0` draws only
    /// the track. [`ScrollbarStyle::draw_vertical`](crate::ScrollbarStyle::draw_vertical)
    /// and
    /// [`ScrollbarStyle::draw_horizontal`](crate::ScrollbarStyle::draw_horizontal)
    /// use the same fractional geometry and add lane-cell clearing plus an
    /// optional outer border.
    pub fn draw_thumb(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        orientation: BarOrientation,
        start: f32,
        len: f32,
    ) {
        let segment = BarSegment::new(start, len, self.fill);
        self.draw_segments(view, rect, orientation, &[segment]);
    }
}

/// Convert a `value` in `0..=max` to a clamped `0.0..=1.0` bar ratio.
///
/// Non-finite `value` or `max` and `max <= 0.0` return `0.0`.
pub fn progress_ratio(value: f64, max: f64) -> f32 {
    if !value.is_finite() || !max.is_finite() || max <= 0.0 {
        return 0.0;
    }
    (value / max).clamp(0.0, 1.0) as f32
}

/// Emit a rectangle in lane coordinates (`cross_pos` / `main_pos` mapped to
/// viewbox X/Y according to `orientation`).
fn fill_lane_rect(
    canvas: &mut crate::vector::VectorCanvas<'_>,
    orientation: BarOrientation,
    cross_pos: f32,
    main_pos: f32,
    cross_len: f32,
    main_len: f32,
    fill: Fill,
) {
    match orientation {
        BarOrientation::Horizontal => {
            canvas.fill_rect(main_pos, cross_pos, main_len, cross_len, fill);
        }
        BarOrientation::Vertical => {
            canvas.fill_rect(cross_pos, main_pos, cross_len, main_len, fill);
        }
    }
}

fn fill_from_style(style: Style, fallback: Fill, default_alpha: f32) -> Fill {
    let color = if style.fg != Color::Reset {
        style.fg
    } else {
        fallback.color
    };
    let mut alpha = default_alpha.clamp(0.0, 1.0);
    if style.mods.contains(Mods::DIM) {
        alpha = (alpha * 0.72).clamp(0.0, 1.0);
    }
    Fill::new(color).alpha(alpha)
}

/// Sanitized inner lane geometry in viewbox coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
struct InnerLane {
    /// Cross-axis offset of the inner lane.
    cross_pad: f32,
    /// Main-axis offset of the inner lane.
    main_pad: f32,
    /// Inner cross-axis size.
    cross_len: f32,
    /// Inner main-axis size.
    main_len: f32,
}

impl InnerLane {
    fn new(rect: Rect, orientation: BarOrientation, inset: f32, end_padding: f32) -> Option<Self> {
        let main_len = orientation.main_len(rect);
        let cross_len = orientation.cross_len(rect);
        if main_len <= 0.0 || cross_len <= 0.0 {
            return None;
        }
        let inset = if inset.is_finite() && inset > 0.0 {
            inset
        } else {
            0.0
        };
        let padding = if end_padding.is_finite() && end_padding > 0.0 {
            end_padding
        } else {
            0.0
        };
        let cross_pad = inset.min(cross_len / 2.0);
        let main_pad = padding.min(main_len / 2.0);
        let inner_cross = cross_len - 2.0 * cross_pad;
        let inner_main = main_len - 2.0 * main_pad;
        if inner_cross <= 0.0 || inner_main <= 0.0 {
            return None;
        }
        Some(Self {
            cross_pad,
            main_pad,
            cross_len: inner_cross,
            main_len: inner_main,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::scrollbar::ScrollbarStyle;
    use crate::vector::{PathCmd, VectorOp};

    fn fill_rects(buf: &Buffer, layer: usize) -> Vec<(f32, f32, f32, f32, Fill)> {
        let layer = &buf.vectors()[layer];
        layer
            .ops
            .iter()
            .map(|op| match op {
                VectorOp::Fill { path, fill } => {
                    let pts: Vec<(f32, f32)> = path
                        .cmds
                        .iter()
                        .filter_map(|cmd| match *cmd {
                            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => Some((x, y)),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(pts.len(), 4, "fill_rect must emit a 4-point polygon");
                    let xs: Vec<f32> = pts.iter().map(|p| p.0).collect();
                    let ys: Vec<f32> = pts.iter().map(|p| p.1).collect();
                    let x0 = xs.iter().copied().fold(f32::INFINITY, f32::min);
                    let x1 = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    let y0 = ys.iter().copied().fold(f32::INFINITY, f32::min);
                    let y1 = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    (x0, y0, x1 - x0, y1 - y0, *fill)
                }
                other => panic!("unexpected vector op: {other:?}"),
            })
            .collect()
    }

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-4, "expected {a} ~= {b}");
    }

    #[test]
    fn horizontal_and_vertical_progress_fractional_geometry() {
        let track = Fill::new(Color::rgb(20, 30, 40));
        let fill = Fill::new(Color::rgb(200, 210, 220));
        let style = BarStyle::new(track, fill);
        let mut buf = Buffer::new(12, 8);
        {
            let mut view = buf.view();
            style.draw_progress(
                &mut view,
                Rect::new(1, 2, 10, 1),
                BarOrientation::Horizontal,
                0.375,
            );
            style.draw_progress(
                &mut view,
                Rect::new(4, 3, 1, 5),
                BarOrientation::Vertical,
                0.5,
            );
        }
        // Vector layers exist and no cell glyphs were used.
        assert_eq!(buf.vectors().len(), 2);
        assert_eq!(buf.vectors()[0].rect(), Rect::new(1, 2, 10, 1));
        assert_eq!(buf.vectors()[0].viewbox(), (10.0, 1.0));
        assert_eq!(buf.vectors()[1].rect(), Rect::new(4, 3, 1, 5));
        assert_eq!(buf.vectors()[1].viewbox(), (1.0, 5.0));
        assert_eq!(buf.cell(1, 2).ch, ' ');

        let h_ops = fill_rects(&buf, 0);
        assert_eq!(h_ops.len(), 2);
        assert_eq!(h_ops[0], (0.0, 0.0, 10.0, 1.0, track));
        approx(h_ops[1].0, 0.0);
        approx(h_ops[1].1, 0.0);
        approx(h_ops[1].2, 3.75);
        approx(h_ops[1].3, 1.0);
        assert_eq!(h_ops[1].4, fill);

        let v_ops = fill_rects(&buf, 1);
        assert_eq!(v_ops.len(), 2);
        assert_eq!(v_ops[0], (0.0, 0.0, 1.0, 5.0, track));
        approx(v_ops[1].0, 0.0);
        approx(v_ops[1].1, 0.0);
        approx(v_ops[1].2, 1.0);
        approx(v_ops[1].3, 2.5);
        assert_eq!(v_ops[1].4, fill);
    }

    #[test]
    fn progress_clamps_ratio_and_handles_non_finite_values() {
        let track = Fill::new(Color::rgb(1, 2, 3));
        let fill = Fill::new(Color::rgb(4, 5, 6));
        let style = BarStyle::new(track, fill);
        let mut buf = Buffer::new(6, 1);
        {
            let mut view = buf.view();
            style.draw_progress(
                &mut view,
                Rect::new(0, 0, 5, 1),
                BarOrientation::Horizontal,
                2.0,
            );
            style.draw_progress(
                &mut view,
                Rect::new(0, 1, 5, 1),
                BarOrientation::Horizontal,
                -1.0,
            );
            style.draw_progress(
                &mut view,
                Rect::new(0, 2, 5, 1),
                BarOrientation::Horizontal,
                f32::NAN,
            );
            style.draw_progress(
                &mut view,
                Rect::new(0, 3, 5, 1),
                BarOrientation::Horizontal,
                f32::INFINITY,
            );
            style.draw_progress_value(
                &mut view,
                Rect::new(0, 4, 5, 1),
                BarOrientation::Horizontal,
                2.0,
                8.0,
            );
        }
        // Above 1.0 clamps to full lane.
        let full = fill_rects(&buf, 0);
        assert_eq!(full.len(), 2);
        approx(full[1].2, 5.0);
        // Negative clamps to 0 -> track only.
        let neg = fill_rects(&buf, 1);
        assert_eq!(neg.len(), 1);
        // NaN and infinity clamp to 0 -> track only.
        assert_eq!(fill_rects(&buf, 2).len(), 1);
        assert_eq!(fill_rects(&buf, 3).len(), 1);
        // value / max = 0.25 of 5 cells.
        let value = fill_rects(&buf, 4);
        assert_eq!(value.len(), 2);
        approx(value[1].2, 1.25);

        // progress_ratio edge cases.
        approx(progress_ratio(5.0, 10.0), 0.5);
        approx(progress_ratio(-1.0, 10.0), 0.0);
        approx(progress_ratio(20.0, 10.0), 1.0);
        approx(progress_ratio(5.0, 0.0), 0.0);
        approx(progress_ratio(f64::NAN, 10.0), 0.0);
        approx(progress_ratio(5.0, f64::INFINITY), 0.0);
    }

    #[test]
    fn thumb_fractional_geometry_and_clamping() {
        let track = Fill::new(Color::rgb(10, 20, 30));
        let fill = Fill::new(Color::rgb(200, 100, 50));
        let style = BarStyle::new(track, fill);
        let mut buf = Buffer::new(10, 10);
        {
            let mut view = buf.view();
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 1, 8),
                BarOrientation::Vertical,
                2.25,
                2.5,
            );
            style.draw_thumb(
                &mut view,
                Rect::new(2, 3, 8, 1),
                BarOrientation::Horizontal,
                4.0,
                4.5,
            );
            // Start past the end is clamped so the thumb ends at the lane end.
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 1, 4),
                BarOrientation::Vertical,
                99.0,
                1.5,
            );
            // Oversized thumb is clamped to the lane.
            style.draw_thumb(
                &mut view,
                Rect::new(2, 5, 5, 1),
                BarOrientation::Horizontal,
                1.0,
                99.0,
            );
            // Non-finite start/len and zero/negative len.
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 1, 3),
                BarOrientation::Vertical,
                f32::NAN,
                1.0,
            );
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 1, 3),
                BarOrientation::Vertical,
                0.0,
                f32::NAN,
            );
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 1, 3),
                BarOrientation::Vertical,
                0.0,
                0.0,
            );
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 1, 3),
                BarOrientation::Vertical,
                0.0,
                -2.0,
            );
        }

        let v = fill_rects(&buf, 0);
        assert_eq!(v.len(), 2);
        approx(v[1].0, 0.0);
        approx(v[1].1, 2.25);
        approx(v[1].2, 1.0);
        approx(v[1].3, 2.5);

        let h = fill_rects(&buf, 1);
        assert_eq!(h.len(), 2);
        // Start 4.0 + length 4.5 exceeds the 8-cell lane, so start clamps to 3.5.
        approx(h[1].0, 3.5);
        approx(h[1].1, 0.0);
        approx(h[1].2, 4.5);
        approx(h[1].3, 1.0);

        let clamped_start = fill_rects(&buf, 2);
        assert_eq!(clamped_start.len(), 2);
        approx(clamped_start[1].1, 2.5);
        approx(clamped_start[1].3, 1.5);

        let clamped_len = fill_rects(&buf, 3);
        assert_eq!(clamped_len.len(), 2);
        approx(clamped_len[1].0, 0.0);
        approx(clamped_len[1].2, 5.0);

        // NaN start sanitizes to 0.
        let nan_start = fill_rects(&buf, 4);
        assert_eq!(nan_start.len(), 2);
        approx(nan_start[1].1, 0.0);
        // NaN/zero/negative len -> track only.
        assert_eq!(fill_rects(&buf, 5).len(), 1);
        assert_eq!(fill_rects(&buf, 6).len(), 1);
        assert_eq!(fill_rects(&buf, 7).len(), 1);
    }

    #[test]
    fn inset_and_end_padding_confine_track_and_segments() {
        let track = Fill::new(Color::rgb(1, 1, 1));
        let fill = Fill::new(Color::rgb(2, 2, 2));
        let style = BarStyle::new(track, fill).inset(0.25).end_padding(0.5);
        let mut buf = Buffer::new(10, 10);
        {
            let mut view = buf.view();
            style.draw_progress(
                &mut view,
                Rect::new(0, 0, 8, 2),
                BarOrientation::Horizontal,
                0.5,
            );
            style.draw_thumb(
                &mut view,
                Rect::new(2, 2, 2, 8),
                BarOrientation::Vertical,
                0.0,
                99.0,
            );
        }
        // Horizontal inner lane: x in [0.5, 7.5] (len 7), y in [0.25, 1.75] (len 1.5).
        let h = fill_rects(&buf, 0);
        assert_eq!(h.len(), 2);
        approx(h[0].0, 0.5);
        approx(h[0].1, 0.25);
        approx(h[0].2, 7.0);
        approx(h[0].3, 1.5);
        approx(h[1].0, 0.5);
        approx(h[1].1, 0.25);
        approx(h[1].2, 3.5);
        approx(h[1].3, 1.5);

        // Vertical inner lane: x in [2.25, 3.75] (len 1.5), y in [2.5, 9.5] (len 7).
        let v = fill_rects(&buf, 1);
        assert_eq!(v.len(), 2);
        approx(v[0].0, 0.25);
        approx(v[0].1, 0.5);
        approx(v[0].2, 1.5);
        approx(v[0].3, 7.0);
        approx(v[1].0, 0.25);
        approx(v[1].1, 0.5);
        approx(v[1].2, 1.5);
        approx(v[1].3, 7.0);
    }

    #[test]
    fn extreme_inset_or_padding_draws_nothing() {
        let style = BarStyle::default();
        let mut buf = Buffer::new(4, 4);
        {
            let mut view = buf.view();
            style.inset(10.0).draw_progress(
                &mut view,
                Rect::new(0, 0, 4, 1),
                BarOrientation::Horizontal,
                0.5,
            );
            style
                .inset(f32::NAN)
                .end_padding(f32::INFINITY)
                .draw_progress(
                    &mut view,
                    Rect::new(0, 0, 4, 1),
                    BarOrientation::Horizontal,
                    0.5,
                );
        }
        // inset 10 on a 1-cell-high horizontal lane collapses the inner lane;
        // NaN/Infinity are sanitized to 0 and still draw.
        assert_eq!(buf.vectors().len(), 1);
        let ops = fill_rects(&buf, 0);
        assert_eq!(ops.len(), 2);
        approx(ops[0].0, 0.0);
        approx(ops[0].2, 4.0);
        approx(ops[1].2, 2.0);
    }

    #[test]
    fn multiple_segments_are_drawn_in_order_within_bounds() {
        let track_fill = Fill::new(Color::rgb(10, 10, 10));
        let a = Fill::new(Color::rgb(200, 0, 0));
        let b = Fill::new(Color::rgb(0, 200, 0));
        let c = Fill::new(Color::rgb(0, 0, 200));
        let style = BarStyle::new(track_fill, a);
        let mut buf = Buffer::new(12, 2);
        {
            let mut view = buf.view();
            style.draw_segments(
                &mut view,
                Rect::new(1, 0, 10, 1),
                BarOrientation::Horizontal,
                &[
                    BarSegment::new(0.0, 2.25, a),
                    BarSegment::new(5.5, 2.0, b),
                    // Starts beyond the end; clamped to the lane end.
                    BarSegment::new(20.0, 1.0, c),
                    // Empty/negative/non-finite segments are skipped.
                    BarSegment::new(1.0, 0.0, c),
                    BarSegment::new(1.0, -3.0, c),
                    BarSegment::new(1.0, f32::NAN, c),
                    BarSegment::new(f32::NAN, 1.0, Fill::new(Color::rgb(9, 9, 9)).alpha(0.0)),
                ],
            );
        }
        let ops = fill_rects(&buf, 0);
        // Track + 3 non-empty segments (the invisible alpha=0 segment is skipped).
        assert_eq!(ops.len(), 4);
        assert_eq!(ops[0].4, track_fill);
        approx(ops[1].0, 0.0);
        approx(ops[1].2, 2.25);
        assert_eq!(ops[1].4, a);
        approx(ops[2].0, 5.5);
        approx(ops[2].2, 2.0);
        assert_eq!(ops[2].4, b);
        approx(ops[3].0, 9.0);
        approx(ops[3].2, 1.0);
        assert_eq!(ops[3].4, c);
        for (x, y, w, h, _) in &ops {
            assert!(*x >= 0.0 && *y >= 0.0 && x + w <= 10.0001 && y + h <= 1.0001);
        }
    }

    #[test]
    fn empty_rects_and_zero_alpha_skip_drawing() {
        let style = BarStyle::default();
        let mut buf = Buffer::new(4, 4);
        {
            let mut view = buf.view();
            style.draw_progress(
                &mut view,
                Rect::new(0, 0, 0, 2),
                BarOrientation::Horizontal,
                0.5,
            );
            style.draw_progress(
                &mut view,
                Rect::new(0, 0, 2, 0),
                BarOrientation::Vertical,
                0.5,
            );
            style.draw_thumb(
                &mut view,
                Rect::new(0, 0, 0, 0),
                BarOrientation::Vertical,
                0.0,
                1.0,
            );
            let invisible = BarStyle::new(
                Fill::new(Color::rgb(1, 2, 3)).alpha(0.0),
                Fill::new(Color::rgb(4, 5, 6)).alpha(0.0),
            );
            invisible.draw_progress(
                &mut view,
                Rect::new(0, 0, 4, 1),
                BarOrientation::Horizontal,
                0.5,
            );
        }
        assert!(buf.vectors().is_empty());
    }

    #[test]
    fn default_matches_scrollbar_default_and_from_styles_matches() {
        let default = BarStyle::default();
        let scrollbar = ScrollbarStyle::default();
        assert_eq!(default.track, scrollbar.track);
        assert_eq!(default.fill, scrollbar.thumb);
        assert_eq!(default.inset, 0.0);
        assert_eq!(default.end_padding, 0.0);

        let derived = BarStyle::from_styles(Style::new(), Style::new().bold());
        assert_eq!(derived.track, default.track);
        assert_eq!(derived.fill, default.fill);

        let custom = BarStyle::from_styles(
            Style::new().fg(Color::rgb(10, 20, 30)).dim(),
            Style::new().fg(Color::rgb(40, 50, 60)),
        );
        assert_eq!(custom.track.color, Color::rgb(10, 20, 30));
        assert!(custom.track.alpha < default.track.alpha);
        assert_eq!(custom.fill.color, Color::rgb(40, 50, 60));
        assert_eq!(custom.fill.alpha, default.fill.alpha);
    }

    #[test]
    fn orientation_helpers() {
        assert!(BarOrientation::Horizontal.is_horizontal());
        assert!(!BarOrientation::Horizontal.is_vertical());
        assert!(BarOrientation::Vertical.is_vertical());
        assert!(!BarOrientation::Vertical.is_horizontal());
    }
}
