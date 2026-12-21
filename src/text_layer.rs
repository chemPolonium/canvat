//! Lightweight pixel-positioned text layers rendered with DirectWrite.
//!
//! Ordinary cell text is locked to whole character cells. A text layer is an
//! independent, grid-anchored annotation with fractional cell coordinates and
//! an explicit pixel font size, intended for dense chart labels such as Y-axis
//! ticks, cursor bubbles or lane readouts. It does not participate in cell
//! layout and does not modify the character grid.
//!
//! ```no_run
//! use canvat::{Align, Buffer, Color, Rect, Style, TextLayerOptions};
//!
//! let mut buf = Buffer::new(40, 12);
//! let mut view = buf.view();
//! let opts = TextLayerOptions::new()
//!     .size(9.0)
//!     .bold(true)
//!     .align(Align::Right)
//!     .background(Style::new().bg(Color::hex(0x111A28)));
//! view.vector_text(
//!     8.0,
//!     2.25,
//!     "4,280",
//!     Style::new().fg(Color::hex(0x97ADC7)),
//!     &opts,
//! );
//! ```
//!
//! Layers are rendered by the native window and off-screen Direct2D backends
//! after ordinary glyphs and big text and before boundary rules. The terminal
//! backend and `--dump` ignore pixel text layers. [`View::darken`] and
//! [`View::cover`] apply to them (darkening colors or clipping covered cell
//! pieces).

use crate::buffer::View;
use crate::color::{DEFAULT_BG, DEFAULT_FG, scale_color};
use crate::rect::{Align, Rect};
use crate::style::Style;

/// Options for a pixel-positioned text layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayerOptions {
    /// Font size in device pixels (default: `10.0`; values below `1.0` are
    /// clamped to one pixel by the renderer).
    pub size: f32,
    /// Render with a bold face (also enabled by the `BOLD` style modifier).
    pub bold: bool,
    /// Horizontal alignment relative to the layer's anchor `x` cell coordinate.
    pub align: Align,
    /// Optional opaque background fill behind the text box (only the
    /// background color, including `REVERSED` handling, is used).
    pub background: Option<Style>,
}

impl TextLayerOptions {
    /// Default options: 10 px regular text, left-aligned, no background.
    pub const fn new() -> Self {
        Self {
            size: 10.0,
            bold: false,
            align: Align::Left,
            background: None,
        }
    }

    /// Set the font size in device pixels.
    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Enable or disable bold text.
    pub const fn bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    /// Shorthand for [`TextLayerOptions::bold`] with `true`.
    pub const fn with_bold(self) -> Self {
        self.bold(true)
    }

    /// Set horizontal alignment relative to the anchor `x`.
    pub const fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Fill the text bounding box with `style`'s background before drawing.
    pub const fn background(mut self, style: Style) -> Self {
        self.background = Some(style);
        self
    }
}

impl Default for TextLayerOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// One pixel-positioned text layer stored in a [`crate::Buffer`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextLayer {
    /// Absolute anchor `x` in fractional character cells.
    pub(crate) x: f32,
    /// Absolute anchor `y` in fractional character cells.
    pub(crate) y: f32,
    /// Visible clip rectangle in absolute buffer cells.
    pub(crate) clip: Rect,
    /// Single-line text to render.
    pub(crate) text: String,
    /// Text style (foreground color, modifiers, terminal fallback).
    pub(crate) style: Style,
    /// Font size, weight, alignment and background options.
    pub(crate) options: TextLayerOptions,
}

impl TextLayer {
    /// Absolute anchor `x` in fractional character cells.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Absolute anchor `y` in fractional character cells.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// The visible clip rectangle (absolute buffer cells).
    pub fn clip(&self) -> Rect {
        self.clip
    }

    /// The text rendered by this layer.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text style.
    pub fn style(&self) -> Style {
        self.style
    }

    /// The layer options.
    pub fn options(&self) -> TextLayerOptions {
        self.options
    }

    /// Return this layer darkened by `factor` inside the absolute-cell `mask`
    /// rectangle, splitting partially covered layers into clipped pieces.
    pub(crate) fn darkened_by(self, mask: Rect, factor: f32) -> Vec<TextLayer> {
        let hit = self.clip.intersect(mask);
        if hit.is_empty() {
            return vec![self];
        }
        if hit == self.clip {
            let mut layer = self;
            layer.darken(factor);
            return vec![layer];
        }
        let mut out = self.outside_pieces(hit);
        let mut dark = self;
        dark.clip = hit;
        dark.darken(factor);
        out.push(dark);
        out
    }

    /// Remove the part of this layer covered by the absolute-cell `mask`.
    pub(crate) fn clipped_out(self, mask: Rect) -> Vec<TextLayer> {
        let hit = self.clip.intersect(mask);
        if hit.is_empty() {
            return vec![self];
        }
        if hit == self.clip {
            return Vec::new();
        }
        self.outside_pieces(hit)
    }

    fn darken(&mut self, factor: f32) {
        self.style.fg = scale_color(self.style.fg, DEFAULT_FG, factor);
        self.style.bg = scale_color(self.style.bg, DEFAULT_BG, factor);
        if let Some(bg) = self.options.background {
            self.options.background = Some(Style {
                fg: scale_color(bg.fg, DEFAULT_FG, factor),
                bg: scale_color(bg.bg, DEFAULT_BG, factor),
                mods: bg.mods,
            });
        }
    }

    fn outside_pieces(&self, hit: Rect) -> Vec<TextLayer> {
        let clip = self.clip;
        let mut out = Vec::with_capacity(4);
        let mut push = |piece: Rect| {
            if !piece.is_empty() {
                let mut layer = self.clone();
                layer.clip = piece;
                out.push(layer);
            }
        };
        if hit.y > clip.y {
            push(Rect::new(clip.x, clip.y, clip.w, hit.y - clip.y));
        }
        if hit.bottom() < clip.bottom() {
            push(Rect::new(
                clip.x,
                hit.bottom(),
                clip.w,
                clip.bottom() - hit.bottom(),
            ));
        }
        if hit.x > clip.x {
            push(Rect::new(clip.x, hit.y, hit.x - clip.x, hit.h));
        }
        if hit.right() < clip.right() {
            push(Rect::new(
                hit.right(),
                hit.y,
                clip.right() - hit.right(),
                hit.h,
            ));
        }
        out
    }
}

fn normalize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

impl View<'_> {
    /// Add a pixel-positioned single-line text layer anchored at fractional
    /// cell coordinates `(x, y)` in this view's local coordinates.
    ///
    /// `x` and `y` are multiplied by the cell width/height to obtain device
    /// pixel coordinates (`y` is the top of the text box). `options.align`
    /// aligns the text horizontally around `x`; `options.size` is the
    /// DirectWrite font size in device pixels. Empty text, non-finite
    /// coordinates/sizes and empty clipped views are ignored.
    pub fn vector_text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        style: Style,
        options: &TextLayerOptions,
    ) {
        if !x.is_finite() || !y.is_finite() || !options.size.is_finite() {
            return;
        }
        let text = normalize_text(text);
        if text.is_empty() {
            return;
        }
        let area = self.area;
        let buffer_rect = Rect::new(0, 0, self.buf.width(), self.buf.height());
        let clip = area.intersect(buffer_rect);
        if clip.is_empty() {
            return;
        }
        self.buf.text_layers.push(TextLayer {
            x: area.x as f32 + x,
            y: area.y as f32 + y,
            clip,
            text,
            style,
            options: *options,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;

    #[test]
    fn vector_text_records_anchor_clip_and_options() {
        let mut buf = Buffer::new(20, 10);
        let style = Style::new().fg(Color::rgb(10, 20, 30)).bold();
        let opts = TextLayerOptions::new()
            .size(9.0)
            .bold(true)
            .align(Align::Right)
            .background(Style::new().bg(Color::rgb(1, 2, 3)));
        {
            let mut root = buf.view();
            let mut v = root.region(Rect::new(2, 1, 10, 5));
            v.vector_text(3.5, 2.25, "42\n", style, &opts);
        }
        assert_eq!(buf.text_layers().len(), 1);
        let layer = &buf.text_layers()[0];
        assert_eq!(layer.x(), 5.5);
        assert_eq!(layer.y(), 3.25);
        assert_eq!(layer.clip(), Rect::new(2, 1, 10, 5));
        assert_eq!(layer.text(), "42 ");
        assert_eq!(layer.style(), style);
        assert_eq!(layer.options(), opts);
    }

    #[test]
    fn invalid_vector_text_is_ignored() {
        let mut buf = Buffer::new(10, 4);
        {
            let mut v = buf.view();
            v.vector_text(0.0, 0.0, "", Style::new(), &TextLayerOptions::new());
            v.vector_text(f32::NAN, 0.0, "x", Style::new(), &TextLayerOptions::new());
            v.vector_text(
                0.0,
                0.0,
                "x",
                Style::new(),
                &TextLayerOptions::new().size(f32::INFINITY),
            );
        }
        assert!(buf.text_layers().is_empty());
    }

    #[test]
    fn darken_and_cover_update_text_layers() {
        let mut buf = Buffer::new(12, 6);
        let style = Style::new()
            .fg(Color::rgb(200, 100, 50))
            .bg(Color::rgb(80, 60, 40));
        {
            let mut v = buf.view();
            v.vector_text(
                2.0,
                1.0,
                "HELLO",
                style,
                &TextLayerOptions::new().background(Style::new().bg(Color::rgb(40, 20, 10))),
            );
        }
        // Cover pieces split the layer; darken dims the covered piece.
        {
            let mut v = buf.view();
            v.cover(Rect::new(0, 0, 4, 6), Style::new());
            v.darken(Rect::new(5, 0, 3, 6), 0.5);
        }
        let layers = buf.text_layers();
        assert!(!layers.is_empty());
        let dark = layers
            .iter()
            .find(|l| l.clip() == Rect::new(5, 0, 3, 6))
            .unwrap();
        assert_eq!(dark.style().fg, Color::rgb(100, 50, 25));
        assert_eq!(dark.options().background.unwrap().bg, Color::rgb(20, 10, 5));
        let untouched = layers
            .iter()
            .find(|l| l.clip() == Rect::new(8, 0, 4, 6))
            .unwrap();
        assert_eq!(untouched.style(), style);
    }
}
