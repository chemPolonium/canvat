//! Lightweight overlay / popup / modal layer stack.
//!
//! Applications keep drawing their base UI as usual, then call
//! [`LayerStack::paint`] to draw open overlays in z-order (with dimming for
//! modal layers). Events are routed with [`LayerStack::route_key`] /
//! [`LayerStack::route_mouse`]: the topmost layer gets them first, modal
//! layers block the base UI, outside clicks and `Esc` dismiss layers according
//! to their [`OverlayPolicy`], and closing a layer returns its saved
//! `restore_focus` token so the application can restore keyboard focus.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Color, LayerStack, OverlaySpec, Rect, Style};
//!
//! let bounds = Rect::new(0, 0, 40, 10);
//! let mut layers = LayerStack::<()>::new();
//! let id = layers.open(bounds, OverlaySpec::modal((20, 5)), None);
//! assert!(layers.has_modal());
//! let popup = layers.get(id).unwrap().rect;
//!
//! let mut buf = Buffer::new(40, 10);
//! let mut view = buf.view();
//! layers.paint(&mut view, bounds, |layer, view| {
//!     view.fill_char(
//!         layer.rect,
//!         ' ',
//!         Style::new().bg(Color::hex(0x1B2233)),
//!     );
//! });
//! assert_eq!(buf.cell(popup.x, popup.y).style.bg, Color::hex(0x1B2233));
//! assert!(layers.close(id).is_some());
//! ```

use crate::app::{Key, MouseEvent, MouseKind};
use crate::buffer::View;
use crate::color::Color;
use crate::rect::Rect;
use crate::style::Style;

/// Unique identifier of an opened overlay layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayerId(u64);

impl LayerId {
    /// Raw numeric id.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Role of an overlay layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayKind {
    /// Modal dialog: dims lower content and blocks all events to layers below.
    Modal,
    /// Popup, dropdown, menu or similar anchored floating panel.
    Popup,
    /// Tooltip / transient hint.
    Tooltip,
}

/// Preferred placement relative to the anchor rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PopupPlacement {
    /// Below the anchor, flipping above when there is not enough room.
    #[default]
    Below,
    /// Above the anchor, flipping below when there is not enough room.
    Above,
    /// To the right of the anchor, flipping left when there is not enough room.
    Right,
    /// To the left of the anchor, flipping right when there is not enough room.
    Left,
    /// Centered in the bounds (typical for modal dialogs).
    Center,
}

/// Backdrop treatment applied before painting an overlay layer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Backdrop {
    /// Do not draw a backdrop (the layer floats over the base UI).
    #[default]
    None,
    /// Darken the whole bounds by `alpha` (`0.0` = unchanged, `1.0` = black);
    /// implemented with [`View::darken`] so cells, rules and vectors dim.
    Dim(f32),
    /// Completely cover the whole bounds with an opaque style before drawing
    /// the layer, erasing/clearing underlying cells, boundary rules and vector
    /// portions (see [`View::cover`]).
    Opaque(Style),
    /// Like [`Backdrop::Opaque`], but only covers the overlay layer's own
    /// rectangle (`layer.rect`); surrounding base UI remains unchanged.
    OpaqueLocal(Style),
}

impl Backdrop {
    /// Convert an opaque full-bounds backdrop into a layer-local opaque
    /// backdrop (`OpaqueLocal`); other variants are returned unchanged.
    pub const fn local(self) -> Self {
        match self {
            Backdrop::Opaque(style) => Backdrop::OpaqueLocal(style),
            other => other,
        }
    }

    /// Apply this backdrop to `bounds` of `view` (treating `bounds` as the
    /// layer rectangle for [`Backdrop::OpaqueLocal`]).
    pub fn apply(self, view: &mut View<'_>, bounds: Rect) {
        self.apply_for_layer(view, bounds, bounds);
    }

    /// Apply this backdrop for a layer whose rectangle is `layer_rect` inside
    /// `bounds`.
    pub fn apply_for_layer(self, view: &mut View<'_>, bounds: Rect, layer_rect: Rect) {
        match self {
            Backdrop::None => {}
            Backdrop::Dim(alpha) => {
                if alpha.is_finite() {
                    view.darken(bounds, 1.0 - alpha.clamp(0.0, 1.0));
                }
            }
            Backdrop::Opaque(style) => view.cover(bounds, style),
            Backdrop::OpaqueLocal(style) => view.cover(layer_rect, style),
        }
    }
}

/// Dismissal policy for an overlay layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayPolicy {
    /// Close when a mouse press/wheel/drag lands outside the layer rectangle.
    pub close_on_outside: bool,
    /// Close when `Esc` is routed to the layer.
    pub close_on_escape: bool,
    /// Close when the window is resized.
    pub close_on_resize: bool,
    /// Close when the window loses focus.
    pub close_on_blur: bool,
    /// When an outside press/wheel closes the layer, return
    /// [`OverlayRoute::ClosedPassThrough`] so the caller can continue routing
    /// the same event to lower layers/base. Default `false` for popups and
    /// modals; `true` for tooltips so the first click is never swallowed.
    pub pass_through: bool,
    /// Backdrop painted over the window bounds before this layer is rendered.
    /// Modals default to an opaque black cover (fully hiding underlying
    /// content); popups/tooltips default to [`Backdrop::None`].
    pub backdrop: Backdrop,
}

impl OverlayPolicy {
    /// Default policy for a modal dialog: blocks outside clicks, closes on
    /// `Esc`, survives resize and blur so the task is not lost, and paints an
    /// opaque black backdrop that completely hides the base UI.
    pub const fn modal() -> Self {
        Self {
            close_on_outside: false,
            close_on_escape: true,
            close_on_resize: false,
            close_on_blur: false,
            pass_through: false,
            backdrop: Backdrop::Opaque(Style {
                fg: Color::Reset,
                bg: Color::rgb(0, 0, 0),
                mods: crate::style::Mods::EMPTY,
            }),
        }
    }

    /// Default policy for a popup/menu: closes on outside click, `Esc`,
    /// resize and blur.
    pub const fn popup() -> Self {
        Self {
            close_on_outside: true,
            close_on_escape: true,
            close_on_resize: true,
            close_on_blur: true,
            pass_through: false,
            backdrop: Backdrop::None,
        }
    }

    /// Default policy for a tooltip: transient, closes on outside
    /// press/wheel/drag, `Esc`, resize and blur, and passes the dismissing
    /// outside event through to the base/lower layers (`pass_through = true`).
    pub const fn tooltip() -> Self {
        Self {
            close_on_outside: true,
            close_on_escape: true,
            close_on_resize: true,
            close_on_blur: true,
            pass_through: true,
            backdrop: Backdrop::None,
        }
    }

    /// Default policy for an overlay kind.
    pub const fn for_kind(kind: OverlayKind) -> Self {
        match kind {
            OverlayKind::Modal => Self::modal(),
            OverlayKind::Popup => Self::popup(),
            OverlayKind::Tooltip => Self::tooltip(),
        }
    }

    /// Set `close_on_outside`.
    pub const fn close_on_outside(mut self, enabled: bool) -> Self {
        self.close_on_outside = enabled;
        self
    }

    /// Set `close_on_escape`.
    pub const fn close_on_escape(mut self, enabled: bool) -> Self {
        self.close_on_escape = enabled;
        self
    }

    /// Set `close_on_resize`.
    pub const fn close_on_resize(mut self, enabled: bool) -> Self {
        self.close_on_resize = enabled;
        self
    }

    /// Set `close_on_blur`.
    pub const fn close_on_blur(mut self, enabled: bool) -> Self {
        self.close_on_blur = enabled;
        self
    }

    /// Set whether closing on an outside event also passes that event through
    /// to lower layers/base.
    pub const fn pass_through(mut self, enabled: bool) -> Self {
        self.pass_through = enabled;
        self
    }

    /// Set the backdrop painted before this layer.
    pub const fn backdrop(mut self, backdrop: Backdrop) -> Self {
        self.backdrop = backdrop;
        self
    }
}

/// Specification used to open an overlay layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlaySpec {
    /// Layer role.
    pub kind: OverlayKind,
    /// Anchor rectangle (for example the field or cell that opened a popup).
    pub anchor: Rect,
    /// Desired width/height in cells (clamped to the client bounds).
    pub size: (u16, u16),
    /// Preferred side relative to `anchor`.
    pub placement: PopupPlacement,
    /// Gap between anchor and popup in cells.
    pub gap: u16,
    /// Dismissal policy.
    pub policy: OverlayPolicy,
}

impl OverlaySpec {
    /// A centered modal dialog of `size` cells (clamped to the window).
    pub const fn modal(size: (u16, u16)) -> Self {
        Self {
            kind: OverlayKind::Modal,
            anchor: Rect::new(0, 0, 0, 0),
            size,
            placement: PopupPlacement::Center,
            gap: 0,
            policy: OverlayPolicy::modal(),
        }
    }

    /// An anchored popup of `size` cells.
    pub const fn popup(anchor: Rect, size: (u16, u16), placement: PopupPlacement) -> Self {
        Self {
            kind: OverlayKind::Popup,
            anchor,
            size,
            placement,
            gap: 0,
            policy: OverlayPolicy::popup(),
        }
    }

    /// An anchored tooltip of `size` cells.
    pub const fn tooltip(anchor: Rect, size: (u16, u16), placement: PopupPlacement) -> Self {
        Self {
            kind: OverlayKind::Tooltip,
            anchor,
            size,
            placement,
            gap: 0,
            policy: OverlayPolicy::tooltip(),
        }
    }

    /// Set the dismissal policy.
    pub const fn policy(mut self, policy: OverlayPolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Set the anchor gap.
    pub const fn gap(mut self, gap: u16) -> Self {
        self.gap = gap;
        self
    }
}

/// An opened overlay layer.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayLayer<F = ()> {
    /// Layer id.
    pub id: LayerId,
    /// Layer role.
    pub kind: OverlayKind,
    /// Resolved rectangle in screen cells (always clamped to the window).
    pub rect: Rect,
    /// Anchor rectangle used for repositioning.
    pub anchor: Rect,
    /// Preferred placement used for repositioning.
    pub placement: PopupPlacement,
    /// Gap from anchor in cells.
    pub gap: u16,
    /// Dismissal policy.
    pub policy: OverlayPolicy,
    /// Opaque focus token supplied when opening; returned when the layer closes.
    pub restore_focus: Option<F>,
}

/// Information about a closed layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedLayer<F = ()> {
    /// Closed layer id.
    pub layer: LayerId,
    /// Closed layer role.
    pub kind: OverlayKind,
    /// Last rectangle of the closed layer.
    pub rect: Rect,
    /// Focus token to restore, if any.
    pub restore_focus: Option<F>,
}

/// Result of routing a key or mouse event through the layer stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlayRoute<F = ()> {
    /// No overlay intercepted: deliver to the base UI.
    Base,
    /// Deliver to the open layer with this id (it is the topmost overlay).
    Layer(LayerId),
    /// A modal or overlay consumed the event without changing layer state.
    Consumed,
    /// The top layer was dismissed by this event; restore focus if requested.
    /// The event is consumed by the layer stack (popup/menu behavior).
    Closed(ClosedLayer<F>),
    /// The top layer was dismissed by this event and the same event must
    /// continue to lower layers/base (tooltip pass-through behavior). Handle
    /// the closed-layer info, then route the same event again or deliver it
    /// to the base UI.
    ClosedPassThrough(ClosedLayer<F>),
}

impl<F> OverlayRoute<F> {
    /// True for [`OverlayRoute::Base`].
    pub const fn is_base(&self) -> bool {
        matches!(self, OverlayRoute::Base)
    }

    /// The layer id that should receive the event, if any.
    pub const fn layer(&self) -> Option<LayerId> {
        match self {
            OverlayRoute::Layer(id) => Some(*id),
            _ => None,
        }
    }

    /// The closed-layer information, if this route dismissed a layer (either
    /// [`OverlayRoute::Closed`] or [`OverlayRoute::ClosedPassThrough`]).
    pub fn closed(&self) -> Option<&ClosedLayer<F>> {
        match self {
            OverlayRoute::Closed(c) | OverlayRoute::ClosedPassThrough(c) => Some(c),
            _ => None,
        }
    }
}

/// Place an overlay of `size` cells relative to `anchor` inside `bounds`.
///
/// Flips to the opposite side when the preferred side lacks room, then clamps
/// into `bounds`; the returned size never exceeds `bounds`.
pub fn place_overlay(
    anchor: Rect,
    size: (u16, u16),
    bounds: Rect,
    preferred: PopupPlacement,
    gap: u16,
) -> Rect {
    if bounds.is_empty() {
        return Rect::new(bounds.x, bounds.y, 0, 0);
    }
    let w = size.0.min(bounds.w);
    let h = size.1.min(bounds.h);
    let bx0 = bounds.x as i32;
    let by0 = bounds.y as i32;
    let bx1 = bounds.right() as i32;
    let by1 = bounds.bottom() as i32;
    let clamp_x = |x: i32| x.clamp(bx0, (bx1 - w as i32).max(bx0)) as u16;
    let clamp_y = |y: i32| y.clamp(by0, (by1 - h as i32).max(by0)) as u16;
    let gap_i = gap as i32;
    let ax = anchor.x as i32;
    let ay = anchor.y as i32;
    let ax1 = anchor.right() as i32;
    let ay1 = anchor.bottom() as i32;

    match preferred {
        PopupPlacement::Center => {
            let x = bounds.x + bounds.w.saturating_sub(w) / 2;
            let y = bounds.y + bounds.h.saturating_sub(h) / 2;
            Rect::new(clamp_x(x as i32), clamp_y(y as i32), w, h)
        }
        PopupPlacement::Below => {
            let mut y = ay1 + gap_i;
            if y + h as i32 > by1 && ay - gap_i - h as i32 >= by0 {
                y = ay - gap_i - h as i32;
            }
            Rect::new(clamp_x(ax), clamp_y(y), w, h)
        }
        PopupPlacement::Above => {
            let mut y = ay - gap_i - h as i32;
            if y < by0 && ay1 + gap_i + h as i32 <= by1 {
                y = ay1 + gap_i;
            }
            Rect::new(clamp_x(ax), clamp_y(y), w, h)
        }
        PopupPlacement::Right => {
            let mut x = ax1 + gap_i;
            if x + w as i32 > bx1 && ax - gap_i - w as i32 >= bx0 {
                x = ax - gap_i - w as i32;
            }
            Rect::new(clamp_x(x), clamp_y(ay), w, h)
        }
        PopupPlacement::Left => {
            let mut x = ax - gap_i - w as i32;
            if x < bx0 && ax1 + gap_i + w as i32 <= bx1 {
                x = ax1 + gap_i;
            }
            Rect::new(clamp_x(x), clamp_y(ay), w, h)
        }
    }
}

/// Stack of open overlay layers, ordered bottom to top.
///
/// `F` is an application-defined focus token (for example a focus handle or
/// enum) saved per layer and returned when the layer closes.
#[derive(Clone, Debug)]
pub struct LayerStack<F = ()> {
    layers: Vec<OverlayLayer<F>>,
    next_id: u64,
}

impl<F> Default for LayerStack<F> {
    fn default() -> Self {
        Self::new()
    }
}

impl<F> LayerStack<F> {
    /// Create an empty stack.
    pub const fn new() -> Self {
        Self {
            layers: Vec::new(),
            next_id: 1,
        }
    }

    /// Number of open layers.
    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// True if no layers are open.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// Layers in z-order, bottom first.
    pub fn layers(&self) -> &[OverlayLayer<F>] {
        &self.layers
    }

    /// Topmost layer, if any.
    pub fn top(&self) -> Option<&OverlayLayer<F>> {
        self.layers.last()
    }

    /// Mutable topmost layer, if any.
    pub fn top_mut(&mut self) -> Option<&mut OverlayLayer<F>> {
        self.layers.last_mut()
    }

    /// Look up a layer by id.
    pub fn get(&self, id: LayerId) -> Option<&OverlayLayer<F>> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// Look up a layer by id mutably.
    pub fn get_mut(&mut self, id: LayerId) -> Option<&mut OverlayLayer<F>> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// True if any open modal layer blocks the base UI.
    pub fn has_modal(&self) -> bool {
        self.layers.iter().any(|l| l.kind == OverlayKind::Modal)
    }

    /// Open a new layer on top, resolving its rectangle inside `bounds`.
    pub fn open(&mut self, bounds: Rect, spec: OverlaySpec, restore_focus: Option<F>) -> LayerId {
        let id = LayerId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let rect = place_overlay(spec.anchor, spec.size, bounds, spec.placement, spec.gap);
        self.layers.push(OverlayLayer {
            id,
            kind: spec.kind,
            rect,
            anchor: spec.anchor,
            placement: spec.placement,
            gap: spec.gap,
            policy: spec.policy,
            restore_focus,
        });
        id
    }

    fn remove_at(&mut self, index: usize) -> ClosedLayer<F> {
        let layer = self.layers.remove(index);
        ClosedLayer {
            layer: layer.id,
            kind: layer.kind,
            rect: layer.rect,
            restore_focus: layer.restore_focus,
        }
    }

    /// Close a specific layer by id, returning its restore-focus information.
    pub fn close(&mut self, id: LayerId) -> Option<ClosedLayer<F>> {
        let index = self.layers.iter().position(|l| l.id == id)?;
        Some(self.remove_at(index))
    }

    /// Close the topmost layer.
    pub fn close_top(&mut self) -> Option<ClosedLayer<F>> {
        if self.layers.is_empty() {
            None
        } else {
            Some(self.remove_at(self.layers.len() - 1))
        }
    }

    /// Close all layers (bottom to top order returned as closed info).
    pub fn clear(&mut self) -> Vec<ClosedLayer<F>> {
        let mut out = Vec::with_capacity(self.layers.len());
        while let Some(c) = self.close_top() {
            out.push(c);
        }
        out
    }

    /// Route a key. `Esc` closes the top layer when its policy allows it;
    /// otherwise the event is directed to the top layer. With no layers the
    /// event goes to the base UI.
    pub fn route_key(&mut self, key: Key) -> OverlayRoute<F> {
        let Some(top) = self.layers.last() else {
            return OverlayRoute::Base;
        };
        if matches!(key, Key::Esc) && top.policy.close_on_escape {
            let closed = self.close_top().expect("top layer exists");
            return OverlayRoute::Closed(closed);
        }
        OverlayRoute::Layer(top.id)
    }

    /// Route a mouse event. The top layer receives events inside its rect;
    /// a non-move event outside dismisses it when `close_on_outside` is set:
    /// popups/modals return [`OverlayRoute::Closed`], while pass-through
    /// layers (tooltips) return [`OverlayRoute::ClosedPassThrough`] so the
    /// same event can be delivered to lower layers/base. Without a dismissal
    /// the event is consumed when a modal is open.
    pub fn route_mouse(&mut self, event: MouseEvent) -> OverlayRoute<F> {
        let Some(top) = self.layers.last() else {
            return OverlayRoute::Base;
        };
        if top.rect.contains(event.x, event.y) {
            return OverlayRoute::Layer(top.id);
        }
        if matches!(event.kind, MouseKind::Move) {
            return if self.has_modal() {
                OverlayRoute::Consumed
            } else {
                OverlayRoute::Base
            };
        }
        let dismissing_kind = matches!(
            event.kind,
            MouseKind::Down(_)
                | MouseKind::ScrollUp
                | MouseKind::ScrollDown
                | MouseKind::ScrollLeft
                | MouseKind::ScrollRight
        ) || (top.kind == OverlayKind::Tooltip
            && matches!(event.kind, MouseKind::Drag(_)));
        if dismissing_kind && top.policy.close_on_outside {
            let pass_through = top.policy.pass_through;
            let closed = self.close_top().expect("top layer exists");
            return if pass_through {
                OverlayRoute::ClosedPassThrough(closed)
            } else {
                OverlayRoute::Closed(closed)
            };
        }
        if self.has_modal() {
            OverlayRoute::Consumed
        } else {
            OverlayRoute::Base
        }
    }

    /// Handle a window resize: close layers whose policy says so and
    /// reposition remaining layers inside `bounds`. Returns closed layers.
    pub fn on_resize(&mut self, bounds: Rect) -> Vec<ClosedLayer<F>> {
        let mut closed = Vec::new();
        let mut i = self.layers.len();
        while i > 0 {
            i -= 1;
            if self.layers[i].policy.close_on_resize {
                closed.push(self.remove_at(i));
            } else {
                let layer = &mut self.layers[i];
                let size = (layer.rect.w, layer.rect.h);
                layer.rect = place_overlay(layer.anchor, size, bounds, layer.placement, layer.gap);
            }
        }
        closed
    }

    /// Handle window focus loss: close layers whose policy says so.
    pub fn on_blur(&mut self) -> Vec<ClosedLayer<F>> {
        let mut closed = Vec::new();
        let mut i = self.layers.len();
        while i > 0 {
            i -= 1;
            if self.layers[i].policy.close_on_blur {
                closed.push(self.remove_at(i));
            }
        }
        closed
    }

    /// Paint layers bottom to top. Before each layer, its
    /// [`OverlayPolicy::backdrop`] is applied to the whole `bounds`, then
    /// `draw` is invoked to render the layer content on top.
    pub fn paint(
        &self,
        view: &mut View<'_>,
        bounds: Rect,
        mut draw: impl FnMut(&OverlayLayer<F>, &mut View<'_>),
    ) {
        for layer in &self.layers {
            layer
                .policy
                .backdrop
                .apply_for_layer(view, bounds, layer.rect);
            draw(layer, view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MouseButton;
    use crate::buffer::Buffer;
    use crate::color::Color;
    use crate::lines::Line;
    use crate::style::Style;

    fn mouse(x: u16, y: u16, kind: MouseKind) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac: 0,
            y_frac: 0,
            kind,
            clicks: match kind {
                MouseKind::Down(_) => 1,
                _ => 0,
            },
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    #[test]
    fn place_overlay_flips_and_clamps() {
        let bounds = Rect::new(0, 0, 40, 12);
        let anchor = Rect::new(10, 9, 8, 2);
        let below = place_overlay(anchor, (12, 5), bounds, PopupPlacement::Below, 1);
        // Not enough room below -> flips above.
        assert!(below.y + below.h < anchor.y);
        assert!(bounds.contains(below.x, below.y));
        assert!(below.right() <= bounds.right());
        assert!(below.bottom() <= bounds.bottom());

        let near_right = Rect::new(35, 4, 4, 1);
        let right = place_overlay(near_right, (12, 4), bounds, PopupPlacement::Right, 1);
        assert!(right.x < near_right.x);

        let huge = place_overlay(anchor, (100, 100), bounds, PopupPlacement::Below, 1);
        assert_eq!((huge.w, huge.h), (40, 12));
        assert_eq!((huge.x, huge.y), (0, 0));

        let centered = place_overlay(Rect::default(), (20, 6), bounds, PopupPlacement::Center, 0);
        assert_eq!((centered.x, centered.y), (10, 3));
    }

    #[test]
    fn layer_stack_routes_and_restores_focus() {
        let bounds = Rect::new(0, 0, 50, 20);
        let mut stack: LayerStack<u32> = LayerStack::new();
        let modal = stack.open(bounds, OverlaySpec::modal((20, 8)), Some(1));
        let field = Rect::new(2, 2, 10, 1);
        let popup = stack.open(
            bounds,
            OverlaySpec::popup(field, (12, 4), PopupPlacement::Below).gap(1),
            Some(2),
        );
        assert!(stack.has_modal());
        assert_eq!(stack.len(), 2);
        let popup_rect = stack.get(popup).unwrap().rect;

        // Inside popup -> Layer(popup).
        let inside = mouse(popup_rect.x, popup_rect.y, MouseKind::Move);
        assert_eq!(stack.route_mouse(inside), OverlayRoute::Layer(popup));

        // An outside Up (for example the release of the press that opened the
        // popup) must not dismiss it; presses/wheel do. A modal underneath
        // blocks it instead of passing it to the base UI.
        let up_outside = mouse(0, 0, MouseKind::Up(MouseButton::Left));
        assert_eq!(stack.route_mouse(up_outside), OverlayRoute::Consumed);
        assert_eq!(stack.len(), 2);

        // Outside click closes popup and returns its restore token.
        let outside = mouse(0, 0, MouseKind::Down(MouseButton::Left));
        match stack.route_mouse(outside) {
            OverlayRoute::Closed(c) => {
                assert_eq!(c.layer, popup);
                assert_eq!(c.restore_focus, Some(2));
            }
            other => panic!("unexpected route: {other:?}"),
        }
        assert_eq!(stack.top().unwrap().id, modal);

        // Modal blocks outside clicks and keys are delivered to it.
        assert_eq!(stack.route_mouse(outside), OverlayRoute::Consumed);
        assert_eq!(stack.route_key(Key::Down), OverlayRoute::Layer(modal));
        match stack.route_key(Key::Esc) {
            OverlayRoute::Closed(c) => {
                assert_eq!(c.layer, modal);
                assert_eq!(c.restore_focus, Some(1));
            }
            other => panic!("unexpected route: {other:?}"),
        }
        assert!(stack.is_empty());
        assert_eq!(stack.route_key(Key::Enter), OverlayRoute::Base);
    }

    #[test]
    fn resize_and_blur_apply_policies() {
        let bounds = Rect::new(0, 0, 50, 20);
        let mut stack: LayerStack<()> = LayerStack::new();
        let modal = stack.open(bounds, OverlaySpec::modal((20, 8)), None);
        let popup = stack.open(
            bounds,
            OverlaySpec::popup(Rect::new(5, 15, 8, 1), (10, 4), PopupPlacement::Below),
            None,
        );
        let closed = stack.on_resize(Rect::new(0, 0, 30, 10));
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].layer, popup);
        assert_eq!(stack.top().unwrap().id, modal);
        // Modal stays and is re-centered into the smaller bounds.
        let r = stack.top().unwrap().rect;
        assert_eq!((r.x, r.y), (5, 1));

        stack.open(
            Rect::new(0, 0, 30, 10),
            OverlaySpec::tooltip(Rect::new(1, 1, 2, 1), (8, 2), PopupPlacement::Below),
            None,
        );
        let closed = stack.on_blur();
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].kind, OverlayKind::Tooltip);
        assert_eq!(stack.len(), 1);
    }

    #[test]
    fn tooltip_outside_events_pass_through_while_popups_consume() {
        let bounds = Rect::new(0, 0, 40, 12);
        let mut stack: LayerStack<()> = LayerStack::new();
        let anchor = Rect::new(14, 4, 4, 1);
        let tooltip = stack.open(
            bounds,
            OverlaySpec::tooltip(anchor, (10, 2), PopupPlacement::Below).gap(1),
            None,
        );
        let tip_rect = stack.get(tooltip).unwrap().rect;
        let outside = mouse(tip_rect.right() + 1, 0, MouseKind::Down(MouseButton::Left));
        match stack.route_mouse(outside) {
            OverlayRoute::ClosedPassThrough(c) => {
                assert_eq!(c.layer, tooltip);
                assert_eq!(c.kind, OverlayKind::Tooltip);
            }
            other => panic!("expected ClosedPassThrough, got {other:?}"),
        }
        assert!(stack.is_empty());
        // Re-routing the same event now reaches base.
        assert_eq!(stack.route_mouse(outside), OverlayRoute::Base);

        // Outside wheel and drag also close + pass through.
        for kind in [MouseKind::ScrollDown, MouseKind::Drag(MouseButton::Left)] {
            let id = stack.open(
                bounds,
                OverlaySpec::tooltip(anchor, (10, 2), PopupPlacement::Below).gap(1),
                None,
            );
            let event = mouse(0, 0, kind);
            match stack.route_mouse(event) {
                OverlayRoute::ClosedPassThrough(c) => assert_eq!(c.layer, id),
                other => panic!("expected ClosedPassThrough for {kind:?}, got {other:?}"),
            }
            assert_eq!(stack.route_mouse(event), OverlayRoute::Base);
        }

        // A click on the tooltip itself routes to the tooltip layer (not
        // pass-through), so the application can close it without clicking
        // through to underlying content.
        let id = stack.open(
            bounds,
            OverlaySpec::tooltip(anchor, (10, 2), PopupPlacement::Below).gap(1),
            None,
        );
        let inside = mouse(tip_rect.x, tip_rect.y, MouseKind::Down(MouseButton::Left));
        assert_eq!(stack.route_mouse(inside), OverlayRoute::Layer(id));

        // Popups keep close-on-outside without pass-through.
        stack.clear();
        let popup = stack.open(
            bounds,
            OverlaySpec::popup(anchor, (10, 2), PopupPlacement::Below),
            None,
        );
        match stack.route_mouse(outside) {
            OverlayRoute::Closed(c) => assert_eq!(c.layer, popup),
            other => panic!("expected Closed for popup, got {other:?}"),
        }
        assert_eq!(stack.route_mouse(outside), OverlayRoute::Base);
    }

    #[test]
    fn paint_darkens_base_before_modal() {
        let bounds = Rect::new(0, 0, 10, 3);
        let mut buf = Buffer::new(10, 3);
        {
            let mut v = buf.view();
            v.fill_bg(bounds, Color::rgb(100, 200, 100));
            v.print(0, 0, "BASE", Style::new().fg(Color::rgb(200, 200, 200)));
        }
        let mut stack: LayerStack<()> = LayerStack::new();
        stack.open(
            bounds,
            OverlaySpec::modal((2, 1)).policy(OverlayPolicy::modal().backdrop(Backdrop::Dim(0.5))),
            None,
        );
        {
            let mut v = buf.view();
            stack.paint(&mut v, bounds, |layer, view| {
                let mut f = view.region(layer.rect);
                f.fill_char(f.rect(), ' ', Style::new().bg(Color::rgb(10, 20, 30)));
                f.print(0, 0, "M", Style::new());
            });
        }
        // Base background halved (100,200,100 -> 50,100,50), text fg halved too.
        assert_eq!(buf.cell(0, 2).style.bg, Color::rgb(50, 100, 50));
        assert_eq!(buf.cell(0, 0).style.fg, Color::rgb(100, 100, 100));
        // Modal content is drawn on top at the centered rect x=4,y=1.
        assert_eq!(buf.cell(4, 1).ch, 'M');
        assert_eq!(buf.cell(4, 1).style.bg, Color::rgb(10, 20, 30));
    }

    #[test]
    fn paint_darkens_base_rules_and_vectors_but_not_modal_vectors() {
        use crate::vector::{Fill, VectorOp};
        let bounds = Rect::new(0, 0, 12, 6);
        let mut buf = Buffer::new(12, 6);
        let base_vector_color = Color::rgb(100, 200, 80);
        let modal_vector_color = Color::rgb(200, 120, 40);
        let rule = Line::thin(Color::rgb(120, 100, 80));
        {
            let mut v = buf.view();
            v.fill_bg(bounds, Color::rgb(100, 200, 100));
            v.outline(Rect::new(1, 1, 10, 4), rule);
            let mut c = v.vector(Rect::new(2, 2, 3, 2));
            c.fill_rect(0.0, 0.0, 3.0, 2.0, Fill::new(base_vector_color));
        }
        let mut stack: LayerStack<()> = LayerStack::new();
        stack.open(
            bounds,
            OverlaySpec::modal((4, 2)).policy(OverlayPolicy::modal().backdrop(Backdrop::Dim(0.5))),
            None,
        );
        {
            let mut v = buf.view();
            stack.paint(&mut v, bounds, |layer, view| {
                let mut c = view.vector(layer.rect);
                c.fill_rect(
                    0.0,
                    0.0,
                    layer.rect.w as f32,
                    layer.rect.h as f32,
                    Fill::new(modal_vector_color),
                );
            });
        }
        assert_eq!(buf.cell(0, 3).style.bg, Color::rgb(50, 100, 50));
        assert_eq!(
            buf.horizontal_rule(1, 1).unwrap().color,
            Color::rgb(60, 50, 40)
        );
        assert_eq!(buf.vectors().len(), 2);
        // Base vector clipped inside the full-bounds mask: darkened.
        match &buf.vectors()[0].ops[0] {
            VectorOp::Fill { fill, .. } => {
                assert_eq!(fill.color, Color::rgb(50, 100, 40));
            }
            other => panic!("unexpected op: {other:?}"),
        }
        // Modal vector drawn after darken(): keeps its original brightness.
        match &buf.vectors()[1].ops[0] {
            VectorOp::Fill { fill, .. } => assert_eq!(fill.color, modal_vector_color),
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn paint_opaque_backdrop_erases_base_rules_and_vectors() {
        use crate::vector::{Fill, VectorOp};
        let bounds = Rect::new(0, 0, 12, 6);
        let mut buf = Buffer::new(12, 6);
        let base_color = Color::rgb(100, 200, 80);
        let backdrop_style = Style::new().bg(Color::rgb(5, 9, 16));
        let modal_color = Color::rgb(200, 120, 40);
        {
            let mut v = buf.view();
            v.fill_char(bounds, 'x', Style::new().bg(Color::rgb(100, 200, 100)));
            v.print(0, 0, "BASE", Style::new());
            v.outline(Rect::new(1, 1, 10, 4), Line::thin(Color::rgb(120, 100, 80)));
            let mut c = v.vector(Rect::new(2, 2, 3, 2));
            c.fill_rect(0.0, 0.0, 3.0, 2.0, Fill::new(base_color));
        }
        let mut stack: LayerStack<()> = LayerStack::new();
        stack.open(
            bounds,
            OverlaySpec::modal((4, 2))
                .policy(OverlayPolicy::modal().backdrop(Backdrop::Opaque(backdrop_style))),
            None,
        );
        {
            let mut v = buf.view();
            stack.paint(&mut v, bounds, |layer, view| {
                let mut c = view.vector(layer.rect);
                c.fill_rect(
                    0.0,
                    0.0,
                    layer.rect.w as f32,
                    layer.rect.h as f32,
                    Fill::new(modal_color),
                );
            });
        }
        // Base cells are replaced by blank opaque backdrop cells.
        assert_eq!(buf.cell(0, 0).ch, ' ');
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(5, 9, 16));
        assert_eq!(buf.cell(11, 5).ch, ' ');
        assert_eq!(buf.horizontal_rule(1, 1), None);
        assert_eq!(buf.vertical_rule(11, 2), None);
        // Base vector was removed; only the modal vector remains untouched.
        assert_eq!(buf.vectors().len(), 1);
        match &buf.vectors()[0].ops[0] {
            VectorOp::Fill { fill, .. } => assert_eq!(fill.color, modal_color),
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn local_opaque_backdrop_only_covers_layer_rect() {
        let bounds = Rect::new(0, 0, 10, 5);
        let mut buf = Buffer::new(10, 5);
        {
            let mut v = buf.view();
            v.fill_char(bounds, 'x', Style::new().bg(Color::rgb(100, 200, 100)));
            v.outline(bounds, Line::thin(Color::rgb(1, 2, 3)));
        }
        let mut stack: LayerStack<()> = LayerStack::new();
        stack.open(
            bounds,
            OverlaySpec::modal((4, 2)).policy(
                OverlayPolicy::modal()
                    .backdrop(Backdrop::Opaque(Style::new().bg(Color::rgb(5, 9, 16))).local()),
            ),
            None,
        );
        {
            let mut v = buf.view();
            stack.paint(&mut v, bounds, |_layer, _view| {});
        }
        // Modal rect is centered at (3, 1, 4, 2): inside covered, outside kept.
        assert_eq!(buf.cell(3, 1).ch, ' ');
        assert_eq!(buf.cell(3, 1).style.bg, Color::rgb(5, 9, 16));
        assert_eq!(buf.cell(0, 0).ch, 'x');
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(100, 200, 100));
        // Outline on the left edge (boundary x=0) survives.
        assert!(buf.vertical_rule(0, 0).is_some());
    }
}
