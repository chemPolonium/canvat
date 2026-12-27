//! Menus, menu bars and command palette primitives.
//!
//! [`MenuItem`] / [`MenuState`] drive top menu bar dropdowns and right-click
//! context menus, including arbitrary-depth cascading submenus
//! ([`MenuItem::submenu`]) with per-level scrolling, right-side expansion with
//! left flip/clamping, keyboard Right/Left/Esc level navigation and full
//! root→leaf [`MenuPath`] activation results. [`MenuState::handle_mouse`] owns
//! native-style press/drag/release selection across the whole expanded menu
//! chain (highlight on press/drag, activate a leaf action on release, dismiss
//! on release outside, including captures that began on the trigger outside
//! the menu); [`MenuBarState`] tracks the top bar's active title;
//! [`CommandPaletteState`] combines a query [`TextInputState`] with a filtered
//! command list. Popups are positioned with [`MenuState::layout`] and drawn
//! inside overlay layers.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, MenuItem, MenuState, PopupPlacement, PopupStyle, Rect};
//!
//! let mut menu = MenuState::new(vec![
//!     MenuItem::action("Open"),
//!     MenuItem::submenu(
//!         "Export",
//!         vec![MenuItem::action("CSV"), MenuItem::action("PNG")],
//!     ),
//!     MenuItem::separator(),
//!     MenuItem::action("Close").danger(),
//! ]);
//! let bounds = Rect::new(0, 0, 40, 10);
//! let rect = menu.layout(
//!     Rect::new(2, 1, 1, 1),
//!     bounds,
//!     20,
//!     6,
//!     PopupPlacement::Below,
//!     0,
//! );
//! assert!(!rect.is_empty());
//!
//! let mut buf = Buffer::new(40, 10);
//! let mut view = buf.view();
//! menu.render(&mut view, rect, &PopupStyle::default());
//!
//! // Nested activation reports the full root → leaf path:
//! // let path = MenuPath::new([1, 0]); // Export → CSV
//! ```

use crate::app::{Key, KeyEvent, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, text_width};
use crate::controls::PopupStyle;
use crate::input::TextInputState;
use crate::overlay::PopupPlacement;
use crate::overlay::place_overlay;
use crate::rect::Rect;
use crate::widgets::{ControlStyle, ScrollState};

/// One entry in a menu / context menu / command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuItem {
    /// Selectable action row.
    Action {
        /// Display label.
        label: String,
        /// Optional shortcut / hint shown right-aligned.
        hint: Option<String>,
        /// Disabled entries are skipped by keyboard and cannot activate.
        disabled: bool,
        /// Destructive / danger styling.
        danger: bool,
    },
    /// Selectable submenu row; opens nested `items` to the right of the parent
    /// menu (or to the left when there is not enough space). Disabled
    /// submenus cannot be expanded.
    Submenu {
        /// Display label.
        label: String,
        /// Nested child items (arbitrary depth).
        items: Vec<MenuItem>,
        /// Disabled submenus are skipped by keyboard and cannot expand.
        disabled: bool,
    },
    /// Non-selectable group heading row (styled by [`PopupStyle::section`]).
    Section {
        /// Heading label.
        label: String,
    },
    /// Non-selectable horizontal separator row (styled by
    /// [`PopupStyle::separator`]).
    Separator,
}

impl MenuItem {
    /// Create an enabled action item.
    pub fn action(label: impl Into<String>) -> Self {
        Self::Action {
            label: label.into(),
            hint: None,
            disabled: false,
            danger: false,
        }
    }

    /// Create an enabled submenu item with nested `items`.
    pub fn submenu(label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        Self::Submenu {
            label: label.into(),
            items,
            disabled: false,
        }
    }

    /// Create a non-selectable group heading / section item.
    pub fn section(label: impl Into<String>) -> Self {
        Self::Section {
            label: label.into(),
        }
    }

    /// Alias for [`MenuItem::section`].
    pub fn heading(label: impl Into<String>) -> Self {
        Self::section(label)
    }

    /// Create a separator row.
    pub const fn separator() -> Self {
        Self::Separator
    }

    /// Add a right-aligned shortcut / hint (action items only).
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        if let Self::Action { hint: h, .. } = &mut self {
            *h = Some(hint.into());
        }
        self
    }

    /// Mark this action or submenu as disabled.
    pub fn disabled(mut self) -> Self {
        match &mut self {
            Self::Action { disabled, .. } | Self::Submenu { disabled, .. } => {
                *disabled = true;
            }
            _ => {}
        }
        self
    }

    /// Mark this action as destructive / danger-styled.
    pub fn danger(mut self) -> Self {
        if let Self::Action { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }

    /// Label of an action, submenu or section item (`None` for separators).
    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Action { label, .. } | Self::Submenu { label, .. } | Self::Section { label } => {
                Some(label)
            }
            Self::Separator => None,
        }
    }

    /// Nested items of a submenu (`None` for non-submenu items).
    pub fn submenu_items(&self) -> Option<&[MenuItem]> {
        match self {
            Self::Submenu { items, .. } => Some(items),
            _ => None,
        }
    }

    /// True for separators.
    pub const fn is_separator(&self) -> bool {
        matches!(self, Self::Separator)
    }

    /// True for non-selectable section/heading items.
    pub const fn is_section(&self) -> bool {
        matches!(self, Self::Section { .. })
    }

    /// True for submenu items (enabled or disabled).
    pub const fn is_submenu(&self) -> bool {
        matches!(self, Self::Submenu { .. })
    }

    /// True for enabled submenu items that can be expanded.
    pub const fn is_submenu_enabled(&self) -> bool {
        matches!(
            self,
            Self::Submenu {
                disabled: false,
                ..
            }
        )
    }

    /// True if this is an enabled action.
    pub const fn is_action_enabled(&self) -> bool {
        matches!(
            self,
            Self::Action {
                disabled: false,
                ..
            }
        )
    }

    /// True if this item can be highlighted/selected: an enabled action or
    /// an enabled submenu.
    pub const fn is_selectable(&self) -> bool {
        self.is_action_enabled() || self.is_submenu_enabled()
    }

    /// True for danger items.
    pub const fn is_danger(&self) -> bool {
        matches!(self, Self::Action { danger: true, .. })
    }
}

/// Full path from the root menu to a menu item, one item index per level.
///
/// A top-level item has a one-element path ([`MenuPath::root`]); an item
/// inside a submenu contains the parent item index followed by the child item
/// index, and so on for any nesting depth. [`MenuOutcome::Activate`] and
/// [`DropdownOutcome::Activate`] return this path so nested actions remain
/// distinguishable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MenuPath(Vec<usize>);

impl MenuPath {
    /// Create a path from item indices ordered root → leaf.
    pub fn new(indices: impl IntoIterator<Item = usize>) -> Self {
        Self(indices.into_iter().collect())
    }

    /// Create a root-level path for item index `index`.
    pub fn root(index: usize) -> Self {
        Self(vec![index])
    }

    /// Item indices ordered root → leaf.
    pub fn indices(&self) -> &[usize] {
        &self.0
    }

    /// Root-level item index (`None` only for an empty path).
    pub fn root_index(&self) -> Option<usize> {
        self.0.first().copied()
    }

    /// Final leaf item index (`None` only for an empty path).
    pub fn leaf_index(&self) -> Option<usize> {
        self.0.last().copied()
    }

    /// Number of menu levels in this path.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True if the path contains no indices.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Consume the path and return its indices.
    pub fn into_indices(self) -> Vec<usize> {
        self.0
    }
}

impl From<usize> for MenuPath {
    fn from(index: usize) -> Self {
        Self::root(index)
    }
}

impl From<Vec<usize>> for MenuPath {
    fn from(indices: Vec<usize>) -> Self {
        Self(indices)
    }
}

impl From<&[usize]> for MenuPath {
    fn from(indices: &[usize]) -> Self {
        Self(indices.to_vec())
    }
}

impl FromIterator<usize> for MenuPath {
    fn from_iter<I: IntoIterator<Item = usize>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl AsRef<[usize]> for MenuPath {
    fn as_ref(&self) -> &[usize] {
        &self.0
    }
}

/// Result of a key or mouse interaction with [`MenuState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Nothing changed / not handled.
    Ignored,
    /// Highlight, active level, submenu chain or scroll changed; keep the menu
    /// open.
    Changed,
    /// Requested close via `Esc` (root closed) or a left-button release
    /// outside the whole menu chain (already closed in state).
    Close,
    /// Leaf action at this full root→leaf path was activated (the whole menu
    /// chain is closed in state).
    Activate(MenuPath),
}

/// One open menu level (root or an expanded submenu).
#[derive(Clone, Debug, PartialEq, Eq)]
struct MenuLevel {
    /// Item index in the parent level that opened this submenu (`None` for root).
    parent_item: Option<usize>,
    highlighted: Option<usize>,
    scroll: ScrollState,
    rect: Rect,
    /// True after mouse-wheel scrolling moved this level independently of the
    /// highlight; layout does not snap the highlight back into view until the
    /// highlight is changed by keyboard/hover/click/selection.
    wheel_scrolled: bool,
}

const SUBMENU_ARROW: char = '▸';
const SUBMENU_ARROW_WIDTH: u16 = 1;

/// State for a dropdown/popup/context menu with arbitrary-depth cascading
/// submenus.
///
/// The menu items and keyboard/mouse behavior are shared by top menu bar
/// dropdowns and right-click context menus. Pair it with
/// [`LayerStack`](crate::LayerStack) (popup policy closes on outside click,
/// `Esc`, resize and blur).
///
/// Call [`MenuState::layout`] each frame with the anchor and bounds before
/// [`MenuState::render`] or [`MenuState::handle_mouse`] when cascading
/// submenus are used: submenus are laid out relative to their parent item row,
/// flipped to the left when there is not enough room on the right, clamped to
/// bounds, and each level owns an independent [`ScrollState`]. Root-level
/// `highlighted()` / `scroll_offset()` remain available for single-level
/// callers; use [`MenuState::active_level`], [`MenuState::active_highlighted`],
/// [`MenuState::active_scroll_offset`], [`MenuState::level_rect`],
/// [`MenuState::open_submenu_path`] and [`MenuState::contains_point`] for
/// cascade inspection/hit testing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuState {
    items: Vec<MenuItem>,
    open: bool,
    pressed: bool,
    /// Open level chain: `levels[0]` is the root; `levels[1..]` are open
    /// submenus, each recording the parent item index that opened it.
    levels: Vec<MenuLevel>,
    /// Currently active level for keyboard navigation and typeahead (`0` root).
    active_level: usize,
    /// Layout context stored by [`MenuState::layout`] for submenu placement.
    layout_bounds: Rect,
    layout_max_width: u16,
    layout_max_rows: u16,
}

impl Default for MenuState {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

fn menu_items_width(items: &[MenuItem]) -> u16 {
    let mut width = 12u16;
    for item in items {
        match item {
            MenuItem::Action { label, hint, .. } => {
                let mut w = text_width(label).saturating_add(4);
                if let Some(h) = hint {
                    w = w.saturating_add(text_width(h)).saturating_add(2);
                }
                width = width.max(w);
            }
            MenuItem::Submenu { label, .. } => {
                width = width.max(
                    text_width(label)
                        .saturating_add(4)
                        .saturating_add(SUBMENU_ARROW_WIDTH)
                        .saturating_add(1),
                );
            }
            MenuItem::Section { label } => {
                width = width.max(text_width(label).saturating_add(4));
            }
            MenuItem::Separator => {
                width = width.max(4);
            }
        }
    }
    width
}

impl MenuState {
    /// Create a closed menu with `items`.
    pub fn new(items: Vec<MenuItem>) -> Self {
        let mut root = MenuLevel {
            parent_item: None,
            highlighted: None,
            scroll: ScrollState::new(),
            rect: Rect::default(),
            wheel_scrolled: false,
        };
        root.scroll.set_len(items.len());
        Self {
            items,
            open: false,
            pressed: false,
            levels: vec![root],
            active_level: 0,
            layout_bounds: Rect::default(),
            layout_max_width: u16::MAX,
            layout_max_rows: 8,
        }
    }

    /// Replace the items (resets open submenus; if closed resets
    /// highlight/scroll too).
    pub fn set_items(&mut self, items: Vec<MenuItem>) {
        self.items = items;
        self.levels.truncate(1);
        self.active_level = 0;
        self.levels[0].wheel_scrolled = false;
        self.levels[0].scroll.set_len(self.items.len());
        if self.open {
            let valid = self.levels[0]
                .highlighted
                .filter(|&i| self.items.get(i).is_some_and(MenuItem::is_selectable));
            self.levels[0].highlighted = valid.or_else(|| Self::first_selectable(&self.items));
        } else {
            self.levels[0].highlighted = None;
            self.levels[0].scroll.scroll_to(0);
            self.pressed = false;
        }
    }

    /// Menu items.
    pub fn items(&self) -> &[MenuItem] {
        &self.items
    }

    /// Number of root item rows (actions, submenus, sections and separators).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Number of enabled selectable root items (enabled actions and enabled
    /// submenus). Sections, separators and disabled items are not counted.
    pub fn selectable_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.is_selectable())
            .count()
    }

    /// True if there are no root items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether the menu is open.
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// True while a left-button press/drag interaction is tracked on the open
    /// menu (set by `Down(Left)` / `Drag(Left)`, cleared by `Up(Left)` and
    /// when the menu opens/closes).
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Highlighted root-level item index.
    pub fn highlighted(&self) -> Option<usize> {
        self.levels[0].highlighted
    }

    /// First visible root-level item index.
    pub fn scroll_offset(&self) -> usize {
        self.levels[0].scroll.offset()
    }

    /// Active level for keyboard navigation (`0` root, `1` first submenu, ...).
    pub fn active_level(&self) -> usize {
        self.active_level
    }

    /// Highlighted item index in the active level.
    pub fn active_highlighted(&self) -> Option<usize> {
        self.levels
            .get(self.active_level)
            .and_then(|l| l.highlighted)
    }

    /// First visible item index in the active level.
    pub fn active_scroll_offset(&self) -> usize {
        self.levels
            .get(self.active_level)
            .map(|l| l.scroll.offset())
            .unwrap_or(0)
    }

    /// Highlighted item index at `level` (`0` root), if that level is open.
    pub fn highlighted_at(&self, level: usize) -> Option<usize> {
        self.levels.get(level).and_then(|l| l.highlighted)
    }

    /// First visible item index at `level` (`0` root); `0` when absent.
    pub fn scroll_offset_at(&self, level: usize) -> usize {
        self.levels
            .get(level)
            .map(|l| l.scroll.offset())
            .unwrap_or(0)
    }

    /// Resolved popup rectangle for `level` (`0` root, `1+` submenus), if that
    /// level is open and has been laid out.
    pub fn level_rect(&self, level: usize) -> Option<Rect> {
        self.levels.get(level).map(|l| l.rect)
    }

    /// Full path of the currently open submenu chain (parent item indices from
    /// root down to the deepest open submenu); empty when only the root is open.
    pub fn open_submenu_path(&self) -> MenuPath {
        self.levels
            .iter()
            .skip(1)
            .filter_map(|level| level.parent_item)
            .collect()
    }

    /// Full path of the highlighted item in the active level, if any.
    pub fn active_path(&self) -> Option<MenuPath> {
        let level = self.active_level;
        let idx = self.levels.get(level)?.highlighted?;
        Some(self.path_for(level, idx))
    }

    /// True if `(x, y)` lies inside any open level rectangle (root or expanded
    /// submenu). Requires [`MenuState::layout`] / event rects to be current.
    pub fn contains_point(&self, x: u16, y: u16) -> bool {
        self.levels.iter().any(|level| level.rect.contains(x, y))
    }

    /// Resolve a full root→leaf [`MenuPath`] back to its [`MenuItem`].
    pub fn item_at_path(&self, path: &MenuPath) -> Option<&MenuItem> {
        let indices = path.indices();
        if indices.is_empty() {
            return None;
        }
        let mut items = self.items.as_slice();
        let mut current = None;
        for (pos, &index) in indices.iter().enumerate() {
            let item = items.get(index)?;
            current = Some(item);
            if pos + 1 < indices.len() {
                items = item.submenu_items()?;
            }
        }
        current
    }

    fn items_at_level(&self, level: usize) -> &[MenuItem] {
        if level == 0 {
            return &self.items;
        }
        let Some(parent_item) = self.levels.get(level).and_then(|level| level.parent_item) else {
            return &[];
        };
        let parent_items = self.items_at_level(level.saturating_sub(1));
        match parent_items.get(parent_item) {
            Some(MenuItem::Submenu { items, .. }) => items.as_slice(),
            _ => &[],
        }
    }

    fn path_for(&self, level: usize, index: usize) -> MenuPath {
        let mut indices = Vec::with_capacity(level + 1);
        for ancestor in 1..=level {
            if let Some(parent) = self
                .levels
                .get(ancestor)
                .and_then(|level| level.parent_item)
            {
                indices.push(parent);
            }
        }
        indices.push(index);
        MenuPath(indices)
    }

    fn first_selectable(items: &[MenuItem]) -> Option<usize> {
        items.iter().position(MenuItem::is_selectable)
    }

    fn last_selectable(items: &[MenuItem]) -> Option<usize> {
        items.iter().rposition(MenuItem::is_selectable)
    }

    fn close_descendants_below(&mut self, level: usize) -> bool {
        if self.levels.len() > level.saturating_add(1) {
            self.levels.truncate(level.saturating_add(1));
            if self.active_level > level {
                self.active_level = level;
            }
            true
        } else {
            false
        }
    }

    fn close_deepest_submenu(&mut self) -> bool {
        if self.levels.len() > 1 {
            let new_len = self.levels.len() - 1;
            self.levels.truncate(new_len);
            if self.active_level >= new_len {
                self.active_level = new_len - 1;
            }
            true
        } else {
            false
        }
    }

    /// Open the menu, highlighting the first enabled action/submenu and
    /// resetting all open submenus.
    pub fn open(&mut self) -> bool {
        if self.open {
            return false;
        }
        self.open = true;
        self.pressed = false;
        let root_rect = self.levels.first().map(|l| l.rect).unwrap_or_default();
        let mut root = MenuLevel {
            parent_item: None,
            highlighted: Self::first_selectable(&self.items),
            scroll: ScrollState::new(),
            rect: root_rect,
            wheel_scrolled: false,
        };
        root.scroll.set_len(self.items.len());
        if let Some(i) = root.highlighted {
            root.scroll.ensure_visible(i);
        }
        self.levels.clear();
        self.levels.push(root);
        self.active_level = 0;
        true
    }

    /// Close the menu and all open submenus.
    pub fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.pressed = false;
        self.levels.truncate(1);
        self.levels[0].highlighted = None;
        self.levels[0].scroll.scroll_to(0);
        self.levels[0].wheel_scrolled = false;
        self.active_level = 0;
        true
    }

    /// Toggle the menu open state.
    pub fn toggle_open(&mut self) -> bool {
        if self.open { self.close() } else { self.open() }
    }

    /// Clear the current highlight and open submenus without closing the menu.
    /// Returns `true` if anything was highlighted or expanded. Useful after
    /// opening a menu via [`MenuState::open`] when the host wants no initial
    /// highlight (for example top-menu-bar hover switching); the next
    /// `Key::Down` starts at the first enabled selectable item.
    pub fn clear_highlight(&mut self) -> bool {
        let had =
            self.levels.iter().any(|level| level.highlighted.is_some()) || self.levels.len() > 1;
        self.levels.truncate(1);
        self.active_level = 0;
        self.levels[0].highlighted = None;
        had
    }

    fn set_highlight_in_level(&mut self, level: usize, index: usize) -> bool {
        let Some(target) = self.levels.get_mut(level) else {
            return false;
        };
        let changed = target.highlighted != Some(index);
        target.highlighted = Some(index);
        target.wheel_scrolled = false;
        target.scroll.ensure_visible(index);
        changed
    }

    fn move_highlight_in_level(&mut self, level: usize, delta: i32) -> bool {
        let n = self.items_at_level(level).len();
        if n == 0 {
            return false;
        }
        let current = self.levels.get(level).and_then(|l| l.highlighted);
        let mut idx = match current {
            Some(i) => i as i32,
            None if delta >= 0 => -1,
            None => n as i32,
        };
        let mut target = None;
        for _ in 0..n {
            idx = (idx + delta).rem_euclid(n as i32);
            let p = idx as usize;
            if self.items_at_level(level)[p].is_selectable() {
                target = Some(p);
                break;
            }
        }
        let Some(p) = target else {
            return false;
        };
        let changed = self.set_highlight_in_level(level, p);
        let closed = self.close_descendants_below(level);
        changed || closed
    }

    fn move_highlight_saturating_in_level(&mut self, level: usize, delta: i32) -> bool {
        let n = self.items_at_level(level).len();
        if n == 0 {
            return false;
        }
        let target = self
            .levels
            .get(level)
            .and_then(|l| l.highlighted)
            .map(|i| i as i32 + delta)
            .unwrap_or(if delta >= 0 { 0 } else { n as i32 - 1 })
            .clamp(0, n as i32 - 1) as usize;
        let mut found = None;
        if delta >= 0 {
            for i in target..n {
                if self.items_at_level(level)[i].is_selectable() {
                    found = Some(i);
                    break;
                }
            }
        } else {
            for i in (0..=target).rev() {
                if self.items_at_level(level)[i].is_selectable() {
                    found = Some(i);
                    break;
                }
            }
        }
        let Some(p) = found else {
            return false;
        };
        let changed = self.set_highlight_in_level(level, p);
        let closed = self.close_descendants_below(level);
        changed || closed
    }

    fn typeahead_in_level(&mut self, level: usize, ch: char) -> bool {
        if !ch.is_alphanumeric() {
            return false;
        }
        let needle = ch.to_lowercase().next().unwrap_or(ch);
        let current = self.levels.get(level).and_then(|l| l.highlighted);
        let start = current.map(|i| i + 1).unwrap_or(0);
        let n = self.items_at_level(level).len();
        let mut found = None;
        for step in 0..n {
            let i = (start + step) % n;
            let item = &self.items_at_level(level)[i];
            let matches = match item {
                MenuItem::Action {
                    label,
                    disabled: false,
                    ..
                }
                | MenuItem::Submenu {
                    label,
                    disabled: false,
                    ..
                } => label.to_lowercase().starts_with(needle),
                _ => false,
            };
            if matches {
                found = Some(i);
                break;
            }
        }
        let Some(p) = found else {
            return false;
        };
        let changed = self.set_highlight_in_level(level, p);
        let closed = self.close_descendants_below(level);
        changed || closed
    }

    /// Recompute geometry for all currently open submenu levels relative to
    /// their parent level/item rectangle, within `bounds`.
    fn layout_open_submenus(&mut self, bounds: Rect, max_width: u16, max_rows: u16) {
        if bounds.is_empty() {
            return;
        }
        let mut level = 1usize;
        while level < self.levels.len() {
            let parent_rect = self.levels[level - 1].rect;
            let Some(parent_index) = self.levels[level].parent_item else {
                self.levels.truncate(level);
                break;
            };
            let parent_offset = self.levels[level - 1].scroll.offset();
            if parent_index < parent_offset {
                self.levels.truncate(level);
                break;
            }
            let row = parent_index - parent_offset;
            if row >= parent_rect.h as usize {
                self.levels.truncate(level);
                break;
            }
            let row_y = parent_rect.y.saturating_add(row as u16);
            let child_info = {
                let parent_items = self.items_at_level(level - 1);
                let Some(MenuItem::Submenu {
                    items: children,
                    disabled: false,
                    ..
                }) = parent_items.get(parent_index)
                else {
                    self.levels.truncate(level);
                    break;
                };
                (
                    menu_items_width(children),
                    children.len(),
                    Self::first_selectable(children),
                )
            };
            let (natural_w, child_len, child_first) = child_info;
            let child_w = natural_w.min(max_width.max(1)).min(bounds.w.max(1)).max(1);
            let child_h = child_len
                .max(1)
                .min(max_rows.max(1) as usize)
                .min(bounds.h.max(1) as usize) as u16;
            let right_x = parent_rect.right();
            let x = if right_x.saturating_add(child_w) <= bounds.right() {
                right_x
            } else {
                parent_rect.x.saturating_sub(child_w).max(bounds.x)
            };
            let max_x = bounds.right().saturating_sub(child_w).max(bounds.x);
            let x = x.min(max_x).max(bounds.x);
            let max_y = bounds.bottom().saturating_sub(child_h).max(bounds.y);
            let y = row_y.min(max_y).max(bounds.y);
            let rect = Rect::new(x, y, child_w, child_h);
            let level_data = &mut self.levels[level];
            level_data.rect = rect;
            level_data.scroll.set_len(child_len);
            level_data.scroll.set_viewport(rect.h);
            if level_data.highlighted.is_none() {
                level_data.highlighted = child_first;
            }
            if !level_data.wheel_scrolled
                && let Some(h) = level_data.highlighted
            {
                level_data.scroll.ensure_visible(h);
            }
            level += 1;
        }
        if self.active_level >= self.levels.len() {
            self.active_level = self.levels.len().saturating_sub(1);
        }
    }

    /// Expand the submenu item `index` at `level` (enabled submenus only).
    /// Returns `true` if a new child level was opened; an already-open child
    /// for the same item is left in place and returns `false`.
    fn open_submenu(&mut self, level: usize, index: usize) -> bool {
        let valid = matches!(
            self.items_at_level(level).get(index),
            Some(MenuItem::Submenu {
                disabled: false,
                ..
            })
        );
        if !valid {
            return false;
        }
        let already = self.levels.len() > level.saturating_add(1)
            && self.levels[level + 1].parent_item == Some(index);
        if already {
            return false;
        }
        self.levels.truncate(level.saturating_add(1));
        if self.active_level > level {
            self.active_level = level;
        }
        let (len, first) = {
            let children = self.items_at_level(level)[index]
                .submenu_items()
                .unwrap_or(&[]);
            (children.len(), Self::first_selectable(children))
        };
        let mut scroll = ScrollState::new();
        scroll.set_len(len);
        self.levels.push(MenuLevel {
            parent_item: Some(index),
            highlighted: first,
            scroll,
            rect: Rect::default(),
            wheel_scrolled: false,
        });
        self.layout_open_submenus(
            self.layout_bounds,
            self.layout_max_width,
            self.layout_max_rows,
        );
        true
    }

    /// Open (if needed) and enter the submenu item at `level`/`index` for
    /// keyboard Right/Enter/Space. Returns `true` when the active state or
    /// submenu chain changed.
    fn enter_submenu_at(&mut self, level: usize, index: usize) -> bool {
        let already = self.levels.len() > level.saturating_add(1)
            && self.levels[level + 1].parent_item == Some(index);
        if !already && !self.open_submenu(level, index) {
            return false;
        }
        let child_level = level + 1;
        let changed = self.active_level != child_level;
        self.active_level = child_level;
        changed || !already
    }

    /// Hover/drag/press update for the item at `level`/`index`:
    /// * enabled action highlights it and closes old subtrees;
    /// * enabled submenu highlights it and expands its child;
    /// * non-selectable rows close old subtrees without changing the highlight.
    fn pointer_update_item(&mut self, level: usize, index: usize, open_submenu: bool) -> bool {
        let old_active = self.active_level;
        self.active_level = level;
        let mut changed = old_active != level;
        let kind = match self.items_at_level(level).get(index) {
            Some(MenuItem::Action {
                disabled: false, ..
            }) => 1u8,
            Some(MenuItem::Submenu {
                disabled: false, ..
            }) => 2u8,
            _ => 0u8,
        };
        match kind {
            1 => {
                changed |= self.set_highlight_in_level(level, index);
                changed |= self.close_descendants_below(level);
            }
            2 => {
                changed |= self.set_highlight_in_level(level, index);
                if open_submenu {
                    changed |= self.open_submenu(level, index);
                } else {
                    changed |= self.close_descendants_below(level);
                }
            }
            _ => {
                changed |= self.close_descendants_below(level);
            }
        }
        changed
    }

    fn level_hit(&self, x: u16, y: u16) -> Option<(usize, Option<usize>)> {
        for level in (0..self.levels.len()).rev() {
            let rect = self.levels[level].rect;
            if rect.contains(x, y) {
                let row = (y - rect.y) as usize;
                let idx = self.levels[level].scroll.offset() + row;
                let item = (idx < self.items_at_level(level).len()).then_some(idx);
                return Some((level, item));
            }
        }
        None
    }

    fn clear_hover_outside(&mut self) -> bool {
        let mut changed = false;
        if self.levels.len() > 1 {
            self.levels.truncate(1);
            self.active_level = 0;
            changed = true;
        }
        if self.levels[0].highlighted.take().is_some() {
            changed = true;
        }
        changed
    }

    /// Handle a key while the menu is open.
    ///
    /// `Up` / `Down` / `Home` / `End` / `PageUp` / `PageDown` / typeahead act
    /// on the active level (root or deepest entered submenu) and skip
    /// sections, separators and disabled items. `Right` / `Enter` / `Space`
    /// on an enabled submenu expands and enters it; `Left` leaves a submenu for
    /// its parent; `Esc` closes submenus one level at a time and only returns
    /// [`MenuOutcome::Close`] when the root closes. `Enter` / `Space` on an
    /// enabled leaf action closes the whole chain and returns
    /// [`MenuOutcome::Activate`] with its full root→leaf [`MenuPath`].
    pub fn handle_key(&mut self, key: Key) -> MenuOutcome {
        if !self.open {
            return MenuOutcome::Ignored;
        }
        match key {
            Key::Esc => {
                if self.close_deepest_submenu() {
                    MenuOutcome::Changed
                } else {
                    self.close();
                    MenuOutcome::Close
                }
            }
            Key::Left => {
                if self.active_level > 0 {
                    self.levels.truncate(self.active_level);
                    self.active_level -= 1;
                    MenuOutcome::Changed
                } else if self.close_deepest_submenu() {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Right => {
                let level = self.active_level;
                let Some(index) = self.levels.get(level).and_then(|l| l.highlighted) else {
                    return MenuOutcome::Ignored;
                };
                let enabled_submenu = matches!(
                    self.items_at_level(level).get(index),
                    Some(MenuItem::Submenu {
                        disabled: false,
                        ..
                    })
                );
                if enabled_submenu && self.enter_submenu_at(level, index) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Up => {
                let level = self.active_level;
                if self.move_highlight_in_level(level, -1) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Down => {
                let level = self.active_level;
                if self.move_highlight_in_level(level, 1) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Home => {
                let level = self.active_level;
                let next = Self::first_selectable(self.items_at_level(level));
                if let Some(next) = next {
                    let changed = self.set_highlight_in_level(level, next);
                    let closed = self.close_descendants_below(level);
                    if changed || closed {
                        MenuOutcome::Changed
                    } else {
                        MenuOutcome::Ignored
                    }
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::End => {
                let level = self.active_level;
                let next = Self::last_selectable(self.items_at_level(level));
                if let Some(next) = next {
                    let changed = self.set_highlight_in_level(level, next);
                    let closed = self.close_descendants_below(level);
                    if changed || closed {
                        MenuOutcome::Changed
                    } else {
                        MenuOutcome::Ignored
                    }
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::PageUp => {
                let level = self.active_level;
                let step = self
                    .levels
                    .get(level)
                    .map(|l| l.scroll.viewport().max(1))
                    .unwrap_or(1) as i32;
                if self.move_highlight_saturating_in_level(level, -step) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::PageDown => {
                let level = self.active_level;
                let step = self
                    .levels
                    .get(level)
                    .map(|l| l.scroll.viewport().max(1))
                    .unwrap_or(1) as i32;
                if self.move_highlight_saturating_in_level(level, step) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Enter | Key::Char(' ') => {
                let level = self.active_level;
                let Some(index) = self.levels.get(level).and_then(|l| l.highlighted) else {
                    return MenuOutcome::Ignored;
                };
                let (is_action, is_submenu) = match self.items_at_level(level).get(index) {
                    Some(item) => (item.is_action_enabled(), item.is_submenu_enabled()),
                    None => (false, false),
                };
                if is_action {
                    let path = self.path_for(level, index);
                    self.close();
                    MenuOutcome::Activate(path)
                } else if is_submenu && self.enter_submenu_at(level, index) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Char(ch) => {
                let level = self.active_level;
                if self.typeahead_in_level(level, ch) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            _ => MenuOutcome::Ignored,
        }
    }

    /// Handle a mouse event directed at the open menu chain (root plus any
    /// expanded submenus) using native-style press/drag/release selection.
    ///
    /// `rect` is the root menu rectangle returned by [`MenuState::layout`];
    /// expanded submenu rectangles come from the last layout and cover hit
    /// testing for hover/click/drag/wheel. Hosts should forward every event
    /// inside any open level, and should also forward left-button `Drag` /
    /// `Up` events while the menu is open even when the pointer leaves the
    /// rect (for example capture the press that opened the menu from a trigger
    /// button and keep forwarding the same gesture). The gesture works even if
    /// no `Down(Left)` was delivered inside the menu, such as when the press
    /// began on the trigger that opened it.
    ///
    /// Semantics:
    /// * `Down(Left)` inside any open level arms the press and highlights an
    ///   enabled action without activating; hovering/pressing/dragging over an
    ///   enabled submenu item highlights it and expands its child submenu.
    ///   Moving to a sibling switches/closes the old subtree; moving from a
    ///   parent row into its child submenu keeps the chain open.
    /// * `Move` / `Drag(Left)` over an enabled item updates the hovered level
    ///   and highlight; leaving all open level rectangles clears highlights and
    ///   closes submenus (returns [`MenuOutcome::Changed`] when something
    ///   changed).
    /// * `Up(Left)` over an enabled leaf action closes the whole chain and
    ///   returns [`MenuOutcome::Activate`] with its full root→leaf [`MenuPath`];
    ///   releasing over an enabled submenu expands it and keeps the menu open;
    ///   releasing inside a non-selectable row does not activate and keeps the
    ///   menu open; releasing outside every open level rect closes the whole
    ///   chain and returns [`MenuOutcome::Close`].
    /// * Wheel scrolling scrolls the hovered level's own [`ScrollState`] by one
    ///   row per event and makes that level active for keyboard input.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> MenuOutcome {
        if !self.open {
            return MenuOutcome::Ignored;
        }
        if self.levels[0].rect != rect {
            self.levels[0].rect = rect;
            if self.levels.len() > 1 {
                self.layout_open_submenus(
                    self.layout_bounds,
                    self.layout_max_width,
                    self.layout_max_rows,
                );
            }
        }
        let hit = self.level_hit(event.x, event.y);
        match event.kind {
            MouseKind::ScrollUp | MouseKind::ScrollDown => {
                let Some((level, _)) = hit else {
                    return MenuOutcome::Ignored;
                };
                let old_active = self.active_level;
                self.active_level = level;
                let scrolled = if matches!(event.kind, MouseKind::ScrollUp) {
                    self.levels[level].scroll.scroll_by(-1)
                } else {
                    self.levels[level].scroll.scroll_by(1)
                };
                if scrolled {
                    self.levels[level].wheel_scrolled = true;
                    if self.levels.len() > 1 && !self.layout_bounds.is_empty() {
                        self.layout_open_submenus(
                            self.layout_bounds,
                            self.layout_max_width,
                            self.layout_max_rows,
                        );
                    }
                }
                if scrolled || old_active != level {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                if matches!(event.kind, MouseKind::Drag(MouseButton::Left)) {
                    self.pressed = true;
                }
                match hit {
                    Some((level, Some(idx))) => {
                        if self.pointer_update_item(level, idx, true) {
                            MenuOutcome::Changed
                        } else {
                            MenuOutcome::Ignored
                        }
                    }
                    Some((level, None)) => {
                        let changed = self.active_level != level;
                        self.active_level = level;
                        if changed {
                            MenuOutcome::Changed
                        } else {
                            MenuOutcome::Ignored
                        }
                    }
                    None => {
                        if self.clear_hover_outside() {
                            MenuOutcome::Changed
                        } else {
                            MenuOutcome::Ignored
                        }
                    }
                }
            }
            MouseKind::Down(MouseButton::Left) => {
                let Some((level, item)) = hit else {
                    return MenuOutcome::Ignored;
                };
                self.pressed = true;
                match item {
                    Some(idx) => {
                        if self.pointer_update_item(level, idx, true) {
                            MenuOutcome::Changed
                        } else {
                            MenuOutcome::Ignored
                        }
                    }
                    None => {
                        let changed = self.active_level != level;
                        self.active_level = level;
                        if changed {
                            MenuOutcome::Changed
                        } else {
                            MenuOutcome::Ignored
                        }
                    }
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                self.pressed = false;
                let Some((level, item)) = hit else {
                    self.close();
                    return MenuOutcome::Close;
                };
                let Some(idx) = item else {
                    return MenuOutcome::Ignored;
                };
                let (is_action, is_submenu) = match self.items_at_level(level).get(idx) {
                    Some(item) => (item.is_action_enabled(), item.is_submenu_enabled()),
                    None => (false, false),
                };
                if is_action {
                    let path = self.path_for(level, idx);
                    self.close();
                    MenuOutcome::Activate(path)
                } else if is_submenu {
                    if self.pointer_update_item(level, idx, true) {
                        MenuOutcome::Changed
                    } else {
                        MenuOutcome::Ignored
                    }
                } else {
                    MenuOutcome::Ignored
                }
            }
            _ => MenuOutcome::Ignored,
        }
    }

    /// Compute the root menu rectangle inside `bounds` and lay out any open
    /// submenu chain, updating each level's scroll viewport. Call each frame
    /// before drawing or handling events when cascading submenus are used.
    ///
    /// Submenus open to the right of their parent level aligned with the
    /// parent item row, flip left when the right side lacks room, and are
    /// clamped inside `bounds`; each level scrolls independently using the
    /// same `max_rows`/`max_width` limits.
    pub fn layout(
        &mut self,
        anchor: Rect,
        bounds: Rect,
        max_width: u16,
        max_rows: u16,
        placement: PopupPlacement,
        gap: u16,
    ) -> Rect {
        let width = menu_items_width(&self.items);
        let w = width.min(max_width.max(1)).min(bounds.w.max(1)).max(1);
        let rows = self
            .items
            .len()
            .max(1)
            .min(max_rows.max(1) as usize)
            .min(bounds.h.max(1) as usize) as u16;
        let rect = place_overlay(anchor, (w, rows), bounds, placement, gap);
        self.layout_bounds = bounds;
        self.layout_max_width = max_width;
        self.layout_max_rows = max_rows;
        self.levels[0].rect = rect;
        self.levels[0].scroll.set_len(self.items.len());
        self.levels[0].scroll.set_viewport(rect.h);
        if !self.levels[0].wheel_scrolled
            && let Some(i) = self.levels[0].highlighted
        {
            self.levels[0].scroll.ensure_visible(i);
        }
        self.layout_open_submenus(bounds, max_width, max_rows);
        rect
    }

    fn render_level(&self, view: &mut View<'_>, level: usize, rect: Rect, style: &PopupStyle) {
        if rect.is_empty() {
            return;
        }
        let items = self.items_at_level(level);
        let level_state = &self.levels[level];
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', style.background);
        field.outline(field.rect(), style.border);
        if items.is_empty() {
            field.print(1, 0, "(empty)", style.muted);
            return;
        }
        for row in 0..rect.h {
            let pos = level_state.scroll.offset() + row as usize;
            let Some(item) = items.get(pos) else {
                break;
            };
            let highlighted = item.is_selectable() && level_state.highlighted == Some(pos);
            match item {
                MenuItem::Section { label } => {
                    if rect.w > 2 {
                        field.print_clipped(1, row, rect.w.saturating_sub(2), label, style.section);
                    }
                }
                MenuItem::Separator => {
                    let inner_w = rect.w.saturating_sub(2);
                    if inner_w > 0 {
                        let line = "─".repeat(inner_w as usize);
                        field.print_clipped(1, row, inner_w, &line, style.separator);
                    }
                }
                MenuItem::Action {
                    label,
                    hint,
                    disabled,
                    danger,
                } => {
                    let eff = if *disabled {
                        style.disabled
                    } else if highlighted {
                        style.selected
                    } else if *danger {
                        style.danger
                    } else {
                        style.text
                    };
                    if highlighted {
                        // Fill the whole interior row first so selection has
                        // one continuous background across label, gap and hint.
                        field.fill_char(Rect::new(0, row, rect.w, 1), ' ', style.selected);
                    }
                    let w = rect.w;
                    let hint_w = hint.as_ref().map(|h| text_width(h)).unwrap_or(0);
                    let label_w = w
                        .saturating_sub(4 + if hint_w > 0 { hint_w + 2 } else { 0 })
                        .max(1);
                    if w > 2 {
                        field.print_clipped(1, row, label_w, label, eff);
                    }
                    if let Some(h) = hint
                        && w >= hint_w + 3
                    {
                        field.print_clipped(w.saturating_sub(hint_w + 2), row, hint_w, h, eff);
                    }
                }
                MenuItem::Submenu {
                    label, disabled, ..
                } => {
                    let eff = if *disabled {
                        style.disabled
                    } else if highlighted {
                        style.selected
                    } else {
                        style.text
                    };
                    if highlighted {
                        field.fill_char(Rect::new(0, row, rect.w, 1), ' ', style.selected);
                    }
                    let w = rect.w;
                    let label_w = w.saturating_sub(4 + SUBMENU_ARROW_WIDTH + 1).max(1);
                    if w > 2 {
                        field.print_clipped(1, row, label_w, label, eff);
                    }
                    if w >= 3 {
                        let mut buf = [0u8; 4];
                        field.print(
                            w.saturating_sub(2),
                            row,
                            SUBMENU_ARROW.encode_utf8(&mut buf),
                            eff,
                        );
                    }
                }
            }
        }
    }

    /// Render the open menu and any expanded submenus using the resolved
    /// geometry from the last [`MenuState::layout`] call. `rect` is the root
    /// popup rectangle returned by `layout`.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &PopupStyle) {
        if rect.is_empty() {
            return;
        }
        for level in 0..self.levels.len() {
            let level_rect = if level == 0 {
                rect
            } else {
                self.levels[level].rect
            };
            if level_rect.is_empty() {
                continue;
            }
            self.render_level(view, level, level_rect, style);
        }
    }
}

/// Outcome of a [`DropdownButton`] mouse or keyboard interaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropdownOutcome {
    /// Event was not relevant to the dropdown (closed and outside the trigger,
    /// non-left mouse buttons, or unchanged highlight outside the popup).
    Ignored,
    /// Menu opened by pressing the trigger (or keyboard open key).
    Open,
    /// Highlight/scroll changed, or the trigger press was released on the
    /// trigger while keeping the menu open.
    Changed,
    /// Leaf menu action at this full root→leaf [`MenuPath`] was activated
    /// (the whole menu chain closed in state).
    Activate(MenuPath),
    /// Menu closed without activation (outside press/release, trigger click
    /// toggle, or `Esc`; menu closed in state).
    Close,
}

/// Reusable dropdown/menu-button controller around [`MenuState`].
///
/// It owns the complete trigger + popup interaction so hosts do not have to
/// hand-roll trigger rects, plain-click release checks or press-drag-release
/// bookkeeping. The host provides the full trigger hit rectangle (for
/// example an entire custom-drawn slot header) and layout bounds; the
/// controller opens the popup, keeps it open when a plain click releases on
/// the trigger, supports press-drag-release over menu items, cancels when
/// dragging out and releasing outside, closes on outside clicks, and routes
/// keyboard/wheel events to [`MenuState`]. The trigger visual itself remains
/// host-drawn (use [`DropdownButton::is_open`] /
/// [`DropdownButton::is_trigger_pressed`] for styling).
///
/// Call [`DropdownButton::layout`] each frame to update the trigger/popup
/// rectangles, forward mouse events while the menu is open or the pointer is
/// on the trigger (including `Drag(Left)` / `Up(Left)` outside the trigger or
/// popup under mouse capture), and render the popup with
/// [`DropdownButton::render`] or [`DropdownButton::menu`].
///
/// ```
/// use canvat::{DropdownButton, DropdownOutcome, MenuItem, MouseButton, MouseEvent, MouseKind, PopupPlacement, Rect};
///
/// let mut dropdown = DropdownButton::new(vec![
///     MenuItem::action("Rename"),
///     MenuItem::action("Delete").danger(),
/// ]);
/// let trigger = Rect::new(4, 2, 30, 1); // full clicked header/button rect
/// let bounds = Rect::new(0, 0, 80, 24);
/// let popup = dropdown.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
/// let click = MouseEvent {
///     x: 25, y: 2, x_frac: 0, y_frac: 0,
///     kind: MouseKind::Down(MouseButton::Left), clicks: 1,
///     ctrl: false, alt: false, shift: false, wheel_x: 0, wheel_y: 0,
/// };
/// assert_eq!(dropdown.handle_mouse(click), DropdownOutcome::Open);
/// assert!(dropdown.is_open());
/// let release = MouseEvent { kind: MouseKind::Up(MouseButton::Left), ..click };
/// assert_eq!(dropdown.handle_mouse(release), DropdownOutcome::Changed);
/// assert!(dropdown.is_open());
/// let _ = popup;
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropdownButton {
    menu: MenuState,
    trigger_rect: Rect,
    popup_rect: Rect,
    trigger_pressed: bool,
    dragged: bool,
}

impl DropdownButton {
    /// Create a closed dropdown button with `items`.
    pub fn new(items: Vec<MenuItem>) -> Self {
        Self::with_menu(MenuState::new(items))
    }

    /// Create a closed dropdown button wrapping an existing [`MenuState`].
    pub fn with_menu(menu: MenuState) -> Self {
        let mut button = Self {
            menu,
            trigger_rect: Rect::default(),
            popup_rect: Rect::default(),
            trigger_pressed: false,
            dragged: false,
        };
        button.close();
        button
    }

    /// Access the underlying menu state for inspection/rendering helpers.
    pub const fn menu(&self) -> &MenuState {
        &self.menu
    }

    /// Mutable access to the underlying menu state (for example to replace
    /// items while closed).
    pub fn menu_mut(&mut self) -> &mut MenuState {
        &mut self.menu
    }

    /// Replace the menu items.
    pub fn set_items(&mut self, items: Vec<MenuItem>) {
        self.menu.set_items(items);
    }

    /// Menu items.
    pub fn items(&self) -> &[MenuItem] {
        self.menu.items()
    }

    /// Whether the dropdown menu is currently open.
    pub const fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Whether a left-button press that started on the trigger is currently
    /// active (used for trigger visual/pressed feedback).
    pub const fn is_trigger_pressed(&self) -> bool {
        self.trigger_pressed
    }

    /// Highlighted root-level menu item index while open.
    pub fn highlighted(&self) -> Option<usize> {
        self.menu.highlighted()
    }

    /// First visible root-level menu item index.
    pub fn scroll_offset(&self) -> usize {
        self.menu.scroll_offset()
    }

    /// Full trigger hit rectangle last supplied to [`DropdownButton::layout`].
    pub const fn trigger_rect(&self) -> Rect {
        self.trigger_rect
    }

    /// Popup rectangle last computed by [`DropdownButton::layout`] /
    /// [`DropdownButton::layout_with_anchor`].
    pub const fn popup_rect(&self) -> Rect {
        self.popup_rect
    }

    /// Open the menu programmatically (for example from a keyboard shortcut).
    pub fn open(&mut self) -> bool {
        self.trigger_pressed = false;
        self.dragged = false;
        self.menu.open()
    }

    /// Close the menu programmatically and clear trigger-press state.
    pub fn close(&mut self) -> bool {
        self.trigger_pressed = false;
        self.dragged = false;
        self.menu.close()
    }

    /// Toggle the menu open state programmatically.
    pub fn toggle_open(&mut self) -> bool {
        if self.menu.is_open() {
            self.close()
        } else {
            self.open()
        }
    }

    /// Compute popup geometry using `trigger` as both the full trigger hit
    /// rectangle and layout anchor. The rectangles are stored for subsequent
    /// [`DropdownButton::handle_mouse`] / [`DropdownButton::render`] calls.
    /// Returns the popup rectangle.
    pub fn layout(
        &mut self,
        trigger: Rect,
        bounds: Rect,
        max_width: u16,
        max_rows: u16,
        placement: PopupPlacement,
        gap: u16,
    ) -> Rect {
        self.layout_with_anchor(
            trigger, trigger, bounds, max_width, max_rows, placement, gap,
        )
    }

    /// Like [`DropdownButton::layout`] but positions the popup relative to a
    /// separate `anchor` rectangle while `trigger` remains the full clicked
    /// hit region (for example a narrow title cell inside a wide header).
    #[allow(clippy::too_many_arguments)]
    pub fn layout_with_anchor(
        &mut self,
        trigger: Rect,
        anchor: Rect,
        bounds: Rect,
        max_width: u16,
        max_rows: u16,
        placement: PopupPlacement,
        gap: u16,
    ) -> Rect {
        self.trigger_rect = trigger;
        self.popup_rect = self
            .menu
            .layout(anchor, bounds, max_width, max_rows, placement, gap);
        self.popup_rect
    }

    /// Render the open popup with the geometry from the last
    /// [`DropdownButton::layout`] call. Does nothing while closed.
    pub fn render(&self, view: &mut View<'_>, style: &PopupStyle) {
        if self.menu.is_open() && !self.popup_rect.is_empty() {
            self.menu.render(view, self.popup_rect, style);
        }
    }

    fn map_menu_outcome(&mut self, outcome: MenuOutcome) -> DropdownOutcome {
        if !self.menu.is_open() {
            self.trigger_pressed = false;
            self.dragged = false;
        }
        match outcome {
            MenuOutcome::Ignored => DropdownOutcome::Ignored,
            MenuOutcome::Changed => DropdownOutcome::Changed,
            MenuOutcome::Close => DropdownOutcome::Close,
            MenuOutcome::Activate(path) => DropdownOutcome::Activate(path),
        }
    }

    fn delegate_menu_mouse(&mut self, event: MouseEvent) -> DropdownOutcome {
        let outcome = self.menu.handle_mouse(self.popup_rect, event);
        self.map_menu_outcome(outcome)
    }

    /// Handle a mouse event for the trigger/popup interaction.
    ///
    /// Call [`DropdownButton::layout`] first each frame so the full trigger
    /// and popup rectangles are known. Hosts should forward mouse events when
    /// the pointer is on the trigger, while the menu is open, and while a
    /// trigger press is active (including `Drag(Left)` / `Up(Left)` outside
    /// the trigger/popup under mouse capture).
    ///
    /// Semantics:
    /// * `Down(Left)` on the trigger while closed opens the menu
    ///   ([`DropdownOutcome::Open`]) and arms a trigger press.
    /// * Releasing (`Up(Left)`) on the same trigger — or anywhere over a
    ///   clamped popup that happens to overlap the trigger/cursor — without a
    ///   real drag keeps the menu open ([`DropdownOutcome::Changed`]) and
    ///   never activates the item under the cursor. This uses the full trigger
    ///   rectangle, not a 1x1 anchor.
    /// * While a trigger press is armed, only explicit `Drag(Left)` events
    ///   drive press-drag highlighting/selection; `Move` events are ignored
    ///   (so a popup opening under the pointer cannot highlight/activate an
    ///   item). A drag confined to the trigger rectangle counts as jitter and
    ///   is not treated as drag selection.
    /// * Once a `Drag(Left)` leaves the trigger rectangle, the press becomes an
    ///   explicit drag. Releasing over any enabled visible leaf action
    ///   ([`DropdownOutcome::Activate`]) — including an item in a clamped
    ///   popup or cascaded submenu overlapping the trigger rectangle, even
    ///   after dragging away and back — activates it and returns its full
    ///   root→leaf [`MenuPath`]. Releasing outside the whole expanded popup
    ///   chain after dragging cancels ([`DropdownOutcome::Close`]), including
    ///   over the trigger area not covered by the popup.
    /// * A second `Down(Left)` on the trigger while open toggles it closed
    ///   only when the point is outside the visible popup chain (a visible
    ///   popup/submenu hit takes precedence even if the popup overlaps the
    ///   trigger rectangle); `Down(Left)` outside the chain/trigger also
    ///   closes; releases outside close without activation.
    /// * While open, menu clicks/drags/releases/wheel are delegated to
    ///   [`MenuState::handle_mouse`] and hit testing covers all expanded
    ///   submenu rectangles; right/middle clicks are ignored so context menus
    ///   are unaffected.
    pub fn handle_mouse(&mut self, event: MouseEvent) -> DropdownOutcome {
        if !self.menu.is_open() {
            self.trigger_pressed = false;
            self.dragged = false;
            return match event.kind {
                MouseKind::Down(MouseButton::Left)
                    if self.trigger_rect.contains(event.x, event.y) =>
                {
                    if self.menu.open() {
                        self.trigger_pressed = true;
                        DropdownOutcome::Open
                    } else {
                        DropdownOutcome::Ignored
                    }
                }
                _ => DropdownOutcome::Ignored,
            };
        }

        let in_trigger = self.trigger_rect.contains(event.x, event.y);
        let in_popup = self.popup_rect.contains(event.x, event.y)
            || self.menu.contains_point(event.x, event.y);
        if self.trigger_pressed {
            return match event.kind {
                MouseKind::Up(MouseButton::Left) => {
                    let dragged = self.dragged;
                    self.trigger_pressed = false;
                    self.dragged = false;
                    if dragged && in_popup {
                        // An explicit drag that leaves the trigger and
                        // releases over any visible popup item (including an
                        // overlap with the trigger) delegates so the menu can
                        // activate it.
                        self.delegate_menu_mouse(event)
                    } else if dragged {
                        // Dragging away and releasing outside the popup
                        // cancels, even over trigger area not covered by the
                        // popup.
                        self.menu.close();
                        DropdownOutcome::Close
                    } else if in_trigger || in_popup {
                        // Plain click or jitter confined to the trigger:
                        // release on the trigger or on a clamped popup
                        // overlapping it keeps the menu open without
                        // activating the item under the cursor.
                        DropdownOutcome::Changed
                    } else {
                        self.menu.close();
                        DropdownOutcome::Close
                    }
                }
                MouseKind::Drag(MouseButton::Left) => {
                    // Only explicit Drag(Left) leaving the full trigger
                    // rectangle counts as a meaningful drag. This lets the
                    // user drag away and later back to an item (including an
                    // overlap with the trigger) while ignoring trigger jitter.
                    if !in_trigger {
                        self.dragged = true;
                    }
                    self.delegate_menu_mouse(event)
                }
                MouseKind::Move => {
                    // Pointer motion without a drag must not highlight/select
                    // just because the popup opened under the cursor.
                    DropdownOutcome::Ignored
                }
                MouseKind::ScrollUp | MouseKind::ScrollDown if in_popup => {
                    self.delegate_menu_mouse(event)
                }
                MouseKind::ScrollUp | MouseKind::ScrollDown => DropdownOutcome::Ignored,
                _ => DropdownOutcome::Ignored,
            };
        }

        match event.kind {
            MouseKind::Down(MouseButton::Left) => {
                if in_popup {
                    // A visible popup hit wins even when the popup overlaps
                    // the trigger rectangle (clamped long menus).
                    self.delegate_menu_mouse(event)
                } else {
                    // Trigger click outside the visible popup toggles closed;
                    // clicks outside both also close.
                    self.menu.close();
                    DropdownOutcome::Close
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                if in_popup {
                    self.delegate_menu_mouse(event)
                } else if in_trigger {
                    DropdownOutcome::Ignored
                } else {
                    self.menu.close();
                    DropdownOutcome::Close
                }
            }
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => self.delegate_menu_mouse(event),
            MouseKind::ScrollUp | MouseKind::ScrollDown => {
                if in_popup {
                    self.delegate_menu_mouse(event)
                } else {
                    DropdownOutcome::Ignored
                }
            }
            _ => DropdownOutcome::Ignored,
        }
    }

    /// Handle a key while the dropdown is focused.
    ///
    /// While open, keys are delegated to [`MenuState::handle_key`] (`Up` /
    /// `Down` / `Home` / `End` / `PageUp` / `PageDown` / typeahead /
    /// `Enter` / `Space` / `Right` / `Left` / `Esc`) for the active menu level,
    /// including cascaded submenus. While closed, `Down`, `Enter` or `Space`
    /// opens the menu.
    pub fn handle_key(&mut self, key: Key) -> DropdownOutcome {
        if !self.menu.is_open() {
            self.trigger_pressed = false;
            self.dragged = false;
            return match key {
                Key::Down | Key::Enter | Key::Char(' ') => {
                    if self.menu.open() {
                        DropdownOutcome::Open
                    } else {
                        DropdownOutcome::Ignored
                    }
                }
                _ => DropdownOutcome::Ignored,
            };
        }
        let outcome = self.menu.handle_key(key);
        self.map_menu_outcome(outcome)
    }
}

/// Result of interacting with a [`MenuBarState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuBarOutcome {
    /// No change.
    Ignored,
    /// Hover highlight changed.
    Hover,
    /// Menu title at this index should be opened.
    Open(usize),
    /// Another menu title became active while one was open.
    Switch(usize),
    /// The active menu was closed/toggled off.
    Close,
}

/// State for a top menu bar (`File / Edit / View ...`) whose dropdown menus
/// are [`MenuState`] instances positioned under the clicked title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuBarState {
    titles: Vec<String>,
    active: Option<usize>,
    hovered: Option<usize>,
}

impl MenuBarState {
    /// Create a menu bar with the given titles.
    pub fn new<I, S>(titles: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            titles: titles.into_iter().map(Into::into).collect(),
            active: None,
            hovered: None,
        }
    }

    /// Titles.
    pub fn titles(&self) -> &[String] {
        &self.titles
    }

    /// Number of titles.
    pub fn len(&self) -> usize {
        self.titles.len()
    }

    /// True if there are no titles.
    pub fn is_empty(&self) -> bool {
        self.titles.is_empty()
    }

    /// Currently active/open title index.
    pub const fn active(&self) -> Option<usize> {
        self.active
    }

    /// Hovered title index.
    pub const fn hovered(&self) -> Option<usize> {
        self.hovered
    }

    /// Open the menu at `index`.
    pub fn open(&mut self, index: usize) -> bool {
        if index >= self.titles.len() {
            return false;
        }
        self.active = Some(index);
        true
    }

    /// Close any active menu and clear the hovered title highlight. Returns
    /// `true` if either `active` or `hovered` was set.
    pub fn close(&mut self) -> bool {
        let had = self.active.is_some() || self.hovered.is_some();
        self.active = None;
        self.hovered = None;
        had
    }

    fn spans(&self, rect: Rect) -> Vec<(u16, u16)> {
        let mut out = Vec::with_capacity(self.titles.len());
        let mut x = 0u16;
        for title in &self.titles {
            if x >= rect.w {
                break;
            }
            let w = text_width(title).saturating_add(2);
            out.push((x, w.min(rect.w - x)));
            x = x.saturating_add(w);
        }
        out
    }

    /// Rectangle of title `index` inside the bar `rect`.
    pub fn item_rect(&self, rect: Rect, index: usize) -> Option<Rect> {
        let (x, w) = *self.spans(rect).get(index)?;
        Some(Rect::new(rect.x + x, rect.y, w, 1))
    }

    /// Hit-test a title index inside `rect`.
    pub fn hit(&self, rect: Rect, x: u16, y: u16) -> Option<usize> {
        if y != rect.y || x < rect.x || x >= rect.right() {
            return None;
        }
        let rel = x - rect.x;
        for (i, (start, w)) in self.spans(rect).into_iter().enumerate() {
            if rel >= start && rel < start.saturating_add(w) {
                return Some(i);
            }
            if rel < start {
                break;
            }
        }
        None
    }

    /// Handle mouse hover/click on the menu bar.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> MenuBarOutcome {
        let hit = self.hit(rect, event.x, event.y);
        match event.kind {
            MouseKind::Move => {
                let changed = self.hovered != hit;
                self.hovered = hit;
                if let Some(active) = self.active {
                    if let Some(h) = hit
                        && h != active
                    {
                        self.active = Some(h);
                        return MenuBarOutcome::Switch(h);
                    }
                    if changed {
                        return MenuBarOutcome::Hover;
                    }
                } else if changed {
                    return MenuBarOutcome::Hover;
                }
                MenuBarOutcome::Ignored
            }
            MouseKind::Down(crate::app::MouseButton::Left) => {
                self.hovered = hit;
                if let Some(h) = hit {
                    if self.active == Some(h) {
                        self.active = None;
                        MenuBarOutcome::Close
                    } else {
                        self.active = Some(h);
                        MenuBarOutcome::Open(h)
                    }
                } else if self.active.take().is_some() {
                    MenuBarOutcome::Close
                } else {
                    MenuBarOutcome::Ignored
                }
            }
            _ => MenuBarOutcome::Ignored,
        }
    }

    /// Handle Left/Right/Esc while a title is active.
    pub fn handle_key(&mut self, key: Key) -> MenuBarOutcome {
        let Some(active) = self.active else {
            return MenuBarOutcome::Ignored;
        };
        let n = self.titles.len();
        if n == 0 {
            return MenuBarOutcome::Close;
        }
        match key {
            Key::Esc => {
                self.active = None;
                MenuBarOutcome::Close
            }
            Key::Left => {
                let next = (active + n - 1) % n;
                self.active = Some(next);
                MenuBarOutcome::Switch(next)
            }
            Key::Right => {
                let next = (active + 1) % n;
                self.active = Some(next);
                MenuBarOutcome::Switch(next)
            }
            _ => MenuBarOutcome::Ignored,
        }
    }

    /// Render titles padded with one space each side.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &ControlStyle) {
        if rect.is_empty() || self.titles.is_empty() {
            return;
        }
        let mut field = view.region(rect);
        for (i, (start, w)) in self.spans(rect).into_iter().enumerate() {
            if start >= field.width() || w == 0 {
                break;
            }
            let eff = if self.active == Some(i) {
                style.active
            } else if self.hovered == Some(i) {
                style.hover
            } else {
                style.normal
            };
            let text = format!(" {} ", self.titles[i]);
            field.print_clipped(start, 0, w, &text, eff);
        }
    }
}

/// One entry in a [`CommandPaletteState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandItem {
    /// Command label.
    pub label: String,
    /// Optional group / secondary text.
    pub group: Option<String>,
    /// Optional shortcut hint.
    pub hint: Option<String>,
    /// Disabled commands are shown muted and cannot activate.
    pub disabled: bool,
}

impl CommandItem {
    /// Create an enabled command.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            group: None,
            hint: None,
            disabled: false,
        }
    }

    /// Set group / secondary text.
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Set shortcut hint.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Mark disabled.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

/// Outcome of [`CommandPaletteState::handle_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteOutcome {
    /// Event ignored.
    Ignored,
    /// Query or highlighted result changed.
    Changed,
    /// Command at this index in the original items was activated.
    Activate(usize),
    /// `Esc` requested close.
    Close,
}

/// Lightweight global command-palette state composed from
/// [`TextInputState`] + filtered rows; render it inside an overlay layer.
#[derive(Clone, Debug)]
pub struct CommandPaletteState {
    input: TextInputState,
    items: Vec<CommandItem>,
    filtered: Vec<usize>,
    selected: usize,
    scroll: ScrollState,
}

impl CommandPaletteState {
    /// Create an empty-query palette over `items`.
    pub fn new(items: Vec<CommandItem>) -> Self {
        let filtered: Vec<usize> = (0..items.len()).collect();
        let mut scroll = ScrollState::new();
        scroll.set_len(filtered.len());
        Self {
            input: TextInputState::new(),
            items,
            filtered,
            selected: 0,
            scroll,
        }
    }

    /// Underlying query input state.
    pub fn input(&self) -> &TextInputState {
        &self.input
    }

    /// Mutable query input state.
    ///
    /// After editing the text directly through this handle, call
    /// [`CommandPaletteState::refilter`] to update the filtered list,
    /// selection and scroll position without replacing the input text or
    /// losing the cursor/selection.
    pub fn input_mut(&mut self) -> &mut TextInputState {
        &mut self.input
    }

    /// Current query text.
    pub fn query(&self) -> &str {
        self.input.text()
    }

    /// All command items.
    pub fn items(&self) -> &[CommandItem] {
        &self.items
    }

    /// Filtered item indices in display order.
    pub fn filtered(&self) -> &[usize] {
        &self.filtered
    }

    /// Selected position within [`CommandPaletteState::filtered`].
    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// Selected command index in the original items.
    pub fn selected_item(&self) -> Option<usize> {
        self.filtered.get(self.selected).copied()
    }

    /// First visible filtered position.
    pub const fn scroll_offset(&self) -> usize {
        self.scroll.offset()
    }

    /// Number of visible result rows.
    pub const fn viewport(&self) -> u16 {
        self.scroll.viewport()
    }

    /// Set visible result rows and keep the selection visible.
    pub fn set_viewport(&mut self, rows: u16) {
        self.scroll.set_viewport(rows);
        self.scroll.ensure_visible(self.selected);
    }

    /// Replace query text, re-filter and select the first enabled result.
    /// The cursor moves to the end of the new text (via
    /// `TextInputState::set_text`).
    pub fn set_query(&mut self, query: &str) {
        self.input.set_text(query);
        self.refilter();
    }

    /// Re-run filtering from the current [`CommandPaletteState::input`] text
    /// without modifying the input state (cursor, selection and composition
    /// are preserved).
    ///
    /// Call this after editing the query through
    /// [`CommandPaletteState::input_mut`] (for example typing, pasting or
    /// programmatic edits). Filtered results, selection and scroll are
    /// refreshed using the same rules as [`CommandPaletteState::set_query`]:
    /// selection moves to the first enabled match (falling back to position
    /// `0` when all matches are disabled) and the viewport scroll ensures the
    /// selection is visible.
    pub fn refilter(&mut self) {
        let needle = self.input.text().trim().to_lowercase();
        self.filtered.clear();
        for (i, item) in self.items.iter().enumerate() {
            if needle.is_empty()
                || item.label.to_lowercase().contains(&needle)
                || item
                    .group
                    .as_ref()
                    .is_some_and(|g| g.to_lowercase().contains(&needle))
            {
                self.filtered.push(i);
            }
        }
        self.selected = self.first_enabled().unwrap_or(0);
        self.scroll.set_len(self.filtered.len());
        self.scroll.scroll_to(0);
        self.scroll.ensure_visible(self.selected);
    }

    fn first_enabled(&self) -> Option<usize> {
        self.filtered.iter().position(|&i| !self.items[i].disabled)
    }

    fn move_selected(&mut self, delta: i32) -> bool {
        let n = self.filtered.len();
        if n == 0 {
            return false;
        }
        let target = self
            .selected
            .saturating_add_signed(delta as isize)
            .min(n - 1);
        let iter: Box<dyn Iterator<Item = usize>> = if delta >= 0 {
            Box::new(target..n)
        } else {
            Box::new((0..=target).rev())
        };
        let mut new_sel = None;
        for i in iter {
            if !self.items[self.filtered[i]].disabled {
                new_sel = Some(i);
                break;
            }
        }
        if new_sel.is_none() {
            let all = 0..n;
            if delta >= 0 {
                new_sel = all
                    .clone()
                    .find(|&i| !self.items[self.filtered[i]].disabled);
            } else {
                new_sel = all.rev().find(|&i| !self.items[self.filtered[i]].disabled);
            }
        }
        if let Some(i) = new_sel {
            let changed = i != self.selected;
            self.selected = i;
            self.scroll.ensure_visible(i);
            changed
        } else {
            false
        }
    }

    /// Handle a key event (`Esc` close, `Enter` activate, arrows navigate;
    /// other editing keys go to the query input).
    pub fn handle_key(&mut self, key: KeyEvent, ticks: u64) -> PaletteOutcome {
        match key.key {
            Key::Esc if !key.ctrl && !key.alt => PaletteOutcome::Close,
            Key::Enter if !key.ctrl && !key.alt => {
                if let Some(item) = self.selected_item()
                    && !self.items[item].disabled
                {
                    PaletteOutcome::Activate(item)
                } else {
                    PaletteOutcome::Ignored
                }
            }
            Key::Up if !key.ctrl && !key.alt => {
                if self.move_selected(-1) {
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                }
            }
            Key::Down if !key.ctrl && !key.alt => {
                if self.move_selected(1) {
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                }
            }
            Key::PageUp if !key.ctrl && !key.alt => {
                let step = self.scroll.viewport().max(1) as i32;
                if self.move_selected(-step) {
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                }
            }
            Key::PageDown if !key.ctrl && !key.alt => {
                let step = self.scroll.viewport().max(1) as i32;
                if self.move_selected(step) {
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                }
            }
            _ => {
                let before = self.input.text().to_string();
                if self.input.handle_key(key, ticks) && self.input.text() != before {
                    self.refilter();
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                }
            }
        }
    }

    fn scroll_results(&mut self, delta: i32) -> bool {
        if !self.scroll.scroll_by(delta) {
            return false;
        }
        // Keep the selection inside the visible window after wheel scrolling.
        // If the scroll pushed it out, move it to the nearest enabled row in
        // the new window (first row when scrolling down, last when up).
        let visible = self.scroll.visible_range();
        if visible.is_empty() || visible.contains(&self.selected) {
            return true;
        }
        let new_sel = if delta >= 0 {
            visible
                .clone()
                .find(|&i| !self.items[self.filtered[i]].disabled)
        } else {
            visible
                .rev()
                .find(|&i| !self.items[self.filtered[i]].disabled)
        };
        if let Some(i) = new_sel {
            self.selected = i;
        }
        true
    }

    /// Handle mouse hover/click and wheel scrolling over the result list
    /// `rect`.
    ///
    /// `ScrollUp`/`ScrollDown` scroll the list by
    /// [`ScrollState::WHEEL_STEP`](crate::ScrollState::WHEEL_STEP) rows (`3`)
    /// and keep the selection visible (the selection stays put while visible,
    /// and follows the viewport edge when scrolling would hide it). Returns
    /// [`PaletteOutcome::Changed`] only when the scroll offset or selection
    /// actually changed; events outside `rect` or at a scroll boundary return
    /// [`PaletteOutcome::Ignored`]. Hover (`Move`) and left click
    /// (`Down(Left)`) keep their existing behavior.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> PaletteOutcome {
        if !rect.contains(event.x, event.y) {
            return PaletteOutcome::Ignored;
        }
        match event.kind {
            MouseKind::ScrollUp => {
                return if self.scroll_results(-ScrollState::WHEEL_STEP) {
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                };
            }
            MouseKind::ScrollDown => {
                return if self.scroll_results(ScrollState::WHEEL_STEP) {
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                };
            }
            _ => {}
        }
        let row = (event.y - rect.y) as usize;
        let pos = self.scroll.offset() + row;
        if pos >= self.filtered.len() || row >= self.scroll.viewport() as usize {
            return PaletteOutcome::Ignored;
        }
        match event.kind {
            MouseKind::Move => {
                if self.selected != pos && !self.items[self.filtered[pos]].disabled {
                    self.selected = pos;
                    PaletteOutcome::Changed
                } else {
                    PaletteOutcome::Ignored
                }
            }
            MouseKind::Down(crate::app::MouseButton::Left) => {
                let item = self.filtered[pos];
                if self.items[item].disabled {
                    PaletteOutcome::Ignored
                } else {
                    self.selected = pos;
                    PaletteOutcome::Activate(item)
                }
            }
            _ => PaletteOutcome::Ignored,
        }
    }

    /// Render the filtered command rows into `rect`.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &PopupStyle) {
        if rect.is_empty() {
            return;
        }
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', style.background);
        if self.filtered.is_empty() {
            field.print(1, 0, "(no commands)", style.muted);
            return;
        }
        for row in 0..rect.h {
            let pos = self.scroll.offset() + row as usize;
            let Some(&item_idx) = self.filtered.get(pos) else {
                break;
            };
            let item = &self.items[item_idx];
            let highlighted = !item.disabled && pos == self.selected;
            let eff = if item.disabled {
                style.disabled
            } else if highlighted {
                style.selected
            } else {
                style.text
            };
            if highlighted {
                field.fill_char(Rect::new(0, row, rect.w, 1), ' ', style.selected);
            }
            let mut text = String::new();
            if let Some(group) = &item.group {
                text.push_str(group);
                text.push_str(" › ");
            }
            text.push_str(&item.label);
            let hint_w = item.hint.as_ref().map(|h| text_width(h)).unwrap_or(0);
            let text_w = rect
                .w
                .saturating_sub(3 + if hint_w > 0 { hint_w + 2 } else { 0 });
            field.print_clipped(1, row, text_w.max(1), &text, eff);
            if let Some(hint) = &item.hint
                && rect.w >= hint_w + 2
            {
                field.print_clipped(rect.w - hint_w - 1, row, hint_w, hint, eff);
            }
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
    use crate::style::{Mods, Style};
    use crate::theme::Theme;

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

    fn sample_items() -> Vec<MenuItem> {
        vec![
            MenuItem::action("New").hint("Ctrl+N"),
            MenuItem::separator(),
            MenuItem::action("Delete").disabled(),
            MenuItem::action("Remove").danger(),
        ]
    }

    #[test]
    fn menu_navigation_skips_separators_and_disabled() {
        let mut menu = MenuState::new(sample_items());
        assert!(!menu.is_open());
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Ignored);
        assert!(menu.open());
        assert_eq!(menu.highlighted(), Some(0));
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(0));
        assert_eq!(menu.handle_key(Key::End), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(menu.handle_key(Key::Home), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(0));
        assert_eq!(menu.handle_key(Key::Char('r')), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(
            menu.handle_key(Key::Enter),
            MenuOutcome::Activate(MenuPath::root(3))
        );
        assert!(!menu.is_open());
    }

    #[test]
    fn menu_mouse_layout_and_render() {
        let mut menu = MenuState::new(sample_items());
        menu.open();
        let bounds = Rect::new(0, 0, 30, 8);
        let anchor = Rect::new(25, 6, 3, 1);
        let rect = menu.layout(anchor, bounds, 24, 6, PopupPlacement::Below, 0);
        assert!(rect.w <= 24 && rect.w >= 10);
        assert!(rect.right() <= bounds.right());
        assert!(rect.bottom() <= bounds.bottom());
        assert!(rect.y < anchor.y); // flipped above near bottom

        // Hover skips separator/disabled; click activates an enabled row.
        let hover = menu.handle_mouse(rect, mouse(rect.x + 1, rect.y + 1, MouseKind::Move));
        assert_eq!(hover, MenuOutcome::Ignored);
        let hover = menu.handle_mouse(rect, mouse(rect.x + 1, rect.y + 3, MouseKind::Move));
        assert_eq!(hover, MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(3));
        let hover = menu.handle_mouse(rect, mouse(rect.x + 1, rect.y, MouseKind::Move));
        assert_eq!(hover, MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(0));
        // Press highlights without activating; releasing over the same row
        // activates it (plain click).
        let press = menu.handle_mouse(
            rect,
            mouse(rect.x + 1, rect.y, MouseKind::Down(MouseButton::Left)),
        );
        assert_eq!(press, MenuOutcome::Ignored);
        assert!(menu.is_pressed());
        assert!(menu.is_open());
        let click = menu.handle_mouse(
            rect,
            mouse(rect.x + 1, rect.y, MouseKind::Up(MouseButton::Left)),
        );
        assert_eq!(click, MenuOutcome::Activate(MenuPath::root(0)));
        assert!(!menu.is_open());
        assert!(!menu.is_pressed());

        menu.open();
        let mut buf = Buffer::new(30, 8);
        {
            let mut v = buf.view();
            menu.render(&mut v, rect, &PopupStyle::default());
        }
    }

    fn high_contrast_popup() -> PopupStyle {
        PopupStyle {
            background: Style::new()
                .fg(Color::rgb(220, 220, 220))
                .bg(Color::rgb(10, 20, 30)),
            border: Line::thin(Color::rgb(100, 120, 140)),
            text: Style::new().fg(Color::rgb(220, 220, 220)),
            hover: Style::new()
                .fg(Color::rgb(255, 255, 255))
                .bg(Color::rgb(30, 60, 90))
                .bold(),
            selected: Style::new()
                .fg(Color::rgb(255, 255, 255))
                .bg(Color::rgb(50, 120, 200))
                .bold(),
            disabled: Style::new().fg(Color::rgb(100, 110, 120)),
            muted: Style::new().fg(Color::rgb(150, 160, 170)),
            section: Style::new().fg(Color::rgb(255, 200, 80)).bold(),
            separator: Style::new().fg(Color::rgb(120, 180, 240)),
            danger: Style::new().fg(Color::rgb(255, 100, 100)).bold(),
        }
    }

    #[test]
    fn menu_highlight_fills_continuous_row_background() {
        let items = vec![
            MenuItem::action("Save").hint("Ctrl+S"),
            MenuItem::action("Delete").danger(),
        ];
        let mut menu = MenuState::new(items);
        menu.open();
        let rect = Rect::new(0, 0, 24, 2);
        let style = high_contrast_popup();
        let mut buf = Buffer::new(24, 2);
        {
            let mut v = buf.view();
            menu.render(&mut v, rect, &style);
        }
        // Selected row covers the full interior width, including the gap
        // between label and right-aligned hint.
        for x in 0..rect.w {
            assert_eq!(
                buf.cell(x, 0).style.bg,
                style.selected.bg,
                "selected row cell {x} must have continuous selected bg"
            );
        }
        assert_eq!(buf.cell(1, 0).ch, 'S');
        assert_eq!(buf.cell(1, 0).style.fg, style.selected.fg);
        assert_eq!(buf.cell(16, 0).ch, 'C');
        assert_eq!(buf.cell(16, 0).style.fg, style.selected.fg);
        assert_eq!(buf.cell(8, 0).ch, ' ');
        assert_eq!(buf.cell(8, 0).style.bg, style.selected.bg);

        // Keyboard highlight on a danger item uses the same full-row selected
        // background/foreground.
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        let mut buf2 = Buffer::new(24, 2);
        {
            let mut v = buf2.view();
            menu.render(&mut v, rect, &style);
        }
        for x in 0..rect.w {
            assert_eq!(
                buf2.cell(x, 1).style.bg,
                style.selected.bg,
                "selected danger row cell {x} must have continuous selected bg"
            );
        }
        assert_eq!(buf2.cell(1, 1).ch, 'D');
        assert_eq!(buf2.cell(1, 1).style.fg, style.selected.fg);
        assert_eq!(buf2.cell(1, 0).style.bg, style.background.bg);

        // Mouse hover updates the same highlight path.
        assert_eq!(
            menu.handle_mouse(rect, mouse(20, 0, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), Some(0));
        let mut buf3 = Buffer::new(24, 2);
        {
            let mut v = buf3.view();
            menu.render(&mut v, rect, &style);
        }
        for x in 0..rect.w {
            assert_eq!(buf3.cell(x, 0).style.bg, style.selected.bg);
        }

        // Default reversed popup style also gets one uniform selected row.
        let default_style = PopupStyle::default();
        let mut buf4 = Buffer::new(24, 2);
        {
            let mut v = buf4.view();
            menu.render(&mut v, rect, &default_style);
        }
        for x in 0..rect.w {
            assert_eq!(buf4.cell(x, 0).style, default_style.selected);
        }
    }

    #[test]
    fn menu_sections_and_separators_are_visible_and_non_selectable() {
        let items = vec![
            MenuItem::section("Recent projects"),
            MenuItem::action("Recent A").disabled(),
            MenuItem::separator(),
            MenuItem::action("Save").hint("Ctrl+S"),
            MenuItem::separator(),
            MenuItem::heading("Danger zone"),
            MenuItem::action("Delete").danger(),
        ];
        let mut menu = MenuState::new(items);
        assert_eq!(menu.len(), 7);
        assert_eq!(menu.selectable_count(), 2);
        assert!(menu.items()[0].is_section());
        assert!(!menu.items()[0].is_action_enabled());
        assert_eq!(menu.items()[0].label(), Some("Recent projects"));
        assert!(menu.items()[2].is_separator());
        assert_eq!(menu.items()[2].label(), None);
        assert!(menu.items()[5].is_section());
        assert_eq!(menu.items()[5].label(), Some("Danger zone"));

        menu.open();
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(menu.handle_key(Key::Home), MenuOutcome::Ignored);
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(6));
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(menu.handle_key(Key::End), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(6));
        // Typeahead skips sections and disabled actions.
        assert_eq!(menu.handle_key(Key::Char('r')), MenuOutcome::Ignored);
        assert_eq!(menu.highlighted(), Some(6));

        let rect = Rect::new(0, 0, 28, 7);
        // Section and separator rows never become highlighted or activate.
        assert_eq!(
            menu.handle_mouse(rect, mouse(2, rect.y, MouseKind::Move)),
            MenuOutcome::Ignored
        );
        assert_eq!(
            menu.handle_mouse(rect, mouse(2, rect.y + 2, MouseKind::Move)),
            MenuOutcome::Ignored
        );
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(2, rect.y + 2, MouseKind::Down(MouseButton::Left))
            ),
            MenuOutcome::Ignored
        );
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(2, rect.y + 5, MouseKind::Down(MouseButton::Left))
            ),
            MenuOutcome::Ignored
        );
        assert!(menu.is_open());

        for style in [
            Theme::dark().popup,
            Theme::orange().popup,
            Theme::roxy().popup,
        ] {
            let mut buf = Buffer::new(28, 7);
            {
                let mut v = buf.view();
                menu.render(&mut v, rect, &style);
            }
            // Section labels use the dedicated section style.
            assert_eq!(buf.cell(1, 0).ch, 'R');
            assert_eq!(buf.cell(1, 0).style.fg, style.section.fg);
            assert!(buf.cell(1, 0).style.mods.contains(Mods::BOLD));
            assert_eq!(buf.cell(1, 5).ch, 'D');
            assert_eq!(buf.cell(1, 5).style.fg, style.section.fg);
            // Separator rows render a full inner-width rule with the
            // dedicated separator style.
            for x in 1..27 {
                let cell = buf.cell(x, 2);
                assert_eq!(cell.ch, '─', "separator cell {x}");
                assert_eq!(cell.style.fg, style.separator.fg);
            }
            // Disabled action is not styled as a section.
            assert_eq!(buf.cell(1, 1).style.fg, style.disabled.fg);
            assert_ne!(buf.cell(1, 1).style, style.section);
        }
    }

    #[test]
    fn menu_layout_scroll_and_records_include_sections() {
        let mut items = vec![MenuItem::section("Long section heading")];
        for i in 0..12 {
            items.push(MenuItem::action(format!("Action {i}")));
            if i % 4 == 3 {
                items.push(MenuItem::separator());
            }
        }
        let mut menu = MenuState::new(items);
        menu.open();
        let bounds = Rect::new(0, 0, 40, 10);
        let anchor = Rect::new(0, 0, 4, 1);
        let rect = menu.layout(anchor, bounds, 30, 5, PopupPlacement::Below, 0);
        assert_eq!(rect.h, 5);
        assert!(rect.w >= text_width("Long section heading").saturating_add(4));
        assert_eq!(menu.highlighted(), Some(1));
        assert_eq!(menu.handle_key(Key::End), MenuOutcome::Changed);
        let last = menu.len() - 2; // trailing separator after last action
        assert_eq!(menu.highlighted(), Some(last));
        assert!(menu.scroll_offset() > 0);
        let mut buf = Buffer::new(40, 12);
        {
            let mut v = buf.view();
            menu.render(&mut v, rect, &PopupStyle::default());
        }
        let last_visible = (rect.y..rect.bottom()).any(|row| {
            (rect.x..rect.right())
                .map(|x| buf.cell(x, row).ch)
                .collect::<String>()
                .contains("Action 11")
        });
        assert!(last_visible);
    }

    #[test]
    fn menu_open_highlights_then_clear_highlight_and_down_restarts() {
        let mut menu = MenuState::new(vec![
            MenuItem::section("Group"),
            MenuItem::action("First"),
            MenuItem::action("Second"),
        ]);
        assert!(menu.open());
        assert_eq!(menu.highlighted(), Some(1));
        assert!(menu.clear_highlight());
        assert_eq!(menu.highlighted(), None);
        assert!(!menu.clear_highlight());
        // Keyboard Down starts again at the first enabled action.
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(1));
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(2));

        // open() itself keeps its original first-enabled highlight behavior.
        let mut menu2 = MenuState::new(sample_items());
        assert!(menu2.open());
        assert_eq!(menu2.highlighted(), Some(0));
    }

    #[test]
    fn menu_press_drag_release_selects_and_plain_click_still_works() {
        let mut menu = MenuState::new(sample_items());
        let rect = Rect::new(4, 2, 20, 4);
        menu.open();

        // Down arms the press and highlights an enabled row without closing.
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 3, MouseKind::Down(MouseButton::Left))
            ),
            MenuOutcome::Changed
        );
        assert!(menu.is_pressed());
        assert_eq!(menu.highlighted(), Some(3));
        assert!(menu.is_open());
        // Releasing over the enabled row activates and closes.
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 3, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Activate(MenuPath::root(3))
        );
        assert!(!menu.is_open());
        assert!(!menu.is_pressed());
        assert_eq!(menu.highlighted(), None);

        // Plain Down + Up click activates once.
        assert!(menu.open());
        assert_eq!(menu.highlighted(), Some(0));
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y, MouseKind::Down(MouseButton::Left))
            ),
            MenuOutcome::Ignored
        );
        assert!(menu.is_pressed());
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Activate(MenuPath::root(0))
        );
        assert!(!menu.is_open());

        // Dragging outside clears the highlight; releasing outside dismisses
        // without activating.
        assert!(menu.open());
        let _ = menu.handle_mouse(
            rect,
            mouse(rect.x + 1, rect.y + 3, MouseKind::Down(MouseButton::Left)),
        );
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Drag(MouseButton::Left))),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), None);
        assert!(menu.is_pressed());
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Up(MouseButton::Left))),
            MenuOutcome::Close
        );
        assert!(!menu.is_open());
        assert!(!menu.is_pressed());

        // Dragging back over an enabled row after leaving highlights it and
        // release activates it.
        assert!(menu.open());
        let _ = menu.handle_mouse(
            rect,
            mouse(rect.x + 1, rect.y, MouseKind::Down(MouseButton::Left)),
        );
        let _ = menu.handle_mouse(rect, mouse(0, 0, MouseKind::Drag(MouseButton::Left)));
        assert_eq!(menu.highlighted(), None);
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 3, MouseKind::Drag(MouseButton::Left))
            ),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 3, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Activate(MenuPath::root(3))
        );
        assert!(!menu.is_open());

        // Move hover still highlights while the button is not held; moving
        // outside clears it.
        assert!(menu.open());
        assert_eq!(
            menu.handle_mouse(rect, mouse(rect.x + 1, rect.y + 3, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert!(!menu.is_pressed());
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), None);
    }

    #[test]
    fn menu_trigger_press_drag_release_without_down_inside_menu() {
        let mut menu = MenuState::new(sample_items());
        let rect = Rect::new(4, 2, 20, 4);

        // Trigger button opened the menu; host forwards Drag/Up from the
        // gesture that began outside the menu rect.
        assert!(menu.open());
        assert!(!menu.is_pressed());
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 3, MouseKind::Drag(MouseButton::Left))
            ),
            MenuOutcome::Changed
        );
        assert!(menu.is_pressed());
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y + 3, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Activate(MenuPath::root(3))
        );
        assert!(!menu.is_open());

        // Trigger opened menu, host forwards Up directly over an enabled item
        // (no Down or Drag delivered inside): release still activates it.
        assert!(menu.open());
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Activate(MenuPath::root(0))
        );
        assert!(!menu.is_open());
        assert!(!menu.is_pressed());

        // Trigger release outside (without moving over the menu) dismisses.
        assert!(menu.open());
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Up(MouseButton::Left))),
            MenuOutcome::Close
        );
        assert!(!menu.is_open());

        // Drag started outside the menu clears highlight as it leaves.
        assert!(menu.open());
        let _ = menu.handle_mouse(
            rect,
            mouse(rect.x + 1, rect.y + 3, MouseKind::Drag(MouseButton::Left)),
        );
        assert_eq!(menu.highlighted(), Some(3));
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Drag(MouseButton::Left))),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), None);
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Up(MouseButton::Left))),
            MenuOutcome::Close
        );
        assert!(!menu.is_open());
    }

    #[test]
    fn dropdown_plain_click_uses_full_trigger_rect_and_stays_open() {
        let mut dropdown = DropdownButton::new(sample_items());
        let trigger = Rect::new(10, 1, 30, 1); // full slot/header hit region
        let bounds = Rect::new(0, 0, 80, 24);
        let popup = dropdown.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert!(!dropdown.is_open());
        assert_eq!(dropdown.trigger_rect(), trigger);
        assert_eq!(dropdown.popup_rect(), popup);
        assert_eq!(popup.y, trigger.y + 1);

        // Press far from a hypothetical 1x1 anchor (near the right edge of the
        // full trigger rect) opens the menu.
        let press = mouse(
            trigger.x + 25,
            trigger.y,
            MouseKind::Down(MouseButton::Left),
        );
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert!(dropdown.is_open());
        assert!(dropdown.is_trigger_pressed());

        // Releasing on the full trigger keeps the menu open (regression for
        // hosts that passed only a 1x1 anchor and saw the menu close).
        let release = mouse(trigger.x + 25, trigger.y, MouseKind::Up(MouseButton::Left));
        assert_eq!(dropdown.handle_mouse(release), DropdownOutcome::Changed);
        assert!(dropdown.is_open());
        assert!(!dropdown.is_trigger_pressed());

        // Clicking an enabled item after the trigger release activates it.
        let item_x = popup.x + 1;
        let item_y = popup.y;
        let _ = dropdown.handle_mouse(mouse(item_x, item_y, MouseKind::Down(MouseButton::Left)));
        assert_eq!(
            dropdown.handle_mouse(mouse(item_x, item_y, MouseKind::Up(MouseButton::Left))),
            DropdownOutcome::Activate(MenuPath::root(0))
        );
        assert!(!dropdown.is_open());
    }

    #[test]
    fn dropdown_press_drag_release_selects_and_dragging_out_cancels() {
        let mut dropdown = DropdownButton::new(sample_items());
        let trigger = Rect::new(4, 2, 28, 1);
        let bounds = Rect::new(0, 0, 80, 24);
        let popup = dropdown.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        let press = mouse(
            trigger.x + 20,
            trigger.y,
            MouseKind::Down(MouseButton::Left),
        );

        // Press trigger, drag over enabled row 3, release there selects it.
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        let item3 = mouse(popup.x + 1, popup.y + 3, MouseKind::Drag(MouseButton::Left));
        assert_eq!(dropdown.handle_mouse(item3), DropdownOutcome::Changed);
        assert_eq!(dropdown.highlighted(), Some(3));
        let release3 = mouse(popup.x + 1, popup.y + 3, MouseKind::Up(MouseButton::Left));
        assert_eq!(
            dropdown.handle_mouse(release3),
            DropdownOutcome::Activate(MenuPath::root(3))
        );
        assert!(!dropdown.is_open());
        assert!(!dropdown.is_trigger_pressed());

        // Press trigger, drag into menu, drag back out, release outside:
        // cancel without activating.
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(dropdown.handle_mouse(item3), DropdownOutcome::Changed);
        let outside_drag = mouse(0, 0, MouseKind::Drag(MouseButton::Left));
        assert_eq!(
            dropdown.handle_mouse(outside_drag),
            DropdownOutcome::Changed
        );
        assert_eq!(dropdown.highlighted(), None);
        let outside_release = mouse(0, 0, MouseKind::Up(MouseButton::Left));
        assert_eq!(
            dropdown.handle_mouse(outside_release),
            DropdownOutcome::Close
        );
        assert!(!dropdown.is_open());

        // Dragging into the popup and back out onto the trigger also cancels
        // when released (once a drag entered the menu, release on trigger is
        // not a plain click).
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(dropdown.handle_mouse(item3), DropdownOutcome::Changed);
        let trigger_drag = mouse(
            trigger.x + 20,
            trigger.y,
            MouseKind::Drag(MouseButton::Left),
        );
        let _ = dropdown.handle_mouse(trigger_drag);
        let trigger_release = mouse(trigger.x + 20, trigger.y, MouseKind::Up(MouseButton::Left));
        assert_eq!(
            dropdown.handle_mouse(trigger_release),
            DropdownOutcome::Close
        );
        assert!(!dropdown.is_open());

        // Press on trigger then release outside without entering the menu
        // cancels as well.
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(
            dropdown.handle_mouse(outside_release),
            DropdownOutcome::Close
        );
        assert!(!dropdown.is_open());
    }

    #[test]
    fn dropdown_toggle_outside_right_click_keyboard_and_scroll() {
        let mut dropdown = DropdownButton::new(sample_items());
        let trigger = Rect::new(4, 2, 28, 1);
        let bounds = Rect::new(0, 0, 80, 24);
        let _ = dropdown.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        let press = mouse(trigger.x + 1, trigger.y, MouseKind::Down(MouseButton::Left));
        let release = mouse(trigger.x + 1, trigger.y, MouseKind::Up(MouseButton::Left));

        // Right-clicking the trigger does not open or toggle the dropdown.
        let right = mouse(
            trigger.x + 1,
            trigger.y,
            MouseKind::Down(MouseButton::Right),
        );
        assert_eq!(dropdown.handle_mouse(right), DropdownOutcome::Ignored);
        assert!(!dropdown.is_open());

        // Open with a plain click, then second trigger press toggles closed.
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(dropdown.handle_mouse(release), DropdownOutcome::Changed);
        assert!(dropdown.is_open());
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Close);
        assert!(!dropdown.is_open());

        // Open, then outside left press closes; right-click while open is
        // ignored so host context menus remain unaffected.
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(dropdown.handle_mouse(release), DropdownOutcome::Changed);
        let right_inside = mouse(
            trigger.x + 1,
            trigger.y,
            MouseKind::Down(MouseButton::Right),
        );
        assert_eq!(
            dropdown.handle_mouse(right_inside),
            DropdownOutcome::Ignored
        );
        assert!(dropdown.is_open());
        let outside = mouse(0, 0, MouseKind::Down(MouseButton::Left));
        assert_eq!(dropdown.handle_mouse(outside), DropdownOutcome::Close);
        assert!(!dropdown.is_open());

        // Keyboard: open from closed, navigate, Esc closes, Enter activates.
        assert_eq!(dropdown.handle_key(Key::Down), DropdownOutcome::Open);
        assert!(dropdown.is_open());
        assert_eq!(dropdown.handle_key(Key::Down), DropdownOutcome::Changed);
        assert_eq!(dropdown.highlighted(), Some(3));
        assert_eq!(dropdown.handle_key(Key::Esc), DropdownOutcome::Close);
        assert!(!dropdown.is_open());
        assert_eq!(dropdown.handle_key(Key::Char(' ')), DropdownOutcome::Open);
        assert_eq!(
            dropdown.handle_key(Key::Enter),
            DropdownOutcome::Activate(MenuPath::root(0))
        );
        assert!(!dropdown.is_open());

        // Scroll inside popup changes offset; outside scroll is ignored.
        let items = (0..8)
            .map(|i| MenuItem::action(format!("Action {i}")))
            .collect();
        let mut scrolled = DropdownButton::new(items);
        let popup = scrolled.layout(trigger, bounds, 24, 3, PopupPlacement::Below, 0);
        assert_eq!(popup.h, 3);
        assert_eq!(scrolled.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(scrolled.handle_mouse(release), DropdownOutcome::Changed);
        let wheel_inside = mouse(popup.x + 1, popup.y, MouseKind::ScrollDown);
        assert_eq!(
            scrolled.handle_mouse(wheel_inside),
            DropdownOutcome::Changed
        );
        assert!(scrolled.scroll_offset() > 0);
        let wheel_outside = mouse(0, 0, MouseKind::ScrollDown);
        assert_eq!(
            scrolled.handle_mouse(wheel_outside),
            DropdownOutcome::Ignored
        );
    }

    #[test]
    fn dropdown_clamped_overlapping_popup_plain_click_does_not_activate() {
        let items = || {
            (0..20)
                .map(|i| MenuItem::action(format!("Action {i}")))
                .collect::<Vec<_>>()
        };
        let trigger = Rect::new(4, 5, 20, 1);
        let bounds = Rect::new(0, 0, 40, 6);
        let mut dropdown = DropdownButton::new(items());
        let popup = dropdown.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        // Clamped long popup flips/clamps over the trigger row where the
        // cursor still sits (row 5 is an enabled menu item).
        assert!(popup.contains(trigger.x + 1, trigger.y));
        assert!(popup.contains(trigger.x + 1, popup.y + 2));

        let cursor = (trigger.x + 1, trigger.y);
        let press = mouse(cursor.0, cursor.1, MouseKind::Down(MouseButton::Left));
        let release = mouse(cursor.0, cursor.1, MouseKind::Up(MouseButton::Left));
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert!(dropdown.is_open());
        assert!(dropdown.is_trigger_pressed());
        assert_eq!(dropdown.highlighted(), Some(0));

        // Pointer movement without a drag must not highlight the popup item
        // that opened under the pointer.
        let moved = mouse(popup.x + 1, popup.y + 2, MouseKind::Move);
        assert_eq!(dropdown.handle_mouse(moved), DropdownOutcome::Ignored);
        assert_eq!(dropdown.highlighted(), Some(0));
        assert!(dropdown.is_trigger_pressed());

        // Releasing at the trigger coords over the overlapping popup keeps the
        // menu open and must not activate the item under the cursor.
        assert_eq!(dropdown.handle_mouse(release), DropdownOutcome::Changed);
        assert!(dropdown.is_open());
        assert!(!dropdown.is_trigger_pressed());
        assert_eq!(dropdown.highlighted(), Some(0));

        // After the menu is open, a normal click on an item activates it.
        let item2 = mouse(popup.x + 1, popup.y + 2, MouseKind::Down(MouseButton::Left));
        let item2_release = mouse(popup.x + 1, popup.y + 2, MouseKind::Up(MouseButton::Left));
        let _ = dropdown.handle_mouse(item2);
        assert_eq!(
            dropdown.handle_mouse(item2_release),
            DropdownOutcome::Activate(MenuPath::root(2))
        );
        assert!(!dropdown.is_open());

        // Explicit click on an item in the overlap of popup and trigger rects
        // (after the plain trigger click kept the menu open) activates it:
        // visible popup hit takes precedence over the trigger toggle.
        let mut overlap_click = DropdownButton::new(items());
        let overlap_popup = overlap_click.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert!(trigger.contains(cursor.0, cursor.1));
        assert!(overlap_popup.contains(cursor.0, cursor.1));
        assert_eq!(overlap_click.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(
            overlap_click.handle_mouse(release),
            DropdownOutcome::Changed
        );
        assert!(overlap_click.is_open());
        assert_eq!(overlap_click.highlighted(), Some(0));
        let overlap_down = mouse(cursor.0, cursor.1, MouseKind::Down(MouseButton::Left));
        let overlap_up = mouse(cursor.0, cursor.1, MouseKind::Up(MouseButton::Left));
        assert_eq!(
            overlap_click.handle_mouse(overlap_down),
            DropdownOutcome::Changed
        );
        assert_eq!(overlap_click.highlighted(), Some(5));
        assert_eq!(
            overlap_click.handle_mouse(overlap_up),
            DropdownOutcome::Activate(MenuPath::root(5))
        );
        assert!(!overlap_click.is_open());

        // Move + Up over the popup without any Drag also does not activate.
        let mut moved_dropdown = DropdownButton::new(items());
        let _ = moved_dropdown.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(moved_dropdown.handle_mouse(press), DropdownOutcome::Open);
        let moved2 = mouse(popup.x + 1, popup.y + 2, MouseKind::Move);
        assert_eq!(
            moved_dropdown.handle_mouse(moved2),
            DropdownOutcome::Ignored
        );
        let up_moved = mouse(popup.x + 1, popup.y + 2, MouseKind::Up(MouseButton::Left));
        assert_eq!(
            moved_dropdown.handle_mouse(up_moved),
            DropdownOutcome::Changed
        );
        assert!(moved_dropdown.is_open());
        assert_eq!(moved_dropdown.highlighted(), Some(0));

        // A real Drag into a popup item outside the trigger sets the drag
        // target; releasing there activates it.
        let mut dragged = DropdownButton::new(items());
        let _ = dragged.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(dragged.handle_mouse(press), DropdownOutcome::Open);
        let item2_drag = mouse(popup.x + 1, popup.y + 2, MouseKind::Drag(MouseButton::Left));
        assert_eq!(dragged.handle_mouse(item2_drag), DropdownOutcome::Changed);
        assert_eq!(dragged.highlighted(), Some(2));
        assert_eq!(
            dragged.handle_mouse(item2_release),
            DropdownOutcome::Activate(MenuPath::root(2))
        );
        assert!(!dragged.is_open());

        // Drag into popup then back out cancels.
        let mut cancelled = DropdownButton::new(items());
        let _ = cancelled.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(cancelled.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(cancelled.handle_mouse(item2_drag), DropdownOutcome::Changed);
        let out = mouse(39, 5, MouseKind::Drag(MouseButton::Left));
        assert_eq!(cancelled.handle_mouse(out), DropdownOutcome::Changed);
        assert_eq!(
            cancelled.handle_mouse(mouse(39, 5, MouseKind::Up(MouseButton::Left))),
            DropdownOutcome::Close
        );
        assert!(!cancelled.is_open());
    }

    #[test]
    fn dropdown_trigger_drag_away_then_back_activates_and_jitter_does_not_select() {
        let items = || {
            (0..20)
                .map(|i| MenuItem::action(format!("Action {i}")))
                .collect::<Vec<_>>()
        };
        let trigger = Rect::new(4, 5, 20, 1);
        let bounds = Rect::new(0, 0, 40, 6);
        let mut probe = DropdownButton::new(items());
        let popup = probe.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        let cursor = (trigger.x + 1, trigger.y);
        let press = mouse(cursor.0, cursor.1, MouseKind::Down(MouseButton::Left));
        let release = mouse(cursor.0, cursor.1, MouseKind::Up(MouseButton::Left));
        let item2_drag = mouse(popup.x + 1, popup.y + 2, MouseKind::Drag(MouseButton::Left));
        let item2_release = mouse(popup.x + 1, popup.y + 2, MouseKind::Up(MouseButton::Left));
        let away = mouse(39, 5, MouseKind::Drag(MouseButton::Left));
        assert!(popup.contains(cursor.0, cursor.1));
        assert!(!popup.contains(39, 5));

        // Drag jitter confined to the trigger/overlap rectangle is not drag
        // selection: releasing keeps the menu open without activating.
        let mut jitter = DropdownButton::new(items());
        let _ = jitter.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(jitter.handle_mouse(press), DropdownOutcome::Open);
        let jitter_drag = mouse(
            trigger.x + 10,
            trigger.y,
            MouseKind::Drag(MouseButton::Left),
        );
        assert_eq!(jitter.handle_mouse(jitter_drag), DropdownOutcome::Changed);
        let jitter_up = mouse(trigger.x + 10, trigger.y, MouseKind::Up(MouseButton::Left));
        assert_eq!(jitter.handle_mouse(jitter_up), DropdownOutcome::Changed);
        assert!(jitter.is_open());
        assert!(!jitter.is_trigger_pressed());

        // Explicit drag away (outside the trigger) and back to a normal popup
        // item activates on release.
        let mut away_back = DropdownButton::new(items());
        let _ = away_back.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(away_back.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(away_back.handle_mouse(away), DropdownOutcome::Changed);
        assert_eq!(away_back.highlighted(), None);
        assert_eq!(away_back.handle_mouse(item2_drag), DropdownOutcome::Changed);
        assert_eq!(away_back.highlighted(), Some(2));
        assert_eq!(
            away_back.handle_mouse(item2_release),
            DropdownOutcome::Activate(MenuPath::root(2))
        );
        assert!(!away_back.is_open());

        // Explicit drag away (outside popup and trigger) and back to an item
        // in the overlapping popup/trigger area activates on release.
        let mut away_overlap = DropdownButton::new(items());
        let _ = away_overlap.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(away_overlap.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(away_overlap.handle_mouse(away), DropdownOutcome::Changed);
        assert_eq!(away_overlap.highlighted(), None);
        let back_overlap = mouse(cursor.0, cursor.1, MouseKind::Drag(MouseButton::Left));
        assert_eq!(
            away_overlap.handle_mouse(back_overlap),
            DropdownOutcome::Changed
        );
        assert_eq!(away_overlap.highlighted(), Some(5));
        assert_eq!(
            away_overlap.handle_mouse(release),
            DropdownOutcome::Activate(MenuPath::root(5))
        );
        assert!(!away_overlap.is_open());

        // Dragging from trigger into the menu, away, and back onto an item in
        // the overlapping trigger area still activates on release.
        let mut returned = DropdownButton::new(items());
        let _ = returned.layout(trigger, bounds, 24, 6, PopupPlacement::Below, 0);
        assert_eq!(returned.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(returned.handle_mouse(item2_drag), DropdownOutcome::Changed);
        assert_eq!(returned.highlighted(), Some(2));
        let back_over_trigger = mouse(cursor.0, cursor.1, MouseKind::Drag(MouseButton::Left));
        assert_eq!(
            returned.handle_mouse(back_over_trigger),
            DropdownOutcome::Changed
        );
        assert_eq!(returned.highlighted(), Some(5));
        assert_eq!(
            returned.handle_mouse(release),
            DropdownOutcome::Activate(MenuPath::root(5))
        );
        assert!(!returned.is_open());

        // Narrow clamped popup leaves part of the trigger outside the popup:
        // dragging back to that trigger area and releasing cancels.
        let mut narrow = DropdownButton::new(items());
        let narrow_popup = narrow.layout(trigger, bounds, 10, 6, PopupPlacement::Below, 0);
        assert!(narrow_popup.contains(cursor.0, cursor.1));
        assert!(!narrow_popup.contains(trigger.x + 15, trigger.y));
        assert_eq!(narrow.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(narrow.handle_mouse(item2_drag), DropdownOutcome::Changed);
        let trigger_outside_popup = mouse(
            trigger.x + 15,
            trigger.y,
            MouseKind::Drag(MouseButton::Left),
        );
        assert_eq!(
            narrow.handle_mouse(trigger_outside_popup),
            DropdownOutcome::Changed
        );
        assert_eq!(
            narrow.handle_mouse(mouse(
                trigger.x + 15,
                trigger.y,
                MouseKind::Up(MouseButton::Left)
            )),
            DropdownOutcome::Close
        );
        assert!(!narrow.is_open());
    }

    #[test]
    fn dropdown_with_menu_layout_anchor_and_programmatic_state() {
        let mut menu = MenuState::new(sample_items());
        menu.open();
        let mut dropdown = DropdownButton::with_menu(menu);
        assert!(!dropdown.is_open()); // with_menu normalizes to closed
        let trigger = Rect::new(0, 5, 20, 1);
        let anchor = Rect::new(15, 5, 2, 1);
        let bounds = Rect::new(0, 0, 60, 20);
        let popup =
            dropdown.layout_with_anchor(trigger, anchor, bounds, 20, 6, PopupPlacement::Below, 0);
        assert_eq!(dropdown.trigger_rect(), trigger);
        assert_eq!(dropdown.popup_rect(), popup);
        assert!(popup.x >= anchor.x.min(bounds.right().saturating_sub(popup.w)));
        assert!(dropdown.open());
        assert!(dropdown.is_open());
        assert!(dropdown.toggle_open());
        assert!(!dropdown.is_open());
        dropdown.set_items(vec![MenuItem::action("Only")]);
        assert_eq!(dropdown.items().len(), 1);
        assert!(dropdown.open());
        dropdown.close();
        assert!(!dropdown.is_open());
    }

    #[test]
    fn menu_release_on_non_action_rows_does_not_activate_or_close() {
        let mut menu = MenuState::new(sample_items());
        let rect = Rect::new(4, 2, 20, 5);
        menu.open();

        // Separator row (index 1), disabled action (2), and blank past the
        // last row never activate on press/release.
        for y in [1u16, 2, 4] {
            let _ = menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y, MouseKind::Down(MouseButton::Left)),
            );
            assert!(menu.is_pressed());
            assert_eq!(
                menu.handle_mouse(
                    rect,
                    mouse(rect.x + 1, rect.y + y, MouseKind::Up(MouseButton::Left))
                ),
                MenuOutcome::Ignored
            );
            assert!(!menu.is_pressed());
            assert!(menu.is_open());
            assert_eq!(menu.highlighted(), Some(0));
        }

        // Closed menus ignore press/release and unrelated buttons.
        let _ = menu.handle_key(Key::Esc);
        assert!(!menu.is_open());
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Ignored
        );
        assert!(menu.open());
        assert_eq!(
            menu.handle_mouse(
                rect,
                mouse(rect.x + 1, rect.y, MouseKind::Down(MouseButton::Right))
            ),
            MenuOutcome::Ignored
        );
        assert!(!menu.is_pressed());
        assert!(menu.is_open());
    }

    #[test]
    fn menu_move_outside_rect_clears_hover_highlight() {
        let mut menu = MenuState::new(sample_items());
        menu.open();
        let rect = Rect::new(4, 2, 20, 4);
        assert_eq!(menu.highlighted(), Some(0));
        // Hover an enabled row inside the menu.
        assert_eq!(
            menu.handle_mouse(rect, mouse(rect.x + 1, rect.y + 3, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), Some(3));
        // Moving outside clears the highlight and reports Changed once.
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), None);
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Move)),
            MenuOutcome::Ignored
        );
        // Scroll/click outside the rect keep their existing ignored behavior.
        menu.open();
        let before = menu.highlighted();
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::ScrollDown)),
            MenuOutcome::Ignored
        );
        assert_eq!(
            menu.handle_mouse(rect, mouse(0, 0, MouseKind::Down(MouseButton::Left))),
            MenuOutcome::Ignored
        );
        assert_eq!(menu.highlighted(), before);
    }

    #[test]
    fn menu_bar_close_clears_active_and_hovered() {
        let mut bar = MenuBarState::new(["File", "Edit", "View"]);
        let rect = Rect::new(0, 0, 30, 1);
        assert_eq!(
            bar.handle_mouse(rect, mouse(2, 0, MouseKind::Move)),
            MenuBarOutcome::Hover
        );
        assert_eq!(bar.hovered(), Some(0));
        assert!(bar.close());
        assert_eq!(bar.hovered(), None);
        assert_eq!(bar.active(), None);
        assert!(!bar.close());

        // Active + hovered both clear on close.
        assert_eq!(
            bar.handle_mouse(rect, mouse(2, 0, MouseKind::Down(MouseButton::Left))),
            MenuBarOutcome::Open(0)
        );
        assert_eq!(
            bar.handle_mouse(rect, mouse(8, 0, MouseKind::Move)),
            MenuBarOutcome::Switch(1)
        );
        assert_eq!(bar.active(), Some(1));
        assert_eq!(bar.hovered(), Some(1));
        assert!(bar.close());
        assert_eq!(bar.active(), None);
        assert_eq!(bar.hovered(), None);
    }

    #[test]
    fn menu_bar_hover_click_and_switch() {
        let mut bar = MenuBarState::new(["File", "Edit", "View"]);
        let rect = Rect::new(0, 0, 30, 1);
        assert_eq!(bar.item_rect(rect, 0), Some(Rect::new(0, 0, 6, 1)));
        assert_eq!(bar.item_rect(rect, 1), Some(Rect::new(6, 0, 6, 1)));
        assert_eq!(bar.hit(rect, 7, 0), Some(1));
        assert_eq!(bar.hit(rect, 7, 1), None);
        assert_eq!(
            bar.handle_mouse(rect, mouse(2, 0, MouseKind::Move)),
            MenuBarOutcome::Hover
        );
        assert_eq!(bar.hovered(), Some(0));
        assert_eq!(
            bar.handle_mouse(rect, mouse(2, 0, MouseKind::Down(MouseButton::Left))),
            MenuBarOutcome::Open(0)
        );
        assert_eq!(bar.active(), Some(0));
        assert_eq!(
            bar.handle_mouse(rect, mouse(8, 0, MouseKind::Move)),
            MenuBarOutcome::Switch(1)
        );
        assert_eq!(bar.active(), Some(1));
        assert_eq!(bar.handle_key(Key::Right), MenuBarOutcome::Switch(2));
        assert_eq!(bar.handle_key(Key::Left), MenuBarOutcome::Switch(1));
        assert_eq!(bar.handle_key(Key::Esc), MenuBarOutcome::Close);
        assert_eq!(bar.active(), None);

        let mut buf = Buffer::new(30, 1);
        {
            let mut v = buf.view();
            bar.render(&mut v, rect, &ControlStyle::default());
        }
    }

    fn cascade_items() -> Vec<MenuItem> {
        vec![
            MenuItem::section("Root"),
            MenuItem::action("Open"),
            MenuItem::submenu(
                "More",
                vec![
                    MenuItem::action("Alpha"),
                    MenuItem::separator(),
                    MenuItem::submenu(
                        "Deeper",
                        vec![
                            MenuItem::action("One"),
                            MenuItem::action("Two"),
                            MenuItem::submenu("Deepest", vec![MenuItem::action("Leaf")]),
                            MenuItem::action("Three").disabled(),
                        ],
                    ),
                    MenuItem::action("Beta").hint("Ctrl+B"),
                    MenuItem::action("Blocked").disabled(),
                ],
            ),
            MenuItem::action("Delete").disabled(),
            MenuItem::submenu("Blocked submenu", vec![MenuItem::action("Never")]).disabled(),
            MenuItem::action("Quit"),
        ]
    }

    const CASCADE_BOUNDS: Rect = Rect::new(0, 0, 80, 20);
    const CASCADE_ANCHOR: Rect = Rect::new(2, 1, 4, 1);

    #[test]
    fn submenu_layout_keyboard_paths_and_esc_layering() {
        let mut menu = MenuState::new(cascade_items());
        assert_eq!(menu.selectable_count(), 3); // Open, More, Quit
        assert!(menu.items()[2].is_submenu());
        assert!(menu.items()[2].is_submenu_enabled());
        assert_eq!(menu.items()[2].label(), Some("More"));
        assert_eq!(
            menu.items()[2].submenu_items().map(<[MenuItem]>::len),
            Some(5)
        );
        assert!(menu.items()[4].is_submenu());
        assert!(!menu.items()[4].is_submenu_enabled());
        assert!(!menu.items()[4].is_selectable());
        assert_eq!(
            menu.item_at_path(&MenuPath::new([2, 2, 2, 0]))
                .and_then(MenuItem::label),
            Some("Leaf")
        );
        assert!(menu.item_at_path(&MenuPath::new([2, 9])).is_none());

        assert!(menu.open());
        assert_eq!(menu.highlighted(), Some(1));
        let root = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        assert_eq!(menu.level_rect(0), Some(root));

        // Right on a leaf action is ignored; Down skips disabled/section rows.
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Ignored);
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(2)); // More
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2]));
        let child = menu.level_rect(1).expect("child submenu rect");
        assert_eq!(child.x, root.right());
        assert_eq!(child.y, root.y + 2); // aligned with parent More row
        assert_eq!(menu.highlighted_at(1), Some(0)); // Alpha
        assert_eq!(menu.highlighted_at(0), Some(2)); // parent stays highlighted

        // Down in active child skips separator; Enter/Space expand submenu.
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted_at(1), Some(2)); // Deeper
        assert_eq!(menu.handle_key(Key::Enter), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 2);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2, 2]));
        let grand = menu.level_rect(2).expect("grandchild rect");
        assert_eq!(grand.x, child.right());
        assert_eq!(grand.y, child.y + 2);
        assert_eq!(menu.highlighted_at(2), Some(0)); // One

        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted_at(2), Some(1)); // Two
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.highlighted_at(2), Some(2)); // Deepest
        // Space enters nested submenu too.
        assert_eq!(menu.handle_key(Key::Char(' ')), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 3);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2, 2, 2]));
        let leaf_rect = menu.level_rect(3).expect("fourth level rect");
        assert_eq!(leaf_rect.x, grand.right());
        assert_eq!(leaf_rect.y, grand.y + 2);
        assert_eq!(menu.highlighted_at(3), Some(0)); // Leaf

        // Activating a leaf returns the full root→leaf path and closes all.
        assert_eq!(
            menu.handle_key(Key::Enter),
            MenuOutcome::Activate(MenuPath::new([2, 2, 2, 0]))
        );
        assert!(!menu.is_open());
        assert_eq!(menu.active_level(), 0);
        assert_eq!(menu.level_rect(1), None);

        // Left returns to the parent level and closes the current subtree.
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let _ = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 2);
        assert_eq!(menu.handle_key(Key::Left), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2]));
        assert_eq!(menu.level_rect(2), None);
        assert_eq!(menu.highlighted_at(1), Some(2));
        assert_eq!(menu.handle_key(Key::Left), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 0);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([]));
        assert_eq!(menu.level_rect(1), None);
        assert_eq!(menu.handle_key(Key::Left), MenuOutcome::Ignored);

        // Esc closes one open submenu per key and returns Close on the root.
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let _ = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Esc), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2]));
        assert!(menu.is_open());
        assert_eq!(menu.handle_key(Key::Esc), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 0);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([]));
        assert!(menu.is_open());
        assert_eq!(menu.handle_key(Key::Esc), MenuOutcome::Close);
        assert!(!menu.is_open());

        // Keyboard navigation/typeahead act only on the active level.
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let _ = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        assert_eq!(menu.handle_key(Key::Home), MenuOutcome::Ignored);
        assert_eq!(menu.handle_key(Key::End), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(5)); // Quit, disabled submenu skipped
        assert_eq!(menu.handle_key(Key::Home), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(1));
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Char('b')), MenuOutcome::Changed);
        assert_eq!(menu.highlighted_at(1), Some(3)); // Beta
        assert_eq!(menu.highlighted_at(0), Some(2)); // root unchanged
        assert_eq!(menu.handle_key(Key::Left), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Char('q')), MenuOutcome::Changed);
        assert_eq!(menu.highlighted(), Some(5)); // Quit in root

        // Disabled submenu/action rows cannot be expanded or selected by mouse.
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let root = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        let disabled_sub = mouse(root.x + 1, root.y + 4, MouseKind::Move);
        assert_eq!(menu.handle_mouse(root, disabled_sub), MenuOutcome::Ignored);
        assert_eq!(menu.highlighted(), Some(1));
        assert_eq!(menu.level_rect(1), None);
        let disabled_action = mouse(root.x + 1, root.y + 3, MouseKind::Down(MouseButton::Left));
        assert_eq!(
            menu.handle_mouse(root, disabled_action),
            MenuOutcome::Ignored
        );
        assert_eq!(menu.level_rect(1), None);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([]));
    }

    #[test]
    fn submenu_layout_flips_clamps_and_renders_cascade() {
        let style = high_contrast_popup();
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let root = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        for key in [
            Key::Down,
            Key::Right,
            Key::Down,
            Key::Right,
            Key::Down,
            Key::Down,
            Key::Right,
        ] {
            assert_eq!(menu.handle_key(key), MenuOutcome::Changed);
        }
        assert_eq!(menu.active_level(), 3);
        let child = menu.level_rect(1).unwrap();
        let grand = menu.level_rect(2).unwrap();
        let leaf_rect = menu.level_rect(3).unwrap();
        assert_eq!(child.x, root.right());
        assert_eq!(grand.x, child.right());
        assert_eq!(leaf_rect.x, grand.right());
        assert_eq!(child.y, root.y + 2);
        assert_eq!(grand.y, child.y + 2);
        assert_eq!(leaf_rect.y, grand.y + 2);

        let mut buf = Buffer::new(80, 20);
        {
            let mut v = buf.view();
            menu.render(&mut v, root, &style);
        }
        // Every open level is drawn with the same border and full-row highlight
        // on its parent/active row; every submenu row shows a right arrow.
        assert_eq!(buf.cell(root.x + root.w - 2, root.y + 2).ch, '▸');
        assert_eq!(buf.cell(child.x + child.w - 2, child.y + 2).ch, '▸');
        assert_eq!(buf.cell(grand.x + grand.w - 2, grand.y + 2).ch, '▸');
        for x in root.x..root.right() {
            assert_eq!(buf.cell(x, root.y + 2).style.bg, style.selected.bg);
        }
        for x in child.x..child.right() {
            assert_eq!(buf.cell(x, child.y + 2).style.bg, style.selected.bg);
        }
        for x in grand.x..grand.right() {
            assert_eq!(buf.cell(x, grand.y + 2).style.bg, style.selected.bg);
        }
        assert_eq!(buf.horizontal_rule(child.x, child.y), Some(style.border));
        assert_eq!(buf.horizontal_rule(grand.x, grand.y), Some(style.border));
        assert_eq!(
            buf.horizontal_rule(leaf_rect.x, leaf_rect.y),
            Some(style.border)
        );
        assert_eq!(buf.cell(leaf_rect.x + 1, leaf_rect.y).ch, 'L'); // Leaf

        // Right edge: child flips to the left of the parent and stays clamped.
        let mut right_menu = MenuState::new(cascade_items());
        assert!(right_menu.open());
        let bounds = Rect::new(0, 0, 40, 12);
        let anchor = Rect::new(34, 1, 4, 1);
        let root = right_menu.layout(anchor, bounds, 30, 8, PopupPlacement::Below, 0);
        assert_eq!(right_menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(right_menu.handle_key(Key::Right), MenuOutcome::Changed);
        let child = right_menu.level_rect(1).unwrap();
        assert!(child.x < root.x);
        assert!(child.right() <= root.x);
        assert!(child.x >= bounds.x);
        assert!(child.right() <= bounds.right());
        assert!(child.bottom() <= bounds.bottom());

        // Bottom edge: tall submenu is clamped inside bounds while covering the
        // parent item row.
        let mut bottom_menu = MenuState::new(cascade_items());
        assert!(bottom_menu.open());
        let bounds = Rect::new(0, 0, 60, 6);
        let root = bottom_menu.layout(
            Rect::new(2, 1, 4, 1),
            bounds,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        assert_eq!(bottom_menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(bottom_menu.handle_key(Key::Right), MenuOutcome::Changed);
        let child = bottom_menu.level_rect(1).unwrap();
        assert!(child.y >= bounds.y);
        assert!(child.bottom() <= bounds.bottom());
        assert!(child.y <= root.y + 2);
        assert!(child.bottom() > root.y + 2);

        // Narrow bounds clamp both root and child inside bounds even when
        // neither side has full room.
        let mut narrow = MenuState::new(cascade_items());
        assert!(narrow.open());
        let bounds = Rect::new(4, 3, 18, 8);
        let root = narrow.layout(
            Rect::new(4, 3, 2, 1),
            bounds,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        assert!(root.x >= bounds.x && root.right() <= bounds.right());
        assert_eq!(narrow.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(narrow.handle_key(Key::Right), MenuOutcome::Changed);
        let child = narrow.level_rect(1).unwrap();
        assert!(child.x >= bounds.x && child.right() <= bounds.right());
        assert!(child.y >= bounds.y && child.bottom() <= bounds.bottom());
    }

    #[test]
    fn submenu_mouse_hover_press_drag_release_and_outside_close() {
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let root = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        let more = (root.x + 1, root.y + 2);

        // Hovering a submenu row expands its child but keeps the parent highlighted.
        assert_eq!(
            menu.handle_mouse(root, mouse(more.0, more.1, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), Some(2));
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2]));
        let child = menu.level_rect(1).expect("child opened by hover");
        assert_eq!(child.x, root.right());
        assert_eq!(menu.active_level(), 0);

        // Moving from the parent row into its child submenu does not close it.
        let deeper = (child.x + 1, child.y + 2);
        assert_eq!(
            menu.handle_mouse(root, mouse(deeper.0, deeper.1, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2, 2]));
        let grand = menu.level_rect(2).expect("grandchild opened by hover");
        assert_eq!(child.x, root.right());
        assert_eq!(menu.highlighted(), Some(2));
        assert_eq!(menu.highlighted_at(1), Some(2));

        // Moving into the grandchild keeps the whole chain open.
        assert_eq!(
            menu.handle_mouse(root, mouse(grand.x + 1, grand.y, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.active_level(), 2);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2, 2]));
        assert_eq!(menu.highlighted_at(2), Some(0));

        // Moving to a sibling action in the child closes the old grandchild.
        let beta = (child.x + 1, child.y + 3);
        assert_eq!(
            menu.handle_mouse(root, mouse(beta.0, beta.1, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.highlighted_at(1), Some(3));
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2]));
        assert_eq!(menu.level_rect(2), None);

        // Moving back to the parent row keeps the child open; moving to a
        // sibling root action closes the whole subtree.
        assert_eq!(
            menu.handle_mouse(root, mouse(more.0, more.1, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.open_submenu_path(), MenuPath::new([2]));
        assert_eq!(menu.active_level(), 0);
        let open = (root.x + 1, root.y + 1);
        assert_eq!(
            menu.handle_mouse(root, mouse(open.0, open.1, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), Some(1));
        assert_eq!(menu.open_submenu_path(), MenuPath::new([]));
        assert_eq!(menu.level_rect(1), None);

        // Moving outside every open level clears the hover and closes submenus.
        assert_eq!(
            menu.handle_mouse(root, mouse(more.0, more.1, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert!(!menu.open_submenu_path().is_empty());
        assert_eq!(
            menu.handle_mouse(root, mouse(79, 19, MouseKind::Move)),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted(), None);
        assert_eq!(menu.open_submenu_path(), MenuPath::new([]));

        // Press/drag over a submenu row opens it without activating/closing.
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let root = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        let more = (root.x + 1, root.y + 2);
        assert_eq!(
            menu.handle_mouse(
                root,
                mouse(more.0, more.1, MouseKind::Down(MouseButton::Left))
            ),
            MenuOutcome::Changed
        );
        assert!(menu.is_pressed());
        assert!(menu.is_open());
        assert_eq!(menu.highlighted(), Some(2));
        let child = menu.level_rect(1).unwrap();
        // Releasing on the submenu row itself keeps it open, does not activate.
        let _ = menu.handle_mouse(
            root,
            mouse(more.0, more.1, MouseKind::Up(MouseButton::Left)),
        );
        assert!(menu.is_open());
        assert!(!menu.is_pressed());
        assert_eq!(menu.highlighted(), Some(2));

        // Drag from the parent row into a child leaf and release activates the
        // full nested path and closes the whole chain.
        let leaf = (child.x + 1, child.y); // Alpha at child row 0
        assert_eq!(
            menu.handle_mouse(
                root,
                mouse(leaf.0, leaf.1, MouseKind::Drag(MouseButton::Left))
            ),
            MenuOutcome::Changed
        );
        assert_eq!(menu.highlighted_at(1), Some(0));
        assert_eq!(
            menu.handle_mouse(
                root,
                mouse(leaf.0, leaf.1, MouseKind::Up(MouseButton::Left))
            ),
            MenuOutcome::Activate(MenuPath::new([2, 0]))
        );
        assert!(!menu.is_open());
        assert!(!menu.is_pressed());

        // Releasing outside the whole chain (root + expanded child) closes it.
        let mut menu = MenuState::new(cascade_items());
        assert!(menu.open());
        let root = menu.layout(
            CASCADE_ANCHOR,
            CASCADE_BOUNDS,
            30,
            8,
            PopupPlacement::Below,
            0,
        );
        let _ = menu.handle_mouse(root, mouse(more.0, more.1, MouseKind::Move));
        assert!(!menu.open_submenu_path().is_empty());
        assert_eq!(
            menu.handle_mouse(root, mouse(79, 19, MouseKind::Up(MouseButton::Left))),
            MenuOutcome::Close
        );
        assert!(!menu.is_open());
    }

    #[test]
    fn submenu_levels_scroll_independently_and_layout_is_stable() {
        let level2: Vec<MenuItem> = (0..10)
            .map(|i| MenuItem::action(format!("Two {i}")))
            .collect();
        let mut level1_items = vec![MenuItem::submenu("Nested", level2)];
        for i in 0..8 {
            level1_items.push(MenuItem::action(format!("One {i}")));
        }
        let mut menu = MenuState::new(vec![
            MenuItem::action("Top"),
            MenuItem::submenu("Main", level1_items),
        ]);
        assert!(menu.open());
        let bounds = Rect::new(0, 0, 60, 12);
        let anchor = Rect::new(2, 1, 4, 1);
        let root = menu.layout(anchor, bounds, 24, 3, PopupPlacement::Below, 0);
        assert_eq!(menu.handle_key(Key::Down), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.handle_key(Key::Right), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 2);
        let level1_rect = menu.level_rect(1).unwrap();
        let level2_rect = menu.level_rect(2).unwrap();
        assert_eq!(level1_rect.h, 3);
        assert_eq!(level2_rect.h, 3);
        assert_eq!(menu.highlighted_at(2), Some(0));
        assert_eq!(menu.scroll_offset_at(2), 0);

        // Wheel over level 2 scrolls only level 2; selection stays put and the
        // offset survives the next frame's layout call.
        let over_l2 = mouse(level2_rect.x + 1, level2_rect.y + 1, MouseKind::ScrollDown);
        assert_eq!(menu.handle_mouse(root, over_l2), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 2);
        assert_eq!(menu.scroll_offset_at(2), 1);
        assert_eq!(menu.scroll_offset_at(1), 0);
        assert_eq!(menu.scroll_offset_at(0), 0);
        assert_eq!(menu.highlighted_at(2), Some(0));
        let _ = menu.layout(anchor, bounds, 24, 3, PopupPlacement::Below, 0);
        assert_eq!(menu.scroll_offset_at(2), 1);
        for _ in 0..12 {
            let _ = menu.handle_mouse(root, over_l2);
        }
        assert_eq!(menu.scroll_offset_at(2), 7); // 10 items - 3 rows
        assert_eq!(menu.highlighted_at(2), Some(0));
        let up_l2 = mouse(level2_rect.x + 1, level2_rect.y + 1, MouseKind::ScrollUp);
        for _ in 0..12 {
            let _ = menu.handle_mouse(root, up_l2);
        }
        assert_eq!(menu.scroll_offset_at(2), 0);

        // Wheel over level 1 scrolls only level 1 and makes it active.
        let over_l1 = mouse(level1_rect.x + 1, level1_rect.y + 1, MouseKind::ScrollDown);
        assert_eq!(menu.handle_mouse(root, over_l1), MenuOutcome::Changed);
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.scroll_offset_at(1), 1);
        assert_eq!(menu.scroll_offset_at(2), 0);
        assert_eq!(menu.scroll_offset_at(0), 0);
        assert_eq!(menu.highlighted_at(1), Some(0)); // Nested stays highlighted

        // Keyboard Page/Up/Down act on the active level (level 1) and keep its
        // selection visible without touching other levels.
        let before_root = menu.scroll_offset_at(0);
        assert_eq!(menu.handle_key(Key::PageDown), MenuOutcome::Changed);
        assert!(menu.highlighted_at(1).unwrap() >= 1);
        assert_eq!(menu.active_level(), 1);
        assert_eq!(menu.scroll_offset_at(0), before_root);
        assert_eq!(menu.scroll_offset_at(2), 0);
        assert_eq!(menu.handle_key(Key::Home), MenuOutcome::Changed);
        assert_eq!(menu.highlighted_at(1), Some(0));
        assert_eq!(menu.scroll_offset_at(1), 0);
    }

    #[test]
    fn dropdown_button_cascades_submenus_and_returns_full_paths() {
        let mut dropdown = DropdownButton::new(cascade_items());
        let trigger = Rect::new(2, 1, 20, 1);
        let bounds = Rect::new(0, 0, 80, 20);
        let popup = dropdown.layout(trigger, bounds, 30, 8, PopupPlacement::Below, 0);
        let press = mouse(trigger.x + 1, trigger.y, MouseKind::Down(MouseButton::Left));
        let release = mouse(trigger.x + 1, trigger.y, MouseKind::Up(MouseButton::Left));
        assert_eq!(dropdown.handle_mouse(press), DropdownOutcome::Open);
        assert_eq!(dropdown.handle_mouse(release), DropdownOutcome::Changed);
        assert!(dropdown.is_open());

        // Hovering into a child submenu outside the root popup rect works and
        // clicks in the child are routed to the menu chain, not treated as
        // outside clicks.
        let more = (popup.x + 1, popup.y + 2);
        assert_eq!(
            dropdown.handle_mouse(mouse(more.0, more.1, MouseKind::Move)),
            DropdownOutcome::Changed
        );
        let child = dropdown.menu().level_rect(1).expect("child rect");
        assert!(child.x >= popup.right());
        assert!(dropdown.menu().contains_point(child.x, child.y));
        let leaf = (child.x + 1, child.y); // Alpha
        let _ = dropdown.handle_mouse(mouse(leaf.0, leaf.1, MouseKind::Down(MouseButton::Left)));
        assert_eq!(
            dropdown.handle_mouse(mouse(leaf.0, leaf.1, MouseKind::Up(MouseButton::Left))),
            DropdownOutcome::Activate(MenuPath::new([2, 0]))
        );
        assert!(!dropdown.is_open());

        // Press-drag-release across levels activates only the leaf action.
        let mut dragged = DropdownButton::new(cascade_items());
        let popup = dragged.layout(trigger, bounds, 30, 8, PopupPlacement::Below, 0);
        assert_eq!(dragged.handle_mouse(press), DropdownOutcome::Open);
        let more = (popup.x + 1, popup.y + 2);
        assert_eq!(
            dragged.handle_mouse(mouse(more.0, more.1, MouseKind::Drag(MouseButton::Left))),
            DropdownOutcome::Changed
        );
        let child = dragged.menu().level_rect(1).expect("child rect");
        let leaf = (child.x + 1, child.y);
        assert_eq!(
            dragged.handle_mouse(mouse(leaf.0, leaf.1, MouseKind::Drag(MouseButton::Left))),
            DropdownOutcome::Changed
        );
        assert_eq!(
            dragged.handle_mouse(mouse(leaf.0, leaf.1, MouseKind::Up(MouseButton::Left))),
            DropdownOutcome::Activate(MenuPath::new([2, 0]))
        );
        assert!(!dragged.is_open());
        assert!(!dragged.is_trigger_pressed());
    }

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    #[test]
    fn command_palette_refilter_after_input_mut_preserves_cursor_and_visibility() {
        let items = vec![
            CommandItem::new("Save As").group("File"),
            CommandItem::new("Save Disabled").disabled(),
            CommandItem::new("Search Commands").group("Help"),
            CommandItem::new("Open Project"),
            CommandItem::new("Save All"),
        ];
        let mut palette = CommandPaletteState::new(items);
        palette.set_viewport(2);
        // Edit directly through input_mut, then move the cursor left once.
        let cursor_before = {
            let input = palette.input_mut();
            input.set_text("sa");
            assert!(input.handle_key(key(Key::Left), 0));
            input.cursor()
        };
        assert_eq!(cursor_before, 1);
        palette.refilter();
        // Query and cursor are preserved (no set_query rebuild).
        assert_eq!(palette.query(), "sa");
        assert_eq!(palette.input().cursor(), cursor_before);
        assert_eq!(palette.filtered(), &[0, 1, 4]);
        // First filtered entry is enabled (Save As), so it is selected.
        assert_eq!(palette.selected_item(), Some(0));
        // Selection remains inside the scrolled window after refilter.
        let vp = palette.viewport();
        assert!(palette.scroll_offset() <= palette.selected());
        assert!(palette.selected() < palette.scroll_offset() + vp as usize);

        // Filter to results whose first match is disabled: selection skips it.
        palette.input_mut().set_text("save d");
        let cursor = palette.input().cursor();
        palette.refilter();
        assert_eq!(palette.filtered(), &[1]);
        assert_eq!(palette.selected_item(), Some(1));
        assert_eq!(palette.input().cursor(), cursor);

        // No matches: filtered empty and scrolling is ignored.
        palette.input_mut().set_text("zzz");
        palette.refilter();
        assert!(palette.filtered().is_empty());
        let rect = Rect::new(0, 2, 30, 3);
        palette.set_viewport(3);
        assert_eq!(
            palette.handle_mouse(rect, mouse(2, 3, MouseKind::ScrollDown)),
            PaletteOutcome::Ignored
        );

        // set_query still replaces text, moves cursor to end and filters.
        palette.set_query("save");
        assert_eq!(palette.query(), "save");
        assert_eq!(palette.input().cursor(), 4);
        assert_eq!(palette.filtered(), &[0, 1, 4]);
    }

    #[test]
    fn command_palette_mouse_scroll_tracks_viewport_and_selection() {
        let items = (0..8)
            .map(|i| {
                if i == 2 {
                    CommandItem::new(format!("Item {i}")).disabled()
                } else {
                    CommandItem::new(format!("Item {i}"))
                }
            })
            .collect::<Vec<_>>();
        let mut palette = CommandPaletteState::new(items);
        palette.set_viewport(3);
        let rect = Rect::new(4, 2, 20, 3);
        let inside = mouse(6, 3, MouseKind::ScrollDown);

        // Existing hover behavior still works.
        assert_eq!(
            palette.handle_mouse(rect, mouse(6, rect.y + 1, MouseKind::Move)),
            PaletteOutcome::Changed
        );
        assert_eq!(palette.selected(), 1);
        assert_eq!(
            palette.handle_mouse(rect, mouse(6, rect.y, MouseKind::Move)),
            PaletteOutcome::Changed
        );
        assert_eq!(palette.selected(), 0);

        // Scroll down one wheel notch scrolls 3 rows: offset moves 0 -> 3;
        // selection 0 is pushed out and moves to the first enabled visible
        // row (3).
        assert_eq!(palette.handle_mouse(rect, inside), PaletteOutcome::Changed);
        assert_eq!(palette.scroll_offset(), 3);
        assert_eq!(palette.selected(), 3);
        let vp = palette.viewport() as usize;
        assert!(palette.scroll_offset() <= palette.selected());
        assert!(palette.selected() < palette.scroll_offset() + vp);

        // Scroll again: offset clamps to max 5 and selection moves to the
        // first enabled visible row (5).
        assert_eq!(palette.handle_mouse(rect, inside), PaletteOutcome::Changed);
        assert_eq!(palette.scroll_offset(), 5);
        assert_eq!(palette.selected(), 5);
        assert!(palette.scroll_offset() <= palette.selected());
        assert!(palette.selected() < palette.scroll_offset() + vp);

        // Hit the bottom scroll boundary -> Ignored.
        assert_eq!(palette.handle_mouse(rect, inside), PaletteOutcome::Ignored);
        assert_eq!(palette.scroll_offset(), 5);

        // Scroll up 3 rows: offset 5 -> 2; selection 5 is pushed out and
        // moves to the last enabled visible row (4, skipping disabled 2).
        let up = mouse(6, 3, MouseKind::ScrollUp);
        assert_eq!(palette.handle_mouse(rect, up), PaletteOutcome::Changed);
        assert_eq!(palette.scroll_offset(), 2);
        assert_eq!(palette.selected(), 4);
        assert!(palette.scroll_offset() <= palette.selected());
        assert!(palette.selected() < palette.scroll_offset() + vp);
        // Scroll up again: offset 2 -> 0; selection moves to last enabled
        // visible row (1).
        assert_eq!(palette.handle_mouse(rect, up), PaletteOutcome::Changed);
        assert_eq!(palette.scroll_offset(), 0);
        assert_eq!(palette.selected(), 1);
        assert_eq!(palette.handle_mouse(rect, up), PaletteOutcome::Ignored);
        assert!(palette.scroll_offset() <= palette.selected());
        assert!(palette.selected() < palette.scroll_offset() + vp);

        // Scroll outside the list rect is ignored and leaves state untouched.
        let before_offset = palette.scroll_offset();
        let before_selected = palette.selected();
        assert_eq!(
            palette.handle_mouse(rect, mouse(0, 0, MouseKind::ScrollDown)),
            PaletteOutcome::Ignored
        );
        assert_eq!(palette.scroll_offset(), before_offset);
        assert_eq!(palette.selected(), before_selected);

        // Keyboard navigation still keeps the selection visible.
        palette.handle_key(key(Key::PageDown), 0);
        assert!(palette.scroll_offset() <= palette.selected());
        assert!(palette.selected() < palette.scroll_offset() + vp);

        // Normal left click still activates the hovered enabled row.
        let row = palette.selected() - palette.scroll_offset();
        let y = rect.y + row as u16;
        let expected = palette.selected_item().unwrap();
        assert_eq!(
            palette.handle_mouse(
                rect,
                mouse(rect.x + 1, y, MouseKind::Down(MouseButton::Left))
            ),
            PaletteOutcome::Activate(expected)
        );
    }

    #[test]
    fn command_palette_filters_navigates_and_activates() {
        let items = vec![
            CommandItem::new("New Project").group("File"),
            CommandItem::new("Open Disabled").disabled(),
            CommandItem::new("Save As")
                .group("File")
                .hint("Ctrl+Shift+S"),
            CommandItem::new("Search Commands").group("Help"),
        ];
        let mut palette = CommandPaletteState::new(items);
        palette.set_viewport(3);
        assert_eq!(palette.filtered().len(), 4);
        // Query filters to New/Save/Search; Down skips disabled Open.
        assert_eq!(
            palette.handle_key(
                KeyEvent {
                    key: Key::Char('s'),
                    ctrl: false,
                    alt: false,
                    shift: false,
                },
                0
            ),
            PaletteOutcome::Changed
        );
        assert!(palette.query() == "s");
        assert_eq!(palette.filtered().len(), 3);
        // First filtered entry (Open Disabled) is disabled, so the first
        // enabled selection is Save As (position 1 / item 2).
        assert_eq!(palette.selected(), 1);
        assert_eq!(palette.selected_item(), Some(2));
        let down = palette.handle_key(
            KeyEvent {
                key: Key::Down,
                ctrl: false,
                alt: false,
                shift: false,
            },
            0,
        );
        assert_eq!(down, PaletteOutcome::Changed);
        assert_eq!(palette.selected_item(), Some(3));
        assert_eq!(
            palette.handle_key(
                KeyEvent {
                    key: Key::Enter,
                    ctrl: false,
                    alt: false,
                    shift: false,
                },
                0
            ),
            PaletteOutcome::Activate(3)
        );

        let rect = Rect::new(0, 2, 30, 3);
        assert_eq!(
            palette.handle_mouse(rect, mouse(2, 3, MouseKind::Move)),
            PaletteOutcome::Changed
        );
        let mut buf = Buffer::new(30, 5);
        {
            let mut v = buf.view();
            palette.render(&mut v, rect, &PopupStyle::default());
        }
        assert_eq!(
            palette.handle_key(
                KeyEvent {
                    key: Key::Esc,
                    ctrl: false,
                    alt: false,
                    shift: false,
                },
                0
            ),
            PaletteOutcome::Close
        );
    }
}
