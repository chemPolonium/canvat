#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! CANVAT PRO — a Bloomberg-terminal-style demo application built with the
//! `canvat` framework. This is an **example**, not part of the library itself.
//!
//! Run modes:
//!   cargo run --example bloomberg                     native GUI window
//!   cargo run --example bloomberg -- --terminal       ANSI terminal backend
//!   cargo run --example bloomberg -- --dump           plain-text frame dump
//!   cargo run --example bloomberg -- --size=140x40    startup size (window/dump)
//!
//! The UI style only takes inspiration from financial terminals; the goal of
//! this crate is the GUI framework, demonstrated here by combining character
//! regions, boundary grid lines, real vector regions, images and live data.
//!
//! Controls: Up/Down or J/K select a symbol, M cycles the image mode,
//! P pauses the market simulation, Q / Esc quits. Click a watchlist row to
//! select it with the mouse.

use canvat::{
    Align, App, Buffer, Cell, Color, Context, Event, Fill, Image, ImageFit, ImageMode,
    ImageOptions, Key, KeyEvent, Line, MouseButton, MouseKind, Rect, Stroke, Style, VectorCanvas,
    View, text_width,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

const BLACK: Color = Color::hex(0x05070A);
const HEADER_BG: Color = Color::hex(0xFF8A00);
const HEADER_DARK: Color = Color::hex(0x3A1D00);
const ORANGE: Color = Color::hex(0xFF9F1C);
const AMBER: Color = Color::hex(0xFFC857);
const BG_TOP: Color = Color::hex(0x05070B);
const BG_BOTTOM: Color = Color::hex(0x0A111F);
const PANEL: Color = Color::hex(0x0B0F17);
const PANEL_ALT: Color = Color::hex(0x111827);
const BOOK_MID_BG: Color = Color::hex(0x152132);
const SEL_BG: Color = Color::hex(0x2A1F0B);
const CMD_BG: Color = Color::hex(0x0E2238);
const FOOTER_BG: Color = Color::hex(0x05080D);
const STATUS_BG: Color = Color::hex(0x040609);
const GRID_LINE: Color = Color::hex(0x1D2636);
const GRID_STRONG: Color = Color::hex(0x364863);
const GRID_DOT: Color = Color::hex(0x223047);
const PREV_LINE: Color = Color::hex(0x3D5375);
const MA_LINE: Color = Color::hex(0x2F8FBE);
const TEXT: Color = Color::hex(0xD7DEE9);
const BRIGHT: Color = Color::hex(0xF4F7FB);
const MUTED: Color = Color::hex(0x7A869B);
const DIM: Color = Color::hex(0x4B566B);
const GREEN: Color = Color::hex(0x3DD68C);
const RED: Color = Color::hex(0xFF6B6B);
const GREEN_BG: Color = Color::hex(0x0D3A22);
const RED_BG: Color = Color::hex(0x431519);
const CYAN: Color = Color::hex(0x56CCF2);
const YELLOW: Color = Color::hex(0xFFD166);
const VIOLET: Color = Color::hex(0xB58CFF);
const IMG_BG: Color = Color::hex(0x050810);
const IMG_FG: Color = Color::hex(0x8FE3B0);

const MIN_W: u16 = 100;
const MIN_H: u16 = 30;
const HISTORY_LEN: usize = 160;

// Left pane layout (cell columns 0..44, width 45; right pane starts at 45).
const LEFT_W: u16 = 45;
/// Boundary between the left and right panes (vertical rule at x = 45).
const DIV_X: u16 = 45;
/// Watchlist column boundaries in left-pane cells.
const TABLE_XS: [u16; 6] = [0, 9, 19, 27, 35, 45];
const COL_TICKER: (u16, u16) = (1, 7);
const COL_LAST: (u16, u16) = (9, 9);
const COL_CHG: (u16, u16) = (19, 7);
const COL_PCT: (u16, u16) = (27, 7);
const COL_VOL: (u16, u16) = (35, 9);

/// Order-book ladder column boundaries in left-pane cells.
const BOOK_XS: [u16; 4] = [0, 15, 29, 45];

// ---------------------------------------------------------------------------
// Small deterministic RNG (xorshift64*)
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Rough standard-normal-ish value in about -2.5..2.5 (mean 0).
    fn gauss(&mut self) -> f64 {
        self.f64() + self.f64() + self.f64() + self.f64() - 2.0
    }
}

// ---------------------------------------------------------------------------
// Market model
// ---------------------------------------------------------------------------

struct Instrument {
    symbol: &'static str,
    name: &'static str,
    asset_class: &'static str,
    open: f64,
    last: f64,
    prev_close: f64,
    high: f64,
    low: f64,
    volume: f64,
    base_volume: f64,
    decimals: usize,
    volatility: f64,
    history: Vec<f64>,
    flash: u8,
    flash_dir: i8,
}

impl Instrument {
    #[allow(clippy::too_many_arguments)]
    fn new(
        symbol: &'static str,
        name: &'static str,
        asset_class: &'static str,
        last: f64,
        prev_close: f64,
        open: f64,
        decimals: usize,
        volume: f64,
        volatility: f64,
        rng: &mut Rng,
    ) -> Self {
        // Brownian bridge from open to last so the chart ends exactly at last.
        let mut path = Vec::with_capacity(HISTORY_LEN);
        let mut p = open;
        let scale = last * volatility * 1.6;
        for _ in 0..HISTORY_LEN {
            p += scale * rng.gauss();
            path.push(p);
        }
        let end = *path.last().unwrap();
        let adjust = last - end;
        for (i, v) in path.iter_mut().enumerate() {
            *v += adjust * (i as f64 / (HISTORY_LEN - 1) as f64);
        }
        let high = path.iter().cloned().fold(last.max(open), f64::max);
        let low = path.iter().cloned().fold(last.min(open), f64::min);
        Self {
            symbol,
            name,
            asset_class,
            open,
            last,
            prev_close,
            high,
            low,
            volume,
            base_volume: volume,
            decimals,
            volatility,
            history: path,
            flash: 0,
            flash_dir: 0,
        }
    }

    fn change(&self) -> f64 {
        self.last - self.prev_close
    }

    fn change_pct(&self) -> f64 {
        if self.prev_close == 0.0 {
            0.0
        } else {
            self.change() / self.prev_close * 100.0
        }
    }

    fn step(&mut self, rng: &mut Rng, flash: bool) {
        let old = self.last;
        let delta = old * self.volatility * rng.gauss();
        let new = (old + delta).max(0.0001);
        self.last = new;
        if new > self.high {
            self.high = new;
        }
        if new < self.low {
            self.low = new;
        }
        self.volume += self.base_volume * 0.000008 * (0.5 + rng.f64());
        if flash {
            self.flash = 1;
            self.flash_dir = if new >= old { 1 } else { -1 };
        }
    }
}

fn build_instruments(rng: &mut Rng) -> Vec<Instrument> {
    vec![
        Instrument::new(
            "SPX",
            "S&P 500 INDEX",
            "INDEX",
            6832.18,
            6803.55,
            6810.22,
            2,
            2.41e9,
            0.00030,
            rng,
        ),
        Instrument::new(
            "NDX",
            "NASDAQ 100",
            "INDEX",
            25184.60,
            25011.30,
            25040.00,
            2,
            1.82e9,
            0.00038,
            rng,
        ),
        Instrument::new(
            "INDU",
            "DOW JONES INDUS.",
            "INDEX",
            48120.45,
            47980.10,
            48025.00,
            2,
            3.10e8,
            0.00024,
            rng,
        ),
        Instrument::new(
            "AAPL",
            "APPLE INC",
            "EQUITY",
            248.32,
            246.80,
            247.10,
            2,
            5.20e7,
            0.00070,
            rng,
        ),
        Instrument::new(
            "MSFT",
            "MICROSOFT CORP",
            "EQUITY",
            512.77,
            509.10,
            510.05,
            2,
            2.15e7,
            0.00060,
            rng,
        ),
        Instrument::new(
            "NVDA",
            "NVIDIA CORP",
            "EQUITY",
            187.44,
            184.90,
            185.60,
            2,
            2.10e8,
            0.00095,
            rng,
        ),
        Instrument::new(
            "TSLA",
            "TESLA INC",
            "EQUITY",
            421.05,
            426.30,
            424.80,
            2,
            8.50e7,
            0.00095,
            rng,
        ),
        Instrument::new(
            "AMZN",
            "AMAZON.COM INC",
            "EQUITY",
            231.68,
            229.95,
            230.30,
            2,
            3.40e7,
            0.00065,
            rng,
        ),
        Instrument::new(
            "EURUSD",
            "EURO / US DOLLAR",
            "FX",
            1.0842,
            1.0860,
            1.0855,
            4,
            1.10e9,
            0.00018,
            rng,
        ),
        Instrument::new(
            "USDJPY",
            "US DOLLAR / YEN",
            "FX",
            157.42,
            156.90,
            157.05,
            3,
            9.40e8,
            0.00022,
            rng,
        ),
        Instrument::new(
            "XAUUSD",
            "GOLD SPOT",
            "CMDTY",
            2688.40,
            2669.20,
            2672.00,
            2,
            2.85e5,
            0.00040,
            rng,
        ),
        Instrument::new(
            "BTCUSD",
            "BITCOIN / USD",
            "CMDTY",
            97240.0,
            99120.0,
            98500.0,
            0,
            4.20e5,
            0.00120,
            rng,
        ),
    ]
}

// ---------------------------------------------------------------------------
// Formatting helpers
// ---------------------------------------------------------------------------

fn fmt_price(v: f64, decimals: usize) -> String {
    let raw = format!("{:.*}", decimals, v);
    let (int_part, frac) = match raw.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (raw.as_str(), None),
    };
    let (sign, digits) = match int_part.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", int_part),
    };
    let mut out = String::with_capacity(raw.len() + 4);
    out.push_str(sign);
    let bytes = digits.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*b as char);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

fn fmt_int(v: u64) -> String {
    let raw = v.to_string();
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len() + 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*b as char);
    }
    out
}

fn fmt_vol(v: f64) -> String {
    // Keep the result within 5 characters so it fits the VOL column.
    if v >= 1e9 {
        format!("{:.2}B", v / 1e9)
    } else if v >= 1e8 {
        format!("{:.0}M", v / 1e6)
    } else if v >= 1e7 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0}K", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

fn fmt_signed(v: f64, decimals: usize) -> String {
    let sign = if v < 0.0 { "-" } else { "+" };
    format!("{sign}{}", fmt_price(v.abs(), decimals))
}

fn clip_with_ellipsis(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn grad_bg(y: u16, h: u16) -> Color {
    let t = if h <= 1 {
        0.0
    } else {
        (y as f32 / (h - 1) as f32).clamp(0.0, 1.0)
    };
    let mixc = |a: u8, b: u8| -> u8 {
        (a as f32 + (b as f32 - a as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgb(mixc(0x05, 0x0A), mixc(0x07, 0x11), mixc(0x0B, 0x1F))
}

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

fn print_right(view: &mut View<'_>, right_exclusive: u16, y: u16, spans: &[(&str, Style)]) {
    let total: u16 = spans.iter().map(|(s, _)| text_width(s)).sum();
    let x = right_exclusive.saturating_sub(total);
    view.print_spans(x, y, spans);
}

/// Append a span if it still fits in `avail` columns.
fn push_fit<'a>(
    spans: &mut Vec<(&'a str, Style)>,
    used: &mut u16,
    avail: u16,
    text: &'a str,
    style: Style,
) {
    let w = text_width(text);
    if *used + w <= avail {
        spans.push((text, style));
        *used += w;
    }
}

/// Deterministic depth quantities for the five visible levels on each side.
fn book_sizes(inst: &Instrument) -> ([u64; 5], [u64; 5]) {
    let seed = inst.symbol.bytes().fold(0x811c9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x01000193)
    });
    let make = |level: u32, side: u32| -> u64 {
        let mut x = seed ^ level.wrapping_mul(0x9E37_79B1) ^ side.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297A_2D39);
        x ^= x >> 15;
        (150 + (x % 9850)) as u64
    };
    let mut asks = [0u64; 5];
    let mut bids = [0u64; 5];
    for i in 0..5 {
        asks[i] = make(i as u32 + 1, 1);
        bids[i] = make(i as u32 + 1, 2);
    }
    (asks, bids)
}

// ---------------------------------------------------------------------------
// Procedural "thermal globe" image
// ---------------------------------------------------------------------------

fn heat_color(t: f32) -> [u8; 3] {
    const STOPS: [(f32, (f32, f32, f32)); 6] = [
        (0.00, (8.0, 20.0, 48.0)),
        (0.28, (14.0, 82.0, 138.0)),
        (0.52, (22.0, 166.0, 160.0)),
        (0.72, (244.0, 190.0, 62.0)),
        (0.88, (255.0, 118.0, 38.0)),
        (1.00, (255.0, 238.0, 196.0)),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            return [
                (c0.0 + (c1.0 - c0.0) * k).round().clamp(0.0, 255.0) as u8,
                (c0.1 + (c1.1 - c0.1) * k).round().clamp(0.0, 255.0) as u8,
                (c0.2 + (c1.2 - c0.2) * k).round().clamp(0.0, 255.0) as u8,
            ];
        }
    }
    [255, 238, 196]
}

fn make_globe_image(w: u32, h: u32, phase: f32) -> Image {
    let aspect = w as f32 / h as f32;
    let radius = 0.47f32;
    Image::from_fn(w, h, |x, y| {
        // Isotropic coordinates centred on the image: wy spans -0.5..0.5.
        let u = (x as f32 + 0.5) / w as f32 - 0.5;
        let v = (y as f32 + 0.5) / h as f32 - 0.5;
        let wx = u * aspect;
        let wy = v;
        let rr = (wx * wx + wy * wy).sqrt();
        if rr > radius {
            let t = (v + 0.5).clamp(0.0, 1.0);
            return [
                (7.0 + t * 5.0) as u8,
                (11.0 + t * 7.0) as u8,
                (22.0 + t * 12.0) as u8,
                255,
            ];
        }
        let z = (1.0 - (rr / radius).powi(2)).max(0.0).sqrt();
        let a = wx * 8.5 + phase * 0.9;
        let b = wy * 13.5 - phase * 0.55;
        let swirl =
            (a.sin() * b.cos() + (a * 0.5 + b * 0.7 + phase * 0.4).sin() * 0.45).clamp(-1.0, 1.0);
        let heat = (0.52 + swirl * 0.36 - wy * 0.35 + z * 0.10).clamp(0.0, 1.0);
        let c = heat_color(heat);
        let shade = 0.36 + 0.64 * z.powf(0.6);
        let hd = ((wx + 0.13).powi(2) + (wy + 0.16).powi(2)).sqrt();
        let glow = (1.0 - (hd / 0.30).min(1.0)).powi(3) * 0.32;
        let r = ((c[0] as f32 * shade) + 255.0 * glow * 0.9).clamp(0.0, 255.0) as u8;
        let g = ((c[1] as f32 * shade) + 255.0 * glow * 0.85).clamp(0.0, 255.0) as u8;
        let bl = ((c[2] as f32 * shade) + 255.0 * glow * 0.7).clamp(0.0, 255.0) as u8;
        [r, g, bl, 255]
    })
}

// ---------------------------------------------------------------------------
// News feed
// ---------------------------------------------------------------------------

struct NewsItem {
    time: &'static str,
    tag: &'static str,
    tag_color: Color,
    headline: &'static str,
}

fn news_items() -> Vec<NewsItem> {
    vec![
        NewsItem {
            time: "15:31",
            tag: "FX",
            tag_color: CYAN,
            headline: "Dollar steadies as traders weigh rate path into year-end",
        },
        NewsItem {
            time: "15:28",
            tag: "EQ",
            tag_color: GREEN,
            headline: "Tech megacaps lead gains; semis extend rally on AI demand",
        },
        NewsItem {
            time: "15:22",
            tag: "CMD",
            tag_color: YELLOW,
            headline: "Gold climbs above $2,680 as haven bids firm; Brent steady",
        },
        NewsItem {
            time: "15:18",
            tag: "RATE",
            tag_color: VIOLET,
            headline: "Treasury 10-year yield dips 3bp after solid auction",
        },
        NewsItem {
            time: "15:11",
            tag: "EQ",
            tag_color: GREEN,
            headline: "Tesla slips as delivery outlook draws mixed analyst views",
        },
        NewsItem {
            time: "15:04",
            tag: "FX",
            tag_color: CYAN,
            headline: "Yen firms past 157 per dollar amid intervention chatter",
        },
        NewsItem {
            time: "14:56",
            tag: "CMD",
            tag_color: YELLOW,
            headline: "Bitcoin retreats from record; altcoins outperform into close",
        },
        NewsItem {
            time: "14:48",
            tag: "EQ",
            tag_color: GREEN,
            headline: "Apple suppliers rally on upbeat handset shipment forecasts",
        },
        NewsItem {
            time: "14:40",
            tag: "RATE",
            tag_color: VIOLET,
            headline: "Fed speakers keep door open to a pause in the easing cycle",
        },
        NewsItem {
            time: "14:32",
            tag: "FX",
            tag_color: CYAN,
            headline: "Euro drifts lower vs dollar ahead of regional PMI data",
        },
        NewsItem {
            time: "14:21",
            tag: "CMD",
            tag_color: YELLOW,
            headline: "Crude edges higher as inventory draw offsets demand worries",
        },
        NewsItem {
            time: "14:12",
            tag: "EQ",
            tag_color: GREEN,
            headline: "Nvidia jumps on report of strong data-center order backlog",
        },
    ]
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

struct DemoApp {
    instruments: Vec<Instrument>,
    selected: usize,
    rng: Rng,
    phase: f32,
    image: Image,
    image_mode: ImageMode,
    news: Vec<NewsItem>,
    paused: bool,
    ticks: u64,
}

impl DemoApp {
    fn new() -> Self {
        let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
        let instruments = build_instruments(&mut rng);
        let image = make_globe_image(64, 48, 0.0);
        Self {
            instruments,
            selected: 0,
            rng,
            phase: 0.0,
            image,
            image_mode: ImageMode::HalfBlock,
            news: news_items(),
            paused: false,
            ticks: 0,
        }
    }

    fn simulate_tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.paused {
            return;
        }
        let n = self.instruments.len();
        for inst in &mut self.instruments {
            if inst.flash > 0 {
                inst.flash -= 1;
            }
        }
        // The selected instrument trades every tick so the chart stays live,
        // but only randomly chosen background instruments flash.
        let mut moved = vec![false; n];
        moved[self.selected] = true;
        let mut picks = 0;
        while picks < 3 {
            let i = (self.rng.next_u64() % n as u64) as usize;
            if !moved[i] {
                moved[i] = true;
                picks += 1;
            }
        }
        for (i, inst) in self.instruments.iter_mut().enumerate() {
            if i == self.selected {
                inst.step(&mut self.rng, false);
            } else if moved[i] {
                inst.step(&mut self.rng, true);
            }
            if inst.history.len() >= HISTORY_LEN {
                inst.history.remove(0);
            }
            inst.history.push(inst.last);
        }
        self.phase += 0.09;
        self.image = make_globe_image(64, 48, self.phase);
    }

    fn cycle_image_mode(&mut self) {
        self.image_mode = match self.image_mode {
            ImageMode::HalfBlock => ImageMode::Ascii,
            ImageMode::Ascii => ImageMode::BrailleMono,
            ImageMode::BrailleMono => ImageMode::HalfBlock,
        };
    }

    fn select_delta(&mut self, delta: i32) {
        let n = self.instruments.len() as i32;
        if n == 0 {
            return;
        }
        self.selected = ((self.selected as i32 + delta).rem_euclid(n)) as usize;
    }

    /// Visible row window of the watchlist for a given screen height.
    /// The order book below the table always needs 16 rows (ladder + border).
    fn watch_window(&self, h: u16) -> (usize, usize) {
        let main_h = h.saturating_sub(4);
        let max_show = main_h.saturating_sub(16).max(1) as usize;
        let visible = self.instruments.len().min(max_show);
        let mut start = 0usize;
        if self.selected >= visible {
            start = self.selected + 1 - visible;
        }
        if start + visible > self.instruments.len() {
            start = self.instruments.len().saturating_sub(visible);
        }
        (start, visible)
    }

    fn hit_watchlist(&self, x: u16, y: u16, w: u16, h: u16) -> Option<usize> {
        if w < MIN_W || h < MIN_H || x >= DIV_X || y < 3 {
            return None;
        }
        let (start, visible) = self.watch_window(h);
        let row = (y - 3) as usize;
        if row < visible {
            Some(start + row)
        } else {
            None
        }
    }
}

impl App for DemoApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Key(KeyEvent { key, ctrl, alt, .. }) if !ctrl && !alt => match key {
                Key::Esc | Key::Char('q') | Key::Char('Q') => ctx.quit(),
                Key::Up | Key::Char('k') | Key::Char('K') => self.select_delta(-1),
                Key::Down | Key::Char('j') | Key::Char('J') => self.select_delta(1),
                Key::Char('m') | Key::Char('M') | Key::Tab => self.cycle_image_mode(),
                Key::Char('p') | Key::Char('P') => self.paused = !self.paused,
                _ => {}
            },
            Event::Mouse(m) => {
                if let MouseKind::Down(MouseButton::Left) = m.kind
                    && let Some(idx) = self.hit_watchlist(m.x, m.y, ctx.width, ctx.height)
                {
                    self.selected = idx;
                }
            }
            Event::Tick => self.simulate_tick(),
            _ => {}
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        draw_ui(self, view);
    }
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

fn draw_ui(app: &mut DemoApp, view: &mut View<'_>) {
    let w = view.width();
    let h = view.height();

    // Arbitrary per-cell background: a vertical gradient across the whole grid.
    view.fill_gradient_v(view.rect(), BG_TOP, BG_BOTTOM);

    if w < MIN_W || h < MIN_H {
        draw_too_small(view, w, h);
        return;
    }

    let main_h = h - 4; // content rows 1..=h-4
    let rule = Line::thin(GRID_STRONG);
    let faint = Line::thin(GRID_LINE);

    // Left pane background (opaque cells, no separator tracks needed).
    view.fill_char(Rect::new(0, 1, LEFT_W, main_h), ' ', Style::new().bg(PANEL));

    // Boundary rules between header / content / footer and between the panes.
    view.hline(0, 1, w, faint);
    view.hline(0, h - 3, w, rule);
    view.vline(DIV_X, 1, main_h, rule);

    draw_watchlist(app, view, h);
    let (_, visible) = app.watch_window(h);
    let ob_top = 3 + visible as u16;
    draw_order_book(app, view, h, ob_top);
    draw_chart(app, view, w, h);

    // Bottom-right split: image panel / news panel.
    let x0 = DIV_X;
    let right_w = w - x0;
    let vx = x0
        + ((right_w * 35) / 100)
            .max(20)
            .min(right_w.saturating_sub(22));
    let split_y = chart_split_y(h);
    view.vline(vx, split_y, main_h - split_y + 1, faint);

    draw_image_panel(app, view, x0, vx, h);
    draw_news_panel(app, view, vx + 1, w, h);
    draw_header(app, view, w);
    draw_footer(app, view, w, h);
}

fn draw_too_small(view: &mut View<'_>, w: u16, h: u16) {
    let cy = h / 2;
    if cy >= 2 && w >= 20 {
        view.print_aligned(0, cy - 2, w, "CANVAT PRO", Align::Center, st(ORANGE).bold());
        view.print_aligned(
            0,
            cy,
            w,
            &format!("NEED AT LEAST {MIN_W} x {MIN_H} CELLS"),
            Align::Center,
            st(TEXT),
        );
        view.print_aligned(
            0,
            cy + 1,
            w,
            &format!("CURRENT GRID: {w} x {h}"),
            Align::Center,
            st(MUTED),
        );
    }
}

fn draw_header(app: &DemoApp, view: &mut View<'_>, w: u16) {
    view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER_BG));
    view.print_spans(
        1,
        0,
        &[
            ("CANVAT", Style::new().fg(BLACK).bold()),
            (" PRO", Style::new().fg(HEADER_DARK).bold()),
            ("  │  GLOBAL MARKETS TERMINAL", st(HEADER_DARK)),
        ],
    );
    let secs = 15 * 3600 + 32 * 60 + 7 + (app.ticks / 10) as u32;
    let clock = format!(
        "{:02}:{:02}:{:02}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    );
    print_right(
        view,
        w.saturating_sub(2),
        0,
        &[
            ("● LIVE  ", Style::new().fg(BLACK).bold()),
            ("DEC 20 2026  ", st(HEADER_DARK).bold()),
            (&clock, Style::new().fg(BLACK).bold()),
            (" EST", st(HEADER_DARK)),
        ],
    );
}

/// Watchlist table. Rows: 1 = title, 2 = header, 3.. = data rows.
fn draw_watchlist(app: &DemoApp, view: &mut View<'_>, h: u16) {
    let (start, visible) = app.watch_window(h);
    if visible == 0 {
        return;
    }
    let bottom_boundary = 3 + visible as u16;
    let rule = Line::thin(GRID_STRONG);
    let faint = Line::thin(GRID_LINE);

    // Title band and header band.
    view.fill_bg(Rect::new(0, 1, LEFT_W, 1), PANEL_ALT);
    view.fill_bg(Rect::new(0, 2, LEFT_W, 1), PANEL_ALT);

    // Boundary rules: horizontal lines between rows, vertical lines between columns.
    view.hline(0, 2, LEFT_W, faint);
    view.hline(0, 3, LEFT_W, rule);
    for i in 0..visible.saturating_sub(1) {
        view.hline(0, 4 + i as u16, LEFT_W, faint);
    }
    view.hline(0, bottom_boundary, LEFT_W, rule);
    for bx in TABLE_XS {
        let strong = bx == 0 || bx == LEFT_W;
        // Column rules start at the header row; the title band stays unbroken.
        view.vline(bx, 2, 1 + visible as u16, if strong { rule } else { faint });
    }

    // Row highlight bands (flash or selection), recoloring backgrounds only.
    for i in 0..visible {
        let idx = start + i;
        let inst = &app.instruments[idx];
        let row_y = 3 + i as u16;
        let bg = if inst.flash > 0 {
            if inst.flash_dir >= 0 {
                GREEN_BG
            } else {
                RED_BG
            }
        } else if idx == app.selected {
            SEL_BG
        } else {
            continue;
        };
        view.fill_bg(Rect::new(0, row_y, LEFT_W, 1), bg);
    }

    // Title row (cell row 1).
    view.fill_char(
        Rect::new(0, 1, 1, 1),
        '▌',
        Style::new().fg(ORANGE).bg(PANEL_ALT),
    );
    view.print(2, 1, "WATCHLIST", st(AMBER).bold());
    view.print(14, 1, "MKT MONITOR", st(MUTED));
    view.print_aligned(
        26,
        1,
        17,
        &format!("{} SYMBOLS", app.instruments.len()),
        Align::Right,
        st(DIM),
    );

    // Header row (cell row 2).
    let hstyle = st(MUTED);
    view.print_aligned(COL_TICKER.0, 2, COL_TICKER.1, "TICKER", Align::Left, hstyle);
    view.print_aligned(COL_LAST.0, 2, COL_LAST.1, "LAST", Align::Right, hstyle);
    view.print_aligned(COL_CHG.0, 2, COL_CHG.1, "CHG", Align::Right, hstyle);
    view.print_aligned(COL_PCT.0, 2, COL_PCT.1, "%CHG", Align::Right, hstyle);
    view.print_aligned(COL_VOL.0, 2, COL_VOL.1, "VOL", Align::Right, hstyle);

    // Data rows (cell rows 3..).
    for i in 0..visible {
        let idx = start + i;
        let inst = &app.instruments[idx];
        let row_y = 3 + i as u16;
        let selected = idx == app.selected;
        let dir_color = if inst.change() > 0.0 {
            GREEN
        } else if inst.change() < 0.0 {
            RED
        } else {
            MUTED
        };
        let ticker_style = if selected { st(AMBER).bold() } else { st(CYAN) };
        let price_style = if selected {
            st(BRIGHT).bold()
        } else {
            st(TEXT)
        };
        let chg_style = st(dir_color).bold();
        view.print_aligned(
            COL_TICKER.0,
            row_y,
            COL_TICKER.1,
            inst.symbol,
            Align::Left,
            ticker_style,
        );
        view.print_aligned(
            COL_LAST.0,
            row_y,
            COL_LAST.1,
            &fmt_price(inst.last, inst.decimals),
            Align::Right,
            price_style,
        );
        view.print_aligned(
            COL_CHG.0,
            row_y,
            COL_CHG.1,
            &fmt_signed(inst.change(), inst.decimals),
            Align::Right,
            chg_style,
        );
        view.print_aligned(
            COL_PCT.0,
            row_y,
            COL_PCT.1,
            &format!("{:+.2}%", inst.change_pct()),
            Align::Right,
            chg_style,
        );
        view.print_aligned(
            COL_VOL.0,
            row_y,
            COL_VOL.1,
            &fmt_vol(inst.volume),
            Align::Right,
            st(MUTED),
        );
    }
}

/// Depth-of-market ladder for the selected instrument. `ob_top` is the first
/// cell row below the watchlist table.
fn draw_order_book(app: &DemoApp, view: &mut View<'_>, h: u16, ob_top: u16) {
    let main_h = h - 4;
    if ob_top + 13 > main_h + 1 {
        return;
    }
    let inst = &app.instruments[app.selected];
    let rule = Line::thin(GRID_STRONG);
    let faint = Line::thin(GRID_LINE);

    // Title row.
    view.fill_bg(Rect::new(0, ob_top, LEFT_W, 1), PANEL_ALT);
    view.fill_char(
        Rect::new(0, ob_top, 1, 1),
        '▌',
        Style::new().fg(ORANGE).bg(PANEL_ALT),
    );
    view.print(2, ob_top, "ORDER BOOK", st(AMBER).bold());
    view.print_spans(
        14,
        ob_top,
        &[
            (inst.symbol, st(CYAN).bold()),
            (" ", st(MUTED)),
            (inst.asset_class, st(MUTED)),
        ],
    );
    print_right(view, 43, ob_top, &[("L2 · 5 LEVELS", st(DIM))]);

    // Header row.
    let hy = ob_top + 1;
    view.print_aligned(2, hy, 11, "BID SIZE", Align::Right, st(MUTED));
    view.print_aligned(15, hy, 14, "PRICE", Align::Center, st(MUTED));
    view.print_aligned(30, hy, 12, "ASK SIZE", Align::Right, st(MUTED));

    // Ladder: 5 ask levels (5..1 top to bottom), spread row, 5 bid levels.
    let tick = 10f64.powi(-(inst.decimals as i32));
    let (ask_sizes, bid_sizes) = book_sizes(inst);
    for k in 0..5u16 {
        let level = 5 - k; // 5,4,3,2,1
        let y = ob_top + 2 + k;
        let price = fmt_price(inst.last + tick * level as f64, inst.decimals);
        view.print_aligned(
            30,
            y,
            12,
            &fmt_int(ask_sizes[(level - 1) as usize]),
            Align::Right,
            st(MUTED),
        );
        view.print_aligned(15, y, 12, &price, Align::Right, st(RED));
    }
    let spread_y = ob_top + 7;
    view.fill_bg(Rect::new(0, spread_y, LEFT_W, 1), BOOK_MID_BG);
    view.print(2, spread_y, "SPREAD", st(MUTED));
    view.print_aligned(
        15,
        spread_y,
        14,
        &format!("MID {}", fmt_price(inst.last, inst.decimals)),
        Align::Center,
        st(AMBER).bold(),
    );
    view.print_aligned(
        30,
        spread_y,
        12,
        &format!("SPR {}", fmt_price(2.0 * tick, inst.decimals)),
        Align::Right,
        st(MUTED),
    );
    for k in 0..5u16 {
        let y = ob_top + 8 + k;
        let price = fmt_price(inst.last - tick * (k + 1) as f64, inst.decimals);
        view.print_aligned(
            2,
            y,
            11,
            &fmt_int(bid_sizes[k as usize]),
            Align::Right,
            st(MUTED),
        );
        view.print_aligned(15, y, 12, &price, Align::Right, st(GREEN));
    }

    // Ladder rules (the title band above the header has no vertical rules).
    for bx in BOOK_XS {
        let strong = bx == 0 || bx == LEFT_W;
        view.vline(bx, ob_top + 1, 12, if strong { rule } else { faint });
    }
    view.hline(0, ob_top + 2, LEFT_W, rule);
    for k in 0..4u16 {
        view.hline(0, ob_top + 3 + k, LEFT_W, faint);
    }
    view.hline(0, ob_top + 7, LEFT_W, rule);
    view.hline(0, ob_top + 8, LEFT_W, rule);
    for k in 0..4u16 {
        view.hline(0, ob_top + 9 + k, LEFT_W, faint);
    }
    view.hline(0, ob_top + 13, LEFT_W, rule);

    // Key statistics below the ladder (as many lines as fit).
    let stats_y = ob_top + 13;
    let avail = (main_h + 1).saturating_sub(stats_y) as usize;
    if avail >= 1 {
        let open_s = fmt_price(inst.open, inst.decimals);
        let high_s = fmt_price(inst.high, inst.decimals);
        let low_s = fmt_price(inst.low, inst.decimals);
        view.print_spans(
            2,
            stats_y,
            &[
                ("O ", st(MUTED)),
                (&open_s, st(TEXT)),
                ("   H ", st(MUTED)),
                (&high_s, st(TEXT)),
                ("   L ", st(MUTED)),
                (&low_s, st(TEXT)),
            ],
        );
    }
    if avail >= 2 {
        let prev_s = fmt_price(inst.prev_close, inst.decimals);
        let vol_s = fmt_vol(inst.volume);
        let range_s = fmt_price(inst.high - inst.low, inst.decimals);
        view.print_spans(
            2,
            stats_y + 1,
            &[
                ("PREV ", st(MUTED)),
                (&prev_s, st(TEXT)),
                ("  VOL ", st(MUTED)),
                (&vol_s, st(TEXT)),
                ("  RNG ", st(MUTED)),
                (&range_s, st(TEXT)),
            ],
        );
    }
    if avail >= 3 {
        let vwap_s = fmt_price((inst.high + inst.low + inst.last) / 3.0, inst.decimals);
        let spr_s = fmt_price(2.0 * tick, inst.decimals);
        let tick_s = fmt_price(tick, inst.decimals);
        view.print_spans(
            2,
            stats_y + 2,
            &[
                ("VWAP ", st(MUTED)),
                (&vwap_s, st(TEXT)),
                ("  SPR ", st(MUTED)),
                (&spr_s, st(TEXT)),
                ("  TICK ", st(MUTED)),
                (&tick_s, st(TEXT)),
            ],
        );
    }
}

fn chart_split_y(h: u16) -> u16 {
    let main_h = h.saturating_sub(4);
    let chart_rows = ((main_h as u32 * 50) / 100) as u16;
    let chart_rows = chart_rows.clamp(7, main_h.saturating_sub(6).max(7));
    1 + chart_rows
}

fn draw_chart(app: &DemoApp, view: &mut View<'_>, w: u16, h: u16) {
    let x0 = DIV_X; // first cell column of the right pane
    let split_y = chart_split_y(h);
    let inst = &app.instruments[app.selected];

    // Title row (cell row 1), one blank cell of padding after the divider.
    let accent_x = x0 + 1;
    view.fill_char(
        Rect::new(accent_x, 1, 1, 1),
        '▌',
        Style::new().fg(ORANGE).bg(grad_bg(1, h)),
    );
    let dir_color = if inst.change() >= 0.0 { GREEN } else { RED };
    let price_s = fmt_price(inst.last, inst.decimals);
    let pct_s = format!("{:+.2}%", inst.change_pct());
    let chg_s = fmt_signed(inst.change(), inst.decimals);
    let right_spans = [
        (price_s.as_str(), st(BRIGHT).bold()),
        ("  ", st(MUTED)),
        (chg_s.as_str(), st(dir_color).bold()),
        ("  ", st(MUTED)),
        (pct_s.as_str(), st(dir_color).bold()),
    ];
    let right_total: u16 = right_spans.iter().map(|(s, _)| text_width(s)).sum();
    print_right(view, w.saturating_sub(2), 1, &right_spans);

    let left_start = accent_x + 2;
    let avail = w
        .saturating_sub(2)
        .saturating_sub(right_total)
        .saturating_sub(2)
        .saturating_sub(left_start);
    let mut left_spans: Vec<(&str, Style)> = Vec::new();
    let mut used = 0u16;
    push_fit(
        &mut left_spans,
        &mut used,
        avail,
        inst.symbol,
        st(ORANGE).bold(),
    );
    push_fit(&mut left_spans, &mut used, avail, "  ", st(MUTED));
    push_fit(&mut left_spans, &mut used, avail, inst.name, st(TEXT));
    push_fit(&mut left_spans, &mut used, avail, "  INTRADAY", st(MUTED));
    push_fit(&mut left_spans, &mut used, avail, "  •  5M", st(DIM));
    view.print_spans(left_start, 1, &left_spans);

    // Horizontal boundary rule between chart and bottom panels.
    view.hline(x0, split_y, w - x0, Line::thin(GRID_LINE));

    let plot_x = x0 + 1;
    let plot_y = 2u16;
    let plot_h = split_y.saturating_sub(2);
    let axis_w = 9u16;
    let axis_x = w.saturating_sub(axis_w);
    let plot_w = axis_x.saturating_sub(1).saturating_sub(plot_x);
    if plot_h == 0 || plot_w < 8 {
        return;
    }

    let hist = &inst.history;
    if hist.len() < 2 {
        return;
    }
    let mut min_v = inst.prev_close;
    let mut max_v = inst.prev_close;
    for &v in hist {
        if v < min_v {
            min_v = v;
        }
        if v > max_v {
            max_v = v;
        }
    }
    let span = (max_v - min_v).max(inst.last.abs() * 0.004 + 10f64.powi(-(inst.decimals as i32)));
    let pad = span * 0.10;
    let lo = min_v - pad;
    let hi = max_v + pad;
    let range = (hi - lo).max(1e-9);

    let n = hist.len();
    let vw = plot_w as f32;
    let vh = plot_h as f32;
    let mx = if n > 1 { 0.08f32 } else { 0.0 };
    let my = 0.12f32;
    let map_x = |i: usize| -> f32 { mx + i as f32 * (vw - 2.0 * mx) / (n - 1) as f32 };
    let map_y = |v: f64| -> f32 {
        let t = ((hi - v) / range).clamp(0.0, 1.0) as f32;
        my + t * (vh - 2.0 * my)
    };
    let last_x = map_x(n - 1);
    let last_y = map_y(inst.last);

    // Real vector layer (anti-aliased pixels, not character glyphs).
    {
        let mut chart = view.vector(Rect::new(plot_x, plot_y, plot_w, plot_h));

        // Area fill under the price line.
        let mut area: Vec<(f32, f32)> = Vec::with_capacity(n + 2);
        area.push((mx, vh));
        for (i, &v) in hist.iter().enumerate() {
            area.push((map_x(i), map_y(v)));
        }
        area.push((last_x, vh));
        chart.polygon(&area, Fill::new(ORANGE).alpha(0.07));

        // Dashed grid.
        let grid_stroke = Stroke::new(GRID_DOT, 1.0);
        for k in 1..4 {
            let gy = vh * k as f32 / 4.0;
            dashed_hline(&mut chart, 0.0, vw, gy, 0.50, 0.28, grid_stroke);
        }
        for k in 1..6 {
            let gx = vw * k as f32 / 6.0;
            dashed_vline(&mut chart, gx, 0.0, vh, 0.22, 0.13, grid_stroke);
        }

        // Previous close dotted level and subtle current price line.
        let gy_prev = map_y(inst.prev_close);
        dashed_hline(
            &mut chart,
            0.0,
            vw,
            gy_prev,
            0.10,
            0.16,
            Stroke::new(PREV_LINE, 1.0),
        );
        dashed_hline(
            &mut chart,
            0.0,
            vw,
            last_y,
            0.35,
            0.30,
            Stroke::new(ORANGE, 1.0).alpha(0.28),
        );

        // 20-period moving average.
        let win = 20usize.min(n);
        let mut ma_points: Vec<(f32, f32)> = Vec::new();
        let mut sum: f64 = hist[..win].iter().sum();
        for i in (win - 1)..n {
            if i >= win {
                sum += hist[i] - hist[i - win];
            }
            let avg = sum / win as f64;
            ma_points.push((map_x(i), map_y(avg)));
        }
        chart.polyline(&ma_points, Stroke::new(MA_LINE, 1.25));

        // Price line.
        let pts: Vec<(f32, f32)> = hist
            .iter()
            .enumerate()
            .map(|(i, &v)| (map_x(i), map_y(v)))
            .collect();
        chart.polyline(&pts, Stroke::new(ORANGE, 1.6));

        // Last-price marker (physical-aspect-corrected dot).
        chart.fill_ellipse(last_x, last_y, 0.24, 0.10, Fill::new(dir_color));
    }

    // Y-axis labels on the right.
    let axis_style = st(MUTED);
    view.print_aligned(
        axis_x,
        plot_y,
        axis_w,
        &fmt_price(hi, inst.decimals),
        Align::Right,
        axis_style,
    );
    let mid_y = plot_y + plot_h / 2;
    if mid_y != plot_y && mid_y + 1 < plot_y + plot_h {
        view.print_aligned(
            axis_x,
            mid_y,
            axis_w,
            &fmt_price((lo + hi) * 0.5, inst.decimals),
            Align::Right,
            axis_style,
        );
    }
    view.print_aligned(
        axis_x,
        plot_y + plot_h - 1,
        axis_w,
        &fmt_price(lo, inst.decimals),
        Align::Right,
        axis_style,
    );

    // Current price tag on the axis, aligned with the last price row.
    let tag_row = plot_y + (last_y.floor() as u16).min(plot_h - 1);
    view.fill_char(
        Rect::new(axis_x, tag_row, axis_w, 1),
        ' ',
        Style::new().bg(ORANGE),
    );
    view.print_aligned(
        axis_x,
        tag_row,
        axis_w,
        &fmt_price(inst.last, inst.decimals),
        Align::Right,
        Style::new().fg(BLACK).bold(),
    );
}

fn dashed_hline(
    canvas: &mut VectorCanvas<'_>,
    x0: f32,
    x1: f32,
    y: f32,
    dash: f32,
    gap: f32,
    stroke: Stroke,
) {
    canvas.dashed_line(x0, y, x1, y, dash, gap, stroke);
}

fn dashed_vline(
    canvas: &mut VectorCanvas<'_>,
    x: f32,
    y0: f32,
    y1: f32,
    dash: f32,
    gap: f32,
    stroke: Stroke,
) {
    canvas.dashed_line(x, y0, x, y1, dash, gap, stroke);
}

fn draw_image_panel(app: &DemoApp, view: &mut View<'_>, x0: u16, vx: u16, h: u16) {
    let main_h = h - 4;
    let split_y = chart_split_y(h);
    let title_y = split_y;
    let panel_w = vx.saturating_sub(x0);
    if panel_w < 10 {
        return;
    }
    let tx = x0 + 1;
    view.fill_char(
        Rect::new(tx, title_y, 1, 1),
        '▌',
        Style::new().fg(CYAN).bg(grad_bg(title_y, h)),
    );
    let wide = panel_w >= 34;
    let (title, mode_label) = match app.image_mode {
        ImageMode::HalfBlock => (
            if wide { "MARKET GLOBE" } else { "GLOBE" },
            if wide { "HALF-BLOCK" } else { "HALF" },
        ),
        ImageMode::Ascii => (if wide { "MARKET GLOBE" } else { "GLOBE" }, "ASCII"),
        ImageMode::BrailleMono => (
            if wide { "MARKET GLOBE" } else { "GLOBE" },
            if wide { "BRAILLE" } else { "BRAIL" },
        ),
    };
    view.print(tx + 2, title_y, title, st(CYAN).bold());
    print_right(
        view,
        vx.saturating_sub(1),
        title_y,
        &[("[M] ", st(MUTED)), (mode_label, st(AMBER).bold())],
    );

    let img_x = x0 + 1;
    let img_y = title_y + 1;
    let img_w = vx.saturating_sub(x0 + 2);
    let img_h = main_h.saturating_sub(title_y);
    if img_w > 0 && img_h > 0 {
        let opts = ImageOptions::default()
            .mode(app.image_mode)
            .fit(ImageFit::Contain)
            .bg(IMG_BG)
            .fg(IMG_FG)
            .threshold(105);
        view.image(Rect::new(img_x, img_y, img_w, img_h), &app.image, opts);
    }
}

fn draw_news_panel(app: &DemoApp, view: &mut View<'_>, x: u16, w: u16, h: u16) {
    let main_h = h - 4;
    let split_y = chart_split_y(h);
    let title_y = split_y;
    let panel_w = w.saturating_sub(x);
    if panel_w < 14 {
        return;
    }
    view.fill_char(
        Rect::new(x, title_y, 1, 1),
        '▌',
        Style::new().fg(ORANGE).bg(grad_bg(title_y, h)),
    );
    view.print(x + 2, title_y, "TOP NEWS", st(AMBER).bold());
    if panel_w >= 38 {
        view.print(x + 12, title_y, "TAPE", st(MUTED));
    }
    if panel_w >= 28 {
        print_right(
            view,
            w.saturating_sub(2),
            title_y,
            &[("RTRS · CNBC · DJ", st(DIM))],
        );
    }

    let rows = (main_h.saturating_sub(title_y) as usize).min(app.news.len());
    if rows == 0 || app.news.is_empty() {
        return;
    }
    let shift = ((app.ticks / 25) as usize) % app.news.len();
    let text_x = x + 11;
    let text_w = panel_w.saturating_sub(12) as usize;
    for i in 0..rows {
        let item = &app.news[(shift + i) % app.news.len()];
        let y = title_y + 1 + i as u16;
        let first = i == 0;
        view.print(x, y, item.time, if first { st(AMBER) } else { st(MUTED) });
        view.print(x + 6, y, item.tag, st(item.tag_color).bold());
        let clipped = clip_with_ellipsis(item.headline, text_w.max(1));
        view.print_clipped(
            text_x,
            y,
            text_w as u16,
            &clipped,
            if first { st(BRIGHT).bold() } else { st(TEXT) },
        );
    }
}

fn draw_footer(app: &DemoApp, view: &mut View<'_>, w: u16, h: u16) {
    let cmd_y = h - 3;
    let keys_y = h - 2;
    let status_y = h - 1;

    // Command / quote line.
    view.fill_char(Rect::new(0, cmd_y, w, 1), ' ', Style::new().bg(CMD_BG));
    let inst = &app.instruments[app.selected];
    let dir_color = if inst.change() > 0.0 {
        GREEN
    } else if inst.change() < 0.0 {
        RED
    } else {
        MUTED
    };
    let price_s = fmt_price(inst.last, inst.decimals);
    let chg_s = fmt_signed(inst.change(), inst.decimals);
    let pct_s = format!("{:+.2}%", inst.change_pct());
    let vol_s = fmt_vol(inst.volume);
    let code_s = format!("{} {}", inst.symbol, inst.asset_class);
    view.print_spans(
        1,
        cmd_y,
        &[
            ("CANVAT>", st(ORANGE).bold()),
            (" ", st(TEXT)),
            (&code_s, st(CYAN).bold()),
            ("  │  ", st(DIM)),
            (inst.name, st(TEXT)),
            ("   LAST ", st(MUTED)),
            (&price_s, st(BRIGHT).bold()),
            ("   CHG ", st(MUTED)),
            (&chg_s, st(dir_color).bold()),
            ("  ", st(MUTED)),
            (&pct_s, st(dir_color).bold()),
            ("   VOL ", st(MUTED)),
            (&vol_s, st(TEXT)),
        ],
    );
    print_right(view, w.saturating_sub(2), cmd_y, &[("REALTIME", st(DIM))]);

    // Function-key strip.
    view.fill_char(Rect::new(0, keys_y, w, 1), ' ', Style::new().bg(FOOTER_BG));
    let keys = [
        ("F1", "HELP"),
        ("F2", "EQUITY"),
        ("F3", "CURNCY"),
        ("F4", "CMDTY"),
        ("F5", "RATES"),
        ("F6", "CHART"),
        ("F7", "NEWS"),
        ("F8", "ALRT"),
    ];
    let mut kx = 1u16;
    for (key, label) in keys {
        if kx + 12 >= w {
            break;
        }
        let n = view.print_spans(
            kx,
            keys_y,
            &[
                (key, st(ORANGE).bold()),
                (" ", st(MUTED)),
                (label, st(CYAN)),
                ("   ", st(MUTED)),
            ],
        );
        kx = kx.saturating_add(n);
    }

    // Status bar.
    view.fill_char(
        Rect::new(0, status_y, w, 1),
        ' ',
        Style::new().bg(STATUS_BG),
    );
    let ticks_s = format!("{:06}", app.ticks);
    let mut left: Vec<(&str, Style)> = vec![
        ("● ", st(GREEN)),
        ("LIVE", st(GREEN).bold()),
        ("   CONNECTED", st(MUTED)),
        ("   TICKS ", st(DIM)),
        (&ticks_s, st(MUTED)),
    ];
    if app.paused {
        left.push(("   PAUSED", st(AMBER).bold()));
    }
    view.print_spans(1, status_y, &left);
    print_right(
        view,
        w.saturating_sub(2),
        status_y,
        &[
            ("UP/DOWN", st(AMBER)),
            (" SELECT   ", st(MUTED)),
            ("M", st(AMBER)),
            (" IMAGE   ", st(MUTED)),
            ("P", st(AMBER)),
            (" PAUSE   ", st(MUTED)),
            ("Q", st(AMBER)),
            (" QUIT", st(MUTED)),
        ],
    );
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
    println!("CANVAT PRO — Bloomberg-style demo application for the canvat framework");
    println!(
        "usage: cargo run --example bloomberg -- [--window | --terminal | --dump] [--size=WxH]"
    );
    println!("  --window      run in a native Win32 window (default when available)");
    println!("  --terminal    run in the terminal (TUI)");
    println!("  --dump        render one frame as plain text and exit");
    println!("  --size=WxH    startup grid size for --window / --dump (default 120x36)");
    println!("  -h, --help    show this help");
    println!("controls: Up/Down or J/K select, M image mode, P pause, Q/Esc quit");
}

fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (w, h) = s.split_once(['x', 'X', '×'])?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn main() {
    canvat::attach_parent_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Auto;
    let mut size = (120u16, 36u16);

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
                let app = DemoApp::new();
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
                let app = DemoApp::new();
                let cfg = canvat::WindowConfig::new(
                    "CANVAT PRO — Global Markets Terminal",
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
    let mut app = DemoApp::new();
    for _ in 0..30 {
        app.simulate_tick();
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
