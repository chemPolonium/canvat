//! Reusable single-line IDE-style completion popup state and renderer.
//!
//! [`CompletionPopupState`] is independent of [`CodeEditorState`](crate::CodeEditorState)
//! and works with any single-line or multi-line input (for example
//! [`TextInputState`](crate::TextInputState), a command palette or a custom
//! Signal Picker). The caller owns filtering and decides when to open/update
//! the popup; the state owns the selected item, scroll window, visible
//! candidate window, rendering and keyboard/mouse navigation. Mouse wheel
//! over the popup scrolls the visible candidate window by 3 rows without
//! changing the selected index; keyboard/hover/click selection keeps the
//! selected item visible.
//!
//! ```no_run
//! use canvat::{
//!     CompletionItem, CompletionOutcome, CompletionPopupState, CompletionPopupStyle,
//!     KeyEvent, MouseEvent, Rect,
//! };
//!
//! let mut popup = CompletionPopupState::with_items(vec![
//!     CompletionItem::new("EngineSpeed", "EngineSpeed").detail("RPM"),
//!     CompletionItem::new("VehicleSpeed", "VehicleSpeed").detail("km/h"),
//! ]);
//! let anchor = Rect::new(10, 2, 1, 1); // caret cell
//! let bounds = Rect::new(0, 0, 80, 24); // window/panel bounds
//! let style = CompletionPopupStyle::default();
//!
//! // In draw: returns the resolved popup geometry.
//! // let layout = popup.render(view, anchor, bounds, &style);
//!
//! // In update: forward keys while `popup.is_open()`.
//! # let key = KeyEvent { key: canvat::Key::Esc, ctrl: false, alt: false, shift: false };
//! match popup.handle_key(key) {
//!     CompletionOutcome::Accept(index) => { /* apply candidate `index` */ }
//!     CompletionOutcome::Close | CompletionOutcome::Ignored => {}
//!     CompletionOutcome::Changed => {}
//! }
//!
//! // In update: forward mouse events; `popup.popup_rect(anchor, bounds)` or
//! // `popup.hit(anchor, bounds, x, y)` can be used for custom hit tests.
//! # let mouse = MouseEvent { x: 10, y: 3, x_frac: 0, y_frac: 0,
//! #     kind: canvat::MouseKind::Move, clicks: 0, ctrl: false, alt: false,
//! #     shift: false, wheel_x: 0, wheel_y: 0 };
//! let _outcome = popup.handle_mouse(anchor, bounds, mouse);
//! ```

use crate::app::{Key, KeyEvent, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, text_width};
use crate::color::Color;
pub use crate::editor::CompletionItem;
use crate::lines::Line;
use crate::rect::Rect;
use crate::style::Style;

/// Default maximum number of visible candidate rows.
pub const COMPLETION_MAX_ROWS: u16 = 8;
/// Minimum popup width in cells before clamping to bounds.
pub const COMPLETION_MIN_WIDTH: u16 = 10;
const WHEEL_STEP: usize = 3;

/// Visual styles for [`CompletionPopupState::render`].
///
/// The popup fills its resolved rectangle with [`background`](Self::background),
/// highlights the selected row with [`selected`](Self::selected), draws detail
/// text with [`detail`](Self::detail) on unselected rows and
/// [`selected_detail`](Self::selected_detail) on the selected row, and outlines
/// the boundary with [`border`](Self::border) (boundary rules do not consume
/// cells). Callers should keep selected label/detail readable against the
/// selected background (for example via theme-derived styles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompletionPopupStyle {
    /// Base row style (foreground/background) for unselected rows. Filled over
    /// the popup rectangle before drawing candidates.
    pub background: Style,
    /// Boundary rule drawn around the popup rectangle.
    pub border: Line,
    /// Full-row style for the currently selected candidate.
    pub selected: Style,
    /// Style for candidate detail text on the selected row. Must stay
    /// readable against [`selected`](Self::selected)'s background while
    /// remaining visually subordinate to the selected label.
    pub selected_detail: Style,
    /// Style for candidate detail text on unselected rows.
    pub detail: Style,
}

impl Default for CompletionPopupStyle {
    fn default() -> Self {
        Self {
            background: Style::DEFAULT,
            border: Line::thin(Color::Reset),
            selected: Style::new().reversed(),
            selected_detail: Style::new().reversed().italic(),
            detail: Style::new().dim(),
        }
    }
}

/// What a keyboard or mouse event did to a [`CompletionPopupState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompletionOutcome {
    /// The event was not relevant to the popup (caller should handle it).
    #[default]
    Ignored,
    /// Selection or scroll window changed; the popup remains open.
    Changed,
    /// Candidate at this index was accepted (Enter/Tab or left click). The
    /// popup closes; the item remains available via [`CompletionPopupState::item`].
    Accept(usize),
    /// The popup was dismissed (Esc).
    Close,
}

/// Resolved popup geometry and visible window for one anchor/bounds pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompletionPopupLayout {
    /// Popup rectangle in the same coordinate space as the anchor/bounds.
    pub rect: Rect,
    /// First visible candidate index (scroll offset).
    pub first_visible: usize,
    /// Number of visible candidate rows.
    pub visible_rows: u16,
    /// Widest label in cells (used to align detail columns).
    pub label_width: u16,
}

impl CompletionPopupLayout {
    /// Cell rectangle of visible row `row` (`0..visible_rows`).
    pub fn row_rect(&self, row: u16) -> Option<Rect> {
        if row >= self.visible_rows || self.rect.is_empty() {
            return None;
        }
        Some(Rect::new(self.rect.x, self.rect.y + row, self.rect.w, 1))
    }

    /// Candidate index at cell coordinate `(x, y)` inside the popup, if any.
    pub fn item_index_at(&self, x: u16, y: u16) -> Option<usize> {
        if !self.rect.contains(x, y) {
            return None;
        }
        let row = y.checked_sub(self.rect.y)?;
        if row >= self.visible_rows {
            return None;
        }
        Some(self.first_visible + row as usize)
    }
}

/// Reusable completion popup state.
///
/// Callers provide candidates and control when the list opens or is updated;
/// the state tracks the selected index, scroll window, keyboard/mouse
/// navigation and drawing. Mouse-wheel events scroll the visible candidate
/// window independently of the selected index; keyboard/hover/click selection
/// keeps the selected item visible.
///
/// # Example
///
/// ```
/// use canvat::{
///     CompletionItem, CompletionOutcome, CompletionPopupState, MouseEvent, MouseKind, Rect,
/// };
///
/// let items = (0..10)
///     .map(|i| CompletionItem::new(format!("item{i}"), format!("insert{i}")))
///     .collect();
/// let mut popup = CompletionPopupState::with_items(items).with_max_rows(3);
/// let anchor = Rect::new(2, 1, 1, 1);
/// let bounds = Rect::new(0, 0, 40, 12);
/// let rect = popup.popup_rect(anchor, bounds).unwrap();
///
/// // Wheel over the popup scrolls the candidate window by 3 rows; selection stays put.
/// let wheel = MouseEvent {
///     x: rect.x + 1,
///     y: rect.y + 1,
///     x_frac: 0,
///     y_frac: 0,
///     kind: MouseKind::ScrollDown,
///     clicks: 0,
///     ctrl: false,
///     alt: false,
///     shift: false,
///     wheel_x: 0,
///     wheel_y: 0,
/// };
/// assert_eq!(
///     popup.handle_mouse(anchor, bounds, wheel),
///     CompletionOutcome::Changed
/// );
/// assert_eq!(popup.selected(), 0);
/// assert_eq!(popup.scroll_offset(), 3);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionPopupState {
    items: Vec<CompletionItem>,
    selected: usize,
    scroll: usize,
    max_rows: u16,
    open: bool,
    /// True after mouse-wheel scrolling moved the visible window independently
    /// of the selected item; layout then honors `scroll` instead of snapping
    /// the selected item back into view. Any selection/keyboard/click/hover
    /// navigation clears it and keeps the selected item visible again.
    scroll_detached: bool,
}

impl Default for CompletionPopupState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            selected: 0,
            scroll: 0,
            max_rows: COMPLETION_MAX_ROWS,
            open: false,
            scroll_detached: false,
        }
    }
}

impl CompletionPopupState {
    /// Create a closed empty popup with the default 8 visible rows.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an open popup for `items` with the first candidate selected.
    /// Empty `items` produces a closed popup.
    pub fn with_items(items: Vec<CompletionItem>) -> Self {
        let mut state = Self::default();
        state.open(items);
        state
    }

    /// Open the popup (or replace candidates and reopen it), resetting
    /// selection/scroll to the first candidate. Empty `items` closes it.
    pub fn open(&mut self, items: Vec<CompletionItem>) {
        self.items = items;
        self.selected = 0;
        self.scroll = 0;
        self.scroll_detached = false;
        self.open = !self.items.is_empty();
        self.ensure_selected_visible_with(self.visible_capacity());
    }

    /// Replace candidates while preserving open state, selection and scroll
    /// (clamped to the new list). An empty list closes the popup.
    pub fn set_items(&mut self, items: Vec<CompletionItem>) {
        self.items = items;
        if self.items.is_empty() {
            self.open = false;
            self.selected = 0;
            self.scroll = 0;
            self.scroll_detached = false;
            return;
        }
        self.selected = self.selected.min(self.items.len() - 1);
        self.scroll = self.scroll.min(self.items.len() - 1);
        self.ensure_selected_visible_with(self.visible_capacity());
    }

    /// Replace the candidate list and open the popup.
    pub fn set_items_open(&mut self, items: Vec<CompletionItem>) {
        self.open(items);
    }

    /// Close the popup. Keeps the last `items` and selected index available
    /// for inspection/acceptance handling.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// True when the popup is open and has at least one candidate.
    pub fn is_open(&self) -> bool {
        self.open && !self.items.is_empty()
    }

    /// Current candidate list.
    pub fn items(&self) -> &[CompletionItem] {
        &self.items
    }

    /// Candidate at `index`, if present.
    pub fn item(&self, index: usize) -> Option<&CompletionItem> {
        self.items.get(index)
    }

    /// Currently selected candidate index (clamped to the list).
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Currently selected candidate, if any.
    pub fn selected_item(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }

    /// First visible candidate index for the configured row capacity.
    ///
    /// Mouse-wheel scrolling can detach this window from the selected index;
    /// keyboard, hover, click and programmatic selection keeps the selected
    /// candidate visible again.
    pub fn scroll_offset(&self) -> usize {
        self.scroll
    }

    /// Maximum number of visible candidate rows (default 8).
    pub fn max_rows(&self) -> u16 {
        self.max_rows
    }

    /// Set the maximum number of visible rows (minimum 1).
    pub fn set_max_rows(&mut self, rows: u16) {
        self.max_rows = rows.max(1);
        self.ensure_selected_visible_with(self.visible_capacity());
    }

    /// Builder variant of [`Self::set_max_rows`].
    pub fn with_max_rows(mut self, rows: u16) -> Self {
        self.set_max_rows(rows);
        self
    }

    /// Select candidate `index` (clamped) and keep it visible. Returns `true`
    /// if selection or scroll changed.
    pub fn select(&mut self, index: usize) -> bool {
        if !self.is_open() {
            return false;
        }
        let idx = index.min(self.items.len() - 1);
        let old_selected = self.selected;
        let old_scroll = self.scroll;
        self.selected = idx;
        self.ensure_selected_visible_with(self.visible_capacity());
        self.selected != old_selected || self.scroll != old_scroll
    }

    /// Compute popup geometry anchored to `anchor` (normally the caret cell)
    /// and clamped to `bounds`. Returns `None` when closed, empty or bounds
    /// are empty.
    ///
    /// The popup is placed below the anchor when it fits, otherwise above;
    /// horizontally it starts at the anchor and flips/clamps inside bounds.
    /// Width adapts to the widest label + detail and is clamped to bounds.
    /// After mouse-wheel scrolling the visible window honors the scrolled
    /// offset independently of the selection; otherwise the window keeps the
    /// selected candidate visible.
    pub fn layout(&self, anchor: Rect, bounds: Rect) -> Option<CompletionPopupLayout> {
        if !self.is_open() || bounds.is_empty() {
            return None;
        }
        let height = (self.items.len().min(u16::MAX as usize) as u16)
            .min(self.max_rows.max(1))
            .min(bounds.h);
        if height == 0 {
            return None;
        }
        let label_w = self
            .items
            .iter()
            .map(|item| text_width(&item.label))
            .max()
            .unwrap_or(0);
        let detail_w = self
            .items
            .iter()
            .filter(|item| !item.detail.is_empty())
            .map(|item| text_width(&item.detail).saturating_add(2))
            .max()
            .unwrap_or(0);
        let width = label_w
            .saturating_add(detail_w)
            .saturating_add(2)
            .max(COMPLETION_MIN_WIDTH)
            .min(bounds.w);
        if width == 0 {
            return None;
        }
        let x = if anchor.is_empty() {
            bounds.x
        } else {
            anchor
                .x
                .min(bounds.right().saturating_sub(width))
                .max(bounds.x)
        };
        let y = if anchor.is_empty() {
            bounds.y
        } else if anchor.bottom().saturating_add(height) <= bounds.bottom() {
            anchor.bottom()
        } else {
            anchor.y.saturating_sub(height).max(bounds.y)
        };
        let rect = Rect::new(x, y, width, height);
        let visible_rows = height as usize;
        let max_start = self.items.len().saturating_sub(visible_rows);
        let first_visible = if self.scroll_detached {
            // Mouse wheel scrolls the visible candidate window independently
            // of the selected index; honor it verbatim (clamped to the list).
            self.scroll.min(max_start)
        } else {
            let mut first = self.scroll.min(max_start);
            if self.selected < first {
                first = self.selected;
            } else if self.selected >= first.saturating_add(visible_rows) {
                first = self.selected + 1 - visible_rows;
            }
            first.min(max_start)
        };
        Some(CompletionPopupLayout {
            rect,
            first_visible,
            visible_rows: height,
            label_width: label_w,
        })
    }

    /// Resolved popup cell rectangle for `anchor`/`bounds`, if open.
    pub fn popup_rect(&self, anchor: Rect, bounds: Rect) -> Option<Rect> {
        self.layout(anchor, bounds).map(|layout| layout.rect)
    }

    /// Candidate index at cell coordinate `(x, y)` for the popup anchored at
    /// `anchor` inside `bounds`, if the coordinate hits a visible row.
    pub fn hit(&self, anchor: Rect, bounds: Rect, x: u16, y: u16) -> Option<usize> {
        self.layout(anchor, bounds)?.item_index_at(x, y)
    }

    /// Render the popup into `view`.
    ///
    /// Fills the popup background, draws label/detail rows with selected-row
    /// highlighting and outlines the popup boundary with `style.border`
    /// (boundary rules never occupy candidate cells). Returns the resolved
    /// [`CompletionPopupLayout`].
    pub fn render(
        &mut self,
        view: &mut View<'_>,
        anchor: Rect,
        bounds: Rect,
        style: &CompletionPopupStyle,
    ) -> Option<CompletionPopupLayout> {
        let layout = self.layout(anchor, bounds)?;
        self.scroll = layout.first_visible;
        view.fill_char(layout.rect, ' ', style.background);
        for row in 0..layout.visible_rows {
            let idx = layout.first_visible + row as usize;
            let Some(item) = self.items.get(idx) else {
                break;
            };
            let Some(row_rect) = layout.row_rect(row) else {
                break;
            };
            if idx == self.selected {
                view.fill_char(row_rect, ' ', style.selected);
            }
            let base_style = if idx == self.selected {
                style.selected
            } else {
                style.background
            };
            let label = format!(" {}", item.label);
            view.print_clipped(row_rect.x, row_rect.y, row_rect.w, &label, base_style);
            if !item.detail.is_empty() {
                let detail_x = row_rect
                    .x
                    .saturating_add(layout.label_width)
                    .saturating_add(2);
                if detail_x < row_rect.right() {
                    let detail_style = if idx == self.selected {
                        style.selected_detail
                    } else {
                        style.detail
                    };
                    view.print_clipped(
                        detail_x,
                        row_rect.y,
                        row_rect.right().saturating_sub(detail_x),
                        &item.detail,
                        detail_style,
                    );
                }
            }
        }
        view.outline(layout.rect, style.border);
        Some(layout)
    }

    /// Handle a key event while the popup is open.
    ///
    /// * `Up` / `Down` move the selection by one (clamped).
    /// * `PageUp` / `PageDown` move by one visible page (`max_rows`).
    /// * `Enter` / `Tab` accept and close, returning `Accept(index)`.
    /// * `Esc` closes and returns `Close`.
    ///
    /// Modified keys and unrelated keys return `Ignored`. Navigation keys
    /// return `Changed` when consumed, even at a clamped boundary.
    pub fn handle_key(&mut self, key: KeyEvent) -> CompletionOutcome {
        if !self.is_open() || key.ctrl || key.alt {
            return CompletionOutcome::Ignored;
        }
        let page = self.visible_capacity().max(1);
        match key.key {
            Key::Up => {
                self.move_selected_by(-1, page);
                CompletionOutcome::Changed
            }
            Key::Down => {
                self.move_selected_by(1, page);
                CompletionOutcome::Changed
            }
            Key::PageUp => {
                self.move_selected_by(-(page as i64), page);
                CompletionOutcome::Changed
            }
            Key::PageDown => {
                self.move_selected_by(page as i64, page);
                CompletionOutcome::Changed
            }
            Key::Enter | Key::Tab => {
                let index = self.selected;
                self.close();
                CompletionOutcome::Accept(index)
            }
            Key::Esc => {
                self.close();
                CompletionOutcome::Close
            }
            _ => CompletionOutcome::Ignored,
        }
    }

    /// Handle a mouse event against the popup anchored at `anchor` inside
    /// `bounds`.
    ///
    /// * `Move` (and left `Drag`) over a row hovers/selects it.
    /// * `Down(Left)` on a row selects/completes it and closes, returning
    ///   `Accept(index)`.
    /// * `ScrollUp` / `ScrollDown` over the popup scrolls the visible candidate
    ///   window by 3 rows (`WHEEL_STEP`, clamped to `0..=len - visible_rows`)
    ///   without changing the selected index; the selected item may temporarily
    ///   move outside the visible window until keyboard/hover/click selection
    ///   brings it back into view.
    ///
    /// Events outside the popup return `Ignored` so the caller can dismiss or
    /// handle them.
    pub fn handle_mouse(
        &mut self,
        anchor: Rect,
        bounds: Rect,
        event: MouseEvent,
    ) -> CompletionOutcome {
        if !self.is_open() {
            return CompletionOutcome::Ignored;
        }
        let Some(layout) = self.layout(anchor, bounds) else {
            return CompletionOutcome::Ignored;
        };
        let rows = layout.visible_rows as usize;
        match event.kind {
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                if let Some(idx) = layout.item_index_at(event.x, event.y) {
                    let changed = self.select_with_rows(idx, rows);
                    if changed {
                        CompletionOutcome::Changed
                    } else {
                        CompletionOutcome::Ignored
                    }
                } else {
                    CompletionOutcome::Ignored
                }
            }
            MouseKind::Down(MouseButton::Left) => {
                if let Some(idx) = layout.item_index_at(event.x, event.y) {
                    self.select_with_rows(idx, rows);
                    self.close();
                    CompletionOutcome::Accept(idx)
                } else {
                    CompletionOutcome::Ignored
                }
            }
            MouseKind::ScrollUp | MouseKind::ScrollDown
                if layout.rect.contains(event.x, event.y) =>
            {
                let delta = if matches!(event.kind, MouseKind::ScrollUp) {
                    -(WHEEL_STEP as i64)
                } else {
                    WHEEL_STEP as i64
                };
                let max_start = self.items.len().saturating_sub(rows) as i64;
                let next = (layout.first_visible as i64 + delta).clamp(0, max_start) as usize;
                self.scroll = next;
                self.scroll_detached = true;
                CompletionOutcome::Changed
            }
            _ => CompletionOutcome::Ignored,
        }
    }

    fn visible_capacity(&self) -> usize {
        if self.items.is_empty() {
            0
        } else {
            self.items.len().min(self.max_rows.max(1) as usize).max(1)
        }
    }

    fn move_selected_by(&mut self, delta: i64, visible_rows: usize) -> bool {
        if !self.is_open() {
            return false;
        }
        let len = self.items.len();
        let old_selected = self.selected;
        let old_scroll = self.scroll;
        let next = (self.selected as i64 + delta).clamp(0, len as i64 - 1) as usize;
        self.selected = next;
        self.ensure_selected_visible_with(visible_rows);
        self.selected != old_selected || self.scroll != old_scroll
    }

    fn select_with_rows(&mut self, index: usize, visible_rows: usize) -> bool {
        if !self.is_open() {
            return false;
        }
        let idx = index.min(self.items.len() - 1);
        let old_selected = self.selected;
        let old_scroll = self.scroll;
        self.selected = idx;
        self.ensure_selected_visible_with(visible_rows);
        self.selected != old_selected || self.scroll != old_scroll
    }

    fn ensure_selected_visible_with(&mut self, visible_rows: usize) {
        if self.items.is_empty() {
            self.selected = 0;
            self.scroll = 0;
            self.scroll_detached = false;
            return;
        }
        self.scroll_detached = false;
        let rows = visible_rows.max(1).min(self.items.len());
        self.selected = self.selected.min(self.items.len() - 1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll.saturating_add(rows) {
            self.scroll = self.selected + 1 - rows;
        }
        let max_start = self.items.len().saturating_sub(rows);
        if self.scroll > max_start {
            self.scroll = max_start;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;
    use crate::style::Mods;

    fn items(n: usize) -> Vec<CompletionItem> {
        (0..n)
            .map(|i| {
                CompletionItem::new(format!("item{i:02}"), format!("insert{i}"))
                    .detail(format!("detail{i}"))
            })
            .collect()
    }

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    fn mouse(x: u16, y: u16, kind: MouseKind) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac: 0,
            y_frac: 0,
            kind,
            clicks: 0,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    #[test]
    fn open_select_keyboard_pages_accept_and_close() {
        let mut popup = CompletionPopupState::with_items(items(10));
        assert!(popup.is_open());
        assert_eq!(popup.max_rows(), COMPLETION_MAX_ROWS);
        assert_eq!(popup.selected(), 0);
        assert_eq!(popup.scroll_offset(), 0);

        // Up/Down clamp at boundaries and still report Changed.
        assert_eq!(popup.handle_key(key(Key::Up)), CompletionOutcome::Changed);
        assert_eq!(popup.selected(), 0);
        assert_eq!(popup.handle_key(key(Key::Down)), CompletionOutcome::Changed);
        assert_eq!(popup.selected(), 1);

        // Max visible rows = 3; selection scrolls to remain visible.
        popup.set_max_rows(3);
        for _ in 0..5 {
            assert_eq!(popup.handle_key(key(Key::Down)), CompletionOutcome::Changed);
        }
        assert_eq!(popup.selected(), 6);
        assert_eq!(popup.scroll_offset(), 4); // 6 - 3 + 1
        let bounds = Rect::new(0, 0, 40, 10);
        let anchor = Rect::new(2, 1, 1, 1);
        let layout = popup.layout(anchor, bounds).unwrap();
        assert_eq!(layout.visible_rows, 3);
        assert_eq!(layout.first_visible, 4);

        // PageUp/PageDown step by the visible page and keep selection visible.
        assert_eq!(
            popup.handle_key(key(Key::PageUp)),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 3);
        assert_eq!(popup.scroll_offset(), 3);
        assert_eq!(
            popup.handle_key(key(Key::PageDown)),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 6);
        assert_eq!(popup.scroll_offset(), 4);
        assert_eq!(
            popup.handle_key(key(Key::PageDown)),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 9);
        assert_eq!(popup.scroll_offset(), 7);

        // Enter accepts selected index and closes; item remains queryable.
        assert_eq!(
            popup.handle_key(key(Key::Enter)),
            CompletionOutcome::Accept(9)
        );
        assert!(!popup.is_open());
        assert_eq!(popup.item(9).map(|i| i.insert.as_str()), Some("insert9"));
        assert_eq!(popup.handle_key(key(Key::Down)), CompletionOutcome::Ignored);

        // Tab also accepts; Esc closes with Close.
        popup.open(items(4));
        popup.select(2);
        assert_eq!(
            popup.handle_key(key(Key::Tab)),
            CompletionOutcome::Accept(2)
        );
        assert!(!popup.is_open());
        popup.open(items(4));
        assert_eq!(popup.handle_key(key(Key::Esc)), CompletionOutcome::Close);
        assert!(!popup.is_open());

        // Modified keys are ignored.
        popup.open(items(2));
        let ctrl_down = KeyEvent {
            key: Key::Down,
            ctrl: true,
            alt: false,
            shift: false,
        };
        assert_eq!(popup.handle_key(ctrl_down), CompletionOutcome::Ignored);
        assert!(popup.is_open());
        assert_eq!(popup.selected(), 0);
    }

    #[test]
    fn geometry_adapts_to_content_and_clamps_to_bounds() {
        let popup = CompletionPopupState::with_items(vec![
            CompletionItem::new("short", "short").detail("RPM"),
            CompletionItem::new("a_much_longer_label", "long").detail("detail text"),
        ]);
        let anchor = Rect::new(10, 4, 1, 1);
        let bounds = Rect::new(0, 0, 80, 20);
        let layout = popup.layout(anchor, bounds).unwrap();
        let expected_label = text_width("a_much_longer_label");
        let expected_detail = text_width("detail text") + 2;
        let expected_width = (expected_label + expected_detail + 2).max(10);
        assert_eq!(layout.rect.w, expected_width);
        assert_eq!(layout.rect.h, 2);
        assert_eq!(layout.rect.x, 10);
        assert_eq!(layout.rect.y, anchor.bottom());
        assert_eq!(layout.label_width, expected_label);
        assert_eq!(popup.popup_rect(anchor, bounds), Some(layout.rect));

        // Anchor near right/bottom edge: popup flips above and clamps x.
        let tight = Rect::new(0, 0, 25, 8);
        let anchor = Rect::new(22, 6, 4, 1); // bottom = 7
        let layout = popup.layout(anchor, tight).unwrap();
        assert!(layout.rect.w <= tight.w);
        assert!(layout.rect.x >= tight.x);
        assert!(layout.rect.right() <= tight.right());
        assert!(layout.rect.h <= tight.h);
        assert!(layout.rect.bottom() <= tight.bottom());
        assert_eq!(layout.rect.y, anchor.y.saturating_sub(layout.rect.h));

        // Width clamps tightly to bounds; empty bounds/closed popup give None.
        let narrow = Rect::new(3, 2, 4, 2);
        let layout = popup.layout(Rect::new(3, 2, 1, 1), narrow).unwrap();
        assert_eq!(layout.rect, Rect::new(3, 2, 4, 2));
        assert_eq!(
            popup.layout(Rect::new(0, 0, 1, 1), Rect::new(0, 0, 0, 0)),
            None
        );
        let closed = CompletionPopupState::new();
        assert_eq!(closed.popup_rect(anchor, tight), None);
        let empty = CompletionPopupState::with_items(Vec::new());
        assert!(!empty.is_open());
        assert_eq!(empty.layout(Rect::new(0, 0, 1, 1), tight), None);
    }

    #[test]
    fn render_draws_background_selected_row_detail_and_border() {
        let bg = Style::new()
            .fg(Color::rgb(230, 230, 230))
            .bg(Color::rgb(20, 30, 40));
        let selected = Style::new()
            .fg(Color::rgb(10, 10, 10))
            .bg(Color::rgb(255, 210, 90))
            .bold();
        let detail = Style::new().fg(Color::rgb(120, 160, 190));
        let selected_detail = Style::new().fg(Color::rgb(255, 240, 200)).italic();
        let style = CompletionPopupStyle {
            background: bg,
            border: Line::medium(Color::rgb(90, 170, 220)),
            selected,
            selected_detail,
            detail,
        };
        let mut popup = CompletionPopupState::with_items(items(5)).with_max_rows(3);
        popup.select(1);
        let anchor = Rect::new(2, 1, 1, 1);
        let bounds = Rect::new(0, 0, 30, 12);
        let mut buf = Buffer::new(30, 12);
        let layout = {
            let mut view = buf.view();
            popup
                .render(&mut view, anchor, bounds, &style)
                .expect("popup should render")
        };
        assert_eq!(layout.rect.x, 2);
        assert_eq!(layout.rect.y, 2);
        assert_eq!(layout.rect.w, 17); // label 6 + detail 7 + 2 spacing + 2 padding
        assert_eq!(layout.rect.h, 3);
        // Background cell on unselected row.
        let top = buf.cell(layout.rect.x, layout.rect.y);
        assert_eq!(top.ch, ' ');
        assert_eq!(top.style.bg, bg.bg);
        assert_eq!(top.style.fg, bg.fg);
        // Selected row highlight + label preserved.
        let sel_cell = buf.cell(layout.rect.x, layout.rect.y + 1);
        assert_eq!(sel_cell.style.bg, selected.bg);
        assert_eq!(sel_cell.style.fg, selected.fg);
        assert!(sel_cell.style.mods.contains(Mods::BOLD));
        let label: String = (layout.rect.x..layout.rect.right())
            .map(|x| buf.cell(x, layout.rect.y + 1).ch)
            .filter(|&c| c != '\0')
            .collect();
        assert!(label.starts_with(" item01"));
        assert!(label.contains("detail1"));
        // Selected-row detail uses selected_detail (not unselected detail),
        // keeping the selected background and hierarchy/readability.
        let detail_x = layout.rect.x + layout.label_width + 2;
        let selected_detail_cell = buf.cell(detail_x, layout.rect.y + 1);
        assert_eq!(selected_detail_cell.style.fg, selected_detail.fg);
        assert_eq!(selected_detail_cell.style.bg, selected.bg);
        assert!(selected_detail_cell.style.mods.contains(Mods::ITALIC));
        assert_ne!(selected_detail_cell.style.fg, detail.fg);
        // Unselected row detail still uses the normal detail style.
        let top_detail_cell = buf.cell(detail_x, layout.rect.y);
        assert_eq!(top_detail_cell.style.fg, detail.fg);
        assert_eq!(top_detail_cell.style.bg, bg.bg);
        // Boundary outline rules surround the popup.
        assert_eq!(
            buf.horizontal_rule(layout.rect.x, layout.rect.y),
            Some(style.border)
        );
        assert_eq!(
            buf.horizontal_rule(layout.rect.x, layout.rect.bottom()),
            Some(style.border)
        );
        assert_eq!(
            buf.vertical_rule(layout.rect.x, layout.rect.y),
            Some(style.border)
        );
        assert_eq!(
            buf.vertical_rule(layout.rect.right(), layout.rect.y),
            Some(style.border)
        );

        // A smaller bounds height clamps visible rows but keeps selected shown.
        let small = Rect::new(0, 0, 30, 4);
        popup.select(4);
        let mut buf = Buffer::new(30, 4);
        let layout = {
            let mut view = buf.view();
            popup
                .render(&mut view, Rect::new(1, 0, 1, 1), small, &style)
                .unwrap()
        };
        assert_eq!(layout.visible_rows, 3); // height 3 because anchor below? bounds.h=4, max 3
        assert_eq!(layout.first_visible, 2);
        let tiny = Rect::new(0, 0, 30, 2);
        let mut buf = Buffer::new(30, 2);
        let layout = {
            let mut view = buf.view();
            popup
                .render(&mut view, Rect::new(0, 0, 1, 1), tiny, &style)
                .unwrap()
        };
        assert_eq!(layout.visible_rows, 2);
        assert_eq!(layout.first_visible, 3);
        assert!(layout.first_visible <= popup.selected());
        assert!(popup.selected() < layout.first_visible + layout.visible_rows as usize);
    }

    #[test]
    fn wheel_scrolls_candidate_list_clamps_and_keeps_selection() {
        let bounds = Rect::new(0, 0, 30, 12);
        let anchor = Rect::new(2, 1, 1, 1);
        let mut popup = CompletionPopupState::with_items(items(10)).with_max_rows(3);
        let layout = popup.layout(anchor, bounds).unwrap();
        let (x, y) = (layout.rect.x + 1, layout.rect.y + 1);

        // Up at the top clamps to 0 and leaves selection unchanged.
        assert_eq!(
            popup.handle_mouse(anchor, bounds, mouse(x, y, MouseKind::ScrollUp)),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 0);
        assert_eq!(popup.scroll_offset(), 0);

        // Down scrolls by WHEEL_STEP=3: 3 -> 6 -> 7 (10 - 3 visible rows),
        // then clamps at 7. Selection stays on 0 even when scrolled off-screen.
        for expected in [3, 6, 7, 7] {
            assert_eq!(
                popup.handle_mouse(anchor, bounds, mouse(x, y, MouseKind::ScrollDown)),
                CompletionOutcome::Changed
            );
            assert_eq!(popup.selected(), 0);
            assert_eq!(popup.scroll_offset(), expected);
            assert_eq!(
                popup.layout(anchor, bounds).unwrap().first_visible,
                expected
            );
        }

        // Rendering honors the wheel-scrolled window and does not snap back
        // to the selected item; the first visible row is item07.
        let style = CompletionPopupStyle::default();
        let mut buf = Buffer::new(30, 12);
        let rendered = {
            let mut view = buf.view();
            popup
                .render(&mut view, anchor, bounds, &style)
                .expect("popup renders")
        };
        assert_eq!(rendered.first_visible, 7);
        assert_eq!(popup.scroll_offset(), 7);
        assert_eq!(popup.selected(), 0);
        let first_label: String = (rendered.rect.x + 1..rendered.rect.x + 7)
            .map(|x| buf.cell(x, rendered.rect.y).ch)
            .collect();
        assert_eq!(first_label, "item07");

        // Hovering a row in the scrolled window selects that visible candidate.
        let hover = mouse(rendered.rect.x + 1, rendered.rect.y, MouseKind::Move);
        assert_eq!(
            popup.handle_mouse(anchor, bounds, hover),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 7);
        assert_eq!(popup.scroll_offset(), 7);

        // Wheel up steps back by 3 (7 -> 4 -> 1 -> 0) and clamps at 0.
        for expected in [4, 1, 0, 0] {
            assert_eq!(
                popup.handle_mouse(anchor, bounds, mouse(x, y, MouseKind::ScrollUp)),
                CompletionOutcome::Changed
            );
            assert_eq!(popup.selected(), 7);
            assert_eq!(popup.scroll_offset(), expected);
        }

        // Keyboard navigation snaps the window back to keep selection visible.
        let mut keyboard = CompletionPopupState::with_items(items(10)).with_max_rows(3);
        let layout = keyboard.layout(anchor, bounds).unwrap();
        assert_eq!(
            keyboard.handle_mouse(
                anchor,
                bounds,
                mouse(layout.rect.x + 1, layout.rect.y, MouseKind::ScrollDown),
            ),
            CompletionOutcome::Changed
        );
        assert_eq!(keyboard.selected(), 0);
        assert_eq!(keyboard.scroll_offset(), 3);
        assert_eq!(
            keyboard.handle_key(key(Key::Down)),
            CompletionOutcome::Changed
        );
        assert_eq!(keyboard.selected(), 1);
        assert_eq!(keyboard.scroll_offset(), 1);
        let layout = keyboard.layout(anchor, bounds).unwrap();
        assert_eq!(layout.first_visible, 1);
        assert!(layout.first_visible <= keyboard.selected());
        assert!(keyboard.selected() < layout.first_visible + layout.visible_rows as usize);

        // Lists shorter than the visible window clamp at offset 0.
        let mut short = CompletionPopupState::with_items(items(2)).with_max_rows(8);
        let layout = short.layout(anchor, bounds).unwrap();
        assert_eq!(layout.visible_rows, 2);
        assert_eq!(
            short.handle_mouse(
                anchor,
                bounds,
                mouse(layout.rect.x + 1, layout.rect.y, MouseKind::ScrollDown),
            ),
            CompletionOutcome::Changed
        );
        assert_eq!(short.selected(), 0);
        assert_eq!(short.scroll_offset(), 0);
    }

    #[test]
    fn mouse_hover_click_wheel_and_hit_testing() {
        let bounds = Rect::new(0, 0, 30, 12);
        let anchor = Rect::new(2, 1, 1, 1);
        let mut popup = CompletionPopupState::with_items(items(10)).with_max_rows(3);
        let layout = popup.layout(anchor, bounds).unwrap();
        assert_eq!(layout.rect.y, 2);
        assert_eq!(layout.first_visible, 0);

        // Hit helper matches layout rows.
        assert_eq!(
            popup.hit(anchor, bounds, layout.rect.x + 1, layout.rect.y),
            Some(0)
        );
        assert_eq!(
            popup.hit(anchor, bounds, layout.rect.x + 1, layout.rect.y + 2),
            Some(2)
        );
        assert_eq!(popup.hit(anchor, bounds, 0, 0), None);

        // Hover selects row 1 (Changed) then same row is Ignored.
        let hover1 = mouse(layout.rect.x + 1, layout.rect.y + 1, MouseKind::Move);
        assert_eq!(
            popup.handle_mouse(anchor, bounds, hover1),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 1);
        assert_eq!(
            popup.handle_mouse(anchor, bounds, hover1),
            CompletionOutcome::Ignored
        );

        // Wheel scrolls the visible candidate window by 3 rows without
        // changing the selected index.
        let over = (layout.rect.x + 1, layout.rect.y + 1);
        let down = mouse(over.0, over.1, MouseKind::ScrollDown);
        assert_eq!(
            popup.handle_mouse(anchor, bounds, down),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 1);
        assert_eq!(popup.scroll_offset(), 3);
        let scrolled = popup.layout(anchor, bounds).unwrap();
        assert_eq!(scrolled.first_visible, 3);
        assert_eq!(scrolled.item_index_at(over.0, over.1), Some(4));
        let up = mouse(over.0, over.1, MouseKind::ScrollUp);
        assert_eq!(
            popup.handle_mouse(anchor, bounds, up),
            CompletionOutcome::Changed
        );
        assert_eq!(popup.selected(), 1);
        assert_eq!(popup.scroll_offset(), 0);
        assert_eq!(popup.layout(anchor, bounds).unwrap().first_visible, 0);

        // Wheel outside the popup is ignored.
        let outside = mouse(29, 11, MouseKind::ScrollDown);
        assert_eq!(
            popup.handle_mouse(anchor, bounds, outside),
            CompletionOutcome::Ignored
        );
        assert_eq!(popup.selected(), 1);
        assert_eq!(popup.scroll_offset(), 0);

        // Left click accepts the clicked row and closes.
        let click = mouse(
            layout.rect.x + 2,
            layout.rect.y + 2,
            MouseKind::Down(MouseButton::Left),
        );
        assert_eq!(
            popup.handle_mouse(anchor, bounds, click),
            CompletionOutcome::Accept(2)
        );
        assert!(!popup.is_open());
        assert_eq!(
            popup.handle_mouse(anchor, bounds, click),
            CompletionOutcome::Ignored
        );

        // set_items preserves open state and clamps selection, empty closes.
        popup.open(items(5));
        popup.select(4);
        popup.set_items(items(2));
        assert!(popup.is_open());
        assert_eq!(popup.selected(), 1);
        popup.set_items(Vec::new());
        assert!(!popup.is_open());
    }
}
