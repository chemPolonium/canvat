//! Native Win32 window backend powered by **Direct2D + DirectWrite**.
//!
//! The window is a pure character grid: it is sized in whole cells, input is
//! reported in cell coordinates, and everything is drawn from the [`Buffer`]:
//!
//! * cell backgrounds and grid rules are Direct2D filled rectangles,
//! * cell text is laid out and rendered by DirectWrite, preferring Sarasa
//!   Fixed SC (including its CJK glyphs); when unavailable it falls back to a
//!   primary monospace chain (Consolas / Cascadia Mono / Cascadia Code /
//!   JetBrains Mono / Courier New) with CJK fallback explicitly mapped to an
//!   ordinary sans-serif family (SimHei / Microsoft YaHei / NSimSun / SimSun /
//!   MS Gothic) aligned to the primary baseline,
//! * block-element glyphs (half blocks, quadrants) and Braille dot glyphs are
//!   Direct2D vector rectangles / dots (independent of font glyph coverage),
//! * [`crate::vector`] layers are converted to real Direct2D path geometries
//!   (lines, polygons, quadratic/cubic Béziers) and filled/stroked natively
//!   with hardware anti-aliasing — no cells or software pixel buffers involved.
//!
//! Rendering is incremental: the window keeps a retained Direct2D target and
//! diffs each new [`Buffer`] against the last presented frame. Unchanged
//! frames skip drawing entirely; changed cells (including vector-layer clip
//! rectangles) are coalesced into a few padded dirty rectangles and only
//! those regions are repainted. Full redraws happen on first paint, resize,
//! DPI change, rule changes, expose, device loss, or when most of the grid
//! changed. Text is drawn with batched DirectWrite glyph runs grouped by font
//! variant and color, falling back to cached text layouts for glyphs outside
//! the primary face. `App::draw` is deferred to `WM_PAINT`, so bursts of
//! updates coalesce into a single frame build.
//!
//! No GDI drawing APIs are used. Presentation is handled by an
//! `ID2D1HwndRenderTarget` (hardware-accelerated where available, WARP
//! software rasterizer as fallback).
//!
//! DPI awareness is enabled by default (per-monitor v2): [`WindowConfig::font_height`]
//! is specified in logical pixels at 96 DPI and scaled to the display DPI
//! (DirectWrite font size), and moving the window to a monitor with another
//! DPI rebuilds text formats/metrics via `WM_DPICHANGED` while keeping
//! whole-cell sizing. Use [`WindowConfig::dpi_aware`] to opt out.
//!
//! Resizing the window snaps its client area to whole character cells and
//! sends [`Event::Resize`]: while the window is not maximized, the client
//! area is always exactly an integer multiple of the character cell size
//! (`cols × cell_w` by `rows × cell_h`), whether the resize came from dragging
//! a border, Windows Snap, or `SetWindowPos`. Maximized windows fill the
//! screen and render as many whole cells as fit.
//!
//! IME input is rendered inline in the character grid: the backend hides the
//! default small composition window, reads the IME composition string and
//! delivers [`Event::Composition`] so the application can draw the preedit
//! with its own font (done automatically by
//! [`crate::TextInputState::set_composition`] + [`crate::TextInputState::render`]).
//! Result strings are committed as character events. The native candidate
//! window stays enabled and follows the anchor cell reported by
//! [`crate::View::set_ime_position`] through `ImmSetCompositionWindow` and
//! `ImmSetCandidateWindow`.
//!
//! Opening a window also detaches a console window owned solely by this
//! process (for example a console-subsystem executable started from Explorer),
//! so no command-line window steals focus; a console shared with a parent
//! terminal is left intact.
//!
//! Window lifecycle and events: `Context::set_title` updates the native title
//! bar; `WM_CLOSE` delivers [`Event::CloseRequested`] unless
//! `Context::cancel_close` keeps the window open; `WindowConfig::maximized`
//! starts maximized, while `WindowConfig::placement` / `WindowConfig::state_path`
//! restore and persist [`WindowPlacement`] (position, whole-cell size and
//! maximized state); the same `WindowConfig::state_path` file also stores
//! application keys ([`PersistedState::load`] before `run_window_with`,
//! [`Context::state_value`] / [`Context::set_state_value`] at runtime, saved
//! with placement on exit); `WindowConfig::icon_path` /
//! [`WindowConfig::icon_resource`] load the window/taskbar icon;
//! `WM_DROPFILES` delivers [`Event::FilesDropped`]; `WM_*DBLCLK` sets
//! `MouseEvent::clicks = 2` and button presses capture the mouse until
//! release; `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` deltas are accumulated so
//! precision-touchpad high-resolution wheel messages emit whole scroll steps
//! at a configurable rate (`WindowConfig::wheel_lines_per_notch`), including
//! horizontal `ScrollLeft` / `ScrollRight` events;
//! `Context::repaint_handle()` posts a coalesced wake message that
//! dispatches [`Event::Wake`] and schedules a repaint from any thread.
//!
//! Borderless mode (`WindowConfig::borderless(true)`) keeps the native
//! `WS_OVERLAPPEDWINDOW` top-level frame style (caption, thick frame, min/max
//! boxes, system menu) so Windows 10/11 DWM keeps its native non-client
//! rendering: rounded corners, thin border, drop shadow, resize borders and
//! native snap / minimize / maximize animations. `WM_NCCALCSIZE` returns `0`
//! for the client area so the native caption is hidden and the client covers
//! the whole window; DWM attributes request non-client rendering, Win11
//! rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`, square
//! when maximized/fullscreen) and a 1px frame extension to preserve the
//! shadow/border. Custom `WM_NCHITTEST` supplies caption hit-testing (native
//! move, drag-to-top maximize, edge snap, double-click maximize/restore) and
//! edge/corner resize hit-testing. When maximized, `WM_NCCALCSIZE` pins the
//! client rectangle to the monitor work area (compensating the invisible
//! resize-border overhang of a native maximized frame) so app row 0, window
//! controls, the bottom row and the taskbar remain fully visible; the native
//! frame is restored on un-maximize. The default
//! [`BorderlessChrome::Integrated`] mode reserves **no** extra row: the
//! application's `Context::width × Context::height` grid and row `0` are the
//! window's full top row and `Context::titlebar_rows() == 0`. The framework
//! overlays the Minimize / Maximize-Restore (glyph follows `IsZoomed`) /
//! Close vector controls in the top-right of application row 0 (query
//! [`Context::window_controls_rect`] / [`View::window_controls_rect`], e.g.
//! the rightmost 9 cells), consuming their clicks before the app. Controls
//! leave the app-drawn row-0 cells untouched in their normal state and
//! sample the app's row-0 background/foreground style, deriving hover /
//! pressed feedback from it so the merged bar blends with the app's menu bar.
//! The app marks empty row-0 rectangles as caption drag regions with
//! [`View::add_window_drag_rect`] / [`View::set_window_drag_rect`]; registered
//! cells use native caption move/snap/double-click maximize, while
//! unregistered cells (menus) remain normal app hover/click cells.
//! [`BorderlessChrome::Standalone`] keeps the optional framework-owned
//! one-row ([`BORDERLESS_TITLEBAR_ROWS`]) caption strip **above** the app grid
//! with its title/background/separator and buttons;
//! [`BorderlessChrome::None`] draws no chrome but keeps borderless resize
//! edges. Closing always posts `WM_CLOSE` so [`Event::CloseRequested`] /
//! `Context::cancel_close` works; Minimize uses OS minimize; Maximize/Restore
//! uses the native maximized state to the monitor work area
//! (`WM_GETMINMAXINFO`) with restore rect/min-size/DPI/whole-cell snapping
//! preserved. Fullscreen hides controls/chrome (`titlebar_rows() == 0`) and
//! gives the app the full monitor grid; exiting fullscreen restores them.
//! `WindowPlacement` still stores the app content `cols × rows` and normal
//! outer position.
//!
//! The same Direct2D + DirectWrite drawing path can be used without a window:
//! [`render_buffer`] renders a [`Buffer`] into an RGBA [`crate::Image`] using
//! [`RenderOptions`], and with the `image` feature [`render_buffer_png`] /
//! [`save_buffer_png`] encode and write PNG files. This is intended for
//! screenshots and exports from headless/CLI contexts.

use std::cell::{Cell as StdCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::{ManuallyDrop, size_of};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{FALSE, HWND as D2DHWND, TRUE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_BEZIER_SEGMENT,
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
    D2D1_FILL_MODE_ALTERNATE, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS, D2D1_QUADRATIC_BEZIER_SEGMENT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_DEFAULT, D2D1CreateFactory, ID2D1Brush,
    ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN, DWRITE_LINE_METRICS, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteFontCollection, IDWriteFontFace, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC as D2dHdc;
use windows::core::{HSTRING, PCWSTR};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMNCRP_ENABLED, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME,
    VK_INSERT, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetWindowRect, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZENS, IDC_SIZEWE, IDC_WAIT,
    IsIconic, IsZoomed, LoadCursorW, MINMAXINFO, MSG, NCCALCSIZE_PARAMS, PostMessageW,
    PostQuitMessage, SIZE_MAXIMIZED, SPI_GETWORKAREA, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOW, SW_SHOWMAXIMIZED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetCursor, SetTimer,
    SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage, UnregisterClassW, WM_CLOSE,
    WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE,
    WM_SIZING, WM_SYSKEYDOWN, WM_TIMER, WMSZ_BOTTOMLEFT, WMSZ_LEFT, WMSZ_TOP, WMSZ_TOPLEFT,
    WMSZ_TOPRIGHT, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

use crate::app::{
    App, Context, Event, Key, KeyEvent, MouseButton, MouseEvent, MouseKind, PointerShape,
    RepaintHandle, is_reserved_state_key, tick_interval,
};
use crate::big_text::{BigTextFit, BigTextLayer};
use crate::buffer::{Buffer, Cell, View, char_width};
use crate::image::Image;
use crate::lines::Line;
use crate::rect::{Align, Rect, VAlign};
use crate::style::{Mods, Style};
use crate::text_layer::TextLayer;
use crate::vector::{Fill, Path, PathCmd, Stroke, VectorLayer, VectorOp};

// Minimal window-class registration without disabling GDI-only bindings.
#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: *mut core::ffi::c_void,
    h_cursor: *mut core::ffi::c_void,
    hbr_background: *mut core::ffi::c_void,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: *mut core::ffi::c_void,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(wc: *const WndClassExW) -> u16;
    // `WM_PAINT` validation without pulling in any GDI drawing bindings.
    fn InvalidateRect(hwnd: HWND, prect: *const RECT, berase: i32) -> i32;
    fn ValidateRect(hwnd: HWND, prect: *const RECT) -> i32;
    // Screen-to-client conversion for mouse wheel events (client buttons and
    // movement already carry client coordinates).
    fn ScreenToClient(hwnd: HWND, point: *mut POINT) -> i32;
    // Clipboard text read/write.
    fn OpenClipboard(owner: HWND) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> *mut core::ffi::c_void;
    fn SetClipboardData(format: u32, memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    // Fullscreen and monitor geometry.
    fn MonitorFromWindow(hwnd: HWND, flags: u32) -> *mut core::ffi::c_void;
    fn GetMonitorInfoW(monitor: *mut core::ffi::c_void, info: *mut MonitorInfo) -> i32;
    fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    // Window title, icon and mouse capture.
    fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
    fn LoadImageW(
        hinst: HINSTANCE,
        name: *const u16,
        ty: u32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> *mut core::ffi::c_void;
    fn DestroyIcon(icon: *mut core::ffi::c_void) -> i32;
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> i32;
    fn GetCursorPos(point: *mut POINT) -> i32;
    fn TrackMouseEvent(event: *mut TrackMouseEventData) -> i32;
}

#[repr(C)]
struct TrackMouseEventData {
    cb_size: u32,
    dw_flags: u32,
    hwnd_track: HWND,
    dw_hover_time: u32,
}

const TME_LEAVE: u32 = 0x0000_0002;
const WM_NCHITTEST: u32 = 0x0084;
const WM_NCLBUTTONDBLCLK: u32 = 0x00A3;
const WM_NCMOUSEMOVE: u32 = 0x00A0;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_NCCALCSIZE: u32 = 0x0083;

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragAcceptFiles(hwnd: HWND, accept: i32);
    fn DragQueryFileW(hdrop: *mut core::ffi::c_void, file: u32, buf: *mut u16, cch: u32) -> u32;
    fn DragFinish(hdrop: *mut core::ffi::c_void);
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: RECT,
    rc_work: RECT,
    flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut core::ffi::c_void;
    fn GlobalFree(handle: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn GlobalLock(handle: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn GlobalUnlock(handle: *mut core::ffi::c_void) -> i32;
    fn GlobalSize(handle: *mut core::ffi::c_void) -> usize;
    // Console window management for console-subsystem binaries.
    fn GetConsoleWindow() -> HWND;
    fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    fn FreeConsole() -> i32;
}

#[repr(C)]
struct CompositionForm {
    style: u32,
    current_pos: POINT,
    area: RECT,
}

#[repr(C)]
struct CandidateForm {
    index: u32,
    style: u32,
    current_pos: POINT,
    area: RECT,
}

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmGetContext(hwnd: HWND) -> *mut core::ffi::c_void;
    fn ImmReleaseContext(hwnd: HWND, himc: *mut core::ffi::c_void) -> i32;
    fn ImmSetCompositionWindow(himc: *mut core::ffi::c_void, form: *const CompositionForm) -> i32;
    fn ImmSetCandidateWindow(himc: *mut core::ffi::c_void, form: *const CandidateForm) -> i32;
    fn ImmGetCompositionStringW(
        himc: *mut core::ffi::c_void,
        index: u32,
        buf: *mut core::ffi::c_void,
        len: u32,
    ) -> i32;
}

const TIMER_ID: usize = 1;
const WM_PASTE: u32 = 0x0302;
const WM_CHAR: u32 = 0x0102;
const WM_IME_CHAR: u32 = 0x0286;
const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
const WM_IME_COMPOSITION: u32 = 0x010F;
const WM_IME_SETCONTEXT: u32 = 0x0281;
const WM_UNICHAR: u32 = 0x0109;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONDBLCLK: u32 = 0x0206;
const WM_MBUTTONDBLCLK: u32 = 0x0209;
const WM_DROPFILES: u32 = 0x0233;
const WM_ACTIVATE: u32 = 0x0006;
const WM_CANVAT_WAKE: u32 = 0x8001;
const WA_INACTIVE: u32 = 0;
const CS_DBLCLKS: u32 = 0x0008;
const IMAGE_ICON: u32 = 1;
const LR_LOADFROMFILE: u32 = 0x0010;
const LR_DEFAULTSIZE: u32 = 0x0040;
const CFS_POINT: u32 = 0x0002;
const CFS_EXCLUDE: u32 = 0x0080;
const GCS_COMPSTR: u32 = 0x0008;
const GCS_RESULTSTR: u32 = 0x0800;
const ISC_SHOWUICOMPOSITIONWINDOW: u32 = 0x8000_0000;
const CF_UNICODETEXT: u32 = 13;
const GWL_STYLE: i32 = -16;
const SWP_FRAMECHANGED: u32 = 0x0020;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const DEFAULT_FG: (u8, u8, u8) = (226, 228, 232);
const DEFAULT_BG: (u8, u8, u8) = (11, 13, 17);
const DEFAULT_RULE: (u8, u8, u8) = (100, 112, 132);
const DEFAULT_VECTOR_COLOR: (u8, u8, u8) = (230, 232, 236);
const TEXT_CACHE_CAP: usize = 4096;
const GEOM_CACHE_CAP: usize = 1024;
const BIG_TEXT_CACHE_CAP: usize = 512;
/// Standard Windows wheel notch delta (`WHEEL_DELTA`).
const WHEEL_DELTA: f32 = 120.0;
const WHEEL_DELTA_I16: i16 = 120;

/// Preferred primary monospace families: Sarasa Fixed SC first (covers both
/// Latin and CJK consistently); otherwise the Consolas-based chain with the
/// explicit CJK fallback below.
const FONT_CANDIDATES: [&str; 6] = [
    "Sarasa Fixed SC",
    "Consolas",
    "Cascadia Mono",
    "Cascadia Code",
    "JetBrains Mono",
    "Courier New",
];

/// Preferred CJK fallback families (ordinary sans-serif / Heiti first).
const CJK_FONT_CANDIDATES: [&str; 5] = [
    "SimHei",
    "Microsoft YaHei",
    "NSimSun",
    "SimSun",
    "MS Gothic",
];

/// Horizontal width in cells of one borderless chrome control button.
pub const BORDERLESS_CONTROL_CELLS: u16 = 3;

/// Total cell width of the three borderless window controls
/// (Minimize + Maximize/Restore + Close) when enough window width is present.
pub const BORDERLESS_CONTROLS_WIDTH: u16 = BORDERLESS_CONTROL_CELLS * 3;

/// How borderless window chrome is presented.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderlessChrome {
    /// Integrated merged mode (default for [`WindowConfig::borderless`]):
    /// no extra titlebar row is reserved (`Context::titlebar_rows() == 0`);
    /// Minimize / Maximize-Restore / Close are drawn over the application's
    /// own row 0 at the top-right (queried with
    /// [`Context::window_controls_rect`] / [`View::window_controls_rect`]) and
    /// blend with the app-drawn row-0 background/style. The app registers
    /// empty row-0 rectangles as draggable caption regions with
    /// [`View::add_window_drag_rect`] / [`View::set_window_drag_rect`];
    /// unregistered cells remain normal app cells (menu hover/click).
    #[default]
    Integrated,
    /// Standalone framework-owned caption strip: reserves
    /// [`BORDERLESS_TITLEBAR_ROWS`] extra row(s) **above** the application
    /// grid with title, background, separator and the three controls.
    Standalone,
    /// No framework titlebar strip or window-control buttons are drawn/hit;
    /// borderless edge/corner resizing remains available for apps providing
    /// their own chrome.
    None,
}

/// Number of framework-owned caption/titlebar rows reserved above the
/// application grid in [`BorderlessChrome::Standalone`] mode (also reported
/// by [`Context::titlebar_rows`]; always `0` in integrated mode).
pub const BORDERLESS_TITLEBAR_ROWS: u16 = 1;

/// How CJK fallback glyphs are sized and positioned within their two-cell
/// span.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CjkSizing {
    /// Scale the CJK fallback font so one em fills exactly two character
    /// cells (no extra inter-character gap).
    #[default]
    Fill,
    /// Keep the CJK fallback at the primary font size and center each glyph
    /// in its two-cell span.
    Center,
    /// Keep the CJK fallback at the primary font size, left-aligned in the
    /// two-cell span.
    Natural,
}

/// Saved window geometry and startup state for [`WindowConfig::state_path`].
///
/// In the shared state file these five keys (`x`, `y`, `cols`, `rows`,
/// `maximized`) are reserved for placement; all other keys are preserved as
/// application state by [`PersistedState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlacement {
    /// Outer window left coordinate in screen pixels.
    pub x: i32,
    /// Outer window top coordinate in screen pixels.
    pub y: i32,
    /// Client width in character cells.
    pub cols: u16,
    /// Client height in character rows.
    pub rows: u16,
    /// Whether the window was maximized.
    pub maximized: bool,
}

impl WindowPlacement {
    /// Load a placement from a simple `key=value` text file. Returns `None`
    /// if the file is missing, unreadable or malformed.
    pub fn load(path: impl AsRef<std::path::Path>) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        Self::parse(&text)
    }

    /// Parse a placement from `key=value` lines (`x`, `y`, `cols`, `rows`,
    /// `maximized`). Unknown application keys are ignored; use
    /// [`PersistedState::parse`] to read placement and application keys
    /// together from the same state file.
    pub fn parse(text: &str) -> Option<Self> {
        PersistedState::parse(text).placement()
    }

    /// Save the placement as `key=value` text, creating parent directories if
    /// needed. To save application keys together with the placement, use
    /// [`PersistedState::save`].
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> crate::Result<()> {
        save_state_text(path.as_ref(), &self.to_string())
    }
}

impl fmt::Display for WindowPlacement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "x={}", self.x)?;
        writeln!(f, "y={}", self.y)?;
        writeln!(f, "cols={}", self.cols)?;
        writeln!(f, "rows={}", self.rows)?;
        writeln!(f, "maximized={}", u8::from(self.maximized))
    }
}

/// Shared persisted state file contents: [`WindowPlacement`] geometry plus
/// application-defined `key=value` entries, all stored in one file used by
/// [`WindowConfig::state_path`].
///
/// The file is the same simple `key=value` text format as [`WindowPlacement`]
/// (`x`, `y`, `cols`, `rows`, `maximized` are reserved placement keys; all
/// other keys are preserved as application state). Missing, unreadable or
/// malformed placement lines fall back gracefully to `placement() == None`
/// while valid application keys are still available.
///
/// Applications can load this before constructing/running the app to apply
/// persisted settings (for example `theme`) before the first frame:
///
/// ```
/// use canvat::{PersistedState, WindowConfig};
///
/// let path = std::path::PathBuf::from("roxy.state");
/// let saved = PersistedState::load(&path);
/// let theme = saved.value("theme").unwrap_or("dark");
/// assert_eq!(theme, "dark");
/// let config = WindowConfig::new("ROXY", 120, 34).state_path(path);
/// let _ = config;
/// ```
///
/// Inside `App::update`, the same keys are available through
/// [`Context::state_value`] and updates via [`Context::set_state_value`] are
/// saved back with the placement on normal window exit. Reserved placement
/// keys are not exposed as application values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersistedState {
    placement: Option<WindowPlacement>,
    values: BTreeMap<String, String>,
}

impl PersistedState {
    /// Create an empty persisted state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load state from a `key=value` file. Missing/unreadable files return an
    /// empty state; malformed lines/placement values are ignored gracefully.
    pub fn load(path: impl AsRef<std::path::Path>) -> Self {
        std::fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Parse state from `key=value` lines.
    ///
    /// Lines without `=` are skipped; keys/values are trimmed. The reserved
    /// keys `x`, `y`, `cols`, `rows`, `maximized` form [`PersistedState::placement`]
    /// (requiring valid `x`, `y`, `cols > 0`, `rows > 0`; otherwise placement
    /// is `None`). Every other non-empty key is preserved in [`PersistedState::values`].
    pub fn parse(text: &str) -> Self {
        let mut x = None;
        let mut y = None;
        let mut cols = None;
        let mut rows = None;
        let mut maximized = false;
        let mut values = BTreeMap::new();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "x" => x = value.parse().ok(),
                "y" => y = value.parse().ok(),
                "cols" => cols = value.parse().ok(),
                "rows" => rows = value.parse().ok(),
                "maximized" => {
                    maximized = matches!(value, "1" | "true" | "TRUE" | "yes");
                }
                key if key.is_empty() || is_reserved_state_key(key) => {}
                key => {
                    values.insert(key.to_string(), value.to_string());
                }
            }
        }
        let placement = match (x, y, cols, rows) {
            (Some(x), Some(y), Some(cols), Some(rows)) if cols > 0 && rows > 0 => {
                Some(WindowPlacement {
                    x,
                    y,
                    cols,
                    rows,
                    maximized,
                })
            }
            _ => None,
        };
        Self { placement, values }
    }

    /// Loaded [`WindowPlacement`], if the file contained a valid placement.
    pub const fn placement(&self) -> Option<WindowPlacement> {
        self.placement
    }

    /// Set or clear the placement that will be written by [`PersistedState::save`].
    pub fn set_placement(&mut self, placement: Option<WindowPlacement>) {
        self.placement = placement;
    }

    /// Application state value for `key` (reserved placement keys return
    /// `None`).
    pub fn value(&self, key: &str) -> Option<&str> {
        if key.is_empty() || is_reserved_state_key(key) {
            None
        } else {
            self.values.get(key).map(String::as_str)
        }
    }

    /// Set or replace an application state value; returns the previous value.
    /// Empty keys and reserved placement keys are ignored.
    pub fn set_value(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Option<String> {
        let key = key.into();
        if key.is_empty() || is_reserved_state_key(&key) {
            return None;
        }
        self.values.insert(key, value.into())
    }

    /// Remove an application state value; returns the previous value.
    pub fn remove_value(&mut self, key: &str) -> Option<String> {
        if is_reserved_state_key(key) {
            None
        } else {
            self.values.remove(key)
        }
    }

    /// All application state values, sorted by key (never includes reserved
    /// placement keys).
    pub const fn values(&self) -> &BTreeMap<String, String> {
        &self.values
    }

    /// Save placement (if any) and all application keys into one `key=value`
    /// file, creating parent directories if needed (same write behavior as
    /// [`WindowPlacement::save`]).
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> crate::Result<()> {
        save_state_text(path.as_ref(), &self.to_string())
    }
}

impl fmt::Display for PersistedState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(placement) = self.placement {
            write!(f, "{placement}")?;
        }
        for (key, value) in &self.values {
            writeln!(f, "{key}={value}")?;
        }
        Ok(())
    }
}

fn save_state_text(path: &std::path::Path, text: &str) -> crate::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    Ok(())
}

/// Options for the native Direct2D window backend.
#[derive(Clone, Debug)]
pub struct WindowConfig {
    /// Window title.
    pub title: String,
    /// Initial number of character columns.
    pub cols: u16,
    /// Initial number of character rows.
    pub rows: u16,
    /// Font size in logical pixels at 96 DPI (the cell height is slightly
    /// larger). When [`WindowConfig::dpi_aware`] is enabled (the default),
    /// this is scaled by the display DPI; otherwise it is raw device pixels.
    pub font_height: i32,
    /// Preferred primary monospace font family. `None` (default) picks the
    /// first available family: `Sarasa Fixed SC` (Latin + CJK in one family),
    /// otherwise `Consolas` → `Cascadia Mono` → `Cascadia Code` →
    /// `JetBrains Mono` → `Courier New`. If the requested family is not
    /// installed, the candidate list is used too.
    pub font_family: Option<String>,
    /// Preferred CJK fallback font family. `None` (default) picks the first
    /// available family from the built-in CJK candidate list (`SimHei` →
    /// `Microsoft YaHei` → `NSimSun` → `SimSun` → `MS Gothic`). Used for CJK
    /// glyphs missing from the primary face (normally when `Sarasa Fixed SC`
    /// is unavailable and the primary is Consolas).
    pub cjk_font_family: Option<String>,
    /// How CJK fallback glyphs fit into their two-cell span.
    pub cjk_sizing: CjkSizing,
    /// Minimum window width in character columns (default: 1).
    pub min_cols: u16,
    /// Minimum window height in character rows (default: 1).
    pub min_rows: u16,
    /// Create a borderless window with full framework borderless support.
    ///
    /// Keeps the native `WS_OVERLAPPEDWINDOW` top-level frame style and DWM
    /// non-client rendering (Windows 10/11 shadow, thin border, Win11 rounded
    /// corners and native snap/minimize/maximize animations), hides the
    /// native caption via `WM_NCCALCSIZE` (client covers the whole window) and
    /// uses custom `WM_NCHITTEST` caption/resize regions: native caption
    /// drag/snap/drag-to-top maximize, double-click maximize/restore,
    /// edge/corner resize with whole-cell snapping, and the Minimize /
    /// Maximize-Restore / Close vector controls.
    ///
    /// Chrome placement is chosen by [`WindowConfig::borderless_chrome`]:
    /// the default [`BorderlessChrome::Integrated`] overlays the three
    /// controls on the application's own row 0 at the top-right with **no**
    /// extra row reserved (`Context::titlebar_rows() == 0`; query
    /// [`Context::window_controls_rect`] and register draggable empty regions
    /// with [`View::add_window_drag_rect`]); [`BorderlessChrome::Standalone`]
    /// keeps the framework caption strip above the app grid;
    /// [`BorderlessChrome::None`] hides framework controls/strip.
    pub borderless: bool,
    /// How borderless chrome is presented (default
    /// [`BorderlessChrome::Integrated`]; only used when
    /// [`WindowConfig::borderless`] is `true`). Controls are hidden in
    /// fullscreen and work normally when maximized.
    pub borderless_chrome: BorderlessChrome,
    /// Start in borderless fullscreen mode on the primary monitor.
    pub fullscreen: bool,
    /// Start maximized (ignored when a saved/restored placement is used and
    /// overrides it, and when `fullscreen` is true).
    pub maximized: bool,
    /// Explicit initial window placement; overrides `cols`, `rows`, `x/y` and
    /// `maximized` when set.
    pub placement: Option<WindowPlacement>,
    /// Optional path of the shared `key=value` window state file. Geometry
    /// ([`WindowPlacement`] keys `x`/`y`/`cols`/`rows`/`maximized`) is loaded
    /// on startup (when `placement` is `None`) and saved with the current
    /// normal geometry/maximized state when the window closes. Application
    /// keys in the same file are available pre-run via
    /// [`PersistedState::load`], are populated into [`Context`] for
    /// [`Context::state_value`], and updates via
    /// [`Context::set_state_value`] are written back together with the
    /// placement on exit; unknown keys are preserved.
    pub state_path: Option<PathBuf>,
    /// Optional `.ico` file path used as the window/taskbar icon.
    pub icon_path: Option<PathBuf>,
    /// Optional embedded icon resource id (`LoadImageW` / `LoadIconW` name).
    pub icon_resource: Option<u16>,
    /// Tick interval for [`Event::Tick`]. Default: 100 ms; a zero duration is
    /// treated as the default.
    pub tick_rate: Duration,
    /// Number of scroll steps emitted per standard 120-unit wheel notch
    /// (default `1.0`). Precision-touchpad wheel deltas smaller than a notch
    /// are accumulated and emitted as whole steps, preserving the fractional
    /// remainder. Values `<= 0` or non-finite fall back to `1.0`; values are
    /// clamped to `0.01..=16.0`.
    pub wheel_lines_per_notch: f32,
    /// Enable per-monitor DPI awareness (v2). Default: `true`.
    ///
    /// This is a process-wide setting that is applied when the window starts:
    /// `font_height` is interpreted as logical pixels at 96 DPI and scaled by
    /// the monitor's DPI, windows are created with crisp native pixels, and
    /// moving the window to a monitor with a different DPI re-creates text
    /// formats and cell metrics and snaps the window to whole cells again.
    ///
    /// Set to `false` to leave the process DPI awareness untouched and use
    /// `font_height` as raw physical pixels.
    pub dpi_aware: bool,
    /// Initial window clear / letterbox background color used for pixels
    /// outside the character grid (fullscreen/maximized/off-grid client area)
    /// and as fallback for `Color::Reset` cells. Default `Color::Reset`
    /// resolves to the framework default background. Can be changed at runtime
    /// with [`Context::set_background_color`](crate::Context::set_background_color).
    pub background: crate::Color,
}

impl WindowConfig {
    /// Create a configuration with default font height (16 logical px at
    /// 96 DPI), automatic font selection, DPI awareness enabled and a 100 ms
    /// tick.
    pub fn new(title: impl Into<String>, cols: u16, rows: u16) -> Self {
        Self {
            title: title.into(),
            cols,
            rows,
            font_height: 16,
            font_family: None,
            cjk_font_family: None,
            cjk_sizing: CjkSizing::Fill,
            min_cols: 1,
            min_rows: 1,
            borderless: false,
            borderless_chrome: BorderlessChrome::Integrated,
            fullscreen: false,
            maximized: false,
            placement: None,
            state_path: None,
            icon_path: None,
            icon_resource: None,
            tick_rate: Duration::from_millis(100),
            wheel_lines_per_notch: 1.0,
            dpi_aware: true,
            background: crate::Color::Reset,
        }
    }

    /// Set the font height in logical pixels at 96 DPI.
    pub fn font_height(mut self, font_height: i32) -> Self {
        self.font_height = font_height;
        self
    }

    /// Prefer `family` as the primary monospace font.
    pub fn font_family(mut self, family: impl Into<String>) -> Self {
        self.font_family = Some(family.into());
        self
    }

    /// Prefer `family` as the CJK fallback font.
    pub fn cjk_font_family(mut self, family: impl Into<String>) -> Self {
        self.cjk_font_family = Some(family.into());
        self
    }

    /// Choose how CJK glyphs fill their two-cell span.
    pub fn cjk_sizing(mut self, sizing: CjkSizing) -> Self {
        self.cjk_sizing = sizing;
        self
    }

    /// Set the minimum window size in character cells.
    pub fn min_size(mut self, cols: u16, rows: u16) -> Self {
        self.min_cols = cols.max(1);
        self.min_rows = rows.max(1);
        self
    }

    /// Use a borderless window style with native caption drag/snap/maximize,
    /// window controls, double-click maximize/restore and edge/corner resizing.
    pub fn borderless(mut self, borderless: bool) -> Self {
        self.borderless = borderless;
        self
    }

    /// Choose how borderless chrome is presented (integrated over app row 0,
    /// standalone reserved strip, or none). Default is
    /// [`BorderlessChrome::Integrated`].
    pub fn borderless_chrome(mut self, chrome: BorderlessChrome) -> Self {
        self.borderless_chrome = chrome;
        self
    }

    /// Start in borderless fullscreen mode.
    pub fn fullscreen(mut self, fullscreen: bool) -> Self {
        self.fullscreen = fullscreen;
        self
    }

    /// Start maximized.
    pub fn maximized(mut self, maximized: bool) -> Self {
        self.maximized = maximized;
        self
    }

    /// Use an explicit initial window placement (overrides `cols`/`rows` and
    /// `maximized`).
    pub fn placement(mut self, placement: WindowPlacement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Load the window placement from `path` on startup (if present) and save
    /// the current normal geometry and maximized state on exit.
    pub fn state_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.state_path = Some(path.into());
        self
    }

    /// Use an `.ico` file as the window / taskbar icon.
    pub fn icon_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.icon_path = Some(path.into());
        self
    }

    /// Use an embedded icon resource id as the window / taskbar icon.
    pub fn icon_resource(mut self, id: u16) -> Self {
        self.icon_resource = Some(id);
        self
    }

    /// Enable or disable per-monitor DPI awareness (default: enabled).
    pub fn dpi_aware(mut self, dpi_aware: bool) -> Self {
        self.dpi_aware = dpi_aware;
        self
    }

    /// Set the tick interval.
    pub fn tick_rate(mut self, tick_rate: Duration) -> Self {
        self.tick_rate = tick_rate;
        self
    }

    /// Set the number of scroll steps emitted per standard wheel notch
    /// (default `1.0`). See [`WindowConfig::wheel_lines_per_notch`].
    pub fn wheel_lines_per_notch(mut self, lines: f32) -> Self {
        self.wheel_lines_per_notch = lines;
        self
    }

    /// Set the initial window clear / letterbox background color used for
    /// pixels outside the character grid when the client area is larger than
    /// the whole-cell grid (fullscreen/maximized/window pixels not an exact
    /// multiple of cells). `Color::Reset` (default) uses the framework
    /// default background. Can be updated at runtime with
    /// [`Context::set_background_color`](crate::Context::set_background_color).
    pub fn background(mut self, color: crate::Color) -> Self {
        self.background = color;
        self
    }
}

/// Options for off-screen rendering of a [`Buffer`] to an [`Image`].
///
/// These mirror the font/DPI settings of [`WindowConfig`] so an off-screen
/// export can match the on-screen look. The buffer's cell styles already carry
/// whatever [`crate::Theme`] colors the application drew into it; only the
/// font metrics and the clear/background color for default cells are needed
/// here.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    /// Font size in logical pixels at 96 DPI (default: `16`). The cell size
    /// (width × height in pixels) is derived from the font metrics exactly like
    /// the native window backend.
    pub font_height: i32,
    /// Preferred primary monospace font family (`None` = automatic selection,
    /// same candidate chain as [`WindowConfig::font_family`]).
    pub font_family: Option<String>,
    /// Preferred CJK fallback font family (`None` = automatic selection).
    pub cjk_font_family: Option<String>,
    /// How CJK fallback glyphs fit into their two-cell span.
    pub cjk_sizing: CjkSizing,
    /// Target DPI used when [`RenderOptions::dpi_aware`] is enabled (default:
    /// `96`). For example `192` doubles both font and image pixels.
    pub dpi: u32,
    /// Interpret `font_height` as logical pixels at 96 DPI and scale it by
    /// [`RenderOptions::dpi`] (default: `true`). When `false`, `font_height` is
    /// used as raw physical pixels and `dpi` is ignored.
    pub dpi_aware: bool,
    /// Background color used to clear the image before drawing and for cells
    /// whose background is `Color::Reset` (default: `Color::Reset`, which
    /// resolves to the framework's default background color).
    pub background: crate::Color,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOptions {
    /// Default options: 16 logical px font at 96 DPI, automatic font selection,
    /// DPI-aware scaling enabled and the framework default background.
    pub fn new() -> Self {
        Self {
            font_height: 16,
            font_family: None,
            cjk_font_family: None,
            cjk_sizing: CjkSizing::Fill,
            dpi: 96,
            dpi_aware: true,
            background: crate::Color::Reset,
        }
    }

    /// Create options from a [`WindowConfig`] (font family/height/CJK sizing,
    /// DPI-awareness flag and background color; `dpi` defaults to 96).
    pub fn from_window_config(config: &WindowConfig) -> Self {
        Self {
            font_height: config.font_height,
            font_family: config.font_family.clone(),
            cjk_font_family: config.cjk_font_family.clone(),
            cjk_sizing: config.cjk_sizing,
            dpi: 96,
            dpi_aware: config.dpi_aware,
            background: config.background,
        }
    }

    /// Set the logical font height in pixels (at 96 DPI).
    pub fn font_height(mut self, font_height: i32) -> Self {
        self.font_height = font_height;
        self
    }

    /// Prefer `family` as the primary monospace font.
    pub fn font_family(mut self, family: impl Into<String>) -> Self {
        self.font_family = Some(family.into());
        self
    }

    /// Prefer `family` as the CJK fallback font.
    pub fn cjk_font_family(mut self, family: impl Into<String>) -> Self {
        self.cjk_font_family = Some(family.into());
        self
    }

    /// Set how CJK fallback glyphs fill their two-cell span.
    pub fn cjk_sizing(mut self, sizing: CjkSizing) -> Self {
        self.cjk_sizing = sizing;
        self
    }

    /// Set the target DPI for DPI-aware scaling.
    pub fn dpi(mut self, dpi: u32) -> Self {
        self.dpi = dpi;
        self
    }

    /// Enable or disable DPI-aware font scaling.
    pub fn dpi_aware(mut self, dpi_aware: bool) -> Self {
        self.dpi_aware = dpi_aware;
        self
    }

    /// Set the background clear color.
    pub fn background(mut self, color: crate::Color) -> Self {
        self.background = color;
        self
    }
}

/// Render `buffer` off-screen with Direct2D + DirectWrite into an RGBA
/// [`Image`] (no window required).
///
/// All buffer layers are rendered through the same code path as the native
/// window backend: cell backgrounds, vector layers, cell glyphs (including
/// block/Braille characters), big-text layers, embedded images already drawn
/// into the character grid, and boundary rules. Characters missing from the
/// primary face use a per-cell DirectWrite fallback so surrounding glyph runs
/// stay aligned to the character grid. The image size is
/// `buffer.width() * cell_w` by `buffer.height() * cell_h` using the font
/// metrics selected by `options`.
///
/// This function can run without a message loop or visible window and is
/// intended for screenshots, exports and tests. The optional `image` feature
/// adds [`render_buffer_png`] / [`save_buffer_png`].
pub fn render_buffer(buffer: &Buffer, options: &RenderOptions) -> crate::Result<Image> {
    let font_options = FontOptions {
        family: options.font_family.clone(),
        cjk_family: options.cjk_font_family.clone(),
        cjk_sizing: options.cjk_sizing,
    };
    let mut gfx = Gfx::new(
        options.font_height,
        options.dpi,
        options.dpi_aware,
        font_options,
    )?;
    let cell_w = gfx.fonts.cell_w.max(1);
    let cell_h = gfx.fonts.cell_h.max(1);
    let width_u64 = buffer.width() as u64 * cell_w as u64;
    let height_u64 = buffer.height() as u64 * cell_h as u64;
    let width = width_u64.max(1);
    let height = height_u64.max(1);
    if width > i32::MAX as u64 || height > i32::MAX as u64 {
        return Err(crate::Error::message(format!(
            "off-screen image is too large: {width}x{height}"
        )));
    }
    let width = width as u32;
    let height = height as u32;

    let dib = OffscreenDib::new(width, height)?;
    let background = resolve_background(options.background);
    gfx.set_background(background);
    {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = unsafe { gfx.d2d.CreateDCRenderTarget(&props) }
            .map_err(|e| crate::Error::message(format!("CreateDCRenderTarget failed: {e:?}")))?;
        let bounds = windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        unsafe { rt.BindDC(D2dHdc(dib.dc), &bounds) }
            .map_err(|e| crate::Error::message(format!("BindDC failed: {e:?}")))?;
        let initial = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let brush = unsafe { rt.CreateSolidColorBrush(&initial, None) }
            .map_err(|e| crate::Error::message(format!("CreateSolidColorBrush failed: {e:?}")))?;
        gfx.brush_key.set(u64::MAX);
        unsafe {
            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
            let clear = d2d_color(background, 1.0);
            rt.Clear(Some(&clear));
        }
        let draw_result = gfx.draw_full(&rt, &brush, buffer, cell_w as f32, cell_h as f32);
        let end_result = unsafe { rt.EndDraw(None, None) };
        draw_result
            .map_err(|e| crate::Error::message(format!("off-screen drawing failed: {e:?}")))?;
        end_result.map_err(|e| crate::Error::message(format!("EndDraw failed: {e:?}")))?;
    }

    // The DIB is 32-bit top-down BGRA; convert to opaque RGBA.
    let pixels = width as usize * height as usize;
    let mut rgba = Vec::with_capacity(pixels * 4);
    unsafe {
        for i in 0..pixels {
            let p = dib.bits.add(i * 4);
            rgba.extend_from_slice(&[*p.add(2), *p.add(1), *p, 255]);
        }
    }
    Image::from_rgba(width, height, rgba)
}

/// Render `buffer` off-screen and return raw non-premultiplied RGBA bytes
/// (`width * height * 4`, row-major).
pub fn render_buffer_rgba(buffer: &Buffer, options: &RenderOptions) -> crate::Result<Vec<u8>> {
    Ok(render_buffer(buffer, options)?.to_rgba())
}

/// Render `buffer` off-screen and encode it as PNG bytes (requires the
/// optional `image` feature).
#[cfg(feature = "image")]
pub fn render_buffer_png(buffer: &Buffer, options: &RenderOptions) -> crate::Result<Vec<u8>> {
    render_buffer(buffer, options)?.encode_png()
}

/// Render `buffer` off-screen and write it to `path` as a PNG file (requires
/// the optional `image` feature).
#[cfg(feature = "image")]
pub fn save_buffer_png(
    buffer: &Buffer,
    options: &RenderOptions,
    path: impl AsRef<std::path::Path>,
) -> crate::Result<()> {
    render_buffer(buffer, options)?.save_png(path)
}

/// A GDI memory DC hosting a 32-bit top-down DIB for an off-screen Direct2D
/// DC render target. No GDI drawing is performed; the DIB is only the pixel
/// backing store of the Direct2D render target.
struct OffscreenDib {
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    bitmap: HGDIOBJ,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl OffscreenDib {
    fn new(width: u32, height: u32) -> crate::Result<Self> {
        let dc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        if dc.is_null() {
            return Err(crate::Error::message("CreateCompatibleDC failed"));
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: width.saturating_mul(height).saturating_mul(4),
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut bits: *mut core::ffi::c_void = ptr::null_mut();
        let bitmap =
            unsafe { CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0) };
        if bitmap.is_null() || bits.is_null() {
            unsafe {
                DeleteDC(dc);
            }
            return Err(crate::Error::message("CreateDIBSection failed"));
        }
        let old = unsafe { SelectObject(dc, bitmap as HGDIOBJ) };
        Ok(Self {
            dc,
            bitmap: bitmap as HGDIOBJ,
            old,
            bits: bits as *mut u8,
        })
    }
}

impl Drop for OffscreenDib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Open a native window running `app` with the default configuration.
pub fn run_window<A: App>(app: A, title: &str, cols: u16, rows: u16) -> crate::Result<()> {
    run_window_with(app, WindowConfig::new(title, cols.max(1), rows.max(1)))
}

/// Open a native Direct2D window running `app`.
pub fn run_window_with<A: App>(app: A, config: WindowConfig) -> crate::Result<()> {
    // If this is a console-subsystem binary launched with its own console
    // window (for example double-clicked or started by a GUI parent), close
    // that private console so it neither flashes over nor steals focus from
    // the GUI window. A console shared with a shell/terminal is left intact.
    detach_private_console();

    // Per-monitor DPI awareness is enabled by default so that the window is
    // rendered at crisp native pixels and fonts/metrics scale with the display
    // DPI (96 DPI is the baseline for `font_height`).
    let mut dpi = 96u32;
    if config.dpi_aware {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let sys = GetDpiForSystem();
            if sys >= 48 {
                dpi = sys;
            }
        }
    }

    let font_options = FontOptions {
        family: config.font_family.clone(),
        cjk_family: config.cjk_font_family.clone(),
        cjk_sizing: config.cjk_sizing,
    };
    let mut gfx = Gfx::new(config.font_height, dpi, config.dpi_aware, font_options)?;
    gfx.set_background(resolve_background(config.background));
    let cell_w = gfx.fonts.cell_w;
    let cell_h = gfx.fonts.cell_h;
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(ptr::null()) };

    let initial_chrome_rows =
        if config.borderless && config.borderless_chrome == BorderlessChrome::Standalone {
            BORDERLESS_TITLEBAR_ROWS
        } else {
            0
        };
    // Borderless mode keeps the native top-level frame style (WS_CAPTION,
    // WS_THICKFRAME, min/max boxes) so DWM still supplies Windows 10/11
    // shadow, thin border, rounded corners and snap/maximize animations; we
    // remove the non-client caption area in WM_NCCALCSIZE and supply our own
    // hit-test/caption regions. WM_NCCALCSIZE returning 0 makes the client
    // area cover the whole window, so startup sizing stays frame-free.
    let base_style = if config.fullscreen && !config.borderless {
        WS_POPUP
    } else {
        WS_OVERLAPPEDWINDOW
    };
    let adjust_style = if config.borderless || config.fullscreen {
        WS_POPUP
    } else {
        base_style
    };
    let persisted_state = config
        .state_path
        .as_deref()
        .map(PersistedState::load)
        .unwrap_or_default();
    let saved_placement = config.placement.or_else(|| persisted_state.placement());
    let mut cols = config.cols.max(1);
    let mut rows = config.rows.max(1);
    let mut start_maximized = config.maximized;
    let mut start_pos: Option<(i32, i32)> = None;
    if let Some(p) = saved_placement {
        cols = p.cols.max(1);
        rows = p.rows.max(1);
        start_maximized = p.maximized;
        start_pos = Some((p.x, p.y));
    }
    // Keep the initial whole-cell window inside the primary work area so a
    // DPI-scaled window never starts (partly) off-screen.
    let mut work_area: Option<RECT> = None;
    {
        let mut wa = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                &mut wa as *mut RECT as *mut core::ffi::c_void,
                0,
            )
        };
        if ok != 0 && wa.right > wa.left && wa.bottom > wa.top {
            work_area = Some(wa);
            let mut adj = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe { AdjustWindowRectEx(&mut adj, adjust_style, 0, 0) };
            let frame_w = (adj.right - adj.left).max(0);
            let frame_h = (adj.bottom - adj.top).max(0);
            let max_total_rows = ((wa.bottom - wa.top - frame_h).max(0) / cell_h).max(1);
            let max_cols = ((wa.right - wa.left - frame_w).max(0) / cell_w).max(1);
            let max_rows = (max_total_rows - initial_chrome_rows as i32).max(1);
            cols = cols.min(max_cols.min(u16::MAX as i32) as u16);
            rows = rows.min(max_rows.min(u16::MAX as i32) as u16);
        }
    }
    let min_cols = config.min_cols.max(1);
    let min_rows = config.min_rows.max(1);
    cols = cols.max(min_cols);
    rows = rows.max(min_rows);
    let start_fullscreen = config.fullscreen;

    let class_name = to_wide("CanvatWindowClass");
    let title = to_wide(&config.title);
    let tick_ms = tick_interval(config.tick_rate)
        .as_millis()
        .clamp(1, u32::MAX as u128) as u32;

    let window_icon = if let Some(path) = &config.icon_path {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let h = unsafe {
            LoadImageW(
                ptr::null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                0,
                0,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            )
        };
        if h.is_null() {
            return Err(format!("failed to load window icon: {}", path.display()).into());
        }
        h
    } else if let Some(id) = config.icon_resource {
        let h = unsafe {
            LoadImageW(
                hinstance,
                id as usize as *const u16,
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE,
            )
        };
        if h.is_null() {
            return Err(format!("failed to load icon resource {id}").into());
        }
        h
    } else {
        ptr::null_mut()
    };

    let wake_hwnd = Arc::new(AtomicUsize::new(0));
    let wake_pending = Arc::new(AtomicBool::new(false));
    let waker = {
        let slot = Arc::clone(&wake_hwnd);
        let pending = Arc::clone(&wake_pending);
        RepaintHandle::new(move || {
            if !pending.swap(true, Ordering::AcqRel) {
                let h = slot.load(Ordering::Acquire);
                if h != 0 {
                    unsafe {
                        PostMessageW(h as HWND, WM_CANVAT_WAKE, 0, 0);
                    }
                }
            }
        })
    };
    let mut initial_ctx = Context::new(cols, rows);
    initial_ctx.state_values = persisted_state.values().clone();
    initial_ctx.titlebar_rows = if config.fullscreen {
        0
    } else {
        initial_chrome_rows
    };
    initial_ctx.window_controls_rect = if config.borderless
        && config.borderless_chrome == BorderlessChrome::Integrated
        && !config.fullscreen
    {
        integrated_controls_rect(cols)
    } else {
        None
    };
    initial_ctx.set_repaint_handle(waker);

    let mut state = Box::new(WindowState::<A> {
        app,
        ctx: initial_ctx,
        hwnd: ptr::null_mut(),
        cols,
        rows,
        buf: Buffer::new(cols, rows.saturating_add(initial_chrome_rows)),
        client_px: (0, 0),
        gfx,
        timer_ms: tick_ms,
        dirty: true,
        snapping: false,
        base_font_height: config.font_height,
        dpi,
        dpi_aware: config.dpi_aware,
        pending_high_surrogate: 0,
        min_cols,
        min_rows,
        cursor: PointerShape::Arrow,
        borderless: config.borderless,
        borderless_chrome: if config.borderless {
            config.borderless_chrome
        } else {
            BorderlessChrome::None
        },
        title: config.title.clone(),
        chrome_hot: None,
        chrome_pressed: None,
        chrome_tracking: false,
        fullscreen: false,
        windowed_style: 0,
        windowed_rect: RECT::default(),
        last_normal_rect: RECT::default(),
        last_normal_cols: cols,
        last_normal_rows: rows,
        last_maximized: start_maximized && !start_fullscreen,
        state_path: config.state_path.clone(),
        wheel_lines_per_notch: normalized_wheel_lines(config.wheel_lines_per_notch),
        wheel_acc_x: 0.0,
        wheel_acc_y: 0.0,
        ime_pos: None,
        wake_pending,
        wake_hwnd,
        skip_close_request: false,
    });

    let wc = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfn_wnd_proc: Some(wndproc::<A>),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: hinstance,
        h_icon: window_icon,
        h_cursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbr_background: ptr::null_mut(),
        lpsz_menu_name: ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: window_icon,
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        if !window_icon.is_null() {
            unsafe {
                DestroyIcon(window_icon);
            }
        }
        return Err("RegisterClassExW failed".into());
    }

    let mut wr = RECT {
        left: 0,
        top: 0,
        right: cols as i32 * cell_w,
        bottom: (rows as i32 + initial_chrome_rows as i32) * cell_h,
    };
    unsafe { AdjustWindowRectEx(&mut wr, adjust_style, 0, 0) };
    let win_w = (wr.right - wr.left).max(64);
    let win_h = (wr.bottom - wr.top).max(64);
    let (create_x, create_y) = match start_pos {
        Some((x, y)) => {
            if let Some(wa) = work_area {
                let max_x = (wa.right - win_w).max(wa.left);
                let max_y = (wa.bottom - win_h).max(wa.top);
                (x.clamp(wa.left, max_x), y.clamp(wa.top, max_y))
            } else {
                (x, y)
            }
        }
        None => (CW_USEDEFAULT, CW_USEDEFAULT),
    };

    ACTIVE.with(|c| c.set(&mut *state as *mut WindowState<A> as *mut ()));

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            base_style | WS_VISIBLE,
            create_x,
            create_y,
            win_w,
            win_h,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        ACTIVE.with(|c| c.set(ptr::null_mut()));
        unsafe {
            UnregisterClassW(class_name.as_ptr(), hinstance);
            if !window_icon.is_null() {
                DestroyIcon(window_icon);
            }
        }
        return Err("CreateWindowExW failed".into());
    }
    state.hwnd = hwnd;
    state.wake_hwnd.store(hwnd as usize, Ordering::Release);
    state.ctx.set_window_handle(Some(hwnd as usize));
    unsafe {
        let mut initial_rect = RECT::default();
        GetWindowRect(hwnd, &mut initial_rect);
        state.last_normal_rect = initial_rect;
        state.last_normal_cols = cols;
        state.last_normal_rows = rows;
        state.last_maximized = start_maximized && !start_fullscreen;
        DragAcceptFiles(hwnd, 1);
        let show_cmd = if start_maximized && !start_fullscreen {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOW
        };
        ShowWindow(hwnd, show_cmd);
        if start_fullscreen {
            state.set_fullscreen_mode(hwnd, true);
        }
        state.apply_dwm_frame(hwnd);
        SetTimer(hwnd, TIMER_ID, state.timer_ms, None);
    }
    state.mark_dirty();

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let ret = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if let Some(path) = &state.state_path {
        let placement = WindowPlacement {
            x: state.last_normal_rect.left,
            y: state.last_normal_rect.top,
            cols: state.last_normal_cols.max(1),
            rows: state.last_normal_rows.max(1),
            maximized: state.last_maximized,
        };
        let persisted = PersistedState {
            placement: Some(placement),
            values: state.ctx.state_values.clone(),
        };
        let _ = persisted.save(path);
    }
    ACTIVE.with(|c| c.set(ptr::null_mut()));
    unsafe {
        UnregisterClassW(class_name.as_ptr(), hinstance);
        if !window_icon.is_null() {
            DestroyIcon(window_icon);
        }
    }
    drop(state);
    Ok(())
}

thread_local! {
    static ACTIVE: StdCell<*mut ()> = const { StdCell::new(ptr::null_mut()) };
}

unsafe extern "system" fn wndproc<A: App>(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = ACTIVE.with(|c| c.get());
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *(ptr as *mut WindowState<A>) };
    unsafe { state.handle(hwnd, msg, wparam, lparam) }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------------------
// Text metrics & DirectWrite formats
// ---------------------------------------------------------------------------

/// A font face for direct glyph-run drawing, with a lazy BMP glyph index cache.
struct GlyphFont {
    face: IDWriteFontFace,
    em_size: f32,
    /// Cached glyph index per BMP code point: `u16::MAX` = not looked up yet,
    /// `0` = missing from this face.
    glyphs: Vec<StdCell<u16>>,
}

impl GlyphFont {
    fn new(face: IDWriteFontFace, em_size: f32) -> Self {
        Self {
            face,
            em_size,
            glyphs: (0..0x10000).map(|_| StdCell::new(u16::MAX)).collect(),
        }
    }

    #[inline]
    fn glyph(&self, ch: char) -> Option<u16> {
        let cp = ch as u32;
        if cp >= 0x10000 {
            return None;
        }
        let slot = self.glyphs[cp as usize].get();
        let index = if slot == u16::MAX {
            let mut index = 0u16;
            let ok = unsafe { self.face.GetGlyphIndices(&cp, 1, &mut index) }.is_ok();
            let value = if ok && index != 0 { index } else { 0 };
            self.glyphs[cp as usize].set(value);
            value
        } else {
            slot
        };
        if index == 0 { None } else { Some(index) }
    }
}

struct TextFormats {
    cell_w: i32,
    cell_h: i32,
    text_off: f32,
    baseline: f32,
    fallback_baseline: f32,
    fallback_x_off: f32,
    normal: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    italic: IDWriteTextFormat,
    bold_italic: IDWriteTextFormat,
    cjk_normal: IDWriteTextFormat,
    cjk_bold: IDWriteTextFormat,
    cjk_italic: IDWriteTextFormat,
    cjk_bold_italic: IDWriteTextFormat,
    big_normal: IDWriteTextFormat,
    big_bold: IDWriteTextFormat,
    big_italic: IDWriteTextFormat,
    big_bold_italic: IDWriteTextFormat,
    family: String,
    cjk_family: String,
    glyphs: [GlyphFont; 4],
}

impl TextFormats {
    fn format_for(&self, eff: Eff) -> &IDWriteTextFormat {
        match (eff.bold, eff.italic) {
            (true, true) => &self.bold_italic,
            (true, false) => &self.bold,
            (false, true) => &self.italic,
            (false, false) => &self.normal,
        }
    }

    fn cjk_format_for(&self, eff: Eff) -> &IDWriteTextFormat {
        match (eff.bold, eff.italic) {
            (true, true) => &self.cjk_bold_italic,
            (true, false) => &self.cjk_bold,
            (false, true) => &self.cjk_italic,
            (false, false) => &self.cjk_normal,
        }
    }

    fn big_format_for(&self, eff: Eff) -> &IDWriteTextFormat {
        match (eff.bold, eff.italic) {
            (true, true) => &self.big_bold_italic,
            (true, false) => &self.big_bold,
            (false, true) => &self.big_italic,
            (false, false) => &self.big_normal,
        }
    }

    fn variant_for(eff: Eff) -> usize {
        match (eff.bold, eff.italic) {
            (false, false) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
        }
    }

    /// Whether the primary face for `eff` has a glyph for `ch` (spaces are
    /// always considered present since they render no ink).
    fn has_glyph(&self, eff: Eff, ch: char) -> bool {
        ch == ' ' || self.glyphs[Self::variant_for(eff)].glyph(ch).is_some()
    }
}

fn family_exists(dwrite: &IDWriteFactory, name: &str) -> bool {
    let mut collection: Option<IDWriteFontCollection> = None;
    let ok = unsafe { dwrite.GetSystemFontCollection(&mut collection, FALSE) }.is_ok();
    if ok && let Some(coll) = &collection {
        let h = HSTRING::from(name);
        let mut index = 0u32;
        let mut exists = FALSE;
        return unsafe { coll.FindFamilyName(PCWSTR(h.as_ptr()), &mut index, &mut exists) }.is_ok()
            && exists.0 != 0;
    }
    false
}

fn choose_family(
    dwrite: &IDWriteFactory,
    requested: Option<&str>,
    candidates: &[&str],
    default: &str,
) -> String {
    if let Some(name) = requested
        && family_exists(dwrite, name)
    {
        return name.to_string();
    }
    let mut collection: Option<IDWriteFontCollection> = None;
    let ok = unsafe { dwrite.GetSystemFontCollection(&mut collection, FALSE) }.is_ok();
    if ok && let Some(coll) = &collection {
        for name in candidates {
            let h = HSTRING::from(*name);
            let mut index = 0u32;
            let mut exists = FALSE;
            let found = unsafe { coll.FindFamilyName(PCWSTR(h.as_ptr()), &mut index, &mut exists) }
                .is_ok()
                && exists.0 != 0;
            if found {
                return (*name).to_string();
            }
        }
    }
    default.to_string()
}

fn choose_font_family(dwrite: &IDWriteFactory, requested: Option<&str>) -> String {
    choose_family(dwrite, requested, &FONT_CANDIDATES, "Consolas")
}

fn choose_cjk_family(dwrite: &IDWriteFactory, requested: Option<&str>) -> String {
    choose_family(dwrite, requested, &CJK_FONT_CANDIDATES, "Microsoft YaHei")
}

fn make_glyph_font(
    dwrite: &IDWriteFactory,
    family: &str,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    style: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE,
    em_size: f32,
) -> Result<GlyphFont, String> {
    let mut collection: Option<IDWriteFontCollection> = None;
    unsafe { dwrite.GetSystemFontCollection(&mut collection, FALSE) }
        .map_err(|e| format!("GetSystemFontCollection failed: {e:?}"))?;
    let collection = collection.ok_or_else(|| "no system font collection".to_string())?;
    let fam = HSTRING::from(family);
    let mut index = 0u32;
    let mut exists = FALSE;
    unsafe { collection.FindFamilyName(PCWSTR(fam.as_ptr()), &mut index, &mut exists) }
        .map_err(|e| format!("FindFamilyName failed: {e:?}"))?;
    if exists.0 == 0 {
        return Err(format!("font family {family} not found"));
    }
    let font_family = unsafe { collection.GetFontFamily(index) }
        .map_err(|e| format!("GetFontFamily failed: {e:?}"))?;
    let font =
        unsafe { font_family.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style) }
            .map_err(|e| format!("GetFirstMatchingFont failed: {e:?}"))?;
    let face =
        unsafe { font.CreateFontFace() }.map_err(|e| format!("CreateFontFace failed: {e:?}"))?;
    Ok(GlyphFont::new(face, em_size))
}

fn make_format(
    dwrite: &IDWriteFactory,
    family: &str,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    style: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE,
    size: f32,
) -> Result<IDWriteTextFormat, String> {
    let fam = HSTRING::from(family);
    let locale = HSTRING::from("en-us");
    let format = unsafe {
        dwrite.CreateTextFormat(
            PCWSTR(fam.as_ptr()),
            None::<&IDWriteFontCollection>,
            weight,
            style,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale.as_ptr()),
        )
    }
    .map_err(|e| format!("CreateTextFormat failed: {e:?}"))?;
    unsafe {
        let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    Ok(format)
}

fn measure_text(
    dwrite: &IDWriteFactory,
    format: &IDWriteTextFormat,
    text: &str,
) -> Result<DWRITE_TEXT_METRICS, String> {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let layout = unsafe { dwrite.CreateTextLayout(&utf16, format, 4096.0, 4096.0) }
        .map_err(|e| format!("CreateTextLayout failed: {e:?}"))?;
    let mut metrics = DWRITE_TEXT_METRICS::default();
    unsafe { layout.GetMetrics(&mut metrics) }.map_err(|e| format!("GetMetrics failed: {e:?}"))?;
    Ok(metrics)
}

fn measure_baseline(
    dwrite: &IDWriteFactory,
    format: &IDWriteTextFormat,
    text: &str,
) -> Result<f32, String> {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let layout = unsafe { dwrite.CreateTextLayout(&utf16, format, 4096.0, 4096.0) }
        .map_err(|e| format!("CreateTextLayout failed: {e:?}"))?;
    let mut count = 0u32;
    unsafe {
        let _ = layout.GetLineMetrics(None, &mut count);
    }
    let mut lines = vec![DWRITE_LINE_METRICS::default(); count.max(1) as usize];
    unsafe {
        let _ = layout.GetLineMetrics(Some(&mut lines), &mut count);
    }
    Ok(lines.first().map(|l| l.baseline).unwrap_or(0.0))
}

/// Font selection options captured when the window backend starts.
#[derive(Clone, Debug)]
struct FontOptions {
    family: Option<String>,
    cjk_family: Option<String>,
    cjk_sizing: CjkSizing,
}

fn create_text_formats(
    dwrite: &IDWriteFactory,
    options: &FontOptions,
    physical_px: f32,
) -> Result<TextFormats, String> {
    let primary_family = choose_font_family(dwrite, options.family.as_deref());
    let family = primary_family.as_str();
    let requested = physical_px.max(6.0);
    // Measure the natural monospace advance, then nudge the font size so the
    // advance is exactly an integer number of pixels (one cell).
    let probe = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        requested,
    )?;
    let m0 = measure_text(dwrite, &probe, "MMMMMMMMMM")?;
    let advance0 = (m0.widthIncludingTrailingWhitespace / 10.0).max(0.01);
    let cell_w = advance0.round().max(1.0) as i32;
    let font_size = requested * (cell_w as f32) / advance0;

    let normal = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        font_size,
    )?;
    let bold = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_NORMAL,
        font_size,
    )?;
    let italic = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_ITALIC,
        font_size,
    )?;
    let bold_italic = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_ITALIC,
        font_size,
    )?;

    // Reference-size formats for big-text layouts; the window backend scales
    // the resulting layouts with a Direct2D transform to fit each layer.
    let big_normal = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        100.0,
    )?;
    let big_bold = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_NORMAL,
        100.0,
    )?;
    let big_italic = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_ITALIC,
        100.0,
    )?;
    let big_bold_italic = make_format(
        dwrite,
        family,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_ITALIC,
        100.0,
    )?;

    let m1 = measure_text(dwrite, &normal, "Mg")?;
    let line_h = if m1.height > 0.0 {
        m1.height
    } else {
        font_size * 1.25
    };
    let cell_h = (line_h.ceil() as i32).max(1) + 2;
    let text_off = ((cell_h as f32 - line_h) * 0.5).max(0.0);

    let baseline = measure_baseline(dwrite, &normal, "Mg")?;

    // Explicit CJK fallback family (ordinary Heiti/sans-serif) so Chinese
    // glyphs do not depend on the system's often odd default fallback choice.
    let fallback_family = choose_cjk_family(dwrite, options.cjk_family.as_deref());
    let cjk_probe = make_format(
        dwrite,
        &fallback_family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        100.0,
    )?;
    let cjk_m = measure_text(dwrite, &cjk_probe, "中中")?;
    let cjk_advance_ratio = ((cjk_m.widthIncludingTrailingWhitespace / 2.0) / 100.0).max(0.01);
    let two_cells = 2.0 * cell_w as f32;
    let (cjk_font_size, fallback_x_off) = match options.cjk_sizing {
        CjkSizing::Fill => (two_cells / cjk_advance_ratio, 0.0),
        CjkSizing::Center => {
            let adv = font_size * cjk_advance_ratio;
            (font_size, ((two_cells - adv).max(0.0)) * 0.5)
        }
        CjkSizing::Natural => (font_size, 0.0),
    };
    let cjk_normal = make_format(
        dwrite,
        &fallback_family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        cjk_font_size,
    )?;
    let cjk_bold = make_format(
        dwrite,
        &fallback_family,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_NORMAL,
        cjk_font_size,
    )?;
    let cjk_italic = make_format(
        dwrite,
        &fallback_family,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_ITALIC,
        cjk_font_size,
    )?;
    let cjk_bold_italic = make_format(
        dwrite,
        &fallback_family,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_ITALIC,
        cjk_font_size,
    )?;
    let fallback_baseline = measure_baseline(dwrite, &cjk_normal, "中")?;

    let glyphs = [
        make_glyph_font(
            dwrite,
            family,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            font_size,
        )?,
        make_glyph_font(
            dwrite,
            family,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            font_size,
        )?,
        make_glyph_font(
            dwrite,
            family,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_ITALIC,
            font_size,
        )?,
        make_glyph_font(
            dwrite,
            family,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_ITALIC,
            font_size,
        )?,
    ];

    Ok(TextFormats {
        cell_w,
        cell_h,
        text_off,
        baseline,
        fallback_baseline,
        fallback_x_off,
        normal,
        bold,
        italic,
        bold_italic,
        cjk_normal,
        cjk_bold,
        cjk_italic,
        cjk_bold_italic,
        big_normal,
        big_bold,
        big_italic,
        big_bold_italic,
        family: primary_family,
        cjk_family: fallback_family,
        glyphs,
    })
}

// ---------------------------------------------------------------------------
// Direct2D graphics resources
// ---------------------------------------------------------------------------

struct Target {
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
}

struct GlyphBatch {
    variant: usize,
    fg: (u8, u8, u8),
    glyphs: Vec<u16>,
    offsets: Vec<DWRITE_GLYPH_OFFSET>,
}

impl GlyphBatch {
    fn new() -> Self {
        Self {
            variant: 0,
            fg: (0, 0, 0),
            glyphs: Vec::new(),
            offsets: Vec::new(),
        }
    }
}

/// Collects glyphs from all text runs of a frame into a few `ID2D1RenderTarget`
/// glyph runs, grouped by font variant + color and positioned entirely through
/// `DWRITE_GLYPH_OFFSET` (zero advances).
#[derive(Default)]
struct GlyphBatches {
    map: HashMap<(u8, u8, u8, u8), usize>,
    slots: Vec<GlyphBatch>,
    used: usize,
}

impl GlyphBatches {
    fn reset(&mut self) {
        self.map.clear();
        self.used = 0;
    }

    #[inline]
    fn push(&mut self, variant: usize, fg: (u8, u8, u8), glyph: u16, x: f32, row_y: f32) {
        let key = (variant as u8, fg.0, fg.1, fg.2);
        let idx = if let Some(&idx) = self.map.get(&key) {
            idx
        } else {
            let idx = self.used;
            if idx == self.slots.len() {
                self.slots.push(GlyphBatch::new());
            } else {
                let b = &mut self.slots[idx];
                b.glyphs.clear();
                b.offsets.clear();
            }
            let b = &mut self.slots[idx];
            b.variant = variant;
            b.fg = fg;
            self.used += 1;
            self.map.insert(key, idx);
            idx
        };
        let batch = &mut self.slots[idx];
        batch.glyphs.push(glyph);
        batch.offsets.push(DWRITE_GLYPH_OFFSET {
            advanceOffset: x,
            // Positive ascender offset is upwards; shift down to the row.
            ascenderOffset: -row_y,
        });
    }
}

/// Cached renderer profile switch (read from `CANVAT_PROFILE` once).
#[inline]
fn profiling() -> bool {
    use std::sync::OnceLock;
    static PROF: OnceLock<bool> = OnceLock::new();
    *PROF.get_or_init(|| std::env::var_os("CANVAT_PROFILE").is_some())
}

/// A cached single-line DirectWrite layout for big text, measured at the
/// reference font size used by [`Gfx::big_text_layout`].
#[derive(Clone)]
struct BigTextLayout {
    layout: IDWriteTextLayout,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    /// Monotonic access tick used for LRU eviction.
    last_used: u64,
}

/// A cached single-line DirectWrite layout for a pixel-positioned text layer.
#[derive(Clone)]
struct TextLayerLayout {
    layout: IDWriteTextLayout,
    width: f32,
    height: f32,
}

/// Snapshot of the last frame presented to a render target, used to compute
/// dirty regions for incremental redraws.
#[derive(Default)]
struct FrameHistory {
    target_gen: u64,
    metrics_gen: u64,
    width: u16,
    height: u16,
    background: (u8, u8, u8),
    cells: Vec<Cell>,
    h_rules: Vec<Option<Line>>,
    v_rules: Vec<Option<Line>>,
    vectors: Vec<VectorLayer>,
    big_text: Vec<BigTextLayer>,
    text_layers: Vec<TextLayer>,
}

/// What the next frame needs to draw.
enum FramePlan {
    /// Everything (first frame, resize, DPI change, device lost, rule change,
    /// or too much of the grid changed).
    Full,
    /// Nothing changed: the retained target already shows this frame.
    Skip,
    /// Disjoint cell rectangles that changed (already padded by one cell).
    Regions(Vec<Rect>),
}

/// Accumulated main-thread frame timings, printed once per 40 frames when
/// `CANVAT_PROFILE` is set.
#[derive(Default)]
struct ProfAcc {
    frames: u64,
    total_ns: u128,
    plan_ns: u128,
    draw_ns: u128,
    update_ns: u128,
    full: u64,
    regions: u64,
    skip: u64,
    region_cells: u64,
}

struct Gfx {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    stroke_style: ID2D1StrokeStyle,
    fonts: TextFormats,
    font_options: FontOptions,
    target: Option<Target>,
    target_size: (u32, u32),
    /// Resolved window clear/letterbox background color.
    background: (u8, u8, u8),
    /// Cached DirectWrite layouts keyed by text, per font variant
    /// (normal / bold / italic / bold-italic). Used for width-1 characters
    /// the primary face lacks (symbols, fallback text).
    text_cache: RefCell<[HashMap<String, IDWriteTextLayout>; 4]>,
    /// Cached DirectWrite layouts for CJK/wide characters rendered with the
    /// explicit CJK fallback family.
    cjk_text_cache: RefCell<[HashMap<String, IDWriteTextLayout>; 4]>,
    /// Cached big-text layouts keyed by (text, variant, underline), with LRU
    /// eviction (`last_used` tick).
    big_text_cache: RefCell<HashMap<(String, u8, bool), BigTextLayout>>,
    /// Monotonic access clock for the big-text layout LRU.
    big_text_clock: StdCell<u64>,
    /// Cached DirectWrite text formats for pixel text layers, keyed by
    /// `(size bits, bold)`.
    text_layer_formats: RefCell<HashMap<(u32, bool), IDWriteTextFormat>>,
    /// Cached DirectWrite layouts for pixel text layers keyed by
    /// `(text, size bits, bold)`.
    text_layer_cache: RefCell<HashMap<(String, u32, bool), TextLayerLayout>>,
    /// Cached Direct2D path geometries keyed by (transformed path, close flag).
    /// Static vector primitives are converted to geometry only once.
    geom_cache: RefCell<HashMap<u64, ID2D1PathGeometry>>,
    /// Reusable glyph-run batches for the current frame.
    glyph_batches: RefCell<GlyphBatches>,
    /// Zero advances used with fully offset-positioned glyph runs.
    zero_advances: RefCell<Vec<f32>>,
    /// Last color applied to the solid brush (packed rgba), avoiding redundant
    /// `SetColor` calls between primitives of the same color.
    brush_key: StdCell<u64>,
    /// Incremented whenever a new render target is created.
    target_gen: u64,
    /// Incremented whenever font metrics/formats are rebuilt.
    metrics_gen: u64,
    /// Last presented frame for dirty-region calculation.
    history: RefCell<FrameHistory>,
    prof_acc: RefCell<ProfAcc>,
}

impl Gfx {
    fn new(
        base_font_height: i32,
        dpi: u32,
        dpi_aware: bool,
        font_options: FontOptions,
    ) -> Result<Self, String> {
        let d2d: ID2D1Factory =
            unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                .map_err(|e| format!("D2D1CreateFactory failed: {e:?}"))?;
        let dwrite: IDWriteFactory =
            unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }
                .map_err(|e| format!("DWriteCreateFactory failed: {e:?}"))?;
        let stroke_style = unsafe {
            d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )
        }
        .map_err(|e| format!("CreateStrokeStyle failed: {e:?}"))?;
        let physical = scaled_font_height(base_font_height, dpi, dpi_aware) as f32;
        let fonts = create_text_formats(&dwrite, &font_options, physical)?;
        Ok(Self {
            d2d,
            dwrite,
            stroke_style,
            fonts,
            font_options,
            target: None,
            target_size: (0, 0),
            background: DEFAULT_BG,
            text_cache: RefCell::new(std::array::from_fn(|_| HashMap::new())),
            cjk_text_cache: RefCell::new(std::array::from_fn(|_| HashMap::new())),
            big_text_cache: RefCell::new(HashMap::new()),
            big_text_clock: StdCell::new(0),
            text_layer_formats: RefCell::new(HashMap::new()),
            text_layer_cache: RefCell::new(HashMap::new()),
            geom_cache: RefCell::new(HashMap::new()),
            glyph_batches: RefCell::new(GlyphBatches::default()),
            zero_advances: RefCell::new(Vec::new()),
            brush_key: StdCell::new(u64::MAX),
            target_gen: 0,
            metrics_gen: 0,
            history: RefCell::new(FrameHistory::default()),
            prof_acc: RefCell::new(ProfAcc::default()),
        })
    }

    fn set_background(&mut self, background: (u8, u8, u8)) -> bool {
        let changed = self.background != background;
        self.background = background;
        changed
    }

    #[inline]
    fn set_brush_key(&self, brush: &ID2D1SolidColorBrush, rgb: (u8, u8, u8), alpha: f32) {
        let alpha = alpha.clamp(0.0, 1.0);
        let rgb_bits = ((rgb.0 as u64) << 16) | ((rgb.1 as u64) << 8) | rgb.2 as u64;
        let key = (rgb_bits << 32) | alpha.to_bits() as u64;
        if self.brush_key.get() != key {
            unsafe { brush.SetColor(&d2d_color(rgb, alpha)) };
            self.brush_key.set(key);
        }
    }

    fn update_dpi(&mut self, base_font_height: i32, new_dpi: u32) -> Result<(), String> {
        let physical = scaled_font_height(base_font_height, new_dpi, true) as f32;
        let options = self.font_options.clone();
        self.fonts = create_text_formats(&self.dwrite, &options, physical)?;
        // Layouts were shaped with the old font size; drop both caches.
        for map in self.text_cache.borrow_mut().iter_mut() {
            map.clear();
        }
        for map in self.cjk_text_cache.borrow_mut().iter_mut() {
            map.clear();
        }
        self.big_text_cache.borrow_mut().clear();
        self.text_layer_formats.borrow_mut().clear();
        self.text_layer_cache.borrow_mut().clear();
        self.geom_cache.borrow_mut().clear();
        self.metrics_gen = self.metrics_gen.wrapping_add(1);
        Ok(())
    }

    /// Make sure a Direct2D render target exists for `hwnd` and matches its
    /// client area size.
    fn prepare_target(&mut self, hwnd: HWND) -> bool {
        let mut rc = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rc) };
        let width = (rc.right - rc.left).max(1) as u32;
        let height = (rc.bottom - rc.top).max(1) as u32;
        let size = D2D_SIZE_U { width, height };

        if self.target_size != (width, height) {
            self.target_size = (width, height);
            let mut resize_failed = false;
            if let Some(t) = &self.target {
                resize_failed = unsafe { t.rt.Resize(&size) }.is_err();
            }
            if resize_failed {
                self.target = None;
            } else if self.target.is_some() {
                // Pixel size changed (for example fullscreen/maximized off-grid
                // client area): force a full clear + redraw so the exposed
                // margins get the current window background color.
                self.target_gen = self.target_gen.wrapping_add(1);
            }
        }

        if self.target.is_none() {
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: D2DHWND(hwnd),
                pixelSize: size,
                presentOptions: D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS,
            };
            let rt = match unsafe { self.d2d.CreateHwndRenderTarget(&rt_props, &hwnd_props) } {
                Ok(rt) => rt,
                Err(_) => return false,
            };
            let initial = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            };
            let brush = match unsafe { rt.CreateSolidColorBrush(&initial, None) } {
                Ok(b) => b,
                Err(_) => return false,
            };
            unsafe {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
            }
            self.brush_key.set(u64::MAX);
            self.target_gen = self.target_gen.wrapping_add(1);
            self.target = Some(Target { rt, brush });
        }
        true
    }

    /// Decide how to update the retained render target from the previous
    /// presented frame to `buf`.
    fn plan_frame(&self, buf: &Buffer, force_full: bool) -> FramePlan {
        if force_full || self.target.is_none() {
            return FramePlan::Full;
        }
        let hist = self.history.borrow();
        if hist.target_gen != self.target_gen
            || hist.metrics_gen != self.metrics_gen
            || hist.width != buf.width()
            || hist.height != buf.height()
            || hist.background != self.background
        {
            return FramePlan::Full;
        }
        if hist.h_rules.as_slice() != buf.h_rules_slice()
            || hist.v_rules.as_slice() != buf.v_rules_slice()
        {
            return FramePlan::Full;
        }
        let w = buf.width() as usize;
        let h = buf.height() as usize;
        if w == 0 || h == 0 {
            return FramePlan::Full;
        }
        let cells = buf.cells();
        if hist.cells.len() != cells.len() {
            return FramePlan::Full;
        }

        let mut dirty = vec![false; w * h];
        let mut any = false;
        for y in 0..h {
            let off = y * w;
            let row = &cells[off..off + w];
            let prev = &hist.cells[off..off + w];
            if row != prev {
                for x in 0..w {
                    if row[x] != prev[x] {
                        dirty[off + x] = true;
                        any = true;
                    }
                }
            }
        }

        // Changed vector layers dirty their whole clip rectangle in cells.
        let cur_vecs = buf.vectors();
        if hist.vectors.as_slice() != cur_vecs {
            let max = hist.vectors.len().max(cur_vecs.len());
            for i in 0..max {
                let old = hist.vectors.get(i);
                let new = cur_vecs.get(i);
                if old == new {
                    continue;
                }
                for layer in [old, new].into_iter().flatten() {
                    let clip = layer.clip;
                    if clip.is_empty() {
                        continue;
                    }
                    let x0 = (clip.x as usize).min(w);
                    let y0 = (clip.y as usize).min(h);
                    let x1 = (clip.x as usize + clip.w as usize).min(w);
                    let y1 = (clip.y as usize + clip.h as usize).min(h);
                    for y in y0..y1 {
                        dirty[y * w + x0..y * w + x1].fill(true);
                    }
                    any = true;
                }
            }
        }
        // Changed big-text layers dirty their whole clip rectangle in cells.
        let cur_big = buf.big_texts();
        if hist.big_text.as_slice() != cur_big {
            let max = hist.big_text.len().max(cur_big.len());
            for i in 0..max {
                let old = hist.big_text.get(i);
                let new = cur_big.get(i);
                if old == new {
                    continue;
                }
                for layer in [old, new].into_iter().flatten() {
                    let clip = layer.clip;
                    if clip.is_empty() {
                        continue;
                    }
                    let x0 = (clip.x as usize).min(w);
                    let y0 = (clip.y as usize).min(h);
                    let x1 = (clip.x as usize + clip.w as usize).min(w);
                    let y1 = (clip.y as usize + clip.h as usize).min(h);
                    for y in y0..y1 {
                        dirty[y * w + x0..y * w + x1].fill(true);
                    }
                    any = true;
                }
            }
        }
        // Changed pixel text layers dirty their whole clip rectangle in cells.
        let cur_text_layers = buf.text_layers();
        if hist.text_layers.as_slice() != cur_text_layers {
            let max = hist.text_layers.len().max(cur_text_layers.len());
            for i in 0..max {
                let old = hist.text_layers.get(i);
                let new = cur_text_layers.get(i);
                if old == new {
                    continue;
                }
                for layer in [old, new].into_iter().flatten() {
                    let clip = layer.clip;
                    if clip.is_empty() {
                        continue;
                    }
                    let x0 = (clip.x as usize).min(w);
                    let y0 = (clip.y as usize).min(h);
                    let x1 = (clip.x as usize + clip.w as usize).min(w);
                    let y1 = (clip.y as usize + clip.h as usize).min(h);
                    for y in y0..y1 {
                        dirty[y * w + x0..y * w + x1].fill(true);
                    }
                    any = true;
                }
            }
        }
        if !any {
            return FramePlan::Skip;
        }

        // Dilate the changed-cell mask by one cell so glyph overhang, stroke
        // edges and rules around a changed cell are refreshed over a clean
        // background, and nearby changed runs coalesce.
        let mut dilated = vec![false; w * h];
        for y in 0..h {
            let row = &dirty[y * w..(y + 1) * w];
            let mut x = 0usize;
            while x < w {
                if row[x] {
                    let x0 = x.saturating_sub(1);
                    x += 1;
                    while x < w && row[x] {
                        x += 1;
                    }
                    let x1 = (x + 1).min(w);
                    let y0 = y.saturating_sub(1);
                    let y1 = (y + 1).min(h);
                    for yy in y0..y1 {
                        dilated[yy * w + x0..yy * w + x1].fill(true);
                    }
                } else {
                    x += 1;
                }
            }
        }

        // Merge dirty cells into rectangles: horizontal runs per row,
        // extended vertically while the same span persists.
        let mut rects: Vec<Rect> = Vec::new();
        let mut open: Vec<(usize, usize, usize)> = Vec::new(); // (x0, x1, y0)
        for y in 0..h {
            let row = &dilated[y * w..(y + 1) * w];
            let mut runs: Vec<(usize, usize)> = Vec::new();
            let mut x = 0;
            while x < w {
                if row[x] {
                    let x0 = x;
                    x += 1;
                    while x < w && row[x] {
                        x += 1;
                    }
                    runs.push((x0, x));
                } else {
                    x += 1;
                }
            }
            let mut next_open: Vec<(usize, usize, usize)> = Vec::new();
            for (rx0, rx1) in runs {
                if let Some(pos) = open
                    .iter()
                    .position(|&(ox0, ox1, _)| ox0 == rx0 && ox1 == rx1)
                {
                    next_open.push(open.remove(pos));
                } else {
                    next_open.push((rx0, rx1, y));
                }
            }
            for (ox0, ox1, y0) in open.drain(..) {
                rects.push(Rect::new(
                    ox0 as u16,
                    y0 as u16,
                    (ox1 - ox0) as u16,
                    (y - y0) as u16,
                ));
            }
            open = next_open;
        }
        for (ox0, ox1, y0) in open {
            rects.push(Rect::new(
                ox0 as u16,
                y0 as u16,
                (ox1 - ox0) as u16,
                (h - y0) as u16,
            ));
        }

        // Greedily coalesce fragmented rectangles into bounding boxes when
        // the added gap area stays small relative to the covered area.
        let mut merged_any = true;
        while merged_any {
            merged_any = false;
            'outer: for i in 0..rects.len() {
                for j in (i + 1)..rects.len() {
                    let a = rects[i];
                    let b = rects[j];
                    let x0 = a.x.min(b.x);
                    let y0 = a.y.min(b.y);
                    let x1 = a.right().max(b.right());
                    let y1 = a.bottom().max(b.bottom());
                    let m = Rect::new(x0, y0, x1 - x0, y1 - y0);
                    let m_area = m.w as u32 * m.h as u32;
                    let sum = a.w as u32 * a.h as u32 + b.w as u32 * b.h as u32;
                    let delta = m_area.saturating_sub(sum);
                    let slack = (sum / 8).max(24);
                    if delta <= slack {
                        rects[i] = m;
                        rects.swap_remove(j);
                        merged_any = true;
                        break 'outer;
                    }
                }
            }
        }

        let mut area = 0usize;
        for &r in &rects {
            area += r.w as usize * r.h as usize;
        }
        if rects.is_empty() {
            return FramePlan::Skip;
        }
        // Fragmented or near-full updates are cheaper as a full redraw.
        if rects.len() > 12 || area * 100 >= w * h * 70 {
            return FramePlan::Full;
        }
        FramePlan::Regions(rects)
    }

    fn update_history(&self, buf: &Buffer) {
        let mut hist = self.history.borrow_mut();
        hist.target_gen = self.target_gen;
        hist.metrics_gen = self.metrics_gen;
        hist.width = buf.width();
        hist.height = buf.height();
        hist.background = self.background;
        let cells = buf.cells();
        if hist.cells.len() != cells.len() {
            hist.cells.resize(cells.len(), Cell::BLANK);
        }
        hist.cells.copy_from_slice(cells);
        hist.h_rules.clear();
        hist.h_rules.extend_from_slice(buf.h_rules_slice());
        hist.v_rules.clear();
        hist.v_rules.extend_from_slice(buf.v_rules_slice());
        hist.vectors.clear();
        hist.vectors.extend(buf.vectors().iter().cloned());
        hist.big_text.clear();
        hist.big_text.extend(buf.big_texts().iter().cloned());
        hist.text_layers.clear();
        hist.text_layers.extend(buf.text_layers().iter().cloned());
    }

    fn render(&mut self, buf: &Buffer, force_full: bool) -> bool {
        let prof = profiling();
        let t0 = if prof { Some(Instant::now()) } else { None };
        let plan = self.plan_frame(buf, force_full);
        let t_plan = if prof { Some(Instant::now()) } else { None };
        let result = match &plan {
            FramePlan::Skip => Ok(()),
            _ => self.render_inner(buf, &plan),
        };
        let t_draw = if prof { Some(Instant::now()) } else { None };
        if result.is_ok() && !matches!(plan, FramePlan::Skip) {
            self.update_history(buf);
        }
        let ok = result.is_ok();
        if prof {
            let t_end = Instant::now();
            let mut acc = self.prof_acc.borrow_mut();
            acc.frames += 1;
            acc.total_ns += (t_end - t0.unwrap()).as_nanos();
            acc.plan_ns += (t_plan.unwrap() - t0.unwrap()).as_nanos();
            acc.draw_ns += (t_draw.unwrap() - t_plan.unwrap()).as_nanos();
            acc.update_ns += (t_end - t_draw.unwrap()).as_nanos();
            match &plan {
                FramePlan::Full => acc.full += 1,
                FramePlan::Skip => acc.skip += 1,
                FramePlan::Regions(rs) => {
                    acc.regions += 1;
                    acc.region_cells += rs.iter().map(|r| r.w as u64 * r.h as u64).sum::<u64>();
                }
            }
            if acc.frames >= 40 {
                let n = acc.frames as f64;
                eprintln!(
                    "PROF frames={} avg total={:.3} plan={:.3} draw={:.3} update={:.3} ms | full={} regions={} skip={} avg_region_cells={} cells",
                    acc.frames,
                    acc.total_ns as f64 / n / 1e6,
                    acc.plan_ns as f64 / n / 1e6,
                    acc.draw_ns as f64 / n / 1e6,
                    acc.update_ns as f64 / n / 1e6,
                    acc.full,
                    acc.regions,
                    acc.skip,
                    acc.region_cells.checked_div(acc.regions).unwrap_or(0)
                );
                *acc = ProfAcc::default();
            }
        }
        if result.is_err() {
            // Device lost / target invalid: drop it and recreate on next paint.
            self.target = None;
            false
        } else {
            ok
        }
    }

    fn render_inner(&self, buf: &Buffer, plan: &FramePlan) -> windows::core::Result<()> {
        let Some(Target { rt, brush }) = &self.target else {
            return Ok(());
        };
        let fonts = &self.fonts;
        let cw = fonts.cell_w as f32;
        let ch = fonts.cell_h as f32;

        unsafe {
            rt.BeginDraw();
            // Grid-aligned rectangles are pixel aligned: aliased fills are
            // exact and cheaper. Vector layers switch to per-primitive
            // anti-aliasing while they draw.
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
        }
        let draw_result = match plan {
            FramePlan::Skip => Ok(()),
            FramePlan::Full => unsafe {
                let clear = d2d_color(self.background, 1.0);
                rt.Clear(Some(&clear));
                self.draw_full(rt, brush, buf, cw, ch)
            },
            FramePlan::Regions(regions) => unsafe {
                let mut res = Ok(());
                for region in regions {
                    let clip = D2D_RECT_F {
                        left: region.x as f32 * cw,
                        top: region.y as f32 * ch,
                        right: region.right() as f32 * cw,
                        bottom: region.bottom() as f32 * ch,
                    };
                    rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    if res.is_ok() {
                        res = self.draw_region(rt, brush, buf, *region, cw, ch);
                    }
                    rt.PopAxisAlignedClip();
                    if res.is_err() {
                        break;
                    }
                }
                res
            },
        };
        let end_result = unsafe { rt.EndDraw(None, None) };
        draw_result?;
        end_result
    }

    fn draw_full(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        self.draw_backgrounds(rt, brush, buf, None, cw, ch);
        self.draw_vectors(rt, brush, buf, None, cw, ch)?;
        self.draw_glyphs(rt, brush, buf, None, cw, ch)?;
        self.draw_big_text(rt, brush, buf, None, cw, ch)?;
        self.draw_text_layers(rt, brush, buf, None, cw, ch)?;
        self.draw_rules(rt, brush, buf, None, cw, ch);
        Ok(())
    }

    fn draw_region(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Rect,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        self.draw_backgrounds(rt, brush, buf, Some(region), cw, ch);
        self.draw_vectors(rt, brush, buf, Some(region), cw, ch)?;
        self.draw_glyphs(rt, brush, buf, Some(region), cw, ch)?;
        self.draw_big_text(rt, brush, buf, Some(region), cw, ch)?;
        self.draw_text_layers(rt, brush, buf, Some(region), cw, ch)?;
        self.draw_rules(rt, brush, buf, Some(region), cw, ch);
        Ok(())
    }

    fn draw_backgrounds(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Option<Rect>,
        cw: f32,
        ch: f32,
    ) {
        let bw = buf.width() as usize;
        let bh = buf.height() as usize;
        let cells = buf.cells();
        let (y0, y1, x0, x1) = region_bounds(region, bw, bh);
        let skip_default = region.is_none();
        for y in y0..y1 {
            let row = &cells[y * bw + x0..y * bw + x1];
            let len = row.len();
            let mut i = 0usize;
            while i < len {
                let bg = effective_bg(row[i].style, self.background);
                let start = i;
                i += 1;
                while i < len && effective_bg(row[i].style, self.background) == bg {
                    i += 1;
                }
                if skip_default && bg == self.background {
                    continue;
                }
                self.set_brush_key(brush, bg, 1.0);
                let rect = D2D_RECT_F {
                    left: (x0 + start) as f32 * cw,
                    top: y as f32 * ch,
                    right: (x0 + i) as f32 * cw,
                    bottom: (y + 1) as f32 * ch,
                };
                unsafe { rt.FillRectangle(&rect, brush) };
            }
        }
    }

    fn draw_vectors(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Option<Rect>,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        for layer in buf.vectors() {
            let clip = match region {
                Some(r) => layer.clip.intersect(r),
                None => layer.clip,
            };
            if clip.is_empty() {
                continue;
            }
            self.draw_vector_layer(rt, brush, layer, clip, cw, ch)?;
        }
        Ok(())
    }

    fn draw_glyphs(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Option<Rect>,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        let fonts = &self.fonts;
        let bw = buf.width() as usize;
        let bh = buf.height() as usize;
        let cells = buf.cells();
        let (y0, y1, x0, x1) = region_bounds(region, bw, bh);
        // Expand the scan by one cell so glyphs just outside a dirty region
        // that overhang into it are redrawn inside the active clip.
        let sx0 = x0.saturating_sub(1);
        let sx1 = (x1 + 1).min(bw);
        let sy0 = y0.saturating_sub(1);
        let sy1 = (y1 + 1).min(bh);

        let mut batches = self.glyph_batches.borrow_mut();
        batches.reset();
        let mut run_text: String = String::with_capacity(sx1 - sx0);

        for y in sy0..sy1 {
            let py = y as f32 * ch;
            let row = &cells[y * bw..(y + 1) * bw];
            let mut x = sx0;
            while x < sx1 {
                let cell: Cell = row[x];
                let ch_code = cell.ch;
                if ch_code == '\0' || ch_code == ' ' {
                    x += 1;
                    continue;
                }
                let px = x as f32 * cw;
                let eff = effective(cell.style);

                if let Some(bits) = braille_bits(ch_code) {
                    if bits != 0 {
                        self.set_brush_key(brush, eff.fg, 1.0);
                        let dot = (fonts.cell_w / 4).max(1) as f32;
                        for (bit, col, row_idx) in BRAILLE_BITS {
                            if bits & bit != 0 {
                                let cx = px + cw * (2 * col + 1) as f32 / 4.0;
                                let cy = py + ch * (2 * row_idx + 1) as f32 / 8.0;
                                let rect = D2D_RECT_F {
                                    left: cx - dot * 0.5,
                                    top: cy - dot * 0.5,
                                    right: cx + dot * 0.5,
                                    bottom: cy + dot * 0.5,
                                };
                                unsafe { rt.FillRectangle(&rect, brush) };
                            }
                        }
                    }
                    x += 1;
                    continue;
                }

                match ch_code {
                    '▀' | '▄' | '█' | '▌' | '▐' => {
                        self.set_brush_key(brush, eff.fg, 1.0);
                        let top_h = (fonts.cell_h + 1) / 2;
                        let half_w = (fonts.cell_w + 1) / 2;
                        let (l, t, r, b) = match ch_code {
                            '▀' => (px, py, px + cw, py + top_h as f32),
                            '▄' => (px, py + top_h as f32, px + cw, py + fonts.cell_h as f32),
                            '█' => (px, py, px + cw, py + fonts.cell_h as f32),
                            '▌' => (px, py, px + half_w as f32, py + fonts.cell_h as f32),
                            '▐' => (px + half_w as f32, py, px + cw, py + fonts.cell_h as f32),
                            _ => unreachable!(),
                        };
                        let rect = D2D_RECT_F {
                            left: l,
                            top: t,
                            right: r,
                            bottom: b,
                        };
                        unsafe { rt.FillRectangle(&rect, brush) };
                        x += 1;
                        continue;
                    }
                    _ => {}
                }

                // Underlined glyphs, wide characters, non-BMP characters and
                // glyphs missing from the primary face are drawn one cell at
                // a time so the cell grid is preserved.
                if eff.underline
                    || ch_code.len_utf16() > 1
                    || char_width(ch_code) != 1
                    || !fonts.has_glyph(eff, ch_code)
                {
                    let span = char_width(ch_code).max(1) as f32;
                    let mut utf8 = [0u8; 4];
                    let text = ch_code.encode_utf8(&mut utf8);
                    if !self.push_text_glyphs(&mut batches, eff, text, x, py, cw) {
                        self.draw_text_layout_cached(
                            rt,
                            brush,
                            eff,
                            text,
                            px,
                            py,
                            is_cjk_char(ch_code),
                        )?;
                    }
                    if eff.underline {
                        self.set_brush_key(brush, eff.fg, 1.0);
                        let rect = D2D_RECT_F {
                            left: px,
                            top: py + fonts.cell_h as f32 - 1.5,
                            right: px + span * cw,
                            bottom: py + fonts.cell_h as f32,
                        };
                        unsafe { rt.FillRectangle(&rect, brush) };
                    }
                    x += 1;
                    continue;
                }

                // Batch contiguous same-style single-width text cells.
                run_text.clear();
                let start_x = x;
                while x < sx1 {
                    let c = row[x];
                    let cch = c.ch;
                    if cch == '\0' {
                        x += 1;
                        continue;
                    }
                    if cch == ' ' {
                        run_text.push(' ');
                        x += 1;
                        continue;
                    }
                    if is_special_glyph(cch)
                        || cch.len_utf16() > 1
                        || char_width(cch) != 1
                        || !fonts.has_glyph(eff, cch)
                    {
                        break;
                    }
                    let ceff = effective(c.style);
                    if ceff.fg != eff.fg
                        || ceff.bold != eff.bold
                        || ceff.italic != eff.italic
                        || ceff.underline
                    {
                        break;
                    }
                    run_text.push(cch);
                    x += 1;
                }
                // Trailing spaces have no ink; drop them.
                while run_text.ends_with(' ') {
                    run_text.pop();
                }
                if !run_text.is_empty()
                    && !self.push_text_glyphs(&mut batches, eff, &run_text, start_x, py, cw)
                {
                    self.draw_text_layout_cached(
                        rt,
                        brush,
                        eff,
                        &run_text,
                        start_x as f32 * cw,
                        py,
                        false,
                    )?;
                }
            }
        }
        self.flush_glyph_batches(rt, brush, &mut batches)?;
        Ok(())
    }

    fn draw_big_text(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Option<Rect>,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        for layer in buf.big_texts() {
            let clip = match region {
                Some(r) => layer.clip.intersect(r),
                None => layer.clip,
            };
            if clip.is_empty() || layer.rect.is_empty() || layer.text.is_empty() {
                continue;
            }
            let clip_rect = D2D_RECT_F {
                left: clip.x as f32 * cw,
                top: clip.y as f32 * ch,
                right: clip.right() as f32 * cw,
                bottom: clip.bottom() as f32 * ch,
            };
            let eff = effective(layer.style);
            unsafe {
                rt.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            if let Some(bg) = layer.options.background {
                let bg = effective_bg(bg, self.background);
                self.set_brush_key(brush, bg, 1.0);
                unsafe { rt.FillRectangle(&clip_rect, brush) };
            }
            let entry = self.big_text_layout(eff, &layer.text)?;
            let box_x = layer.rect.x as f32 * cw;
            let box_y = layer.rect.y as f32 * ch;
            let box_w = layer.rect.w as f32 * cw;
            let box_h = layer.rect.h as f32 * ch;
            if box_w <= 0.0 || box_h <= 0.0 {
                unsafe { rt.PopAxisAlignedClip() };
                continue;
            }
            let text_w = entry.width.max(f32::EPSILON);
            let text_h = entry.height.max(f32::EPSILON);
            let (sx, sy, tx, ty) = match layer.options.fit {
                BigTextFit::Fit => {
                    let scale = (box_w / text_w).min(box_h / text_h);
                    if !scale.is_finite() || scale <= 0.0 {
                        unsafe { rt.PopAxisAlignedClip() };
                        continue;
                    }
                    let scaled_w = text_w * scale;
                    let scaled_h = text_h * scale;
                    let ox = match layer.options.align {
                        Align::Left => 0.0,
                        Align::Center => (box_w - scaled_w) * 0.5,
                        Align::Right => box_w - scaled_w,
                    };
                    let oy = match layer.options.valign {
                        VAlign::Top => 0.0,
                        VAlign::Middle => (box_h - scaled_h) * 0.5,
                        VAlign::Bottom => box_h - scaled_h,
                    };
                    (
                        scale,
                        scale,
                        box_x + ox - entry.left * scale,
                        box_y + oy - entry.top * scale,
                    )
                }
                BigTextFit::Stretch => {
                    let sx = box_w / text_w;
                    let sy = box_h / text_h;
                    if !sx.is_finite() || !sy.is_finite() || sx <= 0.0 || sy <= 0.0 {
                        unsafe { rt.PopAxisAlignedClip() };
                        continue;
                    }
                    (sx, sy, box_x - entry.left * sx, box_y - entry.top * sy)
                }
            };
            let transform = Matrix3x2 {
                M11: sx,
                M12: 0.0,
                M21: 0.0,
                M22: sy,
                M31: tx,
                M32: ty,
            };
            let identity = Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: 0.0,
                M32: 0.0,
            };
            self.set_brush_key(brush, eff.fg, 1.0);
            unsafe {
                rt.SetTransform(&transform);
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
                rt.DrawTextLayout(
                    D2D_POINT_2F { x: 0.0, y: 0.0 },
                    &entry.layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
                rt.SetTransform(&identity);
                rt.PopAxisAlignedClip();
            }
        }
        Ok(())
    }

    fn big_text_layout(&self, eff: Eff, text: &str) -> windows::core::Result<BigTextLayout> {
        let variant = TextFormats::variant_for(eff) as u8;
        let key = (text.to_string(), variant, eff.underline);
        if let Some(entry) = self.big_text_cache.borrow_mut().get_mut(&key) {
            let tick = self.big_text_clock.get().wrapping_add(1);
            self.big_text_clock.set(tick);
            entry.last_used = tick;
            return Ok(entry.clone());
        }
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let format = self.fonts.big_format_for(eff);
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&utf16, format, 32768.0, 4096.0)
        }?;
        if eff.underline && !utf16.is_empty() {
            unsafe {
                let _ = layout.SetUnderline(
                    TRUE,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: utf16.len() as u32,
                    },
                );
            }
        }
        self.apply_cjk_fallback(&layout, text);
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        let tick = self.big_text_clock.get().wrapping_add(1);
        self.big_text_clock.set(tick);
        let entry = BigTextLayout {
            layout,
            left: metrics.left,
            top: metrics.top,
            width: metrics
                .widthIncludingTrailingWhitespace
                .max(metrics.width)
                .max(1.0),
            height: metrics.height.max(1.0),
            last_used: tick,
        };
        let mut cache = self.big_text_cache.borrow_mut();
        if cache.len() >= BIG_TEXT_CACHE_CAP
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, cached)| cached.last_used)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(key, entry.clone());
        Ok(entry)
    }

    /// Map CJK runs to the explicit CJK fallback family so Chinese / Japanese
    /// / Korean glyphs use the configured sans-serif family.
    fn apply_cjk_fallback(&self, layout: &IDWriteTextLayout, text: &str) {
        if self.fonts.cjk_family.is_empty() {
            return;
        }
        let family = HSTRING::from(self.fonts.cjk_family.as_str());
        let mut idx: u32 = 0;
        let mut run_start: Option<u32> = None;
        for ch in text.chars() {
            let len = ch.len_utf16() as u32;
            if is_cjk_char(ch) {
                if run_start.is_none() {
                    run_start = Some(idx);
                }
            } else if let Some(start) = run_start.take() {
                unsafe {
                    let _ = layout.SetFontFamilyName(
                        PCWSTR(family.as_ptr()),
                        DWRITE_TEXT_RANGE {
                            startPosition: start,
                            length: idx - start,
                        },
                    );
                }
            }
            idx += len;
        }
        if let Some(start) = run_start {
            unsafe {
                let _ = layout.SetFontFamilyName(
                    PCWSTR(family.as_ptr()),
                    DWRITE_TEXT_RANGE {
                        startPosition: start,
                        length: idx - start,
                    },
                );
            }
        }
    }

    fn text_layer_format(&self, size: f32, bold: bool) -> Result<IDWriteTextFormat, String> {
        let key = (size.to_bits(), bold);
        if let Some(format) = self.text_layer_formats.borrow().get(&key) {
            return Ok(format.clone());
        }
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let format = make_format(
            &self.dwrite,
            &self.fonts.family,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            size.max(1.0),
        )?;
        let mut cache = self.text_layer_formats.borrow_mut();
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key, format.clone());
        Ok(format)
    }

    fn text_layer_layout(
        &self,
        text: &str,
        size: f32,
        bold: bool,
    ) -> windows::core::Result<TextLayerLayout> {
        let key = (text.to_string(), size.to_bits(), bold);
        if let Some(entry) = self.text_layer_cache.borrow().get(&key) {
            return Ok(entry.clone());
        }
        let format = self
            .text_layer_format(size, bold)
            .map_err(|msg| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, msg))?;
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&utf16, &format, 32768.0, 4096.0)
        }?;
        self.apply_cjk_fallback(&layout, text);
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        let entry = TextLayerLayout {
            layout,
            width: metrics
                .widthIncludingTrailingWhitespace
                .max(metrics.width)
                .max(1.0),
            height: metrics.height.max(1.0),
        };
        let mut cache = self.text_layer_cache.borrow_mut();
        if cache.len() >= TEXT_CACHE_CAP {
            cache.clear();
        }
        cache.insert(key, entry.clone());
        Ok(entry)
    }

    fn draw_text_layers(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Option<Rect>,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        for layer in buf.text_layers() {
            let clip = match region {
                Some(r) => layer.clip.intersect(r),
                None => layer.clip,
            };
            if clip.is_empty() || layer.text.is_empty() {
                continue;
            }
            let size = layer.options.size.max(1.0);
            let bold = layer.options.bold || layer.style.mods.contains(Mods::BOLD);
            let entry = self.text_layer_layout(&layer.text, size, bold)?;
            let anchor_x = layer.x * cw;
            let anchor_y = layer.y * ch;
            let x0 = match layer.options.align {
                Align::Left => anchor_x,
                Align::Center => anchor_x - entry.width * 0.5,
                Align::Right => anchor_x - entry.width,
            };
            let text_rect = D2D_RECT_F {
                left: x0,
                top: anchor_y,
                right: x0 + entry.width,
                bottom: anchor_y + entry.height,
            };
            let clip_rect = D2D_RECT_F {
                left: clip.x as f32 * cw,
                top: clip.y as f32 * ch,
                right: clip.right() as f32 * cw,
                bottom: clip.bottom() as f32 * ch,
            };
            let eff = effective(layer.style);
            unsafe {
                rt.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            if let Some(bg) = layer.options.background {
                let bg = effective_bg(bg, self.background);
                self.set_brush_key(brush, bg, 1.0);
                unsafe { rt.FillRectangle(&text_rect, brush) };
            }
            self.set_brush_key(brush, eff.fg, 1.0);
            unsafe {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
                rt.DrawTextLayout(
                    D2D_POINT_2F { x: x0, y: anchor_y },
                    &entry.layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
                rt.PopAxisAlignedClip();
            }
        }
        Ok(())
    }

    fn draw_rules(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        buf: &Buffer,
        region: Option<Rect>,
        cw: f32,
        ch: f32,
    ) {
        let w = buf.width() as usize;
        let h = buf.height() as usize;
        let pixel_w = w as i32 * self.fonts.cell_w;
        let pixel_h = h as i32 * self.fonts.cell_h;
        let (ry0, ry1, cx0, cx1) = region_bounds(region, w, h);

        // Horizontal boundary rules: rows of `w` slots, scanned row by row.
        let h_rules = buf.h_rules_slice();
        if cx1 > cx0 {
            for by in ry0..=ry1 {
                let base = by * w;
                let row = &h_rules[base + cx0..base + cx1];
                let mut idx = 0usize;
                while idx < row.len() {
                    let Some(line) = row[idx] else {
                        idx += 1;
                        continue;
                    };
                    let start = idx;
                    idx += 1;
                    while idx < row.len() && row[idx] == Some(line) {
                        idx += 1;
                    }
                    let t = line.weight.pixels();
                    let color = line.color.resolve(DEFAULT_RULE);
                    let y0 = by as i32 * self.fonts.cell_h;
                    let y = (y0 - t / 2).clamp(0, (pixel_h - t).max(0));
                    self.set_brush_key(brush, color, 1.0);
                    let rect = D2D_RECT_F {
                        left: (cx0 + start) as f32 * cw,
                        top: y as f32,
                        right: (cx0 + idx) as f32 * cw,
                        bottom: (y + t) as f32,
                    };
                    unsafe { rt.FillRectangle(&rect, brush) };
                }
            }
        }

        // Vertical boundary rules: scan row-major and merge consecutive rows
        // that carry the same rule on the same boundary.
        let row_start = ry0;
        let row_end = ry1;
        if row_end > row_start {
            let stride = w + 1;
            let v_rules = buf.v_rules_slice();
            let bx_count = cx1 - cx0 + 1;
            let mut active: Vec<Option<(Line, usize)>> = vec![None; bx_count];
            for row in row_start..row_end {
                let base = row * stride + cx0;
                let rules = &v_rules[base..base + bx_count];
                for (i, (rule, slot)) in rules.iter().zip(active.iter_mut()).enumerate() {
                    let cur = *rule;
                    let prev = *slot;
                    if let (Some((line, _)), Some(l)) = (prev, cur)
                        && line == l
                    {
                        continue;
                    }
                    if let Some((line, start)) = prev {
                        let bx = cx0 + i;
                        let t = line.weight.pixels();
                        let color = line.color.resolve(DEFAULT_RULE);
                        let x0 = bx as i32 * self.fonts.cell_w;
                        let x = (x0 - t / 2).clamp(0, (pixel_w - t).max(0));
                        self.set_brush_key(brush, color, 1.0);
                        let rect = D2D_RECT_F {
                            left: x as f32,
                            top: start as f32 * ch,
                            right: (x + t) as f32,
                            bottom: row as f32 * ch,
                        };
                        unsafe { rt.FillRectangle(&rect, brush) };
                    }
                    *slot = cur.map(|l| (l, row));
                }
            }
            for (i, slot) in active.iter().enumerate() {
                if let Some((line, start)) = *slot {
                    let bx = cx0 + i;
                    let t = line.weight.pixels();
                    let color = line.color.resolve(DEFAULT_RULE);
                    let x0 = bx as i32 * self.fonts.cell_w;
                    let x = (x0 - t / 2).clamp(0, (pixel_w - t).max(0));
                    self.set_brush_key(brush, color, 1.0);
                    let rect = D2D_RECT_F {
                        left: x as f32,
                        top: start as f32 * ch,
                        right: (x + t) as f32,
                        bottom: row_end as f32 * ch,
                    };
                    unsafe { rt.FillRectangle(&rect, brush) };
                }
            }
        }
    }

    fn build_geometry(
        &self,
        path: &Path,
        ox: f32,
        oy: f32,
        sx: f32,
        sy: f32,
        close_figures: bool,
    ) -> windows::core::Result<ID2D1PathGeometry> {
        // Content-addressed geometry cache: identical transformed paths reuse
        // the same Direct2D geometry across frames and layers.
        let mut hasher = DefaultHasher::new();
        ox.to_bits().hash(&mut hasher);
        oy.to_bits().hash(&mut hasher);
        sx.to_bits().hash(&mut hasher);
        sy.to_bits().hash(&mut hasher);
        close_figures.hash(&mut hasher);
        path.cmds.len().hash(&mut hasher);
        for cmd in &path.cmds {
            match *cmd {
                PathCmd::MoveTo(x, y) => {
                    0u8.hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathCmd::LineTo(x, y) => {
                    1u8.hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathCmd::QuadTo(cx, cy, x, y) => {
                    2u8.hash(&mut hasher);
                    cx.to_bits().hash(&mut hasher);
                    cy.to_bits().hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    3u8.hash(&mut hasher);
                    c1x.to_bits().hash(&mut hasher);
                    c1y.to_bits().hash(&mut hasher);
                    c2x.to_bits().hash(&mut hasher);
                    c2y.to_bits().hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathCmd::Close => {
                    4u8.hash(&mut hasher);
                }
            }
        }
        let key = hasher.finish();
        if let Some(geometry) = self.geom_cache.borrow().get(&key) {
            return Ok(geometry.clone());
        }

        let map = |x: f32, y: f32| D2D_POINT_2F {
            x: ox + x * sx,
            y: oy + y * sy,
        };
        let geometry = unsafe { self.d2d.CreatePathGeometry() }?;
        let sink = unsafe { geometry.Open() }?;
        unsafe { sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE) };
        let default_end = if close_figures {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        };
        let mut open = false;
        let mut cur = D2D_POINT_2F { x: 0.0, y: 0.0 };
        for cmd in &path.cmds {
            match *cmd {
                PathCmd::MoveTo(x, y) => {
                    if open {
                        unsafe { sink.EndFigure(default_end) };
                    }
                    let p = map(x, y);
                    unsafe { sink.BeginFigure(p, D2D1_FIGURE_BEGIN_FILLED) };
                    open = true;
                    cur = p;
                }
                PathCmd::LineTo(x, y) => {
                    if !open {
                        unsafe { sink.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED) };
                        open = true;
                    }
                    cur = map(x, y);
                    unsafe { sink.AddLine(cur) };
                }
                PathCmd::QuadTo(cx, cy, x, y) => {
                    if !open {
                        unsafe { sink.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED) };
                        open = true;
                    }
                    let seg = D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: map(cx, cy),
                        point2: map(x, y),
                    };
                    unsafe { sink.AddQuadraticBezier(&seg) };
                    cur = seg.point2;
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    if !open {
                        unsafe { sink.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED) };
                        open = true;
                    }
                    let seg = D2D1_BEZIER_SEGMENT {
                        point1: map(c1x, c1y),
                        point2: map(c2x, c2y),
                        point3: map(x, y),
                    };
                    unsafe { sink.AddBezier(&seg) };
                    cur = seg.point3;
                }
                PathCmd::Close => {
                    if open {
                        unsafe { sink.EndFigure(D2D1_FIGURE_END_CLOSED) };
                        open = false;
                    }
                }
            }
        }
        if open {
            unsafe { sink.EndFigure(default_end) };
        }
        unsafe { sink.Close() }?;
        let mut cache = self.geom_cache.borrow_mut();
        if cache.len() >= GEOM_CACHE_CAP {
            cache.clear();
        }
        cache.insert(key, geometry.clone());
        Ok(geometry)
    }

    /// Append glyphs for `text` to the frame's glyph batches. Returns `false`
    /// if any character is missing from the primary face; callers draw such
    /// glyphs one cell at a time through the cached DirectWrite layout
    /// fallback so the rest of a run stays grid-aligned.
    fn push_text_glyphs(
        &self,
        batches: &mut GlyphBatches,
        eff: Eff,
        text: &str,
        start_col: usize,
        row_y: f32,
        cw: f32,
    ) -> bool {
        let variant = TextFormats::variant_for(eff);
        let gf = &self.fonts.glyphs[variant];
        for ch in text.chars() {
            if ch != ' ' && gf.glyph(ch).is_none() {
                return false;
            }
        }
        let mut x = start_col as f32 * cw;
        for ch in text.chars() {
            if ch != ' '
                && let Some(g) = gf.glyph(ch)
            {
                batches.push(variant, eff.fg, g, x, row_y);
            }
            x += cw;
        }
        true
    }

    fn flush_glyph_batches(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        batches: &mut GlyphBatches,
    ) -> windows::core::Result<()> {
        let used = batches.used;
        if used == 0 {
            return Ok(());
        }
        let max_n = batches.slots[..used]
            .iter()
            .map(|b| b.glyphs.len())
            .max()
            .unwrap_or(0);
        {
            let mut zeros = self.zero_advances.borrow_mut();
            if zeros.len() < max_n {
                zeros.resize(max_n, 0.0);
            }
        }
        let zeros = self.zero_advances.borrow();
        let baseline_y = self.fonts.text_off + self.fonts.baseline;
        for b in &batches.slots[..used] {
            if b.glyphs.is_empty() {
                continue;
            }
            let gf = &self.fonts.glyphs[b.variant];
            self.set_brush_key(brush, b.fg, 1.0);
            let mut run = DWRITE_GLYPH_RUN {
                fontFace: ManuallyDrop::new(Some(gf.face.clone())),
                fontEmSize: gf.em_size,
                glyphCount: b.glyphs.len() as u32,
                glyphIndices: b.glyphs.as_ptr(),
                glyphAdvances: zeros.as_ptr(),
                glyphOffsets: b.offsets.as_ptr(),
                isSideways: FALSE,
                bidiLevel: 0,
            };
            let origin = D2D_POINT_2F {
                x: 0.0,
                y: baseline_y,
            };
            unsafe {
                rt.DrawGlyphRun(origin, &run, brush, DWRITE_MEASURING_MODE_NATURAL);
                ManuallyDrop::drop(&mut run.fontFace);
            }
        }
        batches.reset();
        Ok(())
    }

    /// Fallback text drawing through cached DirectWrite text layouts (used
    /// for single characters missing from the primary font face, and non-BMP
    /// text). `px` is the exact left edge of the character cell so fallback
    /// glyphs never reflow the surrounding grid-aligned runs.
    ///
    /// When `use_cjk` is set, the explicit CJK fallback family (ordinary
    /// sans-serif / Heiti) is used and its baseline is aligned with the
    /// primary font baseline.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_layout_cached(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        eff: Eff,
        text: &str,
        px: f32,
        py: f32,
        use_cjk: bool,
    ) -> windows::core::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.set_brush_key(brush, eff.fg, 1.0);
        let variant = TextFormats::variant_for(eff);
        let origin_y = if use_cjk {
            py + self.fonts.text_off + self.fonts.baseline - self.fonts.fallback_baseline
        } else {
            py + self.fonts.text_off
        };
        let origin = D2D_POINT_2F {
            x: if use_cjk {
                px + self.fonts.fallback_x_off
            } else {
                px
            },
            y: origin_y,
        };
        if use_cjk {
            let cache = self.cjk_text_cache.borrow();
            if let Some(layout) = cache[variant].get(text) {
                unsafe {
                    rt.DrawTextLayout(origin, layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                return Ok(());
            }
        } else {
            let cache = self.text_cache.borrow();
            if let Some(layout) = cache[variant].get(text) {
                unsafe {
                    rt.DrawTextLayout(origin, layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                return Ok(());
            }
        }
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let format = if use_cjk {
            self.fonts.cjk_format_for(eff)
        } else {
            self.fonts.format_for(eff)
        };
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&utf16, format, 32768.0, 4096.0)
        }?;
        unsafe {
            rt.DrawTextLayout(origin, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        let mut cache = if use_cjk {
            self.cjk_text_cache.borrow_mut()
        } else {
            self.text_cache.borrow_mut()
        };
        let map = &mut cache[variant];
        if map.len() >= TEXT_CACHE_CAP {
            map.clear();
        }
        map.insert(text.to_string(), layout);
        Ok(())
    }

    fn draw_vector_layer(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        layer: &VectorLayer,
        clip: Rect,
        cw: f32,
        ch: f32,
    ) -> windows::core::Result<()> {
        if layer.ops.is_empty() || layer.rect.is_empty() || clip.is_empty() {
            return Ok(());
        }
        let clip_rect = D2D_RECT_F {
            left: clip.x as f32 * cw,
            top: clip.y as f32 * ch,
            right: (clip.x as f32 + clip.w as f32) * cw,
            bottom: (clip.y as f32 + clip.h as f32) * ch,
        };
        unsafe {
            rt.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_ALIASED);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        let ox = layer.rect.x as f32 * cw;
        let oy = layer.rect.y as f32 * ch;
        let sx = (layer.rect.w as f32 * cw) / layer.viewbox.0.max(f32::MIN_POSITIVE);
        let sy = (layer.rect.h as f32 * ch) / layer.viewbox.1.max(f32::MIN_POSITIVE);

        for op in &layer.ops {
            match op {
                VectorOp::Fill { path, fill } => {
                    let alpha = fill.alpha.clamp(0.0, 1.0);
                    if alpha <= 0.0 || path.is_empty() {
                        continue;
                    }
                    let geometry = self.build_geometry(path, ox, oy, sx, sy, true)?;
                    self.set_brush_key(brush, fill.color.resolve(DEFAULT_VECTOR_COLOR), alpha);
                    unsafe {
                        rt.FillGeometry(&geometry, brush, None::<&ID2D1Brush>);
                    }
                }
                VectorOp::Stroke { path, stroke } => {
                    let alpha = stroke.alpha.clamp(0.0, 1.0);
                    if alpha <= 0.0
                        || path.is_empty()
                        || !stroke.width.is_finite()
                        || stroke.width <= 0.0
                    {
                        continue;
                    }
                    let geometry = self.build_geometry(path, ox, oy, sx, sy, false)?;
                    self.set_brush_key(brush, stroke.color.resolve(DEFAULT_VECTOR_COLOR), alpha);
                    unsafe {
                        rt.DrawGeometry(&geometry, brush, stroke.width, &self.stroke_style);
                    }
                }
            }
        }

        unsafe {
            rt.PopAxisAlignedClip();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        Ok(())
    }
}

/// Cell bounds `(y0, y1, x0, x1)` of an optional region (whole buffer when
/// `None`), clamped to the buffer.
fn region_bounds(region: Option<Rect>, bw: usize, bh: usize) -> (usize, usize, usize, usize) {
    match region {
        None => (0, bh, 0, bw),
        Some(r) => {
            let x0 = (r.x as usize).min(bw);
            let x1 = (r.x as usize).saturating_add(r.w as usize).min(bw).max(x0);
            let y0 = (r.y as usize).min(bh);
            let y1 = (r.y as usize).saturating_add(r.h as usize).min(bh).max(y0);
            (y0, y1, x0, x1)
        }
    }
}

fn d2d_color(rgb: (u8, u8, u8), alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb.0 as f32 / 255.0,
        g: rgb.1 as f32 / 255.0,
        b: rgb.2 as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Background color only (no foreground resolution, no dimming).
#[inline]
fn effective_bg(style: Style, background: (u8, u8, u8)) -> (u8, u8, u8) {
    if style.mods.contains(Mods::REVERSED) {
        style.fg.resolve(DEFAULT_FG)
    } else {
        style.bg.resolve(background)
    }
}

/// Resolve a configured background color, mapping `Color::Reset` to the
/// framework default background.
fn resolve_background(color: crate::Color) -> (u8, u8, u8) {
    match color {
        crate::Color::Reset => DEFAULT_BG,
        color => color.resolve(DEFAULT_BG),
    }
}

/// Re-apply native DWM frame attributes for borderless windows.
///
/// Borderless windows keep the normal `WS_OVERLAPPEDWINDOW` top-level style
/// so DWM owns rounded corners, thin border, shadow and animations. These
/// calls request non-client rendering explicitly, prefer Win11 rounded
/// corners (ignored on older Windows) and extend a 1px frame into the client
/// so the shadow/border survive while our content fills the client area. In
/// fullscreen/maximized square corners are requested so the window stays
/// flush with the monitor/work area.
fn apply_dwm_frame_attributes(hwnd: HWND, borderless: bool, fullscreen: bool, maximized: bool) {
    if !borderless || hwnd.is_null() {
        return;
    }
    unsafe {
        if fullscreen {
            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner as *const i32 as *const core::ffi::c_void,
                size_of::<i32>() as u32,
            );
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            return;
        }
        let policy = DWMNCRP_ENABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY as u32,
            &policy as *const i32 as *const core::ffi::c_void,
            size_of::<i32>() as u32,
        );
        let corner = if maximized {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_ROUND
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const i32 as *const core::ffi::c_void,
            size_of::<i32>() as u32,
        );
        let margins = if maximized {
            MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            }
        } else {
            MARGINS {
                cxLeftWidth: 1,
                cxRightWidth: 1,
                cyTopHeight: 1,
                cyBottomHeight: 1,
            }
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

/// Clamp/validate a configured wheel sensitivity.
fn normalized_wheel_lines(lines: f32) -> f32 {
    if lines.is_finite() && lines > 0.0 {
        lines.clamp(0.01, 16.0)
    } else {
        1.0
    }
}

/// Accumulate a signed raw wheel delta into whole scroll steps, preserving the
/// fractional remainder in `acc`. Positive deltas produce positive steps.
fn accumulate_wheel_steps(acc: &mut f32, delta: i16, lines_per_notch: f32) -> i32 {
    if delta == 0 {
        return 0;
    }
    *acc += delta as f32 * lines_per_notch / WHEEL_DELTA;
    let steps = acc.trunc();
    *acc -= steps;
    if acc.abs() < 1e-6 {
        *acc = 0.0;
    }
    steps as i32
}

// ---------------------------------------------------------------------------
// Borderless caption strip geometry & colors (pure, unit-tested)
// ---------------------------------------------------------------------------

/// Width in pixels of the invisible borderless resize grip along each edge.
const BORDERLESS_RESIZE_PX: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChromeButton {
    Minimize,
    MaximizeRestore,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChromeResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ChromeResizeEdge {
    const fn hit_code(self) -> u32 {
        match self {
            Self::Left => HTLEFT,
            Self::Right => HTRIGHT,
            Self::Top => HTTOP,
            Self::Bottom => HTBOTTOM,
            Self::TopLeft => HTTOPLEFT,
            Self::TopRight => HTTOPRIGHT,
            Self::BottomLeft => HTBOTTOMLEFT,
            Self::BottomRight => HTBOTTOMRIGHT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BorderlessHit {
    Client,
    Caption,
    Button(ChromeButton),
    Resize(ChromeResizeEdge),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BorderlessChromeGeometry {
    strip: Rect,
    title: Rect,
    minimize: Rect,
    maximize_restore: Rect,
    close: Rect,
}

impl BorderlessChromeGeometry {
    const fn button_rect(&self, button: ChromeButton) -> Rect {
        match button {
            ChromeButton::Minimize => self.minimize,
            ChromeButton::MaximizeRestore => self.maximize_restore,
            ChromeButton::Close => self.close,
        }
    }

    fn button_at(&self, x: u16, y: u16) -> Option<ChromeButton> {
        if self.close.contains(x, y) {
            Some(ChromeButton::Close)
        } else if self.maximize_restore.contains(x, y) {
            Some(ChromeButton::MaximizeRestore)
        } else if self.minimize.contains(x, y) {
            Some(ChromeButton::Minimize)
        } else {
            None
        }
    }

    fn in_strip(&self, x: u16, y: u16) -> bool {
        self.strip.contains(x, y)
    }

    fn controls_rect(&self) -> Rect {
        let mut x0 = u16::MAX;
        let mut x1 = 0u16;
        for button in [
            ChromeButton::Minimize,
            ChromeButton::MaximizeRestore,
            ChromeButton::Close,
        ] {
            let rect = self.button_rect(button);
            if !rect.is_empty() {
                x0 = x0.min(rect.x);
                x1 = x1.max(rect.right());
            }
        }
        if x0 == u16::MAX || x1 <= x0 {
            Rect::new(0, 0, 0, 0)
        } else {
            Rect::new(x0, 0, x1 - x0, self.strip.h)
        }
    }
}

/// Window-controls rectangle in application-grid coordinates for integrated
/// borderless mode, or `None` when `cols == 0`.
fn integrated_controls_rect(cols: u16) -> Option<Rect> {
    let rect = borderless_chrome_geometry(cols, 1).controls_rect();
    (!rect.is_empty()).then_some(rect)
}

fn borderless_chrome_geometry(cols: u16, chrome_rows: u16) -> BorderlessChromeGeometry {
    let strip = Rect::new(0, 0, cols, chrome_rows);
    if cols == 0 || chrome_rows == 0 {
        let empty = Rect::new(0, 0, 0, 0);
        return BorderlessChromeGeometry {
            strip,
            title: empty,
            minimize: empty,
            maximize_restore: empty,
            close: empty,
        };
    }
    let btn_w = if cols >= BORDERLESS_CONTROL_CELLS.saturating_mul(3) {
        BORDERLESS_CONTROL_CELLS
    } else {
        (cols / 3).max(1)
    };
    let close_w = btn_w.min(cols);
    let close_x = cols.saturating_sub(close_w);
    let max_x = close_x.saturating_sub(btn_w);
    let max_w = btn_w.min(close_x);
    let min_x = max_x.saturating_sub(btn_w);
    let min_w = btn_w.min(max_x);
    let title_x = 1u16.min(cols);
    let title_end = min_x.saturating_sub(1);
    let title_w = title_end.saturating_sub(title_x);
    BorderlessChromeGeometry {
        strip,
        title: Rect::new(title_x, 0, title_w, chrome_rows),
        minimize: Rect::new(min_x, 0, min_w, chrome_rows),
        maximize_restore: Rect::new(max_x, 0, max_w, chrome_rows),
        close: Rect::new(close_x, 0, close_w, chrome_rows),
    }
}

#[allow(clippy::too_many_arguments)]
fn borderless_hit_test(
    cols: u16,
    client_w: i32,
    client_h: i32,
    cell_w: i32,
    cell_h: i32,
    chrome: BorderlessChrome,
    chrome_rows: u16,
    maximized: bool,
    fullscreen: bool,
    drag_rects: &[Rect],
    px: i32,
    py: i32,
) -> BorderlessHit {
    if fullscreen || px < 0 || py < 0 || px >= client_w || py >= client_h {
        return BorderlessHit::Client;
    }
    let cell_w = cell_w.max(1);
    let cell_h = cell_h.max(1);
    let controls_active = chrome != BorderlessChrome::None;
    if controls_active && py < cell_h && px < cols as i32 * cell_w {
        let cx = (px / cell_w).clamp(0, cols.saturating_sub(1) as i32) as u16;
        let geometry = borderless_chrome_geometry(cols, 1);
        if geometry.in_strip(cx, 0)
            && let Some(button) = geometry.button_at(cx, 0)
        {
            return BorderlessHit::Button(button);
        }
    }
    if !maximized && client_w > 0 && client_h > 0 {
        let mx = BORDERLESS_RESIZE_PX.min((client_w / 3).max(1));
        let my = BORDERLESS_RESIZE_PX.min((client_h / 3).max(1));
        let left = px < mx;
        let right = px >= client_w - mx;
        let top = py < my;
        let bottom = py >= client_h - my;
        let edge = match (left, right, top, bottom) {
            (true, _, true, _) => Some(ChromeResizeEdge::TopLeft),
            (_, true, true, _) => Some(ChromeResizeEdge::TopRight),
            (true, _, _, true) => Some(ChromeResizeEdge::BottomLeft),
            (_, true, _, true) => Some(ChromeResizeEdge::BottomRight),
            (true, _, _, _) => Some(ChromeResizeEdge::Left),
            (_, true, _, _) => Some(ChromeResizeEdge::Right),
            (_, _, true, _) => Some(ChromeResizeEdge::Top),
            (_, _, _, true) => Some(ChromeResizeEdge::Bottom),
            _ => None,
        };
        if let Some(edge) = edge {
            return BorderlessHit::Resize(edge);
        }
    }
    match chrome {
        BorderlessChrome::Standalone if chrome_rows > 0 && py < chrome_rows as i32 * cell_h => {
            return BorderlessHit::Caption;
        }
        BorderlessChrome::Integrated if !drag_rects.is_empty() => {
            let cx = (px / cell_w) as u16;
            let cy = (py / cell_h) as u16;
            if drag_rects.iter().any(|rect| rect.contains(cx, cy)) {
                return BorderlessHit::Caption;
            }
        }
        _ => {}
    }
    BorderlessHit::Client
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChromeColors {
    background: (u8, u8, u8),
    text: (u8, u8, u8),
    border: (u8, u8, u8),
    hover: (u8, u8, u8),
    pressed: (u8, u8, u8),
    close_hover: (u8, u8, u8),
    close_pressed: (u8, u8, u8),
    close_text: (u8, u8, u8),
}

fn blend_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let mix = |x: u8, y: u8| {
        ((x as f32) * (1.0 - t) + (y as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

fn borderless_chrome_colors(background: (u8, u8, u8)) -> ChromeColors {
    let luma = (0.2126 * background.0 as f32
        + 0.7152 * background.1 as f32
        + 0.0722 * background.2 as f32)
        / 255.0;
    if luma < 0.5 {
        ChromeColors {
            background: blend_rgb(background, (255, 255, 255), 0.08),
            text: (236, 240, 246),
            border: blend_rgb(background, (255, 255, 255), 0.22),
            hover: blend_rgb(background, (255, 255, 255), 0.16),
            pressed: blend_rgb(background, (255, 255, 255), 0.28),
            close_hover: (196, 43, 28),
            close_pressed: (154, 30, 20),
            close_text: (255, 255, 255),
        }
    } else {
        ChromeColors {
            background: blend_rgb(background, (0, 0, 0), 0.06),
            text: (28, 34, 42),
            border: blend_rgb(background, (0, 0, 0), 0.22),
            hover: blend_rgb(background, (0, 0, 0), 0.10),
            pressed: blend_rgb(background, (0, 0, 0), 0.20),
            close_hover: (196, 43, 28),
            close_pressed: (154, 30, 20),
            close_text: (255, 255, 255),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_chrome_icon(
    view: &mut View<'_>,
    rect: Rect,
    button: ChromeButton,
    maximized: bool,
    fg: crate::Color,
    bg: crate::Color,
    cell_w: i32,
    cell_h: i32,
) {
    let w = (rect.w as i32 * cell_w.max(1)) as f32;
    let h = (rect.h as i32 * cell_h.max(1)) as f32;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut canvas = view.vector_with_viewbox(rect, w, h);
    let stroke = Stroke::new(fg, 1.5);
    let cx = w * 0.5;
    let cy = h * 0.5;
    match button {
        ChromeButton::Minimize => {
            let half = (w * 0.18).clamp(3.0, 8.0);
            let y = cy + h * 0.06;
            canvas.line(cx - half, y, cx + half, y, stroke);
        }
        ChromeButton::Close => {
            let r = (h * 0.18).min(w * 0.22).clamp(3.0, 7.0);
            canvas.line(cx - r, cy - r, cx + r, cy + r, stroke);
            canvas.line(cx - r, cy + r, cx + r, cy - r, stroke);
        }
        ChromeButton::MaximizeRestore => {
            if maximized {
                let s = (h * 0.28).min(w * 0.30).clamp(4.0, 10.0);
                let fx = cx - s * 0.65;
                let fy = cy - s * 0.35;
                let bx = fx + s * 0.35;
                let by = fy - s * 0.35;
                canvas.stroke_rect(bx, by, s, s, stroke);
                canvas.fill_rect(fx, fy, s, s, Fill::new(bg));
                canvas.stroke_rect(fx, fy, s, s, stroke);
            } else {
                let s = (h * 0.34).min(w * 0.34).clamp(4.0, 11.0);
                canvas.stroke_rect(cx - s * 0.5, cy - s * 0.5, s, s, stroke);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_chrome_control_buttons(
    view: &mut View<'_>,
    geometry: &BorderlessChromeGeometry,
    maximized: bool,
    hot: Option<ChromeButton>,
    pressed: Option<ChromeButton>,
    base_bg: (u8, u8, u8),
    normal_fg: (u8, u8, u8),
    colors: &ChromeColors,
    cell_w: i32,
    cell_h: i32,
) {
    for button in [
        ChromeButton::Minimize,
        ChromeButton::MaximizeRestore,
        ChromeButton::Close,
    ] {
        let rect = geometry.button_rect(button);
        if rect.is_empty() {
            continue;
        }
        let close = button == ChromeButton::Close;
        let pressed_here = pressed == Some(button) && hot == Some(button);
        let hovered = hot == Some(button);
        let (bg, fg) = if pressed_here {
            if close {
                (colors.close_pressed, colors.close_text)
            } else {
                (colors.pressed, normal_fg)
            }
        } else if hovered {
            if close {
                (colors.close_hover, colors.close_text)
            } else {
                (colors.hover, normal_fg)
            }
        } else {
            (base_bg, normal_fg)
        };
        if hovered || pressed_here {
            let style = Style::new()
                .fg(crate::Color::rgb(fg.0, fg.1, fg.2))
                .bg(crate::Color::rgb(bg.0, bg.1, bg.2));
            view.fill_char(rect, ' ', style);
        }
        draw_chrome_icon(
            view,
            rect,
            button,
            maximized,
            crate::Color::rgb(fg.0, fg.1, fg.2),
            crate::Color::rgb(bg.0, bg.1, bg.2),
            cell_w,
            cell_h,
        );
    }
}

// ---------------------------------------------------------------------------
// Window state & message handling
// ---------------------------------------------------------------------------

struct WindowState<A: App> {
    app: A,
    ctx: Context,
    hwnd: HWND,
    cols: u16,
    rows: u16,
    buf: Buffer,
    client_px: (i32, i32),
    gfx: Gfx,
    timer_ms: u32,
    /// Whether the application needs to be redrawn into `buf` before the next
    /// present.
    dirty: bool,
    /// Guard against recursive resizing while enforcing the whole-cell size.
    snapping: bool,
    /// Requested font height at 96 DPI (logical pixels).
    base_font_height: i32,
    /// Current effective DPI (96 when DPI awareness is disabled).
    dpi: u32,
    /// Whether per-monitor DPI awareness was enabled by this window.
    dpi_aware: bool,
    /// Pending UTF-16 high surrogate from a previous `WM_CHAR`.
    pending_high_surrogate: u16,
    min_cols: u16,
    min_rows: u16,
    cursor: PointerShape,
    borderless: bool,
    borderless_chrome: BorderlessChrome,
    title: String,
    chrome_hot: Option<ChromeButton>,
    chrome_pressed: Option<ChromeButton>,
    chrome_tracking: bool,
    fullscreen: bool,
    windowed_style: isize,
    windowed_rect: RECT,
    /// Last normal (non-maximized, non-fullscreen) outer window rectangle.
    last_normal_rect: RECT,
    /// Client cell size of the last normal window state.
    last_normal_cols: u16,
    last_normal_rows: u16,
    /// Whether the last non-fullscreen state was maximized.
    last_maximized: bool,
    /// Optional placement persistence path.
    state_path: Option<PathBuf>,
    /// Scroll steps per standard wheel notch (clamped positive).
    wheel_lines_per_notch: f32,
    /// Fractional wheel step accumulators for vertical and horizontal wheels.
    wheel_acc_x: f32,
    wheel_acc_y: f32,
    /// Last IME anchor cell reported by the frame.
    ime_pos: Option<(u16, u16)>,
    /// Coalesces background wake requests.
    wake_pending: Arc<AtomicBool>,
    /// Window handle shared with background wake callbacks (0 when closed).
    wake_hwnd: Arc<AtomicUsize>,
    /// True when `WM_CLOSE` was posted by `ctx.quit()` rather than the user,
    /// so it should close immediately without `Event::CloseRequested`.
    skip_close_request: bool,
}

impl<A: App> WindowState<A> {
    fn standalone_chrome_active(&self) -> bool {
        self.borderless
            && !self.fullscreen
            && self.borderless_chrome == BorderlessChrome::Standalone
    }

    fn controls_active(&self) -> bool {
        self.borderless
            && !self.fullscreen
            && self.borderless_chrome != BorderlessChrome::None
            && self.cols > 0
    }

    fn chrome_rows(&self) -> u16 {
        if self.standalone_chrome_active() {
            BORDERLESS_TITLEBAR_ROWS
        } else {
            0
        }
    }

    fn app_controls_rect(&self) -> Option<Rect> {
        if self.borderless
            && !self.fullscreen
            && self.borderless_chrome == BorderlessChrome::Integrated
        {
            integrated_controls_rect(self.cols)
        } else {
            None
        }
    }

    fn sync_window_context(&mut self) {
        self.ctx.titlebar_rows = self.chrome_rows();
        self.ctx.window_controls_rect = self.app_controls_rect();
    }

    fn apply_dwm_frame(&self, hwnd: HWND) {
        apply_dwm_frame_attributes(
            hwnd,
            self.borderless,
            self.fullscreen,
            self.is_maximized(hwnd),
        );
    }

    fn is_maximized(&self, hwnd: HWND) -> bool {
        if hwnd.is_null() {
            self.last_maximized
        } else {
            unsafe { IsZoomed(hwnd) != 0 }
        }
    }

    fn chrome_geometry(&self) -> BorderlessChromeGeometry {
        borderless_chrome_geometry(self.cols, u16::from(self.controls_active()))
    }

    fn chrome_button_at_client(&self, px: i32, py: i32) -> Option<ChromeButton> {
        if !self.controls_active() || px < 0 || py < 0 {
            return None;
        }
        let cell_w = self.gfx.fonts.cell_w.max(1);
        let cell_h = self.gfx.fonts.cell_h.max(1);
        if py >= cell_h || px >= self.cols as i32 * cell_w {
            return None;
        }
        let cx = (px / cell_w) as u16;
        self.chrome_geometry().button_at(cx, 0)
    }

    fn in_standalone_strip_client(&self, px: i32, py: i32) -> bool {
        let chrome_rows = self.chrome_rows();
        if chrome_rows == 0 || px < 0 || py < 0 {
            return false;
        }
        let cell_w = self.gfx.fonts.cell_w.max(1);
        let cell_h = self.gfx.fonts.cell_h.max(1);
        px < self.cols as i32 * cell_w && py < chrome_rows as i32 * cell_h
    }

    fn over_chrome_interactive_client(&self, px: i32, py: i32) -> bool {
        self.chrome_button_at_client(px, py).is_some() || self.in_standalone_strip_client(px, py)
    }

    fn borderless_hit_at_client(&self, hwnd: HWND, px: i32, py: i32) -> BorderlessHit {
        let (client_w, client_h) = if self.client_px.0 > 0 && self.client_px.1 > 0 {
            self.client_px
        } else {
            let mut rc = RECT::default();
            if !hwnd.is_null() {
                unsafe { GetClientRect(hwnd, &mut rc) };
            }
            ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
        };
        borderless_hit_test(
            self.cols,
            client_w,
            client_h,
            self.gfx.fonts.cell_w,
            self.gfx.fonts.cell_h,
            self.borderless_chrome,
            self.chrome_rows(),
            self.is_maximized(hwnd),
            self.fullscreen,
            self.buf.window_drag_rects(),
            px,
            py,
        )
    }

    fn request_chrome_mouse_leave(&mut self, hwnd: HWND) {
        if self.chrome_tracking || hwnd.is_null() {
            return;
        }
        let mut event = TrackMouseEventData {
            cb_size: size_of::<TrackMouseEventData>() as u32,
            dw_flags: TME_LEAVE,
            hwnd_track: hwnd,
            dw_hover_time: 0,
        };
        if unsafe { TrackMouseEvent(&mut event) } != 0 {
            self.chrome_tracking = true;
        }
    }

    fn update_chrome_hover(&mut self, hwnd: HWND, px: i32, py: i32) {
        let next = self.chrome_button_at_client(px, py);
        if self.chrome_hot != next {
            self.chrome_hot = next;
            self.mark_dirty();
        }
        if next.is_some() {
            self.request_chrome_mouse_leave(hwnd);
        }
    }

    fn toggle_maximize(&mut self, hwnd: HWND) {
        let maximized = self.is_maximized(hwnd);
        unsafe {
            ShowWindow(hwnd, if maximized { SW_RESTORE } else { SW_MAXIMIZE });
        }
        self.mark_dirty();
    }

    fn activate_chrome_button(&mut self, hwnd: HWND, button: ChromeButton) {
        match button {
            ChromeButton::Minimize => unsafe {
                ShowWindow(hwnd, SW_MINIMIZE);
            },
            ChromeButton::MaximizeRestore => self.toggle_maximize(hwnd),
            ChromeButton::Close => unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            },
        }
        self.chrome_hot = None;
        self.chrome_pressed = None;
        self.mark_dirty();
    }

    fn draw_standalone_chrome(&mut self) {
        let chrome_rows = self.chrome_rows();
        if chrome_rows == 0 || self.cols == 0 {
            return;
        }
        let colors = borderless_chrome_colors(self.gfx.background);
        let geometry = self.chrome_geometry();
        let maximized = self.is_maximized(self.hwnd);
        let hot = self.chrome_hot;
        let pressed = self.chrome_pressed;
        let title = self.title.clone();
        let cell_w = self.gfx.fonts.cell_w.max(1);
        let cell_h = self.gfx.fonts.cell_h.max(1);
        let base_style = Style::new()
            .fg(crate::Color::rgb(
                colors.text.0,
                colors.text.1,
                colors.text.2,
            ))
            .bg(crate::Color::rgb(
                colors.background.0,
                colors.background.1,
                colors.background.2,
            ));
        {
            let mut view = self.buf.view();
            view.fill_char(geometry.strip, ' ', base_style);
            if geometry.title.w > 0 && !title.is_empty() {
                view.print_clipped(
                    geometry.title.x,
                    0,
                    geometry.title.w,
                    &title,
                    Style::new().fg(crate::Color::rgb(
                        colors.text.0,
                        colors.text.1,
                        colors.text.2,
                    )),
                );
            }
            view.hline(
                0,
                chrome_rows,
                self.cols,
                Line::thin(crate::Color::rgb(
                    colors.border.0,
                    colors.border.1,
                    colors.border.2,
                )),
            );
            draw_chrome_control_buttons(
                &mut view,
                &geometry,
                maximized,
                hot,
                pressed,
                colors.background,
                colors.text,
                &colors,
                cell_w,
                cell_h,
            );
        }
    }

    fn draw_integrated_chrome(&mut self) {
        if self.cols == 0 {
            return;
        }
        let geometry = self.chrome_geometry();
        let sample_x = [
            ChromeButton::Minimize,
            ChromeButton::MaximizeRestore,
            ChromeButton::Close,
        ]
        .into_iter()
        .filter_map(|button| {
            let rect = geometry.button_rect(button);
            (!rect.is_empty()).then_some(rect.x)
        })
        .min()
        .unwrap_or(0)
        .min(self.cols.saturating_sub(1));
        let cell = self.buf.cell(sample_x, 0);
        let base_style = cell.style;
        let base_bg = effective_bg(base_style, self.gfx.background);
        let colors = borderless_chrome_colors(base_bg);
        let fg_color = if base_style.mods.contains(Mods::REVERSED) {
            base_style.bg
        } else {
            base_style.fg
        };
        let normal_fg = if fg_color.is_reset() {
            colors.text
        } else {
            fg_color.resolve(colors.text)
        };
        let maximized = self.is_maximized(self.hwnd);
        let hot = self.chrome_hot;
        let pressed = self.chrome_pressed;
        let cell_w = self.gfx.fonts.cell_w.max(1);
        let cell_h = self.gfx.fonts.cell_h.max(1);
        let mut view = self.buf.view();
        draw_chrome_control_buttons(
            &mut view, &geometry, maximized, hot, pressed, base_bg, normal_fg, &colors, cell_w,
            cell_h,
        );
    }

    fn draw_borderless_chrome(&mut self) {
        if !self.borderless || self.fullscreen || self.cols == 0 {
            return;
        }
        match self.borderless_chrome {
            BorderlessChrome::Standalone => self.draw_standalone_chrome(),
            BorderlessChrome::Integrated => self.draw_integrated_chrome(),
            BorderlessChrome::None => {}
        }
    }

    /// Mirror the frame's IME anchor cell into the IME context so the
    /// composition and candidate windows follow the caret.
    fn sync_ime_position(&mut self, hwnd: HWND, force: bool) {
        let pos = self.buf.ime_position();
        if !force && pos == self.ime_pos {
            return;
        }
        if let Some(cell) = pos {
            unsafe {
                place_ime_windows(hwnd, self.gfx.fonts.cell_w, self.gfx.fonts.cell_h, cell);
            }
        }
        self.ime_pos = pos;
    }

    fn redraw(&mut self) {
        self.buf.clear();
        self.buf.set_window_controls_rect(self.app_controls_rect());
        let chrome_rows = self.chrome_rows();
        {
            let mut root = self.buf.view();
            if chrome_rows > 0 {
                let mut content = root.region(Rect::new(0, chrome_rows, self.cols, self.rows));
                self.app.draw(&mut content);
            } else {
                self.app.draw(&mut root);
            }
        }
        if self.controls_active() {
            self.draw_borderless_chrome();
        }
    }

    /// Apply backend commands queued on `ctx` during `update`.
    fn flush_commands(&mut self) {
        if let Some(text) = self.ctx.take_clipboard()
            && !self.hwnd.is_null()
        {
            unsafe {
                let _ = write_clipboard_text(self.hwnd, &text);
            }
        }
        if let Some(shape) = self.ctx.take_cursor() {
            self.cursor = shape;
            if !self.hwnd.is_null() {
                self.apply_cursor();
            }
        }
        if let Some(color) = self.ctx.take_background_color() {
            let resolved = resolve_background(color);
            if self.gfx.set_background(resolved) {
                // History mismatch forces a full target clear with the new
                // background, including exposed margins outside the grid.
                self.mark_dirty();
            }
        }
        if let Some(enabled) = self.ctx.take_fullscreen()
            && !self.hwnd.is_null()
        {
            unsafe { self.set_fullscreen_mode(self.hwnd, enabled) };
        }
        if let Some(title) = self.ctx.take_title() {
            self.title = title.clone();
            if !self.hwnd.is_null() {
                let wide = to_wide(&title);
                unsafe {
                    let _ = SetWindowTextW(self.hwnd, wide.as_ptr());
                }
            }
            if self.chrome_rows() > 0 {
                self.mark_dirty();
            }
        }
    }

    fn dispatch(&mut self, event: Event) {
        if !self.ctx.running {
            return;
        }
        self.app.update(&mut self.ctx, event);
        self.flush_commands();
        if !self.ctx.running {
            if !self.hwnd.is_null() {
                self.skip_close_request = true;
                unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) };
            }
            return;
        }
        // Defer `App::draw` to `WM_PAINT`: multiple updates arriving before
        // the next paint are coalesced into a single frame build/render.
        self.mark_dirty();
    }

    /// Accumulate a raw wheel delta and dispatch whole-step wheel events,
    /// preserving any fractional remainder for precision touchpads.
    #[allow(clippy::too_many_arguments)]
    fn dispatch_wheel(
        &mut self,
        horizontal: bool,
        delta: i16,
        x: u16,
        y: u16,
        x_frac: u8,
        y_frac: u8,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) {
        let lines = self.wheel_lines_per_notch;
        let steps = if horizontal {
            accumulate_wheel_steps(&mut self.wheel_acc_x, delta, lines)
        } else {
            accumulate_wheel_steps(&mut self.wheel_acc_y, delta, lines)
        };
        if steps == 0 {
            return;
        }
        let sign = steps.signum() as i16;
        let count = steps.unsigned_abs();
        let (kind, wheel_x, wheel_y) = if horizontal {
            let kind = if steps > 0 {
                MouseKind::ScrollRight
            } else {
                MouseKind::ScrollLeft
            };
            (kind, sign * WHEEL_DELTA_I16, 0)
        } else {
            let kind = if steps > 0 {
                MouseKind::ScrollUp
            } else {
                MouseKind::ScrollDown
            };
            (kind, 0, sign * WHEEL_DELTA_I16)
        };
        for _ in 0..count {
            self.dispatch(Event::Mouse(MouseEvent {
                x,
                y,
                x_frac,
                y_frac,
                kind,
                clicks: 0,
                ctrl,
                alt,
                shift,
                wheel_x,
                wheel_y,
            }));
        }
    }

    fn apply_cursor(&self) {
        let handle = match self.cursor {
            PointerShape::Arrow => unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            PointerShape::IBeam => unsafe { LoadCursorW(ptr::null_mut(), IDC_IBEAM) },
            PointerShape::Hand => unsafe { LoadCursorW(ptr::null_mut(), IDC_HAND) },
            PointerShape::Crosshair => unsafe { LoadCursorW(ptr::null_mut(), IDC_CROSS) },
            PointerShape::Wait => unsafe { LoadCursorW(ptr::null_mut(), IDC_WAIT) },
            PointerShape::ResizeHorizontal => unsafe { LoadCursorW(ptr::null_mut(), IDC_SIZEWE) },
            PointerShape::ResizeVertical => unsafe { LoadCursorW(ptr::null_mut(), IDC_SIZENS) },
            PointerShape::Hidden => ptr::null_mut(),
        };
        unsafe {
            SetCursor(handle);
        }
    }

    unsafe fn set_fullscreen_mode(&mut self, hwnd: HWND, enabled: bool) {
        if self.fullscreen == enabled {
            return;
        }
        if enabled {
            self.windowed_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
            let mut rect = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut rect) };
            self.windowed_rect = rect;
            let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            let mut info = MonitorInfo {
                cb_size: size_of::<MonitorInfo>() as u32,
                rc_monitor: rect,
                rc_work: rect,
                flags: 0,
            };
            if !monitor.is_null() {
                let _ = unsafe { GetMonitorInfoW(monitor, &mut info) };
            }
            let rc = info.rc_monitor;
            self.fullscreen = true;
            self.sync_window_context();
            self.chrome_hot = None;
            self.chrome_pressed = None;
            self.chrome_tracking = false;
            unsafe {
                SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as isize);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    rc.left,
                    rc.top,
                    (rc.right - rc.left).max(1),
                    (rc.bottom - rc.top).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            self.apply_dwm_frame(hwnd);
        } else {
            self.fullscreen = false;
            self.sync_window_context();
            self.chrome_hot = None;
            self.chrome_pressed = None;
            self.chrome_tracking = false;
            let r = self.windowed_rect;
            unsafe {
                SetWindowLongPtrW(hwnd, GWL_STYLE, self.windowed_style);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    r.left,
                    r.top,
                    (r.right - r.left).max(1),
                    (r.bottom - r.top).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            self.apply_dwm_frame(hwnd);
        }
        self.mark_dirty();
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, ptr::null(), 0) };
        }
    }

    unsafe fn on_resize(&mut self, hwnd: HWND, wparam: WPARAM) {
        self.hwnd = hwnd;
        let mut rc = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rc) };
        let cw = (rc.right - rc.left).max(0);
        let ch = (rc.bottom - rc.top).max(0);
        if cw == 0 || ch == 0 {
            return; // minimized or zero-sized; keep the previous buffer
        }
        let cell_w = self.gfx.fonts.cell_w;
        let cell_h = self.gfx.fonts.cell_h;
        self.sync_window_context();
        let chrome_rows = self.chrome_rows();

        // A non-maximized window's client area must always be an exact
        // multiple of the character cell size (including the standalone
        // borderless titlebar strip when enabled). WM_SIZING already snaps
        // mouse drags; this also
        // catches off-grid sizes from Windows Snap / Aero / programmatic
        // SetWindowPos. Maximized/fullscreen windows are exempt and simply
        // show as many whole cells as fit.
        let zoomed = wparam as u32 == SIZE_MAXIMIZED || unsafe { IsZoomed(hwnd) != 0 };
        let maximized = zoomed || self.fullscreen;
        let was_maximized = self.last_maximized;
        if !self.fullscreen {
            self.last_maximized = zoomed;
        }
        let maximized_changed = !self.fullscreen && was_maximized != zoomed;
        if maximized_changed {
            self.apply_dwm_frame(hwnd);
        }
        if !maximized {
            let cols = nearest_cells(cw, cell_w).max(self.min_cols as i32);
            let total_rows =
                nearest_cells(ch, cell_h).max(self.min_rows as i32 + chrome_rows as i32);
            let rows = total_rows
                .saturating_sub(chrome_rows as i32)
                .max(self.min_rows as i32);
            let mut wr = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut wr) };
            let cur_outer_w = wr.right - wr.left;
            let cur_outer_h = wr.bottom - wr.top;
            let (inset_w, inset_h) = if self.borderless {
                (0, 0)
            } else {
                ((cur_outer_w - cw).max(0), (cur_outer_h - ch).max(0))
            };
            let want_w = cols * cell_w + inset_w;
            let want_h = (rows + chrome_rows as i32) * cell_h + inset_h;
            if (cur_outer_w != want_w || cur_outer_h != want_h) && !self.snapping {
                self.snapping = true;
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        0,
                        0,
                        want_w,
                        want_h,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                self.snapping = false;
                // The WM_SIZE sent by SetWindowPos updates the buffer with the
                // snapped dimensions.
                return;
            }
        }

        let px_changed = self.client_px != (cw, ch);
        self.client_px = (cw, ch);
        let new_cols = (cw / cell_w).max(self.min_cols as i32).min(u16::MAX as i32) as u16;
        let new_rows = ((ch / cell_h) - chrome_rows as i32)
            .max(self.min_rows as i32)
            .min(u16::MAX as i32) as u16;
        if !maximized {
            self.last_normal_cols = new_cols;
            self.last_normal_rows = new_rows;
            let mut wr = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut wr) };
            if wr.right > wr.left && wr.bottom > wr.top {
                self.last_normal_rect = wr;
            }
        }
        let total_rows = new_rows.saturating_add(chrome_rows);
        let grid_changed = new_cols != self.cols || new_rows != self.rows;
        let buf_changed = self.buf.width() != new_cols || self.buf.height() != total_rows;
        if grid_changed {
            self.cols = new_cols;
            self.rows = new_rows;
            self.ctx.width = new_cols;
            self.ctx.height = new_rows;
        }
        self.sync_window_context();
        if buf_changed {
            self.buf.resize(new_cols, total_rows);
        }
        if grid_changed {
            self.dispatch(Event::Resize(new_cols, new_rows));
        } else if px_changed || buf_changed || maximized_changed {
            if buf_changed || maximized_changed {
                self.dirty = true;
            }
            // The cell grid did not change, so the existing buffer is still
            // valid; just present it at the new pixel size (or redraw the
            // maximize/restore glyph when the zoom state changed).
            if !self.hwnd.is_null() {
                unsafe { InvalidateRect(self.hwnd, ptr::null(), 0) };
            }
        }
    }

    unsafe fn on_paint(&mut self, hwnd: HWND) {
        // A non-dirty paint is an OS expose/occlusion or pixel-size change:
        // repaint the whole retained target. Only dirty frames are eligible
        // for incremental (dirty-region) updates.
        let force_full = !self.dirty;
        if self.dirty {
            self.redraw();
            self.dirty = false;
        }
        if !hwnd.is_null() {
            self.sync_ime_position(hwnd, false);
        }
        let ok = self.gfx.prepare_target(hwnd) && self.gfx.render(&self.buf, force_full);
        unsafe {
            ValidateRect(hwnd, ptr::null());
        }
        if !ok {
            // Device lost / target creation failed: request another paint so
            // the window recovers even if no input or tick arrives.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }

    fn dispatch_text_code(&mut self, raw: u32) {
        let mut ch: Option<char> = None;
        if (0xD800..=0xDBFF).contains(&raw) {
            self.pending_high_surrogate = raw as u16;
            return;
        } else if (0xDC00..=0xDFFF).contains(&raw) {
            let hi = self.pending_high_surrogate;
            self.pending_high_surrogate = 0;
            if (0xD800..=0xDBFF).contains(&(hi as u32)) {
                let cp = 0x10000 + (((hi as u32 - 0xD800) << 10) | (raw - 0xDC00));
                ch = char::from_u32(cp);
            }
        } else {
            self.pending_high_surrogate = 0;
            if raw >= 0x20 && raw != 0x7F {
                ch = char::from_u32(raw);
            }
        }
        if let Some(ch) = ch {
            let (ctrl, alt, shift) = modifier_state();
            self.dispatch(Event::Key(KeyEvent {
                key: Key::Char(ch),
                ctrl,
                alt,
                shift,
            }));
        }
    }

    /// Commit a string produced by the IME as printable character events.
    fn dispatch_ime_result(&mut self, text: &str) {
        for ch in text.chars() {
            if ch == '\r' || ch == '\n' || ch == '\t' || ch >= ' ' && ch != '\x7f' {
                self.dispatch(Event::Key(KeyEvent {
                    key: Key::Char(ch),
                    ctrl: false,
                    alt: false,
                    shift: false,
                }));
            }
        }
    }

    /// Handle `WM_IME_COMPOSITION` when the application draws the preedit
    /// inline: commit results as keys and report composition updates.
    unsafe fn handle_ime_composition(&mut self, hwnd: HWND, flags: u32) {
        let himc = unsafe { ImmGetContext(hwnd) };
        if himc.is_null() {
            return;
        }
        if flags & GCS_RESULTSTR != 0 {
            let text = unsafe { ime_composition_string(himc, GCS_RESULTSTR) };
            self.dispatch(Event::Composition(None));
            self.dispatch_ime_result(&text);
        }
        if flags & GCS_COMPSTR != 0 {
            let text = unsafe { ime_composition_string(himc, GCS_COMPSTR) };
            let composition = if text.is_empty() { None } else { Some(text) };
            self.dispatch(Event::Composition(composition));
        }
        unsafe {
            let _ = ImmReleaseContext(hwnd, himc);
        }
    }

    unsafe fn handle(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_CREATE => {
                self.hwnd = hwnd;
                0
            }
            WM_NCCALCSIZE if self.borderless && wparam != 0 => {
                // The window keeps the native WS_OVERLAPPEDWINDOW frame style
                // so DWM retains Win10/11 shadow, thin border, rounded corners
                // and snap/maximize animations. Returning 0 without calling
                // DefWindowProc lets the client area cover the whole window
                // (removing the native caption bar and letting the app/canvat
                // draw titlebar row 0), while our WM_NCHITTEST supplies
                // caption/button/resize regions.
                //
                // When maximized, Windows places a WS_OVERLAPPEDWINDOW's outer
                // rectangle slightly beyond the monitor work area by the
                // invisible resize-border overhang (SM_CXSIZEFRAME +
                // SM_CXPADDEDBORDER); with client == window rect that would
                // clip the top row above the work area and push the bottom row
                // below it. Pin the maximized client rectangle to the monitor
                // work area exactly so row 0, buttons, bottom row and taskbar
                // all stay visible; DWM still composes the native frame.
                if !self.fullscreen && self.is_maximized(hwnd) {
                    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                    if !monitor.is_null() {
                        let mut mi = MonitorInfo {
                            cb_size: size_of::<MonitorInfo>() as u32,
                            rc_monitor: RECT::default(),
                            rc_work: RECT::default(),
                            flags: 0,
                        };
                        if unsafe { GetMonitorInfoW(monitor, &mut mi) } != 0
                            && mi.rc_work.right > mi.rc_work.left
                            && mi.rc_work.bottom > mi.rc_work.top
                        {
                            let params = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
                            params.rgrc[0] = mi.rc_work;
                        }
                    }
                }
                0
            }
            WM_SIZE => {
                unsafe { self.on_resize(hwnd, wparam) };
                0
            }
            WM_MOVE => {
                if !self.fullscreen && unsafe { IsZoomed(hwnd) == 0 && IsIconic(hwnd) == 0 } {
                    let mut wr = RECT::default();
                    unsafe { GetWindowRect(hwnd, &mut wr) };
                    if wr.right > wr.left && wr.bottom > wr.top {
                        self.last_normal_rect = wr;
                    }
                }
                0
            }
            WM_PAINT => {
                unsafe { self.on_paint(hwnd) };
                0
            }
            WM_ERASEBKGND => 1,
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                // Borderless windows use WS_THICKFRAME + WM_NCCALCSIZE=0 (no
                // frame), so never add native frame insets to min/max values.
                let (inset_w, inset_h) = if self.borderless {
                    (0, 0)
                } else {
                    frame_insets(hwnd)
                };
                let chrome_rows = self.chrome_rows() as i32;
                info.ptMinTrackSize.x =
                    (self.min_cols as i32 * self.gfx.fonts.cell_w + inset_w).max(1);
                info.ptMinTrackSize.y =
                    ((self.min_rows as i32 + chrome_rows) * self.gfx.fonts.cell_h + inset_h).max(1);
                if self.borderless && !self.fullscreen {
                    // Maximize borderless windows to the monitor work area
                    // (leaving the taskbar visible), matching framed windows.
                    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                    if !monitor.is_null() {
                        let mut mi = MonitorInfo {
                            cb_size: size_of::<MonitorInfo>() as u32,
                            rc_monitor: RECT::default(),
                            rc_work: RECT::default(),
                            flags: 0,
                        };
                        if unsafe { GetMonitorInfoW(monitor, &mut mi) } != 0
                            && mi.rc_work.right > mi.rc_work.left
                            && mi.rc_work.bottom > mi.rc_work.top
                        {
                            info.ptMaxPosition.x = mi.rc_work.left - mi.rc_monitor.left;
                            info.ptMaxPosition.y = mi.rc_work.top - mi.rc_monitor.top;
                            info.ptMaxSize.x = (mi.rc_work.right - mi.rc_work.left).max(1);
                            info.ptMaxSize.y = (mi.rc_work.bottom - mi.rc_work.top).max(1);
                        }
                    }
                }
                0
            }
            WM_NCHITTEST if self.borderless => {
                let (sx, sy) = lparam_point(lparam);
                let mut point = POINT { x: sx, y: sy };
                unsafe { ScreenToClient(hwnd, &mut point) };
                match self.borderless_hit_at_client(hwnd, point.x, point.y) {
                    BorderlessHit::Client | BorderlessHit::Button(_) => HTCLIENT as LRESULT,
                    BorderlessHit::Caption => HTCAPTION as LRESULT,
                    BorderlessHit::Resize(edge) => edge.hit_code() as LRESULT,
                }
            }
            WM_NCLBUTTONDBLCLK if self.borderless => {
                let (sx, sy) = lparam_point(lparam);
                let mut point = POINT { x: sx, y: sy };
                unsafe { ScreenToClient(hwnd, &mut point) };
                if matches!(
                    self.borderless_hit_at_client(hwnd, point.x, point.y),
                    BorderlessHit::Caption
                ) {
                    self.toggle_maximize(hwnd);
                    0
                } else {
                    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
                }
            }
            WM_NCMOUSEMOVE if self.borderless => {
                let (sx, sy) = lparam_point(lparam);
                let mut point = POINT { x: sx, y: sy };
                unsafe { ScreenToClient(hwnd, &mut point) };
                self.update_chrome_hover(hwnd, point.x, point.y);
                0
            }
            WM_MOUSELEAVE => {
                self.chrome_tracking = false;
                if self.chrome_hot.take().is_some() {
                    self.mark_dirty();
                }
                0
            }
            WM_SETCURSOR => {
                let hit = (lparam & 0xFFFF) as u32;
                if hit == HTCLIENT {
                    let over_chrome = if self.borderless && self.controls_active() {
                        let mut point = POINT::default();
                        if unsafe { GetCursorPos(&mut point) } != 0 {
                            unsafe { ScreenToClient(hwnd, &mut point) };
                            self.over_chrome_interactive_client(point.x, point.y)
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if over_chrome {
                        unsafe {
                            SetCursor(LoadCursorW(ptr::null_mut(), IDC_ARROW));
                        }
                    } else {
                        self.apply_cursor();
                    }
                    1
                } else {
                    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
                }
            }
            WM_PASTE => {
                if let Some(text) = unsafe { read_clipboard_text(hwnd) } {
                    self.dispatch(Event::Paste(text));
                }
                0
            }
            WM_ACTIVATE => {
                if (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                    // Never leave a drag/resize pointer or chrome hover stuck
                    // when the window deactivates; apps may still override this
                    // in Event::Blur.
                    let had_chrome =
                        self.chrome_hot.take().is_some() | self.chrome_pressed.take().is_some();
                    if had_chrome {
                        self.mark_dirty();
                    }
                    self.ctx.reset_cursor();
                    self.dispatch(Event::Blur);
                }
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
            WM_CANVAT_WAKE => {
                self.wake_pending.store(false, Ordering::Release);
                self.dispatch(Event::Wake);
                0
            }
            WM_DROPFILES => {
                let hdrop = wparam as *mut core::ffi::c_void;
                if !hdrop.is_null() {
                    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, ptr::null_mut(), 0) };
                    let mut paths = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        let len = unsafe { DragQueryFileW(hdrop, i, ptr::null_mut(), 0) };
                        if len == 0 {
                            continue;
                        }
                        let mut buf = vec![0u16; len as usize + 1];
                        let copied =
                            unsafe { DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32) };
                        if copied > 0 {
                            let s = String::from_utf16_lossy(&buf[..copied as usize]);
                            paths.push(PathBuf::from(s));
                        }
                    }
                    unsafe { DragFinish(hdrop) };
                    if !paths.is_empty() {
                        self.dispatch(Event::FilesDropped(paths));
                    }
                }
                0
            }
            WM_DPICHANGED => {
                // Moving to a monitor with a different DPI: rebuild text
                // formats and cell metrics for the new DPI, then adopt the
                // OS-suggested window rectangle; WM_SIZE snaps it back to
                // whole cells.
                let msg_dpi = (wparam & 0xFFFF) as u32;
                let new_dpi = if msg_dpi >= 48 {
                    msg_dpi
                } else {
                    unsafe { GetDpiForWindow(hwnd) }
                };
                if self.dpi_aware
                    && new_dpi >= 48
                    && self.gfx.update_dpi(self.base_font_height, new_dpi).is_ok()
                {
                    self.dpi = new_dpi;
                }
                let suggested = unsafe { *(lparam as *const RECT) };
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        (suggested.right - suggested.left).max(1),
                        (suggested.bottom - suggested.top).max(1),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                self.apply_dwm_frame(hwnd);
                self.mark_dirty();
                0
            }
            WM_SIZING => {
                // Snap the proposed outer rectangle so the resulting client
                // area is a whole number of character cells (including the
                // standalone borderless titlebar strip when used). The edge
                // being dragged moves; the opposite edge stays anchored.
                let edge = wparam as u32;
                let (inset_w, inset_h) = if self.borderless {
                    (0, 0)
                } else {
                    frame_insets(hwnd)
                };
                let chrome_rows = self.chrome_rows() as i32;
                let rc = unsafe { &mut *(lparam as *mut RECT) };
                let client_w = (rc.right - rc.left) - inset_w;
                let client_h = (rc.bottom - rc.top) - inset_h;
                let cols = nearest_cells(client_w, self.gfx.fonts.cell_w).max(self.min_cols as i32);
                let total_rows = nearest_cells(client_h, self.gfx.fonts.cell_h)
                    .max(self.min_rows as i32 + chrome_rows);
                let rows = total_rows
                    .saturating_sub(chrome_rows)
                    .max(self.min_rows as i32);
                let outer_w = cols * self.gfx.fonts.cell_w + inset_w;
                let outer_h = (rows + chrome_rows) * self.gfx.fonts.cell_h + inset_h;
                let left_edge = matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT);
                let top_edge = matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT);
                if left_edge {
                    rc.left = rc.right - outer_w;
                } else {
                    rc.right = rc.left + outer_w;
                }
                if top_edge {
                    rc.top = rc.bottom - outer_h;
                } else {
                    rc.bottom = rc.top + outer_h;
                }
                1 // TRUE: the rectangle was modified
            }
            WM_TIMER => {
                if wparam == TIMER_ID {
                    self.ctx.ticks = self.ctx.ticks.wrapping_add(1);
                    self.dispatch(Event::Tick);
                }
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam as u16;
                let (ctrl, alt, shift) = modifier_state();
                // Ctrl+V pastes Unicode text from the clipboard.
                if ctrl && !alt && vk == 0x56 {
                    if let Some(text) = unsafe { read_clipboard_text(hwnd) } {
                        self.dispatch(Event::Paste(text));
                    }
                    return 0;
                }
                let key = map_key(vk, shift);
                let ev = KeyEvent {
                    key,
                    ctrl,
                    alt,
                    shift,
                };
                // Plain printable text (including Alt/AltGr combinations) is
                // delivered by WM_CHAR so the active keyboard layout and
                // Unicode/IME input work. Only Ctrl-only shortcuts and
                // non-character keys are emitted from the virtual key here.
                if matches!(ev.key, Key::Char(_)) && !(ctrl && !alt) {
                    return 0;
                }
                self.dispatch(Event::Key(ev));
                0
            }
            WM_IME_SETCONTEXT => {
                // The application draws the composition (preedit) inline in
                // the character grid; hide only the default IME composition
                // window and keep candidate windows enabled.
                let lp = lparam & !((ISC_SHOWUICOMPOSITIONWINDOW as usize) as LPARAM);
                unsafe { DefWindowProcW(hwnd, msg, wparam, lp) }
            }
            WM_IME_STARTCOMPOSITION => {
                if !hwnd.is_null() {
                    if self.dirty {
                        self.redraw();
                        self.dirty = false;
                    }
                    self.sync_ime_position(hwnd, true);
                }
                self.dispatch(Event::Composition(None));
                0
            }
            WM_IME_COMPOSITION => {
                if !hwnd.is_null() {
                    self.sync_ime_position(hwnd, true);
                    unsafe { self.handle_ime_composition(hwnd, lparam as u32) };
                }
                0
            }
            WM_IME_ENDCOMPOSITION => {
                self.dispatch(Event::Composition(None));
                0
            }
            WM_CHAR | WM_IME_CHAR => {
                self.dispatch_text_code((wparam & 0xFFFF) as u32);
                0
            }
            WM_UNICHAR => {
                if wparam == 0xFFFF {
                    1 // accept WM_UNICHAR
                } else {
                    self.dispatch_text_code(wparam as u32);
                    0
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MBUTTONDBLCLK
            | WM_MOUSEMOVE => {
                let (px, py) = lparam_point(lparam);
                if self.borderless {
                    let in_strip = self.in_standalone_strip_client(px, py);
                    let over_button = self.chrome_button_at_client(px, py);
                    match msg {
                        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                            if let Some(button) = over_button {
                                self.chrome_hot = Some(button);
                                self.chrome_pressed = Some(button);
                                unsafe {
                                    SetCapture(hwnd);
                                }
                                self.request_chrome_mouse_leave(hwnd);
                                self.mark_dirty();
                                return 0;
                            }
                            if in_strip {
                                return 0;
                            }
                        }
                        WM_LBUTTONUP => {
                            if self.chrome_pressed.is_some() || over_button.is_some() || in_strip {
                                unsafe {
                                    ReleaseCapture();
                                }
                                let released = over_button;
                                let pressed = self.chrome_pressed.take();
                                self.chrome_hot = released;
                                if let (Some(button), Some(hit)) = (pressed, released)
                                    && button == hit
                                {
                                    self.activate_chrome_button(hwnd, button);
                                }
                                self.mark_dirty();
                                return 0;
                            }
                        }
                        WM_MOUSEMOVE => {
                            if self.chrome_pressed.is_some() || over_button.is_some() || in_strip {
                                self.update_chrome_hover(hwnd, px, py);
                                if over_button.is_some()
                                    || in_strip
                                    || self.chrome_pressed.is_some()
                                {
                                    return 0;
                                }
                            }
                        }
                        WM_RBUTTONDOWN | WM_RBUTTONUP | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN
                        | WM_MBUTTONUP | WM_MBUTTONDBLCLK
                            if over_button.is_some() || in_strip =>
                        {
                            return 0;
                        }
                        _ => {}
                    }
                }
                if msg == WM_MOUSEMOVE && self.chrome_hot.take().is_some() {
                    self.mark_dirty();
                }
                let cell_w = self.gfx.fonts.cell_w;
                let cell_h = self.gfx.fonts.cell_h;
                let chrome_px_h = self.chrome_rows() as i32 * cell_h;
                let (x, x_frac) = cell_coord_from_pixels(px, cell_w, self.cols);
                let (y, y_frac) = cell_coord_from_pixels(py - chrome_px_h, cell_h, self.rows);
                let (ctrl, alt, shift) = modifier_state();
                let kind = match msg {
                    WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => MouseKind::Down(MouseButton::Left),
                    WM_LBUTTONUP => MouseKind::Up(MouseButton::Left),
                    WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => MouseKind::Down(MouseButton::Right),
                    WM_RBUTTONUP => MouseKind::Up(MouseButton::Right),
                    WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => MouseKind::Down(MouseButton::Middle),
                    WM_MBUTTONUP => MouseKind::Up(MouseButton::Middle),
                    _ => {
                        if wparam & 0x0001 != 0 {
                            MouseKind::Drag(MouseButton::Left)
                        } else if wparam & 0x0002 != 0 {
                            MouseKind::Drag(MouseButton::Right)
                        } else if wparam & 0x0010 != 0 {
                            MouseKind::Drag(MouseButton::Middle)
                        } else {
                            MouseKind::Move
                        }
                    }
                };
                let clicks = match msg {
                    WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK => 2,
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => 1,
                    _ => 0,
                };
                match kind {
                    MouseKind::Down(_) => unsafe {
                        SetCapture(hwnd);
                    },
                    MouseKind::Up(_) => unsafe {
                        ReleaseCapture();
                    },
                    _ => {}
                }
                self.dispatch(Event::Mouse(MouseEvent {
                    x,
                    y,
                    x_frac,
                    y_frac,
                    kind,
                    clicks,
                    ctrl,
                    alt,
                    shift,
                    wheel_x: 0,
                    wheel_y: 0,
                }));
                0
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16;
                if delta != 0 {
                    let (sx, sy) = lparam_point(lparam);
                    let mut point = POINT { x: sx, y: sy };
                    unsafe { ScreenToClient(hwnd, &mut point) };
                    if self.borderless && self.over_chrome_interactive_client(point.x, point.y) {
                        return 0;
                    }
                    let cell_w = self.gfx.fonts.cell_w;
                    let cell_h = self.gfx.fonts.cell_h;
                    let chrome_px_h = self.chrome_rows() as i32 * cell_h;
                    let (x, x_frac) = cell_coord_from_pixels(point.x, cell_w, self.cols);
                    let (y, y_frac) =
                        cell_coord_from_pixels(point.y - chrome_px_h, cell_h, self.rows);
                    let (ctrl, alt, shift) = modifier_state();
                    self.dispatch_wheel(
                        msg == WM_MOUSEHWHEEL,
                        delta,
                        x,
                        y,
                        x_frac,
                        y_frac,
                        ctrl,
                        alt,
                        shift,
                    );
                }
                0
            }
            WM_CLOSE => {
                if self.skip_close_request {
                    self.skip_close_request = false;
                    unsafe { DestroyWindow(hwnd) };
                    return 0;
                }
                self.ctx.close_cancelled = false;
                if self.ctx.running {
                    self.app.update(&mut self.ctx, Event::CloseRequested);
                    self.flush_commands();
                }
                if self.ctx.close_cancelled {
                    self.ctx.running = true;
                    self.ctx.close_cancelled = false;
                    self.mark_dirty();
                    return 0;
                }
                unsafe { DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                self.wake_hwnd.store(0, Ordering::Release);
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }
}

/// Read a Unicode composition/result string from the IME context.
unsafe fn ime_composition_string(himc: *mut core::ffi::c_void, index: u32) -> String {
    let bytes = unsafe { ImmGetCompositionStringW(himc, index, ptr::null_mut(), 0) };
    if bytes <= 0 {
        return String::new();
    }
    let units = (bytes as usize).div_ceil(2);
    let mut buf = vec![0u16; units];
    let copied = unsafe {
        ImmGetCompositionStringW(
            himc,
            index,
            buf.as_mut_ptr() as *mut core::ffi::c_void,
            (units * 2) as u32,
        )
    };
    if copied <= 0 {
        return String::new();
    }
    let len = (copied as usize / 2).min(units);
    String::from_utf16_lossy(&buf[..len])
}

/// Close a console window owned solely by this process.
///
/// A console shared with a parent shell (for example `cargo run` in a
/// terminal) is left alone. Detaching from a private console closes its
/// window; `FreeConsole` also succeeds when the process has no console.
fn detach_private_console() {
    unsafe {
        if GetConsoleWindow().is_null() {
            return;
        }
        let mut pids = [0u32; 2];
        let count = GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32);
        if count == 1 {
            let _ = FreeConsole();
        }
    }
}

/// Position the IME composition and candidate windows at `cell`.
///
/// `cell_w`/`cell_h` are physical pixels per character cell; IMM coordinates
/// are client pixels. Candidate list 0 uses `CFS_EXCLUDE` with the caret cell
/// as the exclusion rectangle so Chinese/Japanese IMEs open their candidate
/// window next to the caret without covering it.
unsafe fn place_ime_windows(hwnd: HWND, cell_w: i32, cell_h: i32, cell: (u16, u16)) {
    if cell_w <= 0 || cell_h <= 0 {
        return;
    }
    let himc = unsafe { ImmGetContext(hwnd) };
    if himc.is_null() {
        return;
    }
    let x = cell.0 as i32 * cell_w;
    let y = cell.1 as i32 * cell_h;
    let composition = CompositionForm {
        style: CFS_POINT,
        current_pos: POINT { x, y },
        area: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
    };
    let candidate = CandidateForm {
        index: 0,
        style: CFS_EXCLUDE,
        current_pos: POINT { x, y },
        area: RECT {
            left: x,
            top: y,
            right: x + cell_w,
            bottom: y + cell_h,
        },
    };
    unsafe {
        let _ = ImmSetCompositionWindow(himc, &composition);
        let _ = ImmSetCandidateWindow(himc, &candidate);
        let _ = ImmReleaseContext(hwnd, himc);
    }
}

fn lparam_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

/// Convert a client pixel coordinate into a clamped grid cell plus a `1/256`
/// sub-cell fraction for smooth dragging. Positions outside the grid clamp to
/// the nearest edge cell.
fn cell_coord_from_pixels(px: i32, cell_size: i32, count: u16) -> (u16, u8) {
    if count == 0 {
        return (0, 0);
    }
    let size = cell_size.max(1);
    let cell = px.div_euclid(size);
    let rem = px.rem_euclid(size);
    if cell < 0 {
        (0, 0)
    } else if cell >= count as i32 {
        (count - 1, 255)
    } else {
        let frac = ((rem as i64 * 256) / size as i64).clamp(0, 255) as u8;
        (cell as u16, frac)
    }
}

/// Write Unicode text to the system clipboard.
unsafe fn write_clipboard_text(hwnd: HWND, text: &str) -> bool {
    const GMEM_MOVEABLE: u32 = 0x0002;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    if unsafe { OpenClipboard(hwnd) } == 0 {
        return false;
    }
    let mut ok = false;
    unsafe {
        if EmptyClipboard() != 0 {
            let bytes = wide.len().saturating_mul(2);
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if !handle.is_null() {
                let ptr = GlobalLock(handle) as *mut u16;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    let _ = GlobalUnlock(handle);
                    if !SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                        ok = true; // ownership transferred to the clipboard
                    } else {
                        let _ = GlobalFree(handle);
                    }
                } else {
                    let _ = GlobalFree(handle);
                }
            }
        }
        let _ = CloseClipboard();
    }
    ok
}

/// Read Unicode text from the system clipboard, if available.
unsafe fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
        return None;
    }
    if unsafe { OpenClipboard(hwnd) } == 0 {
        return None;
    }
    let result = unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            None
        } else {
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                None
            } else {
                let bytes = GlobalSize(handle);
                let units = bytes / 2;
                let mut len = 0usize;
                while len < units && *ptr.add(len) != 0 {
                    len += 1;
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let _ = GlobalUnlock(handle);
                Some(text)
            }
        }
    };
    unsafe { CloseClipboard() };
    result
}

/// Scale a logical font height (at 96 DPI) to physical pixels for `dpi`.
fn scaled_font_height(base: i32, dpi: u32, dpi_aware: bool) -> i32 {
    let base = base.abs().max(8);
    if dpi_aware {
        ((base as f64 * dpi.max(48) as f64) / 96.0).round().max(8.0) as i32
    } else {
        base
    }
}

/// Round a client pixel dimension to the nearest positive number of cells.
fn nearest_cells(px: i32, cell_px: i32) -> i32 {
    let cell = cell_px.max(1);
    if px <= 0 {
        1
    } else {
        ((px.saturating_add(cell / 2)) / cell).max(1)
    }
}

/// Non-client frame size `(width, height)` of a window in pixels.
fn frame_insets(hwnd: HWND) -> (i32, i32) {
    unsafe {
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        GetWindowRect(hwnd, &mut wr);
        GetClientRect(hwnd, &mut cr);
        (
            ((wr.right - wr.left) - (cr.right - cr.left)).max(0),
            ((wr.bottom - wr.top) - (cr.bottom - cr.top)).max(0),
        )
    }
}

fn modifier_state() -> (bool, bool, bool) {
    unsafe {
        // SAFETY: GetKeyState has no preconditions.
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        let alt = GetKeyState(VK_MENU as i32) < 0;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        (ctrl, alt, shift)
    }
}

fn map_key(vk: u16, shift: bool) -> Key {
    match vk {
        x if x == VK_LEFT => Key::Left,
        x if x == VK_RIGHT => Key::Right,
        x if x == VK_UP => Key::Up,
        x if x == VK_DOWN => Key::Down,
        x if x == VK_HOME => Key::Home,
        x if x == VK_END => Key::End,
        x if x == VK_PRIOR => Key::PageUp,
        x if x == VK_NEXT => Key::PageDown,
        x if x == VK_RETURN => Key::Enter,
        x if x == VK_ESCAPE => Key::Esc,
        x if x == VK_TAB => {
            if shift {
                Key::BackTab
            } else {
                Key::Tab
            }
        }
        x if x == VK_BACK => Key::Backspace,
        x if x == VK_DELETE => Key::Delete,
        x if x == VK_INSERT => Key::Insert,
        x if x == VK_SPACE => Key::Char(' '),
        x if (VK_F1..VK_F1 + 12).contains(&x) => Key::F((x - VK_F1 + 1) as u8),
        0x30..=0x39 => Key::Char((b'0' + (vk - 0x30) as u8) as char),
        0x41..=0x5A => {
            let lower = (vk - 0x41) as u8 + b'a';
            let ch = lower as char;
            Key::Char(if shift { ch.to_ascii_uppercase() } else { ch })
        }
        0x60..=0x69 => Key::Char((b'0' + (vk - 0x60) as u8) as char),
        _ => Key::Unknown,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Eff {
    fg: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
    italic: bool,
    underline: bool,
}

fn effective(style: Style) -> Eff {
    let mut fg = style.fg.resolve(DEFAULT_FG);
    let mut bg = style.bg.resolve(DEFAULT_BG);
    let m = style.mods;
    if m.contains(Mods::REVERSED) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if m.contains(Mods::DIM) {
        fg = (
            (fg.0 as f32 * 0.55) as u8,
            (fg.1 as f32 * 0.55) as u8,
            (fg.2 as f32 * 0.55) as u8,
        );
    }
    Eff {
        fg,
        bg,
        bold: m.contains(Mods::BOLD),
        italic: m.contains(Mods::ITALIC),
        underline: m.contains(Mods::UNDERLINE),
    }
}

const BRAILLE_BITS: [(u8, i32, i32); 8] = [
    (0x01, 0, 0),
    (0x02, 0, 1),
    (0x04, 0, 2),
    (0x40, 0, 3),
    (0x08, 1, 0),
    (0x10, 1, 1),
    (0x20, 1, 2),
    (0x80, 1, 3),
];

fn braille_bits(ch: char) -> Option<u8> {
    let code = ch as u32;
    if (0x2800..=0x28FF).contains(&code) {
        Some((code - 0x2800) as u8)
    } else {
        None
    }
}

fn is_special_glyph(ch: char) -> bool {
    braille_bits(ch).is_some() || matches!(ch, '▀' | '▄' | '█' | '▌' | '▐')
}

/// CJK ideographs, kana, Hangul, CJK punctuation and fullwidth forms: these
/// use the explicit CJK fallback family instead of the system's default
/// fallback font.
fn is_cjk_char(ch: char) -> bool {
    let c = ch as u32;
    matches!(
        c,
        0x2E80..=0x303F
            | 0x3040..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2FA1F
            | 0x30000..=0x3FFFF
    )
}

#[cfg(test)]
mod tests {
    use super::{
        BORDERLESS_CONTROL_CELLS, BORDERLESS_CONTROLS_WIDTH, BORDERLESS_TITLEBAR_ROWS,
        BorderlessChrome, BorderlessHit, ChromeButton, ChromeResizeEdge, CjkSizing, RenderOptions,
        WindowConfig, WindowPlacement, accumulate_wheel_steps, blend_rgb, borderless_chrome_colors,
        borderless_chrome_geometry, borderless_hit_test, integrated_controls_rect, is_cjk_char,
        nearest_cells, normalized_wheel_lines, scaled_font_height,
    };

    #[test]
    fn window_config_font_options() {
        assert_eq!(super::FONT_CANDIDATES[0], "Sarasa Fixed SC");
        assert_eq!(super::FONT_CANDIDATES[1], "Consolas");
        assert_eq!(super::CJK_FONT_CANDIDATES[0], "SimHei");
        let cfg = WindowConfig::new("Test", 80, 24)
            .font_family("Consolas")
            .cjk_font_family("SimHei")
            .cjk_sizing(CjkSizing::Center)
            .min_size(40, 12)
            .borderless(true)
            .fullscreen(true)
            .maximized(true)
            .placement(WindowPlacement {
                x: 10,
                y: 20,
                cols: 100,
                rows: 30,
                maximized: false,
            })
            .state_path("window.state")
            .icon_path("app.ico")
            .icon_resource(7)
            .wheel_lines_per_notch(2.5)
            .background(crate::Color::rgb(12, 34, 56));
        assert_eq!(cfg.font_family.as_deref(), Some("Consolas"));
        assert_eq!(cfg.cjk_font_family.as_deref(), Some("SimHei"));
        assert_eq!(cfg.cjk_sizing, CjkSizing::Center);
        assert_eq!((cfg.min_cols, cfg.min_rows), (40, 12));
        assert!(cfg.borderless);
        assert_eq!(cfg.borderless_chrome, BorderlessChrome::Integrated);
        assert!(cfg.fullscreen);
        assert!(cfg.maximized);
        assert_eq!(
            cfg.placement.map(|p| (p.x, p.y, p.cols, p.rows)),
            Some((10, 20, 100, 30))
        );
        assert_eq!(
            cfg.state_path.as_deref(),
            Some(std::path::Path::new("window.state"))
        );
        assert_eq!(
            cfg.icon_path.as_deref(),
            Some(std::path::Path::new("app.ico"))
        );
        assert_eq!(cfg.icon_resource, Some(7));
        assert_eq!(cfg.wheel_lines_per_notch, 2.5);
        assert_eq!(cfg.background, crate::Color::rgb(12, 34, 56));
        assert_eq!(CjkSizing::default(), CjkSizing::Fill);
        let defaults = WindowConfig::new("Test", 80, 24);
        assert!(defaults.font_family.is_none());
        assert!(defaults.cjk_font_family.is_none());
        assert_eq!((defaults.min_cols, defaults.min_rows), (1, 1));
        assert!(!defaults.borderless);
        assert_eq!(defaults.borderless_chrome, BorderlessChrome::Integrated);
        assert!(!defaults.fullscreen);
        assert!(!defaults.maximized);
        assert!(defaults.placement.is_none());
        assert!(defaults.state_path.is_none());
        assert!(defaults.icon_path.is_none());
        assert!(defaults.icon_resource.is_none());
        assert_eq!(defaults.wheel_lines_per_notch, 1.0);
        assert_eq!(defaults.background, crate::Color::Reset);
    }

    #[test]
    fn borderless_chrome_config_and_geometry() {
        assert_eq!(BORDERLESS_TITLEBAR_ROWS, 1);
        assert_eq!(BORDERLESS_CONTROL_CELLS, 3);
        assert_eq!(BORDERLESS_CONTROLS_WIDTH, 9);
        assert_eq!(BorderlessChrome::default(), BorderlessChrome::Integrated);
        let cfg = WindowConfig::new("App", 100, 30)
            .borderless(true)
            .borderless_chrome(BorderlessChrome::Standalone);
        assert!(cfg.borderless);
        assert_eq!(cfg.borderless_chrome, BorderlessChrome::Standalone);
        let integrated = WindowConfig::new("App", 100, 30)
            .borderless(true)
            .borderless_chrome(BorderlessChrome::Integrated);
        assert_eq!(integrated.borderless_chrome, BorderlessChrome::Integrated);
        let none = WindowConfig::new("App", 100, 30)
            .borderless(true)
            .borderless_chrome(BorderlessChrome::None);
        assert_eq!(none.borderless_chrome, BorderlessChrome::None);

        // Integrated controls occupy the top-right of app row 0 with no
        // extra titlebar row.
        assert_eq!(
            integrated_controls_rect(80),
            Some(crate::Rect::new(71, 0, 9, 1))
        );
        assert_eq!(
            integrated_controls_rect(5),
            Some(crate::Rect::new(2, 0, 3, 1))
        );
        assert_eq!(
            integrated_controls_rect(1),
            Some(crate::Rect::new(0, 0, 1, 1))
        );
        assert_eq!(integrated_controls_rect(0), None);

        let geometry = borderless_chrome_geometry(80, 1);
        assert_eq!(geometry.controls_rect(), crate::Rect::new(71, 0, 9, 1));
        assert_eq!(geometry.strip, crate::Rect::new(0, 0, 80, 1));
        assert_eq!(geometry.close, crate::Rect::new(77, 0, 3, 1));
        assert_eq!(geometry.maximize_restore, crate::Rect::new(74, 0, 3, 1));
        assert_eq!(geometry.minimize, crate::Rect::new(71, 0, 3, 1));
        assert_eq!(geometry.title, crate::Rect::new(1, 0, 69, 1));
        assert_eq!(geometry.button_at(78, 0), Some(ChromeButton::Close));
        assert_eq!(
            geometry.button_at(75, 0),
            Some(ChromeButton::MaximizeRestore)
        );
        assert_eq!(geometry.button_at(72, 0), Some(ChromeButton::Minimize));
        assert_eq!(geometry.button_at(40, 0), None);
        assert!(geometry.in_strip(40, 0));
        assert!(!geometry.in_strip(40, 1));

        // Narrow windows shrink controls without overlapping/panicking.
        let tiny = borderless_chrome_geometry(1, 1);
        assert_eq!(tiny.close, crate::Rect::new(0, 0, 1, 1));
        assert_eq!(tiny.maximize_restore.w, 0);
        assert_eq!(tiny.minimize.w, 0);
        assert_eq!(tiny.button_at(0, 0), Some(ChromeButton::Close));
        let narrow = borderless_chrome_geometry(5, 1);
        assert_eq!(narrow.close, crate::Rect::new(4, 0, 1, 1));
        assert_eq!(narrow.maximize_restore, crate::Rect::new(3, 0, 1, 1));
        assert_eq!(narrow.minimize, crate::Rect::new(2, 0, 1, 1));
        let disabled = borderless_chrome_geometry(80, 0);
        assert!(disabled.strip.is_empty());
        assert_eq!(disabled.button_at(78, 0), None);
    }

    #[test]
    fn borderless_hit_testing_buttons_caption_edges_fullscreen() {
        // 80 content columns, 10x20 px cells -> 800 x 220 px client.
        let hit = |chrome, chrome_rows, drag_rects: &[crate::Rect], x, y, maximized, fullscreen| {
            borderless_hit_test(
                80,
                800,
                220,
                10,
                20,
                chrome,
                chrome_rows,
                maximized,
                fullscreen,
                drag_rects,
                x,
                y,
            )
        };
        let standalone = |x, y, maximized, fullscreen| {
            hit(
                BorderlessChrome::Standalone,
                1,
                &[],
                x,
                y,
                maximized,
                fullscreen,
            )
        };
        // Standalone strip: buttons win over the adjacent resize border
        // (especially close at the top-right corner).
        assert_eq!(
            standalone(795, 8, false, false),
            BorderlessHit::Button(ChromeButton::Close)
        );
        assert_eq!(
            standalone(755, 8, false, false),
            BorderlessHit::Button(ChromeButton::MaximizeRestore)
        );
        assert_eq!(
            standalone(725, 8, false, false),
            BorderlessHit::Button(ChromeButton::Minimize)
        );
        // Caption strip away from edges/buttons is draggable.
        assert_eq!(standalone(400, 8, false, false), BorderlessHit::Caption);
        // All resize edges and corners of the normal window.
        assert_eq!(
            standalone(2, 100, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Left)
        );
        assert_eq!(
            standalone(798, 100, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Right)
        );
        assert_eq!(
            standalone(400, 2, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Top)
        );
        assert_eq!(
            standalone(400, 218, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Bottom)
        );
        assert_eq!(
            standalone(2, 2, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::TopLeft)
        );
        // Top-right corner is occupied by the Close control (controls win).
        assert_eq!(
            standalone(797, 2, false, false),
            BorderlessHit::Button(ChromeButton::Close)
        );
        assert_eq!(
            standalone(2, 218, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::BottomLeft)
        );
        assert_eq!(
            standalone(798, 218, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::BottomRight)
        );
        // App area below the strip stays client (never caption/buttons).
        assert_eq!(standalone(400, 100, false, false), BorderlessHit::Client);
        assert_eq!(
            standalone(0, 0, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::TopLeft)
        );
        // Maximized: buttons/caption still work, edges no longer resize.
        assert_eq!(
            standalone(795, 8, true, false),
            BorderlessHit::Button(ChromeButton::Close)
        );
        assert_eq!(standalone(400, 8, true, false), BorderlessHit::Caption);
        assert_eq!(standalone(2, 100, true, false), BorderlessHit::Client);
        assert_eq!(standalone(400, 2, true, false), BorderlessHit::Caption);
        assert_eq!(standalone(2, 2, true, false), BorderlessHit::Caption);

        // Fullscreen hides chrome and makes the whole surface client.
        assert_eq!(
            hit(BorderlessChrome::Standalone, 1, &[], 795, 8, true, true),
            BorderlessHit::Client
        );
        assert_eq!(
            hit(BorderlessChrome::Standalone, 1, &[], 400, 8, false, true),
            BorderlessHit::Client
        );
        assert_eq!(
            hit(BorderlessChrome::Standalone, 1, &[], 2, 2, false, true),
            BorderlessHit::Client
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &[], 795, 8, true, true),
            BorderlessHit::Client
        );

        // Integrated mode (no extra row): controls on app row 0, app cells
        // stay client unless registered as drag rectangles.
        let drag = [crate::Rect::new(2, 0, 10, 1)];
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 795, 8, false, false),
            BorderlessHit::Button(ChromeButton::Close)
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 400, 8, false, false),
            BorderlessHit::Client
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 25, 8, false, false),
            BorderlessHit::Caption
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 115, 8, false, false),
            BorderlessHit::Caption
        );
        assert_eq!(
            hit(
                BorderlessChrome::Integrated,
                0,
                &drag,
                400,
                28,
                false,
                false
            ),
            BorderlessHit::Client
        );
        // Resize edges still apply in integrated mode.
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 2, 100, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Left)
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 400, 2, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Top)
        );
        // Maximized integrated: controls work, edges stop resizing, drag rect
        // still captions.
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 795, 8, true, false),
            BorderlessHit::Button(ChromeButton::Close)
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 25, 8, true, false),
            BorderlessHit::Caption
        );
        assert_eq!(
            hit(BorderlessChrome::Integrated, 0, &drag, 2, 100, true, false),
            BorderlessHit::Client
        );

        // Chrome::None: no buttons/caption, resize edges/corners remain.
        assert_eq!(
            hit(BorderlessChrome::None, 0, &drag, 797, 2, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::TopRight)
        );
        assert_eq!(
            hit(BorderlessChrome::None, 0, &drag, 400, 2, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Top)
        );
        assert_eq!(
            hit(BorderlessChrome::None, 0, &drag, 400, 100, false, false),
            BorderlessHit::Client
        );
        assert_eq!(
            hit(BorderlessChrome::None, 0, &drag, 795, 8, false, false),
            BorderlessHit::Resize(ChromeResizeEdge::Right)
        );
        assert_eq!(
            hit(BorderlessChrome::None, 0, &drag, 25, 8, false, false),
            BorderlessHit::Client
        );
    }

    #[test]
    fn borderless_chrome_colors_contrast_and_feedback() {
        fn luminance(rgb: (u8, u8, u8)) -> f32 {
            let f = |v: u8| {
                let s = v as f32 / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(rgb.0) + 0.7152 * f(rgb.1) + 0.0722 * f(rgb.2)
        }
        fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f32 {
            let (la, lb) = (luminance(a), luminance(b));
            (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
        }
        assert_eq!(blend_rgb((0, 0, 0), (255, 255, 255), 0.5), (128, 128, 128));
        for background in [(11, 13, 17), (236, 243, 251)] {
            let c = borderless_chrome_colors(background);
            assert_ne!(c.background, background);
            assert_ne!(c.hover, c.background);
            assert_ne!(c.pressed, c.background);
            assert_ne!(c.hover, c.pressed);
            assert_eq!(c.close_hover, (196, 43, 28));
            assert_eq!(c.close_text, (255, 255, 255));
            assert!(
                contrast(c.text, c.background) >= 7.0,
                "chrome text contrast too low for bg {background:?}: {c:?}"
            );
            assert!(contrast(c.close_text, c.close_hover) >= 4.5);
            assert!(contrast(c.close_text, c.close_pressed) >= 4.5);
            assert_ne!(c.border, c.background);
        }
    }

    #[test]
    fn wheel_accumulation_handles_precision_touchpad_deltas() {
        assert_eq!(normalized_wheel_lines(0.0), 1.0);
        assert_eq!(normalized_wheel_lines(f32::NAN), 1.0);
        assert_eq!(normalized_wheel_lines(100.0), 16.0);
        assert_eq!(normalized_wheel_lines(0.001), 0.01);

        // A standard mouse notch is one step.
        let mut acc = 0.0;
        assert_eq!(accumulate_wheel_steps(&mut acc, 120, 1.0), 1);
        assert_eq!(acc, 0.0);
        // Fast multi-notch deltas produce multiple steps.
        let mut acc = 0.0;
        assert_eq!(accumulate_wheel_steps(&mut acc, 240, 1.0), 2);
        assert_eq!(accumulate_wheel_steps(&mut acc, -360, 1.0), -3);
        assert_eq!(acc, 0.0);

        // Precision touchpad: many small deltas accumulate into whole steps.
        let mut acc = 0.0;
        for _ in 0..14 {
            assert_eq!(accumulate_wheel_steps(&mut acc, 8, 1.0), 0);
        }
        assert_eq!(accumulate_wheel_steps(&mut acc, 8, 1.0), 1);
        assert!(acc.abs() < 1e-4);

        // Sensitivity scales steps per notch.
        let mut acc = 0.0;
        assert_eq!(accumulate_wheel_steps(&mut acc, 120, 2.0), 2);
        let mut acc = 0.0;
        assert_eq!(accumulate_wheel_steps(&mut acc, 120, 0.5), 0);
        assert_eq!(accumulate_wheel_steps(&mut acc, 120, 0.5), 1);
        assert_eq!(acc, 0.0);

        // Fractional remainder is preserved across messages.
        let mut acc = 0.0;
        assert_eq!(accumulate_wheel_steps(&mut acc, 180, 1.0), 1);
        assert_eq!(accumulate_wheel_steps(&mut acc, 60, 1.0), 1);
        assert_eq!(acc, 0.0);
    }

    #[test]
    fn big_text_layout_cache_evicts_lru_instead_of_clearing() {
        let gfx = super::Gfx::new(
            16,
            96,
            true,
            super::FontOptions {
                family: None,
                cjk_family: None,
                cjk_sizing: CjkSizing::Fill,
            },
        )
        .unwrap();
        let eff = super::Eff {
            fg: (255, 255, 255),
            bg: (0, 0, 0),
            bold: false,
            italic: false,
            underline: false,
        };
        for i in 0..super::BIG_TEXT_CACHE_CAP {
            let _ = gfx.big_text_layout(eff, &format!("v{i}")).unwrap();
        }
        // Inserting a static label evicts the oldest dynamic entry only.
        let _ = gfx.big_text_layout(eff, "static-label").unwrap();
        // Touch the static label again so it is the most recently used.
        let _ = gfx.big_text_layout(eff, "static-label").unwrap();
        for i in 0..10 {
            let _ = gfx.big_text_layout(eff, &format!("dyn{i}")).unwrap();
        }
        let cache = gfx.big_text_cache.borrow();
        assert!(cache.len() <= super::BIG_TEXT_CACHE_CAP);
        assert!(cache.contains_key(&("static-label".to_string(), 0, false)));
        assert!(!cache.contains_key(&("v1".to_string(), 0, false)));
        assert!(cache.contains_key(&(format!("v{}", super::BIG_TEXT_CACHE_CAP - 1), 0, false)));
    }

    #[test]
    fn window_placement_parse_display_and_file_roundtrip() {
        let placement = WindowPlacement {
            x: -120,
            y: 40,
            cols: 120,
            rows: 34,
            maximized: true,
        };
        let text = placement.to_string();
        assert_eq!(WindowPlacement::parse(&text), Some(placement));
        assert_eq!(WindowPlacement::parse("x=1\ny=2\ncols=0\nrows=4\n"), None);
        assert_eq!(WindowPlacement::parse("garbage"), None);
        let path = std::env::temp_dir().join(format!(
            "canvat-window-placement-{}.txt",
            std::process::id()
        ));
        placement.save(&path).unwrap();
        assert_eq!(WindowPlacement::load(&path), Some(placement));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn persisted_state_roundtrips_placement_and_app_keys_in_one_file() {
        let mut state = super::PersistedState::new();
        assert_eq!(state.placement(), None);
        assert!(state.values().is_empty());
        let placement = WindowPlacement {
            x: -40,
            y: 25,
            cols: 132,
            rows: 40,
            maximized: true,
        };
        state.set_placement(Some(placement));
        assert_eq!(state.set_value("theme", "light"), None);
        assert_eq!(state.set_value("theme", "dark"), Some("light".to_string()));
        assert_eq!(state.set_value("project", "a=b c"), None);
        // Reserved placement keys are never treated as app state.
        assert_eq!(state.set_value("cols", "999"), None);
        assert_eq!(state.set_value("", "x"), None);
        assert_eq!(state.value("theme"), Some("dark"));
        assert_eq!(state.value("project"), Some("a=b c"));
        assert_eq!(state.value("cols"), None);
        assert_eq!(state.values().len(), 2);

        let path =
            std::env::temp_dir().join(format!("canvat-persisted-state-{}.txt", std::process::id()));
        state.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("x=-40"));
        assert!(text.contains("cols=132"));
        assert!(text.contains("maximized=1"));
        assert!(text.contains("theme=dark"));
        assert!(text.contains("project=a=b c"));

        let loaded = super::PersistedState::load(&path);
        assert_eq!(loaded.placement(), Some(placement));
        assert_eq!(loaded.value("theme"), Some("dark"));
        assert_eq!(loaded.value("project"), Some("a=b c"));
        assert_eq!(loaded, state);
        // Legacy placement loader still reads geometry from the shared file.
        assert_eq!(WindowPlacement::load(&path), Some(placement));

        // Removing a key round-trips, and malformed state file fallback is safe.
        let mut edited = loaded.clone();
        assert_eq!(edited.remove_value("theme"), Some("dark".to_string()));
        assert_eq!(edited.remove_value("theme"), None);
        edited.save(&path).unwrap();
        let reloaded = super::PersistedState::load(&path);
        assert_eq!(reloaded.value("theme"), None);
        assert_eq!(reloaded.value("project"), Some("a=b c"));
        assert_eq!(reloaded.placement(), Some(placement));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn persisted_state_backward_compat_and_graceful_fallback() {
        let placement = WindowPlacement {
            x: 10,
            y: 20,
            cols: 80,
            rows: 24,
            maximized: false,
        };
        // Placement-only legacy file: placement parses, no app keys.
        let legacy = placement.to_string();
        let parsed = super::PersistedState::parse(&legacy);
        assert_eq!(parsed.placement(), Some(placement));
        assert!(parsed.values().is_empty());
        assert_eq!(WindowPlacement::parse(&legacy), Some(placement));

        // Missing file falls back to empty state.
        let missing =
            std::env::temp_dir().join(format!("canvat-missing-state-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&missing);
        let loaded = super::PersistedState::load(&missing);
        assert_eq!(loaded, super::PersistedState::default());

        // Malformed placement lines do not prevent valid app keys loading.
        let text = "garbage line\nx=bad\ny=2\ncols=0\nrows=abc\ntheme=light\nunknown key=keep me\n";
        let parsed = super::PersistedState::parse(text);
        assert_eq!(parsed.placement(), None);
        assert_eq!(parsed.value("theme"), Some("light"));
        assert_eq!(parsed.value("unknown key"), Some("keep me"));
        assert_eq!(WindowPlacement::parse(text), None);

        // Unknown keys survive parse/display/parse; duplicate app keys use the
        // last value; empty values are preserved.
        let text = "theme=light\ntheme=dark\nempty=\nflag=yes\nx=1\ny=2\ncols=100\nrows=30\nmaximized=TRUE\n";
        let parsed = super::PersistedState::parse(text);
        assert_eq!(parsed.value("theme"), Some("dark"));
        assert_eq!(parsed.value("empty"), Some(""));
        assert_eq!(parsed.value("flag"), Some("yes"));
        assert_eq!(
            parsed
                .placement()
                .map(|p| (p.x, p.y, p.cols, p.rows, p.maximized)),
            Some((1, 2, 100, 30, true))
        );
        let reparsed = super::PersistedState::parse(&parsed.to_string());
        assert_eq!(reparsed, parsed);

        // Placement-only save from WindowPlacement still writes valid legacy text.
        let path =
            std::env::temp_dir().join(format!("canvat-legacy-state-{}.txt", std::process::id()));
        placement.save(&path).unwrap();
        assert_eq!(WindowPlacement::load(&path), Some(placement));
        let loaded = super::PersistedState::load(&path);
        assert_eq!(loaded.placement(), Some(placement));
        assert!(loaded.values().is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn persisted_app_state_is_available_before_run_and_mutable_in_context() {
        let path =
            std::env::temp_dir().join(format!("canvat-pre-run-state-{}.txt", std::process::id()));
        let placement = WindowPlacement {
            x: 5,
            y: 6,
            cols: 90,
            rows: 28,
            maximized: false,
        };
        let mut saved = super::PersistedState::new();
        saved.set_placement(Some(placement));
        saved.set_value("theme", "light");
        saved.set_value("custom", "keep");
        saved.save(&path).unwrap();

        // Host can read persisted keys before constructing/running the app and
        // before WindowConfig/run_window_with is called.
        let preloaded = super::PersistedState::load(&path);
        let startup_theme = preloaded.value("theme").unwrap_or("dark");
        assert_eq!(startup_theme, "light");
        assert_eq!(preloaded.placement(), Some(placement));
        let cfg = WindowConfig::new("ROXY", 120, 34).state_path(&path);
        assert_eq!(cfg.state_path.as_deref(), Some(path.as_path()));

        // Startup populates Context with the same persisted keys before the
        // first update/draw; app can query and update them during update.
        let mut ctx = crate::app::Context::new(90, 28);
        ctx.state_values = preloaded.values().clone();
        assert_eq!(ctx.state_value("theme"), Some("light"));
        assert_eq!(ctx.state_value("custom"), Some("keep"));
        assert_eq!(
            ctx.set_state_value("theme", "dark"),
            Some("light".to_string())
        );
        assert_eq!(ctx.state_value("theme"), Some("dark"));
        assert_eq!(ctx.set_state_value("rows", "100"), None);
        assert_eq!(ctx.state_value("rows"), None);
        let pairs: Vec<(&str, &str)> = ctx.state_values().collect();
        assert_eq!(pairs, vec![("custom", "keep"), ("theme", "dark")]);

        // Saving at exit merges updated app values with placement and preserves
        // untouched keys.
        let persisted = super::PersistedState {
            placement: Some(placement),
            values: ctx.state_values.clone(),
        };
        persisted.save(&path).unwrap();
        let loaded = super::PersistedState::load(&path);
        assert_eq!(loaded.placement(), Some(placement));
        assert_eq!(loaded.value("theme"), Some("dark"));
        assert_eq!(loaded.value("custom"), Some("keep"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cjk_classification_covers_han_and_fullwidth_forms() {
        assert!(is_cjk_char('中'));
        assert!(is_cjk_char('文'));
        assert!(is_cjk_char('，'));
        assert!(is_cjk_char('。'));
        assert!(is_cjk_char('Ａ'));
        assert!(is_cjk_char('あ'));
        assert!(is_cjk_char('한'));
        assert!(!is_cjk_char('A'));
        assert!(!is_cjk_char('1'));
        assert!(!is_cjk_char('●'));
        assert!(!is_cjk_char('😀'));
    }

    #[test]
    fn font_height_scales_with_dpi_when_aware() {
        assert_eq!(scaled_font_height(16, 96, true), 16);
        assert_eq!(scaled_font_height(16, 120, true), 20);
        assert_eq!(scaled_font_height(16, 144, true), 24);
        assert_eq!(scaled_font_height(16, 192, true), 32);
        assert_eq!(scaled_font_height(16, 192, false), 16);
        assert_eq!(scaled_font_height(0, 96, true), 8);
    }

    #[test]
    fn nearest_cells_rounds_to_whole_cells() {
        assert_eq!(nearest_cells(1080, 9), 120);
        assert_eq!(nearest_cells(1085, 9), 121); // 120.56 cells -> 121
        assert_eq!(nearest_cells(1084, 9), 120); // 120.44 cells -> 120
        assert_eq!(nearest_cells(828, 23), 36);
        assert_eq!(nearest_cells(840, 23), 37); // 36.52 cells -> 37
        // Degenerate inputs never produce zero cells or divide by zero.
        assert_eq!(nearest_cells(0, 9), 1);
        assert_eq!(nearest_cells(-50, 9), 1);
        assert_eq!(nearest_cells(10, 0), 10);
    }

    #[test]
    fn render_options_builder_and_window_config_conversion() {
        let opts = RenderOptions::new()
            .font_height(20)
            .font_family("Consolas")
            .cjk_font_family("SimHei")
            .cjk_sizing(CjkSizing::Center)
            .dpi(144)
            .dpi_aware(false)
            .background(crate::Color::rgb(1, 2, 3));
        assert_eq!(opts.font_height, 20);
        assert_eq!(opts.font_family.as_deref(), Some("Consolas"));
        assert_eq!(opts.cjk_font_family.as_deref(), Some("SimHei"));
        assert_eq!(opts.cjk_sizing, CjkSizing::Center);
        assert_eq!(opts.dpi, 144);
        assert!(!opts.dpi_aware);
        assert_eq!(opts.background, crate::Color::rgb(1, 2, 3));

        let cfg = WindowConfig::new("Export", 80, 24)
            .font_height(18)
            .font_family("Cascadia Mono")
            .cjk_font_family("Microsoft YaHei")
            .cjk_sizing(CjkSizing::Natural)
            .dpi_aware(false)
            .background(crate::Color::rgb(7, 8, 9));
        let copied = RenderOptions::from_window_config(&cfg);
        assert_eq!(copied.font_height, 18);
        assert_eq!(copied.font_family.as_deref(), Some("Cascadia Mono"));
        assert_eq!(copied.cjk_font_family.as_deref(), Some("Microsoft YaHei"));
        assert_eq!(copied.cjk_sizing, CjkSizing::Natural);
        assert_eq!(copied.dpi, 96);
        assert!(!copied.dpi_aware);
        assert_eq!(copied.background, crate::Color::rgb(7, 8, 9));
    }

    #[test]
    fn window_background_resolution_and_context_updates() {
        use crate::style::Mods;
        use crate::{Color, Style};

        // Default Color::Reset resolves to the existing framework background.
        assert_eq!(super::resolve_background(Color::Reset), super::DEFAULT_BG);
        assert_eq!(
            super::resolve_background(Color::rgb(12, 34, 56)),
            (12, 34, 56)
        );
        // Cells with Reset bg take the window background; explicit cell
        // backgrounds stay explicit (including reversed cells).
        assert_eq!(
            super::effective_bg(Style::new(), (12, 34, 56)),
            (12, 34, 56)
        );
        assert_eq!(
            super::effective_bg(Style::new().bg(Color::rgb(9, 8, 7)), (12, 34, 56)),
            (9, 8, 7)
        );
        assert_eq!(
            super::effective_bg(
                Style::new()
                    .fg(Color::rgb(1, 2, 3))
                    .with_mods(Mods::REVERSED),
                (12, 34, 56)
            ),
            (1, 2, 3)
        );

        // Context::set_background_color queues a runtime update; Reset is
        // accepted and resolves to the default background.
        let mut ctx = crate::app::Context::new(80, 24);
        assert_eq!(ctx.take_background_color(), None);
        ctx.set_background_color(Color::rgb(1, 2, 3));
        assert_eq!(ctx.take_background_color(), Some(Color::rgb(1, 2, 3)));
        assert_eq!(ctx.take_background_color(), None);
        ctx.set_background_color(Color::Reset);
        assert_eq!(ctx.take_background_color(), Some(Color::Reset));

        // Runtime background change is detected by Gfx and invalidates the
        // presented-frame history (forcing a full clear/redraw).
        let mut gfx = super::Gfx::new(
            16,
            96,
            true,
            super::FontOptions {
                family: None,
                cjk_family: None,
                cjk_sizing: CjkSizing::Fill,
            },
        )
        .unwrap();
        assert_eq!(gfx.background, super::DEFAULT_BG);
        assert!(!gfx.set_background(super::DEFAULT_BG));
        assert!(gfx.set_background((12, 34, 56)));
        assert_eq!(gfx.background, (12, 34, 56));
        let mut hist = super::FrameHistory::default();
        assert_ne!(hist.background, gfx.background);
        hist.background = gfx.background;
        assert_eq!(hist.background, gfx.background);
    }

    #[test]
    fn offscreen_clear_background_covers_area_larger_than_grid() {
        use crate::{Buffer, Color};

        let mut buf = Buffer::new(2, 1);
        {
            let mut view = buf.view();
            view.fill_bg(view.rect(), Color::rgb(10, 20, 30));
        }
        let mut gfx = super::Gfx::new(
            16,
            96,
            true,
            super::FontOptions {
                family: None,
                cjk_family: None,
                cjk_sizing: CjkSizing::Fill,
            },
        )
        .unwrap();
        let cw = gfx.fonts.cell_w.max(1) as u32;
        let ch = gfx.fonts.cell_h.max(1) as u32;
        let width = cw * 3;
        let height = ch * 2;
        let dib = super::OffscreenDib::new(width, height).unwrap();

        let render_with_background = |gfx: &mut super::Gfx, background: Color| {
            let background = super::resolve_background(background);
            gfx.set_background(background);
            let props = super::D2D1_RENDER_TARGET_PROPERTIES {
                r#type: super::D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: super::D2D1_PIXEL_FORMAT {
                    format: super::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: super::D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: super::D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: super::D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = unsafe { gfx.d2d.CreateDCRenderTarget(&props) }.unwrap();
            let bounds = windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            unsafe { rt.BindDC(super::D2dHdc(dib.dc), &bounds) }.unwrap();
            let initial = super::D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            };
            let brush = unsafe { rt.CreateSolidColorBrush(&initial, None) }.unwrap();
            gfx.brush_key.set(u64::MAX);
            unsafe {
                rt.BeginDraw();
                rt.SetAntialiasMode(super::D2D1_ANTIALIAS_MODE_ALIASED);
                rt.SetTextAntialiasMode(super::D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
                let clear = super::d2d_color(background, 1.0);
                rt.Clear(Some(&clear));
            }
            gfx.draw_full(&rt, &brush, &buf, cw as f32, ch as f32)
                .unwrap();
            unsafe { rt.EndDraw(None, None) }.unwrap();
        };
        let pixel = |x: u32, y: u32| -> [u8; 3] {
            let idx = (y * width + x) as usize * 4;
            unsafe {
                [
                    *dib.bits.add(idx + 2),
                    *dib.bits.add(idx + 1),
                    *dib.bits.add(idx),
                ]
            }
        };

        // Default: framework background fills the extra area outside the grid.
        render_with_background(&mut gfx, Color::Reset);
        assert_eq!(pixel(cw / 2, ch / 2), [10, 20, 30]);
        assert_eq!(
            pixel(cw * 2 + cw / 2, ch / 2),
            [
                super::DEFAULT_BG.0,
                super::DEFAULT_BG.1,
                super::DEFAULT_BG.2
            ]
        );
        assert_eq!(
            pixel(cw / 2, ch + ch / 2),
            [
                super::DEFAULT_BG.0,
                super::DEFAULT_BG.1,
                super::DEFAULT_BG.2
            ]
        );

        // Runtime theme background switch: exposed right/bottom area uses
        // the new color.
        render_with_background(&mut gfx, Color::rgb(1, 2, 3));
        assert_eq!(pixel(cw / 2, ch / 2), [10, 20, 30]);
        assert_eq!(pixel(cw * 2 + cw / 2, ch / 2), [1, 2, 3]);
        assert_eq!(pixel(cw / 2, ch + ch / 2), [1, 2, 3]);
    }

    #[test]
    fn offscreen_missing_primary_glyph_keeps_ascii_on_cell_grid() {
        use crate::{Buffer, Color, Style};

        let gfx = super::Gfx::new(
            16,
            96,
            true,
            super::FontOptions {
                family: Some("Consolas".to_string()),
                cjk_family: Some("SimHei".to_string()),
                cjk_sizing: CjkSizing::Fill,
            },
        )
        .unwrap();
        assert_eq!(gfx.fonts.family, "Consolas");
        let symbol = ['▶', '⏸', '●', '✓', '⚙', '◆', '⏵', '⏹']
            .into_iter()
            .find(|&ch| {
                super::char_width(ch) == 1
                    && !super::is_special_glyph(ch)
                    && gfx.fonts.glyphs[0].glyph(ch).is_none()
            })
            .expect("Consolas should miss at least one common UI symbol glyph");

        let style = Style::new().fg(Color::rgb(255, 255, 255));
        let opts = RenderOptions::new()
            .font_height(16)
            .font_family("Consolas")
            .cjk_font_family("SimHei");
        let render = |text: &str| {
            let mut buf = Buffer::new(11, 1);
            buf.view().print(0, 0, text, style);
            super::render_buffer(&buf, &opts).unwrap()
        };
        let target = render(&format!("A{symbol}   BCDEFG"));
        let control = render("A    BCDEFG");
        let cw = target.width() / 11;
        let ch = target.height();
        assert!(cw >= 1 && ch >= 1);
        // Leave a few blank cells after the missing glyph so its fallback ink
        // cannot overlap the comparison, then verify the ASCII letters stay
        // on the exact same cell grid as a blank-cell control render.
        for y in 0..ch {
            for x in cw * 5..cw * 11 {
                assert_eq!(
                    target.pixel(x, y),
                    control.pixel(x, y),
                    "cell-aligned pixels differ after missing glyph {symbol:?} at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn offscreen_render_buffer_draws_cells_vectors_big_text_and_png() {
        use crate::{BigTextOptions, Buffer, Color, Fill, Line, Rect, Style, TextLayerOptions};

        let mut buf = Buffer::new(4, 3);
        let bg = Color::rgb(10, 20, 30);
        let cell0 = Color::rgb(12, 34, 56);
        let vector_color = Color::rgb(200, 10, 20);
        {
            let mut v = buf.view();
            v.fill_bg(v.rect(), bg);
            v.fill_bg(Rect::new(0, 0, 1, 1), cell0);
            {
                let mut plot = v.vector(Rect::new(1, 0, 1, 1));
                plot.fill_rect(0.0, 0.0, 1.0, 1.0, Fill::new(vector_color));
            }
            v.big_text(
                Rect::new(0, 1, 4, 1),
                "42",
                Style::new().fg(Color::rgb(0, 255, 0)).bold(),
                &BigTextOptions::new(),
            );
            v.vector_text(
                0.2,
                2.1,
                "tick",
                Style::new().fg(Color::rgb(255, 0, 255)),
                &TextLayerOptions::new()
                    .size(9.0)
                    .bold(true)
                    .background(Style::new().bg(Color::rgb(50, 60, 70))),
            );
            v.hline(0, 0, 16, Line::thin(Color::rgb(255, 255, 255)));
        }

        let opts = RenderOptions::new()
            .font_height(16)
            .background(Color::rgb(1, 2, 3));
        let img = super::render_buffer(&buf, &opts).unwrap();
        assert!(img.width() >= 4 && img.height() >= 3);
        let cw = img.width() / 4;
        let ch = img.height() / 3;
        assert!(cw >= 1 && ch >= 1);
        // Background of cell (0, 0) and opaque vector fill of cell (1, 0).
        assert_eq!(img.pixel(cw / 2, ch / 2), [12, 34, 56, 255]);
        assert_eq!(img.pixel(cw + cw / 2, ch / 2), [200, 10, 20, 255]);
        // Big text in row 1 produced bright green pixels over the background.
        let mut has_green = false;
        for y in ch..ch * 2 {
            for x in 0..cw * 4 {
                let [r, g, b, a] = img.pixel(x, y);
                if a == 255 && g > 150 && r < 100 && b < 100 {
                    has_green = true;
                }
            }
        }
        assert!(has_green, "big text should render green pixels");
        // Pixel text layer in row 2 renders magenta glyphs over its background.
        let mut has_magenta = false;
        let mut has_text_bg = false;
        for y in ch * 2..ch * 3 {
            for x in 0..cw * 4 {
                let [r, g, b, a] = img.pixel(x, y);
                if a == 255 && r > 150 && b > 150 && g < 100 {
                    has_magenta = true;
                }
                if [r, g, b] == [50, 60, 70] {
                    has_text_bg = true;
                }
            }
        }
        assert!(has_magenta, "pixel text should render magenta glyphs");
        assert!(has_text_bg, "pixel text background should be filled");

        let rgba = super::render_buffer_rgba(&buf, &opts).unwrap();
        assert_eq!(rgba, img.to_rgba());
        assert_eq!(rgba.len(), img.width() as usize * img.height() as usize * 4);

        #[cfg(feature = "image")]
        {
            let png = super::render_buffer_png(&buf, &opts).unwrap();
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            let decoded = crate::Image::decode(&png).unwrap();
            assert_eq!(decoded.width(), img.width());
            assert_eq!(decoded.height(), img.height());
            assert_eq!(decoded.pixel(cw / 2, ch / 2), [12, 34, 56, 255]);

            let path =
                std::env::temp_dir().join(format!("canvat-offscreen-{}.png", std::process::id()));
            super::save_buffer_png(&buf, &opts, &path).unwrap();
            let from_file = crate::Image::open(&path).unwrap();
            assert_eq!(from_file.width(), img.width());
            assert_eq!(from_file.height(), img.height());
            let _ = std::fs::remove_file(&path);
        }
    }
}
