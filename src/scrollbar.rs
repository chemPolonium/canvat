//! Pixel-vector scrollbar helpers.
//!
//! [`ScrollbarStyle`] draws traditional rectangular scrollbars: the whole
//! scrollbar lane is a full rectangle and the thumb is a rectangle whose
//! length is exactly proportional to the viewport/content ratio. Shapes are
//! rendered as real vector rectangles through [`View::vector`], rather than
//! approximating them with cell glyphs such as `│`/`─`/`█`. The native Direct2D
//! window backend renders them at pixel resolution (with fractional-cell thumb
//! positions and sizes so the thumb glides smoothly rather than snapping to
//! whole cells); applications that want character-cell scrollbars can call
//! the `*_chars` helpers on [`ScrollState`](crate::ScrollState),
//! [`ListState`](crate::ListState), [`ScrollAreaState`](crate::ScrollAreaState)
//! and [`TableState`](crate::TableState).
//!
//! [`ScrollbarStyle`] carries track/thumb [`Fill`]s plus an optional outer
//! lane border [`Fill`] (`border: Option<Fill>`; use [`ScrollbarStyle::with_border`]).
//! `draw_vertical` / `draw_horizontal` clear the lane cells to the track color,
//! fill the track and fractional thumb, and stroke the outer lane rectangle
//! with the optional border in the same vector layer. Themes expose a ready
//! [`Theme::scrollbar_style`](crate::Theme::scrollbar_style) /
//! [`ThemePalette::scrollbar_style`](crate::ThemePalette::scrollbar_style)
//! (opaque page-background track, faint 40%-opaque muted/dim thumb,
//! theme-border outline).
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Rect, ScrollState, Theme};
//!
//! let theme = Theme::roxy();
//! let style = theme.scrollbar_style(); // opaque track, faint 40% thumb, border
//!
//! let mut scroll = ScrollState::with_len(40);
//! scroll.set_viewport(4);
//! scroll.scroll_to(10);
//!
//! let mut buf = Buffer::new(8, 4);
//! {
//!     let mut view = buf.view();
//!     scroll.draw_scrollbar(&mut view, Rect::new(7, 0, 1, 4), &style);
//! }
//! assert_eq!(buf.vectors().len(), 1);
//! ```

use crate::bar::{BarOrientation, BarStyle};
use crate::buffer::View;
use crate::rect::Rect;
use crate::style::Style;
use crate::vector::{Fill, Stroke};

/// Style for pixel-vector scrollbars drawn by [`ScrollbarStyle`].
///
/// The scrollbar track fills the whole lane rectangle and the thumb is a plain
/// rectangle spanning the same lane width/height; both are traditional square
/// bars (no rounded corners or inset slim track). The thumb length relative to
/// the track is computed by the scroll state as `viewport / content` (or
/// `rows / total_rows` for lists/tables).
///
/// Drawing delegates to [`BarStyle`] / [`BarOrientation`]; use [`BarStyle`]
/// directly for progress meters, multi-segment bars, or slim tracks with
/// `inset` / `end_padding`.
///
/// # Example
///
/// ```
/// use canvat::{Buffer, Fill, Rect, ScrollbarStyle, Theme, Color};
///
/// // Themed style: opaque page-background track, faint 40% thumb, theme border.
/// let style = Theme::roxy().scrollbar_style();
/// assert_eq!(style.thumb.alpha, 0.40);
/// assert!(style.border.is_some());
///
/// // Or build a custom style (no border by default; add one with `with_border`).
/// let custom = ScrollbarStyle::new(
///     Fill::new(Color::hex(0xF4F6FB)),
///     Fill::new(Color::hex(0x5D6BA8)).alpha(0.40),
/// )
/// .with_border(Fill::new(Color::hex(0xB9C3D6)));
///
/// let mut buf = Buffer::new(10, 4);
/// let mut view = buf.view();
/// style.draw_vertical(&mut view, Rect::new(9, 0, 1, 4), 0.5, 2.0);
/// custom.draw_horizontal(&mut view, Rect::new(0, 3, 9, 1), 1.0, 4.0);
/// assert_eq!(buf.vectors().len(), 2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarStyle {
    /// Track rectangle fill (normally the theme page background).
    pub track: Fill,
    /// Thumb rectangle fill (normally the previous readable scrollbar track
    /// color at 40% opacity: muted in Orange/Roxy, dim in dark).
    pub thumb: Fill,
    /// Optional outline fill stroked around the outer lane rectangle. The
    /// stroke uses this fill's color/alpha at 1 device-pixel width and is
    /// purely visual (never changes hit/drag geometry).
    pub border: Option<Fill>,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        let bar = BarStyle::default();
        Self {
            track: bar.track,
            thumb: bar.fill,
            border: None,
        }
    }
}

impl ScrollbarStyle {
    /// Create a scrollbar style with explicit track and thumb fills and no
    /// lane border.
    pub const fn new(track: Fill, thumb: Fill) -> Self {
        Self {
            track,
            thumb,
            border: None,
        }
    }

    /// Create a scrollbar style with explicit track, thumb and lane border.
    pub const fn bordered(track: Fill, thumb: Fill, border: Fill) -> Self {
        Self {
            track,
            thumb,
            border: Some(border),
        }
    }

    /// Set the optional outer lane border fill.
    pub const fn with_border(mut self, border: Fill) -> Self {
        self.border = Some(border);
        self
    }

    /// Remove the outer lane border.
    pub const fn without_border(mut self) -> Self {
        self.border = None;
        self
    }

    /// Derive a vector scrollbar style from foreground [`Style`] values (the
    /// same `track` / `thumb` styles accepted by the character fallback
    /// helpers). Explicit foreground colors are used directly; `Color::Reset`
    /// falls back to the default vector track/thumb colors, `DIM` reduces
    /// opacity, and the track uses the default translucent opacity. The
    /// returned style has no border; use [`ScrollbarStyle::with_border`] or
    /// [`ScrollbarStyle::bordered`] when an outline is wanted.
    pub fn from_styles(track: Style, thumb: Style) -> Self {
        let bar = BarStyle::from_styles(track, thumb);
        Self {
            track: bar.track,
            thumb: bar.fill,
            border: None,
        }
    }

    /// Convert this scrollbar style to the underlying [`BarStyle`] (no inset
    /// or end padding; the optional border is dropped because `BarStyle` has
    /// no lane outline).
    pub const fn bar_style(&self) -> BarStyle {
        BarStyle::new(self.track, self.thumb)
    }

    /// Character-cell fallback track style (`│`, colored with the thumb ink on
    /// the track background).
    pub const fn char_track_style(&self) -> Style {
        Style::new().fg(self.thumb.color).bg(self.track.color)
    }

    /// Character-cell fallback thumb style (`█`, colored with the thumb ink on
    /// the track background).
    pub const fn char_thumb_style(&self) -> Style {
        Style::new()
            .fg(self.thumb.color)
            .bg(self.track.color)
            .bold()
    }

    fn draw(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        orientation: BarOrientation,
        start: f32,
        size: f32,
    ) {
        if rect.is_empty() {
            return;
        }
        // Clear lane cells to the track background so stale glyphs/backgrounds
        // never show through borders or vector edges, including custom callers.
        view.fill_char(rect, ' ', Style::new().bg(self.track.color));
        let track_visible = self.track.alpha > 0.0;
        let thumb_visible = self.thumb.alpha > 0.0 && size.is_finite() && size > 0.0;
        let border = self.border.filter(|border| border.alpha > 0.0);
        if !track_visible && !thumb_visible && border.is_none() {
            return;
        }
        let mut canvas = view.vector(rect);
        let w = rect.w as f32;
        let h = rect.h as f32;
        if track_visible {
            canvas.fill_rect(0.0, 0.0, w, h, self.track);
        }
        if thumb_visible {
            let (main_len, cross_len) = match orientation {
                BarOrientation::Horizontal => (w, h),
                BarOrientation::Vertical => (h, w),
            };
            let len = size.clamp(0.0, main_len);
            let start = if start.is_finite() { start } else { 0.0 };
            let start = start.clamp(0.0, (main_len - len).max(0.0));
            match orientation {
                BarOrientation::Horizontal => {
                    canvas.fill_rect(start, 0.0, len, cross_len, self.thumb);
                }
                BarOrientation::Vertical => {
                    canvas.fill_rect(0.0, start, cross_len, len, self.thumb);
                }
            }
        }
        if let Some(border) = border {
            canvas.stroke_rect(
                0.0,
                0.0,
                w,
                h,
                Stroke::new(border.color, 1.0).alpha(border.alpha),
            );
        }
    }

    /// Draw a traditional rectangular vertical scrollbar in `rect` (normally
    /// one column wide by `rect.h` rows).
    ///
    /// The lane cells are cleared to [`track`](Self::track)'s color; the track
    /// fills `rect`; the thumb is a rectangle spanning the full lane width at
    /// `start` with height `size` (both in fractional cells so it glides
    /// smoothly at pixel resolution). `size <= 0.0` draws only the track. If
    /// [`border`](Self::border) is set, the outer lane rectangle is stroked
    /// with a thin 1 px outline (visual only; geometry/hit testing is not
    /// changed).
    pub fn draw_vertical(&self, view: &mut View<'_>, rect: Rect, start: f32, size: f32) {
        self.draw(view, rect, BarOrientation::Vertical, start, size);
    }

    /// Draw a traditional rectangular horizontal scrollbar in `rect`
    /// (normally one row high by `rect.w` columns).
    ///
    /// The lane cells are cleared to [`track`](Self::track)'s color; the track
    /// fills `rect`; the thumb is a rectangle spanning the full lane height at
    /// `start` with width `size` (both in fractional cells). `size <= 0.0`
    /// draws only the track. If [`border`](Self::border) is set, the outer lane
    /// rectangle is stroked with a thin 1 px outline (visual only).
    pub fn draw_horizontal(&self, view: &mut View<'_>, rect: Rect, start: f32, size: f32) {
        self.draw(view, rect, BarOrientation::Horizontal, start, size);
    }
}

impl From<ScrollbarStyle> for BarStyle {
    fn from(style: ScrollbarStyle) -> Self {
        style.bar_style()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;
    use crate::vector::{PathCmd, VectorOp};

    #[test]
    fn vector_scrollbars_create_layers_and_clamped_thumb() {
        let mut buf = Buffer::new(10, 8);
        let style = ScrollbarStyle::new(
            Fill::new(Color::rgb(20, 30, 40)),
            Fill::new(Color::rgb(200, 210, 220)),
        );
        {
            let mut view = buf.view();
            style.draw_vertical(&mut view, Rect::new(0, 0, 1, 6), 2.25, 2.5);
            style.draw_horizontal(&mut view, Rect::new(2, 3, 6, 1), 4.0, 4.5);
        }
        assert_eq!(buf.vectors().len(), 2);
        assert_eq!(buf.vectors()[0].rect(), Rect::new(0, 0, 1, 6));
        assert_eq!(buf.vectors()[0].op_count(), 2);
        assert_eq!(buf.vectors()[1].rect(), Rect::new(2, 3, 6, 1));
        assert_eq!(buf.vectors()[1].op_count(), 2);
        // The scrollbar lane is not filled with cell glyphs.
        assert_eq!(buf.cell(0, 0).ch, ' ');

        let mut buf2 = Buffer::new(4, 4);
        {
            let mut view = buf2.view();
            style.draw_vertical(&mut view, Rect::new(0, 0, 1, 4), 0.0, 0.0);
            style.draw_vertical(&mut view, Rect::new(0, 0, 0, 4), 0.0, 2.0);
        }
        // Track-only path draws one op; empty rect draws nothing.
        assert_eq!(buf2.vectors().len(), 1);
        assert_eq!(buf2.vectors()[0].op_count(), 1);
    }

    #[test]
    fn scrollbar_style_from_styles_uses_reset_fallbacks() {
        let default = ScrollbarStyle::default();
        let derived = ScrollbarStyle::from_styles(Style::new(), Style::new().bold());
        assert_eq!(derived.track, default.track);
        assert_eq!(derived.thumb, default.thumb);

        let custom = ScrollbarStyle::from_styles(
            Style::new().fg(Color::rgb(10, 20, 30)).dim(),
            Style::new().fg(Color::rgb(40, 50, 60)),
        );
        assert_eq!(custom.track.color, Color::rgb(10, 20, 30));
        assert!(custom.track.alpha < default.track.alpha);
        assert_eq!(custom.thumb.color, Color::rgb(40, 50, 60));
        assert_eq!(custom.thumb.alpha, default.thumb.alpha);
    }

    #[test]
    fn scrollbar_style_converts_to_bar_style() {
        let style = ScrollbarStyle::new(
            Fill::new(Color::rgb(1, 2, 3)),
            Fill::new(Color::rgb(4, 5, 6)),
        );
        let bar: BarStyle = style.into();
        assert_eq!(bar.track, style.track);
        assert_eq!(bar.fill, style.thumb);
        assert_eq!(bar.inset, 0.0);
        assert_eq!(bar.end_padding, 0.0);
    }

    #[test]
    fn bordered_scrollbar_strokes_outer_lane_clears_cells_and_keeps_geometry() {
        let track = Fill::new(Color::rgb(244, 246, 251));
        let thumb = Fill::new(Color::rgb(78, 88, 108));
        let border = Fill::new(Color::rgb(185, 195, 214));
        let plain = ScrollbarStyle::new(track, thumb);
        let style = plain.with_border(border);
        assert_eq!(plain.border, None);
        assert_eq!(style.border, Some(border));
        assert_eq!(style.without_border(), plain);

        let mut buf = Buffer::new(8, 5);
        {
            let mut view = buf.view();
            // Fill stale glyphs/backgrounds first; the scrollbar must clear its
            // lane cells to the track background.
            view.fill_char(
                Rect::new(0, 0, 1, 4),
                'X',
                Style::new().bg(Color::rgb(1, 2, 3)),
            );
            view.fill_char(
                Rect::new(2, 1, 4, 1),
                'Y',
                Style::new().bg(Color::rgb(4, 5, 6)),
            );
            style.draw_vertical(&mut view, Rect::new(0, 0, 1, 4), 1.25, 1.5);
            style.draw_horizontal(&mut view, Rect::new(2, 1, 4, 1), 0.5, 2.0);
        }
        for y in 0..4 {
            let cell = buf.cell(0, y);
            assert_eq!(cell.ch, ' ');
            assert_eq!(cell.style.bg, track.color);
        }
        for x in 2..6 {
            let cell = buf.cell(x, 1);
            assert_eq!(cell.ch, ' ');
            assert_eq!(cell.style.bg, track.color);
        }
        assert_eq!(buf.vectors().len(), 2);
        for (layer, rect, expected_thumb) in [
            (
                &buf.vectors()[0],
                Rect::new(0, 0, 1, 4),
                (0.0, 1.25, 1.0, 1.5),
            ),
            (
                &buf.vectors()[1],
                Rect::new(2, 1, 4, 1),
                (0.5, 0.0, 2.0, 1.0),
            ),
        ] {
            assert_eq!(layer.rect(), rect);
            assert_eq!(layer.op_count(), 3);
            let VectorOp::Fill { fill, .. } = &layer.ops[0] else {
                panic!("expected track fill");
            };
            assert_eq!(*fill, track);
            let VectorOp::Fill { path, fill } = &layer.ops[1] else {
                panic!("expected thumb fill");
            };
            assert_eq!(*fill, thumb);
            let points: Vec<(f32, f32)> = path
                .cmds
                .iter()
                .filter_map(|cmd| match *cmd {
                    PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => Some((x, y)),
                    _ => None,
                })
                .collect();
            assert_eq!(points.len(), 4);
            let min_x = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
            let max_x = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
            let min_y = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
            let max_y = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
            assert!((min_x - expected_thumb.0).abs() < 1e-4);
            assert!((min_y - expected_thumb.1).abs() < 1e-4);
            assert!((max_x - min_x - expected_thumb.2).abs() < 1e-4);
            assert!((max_y - min_y - expected_thumb.3).abs() < 1e-4);

            let VectorOp::Stroke { path, stroke } = &layer.ops[2] else {
                panic!("expected outer lane border stroke");
            };
            assert_eq!(stroke.color, border.color);
            assert_eq!(stroke.width, 1.0);
            assert_eq!(stroke.alpha, 1.0);
            let border_points: Vec<(f32, f32)> = path
                .cmds
                .iter()
                .filter_map(|cmd| match *cmd {
                    PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => Some((x, y)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                border_points,
                vec![
                    (0.0, 0.0),
                    (rect.w as f32, 0.0),
                    (rect.w as f32, rect.h as f32),
                    (0.0, rect.h as f32),
                ]
            );
        }
    }
}
