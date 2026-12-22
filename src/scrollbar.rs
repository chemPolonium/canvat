//! Pixel-vector scrollbar helpers.
//!
//! [`ScrollbarStyle`] draws traditional rectangular scrollbars: the whole
//! scrollbar lane is a full rectangle and the thumb is a rectangle whose
//! length is exactly proportional to the viewport/content ratio. Shapes are
//! rendered as real vector rectangles through [`View::vector`], rather than
//! approximating them with cell glyphs such as `│`/`─`/`█`. The native Direct2D
//! window backend renders them at pixel resolution (with fractional-cell thumb
//! positions and sizes so the thumb glides smoothly rather than snapping to
//! whole cells); the terminal and `--dump` backends ignore vector layers, so
//! applications that want character scrollbars there can call the `*_chars`
//! fallback helpers on [`ScrollState`](crate::ScrollState),
//! [`ListState`](crate::ListState), [`ScrollAreaState`](crate::ScrollAreaState)
//! and [`TableState`](crate::TableState).
//!
//! [`ScrollbarStyle`] is a thin compatibility wrapper over the general
//! [`BarStyle`](crate::BarStyle) primitive in [`crate::bar`]: its draw methods
//! delegate to [`BarStyle::draw_thumb`](crate::BarStyle::draw_thumb) with
//! [`BarOrientation`](crate::BarOrientation).

use crate::bar::{BarOrientation, BarStyle};
use crate::buffer::View;
use crate::rect::Rect;
use crate::style::Style;
use crate::vector::Fill;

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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarStyle {
    /// Track rectangle fill.
    pub track: Fill,
    /// Thumb rectangle fill.
    pub thumb: Fill,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        let bar = BarStyle::default();
        Self {
            track: bar.track,
            thumb: bar.fill,
        }
    }
}

impl ScrollbarStyle {
    /// Create a scrollbar style with explicit track and thumb fills.
    pub const fn new(track: Fill, thumb: Fill) -> Self {
        Self { track, thumb }
    }

    /// Derive a vector scrollbar style from foreground [`Style`] values (the
    /// same `track` / `thumb` styles accepted by the character fallback
    /// helpers). Explicit foreground colors are used directly; `Color::Reset`
    /// falls back to the default vector track/thumb colors, `DIM` reduces
    /// opacity, and the track uses the default translucent opacity.
    pub fn from_styles(track: Style, thumb: Style) -> Self {
        let bar = BarStyle::from_styles(track, thumb);
        Self {
            track: bar.track,
            thumb: bar.fill,
        }
    }

    /// Convert this scrollbar style to the underlying [`BarStyle`] (no inset
    /// or end padding).
    pub const fn bar_style(&self) -> BarStyle {
        BarStyle::new(self.track, self.thumb)
    }

    /// Draw a traditional rectangular vertical scrollbar in `rect` (normally
    /// one column wide by `rect.h` rows). The track fills `rect`; the thumb is
    /// a rectangle spanning the full lane width at `start` with height `size`
    /// (both in fractional cells so it glides smoothly at pixel resolution).
    /// `size <= 0.0` draws only the track.
    pub fn draw_vertical(&self, view: &mut View<'_>, rect: Rect, start: f32, size: f32) {
        self.bar_style()
            .draw_thumb(view, rect, BarOrientation::Vertical, start, size);
    }

    /// Draw a traditional rectangular horizontal scrollbar in `rect`
    /// (normally one row high by `rect.w` columns). The track fills `rect`;
    /// the thumb is a rectangle spanning the full lane height at `start` with
    /// width `size` (both in fractional cells). `size <= 0.0` draws only the
    /// track.
    pub fn draw_horizontal(&self, view: &mut View<'_>, rect: Rect, start: f32, size: f32) {
        self.bar_style()
            .draw_thumb(view, rect, BarOrientation::Horizontal, start, size);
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
}
