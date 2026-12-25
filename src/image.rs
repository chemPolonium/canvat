//! Images rendered into character cells.
//!
//! Images stay inside the grid: a region of `W × H` cells is used as a tiny
//! canvas and each cell becomes a glyph + colors.
//!
//! * [`ImageMode::HalfBlock`] uses `▀` (upper half block) with foreground =
//!   top pixel and background = bottom pixel, doubling vertical resolution.
//!   Solid areas degrade to colored spaces, so they work in every font.
//! * [`ImageMode::Ascii`] maps brightness to an ASCII ramp, colored with the
//!   source pixel color.
//! * [`ImageMode::BrailleMono`] thresholds the image into 2×4 braille dots
//!   per cell for a high-resolution 1-bit look.
//!
//! Raw [`Image`]s can be built procedurally (`from_fn`, `from_rgba`). Loading
//! PNG / JPEG / GIF files and encoding/saving PNG files is available through
//! the optional `image` feature ([`Image::open`], [`Image::decode`],
//! [`Image::encode_png`], [`Image::save_png`]). [`Image::to_rgba`] always
//! exposes raw non-premultiplied RGBA bytes.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Image, ImageOptions, Rect};
//!
//! let image = Image::from_fn(2, 2, |x, y| {
//!     if x == y {
//!         [255, 160, 60, 255]
//!     } else {
//!         [20, 30, 50, 255]
//!     }
//! });
//!
//! let mut buf = Buffer::new(6, 3);
//! let mut view = buf.view();
//! view.image(Rect::new(1, 1, 4, 2), &image, ImageOptions::default());
//! assert_ne!(buf.cell(1, 1).ch, ' ');
//! ```

use crate::buffer::View;
use crate::color::Color;
use crate::error::Result;
use crate::rect::Rect;
use crate::style::Style;

/// An RGBA8 image (non-premultiplied, row-major).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 4]>,
}

impl Image {
    /// Create a transparent `width × height` image.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0, 0, 0, 0]; width as usize * height as usize],
        }
    }

    /// Build an image from a closure returning `[r, g, b, a]` per pixel.
    pub fn from_fn(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Self {
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for y in 0..height {
            for x in 0..width {
                pixels.push(f(x, y));
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Build an image from raw RGBA bytes (`width * height * 4` bytes).
    pub fn from_rgba(width: u32, height: u32, data: Vec<u8>) -> Result<Self> {
        let expected = width as usize * height as usize * 4;
        if data.len() != expected {
            return Err(format!(
                "rgba buffer has {} bytes, expected {} for {}x{}",
                data.len(),
                expected,
                width,
                height
            )
            .into());
        }
        let pixels = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Image width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// A pixel as `[r, g, b, a]`; out-of-bounds pixels are transparent.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x < self.width && y < self.height {
            self.pixels[y as usize * self.width as usize + x as usize]
        } else {
            [0, 0, 0, 0]
        }
    }

    /// Non-premultiplied RGBA bytes (`width * height * 4`, row-major).
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            out.extend_from_slice(p);
        }
        out
    }

    /// Encode the image as PNG bytes (requires the optional `image` feature).
    #[cfg(feature = "image")]
    pub fn encode_png(&self) -> Result<Vec<u8>> {
        use ::image::{ExtendedColorType, ImageEncoder};
        let mut out = Vec::new();
        ::image::codecs::png::PngEncoder::new(&mut out)
            .write_image(
                &self.to_rgba(),
                self.width,
                self.height,
                ExtendedColorType::Rgba8,
            )
            .map_err(|e| crate::Error::message(e.to_string()))?;
        Ok(out)
    }

    /// Encode and write the image as a PNG file (requires the optional `image`
    /// feature).
    #[cfg(feature = "image")]
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<()> {
        std::fs::write(path, self.encode_png()?)?;
        Ok(())
    }

    /// Load an image file (PNG / JPEG / GIF) using the optional `image`
    /// feature.
    #[cfg(feature = "image")]
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let img = ::image::open(path.as_ref())
            .map_err(|e| crate::Error::message(e.to_string()))?
            .to_rgba8();
        let (w, h) = img.dimensions();
        Self::from_rgba(w, h, img.into_raw())
    }

    /// Decode an image from memory (PNG / JPEG / GIF) using the optional
    /// `image` feature.
    #[cfg(feature = "image")]
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let img = ::image::load_from_memory(bytes)
            .map_err(|e| crate::Error::message(e.to_string()))?
            .to_rgba8();
        let (w, h) = img.dimensions();
        Self::from_rgba(w, h, img.into_raw())
    }

    /// Bilinear sample at normalized coordinates `(u, v)` in `0.0..=1.0`,
    /// where `(0, 0)` is the top-left edge and `(1, 1)` the bottom-right edge
    /// of the image.
    fn sample(&self, u: f64, v: f64) -> [u8; 4] {
        if self.width == 0 || self.height == 0 {
            return [0, 0, 0, 0];
        }
        let u = u.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let fx = (u * self.width as f64 - 0.5).clamp(0.0, (self.width - 1) as f64);
        let fy = (v * self.height as f64 - 0.5).clamp(0.0, (self.height - 1) as f64);
        let x0 = fx.floor() as u32;
        let y0 = fy.floor() as u32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let p00 = self.pixel(x0, y0);
        let p10 = self.pixel(x1, y0);
        let p01 = self.pixel(x0, y1);
        let p11 = self.pixel(x1, y1);
        let mut out = [0u8; 4];
        for (c, o) in out.iter_mut().enumerate() {
            let top = p00[c] as f64 * (1.0 - tx) + p10[c] as f64 * tx;
            let bot = p01[c] as f64 * (1.0 - tx) + p11[c] as f64 * tx;
            *o = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

/// How an image is fitted into its target region.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageFit {
    /// Scale uniformly so the whole image fits, centered.
    Contain,
    /// Stretch to fill the region (may distort).
    Stretch,
    /// Scale uniformly to cover the region, cropping the overflow.
    Cover,
}

/// How image pixels are converted into characters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageMode {
    /// Upper half block `▀`: foreground = top pixel, background = bottom
    /// pixel. Vertical resolution is doubled.
    HalfBlock,
    /// Colored ASCII luminance ramp.
    Ascii,
    /// Thresholded 2×4 braille dots, single foreground color.
    BrailleMono,
}

/// Options for rendering an [`Image`] into a region.
#[derive(Clone, Copy, Debug)]
pub struct ImageOptions {
    /// How to fit the image into the region.
    pub fit: ImageFit,
    /// How pixels become characters.
    pub mode: ImageMode,
    /// Background color used around the image and for alpha blending.
    pub bg: Color,
    /// Foreground color for [`ImageMode::BrailleMono`] dots.
    pub fg: Color,
    /// Brightness threshold (0-255) for [`ImageMode::BrailleMono`].
    pub threshold: u8,
}

impl Default for ImageOptions {
    fn default() -> Self {
        Self {
            fit: ImageFit::Contain,
            mode: ImageMode::HalfBlock,
            bg: Color::rgb(8, 10, 14),
            fg: Color::rgb(230, 232, 236),
            threshold: 128,
        }
    }
}

impl ImageOptions {
    /// Set the fit mode.
    pub const fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    /// Set the rendering mode.
    pub const fn mode(mut self, mode: ImageMode) -> Self {
        self.mode = mode;
        self
    }

    /// Set the background color.
    pub const fn bg(mut self, bg: Color) -> Self {
        self.bg = bg;
        self
    }

    /// Set the foreground color used by braille mode.
    pub const fn fg(mut self, fg: Color) -> Self {
        self.fg = fg;
        self
    }

    /// Set the braille threshold.
    pub const fn threshold(mut self, threshold: u8) -> Self {
        self.threshold = threshold;
        self
    }
}

impl View<'_> {
    /// Render `image` into `rect` using the given options. The rectangle is
    /// first cleared to the option's background color; the image is then
    /// fitted inside it.
    pub fn image(&mut self, rect: Rect, image: &Image, options: ImageOptions) {
        draw_image(self, rect, image, options);
    }
}

fn blend_over(p: [u8; 4], bg: (u8, u8, u8)) -> (u8, u8, u8) {
    let a = p[3] as f64 / 255.0;
    let f = |s: u8, b: u8| -> u8 {
        (s as f64 * a + b as f64 * (1.0 - a))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (f(p[0], bg.0), f(p[1], bg.1), f(p[2], bg.2))
}

/// Fit an image of `img_w × img_h` into a `box_w × box_h` pixel box. Returns
/// the destination rectangle `(x, y, w, h)` relative to the box.
fn fit_dims(img_w: u32, img_h: u32, box_w: i32, box_h: i32, fit: ImageFit) -> (i32, i32, i32, i32) {
    let iw = img_w.max(1) as f64;
    let ih = img_h.max(1) as f64;
    let bw = box_w.max(1) as f64;
    let bh = box_h.max(1) as f64;
    let (dw, dh) = match fit {
        ImageFit::Stretch => (bw, bh),
        ImageFit::Contain => {
            let s = (bw / iw).min(bh / ih);
            (
                (iw * s).round().max(1.0).min(bw),
                (ih * s).round().max(1.0).min(bh),
            )
        }
        ImageFit::Cover => {
            let s = (bw / iw).max(bh / ih);
            ((iw * s).round().max(bw), (ih * s).round().max(bh))
        }
    };
    let x = ((bw - dw) / 2.0).round() as i32;
    let y = ((bh - dh) / 2.0).round() as i32;
    (x, y, dw.round().max(1.0) as i32, dh.round().max(1.0) as i32)
}

/// Render an image into `rect` of `view`.
fn draw_image(view: &mut View<'_>, rect: Rect, image: &Image, options: ImageOptions) {
    if rect.is_empty() || image.width == 0 || image.height == 0 {
        return;
    }
    let visible = rect.intersect(view.rect());
    if visible.is_empty() {
        return;
    }
    let bg_rgb = options.bg.resolve((8, 10, 14));
    let bg = Color::Rgb(bg_rgb.0, bg_rgb.1, bg_rgb.2);
    // Clear the visible part of the region to the background color.
    view.fill_char(visible, ' ', Style::new().bg(bg));

    match options.mode {
        ImageMode::HalfBlock => draw_halfblock(view, rect, visible, image, options.fit, bg_rgb),
        ImageMode::Ascii => draw_ascii(view, rect, visible, image, options.fit, bg_rgb),
        ImageMode::BrailleMono => draw_braille(view, rect, visible, image, options.fit, options),
    }
}

fn sample_half(
    image: &Image,
    px: i32,
    py: i32,
    dest: (i32, i32, i32, i32),
    bg: (u8, u8, u8),
) -> (u8, u8, u8) {
    let (dx, dy, dw, dh) = dest;
    let fx = px as f64 + 0.5;
    let fy = py as f64 + 0.5;
    if fx < dx as f64 || fx >= (dx + dw) as f64 || fy < dy as f64 || fy >= (dy + dh) as f64 {
        return bg;
    }
    let u = (fx - dx as f64) / dw as f64;
    let v = (fy - dy as f64) / dh as f64;
    blend_over(image.sample(u, v), bg)
}

fn draw_halfblock(
    view: &mut View<'_>,
    rect: Rect,
    visible: Rect,
    image: &Image,
    fit: ImageFit,
    bg: (u8, u8, u8),
) {
    let dest = fit_dims(
        image.width,
        image.height,
        rect.w as i32,
        rect.h as i32 * 2,
        fit,
    );
    for ly in visible.y..visible.bottom() {
        for lx in visible.x..visible.right() {
            let cx = (lx - rect.x) as i32;
            let cy = (ly - rect.y) as i32;
            let top = sample_half(image, cx, cy * 2, dest, bg);
            let bottom = sample_half(image, cx, cy * 2 + 1, dest, bg);
            if top == bottom {
                view.put_exact(
                    lx,
                    ly,
                    ' ',
                    Style::new().bg(Color::Rgb(top.0, top.1, top.2)),
                );
            } else {
                let style = Style::new()
                    .fg(Color::Rgb(top.0, top.1, top.2))
                    .bg(Color::Rgb(bottom.0, bottom.1, bottom.2));
                view.put_exact(lx, ly, '▀', style);
            }
        }
    }
}

fn draw_ascii(
    view: &mut View<'_>,
    rect: Rect,
    visible: Rect,
    image: &Image,
    fit: ImageFit,
    bg: (u8, u8, u8),
) {
    const RAMP: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];
    let bg_color = Color::Rgb(bg.0, bg.1, bg.2);
    let dest = fit_dims(
        image.width,
        image.height,
        rect.w as i32,
        rect.h as i32 * 2,
        fit,
    );
    let (dx, dy, dw, dh) = dest;
    for ly in visible.y..visible.bottom() {
        for lx in visible.x..visible.right() {
            let px = (lx - rect.x) as f64 + 0.5;
            let py = ((ly - rect.y) as f64 + 0.5) * 2.0;
            let u = (px - dx as f64) / dw as f64;
            let v = (py - dy as f64) / dh as f64;
            let (ch, fg) = if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let p = image.sample(u, v);
                let (r, g, b) = blend_over(p, bg);
                let lum = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
                let idx = ((lum / 255.0) * 9.0).round().clamp(0.0, 9.0) as usize;
                (RAMP[idx], Color::Rgb(r, g, b))
            } else {
                (' ', Color::Reset)
            };
            view.put_exact(lx, ly, ch, Style::new().fg(fg).bg(bg_color));
        }
    }
}

fn braille_bit(sub_x: i32, sub_y: i32) -> u8 {
    match (sub_x, sub_y) {
        (0, 0) => 0x01,
        (0, 1) => 0x02,
        (0, 2) => 0x04,
        (0, 3) => 0x40,
        (1, 0) => 0x08,
        (1, 1) => 0x10,
        (1, 2) => 0x20,
        (1, 3) => 0x80,
        _ => 0,
    }
}

fn draw_braille(
    view: &mut View<'_>,
    rect: Rect,
    visible: Rect,
    image: &Image,
    fit: ImageFit,
    options: ImageOptions,
) {
    let fg = options.fg.resolve((230, 232, 236));
    let fg_color = Color::Rgb(fg.0, fg.1, fg.2);
    let dest = fit_dims(
        image.width,
        image.height,
        rect.w as i32 * 2,
        rect.h as i32 * 4,
        fit,
    );
    let (dx, dy, dw, dh) = dest;
    let threshold = options.threshold as f64;
    for ly in visible.y..visible.bottom() {
        for lx in visible.x..visible.right() {
            let cell_x = (lx - rect.x) as i32;
            let cell_y = (ly - rect.y) as i32;
            let mut mask = 0u8;
            for sy in 0..4 {
                for sx in 0..2 {
                    let px = (cell_x * 2 + sx) as f64 + 0.5;
                    let py = (cell_y * 4 + sy) as f64 + 0.5;
                    let u = (px - dx as f64) / dw as f64;
                    let v = (py - dy as f64) / dh as f64;
                    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                        continue;
                    }
                    let p = image.sample(u, v);
                    let lum = 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
                    let alpha = p[3] as f64 / 255.0;
                    if lum * alpha >= threshold {
                        mask |= braille_bit(sx, sy);
                    }
                }
            }
            if mask != 0 {
                let ch = char::from_u32(0x2800 + mask as u32).unwrap();
                view.put_overlay(lx, ly, ch, Style::new().fg(fg_color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn solid(w: u32, h: u32, color: [u8; 4]) -> Image {
        Image::from_fn(w, h, |_, _| color)
    }

    #[test]
    fn halfblock_maps_top_and_bottom_pixels() {
        // 2x2 image: left column red/blue, right column green/white.
        let img = Image::from_fn(2, 2, |x, y| match (x, y) {
            (0, 0) => [255, 0, 0, 255],
            (0, 1) => [0, 0, 255, 255],
            (1, 0) => [0, 255, 0, 255],
            (1, 1) => [255, 255, 255, 255],
            _ => unreachable!(),
        });
        let mut buf = Buffer::new(2, 1);
        {
            let mut v = buf.view();
            v.image(
                Rect::new(0, 0, 2, 1),
                &img,
                ImageOptions::default().fit(ImageFit::Stretch),
            );
        }
        let c0 = buf.cell(0, 0);
        assert_eq!(c0.ch, '▀');
        assert_eq!(c0.style.fg, Color::rgb(255, 0, 0));
        assert_eq!(c0.style.bg, Color::rgb(0, 0, 255));
        let c1 = buf.cell(1, 0);
        assert_eq!(c1.ch, '▀');
        assert_eq!(c1.style.fg, Color::rgb(0, 255, 0));
        assert_eq!(c1.style.bg, Color::rgb(255, 255, 255));
    }

    #[test]
    fn solid_image_uses_colored_spaces() {
        let img = solid(4, 4, [10, 20, 30, 255]);
        let mut buf = Buffer::new(3, 2);
        {
            let mut v = buf.view();
            v.image(
                Rect::new(0, 0, 3, 2),
                &img,
                ImageOptions::default().fit(ImageFit::Stretch),
            );
        }
        for y in 0..2 {
            for x in 0..3 {
                let c = buf.cell(x, y);
                assert_eq!(c.ch, ' ');
                assert_eq!(c.style.bg, Color::rgb(10, 20, 30));
            }
        }
    }

    #[test]
    fn transparent_pixels_blend_with_background() {
        let img = Image::from_fn(1, 1, |_, _| [255, 0, 0, 0]);
        let mut buf = Buffer::new(1, 1);
        {
            let mut v = buf.view();
            v.image(
                Rect::new(0, 0, 1, 1),
                &img,
                ImageOptions::default().bg(Color::rgb(1, 2, 3)),
            );
        }
        let c = buf.cell(0, 0);
        assert_eq!(c.style.bg, Color::rgb(1, 2, 3));
        assert_eq!(c.ch, ' ');
    }

    #[test]
    fn contain_centers_image_with_background_margins() {
        // 1x1 white pixel in a 4x1 cell region => box is 4x2 half-pixels,
        // square image scales to 2x2 => one cell wide centered at cell 1..2.
        let img = solid(1, 1, [255, 255, 255, 255]);
        let mut buf = Buffer::new(4, 1);
        {
            let mut v = buf.view();
            v.image(
                Rect::new(0, 0, 4, 1),
                &img,
                ImageOptions::default().bg(Color::rgb(0, 0, 0)),
            );
        }
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(0, 0, 0));
        assert_eq!(buf.cell(1, 0).style.bg, Color::rgb(255, 255, 255));
        assert_eq!(buf.cell(1, 0).ch, ' ');
        assert_eq!(buf.cell(3, 0).style.bg, Color::rgb(0, 0, 0));
    }

    #[test]
    fn ascii_and_braille_modes() {
        let img = solid(2, 2, [255, 255, 255, 255]);
        let mut buf = Buffer::new(2, 1);
        {
            let mut v = buf.view();
            v.image(
                Rect::new(0, 0, 2, 1),
                &img,
                ImageOptions::default()
                    .mode(ImageMode::Ascii)
                    .bg(Color::rgb(0, 0, 0)),
            );
        }
        assert_eq!(buf.cell(0, 0).ch, '@');
        assert_eq!(buf.cell(0, 0).style.fg, Color::rgb(255, 255, 255));

        let mut buf = Buffer::new(1, 1);
        {
            let mut v = buf.view();
            v.image(
                Rect::new(0, 0, 1, 1),
                &img,
                ImageOptions::default()
                    .mode(ImageMode::BrailleMono)
                    .fit(ImageFit::Stretch)
                    .fg(Color::rgb(200, 100, 50))
                    .bg(Color::rgb(0, 0, 0)),
            );
        }
        assert_eq!(buf.cell(0, 0).ch, '⣿');
        assert_eq!(buf.cell(0, 0).style.fg, Color::rgb(200, 100, 50));
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(0, 0, 0));
    }

    #[cfg(feature = "image")]
    #[test]
    fn decode_png_through_image_feature() {
        use ::image::ImageEncoder;
        let rgba: Vec<u8> = vec![
            255, 0, 0, 255, // (0,0) red
            0, 255, 0, 255, // (1,0) green
            0, 0, 255, 255, // (0,1) blue
            255, 255, 0, 255, // (1,1) yellow
        ];
        let mut png = Vec::new();
        let encoder = ::image::codecs::png::PngEncoder::new(&mut png);
        encoder
            .write_image(&rgba, 2, 2, ::image::ExtendedColorType::Rgba8)
            .expect("encode png");
        let img = Image::decode(&png).expect("decode png");
        assert_eq!((img.width(), img.height()), (2, 2));
        assert_eq!(img.pixel(0, 0), [255, 0, 0, 255]);
        assert_eq!(img.pixel(1, 0), [0, 255, 0, 255]);
        assert_eq!(img.pixel(0, 1), [0, 0, 255, 255]);
        assert_eq!(img.pixel(1, 1), [255, 255, 0, 255]);
        // from_rgba validates buffer length.
        assert!(Image::from_rgba(2, 2, vec![0; 3]).is_err());
    }

    #[test]
    fn draw_image_fits_requested_rect_and_clips_to_view() {
        let img = solid(4, 4, [255, 255, 255, 255]);
        let mut buf = Buffer::new(4, 4);
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(2, 2, 2, 2));
            // Region coordinates are local: the 2x2 rect fills the sub-view.
            sub.image(
                Rect::new(0, 0, 2, 2),
                &img,
                ImageOptions::default()
                    .fit(ImageFit::Stretch)
                    .bg(Color::rgb(1, 1, 1)),
            );
        }
        assert_eq!(buf.cell(2, 2).style.bg, Color::rgb(255, 255, 255));
        assert_eq!(buf.cell(3, 3).style.bg, Color::rgb(255, 255, 255));
        // Outside the sub-view nothing changed.
        assert_eq!(buf.cell(1, 1).ch, ' ');
        assert_eq!(buf.cell(1, 1).style.bg, Color::Reset);

        // A rect overflowing the sub-view is clipped, not wrapped.
        let mut buf = Buffer::new(4, 4);
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(2, 2, 2, 2));
            sub.image(
                Rect::new(1, 1, 4, 4),
                &img,
                ImageOptions::default()
                    .fit(ImageFit::Stretch)
                    .bg(Color::rgb(1, 1, 1)),
            );
        }
        // Only local (1,1) => absolute (3,3) is visible.
        assert_eq!(buf.cell(3, 3).style.bg, Color::rgb(255, 255, 255));
        assert_eq!(buf.cell(2, 2).style.bg, Color::Reset);
        assert_eq!(buf.cell(1, 1).style.bg, Color::Reset);
    }
}
