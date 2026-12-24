#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! 控件画廊演示 / Widget gallery demo for the `canvat` framework.
//!
//! Showcases the framework's built-in control state + render helpers:
//! buttons, checkboxes, an on/off switch, a radio group, a slider, progress
//! bars, tabs and a text input, all on the same character-cell grid with
//! mouse hover/click, keyboard focus cycling and pointer shapes. Checkboxes
//! and radios share a 2-cell vector glyph slot on native/off-screen backends
//! and fall back to Unicode characters in terminals and `--dump` output.
//!
//! Run modes:
//!   cargo run --example widgets                    native Direct2D window
//!   cargo run --example widgets -- --terminal     ANSI terminal backend
//!   cargo run --example widgets -- --dump         plain-text frame dump
//!   cargo run --example widgets -- --size=100x30  startup size (window/dump)
//!
//! Controls: Tab/Shift+Tab cycle focus, Enter/Space activate, arrows/Home/End
//! adjust radios, tabs and the slider, mouse hover/click/drag, Esc quits.

use canvat::{
    Align, App, Buffer, ButtonState, Cell, CheckboxState, Color, Context, ControlStyle, Event, Key,
    Line, MouseButton, MouseKind, PointerShape, ProgressOptions, ProgressState, RadioGroupState,
    Rect, SliderState, Style, SwitchState, TabsState, TextInputOptions, TextInputState, View,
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
const PANEL_ALT: Color = Color::hex(0x12203A);
const INPUT_BG: Color = Color::hex(0x0A1526);
const SELECT_BG: Color = Color::hex(0x173A5E);
const BTN_BG: Color = Color::hex(0x16304F);
const BTN_HOVER: Color = Color::hex(0x1F4A73);
const FOOTER_BG: Color = Color::hex(0x070C15);
const STATUS_BG: Color = Color::hex(0x05090F);
const BORDER: Color = Color::hex(0x24405F);
const TEXT: Color = Color::hex(0xD9E2F0);
const BRIGHT: Color = Color::hex(0xF5F8FC);
const MUTED: Color = Color::hex(0x8494AD);
const DIM: Color = Color::hex(0x5A6B84);
const CYAN: Color = Color::hex(0x56CCF2);
const AMBER: Color = Color::hex(0xFFD166);
const GREEN: Color = Color::hex(0x3DD68C);
const VIOLET: Color = Color::hex(0xB69CFF);

const MIN_W: u16 = 84;
const MIN_H: u16 = 26;

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

// ---------------------------------------------------------------------------
// Focus & layout
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Tabs,
    Input,
    Ok,
    Cancel,
    CheckAuto,
    CheckWrap,
    Switch,
    Radio,
    Slider,
}

const FOCUS_ORDER: [Focus; 9] = [
    Focus::Tabs,
    Focus::Input,
    Focus::Ok,
    Focus::Cancel,
    Focus::CheckAuto,
    Focus::CheckWrap,
    Focus::Switch,
    Focus::Radio,
    Focus::Slider,
];

fn focus_name(focus: Focus) -> &'static str {
    match focus {
        Focus::Tabs => "标签页 Tabs",
        Focus::Input => "输入框 Input",
        Focus::Ok => "确定 OK",
        Focus::Cancel => "取消 Cancel",
        Focus::CheckAuto => "自动刷新 Auto",
        Focus::CheckWrap => "自动换行 Wrap",
        Focus::Switch => "实时推送 Live",
        Focus::Radio => "单选 Radio",
        Focus::Slider => "滑块 Slider",
    }
}

const RADIO_LABELS: [&str; 3] = ["中文 / Chinese", "English", "日本語 / Japanese"];
const TAB_LABELS: [&str; 3] = ["总览 Overview", "控件 Controls", "关于 About"];

#[derive(Clone, Copy, Default)]
struct Layout {
    tabs: Rect,
    left_box: Rect,
    right_box: Rect,
    left_inner_x: u16,
    input: Rect,
    btn_ok: Rect,
    btn_cancel: Rect,
    btn_disabled: Rect,
    check_auto: Rect,
    check_wrap: Rect,
    switch_live: Rect,
    radio: Rect,
    slider: Rect,
    bar_anim: Rect,
    bar_slider: Rect,
    right_inner_x: u16,
    right_inner_w: u16,
    out_y: u16,
}

impl Layout {
    fn new(w: u16, h: u16) -> Self {
        if w < MIN_W || h < MIN_H {
            return Self::default();
        }
        let tabs = Rect::new(2, 2, w.saturating_sub(4), 1);
        let footer_y = h - 2;
        let content_y = 4;
        let content_h = footer_y.saturating_sub(1 + content_y);
        let content = Rect::new(1, content_y, w.saturating_sub(2), content_h);
        let left_w = ((content.w as u32 * 46 / 100) as u16)
            .max(36)
            .min(content.w.saturating_sub(2));
        let left_box = Rect::new(content.x, content.y, left_w, content.h);
        let right_box = Rect::new(
            content.x + left_w + 1,
            content.y,
            content.w.saturating_sub(left_w + 1),
            content.h,
        );
        let left_inner_x = left_box.x + 2;
        let left_inner_w = left_box.w.saturating_sub(4);
        let right_inner_x = right_box.x + 2;
        let right_inner_w = right_box.w.saturating_sub(4);

        let ly = left_box.y + 1;
        let input_prompt = " 输入 ";
        let prompt_w = text_width(input_prompt);
        let input_y = ly + 1;
        let input = Rect::new(
            left_inner_x + prompt_w,
            input_y,
            left_inner_w.saturating_sub(prompt_w),
            1,
        );
        let check_auto = Rect::new(left_inner_x, ly + 4, left_inner_w, 1);
        let check_wrap = Rect::new(left_inner_x, ly + 5, left_inner_w, 1);
        let switch_live = Rect::new(left_inner_x, ly + 6, left_inner_w, 1);
        let radio = Rect::new(
            left_inner_x,
            ly + 9,
            left_inner_w,
            RADIO_LABELS.len() as u16,
        );

        let ry = right_box.y + 1;
        let btn_w = right_inner_w.saturating_sub(2) / 3;
        let btn_y = ry + 1;
        let btn_ok = Rect::new(right_inner_x, btn_y, btn_w, 1);
        let btn_cancel = Rect::new(right_inner_x + btn_w + 1, btn_y, btn_w, 1);
        let btn_disabled = Rect::new(
            right_inner_x + (btn_w + 1) * 2,
            btn_y,
            right_inner_w.saturating_sub((btn_w + 1) * 2),
            1,
        );
        let slider = Rect::new(right_inner_x, ry + 4, right_inner_w, 1);
        let bar_x = right_inner_x + 6;
        let bar_w = right_inner_w.saturating_sub(6);
        let bar_anim = Rect::new(bar_x, ry + 7, bar_w, 1);
        let bar_slider = Rect::new(bar_x, ry + 8, bar_w, 1);
        let out_y = right_box.bottom().saturating_sub(6);

        Self {
            tabs,
            left_box,
            right_box,
            left_inner_x,
            input,
            btn_ok,
            btn_cancel,
            btn_disabled,
            check_auto,
            check_wrap,
            switch_live,
            radio,
            slider,
            bar_anim,
            bar_slider,
            right_inner_x,
            right_inner_w,
            out_y,
        }
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct WidgetsApp {
    tabs: TabsState,
    input: TextInputState,
    button_ok: ButtonState,
    button_cancel: ButtonState,
    button_disabled: ButtonState,
    check_auto: CheckboxState,
    check_wrap: CheckboxState,
    switch_live: SwitchState,
    radio: RadioGroupState,
    slider: SliderState,
    progress_anim: ProgressState,
    progress_slider: ProgressState,
    focus: Focus,
    clicks: u32,
    last_action: String,
    ticks: u64,
}

impl WidgetsApp {
    fn new() -> Self {
        let mut check_auto = CheckboxState::new();
        check_auto.set_checked(true);
        let mut check_wrap = CheckboxState::new();
        check_wrap.set_checked(true);
        let mut switch_live = SwitchState::new();
        switch_live.set_on(true);
        let mut radio = RadioGroupState::new(RADIO_LABELS.len());
        radio.select(1);
        let mut slider = SliderState::new(0.0, 100.0);
        slider.set_step(5.0);
        slider.set_value(45.0);
        let mut progress_anim = ProgressState::new(100.0);
        progress_anim.set_value(38.0);
        let mut progress_slider = ProgressState::new(100.0);
        progress_slider.set_value(slider.value());
        let mut app = Self {
            tabs: TabsState::new(TAB_LABELS),
            input: TextInputState::new(),
            button_ok: ButtonState::new(),
            button_cancel: ButtonState::new(),
            button_disabled: ButtonState::new(),
            check_auto,
            check_wrap,
            switch_live,
            radio,
            slider,
            progress_anim,
            progress_slider,
            focus: Focus::Input,
            clicks: 0,
            last_action: "就绪 / Ready".into(),
            ticks: 0,
        };
        app.button_disabled.set_enabled(false);
        app.apply_focus();
        app
    }

    fn apply_focus(&mut self) {
        let focus = self.focus;
        self.tabs.set_focused(focus == Focus::Tabs);
        self.button_ok.set_focused(focus == Focus::Ok);
        self.button_cancel.set_focused(focus == Focus::Cancel);
        self.check_auto.set_focused(focus == Focus::CheckAuto);
        self.check_wrap.set_focused(focus == Focus::CheckWrap);
        self.switch_live.set_focused(focus == Focus::Switch);
        self.radio.set_focused(focus == Focus::Radio);
        self.slider.set_focused(focus == Focus::Slider);
    }

    fn set_focus(&mut self, focus: Focus) {
        if self.focus != focus {
            self.focus = focus;
            self.apply_focus();
        }
    }

    fn cycle_focus(&mut self, delta: i32) {
        let idx = FOCUS_ORDER
            .iter()
            .position(|&f| f == self.focus)
            .unwrap_or(0) as i32;
        let n = FOCUS_ORDER.len() as i32;
        let next = (idx + delta).rem_euclid(n) as usize;
        self.set_focus(FOCUS_ORDER[next]);
    }

    fn sync_slider_progress(&mut self) {
        self.progress_slider.set_value(self.slider.value());
    }
}

impl App for WidgetsApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        let layout = Layout::new(ctx.width, ctx.height);
        match event {
            Event::Key(ev) => {
                if !ev.ctrl && !ev.alt && matches!(ev.key, Key::Tab) {
                    self.cycle_focus(if ev.shift { -1 } else { 1 });
                    return;
                }
                if matches!(ev.key, Key::BackTab) {
                    self.cycle_focus(-1);
                    return;
                }
                if !ev.ctrl && !ev.alt && matches!(ev.key, Key::Esc) {
                    ctx.quit();
                    return;
                }
                match self.focus {
                    Focus::Tabs => {
                        if self.tabs.handle_key(ev.key, true) {
                            let tab = self.tabs.tabs()[self.tabs.selected()].clone();
                            self.last_action = format!("标签 / Tab: {tab}");
                        }
                    }
                    Focus::Input => {
                        let before = self.input.text().to_string();
                        if self.input.handle_key(ev, ctx.ticks) && self.input.text() != before {
                            self.last_action = format!("输入 / Input: {}", self.input.text());
                        }
                    }
                    Focus::Ok => {
                        if self.button_ok.handle_key(ev.key) {
                            self.clicks = self.clicks.wrapping_add(1);
                            self.last_action = format!("确定 OK · 点击 #{}", self.clicks);
                        }
                    }
                    Focus::Cancel => {
                        if self.button_cancel.handle_key(ev.key) {
                            self.input.set_text("");
                            self.last_action = "取消 / Cleared".into();
                        }
                    }
                    Focus::CheckAuto => {
                        if self.check_auto.handle_key(ev.key) {
                            self.last_action = format!(
                                "自动刷新 / Auto refresh: {}",
                                if self.check_auto.is_checked() {
                                    "ON"
                                } else {
                                    "OFF"
                                }
                            );
                        }
                    }
                    Focus::CheckWrap => {
                        if self.check_wrap.handle_key(ev.key) {
                            self.last_action = format!(
                                "自动换行 / Wrap: {}",
                                if self.check_wrap.is_checked() {
                                    "ON"
                                } else {
                                    "OFF"
                                }
                            );
                        }
                    }
                    Focus::Switch => {
                        if self.switch_live.handle_key(ev.key) {
                            self.last_action = format!(
                                "实时推送 / Live stream: {}",
                                if self.switch_live.is_on() {
                                    "ON"
                                } else {
                                    "OFF"
                                }
                            );
                        }
                    }
                    Focus::Radio => {
                        if self.radio.handle_key(ev.key) {
                            self.last_action =
                                format!("单选 / Radio: {}", RADIO_LABELS[self.radio.selected()]);
                        }
                    }
                    Focus::Slider => {
                        if self.slider.handle_key(ev.key) {
                            self.sync_slider_progress();
                            self.last_action = format!("滑块 / Slider: {:.0}", self.slider.value());
                        }
                    }
                }
            }
            Event::Composition(text) => {
                self.input.set_composition(text.unwrap_or_default());
                self.input.touch(ctx.ticks);
            }
            Event::Paste(text) => {
                self.input.paste(&text);
                self.input.touch(ctx.ticks);
                self.set_focus(Focus::Input);
                self.last_action = format!("粘贴 / Paste: {text}");
            }
            Event::Mouse(m) => {
                if ctx.width < MIN_W || ctx.height < MIN_H {
                    return;
                }
                let inside = |r: Rect| r.contains(m.x, m.y);
                let down = matches!(m.kind, MouseKind::Down(MouseButton::Left));
                let over_input = inside(layout.input);
                let over_clickable = inside(layout.tabs)
                    || inside(layout.btn_ok)
                    || inside(layout.btn_cancel)
                    || inside(layout.check_auto)
                    || inside(layout.check_wrap)
                    || inside(layout.switch_live)
                    || inside(layout.radio)
                    || inside(layout.slider);
                ctx.set_cursor(if over_input {
                    PointerShape::IBeam
                } else if over_clickable {
                    PointerShape::Hand
                } else {
                    PointerShape::Arrow
                });

                if down && over_input {
                    self.set_focus(Focus::Input);
                }
                if self.tabs.handle_mouse(layout.tabs, m) {
                    let tab = self.tabs.tabs()[self.tabs.selected()].clone();
                    self.last_action = format!("标签 / Tab: {tab}");
                }
                if down && inside(layout.tabs) {
                    self.set_focus(Focus::Tabs);
                }
                if self.button_ok.handle_mouse(layout.btn_ok, m) {
                    self.clicks = self.clicks.wrapping_add(1);
                    self.last_action = format!("确定 OK · 点击 #{}", self.clicks);
                }
                if down && inside(layout.btn_ok) {
                    self.set_focus(Focus::Ok);
                }
                if self.button_cancel.handle_mouse(layout.btn_cancel, m) {
                    self.input.set_text("");
                    self.last_action = "取消 / Cleared".into();
                }
                if down && inside(layout.btn_cancel) {
                    self.set_focus(Focus::Cancel);
                }
                self.button_disabled.handle_mouse(layout.btn_disabled, m);
                if self.check_auto.handle_mouse(layout.check_auto, m) {
                    self.last_action = format!(
                        "自动刷新 / Auto refresh: {}",
                        if self.check_auto.is_checked() {
                            "ON"
                        } else {
                            "OFF"
                        }
                    );
                }
                if down && inside(layout.check_auto) {
                    self.set_focus(Focus::CheckAuto);
                }
                if self.check_wrap.handle_mouse(layout.check_wrap, m) {
                    self.last_action = format!(
                        "自动换行 / Wrap: {}",
                        if self.check_wrap.is_checked() {
                            "ON"
                        } else {
                            "OFF"
                        }
                    );
                }
                if down && inside(layout.check_wrap) {
                    self.set_focus(Focus::CheckWrap);
                }
                if self.switch_live.handle_mouse(layout.switch_live, m) {
                    self.last_action = format!(
                        "实时推送 / Live stream: {}",
                        if self.switch_live.is_on() {
                            "ON"
                        } else {
                            "OFF"
                        }
                    );
                }
                if down && inside(layout.switch_live) {
                    self.set_focus(Focus::Switch);
                }
                if self.radio.handle_mouse(layout.radio, m) {
                    self.last_action =
                        format!("单选 / Radio: {}", RADIO_LABELS[self.radio.selected()]);
                }
                if down && inside(layout.radio) {
                    self.set_focus(Focus::Radio);
                }
                let slider_changed = self.slider.handle_mouse(layout.slider, m);
                if down && inside(layout.slider) {
                    self.set_focus(Focus::Slider);
                }
                if slider_changed {
                    self.sync_slider_progress();
                    self.last_action = format!("滑块 / Slider: {:.0}", self.slider.value());
                }
            }
            Event::Tick => {
                self.ticks = ctx.ticks;
                self.progress_anim.set_value((ctx.ticks % 100) as f64);
            }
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

fn control_styles() -> (ControlStyle, ControlStyle, ControlStyle) {
    let button = ControlStyle::new(Style::new().fg(BRIGHT).bg(BTN_BG).bold())
        .hover(Style::new().fg(BRIGHT).bg(BTN_HOVER).bold())
        .active(Style::new().fg(HEADER_BG).bg(CYAN).bold())
        .focused(Style::new().fg(HEADER_BG).bg(CYAN).bold().underline())
        .disabled(Style::new().fg(DIM).bg(PANEL).dim());
    let form = ControlStyle::new(Style::new().fg(TEXT).bold())
        .hover(Style::new().fg(BRIGHT).bg(SELECT_BG).bold())
        .active(Style::new().fg(HEADER_BG).bg(AMBER).bold())
        .focused(Style::new().fg(BRIGHT).bg(SELECT_BG).bold().underline())
        .disabled(Style::new().fg(DIM).dim());
    let tab = ControlStyle::new(Style::new().fg(MUTED).bold())
        .hover(Style::new().fg(BRIGHT).bg(PANEL_ALT).bold())
        .active(Style::new().fg(HEADER_BG).bg(CYAN).bold())
        .focused(Style::new().fg(HEADER_BG).bg(CYAN).bold().underline())
        .disabled(Style::new().fg(DIM).dim());
    (button, form, tab)
}

fn section_title(view: &mut View<'_>, x: u16, y: u16, zh: &str, en: &str) {
    view.print_spans(
        x,
        y,
        &[
            ("▌ ", st(CYAN).bold()),
            (zh, st(AMBER).bold()),
            (" / ", st(DIM)),
            (en, st(DIM)),
        ],
    );
}

fn draw_ui(app: &mut WidgetsApp, view: &mut View<'_>) {
    let w = view.width();
    let h = view.height();
    view.fill_gradient_v(view.rect(), BG_TOP, BG_BOTTOM);
    if w < MIN_W || h < MIN_H {
        if h > 0 {
            view.fill_bg(view.rect(), BG_TOP);
        }
        if w >= 24 && h >= 3 {
            view.print_aligned(
                0,
                h / 2 - 1,
                w,
                "窗口过小 / Window too small",
                Align::Center,
                st(AMBER).bold(),
            );
            let hint = format!("至少 {MIN_W}×{MIN_H} 格 / Need at least {MIN_W}×{MIN_H} cells");
            if w >= 44 {
                view.print_aligned(0, h / 2, w, &hint, Align::Center, st(MUTED));
            }
        }
        return;
    }

    let layout = Layout::new(w, h);
    let (button_style, form_style, tab_style) = control_styles();

    // Header.
    view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER_BG));
    view.print_spans(
        0,
        0,
        &[
            (" 控件画廊 ", Style::new().fg(HEADER_FG).bold()),
            ("/ ", st(HEADER_MUTED)),
            ("CONTROLS GALLERY ", Style::new().fg(HEADER_FG).bold()),
            ("· CELL GRID", st(HEADER_MUTED)),
        ],
    );
    let right_tag = "按钮 · 复选框 · 单选 · 滑块 · 进度 · 标签页";
    let tw = text_width(right_tag);
    if w > tw + 40 {
        view.print(w - tw - 1, 0, right_tag, st(HEADER_MUTED));
    }

    // Tabs.
    app.tabs.render(view, layout.tabs, &tab_style);

    // Panels.
    for panel in [layout.left_box, layout.right_box] {
        view.fill_bg(panel, PANEL);
        view.outline(panel, Line::thin(BORDER));
    }

    // ---- Left panel: input + toggles + radio --------------------------------
    let lx = layout.left_inner_x;
    let ly = layout.left_box.y + 1;
    section_title(view, lx, ly, "文本输入", "TEXT INPUT");
    let prompt_style = if app.focus == Focus::Input {
        st(CYAN).bold()
    } else {
        st(MUTED).bold()
    };
    view.print(lx, ly + 1, " 输入 ", prompt_style);
    let cursor_style = if app.focus == Focus::Input {
        Style::new().fg(INPUT_BG).bg(CYAN).bold()
    } else {
        Style::new().fg(BG_TOP).bg(MUTED).bold()
    };
    let input_opts = TextInputOptions::default()
        .styles(
            st(TEXT).bold(),
            Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
            st(DIM),
            cursor_style,
        )
        .placeholder("输入文字 / Type here…")
        .cursor_shape(canvat::CursorShape::Block)
        .blink_half_period(5)
        .background(Style::new().bg(INPUT_BG));
    app.input.render(view, layout.input, app.ticks, &input_opts);

    section_title(view, lx, ly + 3, "选项", "TOGGLES");
    app.check_auto.render(
        view,
        layout.check_auto,
        "自动刷新 / Auto refresh",
        &form_style,
    );
    app.check_wrap
        .render(view, layout.check_wrap, "自动换行 / Word wrap", &form_style);
    app.switch_live.render(
        view,
        layout.switch_live,
        "实时推送 / Live stream",
        &form_style,
    );

    section_title(view, lx, ly + 8, "单选", "RADIO");
    app.radio
        .render(view, layout.radio, &RADIO_LABELS, &form_style);

    // ---- Right panel: buttons + slider + progress + output ------------------
    let rx = layout.right_inner_x;
    let rw = layout.right_inner_w;
    let ry = layout.right_box.y + 1;
    section_title(view, rx, ry, "按钮", "BUTTONS");
    app.button_ok
        .render(view, layout.btn_ok, "确定 OK", &button_style);
    app.button_cancel
        .render(view, layout.btn_cancel, "取消 Cancel", &button_style);
    app.button_disabled
        .render(view, layout.btn_disabled, "禁用 Lock", &button_style);

    view.print_spans(
        rx,
        ry + 3,
        &[
            (" 音量 / Volume: ", st(MUTED)),
            (&format!("{:.0}", app.slider.value()), st(CYAN).bold()),
        ],
    );
    app.slider.render(view, layout.slider, &form_style);

    section_title(view, rx, ry + 6, "进度", "PROGRESS");
    view.print(rx, ry + 7, " 动画 ", st(MUTED));
    let progress_opts = ProgressOptions::default()
        .styles(
            Style::new().fg(CYAN).bg(PANEL).bold(),
            Style::new().fg(BORDER).bg(PANEL),
            Style::new().fg(BRIGHT).bg(PANEL).bold(),
        )
        .chars('█', '░');
    app.progress_anim
        .render(view, layout.bar_anim, &progress_opts);
    view.print(rx, ry + 8, " 滑块 ", st(VIOLET));
    app.progress_slider
        .render(view, layout.bar_slider, &progress_opts);

    // Output / status inside the right panel.
    let oy = layout.out_y;
    section_title(view, rx, oy, "输出", "OUTPUT");
    let tab_name = app
        .tabs
        .tabs()
        .get(app.tabs.selected())
        .map(String::as_str)
        .unwrap_or("-");
    view.print_clipped(rx, oy + 1, rw, &format!("标签 Tab: {tab_name}"), st(TEXT));
    view.print_clipped(
        rx,
        oy + 2,
        rw,
        &format!(
            "点击 Clicks: {} · 滑块 {:.0}",
            app.clicks,
            app.slider.value()
        ),
        st(MUTED),
    );
    view.print_clipped(rx, oy + 3, rw, &app.last_action, st(CYAN).bold());
    view.print_clipped(
        rx,
        oy + 4,
        rw,
        &format!("焦点 Focus: {}", focus_name(app.focus)),
        st(DIM),
    );

    // Footer help + status rows.
    let footer_y = h - 2;
    view.fill_char(
        Rect::new(0, footer_y, w, 1),
        ' ',
        Style::new().bg(FOOTER_BG),
    );
    view.print_spans(
        1,
        footer_y,
        &[
            ("Tab", st(AMBER).bold()),
            (" 切换焦点  ", st(MUTED)),
            ("Enter/Space", st(AMBER).bold()),
            (" 激活  ", st(MUTED)),
            ("方向键", st(AMBER).bold()),
            (" 调整  ", st(MUTED)),
            ("鼠标", st(AMBER).bold()),
            (" 点击/悬停  ", st(MUTED)),
            ("Esc", st(AMBER).bold()),
            (" 退出", st(MUTED)),
        ],
    );
    let status_y = h - 1;
    view.fill_char(
        Rect::new(0, status_y, w, 1),
        ' ',
        Style::new().bg(STATUS_BG),
    );
    view.print_spans(
        1,
        status_y,
        &[
            ("● ", st(GREEN)),
            ("就绪 READY", st(TEXT).bold()),
            ("   控件 WIDGETS ", st(DIM)),
            ("canvat alpha", st(CYAN)),
        ],
    );
    let grid = format!("{w}×{h} 格 / cells");
    let gw = text_width(&grid);
    if w > gw + 44 {
        view.print(w - gw - 1, status_y, &grid, st(DIM));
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
    println!("canvat 控件画廊演示 / Widget gallery demo");
    println!("usage: cargo run --example widgets -- [--window | --terminal | --dump] [--size=WxH]");
    println!("  --window      run in a native Win32 Direct2D window (default when available)");
    println!("  --terminal    run in the terminal (TUI)");
    println!("  --dump        render one frame as plain text and exit");
    println!("  --size=WxH    startup grid size for --window / --dump (default 100x30)");
    println!("  -h, --help    show this help");
    println!(
        "controls: Tab/Shift+Tab focus, Enter/Space activate, arrows adjust, mouse click/drag, Esc quit"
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
    let mut size = (100u16, 30u16);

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
                let app = WidgetsApp::new();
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
                let app = WidgetsApp::new();
                let cfg =
                    canvat::WindowConfig::new("canvat — 控件画廊 / Widget Gallery", size.0, size.1)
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
    let w = w.max(MIN_W);
    let h = h.max(MIN_H);
    let mut app = WidgetsApp::new();
    app.ticks = 2;
    let mut buf = Buffer::new(w, h);
    buf.set_vector_glyphs(false);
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
