//! Grid rectangles and a tiny flex layout solver. All coordinates are in
//! character cells; there are no pixels anywhere in the core.
//!
//! # Example
//!
//! ```
//! use canvat::{Constraint, Rect, layout_h};
//!
//! let area = Rect::new(0, 0, 80, 24);
//! assert!(area.contains(79, 23));
//! assert_eq!(area.inset(1).right(), 79);
//!
//! let cols = layout_h(area, &[Constraint::Length(20), Constraint::Fill(1)], 1);
//! assert_eq!(cols[0].w, 20);
//! assert_eq!(cols[1].w, 59); // 80 - 20 - 1 gap
//! ```

use std::cmp::{max, min};

/// A rectangle in character-cell coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Rect {
    /// Left column.
    pub x: u16,
    /// Top row.
    pub y: u16,
    /// Width in cells.
    pub w: u16,
    /// Height in cells.
    pub h: u16,
}

impl Rect {
    /// Create a rectangle.
    pub const fn new(x: u16, y: u16, w: u16, h: u16) -> Self {
        Self { x, y, w, h }
    }

    /// Exclusive right edge (`x + w`).
    pub const fn right(&self) -> u16 {
        self.x.saturating_add(self.w)
    }

    /// Exclusive bottom edge (`y + h`).
    pub const fn bottom(&self) -> u16 {
        self.y.saturating_add(self.h)
    }

    /// True if the rectangle covers no cells.
    pub const fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// Number of cells covered.
    pub const fn area(&self) -> u32 {
        self.w as u32 * self.h as u32
    }

    /// True if `(x, y)` lies inside the rectangle.
    pub const fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// The overlapping part of two rectangles (possibly empty).
    #[inline]
    pub fn intersect(&self, other: Rect) -> Rect {
        let x = max(self.x, other.x);
        let y = max(self.y, other.y);
        let r = min(self.right(), other.right());
        let b = min(self.bottom(), other.bottom());
        if r <= x || b <= y {
            Rect::new(x, y, 0, 0)
        } else {
            Rect::new(x, y, r - x, b - y)
        }
    }

    /// Shrink by `n` cells on every side.
    pub fn inset(&self, n: u16) -> Rect {
        self.inset_margins(n, n, n, n)
    }

    /// Shrink each side independently.
    pub fn inset_margins(&self, left: u16, top: u16, right: u16, bottom: u16) -> Rect {
        let w = self.w.saturating_sub(left).saturating_sub(right);
        let h = self.h.saturating_sub(top).saturating_sub(bottom);
        Rect::new(
            self.x.saturating_add(left),
            self.y.saturating_add(top),
            w,
            h,
        )
    }

    /// Translate by `(dx, dy)` cells.
    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            (self.x as i32 + dx).max(0) as u16,
            (self.y as i32 + dy).max(0) as u16,
            self.w,
            self.h,
        )
    }
}

/// Horizontal text alignment inside a cell range.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Align {
    /// Align to the left edge.
    #[default]
    Left,
    /// Center horizontally.
    Center,
    /// Align to the right edge.
    Right,
}

/// Vertical text alignment inside a cell range.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum VAlign {
    /// Align to the top edge.
    #[default]
    Top,
    /// Center vertically.
    Middle,
    /// Align to the bottom edge.
    Bottom,
}

/// A size hint for [`layout_h`] / [`layout_v`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Constraint {
    /// Exactly this many cells.
    Length(u16),
    /// Percentage of the available axis length.
    Percentage(u16),
    /// At least this many cells.
    Min(u16),
    /// Share the remaining space with this weight.
    Fill(u16),
}

/// Split `area` into columns along the horizontal axis.
///
/// `spacing` cells are inserted between adjacent columns. Columns that do not
/// fit are clamped to zero, so this function never panics on tiny areas.
pub fn layout_h(area: Rect, constraints: &[Constraint], spacing: u16) -> Vec<Rect> {
    let sizes = solve(area.w, constraints, spacing);
    let mut x = area.x;
    let mut out = Vec::with_capacity(constraints.len());
    for (i, w) in sizes.into_iter().enumerate() {
        if i > 0 {
            x = x.saturating_add(spacing);
        }
        out.push(Rect::new(x, area.y, w, area.h));
        x = x.saturating_add(w);
    }
    out
}

/// Split `area` into rows along the vertical axis.
pub fn layout_v(area: Rect, constraints: &[Constraint], spacing: u16) -> Vec<Rect> {
    let sizes = solve(area.h, constraints, spacing);
    let mut y = area.y;
    let mut out = Vec::with_capacity(constraints.len());
    for (i, h) in sizes.into_iter().enumerate() {
        if i > 0 {
            y = y.saturating_add(spacing);
        }
        out.push(Rect::new(area.x, y, area.w, h));
        y = y.saturating_add(h);
    }
    out
}

fn solve(total: u16, constraints: &[Constraint], spacing: u16) -> Vec<u16> {
    let n = constraints.len();
    if n == 0 {
        return Vec::new();
    }
    let gaps = spacing.saturating_mul(n.saturating_sub(1) as u16);
    let mut sizes = vec![0u16; n];
    let mut fill_weight: u32 = 0;

    for (i, c) in constraints.iter().enumerate() {
        sizes[i] = match *c {
            Constraint::Length(v) => v,
            Constraint::Percentage(p) => {
                ((total as u32 * p.min(100) as u32) / 100).min(u16::MAX as u32) as u16
            }
            Constraint::Min(v) => v,
            Constraint::Fill(w) => {
                fill_weight += w as u32;
                0
            }
        };
    }

    let fixed_sum: u32 = sizes.iter().map(|&s| s as u32).sum();
    let available = (total as u32).saturating_sub(gaps as u32);

    if fixed_sum >= available {
        // Over-subscribed: hand out what is left, left to right.
        let mut remaining = available;
        for s in &mut sizes {
            let take = (*s as u32).min(remaining);
            *s = take as u16;
            remaining -= take;
        }
        return sizes;
    }

    if fixed_sum < available && fill_weight > 0 {
        let remaining = available - fixed_sum;
        let mut given: u32 = 0;
        let mut last_fill: Option<usize> = None;
        for (i, c) in constraints.iter().enumerate() {
            if let Constraint::Fill(w) = *c
                && let Some(share) = (remaining * w as u32).checked_div(fill_weight)
            {
                sizes[i] = share as u16;
                given += share;
                last_fill = Some(i);
            }
        }
        if let Some(i) = last_fill {
            sizes[i] = sizes[i].saturating_add((remaining - given) as u16);
        }
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fills_and_rounds() {
        let area = Rect::new(0, 0, 100, 10);
        let cols = layout_h(
            area,
            &[
                Constraint::Length(10),
                Constraint::Fill(1),
                Constraint::Fill(2),
            ],
            1,
        );
        assert_eq!(cols.len(), 3);
        // 100 - 2 gaps - 10 fixed = 88 => 29 and 59 (last gets the remainder)
        assert_eq!(cols[0], Rect::new(0, 0, 10, 10));
        assert_eq!(cols[1], Rect::new(11, 0, 29, 10));
        assert_eq!(cols[2], Rect::new(41, 0, 59, 10));
        assert_eq!(cols[2].right(), 100);
    }

    #[test]
    fn layout_percentage_and_over_subscription() {
        let rows = layout_v(
            Rect::new(0, 0, 20, 10),
            &[Constraint::Percentage(50), Constraint::Percentage(60)],
            0,
        );
        assert_eq!(rows[0].h, 5);
        assert_eq!(rows[1].h, 5);
    }

    #[test]
    fn rect_intersection() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(5, 5, 10, 10);
        assert_eq!(a.intersect(b), Rect::new(5, 5, 5, 5));
        let c = Rect::new(20, 20, 5, 5);
        assert!(a.intersect(c).is_empty());
    }
}
