//! Large text layers rendered at pixel resolution.
//!
//! Ordinary text occupies one character cell per glyph. A big-text layer is an
//! independent, grid-anchored layer covering an exact rectangle of character
//! cells (for example 2×2 or 3×3 cells per glyph) whose text is scaled to fit
//! that rectangle by the native window backend using DirectWrite. The cell
//! grid itself is untouched, so normal cells, rules, scrolling and hit testing
//! continue to work as usual.
//!
//! ```no_run
//! use canvat::{Align, BigTextFit, BigTextOptions, Buffer, Color, Rect, Style, VAlign};
//!
//! let mut buf = Buffer::new(40, 12);
//! let mut view = buf.view();
//! let opts = BigTextOptions::new()
//!     .align(Align::Center)
//!     .valign(VAlign::Middle)
//!     .fit(BigTextFit::Fit);
//! view.big_text(
//!     Rect::new(2, 1, 12, 4),
//!     "42",
//!     Style::new().fg(Color::hex(0xFFC857)).bold(),
//!     &opts,
//! );
//! // Or size a glyph grid directly: each glyph cell becomes `scale × scale`.
//! view.big_text_scaled(20, 1, "OK", 2, Style::new().fg(Color::hex(0x4EDD96)));
//! ```
//!
//! Big-text layers are drawn by the native window backend between ordinary
//! cell glyphs and boundary rules, so rules still draw on top of them. The
//! terminal backend and `--dump` fall back to ordinary cell text at the
//! layer's top-left corner. [`View::darken`] and [`View::cover`] apply to
//! big-text layers as well (darkening colors or clipping/removing covered
//! pieces).

use crate::buffer::{View, text_width};
use crate::color::{DEFAULT_BG, DEFAULT_FG, scale_color};
use crate::rect::{Align, Rect, VAlign};
use crate::style::Style;

/// How big text is scaled to fit its cell rectangle.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum BigTextFit {
    /// Scale uniformly to fit inside the rectangle while preserving the font
    /// aspect ratio, then align inside the remaining space.
    #[default]
    Fit,
    /// Scale horizontally and vertically independently to fill the whole
    /// rectangle (may distort glyphs).
    Stretch,
}

/// Options for a big-text layer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BigTextOptions {
    /// Horizontal alignment inside the layer rectangle (used by
    /// [`BigTextFit::Fit`]).
    pub align: Align,
    /// Vertical alignment inside the layer rectangle (used by
    /// [`BigTextFit::Fit`]).
    pub valign: VAlign,
    /// Scaling strategy.
    pub fit: BigTextFit,
    /// Optional opaque background fill behind the text. Only the background
    /// color (including `REVERSED` handling) is used; the layer rectangle (or
    /// its visible clipped portion) is filled before drawing the text.
    pub background: Option<Style>,
}

impl BigTextOptions {
    /// Default options: centered horizontally and vertically, uniform
    /// [`BigTextFit::Fit`], no background.
    pub const fn new() -> Self {
        Self {
            align: Align::Center,
            valign: VAlign::Middle,
            fit: BigTextFit::Fit,
            background: None,
        }
    }

    /// Set horizontal alignment.
    pub const fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Set vertical alignment.
    pub const fn valign(mut self, valign: VAlign) -> Self {
        self.valign = valign;
        self
    }

    /// Set the scaling strategy.
    pub const fn fit(mut self, fit: BigTextFit) -> Self {
        self.fit = fit;
        self
    }

    /// Fill the layer rectangle with `style`'s background before drawing.
    pub const fn background(mut self, style: Style) -> Self {
        self.background = Some(style);
        self
    }
}

impl Default for BigTextOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// One big-text layer stored in a [`crate::Buffer`].
///
/// Layers are created with [`View::big_text`] / [`View::big_text_scaled`] and
/// keep absolute cell coordinates. `rect` is the target rectangle defining
/// the pixel box the text is fitted into; `clip` is the visible portion after
/// clipping to the view, buffer and any [`View::cover`] / [`View::darken`]
/// splits.
#[derive(Clone, Debug, PartialEq)]
pub struct BigTextLayer {
    /// Target cell rectangle in absolute buffer coordinates.
    pub(crate) rect: Rect,
    /// Visible clip rectangle in absolute buffer cells.
    pub(crate) clip: Rect,
    /// Single-line text to render.
    pub(crate) text: String,
    /// Text style (foreground color, bold/italic/underline modifiers and
    /// background used by the terminal fallback).
    pub(crate) style: Style,
    /// Fitting, alignment and background options.
    pub(crate) options: BigTextOptions,
}

impl BigTextLayer {
    /// The cell rectangle targeted by this layer (absolute buffer cells).
    pub fn rect(&self) -> Rect {
        self.rect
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

    /// The fitting/alignment/background options.
    pub fn options(&self) -> BigTextOptions {
        self.options
    }

    /// Return this layer darkened by `factor` inside the absolute-cell `mask`
    /// rectangle, keeping parts outside the mask unchanged (partially covered
    /// layers are split into clipped pieces).
    pub(crate) fn darkened_by(self, mask: Rect, factor: f32) -> Vec<BigTextLayer> {
        let hit = self.clip.intersect(mask);
        if hit.is_empty() {
            return vec![self];
        }
        if hit == self.clip {
            let mut layer = self;
            layer.style = darken_style(layer.style, factor);
            if let Some(bg) = layer.options.background {
                layer.options.background = Some(darken_style(bg, factor));
            }
            return vec![layer];
        }
        let mut out = self.outside_pieces(hit);
        let mut dark = self;
        dark.clip = hit;
        dark.style = darken_style(dark.style, factor);
        if let Some(bg) = dark.options.background {
            dark.options.background = Some(darken_style(bg, factor));
        }
        out.push(dark);
        out
    }

    /// Remove the part of this layer covered by the absolute-cell `mask`,
    /// keeping portions outside the mask as clipped pieces.
    pub(crate) fn clipped_out(self, mask: Rect) -> Vec<BigTextLayer> {
        let hit = self.clip.intersect(mask);
        if hit.is_empty() {
            return vec![self];
        }
        if hit == self.clip {
            return Vec::new();
        }
        self.outside_pieces(hit)
    }

    fn outside_pieces(&self, hit: Rect) -> Vec<BigTextLayer> {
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

fn darken_style(style: Style, factor: f32) -> Style {
    Style {
        fg: scale_color(style.fg, DEFAULT_FG, factor),
        bg: scale_color(style.bg, DEFAULT_BG, factor),
        mods: style.mods,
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
    /// Add a big-text layer covering `rect` cells (in this view's local
    /// coordinates).
    ///
    /// The text is kept on a single line and rendered by the native window
    /// backend scaled into the rectangle according to `options`; the cell
    /// grid underneath is not modified. Empty rectangles or empty text are
    /// ignored. The layer is clipped to this view and the buffer.
    pub fn big_text(&mut self, rect: Rect, text: &str, style: Style, options: &BigTextOptions) {
        if rect.is_empty() {
            return;
        }
        let text = normalize_text(text);
        if text.is_empty() {
            return;
        }
        let area = self.area;
        let target = Rect::new(
            area.x.saturating_add(rect.x),
            area.y.saturating_add(rect.y),
            rect.w,
            rect.h,
        );
        let buffer_rect = Rect::new(0, 0, self.buf.width(), self.buf.height());
        let clip = target.intersect(area).intersect(buffer_rect);
        if clip.is_empty() {
            return;
        }
        self.buf.big_text.push(BigTextLayer {
            rect: target,
            clip,
            text,
            style,
            options: *options,
        });
    }

    /// Add a big-text layer where every ordinary text cell becomes a
    /// `scale × scale` cell block.
    ///
    /// For example `"A"` with `scale = 3` occupies a 3×3 cell rectangle and
    /// `"OK"` with `scale = 2` occupies 4×2 cells. `scale` is clamped to at
    /// least 1. Uses [`BigTextOptions::default`] (fit + centered).
    pub fn big_text_scaled(&mut self, x: u16, y: u16, text: &str, scale: u16, style: Style) {
        let scale = scale.max(1);
        let width = text_width(text).max(1).saturating_mul(scale);
        self.big_text(
            Rect::new(x, y, width, scale),
            text,
            style,
            &BigTextOptions::new(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{Buffer, Cell};
    use crate::color::Color;

    #[test]
    fn big_text_records_target_clip_and_options() {
        let mut buf = Buffer::new(20, 10);
        let style = Style::new().fg(Color::rgb(10, 20, 30)).bold();
        let opts = BigTextOptions::new()
            .align(Align::Right)
            .valign(VAlign::Bottom)
            .fit(BigTextFit::Stretch)
            .background(Style::new().bg(Color::rgb(1, 2, 3)));
        {
            let mut root = buf.view();
            let mut v = root.region(Rect::new(2, 1, 10, 5));
            // Extends past the region: target keeps the full rect, clip is cut.
            v.big_text(Rect::new(4, 2, 10, 6), "OK\n", style, &opts);
        }
        assert_eq!(buf.big_texts().len(), 1);
        let layer = &buf.big_texts()[0];
        assert_eq!(layer.rect(), Rect::new(6, 3, 10, 6));
        assert_eq!(layer.clip(), Rect::new(6, 3, 6, 3));
        assert_eq!(layer.text(), "OK ");
        assert_eq!(layer.style(), style);
        assert_eq!(layer.options(), opts);
    }

    #[test]
    fn big_text_scaled_uses_scale_times_text_width() {
        let mut buf = Buffer::new(20, 8);
        {
            let mut v = buf.view();
            v.big_text_scaled(1, 2, "AB", 3, Style::new());
            v.big_text_scaled(10, 0, "中", 2, Style::new());
            // Empty text is ignored.
            v.big_text_scaled(0, 5, "", 2, Style::new());
        }
        let layers = buf.big_texts();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].rect(), Rect::new(1, 2, 6, 3));
        assert_eq!(layers[1].rect(), Rect::new(10, 0, 4, 2));
    }

    #[test]
    fn darken_and_cover_update_big_text_layers() {
        let mut buf = Buffer::new(12, 6);
        let style = Style::new()
            .fg(Color::rgb(200, 100, 50))
            .bg(Color::rgb(80, 60, 40));
        {
            let mut v = buf.view();
            v.big_text(
                Rect::new(1, 1, 8, 4),
                "HELLO",
                style,
                &BigTextOptions::new().background(Style::new().bg(Color::rgb(40, 20, 10))),
            );
        }
        // Partial darken splits the layer into an untouched piece and a dimmed piece.
        {
            let mut v = buf.view();
            v.darken(Rect::new(5, 0, 4, 6), 0.5);
        }
        let layers = buf.big_texts();
        assert_eq!(layers.len(), 2);
        let dark = layers
            .iter()
            .find(|l| l.clip() == Rect::new(5, 1, 4, 4))
            .unwrap();
        assert_eq!(dark.style().fg, Color::rgb(100, 50, 25));
        assert_eq!(dark.style().bg, Color::rgb(40, 30, 20));
        assert_eq!(dark.options().background.unwrap().bg, Color::rgb(20, 10, 5));
        let untouched = layers
            .iter()
            .find(|l| l.clip() == Rect::new(1, 1, 4, 4))
            .unwrap();
        assert_eq!(untouched.style(), style);

        // Cover removes the covered pieces and keeps the rest.
        {
            let mut v = buf.view();
            v.cover(Rect::new(0, 0, 5, 6), Style::new());
        }
        let layers = buf.big_texts();
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].clip(), Rect::new(5, 1, 4, 4));
    }

    #[test]
    fn terminal_fallback_cells_include_big_text() {
        let mut buf = Buffer::new(10, 3);
        {
            let mut v = buf.view();
            v.big_text(
                Rect::new(1, 1, 5, 1),
                "OK",
                Style::new().fg(Color::rgb(1, 2, 3)),
                &BigTextOptions::new(),
            );
        }
        let cells = buf.cells_with_big_text_fallback();
        assert_eq!(
            cells[11],
            Cell::styled('O', Style::new().fg(Color::rgb(1, 2, 3)))
        );
        assert_eq!(cells[12].ch, 'K');
        // The buffer's own cell layer stays untouched.
        assert_eq!(buf.cell(1, 1).ch, ' ');
    }
}
