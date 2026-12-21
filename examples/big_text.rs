#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! Big-text layer showcase: pixel-scaled text occupying explicit cell
//! rectangles (2×2, 3×3, ...) rendered natively by DirectWrite.
//!
//! Run:
//!   cargo run --example big_text
//!   cargo run --example big_text -- --size=90x26
//!   cargo run --example big_text -- --dump
//!   cargo run --example big_text -- --terminal
//!
//! Keys: `Esc` / `Q` quit.

use canvat::{
    Align, App, BigTextFit, BigTextOptions, Buffer, Cell, Color, Context, Event, Key, Line, Rect,
    Style, VAlign, View,
};

const BG: Color = Color::hex(0x0B1018);
const PANEL: Color = Color::hex(0x111A28);
const BORDER: Color = Color::hex(0x2C4664);
const TEXT: Color = Color::hex(0xE8EEF7);
const MUTED: Color = Color::hex(0x97ADC7);
const AMBER: Color = Color::hex(0xFFC857);
const CYAN: Color = Color::hex(0x5AD2FF);
const GREEN: Color = Color::hex(0x4EDD96);
const PINK: Color = Color::hex(0xFF7AB6);

struct BigTextDemo {
    ticks: u64,
}

impl BigTextDemo {
    fn new() -> Self {
        Self { ticks: 0 }
    }
}

impl App for BigTextDemo {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Key(k) if k.is_char('q') || k.key == Key::Esc => ctx.quit(),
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

        let card = Rect::new(1, 1, w.saturating_sub(2), 6);
        view.fill_bg(card, PANEL);
        view.outline(card, Line::thin(BORDER));

        // Explicit rectangle + Fit (default): centered, aspect preserved.
        let title_opts = BigTextOptions::new()
            .align(Align::Left)
            .valign(VAlign::Middle);
        view.big_text(
            Rect::new(3, 2, 22, 4),
            "canvat",
            Style::new().fg(AMBER).bold(),
            &title_opts,
        );
        view.print(
            3,
            6,
            "BigTextFit::Fit · explicit 22×4 cell rect",
            Style::new().fg(MUTED),
        );

        // Scale helper: each text cell becomes `scale × scale` cells.
        let digits = format!("{:02}", (self.ticks / 5) % 100);
        view.big_text_scaled(
            w.saturating_sub(20),
            2,
            &digits,
            3,
            Style::new().fg(CYAN).bold(),
        );
        view.print(
            w.saturating_sub(20),
            5,
            "big_text_scaled 3",
            Style::new().fg(MUTED),
        );

        // CJK + opaque background inside the layer rectangle.
        let cjk_opts = BigTextOptions::new()
            .align(Align::Center)
            .valign(VAlign::Middle)
            .background(Style::new().bg(Color::hex(0x1B2A44)));
        view.big_text(
            Rect::new(2, 9, 14, 4),
            "大字标题",
            Style::new().fg(GREEN).bold(),
            &cjk_opts,
        );
        view.print(2, 14, "CJK + background", Style::new().fg(MUTED));

        // Stretch fills the whole box independently on both axes.
        let stretch_opts = BigTextOptions::new()
            .fit(BigTextFit::Stretch)
            .background(Style::new().bg(Color::hex(0x2A1830)));
        view.big_text(
            Rect::new(20, 9, 16, 4),
            "WIDE",
            Style::new().fg(PINK).bold(),
            &stretch_opts,
        );
        view.print(20, 14, "BigTextFit::Stretch", Style::new().fg(MUTED));

        // Rules still draw on top of big text.
        let framed = Rect::new(w.saturating_sub(32), 9, 30, 4);
        view.big_text(
            Rect::new(framed.x + 1, framed.y, framed.w.saturating_sub(2), framed.h),
            "OK 100%",
            Style::new().fg(TEXT).italic(),
            &BigTextOptions::new(),
        );
        view.outline(framed, Line::medium(AMBER));
        view.print(
            framed.x,
            14,
            "rules draw above big text",
            Style::new().fg(MUTED),
        );

        if h > 16 {
            view.print(
                2,
                h.saturating_sub(2),
                "Esc/Q quit · native DirectWrite scaling; terminal falls back to ordinary cells",
                Style::new().fg(MUTED),
            );
        }
    }
}

fn run_dump(w: u16, h: u16) {
    let mut app = BigTextDemo::new();
    let mut buf = Buffer::new(w.max(40), h.max(16));
    {
        let mut view = buf.view();
        app.draw(&mut view);
    }
    let w = buf.width();
    let h = buf.height();
    let cells = buf.cells();
    for y in 0..h {
        let mut line = String::new();
        for x in 0..w {
            let cell: Cell = cells[y as usize * w as usize + x as usize];
            if cell.ch == '\0' {
                continue;
            }
            line.push(cell.ch);
        }
        println!("{}", line.trim_end());
    }
}

fn main() {
    let mut mode = "auto";
    let mut size = (90u16, 26u16);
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
                        "usage: cargo run --example big_text -- [--window | --terminal | --dump] [--size=WxH]"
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
            let app = BigTextDemo::new();
            let cfg = canvat::RuntimeConfig {
                tick_rate: std::time::Duration::from_millis(100),
                mouse: false,
            };
            if let Err(e) = canvat::run_terminal_with(app, cfg) {
                eprintln!("terminal error: {e}");
                std::process::exit(1);
            }
        }
        _ => {
            #[cfg(all(feature = "window", windows))]
            {
                let app = BigTextDemo::new();
                let cfg = canvat::WindowConfig::new("canvat BigText layers", size.0, size.1)
                    .min_size(50, 18);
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
