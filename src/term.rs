//! ANSI terminal backend built on `crossterm` (feature `term`).
//!
//! Everything is rendered from the [`Buffer`] as truecolor ANSI escapes into
//! the alternate screen. Each frame is diffed against the last presented frame
//! and only changed cells are emitted (adjacent changes merged into a row
//! run, wide-character continuations skipped), inside a synchronized update;
//! unchanged frames write nothing.

use std::fmt::Write as _;
use std::io::{self, Write, stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossterm::cursor;
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event as CtEvent, KeyCode, KeyEventKind, KeyModifiers, MouseButton as CtMouseButton,
    MouseEvent as CtMouseEvent, MouseEventKind,
};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};

use crate::app::{
    App, Context, Event, Key, KeyEvent, MouseButton, MouseEvent, MouseKind, RepaintHandle,
    RuntimeConfig, tick_interval,
};
use crate::buffer::{Buffer, Cell};
use crate::color::Color;
use crate::style::{Mods, Style};

/// Run `app` on the terminal with the default runtime configuration.
pub fn run_terminal<A: App>(app: A) -> crate::Result<()> {
    run_terminal_with(app, RuntimeConfig::default())
}

/// Run `app` on the terminal.
pub fn run_terminal_with<A: App>(mut app: A, config: RuntimeConfig) -> crate::Result<()> {
    terminal::enable_raw_mode()?;
    let mut out = stdout();
    let _guard = TermGuard {
        mouse: config.mouse,
    };

    if config.mouse {
        crossterm::execute!(
            out,
            EnterAlternateScreen,
            cursor::Hide,
            EnableMouseCapture,
            EnableBracketedPaste
        )?;
    } else {
        crossterm::execute!(
            out,
            EnterAlternateScreen,
            cursor::Hide,
            EnableBracketedPaste
        )?;
    }
    // Disable autowrap so writing the bottom-right cell never scrolls, clear.
    out.write_all(b"\x1b[?7l\x1b[2J")?;
    out.flush()?;

    let (cw, ch) = terminal::size()?;
    let (mut w, mut h) = (cw.max(1), ch.max(1));
    let mut buf = Buffer::new(w, h);
    buf.set_vector_glyphs(false);
    let mut ctx = Context::new(w, h);
    let wake_flag = Arc::new(AtomicBool::new(false));
    ctx.set_repaint_handle(RepaintHandle::new({
        let flag = Arc::clone(&wake_flag);
        move || flag.store(true, Ordering::Release)
    }));
    let mut last_click: Option<(Instant, MouseButton, u16, u16)> = None;

    let tick = tick_interval(config.tick_rate);
    let mut next_tick = Instant::now() + tick;
    let mut dirty = true;
    // Last frame sent to the terminal; used to emit only changed cells.
    let mut prev: Vec<Cell> = Vec::new();

    loop {
        if !ctx.running {
            break;
        }
        if dirty {
            buf.clear();
            {
                let mut view = buf.view();
                app.draw(&mut view);
            }
            present(&mut out, &buf, &mut prev)?;
            dirty = false;
        }

        let timeout = next_tick
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(20));
        if event::poll(timeout)? {
            match event::read()? {
                CtEvent::Key(key)
                    if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                {
                    let ev = KeyEvent {
                        key: convert_key(key.code),
                        ctrl: key.modifiers.contains(KeyModifiers::CONTROL),
                        alt: key.modifiers.contains(KeyModifiers::ALT),
                        shift: key.modifiers.contains(KeyModifiers::SHIFT),
                    };
                    app.update(&mut ctx, Event::Key(ev));
                    flush_clipboard(&mut out, &mut ctx)?;
                    dirty = true;
                }
                CtEvent::Mouse(m) => {
                    if config.mouse
                        && let Some(mut m) = convert_mouse(m)
                    {
                        if let MouseKind::Down(button) = m.kind {
                            let now = Instant::now();
                            let double = last_click.is_some_and(|(t, b, x, y)| {
                                b == button
                                    && x == m.x
                                    && y == m.y
                                    && now.duration_since(t) <= Duration::from_millis(400)
                            });
                            m.clicks = if double { 2 } else { 1 };
                            last_click = Some((now, button, m.x, m.y));
                        } else {
                            m.clicks = 0;
                        }
                        app.update(&mut ctx, Event::Mouse(m));
                        flush_clipboard(&mut out, &mut ctx)?;
                        dirty = true;
                    }
                }
                CtEvent::Resize(nw, nh) => {
                    w = nw.max(1);
                    h = nh.max(1);
                    buf.resize(w, h);
                    ctx.width = w;
                    ctx.height = h;
                    app.update(&mut ctx, Event::Resize(w, h));
                    flush_clipboard(&mut out, &mut ctx)?;
                    dirty = true;
                }
                CtEvent::Paste(text) => {
                    app.update(&mut ctx, Event::Paste(text));
                    flush_clipboard(&mut out, &mut ctx)?;
                    dirty = true;
                }
                _ => {}
            }
            continue;
        }

        if wake_flag.swap(false, Ordering::AcqRel) {
            app.update(&mut ctx, Event::Wake);
            flush_clipboard(&mut out, &mut ctx)?;
            dirty = true;
        }

        if Instant::now() >= next_tick {
            // Fallback size poll for terminals that do not emit Resize events.
            if let Ok((cw, ch)) = terminal::size() {
                let (cw, ch) = (cw.max(1), ch.max(1));
                if (cw, ch) != (w, h) {
                    w = cw;
                    h = ch;
                    buf.resize(w, h);
                    ctx.width = w;
                    ctx.height = h;
                    app.update(&mut ctx, Event::Resize(w, h));
                }
            }
            ctx.ticks = ctx.ticks.wrapping_add(1);
            app.update(&mut ctx, Event::Tick);
            flush_clipboard(&mut out, &mut ctx)?;
            next_tick = Instant::now() + tick;
            dirty = true;
        }
    }

    Ok(())
}

/// Send an OSC 52 clipboard write when the application requested one.
fn flush_clipboard(out: &mut impl Write, ctx: &mut Context) -> io::Result<()> {
    if let Some(text) = ctx.take_clipboard() {
        let encoded = base64_encode(text.as_bytes());
        out.write_all(b"\x1b]52;c;")?;
        out.write_all(encoded.as_bytes())?;
        out.write_all(b"\x07")?;
        out.flush()?;
    }
    Ok(())
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

struct TermGuard {
    mouse: bool,
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        let mut out = stdout();
        // Reset SGR, re-enable autowrap, show cursor.
        let _ = out.write_all(b"\x1b[0m\x1b[?7h\x1b[?25h\x1b[?2026l");
        if self.mouse {
            let _ = crossterm::execute!(
                out,
                DisableMouseCapture,
                DisableBracketedPaste,
                LeaveAlternateScreen,
                cursor::Show
            );
        } else {
            let _ = crossterm::execute!(
                out,
                DisableBracketedPaste,
                LeaveAlternateScreen,
                cursor::Show
            );
        }
        let _ = out.flush();
        let _ = terminal::disable_raw_mode();
    }
}

/// Cells closer than this many unchanged columns within a row are emitted as
/// one contiguous terminal write (fewer SGR/cursor sequences).
const DIFF_GAP: usize = 6;

fn present(out: &mut impl Write, buf: &Buffer, prev: &mut Vec<Cell>) -> io::Result<()> {
    let fallback;
    let cells: &[Cell] = if buf.big_texts().is_empty() {
        buf.cells()
    } else {
        fallback = buf.cells_with_big_text_fallback();
        &fallback
    };
    let w = buf.width() as usize;
    let h = buf.height() as usize;
    let full = prev.len() != cells.len();

    let mut body = String::with_capacity(if full { cells.len() * 4 + 128 } else { 512 });
    let mut current: Option<Style> = None;
    let mut changed = false;

    if full {
        for y in 0..h {
            let row = &cells[y * w..(y + 1) * w];
            emit_cells(&mut body, y, row, 0, w, &mut current);
        }
        changed = !cells.is_empty();
    } else {
        for y in 0..h {
            let row = &cells[y * w..(y + 1) * w];
            let old = &prev[y * w..(y + 1) * w];
            if row == old {
                continue;
            }
            let mut x = 0usize;
            while x < w {
                // Skip unchanged cells.
                while x < w && row[x] == old[x] {
                    x += 1;
                }
                if x >= w {
                    break;
                }
                let start = x;
                let mut last = x;
                x += 1;
                let mut gap = 0usize;
                while x < w {
                    if row[x] != old[x] {
                        last = x;
                        gap = 0;
                    } else {
                        gap += 1;
                        if gap > DIFF_GAP {
                            break;
                        }
                    }
                    x += 1;
                }
                emit_cells(&mut body, y, row, start, last + 1, &mut current);
                changed = true;
            }
        }
    }

    if changed {
        // Begin synchronized update (ignored by terminals that do not know
        // it), move/write only changed cells, then reset attributes.
        let mut frame = String::with_capacity(body.len() + 32);
        frame.push_str("\x1b[?2026h");
        frame.push_str(&body);
        frame.push_str("\x1b[0m\x1b[?2026l");
        out.write_all(frame.as_bytes())?;
        out.flush()?;
    }
    if full || changed {
        prev.clear();
        prev.extend_from_slice(cells);
    }
    Ok(())
}

/// Emit cells `start..end` of one row starting at column `start`, skipping
/// the continuation half of wide characters (advance is handled by the wide
/// glyph itself).
fn emit_cells(
    s: &mut String,
    y: usize,
    row: &[Cell],
    start: usize,
    end: usize,
    current: &mut Option<Style>,
) {
    let mut first = start;
    while first < end && row[first].ch == '\0' {
        first += 1;
    }
    if first >= end {
        return;
    }
    let _ = write!(s, "\x1b[{};{}H", y + 1, first + 1);
    for cell in &row[first..end] {
        if cell.ch == '\0' {
            continue; // second half of a wide character
        }
        if *current != Some(cell.style) {
            push_sgr(s, cell.style);
            *current = Some(cell.style);
        }
        s.push(cell.ch);
    }
}

fn push_sgr(s: &mut String, style: Style) {
    s.push_str("\x1b[0");
    let m = style.mods;
    if m.contains(Mods::BOLD) {
        s.push_str(";1");
    }
    if m.contains(Mods::DIM) {
        s.push_str(";2");
    }
    if m.contains(Mods::ITALIC) {
        s.push_str(";3");
    }
    if m.contains(Mods::UNDERLINE) {
        s.push_str(";4");
    }
    if m.contains(Mods::REVERSED) {
        s.push_str(";7");
    }
    push_color(s, true, style.fg);
    push_color(s, false, style.bg);
    s.push('m');
}

fn push_color(s: &mut String, foreground: bool, color: Color) {
    match color {
        Color::Reset => {}
        Color::Indexed(i) => {
            let _ = write!(s, ";{};5;{}", if foreground { 38 } else { 48 }, i);
        }
        Color::Rgb(r, g, b) => {
            let _ = write!(
                s,
                ";{};2;{};{};{}",
                if foreground { 38 } else { 48 },
                r,
                g,
                b
            );
        }
    }
}

fn convert_key(code: KeyCode) -> Key {
    match code {
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Insert => Key::Insert,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::F(n) => Key::F(n),
        _ => Key::Unknown,
    }
}

fn convert_button(b: CtMouseButton) -> MouseButton {
    match b {
        CtMouseButton::Left => MouseButton::Left,
        CtMouseButton::Right => MouseButton::Right,
        CtMouseButton::Middle => MouseButton::Middle,
    }
}

fn convert_mouse(m: CtMouseEvent) -> Option<MouseEvent> {
    let kind = match m.kind {
        MouseEventKind::Down(b) => MouseKind::Down(convert_button(b)),
        MouseEventKind::Up(b) => MouseKind::Up(convert_button(b)),
        MouseEventKind::Drag(b) => MouseKind::Drag(convert_button(b)),
        MouseEventKind::Moved => MouseKind::Move,
        MouseEventKind::ScrollUp => MouseKind::ScrollUp,
        MouseEventKind::ScrollDown => MouseKind::ScrollDown,
        MouseEventKind::ScrollLeft => MouseKind::ScrollLeft,
        MouseEventKind::ScrollRight => MouseKind::ScrollRight,
    };
    let (wheel_x, wheel_y) = match kind {
        MouseKind::ScrollUp => (0, 120),
        MouseKind::ScrollDown => (0, -120),
        MouseKind::ScrollLeft => (-120, 0),
        MouseKind::ScrollRight => (120, 0),
        _ => (0, 0),
    };
    Some(MouseEvent {
        x: m.column,
        y: m.row,
        x_frac: 0,
        y_frac: 0,
        clicks: match kind {
            MouseKind::Down(_) => 1,
            _ => 0,
        },
        kind,
        ctrl: m.modifiers.contains(KeyModifiers::CONTROL),
        alt: m.modifiers.contains(KeyModifiers::ALT),
        shift: m.modifiers.contains(KeyModifiers::SHIFT),
        wheel_x,
        wheel_y,
    })
}

#[cfg(test)]
mod tests {
    use super::present;
    use crate::buffer::{Buffer, Cell};
    use crate::rect::Rect;
    use crate::style::Style;

    fn text(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style) {
        let mut v = buf.view();
        v.print(x, y, s, style);
    }

    #[test]
    fn terminal_present_emits_only_changed_cells() {
        let mut buf = Buffer::new(8, 2);
        text(&mut buf, 0, 0, "HELLO", Style::new());
        let mut prev: Vec<Cell> = Vec::new();
        let mut out: Vec<u8> = Vec::new();
        present(&mut out, &buf, &mut prev).unwrap();
        let first = String::from_utf8(out).unwrap();
        assert!(first.contains("HELLO"));
        assert!(first.contains("\x1b[?2026h"));

        // Same frame: nothing is sent.
        let mut out2: Vec<u8> = Vec::new();
        present(&mut out2, &buf, &mut prev).unwrap();
        assert!(out2.is_empty());

        // A single changed cell only positions and writes that cell.
        text(&mut buf, 4, 1, "Z", Style::new());
        let mut out3: Vec<u8> = Vec::new();
        present(&mut out3, &buf, &mut prev).unwrap();
        let third = String::from_utf8(out3).unwrap();
        assert!(third.contains("\x1b[2;5H"));
        assert!(third.contains('Z'));
        assert!(!third.contains("HELLO"));
    }

    #[test]
    fn base64_encodes_clipboard_payloads() {
        assert_eq!(super::base64_encode(b""), "");
        assert_eq!(super::base64_encode(b"f"), "Zg==");
        assert_eq!(super::base64_encode(b"fo"), "Zm8=");
        assert_eq!(super::base64_encode(b"foo"), "Zm9v");
        assert_eq!(super::base64_encode("你好".as_bytes()), "5L2g5aW9");
    }

    #[test]
    fn terminal_present_skips_wide_char_continuations() {
        let mut buf = Buffer::new(4, 1);
        text(&mut buf, 0, 0, "中a", Style::new());
        let mut prev: Vec<Cell> = Vec::new();
        let mut out: Vec<u8> = Vec::new();
        present(&mut out, &buf, &mut prev).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert_eq!(s.matches('中').count(), 1);
        assert!(s.contains("中a"));
        assert!(!s.contains('\0'));
    }

    #[test]
    fn terminal_present_handles_resize_as_full_redraw() {
        let mut buf = Buffer::new(4, 1);
        text(&mut buf, 0, 0, "AB", Style::new());
        let mut prev: Vec<Cell> = Vec::new();
        let mut out: Vec<u8> = Vec::new();
        present(&mut out, &buf, &mut prev).unwrap();

        buf.resize(6, 2);
        let mut v = buf.view();
        v.fill_char(Rect::new(0, 0, 6, 2), '.', Style::new());
        v.print(0, 1, "CD", Style::new());
        let mut out2: Vec<u8> = Vec::new();
        present(&mut out2, &buf, &mut prev).unwrap();
        let s = String::from_utf8(out2).unwrap();
        assert!(s.contains("CD"));
        assert_eq!(prev.as_slice(), buf.cells());
    }
}
