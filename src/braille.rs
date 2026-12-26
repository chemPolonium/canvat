//! Sub-cell vector graphics using Unicode Braille Patterns.
//!
//! Each character cell holds a 2×4 grid of dots (16 dots per cell), giving a
//! region of `W × H` cells a vector resolution of `2W × 4H` dots. A
//! [`BrailleCanvas`] collects dot primitives and is then rendered into a
//! [`View`] region as ordinary cells, one foreground color per pass.
//!
//! # Example
//!
//! ```
//! use canvat::{BrailleCanvas, Buffer, Color, Rect, Style};
//!
//! let mut canvas = BrailleCanvas::new(4, 2); // 8 x 8 braille dots
//! canvas.line(0, 0, 7, 3);
//! canvas.rect(0, 0, 8, 4);
//!
//! let mut buf = Buffer::new(4, 2);
//! let mut view = buf.view();
//! canvas.render(
//!     &mut view,
//!     Rect::new(0, 0, 4, 2),
//!     Style::new().fg(Color::hex(0x5AD2FF)),
//! );
//! assert_ne!(buf.cell(0, 0).ch, ' ');
//! ```

use std::cmp::Ordering;

use crate::buffer::View;
use crate::rect::Rect;
use crate::style::Style;

/// An off-screen braille dot canvas of `cols × rows` character cells.
#[derive(Clone, Debug)]
pub struct BrailleCanvas {
    cols: u16,
    rows: u16,
    /// One byte (8 dot bits) per character cell, row-major.
    cells: Vec<u8>,
}

impl BrailleCanvas {
    /// Create an empty canvas covering `cols × rows` character cells.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            cells: vec![0; cols as usize * rows as usize],
        }
    }

    /// Canvas width in character cells.
    pub fn cols(&self) -> u16 {
        self.cols
    }

    /// Canvas height in character cells.
    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// Canvas width in braille dots (`2 × cols`).
    pub fn dot_width(&self) -> i32 {
        self.cols as i32 * 2
    }

    /// Canvas height in braille dots (`4 × rows`).
    pub fn dot_height(&self) -> i32 {
        self.rows as i32 * 4
    }

    /// Clear all dots.
    pub fn clear(&mut self) {
        self.cells.fill(0);
    }

    /// The raw 8-bit braille mask of one character cell.
    pub fn mask(&self, col: u16, row: u16) -> u8 {
        if col < self.cols && row < self.rows {
            self.cells[row as usize * self.cols as usize + col as usize]
        } else {
            0
        }
    }

    /// Plot a single dot at dot coordinates `(x, y)`. Out-of-bounds dots are
    /// ignored.
    pub fn dot(&mut self, x: i32, y: i32) {
        if x < 0 || y < 0 || x >= self.dot_width() || y >= self.dot_height() {
            return;
        }
        let col = (x / 2) as usize;
        let row = (y / 4) as usize;
        let dx = (x % 2) as u8;
        let dy = (y % 4) as u8;
        let bit = match (dx, dy) {
            (0, 0) => 0x01,
            (0, 1) => 0x02,
            (0, 2) => 0x04,
            (0, 3) => 0x40,
            (1, 0) => 0x08,
            (1, 1) => 0x10,
            (1, 2) => 0x20,
            (1, 3) => 0x80,
            _ => return,
        };
        self.cells[row * self.cols as usize + col] |= bit;
    }

    /// Draw a line between two dots (Bresenham, all octants).
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let dx = (x1 as i64 - x0 as i64).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 as i64 - y0 as i64).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut x = x0 as i64;
        let mut y = y0 as i64;
        loop {
            self.dot(x as i32, y as i32);
            if x == x1 as i64 && y == y1 as i64 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Draw a connected polyline through `points`.
    pub fn polyline(&mut self, points: &[(i32, i32)]) {
        match points {
            [] => {}
            [p] => self.dot(p.0, p.1),
            _ => {
                for pair in points.windows(2) {
                    self.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
                }
            }
        }
    }

    /// Draw the outline of an axis-aligned rectangle at dot `(x, y)` with size
    /// `w × h`.
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.line(x, y, x + w - 1, y);
        self.line(x, y + h - 1, x + w - 1, y + h - 1);
        self.line(x, y, x, y + h - 1);
        self.line(x + w - 1, y, x + w - 1, y + h - 1);
    }

    /// Fill an axis-aligned rectangle of dots.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.dot_width());
        let y1 = (y + h).min(self.dot_height());
        for py in y0..y1 {
            for px in x0..x1 {
                self.dot(px, py);
            }
        }
    }

    /// Draw the outline of a circle.
    pub fn circle(&mut self, cx: i32, cy: i32, r: i32) {
        if r < 0 {
            return;
        }
        if r == 0 {
            self.dot(cx, cy);
            return;
        }
        let mut x = 0;
        let mut y = r;
        let mut d = 3 - 2 * r;
        while x <= y {
            self.dot8(cx, cy, x, y);
            if d < 0 {
                d += 4 * x + 6;
            } else {
                d += 4 * (x - y) + 10;
                y -= 1;
            }
            x += 1;
        }
    }

    fn dot8(&mut self, cx: i32, cy: i32, x: i32, y: i32) {
        self.dot(cx + x, cy + y);
        self.dot(cx - x, cy + y);
        self.dot(cx + x, cy - y);
        self.dot(cx - x, cy - y);
        self.dot(cx + y, cy + x);
        self.dot(cx - y, cy + x);
        self.dot(cx + y, cy - x);
        self.dot(cx - y, cy - x);
    }

    /// Fill a circle.
    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32) {
        if r < 0 {
            return;
        }
        let rr = r as i64 * r as i64;
        for dy in -r..=r {
            let remain = rr - (dy as i64) * (dy as i64);
            if remain < 0 {
                continue;
            }
            let dx = (remain as f64).sqrt() as i32;
            for x in (cx - dx)..=(cx + dx) {
                self.dot(x, cy + dy);
            }
        }
    }

    /// Draw the outline of a closed polygon.
    pub fn polygon(&mut self, points: &[(i32, i32)]) {
        if points.len() < 2 {
            return;
        }
        for pair in points.windows(2) {
            self.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
        let first = points[0];
        let last = points[points.len() - 1];
        self.line(last.0, last.1, first.0, first.1);
    }

    /// Fill a closed polygon (even-odd scanline fill).
    pub fn fill_polygon(&mut self, points: &[(i32, i32)]) {
        let n = points.len();
        if n < 3 {
            return;
        }
        let min_y = points.iter().map(|p| p.1).min().unwrap();
        let max_y = points.iter().map(|p| p.1).max().unwrap();
        let min_y = min_y.max(0);
        let max_y = max_y.min(self.dot_height() - 1);
        let mut xs: Vec<f64> = Vec::new();
        for y in min_y..=max_y {
            let sy = y as f64 + 0.5;
            xs.clear();
            for i in 0..n {
                let (x0, y0) = points[i];
                let (x1, y1) = points[(i + 1) % n];
                let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
                if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                    let t = (sy - y0) / (y1 - y0);
                    xs.push(x0 + t * (x1 - x0));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
            for pair in xs.as_chunks::<2>().0 {
                let start = (pair[0] - 0.5).ceil() as i32;
                let end = (pair[1] - 0.5).floor() as i32;
                for x in start..=end {
                    self.dot(x, y);
                }
            }
        }
    }

    /// Render the canvas into `rect` of `view` (top-left aligned), drawing
    /// only cells that contain at least one dot.
    ///
    /// The braille glyphs are written with overlay style semantics: only the
    /// foreground color matters in practice, and a `Reset` background /
    /// foreground leaves the existing cell background / color untouched.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: Style) {
        if rect.x >= view.width() || rect.y >= view.height() {
            return;
        }
        let cols = self
            .cols
            .min(rect.w)
            .min(view.width().saturating_sub(rect.x));
        let rows = self
            .rows
            .min(rect.h)
            .min(view.height().saturating_sub(rect.y));
        for row in 0..rows {
            for col in 0..cols {
                let mask = self.mask(col, row);
                if mask == 0 {
                    continue;
                }
                let ch = char::from_u32(0x2800 + mask as u32).unwrap();
                let lx = rect.x + col;
                let ly = rect.y + row;
                let _ = view.put_overlay(lx, ly, ch, style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;

    #[test]
    fn dot_mapping_matches_unicode_braille() {
        // Single dot at cell (0,0), dot position (0,0) => U+2801.
        let mut c = BrailleCanvas::new(1, 1);
        c.dot(0, 0);
        assert_eq!(c.mask(0, 0), 0x01);
        assert_eq!(char::from_u32(0x2800 + c.mask(0, 0) as u32), Some('⠁'));
        c.clear();
        c.dot(1, 3);
        assert_eq!(c.mask(0, 0), 0x80);
        assert_eq!(char::from_u32(0x2800 + c.mask(0, 0) as u32), Some('⢀'));
    }

    #[test]
    fn line_and_clipping() {
        let mut c = BrailleCanvas::new(4, 2);
        c.line(-5, -5, 0, 0);
        assert_eq!(c.mask(0, 0), 0x01);
        c.clear();
        c.line(0, 0, c.dot_width() - 1, 0);
        assert_eq!(c.mask(0, 0) & 0x01, 0x01);
        assert_eq!(c.mask(3, 0) & 0x08, 0x08);
        // Completely out of bounds: no panic, nothing drawn.
        c.line(100, 100, 200, 50);
    }

    #[test]
    fn polygon_and_circle_fill() {
        let mut c = BrailleCanvas::new(10, 5);
        c.fill_polygon(&[(0, 0), (20, 0), (20, 20), (0, 20)]);
        assert_eq!(c.mask(0, 0), 0xFF);
        assert_eq!(c.mask(9, 4), 0xFF);
        c.clear();
        c.fill_circle(10, 10, 3);
        assert_eq!(c.mask(5, 2), 0xFF); // cell (col 5,row 2) covers dots 10..11, 8..11, inside r=3
    }

    #[test]
    fn render_keeps_existing_background() {
        let mut buf = Buffer::new(2, 1);
        {
            let mut v = buf.view();
            v.fill_bg(v.rect(), Color::rgb(5, 6, 7));
            let mut c = BrailleCanvas::new(2, 1);
            c.dot(0, 0);
            c.dot(1, 3);
            c.render(
                &mut v,
                Rect::new(0, 0, 2, 1),
                Style::new().fg(Color::rgb(255, 200, 0)),
            );
        }
        let a = buf.cell(0, 0);
        assert_eq!(a.ch, '⢁');
        assert_eq!(a.style.fg, Color::rgb(255, 200, 0));
        assert_eq!(a.style.bg, Color::rgb(5, 6, 7));
        // Second cell untouched (no dots) keeps the blank cell + bg.
        assert_eq!(buf.cell(1, 0).ch, ' ');
    }

    #[test]
    fn render_clips_overflow_without_dropping_later_rows() {
        let mut buf = Buffer::new(6, 2);
        let mut c = BrailleCanvas::new(4, 2);
        c.dot(0, 0); // canvas cell (0,0) -> buffer (4,0)
        c.dot(4, 0); // canvas cell (2,0) -> outside the view; must not abort
        c.dot(0, 4); // canvas cell (0,1) -> buffer (4,1)
        {
            let mut v = buf.view();
            c.render(&mut v, Rect::new(4, 0, 4, 2), Style::new());
        }
        assert_ne!(buf.cell(4, 0).ch, ' ');
        assert_ne!(buf.cell(4, 1).ch, ' ');
    }
}
