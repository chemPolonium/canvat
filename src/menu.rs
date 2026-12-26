//! Menus, menu bars and command palette primitives.
//!
//! [`MenuItem`] / [`MenuState`] drive both top menu bar dropdowns and
//! right-click context menus; [`MenuState::handle_mouse`] owns native-style
//! press/drag/release selection (highlight on press/drag, activate on release
//! over an enabled item, dismiss on release outside, including captures that
//! began on the trigger outside the menu); [`MenuBarState`] tracks the top bar's
//! active title; [`CommandPaletteState`] combines a query [`TextInputState`]
//! with a filtered command list. Popups are positioned with
//! [`MenuState::layout`] and drawn inside overlay layers.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, MenuItem, MenuState, PopupPlacement, PopupStyle, Rect};
//!
//! let mut menu = MenuState::new(vec![
//!     MenuItem::action("Open"),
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

    /// Add a right-aligned shortcut / hint.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        if let Self::Action { hint: h, .. } = &mut self {
            *h = Some(hint.into());
        }
        self
    }

    /// Mark this action as disabled.
    pub fn disabled(mut self) -> Self {
        if let Self::Action { disabled, .. } = &mut self {
            *disabled = true;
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

    /// Label of an action or section item (`None` for separators).
    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Action { label, .. } | Self::Section { label } => Some(label),
            Self::Separator => None,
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

    /// True for danger items.
    pub const fn is_danger(&self) -> bool {
        matches!(self, Self::Action { danger: true, .. })
    }
}

/// Result of a key or mouse interaction with [`MenuState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Nothing changed / not handled.
    Ignored,
    /// Highlight or scroll changed; keep the menu open.
    Changed,
    /// Requested close via `Esc` or a left-button release outside the menu
    /// (already closed in state).
    Close,
    /// Action at this item index was activated (menu closed in state).
    Activate(usize),
}

/// State for a dropdown/popup/context menu (single-level).
///
/// The menu items and keyboard/mouse behavior are shared by top menu bar
/// dropdowns and right-click context menus. Pair it with
/// [`LayerStack`](crate::LayerStack) (popup policy closes on outside click,
/// `Esc`, resize and blur).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuState {
    items: Vec<MenuItem>,
    highlighted: Option<usize>,
    scroll: ScrollState,
    open: bool,
    pressed: bool,
}

impl Default for MenuState {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl MenuState {
    /// Create a closed menu with `items`.
    pub fn new(items: Vec<MenuItem>) -> Self {
        let mut state = Self {
            items,
            highlighted: None,
            scroll: ScrollState::new(),
            open: false,
            pressed: false,
        };
        state.scroll.set_len(state.items.len());
        state
    }

    /// Replace the items (resets highlight/scroll if closed).
    pub fn set_items(&mut self, items: Vec<MenuItem>) {
        self.items = items;
        self.scroll.set_len(self.items.len());
        if self.open {
            let valid = self
                .highlighted
                .filter(|&i| i < self.items.len() && self.items[i].is_action_enabled());
            self.highlighted = valid.or_else(|| self.first_enabled());
        } else {
            self.highlighted = None;
            self.pressed = false;
        }
        self.scroll.set_len(self.items.len());
    }

    /// Menu items.
    pub fn items(&self) -> &[MenuItem] {
        &self.items
    }

    /// Number of item rows (actions, sections and separators).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Number of enabled selectable actions. Sections, separators and
    /// disabled actions are not counted.
    pub fn selectable_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.is_action_enabled())
            .count()
    }

    /// True if there are no items.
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

    /// Highlighted item index.
    pub const fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }

    /// First visible item index.
    pub const fn scroll_offset(&self) -> usize {
        self.scroll.offset()
    }

    fn first_enabled(&self) -> Option<usize> {
        self.items.iter().position(|item| item.is_action_enabled())
    }

    fn last_enabled(&self) -> Option<usize> {
        self.items.iter().rposition(|item| item.is_action_enabled())
    }

    /// Open the menu, highlighting the first enabled action.
    pub fn open(&mut self) -> bool {
        if self.open {
            return false;
        }
        self.open = true;
        self.pressed = false;
        self.scroll.scroll_to(0);
        self.highlighted = self.first_enabled();
        if let Some(i) = self.highlighted {
            self.scroll.ensure_visible(i);
        }
        true
    }

    /// Close the menu.
    pub fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.pressed = false;
        self.highlighted = None;
        self.scroll.scroll_to(0);
        true
    }

    /// Toggle the menu open state.
    pub fn toggle_open(&mut self) -> bool {
        if self.open { self.close() } else { self.open() }
    }

    /// Clear the current highlight without closing the menu. Returns `true`
    /// if an item was highlighted. Useful after opening a menu via
    /// [`MenuState::open`] when the host wants no initial highlight (for
    /// example top-menu-bar hover switching); the next `Key::Down` starts at
    /// the first enabled action.
    pub fn clear_highlight(&mut self) -> bool {
        let had = self.highlighted.is_some();
        self.highlighted = None;
        had
    }

    fn move_highlight(&mut self, delta: i32) -> bool {
        let n = self.items.len();
        if n == 0 {
            return false;
        }
        let mut idx = match self.highlighted {
            Some(i) => i as i32,
            None if delta >= 0 => -1,
            None => n as i32,
        };
        for _ in 0..n {
            idx = (idx + delta).rem_euclid(n as i32);
            let p = idx as usize;
            if self.items[p].is_action_enabled() {
                let changed = self.highlighted != Some(p);
                self.highlighted = Some(p);
                self.scroll.ensure_visible(p);
                return changed;
            }
        }
        false
    }

    fn move_highlight_saturating(&mut self, delta: i32) -> bool {
        let n = self.items.len();
        if n == 0 {
            return false;
        }
        let target = self
            .highlighted
            .map(|i| i as i32 + delta)
            .unwrap_or(if delta >= 0 { 0 } else { n as i32 - 1 })
            .clamp(0, n as i32 - 1) as usize;
        let iter: Box<dyn Iterator<Item = usize>> = if delta >= 0 {
            Box::new(target..n)
        } else {
            Box::new((0..=target).rev())
        };
        for i in iter {
            if self.items[i].is_action_enabled() {
                let changed = self.highlighted != Some(i);
                self.highlighted = Some(i);
                self.scroll.ensure_visible(i);
                return changed;
            }
        }
        false
    }

    fn typeahead(&mut self, ch: char) -> bool {
        if !ch.is_alphanumeric() {
            return false;
        }
        let needle = ch.to_lowercase().next().unwrap_or(ch);
        let start = self.highlighted.map(|i| i + 1).unwrap_or(0);
        let n = self.items.len();
        for step in 0..n {
            let i = (start + step) % n;
            if let MenuItem::Action {
                label,
                disabled: false,
                ..
            } = &self.items[i]
                && label.to_lowercase().starts_with(needle)
            {
                let changed = self.highlighted != Some(i);
                self.highlighted = Some(i);
                self.scroll.ensure_visible(i);
                return changed;
            }
        }
        false
    }

    /// Handle a key while the menu is open.
    pub fn handle_key(&mut self, key: Key) -> MenuOutcome {
        if !self.open {
            return MenuOutcome::Ignored;
        }
        match key {
            Key::Esc => {
                self.close();
                MenuOutcome::Close
            }
            Key::Up => {
                if self.move_highlight(-1) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Down => {
                if self.move_highlight(1) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Home => {
                let next = self.first_enabled();
                if let Some(next) = next
                    && self.highlighted != Some(next)
                {
                    self.highlighted = Some(next);
                    self.scroll.ensure_visible(next);
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::End => {
                let next = self.last_enabled();
                if let Some(next) = next
                    && self.highlighted != Some(next)
                {
                    self.highlighted = Some(next);
                    self.scroll.ensure_visible(next);
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::PageUp => {
                let step = self.scroll.viewport().max(1) as i32;
                if self.move_highlight_saturating(-step) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::PageDown => {
                let step = self.scroll.viewport().max(1) as i32;
                if self.move_highlight_saturating(step) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Enter | Key::Char(' ') => {
                if let Some(i) = self.highlighted
                    && i < self.items.len()
                    && self.items[i].is_action_enabled()
                {
                    self.close();
                    MenuOutcome::Activate(i)
                } else {
                    MenuOutcome::Ignored
                }
            }
            Key::Char(ch) => {
                if self.typeahead(ch) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            _ => MenuOutcome::Ignored,
        }
    }

    fn row_at(&self, rect: Rect, x: u16, y: u16) -> Option<usize> {
        if !rect.contains(x, y) {
            return None;
        }
        let row = (y - rect.y) as usize;
        let idx = self.scroll.offset() + row;
        (idx < self.items.len()).then_some(idx)
    }

    /// Handle a mouse event directed at the open menu using native-style
    /// press/drag/release selection.
    ///
    /// Hosts should forward every event inside `rect`, and should also forward
    /// left-button `Drag` / `Up` events while the menu is open even when the
    /// pointer leaves `rect` (for example capture the press that opened the
    /// menu from a trigger button and keep forwarding the same gesture). The
    /// gesture works even if no `Down(Left)` was delivered inside the menu,
    /// such as when the press began on the trigger that opened it.
    ///
    /// Semantics:
    /// * `Down(Left)` inside arms the press and highlights an enabled action
    ///   without activating.
    /// * `Move` / `Drag(Left)` over an enabled action highlights it; moving or
    ///   dragging outside clears the highlight (returns [`MenuOutcome::Changed`]
    ///   when the highlight changed).
    /// * `Up(Left)` over an enabled action closes the menu and returns
    ///   [`MenuOutcome::Activate`] for that item (a plain `Down` + `Up` click
    ///   still activates once).
    /// * `Up(Left)` outside the menu rect closes the menu and returns
    ///   [`MenuOutcome::Close`] without activating; releasing inside a
    ///   non-selectable row does not activate and keeps the menu open.
    /// * Wheel scrolling works inside `rect` as before.
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> MenuOutcome {
        if !self.open {
            return MenuOutcome::Ignored;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::ScrollUp if inside => {
                if self.scroll.scroll_by(-1) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            MouseKind::ScrollDown if inside => {
                if self.scroll.scroll_by(1) {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            MouseKind::Move | MouseKind::Drag(MouseButton::Left) => {
                if matches!(event.kind, MouseKind::Drag(MouseButton::Left)) {
                    self.pressed = true;
                }
                if inside {
                    let Some(idx) = self.row_at(rect, event.x, event.y) else {
                        return MenuOutcome::Ignored;
                    };
                    if self.items[idx].is_action_enabled() && self.highlighted != Some(idx) {
                        self.highlighted = Some(idx);
                        MenuOutcome::Changed
                    } else {
                        MenuOutcome::Ignored
                    }
                } else if self.highlighted.take().is_some() {
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            MouseKind::Down(MouseButton::Left) if inside => {
                self.pressed = true;
                let Some(idx) = self.row_at(rect, event.x, event.y) else {
                    return MenuOutcome::Ignored;
                };
                if self.items[idx].is_action_enabled() && self.highlighted != Some(idx) {
                    self.highlighted = Some(idx);
                    MenuOutcome::Changed
                } else {
                    MenuOutcome::Ignored
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                self.pressed = false;
                if !inside {
                    self.close();
                    return MenuOutcome::Close;
                }
                let Some(idx) = self.row_at(rect, event.x, event.y) else {
                    return MenuOutcome::Ignored;
                };
                if self.items[idx].is_action_enabled() {
                    self.highlighted = Some(idx);
                    self.close();
                    MenuOutcome::Activate(idx)
                } else {
                    MenuOutcome::Ignored
                }
            }
            _ => MenuOutcome::Ignored,
        }
    }

    /// Compute the menu rectangle inside `bounds`, updating scroll viewport.
    pub fn layout(
        &mut self,
        anchor: Rect,
        bounds: Rect,
        max_width: u16,
        max_rows: u16,
        placement: PopupPlacement,
        gap: u16,
    ) -> Rect {
        let mut width = 12u16;
        for item in &self.items {
            match item {
                MenuItem::Action { label, hint, .. } => {
                    let mut w = text_width(label).saturating_add(4);
                    if let Some(h) = hint {
                        w = w.saturating_add(text_width(h)).saturating_add(2);
                    }
                    width = width.max(w);
                }
                MenuItem::Section { label } => {
                    width = width.max(text_width(label).saturating_add(4));
                }
                MenuItem::Separator => {
                    width = width.max(4);
                }
            }
        }
        let w = width.min(max_width.max(1)).min(bounds.w.max(1)).max(1);
        let rows = self
            .items
            .len()
            .max(1)
            .min(max_rows.max(1) as usize)
            .min(bounds.h.max(1) as usize) as u16;
        let rect = place_overlay(anchor, (w, rows), bounds, placement, gap);
        self.scroll.set_len(self.items.len());
        self.scroll.set_viewport(rect.h);
        if let Some(i) = self.highlighted {
            self.scroll.ensure_visible(i);
        }
        rect
    }

    /// Render the open menu inside `rect`.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &PopupStyle) {
        if rect.is_empty() {
            return;
        }
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', style.background);
        field.outline(field.rect(), style.border);
        if self.items.is_empty() {
            field.print(1, 0, "(empty)", style.muted);
            return;
        }
        for row in 0..rect.h {
            let pos = self.scroll.offset() + row as usize;
            let Some(item) = self.items.get(pos) else {
                break;
            };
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
                    let highlighted = !*disabled && self.highlighted == Some(pos);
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
            }
        }
    }
}

/// Outcome of a [`DropdownButton`] mouse or keyboard interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownOutcome {
    /// Event was not relevant to the dropdown (closed and outside the trigger,
    /// non-left mouse buttons, or unchanged highlight outside the popup).
    Ignored,
    /// Menu opened by pressing the trigger (or keyboard open key).
    Open,
    /// Highlight/scroll changed, or the trigger press was released on the
    /// trigger while keeping the menu open.
    Changed,
    /// Menu item at this index was activated (menu closed in state).
    Activate(usize),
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

    /// Highlighted menu item index while open.
    pub const fn highlighted(&self) -> Option<usize> {
        self.menu.highlighted()
    }

    /// First visible menu item index.
    pub const fn scroll_offset(&self) -> usize {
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
            MenuOutcome::Activate(index) => DropdownOutcome::Activate(index),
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
    ///   explicit drag. Releasing over any enabled visible popup item
    ///   ([`DropdownOutcome::Activate`]`(index)`) — including an item in a
    ///   clamped popup that overlaps the trigger rectangle, even after
    ///   dragging away and back — activates it. Releasing outside the popup
    ///   after dragging cancels ([`DropdownOutcome::Close`]), including over
    ///   the trigger area not covered by the popup.
    /// * A second `Down(Left)` on the trigger while open toggles it closed
    ///   only when the point is outside the visible popup (a visible popup hit
    ///   takes precedence even if the popup overlaps the trigger rectangle);
    ///   `Down(Left)` outside the popup/trigger also closes; releases outside
    ///   close without activation.
    /// * While open, menu clicks/drags/releases/wheel are delegated to
    ///   [`MenuState::handle_mouse`]; right/middle clicks are ignored so
    ///   context menus are unaffected.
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
        let in_popup = self.popup_rect.contains(event.x, event.y);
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
    /// `Enter` / `Space` / `Esc`). While closed, `Down`, `Enter` or `Space`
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
        assert_eq!(menu.handle_key(Key::Enter), MenuOutcome::Activate(3));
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
        assert_eq!(click, MenuOutcome::Activate(0));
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
            MenuOutcome::Activate(3)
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
            MenuOutcome::Activate(0)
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
            MenuOutcome::Activate(3)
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
            MenuOutcome::Activate(3)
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
            MenuOutcome::Activate(0)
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
            DropdownOutcome::Activate(0)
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
            DropdownOutcome::Activate(3)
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
            DropdownOutcome::Activate(0)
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
            DropdownOutcome::Activate(2)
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
            DropdownOutcome::Activate(5)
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
            DropdownOutcome::Activate(2)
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
            DropdownOutcome::Activate(2)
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
            DropdownOutcome::Activate(5)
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
        assert_eq!(returned.handle_mouse(release), DropdownOutcome::Activate(5));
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
