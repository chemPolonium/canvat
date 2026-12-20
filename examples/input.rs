#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! 交互式输入演示 / Interactive Text Input Demo for the `canvat` framework.
//!
//! Showcases `TextInputState` and `ListState`:
//! * editable single-line search input with Unicode editing (CJK, combining
//!   marks, emoji ZWJ clusters), selection, cursor blink and horizontal scroll,
//! * inline IME raw-input display (Chinese pinyin / shuangpin preedit) rendered
//!   inside the input field in the app's font, with the native candidate box
//!   following the caret,
//! * live bilingual filtering of a command list (中文 / English / description),
//! * keyboard navigation, mouse selection, scrolling and scrollbar,
//! * clipboard paste through `Event::Paste` (window `Ctrl+V` / `WM_PASTE` and
//!   terminal bracketed paste).
//!
//! Run modes:
//!   cargo run --example input                     native Direct2D window
//!   cargo run --example input -- --terminal       ANSI terminal backend
//!   cargo run --example input -- --dump           plain-text frame dump
//!   cargo run --example input -- --size=96x22     startup size (window/dump)
//!
//! Controls: type to filter, Up/Down or PageUp/PageDown select, Enter run,
//! Left/Right/Home/End/Backspace/Delete/Ctrl+A/Ctrl+U edit, Ctrl+V paste,
//! Esc clears the input or quits when empty, mouse click selects an item.

use canvat::{
    Align, App, Buffer, Cell, Color, Context, CursorShape, Event, Key, Line, ListState,
    MouseButton, MouseKind, PointerShape, Rect, Style, TextInputOptions, TextInputState, View,
    text_width,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

const BG_TOP: Color = Color::hex(0x070B14);
const BG_BOTTOM: Color = Color::hex(0x0D1424);
const HEADER_BG: Color = Color::hex(0x1B5E9E);
const HEADER_FG: Color = Color::hex(0xF4F8FF);
const HEADER_MUTED: Color = Color::hex(0xB9D6F2);
const PANEL: Color = Color::hex(0x0B1220);
const PANEL_ALT: Color = Color::hex(0x0E1729);
const INPUT_BG: Color = Color::hex(0x0A1526);
const SELECT_BG: Color = Color::hex(0x173A5E);
const CMD_BG: Color = Color::hex(0x122A44);
const FOOTER_BG: Color = Color::hex(0x070C15);
const STATUS_BG: Color = Color::hex(0x05090F);
const TEXT: Color = Color::hex(0xD9E2F0);
const BRIGHT: Color = Color::hex(0xF5F8FC);
const MUTED: Color = Color::hex(0x8494AD);
const DIM: Color = Color::hex(0x5A6B84);
const CYAN: Color = Color::hex(0x56CCF2);
const AMBER: Color = Color::hex(0xFFD166);
const GREEN: Color = Color::hex(0x3DD68C);

const MIN_W: u16 = 72;
const MIN_H: u16 = 18;

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

// ---------------------------------------------------------------------------
// Command data
// ---------------------------------------------------------------------------

struct Command {
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    desc: &'static str,
}

const COMMANDS: [Command; 12] = [
    Command {
        key: "01",
        zh: "新建",
        en: "New",
        desc: "创建新的网格缓冲区 Create a new buffer",
    },
    Command {
        key: "02",
        zh: "打开",
        en: "Open",
        desc: "打开布局或文件 Open a layout or file",
    },
    Command {
        key: "03",
        zh: "保存",
        en: "Save",
        desc: "保存当前帧快照 Save the current frame",
    },
    Command {
        key: "04",
        zh: "搜索",
        en: "Find",
        desc: "搜索命令与文档 Search commands and docs",
    },
    Command {
        key: "05",
        zh: "终端",
        en: "Terminal",
        desc: "切换终端后端 Switch terminal backend",
    },
    Command {
        key: "06",
        zh: "窗口",
        en: "Window",
        desc: "切换 Direct2D 窗口 Switch native window",
    },
    Command {
        key: "07",
        zh: "字体",
        en: "Font",
        desc: "配置主字体与 CJK 回退 Configure fonts",
    },
    Command {
        key: "08",
        zh: "矢量",
        en: "Vector",
        desc: "插入矢量图层 Insert a vector layer",
    },
    Command {
        key: "09",
        zh: "规则",
        en: "Rules",
        desc: "绘制单元格边界线 Draw boundary rules",
    },
    Command {
        key: "10",
        zh: "图片",
        en: "Image",
        desc: "嵌入字符网格图片 Embed a grid image",
    },
    Command {
        key: "11",
        zh: "主题",
        en: "Theme",
        desc: "切换配色主题 Switch color theme",
    },
    Command {
        key: "12",
        zh: "帮助",
        en: "Help",
        desc: "查看快捷键与示例 View shortcuts",
    },
];

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct InputDemoApp {
    input: TextInputState,
    list: ListState,
    filtered: Vec<usize>,
    message: String,
    ticks: u64,
    fullscreen: bool,
}

impl InputDemoApp {
    fn new() -> Self {
        Self {
            input: TextInputState::new(),
            list: ListState::new(COMMANDS.len()),
            filtered: (0..COMMANDS.len()).collect(),
            message: String::new(),
            ticks: 0,
            fullscreen: false,
        }
    }

    fn refilter(&mut self, reset_selection: bool) {
        let query = self.input.text().trim().to_lowercase();
        self.filtered = COMMANDS
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                query.is_empty()
                    || c.zh.contains(&query)
                    || c.en.to_lowercase().contains(&query)
                    || c.desc.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
        self.list.set_len(self.filtered.len());
        if reset_selection {
            self.list.select(0);
        }
    }

    fn run_selected(&mut self) {
        if let Some(&ci) = self.filtered.get(self.list.selected()) {
            let c = &COMMANDS[ci];
            self.message = format!("已执行 Run: {} {} — {}", c.key, c.zh, c.en);
        }
    }
}

impl App for InputDemoApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        let list_rect = list_area(ctx.width, ctx.height);
        self.list.set_viewport(list_rect.h);
        match event {
            Event::Key(ev) => {
                if matches!(ev.key, Key::F(11)) && !ev.ctrl && !ev.alt && !ev.shift {
                    self.fullscreen = !self.fullscreen;
                    ctx.set_fullscreen(self.fullscreen);
                    return;
                }
                if ev.ctrl && !ev.alt && ev.is_ctrl('c') {
                    if let Some(text) = self.input.copy_selection() {
                        ctx.set_clipboard(text.clone());
                        self.message = format!("已复制 Copied: {text}");
                    } else {
                        ctx.quit();
                    }
                    return;
                }
                if ev.ctrl && !ev.alt && ev.is_ctrl('x') {
                    if let Some(text) = self.input.cut_selection() {
                        ctx.set_clipboard(text.clone());
                        self.input.touch(ctx.ticks);
                        self.refilter(true);
                        self.message = format!("已剪切 Cut: {text}");
                    }
                    return;
                }
                // Esc clears the query first, then quits on the next press.
                if !ev.ctrl && !ev.alt && matches!(ev.key, Key::Esc) {
                    if self.input.text().is_empty() {
                        ctx.quit();
                    } else {
                        self.input.set_text("");
                        self.input.touch(ctx.ticks);
                        self.message.clear();
                        self.refilter(true);
                    }
                    return;
                }
                // Ctrl+U clears the input.
                if ev.ctrl && !ev.alt && ev.is_ctrl('u') {
                    if !self.input.text().is_empty() {
                        self.input.set_text("");
                        self.input.touch(ctx.ticks);
                        self.message.clear();
                        self.refilter(true);
                    }
                    return;
                }
                let before = self.input.text().to_string();
                if self.input.handle_key(ev, ctx.ticks) {
                    if self.input.text() != before {
                        self.message.clear();
                        self.refilter(true);
                    }
                    return;
                }
                if self.list.handle_key(ev.key, true) {
                    return;
                }
                if matches!(ev.key, Key::Enter) && !ev.ctrl && !ev.alt {
                    self.run_selected();
                }
            }
            Event::Paste(text) => {
                self.input.paste(&text);
                self.input.touch(ctx.ticks);
                self.message.clear();
                self.refilter(true);
            }
            Event::Composition(text) => {
                // Native IME preedit is drawn inline by `TextInputState::render`
                // in the app's own font and style (default: underlined).
                self.input.set_composition(text.unwrap_or_default());
                self.input.touch(ctx.ticks);
            }
            Event::Mouse(m) => {
                let in_input = ctx.width >= MIN_W
                    && ctx.height >= MIN_H
                    && m.y == 2
                    && m.x >= 1
                    && m.x < ctx.width.saturating_sub(1);
                ctx.set_cursor(if in_input {
                    PointerShape::IBeam
                } else {
                    PointerShape::Arrow
                });
                if let MouseKind::Down(MouseButton::Left) = m.kind
                    && let Some(index) = self.list.hit(list_rect, m.x, m.y)
                {
                    self.list.select(index);
                }
            }
            Event::Tick => {
                self.ticks = ctx.ticks;
            }
            _ => {}
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        draw_ui(self, view);
    }
}

fn list_area(w: u16, h: u16) -> Rect {
    if w < MIN_W || h < MIN_H {
        return Rect::new(0, 0, 0, 0);
    }
    let footer_y = h.saturating_sub(3);
    let top = 5u16;
    Rect::new(1, top, w.saturating_sub(2), footer_y.saturating_sub(top))
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

fn draw_ui(app: &mut InputDemoApp, view: &mut View<'_>) {
    let w = view.width();
    let h = view.height();
    view.fill_gradient_v(view.rect(), BG_TOP, BG_BOTTOM);
    if w < MIN_W || h < MIN_H {
        if h > 0 {
            view.fill_bg(view.rect(), BG_TOP);
        }
        if w >= 20 && h >= 3 {
            view.print_aligned(
                0,
                h / 2 - 1,
                w,
                "窗口过小 / Window too small",
                Align::Center,
                st(AMBER).bold(),
            );
            let hint = format!("至少 {MIN_W}×{MIN_H} 格 / Need at least {MIN_W}×{MIN_H} cells");
            if w >= 34 {
                view.print_aligned(0, h / 2, w, &hint, Align::Center, st(MUTED));
            }
        }
        return;
    }

    let footer_y = h - 3;

    // Header.
    view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER_BG));
    view.print_spans(
        0,
        0,
        &[
            (" 交互式输入演示 ", Style::new().fg(HEADER_FG).bold()),
            ("/ ", st(HEADER_MUTED)),
            ("INTERACTIVE INPUT DEMO ", Style::new().fg(HEADER_FG).bold()),
            ("· CELL GRID", st(HEADER_MUTED)),
        ],
    );
    let right_tag = "中英混排 · CJK + LATIN";
    let tw = text_width(right_tag);
    if w > tw + 52 {
        view.print(w - tw - 1, 0, right_tag, st(HEADER_MUTED));
    }

    // Search section title.
    view.print_spans(
        1,
        1,
        &[
            ("▌ ", st(CYAN).bold()),
            ("搜索过滤 ", st(AMBER).bold()),
            ("/ SEARCH & FILTER", st(MUTED)),
        ],
    );

    // Input box.
    let field_box = Rect::new(1, 2, w.saturating_sub(2), 1);
    view.fill_bg(field_box, INPUT_BG);
    view.outline(field_box, Line::medium(CYAN));
    let prompt = " 搜索 Search ▸ ";
    view.print(2, 2, prompt, st(AMBER).bold());
    let prompt_w = text_width(prompt);
    let text_x = 2 + prompt_w;
    let text_w = w.saturating_sub(text_x + 2);
    if text_w > 0 {
        let text_rect = Rect::new(text_x, 2, text_w, 1);
        let options = TextInputOptions::default()
            .styles(
                st(TEXT).bold(),
                Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
                st(DIM),
                Style::new().fg(INPUT_BG).bg(CYAN).bold(),
            )
            .placeholder("输入中文或 English 关键词…")
            .cursor_shape(CursorShape::Block)
            .blink_half_period(5)
            .background(Style::new().bg(INPUT_BG));
        let _ = app.input.render(view, text_rect, app.ticks, &options);
    }

    // Input hint and live state.
    view.print_spans(
        1,
        3,
        &[
            (" 支持 ", st(DIM)),
            ("中文 / English / Emoji", st(MUTED)),
            (" 编辑与选择", st(DIM)),
        ],
    );
    let info = format!(
        "字符 {} · 行 {} 列 {} · 滚动 {}",
        app.input.text().chars().count(),
        app.input.cursor_row(),
        app.input.cursor_col(),
        app.input.scroll_col()
    );
    let iw = text_width(&info);
    if w > iw + 34 {
        view.print(w - iw - 1, 3, &info, st(DIM));
    }

    // Results.
    view.print_spans(
        1,
        4,
        &[
            ("▌ ", st(CYAN).bold()),
            ("匹配结果 ", st(AMBER).bold()),
            ("/ RESULTS", st(MUTED)),
        ],
    );
    let count = format!("{} 项 / items", app.filtered.len());
    let cw = text_width(&count);
    if w > cw + 30 {
        view.print(w - cw - 1, 4, &count, st(DIM));
    }

    let list_rect = list_area(w, h);
    app.list.set_viewport(list_rect.h);
    view.fill_bg(list_rect, PANEL);
    if app.filtered.is_empty() {
        let msg = "没有匹配结果 / No matching commands";
        if list_rect.h > 0 && list_rect.w >= text_width(msg) {
            view.print_aligned(
                list_rect.x,
                list_rect.y + list_rect.h / 2,
                list_rect.w,
                msg,
                Align::Center,
                st(MUTED),
            );
        }
    } else {
        let selected = app.list.selected();
        for i in app.list.visible_range() {
            let row_y = list_rect.y + (i - app.list.offset()) as u16;
            let c = &COMMANDS[app.filtered[i]];
            let is_selected = i == selected;
            let bg = if is_selected {
                SELECT_BG
            } else if i % 2 == 1 {
                PANEL_ALT
            } else {
                PANEL
            };
            view.fill_bg(Rect::new(list_rect.x, row_y, list_rect.w, 1), bg);
            let marker = if is_selected { "▸" } else { " " };
            let marker_style = if is_selected {
                st(AMBER).bold()
            } else {
                st(DIM)
            };
            let key_style = if is_selected {
                st(AMBER).bold()
            } else {
                st(CYAN)
            };
            let zh_style = if is_selected {
                st(BRIGHT).bold()
            } else {
                st(TEXT)
            };
            view.print_spans(
                list_rect.x + 1,
                row_y,
                &[
                    (marker, marker_style),
                    (" ", st(DIM)),
                    (c.key, key_style),
                    ("  ", st(DIM)),
                    (c.zh, zh_style),
                    ("  ·  ", st(DIM)),
                    (c.en, st(TEXT)),
                    ("   ", st(DIM)),
                    (c.desc, st(MUTED)),
                ],
            );
        }
        if app.list.scrollbar_thumb().is_some() && list_rect.w >= 4 {
            let bar = Rect::new(
                list_rect.right().saturating_sub(1),
                list_rect.y,
                1,
                list_rect.h,
            );
            app.list.draw_scrollbar(view, bar, st(DIM), st(CYAN));
        }
    }

    // Footers.
    view.fill_char(Rect::new(0, footer_y, w, 1), ' ', Style::new().bg(CMD_BG));
    if app.message.is_empty() {
        view.print_spans(
            1,
            footer_y,
            &[
                ("选择条目并按 Enter 执行 ", st(MUTED)),
                ("/ Select an item and press Enter", st(DIM)),
            ],
        );
    } else {
        view.print(1, footer_y, &app.message, st(GREEN).bold());
    }
    let tag = format!("筛选 Filter: {}", app.filtered.len());
    let tw = text_width(&tag);
    if w > tw + 44 {
        view.print(w - tw - 1, footer_y, &tag, st(MUTED));
    }

    let keys_y = footer_y + 1;
    view.fill_char(Rect::new(0, keys_y, w, 1), ' ', Style::new().bg(FOOTER_BG));
    view.print_spans(
        1,
        keys_y,
        &[
            ("Type 过滤", st(AMBER).bold()),
            ("  ", st(DIM)),
            ("↑↓ 选择", st(AMBER).bold()),
            ("  ", st(DIM)),
            ("Enter 执行", st(AMBER).bold()),
            ("  ", st(DIM)),
            ("Ctrl+U 清空", st(AMBER).bold()),
            ("  ", st(DIM)),
            ("Ctrl+V 粘贴", st(AMBER).bold()),
            ("  ", st(DIM)),
            ("Ctrl+C/X 复制/剪切", st(AMBER).bold()),
            ("  ", st(DIM)),
            ("Esc 清空/退出", st(TEXT)),
        ],
    );

    let status_y = footer_y + 2;
    view.fill_char(
        Rect::new(0, status_y, w, 1),
        ' ',
        Style::new().bg(STATUS_BG),
    );
    let grid = format!("{}×{}", w, h);
    view.print_spans(
        1,
        status_y,
        &[
            ("● ", st(GREEN)),
            ("就绪 READY", st(TEXT).bold()),
            ("   网格 GRID ", st(DIM)),
            (&grid, st(CYAN)),
            (" 格 / cells", st(MUTED)),
        ],
    );
    let right = "canvat alpha · 输入 Input demo";
    let rw = text_width(right);
    if w > rw + 44 {
        view.print(w - rw - 1, status_y, right, st(DIM));
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Auto,
    Terminal,
    Window,
    Dump,
}

fn help() {
    println!("canvat 交互式输入演示 / Interactive input demo");
    println!("usage: cargo run --example input -- [--window | --terminal | --dump] [--size=WxH]");
    println!("  --window      run in a native Win32 Direct2D window (default when available)");
    println!("  --terminal    run in the terminal (TUI)");
    println!("  --dump        render one frame as plain text and exit");
    println!("  --size=WxH    startup grid size for --window / --dump (default 96x22)");
    println!("  -h, --help    show this help");
    println!(
        "controls: type to filter, Up/Down select, Enter run, Ctrl+C/X copy/cut, Ctrl+U clear, Ctrl+V paste, F11 fullscreen, Esc clear/quit"
    );
}

fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (w, h) = s.split_once(['x', 'X', '×'])?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn main() {
    canvat::attach_parent_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Auto;
    let mut size = (96u16, 22u16);

    for arg in &args {
        match arg.as_str() {
            "--window" | "-w" => mode = Mode::Window,
            "--terminal" | "-t" => mode = Mode::Terminal,
            "--dump" => mode = Mode::Dump,
            "--help" | "-h" => {
                help();
                return;
            }
            _ => {
                if let Some(rest) = arg.strip_prefix("--size=") {
                    match parse_size(rest) {
                        Some(s) => size = s,
                        None => {
                            eprintln!("invalid --size value: {rest}");
                            std::process::exit(2);
                        }
                    }
                } else {
                    eprintln!("unknown argument: {arg}");
                    help();
                    std::process::exit(2);
                }
            }
        }
    }

    if mode == Mode::Auto {
        #[cfg(all(feature = "window", windows))]
        {
            mode = Mode::Window;
        }
        #[cfg(not(all(feature = "window", windows)))]
        {
            mode = Mode::Terminal;
        }
    }

    match mode {
        Mode::Dump => run_dump(size.0, size.1),
        Mode::Terminal => {
            #[cfg(feature = "term")]
            {
                let app = InputDemoApp::new();
                let cfg = canvat::RuntimeConfig::default()
                    .tick_rate(std::time::Duration::from_millis(120));
                if let Err(e) = canvat::run_terminal_with(app, cfg) {
                    eprintln!("terminal error: {e}");
                    std::process::exit(1);
                }
            }
            #[cfg(not(feature = "term"))]
            {
                eprintln!("built without the `term` feature; try --window");
                std::process::exit(1);
            }
        }
        Mode::Window => {
            #[cfg(all(feature = "window", windows))]
            {
                let app = InputDemoApp::new();
                let cfg = canvat::WindowConfig::new(
                    "canvat — 交互式输入 / Interactive Input Demo",
                    size.0,
                    size.1,
                )
                .min_size(MIN_W, MIN_H)
                .tick_rate(std::time::Duration::from_millis(100));
                if let Err(e) = canvat::run_window_with(app, cfg) {
                    eprintln!("window error: {e}");
                    std::process::exit(1);
                }
            }
            #[cfg(not(all(feature = "window", windows)))]
            {
                eprintln!("built without the `window` feature; try --terminal");
                std::process::exit(1);
            }
        }
        Mode::Auto => unreachable!(),
    }
}

fn run_dump(w: u16, h: u16) {
    let w = w.max(20);
    let h = h.max(8);
    let mut app = InputDemoApp::new();
    app.ticks = 2;
    let mut buf = Buffer::new(w, h);
    {
        let mut view = buf.view();
        app.draw(&mut view);
    }
    let mut out = String::new();
    for y in 0..h {
        let mut line = String::new();
        for x in 0..w {
            let cell: Cell = buf.cell(x, y);
            if cell.ch == '\0' {
                continue;
            }
            line.push(cell.ch);
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    print!("{out}");
}
