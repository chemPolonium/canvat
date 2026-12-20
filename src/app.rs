//! Application model: backend-independent events, the `App` trait and the
//! runtime configuration shared by the terminal and window backends.

use std::time::Duration;

use crate::buffer::View;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
    fn GetStdHandle(std_handle: u32) -> *mut core::ffi::c_void;
}

/// Attach this process to the parent terminal's console on Windows (no-op on
/// other platforms).
///
/// Call this at the start of `main` in GUI-subsystem applications
/// (`#![cfg_attr(windows, windows_subsystem = "windows")]`) that also support
/// command-line or terminal modes. When launched from a terminal with no
/// usable standard handles, the process attaches to the parent console so
/// `--help`, `--dump` and terminal output reach that terminal; when launched
/// by double-clicking (no parent console), it fails harmlessly and **no
/// console window is created**. Existing redirected/inherited handles are
/// left untouched so output redirection keeps working.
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
}

/// A mouse event in cell coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct MouseEvent {
    /// Cell column.
    pub x: u16,
    /// Cell row.
    pub y: u16,
    /// What happened.
    pub kind: MouseKind,
    /// Control pressed.
    pub ctrl: bool,
    /// Alt pressed.
    pub alt: bool,
    /// Shift pressed.
    pub shift: bool,
}

/// Something that happened, delivered to [`App::update`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Key press.
    Key(KeyEvent),
    /// Mouse action.
    Mouse(MouseEvent),
    /// Pasted text (terminal bracketed paste or window clipboard paste).
    Paste(String),
    /// IME composition (preedit) text changed (`Some` while composing,
    /// `None` when composition ends). Delivered by the native window backend,
    /// which hides the default IME composition window so the application can
    /// draw the preedit inline (for example with
    /// [`TextInputState::set_composition`](crate::TextInputState::set_composition)).
    Composition(Option<String>),
    /// The character grid was resized to `(cols, rows)`.
    Resize(u16, u16),
    /// A periodic tick (see [`RuntimeConfig::tick_rate`]).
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
    /// Hide the system pointer over the window.
    Hidden,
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
    /// Pending fullscreen toggle requested by the application.
    pub(crate) fullscreen: Option<bool>,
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
            fullscreen: None,
        }
    }

    /// Request the backend to copy `text` to the system clipboard.
    ///
    /// The window backend writes `CF_UNICODETEXT`; the terminal backend emits
    /// an OSC 52 sequence on a best-effort basis.
    pub fn set_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard = Some(text.into());
    }

    #[allow(dead_code)]
    pub(crate) fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// Request the mouse pointer shape over the window (window backend;
    /// terminal ignores it).
    pub fn set_cursor(&mut self, shape: PointerShape) {
        self.cursor = Some(shape);
    }

    #[allow(dead_code)]
    pub(crate) fn take_cursor(&mut self) -> Option<PointerShape> {
        self.cursor.take()
    }

    /// Request toggling borderless fullscreen mode (window backend; terminal
    /// ignores it).
    pub fn set_fullscreen(&mut self, enabled: bool) {
        self.fullscreen = Some(enabled);
    }

    #[allow(dead_code)]
    pub(crate) fn take_fullscreen(&mut self) -> Option<bool> {
        self.fullscreen.take()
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
    /// terminal backend after any dirty update; for the window backend when a
    /// paint is processed, coalescing updates and skipping unchanged frames
    /// where possible).
    fn draw(&mut self, view: &mut View<'_>);
}

/// Runtime options for the terminal backend
/// ([`crate::run_terminal_with`] / [`crate::run_terminal`]).
///
/// The native window backend uses `WindowConfig` instead.
#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    /// Time between [`Event::Tick`] events. Default: 100 ms. A zero duration
    /// is treated as the default 100 ms.
    pub tick_rate: Duration,
    /// Enable mouse reporting (terminal backend). Default: `true`.
    pub mouse: bool,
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

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            tick_rate: Duration::from_millis(100),
            mouse: true,
        }
    }
}

impl RuntimeConfig {
    /// Set the tick interval.
    pub fn tick_rate(mut self, tick_rate: Duration) -> Self {
        self.tick_rate = tick_rate;
        self
    }

    /// Enable or disable mouse events.
    pub fn mouse(mut self, mouse: bool) -> Self {
        self.mouse = mouse;
        self
    }
}
