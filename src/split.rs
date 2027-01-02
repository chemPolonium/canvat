//! Resizable split panes and divider drag state.
//!
//! A [`SplitState`] divides a rectangle into two panes, by default with a
//! one-cell divider. [`SplitState::overlay_divider`] opts into a zero-cell
//! divider: the panes tile directly and [`SplitState::render_divider`] draws a
//! thin vector rule on their boundary instead of consuming a character row or
//! column. The overlay rule is display-only; [`SplitState::resize_grip`] opts
//! into a 3×1-cell top-right corner grip (left/center/right spaces with `■`
//! U+25A0 in the middle, drawn through the reusable [`render_resize_grip`]
//! helper) as the exclusive mouse handle for hover, dragging and double-click
//! reset, with an optional
//! right-click context menu managed through [`MenuState`]. It tracks a
//! preferred pane size (clamped to configured bounds), supports dragging the divider,
//! double-click reset, keyboard resizing, and collapsing/expanding. The
//! application keeps its focus/layout logic and uses [`SplitState::layout`]
//! for geometry and [`SplitState::render_divider`] for the resize handle.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Rect, ResizeGripState, SplitState, SplitStyle, render_resize_grip};
//!
//! let mut split = SplitState::horizontal(20)
//!     .overlay_divider(true)
//!     .resize_grip(true);
//! let area = Rect::new(0, 0, 60, 10);
//! let layout = split.layout(area);
//! assert_eq!(layout.first.w, 20);
//! assert!(layout.divider.is_empty());
//! assert_eq!(layout.first.right(), layout.second.x);
//! assert_eq!(split.grip_rect(&layout), Some(Rect::new(17, 0, 3, 1)));
//!
//! let mut buf = Buffer::new(60, 10);
//! let mut view = buf.view();
//! split.render_divider(&mut view, &layout, &SplitStyle::default());
//! // Host-managed grips can call the same public helper:
//! let _ = render_resize_grip(
//!     &mut view,
//!     Rect::new(17, 0, 3, 1),
//!     ResizeGripState::Normal,
//! );
//! ```

use crate::app::{
    Key, MouseButton, MouseEvent, MouseKind, PointerShape, ResizeAxes, pointer_shape,
};
use crate::buffer::View;
use crate::color::Color;
use crate::controls::PopupStyle;
use crate::lines::Line;
use crate::menu::{MenuItem, MenuOutcome, MenuPath, MenuState};
use crate::overlay::PopupPlacement;
use crate::rect::Rect;
use crate::style::Style;

const DEFAULT_GRIP_MENU_MAX_WIDTH: u16 = 32;
const DEFAULT_GRIP_MENU_MAX_ROWS: u16 = 8;

/// Glyph drawn in the center cell of the default 3×1 resize grip: `■`
/// (U+25A0). It remains an ordinary single-cell character in normal text.
pub const RESIZE_GRIP_GLYPH: char = '■';
/// Cell width of the default resize grip (`3`: left spacer, center glyph,
/// right spacer).
pub const RESIZE_GRIP_WIDTH: u16 = 3;

const GRIP_NORMAL_FG_LIGHT: Color = Color::hex(0x1B2233);
const GRIP_HOVER_FG_LIGHT: Color = Color::hex(0x155E75);
const GRIP_DRAG_FG_LIGHT: Color = Color::hex(0x92400E);
const GRIP_NORMAL_FG_DARK: Color = Color::hex(0xCBD5E1);
const GRIP_HOVER_FG_DARK: Color = Color::hex(0x56CCF2);
const GRIP_DRAG_FG_DARK: Color = Color::hex(0xFFD166);

/// Visual interaction state for a resize grip drawn with
/// [`render_resize_grip`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeGripState {
    /// Idle grip.
    Normal,
    /// Pointer is hovering over the grip.
    Hovered,
    /// Grip is being dragged / selected.
    Dragging,
}

impl ResizeGripState {
    /// High-contrast foreground color for the center `■` glyph against
    /// `backing` (the derived grip strip background). Light backings use dark
    /// ink/teal/amber tones; dark backings use light silver/cyan/amber tones.
    pub fn fg_on(self, backing: Color) -> Color {
        let (r, g, b) = backing.resolve(crate::color::DEFAULT_BG);
        if luma(r, g, b) >= 128 {
            match self {
                Self::Normal => GRIP_NORMAL_FG_LIGHT,
                Self::Hovered => GRIP_HOVER_FG_LIGHT,
                Self::Dragging => GRIP_DRAG_FG_LIGHT,
            }
        } else {
            match self {
                Self::Normal => GRIP_NORMAL_FG_DARK,
                Self::Hovered => GRIP_HOVER_FG_DARK,
                Self::Dragging => GRIP_DRAG_FG_DARK,
            }
        }
    }

    const fn bold(self) -> bool {
        !matches!(self, Self::Normal)
    }
}

fn luma(r: u8, g: u8, b: u8) -> u32 {
    (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000
}

/// Derive the slightly contrasting 3×1 grip backing from an underlying header
/// background: light headers darken toward black (88%), dark headers lift
/// toward white (+12%). `Color::Reset` resolves through the framework default
/// background.
fn shade_resize_grip_backing(background: Color) -> Color {
    let (r, g, b) = background.resolve(crate::color::DEFAULT_BG);
    if luma(r, g, b) >= 128 {
        let darken = |c: u8| (c as u16 * 88 / 100) as u8;
        Color::rgb(darken(r), darken(g), darken(b))
    } else {
        let lift = |c: u8| (c as u16 + (255 - c as u16) * 12 / 100) as u8;
        Color::rgb(lift(r), lift(g), lift(b))
    }
}

/// Draw canvat's default 3×1 resize grip into `grip`.
///
/// This is the same drawing used by [`SplitState::render_divider`] when
/// [`SplitState::resize_grip`] is enabled, exposed for host-managed grips
/// (for example dock-layout slot/header handles).
///
/// The 3×1 strip at the top-left of `grip` gets a backing background slightly
/// different from the underlying header background (light backgrounds are
/// darkened ~12%, dark backgrounds lifted ~12%; `Color::Reset` uses the
/// framework default background). The left and right cells are spaces; the
/// center cell contains a normal single-cell `■` (U+25A0) with a high-contrast
/// foreground for [`ResizeGripState`] (`Normal`/`Hovered`/`Dragging` change
/// only that foreground plus bold for active states; the backing background is
/// shared across all three cells and states). No global character width or
/// glyph rendering is altered.
///
/// `grip` is normally a 3×1 rectangle; extra width/height beyond that is
/// ignored. Returns `false` when `grip` is narrower than three cells, has zero
/// height, or starts outside the view.
pub fn render_resize_grip(view: &mut View<'_>, grip: Rect, state: ResizeGripState) -> bool {
    if grip.w < RESIZE_GRIP_WIDTH || grip.h == 0 {
        return false;
    }
    if grip.x >= view.width() || grip.y >= view.height() {
        return false;
    }
    let backing = shade_resize_grip_backing(view.cell_at(grip.x, grip.y).style.bg);
    let strip = Rect::new(grip.x, grip.y, RESIZE_GRIP_WIDTH, 1);
    view.fill_char(strip, ' ', Style::new().bg(backing));
    let fg = state.fg_on(backing);
    let style = if state.bold() {
        Style::new().fg(fg).bold()
    } else {
        Style::new().fg(fg)
    };
    let mut glyph = [0u8; 4];
    view.print(
        grip.x.saturating_add(1),
        grip.y,
        RESIZE_GRIP_GLYPH.encode_utf8(&mut glyph),
        style,
    );
    true
}

/// Which axis a split divides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SplitOrientation {
    /// Panes are laid out left-to-right and share the available width; the
    /// divider is a vertical column.
    Horizontal,
    /// Panes are laid out top-to-bottom and share the available height; the
    /// divider is a horizontal row.
    Vertical,
}

/// Which pane the tracked size belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SplitAnchor {
    /// The tracked size is the first (left/top) pane.
    Start,
    /// The tracked size is the second (right/bottom) pane.
    End,
}

/// Geometry produced by [`SplitState::layout`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SplitLayout {
    /// The original input rectangle.
    pub area: Rect,
    /// First pane (left for horizontal, top for vertical).
    pub first: Rect,
    /// Resize handle between the panes.
    ///
    /// By default this is a one-cell row/column between `first` and `second`.
    /// With [`SplitState::overlay_divider`] enabled it is a zero-thickness
    /// boundary rectangle (`w == 0` for horizontal splits, `h == 0` for
    /// vertical splits) positioned on the boundary, while `first` and `second`
    /// tile `area` directly without a gap.
    pub divider: Rect,
    /// Second pane (right for horizontal, bottom for vertical).
    pub second: Rect,
}

/// Result of handling an interaction on a [`SplitState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitEvent {
    /// The divider was dragged or resized and the pane size changed.
    Resized,
    /// A double-click reset the divider to its initial size and expanded it.
    Reset,
    /// The collapsed state changed.
    Collapsed(bool),
    /// A leaf action in the grip's right-click context menu was activated; the
    /// payload is the full root→leaf [`MenuPath`] (use
    /// [`MenuPath::root_index`] for a single-level menu item).
    GripMenuAction(MenuPath),
}

/// Visual styles for the split divider in idle, hovered and dragging states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitStyle {
    /// Idle divider style.
    pub normal: Style,
    /// Pointer hovering over the divider.
    pub hovered: Style,
    /// Divider currently being dragged.
    pub dragging: Style,
}

impl Default for SplitStyle {
    fn default() -> Self {
        Self {
            normal: Style::new().dim(),
            hovered: Style::new().bold(),
            dragging: Style::new().bold().reversed(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SplitDrag {
    start_pos: u16,
    start_size: u16,
}

/// Resizable two-pane split state.
///
/// The tracked axis size belongs to the first pane for start-anchored splits
/// ([`SplitState::horizontal`] / [`SplitState::vertical`]) and to the second
/// pane for end-anchored splits ([`SplitState::horizontal_end`] /
/// [`SplitState::vertical_end`], e.g. a right inspector or bottom report).
/// `min_size` / `max_size` bound the tracked pane, while `min_other` reserves
/// space for the flexible pane. The preferred size is kept when the container
/// shrinks, so the pane grows back when space returns.
///
/// By default the divider consumes one character cell (a row for vertical
/// splits and a column for horizontal splits). Call
/// [`SplitState::overlay_divider`] to tile the panes without a gap and render
/// a thin vector rule on their shared boundary instead; add
/// [`SplitState::resize_grip`] to expose the corner grip as the overlay
/// divider's mouse handle.
#[derive(Clone, Debug)]
pub struct SplitState {
    orientation: SplitOrientation,
    anchor: SplitAnchor,
    size: u16,
    initial: u16,
    min_size: u16,
    max_size: u16,
    min_other: u16,
    collapsed: bool,
    hovered: bool,
    overlay_divider: bool,
    resize_grip: bool,
    grip_menu: MenuState,
    grip_menu_rect: Rect,
    grip_menu_max_width: u16,
    grip_menu_max_rows: u16,
    grip_menu_placement: PopupPlacement,
    grip_menu_gap: u16,
    drag: Option<SplitDrag>,
}

impl Default for SplitState {
    fn default() -> Self {
        Self::horizontal(1)
    }
}

impl SplitState {
    /// Create a split state with explicit orientation, anchor and initial
    /// tracked pane size.
    pub fn new(orientation: SplitOrientation, anchor: SplitAnchor, initial: u16) -> Self {
        Self {
            orientation,
            anchor,
            size: initial,
            initial,
            min_size: 0,
            max_size: u16::MAX,
            min_other: 0,
            collapsed: false,
            hovered: false,
            overlay_divider: false,
            resize_grip: false,
            grip_menu: MenuState::default(),
            grip_menu_rect: Rect::default(),
            grip_menu_max_width: DEFAULT_GRIP_MENU_MAX_WIDTH,
            grip_menu_max_rows: DEFAULT_GRIP_MENU_MAX_ROWS,
            grip_menu_placement: PopupPlacement::Below,
            grip_menu_gap: 0,
            drag: None,
        }
    }

    /// Horizontal split where the first (left) pane has `initial` cells width.
    pub fn horizontal(initial: u16) -> Self {
        Self::new(SplitOrientation::Horizontal, SplitAnchor::Start, initial)
    }

    /// Horizontal split where the second (right) pane has `initial` cells
    /// width (for example a right inspector panel).
    pub fn horizontal_end(initial: u16) -> Self {
        Self::new(SplitOrientation::Horizontal, SplitAnchor::End, initial)
    }

    /// Vertical split where the first (top) pane has `initial` cells height.
    pub fn vertical(initial: u16) -> Self {
        Self::new(SplitOrientation::Vertical, SplitAnchor::Start, initial)
    }

    /// Vertical split where the second (bottom) pane has `initial` cells
    /// height (for example a bottom report panel).
    pub fn vertical_end(initial: u16) -> Self {
        Self::new(SplitOrientation::Vertical, SplitAnchor::End, initial)
    }

    /// Set the minimum size of the tracked pane.
    pub fn min_size(mut self, min: u16) -> Self {
        self.min_size = min;
        if self.max_size < min {
            self.max_size = min;
        }
        self.size = self.size.max(min).min(self.max_size);
        self.initial = self.initial.max(min).min(self.max_size);
        self
    }

    /// Set the maximum size of the tracked pane.
    pub fn max_size(mut self, max: u16) -> Self {
        self.max_size = max.max(self.min_size);
        self.size = self.size.min(self.max_size);
        self.initial = self.initial.min(self.max_size);
        self
    }

    /// Reserve at least `min_other` cells for the non-tracked (flexible) pane.
    pub fn min_other(mut self, min_other: u16) -> Self {
        self.min_other = min_other;
        self
    }

    /// Use a zero-cell overlay divider instead of a one-cell row/column.
    ///
    /// When enabled, [`SplitState::layout`] tiles `first` and `second` directly
    /// without a gap (`first + second == area` along the split axis), and
    /// [`SplitState::render_divider`] draws a thin 1px vector rule on the pane
    /// boundary using the effective [`SplitStyle`] foreground color. The
    /// boundary itself consumes no character cell or glyph row, so the
    /// adjacent panes keep their full content area; an enabled
    /// [`SplitState::resize_grip`] overlays its 3×1 grip strip on the fixed
    /// top-right corner span (first pane for horizontal splits, second pane for
    /// vertical splits).
    ///
    /// The overlay rule is **display-only** and does not intercept the mouse;
    /// there are no near-boundary hit bands. Add
    /// [`SplitState::resize_grip`] to make the 3×1-cell top-right grip the
    /// exclusive hover/drag/double-click-reset handle.
    ///
    /// Divider adjustment stays low priority through
    /// [`SplitState::handle_mouse_low_priority`] (or guarded
    /// [`SplitState::handle_mouse`] calls): clickable content receives events
    /// first outside the grip, while the grip itself always wins even when the
    /// content is claimed.
    pub fn overlay_divider(mut self, enabled: bool) -> Self {
        self.overlay_divider = enabled;
        self
    }

    /// Enable an opt-in corner resize grip for a zero-cell overlay divider.
    ///
    /// Only takes effect with [`SplitState::overlay_divider`] enabled. The
    /// grip occupies a 3×1 cell span at the fixed top-right corner:
    /// - [`SplitOrientation::Horizontal`] (left/right panes, vertical
    ///   boundary): the first pane's top-right three cells
    ///   (`(layout.first.right() - 2, layout.first.y)`), immediately left of
    ///   the divider top.
    /// - [`SplitOrientation::Vertical`] (top/bottom panes, horizontal
    ///   boundary): the second pane's top-right three cells
    ///   (`(layout.second.right() - 2, layout.second.y)`), at the right end of
    ///   the divider.
    ///
    /// It renders a 3×1 grip strip via [`render_resize_grip`]: the left and
    /// right cells are spaces, the center cell is an ordinary single-cell `■`
    /// (U+25A0), and all three cells share a backing background slightly
    /// different from the underlying header background (light headers slightly
    /// darker, dark headers slightly lighter). `Normal` / `Hovered` /
    /// `Dragging` change only the center glyph foreground (plus bold for active
    /// states), using a high-contrast palette independent of `SplitStyle`. It
    /// is the only mouse hit target for the overlay divider; the full 3×1 span
    /// (all three cells, including fractional coordinates) hits. Collapsed
    /// splits and anchor panes narrower than three cells return no grip.
    ///
    /// Disabled by default, leaving the overlay divider display-only with no
    /// grip glyph or mouse interaction.
    pub fn resize_grip(mut self, enabled: bool) -> Self {
        self.resize_grip = enabled;
        self
    }

    /// Whether the overlay corner resize grip is configured on.
    pub const fn has_resize_grip(&self) -> bool {
        self.resize_grip
    }

    /// Configure an optional right-click context menu for the overlay resize
    /// grip.
    ///
    /// The menu reuses [`MenuState`] / [`MenuItem`] semantics (sections,
    /// separators, disabled/danger items, native-style press-drag-release and
    /// keyboard navigation). It is disabled by default and only opens when at
    /// least one item is configured. Right-clicking the grip opens the menu at
    /// the grip without starting a drag; selected item indices are returned as
    /// [`SplitEvent::GripMenuAction`] (or by
    /// [`SplitState::handle_grip_menu_key`]). Use
    /// [`SplitState::render_grip_menu`] to draw it, and
    /// [`SplitState::is_grip_menu_open`] / [`SplitState::grip_menu_rect`] to
    /// query it. An empty item list disables the menu.
    pub fn grip_menu(mut self, items: Vec<MenuItem>) -> Self {
        self.set_grip_menu(items);
        self
    }

    /// Replace the grip context-menu items (`empty` disables the menu and
    /// closes it if open).
    pub fn set_grip_menu(&mut self, items: Vec<MenuItem>) {
        if items.is_empty() {
            self.grip_menu.close();
            self.grip_menu = MenuState::default();
            self.grip_menu_rect = Rect::default();
        } else {
            self.grip_menu.set_items(items);
        }
    }

    /// Underlying grip context-menu state (empty/closed when disabled).
    pub const fn grip_menu_state(&self) -> &MenuState {
        &self.grip_menu
    }

    /// Mutable access to the grip context-menu state.
    pub fn grip_menu_state_mut(&mut self) -> &mut MenuState {
        &mut self.grip_menu
    }

    /// Configure the maximum popup width for the grip context menu (default
    /// `32` cells).
    pub const fn grip_menu_max_width(mut self, width: u16) -> Self {
        self.grip_menu_max_width = width;
        self
    }

    /// Configure the maximum popup rows for the grip context menu (default `8`
    /// rows).
    pub const fn grip_menu_max_rows(mut self, rows: u16) -> Self {
        self.grip_menu_max_rows = rows;
        self
    }

    /// Configure the preferred popup placement for the grip context menu
    /// (default [`PopupPlacement::Below`]; flips/clamps to stay inside the
    /// split area).
    pub const fn grip_menu_placement(mut self, placement: PopupPlacement) -> Self {
        self.grip_menu_placement = placement;
        self
    }

    /// Configure the gap between the grip and its context-menu popup (default
    /// `0`).
    pub const fn grip_menu_gap(mut self, gap: u16) -> Self {
        self.grip_menu_gap = gap;
        self
    }

    /// Whether a grip context menu is configured (non-empty items).
    pub fn is_grip_menu_enabled(&self) -> bool {
        !self.grip_menu.is_empty()
    }

    /// Whether the grip context menu is currently open.
    pub const fn is_grip_menu_open(&self) -> bool {
        self.grip_menu.is_open()
    }

    /// Popup rectangle of the open grip context menu, if any.
    pub const fn grip_menu_rect(&self) -> Option<Rect> {
        if self.grip_menu.is_open() && !self.grip_menu_rect.is_empty() {
            Some(self.grip_menu_rect)
        } else {
            None
        }
    }

    /// Close the grip context menu if it is open. Returns `true` if it was
    /// open.
    pub fn close_grip_menu(&mut self) -> bool {
        let closed = self.grip_menu.close();
        if closed {
            self.grip_menu_rect = Rect::default();
        }
        closed
    }

    /// Open the grip context menu programmatically at the current grip cell
    /// inside `area`. Returns the popup rectangle when opened (or already
    /// open with a valid grip), `None` when the menu is disabled or the grip
    /// has no cell to anchor to.
    pub fn open_grip_menu(&mut self, area: Rect) -> Option<Rect> {
        if self.grip_menu.is_empty() {
            return None;
        }
        let layout = self.layout(area);
        let grip = self.grip_rect(&layout)?;
        self.grip_menu.open();
        self.layout_grip_menu_at(area, grip)
    }

    /// Recompute the open grip context menu's popup geometry for `area`
    /// (useful after resizing). Returns `None` when the menu is closed or the
    /// grip is unavailable (closing the menu in the latter case).
    pub fn layout_grip_menu(&mut self, area: Rect) -> Option<Rect> {
        if !self.grip_menu.is_open() {
            return None;
        }
        let layout = self.layout(area);
        let Some(grip) = self.grip_rect(&layout) else {
            self.close_grip_menu();
            return None;
        };
        self.layout_grip_menu_at(area, grip)
    }

    fn layout_grip_menu_at(&mut self, area: Rect, grip: Rect) -> Option<Rect> {
        if !self.grip_menu.is_open() {
            return None;
        }
        let max_width = self.grip_menu_max_width;
        let max_rows = self.grip_menu_max_rows;
        let placement = self.grip_menu_placement;
        let gap = self.grip_menu_gap;
        let rect = self
            .grip_menu
            .layout(grip, area, max_width, max_rows, placement, gap);
        self.grip_menu_rect = rect;
        Some(rect)
    }

    /// Render the open grip context menu above host content using `style`.
    /// Does nothing when the menu is closed or has no computed rectangle.
    pub fn render_grip_menu(&self, view: &mut View<'_>, style: &PopupStyle) {
        if self.grip_menu.is_open()
            && let Some(rect) = self.grip_menu_rect()
        {
            self.grip_menu.render(view, rect, style);
        }
    }

    /// Handle a key while the grip context menu is open.
    ///
    /// Delegates navigation/typeahead to [`MenuState::handle_key`]: `Esc`
    /// closes submenus one level at a time then the root, arrows/Page/Home/End
    /// move highlight (Right enters, Left leaves submenus), and
    /// `Enter`/`Space` activate leaf actions or enter submenus. Returns the
    /// full root→leaf [`MenuPath`] when an action was activated (the menu
    /// closes in that case); returns `None` for ignored/changed keys or close.
    pub fn handle_grip_menu_key(&mut self, key: Key) -> Option<MenuPath> {
        if !self.grip_menu.is_open() {
            return None;
        }
        match self.grip_menu.handle_key(key) {
            MenuOutcome::Activate(path) => {
                self.grip_menu_rect = Rect::default();
                Some(path)
            }
            MenuOutcome::Close => {
                self.grip_menu_rect = Rect::default();
                None
            }
            MenuOutcome::Ignored | MenuOutcome::Changed => None,
        }
    }

    /// Whether the split uses a zero-cell overlay divider.
    pub const fn is_overlay_divider(&self) -> bool {
        self.overlay_divider
    }

    fn divider_cells(&self) -> u16 {
        if self.overlay_divider { 0 } else { 1 }
    }

    /// Split orientation.
    pub const fn orientation(&self) -> SplitOrientation {
        self.orientation
    }

    /// Which pane the tracked size belongs to.
    pub const fn anchor(&self) -> SplitAnchor {
        self.anchor
    }

    /// Preferred tracked pane size (without the current container clamp).
    pub const fn size(&self) -> u16 {
        self.size
    }

    /// Initial tracked pane size restored by double-click reset.
    pub const fn initial_size(&self) -> u16 {
        self.initial
    }

    /// Configured minimum tracked pane size.
    pub const fn min(&self) -> u16 {
        self.min_size
    }

    /// Configured maximum tracked pane size.
    pub const fn max(&self) -> u16 {
        self.max_size
    }

    /// Configured minimum size reserved for the flexible pane.
    pub const fn other_min(&self) -> u16 {
        self.min_other
    }

    /// Whether the tracked pane is currently collapsed to zero cells.
    pub const fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Whether the pointer is hovering over the divider.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the divider is being dragged.
    pub const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Set the preferred tracked pane size (clamped to configured bounds).
    /// Returns `true` if it changed.
    pub fn set_size(&mut self, size: u16) -> bool {
        let next = size.clamp(self.min_size, self.max_size);
        let changed = next != self.size;
        self.size = next;
        changed
    }

    /// Restore the initial size and expand the pane. Returns `true` if the
    /// effective state changed.
    pub fn reset(&mut self) -> bool {
        let changed = self.size != self.initial || self.collapsed;
        self.size = self.initial;
        self.collapsed = false;
        self.drag = None;
        changed
    }

    /// Collapse or expand the tracked pane. Returns `true` if the state
    /// changed.
    pub fn set_collapsed(&mut self, collapsed: bool) -> bool {
        if self.collapsed == collapsed {
            return false;
        }
        self.collapsed = collapsed;
        self.drag = None;
        true
    }

    /// Toggle the collapsed state. Returns `true` if it changed.
    pub fn toggle_collapsed(&mut self) -> bool {
        self.set_collapsed(!self.collapsed)
    }

    /// Compute pane and divider geometry inside `area`.
    ///
    /// By default the returned rectangles tile `area` minus a one-cell
    /// divider. With [`SplitState::overlay_divider`] enabled there is no
    /// divider cell: `first` and `second` tile `area` directly and `divider`
    /// is a zero-thickness boundary rectangle (`w == 0` for horizontal splits,
    /// `h == 0` for vertical splits). If space is tight, `min_other` wins over
    /// the tracked pane's preferred/minimum size.
    pub fn layout(&self, area: Rect) -> SplitLayout {
        let empty = |rect: Rect| SplitLayout {
            area: rect,
            first: Rect::new(rect.x, rect.y, 0, 0),
            divider: Rect::new(rect.x, rect.y, 0, 0),
            second: Rect::new(rect.x, rect.y, 0, 0),
        };
        if area.is_empty() {
            return empty(area);
        }
        let axis_len = match self.orientation {
            SplitOrientation::Horizontal => area.w,
            SplitOrientation::Vertical => area.h,
        };
        if axis_len == 0 {
            return empty(area);
        }
        let divider_len = self.divider_cells().min(axis_len);
        let room = axis_len - divider_len;
        let sized = if self.collapsed {
            0
        } else {
            let preferred = self.size.clamp(self.min_size, self.max_size);
            preferred.min(room.saturating_sub(self.min_other))
        };
        let other = room - sized;
        let (first_len, second_len) = match self.anchor {
            SplitAnchor::Start => (sized, other),
            SplitAnchor::End => (other, sized),
        };
        match self.orientation {
            SplitOrientation::Horizontal => {
                let first = Rect::new(area.x, area.y, first_len, area.h);
                let divider = Rect::new(area.x + first_len, area.y, divider_len, area.h);
                let second =
                    Rect::new(area.x + first_len + divider_len, area.y, second_len, area.h);
                SplitLayout {
                    area,
                    first,
                    divider,
                    second,
                }
            }
            SplitOrientation::Vertical => {
                let first = Rect::new(area.x, area.y, area.w, first_len);
                let divider = Rect::new(area.x, area.y + first_len, area.w, divider_len);
                let second =
                    Rect::new(area.x, area.y + first_len + divider_len, area.w, second_len);
                SplitLayout {
                    area,
                    first,
                    divider,
                    second,
                }
            }
        }
    }

    /// Split `area` and return only the two pane rectangles.
    pub fn split(&self, area: Rect) -> (Rect, Rect) {
        let layout = self.layout(area);
        (layout.first, layout.second)
    }

    /// Effective tracked pane size inside `area` (respects container and
    /// collapse clamping).
    pub fn effective_size(&self, area: Rect) -> u16 {
        let layout = self.layout(area);
        match self.anchor {
            SplitAnchor::Start => match self.orientation {
                SplitOrientation::Horizontal => layout.first.w,
                SplitOrientation::Vertical => layout.first.h,
            },
            SplitAnchor::End => match self.orientation {
                SplitOrientation::Horizontal => layout.second.w,
                SplitOrientation::Vertical => layout.second.h,
            },
        }
    }

    /// Return the 3×1-cell top-right corner grip span for `layout`, if enabled
    /// and present.
    ///
    /// The grip is fixed at the top-right corner:
    /// - [`SplitOrientation::Horizontal`] (left/right panes, vertical
    ///   boundary): first pane top-right three cells
    ///   `(layout.first.right() - 2, layout.first.y)`, immediately left of the
    ///   top of the divider.
    /// - [`SplitOrientation::Vertical`] (top/bottom panes, horizontal
    ///   boundary): second pane top-right three cells
    ///   `(layout.second.right() - 2, layout.second.y)`, the right end of the
    ///   divider.
    ///
    /// Returns `None` unless both [`SplitState::overlay_divider`] and
    /// [`SplitState::resize_grip`] are enabled, the split is not collapsed,
    /// and the anchor pane has at least three cells of width (and one row of
    /// height) inside `layout.area`.
    pub fn grip_rect(&self, layout: &SplitLayout) -> Option<Rect> {
        if !self.overlay_divider || !self.resize_grip || self.collapsed || layout.area.is_empty() {
            return None;
        }
        let (x, y) = match self.orientation {
            SplitOrientation::Horizontal => {
                if layout.first.is_empty() || layout.first.w < RESIZE_GRIP_WIDTH {
                    return None;
                }
                (
                    layout.first.right().saturating_sub(RESIZE_GRIP_WIDTH),
                    layout.first.y,
                )
            }
            SplitOrientation::Vertical => {
                if layout.second.is_empty() || layout.second.w < RESIZE_GRIP_WIDTH {
                    return None;
                }
                (
                    layout.second.right().saturating_sub(RESIZE_GRIP_WIDTH),
                    layout.second.y,
                )
            }
        };
        let grip = Rect::new(x, y, RESIZE_GRIP_WIDTH, 1);
        (layout.area.contains(grip.x, grip.y)
            && layout
                .area
                .contains(grip.x.saturating_add(RESIZE_GRIP_WIDTH - 1), grip.y))
        .then_some(grip)
    }

    /// True if `event` hits the enabled overlay resize grip in `layout`.
    ///
    /// The full 3×1-cell grip rectangle is the hit target; all three cells
    /// (including fractional coordinates inside them) count as hits. Always
    /// `false` unless [`SplitState::overlay_divider`] and
    /// [`SplitState::resize_grip`] are enabled.
    pub fn hit_grip(&self, layout: &SplitLayout, event: MouseEvent) -> bool {
        self.grip_rect(layout)
            .is_some_and(|grip| grip.contains(event.x, event.y))
    }

    /// Pointer shape for the overlay resize grip in its current interaction
    /// state.
    ///
    /// Returns [`PointerShape::ResizeHorizontal`] via [`pointer_shape`] when a
    /// horizontal split's grip is hovered or being dragged, and
    /// [`PointerShape::ResizeVertical`] for a vertical split. Single-axis
    /// handles ignore `ctrl`/`shift`. Returns [`PointerShape::Arrow`] when the
    /// grip is neither hovered nor dragging, or while its grip context menu is
    /// open. Hosts can pass the event's modifier flags directly and apply the
    /// result to `Context::set_cursor` on mouse move/drag events.
    pub fn grip_pointer_shape(&self, ctrl: bool, shift: bool) -> PointerShape {
        if self.grip_menu.is_open() || (!self.hovered && self.drag.is_none()) {
            return PointerShape::Arrow;
        }
        let axes = match self.orientation {
            SplitOrientation::Horizontal => ResizeAxes::Horizontal,
            SplitOrientation::Vertical => ResizeAxes::Vertical,
        };
        pointer_shape(axes, ctrl, shift)
    }

    fn on_hit_target(&self, layout: &SplitLayout, x: u16, y: u16) -> bool {
        if self.overlay_divider {
            self.grip_rect(layout)
                .is_some_and(|grip| grip.contains(x, y))
        } else {
            !layout.divider.is_empty() && layout.divider.contains(x, y)
        }
    }

    /// True if `(x, y)` hits the divider inside `area`.
    ///
    /// For one-cell dividers this checks the divider cell rectangle. For
    /// overlay dividers only the optional 3×1-cell corner grip at
    /// [`SplitState::grip_rect`] hits; the boundary line itself is
    /// display-only and returns `false` everywhere (including when the grip is
    /// disabled).
    pub fn hit_divider(&self, area: Rect, x: u16, y: u16) -> bool {
        let layout = self.layout(area);
        self.on_hit_target(&layout, x, y)
    }

    /// True if `event` hits the divider inside `area`, using whole-cell
    /// coordinates.
    ///
    /// For one-cell dividers this checks the divider cell rectangle. For
    /// overlay dividers this is equivalent to [`SplitState::hit_grip`] (whole
    /// 3×1 grip span, including any fractional coordinates; no near-boundary or
    /// along-line hit bands).
    pub fn hit_divider_mouse(&self, area: Rect, event: MouseEvent) -> bool {
        let layout = self.layout(area);
        self.on_hit_target(&layout, event.x, event.y)
    }

    fn pointer_axis(&self, event: MouseEvent) -> u16 {
        match self.orientation {
            SplitOrientation::Horizontal => event.x,
            SplitOrientation::Vertical => event.y,
        }
    }

    /// Handle a mouse event against `area`.
    ///
    /// A single left press on the divider starts a drag (continued across
    /// subsequent `Drag` events even outside `area` and ended by `Up`); a
    /// double-click resets the divider to its initial size. For overlay
    /// dividers only the optional 3×1-cell top-right corner grip at
    /// [`SplitState::grip_rect`] is a mouse target (whole 3×1 span, including
    /// fractional coordinates); the boundary line itself ignores hover and
    /// presses.
    ///
    /// When a right-click grip context menu is configured, `Down(Right)` on
    /// the grip opens it instead of starting a drag and returns `None`; while
    /// open, mouse events are routed through [`MenuState`], outside clicks
    /// close it, and an activated item returns
    /// [`SplitEvent::GripMenuAction`] with its full [`MenuPath`]. Use
    /// [`SplitState::handle_grip_menu_key`] for keys while the menu is open.
    ///
    /// Returns a [`SplitEvent`] when the divider/pane size changed or a menu
    /// action was selected.
    ///
    /// This method assumes the divider already owns the pointer. For low
    /// priority routing below tabs/buttons, use
    /// [`SplitState::handle_mouse_low_priority`].
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> Option<SplitEvent> {
        let layout = self.layout(area);
        self.handle_mouse_layout(area, &layout, event)
    }

    fn handle_open_grip_menu_mouse(&mut self, area: Rect, event: MouseEvent) -> Option<SplitEvent> {
        let rect = self.layout_grip_menu(area)?;
        let inside =
            rect.contains(event.x, event.y) || self.grip_menu.contains_point(event.x, event.y);
        match event.kind {
            MouseKind::Down(_) if !inside => {
                self.close_grip_menu();
                None
            }
            _ => {
                let outcome = self.grip_menu.handle_mouse(rect, event);
                match outcome {
                    MenuOutcome::Activate(path) => {
                        self.grip_menu_rect = Rect::default();
                        Some(SplitEvent::GripMenuAction(path))
                    }
                    MenuOutcome::Close => {
                        self.grip_menu_rect = Rect::default();
                        None
                    }
                    MenuOutcome::Ignored | MenuOutcome::Changed => {
                        if !self.grip_menu.is_open() {
                            self.grip_menu_rect = Rect::default();
                        }
                        None
                    }
                }
            }
        }
    }

    fn handle_mouse_layout(
        &mut self,
        area: Rect,
        layout: &SplitLayout,
        event: MouseEvent,
    ) -> Option<SplitEvent> {
        if self.grip_menu.is_open() {
            return self.handle_open_grip_menu_mouse(area, event);
        }
        if matches!(event.kind, MouseKind::Down(MouseButton::Right)) {
            if !self.is_dragging()
                && self.hit_grip(layout, event)
                && self.open_grip_menu(area).is_some()
            {
                self.hovered = true;
            }
            return None;
        }
        let on_divider = self.on_hit_target(layout, event.x, event.y);
        match event.kind {
            MouseKind::Move => {
                self.hovered = on_divider;
                None
            }
            MouseKind::Drag(MouseButton::Left) => {
                let drag = self.drag?;
                let delta = self.pointer_axis(event) as i64 - drag.start_pos as i64;
                let axis_delta = match self.anchor {
                    SplitAnchor::Start => delta,
                    SplitAnchor::End => -delta,
                };
                let target = (drag.start_size as i64 + axis_delta).clamp(0, u16::MAX as i64) as u16;
                let axis_len = match self.orientation {
                    SplitOrientation::Horizontal => area.w,
                    SplitOrientation::Vertical => area.h,
                };
                let max_available = axis_len
                    .saturating_sub(self.divider_cells())
                    .saturating_sub(self.min_other);
                let max_size = self.max_size.min(max_available);
                let min_size = self.min_size.min(max_size);
                let next = target.clamp(min_size, max_size);
                let changed = self.collapsed || self.size != next;
                self.collapsed = false;
                self.size = next;
                changed.then_some(SplitEvent::Resized)
            }
            MouseKind::Down(MouseButton::Left) => {
                self.hovered = on_divider;
                if !on_divider {
                    return None;
                }
                if event.clicks >= 2 {
                    self.reset();
                    Some(SplitEvent::Reset)
                } else {
                    self.drag = Some(SplitDrag {
                        start_pos: self.pointer_axis(event),
                        start_size: if self.collapsed {
                            0
                        } else {
                            self.effective_size(area)
                        },
                    });
                    None
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                self.drag = None;
                self.hovered = on_divider;
                None
            }
            _ => None,
        }
    }

    /// Low-priority variant of [`SplitState::handle_mouse`] for routing
    /// divider adjustment below clickable content.
    ///
    /// Give interactive widgets (tabs, buttons, table headers, ...) the first
    /// chance to handle the event and pass `content_claimed = true` when they
    /// took it. Outside the corner grip, a claimed event while not dragging
    /// clears hover state and is ignored, so clickable content keeps priority
    /// over divider adjustment. Inside the enabled overlay grip, however,
    /// `content_claimed` is ignored and the grip always handles the event
    /// (explicit corner handles take priority over header controls). While
    /// [`SplitState::is_dragging`] is true events still continue the active
    /// drag regardless of `content_claimed` or pointer position until release.
    /// While the grip context menu is open, `content_claimed` is also ignored
    /// so the menu can receive clicks/outside-click dismissal.
    pub fn handle_mouse_low_priority(
        &mut self,
        area: Rect,
        event: MouseEvent,
        content_claimed: bool,
    ) -> Option<SplitEvent> {
        let layout = self.layout(area);
        if content_claimed
            && !self.is_dragging()
            && !self.grip_menu.is_open()
            && !self.hit_grip(&layout, event)
        {
            self.hovered = false;
            return None;
        }
        self.handle_mouse_layout(area, &layout, event)
    }

    /// Handle resize keys for a focused divider.
    ///
    /// Ignored while the grip context menu is open (use
    /// [`SplitState::handle_grip_menu_key`]).
    ///
    /// Left/Up and Right/Down move the divider by one cell in the matching
    /// orientation (`Left`/`Right` for horizontal splits, `Up`/`Down` for
    /// vertical splits), `PageUp`/`PageDown` move it by 10 cells, and
    /// `Home`/`End` jump to the configured minimum/maximum. Returns `true`
    /// when the pane size changed.
    pub fn handle_key(&mut self, key: Key) -> bool {
        if self.grip_menu.is_open() {
            return false;
        }
        let (movement, magnitude) = match (self.orientation, key) {
            (SplitOrientation::Horizontal, Key::Left) | (SplitOrientation::Vertical, Key::Up) => {
                (-1i32, 1i32)
            }
            (SplitOrientation::Horizontal, Key::Right)
            | (SplitOrientation::Vertical, Key::Down) => (1, 1),
            (SplitOrientation::Horizontal, Key::PageUp)
            | (SplitOrientation::Vertical, Key::PageUp) => (-1, 10),
            (SplitOrientation::Horizontal, Key::PageDown)
            | (SplitOrientation::Vertical, Key::PageDown) => (1, 10),
            (SplitOrientation::Horizontal, Key::Home) => (-1, i32::MAX / 2),
            (SplitOrientation::Horizontal, Key::End) => (1, i32::MAX / 2),
            (SplitOrientation::Vertical, Key::Home) => (-1, i32::MAX / 2),
            (SplitOrientation::Vertical, Key::End) => (1, i32::MAX / 2),
            _ => return false,
        };
        let delta = movement.saturating_mul(magnitude);
        let size_delta = match self.anchor {
            SplitAnchor::Start => delta,
            SplitAnchor::End => -delta,
        };
        let current = if self.collapsed {
            0i64
        } else {
            self.size as i64
        };
        let next =
            (current + size_delta as i64).clamp(self.min_size as i64, self.max_size as i64) as u16;
        let changed = self.collapsed || self.size != next;
        self.collapsed = false;
        self.size = next;
        changed
    }

    /// Draw the divider.
    ///
    /// By default this writes `│` for horizontal splits and `─` for vertical
    /// splits into `layout.divider`. With [`SplitState::overlay_divider`]
    /// enabled it instead draws a thin 1px vector rule on the pane boundary
    /// using [`View::hline`] / [`View::vline`] and the effective
    /// [`SplitStyle`] foreground color (`normal`, `hovered` or `dragging`),
    /// without drawing character divider cells.
    ///
    /// When [`SplitState::resize_grip`] is also enabled, the 3×1 span at
    /// [`SplitState::grip_rect`] is drawn by [`render_resize_grip`]: a
    /// slightly contrasting backing strip with spaces in the left/right cells
    /// and a normal single-cell `■` (U+25A0) in the center. Normal / hovered /
    /// dragging change only the center glyph foreground (active states bold),
    /// with colors chosen for contrast against the backing; the boundary rule
    /// still uses the effective [`SplitStyle`] foreground.
    pub fn render_divider(&self, view: &mut View<'_>, layout: &SplitLayout, style: &SplitStyle) {
        let state = if self.drag.is_some() {
            ResizeGripState::Dragging
        } else if self.hovered {
            ResizeGripState::Hovered
        } else {
            ResizeGripState::Normal
        };
        let effective = match state {
            ResizeGripState::Normal => style.normal,
            ResizeGripState::Hovered => style.hovered,
            ResizeGripState::Dragging => style.dragging,
        };
        if self.overlay_divider {
            if layout.area.is_empty() {
                return;
            }
            let line = Line::thin(effective.fg);
            match self.orientation {
                SplitOrientation::Horizontal => {
                    view.vline(layout.divider.x, layout.area.y, layout.area.h, line);
                }
                SplitOrientation::Vertical => {
                    view.hline(layout.area.x, layout.divider.y, layout.area.w, line);
                }
            }
            if let Some(grip) = self.grip_rect(layout) {
                let _ = render_resize_grip(view, grip, state);
            }
            return;
        }
        if layout.divider.is_empty() {
            return;
        }
        match self.orientation {
            SplitOrientation::Horizontal => {
                for y in layout.divider.y..layout.divider.bottom() {
                    view.print(layout.divider.x, y, "│", effective);
                }
            }
            SplitOrientation::Vertical => {
                for x in layout.divider.x..layout.divider.right() {
                    view.print(x, layout.divider.y, "─", effective);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;
    use crate::controls::PopupStyle;

    fn mouse_frac(
        x: u16,
        y: u16,
        x_frac: u8,
        y_frac: u8,
        kind: MouseKind,
        clicks: u8,
    ) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac,
            y_frac,
            kind,
            clicks,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    fn mouse(x: u16, y: u16, kind: MouseKind, clicks: u8) -> MouseEvent {
        mouse_frac(x, y, 0, 0, kind, clicks)
    }

    #[test]
    fn horizontal_split_clamps_and_resets() {
        let mut split = SplitState::horizontal(20).min_size(10).max_size(40);
        let area = Rect::new(1, 1, 50, 10);
        let layout = split.layout(area);
        assert_eq!(layout.first, Rect::new(1, 1, 20, 10));
        assert_eq!(layout.divider, Rect::new(21, 1, 1, 10));
        assert_eq!(layout.second, Rect::new(22, 1, 29, 10));

        // Drag the divider right by 5 cells.
        assert_eq!(
            split.handle_mouse(area, mouse(21, 3, MouseKind::Down(MouseButton::Left), 1)),
            None
        );
        assert_eq!(
            split.handle_mouse(area, mouse(26, 3, MouseKind::Drag(MouseButton::Left), 0)),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 25);
        // Dragging outside the pane still continues, clamped to bounds.
        assert_eq!(
            split.handle_mouse(area, mouse(200, 3, MouseKind::Drag(MouseButton::Left), 0)),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 40);
        assert_eq!(
            split.handle_mouse(area, mouse(200, 3, MouseKind::Up(MouseButton::Left), 0)),
            None
        );
        assert!(!split.is_dragging());

        // Double-click restores the initial size.
        assert_eq!(split.size(), 40);
        assert_eq!(
            split.handle_mouse(area, mouse(41, 3, MouseKind::Down(MouseButton::Left), 2)),
            Some(SplitEvent::Reset)
        );
        assert_eq!(split.size(), 20);
        assert_eq!(split.layout(area).first.w, 20);
    }

    #[test]
    fn end_anchored_split_collapses_and_keyboard_resizes() {
        let mut split = SplitState::horizontal_end(24)
            .min_size(16)
            .max_size(40)
            .min_other(20);
        let area = Rect::new(0, 0, 60, 8);
        let layout = split.layout(area);
        assert_eq!(layout.first.w, 35);
        assert_eq!(layout.divider, Rect::new(35, 0, 1, 8));
        assert_eq!(layout.second, Rect::new(36, 0, 24, 8));

        // Left arrow moves the divider left, increasing the right pane.
        assert!(split.handle_key(Key::Left));
        assert_eq!(split.size(), 25);
        assert!(split.handle_key(Key::Right));
        assert_eq!(split.size(), 24);
        // Home jumps to the maximum tracked size for a right-anchored split.
        assert!(split.handle_key(Key::Home));
        assert_eq!(split.size(), 40);
        assert!(split.handle_key(Key::End));
        assert_eq!(split.size(), 16);

        assert!(split.toggle_collapsed());
        assert!(split.is_collapsed());
        let layout = split.layout(area);
        assert_eq!(layout.second.w, 0);
        assert_eq!(layout.divider.x, 59);
        assert_eq!(layout.first.w, 59);
        assert!(split.toggle_collapsed());
        assert!(!split.is_collapsed());
        assert_eq!(split.layout(area).second.w, 16);

        // Container constraint: min_other reserves 20 cells.
        split.set_size(40);
        let narrow = Rect::new(0, 0, 42, 8);
        assert_eq!(split.layout(narrow).second.w, 21);
    }

    #[test]
    fn vertical_end_split_and_divider_rendering() {
        let split = SplitState::vertical_end(8).min_size(4).max_size(12);
        let area = Rect::new(0, 0, 20, 30);
        let layout = split.layout(area);
        assert_eq!(layout.first, Rect::new(0, 0, 20, 21));
        assert_eq!(layout.divider, Rect::new(0, 21, 20, 1));
        assert_eq!(layout.second, Rect::new(0, 22, 20, 8));

        let mut buf = Buffer::new(20, 30);
        {
            let mut view = buf.view();
            split.render_divider(&mut view, &layout, &SplitStyle::default());
        }
        assert_eq!(buf.cell(0, 21).ch, '─');
        assert_eq!(buf.cell(19, 21).ch, '─');
    }

    #[test]
    fn overlay_divider_tiles_without_gap_and_renders_vector_rule() {
        let area = Rect::new(0, 0, 20, 30);
        let split = SplitState::vertical(8).overlay_divider(true);
        assert!(split.is_overlay_divider());
        let layout = split.layout(area);
        assert_eq!(layout.first, Rect::new(0, 0, 20, 8));
        assert_eq!(layout.divider, Rect::new(0, 8, 20, 0));
        assert_eq!(layout.second, Rect::new(0, 8, 20, 22));
        assert_eq!(layout.first.h + layout.second.h, area.h);
        assert_eq!(layout.first.bottom(), layout.second.y);

        // Default behavior still reserves the one-cell divider row.
        let default_layout = SplitState::vertical(8).layout(area);
        assert_eq!(default_layout.first, Rect::new(0, 0, 20, 8));
        assert_eq!(default_layout.divider, Rect::new(0, 8, 20, 1));
        assert_eq!(default_layout.second, Rect::new(0, 9, 20, 21));

        // Horizontal orientation also opts into a zero-cell column.
        let h_area = Rect::new(2, 3, 30, 5);
        let split_h = SplitState::horizontal(10).overlay_divider(true);
        let h_layout = split_h.layout(h_area);
        assert_eq!(h_layout.first, Rect::new(2, 3, 10, 5));
        assert_eq!(h_layout.divider, Rect::new(12, 3, 0, 5));
        assert_eq!(h_layout.second, Rect::new(12, 3, 20, 5));
        assert_eq!(h_layout.first.w + h_layout.second.w, h_area.w);
        assert_eq!(h_layout.first.right(), h_layout.second.x);

        let style = SplitStyle {
            normal: Style::new().fg(Color::rgb(10, 20, 30)),
            hovered: Style::new().fg(Color::rgb(40, 50, 60)),
            dragging: Style::new().fg(Color::rgb(70, 80, 90)),
        };

        // Vertical split (horizontal separator): cells untouched, rule on the
        // boundary between rows 7 and 8.
        let mut buf = Buffer::new(20, 30);
        {
            let mut view = buf.view();
            view.fill_char(view.rect(), '#', Style::new());
            split.render_divider(&mut view, &layout, &style);
        }
        for y in 0..30 {
            for x in 0..20 {
                assert_eq!(buf.cell(x, y).ch, '#');
            }
        }
        assert_eq!(buf.horizontal_rule(0, 8), Some(Line::thin(style.normal.fg)));
        assert_eq!(
            buf.horizontal_rule(19, 8),
            Some(Line::thin(style.normal.fg))
        );
        assert_eq!(buf.horizontal_rule(0, 7), None);

        // Horizontal split (vertical separator): cells untouched, rule on the
        // boundary between columns 11 and 12.
        let mut buf_h = Buffer::new(32, 8);
        {
            let mut view = buf_h.view();
            view.fill_char(view.rect(), '#', Style::new());
            split_h.render_divider(&mut view, &h_layout, &style);
        }
        for y in 0..8 {
            for x in 0..32 {
                assert_eq!(buf_h.cell(x, y).ch, '#');
            }
        }
        assert_eq!(
            buf_h.vertical_rule(12, 3),
            Some(Line::thin(style.normal.fg))
        );
        assert_eq!(
            buf_h.vertical_rule(12, 7),
            Some(Line::thin(style.normal.fg))
        );
        assert_eq!(buf_h.vertical_rule(12, 2), None);
    }

    #[test]
    fn overlay_resize_grip_defaults_off_and_keeps_one_cell_divider() {
        let area = Rect::new(0, 0, 20, 30);
        let layout = SplitState::vertical(8).overlay_divider(true).layout(area);
        let mut split = SplitState::vertical(8).overlay_divider(true);
        assert!(!split.has_resize_grip());
        assert_eq!(split.grip_rect(&layout), None);
        assert!(!split.hit_grip(&layout, mouse_frac(19, 8, 255, 255, MouseKind::Move, 0)));
        assert!(!split.hit_divider(area, 19, 8));
        assert!(!split.hit_divider_mouse(area, mouse_frac(19, 8, 128, 128, MouseKind::Move, 0)));
        // The display-only overlay line has no near-boundary or along-line hits.
        assert!(!split.hit_divider(area, 5, 8));
        assert!(!split.hit_divider(area, 19, 7));
        assert!(!split.hit_divider_mouse(area, mouse_frac(5, 8, 0, 128, MouseKind::Move, 0)));
        assert_eq!(
            split.handle_mouse(area, mouse_frac(19, 8, 128, 128, MouseKind::Move, 0)),
            None
        );
        assert!(!split.is_hovered());
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(19, 8, 128, 128, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(!split.is_dragging());
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(19, 8, 0, 0, MouseKind::Down(MouseButton::Left), 2)
            ),
            None
        );

        // Default-off rendering leaves every cell untouched (rule only).
        let mut buf = Buffer::new(20, 30);
        {
            let mut view = buf.view();
            view.fill_char(view.rect(), '#', Style::new());
            split.render_divider(&mut view, &layout, &SplitStyle::default());
        }
        for y in 0..30 {
            for x in 0..20 {
                assert_eq!(buf.cell(x, y).ch, '#');
            }
        }

        // Ordinary one-cell dividers keep their glyph and hit rectangle even
        // if resize_grip(true) is configured.
        let normal = SplitState::horizontal(10).resize_grip(true);
        assert!(normal.has_resize_grip());
        let n_area = Rect::new(0, 0, 30, 10);
        let n_layout = normal.layout(n_area);
        assert_eq!(n_layout.divider, Rect::new(10, 0, 1, 10));
        assert_eq!(normal.grip_rect(&n_layout), None);
        assert!(normal.hit_divider(n_area, 10, 3));
        assert!(normal.hit_divider_mouse(n_area, mouse_frac(10, 3, 200, 0, MouseKind::Move, 0)));
        let mut normal = normal;
        assert_eq!(
            normal.handle_mouse(
                n_area,
                mouse_frac(10, 3, 200, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(normal.is_dragging());
        let mut n_buf = Buffer::new(30, 10);
        {
            let mut view = n_buf.view();
            normal.render_divider(&mut view, &n_layout, &SplitStyle::default());
        }
        assert_eq!(n_buf.cell(10, 0).ch, '│');
        assert_eq!(n_buf.cell(10, 9).ch, '│');
    }

    #[test]
    fn overlay_resize_grip_is_always_top_right_and_collapsed_or_empty_is_none() {
        // Horizontal split: grip is at the first pane's top-right three cells, one
        // cell left of the vertical boundary.
        let h_area = Rect::new(2, 3, 30, 8);
        let mut hs = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true);
        let h_layout = hs.layout(h_area);
        assert_eq!(h_layout.first, Rect::new(2, 3, 10, 8));
        assert_eq!(h_layout.second, Rect::new(12, 3, 20, 8));
        assert_eq!(hs.grip_rect(&h_layout), Some(Rect::new(9, 3, 3, 1)));
        for x in [9, 10, 11] {
            assert!(hs.hit_grip(&h_layout, mouse_frac(x, 3, 128, 128, MouseKind::Move, 0)));
        }
        assert!(!hs.hit_grip(&h_layout, mouse_frac(8, 3, 255, 255, MouseKind::Move, 0)));
        assert!(!hs.hit_grip(&h_layout, mouse_frac(12, 3, 0, 0, MouseKind::Move, 0)));
        assert!(hs.toggle_collapsed());
        let h_collapsed = hs.layout(h_area);
        assert!(h_collapsed.first.is_empty());
        assert_eq!(hs.grip_rect(&h_collapsed), None);
        assert!(!hs.hit_grip(
            &h_collapsed,
            mouse_frac(11, 3, 128, 128, MouseKind::Move, 0)
        ));
        assert_eq!(hs.open_grip_menu(h_area), None);
        let mut collapsed_buf = Buffer::new(32, 12);
        {
            let mut view = collapsed_buf.view();
            view.fill_char(view.rect(), '#', Style::new());
            hs.render_divider(&mut view, &h_collapsed, &SplitStyle::default());
        }
        for x in [9, 10, 11] {
            assert_eq!(collapsed_buf.cell(x, 3).ch, '#');
        }
        assert!(hs.toggle_collapsed());
        assert_eq!(
            hs.grip_rect(&hs.layout(h_area)),
            Some(Rect::new(9, 3, 3, 1))
        );

        // Horizontal end anchor: default expanded grip is still first.top-right.
        let mut he = SplitState::horizontal_end(10)
            .overlay_divider(true)
            .resize_grip(true);
        let he_layout = he.layout(Rect::new(0, 0, 30, 6));
        assert_eq!(he_layout.first.w, 20);
        assert_eq!(he.grip_rect(&he_layout), Some(Rect::new(17, 0, 3, 1)));
        assert!(he.toggle_collapsed());
        assert_eq!(he.grip_rect(&he.layout(Rect::new(0, 0, 30, 6))), None);

        // Vertical split: grip is at the second pane's top-right three cells, the
        // right end of the horizontal boundary.
        let v_area = Rect::new(1, 2, 20, 30);
        let mut vs = SplitState::vertical(8)
            .overlay_divider(true)
            .resize_grip(true);
        let v_layout = vs.layout(v_area);
        assert_eq!(v_layout.second, Rect::new(1, 10, 20, 22));
        assert_eq!(vs.grip_rect(&v_layout), Some(Rect::new(18, 10, 3, 1)));
        for x in [18, 19, 20] {
            assert!(vs.hit_grip(&v_layout, mouse_frac(x, 10, 128, 128, MouseKind::Move, 0)));
        }
        assert!(!vs.hit_grip(&v_layout, mouse_frac(17, 10, 255, 255, MouseKind::Move, 0)));
        assert!(!vs.hit_grip(&v_layout, mouse_frac(1, 10, 0, 0, MouseKind::Move, 0)));
        assert!(vs.toggle_collapsed());
        assert_eq!(vs.grip_rect(&vs.layout(v_area)), None);

        // Vertical end anchor behaves the same as vertical start.
        let mut ve = SplitState::vertical_end(4)
            .overlay_divider(true)
            .resize_grip(true);
        let ve_layout = ve.layout(Rect::new(0, 0, 20, 10));
        assert_eq!(ve_layout.second, Rect::new(0, 6, 20, 4));
        assert_eq!(ve.grip_rect(&ve_layout), Some(Rect::new(17, 6, 3, 1)));
        assert!(ve.toggle_collapsed());
        assert_eq!(ve.grip_rect(&ve.layout(Rect::new(0, 0, 20, 10))), None);

        // Empty area/zero-size axis is safe.
        let empty_area = Rect::new(0, 0, 0, 0);
        assert_eq!(hs.grip_rect(&hs.layout(empty_area)), None);
        assert_eq!(vs.grip_rect(&vs.layout(empty_area)), None);
        assert_eq!(hs.grip_rect(&hs.layout(Rect::new(0, 0, 0, 5))), None);
        // A 2-cell-wide grip requires at least a 2-cell-wide anchor pane.
        assert_eq!(hs.grip_rect(&hs.layout(Rect::new(0, 0, 1, 5))), None);
        assert_eq!(vs.grip_rect(&vs.layout(Rect::new(0, 0, 1, 10))), None);
        assert_eq!(hs.grip_rect(&hs.layout(Rect::new(0, 0, 2, 5))), None);
        assert_eq!(vs.grip_rect(&vs.layout(Rect::new(0, 0, 2, 10))), None);
        assert_eq!(
            hs.grip_rect(&hs.layout(Rect::new(0, 0, 3, 5))),
            Some(Rect::new(0, 0, 3, 1))
        );
    }

    fn render_grip(
        width: u16,
        height: u16,
        split: &SplitState,
        layout: &SplitLayout,
        style: &SplitStyle,
        fill: Style,
    ) -> Buffer {
        let mut buf = Buffer::new(width, height);
        {
            let mut view = buf.view();
            view.fill_char(view.rect(), '#', fill);
            split.render_divider(&mut view, layout, style);
        }
        buf
    }

    #[test]
    fn render_resize_grip_public_helper_matches_default_look_and_bounds() {
        use crate::style::Mods;
        let light_bg = Color::rgb(220, 226, 240);
        let base = Style::new().fg(Color::rgb(250, 250, 250)).bg(light_bg);
        let mut buf = Buffer::new(8, 2);
        {
            let mut view = buf.view();
            view.fill_char(view.rect(), '#', base);
            assert!(render_resize_grip(
                &mut view,
                Rect::new(1, 0, 3, 1),
                ResizeGripState::Hovered
            ));
            // Too narrow / zero height / outside: no-op false.
            assert!(!render_resize_grip(
                &mut view,
                Rect::new(1, 1, 2, 1),
                ResizeGripState::Normal
            ));
            assert!(!render_resize_grip(
                &mut view,
                Rect::new(1, 1, 3, 0),
                ResizeGripState::Normal
            ));
            assert!(!render_resize_grip(
                &mut view,
                Rect::new(9, 0, 3, 1),
                ResizeGripState::Normal
            ));
        }
        let backing = Color::rgb(193, 198, 211); // light_bg darkened ~12%
        assert_eq!(buf.cell(1, 0).ch, ' ');
        assert_eq!(buf.cell(2, 0).ch, '■');
        assert_eq!(buf.cell(3, 0).ch, ' ');
        for x in [1, 2, 3] {
            assert_eq!(buf.cell(x, 0).style.bg, backing);
        }
        assert_eq!(
            buf.cell(2, 0).style.fg,
            ResizeGripState::Hovered.fg_on(backing)
        );
        assert!(buf.cell(2, 0).style.mods.contains(Mods::BOLD));
        assert_eq!(buf.cell(1, 0).style.fg, Color::Reset);
        assert_eq!(buf.cell(3, 0).style.fg, Color::Reset);
        assert_eq!(buf.cell(0, 0).ch, '#');
        assert_eq!(buf.cell(0, 0).style, base);
        assert_eq!(buf.cell(4, 0).ch, '#');
        assert_eq!(buf.cell(4, 0).style, base);
        assert_eq!(buf.cell(1, 1).ch, '#');
        assert_eq!(buf.cell(2, 1).ch, '#');
        assert_eq!(buf.cell(3, 1).ch, '#');

        // Dark header backgrounds get a slightly lifted backing and light
        // high-contrast foregrounds; all states differ only in foreground/bold.
        let dark_bg = Color::rgb(11, 13, 17);
        let dark_base = Style::new().fg(Color::rgb(250, 250, 250)).bg(dark_bg);
        let mut dark = Buffer::new(5, 1);
        {
            let mut view = dark.view();
            view.fill_char(view.rect(), '#', dark_base);
            assert!(render_resize_grip(
                &mut view,
                Rect::new(1, 0, 3, 1),
                ResizeGripState::Normal
            ));
        }
        let dark_backing = Color::rgb(40, 42, 45);
        for x in [1, 2, 3] {
            assert_eq!(dark.cell(x, 0).style.bg, dark_backing);
        }
        assert_eq!(dark.cell(2, 0).ch, '■');
        assert_eq!(
            dark.cell(2, 0).style.fg,
            ResizeGripState::Normal.fg_on(dark_backing)
        );
        assert_eq!(
            ResizeGripState::Normal.fg_on(dark_backing),
            Color::hex(0xCBD5E1)
        );
        assert_eq!(
            ResizeGripState::Hovered.fg_on(dark_backing),
            Color::hex(0x56CCF2)
        );
        assert_eq!(
            ResizeGripState::Dragging.fg_on(dark_backing),
            Color::hex(0xFFD166)
        );
        assert_eq!(ResizeGripState::Normal.fg_on(backing), Color::hex(0x1B2233));
        assert_eq!(
            ResizeGripState::Hovered.fg_on(backing),
            Color::hex(0x155E75)
        );
        assert_eq!(
            ResizeGripState::Dragging.fg_on(backing),
            Color::hex(0x92400E)
        );
        assert!(!dark.cell(2, 0).style.mods.contains(Mods::BOLD));
        assert_eq!(dark.cell(1, 0).ch, ' ');
        assert_eq!(dark.cell(3, 0).ch, ' ');
        assert_eq!(dark.cell(0, 0).style, dark_base);
    }

    #[test]
    fn overlay_resize_grip_renders_three_cell_strip_and_state_foregrounds() {
        use crate::style::Mods;
        assert_eq!(RESIZE_GRIP_GLYPH, '■');
        assert_eq!(crate::buffer::char_width(RESIZE_GRIP_GLYPH), 1);
        assert_eq!(crate::text_width("■"), 1);
        assert_eq!(crate::buffer::char_width('◼'), 1);
        assert_eq!(crate::text_width("◼"), 1);
        assert_eq!(RESIZE_GRIP_WIDTH, 3);
        let style = SplitStyle {
            normal: Style::new().fg(Color::rgb(10, 20, 30)).dim(),
            hovered: Style::new().fg(Color::rgb(40, 50, 60)).bold(),
            dragging: Style::new().fg(Color::rgb(70, 80, 90)).bold().reversed(),
        };
        let light_bg = Color::rgb(220, 226, 240);
        let base = Style::new().fg(Color::rgb(250, 250, 250)).bg(light_bg);
        let backing = Color::rgb(193, 198, 211);

        let v_area = Rect::new(0, 0, 20, 30);
        let mut vsplit = SplitState::vertical(8)
            .overlay_divider(true)
            .resize_grip(true);
        let vlayout = vsplit.layout(v_area);
        assert_eq!(vsplit.grip_rect(&vlayout), Some(Rect::new(17, 8, 3, 1)));
        let assert_strip = |buf: &Buffer, fg: Color, bold: bool| {
            assert!(buf.vectors().is_empty());
            let left = buf.cell(17, 8);
            let mid = buf.cell(18, 8);
            let right = buf.cell(19, 8);
            assert_eq!(left.ch, ' ');
            assert_eq!(mid.ch, '■');
            assert_eq!(right.ch, ' ');
            for cell in [left, mid, right] {
                assert_eq!(cell.style.bg, backing);
            }
            assert_eq!(left.style.fg, Color::Reset);
            assert_eq!(right.style.fg, Color::Reset);
            assert_eq!(mid.style.fg, fg);
            assert!(!left.style.mods.contains(Mods::BOLD));
            assert!(!right.style.mods.contains(Mods::BOLD));
            assert_eq!(mid.style.mods.contains(Mods::BOLD), bold);
            assert_eq!(buf.cell(16, 8).ch, '#');
            assert_eq!(buf.cell(16, 8).style, base);
            assert_eq!(buf.cell(20, 8).ch, '#');
            assert_eq!(buf.cell(20, 8).style, base);
            assert_eq!(buf.cell(18, 9).ch, '#');
            assert_eq!(buf.cell(18, 9).style, base);
        };

        let normal_buf = render_grip(21, 30, &vsplit, &vlayout, &style, base);
        assert_strip(&normal_buf, ResizeGripState::Normal.fg_on(backing), false);
        assert_eq!(
            normal_buf.horizontal_rule(0, 8),
            Some(Line::thin(style.normal.fg))
        );

        assert_eq!(
            vsplit.handle_mouse(v_area, mouse_frac(19, 8, 200, 200, MouseKind::Move, 0)),
            None
        );
        assert!(vsplit.is_hovered());
        let hover_buf = render_grip(21, 30, &vsplit, &vlayout, &style, base);
        assert_strip(&hover_buf, ResizeGripState::Hovered.fg_on(backing), true);
        assert_ne!(hover_buf.cell(18, 8).style, normal_buf.cell(18, 8).style);
        assert_eq!(hover_buf.cell(17, 8).style, normal_buf.cell(17, 8).style);
        assert_eq!(hover_buf.cell(19, 8).style, normal_buf.cell(19, 8).style);
        assert_eq!(
            hover_buf.horizontal_rule(0, 8),
            Some(Line::thin(style.hovered.fg))
        );

        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 8, 255, 255, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(vsplit.is_dragging());
        let drag_buf = render_grip(21, 30, &vsplit, &vlayout, &style, base);
        assert_strip(&drag_buf, ResizeGripState::Dragging.fg_on(backing), true);
        assert_ne!(drag_buf.cell(18, 8).style, normal_buf.cell(18, 8).style);
        assert_ne!(drag_buf.cell(18, 8).style, hover_buf.cell(18, 8).style);
        assert_eq!(drag_buf.cell(17, 8).style, normal_buf.cell(17, 8).style);
        assert_eq!(
            drag_buf.horizontal_rule(0, 8),
            Some(Line::thin(style.dragging.fg))
        );
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 8, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert!(!vsplit.is_dragging());

        assert_eq!(
            vsplit.handle_mouse(v_area, mouse_frac(0, 0, 0, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!vsplit.is_hovered());

        // A dark header background gets a slightly lifted backing and light
        // center glyph; all three cells share the same backing.
        let dark_bg = Color::rgb(11, 13, 17);
        let dark_style = Style::new().fg(Color::rgb(250, 250, 250)).bg(dark_bg);
        let dark_backing = Color::rgb(40, 42, 45);
        let mut colored = Buffer::new(21, 30);
        {
            let mut view = colored.view();
            view.fill_char(view.rect(), '#', dark_style);
            vsplit.render_divider(&mut view, &vlayout, &style);
        }
        for x in [17, 18, 19] {
            assert_eq!(colored.cell(x, 8).style.bg, dark_backing);
        }
        assert_eq!(colored.cell(17, 8).ch, ' ');
        assert_eq!(colored.cell(18, 8).ch, '■');
        assert_eq!(colored.cell(19, 8).ch, ' ');
        assert_eq!(
            colored.cell(18, 8).style.fg,
            ResizeGripState::Normal.fg_on(dark_backing)
        );
        assert_eq!(colored.cell(16, 8).style, dark_style);

        // Horizontal split renders the same 3×1 strip at first pane top-right,
        // leaving adjacent cells and divider rule intact.
        let h_area = Rect::new(2, 3, 30, 8);
        let hsplit = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true);
        let hlayout = hsplit.layout(h_area);
        assert_eq!(hsplit.grip_rect(&hlayout), Some(Rect::new(9, 3, 3, 1)));
        let hbuf = render_grip(32, 10, &hsplit, &hlayout, &style, base);
        assert!(hbuf.vectors().is_empty());
        assert_eq!(hbuf.cell(9, 3).ch, ' ');
        assert_eq!(hbuf.cell(10, 3).ch, '■');
        assert_eq!(hbuf.cell(11, 3).ch, ' ');
        for x in [9, 10, 11] {
            assert_eq!(hbuf.cell(x, 3).style.bg, backing);
        }
        assert_eq!(
            hbuf.cell(10, 3).style.fg,
            ResizeGripState::Normal.fg_on(backing)
        );
        assert_eq!(hbuf.cell(8, 3).ch, '#');
        assert_eq!(hbuf.cell(8, 3).style, base);
        assert_eq!(hbuf.cell(12, 3).ch, '#');
        assert_eq!(hbuf.cell(12, 3).style, base);
        assert_eq!(hbuf.vertical_rule(12, 3), Some(Line::thin(style.normal.fg)));
    }

    #[test]
    fn pointer_shape_axes_and_grip_pointer_shape_cover_modifiers() {
        use crate::app::{PointerShape, ResizeAxes, pointer_shape};

        for (ctrl, shift) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(
                pointer_shape(ResizeAxes::Horizontal, ctrl, shift),
                PointerShape::ResizeHorizontal
            );
            assert_eq!(
                pointer_shape(ResizeAxes::Vertical, ctrl, shift),
                PointerShape::ResizeVertical
            );
            assert_eq!(
                PointerShape::for_resize_axes(ResizeAxes::Horizontal, ctrl, shift),
                PointerShape::ResizeHorizontal
            );
        }
        assert_eq!(
            pointer_shape(ResizeAxes::Both, false, false),
            PointerShape::ResizeAll
        );
        assert_eq!(
            pointer_shape(ResizeAxes::Both, true, false),
            PointerShape::ResizeVertical
        );
        assert_eq!(
            pointer_shape(ResizeAxes::Both, false, true),
            PointerShape::ResizeHorizontal
        );
        // Both modifiers cancel the single-axis constraint and fall back to
        // four-way resizing.
        assert_eq!(
            pointer_shape(ResizeAxes::Both, true, true),
            PointerShape::ResizeAll
        );

        let h_area = Rect::new(0, 0, 30, 10);
        let mut hsplit = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true);
        assert_eq!(hsplit.grip_pointer_shape(false, false), PointerShape::Arrow);
        assert_eq!(hsplit.grip_pointer_shape(true, true), PointerShape::Arrow);

        assert_eq!(
            hsplit.handle_mouse(h_area, mouse_frac(9, 0, 128, 128, MouseKind::Move, 0)),
            None
        );
        assert!(hsplit.is_hovered());
        for (ctrl, shift) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(
                hsplit.grip_pointer_shape(ctrl, shift),
                PointerShape::ResizeHorizontal
            );
        }
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(9, 0, 0, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(hsplit.is_dragging());
        // Active drag keeps the resize shape even when the pointer leaves the
        // grip cell.
        assert_eq!(
            hsplit.handle_mouse(h_area, mouse_frac(0, 0, 0, 0, MouseKind::Move, 0)),
            None
        );
        assert!(hsplit.is_dragging());
        assert_eq!(
            hsplit.grip_pointer_shape(false, false),
            PointerShape::ResizeHorizontal
        );
        assert_eq!(
            hsplit.grip_pointer_shape(true, true),
            PointerShape::ResizeHorizontal
        );
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(0, 0, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert_eq!(hsplit.grip_pointer_shape(false, false), PointerShape::Arrow);

        let v_area = Rect::new(0, 0, 20, 30);
        let mut vsplit = SplitState::vertical(8)
            .overlay_divider(true)
            .resize_grip(true);
        assert_eq!(vsplit.grip_pointer_shape(false, false), PointerShape::Arrow);
        assert_eq!(
            vsplit.handle_mouse(v_area, mouse_frac(19, 8, 128, 128, MouseKind::Move, 0)),
            None
        );
        assert!(vsplit.is_hovered());
        for (ctrl, shift) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(
                vsplit.grip_pointer_shape(ctrl, shift),
                PointerShape::ResizeVertical
            );
        }
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 8, 0, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert_eq!(
            vsplit.grip_pointer_shape(false, false),
            PointerShape::ResizeVertical
        );
        assert_eq!(
            vsplit.grip_pointer_shape(true, true),
            PointerShape::ResizeVertical
        );
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(0, 0, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert_eq!(vsplit.grip_pointer_shape(false, false), PointerShape::Arrow);

        // While the right-click grip menu is open, avoid returning a stale
        // resize shape.
        hsplit.set_grip_menu(vec![MenuItem::action("Close")]);
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(9, 0, 0, 0, MouseKind::Down(MouseButton::Right), 1)
            ),
            None
        );
        assert!(hsplit.is_grip_menu_open());
        assert_eq!(hsplit.grip_pointer_shape(false, false), PointerShape::Arrow);
    }

    #[test]
    fn overlay_resize_grip_hit_is_whole_span_and_line_is_display_only() {
        let h_area = Rect::new(2, 3, 30, 8);
        let hsplit = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true);
        let hlayout = hsplit.layout(h_area);
        assert_eq!(hsplit.grip_rect(&hlayout), Some(Rect::new(9, 3, 3, 1)));
        for x in [9, 10, 11] {
            for (x_frac, y_frac) in [(0, 0), (255, 0), (0, 255), (255, 255), (128, 128)] {
                let event = mouse_frac(x, 3, x_frac, y_frac, MouseKind::Move, 0);
                assert!(hsplit.hit_grip(&hlayout, event));
                assert!(hsplit.hit_divider_mouse(h_area, event));
            }
            assert!(hsplit.hit_divider(h_area, x, 3));
        }
        assert!(hsplit.hit_grip(
            &hlayout,
            mouse_frac(11, 3, 255, 255, MouseKind::Down(MouseButton::Left), 1)
        ));

        // No near-boundary band and no hits along the divider line or the
        // second pane's adjacent top-left cell.
        for (x, y, x_frac, y_frac) in [
            (8, 3, 255, 0),
            (12, 3, 0, 0),
            (9, 2, 0, 255),
            (11, 4, 0, 0),
            (10, 7, 128, 128),
            (12, 4, 128, 0),
            (7, 3, 255, 128),
        ] {
            let event = mouse_frac(x, y, x_frac, y_frac, MouseKind::Move, 0);
            assert!(!hsplit.hit_grip(&hlayout, event));
            assert!(!hsplit.hit_divider_mouse(h_area, event));
            assert!(!hsplit.hit_divider(h_area, x, y));
        }

        // Vertical split grip is the bottom/right pane's top-right three cells.
        let v_area = Rect::new(1, 2, 20, 30);
        let vsplit = SplitState::vertical(8)
            .overlay_divider(true)
            .resize_grip(true);
        let vlayout = vsplit.layout(v_area);
        assert_eq!(vsplit.grip_rect(&vlayout), Some(Rect::new(18, 10, 3, 1)));
        for x in [18, 19, 20] {
            for (x_frac, y_frac) in [(0, 0), (255, 0), (0, 255), (255, 255)] {
                let event = mouse_frac(x, 10, x_frac, y_frac, MouseKind::Move, 0);
                assert!(vsplit.hit_grip(&vlayout, event));
                assert!(vsplit.hit_divider_mouse(v_area, event));
            }
            assert!(vsplit.hit_divider(v_area, x, 10));
        }
        for (x, y, x_frac, y_frac) in [
            (18, 9, 0, 255),
            (20, 11, 0, 0),
            (17, 10, 255, 0),
            (20, 8, 0, 0),
            (1, 10, 0, 0),
            (10, 10, 128, 128),
        ] {
            let event = mouse_frac(x, y, x_frac, y_frac, MouseKind::Move, 0);
            assert!(!vsplit.hit_grip(&vlayout, event));
            assert!(!vsplit.hit_divider_mouse(v_area, event));
            assert!(!vsplit.hit_divider(v_area, x, y));
        }
    }

    #[test]
    fn overlay_resize_grip_hover_drag_reset_and_capture() {
        let h_area = Rect::new(0, 0, 30, 10);
        let mut hsplit = SplitState::horizontal(10)
            .min_size(4)
            .max_size(20)
            .overlay_divider(true)
            .resize_grip(true);
        assert_eq!(
            hsplit.grip_rect(&hsplit.layout(h_area)),
            Some(Rect::new(7, 0, 3, 1))
        );

        // Hover anywhere in the whole grip cell (including fractional edges).
        assert_eq!(
            hsplit.handle_mouse(h_area, mouse_frac(9, 0, 255, 255, MouseKind::Move, 0)),
            None
        );
        assert!(hsplit.is_hovered());

        // The divider line away from the grip no longer hovers or drags.
        assert_eq!(
            hsplit.handle_mouse(h_area, mouse_frac(10, 5, 128, 0, MouseKind::Move, 0)),
            None
        );
        assert!(!hsplit.is_hovered());
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(10, 5, 0, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(!hsplit.is_dragging());

        // Press inside the grip starts a drag; dragging outside the area keeps
        // the drag captured and clamps to max_size.
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(9, 0, 200, 100, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(hsplit.is_dragging());
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse(300, 100, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(hsplit.size(), 20);
        assert_eq!(
            hsplit.handle_mouse(h_area, mouse(300, 100, MouseKind::Up(MouseButton::Left), 0)),
            None
        );
        assert!(!hsplit.is_dragging());

        // Double-click the moved grip cell resets to the initial size.
        let moved = hsplit.layout(h_area);
        assert_eq!(hsplit.grip_rect(&moved), Some(Rect::new(17, 0, 3, 1)));
        assert_eq!(
            hsplit.handle_mouse(
                h_area,
                mouse_frac(19, 0, 255, 128, MouseKind::Down(MouseButton::Left), 2)
            ),
            Some(SplitEvent::Reset)
        );
        assert_eq!(hsplit.size(), 10);
        assert_eq!(hsplit.layout(h_area).first.w, 10);

        // Vertical split behaves the same way.
        let v_area = Rect::new(0, 0, 20, 30);
        let mut vsplit = SplitState::vertical(8)
            .min_size(4)
            .max_size(12)
            .overlay_divider(true)
            .resize_grip(true);
        assert_eq!(
            vsplit.grip_rect(&vsplit.layout(v_area)),
            Some(Rect::new(17, 8, 3, 1))
        );
        assert_eq!(
            vsplit.handle_mouse(v_area, mouse_frac(19, 8, 255, 255, MouseKind::Move, 0)),
            None
        );
        assert!(vsplit.is_hovered());
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 8, 0, 0, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert!(vsplit.is_dragging());
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 10, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(vsplit.size(), 10);
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 10, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert!(!vsplit.is_dragging());
        assert_eq!(
            vsplit.handle_mouse(
                v_area,
                mouse_frac(19, 10, 128, 200, MouseKind::Down(MouseButton::Left), 2)
            ),
            Some(SplitEvent::Reset)
        );
        assert_eq!(vsplit.size(), 8);
        assert_eq!(vsplit.layout(v_area).second.y, 8);
    }

    #[test]
    fn overlay_resize_grip_priority_ignores_claimed_content_and_keeps_capture() {
        let v_area = Rect::new(0, 0, 20, 10);
        let mut split = SplitState::vertical_end(4)
            .min_size(1)
            .max_size(8)
            .overlay_divider(true)
            .resize_grip(true);
        let vlayout = split.layout(v_area);
        assert_eq!(vlayout.second.y, 6);
        assert_eq!(split.grip_rect(&vlayout), Some(Rect::new(17, 6, 3, 1)));

        // Away from the grip the boundary line is display-only, whether or not
        // content claimed the pointer.
        let line_away = mouse_frac(5, 6, 0, 128, MouseKind::Move, 0);
        assert!(!split.hit_grip(&vlayout, line_away));
        assert_eq!(
            split.handle_mouse_low_priority(v_area, line_away, false),
            None
        );
        assert!(!split.is_hovered());
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(5, 6, 0, 0, MouseKind::Down(MouseButton::Left), 1),
                false
            ),
            None
        );
        assert!(!split.is_dragging());

        // Claimed content outside the grip keeps priority and clears hover.
        assert_eq!(
            split.handle_mouse(v_area, mouse_frac(19, 6, 128, 128, MouseKind::Move, 0)),
            None
        );
        assert!(split.is_hovered());
        assert_eq!(
            split.handle_mouse_low_priority(v_area, line_away, true),
            None
        );
        assert!(!split.is_hovered());
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(5, 6, 0, 0, MouseKind::Down(MouseButton::Left), 1),
                true
            ),
            None
        );
        assert!(!split.is_dragging());

        // Claimed content inside the grip is ignored: hover and press work.
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(19, 6, 255, 255, MouseKind::Move, 0),
                true
            ),
            None
        );
        assert!(split.is_hovered());
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(19, 6, 255, 255, MouseKind::Down(MouseButton::Left), 1),
                true
            ),
            None
        );
        assert!(split.is_dragging());

        // Once dragging, claimed Drag/Up events continue capture even far from
        // the grip and outside the area until release.
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(10, 7, 0, 0, MouseKind::Drag(MouseButton::Left), 0),
                true
            ),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 3);
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(50, 50, 0, 0, MouseKind::Up(MouseButton::Left), 0),
                true
            ),
            None
        );
        assert!(!split.is_dragging());

        // Claimed double-click on the moved grip resets normally.
        let moved = split.layout(v_area);
        assert_eq!(split.grip_rect(&moved), Some(Rect::new(17, 7, 3, 1)));
        assert_eq!(
            split.handle_mouse_low_priority(
                v_area,
                mouse_frac(19, 7, 200, 100, MouseKind::Down(MouseButton::Left), 2),
                true
            ),
            Some(SplitEvent::Reset)
        );
        assert_eq!(split.size(), 4);
        assert_eq!(split.layout(v_area).second.y, 6);
    }

    #[test]
    fn grip_menu_right_click_renders_and_returns_selected_action() {
        let area = Rect::new(0, 0, 40, 16);
        let items = vec![
            MenuItem::action("Close").hint("C"),
            MenuItem::action("Minimize").hint("M"),
            MenuItem::action("Maximize"),
            MenuItem::separator(),
            MenuItem::action("Danger").danger(),
        ];

        // Default: no right-click menu is configured.
        let mut plain = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true);
        assert!(!plain.is_grip_menu_enabled());
        let right_down = mouse_frac(9, 0, 128, 128, MouseKind::Down(MouseButton::Right), 1);
        assert_eq!(
            plain.handle_mouse_low_priority(area, right_down, true),
            None
        );
        assert!(!plain.is_grip_menu_open());
        assert!(!plain.is_dragging());
        assert_eq!(plain.grip_menu_rect(), None);

        let mut split = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true)
            .grip_menu(items);
        assert!(split.is_grip_menu_enabled());
        assert_eq!(
            split.grip_rect(&split.layout(area)),
            Some(Rect::new(7, 0, 3, 1))
        );

        // Right-click on the grip opens the menu, does not start a drag, and
        // even wins over content_claimed through the low-priority path.
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, true),
            None
        );
        assert!(split.is_grip_menu_open());
        assert!(!split.is_dragging());
        assert_eq!(split.size(), 10);
        let rect = split.grip_menu_rect().expect("open grip menu rect");
        assert!(area.contains(rect.x, rect.y));
        assert_eq!(rect.h, 5);

        // Right-button release after opening must not drag or close the menu.
        assert_eq!(
            split.handle_mouse(area, mouse(9, 0, MouseKind::Up(MouseButton::Right), 0)),
            None
        );
        assert!(split.is_grip_menu_open());
        assert!(!split.is_dragging());

        // Render through MenuState / PopupStyle so labels are visible.
        let mut buf = Buffer::new(40, 16);
        {
            let mut view = buf.view();
            split.render_grip_menu(&mut view, &PopupStyle::default());
        }
        assert_eq!(buf.cell(rect.x + 1, rect.y).ch, 'C');
        assert_eq!(buf.cell(rect.x + 1, rect.y + 1).ch, 'M');
        assert_eq!(buf.cell(rect.x + 1, rect.y + 2).ch, 'M');
        assert_eq!(buf.cell(rect.x + 1, rect.y + 4).ch, 'D');

        // Clicking an item (down+up) returns its index and closes the menu.
        let item_row = rect.y + 2; // "Maximize" (index 2)
        assert_eq!(
            split.handle_mouse(
                area,
                mouse(rect.x + 1, item_row, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert_eq!(
            split.handle_mouse(
                area,
                mouse(rect.x + 1, item_row, MouseKind::Up(MouseButton::Left), 0)
            ),
            Some(SplitEvent::GripMenuAction(MenuPath::root(2)))
        );
        assert!(!split.is_grip_menu_open());
        assert_eq!(split.grip_menu_rect(), None);
        assert_eq!(split.size(), 10);
        assert!(!split.is_dragging());

        // Reopen and use native-style press-drag-release across rows.
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, false),
            None
        );
        let rect = split.grip_menu_rect().expect("reopened menu rect");
        assert_eq!(
            split.handle_mouse(
                area,
                mouse(rect.x + 1, rect.y, MouseKind::Down(MouseButton::Left), 1)
            ),
            None
        );
        assert_eq!(
            split.handle_mouse(
                area,
                mouse(
                    rect.x + 1,
                    rect.y + 1,
                    MouseKind::Drag(MouseButton::Left),
                    0
                )
            ),
            None
        );
        assert_eq!(
            split.handle_mouse(
                area,
                mouse(rect.x + 1, rect.y + 1, MouseKind::Up(MouseButton::Left), 0)
            ),
            Some(SplitEvent::GripMenuAction(MenuPath::root(1)))
        );
        assert!(!split.is_grip_menu_open());

        // Clearing the items disables the menu again.
        split.set_grip_menu(Vec::new());
        assert!(!split.is_grip_menu_enabled());
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, false),
            None
        );
        assert!(!split.is_grip_menu_open());
    }

    #[test]
    fn grip_menu_supports_cascading_submenus_and_full_paths() {
        let area = Rect::new(0, 0, 60, 16);
        let items = vec![MenuItem::submenu(
            "More",
            vec![MenuItem::action("Leaf"), MenuItem::action("Other")],
        )];
        let mut split = SplitState::horizontal(10)
            .overlay_divider(true)
            .resize_grip(true)
            .grip_menu(items);
        let right_down = mouse_frac(9, 0, 128, 128, MouseKind::Down(MouseButton::Right), 1);

        // Keyboard: Right enters the submenu, Enter returns the full path.
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, true),
            None
        );
        assert!(split.is_grip_menu_open());
        assert_eq!(split.handle_grip_menu_key(Key::Right), None);
        assert_eq!(
            split.grip_menu_state().open_submenu_path(),
            MenuPath::new([0])
        );
        let child = split
            .grip_menu_state()
            .level_rect(1)
            .expect("submenu opened by Right");
        assert!(!child.is_empty());
        assert_eq!(
            split.handle_grip_menu_key(Key::Enter),
            Some(MenuPath::new([0, 0]))
        );
        assert!(!split.is_grip_menu_open());

        // Mouse: hit testing covers the expanded child even outside the root
        // popup rectangle; releasing over the leaf returns the full path.
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, true),
            None
        );
        let root = split.grip_menu_rect().expect("root rect");
        assert_eq!(
            split.handle_mouse(area, mouse(root.x + 1, root.y, MouseKind::Move, 0)),
            None
        );
        let child = split
            .grip_menu_state()
            .level_rect(1)
            .expect("submenu opened by hover");
        assert!(!root.contains(child.x + 1, child.y));
        assert!(split.grip_menu_state().contains_point(child.x + 1, child.y));
        assert_eq!(
            split.handle_mouse(
                area,
                mouse(child.x + 1, child.y, MouseKind::Up(MouseButton::Left), 0)
            ),
            Some(SplitEvent::GripMenuAction(MenuPath::new([0, 0])))
        );
        assert!(!split.is_grip_menu_open());
    }

    #[test]
    fn grip_menu_keyboard_outside_click_and_left_drag_do_not_conflict() {
        let area = Rect::new(0, 0, 40, 16);
        let items = vec![
            MenuItem::action("Close"),
            MenuItem::action("Minimize"),
            MenuItem::action("Maximize"),
        ];
        let mut split = SplitState::horizontal(10)
            .min_size(4)
            .max_size(20)
            .overlay_divider(true)
            .resize_grip(true)
            .grip_menu(items);
        let right_down = mouse_frac(9, 0, 128, 128, MouseKind::Down(MouseButton::Right), 1);

        // Right-click opens; arrow navigation + Enter returns the action.
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, true),
            None
        );
        assert!(split.is_grip_menu_open());
        assert_eq!(split.handle_grip_menu_key(Key::Down), None);
        assert_eq!(
            split.handle_grip_menu_key(Key::Enter),
            Some(MenuPath::root(1))
        );
        assert!(!split.is_grip_menu_open());
        assert_eq!(split.grip_menu_rect(), None);

        // Esc closes without an action; resize keys are ignored while open.
        assert_eq!(split.handle_mouse(area, right_down), None);
        assert!(split.is_grip_menu_open());
        assert!(!split.handle_key(Key::Left));
        assert_eq!(split.size(), 10);
        assert_eq!(split.handle_grip_menu_key(Key::Esc), None);
        assert!(!split.is_grip_menu_open());

        // Outside left click closes the menu and is consumed even when claimed.
        assert_eq!(
            split.handle_mouse_low_priority(area, right_down, false),
            None
        );
        assert!(split.is_grip_menu_open());
        assert_eq!(
            split.handle_mouse_low_priority(
                area,
                mouse(35, 12, MouseKind::Down(MouseButton::Left), 1),
                true
            ),
            None
        );
        assert!(!split.is_grip_menu_open());
        assert!(!split.is_dragging());

        // Right-click outside also closes the menu.
        assert_eq!(split.handle_mouse(area, right_down), None);
        assert!(split.is_grip_menu_open());
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(35, 12, 0, 0, MouseKind::Down(MouseButton::Right), 1)
            ),
            None
        );
        assert!(!split.is_grip_menu_open());

        // Left drag / double-click reset are unaffected when the menu is closed.
        assert_eq!(
            split.handle_mouse(area, mouse(9, 0, MouseKind::Down(MouseButton::Left), 1)),
            None
        );
        assert!(split.is_dragging());
        assert!(!split.is_grip_menu_open());
        assert_eq!(
            split.handle_mouse(area, mouse(12, 0, MouseKind::Drag(MouseButton::Left), 0)),
            Some(SplitEvent::Resized)
        );
        assert_eq!(split.size(), 13);
        assert_eq!(
            split.handle_mouse(area, mouse(12, 0, MouseKind::Up(MouseButton::Left), 0)),
            None
        );
        assert!(!split.is_dragging());
        assert_eq!(split.size(), 13);
        assert_eq!(
            split.handle_mouse(
                area,
                mouse_frac(12, 0, 10, 10, MouseKind::Down(MouseButton::Left), 2)
            ),
            Some(SplitEvent::Reset)
        );
        assert_eq!(split.size(), 10);
        assert!(!split.is_grip_menu_open());

        // Right-clicking away from the grip does not open the menu.
        assert_eq!(
            split.handle_mouse(area, mouse(20, 5, MouseKind::Down(MouseButton::Right), 1)),
            None
        );
        assert!(!split.is_grip_menu_open());
        assert!(!split.is_dragging());
    }
}
