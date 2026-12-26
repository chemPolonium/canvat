//! Excel-style grid rules on character-cell boundaries.
//!
//! Grid rules do **not** occupy character cells (unlike TUI box-drawing
//! tracks). They live on the boundaries of the character grid itself, exactly
//! like spreadsheet gridlines:
//!
//! * a **vertical boundary** `x` in `0..=width` is the line between column
//!   `x - 1` and column `x` (`0` is the left edge, `width` the right edge);
//! * a **horizontal boundary** `y` in `0..=height` is the line between row
//!   `y - 1` and row `y` (`0` is the top edge, `height` the bottom edge).
//!
//! So for a cell rectangle [`Rect::new(x, y, w, h)`](crate::Rect), its outline
//! runs along boundaries `x`, `x + w`, `y` and `y + h` and never covers any of
//! its characters. Rules can be placed arbitrarily with [`View::hline`],
//! [`View::vline`], [`View::outline`] and [`View::grid`]; each rule has a color
//! and one of three pixel weights ([`LineWeight`]).
//!
//! Rules are stored in the [`Buffer`](crate::Buffer) rule layer and rendered
//! as thin pixel lines between cells by the native window backend.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Color, Line, Rect};
//!
//! let mut buf = Buffer::new(14, 5);
//! let mut view = buf.view();
//! let table = Rect::new(1, 1, 10, 2);
//! view.grid(
//!     table,
//!     &[0, 5, 10],
//!     &[0, 1, 2],
//!     Line::thin(Color::hex(0x2E3A50)),
//! );
//! assert!(buf.horizontal_rule(2, 1).is_some());
//! assert!(buf.vertical_rule(1, 2).is_some());
//! // Rules live on boundaries, so the cell itself stays blank.
//! assert_eq!(buf.cell(1, 1).ch, ' ');
//! ```

use crate::buffer::View;
use crate::color::Color;
use crate::rect::Rect;

/// Thickness of a boundary rule, in pixels on the native window backend.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum LineWeight {
    /// 1 pixel.
    #[default]
    Thin,
    /// 2 pixels.
    Medium,
    /// 3 pixels.
    Thick,
}

impl LineWeight {
    /// Thickness in pixels on the native window backend.
    #[cfg(all(feature = "window", windows))]
    pub(crate) const fn pixels(self) -> i32 {
        match self {
            LineWeight::Thin => 1,
            LineWeight::Medium => 2,
            LineWeight::Thick => 3,
        }
    }
}

/// Appearance of a grid-boundary rule: color + weight.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub struct Line {
    /// Rule color. `Color::Reset` uses the backend's default rule color.
    pub color: Color,
    /// Rule thickness.
    pub weight: LineWeight,
}

impl Line {
    /// A thin rule in `color`.
    pub const fn new(color: Color) -> Self {
        Self {
            color,
            weight: LineWeight::Thin,
        }
    }

    /// A thin (1 px) rule in `color`.
    pub const fn thin(color: Color) -> Self {
        Self::new(color)
    }

    /// A medium (2 px) rule in `color`.
    pub const fn medium(color: Color) -> Self {
        Self {
            color,
            weight: LineWeight::Medium,
        }
    }

    /// A thick (3 px) rule in `color`.
    pub const fn thick(color: Color) -> Self {
        Self {
            color,
            weight: LineWeight::Thick,
        }
    }

    /// Change the weight.
    pub const fn with_weight(mut self, weight: LineWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Change the color.
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

impl View<'_> {
    /// Draw a horizontal boundary rule on boundary row `y` (in `0..=height`),
    /// spanning `len` cell columns starting at column `x`.
    ///
    /// `y = 0` is the top edge of the region, `y = height` the bottom edge;
    /// `y = 1` is the line between cell rows 0 and 1. The rule never occupies
    /// or modifies a cell. Later rules on the same boundary segment replace
    /// earlier ones.
    pub fn hline(&mut self, x: u16, y: u16, len: u16, line: Line) {
        let w = self.width();
        let h = self.height();
        if len == 0 || x >= w || y > h {
            return;
        }
        let end = (x as u32 + len as u32).min(w as u32) as u16;
        self.buf
            .set_h_rules_range(self.area.y + y, self.area.x + x, self.area.x + end, line);
    }

    /// Draw a vertical boundary rule on boundary column `x` (in `0..=width`),
    /// spanning `len` cell rows starting at row `y`.
    ///
    /// `x = 0` is the left edge of the region, `x = width` the right edge;
    /// `x = 1` is the line between cell columns 0 and 1. The rule never
    /// occupies or modifies a cell.
    pub fn vline(&mut self, x: u16, y: u16, len: u16, line: Line) {
        let w = self.width();
        let h = self.height();
        if len == 0 || x > w || y >= h {
            return;
        }
        let end = (y as u32 + len as u32).min(h as u32) as u16;
        self.buf
            .set_v_rules_range(self.area.x + x, self.area.y + y, self.area.y + end, line);
    }

    /// Draw rules around the outside of a rectangle of cells.
    ///
    /// For a cell rectangle `rect`, the rules run along boundaries
    /// `rect.x`, `rect.x + rect.w`, `rect.y` and `rect.y + rect.h`, i.e.
    /// exactly on the edges between those cells and their neighbours. No cell
    /// is overwritten or reserved. The rectangle is clipped to the view first.
    pub fn outline(&mut self, rect: Rect, line: Line) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        self.hline(r.x, r.y, r.w, line);
        self.hline(r.x, r.bottom(), r.w, line);
        self.vline(r.x, r.y, r.h, line);
        self.vline(r.right(), r.y, r.h, line);
    }

    /// Draw an arbitrary grid of boundary rules around/inside `rect`.
    ///
    /// `xs` are vertical boundary offsets relative to `rect.x` (allowed range
    /// `0..=rect.w`: `0` is the left edge, `rect.w` the right edge);
    /// `ys` are horizontal boundary offsets relative to `rect.y` (`0` is the
    /// top edge, `rect.h` the bottom edge). Each vertical rule spans the full
    /// height of `rect`, each horizontal rule its full width. Offsets beyond
    /// `rect.w` / `rect.h` are ignored.
    ///
    /// ```
    /// # use canvat::{Buffer, Color, Line, Rect};
    /// let mut buf = Buffer::new(20, 4);
    /// let mut v = buf.view();
    /// let table = Rect::new(0, 0, 20, 4);
    /// // Outer border + one column separator + a rule between every row.
    /// v.grid(table, &[0, 8, 20], &[0, 1, 2, 3, 4], Line::thin(Color::hex(0x33455F)));
    /// // The cells still hold their characters: the grid consumed no cells.
    /// v.print(1, 0, "TICKER", Default::default());
    /// assert_eq!(buf.cell(1, 0).ch, 'T');
    /// ```
    pub fn grid(&mut self, rect: Rect, xs: &[u16], ys: &[u16], line: Line) {
        if rect.is_empty() {
            return;
        }
        for &dy in ys {
            if dy <= rect.h {
                self.hline(rect.x, rect.y.saturating_add(dy), rect.w, line);
            }
        }
        for &dx in xs {
            if dx <= rect.w {
                self.vline(rect.x.saturating_add(dx), rect.y, rect.h, line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::style::Style;

    #[test]
    fn rules_live_on_boundaries_not_in_cells() {
        let mut buf = Buffer::new(6, 3);
        {
            let mut v = buf.view();
            // Fill every cell with a character, then draw rules over/around them.
            v.fill_char(v.rect(), '#', Style::new());
            v.outline(Rect::new(0, 0, 6, 3), Line::thin(Color::rgb(1, 2, 3)));
            v.hline(0, 2, 6, Line::medium(Color::rgb(4, 5, 6)));
            v.vline(3, 0, 3, Line::thick(Color::rgb(7, 8, 9)));
        }
        // Not a single cell was touched.
        for y in 0..3 {
            for x in 0..6 {
                assert_eq!(buf.cell(x, y).ch, '#');
                assert_eq!(buf.cell(x, y).style, Style::DEFAULT);
            }
        }
        // Outline boundaries: top y=0, bottom y=3, left x=0, right x=6.
        assert_eq!(
            buf.horizontal_rule(2, 0),
            Some(Line::thin(Color::rgb(1, 2, 3)))
        );
        assert_eq!(
            buf.horizontal_rule(2, 3),
            Some(Line::thin(Color::rgb(1, 2, 3)))
        );
        assert_eq!(
            buf.vertical_rule(0, 1),
            Some(Line::thin(Color::rgb(1, 2, 3)))
        );
        assert_eq!(
            buf.vertical_rule(6, 1),
            Some(Line::thin(Color::rgb(1, 2, 3)))
        );
        // Interior rules.
        assert_eq!(
            buf.horizontal_rule(4, 2),
            Some(Line::medium(Color::rgb(4, 5, 6)))
        );
        assert_eq!(
            buf.vertical_rule(3, 2),
            Some(Line::thick(Color::rgb(7, 8, 9)))
        );
        // No rule at unrelated boundaries.
        assert_eq!(buf.horizontal_rule(0, 1), None);
        assert_eq!(buf.vertical_rule(1, 0), None);
        // Out-of-range accessors return None.
        assert_eq!(buf.horizontal_rule(6, 0), None);
        assert_eq!(buf.horizontal_rule(0, 4), None);
        assert_eq!(buf.vertical_rule(7, 0), None);
        assert_eq!(buf.vertical_rule(0, 3), None);
    }

    #[test]
    fn grid_draws_edges_and_separators() {
        let mut buf = Buffer::new(10, 4);
        let line = Line::thin(Color::rgb(9, 9, 9));
        {
            let mut v = buf.view();
            let r = Rect::new(0, 0, 10, 4);
            v.grid(r, &[0, 4, 10], &[0, 1, 2, 3, 4], line);
        }
        for by in 0..=4u16 {
            for col in 0..10 {
                assert_eq!(buf.horizontal_rule(col, by), Some(line));
            }
        }
        for row in 0..4u16 {
            assert_eq!(buf.vertical_rule(0, row), Some(line));
            assert_eq!(buf.vertical_rule(4, row), Some(line));
            assert_eq!(buf.vertical_rule(10, row), Some(line));
            assert_eq!(buf.vertical_rule(5, row), None);
        }
        assert_eq!(buf.vertical_rule(0, 4), None); // 4 rows: rows are 0..3
    }

    #[test]
    fn later_rule_replaces_earlier_one_and_offsets_apply() {
        let mut buf = Buffer::new(8, 4);
        {
            let mut v = buf.view();
            let a = Line::thin(Color::rgb(1, 1, 1));
            let b = Line::medium(Color::rgb(2, 2, 2));
            v.grid(Rect::new(2, 1, 4, 2), &[0, 2, 4], &[0, 2], a);
            // Override just one boundary segment.
            v.hline(2, 1, 4, b);
        }
        assert_eq!(
            buf.horizontal_rule(2, 1),
            Some(Line::medium(Color::rgb(2, 2, 2)))
        );
        assert_eq!(
            buf.horizontal_rule(5, 1),
            Some(Line::medium(Color::rgb(2, 2, 2)))
        );
        // Grid top is boundary y=1, bottom y=3, left x=2, mid x=4, right x=6.
        assert_eq!(
            buf.vertical_rule(2, 1),
            Some(Line::thin(Color::rgb(1, 1, 1)))
        );
        assert_eq!(
            buf.vertical_rule(4, 2),
            Some(Line::thin(Color::rgb(1, 1, 1)))
        );
        assert_eq!(
            buf.vertical_rule(6, 2),
            Some(Line::thin(Color::rgb(1, 1, 1)))
        );
        assert_eq!(
            buf.horizontal_rule(3, 3),
            Some(Line::thin(Color::rgb(1, 1, 1)))
        );
        // Nothing outside the 4x2 cell rectangle.
        assert_eq!(buf.horizontal_rule(1, 1), None);
        assert_eq!(buf.horizontal_rule(6, 1), None);
        assert_eq!(buf.vertical_rule(2, 0), None);
    }

    #[test]
    fn rules_clip_to_sub_view_and_region_coordinates_are_local() {
        let mut buf = Buffer::new(8, 5);
        let line = Line::thin(Color::rgb(5, 5, 5));
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(2, 1, 4, 3));
            // Local grid covers cells (2,1)..(6,4) => absolute boundaries
            // x = 2..=6, y = 1..=4.
            sub.grid(Rect::new(0, 0, 4, 3), &[0, 4], &[0, 3], line);
            // Overlong lines clip to the sub-view instead of leaking out.
            sub.grid(Rect::new(2, 0, 9, 9), &[0], &[0], line);
        }
        assert_eq!(buf.vertical_rule(2, 1), Some(line));
        assert_eq!(buf.vertical_rule(6, 3), Some(line));
        assert_eq!(buf.horizontal_rule(3, 1), Some(line));
        assert_eq!(buf.horizontal_rule(5, 4), Some(line));
        // Leaked line would have started at local x=2 => absolute x=4, y=1
        // for rows up to the sub-view bottom; it did not leak to x=7.
        assert_eq!(buf.horizontal_rule(5, 1), Some(line));
        assert_eq!(buf.horizontal_rule(6, 1), None);
        assert_eq!(buf.horizontal_rule(1, 1), None);
        // Vertical rule from second grid at absolute boundary 4, rows 1..=3.
        assert_eq!(buf.vertical_rule(4, 3), Some(line));
        assert_eq!(buf.vertical_rule(4, 4), None);
        assert_eq!(buf.vertical_rule(7, 1), None);
    }

    #[test]
    fn clear_and_resize_preserve_or_clear_rules_correctly() {
        let mut buf = Buffer::new(6, 3);
        let line = Line::thin(Color::rgb(8, 8, 8));
        {
            let mut v = buf.view();
            v.grid(Rect::new(0, 0, 6, 3), &[0, 3, 6], &[0, 3], line);
        }
        // Resize smaller keeps overlapping boundaries.
        buf.resize(4, 2);
        assert_eq!(buf.vertical_rule(0, 0), Some(line));
        assert_eq!(buf.vertical_rule(3, 1), Some(line));
        assert_eq!(buf.vertical_rule(4, 1), None);
        assert_eq!(buf.horizontal_rule(3, 0), Some(line));
        assert_eq!(buf.horizontal_rule(0, 2), None); // y=3 boundary dropped
        // Resize larger pads with None.
        buf.resize(8, 4);
        assert_eq!(buf.vertical_rule(3, 1), Some(line));
        assert_eq!(buf.vertical_rule(7, 0), None);
        assert_eq!(buf.horizontal_rule(7, 0), None);
        // clear() wipes both cells and rules.
        buf.clear();
        assert_eq!(buf.vertical_rule(0, 0), None);
        assert_eq!(buf.horizontal_rule(0, 0), None);
    }
}
