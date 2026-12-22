#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! P1 acceptance demo for canvat: resizable split panes, hover-delayed
//! tooltips over overlay layers, 2D scrolling with `Shift+wheel`, form and
//! numeric fields with validation, virtualized table double-click and a
//! lightweight confirm dialog.
//!
//! Run:
//!   cargo run --example p1
//!   cargo run --example p1 -- --size=120x34
//!   cargo run --example p1 -- --dump
//!   cargo run --example p1 -- --terminal
//!
//! Controls: drag panel dividers (double-click resets, Ctrl+1/2/3 collapse,
//! Ctrl+0 resets all), Tab/Shift+Tab focus fields, type in fields, Up/Down
//! steps numeric values, Enter applies (opens ConfirmDialog), hover table
//! cells/`?` for delayed tooltips, wheel/Shift+wheel or scrollbar drag in the
//! event log, double-click a table row to activate it.

use std::time::Duration;

use canvat::{
    Align, App, Backdrop, Buffer, ButtonState, Cell, Color, ConfirmDialog, Context, ControlStyle,
    DialogOutcome, DialogStyle, Event, FieldStyle, Key, KeyEvent, LayerId, LayerStack, Line,
    ListState, MouseButton, MouseEvent, MouseKind, NumericFieldState, OverlayLayer, OverlayPolicy,
    OverlayRoute, OverlaySpec, PointerShape, Rect, ScrollAreaState, SplitEvent, SplitLayout,
    SplitState, SplitStyle, Style, TableColumn, TableEvent, TableHit, TableState, TableStyle,
    TextFieldState, TooltipState, TooltipStyle, View,
};

const BG_TOP: Color = Color::hex(0x0A0F18);
const BG_BOTTOM: Color = Color::hex(0x121B2B);
const HEADER_BG: Color = Color::hex(0x15324E);
const PANEL: Color = Color::hex(0x0D1624);
const PANEL_ALT: Color = Color::hex(0x121E30);
const TABLE_BG: Color = Color::hex(0x0B1524);
const DIALOG_BG: Color = Color::hex(0x101C2E);
const INPUT_BG: Color = Color::hex(0x09111D);
const SELECT_BG: Color = Color::hex(0x1A3554);
const BTN_BG: Color = Color::hex(0x173A5C);
const BTN_HOVER: Color = Color::hex(0x23557F);
const FOOTER_BG: Color = Color::hex(0x070C14);
const STATUS_BG: Color = Color::hex(0x05090F);
const BORDER: Color = Color::hex(0x2C4664);
const TEXT: Color = Color::hex(0xE8EEF7);
const BRIGHT: Color = Color::hex(0xFFFFFF);
const MUTED: Color = Color::hex(0x97ADC7);
const DIM: Color = Color::hex(0x63778F);
const AMBER: Color = Color::hex(0xFFC857);
const CYAN: Color = Color::hex(0x5AD2FF);
const GREEN: Color = Color::hex(0x4EDD96);
const RED: Color = Color::hex(0xFF6B6B);
const ERROR_BG: Color = Color::hex(0x3A161C);

const DEFAULT_W: u16 = 120;
const DEFAULT_H: u16 = 34;
const MIN_W: u16 = 96;
const MIN_H: u16 = 28;

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Pages,
    FrameName,
    Cycle,
    Voltage,
    Apply,
}

const FOCUS_ORDER: [Focus; 5] = [
    Focus::Pages,
    Focus::FrameName,
    Focus::Cycle,
    Focus::Voltage,
    Focus::Apply,
];

struct Row {
    name: String,
    cycle: f64,
    voltage: f64,
    sender: String,
    receivers: String,
    note: String,
}

fn generate_rows() -> Vec<Row> {
    (0..600)
        .map(|i| Row {
            name: format!("Frame_{:04}", i + 1),
            cycle: 10.0 + (i % 9) as f64 * 2.5,
            voltage: 1.0 + (i % 8) as f64 * 0.25,
            sender: format!("ECU_{:03}", (i % 24) + 1),
            receivers: format!("ECU_{:03}, ECU_{:03}", ((i * 7) % 24) + 1, ((i * 11 + 3) % 24) + 1),
            note: format!(
                "Signal group {} with a longer descriptive note used to demonstrate tooltip wrapping",
                i + 1
            ),
        })
        .collect()
}

fn generate_log() -> Vec<String> {
    (0..60)
        .map(|i| {
            let mut line = format!(
                "[{:02}] event=frame_updated row={:04} cycle={:>5} voltage={:>4} sender=ECU_{:03} receivers=ECU_{:03},ECU_{:03} note=long diagnostic event line for 2D scrolling",
                i,
                i * 7 + 1,
                10 + (i % 9) * 5,
                i % 5,
                (i % 24) + 1,
                ((i * 7) % 24) + 1,
                ((i * 11 + 3) % 24) + 1
            );
            if line.len() < 180 {
                line.push_str(&" ".repeat(180 - line.len()));
            }
            line.truncate(180);
            line
        })
        .collect()
}

struct Splits {
    left: SplitState,
    right: SplitState,
    bottom: SplitState,
}

impl Splits {
    fn new() -> Self {
        Self {
            left: SplitState::horizontal(22)
                .min_size(12)
                .max_size(36)
                .min_other(34),
            right: SplitState::horizontal_end(30)
                .min_size(18)
                .max_size(42)
                .min_other(28),
            bottom: SplitState::vertical_end(8)
                .min_size(4)
                .max_size(14)
                .min_other(8),
        }
    }
}

struct Geometry {
    bounds: Rect,
    body: Rect,
    left_layout: SplitLayout,
    right_layout: SplitLayout,
    bottom_layout: SplitLayout,
    right_handle_area: Rect,
    bottom_handle_area: Rect,
    left_panel: Rect,
    table_panel: Rect,
    report_panel: Rect,
    right_panel: Rect,
    pages: Rect,
    help_marker: Rect,
    table_area: Rect,
    report_log: Rect,
    frame_name_area: Rect,
    cycle_area: Rect,
    voltage_area: Rect,
    apply_button: Rect,
}

impl Geometry {
    fn new(w: u16, h: u16, splits: &Splits) -> Self {
        let bounds = Rect::new(0, 0, w, h);
        let footer_y = h.saturating_sub(2);
        let body = Rect::new(1, 2, w.saturating_sub(2), footer_y.saturating_sub(2));
        let left_layout = splits.left.layout(body);
        let right_handle_area = left_layout.second;
        let right_layout = splits.right.layout(right_handle_area);
        let bottom_handle_area = right_layout.first;
        let bottom_layout = splits.bottom.layout(bottom_handle_area);

        let left_panel = left_layout.first;
        let table_panel = bottom_layout.first;
        let report_panel = bottom_layout.second;
        let right_panel = right_layout.second;

        let pages = Rect::new(
            left_panel.x.saturating_add(1),
            left_panel.y.saturating_add(2),
            left_panel.w.saturating_sub(2),
            left_panel.h.saturating_sub(3),
        );
        let table_area = Rect::new(
            table_panel.x.saturating_add(1),
            table_panel.y.saturating_add(1),
            table_panel.w.saturating_sub(2),
            table_panel.h.saturating_sub(2),
        );
        let report_log = Rect::new(
            report_panel.x.saturating_add(1),
            report_panel.y.saturating_add(2),
            report_panel.w.saturating_sub(2),
            report_panel.h.saturating_sub(3),
        );

        let inner_x = right_panel.x.saturating_add(1);
        let inner_w = right_panel.w.saturating_sub(2);
        let frame_name_area = Rect::new(inner_x, right_panel.y.saturating_add(3), inner_w, 3);
        let cycle_area = Rect::new(inner_x, right_panel.y.saturating_add(6), inner_w, 3);
        let voltage_area = Rect::new(inner_x, right_panel.y.saturating_add(9), inner_w, 3);
        let apply_w = inner_w.min(18);
        let apply_button = Rect::new(
            inner_x + inner_w.saturating_sub(apply_w) / 2,
            right_panel.y.saturating_add(13),
            apply_w,
            1,
        );
        let help_marker = Rect::new(
            right_panel.right().saturating_sub(3),
            right_panel.y.saturating_add(1),
            1,
            1,
        );

        Self {
            bounds,
            body,
            left_layout,
            right_layout,
            bottom_layout,
            right_handle_area,
            bottom_handle_area,
            left_panel,
            table_panel,
            report_panel,
            right_panel,
            pages,
            help_marker,
            table_area,
            report_log,
            frame_name_area,
            cycle_area,
            voltage_area,
            apply_button,
        }
    }
}

struct P1App {
    splits: Splits,
    pages: ListState,
    rows: Vec<Row>,
    table: TableState,
    frame_name: TextFieldState,
    cycle: NumericFieldState,
    voltage: NumericFieldState,
    apply_button: ButtonState,
    log_scroll: ScrollAreaState,
    log_lines: Vec<String>,
    tooltip: TooltipState,
    dialog: Option<ConfirmDialog>,
    dialog_layer: Option<LayerId>,
    layers: LayerStack<()>,
    focus: Focus,
    status: String,
    ticks: u64,
}

impl P1App {
    fn new() -> Self {
        let columns = vec![
            TableColumn::new(" # ", 6).right(),
            TableColumn::new(" Frame ", 16),
            TableColumn::new(" Cycle ms ", 10).right(),
            TableColumn::new(" Voltage ", 9).right(),
            TableColumn::new(" Sender ", 10),
            TableColumn::new(" Receivers ", 22),
            TableColumn::new(" Note ", 48),
        ];
        let mut table = TableState::new(columns);
        table.set_fixed_columns(1);
        table.set_row_count(600);
        table.set_show_header(true);

        let mut pages = ListState::new(
            [
                "总览 Overview",
                "帧 Frames",
                "信号 Signals",
                "PDU",
                "ECU",
                "网关 Gateways",
                "诊断 Diagnostics",
            ]
            .len(),
        );
        pages.set_viewport(8);
        pages.select(1);

        let mut voltage = NumericFieldState::new()
            .range(0.0, 5.0)
            .step(0.1)
            .label("电压 / Voltage V")
            .help("0–5 V, step 0.1");
        voltage.set_text("7.5");

        let frame_name = TextFieldState::new()
            .label("帧名称 / Frame name")
            .placeholder("type a name…")
            .help("Shown in the table header");
        let mut frame_name = frame_name;
        frame_name.set_text("EngineStatus");

        let cycle = NumericFieldState::with_value(20.0)
            .range(1.0, 100.0)
            .step(0.5)
            .allow_empty(false)
            .label("周期 / Cycle ms")
            .help("1–100, step 0.5");

        let mut app = Self {
            splits: Splits::new(),
            pages,
            rows: generate_rows(),
            table,
            frame_name,
            cycle,
            voltage,
            apply_button: ButtonState::new(),
            log_scroll: ScrollAreaState::with_content(180, 60),
            log_lines: generate_log(),
            tooltip: TooltipState::new()
                .delay_ticks(4)
                .max_width(44)
                .max_lines(4)
                .gap(1),
            dialog: None,
            dialog_layer: None,
            layers: LayerStack::new(),
            focus: Focus::FrameName,
            status: "就绪 / Ready — hover a table cell or `?` for tooltip".into(),
            ticks: 0,
        };
        app.apply_focus();
        app
    }

    fn apply_focus(&mut self) {
        self.frame_name.set_focused(self.focus == Focus::FrameName);
        self.cycle.set_focused(self.focus == Focus::Cycle);
        self.voltage.set_focused(self.focus == Focus::Voltage);
        self.apply_button.set_focused(self.focus == Focus::Apply);
    }

    fn cycle_focus(&mut self, reverse: bool) {
        let idx = FOCUS_ORDER
            .iter()
            .position(|&f| f == self.focus)
            .unwrap_or(0) as i32;
        let n = FOCUS_ORDER.len() as i32;
        let next = (idx + if reverse { -1 } else { 1 }).rem_euclid(n) as usize;
        self.focus = FOCUS_ORDER[next];
        self.apply_focus();
    }

    fn geometry(&self, w: u16, h: u16) -> Geometry {
        Geometry::new(w, h, &self.splits)
    }

    fn cell_text(&self, row: usize, col: usize) -> String {
        let Some(data) = self.rows.get(row) else {
            return String::new();
        };
        match col {
            0 => format!("{:04}", row + 1),
            1 => data.name.clone(),
            2 => data.cycle.to_string(),
            3 => data.voltage.to_string(),
            4 => data.sender.clone(),
            5 => data.receivers.clone(),
            6 => data.note.clone(),
            _ => String::new(),
        }
    }

    fn column_title(&self, col: usize) -> &str {
        self.table
            .columns()
            .get(col)
            .map(|c| c.title.trim())
            .unwrap_or("")
    }

    fn open_confirm(&mut self, bounds: Rect) {
        if self.dialog_layer.is_some() {
            return;
        }
        let dialog = ConfirmDialog::new(
            "应用更改 / Apply changes",
            "将更新当前帧并重新生成报告。\nUpdate the selected frame and regenerate the report?",
        )
        .buttons(["应用 Apply", "放弃 Discard", "取消 Cancel"])
        .danger(1)
        .max_width(56);
        let (w, h) = dialog.size(bounds);
        let id = self.layers.open(
            bounds,
            OverlaySpec::modal((w, h)).policy(
                OverlayPolicy::modal()
                    .close_on_outside(true)
                    .backdrop(Backdrop::Opaque(Style::new().bg(BG_TOP))),
            ),
            None,
        );
        self.dialog = Some(dialog);
        self.dialog_layer = Some(id);
        self.tooltip.clear();
    }

    fn close_layer(&mut self, id: LayerId) {
        if let Some(closed) = self.layers.close(id) {
            self.handle_closed(closed);
        }
    }

    fn handle_closed(&mut self, closed: canvat::ClosedLayer<()>) {
        if self.dialog_layer == Some(closed.layer) {
            self.dialog_layer = None;
            self.dialog = None;
            self.status = "取消 / Cancelled".into();
        }
        if self.tooltip.layer() == Some(closed.layer) {
            self.tooltip.clear();
        }
    }

    fn handle_dialog_outcome(&mut self, id: LayerId, outcome: DialogOutcome) {
        match outcome {
            DialogOutcome::Changed | DialogOutcome::Ignored => {}
            DialogOutcome::Dismissed => self.close_layer(id),
            DialogOutcome::Selected(index) => {
                let label = self
                    .dialog
                    .as_ref()
                    .and_then(|d| d.button_labels().get(index).cloned())
                    .unwrap_or_else(|| format!("Button {index}"));
                self.close_layer(id);
                match index {
                    0 => {
                        let cycle = self.cycle.value();
                        let voltage = self.voltage.value();
                        self.status = format!(
                            "已应用 / Applied `{}` · cycle={:?} voltage={:?}",
                            self.frame_name.text(),
                            cycle,
                            voltage
                        );
                    }
                    1 => {
                        self.voltage.set_text("3.3");
                        self.status = "已放弃更改 / Discarded — voltage reset to 3.3".into();
                    }
                    _ => self.status = format!("未应用 / Dismissed via {label}"),
                }
            }
        }
    }

    fn on_table_event(&mut self, ev: TableEvent) {
        match ev {
            TableEvent::SelectCell { row, col } => {
                self.status = format!(
                    "选中 / Selected row {} · {}",
                    row + 1,
                    self.column_title(col)
                );
            }
            TableEvent::ActivateCell { row, col } => {
                self.focus = Focus::FrameName;
                self.apply_focus();
                self.status = format!(
                    "双击激活 / Activated row {} · {}",
                    row + 1,
                    self.column_title(col)
                );
            }
            TableEvent::ContextMenu { row, .. } => {
                self.status = format!("右键菜单 / Context menu on row {}", row + 1);
            }
            TableEvent::HeaderClick { col } => {
                self.status = format!("表头点击 / Header {}", self.column_title(col));
            }
            TableEvent::SortChanged { col, ascending } => {
                self.status = format!(
                    "排序 / Sorted {} {}",
                    self.column_title(col),
                    if ascending { "ASC" } else { "DESC" }
                );
            }
            TableEvent::SortCleared { col } => {
                self.status = format!("取消排序 / Sort cleared {}", self.column_title(col));
            }
            TableEvent::ColumnResized { col, width } => {
                self.status = format!("列宽 / {} = {width}", self.column_title(col));
            }
            TableEvent::Scrolled => {
                self.status = "表格滚动 / Table scrolled".into();
            }
            TableEvent::Cancel => {
                self.focus = Focus::Pages;
                self.apply_focus();
            }
        }
    }

    fn handle_layout_mouse(&mut self, m: MouseEvent, ctx: &mut Context) -> bool {
        let geo = self.geometry(ctx.width, ctx.height);
        let on_left =
            !geo.left_layout.divider.is_empty() && geo.left_layout.divider.contains(m.x, m.y);
        let on_right =
            !geo.right_layout.divider.is_empty() && geo.right_layout.divider.contains(m.x, m.y);
        let on_bottom =
            !geo.bottom_layout.divider.is_empty() && geo.bottom_layout.divider.contains(m.x, m.y);
        let dragging = self.splits.left.is_dragging()
            || self.splits.right.is_dragging()
            || self.splits.bottom.is_dragging();
        if !(on_left || on_right || on_bottom || dragging) {
            return false;
        }
        if on_left || on_right || self.splits.left.is_dragging() || self.splits.right.is_dragging()
        {
            ctx.set_cursor(PointerShape::ResizeHorizontal);
        } else {
            ctx.set_cursor(PointerShape::ResizeVertical);
        }
        let mut events = Vec::new();
        if let Some(ev) = self.splits.left.handle_mouse(geo.body, m) {
            events.push(ev);
        }
        if let Some(ev) = self.splits.right.handle_mouse(geo.right_handle_area, m) {
            events.push(ev);
        }
        if let Some(ev) = self.splits.bottom.handle_mouse(geo.bottom_handle_area, m) {
            events.push(ev);
        }
        if let Some(last) = events.last().copied() {
            self.status = match last {
                SplitEvent::Resized => format!(
                    "分栏调整 / Split resized: left {} right {} report {}",
                    self.splits.left.size(),
                    self.splits.right.size(),
                    self.splits.bottom.size()
                ),
                SplitEvent::Reset => "双击重置分栏 / Divider reset".into(),
                SplitEvent::Collapsed(collapsed) => {
                    format!("分栏折叠 / Collapsed = {collapsed}")
                }
            };
        }
        self.tooltip.clear();
        true
    }

    fn handle_base_mouse(&mut self, m: MouseEvent, ctx: &mut Context) {
        let geo = self.geometry(ctx.width, ctx.height);
        // Active scrollbar drags keep receiving events while the window holds
        // mouse capture, even when the pointer leaves the widget area.
        if self.table.is_dragging() {
            if let Some(ev) = self.table.handle_mouse(geo.table_area, m) {
                self.on_table_event(ev);
            }
            let layout = self.table.layout(geo.table_area);
            ctx.set_cursor(self.table.pointer_shape_at(&layout, m.x, m.y));
            return;
        }
        if self.log_scroll.is_dragging() {
            if self.log_scroll.handle_mouse(geo.report_log, m) {
                self.status = format!(
                    "二维滚动 / 2D scroll ({}, {}) · Shift+wheel = horizontal",
                    self.log_scroll.offset_x(),
                    self.log_scroll.offset_y()
                );
            }
            return;
        }
        if self.handle_layout_mouse(m, ctx) {
            return;
        }
        let over_field = self.frame_name.hit(geo.frame_name_area, m.x, m.y)
            || self.cycle.hit(geo.cycle_area, m.x, m.y)
            || self.voltage.hit(geo.voltage_area, m.x, m.y);
        let over_button = geo.apply_button.contains(m.x, m.y);
        let over_help = geo.help_marker.contains(m.x, m.y);
        let over_table_resize = geo.table_area.contains(m.x, m.y) && {
            let layout = self.table.layout(geo.table_area);
            matches!(
                self.table.pointer_shape_at(&layout, m.x, m.y),
                PointerShape::ResizeHorizontal
            )
        };
        ctx.set_cursor(if over_field {
            PointerShape::IBeam
        } else if over_table_resize {
            PointerShape::ResizeHorizontal
        } else if over_button || over_help {
            PointerShape::Hand
        } else {
            PointerShape::Arrow
        });

        let clicked_apply = self.apply_button.handle_mouse(geo.apply_button, m);
        if !matches!(m.kind, MouseKind::Move) {
            self.tooltip.clear();
        }
        if matches!(m.kind, MouseKind::Down(MouseButton::Left)) {
            if self.frame_name.hit(geo.frame_name_area, m.x, m.y) {
                self.focus = Focus::FrameName;
                self.frame_name.input_mut().touch(ctx.ticks);
                self.apply_focus();
            } else if self.cycle.hit(geo.cycle_area, m.x, m.y) {
                self.focus = Focus::Cycle;
                self.cycle.field_mut().input_mut().touch(ctx.ticks);
                self.apply_focus();
            } else if self.voltage.hit(geo.voltage_area, m.x, m.y) {
                self.focus = Focus::Voltage;
                self.voltage.field_mut().input_mut().touch(ctx.ticks);
                self.apply_focus();
            } else if geo.apply_button.contains(m.x, m.y) {
                self.focus = Focus::Apply;
                self.apply_focus();
            }
        }
        if clicked_apply {
            let bounds = Rect::new(0, 0, ctx.width, ctx.height);
            self.open_confirm(bounds);
            return;
        }

        if matches!(m.kind, MouseKind::Move) {
            let mut hover: Option<(u64, Rect, String)> = None;
            if geo.table_area.contains(m.x, m.y) {
                let layout = self.table.layout(geo.table_area);
                if let Some(TableHit::Cell { row, col }) = self.table.hit(&layout, m.x, m.y)
                    && let Some(rect) = self.table.cell_rect(&layout, row, col)
                {
                    let text = format!(
                        "Row {} · {}\n{}",
                        row + 1,
                        self.column_title(col),
                        self.cell_text(row, col)
                    );
                    let target = ((row as u64) << 16) | col as u64 | 1;
                    hover = Some((target, rect, text));
                }
            } else if geo.help_marker.contains(m.x, m.y) {
                hover = Some((
                    u64::MAX,
                    geo.help_marker,
                    "Numeric fields filter input characters, validate min/max/step live, and show an error row when invalid.\nNumericFieldState/TextFieldState also support disabled and focused styles.".into(),
                ));
            }
            match hover {
                Some((target, anchor, text)) => {
                    self.tooltip.hover(target, anchor, text, ctx.ticks);
                }
                None => {
                    self.tooltip.clear();
                }
            }
            return;
        }

        if matches!(m.kind, MouseKind::Down(MouseButton::Left)) && geo.pages.contains(m.x, m.y) {
            self.pages.set_viewport(geo.pages.h);
            if let Some(index) = self.pages.hit(geo.pages, m.x, m.y) {
                self.pages.select(index);
                self.focus = Focus::Pages;
                self.apply_focus();
                self.status = format!("页面 / Page: {}", self.pages.selected() + 1);
                return;
            }
        }
        if geo.table_area.contains(m.x, m.y) {
            if let Some(ev) = self.table.handle_mouse(geo.table_area, m) {
                self.on_table_event(ev);
            }
            if matches!(
                m.kind,
                MouseKind::Down(_)
                    | MouseKind::Up(_)
                    | MouseKind::ScrollUp
                    | MouseKind::ScrollDown
                    | MouseKind::ScrollLeft
                    | MouseKind::ScrollRight
            ) {
                return;
            }
        }
        if geo.report_log.contains(m.x, m.y) && self.log_scroll.handle_mouse(geo.report_log, m) {
            self.status = format!(
                "二维滚动 / 2D scroll ({}, {}) · Shift+wheel = horizontal",
                self.log_scroll.offset_x(),
                self.log_scroll.offset_y()
            );
        }
    }

    fn handle_base_key(&mut self, ev: KeyEvent, ctx: &mut Context) {
        if ev.ctrl && !ev.alt {
            match ev.key {
                Key::Char('1') => {
                    let collapsed = self.splits.left.toggle_collapsed();
                    self.status = format!("左栏折叠 / Left collapsed = {collapsed}");
                    return;
                }
                Key::Char('2') => {
                    let collapsed = self.splits.right.toggle_collapsed();
                    self.status = format!("右栏折叠 / Right collapsed = {collapsed}");
                    return;
                }
                Key::Char('3') => {
                    let collapsed = self.splits.bottom.toggle_collapsed();
                    self.status = format!("底部折叠 / Bottom collapsed = {collapsed}");
                    return;
                }
                Key::Char('0') => {
                    self.splits.left.reset();
                    self.splits.right.reset();
                    self.splits.bottom.reset();
                    self.status = "分栏重置 / Splits reset".into();
                    return;
                }
                _ => {}
            }
        }
        if !ev.ctrl && !ev.alt && matches!(ev.key, Key::Tab) {
            self.cycle_focus(ev.shift);
            return;
        }
        if matches!(ev.key, Key::BackTab) {
            self.cycle_focus(true);
            return;
        }
        if !ev.ctrl && !ev.alt && matches!(ev.key, Key::Esc) {
            ctx.quit();
            return;
        }
        self.tooltip.clear();
        match self.focus {
            Focus::Pages => {
                if self.pages.handle_key(ev.key, false) {
                    self.status = format!("页面 / Page: {}", self.pages.selected() + 1);
                }
            }
            Focus::FrameName => {
                if self.frame_name.handle_key(ev, ctx.ticks) {
                    self.status = format!("帧名称 / Frame name: {}", self.frame_name.text());
                }
            }
            Focus::Cycle => {
                if self.cycle.handle_key(ev, ctx.ticks) {
                    self.status = format!(
                        "周期 / Cycle: {}",
                        self.cycle
                            .value()
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| format!(
                                "invalid ({})",
                                self.cycle
                                    .error()
                                    .map(|e| e.to_string())
                                    .unwrap_or_default()
                            ))
                    );
                }
            }
            Focus::Voltage => {
                if self.voltage.handle_key(ev, ctx.ticks) {
                    self.status = format!(
                        "电压 / Voltage: {}",
                        self.voltage
                            .value()
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| format!(
                                "invalid ({})",
                                self.voltage
                                    .error()
                                    .map(|e| e.to_string())
                                    .unwrap_or_default()
                            ))
                    );
                }
            }
            Focus::Apply => {
                if self.apply_button.handle_key(ev.key) {
                    let bounds = Rect::new(0, 0, ctx.width, ctx.height);
                    self.open_confirm(bounds);
                }
            }
        }
    }

    fn handle_event(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Key(ev) => {
                if !self.layers.is_empty() {
                    match self.layers.route_key(ev.key) {
                        OverlayRoute::Base => {}
                        OverlayRoute::Consumed => return,
                        OverlayRoute::Closed(closed) | OverlayRoute::ClosedPassThrough(closed) => {
                            self.handle_closed(closed);
                            return;
                        }
                        OverlayRoute::Layer(id) => {
                            if self.dialog_layer == Some(id) {
                                if let Some(dialog) = self.dialog.as_mut() {
                                    let outcome = dialog.handle_key(ev);
                                    self.handle_dialog_outcome(id, outcome);
                                }
                            } else if self.tooltip.layer() == Some(id) {
                                self.tooltip.clear();
                            }
                            return;
                        }
                    }
                }
                self.handle_base_key(ev, ctx);
            }
            Event::Mouse(m) => {
                loop {
                    if self.layers.is_empty() {
                        break;
                    }
                    match self.layers.route_mouse(m) {
                        OverlayRoute::Base => break,
                        OverlayRoute::Consumed => return,
                        OverlayRoute::Closed(closed) => {
                            self.handle_closed(closed);
                            return;
                        }
                        OverlayRoute::ClosedPassThrough(closed) => {
                            self.handle_closed(closed);
                        }
                        OverlayRoute::Layer(id) => {
                            if self.dialog_layer == Some(id) {
                                let rect = self
                                    .layers
                                    .get(id)
                                    .map(|layer| layer.rect)
                                    .unwrap_or_default();
                                if let Some(dialog) = self.dialog.as_mut() {
                                    let outcome = dialog.handle_mouse(rect, m);
                                    self.handle_dialog_outcome(id, outcome);
                                }
                            } else if self.tooltip.layer() == Some(id)
                                && matches!(m.kind, MouseKind::Down(_))
                            {
                                self.tooltip.clear();
                            }
                            return;
                        }
                    }
                }
                self.handle_base_mouse(m, ctx);
            }
            Event::Paste(text) => {
                if !self.layers.is_empty() {
                    return;
                }
                match self.focus {
                    Focus::FrameName => {
                        self.frame_name.input_mut().paste(&text);
                        self.frame_name.input_mut().touch(ctx.ticks);
                        self.status = format!("粘贴 / Pasted name: {}", self.frame_name.text());
                    }
                    Focus::Cycle => {
                        self.cycle.insert(&text);
                        self.status = format!("粘贴 / Pasted cycle: {}", self.cycle.text());
                    }
                    Focus::Voltage => {
                        self.voltage.insert(&text);
                        self.status = format!("粘贴 / Pasted voltage: {}", self.voltage.text());
                    }
                    _ => {}
                }
            }
            Event::Composition(text) => {
                if self.focus == Focus::FrameName && self.layers.is_empty() {
                    self.frame_name
                        .input_mut()
                        .set_composition(text.unwrap_or_default());
                    self.frame_name.input_mut().touch(ctx.ticks);
                }
            }
            Event::Blur => {
                self.tooltip.clear();
                self.table.cancel_drag();
                ctx.reset_cursor();
                let closed = self.layers.on_blur();
                for c in closed {
                    self.handle_closed(c);
                }
            }
            Event::Resize(w, h) => {
                let closed = self.layers.on_resize(Rect::new(0, 0, w, h));
                for c in closed {
                    self.handle_closed(c);
                }
            }
            Event::Tick | Event::Wake | Event::FilesDropped(_) | Event::CloseRequested => {}
        }
    }
}

impl App for P1App {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        self.ticks = ctx.ticks;
        self.handle_event(ctx, event);
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        let _ = self.tooltip.sync(ctx.ticks, bounds, &mut self.layers);
    }

    fn draw(&mut self, view: &mut View<'_>) {
        draw_ui(self, view);
    }
}

fn field_style() -> FieldStyle {
    FieldStyle {
        label: st(MUTED),
        label_focused: st(CYAN).bold(),
        label_disabled: st(DIM).dim(),
        text: st(TEXT).bold(),
        text_disabled: st(DIM),
        text_error: st(RED).bold(),
        placeholder: st(DIM),
        selection: Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
        cursor: Style::new().fg(INPUT_BG).bg(CYAN).bold(),
        field: Style::new().bg(INPUT_BG),
        field_focused: Style::new().bg(SELECT_BG),
        field_error: Style::new().bg(ERROR_BG),
        field_disabled: Style::new().bg(PANEL),
        help: st(DIM),
        error: st(RED).bold(),
    }
}

fn button_style() -> ControlStyle {
    ControlStyle::new(st(BRIGHT).bg(BTN_BG).bold())
        .hover(st(BRIGHT).bg(BTN_HOVER).bold())
        .active(st(HEADER_BG).bg(CYAN).bold())
        .focused(st(HEADER_BG).bg(CYAN).bold().underline())
        .disabled(st(DIM).bg(PANEL).dim())
}

fn table_style() -> TableStyle {
    TableStyle {
        header_style: st(BRIGHT).bg(HEADER_BG).bold(),
        header_sort_style: st(HEADER_BG).bg(AMBER).bold(),
        row_style: Style::new().bg(TABLE_BG),
        row_alt_style: Style::new().bg(PANEL),
        selected_row_style: st(BRIGHT).bg(Color::hex(0x1D4468)),
        selected_cell_style: st(AMBER).bg(Color::hex(0x1D4468)).bold().underline(),
        scrollbar_track_style: st(DIM).bg(TABLE_BG),
        scrollbar_thumb_style: st(CYAN).bg(TABLE_BG).bold(),
        vertical_lines: true,
        vertical_body_lines: false,
        vertical_line: Line::thin(BORDER),
    }
}

fn split_style() -> SplitStyle {
    SplitStyle {
        normal: st(DIM),
        hovered: st(CYAN).bold(),
        dragging: st(AMBER).bold(),
    }
}

fn draw_ui(app: &mut P1App, view: &mut View<'_>) {
    let w = view.width();
    let h = view.height();
    view.fill_gradient_v(view.rect(), BG_TOP, BG_BOTTOM);
    if w < MIN_W || h < MIN_H {
        view.fill_bg(view.rect(), BG_TOP);
        view.print_aligned(
            0,
            h / 2,
            w,
            "窗口过小 / Window too small",
            Align::Center,
            st(AMBER).bold(),
        );
        return;
    }

    let geo = app.geometry(w, h);
    let field_style = field_style();
    let button_style = button_style();
    let table_style = table_style();
    let split_style = split_style();
    let tooltip_style = TooltipStyle {
        background: Style::new().fg(TEXT).bg(DIALOG_BG),
        text: st(TEXT),
        border: Line::medium(AMBER),
    };

    // Header rows.
    view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER_BG));
    view.fill_char(Rect::new(0, 1, w, 1), ' ', Style::new().bg(PANEL_ALT));
    view.print_clipped(
        1,
        0,
        w.saturating_sub(2),
        "P1 Workbench — SplitState · TooltipState · ScrollAreaState · NumericFieldState · ConfirmDialog",
        st(BRIGHT).bold(),
    );
    view.print_clipped(
        1,
        1,
        w.saturating_sub(2),
        "Drag dividers (double-click reset, Ctrl+1/2/3 collapse, Ctrl+0 reset) · Tab focus · Up/Down steps numeric fields · hover cells for tooltip",
        st(MUTED),
    );

    // Panels.
    for panel in [
        geo.left_panel,
        geo.table_panel,
        geo.report_panel,
        geo.right_panel,
    ] {
        view.fill_bg(panel, PANEL);
        view.outline(panel, Line::thin(BORDER));
    }

    // Split dividers.
    app.splits
        .left
        .render_divider(view, &geo.left_layout, &split_style);
    app.splits
        .right
        .render_divider(view, &geo.right_layout, &split_style);
    app.splits
        .bottom
        .render_divider(view, &geo.bottom_layout, &split_style);

    // Left pages panel.
    if !geo.left_panel.is_empty() {
        view.print(
            geo.left_panel.x + 2,
            geo.left_panel.y + 1,
            "▌ 页面 / PAGES",
            st(AMBER).bold(),
        );
        app.pages.set_viewport(geo.pages.h);
        for idx in app.pages.visible_range() {
            let row = (idx - app.pages.offset()) as u16;
            let selected = idx == app.pages.selected();
            let style = if selected {
                Style::new().fg(HEADER_BG).bg(CYAN).bold()
            } else {
                st(MUTED)
            };
            let label = format!(" {} {}", if selected { "▸" } else { " " }, page_title(idx));
            view.print_clipped(
                geo.pages.x,
                geo.pages.y.saturating_add(row),
                geo.pages.w,
                &label,
                style,
            );
        }
        view.print_clipped(
            geo.left_panel.x + 2,
            geo.left_panel.bottom().saturating_sub(2),
            geo.left_panel.w.saturating_sub(4),
            "drag divider",
            st(DIM),
        );
    }

    // Center virtualized table.
    let table_layout = app.table.layout(geo.table_area);
    view.fill_bg(table_layout.body, TABLE_BG);
    app.table.render_rows(view, &table_layout, &table_style);
    app.table.render_header(view, &table_layout, &table_style);
    let visible_cols = app.table.visible_columns(&table_layout);
    let base = st(TEXT);
    for row in app.table.visible_rows() {
        for &col in &visible_cols {
            let Some(rect) = app.table.cell_rect(&table_layout, row, col) else {
                continue;
            };
            let text = app.cell_text(row, col);
            let clipped = TableState::clip_text(&text, rect.w).to_string();
            let style = app.table.cell_style(row, col, base, &table_style);
            view.print_clipped(rect.x, rect.y, rect.w, &clipped, style);
        }
    }
    app.table
        .render_scrollbars(view, &table_layout, &table_style);
    view.print_clipped(
        geo.table_panel.x + 2,
        geo.table_panel.bottom().saturating_sub(1),
        geo.table_panel.w.saturating_sub(4),
        "double-click row = activate · Shift+wheel = horizontal",
        st(DIM),
    );

    // Report panel: 2D scrollable event log (ScrollAreaState).
    if !geo.report_panel.is_empty() && !geo.report_log.is_empty() {
        view.print_clipped(
            geo.report_panel.x + 2,
            geo.report_panel.y + 1,
            geo.report_panel.w.saturating_sub(4),
            "▌ 事件日志 / EVENT LOG — 2D scroll",
            st(AMBER).bold(),
        );
        app.log_scroll
            .set_viewport(geo.report_log.w, geo.report_log.h);
        let x_start = app.log_scroll.offset_x() as usize;
        let widths = geo.report_log.w as usize;
        for cy in app.log_scroll.visible_y_range() {
            let row = (cy - app.log_scroll.offset_y()) as u16;
            let y = geo.report_log.y.saturating_add(row);
            if let Some(line) = app.log_lines.get(cy as usize) {
                let start = x_start.min(line.len());
                let end = start.saturating_add(widths).min(line.len());
                let slice = &line[start..end];
                let style = if y.is_multiple_of(2) {
                    st(MUTED)
                } else {
                    st(DIM)
                };
                view.print_clipped(geo.report_log.x, y, geo.report_log.w, slice, style);
            }
        }
        app.log_scroll.render_scrollbars(
            view,
            geo.report_log,
            st(DIM).bg(TABLE_BG),
            st(CYAN).bg(TABLE_BG).bold(),
        );
        if app.log_scroll.can_scroll_x() && app.log_scroll.can_scroll_y() {
            view.fill_char(
                Rect::new(
                    geo.report_log.right().saturating_sub(1),
                    geo.report_log.bottom().saturating_sub(1),
                    1,
                    1,
                ),
                ' ',
                Style::new().bg(PANEL),
            );
        }
    }

    // Right inspector: TextFieldState + NumericFieldState + ConfirmDialog trigger.
    if !geo.right_panel.is_empty() {
        view.print(
            geo.right_panel.x + 2,
            geo.right_panel.y + 1,
            "▌ 属性 / INSPECTOR",
            st(AMBER).bold(),
        );
        view.print(geo.help_marker.x, geo.help_marker.y, "?", st(AMBER).bold());
        app.frame_name
            .render(view, geo.frame_name_area, app.ticks, &field_style);
        app.cycle
            .render(view, geo.cycle_area, app.ticks, &field_style);
        app.voltage
            .render(view, geo.voltage_area, app.ticks, &field_style);
        app.apply_button
            .render(view, geo.apply_button, "应用更改 Apply…", &button_style);
        view.print_clipped(
            geo.right_panel.x + 2,
            geo.right_panel.bottom().saturating_sub(2),
            geo.right_panel.w.saturating_sub(4),
            "Invalid voltage shows error styling",
            st(DIM),
        );
    }

    // Footer.
    let footer_y = h.saturating_sub(2);
    view.fill_char(
        Rect::new(0, footer_y, w, 1),
        ' ',
        Style::new().bg(FOOTER_BG),
    );
    view.print_clipped(
        1,
        footer_y,
        w.saturating_sub(2),
        "Tab 焦点  Ctrl+1/2/3 折叠分栏  Ctrl+0 重置  双击分隔条 重置  Up/Down 步进  Esc 退出",
        st(MUTED),
    );
    let status_y = h.saturating_sub(1);
    view.fill_char(
        Rect::new(0, status_y, w, 1),
        ' ',
        Style::new().bg(STATUS_BG),
    );
    view.print_clipped(
        1,
        status_y,
        w.saturating_sub(2),
        &app.status,
        st(GREEN).bold(),
    );

    // Overlay layers (tooltip + modal confirm dialog).
    let layers: Vec<OverlayLayer<()>> = app.layers.layers().to_vec();
    let dialog_style = DialogStyle {
        background: Style::new().bg(DIALOG_BG).fg(TEXT),
        border: Line::medium(AMBER),
        title: st(AMBER).bold(),
        message: st(TEXT),
        buttons: button_style,
        danger: ControlStyle::new(st(BRIGHT).bg(Color::hex(0x7A2630)).bold())
            .hover(st(BRIGHT).bg(Color::hex(0xA33642)).bold())
            .active(st(BRIGHT).bg(RED).bold())
            .focused(st(BRIGHT).bg(Color::hex(0x7A2630)).bold().underline()),
    };
    for layer in &layers {
        layer
            .policy
            .backdrop
            .apply_for_layer(view, geo.bounds, layer.rect);
        if app.dialog_layer == Some(layer.id) {
            if let Some(dialog) = app.dialog.as_mut() {
                dialog.render(view, layer.rect, &dialog_style);
            }
        } else if app.tooltip.layer() == Some(layer.id) {
            app.tooltip.render(view, &tooltip_style);
        }
    }
}

const PAGE_TITLES: [&str; 7] = [
    "总览 Overview",
    "帧 Frames",
    "信号 Signals",
    "PDU",
    "ECU",
    "网关 Gateways",
    "诊断 Diagnostics",
];

fn page_title(idx: usize) -> &'static str {
    PAGE_TITLES.get(idx).copied().unwrap_or("")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Auto,
    Terminal,
    Window,
    Dump,
}

fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (w, h) = s.split_once(['x', 'X', '×'])?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn run_dump(w: u16, h: u16) {
    let w = w.max(MIN_W);
    let h = h.max(MIN_H);
    let mut app = P1App::new();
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
            if cell.ch != '\0' {
                line.push(cell.ch);
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    print!("{out}");
}

fn main() {
    canvat::attach_parent_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Auto;
    let mut size = (DEFAULT_W, DEFAULT_H);
    for arg in &args {
        match arg.as_str() {
            "--window" | "-w" => mode = Mode::Window,
            "--terminal" | "-t" => mode = Mode::Terminal,
            "--dump" => mode = Mode::Dump,
            "--help" | "-h" => {
                println!("canvat P1 acceptance demo");
                println!(
                    "usage: cargo run --example p1 -- [--window | --terminal | --dump] [--size=WxH]"
                );
                return;
            }
            other => {
                if let Some(rest) = other.strip_prefix("--size=") {
                    match parse_size(rest) {
                        Some(s) => size = s,
                        None => {
                            eprintln!("invalid --size value: {rest}");
                            std::process::exit(2);
                        }
                    }
                } else {
                    eprintln!("unknown argument: {other}");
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
                let app = P1App::new();
                let cfg = canvat::RuntimeConfig::default().tick_rate(Duration::from_millis(100));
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
                let app = P1App::new();
                let cfg = canvat::WindowConfig::new("canvat P1 Workbench", size.0, size.1)
                    .min_size(MIN_W, MIN_H)
                    .tick_rate(Duration::from_millis(100))
                    .background(BG_TOP);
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
