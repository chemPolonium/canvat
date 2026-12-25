//! Higher-level controls and popup primitives: searchable selects,
//! multi-select checklists, menus, menu bars and command palettes.
//!
//! All of these are lightweight state + render helpers designed to sit on top
//! of [`LayerStack`](crate::LayerStack) and [`PopupStyle`]; the application
//! still owns layout and focus routing.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, PopupPlacement, Rect, SelectState, Theme};
//!
//! let theme = Theme::roxy();
//! let mut select = SelectState::new(["Graphic", "Panel"]);
//! select.set_focused(true);
//! assert!(select.open());
//!
//! let field = Rect::new(0, 0, 18, 1);
//! let bounds = Rect::new(0, 0, 24, 8);
//! let popup = select.popup_layout(field, bounds, 6, PopupPlacement::Below, 0);
//!
//! let mut buf = Buffer::new(24, 8);
//! let mut view = buf.view();
//! select.render_field(&mut view, field, "Choose…", &theme.control);
//! select.render_popup(&mut view, popup.rect, &theme.popup);
//! assert!(select.is_open());
//! ```

use crate::app::{Key, MouseEvent, MouseKind};
use crate::buffer::{View, text_width};
use crate::color::Color;
use crate::lines::Line;
use crate::overlay::{PopupPlacement, place_overlay};
use crate::rect::Rect;
use crate::style::Style;
use crate::widgets::{ControlStyle, ScrollState};

/// Visual style shared by dropdown, checklist and menu popups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupStyle {
    /// Popup background fill.
    pub background: Style,
    /// Boundary rule around the popup.
    pub border: Line,
    /// Normal item text.
    pub text: Style,
    /// Mouse-hovered item.
    pub hover: Style,
    /// Keyboard-highlighted / active item.
    pub selected: Style,
    /// Disabled item.
    pub disabled: Style,
    /// Muted hints, placeholders and separators.
    pub muted: Style,
    /// Group section/heading rows in menus (non-selectable).
    pub section: Style,
    /// Horizontal separator row rule in menus.
    pub separator: Style,
    /// Destructive/danger item.
    pub danger: Style,
}

impl Default for PopupStyle {
    fn default() -> Self {
        Self {
            background: Style::DEFAULT,
            border: Line::thin(Color::Reset),
            text: Style::new(),
            hover: Style::new().reversed(),
            selected: Style::new().reversed().bold(),
            disabled: Style::new().dim(),
            muted: Style::new().dim(),
            section: Style::new().bold().underline(),
            separator: Style::new().dim(),
            danger: Style::new().fg(Color::rgb(235, 92, 92)).bold(),
        }
    }
}

/// Geometry of a dropdown/checklist popup computed by
/// [`SelectState::popup_layout`] / [`MultiSelectState::popup_layout`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectPopupLayout {
    /// Full popup rectangle (use as the overlay layer rect).
    pub rect: Rect,
    /// Optional filter/search row at the top of the popup.
    pub search: Option<Rect>,
    /// Option rows area below the search row.
    pub list: Rect,
    /// Number of option rows visible in `list`.
    pub rows: u16,
}

fn rebuild_matches(options: &[String], filter: &str, out: &mut Vec<usize>) {
    out.clear();
    let needle = filter.trim().to_lowercase();
    for (i, option) in options.iter().enumerate() {
        if needle.is_empty() || option.to_lowercase().contains(&needle) {
            out.push(i);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_popup_layout(
    anchor: Rect,
    bounds: Rect,
    max_rows: u16,
    placement: PopupPlacement,
    gap: u16,
    searchable: bool,
    content_width: u16,
    filtered_len: usize,
) -> SelectPopupLayout {
    if bounds.is_empty() {
        return SelectPopupLayout::default();
    }
    let width = content_width.max(anchor.w).max(10).min(bounds.w).max(1);
    let search_h = if searchable && bounds.h > 1 { 1 } else { 0 };
    let available_rows = bounds.h.saturating_sub(search_h);
    let rows = if available_rows == 0 {
        0
    } else {
        filtered_len
            .max(1)
            .min(max_rows.max(1) as usize)
            .min(available_rows as usize) as u16
    };
    let height = search_h.saturating_add(rows).min(bounds.h);
    let rect = place_overlay(anchor, (width, height), bounds, placement, gap);
    let search = (search_h > 0 && rect.h > 0).then(|| Rect::new(rect.x, rect.y, rect.w, 1));
    let list_y = rect.y.saturating_add(search_h);
    let list_h = rect.h.saturating_sub(search_h);
    let list = Rect::new(rect.x, list_y, rect.w, list_h);
    SelectPopupLayout {
        rect,
        search,
        list,
        rows: list_h,
    }
}

fn options_width(options: &[String]) -> u16 {
    options
        .iter()
        .map(|o| text_width(o).saturating_add(6))
        .max()
        .unwrap_or(10)
}

fn popup_row_fill_style(row_style: Style, popup_style: &PopupStyle) -> Style {
    if row_style.bg.is_reset() {
        Style {
            bg: popup_style.background.bg,
            ..row_style
        }
    } else {
        row_style
    }
}

fn filtered_pos(matches: &[usize], selected: Option<usize>) -> usize {
    selected
        .and_then(|s| matches.iter().position(|&i| i == s))
        .unwrap_or(0)
}

/// State for a searchable single-select dropdown.
///
/// Closed: `Enter`/`Space`/`Down` opens the popup. Open: typing filters,
/// `Up`/`Down`/`Home`/`End`/`PageUp`/`PageDown` highlight, `Enter` commits and
/// closes, `Esc` closes. The application places the popup with
/// [`SelectState::popup_layout`] and an overlay layer, renders the field with
/// [`SelectState::render_field`] and the popup with
/// [`SelectState::render_popup`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectState {
    options: Vec<String>,
    selected: Option<usize>,
    filter: String,
    filtered: Vec<usize>,
    highlight: usize,
    scroll: ScrollState,
    open: bool,
    searchable: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl SelectState {
    /// Create a closed select with `options` and no selection.
    pub fn new<I, S>(options: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let options: Vec<String> = options.into_iter().map(Into::into).collect();
        let filtered: Vec<usize> = (0..options.len()).collect();
        let mut state = Self {
            options,
            selected: None,
            filter: String::new(),
            filtered,
            highlight: 0,
            scroll: ScrollState::new(),
            open: false,
            searchable: true,
            hovered: false,
            pressed: false,
            focused: false,
            enabled: true,
        };
        state.scroll.set_len(state.filtered.len());
        state
    }

    /// Replace the options (keeps the selected option index only if valid).
    pub fn set_options<I, S>(&mut self, options: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.options = options.into_iter().map(Into::into).collect();
        if self.selected.is_some_and(|i| i >= self.options.len()) {
            self.selected = None;
        }
        self.rebuild();
    }

    fn rebuild(&mut self) {
        rebuild_matches(&self.options, &self.filter, &mut self.filtered);
        self.scroll.set_len(self.filtered.len());
        self.highlight = self.highlight.min(self.filtered.len().saturating_sub(1));
        self.scroll.ensure_visible(self.highlight);
    }

    /// Options.
    pub fn options(&self) -> &[String] {
        &self.options
    }

    /// Number of options.
    pub fn len(&self) -> usize {
        self.options.len()
    }

    /// True if there are no options.
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }

    /// Selected option index in the original options, if any.
    pub const fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Text of the selected option.
    pub fn selected_text(&self) -> Option<&str> {
        self.selected
            .and_then(|i| self.options.get(i))
            .map(String::as_str)
    }

    /// Select option `index` (`None` clears). Returns `true` if it changed.
    pub fn set_selected(&mut self, index: Option<usize>) -> bool {
        let next = index.filter(|&i| i < self.options.len());
        let changed = next != self.selected;
        self.selected = next;
        changed
    }

    /// Whether the popup is open.
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Whether typing filters the option list while open.
    pub const fn is_searchable(&self) -> bool {
        self.searchable
    }

    /// Enable or disable filter-as-you-type.
    pub fn set_searchable(&mut self, searchable: bool) {
        self.searchable = searchable;
        if !searchable && !self.filter.is_empty() {
            self.filter.clear();
            self.rebuild();
        }
    }

    /// Current filter text.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Replace the filter text. Returns `true` if it changed.
    pub fn set_filter(&mut self, filter: impl Into<String>) -> bool {
        let next = filter.into();
        if next == self.filter {
            return false;
        }
        self.filter = next;
        self.highlight = 0;
        self.scroll.scroll_to(0);
        self.rebuild();
        true
    }

    /// Filtered option indices in display order.
    pub fn filtered(&self) -> &[usize] {
        &self.filtered
    }

    /// Currently highlighted position within [`SelectState::filtered`].
    pub const fn highlight(&self) -> usize {
        self.highlight
    }

    /// Currently highlighted option index in the original options.
    pub fn highlighted_option(&self) -> Option<usize> {
        self.filtered.get(self.highlight).copied()
    }

    /// First visible filtered position.
    pub const fn scroll_offset(&self) -> usize {
        self.scroll.offset()
    }

    /// Whether the field is hovered.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the field is pressed.
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether the field has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Whether the select accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the select (closes the popup when disabled).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.open = false;
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Open the popup (clears the current filter).
    pub fn open(&mut self) -> bool {
        if !self.enabled || self.open {
            return false;
        }
        self.open = true;
        self.filter.clear();
        self.filtered = (0..self.options.len()).collect();
        self.scroll.set_len(self.filtered.len());
        self.scroll.scroll_to(0);
        self.highlight = filtered_pos(&self.filtered, self.selected);
        self.scroll.ensure_visible(self.highlight);
        true
    }

    /// Close the popup (keeps the selection).
    pub fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.pressed = false;
        self.filter.clear();
        self.filtered = (0..self.options.len()).collect();
        self.scroll.set_len(self.filtered.len());
        self.scroll.scroll_to(0);
        self.highlight = filtered_pos(&self.filtered, self.selected);
        true
    }

    /// Toggle the popup. Returns `true` if the open state changed.
    pub fn toggle_open(&mut self) -> bool {
        if self.open { self.close() } else { self.open() }
    }

    fn move_highlight(&mut self, delta: i32) -> bool {
        if self.filtered.is_empty() {
            return false;
        }
        let max = self.filtered.len() - 1;
        let next = (self.highlight as i64 + delta as i64).clamp(0, max as i64) as usize;
        let changed = next != self.highlight;
        self.highlight = next;
        self.scroll.ensure_visible(next);
        changed
    }

    /// Handle a key when the select is focused. Returns `true` if state
    /// changed (opened, closed, committed, filtered or highlight moved).
    pub fn handle_key(&mut self, key: Key) -> bool {
        if !self.enabled {
            return false;
        }
        if !self.open {
            return match key {
                Key::Enter | Key::Char(' ') | Key::Down => self.open(),
                _ => false,
            };
        }
        match key {
            Key::Esc => self.close(),
            Key::Enter => {
                if let Some(option) = self.highlighted_option() {
                    self.selected = Some(option);
                }
                self.close();
                true
            }
            Key::Up => self.move_highlight(-1),
            Key::Down => self.move_highlight(1),
            Key::Home => self.move_highlight(i32::MIN / 2),
            Key::End => self.move_highlight(i32::MAX / 2),
            Key::PageUp => {
                let step = self.scroll.viewport().max(1) as i32;
                self.move_highlight(-step)
            }
            Key::PageDown => {
                let step = self.scroll.viewport().max(1) as i32;
                self.move_highlight(step)
            }
            Key::Backspace if self.searchable && !self.filter.is_empty() => {
                self.filter.pop();
                self.highlight = 0;
                self.scroll.scroll_to(0);
                self.rebuild();
                true
            }
            Key::Char(ch) if self.searchable && ch >= ' ' && ch != '\x7f' => {
                self.filter.push(ch);
                self.highlight = 0;
                self.scroll.scroll_to(0);
                self.rebuild();
                true
            }
            _ => false,
        }
    }

    /// Update field hover/pressed state from a mouse event. Returns `true`
    /// when the popup is opened by a left click.
    pub fn handle_mouse_field(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = false;
            self.pressed = false;
            return false;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(_) => {
                self.hovered = inside;
                false
            }
            MouseKind::Down(crate::app::MouseButton::Left) => {
                self.hovered = inside;
                if inside {
                    self.pressed = true;
                    return self.open();
                }
                false
            }
            MouseKind::Up(crate::app::MouseButton::Left) => {
                self.pressed = false;
                self.hovered = inside;
                false
            }
            _ => false,
        }
    }

    /// Handle a mouse event routed to the open popup list. Hover highlights
    /// rows; a left click commits the option and closes.
    pub fn handle_mouse_popup(&mut self, layout: &SelectPopupLayout, event: MouseEvent) -> bool {
        if !self.enabled || !self.open || self.filtered.is_empty() {
            return false;
        }
        if !layout.list.contains(event.x, event.y) {
            return false;
        }
        let row = (event.y - layout.list.y) as usize;
        let pos = self.scroll.offset() + row;
        if pos >= self.filtered.len() {
            return false;
        }
        match event.kind {
            MouseKind::Move => {
                let changed = pos != self.highlight;
                self.highlight = pos;
                changed
            }
            MouseKind::Down(crate::app::MouseButton::Left) => {
                self.highlight = pos;
                self.selected = Some(self.filtered[pos]);
                self.close();
                true
            }
            _ => false,
        }
    }

    /// Compute popup geometry inside `bounds`, updating scroll viewport.
    pub fn popup_layout(
        &mut self,
        anchor: Rect,
        bounds: Rect,
        max_rows: u16,
        placement: PopupPlacement,
        gap: u16,
    ) -> SelectPopupLayout {
        let layout = compute_popup_layout(
            anchor,
            bounds,
            max_rows,
            placement,
            gap,
            self.searchable,
            options_width(&self.options),
            self.filtered.len(),
        );
        self.scroll.set_len(self.filtered.len());
        self.scroll.set_viewport(layout.rows);
        self.scroll.ensure_visible(self.highlight);
        layout
    }

    /// Render the closed/open field: selected text (or `placeholder`), an
    /// open/close indicator and the state style.
    pub fn render_field(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        placeholder: &str,
        style: &ControlStyle,
    ) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(
            self.enabled,
            self.hovered,
            self.pressed || self.open,
            self.focused,
        );
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', effective);
        let w = field.width();
        if w == 0 {
            return;
        }
        let arrow_w = if w >= 3 { 2 } else { 0 };
        let text_w = w.saturating_sub(arrow_w + 1);
        let label = self.selected_text().unwrap_or(placeholder);
        let text_style = if self.selected.is_some() {
            effective
        } else {
            // Placeholder keeps the disabled foreground/modifiers but must
            // stay on the field's effective background (normal/hover/active/
            // focused/disabled), not `style.disabled.bg`.
            Style {
                bg: effective.bg,
                ..style.disabled
            }
        };
        if text_w > 0 {
            field.print_clipped(1, 0, text_w, label, text_style);
        }
        if arrow_w > 0 {
            let arrow = if self.open { "^" } else { "v" };
            field.print(w - 2, 0, arrow, effective);
        }
    }

    /// Render the open popup as a bordered panel with an optional search row
    /// and the visible filtered options.
    ///
    /// Every option row first fills its full popup width with the row style's
    /// background (falling back to the popup background when the row style's
    /// background is `Color::Reset`), then draws the marker/label, so selected
    /// and hover highlights span the entire row including trailing spaces.
    pub fn render_popup(&self, view: &mut View<'_>, rect: Rect, style: &PopupStyle) {
        if rect.is_empty() {
            return;
        }
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', style.background);
        field.outline(field.rect(), style.border);
        let search_h = u16::from(self.searchable && rect.h > 0);
        if search_h > 0 {
            field.print(1, 0, "> ", style.muted);
            field.print_clipped(3, 0, rect.w.saturating_sub(4), &self.filter, style.text);
        }
        if self.filtered.is_empty() {
            if rect.h > search_h {
                field.print(1, search_h, "(no matches)", style.muted);
            }
            return;
        }
        let rows = rect.h.saturating_sub(search_h);
        for row in 0..rows {
            let y = search_h + row;
            let pos = self.scroll.offset() + row as usize;
            let Some(&option) = self.filtered.get(pos) else {
                break;
            };
            let row_style = if pos == self.highlight {
                style.selected
            } else if self.selected == Some(option) {
                style.hover
            } else {
                style.text
            };
            // Fill the complete row with the row background before drawing
            // text/markers so selected/hover highlighting spans the full
            // popup width (including trailing blank cells).
            field.fill_char(
                Rect::new(0, y, rect.w, 1),
                ' ',
                popup_row_fill_style(row_style, style),
            );
            let marker = if self.selected == Some(option) {
                "* "
            } else {
                "  "
            };
            let text = format!(" {marker}{}", self.options[option]);
            field.print_clipped(0, y, rect.w, &text, row_style);
        }
    }
}

/// State for a searchable multi-select checklist.
///
/// The closed field shows a summary (`placeholder`, `"all_label"` or
/// `"N / total"`). Open: typing filters, `Up`/`Down`/`Home`/`End`/`PageUp`/
/// `PageDown` highlight, `Space`/`Enter` toggles the highlighted option,
/// `Esc` closes; mouse hover/click toggles rows while keeping the popup open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiSelectState {
    options: Vec<String>,
    checked: Vec<bool>,
    filter: String,
    filtered: Vec<usize>,
    highlight: usize,
    scroll: ScrollState,
    open: bool,
    searchable: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl MultiSelectState {
    /// Create a closed multi-select with no checked options.
    pub fn new<I, S>(options: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let options: Vec<String> = options.into_iter().map(Into::into).collect();
        let filtered: Vec<usize> = (0..options.len()).collect();
        let checked = vec![false; options.len()];
        let mut state = Self {
            options,
            checked,
            filter: String::new(),
            filtered,
            highlight: 0,
            scroll: ScrollState::new(),
            open: false,
            searchable: true,
            hovered: false,
            pressed: false,
            focused: false,
            enabled: true,
        };
        state.scroll.set_len(state.filtered.len());
        state
    }

    /// Replace options and reset checked flags.
    pub fn set_options<I, S>(&mut self, options: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.options = options.into_iter().map(Into::into).collect();
        self.checked = vec![false; self.options.len()];
        self.rebuild();
    }

    fn rebuild(&mut self) {
        rebuild_matches(&self.options, &self.filter, &mut self.filtered);
        self.scroll.set_len(self.filtered.len());
        self.highlight = self.highlight.min(self.filtered.len().saturating_sub(1));
        self.scroll.ensure_visible(self.highlight);
    }

    /// Options.
    pub fn options(&self) -> &[String] {
        &self.options
    }

    /// Number of options.
    pub fn len(&self) -> usize {
        self.options.len()
    }

    /// True if there are no options.
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }

    /// Whether the option at `index` is checked.
    pub fn is_checked(&self, index: usize) -> bool {
        self.checked.get(index).copied().unwrap_or(false)
    }

    /// Check or uncheck option `index`. Returns `true` if it changed.
    pub fn set_checked(&mut self, index: usize, checked: bool) -> bool {
        let Some(slot) = self.checked.get_mut(index) else {
            return false;
        };
        let changed = *slot != checked;
        *slot = checked;
        changed
    }

    /// Toggle option `index`. Returns `true` if it changed.
    pub fn toggle(&mut self, index: usize) -> bool {
        let Some(slot) = self.checked.get_mut(index) else {
            return false;
        };
        *slot = !*slot;
        true
    }

    /// Uncheck every option.
    pub fn clear_checked(&mut self) {
        self.checked.fill(false);
    }

    /// Number of checked options.
    pub fn checked_count(&self) -> usize {
        self.checked.iter().filter(|&&c| c).count()
    }

    /// Indices of checked options in option order.
    pub fn checked_indices(&self) -> Vec<usize> {
        self.checked
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| c.then_some(i))
            .collect()
    }

    /// Summary text: `empty` when none are checked, `all` when every option is
    /// checked, otherwise `"N / total"`.
    pub fn summary(&self, empty: &str, all: &str) -> String {
        let count = self.checked_count();
        if count == 0 {
            empty.to_string()
        } else if count == self.options.len() && !self.options.is_empty() {
            all.to_string()
        } else {
            format!("{count} / {}", self.options.len())
        }
    }

    /// Whether the popup is open.
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Whether typing filters the option list while open.
    pub const fn is_searchable(&self) -> bool {
        self.searchable
    }

    /// Enable or disable filter-as-you-type.
    pub fn set_searchable(&mut self, searchable: bool) {
        self.searchable = searchable;
        if !searchable && !self.filter.is_empty() {
            self.filter.clear();
            self.rebuild();
        }
    }

    /// Current filter text.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Replace the filter text. Returns `true` if it changed.
    pub fn set_filter(&mut self, filter: impl Into<String>) -> bool {
        let next = filter.into();
        if next == self.filter {
            return false;
        }
        self.filter = next;
        self.highlight = 0;
        self.scroll.scroll_to(0);
        self.rebuild();
        true
    }

    /// Filtered option indices in display order.
    pub fn filtered(&self) -> &[usize] {
        &self.filtered
    }

    /// Highlighted position within [`MultiSelectState::filtered`].
    pub const fn highlight(&self) -> usize {
        self.highlight
    }

    /// Currently highlighted option index.
    pub fn highlighted_option(&self) -> Option<usize> {
        self.filtered.get(self.highlight).copied()
    }

    /// First visible filtered position.
    pub const fn scroll_offset(&self) -> usize {
        self.scroll.offset()
    }

    /// Whether the field is hovered.
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the field is pressed.
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether the field has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Whether the control accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the control.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.open = false;
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Open the popup (clears the filter).
    pub fn open(&mut self) -> bool {
        if !self.enabled || self.open {
            return false;
        }
        self.open = true;
        self.filter.clear();
        self.filtered = (0..self.options.len()).collect();
        self.highlight = 0;
        self.scroll.set_len(self.filtered.len());
        self.scroll.scroll_to(0);
        true
    }

    /// Close the popup.
    pub fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.pressed = false;
        self.filter.clear();
        self.filtered = (0..self.options.len()).collect();
        self.highlight = 0;
        self.scroll.set_len(self.filtered.len());
        self.scroll.scroll_to(0);
        true
    }

    /// Toggle the popup.
    pub fn toggle_open(&mut self) -> bool {
        if self.open { self.close() } else { self.open() }
    }

    fn move_highlight(&mut self, delta: i32) -> bool {
        if self.filtered.is_empty() {
            return false;
        }
        let max = self.filtered.len() - 1;
        let next = (self.highlight as i64 + delta as i64).clamp(0, max as i64) as usize;
        let changed = next != self.highlight;
        self.highlight = next;
        self.scroll.ensure_visible(next);
        changed
    }

    /// Handle a key when the multi-select is focused. Returns `true` if state
    /// changed.
    pub fn handle_key(&mut self, key: Key) -> bool {
        if !self.enabled {
            return false;
        }
        if !self.open {
            return match key {
                Key::Enter | Key::Char(' ') | Key::Down => self.open(),
                _ => false,
            };
        }
        match key {
            Key::Esc => self.close(),
            Key::Up => self.move_highlight(-1),
            Key::Down => self.move_highlight(1),
            Key::Home => self.move_highlight(i32::MIN / 2),
            Key::End => self.move_highlight(i32::MAX / 2),
            Key::PageUp => {
                let step = self.scroll.viewport().max(1) as i32;
                self.move_highlight(-step)
            }
            Key::PageDown => {
                let step = self.scroll.viewport().max(1) as i32;
                self.move_highlight(step)
            }
            Key::Enter => {
                if let Some(option) = self.highlighted_option() {
                    self.toggle(option)
                } else {
                    false
                }
            }
            Key::Char(' ') if !self.searchable || self.filter.is_empty() => {
                if let Some(option) = self.highlighted_option() {
                    self.toggle(option)
                } else {
                    false
                }
            }
            Key::Backspace if self.searchable && !self.filter.is_empty() => {
                self.filter.pop();
                self.highlight = 0;
                self.scroll.scroll_to(0);
                self.rebuild();
                true
            }
            Key::Char(ch) if self.searchable && ch >= ' ' && ch != '\x7f' => {
                self.filter.push(ch);
                self.highlight = 0;
                self.scroll.scroll_to(0);
                self.rebuild();
                true
            }
            _ => false,
        }
    }

    /// Update field hover/pressed state from a mouse event. Returns `true`
    /// when the popup is opened by a left click.
    pub fn handle_mouse_field(&mut self, rect: Rect, event: MouseEvent) -> bool {
        if !self.enabled {
            self.hovered = false;
            self.pressed = false;
            return false;
        }
        let inside = rect.contains(event.x, event.y);
        match event.kind {
            MouseKind::Move | MouseKind::Drag(_) => {
                self.hovered = inside;
                false
            }
            MouseKind::Down(crate::app::MouseButton::Left) => {
                self.hovered = inside;
                if inside {
                    self.pressed = true;
                    return self.open();
                }
                false
            }
            MouseKind::Up(crate::app::MouseButton::Left) => {
                self.pressed = false;
                self.hovered = inside;
                false
            }
            _ => false,
        }
    }

    /// Handle a mouse event routed to the open popup checklist. Hover updates
    /// the highlight; a left click toggles the row (popup remains open).
    pub fn handle_mouse_popup(&mut self, layout: &SelectPopupLayout, event: MouseEvent) -> bool {
        if !self.enabled || !self.open || self.filtered.is_empty() {
            return false;
        }
        if !layout.list.contains(event.x, event.y) {
            return false;
        }
        let row = (event.y - layout.list.y) as usize;
        let pos = self.scroll.offset() + row;
        if pos >= self.filtered.len() {
            return false;
        }
        match event.kind {
            MouseKind::Move => {
                let changed = pos != self.highlight;
                self.highlight = pos;
                changed
            }
            MouseKind::Down(crate::app::MouseButton::Left) => {
                self.highlight = pos;
                self.toggle(self.filtered[pos])
            }
            _ => false,
        }
    }

    /// Compute popup geometry inside `bounds`, updating scroll viewport.
    pub fn popup_layout(
        &mut self,
        anchor: Rect,
        bounds: Rect,
        max_rows: u16,
        placement: PopupPlacement,
        gap: u16,
    ) -> SelectPopupLayout {
        let layout = compute_popup_layout(
            anchor,
            bounds,
            max_rows,
            placement,
            gap,
            self.searchable,
            options_width(&self.options),
            self.filtered.len(),
        );
        self.scroll.set_len(self.filtered.len());
        self.scroll.set_viewport(layout.rows);
        self.scroll.ensure_visible(self.highlight);
        layout
    }

    /// Render the field with `summary(placeholder, all_label)` and an arrow.
    pub fn render_field(
        &self,
        view: &mut View<'_>,
        rect: Rect,
        placeholder: &str,
        all_label: &str,
        style: &ControlStyle,
    ) {
        if rect.is_empty() {
            return;
        }
        let effective = style.resolve(
            self.enabled,
            self.hovered,
            self.pressed || self.open,
            self.focused,
        );
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', effective);
        let w = field.width();
        if w == 0 {
            return;
        }
        let arrow_w = if w >= 3 { 2 } else { 0 };
        let text_w = w.saturating_sub(arrow_w + 1);
        let label = self.summary(placeholder, all_label);
        if text_w > 0 {
            field.print_clipped(1, 0, text_w, &label, effective);
        }
        if arrow_w > 0 {
            let arrow = if self.open { "^" } else { "v" };
            field.print(w - 2, 0, arrow, effective);
        }
    }

    /// Render the popup checklist with the unified sharp-cornered checkbox
    /// glyphs (search row plus checkmark rows).
    ///
    /// Selected/hover/normal rows fill the full popup width with the row
    /// background before drawing the checkbox glyph and label, matching
    /// [`SelectState::render_popup`].
    pub fn render_popup(&self, view: &mut View<'_>, rect: Rect, style: &PopupStyle) {
        if rect.is_empty() {
            return;
        }
        let mut field = view.region(rect);
        field.fill_char(field.rect(), ' ', style.background);
        field.outline(field.rect(), style.border);
        let search_h = u16::from(self.searchable && rect.h > 0);
        if search_h > 0 {
            field.print(1, 0, "> ", style.muted);
            field.print_clipped(3, 0, rect.w.saturating_sub(4), &self.filter, style.text);
        }
        if self.filtered.is_empty() {
            if rect.h > search_h {
                field.print(1, search_h, "(no matches)", style.muted);
            }
            return;
        }
        let rows = rect.h.saturating_sub(search_h);
        for row in 0..rows {
            let y = search_h + row;
            let pos = self.scroll.offset() + row as usize;
            let Some(&option) = self.filtered.get(pos) else {
                break;
            };
            let row_style = if pos == self.highlight {
                style.selected
            } else if self.checked[option] {
                style.hover
            } else {
                style.text
            };
            // Fill the complete row background before drawing the vector
            // checkbox and label so selection/hover covers the whole row.
            field.fill_char(
                Rect::new(0, y, rect.w, 1),
                ' ',
                popup_row_fill_style(row_style, style),
            );
            crate::widgets::draw_choice_glyph(
                &mut field,
                1,
                y,
                crate::widgets::ChoiceGlyph::Checkbox {
                    checked: self.checked[option],
                },
                row_style,
            );
            let label_x = 1 + crate::widgets::CHOICE_LABEL_X;
            field.print_clipped(
                label_x,
                y,
                rect.w.saturating_sub(label_x),
                &self.options[option],
                row_style,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MouseButton;
    use crate::buffer::Buffer;
    use crate::vector::{PathCmd, VectorOp};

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

    fn many(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("Option {i:03}")).collect()
    }

    #[test]
    fn select_filters_scrolls_flips_and_commits() {
        let mut select = SelectState::new(many(150));
        assert!(!select.is_open());
        assert!(select.handle_key(Key::Enter));
        assert!(select.is_open());
        assert_eq!(select.filtered().len(), 150);
        assert_eq!(select.highlighted_option(), Some(0));

        // Typing filters with 150 options; Down/PageDown scroll the popup.
        assert!(select.handle_key(Key::Char('1')));
        assert!(select.filtered().len() < 150);
        assert!(!select.filtered().is_empty());
        assert!(select.handle_key(Key::PageDown));
        assert!(select.highlight() > 0);
        assert!(select.handle_key(Key::Home));
        assert_eq!(select.highlight(), 0);
        assert!(select.handle_key(Key::Backspace));

        // Near the bottom edge the popup flips above the anchor and stays inside.
        let bounds = Rect::new(0, 0, 40, 12);
        let anchor = Rect::new(4, 10, 14, 1);
        let layout = select.popup_layout(anchor, bounds, 5, PopupPlacement::Below, 1);
        assert!(layout.rect.bottom() <= bounds.bottom());
        assert!(layout.rect.y + layout.rect.h <= anchor.y);
        assert!(layout.rect.x + layout.rect.w <= bounds.right());
        assert_eq!(layout.rows, 5);
        assert!(layout.search.is_some());

        // Mouse click on the second visible row commits it and closes.
        let click_y = layout.list.y + 1;
        let expected = select.filtered()[select.scroll_offset() + 1];
        assert!(select.handle_mouse_popup(
            &layout,
            mouse(
                layout.list.x + 1,
                click_y,
                MouseKind::Down(MouseButton::Left)
            )
        ));
        assert!(!select.is_open());
        assert_eq!(select.selected(), Some(expected));

        // Render does not panic and shows the filter row and rows.
        assert!(select.handle_key(Key::Down));
        let layout = select.popup_layout(anchor, bounds, 5, PopupPlacement::Below, 1);
        let mut buf = Buffer::new(40, 12);
        {
            let mut v = buf.view();
            select.render_popup(&mut v, layout.rect, &PopupStyle::default());
        }
    }

    #[test]
    fn select_placeholder_preserves_effective_field_background() {
        use crate::style::Mods;

        let normal = Style::new()
            .fg(Color::rgb(10, 20, 30))
            .bg(Color::rgb(1, 2, 3));
        let hover = Style::new()
            .fg(Color::rgb(11, 21, 31))
            .bg(Color::rgb(4, 5, 6));
        let active = Style::new()
            .fg(Color::rgb(12, 22, 32))
            .bg(Color::rgb(7, 8, 9));
        let focused = Style::new()
            .fg(Color::rgb(13, 23, 33))
            .bg(Color::rgb(10, 11, 12))
            .bold();
        let disabled = Style::new()
            .fg(Color::rgb(40, 50, 60))
            .bg(Color::rgb(70, 80, 90))
            .dim();
        let style = ControlStyle::new(normal)
            .hover(hover)
            .active(active)
            .focused(focused)
            .disabled(disabled);
        let rect = Rect::new(0, 0, 16, 1);
        let mut select = SelectState::new(["Option A", "Option B"]);

        // Normal unselected placeholder: disabled fg/mods on effective normal bg.
        let mut buf = Buffer::new(16, 1);
        {
            let mut view = buf.view();
            select.render_field(&mut view, rect, "Pick one", &style);
        }
        let placeholder = buf.cell(1, 0);
        assert_eq!(placeholder.ch, 'P');
        assert_eq!(placeholder.style.fg, disabled.fg);
        assert_eq!(placeholder.style.bg, normal.bg);
        assert!(placeholder.style.mods.contains(Mods::DIM));
        assert_ne!(placeholder.style.bg, disabled.bg);
        assert_eq!(buf.cell(0, 0).style.bg, normal.bg);
        assert_eq!(buf.cell(15, 0).style.bg, normal.bg);

        // Hovered: placeholder follows hover effective bg.
        assert!(!select.handle_mouse_field(rect, mouse(2, 0, MouseKind::Move)));
        let mut buf = Buffer::new(16, 1);
        {
            let mut view = buf.view();
            select.render_field(&mut view, rect, "Pick one", &style);
        }
        assert_eq!(buf.cell(1, 0).ch, 'P');
        assert_eq!(buf.cell(1, 0).style.fg, disabled.fg);
        assert_eq!(buf.cell(1, 0).style.bg, hover.bg);
        assert!(buf.cell(1, 0).style.mods.contains(Mods::DIM));

        // Focused (hover cleared): placeholder follows focused effective bg.
        assert!(!select.handle_mouse_field(rect, mouse(30, 0, MouseKind::Move)));
        select.set_focused(true);
        let mut buf = Buffer::new(16, 1);
        {
            let mut view = buf.view();
            select.render_field(&mut view, rect, "Pick one", &style);
        }
        assert_eq!(buf.cell(1, 0).style.bg, focused.bg);
        assert_eq!(buf.cell(1, 0).style.fg, disabled.fg);

        // Disabled: effective is disabled style, so bg equals disabled.bg.
        select.set_enabled(false);
        let mut buf = Buffer::new(16, 1);
        {
            let mut view = buf.view();
            select.render_field(&mut view, rect, "Pick one", &style);
        }
        assert_eq!(buf.cell(1, 0).style.bg, disabled.bg);
        assert_eq!(buf.cell(1, 0).style.fg, disabled.fg);

        // Selected text keeps using the effective style unchanged.
        select.set_enabled(true);
        select.set_selected(Some(0));
        let mut buf = Buffer::new(16, 1);
        {
            let mut view = buf.view();
            select.render_field(&mut view, rect, "Pick one", &style);
        }
        assert_eq!(buf.cell(1, 0).ch, 'O');
        assert_eq!(buf.cell(1, 0).style.fg, focused.fg);
        assert_eq!(buf.cell(1, 0).style.bg, focused.bg);
    }

    #[test]
    fn select_compact_and_disabled() {
        let mut select = SelectState::new(["A", "B"]);
        select.set_searchable(false);
        assert!(select.handle_key(Key::Down));
        assert!(!select.handle_key(Key::Char('x')));
        assert_eq!(select.highlighted_option(), Some(0));
        select.set_selected(Some(1));
        select.set_enabled(false);
        assert!(!select.is_open());
        assert!(!select.handle_key(Key::Enter));
        assert!(!select.handle_mouse_field(
            Rect::new(0, 0, 10, 1),
            mouse(1, 0, MouseKind::Down(MouseButton::Left))
        ));
    }

    #[test]
    fn multiselect_filters_toggles_summarizes_and_stays_open() {
        let options = vec![
            "ECU 1".to_string(),
            "ECU 2".to_string(),
            "Gateway".to_string(),
        ];
        let mut multi = MultiSelectState::new(options);
        assert_eq!(multi.summary("Select…", "All 3"), "Select…");
        assert!(multi.handle_key(Key::Char(' ')));
        assert!(multi.is_open());
        // Space toggles the highlighted option when the filter is empty.
        assert!(multi.handle_key(Key::Char(' ')));
        assert_eq!(multi.checked_count(), 1);
        assert!(multi.is_checked(0));
        assert_eq!(multi.summary("Select…", "All 3"), "1 / 3");

        // Typing filters; space inside a non-empty query is appended, not toggled.
        assert!(multi.handle_key(Key::Char('g')));
        assert_eq!(multi.filtered().len(), 1);
        assert_eq!(multi.highlighted_option(), Some(2));
        assert!(multi.handle_key(Key::Enter));
        assert!(multi.is_checked(2));
        assert_eq!(multi.checked_count(), 2);
        assert!(multi.handle_key(Key::Char(' ')));
        assert_eq!(multi.filter(), "g ");

        // Clear filter, toggle all via mouse stays open.
        assert!(multi.set_filter(""));
        assert_eq!(multi.filtered().len(), 3);
        let bounds = Rect::new(0, 0, 30, 10);
        let anchor = Rect::new(1, 1, 12, 1);
        let layout = multi.popup_layout(anchor, bounds, 3, PopupPlacement::Below, 1);
        assert!(layout.search.is_some());
        assert!(multi.handle_mouse_popup(
            &layout,
            mouse(
                layout.list.x + 1,
                layout.list.y + 1,
                MouseKind::Down(MouseButton::Left)
            )
        ));
        assert!(multi.is_open());
        assert!(multi.is_checked(1));
        assert_eq!(multi.summary("Select…", "All 3"), "All 3");
        assert_eq!(multi.checked_indices(), vec![0, 1, 2]);

        let mut buf = Buffer::new(30, 10);
        {
            let mut v = buf.view();
            multi.render_popup(&mut v, layout.rect, &PopupStyle::default());
        }
        // Popup checkbox rows use the same sharp-cornered square frame as
        // CheckboxState (straight-only stroke path, no rounded corners).
        let checkbox_layers: Vec<_> = buf
            .vectors()
            .iter()
            .filter(|layer| layer.rect().w == 2 && layer.rect().h == 1)
            .collect();
        assert_eq!(checkbox_layers.len(), 3);
        for layer in checkbox_layers {
            match &layer.ops[0] {
                VectorOp::Stroke { path, .. } => {
                    assert!(path.cmds.iter().all(|cmd| matches!(
                        cmd,
                        PathCmd::MoveTo(..) | PathCmd::LineTo(..) | PathCmd::Close
                    )));
                }
                other => panic!("expected checkbox frame stroke, got {other:?}"),
            }
        }
        // Esc closes and clears the filter.
        assert!(multi.handle_key(Key::Esc));
        assert!(!multi.is_open());
        assert_eq!(multi.filter(), "");
    }

    #[test]
    fn select_popup_fills_full_selected_hover_and_normal_rows() {
        let bg = Style::new().bg(Color::rgb(5, 6, 7));
        let text = Style::new().fg(Color::rgb(200, 200, 200)); // bg Reset falls back to popup bg
        let hover = Style::new()
            .fg(Color::rgb(10, 20, 10))
            .bg(Color::rgb(20, 120, 40))
            .bold();
        let selected = Style::new()
            .fg(Color::rgb(250, 250, 250))
            .bg(Color::rgb(30, 90, 200))
            .bold();
        let style = PopupStyle {
            background: bg,
            text,
            hover,
            selected,
            ..PopupStyle::default()
        };
        let mut select = SelectState::new(["Option A", "Option B", "Option C"]);
        select.set_searchable(false);
        select.set_selected(Some(2));
        assert!(select.open());
        assert!(select.handle_key(Key::Up)); // highlight row 1; row 2 stays hover (selected option)
        let bounds = Rect::new(0, 0, 30, 8);
        let layout =
            select.popup_layout(Rect::new(0, 0, 12, 1), bounds, 3, PopupPlacement::Below, 0);
        let mut buf = Buffer::new(30, 8);
        {
            let mut v = buf.view();
            select.render_popup(&mut v, layout.rect, &style);
        }
        let row0 = layout.list.y;
        let row1 = row0 + 1;
        let row2 = row0 + 2;
        for x in layout.rect.x..layout.rect.right() {
            assert_eq!(
                buf.cell(x, row0).style.bg,
                bg.bg,
                "normal row background at x={x}"
            );
            assert_eq!(
                buf.cell(x, row1).style.bg,
                selected.bg,
                "selected row background at x={x}"
            );
            assert_eq!(
                buf.cell(x, row2).style.bg,
                hover.bg,
                "hovered selected-option row background at x={x}"
            );
        }
        assert_eq!(buf.cell(layout.rect.x, row1).style.fg, selected.fg);
        assert_eq!(buf.cell(layout.rect.right() - 1, row1).ch, ' ');
        assert_eq!(
            buf.cell(layout.rect.right() - 1, row1).style.bg,
            selected.bg
        );
    }

    #[test]
    fn multiselect_popup_fills_full_selected_hover_and_normal_rows() {
        let bg = Style::new().bg(Color::rgb(8, 8, 8));
        let text = Style::new().fg(Color::rgb(210, 210, 210));
        let hover = Style::new()
            .fg(Color::rgb(200, 255, 210))
            .bg(Color::rgb(24, 110, 50))
            .bold();
        let selected = Style::new()
            .fg(Color::rgb(255, 255, 255))
            .bg(Color::rgb(40, 80, 190))
            .bold();
        let style = PopupStyle {
            background: bg,
            text,
            hover,
            selected,
            ..PopupStyle::default()
        };
        let mut multi = MultiSelectState::new(["Alpha", "Beta", "Gamma"]);
        multi.set_searchable(false);
        assert!(multi.open());
        assert!(multi.set_checked(2, true));
        assert!(multi.handle_key(Key::Down)); // highlight row 1; row 2 is checked -> hover
        let bounds = Rect::new(0, 0, 30, 8);
        let layout =
            multi.popup_layout(Rect::new(0, 0, 12, 1), bounds, 3, PopupPlacement::Below, 0);
        let mut buf = Buffer::new(30, 8);
        {
            let mut v = buf.view();
            multi.render_popup(&mut v, layout.rect, &style);
        }
        let row0 = layout.list.y;
        let row1 = row0 + 1;
        let row2 = row0 + 2;
        for x in layout.rect.x..layout.rect.right() {
            assert_eq!(
                buf.cell(x, row0).style.bg,
                bg.bg,
                "normal row background at x={x}"
            );
            assert_eq!(
                buf.cell(x, row1).style.bg,
                selected.bg,
                "selected row background at x={x}"
            );
            assert_eq!(
                buf.cell(x, row2).style.bg,
                hover.bg,
                "checked row hover background at x={x}"
            );
        }
        assert_eq!(buf.cell(layout.rect.x, row1).style.fg, selected.fg);
        assert_eq!(buf.cell(layout.rect.right() - 1, row1).ch, ' ');
        assert_eq!(
            buf.cell(layout.rect.right() - 1, row1).style.bg,
            selected.bg
        );
        // Checkbox glyph cell area also carries the full-row background.
        assert_eq!(buf.cell(layout.rect.x + 1, row1).style.bg, selected.bg);
        assert_eq!(buf.cell(layout.rect.x + 1, row2).style.bg, hover.bg);
    }
}
