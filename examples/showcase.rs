#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! Feature showcase for the `canvat` framework.
//!
//! Demonstrates the newer reusable primitives on one screen:
//! * `SplitState::overlay_divider(true).resize_grip(true)` zero-cell panes
//!   with thin vector separators and a fixed 1×1-cell top-right corner grip
//!   (single `■` character with fixed high-contrast fg/bg on native and
//!   plain-text/`--dump` output, whole-cell hit, hover/drag/double-click reset,
//!   cursor via `grip_pointer_shape`). The rule line itself is display-only;
//!   only the grip is interactive. The grip always wins in
//!   `handle_mouse_low_priority`, while outside the grip clickable content
//!   keeps priority and active drags stay captured. Right-clicking a grip
//!   opens an optional `MenuState`-backed context menu with host-handled
//!   actions (Reset / Minimize / Maximize / Close).
//! * `DropdownButton` with a custom-drawn trigger, full trigger rect click
//!   handling, press-drag-release selection, long clamped popup and keyboard
//!   navigation;
//! * `TableState` virtualized rows, three-state sorting, column resizing with
//!   the ±0.5 cell header divider hit zone (`hit_mouse` /
//!   `pointer_shape_at_mouse`).
//!
//! Run modes:
//!   cargo run --example showcase                    native Direct2D window
//!   cargo run --example showcase -- --dump         plain-text frame dump
//!   cargo run --example showcase -- --size=120x34  startup size (window/dump)
//!
//! Controls: mouse click/drag/hover; click the "报告操作" trigger for the
//! dropdown (or use Up/Down/Enter/Esc while open), drag overlay divider corner
//! grips or table header boundaries, double-click a divider grip to reset,
//! right-click a divider grip for its context menu; Esc quits.

use canvat::{
    Align, App, Buffer, ButtonState, Cell, Color, Context, ControlStyle, DropdownButton,
    DropdownOutcome, Event, Key, Line, MenuItem, MouseButton, MouseEvent, MouseKind, PointerShape,
    PopupPlacement, PopupStyle, Rect, SplitEvent, SplitLayout, SplitState, SplitStyle, Style,
    TableColumn, TableEvent, TableLayout, TableState, TableStyle, TabsState, View, text_width,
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
const PANEL_ALT: Color = Color::hex(0x101B30);
const SELECT_BG: Color = Color::hex(0x173A5E);
const BTN_BG: Color = Color::hex(0x16304F);
const BTN_HOVER: Color = Color::hex(0x1F4A73);
const FOOTER_BG: Color = Color::hex(0x070C15);
const STATUS_BG: Color = Color::hex(0x05090F);
const BORDER: Color = Color::hex(0x24405F);
const BORDER_SOFT: Color = Color::hex(0x36587A);
const TEXT: Color = Color::hex(0xD9E2F0);
const BRIGHT: Color = Color::hex(0xF5F8FC);
const MUTED: Color = Color::hex(0x8494AD);
const DIM: Color = Color::hex(0x5A6B84);
const CYAN: Color = Color::hex(0x56CCF2);
const AMBER: Color = Color::hex(0xFFD166);
const GREEN: Color = Color::hex(0x3DD68C);
const RED: Color = Color::hex(0xEB5C5C);

const MIN_W: u16 = 86;
const MIN_H: u16 = 26;

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

// ---------------------------------------------------------------------------
// Sample table data
// ---------------------------------------------------------------------------

fn sample_rows() -> Vec<[String; 4]> {
    const NAMES: [&str; 12] = [
        "VehicleSpeed",
        "EngineSpeed",
        "SteeringAngle",
        "BrakePressure",
        "GearPosition",
        "BatteryVoltage",
        "CoolantTemp",
        "DoorStatus",
        "CabinTemp",
        "AmbientTemp",
        "WiperMode",
        "TorqueRequest",
    ];
    let dirs = ["Rx", "Tx", "Rx", "Tx"];
    let mut rows = Vec::new();
    for i in 0..32usize {
        let len = 8 + (i % 5) * 8;
        let value = 12 + ((i * 37) % 240);
        rows.push([
            NAMES[i % NAMES.len()].to_string(),
            dirs[i % dirs.len()].to_string(),
            len.to_string(),
            value.to_string(),
        ]);
    }
    rows
}

// ---------------------------------------------------------------------------
// Layout & geometry
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct Geometry {
    body: Rect,
    left: Rect,
    right_area: Rect,
    top: Rect,
    bottom: Rect,
    table: Rect,
    tabs: Rect,
    reset_button: Rect,
    trigger: Rect,
    split_x: SplitLayout,
    split_y: SplitLayout,
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct ShowcaseApp {
    split_x: SplitState,
    split_y: SplitState,
    tabs: TabsState,
    reset_button: ButtonState,
    dropdown: DropdownButton,
    table: TableState,
    rows: Vec<[String; 4]>,
    base_rows: Vec<[String; 4]>,
    last_action: String,
    dropdown_focused: bool,
}

impl ShowcaseApp {
    fn new() -> Self {
        let rows = sample_rows();
        let base_rows = rows.clone();
        let mut table = TableState::new(vec![
            TableColumn::new("信号 Signal", 18)
                .min_width(10)
                .max_width(28),
            TableColumn::new("方向 Dir", 8).align(Align::Center),
            TableColumn::new("长度 Len", 9).right(),
            TableColumn::new("值 Value", 10).right(),
        ]);
        table.set_row_count(rows.len());

        let mut dropdown = DropdownButton::new(vec![
            MenuItem::action("导出 CSV").hint("Ctrl+E"),
            MenuItem::action("导出 PNG").hint("Ctrl+P"),
            MenuItem::section("报告范围"),
            MenuItem::action("仅当前信号"),
            MenuItem::action("全部选中信号"),
            MenuItem::separator(),
            MenuItem::action("固定报告面板"),
            MenuItem::action("自动刷新"),
            MenuItem::action("锁定布局").disabled(),
            MenuItem::action("删除报告").danger(),
        ]);
        dropdown.close();

        Self {
            split_x: SplitState::horizontal(46)
                .min_size(30)
                .max_size(68)
                .overlay_divider(true)
                .resize_grip(true)
                .grip_menu(grip_menu_items()),
            split_y: SplitState::vertical_end(9)
                .min_size(5)
                .max_size(16)
                .overlay_divider(true)
                .resize_grip(true)
                .grip_menu(grip_menu_items()),
            tabs: TabsState::new(["报告 Report", "校验 Check", "日志 Log"]),
            reset_button: ButtonState::new(),
            dropdown,
            table,
            rows,
            base_rows,
            last_action: "拖动分隔条右上角把手/表头边界，或点击 Tabs / 下拉菜单".into(),
            dropdown_focused: false,
        }
    }

    fn geometry(&self, w: u16, h: u16) -> Geometry {
        if w < MIN_W || h < MIN_H {
            return Geometry::default();
        }
        let body = Rect::new(0, 1, w, h.saturating_sub(3));
        let lr = self.split_x.layout(body);
        let tb = self.split_y.layout(lr.second);
        let left = lr.first;
        let right_area = lr.second;
        let top = tb.first;
        let bottom = tb.second;

        let table = if top.h >= 5 && top.w >= 28 {
            Rect::new(
                top.x + 1,
                top.y + 2,
                top.w.saturating_sub(2),
                top.h.saturating_sub(3),
            )
        } else {
            Rect::default()
        };

        // Keep the bottom pane's first row (right below the overlay divider)
        // occupied by interactive Tabs / Button / Dropdown trigger, leaving
        // the top-right cell (`bottom.right() - 1, row_y`) free for the
        // divider's fixed top-right corner grip. The split is routed with
        // `handle_mouse_low_priority`, so outside the grip these clickable
        // controls receive events first.
        let row_y = bottom.y;
        let trigger_w = 14u16.min(bottom.w / 4).max(10);
        let trigger = if bottom.w >= trigger_w + 2 && bottom.h > 0 {
            Rect::new(bottom.right() - trigger_w - 1, row_y, trigger_w, 1)
        } else {
            Rect::default()
        };
        let reset_w = 12u16.min(bottom.w / 4).max(8);
        let reset_button =
            if !trigger.is_empty() && trigger.x >= bottom.x + reset_w + 2 && bottom.h > 0 {
                Rect::new(trigger.x - reset_w - 1, row_y, reset_w, 1)
            } else {
                Rect::default()
            };
        let tabs_right = if !reset_button.is_empty() {
            reset_button.x.saturating_sub(1)
        } else if !trigger.is_empty() {
            trigger.x.saturating_sub(1)
        } else {
            bottom.right().saturating_sub(1)
        };
        let tabs_x = bottom.x + 1;
        let tabs_w = tabs_right.saturating_sub(tabs_x);
        let tabs = if tabs_w >= 8 && bottom.h > 0 {
            Rect::new(tabs_x, row_y, tabs_w, 1)
        } else {
            Rect::default()
        };

        Geometry {
            body,
            left,
            right_area,
            top,
            bottom,
            table,
            tabs,
            reset_button,
            trigger,
            split_x: lr,
            split_y: tb,
        }
    }

    fn sort_rows(&mut self, col: usize, ascending: bool) {
        self.rows = self.base_rows.clone();
        self.rows.sort_by(|a, b| {
            let ord = if col >= 4 {
                std::cmp::Ordering::Equal
            } else if matches!(col, 2 | 3) {
                let av: u32 = a[col].parse().unwrap_or(0);
                let bv: u32 = b[col].parse().unwrap_or(0);
                av.cmp(&bv)
            } else {
                a[col].cmp(&b[col])
            };
            if ascending { ord } else { ord.reverse() }
        });
    }

    fn on_table_event(&mut self, event: TableEvent) {
        match event {
            TableEvent::SelectCell { row, col } => {
                self.last_action = format!("选中单元格 / Selected ({row}, {col})");
            }
            TableEvent::ActivateCell { row, col } => {
                self.last_action = format!("激活单元格 / Activated ({row}, {col})");
            }
            TableEvent::ContextMenu { row, col } => {
                self.last_action = format!("右键单元格 / Context menu ({row}, {col})");
            }
            TableEvent::HeaderClick { col } => {
                self.last_action = format!("点击表头 / Header clicked: col {col}");
            }
            TableEvent::SortChanged { col, ascending } => {
                self.sort_rows(col, ascending);
                self.last_action = format!(
                    "列排序 / Sort col {col}: {}",
                    if ascending { "ASC ↑" } else { "DESC ↓" }
                );
            }
            TableEvent::SortCleared { col } => {
                self.rows = self.base_rows.clone();
                self.last_action = format!("取消排序 / Sort cleared: col {col}");
            }
            TableEvent::ColumnResized { col, width } => {
                self.last_action = format!("列宽调整 / Column {col} width = {width}");
            }
            TableEvent::Scrolled => {
                self.last_action = "表格滚动 / Table scrolled".into();
            }
            TableEvent::Cancel => {
                self.table.cancel_drag();
                self.last_action = "取消拖动 / Drag cancelled".into();
            }
        }
    }

    fn on_split_event(&mut self, which: &str, event: SplitEvent) {
        self.last_action = match event {
            SplitEvent::Resized => format!("{which} 分隔条调整 / divider resized"),
            SplitEvent::Reset => format!("{which} 分隔条重置 / divider reset"),
            SplitEvent::Collapsed(collapsed) => {
                format!("{which} 折叠 / collapsed = {collapsed}")
            }
            SplitEvent::GripMenuAction(index) => {
                self.handle_grip_menu_action(which, index);
                return;
            }
        };
    }

    fn handle_grip_menu_action(&mut self, which: &str, index: usize) {
        let is_x = which == "左右";
        self.last_action = match index {
            0 => {
                if is_x {
                    self.split_x.reset();
                } else {
                    self.split_y.reset();
                }
                format!("{which} 把手菜单：重置分栏 / Reset split")
            }
            2 => format!("{which} 把手菜单：最小化（宿主语义） / Minimize (host-defined)"),
            3 => format!("{which} 把手菜单：最大化（宿主语义） / Maximize (host-defined)"),
            5 => format!("{which} 把手菜单：关闭面板（宿主语义） / Close (host-defined)"),
            other => format!("{which} 把手菜单项 [{other}] / Grip menu item"),
        };
    }

    fn handle_mouse(&mut self, m: MouseEvent, ctx: &mut Context) {
        let geo = self.geometry(ctx.width, ctx.height);
        if geo.body.is_empty() || geo.trigger.is_empty() {
            return;
        }
        let _ = self
            .dropdown
            .layout(geo.trigger, geo.bottom, 28, 12, PopupPlacement::Below, 0);
        let down = matches!(m.kind, MouseKind::Down(MouseButton::Left));

        // Open grip context menus own pointer input: menu clicks activate items,
        // outside clicks close them before any other control sees the event.
        if self.split_x.is_grip_menu_open() {
            if let Some(ev) = self.split_x.handle_mouse(geo.body, m) {
                self.on_split_event("左右", ev);
            }
            let over = self
                .split_x
                .grip_menu_rect()
                .is_some_and(|r| r.contains(m.x, m.y));
            ctx.set_cursor(if over {
                PointerShape::Hand
            } else {
                PointerShape::Arrow
            });
            return;
        }
        if self.split_y.is_grip_menu_open() {
            if let Some(ev) = self.split_y.handle_mouse(geo.right_area, m) {
                self.on_split_event("上下", ev);
            }
            let over = self
                .split_y
                .grip_menu_rect()
                .is_some_and(|r| r.contains(m.x, m.y));
            ctx.set_cursor(if over {
                PointerShape::Hand
            } else {
                PointerShape::Arrow
            });
            return;
        }

        // Active table resize/scroll capture gets events even outside the table.
        if self.table.is_dragging() {
            if let Some(ev) = self.table.handle_mouse(geo.table, m) {
                self.on_table_event(ev);
            }
            let table_layout = self.table.layout(geo.table);
            ctx.set_cursor(self.table.pointer_shape_at_mouse(&table_layout, m));
            return;
        }

        // Dropdown trigger/popup is high priority while open or clicked.
        let dropdown_open = self.dropdown.is_open();
        let trigger_hit = geo.trigger.contains(m.x, m.y);
        if dropdown_open || trigger_hit {
            let outcome = self.dropdown.handle_mouse(m);
            match outcome {
                DropdownOutcome::Open => {
                    self.dropdown_focused = true;
                    self.last_action = "下拉菜单打开 / Dropdown opened".into();
                }
                DropdownOutcome::Activate(index) => {
                    let label = self
                        .dropdown
                        .menu()
                        .items()
                        .get(index)
                        .and_then(|item| item.label())
                        .unwrap_or("?");
                    self.last_action = format!("菜单项 / Menu item [{index}]: {label}");
                }
                DropdownOutcome::Close => {
                    self.last_action = "下拉菜单关闭 / Dropdown closed".into();
                }
                DropdownOutcome::Changed | DropdownOutcome::Ignored => {}
            }
            if trigger_hit && down {
                self.dropdown_focused = true;
            }
            let popup = self.dropdown.popup_rect();
            let over_popup = self.dropdown.is_open() && popup.contains(m.x, m.y);
            ctx.set_cursor(if trigger_hit || over_popup {
                PointerShape::Hand
            } else {
                PointerShape::Arrow
            });
            return;
        }

        // Active split drag keeps capture until release.
        if self.split_x.is_dragging() || self.split_y.is_dragging() {
            if let Some(ev) = self.split_x.handle_mouse_low_priority(geo.body, m, false) {
                self.on_split_event("左右", ev);
            }
            if let Some(ev) = self
                .split_y
                .handle_mouse_low_priority(geo.right_area, m, false)
            {
                self.on_split_event("上下", ev);
            }
            ctx.set_cursor(if self.split_x.is_dragging() {
                self.split_x.grip_pointer_shape(m.ctrl, m.shift)
            } else {
                self.split_y.grip_pointer_shape(m.ctrl, m.shift)
            });
            return;
        }

        // Clickable content claims the pointer first outside explicit corner
        // grips. The overlay divider line itself does not intercept the mouse;
        // `handle_mouse_low_priority` ignores `content_claimed` inside the
        // 1×1 grip, and active drags keep capture until release.
        let table_claimed = geo.table.contains(m.x, m.y);
        let tabs_claimed = self.tabs.hit(geo.tabs, m.x, m.y).is_some();
        let reset_claimed = geo.reset_button.contains(m.x, m.y);

        if table_claimed && let Some(ev) = self.table.handle_mouse(geo.table, m) {
            self.on_table_event(ev);
        }
        if self.tabs.handle_mouse(geo.tabs, m) {
            let name = self
                .tabs
                .tabs()
                .get(self.tabs.selected())
                .cloned()
                .unwrap_or_default();
            self.last_action = format!("标签页 / Tab: {name}");
        }
        if self.reset_button.handle_mouse(geo.reset_button, m) {
            self.split_x.reset();
            self.split_y.reset();
            self.last_action = "布局已重置 / Layout reset".into();
        }
        let content_claimed = table_claimed || tabs_claimed || reset_claimed;

        let split_x_event = self
            .split_x
            .handle_mouse_low_priority(geo.body, m, content_claimed);
        if let Some(ev) = split_x_event {
            self.on_split_event("左右", ev);
        }
        if !self.split_x.is_dragging()
            && let Some(ev) =
                self.split_y
                    .handle_mouse_low_priority(geo.right_area, m, content_claimed)
        {
            self.on_split_event("上下", ev);
        }

        if self.split_x.is_grip_menu_open() || self.split_y.is_grip_menu_open() {
            let over = self
                .split_x
                .grip_menu_rect()
                .is_some_and(|r| r.contains(m.x, m.y))
                || self
                    .split_y
                    .grip_menu_rect()
                    .is_some_and(|r| r.contains(m.x, m.y));
            ctx.set_cursor(if over {
                PointerShape::Hand
            } else {
                PointerShape::Arrow
            });
            return;
        }

        // Cursor priority: explicit split grips first, then clickable content /
        // table resize. The divider line away from the grip never hovers.
        let mut shape = PointerShape::Arrow;
        if self.split_x.is_hovered() {
            shape = self.split_x.grip_pointer_shape(m.ctrl, m.shift);
        } else if self.split_y.is_hovered() {
            shape = self.split_y.grip_pointer_shape(m.ctrl, m.shift);
        } else if tabs_claimed || reset_claimed {
            shape = PointerShape::Hand;
        } else if table_claimed {
            let table_layout = self.table.layout(geo.table);
            shape = if matches!(
                self.table.pointer_shape_at_mouse(&table_layout, m),
                PointerShape::ResizeHorizontal
            ) {
                PointerShape::ResizeHorizontal
            } else {
                PointerShape::Hand
            };
        }
        ctx.set_cursor(shape);
    }
}

impl App for ShowcaseApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Key(ev) => {
                if self.split_x.is_grip_menu_open() {
                    if let Some(index) = self.split_x.handle_grip_menu_key(ev.key) {
                        self.on_split_event("左右", SplitEvent::GripMenuAction(index));
                    }
                    return;
                }
                if self.split_y.is_grip_menu_open() {
                    if let Some(index) = self.split_y.handle_grip_menu_key(ev.key) {
                        self.on_split_event("上下", SplitEvent::GripMenuAction(index));
                    }
                    return;
                }
                if matches!(ev.key, Key::Esc) {
                    if self.dropdown.is_open() {
                        let _ = self.dropdown.handle_key(Key::Esc);
                        self.last_action = "Esc 关闭菜单 / Closed dropdown".into();
                    } else {
                        ctx.quit();
                    }
                    return;
                }
                if self.dropdown.is_open() {
                    let outcome = self.dropdown.handle_key(ev.key);
                    match outcome {
                        DropdownOutcome::Activate(index) => {
                            let label = self
                                .dropdown
                                .menu()
                                .items()
                                .get(index)
                                .and_then(|item| item.label())
                                .unwrap_or("?");
                            self.last_action = format!("菜单项 / Menu item [{index}]: {label}");
                        }
                        DropdownOutcome::Close => {
                            self.last_action = "菜单关闭 / Menu closed".into();
                        }
                        _ => {}
                    }
                } else if self.dropdown_focused
                    && matches!(ev.key, Key::Down | Key::Enter | Key::Char(' '))
                {
                    if self.dropdown.handle_key(ev.key) == DropdownOutcome::Open {
                        self.last_action = "菜单打开 / Menu opened".into();
                    }
                } else if ev.key == Key::Char('r') || ev.key == Key::Char('R') {
                    self.split_x.reset();
                    self.split_y.reset();
                    self.last_action = "布局已重置 / Layout reset".into();
                }
            }
            Event::Mouse(m) => {
                if ctx.width < MIN_W || ctx.height < MIN_H {
                    return;
                }
                self.handle_mouse(m, ctx);
            }
            _ => {}
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        draw_ui(self, view);
    }
}

// ---------------------------------------------------------------------------
// Styles
// ---------------------------------------------------------------------------

fn popup_style() -> PopupStyle {
    PopupStyle {
        background: Style::new().bg(PANEL_ALT),
        border: Line::thin(CYAN),
        text: st(TEXT),
        hover: Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
        selected: Style::new().fg(HEADER_BG).bg(CYAN).bold(),
        disabled: st(DIM).dim(),
        muted: st(MUTED),
        section: st(AMBER).bold(),
        separator: st(DIM),
        danger: st(RED).bold(),
    }
}

fn table_style() -> TableStyle {
    TableStyle {
        header_style: Style::new().fg(BRIGHT).bg(HEADER_BG).bold(),
        header_sort_style: Style::new().fg(HEADER_BG).bg(AMBER).bold(),
        row_style: Style::new().bg(PANEL),
        row_alt_style: Style::new().bg(PANEL_ALT),
        selected_row_style: Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
        selected_cell_style: st(AMBER).bold(),
        scrollbar_track_style: st(DIM).bg(PANEL),
        scrollbar_thumb_style: st(CYAN).bg(PANEL).bold(),
        vertical_lines: true,
        vertical_body_lines: false,
        vertical_line: Line::thin(BORDER),
    }
}

fn split_style() -> SplitStyle {
    SplitStyle {
        normal: st(BORDER_SOFT),
        hovered: st(CYAN).bold(),
        dragging: st(AMBER).bold(),
    }
}

fn grip_menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("重置分栏 / Reset split").hint("R"),
        MenuItem::section("窗口 / Window"),
        MenuItem::action("最小化 / Minimize").hint("宿主"),
        MenuItem::action("最大化 / Maximize").hint("宿主"),
        MenuItem::separator(),
        MenuItem::action("关闭面板 / Close").danger(),
    ]
}

fn button_style() -> ControlStyle {
    ControlStyle::new(Style::new().fg(BRIGHT).bg(BTN_BG).bold())
        .hover(Style::new().fg(BRIGHT).bg(BTN_HOVER).bold())
        .active(Style::new().fg(HEADER_BG).bg(CYAN).bold())
        .focused(Style::new().fg(HEADER_BG).bg(CYAN).bold().underline())
        .disabled(Style::new().fg(DIM).bg(PANEL).dim())
}

fn tab_style() -> ControlStyle {
    ControlStyle::new(st(MUTED).bold())
        .hover(Style::new().fg(BRIGHT).bg(PANEL_ALT).bold())
        .active(Style::new().fg(HEADER_BG).bg(CYAN).bold())
        .focused(Style::new().fg(HEADER_BG).bg(CYAN).bold().underline())
        .disabled(st(DIM).dim())
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

fn draw_ui(app: &mut ShowcaseApp, view: &mut View<'_>) {
    let w = view.width();
    let h = view.height();
    view.fill_gradient_v(view.rect(), BG_TOP, BG_BOTTOM);
    if w < MIN_W || h < MIN_H {
        view.fill_bg(view.rect(), BG_TOP);
        if w >= 26 && h >= 3 {
            view.print_aligned(
                0,
                h / 2 - 1,
                w,
                "窗口过小 / Window too small",
                Align::Center,
                st(AMBER).bold(),
            );
            let hint = format!("至少 {MIN_W}×{MIN_H} 格 / Need {MIN_W}×{MIN_H} cells");
            if w >= 46 {
                view.print_aligned(0, h / 2, w, &hint, Align::Center, st(MUTED));
            }
        }
        return;
    }

    let geo = app.geometry(w, h);
    let split_style = split_style();
    let popup_style = popup_style();
    let table_style = table_style();
    let button_style = button_style();
    let tab_style = tab_style();

    // Header.
    view.fill_char(Rect::new(0, 0, w, 1), ' ', Style::new().bg(HEADER_BG));
    view.print_spans(
        0,
        0,
        &[
            (" CANVAT 特性展示 ", Style::new().fg(HEADER_FG).bold()),
            ("/ ", st(HEADER_MUTED)),
            ("FEATURE SHOWCASE ", Style::new().fg(HEADER_FG).bold()),
            ("· OVERLAY SPLITS · DROPDOWN · TABLE", st(HEADER_MUTED)),
        ],
    );
    let right_tag = "右上角把手 · 右键菜单 · ±0.5格表头拖拽";
    let tw = text_width(right_tag);
    if w > tw + 52 {
        view.print(w - tw - 1, 0, right_tag, st(HEADER_MUTED));
    }

    // Pane backgrounds tile directly on the overlay boundaries.
    view.fill_bg(geo.left, PANEL);
    view.fill_bg(geo.top, PANEL);
    view.fill_bg(geo.bottom, PANEL_ALT);

    // Overlay dividers: 1px vector rules plus 1×1 top-right corner grips
    // (whole-cell hit, no rule-line interception).
    app.split_x.render_divider(view, &geo.split_x, &split_style);
    app.split_y.render_divider(view, &geo.split_y, &split_style);

    // ---- Left pane: feature notes and live state ---------------------------
    let lx = geo.left.x + 2;
    let lw = geo.left.w.saturating_sub(4);
    let mut ly = geo.left.y + 1;
    view.print_clipped(lx, ly, lw, "▌ 新特性 / New primitives", st(AMBER).bold());
    ly += 2;
    view.print_clipped(
        lx,
        ly,
        lw,
        "SplitState::overlay_divider(true)",
        st(CYAN).bold(),
    );
    ly += 1;
    view.print_clipped(lx, ly, lw, "  + resize_grip(true) 单字符 ■", st(CYAN));
    ly += 1;
    view.print_clipped(lx, ly, lw, "  面板无缝铺满，细矢量线沿边界绘制。", st(TEXT));
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  分隔线不拦截鼠标，仅 1×1 格把手可拖。",
        st(TEXT),
    );
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  固定右上角；单个 ■（原生/--dump 同）。",
        st(MUTED),
    );
    ly += 1;
    view.print_clipped(lx, ly, lw, "  固定底色/前景：悬停青、拖动琥珀。", st(MUTED));
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  光标: grip_pointer_shape()/ResizeAll。",
        st(MUTED),
    );
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  左键拖/双击；右键菜单；拖动持续捕获。",
        st(MUTED),
    );
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  右键动作索引交宿主处理（演示菜单）。",
        st(DIM),
    );
    ly += 2;
    view.print_clipped(
        lx,
        ly,
        lw,
        "低优先级 / Low-priority divider",
        st(CYAN).bold(),
    );
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  把手优先于页眉控件（忽略 claimed）。",
        st(TEXT),
    );
    ly += 1;
    view.print_clipped(lx, ly, lw, "  把手外仍先让 Tabs/按钮/表格命中。", st(TEXT));
    ly += 2;
    view.print_clipped(lx, ly, lw, "DropdownButton", st(CYAN).bold());
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  触发区点击保持打开；长菜单夹取重叠。",
        st(TEXT),
    );
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  拖走/拖回菜单项释放选择；方向键/Esc。",
        st(TEXT),
    );
    ly += 2;
    let state_line = format!(
        "左右 {} 列 · 上下 {} 行 · 下方 {} 行",
        geo.left.w, geo.top.h, geo.bottom.h
    );
    view.print_clipped(lx, ly, lw, &state_line, st(GREEN));
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        &format!(
            "split_x: hover={} drag={}",
            app.split_x.is_hovered(),
            app.split_x.is_dragging()
        ),
        st(DIM),
    );
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        &format!(
            "split_y: hover={} drag={}",
            app.split_y.is_hovered(),
            app.split_y.is_dragging()
        ),
        st(DIM),
    );
    ly += 2;
    view.print_clipped(lx, ly, lw, "  Tabs/按钮/下拉触发区在面板首行", st(MUTED));
    ly += 1;
    view.print_clipped(
        lx,
        ly,
        lw,
        "  紧邻覆盖分隔线，演示低优先级命中。",
        st(MUTED),
    );
    ly += 2;
    view.print_clipped(lx, ly, lw, "按 R 重置分栏 / Press R to reset", st(DIM));

    // ---- Top-right pane: virtualized table with ±0.5 cell header resize ----
    if !geo.table.is_empty() {
        let table_layout: TableLayout = app.table.layout(geo.table);
        view.print_spans(
            geo.top.x + 2,
            geo.top.y,
            &[
                ("▌ ", st(CYAN).bold()),
                ("虚拟化表格 / Virtualized Table", st(AMBER).bold()),
                ("  · 表头分隔线左右各 0.5 格拖拽列宽", st(MUTED)),
            ],
        );
        app.table.render_rows(view, &table_layout, &table_style);
        app.table
            .render_scrollbars_chars(view, &table_layout, &table_style);
        let row_selector = |row: usize, col: usize| {
            app.rows
                .get(row)
                .and_then(|cells| cells.get(col))
                .map(String::as_str)
                .unwrap_or("")
        };
        for row in app.table.visible_rows() {
            if app.table.row_rect(&table_layout, row).is_none() {
                continue;
            }
            for col in 0..app.table.column_count() {
                let Some(cell) = app.table.cell_rect(&table_layout, row, col) else {
                    continue;
                };
                let text = row_selector(row, col);
                let style = if app.table.selection() == Some((row, col)) {
                    st(AMBER).bold()
                } else {
                    st(TEXT)
                };
                match app.table.columns()[col].align {
                    Align::Right => {
                        view.print_aligned(cell.x, cell.y, cell.w, text, Align::Right, style)
                    }
                    Align::Center => {
                        view.print_aligned(cell.x, cell.y, cell.w, text, Align::Center, style)
                    }
                    Align::Left => view.print_clipped(cell.x, cell.y, cell.w, text, style),
                };
            }
        }
        app.table.render_header(view, &table_layout, &table_style);
    }

    // ---- Bottom-right pane: interactive header row + report body -----------
    if geo.bottom.h > 0 {
        app.tabs.render(view, geo.tabs, &tab_style);
        if !geo.reset_button.is_empty() {
            app.reset_button
                .render(view, geo.reset_button, "重置 Reset", &button_style);
        }
        if !geo.trigger.is_empty() {
            let trigger_style = if app.dropdown.is_trigger_pressed() {
                Style::new().fg(HEADER_BG).bg(AMBER).bold()
            } else if app.dropdown.is_open() {
                Style::new().fg(HEADER_BG).bg(CYAN).bold()
            } else {
                Style::new().fg(BRIGHT).bg(BTN_BG).bold()
            };
            view.fill_char(geo.trigger, ' ', trigger_style);
            view.print_aligned(
                geo.trigger.x,
                geo.trigger.y,
                geo.trigger.w,
                "报告操作 ▾",
                Align::Center,
                trigger_style,
            );
        }
        let bx = geo.bottom.x + 2;
        let bw = geo.bottom.w.saturating_sub(4);
        let mut by = geo.bottom.y + 1;
        let tab_name = app
            .tabs
            .tabs()
            .get(app.tabs.selected())
            .map(String::as_str)
            .unwrap_or("-");
        view.print_clipped(
            bx,
            by,
            bw,
            &format!("当前页 / Active tab: {tab_name}"),
            st(CYAN).bold(),
        );
        by += 1;
        view.print_clipped(bx, by, bw, "最近操作 / Last action:", st(MUTED));
        by += 1;
        view.print_clipped(bx, by, bw, &app.last_action, st(TEXT));
        by += 2;
        view.print_clipped(
            bx,
            by,
            bw,
            "下拉菜单包含分组标题、分隔线、禁用项与 danger 项；",
            st(MUTED),
        );
        by += 1;
        view.print_clipped(
            bx,
            by,
            bw,
            "打开后可用 Up/Down/Home/End/Enter/Esc 或按下拖到项上释放。",
            st(MUTED),
        );
        if by + 1 < geo.bottom.bottom() {
            let grid = match (
                app.split_x.grip_rect(&geo.split_x),
                app.split_y.grip_rect(&geo.split_y),
            ) {
                (Some(gx), Some(gy)) => {
                    format!("resize grips: ({},{}) / ({},{})", gx.x, gx.y, gy.x, gy.y)
                }
                _ => "resize grips: off".into(),
            };
            view.print_clipped(bx, by + 2, bw, &grid, st(DIM));
        }
    }

    // Dropdown popup renders above panes/table/report; long menus clamped to
    // the bottom pane intentionally overlap the trigger row for testing.
    app.dropdown.render(view, &popup_style);

    // Grip context menus render above all panes/content (MenuState popup).
    app.split_x.layout_grip_menu(geo.body);
    app.split_y.layout_grip_menu(geo.right_area);
    app.split_x.render_grip_menu(view, &popup_style);
    app.split_y.render_grip_menu(view, &popup_style);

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
            ("拖动", st(AMBER).bold()),
            (" 右上角把手/表头边界  ", st(MUTED)),
            ("双击", st(AMBER).bold()),
            (" 把手重置分栏  ", st(MUTED)),
            ("点击", st(AMBER).bold()),
            (" Tabs/按钮/菜单  ", st(MUTED)),
            ("右键", st(AMBER).bold()),
            (" 把手菜单  ", st(MUTED)),
            ("R", st(AMBER).bold()),
            (" 重置布局  ", st(MUTED)),
            ("Esc", st(AMBER).bold()),
            (" 关闭/退出", st(MUTED)),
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
            ("SHOWCASE READY", st(TEXT).bold()),
            ("   overlay divider grip menu · dropdown · table", st(DIM)),
            ("   canvat alpha", st(CYAN)),
        ],
    );
    let grid = format!("{w}×{h} 格 / cells");
    let gw = text_width(&grid);
    if w > gw + 48 {
        view.print(w - gw - 1, status_y, &grid, st(DIM));
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Auto,
    Window,
    Dump,
}

fn help() {
    println!("canvat 特性展示 / Feature showcase");
    println!("usage: cargo run --example showcase -- [--window | --dump] [--size=WxH]");
    println!("  --window      run in a native Win32 Direct2D window (default when available)");
    println!("  --dump        render one frame as plain text and exit");
    println!("  --size=WxH    startup grid size for --window / --dump (default 120x34)");
    println!("  -h, --help    show this help");
    println!(
        "controls: mouse drag dividers/table headers, click tabs/button/dropdown, double-click divider reset, R reset, Esc quit"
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
    let mut size = (120u16, 34u16);

    for arg in &args {
        match arg.as_str() {
            "--window" | "-w" => mode = Mode::Window,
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
            mode = Mode::Dump;
        }
    }

    match mode {
        Mode::Dump => run_dump(size.0, size.1),
        Mode::Window => {
            #[cfg(all(feature = "window", windows))]
            {
                let app = ShowcaseApp::new();
                let cfg = canvat::WindowConfig::new(
                    "canvat — 特性展示 / Feature Showcase",
                    size.0,
                    size.1,
                )
                .min_size(MIN_W, MIN_H);
                if let Err(e) = canvat::run_window_with(app, cfg) {
                    eprintln!("window error: {e}");
                    std::process::exit(1);
                }
            }
            #[cfg(not(all(feature = "window", windows)))]
            {
                eprintln!("built without the `window` feature; try --dump");
                std::process::exit(1);
            }
        }
        Mode::Auto => unreachable!(),
    }
}

fn run_dump(w: u16, h: u16) {
    let w = w.max(MIN_W);
    let h = h.max(MIN_H);
    let mut app = ShowcaseApp::new();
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
