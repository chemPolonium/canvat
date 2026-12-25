//! Application model: backend-independent events, the `App` trait and shared
//! runtime types.
//!
//! # Example
//!
//! ```no_run
//! use canvat::{App, Context, Event, Key, Style, View};
//!
//! struct Counter {
//!     count: u32,
//! }
//!
//! impl App for Counter {
//!     fn update(&mut self, ctx: &mut Context, event: Event) {
//!         match event {
//!             Event::Tick => self.count += 1,
//!             Event::Key(key) if key.key == Key::Esc => ctx.quit(),
//!             _ => {}
//!         }
//!     }
//!
//!     fn draw(&mut self, view: &mut View<'_>) {
//!         view.print(0, 0, &format!("ticks: {}", self.count), Style::new());
//!     }
//! }
//!
//! // Run with `canvat::run_window_with(Counter { count: 0 }, config)`.
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::buffer::View;
use crate::rect::Rect;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
    fn GetStdHandle(std_handle: u32) -> *mut core::ffi::c_void;
}

/// Attach this process to the parent console on Windows (no-op on other
/// platforms).
///
/// Call this at the start of `main` in GUI-subsystem applications
/// (`#![cfg_attr(windows, windows_subsystem = "windows")]`) that also support
/// command-line modes. When launched from a console with no usable standard
/// handles, the process attaches to the parent console so `--help` and
/// command-line output reach that console; when launched by
/// double-clicking (no parent console), it fails harmlessly and **no console
/// window is created**. Existing redirected/inherited handles are left
/// untouched so output redirection keeps working.
pub fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
        const STD_ERROR_HANDLE: u32 = (-12i32) as u32;
        let valid = |h: *mut core::ffi::c_void| !h.is_null() && h as isize != -1;
        if !valid(GetStdHandle(STD_OUTPUT_HANDLE)) || !valid(GetStdHandle(STD_ERROR_HANDLE)) {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// A logical key (backend-independent).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Key {
    /// A printable character.
    Char(char),
    /// Enter / Return.
    Enter,
    /// Escape.
    Esc,
    /// Tab.
    Tab,
    /// Shift-Tab.
    BackTab,
    /// Backspace.
    Backspace,
    /// Delete.
    Delete,
    /// Insert.
    Insert,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Function key `F(n)`, `n` in `1..=24`.
    F(u8),
    /// Anything the backend does not map.
    Unknown,
}

/// A key press with modifiers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct KeyEvent {
    /// The key itself.
    pub key: Key,
    /// Control pressed.
    pub ctrl: bool,
    /// Alt pressed.
    pub alt: bool,
    /// Shift pressed.
    pub shift: bool,
}

impl KeyEvent {
    /// True if the event is the character `c` (case-insensitive for ASCII
    /// letters) without Ctrl or Alt.
    pub fn is_char(&self, c: char) -> bool {
        !self.ctrl
            && !self.alt
            && match self.key {
                Key::Char(ch) => {
                    ch == c
                        || (ch.is_ascii_alphabetic()
                            && c.is_ascii_alphabetic()
                            && ch.eq_ignore_ascii_case(&c))
                }
                _ => false,
            }
    }

    /// True if the event is Ctrl+`c`.
    pub fn is_ctrl(&self, c: char) -> bool {
        self.ctrl && !self.alt && matches!(self.key, Key::Char(ch) if ch.eq_ignore_ascii_case(&c))
    }
}

/// A mouse button.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MouseButton {
    /// Left button.
    Left,
    /// Right button.
    Right,
    /// Middle button.
    Middle,
}

/// What happened to the mouse.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MouseKind {
    /// Button pressed.
    Down(MouseButton),
    /// Button released.
    Up(MouseButton),
    /// Mouse moved with a button held.
    Drag(MouseButton),
    /// Mouse moved without a button held.
    Move,
    /// Wheel scrolled up.
    ScrollUp,
    /// Wheel scrolled down.
    ScrollDown,
    /// Horizontal wheel scrolled left.
    ScrollLeft,
    /// Horizontal wheel scrolled right.
    ScrollRight,
}

/// A mouse event in cell coordinates with optional sub-cell precision.
///
/// `x` / `y` are integer cell coordinates; the native window backend also
/// fills `x_frac` / `y_frac` from the pixel position within the cell
/// (`1/256` cell units). Use [`MouseEvent::fx`] / [`MouseEvent::fy`] for smooth
/// dragging (scrollbars, splitters) while cell-level hit testing can keep
/// using `x` / `y`. Synthetic events report integer cell coordinates with
/// both fractions set to `0`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct MouseEvent {
    /// Cell column.
    pub x: u16,
    /// Cell row.
    pub y: u16,
    /// Fractional horizontal offset within the cell in `1/256` cells
    /// (`0..=255`).
    pub x_frac: u8,
    /// Fractional vertical offset within the cell in `1/256` cells
    /// (`0..=255`).
    pub y_frac: u8,
    /// What happened.
    pub kind: MouseKind,
    /// Number of clicks for a press event (`1` single, `2` double); `0` for
    /// movement, drags and wheel events.
    pub clicks: u8,
    /// Control pressed.
    pub ctrl: bool,
    /// Alt pressed.
    pub alt: bool,
    /// Shift pressed.
    pub shift: bool,
    /// Signed horizontal wheel delta in standard wheel units (`120` = one
    /// notch; positive scrolls right). `0` for non-wheel events. Discrete
    /// [`MouseKind::ScrollLeft`] / [`MouseKind::ScrollRight`] events carry
    /// `±120`; precision-touchpad deltas are accumulated by the backend into
    /// whole steps using [`WindowConfig::wheel_lines_per_notch`](crate::WindowConfig::wheel_lines_per_notch).
    pub wheel_x: i16,
    /// Signed vertical wheel delta in standard wheel units (`120` = one notch;
    /// positive scrolls up/forward). `0` for non-wheel events. Discrete
    /// [`MouseKind::ScrollUp`] / [`MouseKind::ScrollDown`] events carry
    /// `±120`; precision-touchpad deltas are accumulated by the backend into
    /// whole steps using [`WindowConfig::wheel_lines_per_notch`](crate::WindowConfig::wheel_lines_per_notch).
    pub wheel_y: i16,
}

impl MouseEvent {
    /// Precise horizontal cell-space coordinate (`x + x_frac / 256`).
    pub fn fx(&self) -> f32 {
        self.x as f32 + self.x_frac as f32 / 256.0
    }

    /// Precise vertical cell-space coordinate (`y + y_frac / 256`).
    pub fn fy(&self) -> f32 {
        self.y as f32 + self.y_frac as f32 / 256.0
    }

    /// Horizontal wheel delta in notches (`wheel_x / 120`, positive right).
    pub fn wheel_notches_x(&self) -> f32 {
        self.wheel_x as f32 / 120.0
    }

    /// Vertical wheel delta in notches (`wheel_y / 120`, positive up).
    pub fn wheel_notches_y(&self) -> f32 {
        self.wheel_y as f32 / 120.0
    }
}

/// Something that happened, delivered to [`App::update`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Key press.
    Key(KeyEvent),
    /// Mouse action.
    Mouse(MouseEvent),
    /// Pasted text (window clipboard paste).
    Paste(String),
    /// IME composition (preedit) text changed (`Some` while composing,
    /// `None` when composition ends). Delivered by the native window backend,
    /// which hides the default IME composition window so the application can
    /// draw the preedit inline (for example with
    /// [`TextInputState::set_composition`](crate::TextInputState::set_composition)).
    Composition(Option<String>),
    /// Files were dropped onto the native window (Windows `WM_DROPFILES`).
    FilesDropped(Vec<PathBuf>),
    /// The native window lost activation/focus (for example the user switched
    /// to another application). Use this to dismiss transient overlays or
    /// commit pending edits.
    Blur,
    /// The user asked to close the native window (`WM_CLOSE`).
    ///
    /// Call [`Context::cancel_close`] while handling this event to keep the
    /// window open (for example after showing an unsaved-changes confirmation);
    /// otherwise the window closes after `update` returns.
    CloseRequested,
    /// A [`RepaintHandle::request_repaint`] call from any thread was received.
    ///
    /// Applications can use this to drain a background result channel and
    /// update their state; the backend also schedules a repaint for this frame.
    Wake,
    /// The character grid was resized to `(cols, rows)`.
    Resize(u16, u16),
    /// A periodic tick (see [`crate::WindowConfig::tick_rate`]).
    Tick,
}

/// Mouse pointer shape requested by the application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerShape {
    /// Default arrow pointer.
    #[default]
    Arrow,
    /// Text selection I-beam pointer.
    IBeam,
    /// Clickable link hand pointer.
    Hand,
    /// Crosshair pointer.
    Crosshair,
    /// Busy/wait pointer.
    Wait,
    /// Horizontal resize pointer (left-right arrows) for vertical dividers
    /// and table column resizing (`IDC_SIZEWE`).
    ResizeHorizontal,
    /// Vertical resize pointer (up-down arrows) for horizontal dividers/row
    /// resizing (`IDC_SIZENS`).
    ResizeVertical,
    /// Four-way resize pointer (left-right/up-down arrows) for free 2D or
    /// corner resize handles (`IDC_SIZEALL`).
    ResizeAll,
    /// Hide the system pointer over the window.
    Hidden,
}

/// Which resize axes a pointer target allows.
///
/// Used with [`pointer_shape`] to derive a [`PointerShape`] from modifier
/// constraints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResizeAxes {
    /// Horizontal resizing only (left/right).
    Horizontal,
    /// Vertical resizing only (up/down).
    Vertical,
    /// Free two-axis resizing (all four directions).
    Both,
}

impl PointerShape {
    /// Resolve the pointer shape for allowed resize `axes` and modifier keys.
    ///
    /// This is a method-form alias for [`pointer_shape`].
    pub const fn for_resize_axes(axes: ResizeAxes, ctrl: bool, shift: bool) -> Self {
        pointer_shape(axes, ctrl, shift)
    }
}

/// Resolve a resize [`PointerShape`] from allowed resize `axes` and modifier
/// keys.
///
/// - [`ResizeAxes::Horizontal`] always yields
///   [`PointerShape::ResizeHorizontal`]; [`ResizeAxes::Vertical`] always
///   yields [`PointerShape::ResizeVertical`]. `ctrl` / `shift` do not change
///   single-axis handles.
/// - [`ResizeAxes::Both`] yields [`PointerShape::ResizeAll`] with no
///   modifiers. Holding `ctrl` locks horizontal movement and yields
///   [`PointerShape::ResizeVertical`] (up/down only); holding `shift` locks
///   vertical movement and yields [`PointerShape::ResizeHorizontal`]
///   (left/right only); holding both cancels the single-axis constraint and
///   yields [`PointerShape::ResizeAll`].
pub const fn pointer_shape(axes: ResizeAxes, ctrl: bool, shift: bool) -> PointerShape {
    match axes {
        ResizeAxes::Horizontal => PointerShape::ResizeHorizontal,
        ResizeAxes::Vertical => PointerShape::ResizeVertical,
        ResizeAxes::Both => match (ctrl, shift) {
            (true, false) => PointerShape::ResizeVertical,
            (false, true) => PointerShape::ResizeHorizontal,
            _ => PointerShape::ResizeAll,
        },
    }
}

/// A cloneable, thread-safe handle that wakes the backend event loop and
/// requests a repaint.
///
/// Obtain one with [`Context::repaint_handle`] and move clones to background
/// threads. Each request causes the backend to deliver [`Event::Wake`] and
/// schedule a frame; requests are coalesced while one is already pending. No
/// periodic [`Event::Tick`] is required to see background progress.
#[derive(Clone)]
pub struct RepaintHandle {
    request: Arc<dyn Fn() + Send + Sync>,
}

impl RepaintHandle {
    /// Create a handle backed by an arbitrary wake callback.
    pub fn new<F>(request: F) -> Self
    where
        F: Fn() + Send + Sync + 'static,
    {
        Self {
            request: Arc::new(request),
        }
    }

    /// Create a no-op handle (used by contexts without an event loop).
    pub fn noop() -> Self {
        Self::new(|| {})
    }

    /// Wake the event loop and request a repaint. Safe to call from any thread.
    pub fn request_repaint(&self) {
        (self.request)();
    }
}

impl Default for RepaintHandle {
    fn default() -> Self {
        Self::noop()
    }
}

impl fmt::Debug for RepaintHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RepaintHandle")
    }
}

/// Mutable runtime state handed to [`App::update`].
#[derive(Clone, Debug)]
pub struct Context {
    /// Set to `false` (or call [`Context::quit`]) to stop the event loop.
    pub running: bool,
    /// Number of ticks delivered so far.
    pub ticks: u64,
    /// Current grid width in cells.
    pub width: u16,
    /// Current grid height in cells.
    pub height: u16,
    /// Pending clipboard content requested by the application.
    pub(crate) clipboard: Option<String>,
    /// Pending pointer shape change requested by the application.
    pub(crate) cursor: Option<PointerShape>,
    /// Pending window clear/letterbox background color change.
    pub(crate) background: Option<crate::Color>,
    /// Pending fullscreen toggle requested by the application.
    pub(crate) fullscreen: Option<bool>,
    /// Pending window title change requested by the application.
    pub(crate) title: Option<String>,
    /// Set by [`Context::cancel_close`] during [`Event::CloseRequested`].
    pub(crate) close_cancelled: bool,
    /// Backend wake/repaint callback.
    pub(crate) repaint: RepaintHandle,
    /// Raw native window handle (`HWND` as `usize`) when available.
    pub(crate) window_handle: Option<usize>,
    /// Framework-owned chrome rows above the application grid (0 or 1 in
    /// borderless standalone-strip mode; 0 in integrated borderless/framed/
    /// fullscreen modes).
    pub(crate) titlebar_rows: u16,
    /// Framework window-controls rectangle in application-grid coordinates
    /// (integrated borderless mode only, not fullscreen).
    pub(crate) window_controls_rect: Option<Rect>,
    /// Application-defined persisted `key=value` entries loaded from
    /// [`WindowConfig::state_path`](crate::WindowConfig::state_path) and
    /// saved back together with the placement on window exit.
    pub(crate) state_values: BTreeMap<String, String>,
}

/// Keys in the shared window state file reserved for [`WindowPlacement`].
pub(crate) fn is_reserved_state_key(key: &str) -> bool {
    matches!(key, "x" | "y" | "cols" | "rows" | "maximized")
}

impl Context {
    #[allow(dead_code)]
    pub(crate) fn new(width: u16, height: u16) -> Self {
        Self {
            running: true,
            ticks: 0,
            width,
            height,
            clipboard: None,
            cursor: None,
            background: None,
            fullscreen: None,
            title: None,
            close_cancelled: false,
            repaint: RepaintHandle::noop(),
            window_handle: None,
            titlebar_rows: 0,
            window_controls_rect: None,
            state_values: BTreeMap::new(),
        }
    }

    /// Request the backend to copy `text` to the system clipboard.
    ///
    /// The window backend writes `CF_UNICODETEXT`.
    pub fn set_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard = Some(text.into());
    }

    #[allow(dead_code)]
    pub(crate) fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// Request the mouse pointer shape over the window.
    pub fn set_cursor(&mut self, shape: PointerShape) {
        self.cursor = Some(shape);
    }

    /// Reset the requested mouse pointer shape to the default
    /// [`PointerShape::Arrow`]. Useful after ending a drag, on window blur or
    /// when closing a table/popup that requested a resize cursor.
    pub fn reset_cursor(&mut self) {
        self.cursor = Some(PointerShape::Arrow);
    }

    #[allow(dead_code)]
    pub(crate) fn take_cursor(&mut self) -> Option<PointerShape> {
        self.cursor.take()
    }

    /// Request the window clear / letterbox background color used for pixels
    /// outside the character grid when the client area is larger than the
    /// whole-cell grid (for example fullscreen/maximized with a non-integer
    /// cell fit). Cells whose background is `Color::Reset` also resolve to
    /// this color when drawn by the native window backend. Changing it
    /// triggers a full window repaint so no stale color remains at the
    /// exposed edges; `Color::Reset` restores the framework default
    /// background.
    pub fn set_background_color(&mut self, color: crate::Color) {
        self.background = Some(color);
    }

    #[allow(dead_code)]
    pub(crate) fn take_background_color(&mut self) -> Option<crate::Color> {
        self.background.take()
    }

    /// Request toggling borderless fullscreen mode.
    pub fn set_fullscreen(&mut self, enabled: bool) {
        self.fullscreen = Some(enabled);
    }

    #[allow(dead_code)]
    pub(crate) fn take_fullscreen(&mut self) -> Option<bool> {
        self.fullscreen.take()
    }

    /// Request a native window title change.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = Some(title.into());
    }

    #[allow(dead_code)]
    pub(crate) fn take_title(&mut self) -> Option<String> {
        self.title.take()
    }

    /// Keep the window open in response to [`Event::CloseRequested`].
    ///
    /// Without this call the window closes after `update` returns.
    pub fn cancel_close(&mut self) {
        self.close_cancelled = true;
    }

    /// Obtain a thread-safe handle that wakes the event loop and requests a
    /// repaint, delivering [`Event::Wake`].
    pub fn repaint_handle(&self) -> RepaintHandle {
        self.repaint.clone()
    }

    #[allow(dead_code)]
    pub(crate) fn set_repaint_handle(&mut self, handle: RepaintHandle) {
        self.repaint = handle;
    }

    /// Raw native window handle (`HWND` as `usize`) when running in the
    /// Windows window backend (`None` on other platforms).
    ///
    /// Useful for parenting native modal dialogs or other Win32 APIs.
    pub fn raw_window_handle(&self) -> Option<usize> {
        self.window_handle
    }

    #[allow(dead_code)]
    pub(crate) fn set_window_handle(&mut self, handle: Option<usize>) {
        self.window_handle = handle;
    }

    /// Number of framework-owned titlebar rows reserved above the application
    /// grid (`1` only in `BorderlessChrome::Standalone` mode; `0` in the
    /// default integrated borderless mode, `BorderlessChrome::None`, framed
    /// windows and fullscreen).
    ///
    /// Reserved rows are outside the application's character grid:
    /// [`Context::height`] and [`App::draw`] coordinates start at application
    /// row `0` *below* any reserved strip. In integrated mode row `0` is the
    /// window's top row and no extra row is reserved.
    pub const fn titlebar_rows(&self) -> u16 {
        self.titlebar_rows
    }

    /// Rectangle reserved by the framework's window controls in the
    /// application grid, or `None` when controls are not overlaid on the app
    /// grid (framed windows, fullscreen, standalone strip mode, or disabled
    /// chrome).
    ///
    /// In integrated borderless mode this is the top-right row-0 area covered
    /// by Minimize / Maximize-Restore / Close (for example
    /// `Rect::new(width - 9, 0, 9, 1)` when `width >= 9`); layout row-0 menus
    /// and draggable caption rectangles around this reserved rectangle. Click
    /// hit-testing and drawing for these cells are owned by the framework.
    pub const fn window_controls_rect(&self) -> Option<Rect> {
        self.window_controls_rect
    }

    /// Width in cells of [`Context::window_controls_rect`] (`0` when no
    /// integrated controls overlay the application grid).
    pub const fn window_controls_width(&self) -> u16 {
        match self.window_controls_rect {
            Some(rect) => rect.w,
            None => 0,
        }
    }

    /// Read an application-defined persisted state value loaded from
    /// [`WindowConfig::state_path`](crate::WindowConfig::state_path).
    ///
    /// Values are available from the first `App::update` (before the first
    /// frame/draw), so applications can apply settings such as `"theme"`
    /// without flashing defaults. Updates made with
    /// [`Context::set_state_value`] are written back into the same state file
    /// as the window placement on normal window exit. Reserved window
    /// placement keys (`x`, `y`, `cols`, `rows`, `maximized`) are ignored
    /// here and return `None`.
    pub fn state_value(&self, key: &str) -> Option<&str> {
        if is_reserved_state_key(key) || key.is_empty() {
            None
        } else {
            self.state_values.get(key).map(String::as_str)
        }
    }

    /// Set or replace an application-defined persisted state value that will
    /// be saved into the shared [`WindowConfig::state_path`](crate::WindowConfig::state_path)
    /// file alongside the placement on window exit. Returns the previous
    /// value for `key`, if any. Empty/reserved placement keys are ignored and
    /// return `None`.
    ///
    /// Keys/values should be single-line (no `\n`/`\r`); keys should not
    /// contain `=` and are trimmed on reload.
    pub fn set_state_value(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Option<String> {
        let key = key.into();
        if key.is_empty() || is_reserved_state_key(&key) {
            return None;
        }
        self.state_values.insert(key, value.into())
    }

    /// Remove an application-defined persisted state key. Returns the
    /// previous value, if any.
    pub fn remove_state_value(&mut self, key: &str) -> Option<String> {
        if is_reserved_state_key(key) {
            None
        } else {
            self.state_values.remove(key)
        }
    }

    /// Iterate over all application-defined persisted state key/value pairs
    /// (never includes reserved placement keys). Sorted by key.
    pub fn state_values(&self) -> impl Iterator<Item = (&str, &str)> {
        self.state_values
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// Current grid size as `(width, height)` in cells.
    #[inline]
    pub const fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    /// Ask the backend to exit after this event.
    pub fn quit(&mut self) {
        self.running = false;
    }
}

/// The application interface implemented by users of the framework.
pub trait App {
    /// Handle one event: update application state.
    ///
    /// The backend presents the result through [`App::draw`]. The window
    /// backend defers drawing to the next `WM_PAINT`, so several updates can
    /// be coalesced into a single frame; never assume `draw` runs immediately
    /// inside `update`.
    fn update(&mut self, ctx: &mut Context, event: Event);

    /// Build the current frame into `view`.
    ///
    /// `view` is a freshly cleared blank buffer sized to the current grid.
    /// Called whenever the backend wants to present a new frame (for the
    /// window backend when a paint is processed, coalescing updates and
    /// skipping unchanged frames where possible).
    fn draw(&mut self, view: &mut View<'_>);
}

/// Normalize a configured tick interval; zero means the 100 ms default.
#[allow(dead_code)]
pub(crate) fn tick_interval(rate: Duration) -> Duration {
    if rate.is_zero() {
        Duration::from_millis(100)
    } else {
        rate
    }
}
