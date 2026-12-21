//! Real vector-graphics regions rendered at pixel resolution.
//!
//! A vector region is anchored to the character grid: [`View::vector`] creates
//! a layer covering an exact integer rectangle of character cells (and
//! [`View::vector_with_viewbox`] lets you choose the logical coordinate space).
//! Primitives are stored resolution-independently (lines, curves, polygons,
//! rectangles, ellipses) and rendered by the Direct2D window backend as native
//! path geometries with hardware anti-aliasing — they are **not** approximated
//! with cell glyphs.
//!
//! ```no_run
//! use canvat::{Buffer, Color, Fill, Rect, Stroke};
//!
//! let mut buf = Buffer::new(80, 24);
//! let mut v = buf.view();
//! {
//!     // A 40 x 10 cell region. Logical coordinates are cells: x in 0..40, y in 0..10.
//!     let mut plot = v.vector(Rect::new(2, 2, 40, 10));
//!     plot.fill_rect(0.0, 0.0, 40.0, 10.0, Fill::new(Color::hex(0x0B0F17)));
//!     plot.line(0.0, 9.0, 40.0, 1.0, Stroke::new(Color::hex(0xFF9F1C), 2.0));
//!     let pts = [(0.0, 8.0), (10.0, 6.0), (20.0, 7.0), (30.0, 2.0), (40.0, 3.0)];
//!     plot.polyline(&pts, Stroke::new(Color::hex(0x56CCF2), 1.5));
//!     plot.fill_circle(20.0, 5.0, 1.5, Fill::new(Color::hex(0x3DD68C)));
//! }
//! ```
//!
//! Coordinates are mapped from the layer's viewbox to the region's pixel area:
//! with the default viewbox (`rect.w × rect.h` cells), one unit is one cell.
//! Because a character cell is usually taller than it is wide, a "circle" in
//! cell units will be scaled non-uniformly on screen; use
//! [`View::vector_with_viewbox`] with an isotropic coordinate box, or use
//! ellipses, if you need screen-round circles.
//!
//! Stroke widths are specified in device pixels (anti-aliased), independent of
//! the viewbox scaling. Fills and strokes support alpha blending over the cell
//! backgrounds beneath them. Vector layers are drawn between cell backgrounds
//! and cell glyphs, so text printed on top of a vector region stays readable.

use crate::buffer::View;
use crate::color::{Color, DEFAULT_VECTOR_COLOR, scale_color};
use crate::rect::Rect;

/// A solid fill paint for vector shapes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fill {
    /// Fill color.
    pub color: Color,
    /// Opacity in `0.0..=1.0` (source-over blended onto the backdrop).
    pub alpha: f32,
}

impl Fill {
    /// An opaque fill in `color`.
    pub const fn new(color: Color) -> Self {
        Self { color, alpha: 1.0 }
    }

    /// Set the opacity.
    pub const fn alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }
}

/// A stroke paint for vector outlines and lines.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stroke {
    /// Stroke color.
    pub color: Color,
    /// Stroke width in device pixels (may be fractional; anti-aliased).
    pub width: f32,
    /// Opacity in `0.0..=1.0` (source-over blended onto the backdrop).
    pub alpha: f32,
}

impl Stroke {
    /// A stroke in `color` with the given width in device pixels.
    pub const fn new(color: Color, width: f32) -> Self {
        Self {
            color,
            width,
            alpha: 1.0,
        }
    }

    /// Set the opacity.
    pub const fn alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }
}

/// A vector path command in logical (viewbox) coordinates.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(all(feature = "window", windows)), allow(dead_code))]
pub(crate) enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// A resolution-independent path made of line, quadratic and cubic segments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub(crate) cmds: Vec<PathCmd>,
}

impl Path {
    /// Create an empty path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a new subpath at `(x, y)`.
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::MoveTo(x, y));
        self
    }

    /// Add a straight line to `(x, y)`.
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::LineTo(x, y));
        self
    }

    /// Add a quadratic Bézier curve with control point `(cx, cy)` ending at
    /// `(x, y)`.
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::QuadTo(cx, cy, x, y));
        self
    }

    /// Add a cubic Bézier curve with control points `(c1x, c1y)`, `(c2x, c2y)`
    /// ending at `(x, y)`.
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.cmds.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y));
        self
    }

    /// Close the current subpath back to its start point.
    pub fn close(&mut self) -> &mut Self {
        self.cmds.push(PathCmd::Close);
        self
    }

    /// True if the path has no commands.
    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(all(feature = "window", windows)), allow(dead_code))]
pub(crate) enum VectorOp {
    Fill { path: Path, fill: Fill },
    Stroke { path: Path, stroke: Stroke },
}

/// One vector-graphics layer stored in a [`crate::Buffer`].
#[derive(Clone, Debug, PartialEq)]
pub struct VectorLayer {
    /// Target cell rectangle in absolute buffer coordinates (defines the
    /// pixel area that the viewbox maps onto).
    pub(crate) rect: Rect,
    /// Visible clip rectangle in absolute buffer cells.
    pub(crate) clip: Rect,
    /// Logical viewbox size `(width, height)`.
    pub(crate) viewbox: (f32, f32),
    pub(crate) ops: Vec<VectorOp>,
}

impl VectorLayer {
    pub(crate) fn new(rect: Rect, clip: Rect, viewbox: (f32, f32)) -> Self {
        Self {
            rect,
            clip,
            viewbox,
            ops: Vec::new(),
        }
    }

    /// The cell rectangle targeted by this layer (in absolute buffer cells).
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The visible clip rectangle (in absolute buffer cells).
    pub fn clip(&self) -> Rect {
        self.clip
    }

    /// Logical viewbox dimensions `(width, height)`.
    pub fn viewbox(&self) -> (f32, f32) {
        self.viewbox
    }

    /// Number of drawing operations in the layer.
    pub fn op_count(&self) -> usize {
        self.ops.len()
    }

    /// Return this layer darkened by `factor` inside the absolute-cell `mask`
    /// rectangle, keeping the parts outside the mask unchanged.
    ///
    /// Fully covered layers just have their fill/stroke RGB colors scaled
    /// (resolving `Color::Reset` to the default vector color first); partially
    /// covered layers are split into clipped pieces so only the intersection
    /// is darkened.
    pub(crate) fn darkened_by(self, mask: Rect, factor: f32) -> Vec<VectorLayer> {
        let hit = self.clip.intersect(mask);
        if hit.is_empty() {
            return vec![self];
        }
        if hit == self.clip {
            let mut layer = self;
            darken_ops(&mut layer.ops, factor);
            return vec![layer];
        }
        let VectorLayer {
            rect,
            clip: c,
            viewbox,
            ops,
        } = self;
        let mut out = outside_pieces(rect, c, viewbox, &ops, hit);
        let mut dark_ops = ops;
        darken_ops(&mut dark_ops, factor);
        out.push(VectorLayer {
            rect,
            clip: hit,
            viewbox,
            ops: dark_ops,
        });
        out
    }

    /// Remove the part of this vector layer covered by the absolute-cell
    /// `mask`, keeping any portions outside the mask as clipped pieces.
    pub(crate) fn clipped_out(self, mask: Rect) -> Vec<VectorLayer> {
        let hit = self.clip.intersect(mask);
        if hit.is_empty() {
            return vec![self];
        }
        if hit == self.clip {
            return Vec::new();
        }
        let VectorLayer {
            rect,
            clip: c,
            viewbox,
            ops,
        } = self;
        outside_pieces(rect, c, viewbox, &ops, hit)
    }
}

fn outside_pieces(
    rect: Rect,
    clip: Rect,
    viewbox: (f32, f32),
    ops: &[VectorOp],
    hit: Rect,
) -> Vec<VectorLayer> {
    let mut out = Vec::with_capacity(4);
    let mut push = |piece: Rect| {
        if !piece.is_empty() {
            out.push(VectorLayer {
                rect,
                clip: piece,
                viewbox,
                ops: ops.to_vec(),
            });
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

fn darken_ops(ops: &mut [VectorOp], factor: f32) {
    for op in ops {
        match op {
            VectorOp::Fill { fill, .. } => {
                fill.color = scale_color(fill.color, DEFAULT_VECTOR_COLOR, factor);
            }
            VectorOp::Stroke { stroke, .. } => {
                stroke.color = scale_color(stroke.color, DEFAULT_VECTOR_COLOR, factor);
            }
        }
    }
}

/// A handle for drawing real vector graphics into a character-grid region.
///
/// Created by [`View::vector`] / [`View::vector_with_viewbox`]. All method
/// coordinates are in the layer's logical viewbox (cells by default). The
/// layer is rendered as native Direct2D path geometries by the window backend;
/// the terminal backend cannot display it and ignores it.
pub struct VectorCanvas<'a> {
    layer: &'a mut VectorLayer,
}

impl<'a> VectorCanvas<'a> {
    pub(crate) fn new(layer: &'a mut VectorLayer) -> Self {
        Self { layer }
    }

    /// Logical viewbox width.
    pub fn width(&self) -> f32 {
        self.layer.viewbox.0
    }

    /// Logical viewbox height.
    pub fn height(&self) -> f32 {
        self.layer.viewbox.1
    }

    /// Remove all primitives from this layer.
    pub fn clear(&mut self) {
        self.layer.ops.clear();
    }

    fn push_fill(&mut self, path: Path, fill: Fill) {
        if !path.is_empty() {
            self.layer.ops.push(VectorOp::Fill { path, fill });
        }
    }

    fn push_stroke(&mut self, path: Path, stroke: Stroke) {
        if !path.is_empty() && stroke.width > 0.0 {
            self.layer.ops.push(VectorOp::Stroke { path, stroke });
        }
    }

    /// Fill an arbitrary [`Path`] (even-odd rule; each subpath is implicitly
    /// closed).
    pub fn fill_path(&mut self, path: &Path, fill: Fill) {
        self.push_fill(path.clone(), fill);
    }

    /// Stroke an arbitrary [`Path`] (round joins and round caps, anti-aliased).
    pub fn stroke_path(&mut self, path: &Path, stroke: Stroke) {
        self.push_stroke(path.clone(), stroke);
    }

    /// Draw a straight line segment.
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, stroke: Stroke) {
        let mut p = Path::new();
        p.move_to(x1, y1).line_to(x2, y2);
        self.push_stroke(p, stroke);
    }

    /// Draw a dashed line segment. `dash` and `gap` are lengths in viewbox
    /// units; the dashes are emitted as one batched stroke operation.
    #[allow(clippy::too_many_arguments)]
    pub fn dashed_line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        dash: f32,
        gap: f32,
        stroke: Stroke,
    ) {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len = (dx * dx + dy * dy).sqrt();
        if !len.is_finite() || len <= 0.0 || !dash.is_finite() || dash <= 0.0 || gap < 0.0 {
            return;
        }
        let step = dash + gap;
        let ux = dx / len;
        let uy = dy / len;
        let mut p = Path::new();
        let mut d = 0.0f32;
        while d < len {
            let e = (d + dash).min(len);
            p.move_to(x1 + ux * d, y1 + uy * d)
                .line_to(x1 + ux * e, y1 + uy * e);
            d += step;
        }
        self.push_stroke(p, stroke);
    }

    /// Draw an open polyline.
    pub fn polyline(&mut self, points: &[(f32, f32)], stroke: Stroke) {
        let Some(&first) = points.first() else {
            return;
        };
        let mut p = Path::new();
        p.move_to(first.0, first.1);
        for &(x, y) in &points[1..] {
            p.line_to(x, y);
        }
        self.push_stroke(p, stroke);
    }

    /// Fill a closed polygon.
    pub fn polygon(&mut self, points: &[(f32, f32)], fill: Fill) {
        if points.len() < 3 {
            return;
        }
        let mut p = Path::new();
        p.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            p.line_to(x, y);
        }
        p.close();
        self.push_fill(p, fill);
    }

    /// Stroke a closed polygon outline.
    pub fn stroke_polygon(&mut self, points: &[(f32, f32)], stroke: Stroke) {
        if points.len() < 2 {
            return;
        }
        let mut p = Path::new();
        p.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            p.line_to(x, y);
        }
        p.close();
        self.push_stroke(p, stroke);
    }

    /// Fill an axis-aligned rectangle.
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Fill) {
        let (x0, x1) = if w < 0.0 { (x + w, x) } else { (x, x + w) };
        let (y0, y1) = if h < 0.0 { (y + h, y) } else { (y, y + h) };
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut p = Path::new();
        p.move_to(x0, y0)
            .line_to(x1, y0)
            .line_to(x1, y1)
            .line_to(x0, y1)
            .close();
        self.push_fill(p, fill);
    }

    /// Stroke the outline of an axis-aligned rectangle.
    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, stroke: Stroke) {
        let (x0, x1) = if w < 0.0 { (x + w, x) } else { (x, x + w) };
        let (y0, y1) = if h < 0.0 { (y + h, y) } else { (y, y + h) };
        let mut p = Path::new();
        p.move_to(x0, y0)
            .line_to(x1, y0)
            .line_to(x1, y1)
            .line_to(x0, y1)
            .close();
        self.push_stroke(p, stroke);
    }

    /// Fill an axis-aligned rounded rectangle.
    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: Fill) {
        if !(w.is_finite() && h.is_finite()) || w == 0.0 || h == 0.0 {
            return;
        }
        let p = rounded_rect_path(x, y, w, h, radius);
        self.push_fill(p, fill);
    }

    /// Stroke the outline of an axis-aligned rounded rectangle.
    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        stroke: Stroke,
    ) {
        if !(w.is_finite() && h.is_finite()) || w == 0.0 || h == 0.0 {
            return;
        }
        let p = rounded_rect_path(x, y, w, h, radius);
        self.push_stroke(p, stroke);
    }

    /// Fill an ellipse centred at `(cx, cy)` with radii `(rx, ry)`.
    pub fn fill_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, fill: Fill) {
        let rx = rx.abs();
        let ry = ry.abs();
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let p = ellipse_path(cx, cy, rx, ry);
        self.push_fill(p, fill);
    }

    /// Stroke the outline of an ellipse centred at `(cx, cy)` with radii
    /// `(rx, ry)`.
    pub fn stroke_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, stroke: Stroke) {
        let rx = rx.abs();
        let ry = ry.abs();
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let p = ellipse_path(cx, cy, rx, ry);
        self.push_stroke(p, stroke);
    }

    /// Fill a circle of radius `r` (in viewbox units) centred at `(cx, cy)`.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, fill: Fill) {
        self.fill_ellipse(cx, cy, r, r, fill);
    }

    /// Stroke a circle of radius `r` (in viewbox units) centred at `(cx, cy)`.
    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, stroke: Stroke) {
        self.stroke_ellipse(cx, cy, r, r, stroke);
    }
}

fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    // Cubic Bézier approximation of a quarter ellipse (kappa).
    const KAPPA: f32 = 0.552_284_8;
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    let mut p = Path::new();
    p.move_to(cx + rx, cy);
    p.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    p.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    p.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    p.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    p.close();
    p
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Path {
    let (x0, x1) = if w < 0.0 { (x + w, x) } else { (x, x + w) };
    let (y0, y1) = if h < 0.0 { (y + h, y) } else { (y, y + h) };
    let r = radius.abs().min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
    let mut p = Path::new();
    if r <= 0.0 {
        p.move_to(x0, y0)
            .line_to(x1, y0)
            .line_to(x1, y1)
            .line_to(x0, y1)
            .close();
        return p;
    }
    p.move_to(x0 + r, y0);
    p.line_to(x1 - r, y0);
    p.quad_to(x1, y0, x1, y0 + r);
    p.line_to(x1, y1 - r);
    p.quad_to(x1, y1, x1 - r, y1);
    p.line_to(x0 + r, y1);
    p.quad_to(x0, y1, x0, y1 - r);
    p.line_to(x0, y0 + r);
    p.quad_to(x0, y0, x0 + r, y0);
    p.close();
    p
}

impl View<'_> {
    /// Create a real vector-graphics region covering `rect` cells.
    ///
    /// `rect` is in this view's local cell coordinates. The layer's logical
    /// coordinate space defaults to cell units: `x ∈ 0..rect.w`,
    /// `y ∈ 0..rect.h`. Drawing goes into the returned [`VectorCanvas`]; drop
    /// it before drawing more cells with the same `View`.
    pub fn vector(&mut self, rect: Rect) -> VectorCanvas<'_> {
        self.vector_with_viewbox(rect, rect.w.max(1) as f32, rect.h.max(1) as f32)
    }

    /// Create a real vector-graphics region covering `rect` cells with an
    /// explicit logical viewbox size `(viewbox_w, viewbox_h)`.
    ///
    /// Coordinates passed to the canvas are mapped linearly from
    /// `(0..viewbox_w, 0..viewbox_h)` onto the region's pixel area (which is
    /// `rect.w × cell_width` by `rect.h × cell_height` pixels on the window
    /// backend). The region is clipped to this view and to the buffer.
    pub fn vector_with_viewbox(
        &mut self,
        rect: Rect,
        viewbox_w: f32,
        viewbox_h: f32,
    ) -> VectorCanvas<'_> {
        let area = self.area;
        let target = Rect::new(
            area.x.saturating_add(rect.x),
            area.y.saturating_add(rect.y),
            rect.w,
            rect.h,
        );
        let buffer_rect = Rect::new(0, 0, self.buf.width(), self.buf.height());
        let clip = target.intersect(area).intersect(buffer_rect);
        let vb_w = if viewbox_w.is_finite() && viewbox_w > 0.0 {
            viewbox_w
        } else {
            rect.w.max(1) as f32
        };
        let vb_h = if viewbox_h.is_finite() && viewbox_h > 0.0 {
            viewbox_h
        } else {
            rect.h.max(1) as f32
        };
        self.buf
            .vectors
            .push(VectorLayer::new(target, clip, (vb_w, vb_h)));
        let idx = self.buf.vectors.len() - 1;
        VectorCanvas::new(&mut self.buf.vectors[idx])
    }
}
