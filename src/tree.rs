//! Generic hierarchical tree geometry, flattening, navigation, selection and
//! drag/drop hover state.
//!
//! [`TreeState`] stores a forest of caller-keyed [`TreeNode`]s with arbitrary
//! nesting via `parent` links and an explicit `has_children` flag (which may
//! be `true` before lazy children are loaded). It flattens the expanded rows
//! into [`TreeRow`]s carrying stable keys, depth, sibling-last flags and
//! box-drawing prefixes (`├─ ` / `└─ ` / `│  ` / `   `). Expansion state,
//! selection, viewport scrolling, keyboard navigation, whole-row hit testing,
//! scrollbar drawing and drag/drop hover state live here; all domain rules
//! (what may contain what, filtering, assignments, validation) stay in the
//! application.
//!
//! The widget owns row backgrounds, prefixes, disclosure markers, scrollbar
//! lanes and hit regions, while row labels/badges/checkboxes/decorations are
//! drawn by the caller on top using [`TreeRowLayout`] geometry:
//!
//! ```
//! use canvat::{Buffer, MouseButton, MouseEvent, MouseKind, Rect, Style, TreeNode, TreeState, TreeStyle};
//!
//! let mut tree = TreeState::new();
//! tree.set_nodes(vec![
//!     TreeNode::new(1).has_children(true),
//!     TreeNode::child(2, 1).has_children(true),
//!     TreeNode::child(3, 2),
//!     TreeNode::new(4),
//! ]);
//! tree.expand(1);
//! tree.expand(2);
//! assert_eq!(tree.visible_rows().len(), 4);
//! assert_eq!(tree.visible_rows()[1].prefix, "└─ ");
//!
//! let mut buf = Buffer::new(30, 6);
//! let mut view = buf.view();
//! let layout = tree.layout(Rect::new(0, 0, 30, 6));
//! let style = TreeStyle::default();
//! tree.render_rows(&mut view, &layout, &style);
//! tree.render_prefixes(&mut view, &layout, &style);
//! tree.render_scrollbar(&mut view, &layout, &style);
//! for row_layout in tree.visible_row_layouts(&layout) {
//!     let label = format!("node {}", row_layout.key);
//!     view.print_clipped(
//!         row_layout.content_rect.x,
//!         row_layout.content_rect.y,
//!         row_layout.content_rect.w,
//!         &label,
//!         Style::new(),
//!     );
//! }
//! ```

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use crate::app::{Key, MouseButton, MouseEvent, MouseKind};
use crate::buffer::View;
use crate::color::Color;
use crate::lines::Line;
use crate::rect::Rect;
use crate::scrollbar::ScrollbarStyle;
use crate::style::Style;
use crate::widgets::{ScrollState, WHEEL_STEP};

/// Stable caller-defined key for a tree node.
///
/// Keys may be arbitrary `u64` identifiers; callers are responsible for
/// keeping them unique within a [`TreeState`].
pub type TreeKey = u64;

/// Horizontal width in cells of one tree nesting level.
///
/// Each ancestor contributes `│  ` or `   ` and the row's own branch
/// contributes `├─ ` or `└─ ` (three cells each).
pub const TREE_PREFIX_STEP: u16 = 3;

/// One node definition supplied to [`TreeState::set_nodes`].
///
/// `parent` links form arbitrary nesting, and `has_children` marks nodes that
/// can be expanded/collapsed even before lazy child nodes are supplied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeNode {
    /// Stable node key.
    pub key: TreeKey,
    /// Parent node key, or `None` for a root row.
    pub parent: Option<TreeKey>,
    /// Whether the node may be expanded/collapsed (may be true even when no
    /// child nodes are currently present, for lazy loading).
    pub has_children: bool,
}

impl TreeNode {
    /// Create a root leaf node with key `key`.
    pub const fn new(key: TreeKey) -> Self {
        Self {
            key,
            parent: None,
            has_children: false,
        }
    }

    /// Create a leaf node whose parent is `parent`.
    pub const fn child(key: TreeKey, parent: TreeKey) -> Self {
        Self {
            key,
            parent: Some(parent),
            has_children: false,
        }
    }

    /// Set the parent (use `None` for a root row).
    pub const fn parent(mut self, parent: Option<TreeKey>) -> Self {
        self.parent = parent;
        self
    }

    /// Make this node a child of `parent`.
    pub const fn child_of(mut self, parent: TreeKey) -> Self {
        self.parent = Some(parent);
        self
    }

    /// Set whether this node can be expanded/collapsed.
    pub const fn has_children(mut self, has_children: bool) -> Self {
        self.has_children = has_children;
        self
    }
}

/// One flattened, currently visible tree row (unaffected by viewport scroll).
///
/// Rows are yielded in pre-order: a node immediately precedes its visible
/// subtree. Collapsed children are omitted from the flattened list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    /// Stable node key.
    pub key: TreeKey,
    /// Parent key for non-root rows; `None` for root rows.
    pub parent: Option<TreeKey>,
    /// Nesting depth (`0` for roots).
    pub depth: u16,
    /// Effective `has_children` (node flag or actual child links present).
    pub has_children: bool,
    /// Whether the row is currently expanded.
    pub expanded: bool,
    /// Whether this row is the last among its siblings.
    pub is_last: bool,
    /// Box-drawing prefix for this row (`""` for roots).
    ///
    /// Uses `├─ `, `└─ ` for branches and `│  `, `   ` for ancestor guides.
    pub prefix: String,
}

impl TreeRow {
    /// Width in cells of [`TreeRow::prefix`] (`depth * 3`, saturating at
    /// `u16::MAX`).
    pub fn prefix_width(&self) -> u16 {
        (u32::from(self.depth) * u32::from(TREE_PREFIX_STEP)).min(u32::from(u16::MAX)) as u16
    }

    /// Box-drawing prefix text for this row.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// True for root rows (`depth == 0`).
    pub const fn is_root(&self) -> bool {
        self.depth == 0
    }

    /// Disclosure marker glyph (`▾` expanded, `▸` collapsed), or `None` for
    /// leaves.
    pub const fn disclosure(&self) -> Option<char> {
        if !self.has_children {
            None
        } else if self.expanded {
            Some('▾')
        } else {
            Some('▸')
        }
    }
}

/// Resolved tree pane geometry for an area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeLayout {
    /// Full tree pane area passed to [`TreeState::layout`].
    pub area: Rect,
    /// Row viewport excluding the reserved vertical scrollbar lane.
    pub body: Rect,
    /// Vertical scrollbar lane (empty when no scrollbar is reserved/shown).
    pub vbar: Rect,
}

/// Per-row layout/hit geometry for custom row rendering.
///
/// `hit_rect` spans the whole tree body pane width on that row so pointer
/// hit testing has no narrow per-cell dead zones; `content_rect` starts after
/// the caller-independent prefix and disclosure marker where the application
/// draws labels, badges, checkboxes and other decorations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeRowLayout {
    /// Flattened visible row index.
    pub index: usize,
    /// Stable node key for this row.
    pub key: TreeKey,
    /// Visible row rectangle across the tree body width (clipped by body).
    pub row_rect: Rect,
    /// Whole-row pointer target region (same as `row_rect`, full pane width).
    pub hit_rect: Rect,
    /// Clipped box-drawing prefix region (`depth * 3` cells wide max).
    pub prefix_rect: Rect,
    /// Unclipped prefix width in cells (`depth * 3`).
    pub prefix_width: u16,
    /// Disclosure marker cell for expandable rows (zero-width if clipped).
    pub marker_rect: Rect,
    /// Content region after prefix, marker and one-cell separator.
    pub content_rect: Rect,
}

impl TreeRowLayout {
    /// Region of the expand/collapse marker (same as [`TreeRowLayout::marker_rect`]).
    pub const fn disclosure_rect(&self) -> Rect {
        self.marker_rect
    }

    /// Right-aligned rectangle of `width` cells inside `content_rect` (useful
    /// for right badges/counts). Clamped to the content width.
    pub const fn right_rect(&self, width: u16) -> Rect {
        let w = if width < self.content_rect.w {
            width
        } else {
            self.content_rect.w
        };
        Rect::new(
            self.content_rect.x + (self.content_rect.w - w),
            self.content_rect.y,
            w,
            self.content_rect.h,
        )
    }
}

/// What a pointer position inside a tree pane hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeHit {
    /// A visible row (`index` is the flattened visible row index, `key` is
    /// its stable key).
    Row {
        /// Flattened visible row index.
        index: usize,
        /// Stable node key.
        key: TreeKey,
    },
    /// The vertical scrollbar lane.
    Scrollbar,
}

/// Event produced by [`TreeState::handle_key`] / [`TreeState::handle_mouse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeEvent {
    /// Selection moved to or clicked on `key`.
    Select {
        /// Selected node key.
        key: TreeKey,
    },
    /// Double-click or `Enter` activated `key`.
    Activate {
        /// Activated node key.
        key: TreeKey,
    },
    /// Node `key` was expanded.
    Expanded {
        /// Expanded node key.
        key: TreeKey,
    },
    /// Node `key` was collapsed.
    Collapsed {
        /// Collapsed node key.
        key: TreeKey,
    },
    /// Right-click context menu requested on `key` (which was selected).
    ContextMenu {
        /// Target node key.
        key: TreeKey,
    },
    /// Wheel or scrollbar scrolling changed the viewport offset.
    Scrolled,
    /// `Esc` was pressed (also cancels active drag/scrollbar drag).
    Cancel,
}

/// Live drag/drop hover state owned by [`TreeState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeDrag {
    /// Key of the row being dragged.
    pub source: TreeKey,
    /// Current hovered drop target row key, if the pointer is over a row.
    pub target: Option<TreeKey>,
    /// Caller-controlled validity flag for styling (`valid` vs blocked/invalid).
    pub valid: bool,
}

/// Result returned by [`TreeState::end_drag`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeDrop {
    /// Drag source node key.
    pub source: TreeKey,
    /// Hovered drop target at release, if any.
    pub target: Option<TreeKey>,
    /// Caller-controlled validity flag at release.
    pub valid: bool,
}

/// Visual styles used by built-in tree helpers.
///
/// Field colors are generic [`Style`] / [`Line`] values (no application-
/// specific colors). [`Theme`](crate::Theme) provides ready-made presets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeStyle {
    /// Normal row style (`Style::DEFAULT` leaves the background untouched).
    pub row_style: Style,
    /// Alternating odd-row style (`Style::DEFAULT` disables stripes).
    pub row_alt_style: Style,
    /// Selected row style (overridden while hovering a drop target).
    pub selected_row_style: Style,
    /// Box-drawing prefix style.
    pub prefix_style: Style,
    /// Expand/collapse disclosure marker style.
    pub marker_style: Style,
    /// Valid drop-target row fill/emphasis style.
    pub drop_valid_style: Style,
    /// Valid drop-target outline rule (for example thick accent).
    pub drop_valid_line: Line,
    /// Blocked/invalid drop-target row fill/emphasis style.
    pub drop_invalid_style: Style,
    /// Blocked/invalid drop-target outline rule (for example error color).
    pub drop_invalid_line: Line,
    /// Themed vector scrollbar style: track fill clears/fills the lane, thumb
    /// fill draws the proportional thumb, and optional border strokes the
    /// outer lane rectangle. Use [`Theme::scrollbar_style`](crate::Theme::scrollbar_style)
    /// / [`ThemePalette::scrollbar_style`](crate::ThemePalette::scrollbar_style)
    /// for the active theme.
    pub scrollbar_style: ScrollbarStyle,
}

impl Default for TreeStyle {
    fn default() -> Self {
        Self {
            row_style: Style::new(),
            row_alt_style: Style::new(),
            selected_row_style: Style::new().reversed(),
            prefix_style: Style::new().dim(),
            marker_style: Style::new().bold(),
            drop_valid_style: Style::new().reversed().bold().underline(),
            drop_valid_line: Line::thick(Color::Reset),
            drop_invalid_style: Style::new().reversed().bold(),
            drop_invalid_line: Line::thick(Color::Reset),
            scrollbar_style: ScrollbarStyle::default(),
        }
    }
}

/// Hierarchical tree state: nodes, expansion, flattened rows, selection,
/// viewport scrolling, hit testing and drag/drop hover.
#[derive(Clone, Debug)]
pub struct TreeState {
    nodes: Vec<TreeNode>,
    expanded: BTreeSet<TreeKey>,
    rows: Vec<TreeRow>,
    selected: Option<TreeKey>,
    scroll: ScrollState,
    row_height: u16,
    reserve_scrollbars: bool,
    last_layout: TreeLayout,
    drag: Option<TreeDrag>,
    scrollbar_drag: Option<f32>,
}

impl Default for TreeState {
    fn default() -> Self {
        Self::new()
    }
}

impl TreeState {
    /// Rows scrolled per mouse wheel notch (`3`).
    pub const WHEEL_STEP: i32 = WHEEL_STEP;

    /// Create an empty collapsed tree.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            expanded: BTreeSet::new(),
            rows: Vec::new(),
            selected: None,
            scroll: ScrollState::new(),
            row_height: 1,
            reserve_scrollbars: true,
            last_layout: TreeLayout::default(),
            drag: None,
            scrollbar_drag: None,
        }
    }

    /// Replace all node definitions.
    ///
    /// Duplicate keys keep the first occurrence; missing parents are treated as
    /// roots and cycles are broken safely so flattening always terminates.
    /// Expansion is preserved for keys that still exist, selection falls back
    /// to the nearest visible ancestor if a selected node becomes hidden, and
    /// scroll is clamped.
    pub fn set_nodes(&mut self, nodes: impl IntoIterator<Item = TreeNode>) {
        self.nodes = nodes.into_iter().collect();
        let keys: HashSet<TreeKey> = self.nodes.iter().map(|node| node.key).collect();
        self.expanded.retain(|key| keys.contains(key));
        if let Some(drag) = self.drag.as_mut()
            && !keys.contains(&drag.source)
        {
            self.drag = None;
        }
        self.rebuild_rows();
    }

    /// Remove all nodes, expansion and selection state.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.expanded.clear();
        self.rows.clear();
        self.selected = None;
        self.scroll = ScrollState::new();
        self.drag = None;
        self.scrollbar_drag = None;
    }

    /// All node definitions in insertion order.
    pub fn nodes(&self) -> &[TreeNode] {
        &self.nodes
    }

    /// Find a node definition by key.
    pub fn node(&self, key: TreeKey) -> Option<&TreeNode> {
        self.nodes.iter().find(|node| node.key == key)
    }

    /// Number of node definitions.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Flattened, expansion-visible rows (pre-order, in tree order).
    pub fn rows(&self) -> &[TreeRow] {
        &self.rows
    }

    /// Flattened, expansion-visible rows (alias of [`TreeState::rows`]).
    pub fn visible_rows(&self) -> &[TreeRow] {
        &self.rows
    }

    /// Number of flattened, expansion-visible rows.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Viewport row range (affected by scroll offset and layout viewport).
    pub fn viewport_rows(&self) -> Range<usize> {
        self.scroll.visible_range()
    }

    /// Look up a flattened row by stable key.
    pub fn row_index(&self, key: TreeKey) -> Option<usize> {
        self.rows.iter().position(|row| row.key == key)
    }

    /// Look up a flattened row by stable key.
    pub fn row(&self, key: TreeKey) -> Option<&TreeRow> {
        self.row_index(key).and_then(|index| self.rows.get(index))
    }

    /// Whether `key` has effective children (either `has_children` is set or
    /// other nodes link to it as parent).
    pub fn has_children(&self, key: TreeKey) -> bool {
        let Some(node) = self.node(key) else {
            return false;
        };
        node.has_children
            || self
                .nodes
                .iter()
                .any(|other| other.key != key && other.parent == Some(key))
    }

    /// Whether `key` is marked expanded.
    pub fn is_expanded(&self, key: TreeKey) -> bool {
        self.expanded.contains(&key)
    }

    /// Set expansion for `key`. Returns `true` if the state changed.
    pub fn set_expanded(&mut self, key: TreeKey, expanded: bool) -> bool {
        if expanded {
            if !self.has_children(key) || self.expanded.contains(&key) {
                return false;
            }
            self.expanded.insert(key);
            self.rebuild_rows();
            true
        } else if self.expanded.remove(&key) {
            self.rebuild_rows();
            true
        } else {
            false
        }
    }

    /// Expand `key`. Returns `true` if the state changed.
    pub fn expand(&mut self, key: TreeKey) -> bool {
        self.set_expanded(key, true)
    }

    /// Collapse `key`. Returns `true` if the state changed.
    pub fn collapse(&mut self, key: TreeKey) -> bool {
        self.set_expanded(key, false)
    }

    /// Toggle expansion for `key`. Returns `true` if `key` was toggled (it
    /// must exist and have children).
    pub fn toggle_expanded(&mut self, key: TreeKey) -> bool {
        if !self.has_children(key) {
            return false;
        }
        let expand = !self.expanded.contains(&key);
        self.set_expanded(key, expand)
    }

    /// Expand every node that currently has children. Returns `true` if the
    /// expansion state changed.
    pub fn expand_all(&mut self) -> bool {
        let keys: Vec<TreeKey> = self
            .nodes
            .iter()
            .map(|node| node.key)
            .filter(|key| self.has_children(*key))
            .collect();
        let before = self.expanded.len();
        for key in keys {
            self.expanded.insert(key);
        }
        if self.expanded.len() != before {
            self.rebuild_rows();
            true
        } else {
            false
        }
    }

    /// Collapse every node. Returns `true` if the expansion state changed.
    pub fn collapse_all(&mut self) -> bool {
        if self.expanded.is_empty() {
            return false;
        }
        self.expanded.clear();
        self.rebuild_rows();
        true
    }

    fn node_parent(&self, key: TreeKey) -> Option<TreeKey> {
        self.node(key).and_then(|node| node.parent)
    }

    fn rebuild_rows(&mut self) {
        self.rows = self.flatten_rows();
        self.scroll.set_len(self.rows.len());

        // Keep selection on a visible row; if the selected node was hidden by
        // a collapse, move to its nearest visible ancestor.
        if let Some(selected) = self.selected
            && self.row_index(selected).is_none()
        {
            let mut cur = self.node_parent(selected);
            let mut seen = HashSet::new();
            let mut fallback = None;
            while let Some(parent) = cur {
                if !seen.insert(parent) {
                    break;
                }
                if self.row_index(parent).is_some() {
                    fallback = Some(parent);
                    break;
                }
                cur = self.node_parent(parent);
            }
            self.selected = fallback;
            if self.selected.is_some() {
                self.ensure_selected_visible();
            }
        }

        if let Some(target) = self.drag.and_then(|drag| drag.target)
            && self.row_index(target).is_none()
            && let Some(drag) = self.drag.as_mut()
        {
            drag.target = None;
        }
    }

    fn flatten_rows(&self) -> Vec<TreeRow> {
        let mut unique: Vec<&TreeNode> = Vec::new();
        let mut by_key: HashMap<TreeKey, usize> = HashMap::new();
        for node in &self.nodes {
            if let std::collections::hash_map::Entry::Vacant(entry) = by_key.entry(node.key) {
                entry.insert(unique.len());
                unique.push(node);
            }
        }
        if unique.is_empty() {
            return Vec::new();
        }

        let mut children: HashMap<TreeKey, Vec<TreeKey>> = HashMap::new();
        let mut roots: Vec<TreeKey> = Vec::new();
        for node in &unique {
            let parent = node
                .parent
                .filter(|parent| *parent != node.key && by_key.contains_key(parent));
            if let Some(parent) = parent {
                children.entry(parent).or_default().push(node.key);
            } else {
                roots.push(node.key);
            }
        }

        // Structurally reachable nodes (even below collapsed parents) must not
        // be mistaken for leftover cycle components.
        let mut reachable: HashSet<TreeKey> = HashSet::new();
        let mut reach_stack = roots.clone();
        while let Some(key) = reach_stack.pop() {
            if !reachable.insert(key) {
                continue;
            }
            if let Some(list) = children.get(&key) {
                reach_stack.extend(list.iter().copied());
            }
        }

        let mut rows = Vec::with_capacity(unique.len());
        let mut visited: HashSet<TreeKey> = HashSet::with_capacity(unique.len());
        let mut path_is_last: Vec<bool> = Vec::new();
        walk_forest(
            &roots,
            &by_key,
            &unique,
            &children,
            &self.expanded,
            &mut visited,
            &mut path_is_last,
            &mut rows,
        );
        // Components not reachable from real roots (parent cycles) get one
        // synthesized root per component, chosen in input order.
        let mut remaining_roots: Vec<TreeKey> = Vec::new();
        let mut component_seen: HashSet<TreeKey> = HashSet::new();
        for key in unique
            .iter()
            .map(|node| node.key)
            .filter(|key| !reachable.contains(key))
        {
            if component_seen.contains(&key) {
                continue;
            }
            remaining_roots.push(key);
            let mut component_stack = vec![key];
            while let Some(node_key) = component_stack.pop() {
                if !component_seen.insert(node_key) {
                    continue;
                }
                if let Some(list) = children.get(&node_key) {
                    component_stack.extend(list.iter().copied());
                }
            }
        }
        let remaining = remaining_roots;
        walk_forest(
            &remaining,
            &by_key,
            &unique,
            &children,
            &self.expanded,
            &mut visited,
            &mut path_is_last,
            &mut rows,
        );
        rows
    }

    /// Current selection key.
    pub fn selected_key(&self) -> Option<TreeKey> {
        self.selected
    }

    /// Current selection as a flattened visible row index.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected.and_then(|key| self.row_index(key))
    }

    /// Selected flattened row, if any.
    pub fn selected_row(&self) -> Option<&TreeRow> {
        self.selected_index().and_then(|index| self.rows.get(index))
    }

    /// True if `key` is the selected node.
    pub fn is_selected(&self, key: TreeKey) -> bool {
        self.selected == Some(key)
    }

    /// Select a visible row by stable key and ensure it is visible in the
    /// viewport. Returns `true` if the selection changed.
    pub fn select_key(&mut self, key: TreeKey) -> bool {
        let Some(index) = self.row_index(key) else {
            return false;
        };
        let changed = self.selected != Some(key);
        self.selected = Some(key);
        self.scroll.ensure_visible(index);
        changed
    }

    /// Select a flattened visible row by index and ensure it is visible.
    /// Returns `true` if the selection changed.
    pub fn select_index(&mut self, index: usize) -> bool {
        let Some(row) = self.rows.get(index) else {
            return false;
        };
        let key = row.key;
        let changed = self.selected != Some(key);
        self.selected = Some(key);
        self.scroll.ensure_visible(index);
        changed
    }

    /// Clear the selection. Returns `true` if a selection was cleared.
    pub fn clear_selection(&mut self) -> bool {
        self.selected.take().is_some()
    }

    /// Scroll the viewport so the selected row is visible.
    pub fn ensure_selected_visible(&mut self) {
        if let Some(index) = self.selected_index() {
            self.scroll.ensure_visible(index);
        }
    }

    /// Access the underlying vertical scroll state.
    pub const fn scroll(&self) -> &ScrollState {
        &self.scroll
    }

    /// First visible flattened row index.
    pub fn scroll_offset(&self) -> usize {
        self.scroll.offset()
    }

    /// Visible row capacity from the last layout.
    pub fn viewport_height(&self) -> u16 {
        self.scroll.viewport()
    }

    /// Scroll vertically to `offset` (clamped). Returns `true` if it changed.
    pub fn scroll_to(&mut self, offset: usize) -> bool {
        self.scroll.scroll_to(offset)
    }

    /// Scroll vertically by `delta` rows (clamped). Returns `true` if changed.
    pub fn scroll_by(&mut self, delta: i32) -> bool {
        self.scroll.scroll_by(delta)
    }

    /// Scrollbar thumb geometry relative to the viewport.
    pub fn scrollbar_thumb(&self) -> Option<(u16, u16)> {
        self.scroll.scrollbar_thumb()
    }

    /// Fractional-cell scrollbar thumb geometry relative to the viewport.
    pub fn scrollbar_thumb_frac(&self) -> Option<(f32, f32)> {
        self.scroll.scrollbar_thumb_frac()
    }

    /// Row height in cells (default `1`; allows multi-line rows).
    pub const fn row_height(&self) -> u16 {
        self.row_height
    }

    /// Set row height in cells (minimum `1`).
    pub fn set_row_height(&mut self, height: u16) {
        self.row_height = height.max(1);
    }

    /// Builder variant of [`TreeState::set_row_height`].
    pub fn with_row_height(mut self, height: u16) -> Self {
        self.set_row_height(height);
        self
    }

    /// Reserve a one-cell vertical scrollbar lane when content overflows
    /// (default `true`).
    pub fn set_reserve_scrollbars(&mut self, reserve: bool) {
        self.reserve_scrollbars = reserve;
    }

    /// Builder variant of [`TreeState::set_reserve_scrollbars`].
    pub fn with_reserve_scrollbars(mut self, reserve: bool) -> Self {
        self.set_reserve_scrollbars(reserve);
        self
    }

    /// Compute resolved pane geometry for `area`, updating the viewport.
    ///
    /// Repeated layout calls preserve the current scroll offset (layout alone
    /// does not pin scrolling to the selection); call
    /// [`TreeState::ensure_selected_visible`] or selection/navigation methods
    /// to reveal the selection.
    pub fn layout(&mut self, area: Rect) -> TreeLayout {
        if area.is_empty() {
            let layout = TreeLayout {
                area,
                ..TreeLayout::default()
            };
            self.last_layout = layout;
            return layout;
        }
        let row_h = self.row_height.max(1);
        let body_h = area.h;
        self.scroll.set_viewport(body_h / row_h);
        self.scroll.set_len(self.rows.len());
        let reserve = self.reserve_scrollbars && area.w >= 4 && self.scroll.can_scroll();
        let body_w = area.w.saturating_sub(u16::from(reserve));
        let body = Rect::new(area.x, area.y, body_w, body_h);
        let vbar = if reserve && body_h > 0 {
            Rect::new(area.right() - 1, area.y, 1, body_h)
        } else {
            Rect::new(area.right(), area.y, 0, 0)
        };
        let layout = TreeLayout { area, body, vbar };
        self.last_layout = layout;
        layout
    }

    /// Last layout computed by [`TreeState::layout`].
    pub const fn last_layout(&self) -> &TreeLayout {
        &self.last_layout
    }

    /// Visible rectangle of flattened row `index`, or `None` if it is not in
    /// the current viewport.
    pub fn row_rect(&self, layout: &TreeLayout, index: usize) -> Option<Rect> {
        if layout.body.is_empty() {
            return None;
        }
        let offset = self.scroll.offset();
        let viewport = self.scroll.viewport() as usize;
        if index < offset || index >= offset.saturating_add(viewport) || index >= self.rows.len() {
            return None;
        }
        let row_h = self.row_height.max(1);
        let y = layout
            .body
            .y
            .saturating_add(((index - offset) as u16).saturating_mul(row_h));
        if y >= layout.body.bottom() {
            return None;
        }
        let h = row_h.min(layout.body.bottom().saturating_sub(y));
        (h > 0).then(|| Rect::new(layout.body.x, y, layout.body.w, h))
    }

    /// Per-row layout geometry for visible flattened row `index`.
    pub fn row_layout(&self, layout: &TreeLayout, index: usize) -> Option<TreeRowLayout> {
        let row = self.rows.get(index)?;
        let row_rect = self.row_rect(layout, index)?;
        let prefix_width = row.prefix_width();
        let clipped_prefix = prefix_width.min(row_rect.w);
        let prefix_rect = Rect::new(row_rect.x, row_rect.y, clipped_prefix, row_rect.h);
        let marker_x = row_rect.x.saturating_add(clipped_prefix);
        let marker_w = u16::from(marker_x < row_rect.right());
        let marker_rect = Rect::new(marker_x, row_rect.y, marker_w, row_rect.h);
        let content_x = marker_x
            .saturating_add(marker_w.saturating_add(1))
            .min(row_rect.right());
        let content_rect = Rect::new(
            content_x,
            row_rect.y,
            row_rect.right().saturating_sub(content_x),
            row_rect.h,
        );
        Some(TreeRowLayout {
            index,
            key: row.key,
            row_rect,
            hit_rect: row_rect,
            prefix_rect,
            prefix_width,
            marker_rect,
            content_rect,
        })
    }

    /// Layout geometry for every currently visible row in viewport order.
    pub fn visible_row_layouts(&self, layout: &TreeLayout) -> Vec<TreeRowLayout> {
        self.viewport_rows()
            .filter_map(|index| self.row_layout(layout, index))
            .collect()
    }

    /// Whole-row hit test: any `x` across the tree body width targets the row
    /// at `y`. Inside the body pane, vertical positions beyond the last row
    /// resolve to the nearest visible row; the scrollbar lane hits
    /// [`TreeHit::Scrollbar`].
    pub fn hit(&self, layout: &TreeLayout, x: u16, y: u16) -> Option<TreeHit> {
        if layout.area.is_empty() || !layout.area.contains(x, y) {
            return None;
        }
        if !layout.vbar.is_empty() && layout.vbar.contains(x, y) && self.scroll.can_scroll() {
            return Some(TreeHit::Scrollbar);
        }
        let index = self.hit_row(layout, x, y)?;
        self.rows.get(index).map(|row| TreeHit::Row {
            index,
            key: row.key,
        })
    }

    /// Whole-row hit test returning the flattened visible row index.
    pub fn hit_row(&self, layout: &TreeLayout, x: u16, y: u16) -> Option<usize> {
        if layout.body.is_empty()
            || !layout.body.contains(x, y)
            || self.rows.is_empty()
            || self.scroll.viewport() == 0
        {
            return None;
        }
        let range = self.scroll.visible_range();
        if range.is_empty() {
            return None;
        }
        let row_h = self.row_height.max(1);
        let rel = ((y - layout.body.y) / row_h) as usize;
        let index = range.start + rel;
        Some(index.min(range.end - 1))
    }

    /// Look up the visible row at a pane position.
    pub fn row_at(&self, layout: &TreeLayout, x: u16, y: u16) -> Option<(usize, &TreeRow)> {
        let index = self.hit_row(layout, x, y)?;
        self.rows.get(index).map(|row| (index, row))
    }

    /// Wheel handler: `ScrollUp` / `ScrollDown` scroll by [`TreeState::WHEEL_STEP`]
    /// rows (`3`). Returns `true` if the offset changed.
    pub fn handle_wheel(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseKind::ScrollUp => self.scroll.scroll_by(-Self::WHEEL_STEP),
            MouseKind::ScrollDown => self.scroll.scroll_by(Self::WHEEL_STEP),
            _ => false,
        }
    }

    /// Handle mouse events against `area` (layout is computed internally).
    ///
    /// Supports wheel scrolling (3 rows per notch anywhere in the pane),
    /// whole-row click/double-click/right-click, disclosure-marker toggling
    /// and vertical scrollbar click/drag. Active scrollbar drags continue even
    /// when the pointer leaves `area`; keep forwarding `Drag`/`Up` events while
    /// [`TreeState::is_scrollbar_dragging`] is `true`.
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> Option<TreeEvent> {
        let layout = self.layout(area);

        if let Some(grab) = self.scrollbar_drag {
            match event.kind {
                MouseKind::Drag(MouseButton::Left) => {
                    return self
                        .apply_scrollbar_drag(&layout, event.fy(), grab)
                        .then_some(TreeEvent::Scrolled);
                }
                MouseKind::Up(MouseButton::Left) => {
                    self.scrollbar_drag = None;
                    return None;
                }
                _ => {}
            }
        }

        if !layout.area.contains(event.x, event.y) {
            return None;
        }
        match event.kind {
            MouseKind::ScrollUp | MouseKind::ScrollDown => {
                self.handle_wheel(event).then_some(TreeEvent::Scrolled)
            }
            MouseKind::Down(MouseButton::Left) => match self.hit(&layout, event.x, event.y)? {
                TreeHit::Scrollbar => self
                    .begin_scrollbar_drag(&layout, event.fy())
                    .then_some(TreeEvent::Scrolled),
                TreeHit::Row { index, key } => {
                    let row_layout = self.row_layout(&layout, index)?;
                    let on_marker = row_layout.marker_rect.w > 0
                        && row_layout.marker_rect.contains(event.x, event.y);
                    let expandable = self.rows.get(index).is_some_and(|row| row.has_children);
                    if on_marker && expandable {
                        self.select_key(key);
                        let was_expanded = self.is_expanded(key);
                        if self.set_expanded(key, !was_expanded) {
                            Some(if was_expanded {
                                TreeEvent::Collapsed { key }
                            } else {
                                TreeEvent::Expanded { key }
                            })
                        } else {
                            None
                        }
                    } else {
                        self.select_key(key);
                        if event.clicks >= 2 {
                            Some(TreeEvent::Activate { key })
                        } else {
                            Some(TreeEvent::Select { key })
                        }
                    }
                }
            },
            MouseKind::Down(MouseButton::Right) => {
                let TreeHit::Row { key, .. } = self.hit(&layout, event.x, event.y)? else {
                    return None;
                };
                self.select_key(key);
                Some(TreeEvent::ContextMenu { key })
            }
            _ => None,
        }
    }

    /// Handle keyboard navigation for a focused tree. Call
    /// [`TreeState::layout`] first so the viewport height is known.
    ///
    /// Supports `Up/Down`, `PageUp/PageDown`, `Home/End` (selection with
    /// ensure-visible), `Left/Right` (collapse/expand or parent/first-child
    /// navigation), `Enter` (activate), `Space` (toggle expandable), and `Esc`
    /// (cancel drag/scrollbar drag, emits [`TreeEvent::Cancel`]).
    pub fn handle_key(&mut self, key: Key) -> Option<TreeEvent> {
        match key {
            Key::Esc => {
                self.cancel_drag();
                self.scrollbar_drag = None;
                Some(TreeEvent::Cancel)
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End => {
                self.handle_nav_key(key)
            }
            Key::Left => {
                let index = self.selected_index()?;
                let row = self.rows.get(index)?;
                let row_key = row.key;
                let row_parent = row.parent;
                let row_has_children = row.has_children;
                let row_expanded = row.expanded;
                if row_has_children && row_expanded {
                    if self.set_expanded(row_key, false) {
                        Some(TreeEvent::Collapsed { key: row_key })
                    } else {
                        None
                    }
                } else if let Some(parent) = row_parent {
                    let changed = self.select_key(parent);
                    let _ = changed;
                    Some(TreeEvent::Select { key: parent })
                } else {
                    None
                }
            }
            Key::Right => {
                let index = self.selected_index()?;
                let row = self.rows.get(index)?;
                let row_key = row.key;
                let row_depth = row.depth;
                let row_has_children = row.has_children;
                let row_expanded = row.expanded;
                if row_has_children && !row_expanded {
                    if self.set_expanded(row_key, true) {
                        Some(TreeEvent::Expanded { key: row_key })
                    } else {
                        None
                    }
                } else if row_has_children && row_expanded {
                    let child_key = self
                        .rows
                        .get(index + 1)
                        .filter(|child| child.depth > row_depth)
                        .map(|child| child.key)?;
                    self.select_index(index + 1);
                    Some(TreeEvent::Select { key: child_key })
                } else {
                    None
                }
            }
            Key::Enter => {
                if self.selected.is_none() {
                    if self.rows.is_empty() {
                        return None;
                    }
                    self.select_index(0);
                }
                self.selected.map(|key| TreeEvent::Activate { key })
            }
            Key::Char(' ') => {
                let index = self.selected_index()?;
                let row_key = self.rows.get(index)?.key;
                let was_expanded = self.is_expanded(row_key);
                if self.set_expanded(row_key, !was_expanded) {
                    Some(if was_expanded {
                        TreeEvent::Collapsed { key: row_key }
                    } else {
                        TreeEvent::Expanded { key: row_key }
                    })
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn handle_nav_key(&mut self, key: Key) -> Option<TreeEvent> {
        let len = self.rows.len();
        if len == 0 {
            return None;
        }
        let current = self.selected_index();
        let page = self.scroll.viewport().max(1) as usize;
        let next = match key {
            Key::Up => match current {
                Some(index) => index.saturating_sub(1),
                None => len - 1,
            },
            Key::Down => match current {
                Some(index) => (index + 1).min(len - 1),
                None => 0,
            },
            Key::PageUp => match current {
                Some(index) => index.saturating_sub(page),
                None => len - 1,
            },
            Key::PageDown => match current {
                Some(index) => (index.saturating_add(page)).min(len - 1),
                None => 0,
            },
            Key::Home => 0,
            Key::End => len - 1,
            _ => return None,
        };
        if current == Some(next) {
            return None;
        }
        self.select_index(next);
        Some(TreeEvent::Select {
            key: self.rows[next].key,
        })
    }

    /// Begin a drag from visible row `key`. Returns `false` if `key` is not
    /// currently visible.
    pub fn begin_drag(&mut self, key: TreeKey) -> bool {
        if self.row_index(key).is_none() {
            return false;
        }
        self.drag = Some(TreeDrag {
            source: key,
            target: None,
            valid: true,
        });
        true
    }

    /// Update drag hover for pointer `(x, y)` against `area`.
    ///
    /// The drop target is resolved with whole-row pane geometry and scrolls
    /// the viewport by one row when the pointer is near/over the top or bottom
    /// edge while auto-scrolling is possible. Returns the hovered target key.
    pub fn update_drag(&mut self, area: Rect, x: u16, y: u16) -> Option<TreeKey> {
        self.drag.as_ref()?;
        let mut layout = self.layout(area);
        let body = layout.body;
        if !body.is_empty() && x >= body.x && x < body.right() {
            let row_h = self.row_height.max(1);
            let scroll_delta = if body.h >= row_h.saturating_mul(2) {
                if y <= body.y {
                    Some(-1)
                } else if y >= body.bottom().saturating_sub(1) {
                    Some(1)
                } else {
                    None
                }
            } else if y < body.y {
                Some(-1)
            } else if y >= body.bottom() {
                Some(1)
            } else {
                None
            };
            if let Some(delta) = scroll_delta
                && self.scroll.scroll_by(delta)
            {
                layout = self.layout(area);
            }
        }
        let target = self
            .hit_row(&layout, x, y)
            .and_then(|index| self.rows.get(index).map(|row| row.key));
        if let Some(drag) = self.drag.as_mut() {
            drag.target = target;
        }
        target
    }

    /// Update drag hover and set the caller-determined validity flag in one
    /// call. Returns the hovered target key.
    pub fn update_drag_valid(
        &mut self,
        area: Rect,
        x: u16,
        y: u16,
        valid: bool,
    ) -> Option<TreeKey> {
        let target = self.update_drag(area, x, y);
        self.set_drag_valid(valid);
        target
    }

    /// Set whether the current drag hover target accepts a drop (affects
    /// drop-target styling). Returns `true` if a drag is active.
    pub fn set_drag_valid(&mut self, valid: bool) -> bool {
        if let Some(drag) = self.drag.as_mut() {
            drag.valid = valid;
            true
        } else {
            false
        }
    }

    /// Finish the active drag, clearing hover state and returning the drop
    /// descriptor with the last hovered target and validity flag.
    pub fn end_drag(&mut self) -> Option<TreeDrop> {
        let drag = self.drag.take()?;
        Some(TreeDrop {
            source: drag.source,
            target: drag.target,
            valid: drag.valid,
        })
    }

    /// Cancel the active tree drag without returning a drop. Returns `true`
    /// if a drag was active.
    pub fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// True while a tree drag is active.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// True while a scrollbar drag is active.
    pub fn is_scrollbar_dragging(&self) -> bool {
        self.scrollbar_drag.is_some()
    }

    /// Active drag state.
    pub const fn drag(&self) -> Option<TreeDrag> {
        self.drag
    }

    /// Current drag source key, if dragging.
    pub fn drag_source(&self) -> Option<TreeKey> {
        self.drag.map(|drag| drag.source)
    }

    /// Current drag hover/target key, if any.
    pub fn drag_target(&self) -> Option<TreeKey> {
        self.drag.and_then(|drag| drag.target)
    }

    /// Whether the current drag hover is marked valid.
    pub fn drag_valid(&self) -> bool {
        self.drag.is_some_and(|drag| drag.valid)
    }

    /// True if `key` is the current drag hover target.
    pub fn is_drop_target(&self, key: TreeKey) -> bool {
        self.drag.is_some_and(|drag| drag.target == Some(key))
    }

    /// Drop-target fill style for the current hover target, if any.
    pub fn drop_target_style(&self, style: &TreeStyle) -> Option<Style> {
        let drag = self.drag?;
        drag.target?;
        Some(if drag.valid {
            style.drop_valid_style
        } else {
            style.drop_invalid_style
        })
    }

    /// Drop-target outline rule for the current hover target, if any.
    pub fn drop_target_line(&self, style: &TreeStyle) -> Option<Line> {
        let drag = self.drag?;
        drag.target?;
        Some(if drag.valid {
            style.drop_valid_line
        } else {
            style.drop_invalid_line
        })
    }

    /// Effective row style for flattened row `index`, including selected,
    /// alternating stripe and drop-target emphasis (drop hover wins over
    /// selection, which wins over stripes).
    pub fn row_style_for(&self, index: usize, style: &TreeStyle) -> Style {
        let Some(row) = self.rows.get(index) else {
            return Style::DEFAULT;
        };
        if let Some(drag) = self.drag
            && drag.target == Some(row.key)
        {
            return if drag.valid {
                style.drop_valid_style
            } else {
                style.drop_invalid_style
            };
        }
        if self.selected == Some(row.key) {
            return style.selected_row_style;
        }
        if index % 2 == 1 {
            style.row_alt_style
        } else {
            style.row_style
        }
    }

    /// Effective row style for stable key `key`.
    pub fn row_style_for_key(&self, key: TreeKey, style: &TreeStyle) -> Style {
        match self.row_index(key) {
            Some(index) => self.row_style_for(index, style),
            None => Style::DEFAULT,
        }
    }

    /// Render full-pane row backgrounds for visible rows (row stripes,
    /// selection and valid/invalid drop hover). Call before drawing row
    /// content; `Style::DEFAULT` rows are skipped so the existing background
    /// shows through.
    pub fn render_rows(&self, view: &mut View<'_>, layout: &TreeLayout, style: &TreeStyle) {
        if layout.area.is_empty() || layout.body.is_empty() {
            return;
        }
        for index in self.viewport_rows() {
            let Some(row_rect) = self.row_rect(layout, index) else {
                continue;
            };
            let row_style = self.row_style_for(index, style);
            if row_style == Style::DEFAULT {
                continue;
            }
            let full_row = Rect::new(layout.area.x, row_rect.y, layout.area.w, row_rect.h);
            view.fill_style(full_row, row_style);
        }
    }

    /// Render box-drawing prefixes and expand/collapse disclosure markers for
    /// visible rows. Row labels/decorations are then drawn by the caller into
    /// [`TreeRowLayout::content_rect`].
    pub fn render_prefixes(&self, view: &mut View<'_>, layout: &TreeLayout, style: &TreeStyle) {
        for index in self.viewport_rows() {
            let Some(row) = self.rows.get(index) else {
                continue;
            };
            let Some(row_layout) = self.row_layout(layout, index) else {
                continue;
            };
            if !row.prefix.is_empty() && row_layout.prefix_rect.w > 0 {
                view.print_clipped(
                    row_layout.prefix_rect.x,
                    row_layout.prefix_rect.y,
                    row_layout.prefix_rect.w,
                    &row.prefix,
                    style.prefix_style,
                );
            }
            if row.has_children && row_layout.marker_rect.w > 0 {
                let marker = if row.expanded { '▾' } else { '▸' };
                let mut buf = [0u8; 4];
                view.print(
                    row_layout.marker_rect.x,
                    row_layout.marker_rect.y,
                    marker.encode_utf8(&mut buf),
                    style.marker_style,
                );
            }
        }
    }

    /// Draw the drop-target outline around the current drag hover row using
    /// the valid (accent) or invalid (error) thick rule from `style`.
    pub fn render_drop_outline(&self, view: &mut View<'_>, layout: &TreeLayout, style: &TreeStyle) {
        let Some(drag) = self.drag else {
            return;
        };
        let Some(target) = drag.target else {
            return;
        };
        let Some(index) = self.row_index(target) else {
            return;
        };
        let Some(rect) = self.row_rect(layout, index) else {
            return;
        };
        let line = if drag.valid {
            style.drop_valid_line
        } else {
            style.drop_invalid_line
        };
        view.outline(rect, line);
    }

    /// Draw the vertical pixel-vector scrollbar into `layout.vbar` when
    /// content overflows. [`TreeState::render_scrollbar_chars`] provides a
    /// character-cell variant.
    pub fn render_scrollbar(&self, view: &mut View<'_>, layout: &TreeLayout, style: &TreeStyle) {
        if !layout.vbar.is_empty() && self.scroll.can_scroll() {
            self.scroll
                .draw_scrollbar(view, layout.vbar, &style.scrollbar_style);
        }
    }

    /// Character fallback for [`TreeState::render_scrollbar`] (`│` track /
    /// `█` thumb).
    pub fn render_scrollbar_chars(
        &self,
        view: &mut View<'_>,
        layout: &TreeLayout,
        style: &TreeStyle,
    ) {
        if !layout.vbar.is_empty() && self.scroll.can_scroll() {
            self.scroll
                .draw_scrollbar_chars(view, layout.vbar, &style.scrollbar_style);
        }
    }

    /// Convenience render pass: backgrounds, prefixes/markers, drop outline
    /// and vector scrollbar. Draw application row content afterwards into
    /// [`TreeRowLayout::content_rect`] (or use the individual helpers for
    /// custom ordering).
    pub fn render(&self, view: &mut View<'_>, layout: &TreeLayout, style: &TreeStyle) {
        self.render_rows(view, layout, style);
        self.render_prefixes(view, layout, style);
        self.render_drop_outline(view, layout, style);
        self.render_scrollbar(view, layout, style);
    }

    fn scrollbar_grab(&self, layout: &TreeLayout, fy: f32) -> Option<f32> {
        if layout.vbar.is_empty() || layout.vbar.h == 0 || self.rows.is_empty() {
            return None;
        }
        let max_off = self.scroll.max_offset();
        if max_off == 0 {
            return None;
        }
        let lane = layout.vbar.h as f32;
        let pointer = ((fy - layout.vbar.y as f32) / lane).clamp(0.0, 1.0);
        let thumb_frac = (self.scroll.viewport() as f32 / self.rows.len() as f32).clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let current_start = if travel > 0.0 {
            (self.scroll.offset() as f32 / max_off as f32).clamp(0.0, 1.0) * travel
        } else {
            0.0
        };
        let grab = if pointer >= current_start && pointer <= current_start + thumb_frac {
            (pointer - current_start).clamp(0.0, thumb_frac)
        } else {
            thumb_frac * 0.5
        };
        Some(grab)
    }

    fn begin_scrollbar_drag(&mut self, layout: &TreeLayout, fy: f32) -> bool {
        let Some(grab) = self.scrollbar_grab(layout, fy) else {
            return false;
        };
        self.scrollbar_drag = Some(grab);
        self.apply_scrollbar_drag(layout, fy, grab)
    }

    fn apply_scrollbar_drag(&mut self, layout: &TreeLayout, fy: f32, grab: f32) -> bool {
        if layout.vbar.is_empty() || layout.vbar.h == 0 || self.rows.is_empty() {
            return false;
        }
        let max_off = self.scroll.max_offset();
        if max_off == 0 {
            return false;
        }
        let lane = layout.vbar.h as f32;
        let pointer = ((fy - layout.vbar.y as f32) / lane).clamp(0.0, 1.0);
        let thumb_frac = (self.scroll.viewport() as f32 / self.rows.len() as f32).clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let target = if travel > 0.0 {
            let start = (pointer - grab).clamp(0.0, travel);
            ((start / travel) * max_off as f32)
                .round()
                .clamp(0.0, max_off as f32) as usize
        } else {
            0
        };
        self.scroll.scroll_to(target)
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_forest(
    forest: &[TreeKey],
    by_key: &HashMap<TreeKey, usize>,
    unique: &[&TreeNode],
    children: &HashMap<TreeKey, Vec<TreeKey>>,
    expanded: &BTreeSet<TreeKey>,
    visited: &mut HashSet<TreeKey>,
    path_is_last: &mut Vec<bool>,
    rows: &mut Vec<TreeRow>,
) {
    for (root_i, &root_key) in forest.iter().enumerate() {
        if visited.contains(&root_key) {
            continue;
        }
        let root_is_last = root_i + 1 == forest.len();
        let root_children = if expanded.contains(&root_key) {
            children.get(&root_key).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut stack: Vec<(TreeKey, u16, Vec<TreeKey>, usize)> =
            vec![(root_key, 0, root_children, 0)];
        emit_row(
            root_key,
            0,
            root_is_last,
            path_is_last,
            by_key,
            unique,
            children,
            expanded,
            visited,
            rows,
        );
        while let Some(top) = stack.len().checked_sub(1) {
            let next_child = {
                let frame = &stack[top];
                if frame.3 >= frame.2.len() {
                    None
                } else {
                    let child_i = frame.3;
                    Some((frame.2[child_i], frame.1 + 1, child_i))
                }
            };
            if let Some((child_key, child_depth, child_i)) = next_child {
                stack[top].3 += 1;
                if visited.contains(&child_key) {
                    continue;
                }
                let total = stack[top].2.len();
                let child_is_last = child_i + 1 == total;
                path_is_last.push(child_is_last);
                let grand_children = if expanded.contains(&child_key) {
                    children.get(&child_key).cloned().unwrap_or_default()
                } else {
                    Vec::new()
                };
                emit_row(
                    child_key,
                    child_depth,
                    child_is_last,
                    path_is_last,
                    by_key,
                    unique,
                    children,
                    expanded,
                    visited,
                    rows,
                );
                stack.push((child_key, child_depth, grand_children, 0));
            } else {
                let popped_depth = stack.pop().map(|frame| frame.1).unwrap_or(0);
                if popped_depth >= 1 {
                    path_is_last.pop();
                }
            }
        }
        path_is_last.clear();
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_row(
    key: TreeKey,
    depth: u16,
    is_last: bool,
    path_is_last: &[bool],
    by_key: &HashMap<TreeKey, usize>,
    unique: &[&TreeNode],
    children: &HashMap<TreeKey, Vec<TreeKey>>,
    expanded: &BTreeSet<TreeKey>,
    visited: &mut HashSet<TreeKey>,
    rows: &mut Vec<TreeRow>,
) {
    if !visited.insert(key) {
        return;
    }
    let Some(&index) = by_key.get(&key) else {
        return;
    };
    let node = unique[index];
    let has_child_links = children.get(&key).is_some_and(|list| !list.is_empty());
    let has_children = node.has_children || has_child_links;
    let is_expanded = has_children && expanded.contains(&key);
    let prefix = if depth == 0 {
        String::new()
    } else {
        let ancestor_count = path_is_last.len().saturating_sub(1);
        let mut prefix = String::with_capacity(path_is_last.len() * TREE_PREFIX_STEP as usize);
        for &ancestor_last in &path_is_last[..ancestor_count] {
            prefix.push_str(if ancestor_last { "   " } else { "│  " });
        }
        prefix.push_str(if is_last { "└─ " } else { "├─ " });
        prefix
    };
    rows.push(TreeRow {
        key,
        parent: if depth == 0 { None } else { node.parent },
        depth,
        has_children,
        expanded: is_expanded,
        is_last,
        prefix,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MouseButton;
    use crate::buffer::Buffer;
    use crate::lines::LineWeight;
    use crate::style::Mods;
    use crate::vector::Fill;

    fn mouse(kind: MouseKind, x: u16, y: u16) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac: 0,
            y_frac: 0,
            kind,
            clicks: 1,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    fn sample_tree() -> TreeState {
        let mut tree = TreeState::new();
        tree.set_nodes(vec![
            TreeNode::new(1).has_children(true),
            TreeNode::child(2, 1).has_children(true),
            TreeNode::child(3, 1),
            TreeNode::child(4, 2),
            TreeNode::new(5).has_children(true),
            TreeNode::child(6, 5),
        ]);
        tree
    }

    fn wide_tree(count: u64) -> TreeState {
        let mut tree = TreeState::new();
        tree.set_nodes((1..=count).map(|key| {
            if key == 1 {
                TreeNode::new(1).has_children(count > 1)
            } else {
                TreeNode::child(key, 1)
            }
        }));
        tree.expand(1);
        tree
    }

    #[test]
    fn flattens_roots_nesting_prefixes_and_expands() {
        let mut tree = sample_tree();
        // All roots collapsed initially.
        assert_eq!(tree.rows().len(), 2);
        assert_eq!(tree.rows()[0].key, 1);
        assert_eq!(tree.rows()[0].depth, 0);
        assert!(tree.rows()[0].is_root());
        assert_eq!(tree.rows()[0].prefix, "");
        assert_eq!(tree.rows()[1].key, 5);
        assert_eq!(tree.rows()[1].prefix, "");
        assert_eq!(tree.rows()[0].disclosure(), Some('▸'));

        assert!(tree.expand(1));
        assert!(!tree.expand(1));
        let rows = tree.visible_rows();
        let keys: Vec<TreeKey> = rows.iter().map(|row| row.key).collect();
        assert_eq!(keys, vec![1, 2, 3, 5]);
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[1].parent, Some(1));
        assert_eq!(rows[1].prefix, "├─ ");
        assert!(!rows[1].is_last);
        assert_eq!(rows[2].prefix, "└─ ");
        assert!(rows[2].is_last);
        assert_eq!(rows[0].disclosure(), Some('▾'));
        assert_eq!(rows[1].disclosure(), Some('▸'));
        assert_eq!(rows[2].disclosure(), None);
        assert_eq!(rows[1].prefix_width(), TREE_PREFIX_STEP);

        // Expanding a middle child uses ancestor continuation guides.
        assert!(tree.expand(2));
        let rows = tree.visible_rows();
        let keys: Vec<TreeKey> = rows.iter().map(|row| row.key).collect();
        assert_eq!(keys, vec![1, 2, 4, 3, 5]);
        assert_eq!(rows[2].key, 4);
        assert_eq!(rows[2].depth, 2);
        assert_eq!(rows[2].prefix, "│  └─ ");
        assert_eq!(rows[2].prefix_width(), TREE_PREFIX_STEP * 2);

        // Last child's subtree indents with spaces instead of a vertical bar.
        assert!(tree.expand(5));
        assert!(!tree.has_children(3));
        let rows = tree.visible_rows();
        let keys: Vec<TreeKey> = rows.iter().map(|row| row.key).collect();
        assert_eq!(keys, vec![1, 2, 4, 3, 5, 6]);
        let six = rows.iter().find(|row| row.key == 6).unwrap();
        // Root 5 is the last root; its child is last among its siblings.
        assert_eq!(six.prefix, "└─ ");
        assert_eq!(six.parent, Some(5));

        // Collapsing hides the subtree and preserves the key/node data.
        assert!(tree.collapse(1));
        let keys: Vec<TreeKey> = tree.visible_rows().iter().map(|row| row.key).collect();
        assert_eq!(keys, vec![1, 5, 6]);
        assert!(!tree.is_expanded(1));
        assert!(tree.is_expanded(2));

        // Collapse all / expand all.
        assert!(tree.collapse_all());
        assert_eq!(tree.row_count(), 2);
        assert!(!tree.collapse_all());
        assert!(tree.expand_all());
        assert!(tree.is_expanded(1));
        assert!(tree.is_expanded(2));
        assert!(tree.is_expanded(5));
        assert!(!tree.is_expanded(3));
        assert_eq!(tree.row_count(), 6);
    }

    #[test]
    fn root_rows_has_children_lazy_and_invalid_links() {
        let mut tree = TreeState::new();
        tree.set_nodes(vec![
            // Lazy expandable root with no child nodes yet.
            TreeNode::new(10).has_children(true),
            // Child of a missing parent is treated as a root.
            TreeNode::child(11, 999),
            // Self-parent is broken into a root.
            TreeNode::new(12).parent(Some(12)),
            // Cycle 13 <-> 14 must still flatten exactly once each.
            TreeNode::new(13).parent(Some(14)),
            TreeNode::new(14).parent(Some(13)),
        ]);
        // Cycle 13 <-> 14 must still flatten exactly once each when expanded.
        assert!(tree.expand(13));
        assert_eq!(tree.node_count(), 5);
        assert!(tree.expand(10));
        assert!(tree.is_expanded(10));
        let rows = tree.visible_rows();
        // All nodes appear once; roots have no prefixes; cycle broken safely.
        let keys: Vec<TreeKey> = rows.iter().map(|row| row.key).collect();
        assert_eq!(keys.len(), 5);
        for key in [10, 11, 12, 13, 14] {
            assert!(keys.contains(&key));
        }
        assert_eq!(keys.iter().filter(|&&key| key == 13).count(), 1);
        assert_eq!(keys.iter().filter(|&&key| key == 14).count(), 1);
        let root13 = rows.iter().find(|row| row.key == 13).unwrap();
        let child14 = rows.iter().find(|row| row.key == 14).unwrap();
        assert_eq!(root13.depth, 0);
        assert_eq!(child14.depth, 1);
        assert_eq!(child14.parent, Some(13));
        let root10 = rows.iter().find(|row| row.key == 10).unwrap();
        assert!(root10.is_root());
        assert!(root10.has_children);
        assert!(root10.expanded);
        assert_eq!(root10.disclosure(), Some('▾'));
        let root11 = rows.iter().find(|row| row.key == 11).unwrap();
        assert_eq!(root11.parent, None);
        assert_eq!(root11.depth, 0);
        // Actual child links imply effective has_children even without a flag.
        let mut inferred = TreeState::new();
        inferred.set_nodes(vec![TreeNode::new(1), TreeNode::child(2, 1)]);
        assert!(inferred.has_children(1));
        assert!(inferred.expand(1));
        assert_eq!(inferred.row_count(), 2);
        assert!(inferred.collapse(1));
        assert_eq!(inferred.row_count(), 1);
    }

    #[test]
    fn selection_keyboard_navigation_and_hidden_fallback() {
        let mut tree = wide_tree(12);
        let area = Rect::new(0, 0, 30, 4);
        let layout = tree.layout(area);
        assert_eq!(layout.body.h, 4);
        assert!(!layout.vbar.is_empty());
        assert_eq!(tree.scroll.viewport(), 4);

        assert!(tree.select_key(1));
        assert!(!tree.select_key(1));
        assert!(!tree.select_key(999));
        assert_eq!(tree.selected_key(), Some(1));

        // Down/Up move through flattened visible rows and keep selection visible.
        assert_eq!(
            tree.handle_key(Key::Down),
            Some(TreeEvent::Select { key: 2 })
        );
        assert_eq!(tree.selected_key(), Some(2));
        for _ in 0..5 {
            let _ = tree.handle_key(Key::Down);
        }
        assert_eq!(tree.selected_key(), Some(7));
        assert_eq!(tree.scroll_offset(), 3);
        assert!(tree.viewport_rows().contains(&6));
        assert_eq!(tree.handle_key(Key::Up), Some(TreeEvent::Select { key: 6 }));
        assert_eq!(
            tree.handle_key(Key::PageDown),
            Some(TreeEvent::Select { key: 10 })
        );
        assert_eq!(
            tree.handle_key(Key::PageUp),
            Some(TreeEvent::Select { key: 6 })
        );
        assert_eq!(
            tree.handle_key(Key::End),
            Some(TreeEvent::Select { key: 12 })
        );
        assert_eq!(tree.viewport_rows().end, 12);
        assert_eq!(
            tree.handle_key(Key::Home),
            Some(TreeEvent::Select { key: 1 })
        );
        assert_eq!(tree.scroll_offset(), 0);
        // At the edges navigation returns None.
        assert_eq!(tree.handle_key(Key::Home), None);

        // Left on an expanded node collapses; collapsing an ancestor moves
        // hidden selection to the nearest visible ancestor.
        assert!(tree.select_key(4));
        assert_eq!(
            tree.handle_key(Key::Left),
            Some(TreeEvent::Select { key: 1 })
        );
        assert_eq!(tree.selected_key(), Some(1));
        assert_eq!(
            tree.handle_key(Key::Left),
            Some(TreeEvent::Collapsed { key: 1 })
        );
        assert_eq!(tree.selected_key(), Some(1));
        assert_eq!(tree.selected_index(), Some(0));
        assert_eq!(tree.row_count(), 1);

        // Right expands collapsed node; Space toggles it; Right again moves
        // to the first child.
        assert_eq!(
            tree.handle_key(Key::Right),
            Some(TreeEvent::Expanded { key: 1 })
        );
        assert_eq!(
            tree.handle_key(Key::Char(' ')),
            Some(TreeEvent::Collapsed { key: 1 })
        );
        assert_eq!(
            tree.handle_key(Key::Char(' ')),
            Some(TreeEvent::Expanded { key: 1 })
        );
        assert_eq!(
            tree.handle_key(Key::Right),
            Some(TreeEvent::Select { key: 2 })
        );
        assert_eq!(tree.selected_key(), Some(2));
        assert_eq!(
            tree.handle_key(Key::Enter),
            Some(TreeEvent::Activate { key: 2 })
        );

        // Narrow tree (single root leaf): Left/Right do nothing.
        let mut leaf = TreeState::new();
        leaf.set_nodes(vec![TreeNode::new(7)]);
        let _ = leaf.layout(area);
        leaf.select_key(7);
        assert_eq!(leaf.handle_key(Key::Left), None);
        assert_eq!(leaf.handle_key(Key::Right), None);
        assert_eq!(leaf.handle_key(Key::Char(' ')), None);
    }

    #[test]
    fn selection_falls_back_when_collapsing_parent_of_selected_descendant() {
        let mut tree = sample_tree();
        tree.expand(1);
        tree.expand(2);
        let _ = tree.layout(Rect::new(0, 0, 20, 4));
        assert!(tree.select_key(4));
        assert_eq!(tree.selected_key(), Some(4));
        // Collapse via API (equivalent to clicking/expanding ancestor).
        assert!(tree.collapse(2));
        assert_eq!(tree.selected_key(), Some(2));
        assert!(!tree.is_expanded(2));
        assert!(tree.collapse(1));
        assert_eq!(tree.selected_key(), Some(1));
        // Removing selected node clears selection.
        tree.set_nodes(vec![TreeNode::new(99)]);
        assert_eq!(tree.selected_key(), None);
        assert_eq!(tree.row_count(), 1);
    }

    #[test]
    fn whole_row_hit_testing_across_pane_width_and_nearest_rows() {
        let mut tree = wide_tree(6);
        let area = Rect::new(3, 2, 20, 5);
        let layout = tree.layout(area);
        assert_eq!(layout.body, Rect::new(3, 2, 19, 5));
        assert_eq!(layout.vbar, Rect::new(22, 2, 1, 5));
        // Any x across the full body width hits row 0.
        for x in layout.body.x..layout.body.right() {
            assert_eq!(
                tree.hit(&layout, x, layout.body.y),
                Some(TreeHit::Row { index: 0, key: 1 }),
                "missing whole-row hit at x={x}"
            );
        }
        assert_eq!(tree.hit_row(&layout, 21, 2), Some(0));
        // Scrollbar lane hits Scrollbar; outside area hits nothing.
        assert_eq!(tree.hit(&layout, 22, 2), Some(TreeHit::Scrollbar));
        assert_eq!(tree.hit(&layout, 23, 2), None);
        assert_eq!(tree.hit(&layout, 3, 1), None);

        // Fewer rows than the body: blank space below still maps to the nearest
        // (last) visible row, both at its x and across the pane.
        let mut short = TreeState::new();
        short.set_nodes(vec![TreeNode::new(1), TreeNode::new(2)]);
        let short_layout = short.layout(Rect::new(0, 0, 12, 5));
        assert_eq!(
            short.hit(&short_layout, 11, 0),
            Some(TreeHit::Row { index: 0, key: 1 })
        );
        assert_eq!(
            short.hit(&short_layout, 0, 4),
            Some(TreeHit::Row { index: 1, key: 2 })
        );
        assert_eq!(
            short.hit(&short_layout, 11, 4),
            Some(TreeHit::Row { index: 1, key: 2 })
        );
        assert_eq!(short.hit(&short_layout, 0, 5), None);
    }

    #[test]
    fn multi_line_rows_hit_gaps_and_layout_rects() {
        let mut tree = wide_tree(5);
        tree.set_row_height(2);
        let area = Rect::new(0, 0, 20, 6);
        let layout = tree.layout(area);
        assert_eq!(tree.scroll.viewport(), 3);
        // Both display lines of a two-line row hit that row.
        assert_eq!(
            tree.hit(&layout, 18, 0),
            Some(TreeHit::Row { index: 0, key: 1 })
        );
        assert_eq!(
            tree.hit(&layout, 18, 1),
            Some(TreeHit::Row { index: 0, key: 1 })
        );
        assert_eq!(
            tree.hit(&layout, 6, 2),
            Some(TreeHit::Row { index: 1, key: 2 })
        );
        assert_eq!(
            tree.hit(&layout, 6, 3),
            Some(TreeHit::Row { index: 1, key: 2 })
        );
        let row_layout = tree.row_layout(&layout, 1).unwrap();
        assert_eq!(row_layout.row_rect, Rect::new(0, 2, 19, 2));
        assert_eq!(row_layout.hit_rect, row_layout.row_rect);
    }

    #[test]
    fn row_layout_prefix_marker_and_content_geometry() {
        let mut tree = sample_tree();
        tree.expand(1);
        tree.expand(2);
        let layout = tree.layout(Rect::new(5, 1, 24, 6));
        let root = tree.row_layout(&layout, 0).unwrap();
        assert_eq!(root.key, 1);
        assert_eq!(root.prefix_width, 0);
        assert_eq!(root.prefix_rect.w, 0);
        assert_eq!(root.marker_rect, Rect::new(5, 1, 1, 1));
        assert_eq!(root.content_rect, Rect::new(7, 1, 22, 1));
        assert_eq!(root.hit_rect, Rect::new(5, 1, 24, 1));

        let child = tree.row_layout(&layout, 1).unwrap();
        assert_eq!(child.key, 2);
        assert_eq!(child.prefix_width, 3);
        assert_eq!(child.prefix_rect, Rect::new(5, 2, 3, 1));
        assert_eq!(child.marker_rect, Rect::new(8, 2, 1, 1));
        assert_eq!(child.content_rect, Rect::new(10, 2, 19, 1));
        assert_eq!(child.disclosure_rect(), child.marker_rect);
        assert_eq!(child.right_rect(4), Rect::new(25, 2, 4, 1));
        assert_eq!(child.right_rect(99), Rect::new(10, 2, 19, 1));

        let grandchild = tree.row_layout(&layout, 2).unwrap();
        assert_eq!(grandchild.key, 4);
        assert_eq!(grandchild.prefix_width, 6);
        assert_eq!(grandchild.prefix_rect, Rect::new(5, 3, 6, 1));
        assert_eq!(grandchild.marker_rect, Rect::new(11, 3, 1, 1));
        assert_eq!(grandchild.content_rect, Rect::new(13, 3, 16, 1));

        let layouts = tree.visible_row_layouts(&layout);
        assert_eq!(layouts.len(), tree.visible_row_layouts(&layout).len());
        assert_eq!(layouts[0].key, 1);
        // Rows outside the viewport have no layout.
        let tiny = tree.layout(Rect::new(0, 0, 10, 2));
        assert!(tree.row_layout(&tiny, 2).is_none());
        // Narrow pane clips marker/content gracefully.
        let narrow = tree.layout(Rect::new(0, 0, 5, 4));
        let clipped = tree.row_layout(&narrow, 1).unwrap();
        assert_eq!(clipped.prefix_rect.w, 3);
        assert_eq!(clipped.marker_rect.w, 1);
        assert_eq!(clipped.content_rect.w, 0);
    }

    #[test]
    fn wheel_scroll_and_mouse_selection_marker_right_click() {
        let mut tree = wide_tree(20);
        let area = Rect::new(0, 0, 24, 5);
        let layout = tree.layout(area);
        let wheel_down = mouse(MouseKind::ScrollDown, 2, 2);
        assert_eq!(
            tree.handle_mouse(area, wheel_down),
            Some(TreeEvent::Scrolled)
        );
        assert_eq!(tree.scroll_offset(), 3);
        let wheel_up = mouse(MouseKind::ScrollUp, 2, 2);
        assert_eq!(tree.handle_mouse(area, wheel_up), Some(TreeEvent::Scrolled));
        assert_eq!(tree.scroll_offset(), 0);
        // Wheel outside pane is ignored.
        let outside = mouse(MouseKind::ScrollDown, 30, 2);
        assert_eq!(tree.handle_mouse(area, outside), None);

        // Click anywhere across the wide row selects it.
        let click_far_right = mouse(MouseKind::Down(MouseButton::Left), 22, 2);
        assert_eq!(
            tree.handle_mouse(area, click_far_right),
            Some(TreeEvent::Select { key: 3 })
        );
        assert_eq!(tree.selected_key(), Some(3));
        // Double click activates.
        let mut double = click_far_right;
        double.clicks = 2;
        assert_eq!(
            tree.handle_mouse(area, double),
            Some(TreeEvent::Activate { key: 3 })
        );
        // Right click selects and requests context menu.
        let right = mouse(MouseKind::Down(MouseButton::Right), 5, 1);
        assert_eq!(
            tree.handle_mouse(area, right),
            Some(TreeEvent::ContextMenu { key: 2 })
        );
        assert_eq!(tree.selected_key(), Some(2));

        // Clicking the disclosure marker expands/collapses the row.
        let _ = layout;
        // Collapse root first via marker click; root row 0 has marker at x=0.
        let marker = mouse(MouseKind::Down(MouseButton::Left), 0, 0);
        assert_eq!(
            tree.handle_mouse(area, marker),
            Some(TreeEvent::Collapsed { key: 1 })
        );
        assert_eq!(tree.row_count(), 1);
        assert_eq!(
            tree.handle_mouse(area, marker),
            Some(TreeEvent::Expanded { key: 1 })
        );
        assert!(tree.is_expanded(1));

        // Scrollbar click/drag changes offset and continues outside area.
        let layout = tree.layout(area);
        let bar_press = mouse(
            MouseKind::Down(MouseButton::Left),
            layout.vbar.x,
            layout.vbar.bottom() - 1,
        );
        let _ = tree.handle_mouse(area, bar_press);
        assert!(tree.is_scrollbar_dragging());
        assert!(tree.scroll_offset() > 0);
        let drag = mouse(MouseKind::Drag(MouseButton::Left), 0, 0);
        assert_eq!(tree.handle_mouse(area, drag), Some(TreeEvent::Scrolled));
        assert_eq!(tree.scroll_offset(), 0);
        let up = mouse(MouseKind::Up(MouseButton::Left), 0, 0);
        assert_eq!(tree.handle_mouse(area, up), None);
        assert!(!tree.is_scrollbar_dragging());

        assert_eq!(tree.handle_key(Key::Esc), Some(TreeEvent::Cancel));
    }

    #[test]
    fn drag_drop_hover_geometry_validity_and_auto_scroll() {
        let mut tree = wide_tree(20);
        let area = Rect::new(0, 0, 20, 4);
        assert!(!tree.is_dragging());
        assert!(!tree.begin_drag(999));
        assert!(tree.begin_drag(1));
        assert!(tree.is_dragging());
        assert_eq!(tree.drag_source(), Some(1));

        // Hover across full pane width targets the row.
        let target = tree.update_drag(area, 18, 2);
        assert_eq!(target, Some(3));
        assert_eq!(tree.drag_target(), Some(3));
        assert!(tree.is_drop_target(3));
        assert!(tree.drag_valid());
        // Invalid hover switches helper style/line and row_style_for.
        assert!(tree.set_drag_valid(false));
        let style = TreeStyle::default();
        assert_eq!(
            tree.drop_target_style(&style),
            Some(style.drop_invalid_style)
        );
        assert_eq!(tree.drop_target_line(&style), Some(style.drop_invalid_line));
        assert_eq!(tree.row_style_for(2, &style), style.drop_invalid_style);

        // Valid hover wins over selection and uses valid helper style.
        tree.set_drag_valid(true);
        tree.select_key(1);
        assert_eq!(tree.drop_target_style(&style), Some(style.drop_valid_style));
        assert_eq!(tree.drop_target_line(&style), Some(style.drop_valid_line));
        assert_eq!(tree.row_style_for(2, &style), style.drop_valid_style);
        assert_eq!(tree.row_style_for(0, &style), style.selected_row_style);

        // Auto-scroll near bottom edge while dragging; top edge scrolls back.
        let before = tree.scroll_offset();
        let bottom_edge = Rect::new(0, 0, 20, 4);
        let _ = tree.update_drag(bottom_edge, 5, 3);
        assert!(tree.scroll_offset() > before);
        for _ in 0..20 {
            let _ = tree.update_drag(bottom_edge, 5, 3);
        }
        let max_off = tree.scroll().max_offset();
        assert_eq!(tree.scroll_offset(), max_off);
        let _ = tree.update_drag(bottom_edge, 5, 0);
        assert!(tree.scroll_offset() < max_off);

        // Hover target tracks the geometrically scrolled row.
        let layout = tree.layout(area);
        let offset = tree.scroll_offset();
        let expected_key = tree.rows()[offset + 1].key;
        let target = tree.update_drag(area, 18, 1);
        assert_eq!(target, Some(expected_key));

        // End returns descriptor and clears state; cancel discards.
        let drop = tree.end_drag().unwrap();
        assert_eq!(drop.source, 1);
        assert_eq!(drop.target, Some(expected_key));
        assert!(drop.valid);
        assert!(!tree.is_dragging());
        assert!(tree.end_drag().is_none());
        assert!(tree.begin_drag(1));
        let _ = tree.update_drag(area, 3, 1);
        assert!(tree.cancel_drag());
        assert!(!tree.cancel_drag());
        assert!(!tree.is_dragging());
        assert_eq!(tree.update_drag(area, 3, 1), None);
        let _ = layout;
    }

    #[test]
    fn rendering_rows_prefixes_drop_outline_and_scrollbars() {
        let mut tree = sample_tree();
        tree.expand(1);
        tree.expand(2);
        let area = Rect::new(0, 0, 24, 5);
        let layout = tree.layout(area);
        let mut buf = Buffer::new(24, 5);

        let style = TreeStyle {
            row_style: Style::new().fg(Color::rgb(1, 2, 3)),
            row_alt_style: Style::new().fg(Color::rgb(4, 5, 6)),
            selected_row_style: Style::new()
                .fg(Color::rgb(7, 8, 9))
                .bg(Color::rgb(10, 11, 12))
                .reversed(),
            prefix_style: Style::new().fg(Color::rgb(20, 30, 40)),
            marker_style: Style::new().fg(Color::rgb(50, 60, 70)).bold(),
            drop_valid_style: Style::new()
                .fg(Color::rgb(80, 90, 100))
                .bg(Color::rgb(110, 120, 130))
                .bold()
                .underline(),
            drop_valid_line: Line::thick(Color::rgb(200, 100, 50)),
            drop_invalid_style: Style::new()
                .fg(Color::rgb(140, 150, 160))
                .bg(Color::rgb(170, 180, 190)),
            drop_invalid_line: Line::thick(Color::rgb(220, 40, 40)),
            scrollbar_style: ScrollbarStyle::new(
                Fill::new(Color::rgb(90, 90, 90)),
                Fill::new(Color::rgb(200, 200, 200)),
            ),
        };
        tree.select_key(2);
        {
            let mut view = buf.view();
            tree.render_rows(&mut view, &layout, &style);
            tree.render_prefixes(&mut view, &layout, &style);
            for row_layout in tree.visible_row_layouts(&layout) {
                view.print(
                    row_layout.content_rect.x,
                    row_layout.content_rect.y,
                    &format!("K{}", row_layout.key),
                    Style::new(),
                );
            }
        }
        // Row 1 (index 1) selected style applied; odd stripe on unstyled row.
        assert_eq!(buf.cell(0, 1).style.bg, Color::rgb(10, 11, 12));
        assert_eq!(buf.cell(23, 1).style.bg, Color::rgb(10, 11, 12));
        // Alternate row 2 uses row_style, row 3 uses row_alt_style.
        assert_eq!(buf.cell(0, 2).style.fg, Color::rgb(20, 30, 40));
        assert_eq!(buf.cell(23, 2).style.fg, Color::rgb(1, 2, 3));
        assert_eq!(buf.cell(23, 3).style.fg, Color::rgb(4, 5, 6));
        // Prefix and markers rendered in owned columns.
        let row1: String = (0..8).map(|x| buf.cell(x, 1).ch).collect();
        assert_eq!(
            row1.chars().take(4).collect::<String>(),
            "├─ ▾",
            "row1: {row1:?}"
        );
        let row2: String = (0..10).map(|x| buf.cell(x, 2).ch).collect();
        assert_eq!(
            row2.chars().take(5).collect::<String>(),
            "│  └─",
            "row2: {row2:?}"
        );
        let row0: String = (0..8).map(|x| buf.cell(x, 0).ch).collect();
        assert!(row0.starts_with("▾ K1"), "row0: {row0:?}");
        // Marker style applied (bold), prefix style applied.
        assert!(buf.cell(0, 0).style.mods.contains(Mods::BOLD));
        assert_eq!(buf.cell(0, 1).style.fg, Color::rgb(20, 30, 40));

        // Drop hover valid outline uses thick accent line and drop fill.
        assert!(tree.begin_drag(1));
        let _ = tree.update_drag(area, 23, 2);
        tree.set_drag_valid(true);
        let mut drop_buf = Buffer::new(24, 5);
        {
            let mut view = drop_buf.view();
            tree.render(&mut view, &layout, &style);
        }
        // Row index 2 (key 4) is hover target.
        assert_eq!(drop_buf.cell(0, 2).style.bg, Color::rgb(110, 120, 130));
        assert!(drop_buf.cell(23, 2).style.mods.contains(Mods::UNDERLINE));
        assert_eq!(
            drop_buf.horizontal_rule(0, 2),
            Some(Line::thick(Color::rgb(200, 100, 50)))
        );
        assert_eq!(
            drop_buf.vertical_rule(24, 2),
            Some(Line::thick(Color::rgb(200, 100, 50)))
        );
        // Invalid hover uses error outline + invalid fill.
        tree.set_drag_valid(false);
        let mut invalid_buf = Buffer::new(24, 5);
        {
            let mut view = invalid_buf.view();
            tree.render_drop_outline(&mut view, &layout, &style);
        }
        assert_eq!(
            invalid_buf.horizontal_rule(0, 2),
            Some(Line::thick(Color::rgb(220, 40, 40)))
        );
        assert_eq!(
            invalid_buf.horizontal_rule(0, 2).unwrap().weight,
            LineWeight::Thick
        );

        // Overflowing tree renders a vector scrollbar (and char fallback).
        let mut big = wide_tree(30);
        let big_area = Rect::new(0, 0, 16, 4);
        let big_layout = big.layout(big_area);
        assert!(!big_layout.vbar.is_empty());
        let mut sbuf = Buffer::new(16, 4);
        {
            let mut view = sbuf.view();
            big.render_scrollbar(&mut view, &big_layout, &style);
        }
        assert!(!sbuf.vectors().is_empty());
        {
            let mut view = sbuf.view();
            big.render_scrollbar_chars(&mut view, &big_layout, &style);
        }
        let thumb_or_track = sbuf.cell(big_layout.vbar.x, big_layout.vbar.y).ch;
        assert!(thumb_or_track == '│' || thumb_or_track == '█');

        // Override test for default style row priorities: selected row wins
        // over alt stripes.
        let default_style = TreeStyle::default();
        let mut plain = wide_tree(4);
        let plain_layout = plain.layout(Rect::new(0, 0, 12, 4));
        assert_eq!(
            plain.row_style_for(1, &default_style),
            default_style.row_alt_style
        );
        plain.select_index(1);
        assert_eq!(
            plain.row_style_for(1, &default_style),
            default_style.selected_row_style
        );
        let _ = plain_layout;
    }
}
