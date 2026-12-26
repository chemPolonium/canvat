//! Lightweight confirm/message dialog state.
//!
//! [`ConfirmDialog`] pairs with [`LayerStack`](crate::LayerStack): open a
//! modal overlay using [`ConfirmDialog::size`], route keys/mouse to
//! [`ConfirmDialog::handle_key`] / [`ConfirmDialog::handle_mouse`], render
//! with [`ConfirmDialog::render`], and close the layer on
//! [`DialogOutcome::Selected`] or [`DialogOutcome::Dismissed`]. It supports an
//! arbitrary number of buttons (for example Save / Discard / Cancel),
//! focus cycling with Tab/Shift+Tab/arrows/Home/End, Enter/Space activation,
//! Esc dismissal, outside-press dismissal, wrapped message text and
//! danger-styled buttons.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, ConfirmDialog, DialogOutcome, DialogStyle, Key, KeyEvent, Rect};
//!
//! let mut dialog = ConfirmDialog::new("Delete file?", "This cannot be undone.")
//!     .buttons(["Delete", "Cancel"])
//!     .danger(0);
//! let bounds = Rect::new(0, 0, 50, 16);
//! let size = dialog.size(bounds);
//! let rect = Rect::new(10, 2, size.0, size.1);
//!
//! let mut buf = Buffer::new(50, 16);
//! let mut view = buf.view();
//! let layout = dialog.render(&mut view, rect, &DialogStyle::default());
//! assert_eq!(layout.buttons.len(), 2);
//!
//! let enter = KeyEvent { key: Key::Enter, ctrl: false, alt: false, shift: false };
//! assert_eq!(dialog.handle_key(enter), DialogOutcome::Selected(0));
//! ```

use crate::app::{Key, KeyEvent, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, text_width};
use crate::color::Color;
use crate::lines::Line;
use crate::rect::Rect;
use crate::style::Style;
use crate::text::{WrapOptions, wrap_text_with};
use crate::widgets::{ButtonState, ControlStyle};

/// Result of routing a key or mouse event to a [`ConfirmDialog`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogOutcome {
    /// Event was not handled.
    Ignored,
    /// Focus, hover or pressed state changed; keep the dialog open.
    Changed,
    /// Button at this index was activated.
    Selected(usize),
    /// The dialog was dismissed (`Esc` or a press outside the dialog rect).
    Dismissed,
}

/// Visual style for [`ConfirmDialog::render`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogStyle {
    /// Background fill for the dialog rectangle.
    pub background: Style,
    /// Boundary rule around the dialog.
    pub border: Line,
    /// Dialog title text.
    pub title: Style,
    /// Wrapped message text.
    pub message: Style,
    /// Normal button style.
    pub buttons: ControlStyle,
    /// Danger/destructive button style.
    pub danger: ControlStyle,
}

impl Default for DialogStyle {
    fn default() -> Self {
        let danger = Style::new().fg(Color::rgb(235, 92, 92)).bold();
        Self {
            background: Style::new(),
            border: Line::thin(Color::Reset),
            title: Style::new().bold(),
            message: Style::new(),
            buttons: ControlStyle::default(),
            danger: ControlStyle::new(danger)
                .hover(Style::new().reversed().bold())
                .active(Style::new().reversed().bold())
                .focused(danger.underline()),
        }
    }
}

/// Geometry of a rendered confirm dialog computed by [`ConfirmDialog::layout`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogLayout {
    /// The full dialog rectangle.
    pub rect: Rect,
    /// Title row.
    pub title: Rect,
    /// Wrapped message area.
    pub body: Rect,
    /// One rectangle per button, in button order.
    pub buttons: Vec<Rect>,
}

/// Lightweight confirm/message dialog state.
///
/// The dialog owns its title, message, button labels, danger button index,
/// focus and per-button hover/press state. The application supplies layout
/// size via [`ConfirmDialog::size`] when opening a modal overlay layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmDialog {
    title: String,
    message: String,
    buttons: Vec<String>,
    danger: Option<usize>,
    max_width: u16,
    focus: usize,
    states: Vec<ButtonState>,
}

impl ConfirmDialog {
    /// Create a confirm dialog with default `OK` / `Cancel` buttons and focus
    /// on `OK`.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        let mut dialog = Self {
            title: title.into(),
            message: message.into(),
            buttons: vec!["OK".into(), "Cancel".into()],
            danger: None,
            max_width: 56,
            focus: 0,
            states: vec![ButtonState::new(), ButtonState::new()],
        };
        dialog.apply_focus();
        dialog
    }

    /// Replace the button labels (focus resets to button 0). An empty list is
    /// replaced with a single `OK` button.
    pub fn buttons<I, S>(mut self, labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let labels: Vec<String> = labels.into_iter().map(Into::into).collect();
        self.buttons = if labels.is_empty() {
            vec!["OK".into()]
        } else {
            labels
        };
        self.danger = self.danger.filter(|&index| index < self.buttons.len());
        self.focus = self.focus.min(self.buttons.len() - 1);
        self.states = vec![ButtonState::new(); self.buttons.len()];
        self.apply_focus();
        self
    }

    /// Style the button at `index` as a destructive/danger action.
    pub const fn danger(mut self, index: usize) -> Self {
        self.danger = Some(index);
        self
    }

    /// Set the maximum outer width in cells (default `56`, including the
    /// 2-cell horizontal padding on both sides).
    pub const fn max_width(mut self, width: u16) -> Self {
        self.max_width = if width < 12 { 12 } else { width };
        self
    }

    /// Dialog title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Dialog message (may contain newlines).
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Button labels.
    pub fn button_labels(&self) -> &[String] {
        &self.buttons
    }

    /// Currently focused button index.
    pub const fn focus(&self) -> usize {
        self.focus
    }

    /// Label of the currently focused button, if any.
    pub fn focused_label(&self) -> Option<&str> {
        self.buttons.get(self.focus).map(String::as_str)
    }

    /// Danger button index, if configured.
    pub const fn danger_index(&self) -> Option<usize> {
        self.danger
    }

    /// Per-button state (hover/press/focus), for custom rendering.
    pub fn button_state(&self, index: usize) -> Option<&ButtonState> {
        self.states.get(index)
    }

    fn apply_focus(&mut self) {
        for (i, state) in self.states.iter_mut().enumerate() {
            state.set_focused(i == self.focus);
        }
    }

    /// Focus a button index (clamped). Returns `true` if focus changed.
    pub fn set_focus(&mut self, index: usize) -> bool {
        if self.buttons.is_empty() {
            return false;
        }
        let next = index.min(self.buttons.len() - 1);
        let changed = next != self.focus;
        self.focus = next;
        self.apply_focus();
        changed
    }

    /// Move focus to the next/previous button with wrapping. Returns `true`
    /// if focus changed.
    pub fn cycle_focus(&mut self, forward: bool) -> bool {
        let len = self.buttons.len();
        if len <= 1 {
            return false;
        }
        let next = if forward {
            (self.focus + 1) % len
        } else {
            (self.focus + len - 1) % len
        };
        let changed = next != self.focus;
        self.focus = next;
        self.apply_focus();
        changed
    }

    /// Compute the dialog outer size for `bounds`, wrapping the message to
    /// fit and clamping to the bounds.
    pub fn size(&self, bounds: Rect) -> (u16, u16) {
        if bounds.is_empty() {
            return (0, 0);
        }
        let title_w = text_width(&self.title);
        let message_w = self.message.split('\n').map(text_width).max().unwrap_or(0);
        let n = self.buttons.len() as u32;
        let button_w = self
            .buttons
            .iter()
            .map(|label| text_width(label).saturating_add(4).max(8))
            .max()
            .unwrap_or(8) as u32;
        let gaps = 2u32.saturating_mul(n.saturating_sub(1));
        let button_total = button_w.saturating_mul(n).saturating_add(gaps);
        let content = (title_w as u32)
            .max(message_w as u32)
            .max(button_total)
            .saturating_add(4)
            .min(u16::MAX as u32) as u16;
        let cap_w = self.max_width.max(12).min(bounds.w);
        let width = content.min(cap_w).max(12.min(cap_w));
        let inner_w = width.saturating_sub(4).max(1);
        let lines = wrap_text_with(&self.message, inner_w, WrapOptions::new());
        let line_count = lines.len().max(1).min(u16::MAX as usize) as u16;
        let height = line_count.saturating_add(7).min(bounds.h);
        (width, height)
    }

    /// Compute geometry for a dialog drawn inside `rect`.
    pub fn layout(&self, rect: Rect) -> DialogLayout {
        if rect.is_empty() {
            return DialogLayout {
                rect,
                title: Rect::new(rect.x, rect.y, 0, 0),
                body: Rect::new(rect.x, rect.y, 0, 0),
                buttons: Vec::new(),
            };
        }
        let inner_x = rect.x.saturating_add(2);
        let inner_w = rect.w.saturating_sub(4);
        let title_y = rect.y.saturating_add(1);
        let title = Rect::new(
            inner_x,
            title_y,
            inner_w,
            u16::from(rect.h > 1 && title_y < rect.bottom()),
        );
        let button_y = rect.bottom().saturating_sub(3).max(rect.y);
        let body_y = rect.y.saturating_add(3).min(button_y);
        let body_h = button_y
            .saturating_sub(body_y)
            .saturating_sub(1)
            .min(rect.bottom().saturating_sub(body_y));
        let body = Rect::new(inner_x, body_y, inner_w, body_h);

        let n = self.buttons.len() as u16;
        let mut buttons = Vec::with_capacity(self.buttons.len());
        if n > 0 && inner_w > 0 {
            let gap: u16 = if inner_w >= n.saturating_add(n.saturating_sub(1).saturating_mul(2)) {
                2
            } else {
                0
            };
            let gaps = gap.saturating_mul(n.saturating_sub(1));
            let avail = inner_w.saturating_sub(gaps);
            let desired = self
                .buttons
                .iter()
                .map(|label| text_width(label).saturating_add(4).max(8))
                .max()
                .unwrap_or(8);
            let bw = desired.min(avail / n).max(1);
            let total = bw.saturating_mul(n).saturating_add(gaps);
            let start = inner_x.saturating_add(inner_w.saturating_sub(total) / 2);
            for i in 0..n {
                let x = start.saturating_add(i.saturating_mul(bw.saturating_add(gap)));
                buttons.push(Rect::new(
                    x,
                    button_y,
                    bw,
                    u16::from(button_y < rect.bottom()),
                ));
            }
        } else {
            for _ in &self.buttons {
                buttons.push(Rect::new(inner_x, button_y, 0, 0));
            }
        }

        DialogLayout {
            rect,
            title,
            body,
            buttons,
        }
    }

    /// Handle a key for the dialog (`Esc` dismisses, Tab/Shift+Tab/arrows cycle
    /// focus, Home/End jump, Enter/Space activate the focused button).
    pub fn handle_key(&mut self, key: KeyEvent) -> DialogOutcome {
        if key.key == Key::Esc {
            return DialogOutcome::Dismissed;
        }
        let cycle = |dialog: &mut Self, forward: bool| {
            if dialog.cycle_focus(forward) {
                DialogOutcome::Changed
            } else {
                DialogOutcome::Ignored
            }
        };
        match key.key {
            Key::Tab if !key.ctrl && !key.alt => cycle(self, !key.shift),
            Key::BackTab => cycle(self, false),
            Key::Left | Key::Up if !key.ctrl && !key.alt => cycle(self, false),
            Key::Right | Key::Down if !key.ctrl && !key.alt => cycle(self, true),
            Key::Home if !key.ctrl && !key.alt => {
                if self.set_focus(0) {
                    DialogOutcome::Changed
                } else {
                    DialogOutcome::Ignored
                }
            }
            Key::End if !key.ctrl && !key.alt => {
                if self.buttons.is_empty() {
                    DialogOutcome::Ignored
                } else if self.set_focus(self.buttons.len() - 1) {
                    DialogOutcome::Changed
                } else {
                    DialogOutcome::Ignored
                }
            }
            Key::Enter | Key::Char(' ') if !key.ctrl && !key.alt => {
                if self.buttons.is_empty() {
                    DialogOutcome::Ignored
                } else {
                    DialogOutcome::Selected(self.focus)
                }
            }
            _ => DialogOutcome::Ignored,
        }
    }

    /// Handle a mouse event against the dialog rectangle `rect`. A press
    /// outside `rect` dismisses the dialog; button presses/releases focus and
    /// activate using [`ButtonState`] click semantics (release inside the same
    /// button).
    pub fn handle_mouse(&mut self, rect: Rect, event: MouseEvent) -> DialogOutcome {
        if !rect.contains(event.x, event.y) && matches!(event.kind, MouseKind::Down(_)) {
            return DialogOutcome::Dismissed;
        }
        let layout = self.layout(rect);
        let mut changed = false;
        let mut focus_click: Option<usize> = None;
        let mut selected: Option<usize> = None;
        let down_left = matches!(event.kind, MouseKind::Down(MouseButton::Left));
        for (i, state) in self.states.iter_mut().enumerate() {
            let Some(button_rect) = layout.buttons.get(i).copied() else {
                continue;
            };
            let before = state.clone();
            let clicked = state.handle_mouse(button_rect, event);
            if *state != before {
                changed = true;
            }
            if down_left
                && rect.contains(event.x, event.y)
                && button_rect.contains(event.x, event.y)
            {
                focus_click = Some(i);
            }
            if clicked {
                selected = Some(i);
            }
        }
        if let Some(index) = focus_click
            && self.set_focus(index)
        {
            changed = true;
        }
        if let Some(index) = selected {
            self.set_focus(index);
            return DialogOutcome::Selected(index);
        }
        if changed {
            DialogOutcome::Changed
        } else {
            DialogOutcome::Ignored
        }
    }

    /// Render the dialog into `rect` and return its computed geometry.
    pub fn render(&mut self, view: &mut View<'_>, rect: Rect, style: &DialogStyle) -> DialogLayout {
        let layout = self.layout(rect);
        if rect.is_empty() {
            return layout;
        }
        view.fill_char(rect, ' ', style.background);
        view.outline(rect, style.border);
        if !layout.title.is_empty() {
            view.print_clipped(
                layout.title.x,
                layout.title.y,
                layout.title.w,
                &self.title,
                style.title,
            );
        }
        if !layout.body.is_empty() {
            let wrap = WrapOptions::new()
                .max_lines(layout.body.h.max(1))
                .ellipsis("…");
            let lines = wrap_text_with(&self.message, layout.body.w.max(1), wrap);
            for (i, line) in lines.iter().enumerate() {
                let y = layout.body.y.saturating_add(i as u16);
                if y >= layout.body.bottom() {
                    break;
                }
                view.print_clipped(layout.body.x, y, layout.body.w, line, style.message);
            }
        }
        for i in 0..self.buttons.len() {
            let label = &self.buttons[i];
            let button_style = if self.danger == Some(i) {
                &style.danger
            } else {
                &style.buttons
            };
            if let Some(button_rect) = layout.buttons.get(i).copied() {
                self.states[i].render(view, button_rect, label, button_style);
            }
        }
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn key(key: Key, shift: bool) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: false,
            shift,
        }
    }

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
    fn confirm_dialog_size_layout_and_render() {
        let mut dialog = ConfirmDialog::new(
            "Unsaved changes",
            "Save changes before quitting? This message is long enough to wrap across lines.",
        )
        .buttons(["Save", "Discard", "Cancel"])
        .danger(1);
        let bounds = Rect::new(0, 0, 60, 20);
        let (w, h) = dialog.size(bounds);
        assert!((12..=56).contains(&w));
        assert!(h >= 8 && h <= bounds.h);

        let rect = crate::overlay::place_overlay(
            Rect::default(),
            (w, h),
            bounds,
            crate::overlay::PopupPlacement::Center,
            0,
        );
        let layout = dialog.layout(rect);
        assert_eq!(layout.buttons.len(), 3);
        assert_eq!(layout.title.w, w.saturating_sub(4));
        assert!(layout.body.h >= 1);
        for b in &layout.buttons {
            assert!(rect.contains(b.x, b.y));
        }

        let mut buf = Buffer::new(60, 20);
        let style = DialogStyle::default();
        {
            let mut view = buf.view();
            let rendered = dialog.render(&mut view, rect, &style);
            assert_eq!(rendered, layout);
        }
        // Title starts at inner top-left and button labels are centered.
        assert_eq!(buf.cell(layout.title.x, layout.title.y).ch, 'U');
        let first_button = layout.buttons[0];
        assert!(
            (first_button.x..first_button.right()).any(|x| buf.cell(x, first_button.y).ch != ' ')
        );
        // Danger button uses the danger normal style.
        let danger_fg = style.danger.normal.fg;
        let first_cell = buf.cell(layout.buttons[1].x, layout.buttons[1].y);
        assert_eq!(first_cell.style.fg, danger_fg);
    }

    #[test]
    fn confirm_dialog_keyboard_and_mouse_outcomes() {
        let mut dialog =
            ConfirmDialog::new("Delete", "Delete selected rows?").buttons(["Delete", "Cancel"]);
        assert_eq!(dialog.focus(), 0);
        // Tab cycles forward with wrapping, Shift+Tab backwards.
        assert_eq!(
            dialog.handle_key(key(Key::Tab, false)),
            DialogOutcome::Changed
        );
        assert_eq!(dialog.focus(), 1);
        assert_eq!(
            dialog.handle_key(key(Key::Tab, false)),
            DialogOutcome::Changed
        );
        assert_eq!(dialog.focus(), 0);
        assert_eq!(
            dialog.handle_key(key(Key::BackTab, false)),
            DialogOutcome::Changed
        );
        assert_eq!(dialog.focus(), 1);
        assert_eq!(
            dialog.handle_key(key(Key::Left, false)),
            DialogOutcome::Changed
        );
        assert_eq!(dialog.focus(), 0);
        assert_eq!(
            dialog.handle_key(key(Key::End, false)),
            DialogOutcome::Changed
        );
        assert_eq!(dialog.focus(), 1);
        assert_eq!(
            dialog.handle_key(key(Key::Enter, false)),
            DialogOutcome::Selected(1)
        );
        assert_eq!(
            dialog.handle_key(key(Key::Esc, false)),
            DialogOutcome::Dismissed
        );

        let bounds = Rect::new(0, 0, 50, 12);
        let (w, h) = dialog.size(bounds);
        let rect = Rect::new(5, 2, w, h);
        let layout = dialog.layout(rect);
        let cancel = layout.buttons[1];
        // Hover changes state.
        assert_eq!(
            dialog.handle_mouse(rect, mouse(cancel.x, cancel.y, MouseKind::Move)),
            DialogOutcome::Changed
        );
        // Press focuses; release inside activates.
        assert_eq!(
            dialog.handle_mouse(
                rect,
                mouse(cancel.x, cancel.y, MouseKind::Down(MouseButton::Left))
            ),
            DialogOutcome::Changed
        );
        assert_eq!(
            dialog.handle_mouse(
                rect,
                mouse(cancel.x, cancel.y, MouseKind::Up(MouseButton::Left))
            ),
            DialogOutcome::Selected(1)
        );
        // Press outside dismisses.
        assert_eq!(
            dialog.handle_mouse(rect, mouse(0, 0, MouseKind::Down(MouseButton::Left))),
            DialogOutcome::Dismissed
        );
    }
}
