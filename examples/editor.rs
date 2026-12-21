#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! Grid-first code editor showcase built on `canvat::editor`.
//!
//! Run:
//!   cargo run --example editor
//!   cargo run --example editor -- --size=110x32
//!   cargo run --example editor -- --dump
//!   cargo run --example editor -- --terminal
//!
//! Keys: type to edit, `Ctrl+S` save event, `Ctrl+F` find, `Ctrl+H` replace,
//! `F3`/`Shift+F3` next/prev match, `Ctrl+Z`/`Ctrl+Y` undo/redo, `Ctrl+/`
//! toggle comment, `Alt+↑/↓` move line, `Shift+Alt+↓` duplicate line,
//! `Alt+/` completion, `F9` breakpoint, `Tab`/`Shift+Tab` indent, `Esc` quit.

use std::sync::OnceLock;

use canvat::{
    App, Buffer, Cell, CodeEditorOptions, CodeEditorState, CodeEditorStyle, CodeLanguage, Color,
    CommentTokens, CompletionContext, CompletionItem, CompletionResult, Context, EditorEvent,
    Event, Key, OutlineItem, OutlineKind, Rect, SignatureContext, SignatureHelp, SimpleLanguage,
    Snippet, Style, SyntaxSpan, View,
};

const BG: Color = Color::hex(0x0B1018);
const HEADER: Color = Color::hex(0x15324E);
const FOOTER: Color = Color::hex(0x070C14);
const BORDER: Color = Color::hex(0x2C4664);
const MUTED: Color = Color::hex(0x97ADC7);
const AMBER: Color = Color::hex(0xFFC857);
const CYAN: Color = Color::hex(0x5AD2FF);

const SAMPLE: &str = r#"// canvat editor demo — .rxcan-like script
let base = 800;
let name = "node";

fn limit(v) {
    if (v > 5000) { return 5000; }
    return v;
}

on start {
    print("node online");
}

on timer 1000 {
    let cmd = frame(EngineStatus);
    cmd.EngineSpeed = limit(base + 25);
    send_frame(cmd);
}

on message 0x100 {
    print("rpm:", sig(0x100, "RPM"));
}
"#;

struct DemoLanguage {
    simple: SimpleLanguage,
}

impl DemoLanguage {
    fn new() -> Self {
        Self {
            simple: SimpleLanguage::new([
                "let",
                "fn",
                "if",
                "else",
                "return",
                "on",
                "start",
                "stop",
                "timer",
                "message",
                "extended",
                "fr",
                "errorFrame",
                "panel_action",
                "switch",
                "case",
                "default",
                "while",
                "for",
                "break",
                "continue",
                "true",
                "false",
                "this",
                "node",
            ])
            .with_name("rxcan-demo"),
        }
    }
}

impl CodeLanguage for DemoLanguage {
    fn name(&self) -> &str {
        "rxcan-demo"
    }

    fn highlight(&self, text: &str) -> Vec<Vec<SyntaxSpan>> {
        self.simple.highlight(text)
    }

    fn comment_tokens(&self) -> CommentTokens<'_> {
        self.simple.comment_tokens()
    }

    fn completions(&self, ctx: &CompletionContext<'_>) -> Option<CompletionResult> {
        let chars: Vec<char> = ctx.text.chars().collect();
        let start = ctx
            .caret
            .checked_sub(2)
            .filter(|_| {
                chars.get(ctx.caret - 2) == Some(&'p') && chars.get(ctx.caret - 1) == Some(&'r')
            })
            .unwrap_or(ctx.caret);
        if !ctx.explicit && start == ctx.caret {
            return None;
        }
        Some(CompletionResult::new(
            start,
            ctx.caret,
            vec![
                CompletionItem::new("print", "print(value)").detail("builtin"),
                CompletionItem::new("println", "println(value)").detail("builtin"),
                CompletionItem::new("send", "send(id, value)").detail("builtin"),
                CompletionItem::new("sig", "sig(id, \"Signal\")").detail("builtin"),
            ],
        ))
    }

    fn signature(&self, ctx: &SignatureContext<'_>) -> Option<SignatureHelp> {
        let before = ctx.text.chars().take(ctx.caret).collect::<String>();
        if before.ends_with("print(") || before.contains("print(") && !before.contains(')') {
            return Some(SignatureHelp::new("print", ["value"], 0));
        }
        if before.contains("send(") && !before.contains(')') {
            return Some(SignatureHelp::new("send", ["id", "value"], 0));
        }
        None
    }

    fn outline(&self, text: &str) -> Vec<OutlineItem> {
        text.lines()
            .enumerate()
            .filter_map(|(i, line)| {
                let t = line.trim_start();
                if let Some(rest) = t.strip_prefix("fn ") {
                    Some(OutlineItem::new(
                        rest.split('(').next().unwrap_or(rest).trim(),
                        OutlineKind::Function,
                        i as u32 + 1,
                        1,
                    ))
                } else if t.starts_with("on ") {
                    Some(OutlineItem::new(
                        t.trim_end_matches('{').trim(),
                        OutlineKind::Handler,
                        i as u32 + 1,
                        1,
                    ))
                } else {
                    None
                }
            })
            .collect()
    }

    fn snippets(&self) -> &[Snippet] {
        static SNIPPETS: OnceLock<Vec<Snippet>> = OnceLock::new();
        SNIPPETS.get_or_init(|| {
            vec![
                Snippet::new("on timer", "on timer 1000 {\n    \n}", 0).detail("periodic handler"),
                Snippet::new("on message", "on message 0x100 {\n    \n}", 0)
                    .detail("frame handler"),
            ]
        })
    }
}

struct EditorDemo {
    editor: CodeEditorState,
    lang: DemoLanguage,
    style: CodeEditorStyle,
    ticks: u64,
    status: String,
}

impl EditorDemo {
    fn new() -> Self {
        let mut editor = CodeEditorState::with_text(SAMPLE);
        editor.set_options(CodeEditorOptions::default());
        editor.set_breakpoints(&[17]);
        editor.set_diagnostics(vec![canvat::Diagnostic::warning(
            9,
            Some(5),
            "demo diagnostic: check v range",
        )]);
        Self {
            editor,
            lang: DemoLanguage::new(),
            style: CodeEditorStyle::dark(),
            ticks: 0,
            status: "ready · F9 breakpoint · Ctrl+F search · Alt+/ completions".into(),
        }
    }

    fn editor_rect(&self, w: u16, h: u16) -> Rect {
        Rect::new(1, 2, w.saturating_sub(2), h.saturating_sub(4))
    }

    fn handle_editor_events(&mut self, ctx: &mut Context) {
        for event in self.editor.drain_events() {
            match event {
                EditorEvent::Changed => self.status = "modified".into(),
                EditorEvent::SaveRequested => {
                    self.status = format!(
                        "save requested · {} lines · cursor {}:{}",
                        self.editor.line_count(),
                        self.editor.cursor().line,
                        self.editor.cursor().col
                    );
                    let _ = ctx;
                }
                EditorEvent::BreakpointToggled(line) => {
                    self.status = format!("breakpoints: {:?}", self.editor.breakpoints());
                    let _ = line;
                }
                EditorEvent::CompletionAccepted => self.status = "completion accepted".into(),
                EditorEvent::SearchChanged => {
                    self.status =
                        format!("search: {} match(es)", self.editor.search_matches().len());
                }
                EditorEvent::FoldChanged => {
                    self.status = format!("folded lines: {:?}", self.editor.folded_lines());
                }
                EditorEvent::CursorMoved => {}
            }
        }
    }
}

impl App for EditorDemo {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Key(key) => {
                if key.key == Key::Esc && !self.editor.has_popup() {
                    ctx.quit();
                    return;
                }
                if key.ctrl && !key.alt && !key.shift && key.is_ctrl('q') {
                    ctx.quit();
                    return;
                }
                if key.ctrl && !key.alt && !key.shift && key.is_ctrl('c') {
                    if let Some(text) = self.editor.copy_selection() {
                        ctx.set_clipboard(text);
                        self.status = "copied selection".into();
                    }
                    return;
                }
                if key.ctrl && !key.alt && !key.shift && key.is_ctrl('x') {
                    if let Some(text) = self.editor.cut_selection() {
                        ctx.set_clipboard(text);
                        self.status = "cut selection".into();
                    }
                    self.handle_editor_events(ctx);
                    return;
                }
                self.editor.handle_key(key, self.ticks, &self.lang);
                self.handle_editor_events(ctx);
            }
            Event::Paste(text) => {
                self.editor.paste(&text);
                self.handle_editor_events(ctx);
            }
            Event::Mouse(m) => {
                let rect = self.editor_rect(ctx.width, ctx.height);
                if rect.contains(m.x, m.y) || self.editor.is_dragging() {
                    self.editor.handle_mouse(rect, m, &self.lang);
                    self.handle_editor_events(ctx);
                }
            }
            Event::Tick => {
                self.ticks = self.ticks.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        let w = view.width();
        let h = view.height();
        view.fill_bg(view.rect(), BG);

        view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER));
        view.print(
            1,
            0,
            "canvat editor — grid-first code editor",
            Style::new().fg(AMBER).bold(),
        );
        view.print_clipped(
            w.saturating_sub(36),
            0,
            35,
            "Ctrl+F find · Alt+/ complete · F9 bp",
            Style::new().fg(MUTED),
        );

        let rect = self.editor_rect(w, h);
        if !rect.is_empty() {
            let _metrics = self
                .editor
                .render(view, rect, &self.lang, &self.style, self.ticks);
        }
        // Simple outer border around the editor area.
        if h > 3 {
            view.outline(
                Rect::new(0, 1, w, h.saturating_sub(2)),
                canvat::Line::thin(BORDER),
            );
        }

        if h > 1 {
            view.fill_char(Rect::new(0, h - 1, w, 1), ' ', Style::new().bg(FOOTER));
            let cursor = self.editor.cursor();
            let text = format!(
                "{} | Ln {}, Col {} | {} lines | {} | F9 bp {}",
                self.status,
                cursor.line,
                cursor.col,
                self.editor.line_count(),
                if self.editor.search_open() {
                    format!("search {}", self.editor.search_matches().len())
                } else {
                    "search closed".into()
                },
                self.editor.breakpoints().len()
            );
            view.print_clipped(1, h - 1, w.saturating_sub(2), &text, Style::new().fg(CYAN));
        }
    }
}

fn run_dump(w: u16, h: u16) {
    let mut app = EditorDemo::new();
    let mut buf = Buffer::new(w.max(60), h.max(12));
    {
        let mut view = buf.view();
        app.draw(&mut view);
    }
    for y in 0..buf.height() {
        let mut line = String::new();
        for x in 0..buf.width() {
            let cell: Cell = buf.cell(x, y);
            if cell.ch != '\0' {
                line.push(cell.ch);
            }
        }
        println!("{}", line.trim_end());
    }
}

fn main() {
    let mut mode = "auto";
    let mut size = (110u16, 32u16);
    for arg in std::env::args().skip(1) {
        if let Some(rest) = arg.strip_prefix("--size=") {
            if let Some((w, h)) = rest.split_once('x')
                && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
            {
                size = (w, h);
            }
        } else {
            match arg.as_str() {
                "--window" => mode = "window",
                "--terminal" => mode = "terminal",
                "--dump" => mode = "dump",
                "--help" | "-h" => {
                    println!(
                        "usage: cargo run --example editor -- [--window | --terminal | --dump] [--size=WxH]"
                    );
                    return;
                }
                _ => {}
            }
        }
    }
    match mode {
        "dump" => run_dump(size.0, size.1),
        "terminal" => {
            let app = EditorDemo::new();
            let cfg = canvat::RuntimeConfig {
                tick_rate: std::time::Duration::from_millis(100),
                mouse: true,
            };
            if let Err(e) = canvat::run_terminal_with(app, cfg) {
                eprintln!("terminal error: {e}");
                std::process::exit(1);
            }
        }
        _ => {
            #[cfg(all(feature = "window", windows))]
            {
                let app = EditorDemo::new();
                let cfg = canvat::WindowConfig::new("canvat editor demo", size.0, size.1)
                    .min_size(60, 16);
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
    }
}
