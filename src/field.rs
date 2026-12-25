//! Form field helpers built on [`TextInputState`].
//!
//! [`TextFieldState`] wraps a text input with label, placeholder, help/error
//! rows, enabled/focused transition styles and layout/render helpers.
//! [`NumericFieldState`] adds numeric input filtering (or load-time
//! validation), min/max bounds, step increment/decrement, and live invalid
//! value highlighting with an error message.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Rect, TextFieldState, Theme};
//!
//! let style = Theme::roxy().field;
//! let mut field = TextFieldState::with_text("probe")
//!     .label("Name")
//!     .placeholder("type…");
//!
//! let mut buf = Buffer::new(24, 3);
//! let mut view = buf.view();
//! let layout = field.render(&mut view, Rect::new(0, 0, 24, 3), 0, &style);
//! assert_eq!(buf.cell(layout.input.x, layout.input.y).ch, 'p');
//!
//! // Enabled but unfocused fields draw the automatic static muted caret;
//! // calling `field.set_focused(true)` switches to the blinking cursor.
//! field.set_focused(true);
//! assert!(field.is_focused());
//! ```

use std::fmt;

use crate::app::{Key, KeyEvent, MouseEvent};
use crate::buffer::View;
use crate::color::Color;
use crate::input::{CursorShape, TextInputOptions, TextInputState};
use crate::rect::Rect;
use crate::style::Style;

/// Visual styles for [`TextFieldState::render`] / [`NumericFieldState::render`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldStyle {
    /// Label text in normal state.
    pub label: Style,
    /// Label text when the field has focus.
    pub label_focused: Style,
    /// Label text when disabled.
    pub label_disabled: Style,
    /// Normal field text.
    pub text: Style,
    /// Field text when disabled.
    pub text_disabled: Style,
    /// Field text when current input is invalid.
    pub text_error: Style,
    /// Placeholder text.
    pub placeholder: Style,
    /// Selected text style.
    pub selection: Style,
    /// Cursor cell style.
    pub cursor: Style,
    /// Background fill for the normal field rectangle.
    pub field: Style,
    /// Background fill when focused.
    pub field_focused: Style,
    /// Background fill when the current input is invalid.
    pub field_error: Style,
    /// Background fill when disabled.
    pub field_disabled: Style,
    /// Help text row.
    pub help: Style,
    /// Validation error row.
    pub error: Style,
}

impl Default for FieldStyle {
    fn default() -> Self {
        Self {
            label: Style::new(),
            label_focused: Style::new().bold(),
            label_disabled: Style::new().dim(),
            text: Style::new(),
            text_disabled: Style::new().dim(),
            text_error: Style::new().fg(Color::rgb(235, 92, 92)).bold(),
            placeholder: Style::new().dim(),
            selection: Style::new().reversed(),
            cursor: Style::new().reversed(),
            field: Style::new(),
            field_focused: Style::new(),
            field_error: Style::new(),
            field_disabled: Style::new(),
            help: Style::new().dim(),
            error: Style::new().fg(Color::rgb(235, 92, 92)).bold(),
        }
    }
}

/// Geometry of a rendered field computed by [`TextFieldState::layout`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldLayout {
    /// The full area passed to `layout`.
    pub area: Rect,
    /// Optional label row above the input.
    pub label: Option<Rect>,
    /// Editable input rectangle.
    pub input: Rect,
    /// Optional help or error row below the input.
    pub message: Option<Rect>,
}

/// Text entry state with a label, placeholder, help/error rows, enabled and
/// focused states, and consistent rendering.
///
/// The helper is single-line by default; use [`TextFieldState::multiline`] and
/// [`TextFieldState::input_height`] for multi-line fields. Focus routing stays
/// in the application (`set_focused`), while `handle_key` delegates to the
/// inner [`TextInputState`] whenever the field is enabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFieldState {
    input: TextInputState,
    label: String,
    placeholder: Option<String>,
    help: Option<String>,
    error: Option<String>,
    enabled: bool,
    input_height: u16,
}

impl Default for TextFieldState {
    fn default() -> Self {
        Self::new()
    }
}

impl TextFieldState {
    /// Create an empty, enabled, unfocused single-line field.
    pub fn new() -> Self {
        Self {
            input: TextInputState::new().focused(false),
            label: String::new(),
            placeholder: None,
            help: None,
            error: None,
            enabled: true,
            input_height: 1,
        }
    }

    /// Create a single-line field prefilled with `text`.
    pub fn with_text(text: impl AsRef<str>) -> Self {
        let mut state = Self::new();
        state.set_text(text);
        state
    }

    /// Set the label drawn on the row above the input (`""` hides it).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Set placeholder text shown while the input is empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Set help text drawn below the input when there is no error.
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Set the editable input height in rows (default `1`). Increase this for
    /// multi-line fields.
    pub const fn input_height(mut self, height: u16) -> Self {
        self.input_height = if height == 0 { 1 } else { height };
        self
    }

    /// Enable or disable multi-line editing on the inner input.
    pub fn multiline(mut self, enabled: bool) -> Self {
        let old = std::mem::take(&mut self.input);
        self.input = old.multiline(enabled);
        if enabled && self.input_height == 1 {
            self.input_height = 3;
        }
        self
    }

    /// Enable or disable soft wrapping on the inner input.
    pub fn soft_wrap(mut self, enabled: bool) -> Self {
        let old = std::mem::take(&mut self.input);
        self.input = old.soft_wrap(enabled);
        self
    }

    /// Underlying text input state.
    pub const fn input(&self) -> &TextInputState {
        &self.input
    }

    /// Mutable access to the underlying text input state.
    pub fn input_mut(&mut self) -> &mut TextInputState {
        &mut self.input
    }

    /// Current text.
    pub fn text(&self) -> &str {
        self.input.text()
    }

    /// Replace the text (cursor moves to the end).
    pub fn set_text(&mut self, text: impl AsRef<str>) {
        self.input.set_text(text);
    }

    /// Current label text.
    pub fn label_text(&self) -> &str {
        &self.label
    }

    /// Replace the label text.
    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    /// Current placeholder text, if any.
    pub fn placeholder_text(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    /// Replace or clear the placeholder text.
    pub fn set_placeholder(&mut self, placeholder: Option<impl Into<String>>) {
        self.placeholder = placeholder.map(Into::into);
    }

    /// Current help text, if any.
    pub fn help_text(&self) -> Option<&str> {
        self.help.as_deref().filter(|s| !s.is_empty())
    }

    /// Replace or clear the help text.
    pub fn set_help(&mut self, help: Option<impl Into<String>>) {
        self.help = help.map(Into::into);
    }

    /// Current validation error text, if any.
    pub fn error_text(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Set the error text drawn below the input (overrides help).
    pub fn set_error(&mut self, error: impl Into<String>) {
        self.error = Some(error.into());
    }

    /// Clear the error text.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// Whether the field has keyboard focus.
    ///
    /// Mirrors the inner [`TextInputState::is_focused`] state.
    pub const fn is_focused(&self) -> bool {
        self.input.is_focused()
    }

    /// Set keyboard focus (propagated to the inner [`TextInputState`]).
    ///
    /// Focused enabled fields draw the normal blinking cursor; unfocused
    /// enabled fields draw a static muted/gray cursor automatically.
    pub fn set_focused(&mut self, focused: bool) {
        self.input.set_focused(focused && self.enabled);
    }

    /// Whether the field accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the field (disabling clears focus).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.input.set_focused(false);
        }
    }

    /// Whether `(x, y)` lies inside the editable input rectangle.
    pub fn hit(&self, area: Rect, x: u16, y: u16) -> bool {
        let layout = self.layout(area);
        layout.input.contains(x, y)
    }

    /// Compute label / input / message geometry inside `area`.
    pub fn layout(&self, area: Rect) -> FieldLayout {
        let has_label = !self.label.is_empty();
        let has_message = self.error.is_some() || self.help_text().is_some();
        let mut y = area.y;
        let mut remaining = area.h;

        let label = if has_label && remaining > 0 {
            let rect = Rect::new(area.x, y, area.w, 1);
            y = y.saturating_add(1);
            remaining -= 1;
            Some(rect)
        } else {
            None
        };

        let desired = self.input_height.max(1);
        let reserve_message = u16::from(has_message && remaining > 1);
        let input_h = desired.min(remaining.saturating_sub(reserve_message));
        let input = Rect::new(area.x, y, area.w, input_h);
        y = y.saturating_add(input_h);
        remaining = remaining.saturating_sub(input_h);

        let message = if has_message && remaining > 0 {
            Some(Rect::new(area.x, y, area.w, 1))
        } else {
            None
        };

        FieldLayout {
            area,
            label,
            input,
            message,
        }
    }

    /// Handle a key event for this field (when focused). Delegates to the
    /// inner [`TextInputState`] unless the field is disabled.
    pub fn handle_key(&mut self, key: KeyEvent, ticks: u64) -> bool {
        self.enabled && self.input.handle_key(key, ticks)
    }

    /// Handle a mouse event for this field. Events inside the editable input
    /// rectangle (or continuing an active drag) are delegated to the inner
    /// [`TextInputState::handle_mouse`] using the layout computed from `area`.
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent, ticks: u64) -> bool {
        if !self.enabled {
            return false;
        }
        let input = self.layout(area).input;
        if input.is_empty() {
            return false;
        }
        if !input.contains(event.x, event.y) && !self.input.is_mouse_dragging() {
            return false;
        }
        self.input.handle_mouse(input, event, ticks)
    }

    /// Render the label, input and help/error row into `area`, returning the
    /// computed layout.
    pub fn render(
        &mut self,
        view: &mut View<'_>,
        area: Rect,
        ticks: u64,
        style: &FieldStyle,
    ) -> FieldLayout {
        let layout = self.layout(area);
        let has_error = self.error.is_some();
        let focused = self.enabled && self.input.is_focused();
        self.input.set_focused(focused);
        let (label_style, text_style, placeholder_style, background) = if !self.enabled {
            (
                style.label_disabled,
                style.text_disabled,
                style.placeholder,
                style.field_disabled,
            )
        } else if has_error {
            (
                if focused {
                    style.label_focused
                } else {
                    style.label
                },
                style.text_error,
                style.placeholder,
                style.field_error,
            )
        } else if focused {
            (
                style.label_focused,
                style.text,
                style.placeholder,
                style.field_focused,
            )
        } else {
            (style.label, style.text, style.placeholder, style.field)
        };

        if let Some(rect) = layout.label
            && !rect.is_empty()
        {
            view.print_clipped(rect.x, rect.y, rect.w, &self.label, label_style);
        }
        if !layout.input.is_empty() {
            let options = TextInputOptions::default()
                .styles(text_style, style.selection, placeholder_style, style.cursor)
                .cursor_shape(CursorShape::Block)
                .show_cursor(self.enabled)
                .background(background);
            let options = if let Some(placeholder) = self.placeholder.as_deref() {
                options.placeholder(placeholder)
            } else {
                options
            };
            self.input.render(view, layout.input, ticks, &options);
        }
        if let Some(rect) = layout.message
            && !rect.is_empty()
        {
            if let Some(error) = self.error.as_deref() {
                view.print_clipped(rect.x, rect.y, rect.w, error, style.error);
            } else if let Some(help) = self.help_text() {
                view.print_clipped(rect.x, rect.y, rect.w, help, style.help);
            }
        }
        layout
    }
}

/// Validation failure produced by [`NumericFieldState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumericError {
    /// The field is empty and `allow_empty` is false.
    Empty,
    /// The text is not a finite number.
    Invalid,
    /// The value is below the configured minimum.
    BelowMin(f64),
    /// The value is above the configured maximum.
    AboveMax(f64),
}

impl fmt::Display for NumericError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NumericError::Empty => f.write_str("Value is required"),
            NumericError::Invalid => f.write_str("Invalid number"),
            NumericError::BelowMin(min) => write!(f, "Must be >= {}", format_number(*min)),
            NumericError::AboveMax(max) => write!(f, "Must be <= {}", format_number(*max)),
        }
    }
}

impl std::error::Error for NumericError {}

/// Numeric form field built on [`TextFieldState`] with optional min/max/step
/// bounds, character filtering and live validation.
///
/// By default only characters valid in a plain decimal number are accepted
/// (`0-9`, `.` and `-`), values are validated live, and empty input is valid
/// (so a freshly created field does not show an error). Use
/// [`NumericFieldState::range`], [`NumericFieldState::step`],
/// [`NumericFieldState::allow_empty`] and
/// [`NumericFieldState::allow_negative`] to configure validation and
/// [`NumericFieldState::filter_input`] to turn off character filtering when
/// arbitrary loaded text should only be validated.
#[derive(Clone, Debug, PartialEq)]
pub struct NumericFieldState {
    field: TextFieldState,
    min: Option<f64>,
    max: Option<f64>,
    step: f64,
    allow_negative: bool,
    allow_empty: bool,
    filter_input: bool,
    live_validate: bool,
}

impl Default for NumericFieldState {
    fn default() -> Self {
        Self::new()
    }
}

impl NumericFieldState {
    /// Create an empty numeric field with step `1`, no bounds, filtering and
    /// live validation enabled, and empty input allowed.
    pub fn new() -> Self {
        Self {
            field: TextFieldState::new(),
            min: None,
            max: None,
            step: 1.0,
            allow_negative: true,
            allow_empty: true,
            filter_input: true,
            live_validate: true,
        }
    }

    /// Create a numeric field prefilled with `value`.
    pub fn with_value(value: f64) -> Self {
        let mut state = Self::new();
        state.set_value(value);
        state
    }

    /// Set inclusive minimum and maximum bounds (non-finite values are
    /// ignored; reversed bounds are normalized).
    pub fn range(mut self, min: f64, max: f64) -> Self {
        if min.is_finite() && max.is_finite() {
            self.min = Some(min.min(max));
            self.max = Some(min.max(max));
        } else {
            if min.is_finite() {
                self.min = Some(min);
            }
            if max.is_finite() {
                self.max = Some(max);
            }
        }
        self
    }

    /// Set the inclusive minimum value.
    pub fn min_value(mut self, min: f64) -> Self {
        if min.is_finite() {
            self.min = Some(min);
            if self.max.is_some_and(|max| max < min) {
                self.max = Some(min);
            }
        }
        self
    }

    /// Set the inclusive maximum value.
    pub fn max_value(mut self, max: f64) -> Self {
        if max.is_finite() {
            self.max = Some(max);
            if self.min.is_some_and(|min| min > max) {
                self.min = Some(max);
            }
        }
        self
    }

    /// Set the step size used by [`NumericFieldState::increment`] and the
    /// `Up`/`Down` keys (non-positive / non-finite values are ignored).
    pub fn step(mut self, step: f64) -> Self {
        if step.is_finite() && step > 0.0 {
            self.step = step;
        }
        self
    }

    /// Allow typing a negative sign (default `true`). When `false`, input
    /// filtering rejects `-` and validation treats negative values as below
    /// zero.
    pub const fn allow_negative(mut self, allow: bool) -> Self {
        self.allow_negative = allow;
        self
    }

    /// Whether an empty value is valid (default `true`).
    pub const fn allow_empty(mut self, allow: bool) -> Self {
        self.allow_empty = allow;
        self
    }

    /// Whether typed characters are filtered to numeric characters (default
    /// `true`). When `false`, arbitrary text may be loaded and is reported as
    /// [`NumericError::Invalid`] by validation.
    pub const fn filter_input(mut self, filter: bool) -> Self {
        self.filter_input = filter;
        self
    }

    /// Whether validation runs automatically on edit and render (default
    /// `true`). When `false`, call [`NumericFieldState::validate`] explicitly.
    pub const fn live_validate(mut self, live: bool) -> Self {
        self.live_validate = live;
        self
    }

    /// Set the label drawn above the field.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        let field = std::mem::take(&mut self.field);
        self.field = field.label(label);
        self
    }

    /// Set placeholder text.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        let field = std::mem::take(&mut self.field);
        self.field = field.placeholder(placeholder);
        self
    }

    /// Set help text shown when there is no validation error.
    pub fn help(mut self, help: impl Into<String>) -> Self {
        let field = std::mem::take(&mut self.field);
        self.field = field.help(help);
        self
    }

    /// Configured inclusive minimum bound, if any.
    pub const fn min(&self) -> Option<f64> {
        self.min
    }

    /// Configured inclusive maximum bound, if any.
    pub const fn max(&self) -> Option<f64> {
        self.max
    }

    /// Configured step size.
    pub const fn step_size(&self) -> f64 {
        self.step
    }

    /// Underlying text field (label/help/error/focus/enabled/text state).
    pub const fn field(&self) -> &TextFieldState {
        &self.field
    }

    /// Mutable access to the underlying text field.
    pub fn field_mut(&mut self) -> &mut TextFieldState {
        &mut self.field
    }

    /// Current text.
    pub fn text(&self) -> &str {
        self.field.text()
    }

    /// Replace the text (validation refreshes when live validation is on).
    pub fn set_text(&mut self, text: impl AsRef<str>) {
        self.field.set_text(text);
        if self.live_validate {
            self.validate();
        }
    }

    /// Whether the field has keyboard focus.
    pub const fn is_focused(&self) -> bool {
        self.field.is_focused()
    }

    /// Set keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.field.set_focused(focused);
    }

    /// Whether the field accepts input.
    pub const fn is_enabled(&self) -> bool {
        self.field.is_enabled()
    }

    /// Enable or disable the field.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.field.set_enabled(enabled);
    }

    fn lower_bound(&self) -> Option<f64> {
        match (self.min, self.allow_negative) {
            (Some(min), false) => Some(min.max(0.0)),
            (Some(min), true) => Some(min),
            (None, false) => Some(0.0),
            (None, true) => None,
        }
    }

    fn clamp_value(&self, value: f64) -> f64 {
        let mut v = value;
        if let Some(min) = self.lower_bound()
            && v < min
        {
            v = min;
        }
        if let Some(max) = self.max
            && v > max
        {
            v = max;
        }
        v
    }

    /// Parse and validate the current text against configured bounds.
    pub fn parse(&self) -> Result<f64, NumericError> {
        let text = self.field.text().trim();
        if text.is_empty() {
            return Err(NumericError::Empty);
        }
        let value: f64 = text.parse().map_err(|_| NumericError::Invalid)?;
        if !value.is_finite() {
            return Err(NumericError::Invalid);
        }
        if let Some(min) = self.lower_bound()
            && value < min
        {
            return Err(NumericError::BelowMin(min));
        }
        if let Some(max) = self.max
            && value > max
        {
            return Err(NumericError::AboveMax(max));
        }
        Ok(value)
    }

    /// Current validation error considering `allow_empty`, if any.
    pub fn error(&self) -> Option<NumericError> {
        if self.field.text().trim().is_empty() {
            if self.allow_empty {
                None
            } else {
                Some(NumericError::Empty)
            }
        } else {
            self.parse().err()
        }
    }

    /// Whether the current text is valid.
    pub fn is_valid(&self) -> bool {
        self.error().is_none()
    }

    /// Current valid numeric value, if any.
    pub fn value(&self) -> Option<f64> {
        self.parse().ok()
    }

    /// Validate and sync the error row on the underlying text field. Returns
    /// `true` when the current text is valid.
    pub fn validate(&mut self) -> bool {
        match self.error() {
            Some(err) => {
                self.field.set_error(err.to_string());
                false
            }
            None => {
                self.field.clear_error();
                true
            }
        }
    }

    /// Set the numeric value (clamped to bounds, formatted without trailing
    /// `.0`), clear the error and move the cursor to the end. Returns `true`
    /// when the text changed.
    pub fn set_value(&mut self, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let clamped = self.clamp_value(value);
        let text = format_number(clamped);
        if self.field.text() == text {
            self.field.clear_error();
            return false;
        }
        self.field.set_text(text);
        self.field.clear_error();
        true
    }

    /// Insert `text` at the cursor (filtering characters when input filtering
    /// is enabled). Returns `true` if the text changed.
    pub fn insert(&mut self, text: &str) -> bool {
        let filtered;
        let to_insert = if self.filter_input {
            filtered = text
                .chars()
                .filter(|&ch| self.allowed_char(ch))
                .collect::<String>();
            filtered.as_str()
        } else {
            text
        };
        if to_insert.is_empty() {
            return false;
        }
        let before = self.field.text().to_string();
        self.field.input_mut().insert(to_insert);
        let changed = self.field.text() != before;
        if self.live_validate {
            self.validate();
        }
        changed
    }

    /// Step the value by `steps × step` (negative decreases). Invalid or empty
    /// input starts from the lower bound (or `0` when unbounded). The result
    /// is clamped to bounds and formatted. Returns `true` if the text changed.
    pub fn increment(&mut self, steps: i32) -> bool {
        if steps == 0 {
            return false;
        }
        let base = self
            .field
            .text()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.lower_bound().unwrap_or(0.0));
        let raw = base + self.step * steps as f64;
        let value = clean_float(self.clamp_value(raw));
        let text = format_number(value);
        let changed = self.field.text() != text;
        if changed {
            self.field.set_text(text);
        }
        if self.live_validate {
            self.validate();
        }
        changed
    }

    /// Increment one step.
    pub fn step_up(&mut self) -> bool {
        self.increment(1)
    }

    /// Decrement one step.
    pub fn step_down(&mut self) -> bool {
        self.increment(-1)
    }

    fn allowed_char(&self, ch: char) -> bool {
        ch.is_ascii_digit() || ch == '.' || (ch == '-' && self.allow_negative)
    }

    /// Whether `(x, y)` lies inside the editable input rectangle.
    pub fn hit(&self, area: Rect, x: u16, y: u16) -> bool {
        self.field.hit(area, x, y)
    }

    /// Compute label / input / message geometry inside `area`.
    pub fn layout(&self, area: Rect) -> FieldLayout {
        self.field.layout(area)
    }

    /// Handle a key for the focused numeric field: `Up`/`Down` step the value,
    /// numeric characters are filtered when enabled, and all other editing
    /// keys delegate to [`TextInputState`].
    pub fn handle_key(&mut self, key: KeyEvent, ticks: u64) -> bool {
        if !self.field.is_enabled() {
            return false;
        }
        if !key.ctrl && !key.alt {
            match key.key {
                Key::Up => {
                    let changed = self.step_up();
                    if changed {
                        self.field.input_mut().touch(ticks);
                    }
                    return changed;
                }
                Key::Down => {
                    let changed = self.step_down();
                    if changed {
                        self.field.input_mut().touch(ticks);
                    }
                    return changed;
                }
                Key::Char(ch)
                    if ch >= ' ' && ch != '\x7f' && self.filter_input && !self.allowed_char(ch) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        let handled = self.field.input_mut().handle_key(key, ticks);
        if handled && self.live_validate {
            self.validate();
        }
        handled
    }

    /// Handle a mouse event for the numeric field, delegating to the inner
    /// [`TextFieldState::handle_mouse`] (disabled fields ignore events).
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent, ticks: u64) -> bool {
        self.field.handle_mouse(area, event, ticks)
    }

    /// Render the numeric field (running live validation first when enabled)
    /// and return the computed layout.
    pub fn render(
        &mut self,
        view: &mut View<'_>,
        area: Rect,
        ticks: u64,
        style: &FieldStyle,
    ) -> FieldLayout {
        if self.live_validate {
            self.validate();
        }
        self.field.render(view, area, ticks, style)
    }
}

fn clean_float(value: f64) -> f64 {
    let rounded = (value * 1e9).round() / 1e9;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn format_number(value: f64) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn key(k: Key) -> KeyEvent {
        KeyEvent {
            key: k,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    #[test]
    fn text_field_layout_and_states() {
        let mut field = TextFieldState::with_text("abc")
            .label("Name")
            .placeholder("type…")
            .help("help text");
        let area = Rect::new(1, 2, 20, 4);
        let layout = field.layout(area);
        assert_eq!(layout.label, Some(Rect::new(1, 2, 20, 1)));
        assert_eq!(layout.input, Rect::new(1, 3, 20, 1));
        assert_eq!(layout.message, Some(Rect::new(1, 4, 20, 1)));
        assert!(field.hit(area, 5, 3));
        assert!(!field.hit(area, 5, 2));

        field.set_focused(true);
        assert!(field.is_focused());
        field.set_error("bad value");
        assert_eq!(field.error_text(), Some("bad value"));
        let mut buf = Buffer::new(24, 6);
        let mut view = buf.view();
        let style = FieldStyle::default();
        let layout = field.render(&mut view, area, 0, &style);
        assert_eq!(layout.input, Rect::new(1, 3, 20, 1));
        assert_eq!(buf.cell(1, 4).ch, 'b');
        // Label focused uses bold; error text uses red.
        assert_eq!(
            buf.cell(1, 2).style.mods.bits(),
            style.label_focused.mods.bits()
        );
        assert_eq!(buf.cell(1, 4).style.fg, style.error.fg);

        field.set_enabled(false);
        assert!(!field.is_focused());
        assert!(!field.handle_key(key(Key::Char('x')), 0));
        field.set_error("");
        field.clear_error();
        let mut buf2 = Buffer::new(24, 6);
        let mut view2 = buf2.view();
        field.render(&mut view2, area, 0, &style);
        // Help row is shown instead of error.
        assert_eq!(buf2.cell(1, 4).ch, 'h');
    }

    #[test]
    fn field_unfocused_cursor_is_static_muted_and_focused_blinks() {
        use crate::color::Color;

        let style = FieldStyle {
            text: Style::new().fg(Color::rgb(20, 20, 20)),
            placeholder: Style::new().fg(Color::rgb(140, 140, 140)),
            cursor: Style::new()
                .fg(Color::rgb(255, 255, 255))
                .bg(Color::rgb(70, 110, 200)),
            field: Style::new().bg(Color::rgb(250, 250, 250)),
            ..FieldStyle::default()
        };
        let mut field = TextFieldState::with_text("abc");
        assert!(!field.is_focused());
        assert!(!field.input().is_focused());

        fn cursor_style(field: &mut TextFieldState, ticks: u64, style: &FieldStyle) -> Style {
            let mut buf = Buffer::new(12, 1);
            {
                let mut view = buf.view();
                field.render(&mut view, Rect::new(0, 0, 12, 1), ticks, style);
            }
            let cell = buf.cell(3, 0);
            assert_eq!(cell.ch, ' ');
            cell.style
        }

        // Unfocused enabled field: automatic gray static caret (placeholder ink
        // fill over the field background), visible at every tick.
        let expected_unfocused = Style::new()
            .fg(Color::rgb(250, 250, 250))
            .bg(Color::rgb(140, 140, 140));
        for ticks in [0, 5, 50] {
            let cell = cursor_style(&mut field, ticks, &style);
            assert_eq!(cell, expected_unfocused, "ticks={ticks}");
            assert_ne!(cell, style.cursor);
        }

        // Focused field: configured cursor style and blinking.
        field.set_focused(true);
        assert!(field.is_focused());
        assert!(field.input().is_focused());
        assert_eq!(cursor_style(&mut field, 0, &style), style.cursor);
        assert_ne!(cursor_style(&mut field, 5, &style), style.cursor);

        // Disabling clears focus and hides the caret entirely.
        field.set_enabled(false);
        assert!(!field.is_focused());
        let disabled = cursor_style(&mut field, 0, &style);
        assert_ne!(disabled, style.cursor);
        assert_ne!(disabled, expected_unfocused);
    }

    #[test]
    fn numeric_field_filters_validates_and_steps() {
        let mut field = NumericFieldState::new()
            .label("Cycle")
            .range(0.0, 10.0)
            .step(0.5)
            .allow_empty(false);
        assert_eq!(field.error(), Some(NumericError::Empty));
        let area = Rect::new(0, 0, 16, 3);
        let mut buf = Buffer::new(16, 3);
        {
            let mut view = buf.view();
            let style = FieldStyle::default();
            field.render(&mut view, area, 0, &style);
        }
        assert_eq!(field.field().error_text(), Some("Value is required"));

        field.set_text("1.5");
        assert!(field.is_valid());
        assert_eq!(field.value(), Some(1.5));
        assert!(!field.handle_key(key(Key::Char('a')), 0));
        assert!(field.handle_key(key(Key::Char('5')), 0));
        assert_eq!(field.text(), "1.55");
        assert_eq!(field.value(), Some(1.55));

        assert!(field.step_up());
        assert_eq!(field.text(), "2.05");
        assert!(field.step_down());
        assert_eq!(field.text(), "1.55");

        field.set_text("20");
        assert_eq!(field.error(), Some(NumericError::AboveMax(10.0)));
        assert_eq!(field.value(), None);
        let layout = field.layout(area);
        assert_eq!(layout.input, Rect::new(0, 1, 16, 1));
        assert_eq!(layout.message, Some(Rect::new(0, 2, 16, 1)));
        {
            let mut view = buf.view();
            let style = FieldStyle::default();
            field.render(&mut view, area, 0, &style);
        }
        assert_eq!(field.field().error_text(), Some("Must be <= 10"));

        // Setter clamps to bounds and clears the error.
        assert!(field.set_value(42.0));
        assert_eq!(field.text(), "10");
        assert!(field.is_valid());
        assert!(field.field().error_text().is_none());

        // Insert filters disallowed characters; invalid loaded text validates.
        assert!(field.insert("x-.5y"));
        assert_eq!(field.text(), "10-.5");
        assert_eq!(field.error(), Some(NumericError::Invalid));

        let mut unfiltered = NumericFieldState::new()
            .filter_input(false)
            .range(-5.0, 5.0)
            .allow_empty(true);
        unfiltered.set_text("abc");
        assert_eq!(unfiltered.error(), Some(NumericError::Invalid));
        unfiltered.set_text("-6");
        assert_eq!(unfiltered.error(), Some(NumericError::BelowMin(-5.0)));
        unfiltered.set_text(" -2.5 ");
        assert_eq!(unfiltered.value(), Some(-2.5));

        let mut positive = NumericFieldState::new().allow_negative(false);
        positive.set_text("-1");
        assert_eq!(positive.error(), Some(NumericError::BelowMin(0.0)));
        assert!(!positive.handle_key(key(Key::Char('-')), 0));

        let empty_ok = NumericFieldState::new();
        assert!(empty_ok.is_valid());
        assert_eq!(empty_ok.value(), None);
    }
}
