//! 中英文混排演示 / Bilingual Typesetting Demo for the `canvat` framework.
//!
//! Showcases mixed CJK + Latin text on a character-cell grid:
//! * mixed-width text with left / center / right alignment,
//! * bilingual table rows aligned with boundary grid rules (rules never occupy
//!   cells),
//! * automatic word wrapping for Chinese (break anywhere) and English (break
//!   between words), plus a details box that updates with the selection,
//! * style samples (regular / bold / italic / underline / reversed),
//! * live refresh animation with block characters and bilingual status bars.
//!
//! Run modes:
//!   cargo run --example bilingual                     native Direct2D window
//!   cargo run --example bilingual -- --terminal       ANSI terminal backend
//!   cargo run --example bilingual -- --dump           plain-text frame dump
//!   cargo run --example bilingual -- --size=100x30    startup size (window/dump)
//!
//! Controls: Up/Down or J/K select a term, P pauses/resumes the tick meter,
//! Q / Esc quits. Clicking a term in the right-hand list selects it too.

use canvat::{
    Align, App, Buffer, Cell, Color, Context, Event, Key, KeyEvent, Line, MouseButton, MouseKind,
    Rect, Style, View, char_width, text_width,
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
const PANEL_HEAD: Color = Color::hex(0x14213A);
const SELECT_BG: Color = Color::hex(0x173A5E);
const DETAIL_BG: Color = Color::hex(0x0A1322);
const CMD_BG: Color = Color::hex(0x122A44);
const FOOTER_BG: Color = Color::hex(0x070C15);
const STATUS_BG: Color = Color::hex(0x05090F);
const RULE: Color = Color::hex(0x2A3E5E);
const RULE_FAINT: Color = Color::hex(0x17243A);
const TEXT: Color = Color::hex(0xD9E2F0);
const BRIGHT: Color = Color::hex(0xF5F8FC);
const MUTED: Color = Color::hex(0x8494AD);
const DIM: Color = Color::hex(0x5A6B84);
const CYAN: Color = Color::hex(0x56CCF2);
const AMBER: Color = Color::hex(0xFFD166);
const GREEN: Color = Color::hex(0x3DD68C);
const VIOLET: Color = Color::hex(0xB58CFF);
const ORANGE: Color = Color::hex(0xFF9F1C);

const MIN_W: u16 = 90;
const MIN_H: u16 = 26;

const INTRO_ZH: &str = "canvat 把整张界面看作一块字符网格：中文、English、数字与标点都在同一套 cell 坐标中排版。宽字符占两格，英文按词换行，中文按字换行；对齐、背景、渐变和网格线都落在整数格上。";
const INTRO_EN: &str = "canvat treats the screen as a grid of character cells: CJK, English, digits and punctuation share one cell system. Wide glyphs occupy two cells, alignment stays on integer cells, and rules live between cells.";

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

// ---------------------------------------------------------------------------
// Bilingual data
// ---------------------------------------------------------------------------

struct Entry {
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    zh_detail: &'static str,
    en_detail: &'static str,
}

const ENTRIES: [Entry; 6] = [
    Entry {
        key: "01",
        zh: "字符网格",
        en: "Character grid",
        zh_detail: "所有位置、尺寸与对齐都只使用字符格作为单位，核心库不出现像素坐标。",
        en_detail: "Every position, size and alignment is expressed in character cells; the core library has no pixel coordinates.",
    },
    Entry {
        key: "02",
        zh: "边界规则线",
        en: "Boundary rules",
        zh_detail: "网格线画在字符之间的边界上，像电子表格一样分隔区域，绝不占用任何单元格。",
        en_detail: "Rules are drawn on boundaries between cells, separating regions like a spreadsheet without consuming any cell.",
    },
    Entry {
        key: "03",
        zh: "中英混排",
        en: "Bilingual text",
        zh_detail: "中文宽字符占两格，与英文、数字和标点在网格中自然对齐，打印与对齐 API 都按显示宽度计算。",
        en_detail: "CJK glyphs span two cells and align naturally with Latin text, digits and punctuation; printing and alignment use display width.",
    },
    Entry {
        key: "04",
        zh: "原生矢量",
        en: "Native vectors",
        zh_detail: "矢量区域由 Direct2D PathGeometry 抗锯齿渲染，保留贝塞尔曲线，不是字符或盲文拼出来的图。",
        en_detail: "Vector regions are anti-aliased Direct2D path geometries with real Bézier curves, not character or braille mosaics.",
    },
    Entry {
        key: "05",
        zh: "整格与 DPI",
        en: "Whole cells & DPI",
        zh_detail: "窗口尺寸吸附到整格，字体与格尺寸随每显示器 DPI 缩放；最大化时铺满屏幕并用整格内容填充。",
        en_detail: "Window sizes snap to whole cells while fonts and cell metrics scale per monitor DPI; maximized windows fill the screen with whole cells.",
    },
    Entry {
        key: "06",
        zh: "增量呈现",
        en: "Incremental present",
        zh_detail: "窗口只重绘变化的脏矩形并跳过无变化帧；终端只输出发生变化的单元格，宽字符后半格自动跳过。",
        en_detail: "The window repaints dirty rectangles only and skips unchanged frames; the terminal emits only changed cells and skips wide-glyph continuations.",
    },
];

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct BilingualApp {
    selected: usize,
    paused: bool,
    ticks: u64,
    frame: u64,
}

impl BilingualApp {
    fn new() -> Self {
        Self {
            selected: 0,
            paused: false,
            ticks: 0,
            frame: 0,
        }
    }

    fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if !self.paused {
            self.frame = self.frame.wrapping_add(1);
        }
    }

    fn select(&mut self, delta: i32) {
        let n = ENTRIES.len() as i32;
        self.selected = ((self.selected as i32 + delta).rem_euclid(n)) as usize;
    }
}

impl App for BilingualApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Key(KeyEvent { key, ctrl, alt, .. }) if !ctrl && !alt => match key {
                Key::Esc | Key::Char('q') | Key::Char('Q') => ctx.quit(),
                Key::Up | Key::Char('k') | Key::Char('K') => self.select(-1),
                Key::Down | Key::Char('j') | Key::Char('J') => self.select(1),
                Key::Char('p') | Key::Char('P') => self.paused = !self.paused,
                _ => {}
            },
            Event::Mouse(m) => {
                if let MouseKind::Down(MouseButton::Left) = m.kind {
                    let (w, h) = (ctx.width, ctx.height);
                    if w >= MIN_W && h >= MIN_H {
                        let left_w = split_x(w);
                        if m.x > left_w && (3..3 + ENTRIES.len() as u16).contains(&m.y) {
                            self.selected = (m.y - 3) as usize;
                        }
                    }
                }
            }
            Event::Tick => self.tick(),
            _ => {}
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        draw_ui(self, view);
    }
}

/// X boundary (cell column) between the left typography panel and the right
/// phrase-book panel.
fn split_x(w: u16) -> u16 {
    let left = (u32::from(w) * 56 / 100) as u16;
    left.clamp(44, w.saturating_sub(34))
}

// ---------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------

/// Greedy display-width text wrapper.
///
/// * CJK characters may break between any two characters.
/// * Latin text is broken at spaces when possible, and hard-broken for words
///   longer than the line.
/// * `\n` always starts a new line.
fn wrap_text(text: &str, width: u16) -> Vec<String> {
    let max = width.max(1) as usize;
    let mut lines: Vec<String> = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let mut line_w = 0usize;
        // Byte offset just after the last space in `line`, used to avoid
        // splitting a Latin word that could move to the next line intact.
        let mut last_space: Option<usize> = None;
        for ch in para.chars() {
            let cw = char_width(ch) as usize;
            if cw == 0 {
                continue;
            }
            if !line.is_empty() && line_w + cw > max {
                let last_is_word = line
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_ascii() && c != ' ');
                if ch != ' '
                    && ch.is_ascii()
                    && last_is_word
                    && let Some(break_at) = last_space
                {
                    let tail = line[break_at..].to_string();
                    let head = line[..break_at].trim_end().to_string();
                    lines.push(head);
                    line = tail;
                    line_w = text_width(&line) as usize;
                    last_space = None;
                }
                if !line.is_empty() && line_w + cw > max {
                    lines.push(line.trim_end().to_string());
                    line.clear();
                    line_w = 0;
                    last_space = None;
                }
            }
            if ch == ' ' {
                if !line.is_empty() {
                    line.push(' ');
                    line_w += 1;
                    last_space = Some(line.len());
                }
            } else {
                line.push(ch);
                line_w += cw;
            }
        }
        if !line.trim_end().is_empty() {
            lines.push(line.trim_end().to_string());
        } else if para.is_empty() {
            lines.push(String::new());
        }
    }
    lines
}

/// Print wrapped text into `max_lines` rows starting at `(x, y)`.
/// Returns the number of lines used.
#[allow(clippy::too_many_arguments)]
fn print_wrapped(
    view: &mut View<'_>,
    x: u16,
    y: u16,
    width: u16,
    max_lines: u16,
    text: &str,
    style: Style,
) -> u16 {
    let lines = wrap_text(text, width);
    let mut used = 0u16;
    for line in lines.into_iter().take(max_lines as usize) {
        view.print(x, y + used, &line, style);
        used += 1;
    }
    used
}

fn section_title(view: &mut View<'_>, x: u16, y: u16, zh: &str, en: &str) {
    view.print_spans(
        x,
        y,
        &[
            ("▌ ", st(CYAN).bold()),
            (zh, st(AMBER).bold()),
            (" / ", st(DIM)),
            (en, st(MUTED)),
        ],
    );
}

// ---------------------------------------------------------------------------
// UI
// ---------------------------------------------------------------------------

fn draw_ui(app: &mut BilingualApp, view: &mut View<'_>) {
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
            if w >= 30 {
                view.print_aligned(0, h / 2, w, &hint, Align::Center, st(MUTED));
            }
        }
        return;
    }

    let left_w = split_x(w);
    let footer_y = h - 3;
    let main_bottom = footer_y; // exclusive

    // Panel backgrounds.
    view.fill_bg(Rect::new(0, 1, left_w, main_bottom - 1), PANEL);
    view.fill_bg(Rect::new(left_w, 1, w - left_w, main_bottom - 1), PANEL_ALT);

    // Boundary rules (never consume cells).
    view.hline(0, 1, w, Line::thin(RULE));
    view.vline(left_w, 1, main_bottom - 1, Line::thin(RULE));
    view.hline(0, footer_y, w, Line::medium(RULE));

    draw_header(app, view, w);
    draw_left_panel(app, view, left_w, main_bottom);
    draw_right_panel(app, view, left_w, w, main_bottom);
    draw_footer(app, view, w, h, footer_y);
}

fn draw_header(app: &BilingualApp, view: &mut View<'_>, w: u16) {
    view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER_BG));
    let status = if app.paused {
        "已暂停 PAUSED"
    } else {
        "运行中 LIVE"
    };
    let left = [
        (" 中英文混排 ", Style::new().fg(HEADER_FG).bold()),
        ("/ ", st(HEADER_MUTED)),
        ("BILINGUAL TYPESETTING ", Style::new().fg(HEADER_FG).bold()),
        ("· CELL GRID", st(HEADER_MUTED)),
    ];
    view.print_spans(0, 0, &left);
    let dot = if app.paused { st(AMBER) } else { st(GREEN) };
    let right = [("● ", dot), (status, Style::new().fg(HEADER_FG).bold())];
    let rw: u16 = right.iter().map(|(s, _)| text_width(s)).sum();
    if w > rw + 4 {
        view.print_spans(w - rw - 1, 0, &right);
    }
}

fn draw_left_panel(app: &BilingualApp, view: &mut View<'_>, left_w: u16, main_bottom: u16) {
    let x = 1u16;
    let inner_w = left_w.saturating_sub(2);
    let mut y = 1u16;

    // Title row.
    view.fill_bg(Rect::new(x, y, inner_w, 1), PANEL_HEAD);
    view.print_spans(
        x + 1,
        y,
        &[
            ("排版实验室 ", st(AMBER).bold()),
            ("/ TYPOGRAPHY LAB", st(MUTED)),
        ],
    );
    let tag = "中英混排 · MIXED";
    let tw = text_width(tag);
    if inner_w > tw + 22 {
        view.print(x + inner_w - tw - 1, y, tag, st(DIM));
    }
    y += 1;

    if y + 2 >= main_bottom {
        return;
    }

    // 1. Alignment demo with mixed-width strings.
    section_title(view, x, y, "对齐", "ALIGNMENT");
    y += 1;
    if y >= main_bottom {
        return;
    }
    view.fill_bg(Rect::new(x, y, inner_w, 1), PANEL_ALT);
    let third = (inner_w / 3).max(1);
    view.print_aligned(x, y, third, "左对齐 Left", Align::Left, st(CYAN));
    view.print_aligned(x + third, y, third, "居中 Center", Align::Center, st(AMBER));
    view.print_aligned(
        x + third * 2,
        y,
        inner_w.saturating_sub(third * 2),
        "Right 右对齐",
        Align::Right,
        st(VIOLET),
    );
    y += 1;

    // 2. Mixed bilingual table with boundary grid rules.
    section_title(view, x, y, "混排表格", "MIXED TABLE");
    y += 1;
    let table_h = 1 + ENTRIES.len() as u16;
    if y + table_h <= main_bottom {
        let key_w = 4u16;
        let zh_w = ((u32::from(inner_w) * 38) / 100).clamp(12, 28) as u16;
        let table = Rect::new(x, y, inner_w, table_h);
        let xs = [0, key_w, key_w + zh_w, inner_w];
        let ys = [0, 1, 2, 3, 4, 5, 6, 7];
        // Row backgrounds first, then rules on top of the backgrounds.
        view.fill_bg(Rect::new(x, y, inner_w, 1), PANEL_HEAD);
        for i in 0..ENTRIES.len() {
            let ry = y + 1 + i as u16;
            let bg = if i == app.selected {
                SELECT_BG
            } else if i % 2 == 1 {
                PANEL_ALT
            } else {
                PANEL
            };
            view.fill_bg(Rect::new(x, ry, inner_w, 1), bg);
        }
        view.grid(table, &xs, &ys, Line::thin(RULE));

        let cx0 = x + 1;
        let cx1 = x + key_w + 1;
        let cx2 = x + key_w + zh_w + 1;
        view.print(cx0, y, "#", st(MUTED).bold());
        view.print(cx1, y, "中文 ZH", st(AMBER).bold());
        view.print(cx2, y, "ENGLISH", st(MUTED).bold());
        for (i, e) in ENTRIES.iter().enumerate() {
            let ry = y + 1 + i as u16;
            let selected = i == app.selected;
            view.print(
                cx0,
                ry,
                e.key,
                if selected { st(AMBER).bold() } else { st(CYAN) },
            );
            view.print(
                cx1,
                ry,
                e.zh,
                if selected {
                    st(BRIGHT).bold()
                } else {
                    st(TEXT)
                },
            );
            view.print(cx2, ry, e.en, st(MUTED));
        }
        y += table_h;
    }

    // 3. Wrap demonstration.
    if y + 1 >= main_bottom {
        return;
    }
    section_title(view, x, y, "自动换行", "WORD WRAP");
    y += 1;
    let wrap_x = x + 1;
    let wrap_w = inner_w.saturating_sub(2).max(1);
    if y < main_bottom {
        y += print_wrapped(view, wrap_x, y, wrap_w, main_bottom - y, INTRO_ZH, st(TEXT));
    }
    if y < main_bottom {
        y += print_wrapped(
            view,
            wrap_x,
            y,
            wrap_w,
            main_bottom - y,
            INTRO_EN,
            st(MUTED),
        );
    }

    // 4. Character-width examples (half-width ASCII vs full-width CJK).
    if y + 5 <= main_bottom {
        y += 1;
        section_title(view, x, y, "宽度混排", "WIDTH MIX");
        y += 1;
        view.print_spans(
            x + 1,
            y,
            &[("ASCII ", st(DIM)), ("ABC xyz 0123 !?&", st(TEXT))],
        );
        y += 1;
        view.print_spans(
            x + 1,
            y,
            &[
                ("中文  ", st(DIM)),
                ("中文字符 全角标点：，。！？", st(TEXT)),
            ],
        );
        y += 1;
        view.print_spans(
            x + 1,
            y,
            &[
                ("混排  ", st(DIM)),
                ("A中B文C格D网E", st(CYAN).bold()),
                ("  ← 每字对齐网格", st(MUTED)),
            ],
        );
        y += 1;
    }

    // 5. Live refresh meter using block characters.
    if y + 2 < main_bottom {
        y += 1;
        section_title(view, x, y, "刷新演示", "LIVE REFRESH");
        y += 1;
        let frame_label = format!("第 {:04} 帧 / frame {:04}  ", app.frame, app.frame);
        let label_w = text_width(&frame_label);
        if inner_w as usize > label_w as usize + 10 {
            view.print_spans(
                x + 1,
                y,
                &[(&frame_label, st(CYAN)), ("节拍 Tick ", st(DIM))],
            );
            let bar_x = x + 1 + label_w;
            let bar_w = inner_w.saturating_sub(label_w + 2);
            let pos = (app.frame % bar_w.max(1) as u64) as u16;
            for i in 0..bar_w {
                let style = if i <= pos { st(CYAN).bold() } else { st(DIM) };
                view.print(bar_x + i, y, if i == pos { "◆" } else { "─" }, style);
            }
        } else {
            view.print(x + 1, y, &frame_label, st(CYAN));
        }
    }
}

fn draw_right_panel(
    app: &BilingualApp,
    view: &mut View<'_>,
    left_w: u16,
    w: u16,
    main_bottom: u16,
) {
    let panel_x = left_w + 1;
    let inner_x = panel_x + 1;
    let inner_w = w.saturating_sub(inner_x + 1);
    let mut y = 1u16;

    view.fill_bg(Rect::new(panel_x, y, w - panel_x, 1), PANEL_HEAD);
    view.print_spans(
        inner_x,
        y,
        &[
            ("中英对照 ", st(AMBER).bold()),
            ("/ PHRASE BOOK", st(MUTED)),
        ],
    );
    let hint = "↑↓ Select";
    let hw = text_width(hint);
    if w.saturating_sub(panel_x) > hw + 24 {
        view.print(w - hw - 1, y, hint, st(DIM));
    }
    y += 1;
    if y >= main_bottom {
        return;
    }

    section_title(view, inner_x, y, "术语列表", "TERMS");
    y += 1;
    for (i, e) in ENTRIES.iter().enumerate() {
        if y >= main_bottom {
            break;
        }
        let selected = i == app.selected;
        let bg = if selected { SELECT_BG } else { PANEL_ALT };
        view.fill_bg(Rect::new(panel_x, y, w - panel_x, 1), bg);
        let marker = if selected { "▸" } else { " " };
        let marker_style = if selected { st(AMBER).bold() } else { st(DIM) };
        let key_style = if selected { st(AMBER).bold() } else { st(CYAN) };
        let zh_style = if selected {
            st(BRIGHT).bold()
        } else {
            st(TEXT)
        };
        view.print(inner_x, y, marker, marker_style);
        view.print(inner_x + 2, y, e.key, key_style);
        view.print(inner_x + 5, y, e.zh, zh_style);
        let sep_x = inner_x + 5 + text_width(e.zh) + 1;
        if sep_x + 3 < inner_x + inner_w {
            view.print(sep_x, y, "·", st(DIM));
            view.print(sep_x + 2, y, e.en, st(MUTED));
        }
        y += 1;
    }

    // Details box.
    if y + 4 > main_bottom - 2 {
        return;
    }
    y += 1;
    section_title(view, inner_x, y, "说明", "DETAIL");
    y += 1;
    let box_y = y;
    let box_bottom = main_bottom.saturating_sub(1);
    if box_bottom <= box_y + 2 {
        return;
    }
    let box_rect = Rect::new(inner_x, box_y, inner_w, box_bottom - box_y);
    view.fill_bg(box_rect, DETAIL_BG);
    view.outline(box_rect, Line::thin(RULE_FAINT));

    let e = &ENTRIES[app.selected];
    let cx = inner_x + 1;
    let cw = inner_w.saturating_sub(2).max(1);
    let mut cy = box_y;
    view.fill_bg(Rect::new(inner_x, cy, inner_w, 1), PANEL_HEAD);
    view.print_spans(
        cx,
        cy,
        &[
            (e.key, st(AMBER).bold()),
            (" ", st(MUTED)),
            (e.zh, st(BRIGHT).bold()),
            (" / ", st(DIM)),
            (e.en, st(CYAN)),
        ],
    );
    cy += 1;
    if cy < box_bottom {
        cy += print_wrapped(view, cx, cy, cw, box_bottom - cy, e.zh_detail, st(TEXT));
    }
    if cy < box_bottom {
        cy += 1;
    }
    if cy < box_bottom {
        cy += print_wrapped(view, cx, cy, cw, box_bottom - cy, e.en_detail, st(MUTED));
    }

    // Style samples when there is room left inside the box.
    if cy + 3 < box_bottom {
        cy += 1;
        view.print_spans(
            cx,
            cy,
            &[
                ("样式样例 ", st(AMBER).bold()),
                ("/ STYLE SAMPLES", st(MUTED)),
            ],
        );
        cy += 1;
        view.print_spans(
            cx,
            cy,
            &[
                ("常规 Regular  ", st(TEXT)),
                ("加粗 Bold  ", st(TEXT).bold()),
                ("斜体 Italic", st(TEXT).italic()),
            ],
        );
        cy += 1;
        view.print_spans(
            cx,
            cy,
            &[
                ("下划线 Underline  ", st(TEXT).underline()),
                ("反色 Reversed", st(TEXT).reversed()),
            ],
        );
    }
}

fn draw_footer(app: &BilingualApp, view: &mut View<'_>, w: u16, _h: u16, footer_y: u16) {
    // Command / live status row.
    view.fill_char(Rect::new(0, footer_y, w, 1), ' ', Style::new().bg(CMD_BG));
    let left = [
        (" 中英混排演示 ", st(ORANGE).bold()),
        ("· ", st(DIM)),
        ("CELL GRID TYPOGRAPHY ", st(TEXT)),
        ("· ", st(DIM)),
        ("canvat alpha", st(MUTED)),
    ];
    view.print_spans(0, footer_y, &left);
    let state = if app.paused {
        "已暂停 PAUSED"
    } else {
        "运行中 RUNNING"
    };
    let tick = format!("节拍 Tick {:05} · {state}", app.ticks);
    let tw = text_width(&tick);
    if w > tw + 28 {
        let style = if app.paused { st(AMBER) } else { st(GREEN) };
        view.print(w - tw - 1, footer_y, &tick, style);
    }

    // Key hints row.
    let keys_y = footer_y + 1;
    view.fill_char(Rect::new(0, keys_y, w, 1), ' ', Style::new().bg(FOOTER_BG));
    view.print_spans(
        1,
        keys_y,
        &[
            ("↑↓", st(AMBER).bold()),
            (" / ", st(DIM)),
            ("J K ", st(AMBER).bold()),
            ("选择 Select", st(TEXT)),
            ("   ", st(DIM)),
            ("P ", st(AMBER).bold()),
            ("暂停 Pause", st(TEXT)),
            ("   ", st(DIM)),
            ("Q ", st(AMBER).bold()),
            ("/ ", st(DIM)),
            ("Esc ", st(AMBER).bold()),
            ("退出 Quit", st(TEXT)),
        ],
    );
    let sel = &ENTRIES[app.selected];
    let tag = format!("已选 SELECTED: {} {}", sel.key, sel.zh);
    let sw = text_width(&tag);
    if w > sw + 48 {
        view.print(w - sw - 1, keys_y, &tag, st(CYAN));
    }

    // Status row.
    let status_y = footer_y + 2;
    view.fill_char(
        Rect::new(0, status_y, w, 1),
        ' ',
        Style::new().bg(STATUS_BG),
    );
    let dot = if app.paused { st(AMBER) } else { st(GREEN) };
    let grid = format!("{}×{}", view.width(), view.height());
    let left_status = [
        ("● ", dot),
        (
            if app.paused {
                "已暂停 PAUSED"
            } else {
                "就绪 READY"
            },
            st(TEXT).bold(),
        ),
        ("   网格 GRID ", st(DIM)),
        (&grid, st(CYAN)),
        (" 格 / cells", st(MUTED)),
    ];
    view.print_spans(1, status_y, &left_status);
    let right = "中 · EN  MIXED WIDTH  ·  WHOLE-CELL LAYOUT";
    let rw = text_width(right);
    if w > rw + 40 {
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
    println!("canvat 中英文混排演示 / Bilingual typesetting demo");
    println!(
        "usage: cargo run --example bilingual -- [--window | --terminal | --dump] [--size=WxH]"
    );
    println!("  --window      run in a native Win32 Direct2D window (default when available)");
    println!("  --terminal    run in the terminal (TUI)");
    println!("  --dump        render one frame as plain text and exit");
    println!("  --size=WxH    startup grid size for --window / --dump (default 112x32)");
    println!("  -h, --help    show this help");
    println!("controls: Up/Down or J/K select, P pause, Q/Esc quit");
}

fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (w, h) = s.split_once(['x', 'X', '×'])?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Auto;
    let mut size = (112u16, 32u16);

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
                let app = BilingualApp::new();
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
                let app = BilingualApp::new();
                let cfg = canvat::WindowConfig::new(
                    "canvat — 中英文混排 / Bilingual Typesetting",
                    size.0,
                    size.1,
                )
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
    let mut app = BilingualApp::new();
    for _ in 0..17 {
        app.tick();
    }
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

#[cfg(test)]
mod tests {
    use super::wrap_text;
    use canvat::text_width;

    #[test]
    fn wraps_mixed_text_by_display_width() {
        let lines = wrap_text("canvat 中英混排 demo", 10);
        assert!(lines.iter().all(|l| text_width(l) <= 10));
        assert!(lines.iter().all(|l| l == l.trim()));
        let joined: String = lines.iter().map(|l| l.replace(' ', "")).collect();
        assert_eq!(joined, "canvat中英混排demo");
    }

    #[test]
    fn wraps_english_at_word_boundaries() {
        assert_eq!(wrap_text("alpha beta gamma", 10), ["alpha beta", "gamma"]);
        assert_eq!(
            wrap_text("supercalifragilistic", 8),
            ["supercal", "ifragili", "stic"]
        );
    }

    #[test]
    fn wraps_cjk_anywhere_and_honors_newlines() {
        assert_eq!(
            wrap_text("中英文混排测试\nABC", 6),
            ["中英文", "混排测", "试", "ABC"]
        );
    }
}
