//! Colors. `Reset` means "the window default"; inside drawing
//! operations that overlay existing cells, `Reset` inherits the cell's
//! existing foreground / background color.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Color, Rect, Style};
//!
//! let mut buf = Buffer::new(8, 1);
//! let mut view = buf.view();
//! view.fill_char(
//!     Rect::new(0, 0, 8, 1),
//!     ' ',
//!     Style::new().fg(Color::hex(0xFFC857)).bg(Color::rgb(10, 20, 30)),
//! );
//! assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(10, 20, 30));
//! ```

/// A character cell color.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Color {
    /// Default / inherit (window default, or keep the existing cell color).
    #[default]
    Reset,
    /// ANSI 256-color palette entry.
    Indexed(u8),
    /// 24-bit RGB color.
    Rgb(u8, u8, u8),
}

impl Color {
    /// Construct a 24-bit RGB color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color::Rgb(r, g, b)
    }

    /// Construct an ANSI palette color.
    pub const fn indexed(index: u8) -> Self {
        Color::Indexed(index)
    }

    /// Construct a 24-bit RGB color from `0xRRGGBB`.
    pub const fn hex(value: u32) -> Self {
        Color::Rgb(
            ((value >> 16) & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            (value & 0xFF) as u8,
        )
    }

    /// True for `Reset`.
    #[inline]
    pub const fn is_reset(self) -> bool {
        matches!(self, Color::Reset)
    }

    /// Convert to RGB, using `fallback` for `Reset`.
    #[inline]
    pub const fn resolve(self, fallback: (u8, u8, u8)) -> (u8, u8, u8) {
        match self {
            Color::Reset => fallback,
            Color::Rgb(r, g, b) => (r, g, b),
            Color::Indexed(i) => xterm_256(i),
        }
    }
}

pub(crate) const DEFAULT_FG: (u8, u8, u8) = (226, 228, 232);
pub(crate) const DEFAULT_BG: (u8, u8, u8) = (11, 13, 17);
pub(crate) const DEFAULT_RULE: (u8, u8, u8) = (100, 112, 132);
pub(crate) const DEFAULT_VECTOR_COLOR: (u8, u8, u8) = (230, 232, 236);

/// Scale a color's resolved RGB components by `factor` (`0..=1`), resolving
/// `Color::Reset` through `fallback` first (used by darkening masks).
pub(crate) fn scale_color(color: Color, fallback: (u8, u8, u8), factor: f32) -> Color {
    let (r, g, b) = color.resolve(fallback);
    let f = factor.clamp(0.0, 1.0);
    Color::rgb(
        (r as f32 * f).round() as u8,
        (g as f32 * f).round() as u8,
        (b as f32 * f).round() as u8,
    )
}

/// The standard xterm 256-color palette.
pub const fn xterm_256(index: u8) -> (u8, u8, u8) {
    const BASE: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (128, 0, 0),
        (0, 128, 0),
        (128, 128, 0),
        (0, 0, 128),
        (128, 0, 128),
        (0, 128, 128),
        (192, 192, 192),
        (128, 128, 128),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (0, 0, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if (index as usize) < 16 {
        BASE[index as usize]
    } else if index < 232 {
        let i = index - 16;
        (
            CUBE[(i / 36) as usize],
            CUBE[((i / 6) % 6) as usize],
            CUBE[(i % 6) as usize],
        )
    } else {
        let v = 8 + (index - 232) * 10;
        (v, v, v)
    }
}

/// Linear interpolation between two RGB colors (`t` in `0.0..=1.0`).
pub(crate) fn mix(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}
