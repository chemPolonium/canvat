#![cfg_attr(all(windows, feature = "window"), windows_subsystem = "windows")]

//! ROXY-like acceptance demo: a dense AUTOSAR communication-matrix workbench
//! exercising the P0 framework primitives — overlay/layer stack, menus, menu
//! bar, searchable select, checklist multi-select, virtualized data table,
//! modal editor with nested popups, context menu, tooltip, native file dialogs,
//! file drop, dynamic title, close confirmation, background wake/repaint and
//! command palette.
//!
//! Run:
//!   cargo run --example roxy_like
//!   cargo run --example roxy_like -- --size=120x34
//!   cargo run --example roxy_like -- --dump
//!   cargo run --example roxy_like -- --terminal
//!
//! Keys: Tab/Shift+Tab focus, type in filter, arrows navigate table/menus/
//! selects, Enter activate/edit, Ctrl+K command palette, context menu on
//! right-click, Esc closes the top overlay (or prompts on close when dirty).

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use canvat::{
    Align, App, Buffer, ButtonState, Cell, Color, CommandItem, CommandPaletteState, Context,
    ControlStyle, CursorShape, Event, Key, LayerId, LayerStack, Line, ListState, MenuBarOutcome,
    MenuBarState, MenuItem, MenuOutcome, MenuState, MouseButton, MouseEvent, MouseKind,
    MultiSelectState, OverlayPolicy, OverlayRoute, OverlaySpec, PaletteOutcome, PointerShape,
    PopupPlacement, PopupStyle, ProgressOptions, ProgressState, Rect, RepaintHandle, SelectState,
    Style, TableColumn, TableEvent, TableState, TableStyle, TabsState, TextInputOptions,
    TextInputState, View, text_width,
};

#[cfg(all(feature = "window", windows))]
use {
    canvat::{FileDialogFilter, OpenFileDialog, SaveFileDialog},
    std::path::PathBuf,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

const BG_TOP: Color = Color::hex(0x0A0F18);
const BG_BOTTOM: Color = Color::hex(0x121B2B);
const HEADER_BG: Color = Color::hex(0x15324E);
const HEADER_MUTED: Color = Color::hex(0xB9D6F2);
const PANEL: Color = Color::hex(0x0D1624);
const PANEL_ALT: Color = Color::hex(0x121E30);
const TABLE_BG: Color = Color::hex(0x0B1524);
const DIALOG_BG: Color = Color::hex(0x101C2E);
const INPUT_BG: Color = Color::hex(0x09111D);
const SELECT_BG: Color = Color::hex(0x1A3554);
const ROW_SEL: Color = Color::hex(0x1D4468);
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

const DEFAULT_W: u16 = 120;
const DEFAULT_H: u16 = 34;
const MIN_W: u16 = 90;
const MIN_H: u16 = 26;

fn st(fg: Color) -> Style {
    Style::new().fg(fg)
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RowData {
    id: u32,
    name: String,
    dlc: u8,
    cycle: u16,
    signal: String,
    sender: String,
    receivers: String,
    note: String,
}

fn ecu_options(count: usize) -> Vec<String> {
    (1..=count).map(|i| format!("ECU {i:03}")).collect()
}

fn generate_rows(count: usize) -> Vec<RowData> {
    let cycles = [10u16, 20, 50, 100, 200, 1000];
    let notes = [
        "发动机扭矩请求 Engine torque request",
        "车速 Wheel speed",
        "状态 State / mode",
        "诊断响应 Diagnostic response",
    ];
    (0..count)
        .map(|i| RowData {
            id: 0x100 + i as u32,
            name: format!("Frame_{i:04}"),
            dlc: (i % 9) as u8,
            cycle: cycles[i % cycles.len()],
            signal: format!("SIG_{i:04}"),
            sender: format!("ECU {:03}", (i % 60) + 1),
            receivers: format!("ECU {:03}, ECU {:03}", (i % 60) + 2, (i % 60) + 3),
            note: notes[i % notes.len()].to_string(),
        })
        .collect()
}

const PAGE_TITLES: [&str; 7] = ["概览", "通信矩阵", "信号", "网络", "ECU 节点", "帧", "PDU"];

const REPORT_TABS: [&str; 3] = ["报告 Report", "校验 Validation", "导出 Export"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    MenuBar,
    Pages,
    Filter,
    Table,
    ReportTabs,
    InspectorSelect,
    InspectorMulti,
    EditorName,
    EditorEcu,
    EditorReceivers,
    EditorSave,
    EditorCancel,
    ConfirmSave,
    ConfirmDiscard,
    ConfirmCancel,
    Palette,
}

const BASE_FOCUS: [Focus; 6] = [
    Focus::Pages,
    Focus::Filter,
    Focus::Table,
    Focus::ReportTabs,
    Focus::InspectorSelect,
    Focus::InspectorMulti,
];

fn focus_name(f: Focus) -> &'static str {
    match f {
        Focus::MenuBar => "菜单 Menu",
        Focus::Pages => "页面 Pages",
        Focus::Filter => "筛选 Filter",
        Focus::Table => "表格 Table",
        Focus::ReportTabs => "报告标签 Report tabs",
        Focus::InspectorSelect => "ECU 下拉 Select",
        Focus::InspectorMulti => "接收者多选 Checklist",
        Focus::EditorName => "名称 Name",
        Focus::EditorEcu => "ECU 下拉 Select",
        Focus::EditorReceivers => "接收者 Checklist",
        Focus::EditorSave => "保存 Save",
        Focus::EditorCancel => "取消 Cancel",
        Focus::ConfirmSave => "保存并退出 Save",
        Focus::ConfirmDiscard => "放弃 Discard",
        Focus::ConfirmCancel => "取消 Cancel",
        Focus::Palette => "命令面板 Palette",
    }
}

// ---------------------------------------------------------------------------
// Layout helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct BaseLayout {
    menu: Rect,
    toolbar: Rect,
    filter: Rect,
    progress: Rect,
    tip_anchor: Rect,
    left: Rect,
    table: Rect,
    inspector: Rect,
    report: Rect,
    report_tabs: Rect,
    report_body: Rect,
    pages: Rect,
    inspector_select: Rect,
    inspector_multi: Rect,
}

impl BaseLayout {
    fn new(w: u16, h: u16) -> Self {
        if w < MIN_W || h < MIN_H {
            return Self::default();
        }
        let menu = Rect::new(0, 0, w, 1);
        let toolbar = Rect::new(0, 1, w, 1);
        let footer_y = h.saturating_sub(2);
        let report_h = if h >= 32 { 8 } else { 6 };
        let report = Rect::new(
            1,
            footer_y.saturating_sub(report_h),
            w.saturating_sub(2),
            report_h,
        );
        let main_y = 2;
        let main_h = report.y.saturating_sub(main_y);
        let main = Rect::new(1, main_y, w.saturating_sub(2), main_h);
        let left_w = ((main.w as u32 * 16 / 100) as u16).clamp(14, 20);
        let right_w = ((main.w as u32 * 30 / 100) as u16).clamp(24, 38);
        let center_w = main.w.saturating_sub(left_w + right_w + 2);
        let left = Rect::new(main.x, main.y, left_w, main.h);
        let table = Rect::new(left.right() + 1, main.y, center_w, main.h);
        let inspector = Rect::new(table.right() + 1, main.y, right_w, main.h);
        let progress = Rect::new(w.saturating_sub(20), 1, 18, 1);
        let filter_label = " 筛选 Filter: ";
        let filter_x = text_width(filter_label);
        let filter = Rect::new(
            filter_x,
            1,
            progress.x.saturating_sub(filter_x).saturating_sub(2),
            1,
        );
        let pages = Rect::new(
            left.x + 1,
            left.y + 2,
            left.w.saturating_sub(2),
            left.h.saturating_sub(3),
        );
        let inspector_select = Rect::new(
            inspector.x + 2,
            inspector.y + 6,
            inspector.w.saturating_sub(4),
            1,
        );
        let inspector_multi = Rect::new(
            inspector.x + 2,
            inspector.y + 9,
            inspector.w.saturating_sub(4),
            1,
        );
        let tip_anchor = Rect::new(inspector.right().saturating_sub(3), inspector.y + 1, 1, 1);
        let report_tabs = Rect::new(report.x + 1, report.y + 1, report.w.saturating_sub(2), 1);
        let report_body = Rect::new(
            report.x + 2,
            report.y + 2,
            report.w.saturating_sub(4),
            report.h.saturating_sub(3),
        );
        Self {
            menu,
            toolbar,
            filter,
            progress,
            tip_anchor,
            left,
            table,
            inspector,
            report,
            report_tabs,
            report_body,
            pages,
            inspector_select,
            inspector_multi,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct EditorLayout {
    name: Rect,
    ecu: Rect,
    receivers: Rect,
    save: Rect,
    cancel: Rect,
}

fn editor_layout(rect: Rect) -> EditorLayout {
    let inner_x = rect.x + 3;
    let inner_w = rect.w.saturating_sub(6);
    let buttons_y = rect.bottom().saturating_sub(2);
    let save_w = 16.min(inner_w / 2);
    let cancel_w = save_w;
    let cancel_x = rect.right().saturating_sub(3 + cancel_w);
    let save_x = cancel_x.saturating_sub(2 + save_w);
    EditorLayout {
        name: Rect::new(inner_x, rect.y + 4, inner_w, 1),
        ecu: Rect::new(inner_x, rect.y + 7, inner_w, 1),
        receivers: Rect::new(inner_x, rect.y + 10, inner_w, 1),
        save: Rect::new(save_x, buttons_y, save_w, 1),
        cancel: Rect::new(cancel_x, buttons_y, cancel_w, 1),
    }
}

#[derive(Clone, Copy, Default)]
struct ConfirmLayout {
    save: Rect,
    discard: Rect,
    cancel: Rect,
}

fn confirm_layout(rect: Rect) -> ConfirmLayout {
    let buttons_y = rect.bottom().saturating_sub(3);
    let bw = 12.min(rect.w.saturating_sub(6) / 3);
    let total = bw * 3 + 4;
    let start = rect.x + rect.w.saturating_sub(total) / 2;
    ConfirmLayout {
        save: Rect::new(start, buttons_y, bw, 1),
        discard: Rect::new(start + bw + 2, buttons_y, bw, 1),
        cancel: Rect::new(start + (bw + 2) * 2, buttons_y, bw, 1),
    }
}

#[derive(Clone, Copy, Default)]
struct PaletteLayout {
    input: Rect,
    list: Rect,
}

fn palette_layout(rect: Rect) -> PaletteLayout {
    PaletteLayout {
        input: Rect::new(rect.x + 3, rect.y + 3, rect.w.saturating_sub(6), 1),
        list: Rect::new(
            rect.x + 2,
            rect.y + 5,
            rect.w.saturating_sub(4),
            rect.h.saturating_sub(6),
        ),
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

enum TaskMsg {
    Progress(f64),
    Done(String),
}

struct RoxyLikeApp {
    // data / table
    rows: Vec<RowData>,
    display: Vec<usize>,
    filter_input: TextInputState,
    table: TableState,
    pages: ListState,
    report_tabs: TabsState,

    // overlay stack & layer registry
    layers: LayerStack<Focus>,
    focus: Focus,
    menu_bar: MenuBarState,
    menus: Vec<MenuState>,
    menu_layer: Option<(LayerId, usize)>,
    context_menu: MenuState,
    context_layer: Option<LayerId>,
    tooltip_layer: Option<LayerId>,

    // inspector controls
    inspector_select: SelectState,
    inspector_multi: MultiSelectState,
    inspector_select_layer: Option<LayerId>,
    inspector_multi_layer: Option<LayerId>,

    // modal editor
    editor_row: Option<usize>,
    editor_name: TextInputState,
    editor_ecu: SelectState,
    editor_receivers: MultiSelectState,
    editor_select_layer: Option<LayerId>,
    editor_multi_layer: Option<LayerId>,
    editor_layer: Option<LayerId>,
    editor_save: ButtonState,
    editor_cancel: ButtonState,

    // close confirmation modal
    confirm_layer: Option<LayerId>,
    confirm_save: ButtonState,
    confirm_discard: ButtonState,
    confirm_cancel: ButtonState,

    // command palette
    palette: CommandPaletteState,
    palette_layer: Option<LayerId>,

    // status / lifecycle / background task
    project: String,
    dirty: bool,
    last_action: String,
    last_title: String,
    ticks: u64,
    wake: Option<RepaintHandle>,
    task_running: bool,
    task_progress: ProgressState,
    task_rx: Option<Receiver<TaskMsg>>,
}

impl RoxyLikeApp {
    fn new() -> Self {
        let rows = generate_rows(2500);
        let display: Vec<usize> = (0..rows.len()).collect();
        let columns = vec![
            TableColumn::new(" # ", 7).right(),
            TableColumn::new(" 帧 / Frame ", 17),
            TableColumn::new(" DLC ", 6).right().sortable(false),
            TableColumn::new(" 周期 ms ", 10).right(),
            TableColumn::new(" 信号 Signal ", 22),
            TableColumn::new(" 发送 ECU ", 13),
            TableColumn::new(" 接收 ECU ", 19),
            TableColumn::new(" 说明 Note ", 32),
        ];
        let mut table = TableState::new(columns);
        table.set_fixed_columns(1);
        table.set_row_count(display.len());

        let mut pages = ListState::new(PAGE_TITLES.len());
        pages.set_viewport(7);
        pages.select(1);

        let menus = vec![
            MenuState::new(vec![
                MenuItem::section("工程 / Project"),
                MenuItem::action("新建工程 New"),
                MenuItem::action("打开工程… Open…").hint("Ctrl+O"),
                MenuItem::action("保存工程 Save").hint("Ctrl+S"),
                MenuItem::separator(),
                MenuItem::section("最近 / Recent"),
                MenuItem::action("roxy-demo (最近打开 Recent)").disabled(),
                MenuItem::separator(),
                MenuItem::action("命令面板 Command palette…").hint("Ctrl+K"),
                MenuItem::action("退出 Exit").danger(),
            ]),
            MenuState::new(vec![
                MenuItem::section("导入 / Import"),
                MenuItem::action("导入 ARXML… Import…"),
                MenuItem::action("导入 DBC… Import…").disabled(),
                MenuItem::separator(),
                MenuItem::section("后台 / Background"),
                MenuItem::action("模拟后台任务 Background task…").hint("2s"),
            ]),
            MenuState::new(vec![
                MenuItem::section("导出 / Export"),
                MenuItem::action("导出 CSV… Export…"),
                MenuItem::action("导出 ARXML… Export…"),
                MenuItem::separator(),
                MenuItem::action("导出 FIBEX… Export…"),
                MenuItem::action("导出 DBC… Export…").disabled(),
            ]),
            MenuState::new(vec![
                MenuItem::section("帮助 / Help"),
                MenuItem::action("快捷键 Shortcuts"),
                MenuItem::action("关于 About"),
            ]),
        ];

        let receivers = ecu_options(60);
        let mut inspector_multi = MultiSelectState::new(receivers.clone());
        inspector_multi.set_checked(1, true);
        inspector_multi.set_checked(4, true);
        let mut editor = MultiSelectState::new(receivers);
        editor.set_checked(1, true);

        let mut table_actions = MenuState::new(vec![
            MenuItem::section("行操作 / Row"),
            MenuItem::action("编辑行 Edit…").hint("Enter"),
            MenuItem::action("复制名称 Copy name"),
            MenuItem::action("模拟后台任务 Background task"),
            MenuItem::separator(),
            MenuItem::section("危险操作 / Danger"),
            MenuItem::action("删除行 Delete").danger(),
        ]);
        table_actions.close();

        let palette = CommandPaletteState::new(vec![
            CommandItem::new("编辑选中行 / Edit selected")
                .group("表格 Table")
                .hint("Enter"),
            CommandItem::new("模拟后台任务 / Background task")
                .group("导入 Import")
                .hint("2s"),
            CommandItem::new("清除筛选 / Clear filter").group("筛选 Filter"),
            CommandItem::new("切换报告标签 / Next report tab").group("视图 View"),
            CommandItem::new("退出 / Quit").group("应用 App"),
        ]);

        let mut app = Self {
            rows,
            display,
            filter_input: TextInputState::new(),
            table,
            pages,
            report_tabs: TabsState::new(REPORT_TABS),
            layers: LayerStack::new(),
            focus: Focus::Table,
            menu_bar: MenuBarState::new(["工程", "导入", "导出", "帮助"]),
            menus,
            menu_layer: None,
            context_menu: table_actions,
            context_layer: None,
            tooltip_layer: None,
            inspector_select: SelectState::new(ecu_options(120)),
            inspector_multi,
            inspector_select_layer: None,
            inspector_multi_layer: None,
            editor_row: None,
            editor_name: TextInputState::new(),
            editor_ecu: SelectState::new(ecu_options(120)),
            editor_receivers: editor,
            editor_select_layer: None,
            editor_multi_layer: None,
            editor_layer: None,
            editor_save: ButtonState::new(),
            editor_cancel: ButtonState::new(),
            confirm_layer: None,
            confirm_save: ButtonState::new(),
            confirm_discard: ButtonState::new(),
            confirm_cancel: ButtonState::new(),
            palette,
            palette_layer: None,
            project: "roxy-demo".into(),
            dirty: false,
            last_action: "就绪 / Ready".into(),
            last_title: String::new(),
            ticks: 0,
            wake: None,
            task_running: false,
            task_progress: ProgressState::new(100.0),
            task_rx: None,
        };
        app.inspector_select.set_selected(Some(0));
        app.inspector_select.set_focused(false);
        app.editor_ecu.set_focused(false);
        app.apply_focus();
        app
    }

    fn apply_focus(&mut self) {
        let f = self.focus;
        self.report_tabs.set_focused(f == Focus::ReportTabs);
        self.inspector_select
            .set_focused(f == Focus::InspectorSelect);
        self.inspector_multi.set_focused(f == Focus::InspectorMulti);
        self.editor_ecu.set_focused(f == Focus::EditorEcu);
        self.editor_receivers
            .set_focused(f == Focus::EditorReceivers);
        self.editor_save.set_focused(f == Focus::EditorSave);
        self.editor_cancel.set_focused(f == Focus::EditorCancel);
        self.confirm_save.set_focused(f == Focus::ConfirmSave);
        self.confirm_discard.set_focused(f == Focus::ConfirmDiscard);
        self.confirm_cancel.set_focused(f == Focus::ConfirmCancel);
    }

    fn set_focus(&mut self, focus: Focus) {
        if self.focus != focus {
            self.focus = focus;
            self.apply_focus();
        }
    }

    fn sync_title(&mut self, ctx: &mut Context) {
        let marker = if self.dirty { " *" } else { "" };
        let title = format!(
            "ROXY-like — {} — 通信矩阵工作台{}{}",
            self.project, marker, ""
        );
        if title != self.last_title {
            self.last_title = title.clone();
            ctx.set_title(title);
        }
    }

    fn set_dirty(&mut self, ctx: &mut Context, dirty: bool) {
        self.dirty = dirty;
        self.sync_title(ctx);
    }

    fn rebuild_display(&mut self) {
        let q = self.filter_input.text().trim().to_lowercase();
        let mut display: Vec<usize> = if q.is_empty() {
            (0..self.rows.len()).collect()
        } else {
            self.rows
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.name.to_lowercase().contains(&q)
                        || r.signal.to_lowercase().contains(&q)
                        || r.sender.to_lowercase().contains(&q)
                        || r.receivers.to_lowercase().contains(&q)
                        || r.note.to_lowercase().contains(&q)
                })
                .map(|(i, _)| i)
                .collect()
        };
        if let Some(sort) = self.table.sort() {
            let rows = &self.rows;
            display.sort_by(|&a, &b| {
                let ra = &rows[a];
                let rb = &rows[b];
                let ord = match sort.col {
                    0 => ra.id.cmp(&rb.id),
                    1 => ra.name.cmp(&rb.name),
                    2 => ra.dlc.cmp(&rb.dlc),
                    3 => ra.cycle.cmp(&rb.cycle),
                    4 => ra.signal.cmp(&rb.signal),
                    5 => ra.sender.cmp(&rb.sender),
                    6 => ra.receivers.cmp(&rb.receivers),
                    7 => ra.note.cmp(&rb.note),
                    _ => std::cmp::Ordering::Equal,
                };
                if sort.ascending { ord } else { ord.reverse() }
            });
        }
        self.display = display;
        let len = self.display.len();
        self.table.set_row_count(len);
    }

    fn selected_row(&self) -> Option<&RowData> {
        let table_row = self.table.selected_row()?;
        let master = *self.display.get(table_row)?;
        self.rows.get(master)
    }

    fn selected_row_id(&self) -> Option<usize> {
        let table_row = self.table.selected_row()?;
        self.display.get(table_row).copied()
    }

    // -----------------------------------------------------------------------
    // Overlay opening/closing
    // -----------------------------------------------------------------------

    fn close_layer(&mut self, id: LayerId) {
        if let Some(closed) = self.layers.close(id) {
            self.handle_closed(closed);
        }
    }

    fn handle_closed(&mut self, closed: canvat::ClosedLayer<Focus>) {
        let id = closed.layer;
        if let Some((mid, idx)) = self.menu_layer
            && mid == id
        {
            self.menu_layer = None;
            self.menu_bar.close();
            if let Some(menu) = self.menus.get_mut(idx) {
                menu.close();
            }
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.context_layer == Some(id) {
            self.context_layer = None;
            self.context_menu.close();
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.inspector_select_layer == Some(id) {
            self.inspector_select_layer = None;
            self.inspector_select.close();
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.inspector_multi_layer == Some(id) {
            self.inspector_multi_layer = None;
            self.inspector_multi.close();
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.editor_select_layer == Some(id) {
            self.editor_select_layer = None;
            self.editor_ecu.close();
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.editor_multi_layer == Some(id) {
            self.editor_multi_layer = None;
            self.editor_receivers.close();
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.palette_layer == Some(id) {
            self.palette_layer = None;
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
            return;
        }
        if self.tooltip_layer == Some(id) {
            self.tooltip_layer = None;
            return;
        }
        if self.editor_layer == Some(id) {
            self.editor_layer = None;
            self.editor_row = None;
            self.editor_select_layer = None;
            self.editor_multi_layer = None;
            self.editor_ecu.close();
            self.editor_receivers.close();
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            } else {
                self.set_focus(Focus::Table);
            }
            return;
        }
        if self.confirm_layer == Some(id) {
            self.confirm_layer = None;
            if let Some(token) = closed.restore_focus {
                self.set_focus(token);
            }
        }
    }

    fn open_top_menu(&mut self, idx: usize, bounds: Rect) {
        if idx >= self.menus.len() {
            return;
        }
        if let Some((old_id, old_idx)) = self.menu_layer.take() {
            if let Some(menu) = self.menus.get_mut(old_idx) {
                menu.close();
            }
            let _ = self.layers.close(old_id);
        }
        let menu_rect = Rect::new(0, 0, bounds.w, 1);
        let Some(anchor) = self.menu_bar.item_rect(menu_rect, idx) else {
            return;
        };
        let menu = &mut self.menus[idx];
        menu.open();
        let rect = menu.layout(anchor, bounds, 36, 12, PopupPlacement::Below, 0);
        let token = self.focus;
        let layer = self.layers.open(
            bounds,
            OverlaySpec::popup(anchor, (rect.w, rect.h), PopupPlacement::Below),
            Some(token),
        );
        self.menu_layer = Some((layer, idx));
    }

    fn open_context_menu(&mut self, anchor: Rect, bounds: Rect) {
        if let Some(old) = self.context_layer.take() {
            let _ = self.layers.close(old);
        }
        self.context_menu.open();
        let rect = self
            .context_menu
            .layout(anchor, bounds, 32, 10, PopupPlacement::Below, 0);
        let token = self.focus;
        let layer = self.layers.open(
            bounds,
            OverlaySpec::popup(anchor, (rect.w, rect.h), PopupPlacement::Below),
            Some(token),
        );
        self.context_layer = Some(layer);
    }

    fn open_inspector_select(&mut self, bounds: Rect) {
        if let Some(old) = self.inspector_select_layer.take() {
            let _ = self.layers.close(old);
        }
        if !self.inspector_select.is_open() {
            return;
        }
        let anchor = BaseLayout::new(bounds.w, bounds.h).inspector_select;
        let layout =
            self.inspector_select
                .popup_layout(anchor, bounds, 8, PopupPlacement::Below, 1);
        let layer = self.layers.open(
            bounds,
            OverlaySpec::popup(
                anchor,
                (layout.rect.w, layout.rect.h),
                PopupPlacement::Below,
            )
            .gap(1),
            Some(Focus::InspectorSelect),
        );
        self.inspector_select_layer = Some(layer);
    }

    fn open_inspector_multi(&mut self, bounds: Rect) {
        if let Some(old) = self.inspector_multi_layer.take() {
            let _ = self.layers.close(old);
        }
        if !self.inspector_multi.is_open() {
            return;
        }
        let anchor = BaseLayout::new(bounds.w, bounds.h).inspector_multi;
        let layout = self
            .inspector_multi
            .popup_layout(anchor, bounds, 8, PopupPlacement::Below, 1);
        let layer = self.layers.open(
            bounds,
            OverlaySpec::popup(
                anchor,
                (layout.rect.w, layout.rect.h),
                PopupPlacement::Below,
            )
            .gap(1),
            Some(Focus::InspectorMulti),
        );
        self.inspector_multi_layer = Some(layer);
    }

    fn open_editor_select(&mut self, bounds: Rect) {
        if let Some(old) = self.editor_select_layer.take() {
            let _ = self.layers.close(old);
        }
        if !self.editor_ecu.is_open() {
            return;
        }
        let Some(modal) = self
            .editor_layer
            .and_then(|id| self.layers.get(id).map(|l| l.rect))
        else {
            return;
        };
        let anchor = editor_layout(modal).ecu;
        let layout = self
            .editor_ecu
            .popup_layout(anchor, bounds, 7, PopupPlacement::Below, 0);
        let layer = self.layers.open(
            bounds,
            OverlaySpec::popup(
                anchor,
                (layout.rect.w, layout.rect.h),
                PopupPlacement::Below,
            ),
            Some(Focus::EditorEcu),
        );
        self.editor_select_layer = Some(layer);
    }

    fn open_editor_multi(&mut self, bounds: Rect) {
        if let Some(old) = self.editor_multi_layer.take() {
            let _ = self.layers.close(old);
        }
        if !self.editor_receivers.is_open() {
            return;
        }
        let Some(modal) = self
            .editor_layer
            .and_then(|id| self.layers.get(id).map(|l| l.rect))
        else {
            return;
        };
        let anchor = editor_layout(modal).receivers;
        let layout =
            self.editor_receivers
                .popup_layout(anchor, bounds, 7, PopupPlacement::Below, 0);
        let layer = self.layers.open(
            bounds,
            OverlaySpec::popup(
                anchor,
                (layout.rect.w, layout.rect.h),
                PopupPlacement::Below,
            ),
            Some(Focus::EditorReceivers),
        );
        self.editor_multi_layer = Some(layer);
    }

    fn open_palette(&mut self, ctx: &mut Context) {
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        if self.palette_layer.is_some() {
            return;
        }
        let w = ctx.width.clamp(46, 72);
        let h = ctx.height.clamp(9, 16);
        let token = self.focus;
        let id = self.layers.open(
            bounds,
            OverlaySpec::modal((w, h)).policy(OverlayPolicy::modal().close_on_outside(true)),
            Some(token),
        );
        self.palette_layer = Some(id);
        self.focus = Focus::Palette;
        self.apply_focus();
        self.palette.input_mut().set_text("");
        self.palette.set_query("");
    }

    fn open_editor(&mut self, ctx: &mut Context) {
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        let Some(master) = self.selected_row_id() else {
            return;
        };
        let row = self.rows[master].clone();
        if self.editor_layer.is_some() {
            return;
        }
        self.editor_row = Some(master);
        self.editor_name.set_text(row.name);
        self.editor_ecu.set_options(ecu_options(120));
        self.editor_ecu.set_selected(Some(0));
        self.editor_ecu.close();
        self.editor_receivers.set_options(ecu_options(60));
        self.editor_receivers.clear_checked();
        self.editor_receivers.set_checked(1, true);
        self.editor_receivers.close();
        self.editor_save = ButtonState::new();
        self.editor_cancel = ButtonState::new();
        let w = ctx.width.clamp(54, 70);
        let h = ctx.height.clamp(14, 22);
        let token = self.focus;
        let id = self
            .layers
            .open(bounds, OverlaySpec::modal((w, h)), Some(token));
        self.editor_layer = Some(id);
        self.focus = Focus::EditorName;
        self.apply_focus();
    }

    fn save_editor(&mut self, ctx: &mut Context) {
        let Some(master) = self.editor_row else {
            return;
        };
        let name = self.editor_name.text().to_string();
        let ecu = self
            .editor_ecu
            .selected_text()
            .unwrap_or("ECU 001")
            .to_string();
        let checked = self.editor_receivers.checked_indices();
        let receivers = if checked.is_empty() {
            "未选择 / none".to_string()
        } else {
            checked
                .iter()
                .take(3)
                .map(|&i| format!("ECU {:03}", i + 1))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if let Some(row) = self.rows.get_mut(master) {
            row.name = name;
            row.sender = ecu;
            row.receivers = receivers;
        }
        self.rebuild_display();
        self.set_dirty(ctx, true);
        self.last_action = "已应用编辑 / Row updated".into();
        if let Some(id) = self.editor_layer.take() {
            self.close_layer(id);
        }
        self.set_focus(Focus::Table);
    }

    fn open_confirm(&mut self, ctx: &mut Context) {
        if self.confirm_layer.is_some() {
            return;
        }
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        self.confirm_save = ButtonState::new();
        self.confirm_discard = ButtonState::new();
        self.confirm_cancel = ButtonState::new();
        let w = ctx.width.clamp(46, 58);
        let h = 8.min(ctx.height);
        let token = self.focus;
        let id = self
            .layers
            .open(bounds, OverlaySpec::modal((w, h)), Some(token));
        self.confirm_layer = Some(id);
        self.focus = Focus::ConfirmSave;
        self.apply_focus();
    }

    fn request_quit(&mut self, ctx: &mut Context) {
        if self.dirty && self.confirm_layer.is_none() {
            self.open_confirm(ctx);
        } else if self.confirm_layer.is_none() {
            ctx.quit();
        }
    }

    fn start_background_task(&mut self, ctx: &mut Context) {
        if self.task_running {
            self.last_action = "后台任务已在进行 / Background task already running".into();
            return;
        }
        let wake = ctx.repaint_handle();
        let (tx, rx) = mpsc::channel();
        self.task_rx = Some(rx);
        self.task_running = true;
        self.task_progress = ProgressState::new(100.0);
        self.task_progress.set_value(0.0);
        self.last_action = "后台校验启动 / Background task started".into();
        std::thread::spawn(move || {
            for step in 1..=20 {
                std::thread::sleep(Duration::from_millis(100));
                let _ = tx.send(TaskMsg::Progress(step as f64 * 5.0));
                wake.request_repaint();
            }
            let _ = tx.send(TaskMsg::Done(
                "后台校验完成 / Background validation complete".into(),
            ));
            wake.request_repaint();
        });
    }

    fn drain_task(&mut self) {
        let mut done: Option<String> = None;
        if let Some(rx) = &self.task_rx {
            loop {
                match rx.try_recv() {
                    Ok(TaskMsg::Progress(v)) => {
                        self.task_progress.set_value(v);
                    }
                    Ok(TaskMsg::Done(msg)) => {
                        done = Some(msg);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        done = Some("后台任务结束 / Background task ended".into());
                        break;
                    }
                }
            }
        }
        if let Some(msg) = done {
            self.task_rx = None;
            self.task_running = false;
            self.task_progress.set_value(100.0);
            self.last_action = msg;
        }
    }

    fn show_tooltip(&mut self, bounds: Rect, anchor: Rect) {
        if self.tooltip_layer.is_some() {
            return;
        }
        let spec = OverlaySpec::tooltip(anchor, (38, 4), PopupPlacement::Left)
            .policy(OverlayPolicy::tooltip());
        let id = self.layers.open(bounds, spec, None);
        self.tooltip_layer = Some(id);
    }

    fn hide_tooltip(&mut self) {
        if let Some(id) = self.tooltip_layer.take() {
            let _ = self.layers.close(id);
        }
    }

    // -----------------------------------------------------------------------
    // Menu actions / palette actions
    // -----------------------------------------------------------------------

    fn run_top_menu_action(&mut self, menu_idx: usize, item_idx: usize, ctx: &mut Context) {
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        match (menu_idx, item_idx) {
            (0, 0) => {
                // New project.
                self.filter_input.set_text("");
                self.rebuild_display();
                self.set_dirty(ctx, false);
                self.last_action = "已新建工程 / New project".into();
            }
            (0, 1) => self.action_open_project(ctx, bounds),
            (0, 2) => {
                self.set_dirty(ctx, false);
                self.last_action = format!("工程已保存 / Saved {}", self.project);
            }
            (0, 3) => self.open_palette(ctx),
            (0, 5) => self.request_quit(ctx),
            (1, 0) => self.action_import_arxml(ctx, bounds),
            (1, 3) => self.start_background_task(ctx),
            (2, 0) => self.action_export(ctx, "csv", "CSV 文件 (*.csv)"),
            (2, 1) => self.action_export(ctx, "arxml", "ARXML 文件 (*.arxml)"),
            (2, 3) => self.action_export(ctx, "fibex", "FIBEX 文件 (*.fibex)"),
            (3, 0) => {
                self.report_tabs.select(2);
                self.last_action = "快捷键: Tab 焦点 · Enter 编辑 · Ctrl+K 命令面板".into();
            }
            (3, 1) => {
                self.report_tabs.select(0);
                self.last_action = "ROXY-like canvat P0 acceptance demo".into();
            }
            _ => {}
        }
    }

    fn action_open_project(&mut self, ctx: &mut Context, _bounds: Rect) {
        #[cfg(all(feature = "window", windows))]
        {
            let dlg = OpenFileDialog::new()
                .title("打开工程 / Open Project")
                .filter("ROXY Project (*.roxyproj)", "*.roxyproj")
                .filter("所有文件 All files", "*.*");
            match dlg.show(ctx.raw_window_handle()) {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.first() {
                        self.project = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("project")
                            .to_string();
                        self.set_dirty(ctx, false);
                        self.last_action = format!("已打开 / Opened {}", path.display());
                    }
                }
                Ok(None) => self.last_action = "已取消打开 / Open cancelled".into(),
                Err(e) => self.last_action = format!("打开失败 / Open error: {e}"),
            }
        }
        #[cfg(not(all(feature = "window", windows)))]
        {
            self.last_action =
                "文件对话框需要 Windows 窗口后端 / File dialog requires window".into();
        }
    }

    fn action_import_arxml(&mut self, ctx: &mut Context, _bounds: Rect) {
        #[cfg(all(feature = "window", windows))]
        {
            let dlg = OpenFileDialog::new()
                .title("导入 ARXML / Import ARXML")
                .filters(vec![
                    FileDialogFilter::new("ARXML (*.arxml)", "*.arxml"),
                    FileDialogFilter::new("XML (*.xml)", "*.xml"),
                    FileDialogFilter::new("所有文件 All files", "*.*"),
                ])
                .multiple(true);
            match dlg.show(ctx.raw_window_handle()) {
                Ok(Some(paths)) => {
                    self.set_dirty(ctx, true);
                    self.last_action = format!(
                        "导入 {} 个文件 / Imported {} file(s): {}",
                        paths.len(),
                        paths.len(),
                        paths
                            .iter()
                            .filter_map(|p| p.file_name().and_then(|s| s.to_str()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                Ok(None) => self.last_action = "已取消导入 / Import cancelled".into(),
                Err(e) => self.last_action = format!("导入失败 / Import error: {e}"),
            }
        }
        #[cfg(not(all(feature = "window", windows)))]
        {
            self.last_action =
                "文件对话框需要 Windows 窗口后端 / File dialog requires window".into();
        }
    }

    fn action_export(&mut self, ctx: &mut Context, ext: &str, filter_name: &str) {
        #[cfg(all(feature = "window", windows))]
        {
            let pattern = format!("*.{ext}");
            let dlg = SaveFileDialog::new()
                .title("导出 / Export")
                .filter(filter_name, pattern)
                .filter("所有文件 All files", "*.*")
                .initial_file(format!("{}.{ext}", self.project))
                .default_extension(ext)
                .overwrite_prompt(true);
            match dlg.show(ctx.raw_window_handle()) {
                Ok(Some(path)) => {
                    self.last_action = format!("已导出 / Exported {}", path.display());
                }
                Ok(None) => self.last_action = "已取消导出 / Export cancelled".into(),
                Err(e) => self.last_action = format!("导出失败 / Export error: {e}"),
            }
        }
        #[cfg(not(all(feature = "window", windows)))]
        {
            let _ = (ext, filter_name);
            self.last_action =
                "文件对话框需要 Windows 窗口后端 / File dialog requires window".into();
        }
    }

    fn run_context_action(&mut self, item_idx: usize, ctx: &mut Context) {
        match item_idx {
            0 => self.open_editor(ctx),
            1 => {
                if let Some(row) = self.selected_row() {
                    let name = row.name.clone();
                    ctx.set_clipboard(name.clone());
                    self.last_action = format!("已复制名称 / Copied name: {name}");
                }
            }
            2 => self.start_background_task(ctx),
            4 => {
                if let Some(master) = self.selected_row_id()
                    && master < self.rows.len()
                {
                    self.rows.remove(master);
                    self.display = self
                        .display
                        .iter()
                        .copied()
                        .filter(|&i| i != master)
                        .map(|i| if i > master { i - 1 } else { i })
                        .collect();
                    self.rebuild_display();
                    self.set_dirty(ctx, true);
                    self.last_action = "已删除行 / Row deleted".into();
                }
            }
            _ => {}
        }
    }

    fn run_palette_action(&mut self, item_idx: usize, ctx: &mut Context) {
        match item_idx {
            0 => {
                if self.table.selected_row().is_none() && !self.display.is_empty() {
                    self.table.select_row(0);
                }
                self.open_editor(ctx);
            }
            1 => self.start_background_task(ctx),
            2 => {
                self.filter_input.set_text("");
                self.rebuild_display();
                self.last_action = "已清除筛选 / Filter cleared".into();
            }
            3 => {
                let next = (self.report_tabs.selected() + 1) % self.report_tabs.len().max(1);
                self.report_tabs.select(next);
            }
            4 => self.request_quit(ctx),
            _ => {}
        }
    }

    fn cycle_focus(&mut self, reverse: bool) {
        let order = BASE_FOCUS;
        let idx = order.iter().position(|&f| f == self.focus).unwrap_or(0) as i32;
        let n = order.len() as i32;
        let next = (idx + if reverse { -1 } else { 1 }).rem_euclid(n) as usize;
        self.set_focus(order[next]);
    }

    fn cycle_editor_focus(&mut self, reverse: bool) {
        let order = [
            Focus::EditorName,
            Focus::EditorEcu,
            Focus::EditorReceivers,
            Focus::EditorSave,
            Focus::EditorCancel,
        ];
        let idx = order.iter().position(|&f| f == self.focus).unwrap_or(0) as i32;
        let n = order.len() as i32;
        let next = (idx + if reverse { -1 } else { 1 }).rem_euclid(n) as usize;
        self.set_focus(order[next]);
    }

    fn cycle_confirm_focus(&mut self, reverse: bool) {
        let order = [
            Focus::ConfirmSave,
            Focus::ConfirmDiscard,
            Focus::ConfirmCancel,
        ];
        let idx = order.iter().position(|&f| f == self.focus).unwrap_or(0) as i32;
        let n = order.len() as i32;
        let next = (idx + if reverse { -1 } else { 1 }).rem_euclid(n) as usize;
        self.set_focus(order[next]);
    }

    // -----------------------------------------------------------------------
    // Event handling
    // -----------------------------------------------------------------------

    #[allow(clippy::collapsible_match)]
    fn handle_layer_key(&mut self, id: LayerId, ev: canvat::KeyEvent, ctx: &mut Context) {
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        if let Some((mid, menu_idx)) = self.menu_layer
            && mid == id
        {
            let outcome = self.menus[menu_idx].handle_key(ev.key);
            match outcome {
                MenuOutcome::Ignored | MenuOutcome::Changed => {}
                MenuOutcome::Close => self.close_layer(id),
                MenuOutcome::Activate(item) => {
                    self.close_layer(id);
                    self.run_top_menu_action(menu_idx, item, ctx);
                }
            }
            return;
        }
        if self.context_layer == Some(id) {
            let outcome = self.context_menu.handle_key(ev.key);
            match outcome {
                MenuOutcome::Ignored | MenuOutcome::Changed => {}
                MenuOutcome::Close => self.close_layer(id),
                MenuOutcome::Activate(item) => {
                    self.close_layer(id);
                    self.run_context_action(item, ctx);
                }
            }
            return;
        }
        if self.inspector_select_layer == Some(id) {
            let changed = self.inspector_select.handle_key(ev.key);
            let _ = changed;
            if !self.inspector_select.is_open() {
                self.close_layer(id);
            }
            return;
        }
        if self.inspector_multi_layer == Some(id) {
            self.inspector_multi.handle_key(ev.key);
            return;
        }
        if self.editor_select_layer == Some(id) {
            self.editor_ecu.handle_key(ev.key);
            if !self.editor_ecu.is_open() {
                self.close_layer(id);
            }
            return;
        }
        if self.editor_multi_layer == Some(id) {
            self.editor_receivers.handle_key(ev.key);
            return;
        }
        if self.palette_layer == Some(id) {
            let outcome = self.palette.handle_key(ev, ctx.ticks);
            match outcome {
                PaletteOutcome::Ignored => {}
                PaletteOutcome::Changed => {}
                PaletteOutcome::Close => self.close_layer(id),
                PaletteOutcome::Activate(item) => {
                    self.close_layer(id);
                    self.run_palette_action(item, ctx);
                }
            }
            return;
        }
        if self.tooltip_layer == Some(id) {
            self.close_layer(id);
            return;
        }
        if self.confirm_layer == Some(id) {
            match ev.key {
                Key::Tab => self.cycle_confirm_focus(ev.shift),
                Key::BackTab => self.cycle_confirm_focus(true),
                Key::Left => self.cycle_confirm_focus(true),
                Key::Right => self.cycle_confirm_focus(false),
                Key::Enter | Key::Char(' ') => match self.focus {
                    Focus::ConfirmSave => {
                        self.set_dirty(ctx, false);
                        ctx.quit();
                    }
                    Focus::ConfirmDiscard => ctx.quit(),
                    _ => self.close_layer(id),
                },
                _ => {}
            }
            return;
        }
        if self.editor_layer == Some(id) {
            match ev.key {
                Key::Tab => {
                    self.cycle_editor_focus(ev.shift);
                    return;
                }
                Key::BackTab => {
                    self.cycle_editor_focus(true);
                    return;
                }
                _ => {}
            }
            match self.focus {
                Focus::EditorName => {
                    self.editor_name.handle_key(ev, ctx.ticks);
                }
                Focus::EditorEcu => {
                    if self.editor_ecu.handle_key(ev.key) && self.editor_ecu.is_open() {
                        self.open_editor_select(bounds);
                    }
                }
                Focus::EditorReceivers => {
                    if self.editor_receivers.handle_key(ev.key) && self.editor_receivers.is_open() {
                        self.open_editor_multi(bounds);
                    }
                }
                Focus::EditorSave => {
                    if self.editor_save.handle_key(ev.key) {
                        self.save_editor(ctx);
                    }
                }
                Focus::EditorCancel => {
                    if self.editor_cancel.handle_key(ev.key) {
                        self.close_layer(id);
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_layer_mouse(&mut self, id: LayerId, m: MouseEvent, ctx: &mut Context) {
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        let Some(rect) = self.layers.get(id).map(|l| l.rect) else {
            return;
        };
        if let Some((mid, menu_idx)) = self.menu_layer
            && mid == id
        {
            let outcome = self.menus[menu_idx].handle_mouse(rect, m);
            match outcome {
                MenuOutcome::Activate(item) => {
                    self.close_layer(id);
                    self.run_top_menu_action(menu_idx, item, ctx);
                }
                MenuOutcome::Close => self.close_layer(id),
                _ => {}
            }
            return;
        }
        if self.context_layer == Some(id) {
            let outcome = self.context_menu.handle_mouse(rect, m);
            match outcome {
                MenuOutcome::Activate(item) => {
                    self.close_layer(id);
                    self.run_context_action(item, ctx);
                }
                MenuOutcome::Close => self.close_layer(id),
                _ => {}
            }
            return;
        }
        if self.inspector_select_layer == Some(id) {
            let layout = self.inspector_select.popup_layout(
                BaseLayout::new(bounds.w, bounds.h).inspector_select,
                bounds,
                8,
                PopupPlacement::Below,
                1,
            );
            let changed = self.inspector_select.handle_mouse_popup(&layout, m);
            let _ = changed;
            if !self.inspector_select.is_open() {
                self.close_layer(id);
            }
            return;
        }
        if self.inspector_multi_layer == Some(id) {
            let layout = self.inspector_multi.popup_layout(
                BaseLayout::new(bounds.w, bounds.h).inspector_multi,
                bounds,
                8,
                PopupPlacement::Below,
                1,
            );
            self.inspector_multi.handle_mouse_popup(&layout, m);
            return;
        }
        if self.editor_select_layer == Some(id) {
            let Some(modal) = self
                .editor_layer
                .and_then(|mid| self.layers.get(mid).map(|l| l.rect))
            else {
                return;
            };
            let layout = self.editor_ecu.popup_layout(
                editor_layout(modal).ecu,
                bounds,
                7,
                PopupPlacement::Below,
                0,
            );
            self.editor_ecu.handle_mouse_popup(&layout, m);
            if !self.editor_ecu.is_open() {
                self.close_layer(id);
            }
            return;
        }
        if self.editor_multi_layer == Some(id) {
            let Some(modal) = self
                .editor_layer
                .and_then(|mid| self.layers.get(mid).map(|l| l.rect))
            else {
                return;
            };
            let layout = self.editor_receivers.popup_layout(
                editor_layout(modal).receivers,
                bounds,
                7,
                PopupPlacement::Below,
                0,
            );
            self.editor_receivers.handle_mouse_popup(&layout, m);
            return;
        }
        if self.palette_layer == Some(id) {
            let layout = palette_layout(rect);
            let outcome = self.palette.handle_mouse(layout.list, m);
            match outcome {
                PaletteOutcome::Activate(item) => {
                    self.close_layer(id);
                    self.run_palette_action(item, ctx);
                }
                PaletteOutcome::Close => self.close_layer(id),
                _ => {}
            }
            return;
        }
        if self.tooltip_layer == Some(id) {
            if matches!(m.kind, MouseKind::Down(_)) {
                self.hide_tooltip();
            }
            return;
        }
        if self.confirm_layer == Some(id) {
            let cl = confirm_layout(rect);
            let inside = |r: Rect| r.contains(m.x, m.y);
            let down = matches!(m.kind, MouseKind::Down(MouseButton::Left));
            if down && inside(cl.save) {
                self.set_focus(Focus::ConfirmSave);
            } else if down && inside(cl.discard) {
                self.set_focus(Focus::ConfirmDiscard);
            } else if down && inside(cl.cancel) {
                self.set_focus(Focus::ConfirmCancel);
            }
            let clicked_save = self.confirm_save.handle_mouse(cl.save, m);
            let clicked_discard = self.confirm_discard.handle_mouse(cl.discard, m);
            let clicked_cancel = self.confirm_cancel.handle_mouse(cl.cancel, m);
            if clicked_save {
                self.set_dirty(ctx, false);
                ctx.quit();
            } else if clicked_discard {
                ctx.quit();
            } else if clicked_cancel {
                self.close_layer(id);
            }
            return;
        }
        if self.editor_layer == Some(id) {
            let ed = editor_layout(rect);
            let inside = |r: Rect| r.contains(m.x, m.y);
            let down = matches!(m.kind, MouseKind::Down(MouseButton::Left));
            if down && inside(ed.name) {
                self.set_focus(Focus::EditorName);
                self.editor_name.touch(ctx.ticks);
            }
            if self.editor_ecu.handle_mouse_field(ed.ecu, m) && self.editor_ecu.is_open() {
                self.set_focus(Focus::EditorEcu);
                self.open_editor_select(bounds);
            } else if down && inside(ed.ecu) {
                self.set_focus(Focus::EditorEcu);
            }
            if self.editor_receivers.handle_mouse_field(ed.receivers, m)
                && self.editor_receivers.is_open()
            {
                self.set_focus(Focus::EditorReceivers);
                self.open_editor_multi(bounds);
            } else if down && inside(ed.receivers) {
                self.set_focus(Focus::EditorReceivers);
            }
            if down && inside(ed.save) {
                self.set_focus(Focus::EditorSave);
            } else if down && inside(ed.cancel) {
                self.set_focus(Focus::EditorCancel);
            }
            if self.editor_save.handle_mouse(ed.save, m) {
                self.save_editor(ctx);
            } else if self.editor_cancel.handle_mouse(ed.cancel, m) {
                self.close_layer(id);
            }
        }
    }

    #[allow(clippy::collapsible_match)]
    fn handle_base_key(&mut self, ev: canvat::KeyEvent, ctx: &mut Context) {
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        if ev.ctrl && !ev.alt && ev.is_ctrl('k') {
            self.open_palette(ctx);
            return;
        }
        if ev.ctrl && !ev.alt && ev.is_ctrl('s') {
            self.set_dirty(ctx, false);
            self.last_action = format!("工程已保存 / Saved {}", self.project);
            return;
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
            self.request_quit(ctx);
            return;
        }
        if !ev.ctrl && !ev.alt && matches!(ev.key, Key::Char('q')) && self.focus == Focus::Pages {
            // 'q' on Pages acts as a shortcut only when not typing elsewhere.
        }
        match self.focus {
            Focus::Pages => {
                self.pages.handle_key(ev.key, false);
            }
            Focus::Filter => {
                let before = self.filter_input.text().to_string();
                if self.filter_input.handle_key(ev, ctx.ticks) && self.filter_input.text() != before
                {
                    self.rebuild_display();
                    self.last_action = format!(
                        "筛选 / Filter: {} · {} 行",
                        self.filter_input.text(),
                        self.display.len()
                    );
                }
            }
            Focus::Table => match self.table.handle_key(ev.key) {
                Some(TableEvent::SelectCell { .. }) => {}
                Some(TableEvent::ActivateCell { .. }) => self.open_editor(ctx),
                Some(TableEvent::Cancel) => self.set_focus(Focus::Pages),
                Some(TableEvent::Scrolled) => {}
                _ => {}
            },
            Focus::ReportTabs => {
                if self.report_tabs.handle_key(ev.key, true) {
                    let name = REPORT_TABS[self.report_tabs.selected()];
                    self.last_action = format!("报告标签 / Report tab: {name}");
                }
            }
            Focus::InspectorSelect => {
                if self.inspector_select.handle_key(ev.key) && self.inspector_select.is_open() {
                    self.open_inspector_select(bounds);
                }
            }
            Focus::InspectorMulti => {
                if self.inspector_multi.handle_key(ev.key) && self.inspector_multi.is_open() {
                    self.open_inspector_multi(bounds);
                }
            }
            _ => {}
        }
    }

    fn handle_table_mouse_event(
        &mut self,
        event: TableEvent,
        m: MouseEvent,
        bounds: Rect,
        ctx: &mut Context,
    ) {
        match event {
            TableEvent::SelectCell { .. } => {}
            TableEvent::ActivateCell { .. } => {
                self.set_focus(Focus::Table);
                self.open_editor(ctx);
            }
            TableEvent::ContextMenu { .. } => {
                self.set_focus(Focus::Table);
                let anchor = Rect::new(m.x, m.y, 1, 1);
                self.open_context_menu(anchor, bounds);
            }
            TableEvent::SortChanged { col, ascending } => {
                let _ = (col, ascending);
                self.rebuild_display();
                self.last_action = format!(
                    "按列 {} 排序 / Sorted column {} ({})",
                    col + 1,
                    col + 1,
                    if ascending { "ASC" } else { "DESC" }
                );
            }
            TableEvent::SortCleared { col } => {
                self.rebuild_display();
                self.last_action = format!("取消排序 / Sort cleared (column {})", col + 1);
            }
            TableEvent::ColumnResized { col, width } => {
                self.last_action = format!("列 {} 宽度 / Width = {}", col + 1, width);
            }
            TableEvent::HeaderClick { col } => {
                self.last_action = format!("表头点击 / Header {}", col + 1);
            }
            TableEvent::Scrolled => {}
            TableEvent::Cancel => {}
        }
    }

    fn handle_base_mouse(&mut self, m: MouseEvent, ctx: &mut Context) {
        let layout = BaseLayout::new(ctx.width, ctx.height);
        if layout.menu.is_empty() {
            return;
        }
        let bounds = Rect::new(0, 0, ctx.width, ctx.height);
        let down = matches!(m.kind, MouseKind::Down(MouseButton::Left));

        // Keep forwarding events to an active table scrollbar/column-resize
        // drag even when the pointer leaves the table area.
        if self.table.is_dragging() {
            if let Some(event) = self.table.handle_mouse(layout.table, m) {
                self.handle_table_mouse_event(event, m, bounds, ctx);
            }
            let table_layout = self.table.layout(layout.table);
            ctx.set_cursor(self.table.pointer_shape_at(&table_layout, m.x, m.y));
            return;
        }

        // Pointer shape.
        let over_input = layout.filter.contains(m.x, m.y);
        let over_table_resize = layout.table.contains(m.x, m.y) && {
            let table_layout = self.table.layout(layout.table);
            matches!(
                self.table.pointer_shape_at(&table_layout, m.x, m.y),
                PointerShape::ResizeHorizontal
            )
        };
        let over_click = layout.menu.contains(m.x, m.y)
            || layout.left.contains(m.x, m.y)
            || layout.table.contains(m.x, m.y)
            || layout.inspector_select.contains(m.x, m.y)
            || layout.inspector_multi.contains(m.x, m.y)
            || layout.report_tabs.contains(m.x, m.y)
            || layout.tip_anchor.contains(m.x, m.y);
        ctx.set_cursor(if over_input {
            PointerShape::IBeam
        } else if over_table_resize {
            PointerShape::ResizeHorizontal
        } else if over_click {
            PointerShape::Hand
        } else {
            PointerShape::Arrow
        });

        // Tooltip hotspot.
        let over_tip = layout.tip_anchor.contains(m.x, m.y);
        if over_tip && matches!(m.kind, MouseKind::Move) {
            self.show_tooltip(bounds, layout.tip_anchor);
        } else if !over_tip && matches!(m.kind, MouseKind::Move) {
            self.hide_tooltip();
        }

        // Menu bar.
        let mb = self.menu_bar.handle_mouse(layout.menu, m);
        match mb {
            MenuBarOutcome::Open(idx) => {
                self.set_focus(Focus::MenuBar);
                self.open_top_menu(idx, bounds);
                return;
            }
            MenuBarOutcome::Switch(idx) => {
                self.set_focus(Focus::MenuBar);
                self.open_top_menu(idx, bounds);
                return;
            }
            MenuBarOutcome::Close => {
                if let Some((id, _)) = self.menu_layer.take() {
                    let _ = self.layers.close(id);
                }
            }
            _ => {}
        }

        // Page list.
        if layout.left.contains(m.x, m.y) {
            if down && layout.pages.contains(m.x, m.y) {
                self.set_focus(Focus::Pages);
            }
            if let Some(idx) = self.pages.hit(layout.pages, m.x, m.y)
                && down
            {
                self.pages.select(idx);
                self.last_action = format!("页面 / Page: {}", PAGE_TITLES[idx]);
                return;
            }
        }

        // Filter input.
        if down && layout.filter.contains(m.x, m.y) {
            self.set_focus(Focus::Filter);
            self.filter_input.touch(ctx.ticks);
        }

        // Report tabs.
        if down && layout.report_tabs.contains(m.x, m.y) {
            self.set_focus(Focus::ReportTabs);
        }
        self.report_tabs.handle_mouse(layout.report_tabs, m);

        // Inspector dropdowns.
        if self
            .inspector_select
            .handle_mouse_field(layout.inspector_select, m)
            && self.inspector_select.is_open()
        {
            self.set_focus(Focus::InspectorSelect);
            self.open_inspector_select(bounds);
        } else if down && layout.inspector_select.contains(m.x, m.y) {
            self.set_focus(Focus::InspectorSelect);
        }
        if self
            .inspector_multi
            .handle_mouse_field(layout.inspector_multi, m)
            && self.inspector_multi.is_open()
        {
            self.set_focus(Focus::InspectorMulti);
            self.open_inspector_multi(bounds);
        } else if down && layout.inspector_multi.contains(m.x, m.y) {
            self.set_focus(Focus::InspectorMulti);
        }

        // Table.
        if click_in_table(&layout, m) {
            if down {
                self.set_focus(Focus::Table);
            }
            if let Some(event) = self.table.handle_mouse(layout.table, m) {
                self.handle_table_mouse_event(event, m, bounds, ctx);
            }
        }
    }
}

fn click_in_table(layout: &BaseLayout, m: MouseEvent) -> bool {
    if layout.table.contains(m.x, m.y) {
        return true;
    }
    if m.kind == MouseKind::Move || layout.table.is_empty() {
        return false;
    }
    false
}

impl App for RoxyLikeApp {
    fn update(&mut self, ctx: &mut Context, event: Event) {
        if self.wake.is_none() {
            self.wake = Some(ctx.repaint_handle());
        }
        self.sync_title(ctx);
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
                            self.handle_layer_key(id, ev, ctx);
                            return;
                        }
                    }
                }
                self.handle_base_key(ev, ctx);
            }
            Event::Mouse(m) => {
                let bounds = Rect::new(0, 0, ctx.width, ctx.height);
                loop {
                    if self.layers.is_empty() {
                        break;
                    }
                    match self.layers.route_mouse(m) {
                        OverlayRoute::Layer(id) => {
                            self.handle_layer_mouse(id, m, ctx);
                            return;
                        }
                        OverlayRoute::Consumed => return,
                        OverlayRoute::Closed(closed) => {
                            self.handle_closed(closed);
                            return;
                        }
                        OverlayRoute::ClosedPassThrough(closed) => {
                            self.handle_closed(closed);
                        }
                        OverlayRoute::Base => break,
                    }
                }
                if ctx.width >= MIN_W && ctx.height >= MIN_H {
                    self.handle_base_mouse(m, ctx);
                }
                let _ = bounds;
            }
            Event::Paste(text) => match self.focus {
                Focus::Filter => {
                    self.filter_input.paste(&text);
                    self.filter_input.touch(ctx.ticks);
                    self.rebuild_display();
                    self.last_action = format!(
                        "筛选 / Filter: {} · {} 行",
                        self.filter_input.text(),
                        self.display.len()
                    );
                }
                Focus::EditorName => {
                    self.editor_name.paste(&text);
                    self.editor_name.touch(ctx.ticks);
                }
                _ => {}
            },
            Event::Composition(text) => match self.focus {
                Focus::EditorName => {
                    self.editor_name.set_composition(text.unwrap_or_default());
                    self.editor_name.touch(ctx.ticks);
                }
                Focus::Filter => {
                    self.filter_input.set_composition(text.unwrap_or_default());
                    self.filter_input.touch(ctx.ticks);
                }
                _ => {}
            },
            Event::FilesDropped(paths) => {
                self.last_action = format!(
                    "拖入 / Dropped {} 个文件: {}",
                    paths.len(),
                    paths
                        .iter()
                        .filter_map(|p| p.file_name().and_then(|s| s.to_str()))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            Event::Blur => {
                self.table.cancel_drag();
                ctx.reset_cursor();
                let closed = self.layers.on_blur();
                for c in closed {
                    self.handle_closed(c);
                }
                self.hide_tooltip();
            }
            Event::Resize(w, h) => {
                let bounds = Rect::new(0, 0, w, h);
                let closed = self.layers.on_resize(bounds);
                for c in closed {
                    self.handle_closed(c);
                }
            }
            Event::CloseRequested => {
                if self.dirty {
                    if self.confirm_layer.is_none() {
                        self.open_confirm(ctx);
                    }
                    ctx.cancel_close();
                }
            }
            Event::Wake | Event::Tick => {
                self.ticks = ctx.ticks;
                self.drain_task();
            }
        }
    }

    fn draw(&mut self, view: &mut View<'_>) {
        draw_ui(self, view);
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn base_control_styles() -> (ControlStyle, ControlStyle, PopupStyle) {
    let button = ControlStyle::new(Style::new().fg(BRIGHT).bg(BTN_BG).bold())
        .hover(Style::new().fg(BRIGHT).bg(BTN_HOVER).bold())
        .active(Style::new().fg(HEADER_BG).bg(CYAN).bold())
        .focused(Style::new().fg(HEADER_BG).bg(CYAN).bold().underline())
        .disabled(Style::new().fg(DIM).bg(PANEL).dim());
    let field = ControlStyle::new(Style::new().fg(TEXT).bg(INPUT_BG).bold())
        .hover(Style::new().fg(BRIGHT).bg(SELECT_BG).bold())
        .active(Style::new().fg(HEADER_BG).bg(AMBER).bold())
        .focused(Style::new().fg(BRIGHT).bg(SELECT_BG).bold().underline())
        .disabled(Style::new().fg(DIM).bg(PANEL).dim());
    let popup = PopupStyle {
        background: Style::new().bg(DIALOG_BG).fg(TEXT),
        border: Line::medium(CYAN),
        text: Style::new().fg(TEXT),
        hover: Style::new().fg(BRIGHT).bg(BTN_HOVER).bold(),
        selected: Style::new().fg(HEADER_BG).bg(CYAN).bold(),
        disabled: Style::new().fg(DIM).dim(),
        muted: Style::new().fg(MUTED).dim(),
        section: Style::new().fg(CYAN).bold(),
        separator: Style::new().fg(CYAN).dim(),
        danger: Style::new().fg(RED).bold(),
    };
    (button, field, popup)
}

fn menu_bar_style() -> ControlStyle {
    ControlStyle::new(Style::new().fg(BRIGHT).bg(HEADER_BG).bold())
        .hover(Style::new().fg(BRIGHT).bg(BTN_HOVER).bold())
        .active(Style::new().fg(HEADER_BG).bg(AMBER).bold())
        .focused(Style::new().fg(BRIGHT).bg(BTN_HOVER).bold().underline())
}

fn table_style() -> TableStyle {
    TableStyle {
        header_style: Style::new().fg(BRIGHT).bg(HEADER_BG).bold(),
        header_sort_style: Style::new().fg(HEADER_BG).bg(AMBER).bold(),
        row_style: Style::new().bg(TABLE_BG),
        row_alt_style: Style::new().bg(PANEL),
        selected_row_style: Style::new().fg(BRIGHT).bg(ROW_SEL),
        selected_cell_style: Style::new().fg(AMBER).bg(ROW_SEL).bold().underline(),
        scrollbar_track_style: Style::new().fg(DIM).bg(TABLE_BG),
        scrollbar_thumb_style: Style::new().fg(CYAN).bg(TABLE_BG).bold(),
        vertical_lines: true,
        vertical_body_lines: false,
        vertical_line: Line::thin(BORDER),
    }
}

fn cell_text(row: &RowData, col: usize) -> String {
    match col {
        0 => format!("{:04X}", row.id),
        1 => row.name.clone(),
        2 => row.dlc.to_string(),
        3 => row.cycle.to_string(),
        4 => row.signal.clone(),
        5 => row.sender.clone(),
        6 => row.receivers.clone(),
        7 => row.note.clone(),
        _ => String::new(),
    }
}

fn draw_ui(app: &mut RoxyLikeApp, view: &mut View<'_>) {
    let w = view.width();
    let h = view.height();
    view.fill_gradient_v(view.rect(), BG_TOP, BG_BOTTOM);
    if w < MIN_W || h < MIN_H {
        view.fill_bg(view.rect(), BG_TOP);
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
            if w >= 46 {
                view.print_aligned(0, h / 2, w, &hint, Align::Center, st(MUTED));
            }
        }
        return;
    }

    let layout = BaseLayout::new(w, h);
    let (button_style, field_style, popup_style) = base_control_styles();
    let table_style = table_style();

    // Top menu bar.
    view.fill_char(layout.menu, ' ', Style::new().bg(HEADER_BG));
    app.menu_bar.render(view, layout.menu, &menu_bar_style());
    let brand = " ROXY-like · ARXML Workbench";
    let bw = text_width(brand);
    if w > bw + 36 {
        view.print(w - bw - 1, 0, brand, st(HEADER_MUTED).bold());
    }

    // Toolbar: filter input + background task progress.
    view.fill_char(layout.toolbar, ' ', Style::new().bg(PANEL_ALT));
    view.print(1, 1, " 筛选 Filter: ", st(MUTED));
    let cursor_style = if app.focus == Focus::Filter {
        Style::new().fg(INPUT_BG).bg(CYAN).bold()
    } else {
        Style::new().fg(BG_TOP).bg(MUTED).bold()
    };
    let filter_opts = TextInputOptions::default()
        .styles(
            st(TEXT).bold(),
            Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
            st(DIM),
            cursor_style,
        )
        .placeholder("输入帧/信号/ECU 过滤…")
        .cursor_shape(CursorShape::Block)
        .blink_half_period(5)
        .background(Style::new().bg(INPUT_BG));
    let focus_dummy = app.focus;
    let _ = focus_dummy;
    app.filter_input
        .render(view, layout.filter, app.ticks, &filter_opts);
    if layout.progress.x >= 8 {
        view.print(layout.progress.x.saturating_sub(6), 1, " 任务 ", st(MUTED));
    }
    let progress_opts = ProgressOptions::default()
        .styles(
            Style::new().fg(CYAN).bg(INPUT_BG).bold(),
            Style::new().fg(BORDER).bg(INPUT_BG),
            Style::new().fg(BRIGHT).bg(INPUT_BG).bold(),
        )
        .chars('█', '░');
    app.task_progress
        .render(view, layout.progress, &progress_opts);

    // Panels.
    for panel in [layout.left, layout.inspector, layout.report] {
        view.fill_bg(panel, PANEL);
        view.outline(panel, Line::thin(BORDER));
    }

    // Left pages.
    section_title(view, layout.left.x + 2, layout.left.y + 1, "页面", "PAGES");
    let page_rows = layout.pages.h;
    let mut pages = app.pages.clone();
    pages.set_viewport(page_rows);
    {
        let mut pv = view.region(layout.pages);
        for idx in pages.visible_range() {
            let row = (idx - pages.offset()) as u16;
            let selected = idx == pages.selected();
            let style = if selected {
                Style::new().fg(HEADER_BG).bg(CYAN).bold()
            } else {
                st(MUTED)
            };
            let label = format!(" {} {}", if selected { "▸" } else { " " }, PAGE_TITLES[idx]);
            pv.print_clipped(0, row, layout.pages.w, &label, style);
        }
    }

    // Table.
    draw_table(app, view, layout.table, &table_style);

    // Inspector.
    let ix = layout.inspector.x + 2;
    let iy = layout.inspector.y + 1;
    section_title(view, ix, iy, "属性", "INSPECTOR");
    view.print(
        layout.tip_anchor.x,
        layout.tip_anchor.y,
        "?",
        st(AMBER).bold(),
    );
    if let Some(row) = app.selected_row() {
        view.print_clipped(
            ix,
            iy + 1,
            layout.inspector.w.saturating_sub(4),
            &format!("行 Row {}", app.table.selected_row().unwrap_or(0) + 1),
            st(MUTED),
        );
        view.print_clipped(
            ix,
            iy + 2,
            layout.inspector.w.saturating_sub(4),
            &format!("{} · {}", row.name, row.sender),
            st(TEXT).bold(),
        );
        view.print_clipped(
            ix,
            iy + 3,
            layout.inspector.w.saturating_sub(4),
            &row.note,
            st(DIM),
        );
    } else {
        view.print(ix, iy + 1, "未选择 / No selection", st(MUTED));
    }
    view.print(ix, layout.inspector.y + 5, " ECU 下拉 / Select", st(MUTED));
    app.inspector_select
        .render_field(view, layout.inspector_select, "选择 ECU…", &field_style);
    view.print(
        ix,
        layout.inspector.y + 8,
        " 接收 ECU / Receivers",
        st(MUTED),
    );
    app.inspector_multi.render_field(
        view,
        layout.inspector_multi,
        "选择接收者…",
        "全部 ECU / All",
        &field_style,
    );
    view.print_clipped(
        ix,
        layout.inspector.y + 10,
        layout.inspector.w.saturating_sub(4),
        &format!("已选 / Checked: {}", app.inspector_multi.checked_count()),
        st(DIM),
    );

    // Report tabs + body.
    app.report_tabs
        .render(view, layout.report_tabs, &field_style);
    draw_report(app, view, layout.report_body);

    // Footer help/status rows.
    let footer_y = h - 2;
    view.fill_char(
        Rect::new(0, footer_y, w, 1),
        ' ',
        Style::new().bg(FOOTER_BG),
    );
    view.print_clipped(
        1,
        footer_y,
        w.saturating_sub(2),
        "Tab 焦点  Enter 编辑/激活  Ctrl+K 命令面板  右键 菜单  Esc 关闭浮层  Tab 可在弹层内导航",
        st(MUTED),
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
            ("   焦点 Focus: ", st(DIM)),
            (focus_name(app.focus), st(CYAN).bold()),
            ("   ", st(DIM)),
            (
                if app.dirty {
                    "已修改 DIRTY"
                } else {
                    "已保存 SAVED"
                },
                if app.dirty {
                    st(AMBER).bold()
                } else {
                    st(GREEN)
                },
            ),
        ],
    );
    let right = format!("{}×{} 格 · {} 行", w, h, app.display.len());
    let rw = text_width(&right);
    if w > rw + 58 {
        view.print(w - rw - 1, status_y, &right, st(DIM));
    }

    // Overlay layers.
    let bounds = Rect::new(0, 0, w, h);
    let layers: Vec<_> = app.layers.layers().to_vec();
    for layer in &layers {
        layer
            .policy
            .backdrop
            .apply_for_layer(view, bounds, layer.rect);
        draw_overlay_layer(
            app,
            view,
            layer,
            layout,
            bounds,
            &button_style,
            &field_style,
            &popup_style,
        );
    }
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

fn draw_table(app: &mut RoxyLikeApp, view: &mut View<'_>, rect: Rect, style: &TableStyle) {
    view.fill_bg(rect, TABLE_BG);
    let layout = app.table.layout(rect);
    // Row backgrounds (selected row > alternating stripe, full table width).
    app.table.render_rows(view, &layout, style);
    let columns = app.table.columns().to_vec();
    let visible_cols = app.table.visible_columns(&layout);
    for row in app.table.visible_rows() {
        let Some(&master) = app.display.get(row) else {
            continue;
        };
        let data = &app.rows[master];
        for &col in &visible_cols {
            let Some(cr) = app.table.cell_rect(&layout, row, col) else {
                continue;
            };
            let text = cell_text(data, col);
            let text = format!(" {text} ");
            let text = TableState::clip_text(&text, cr.w);
            let base = Style::new().fg(TEXT);
            let cell_style = app.table.cell_style(row, col, base, style);
            let align = columns.get(col).map(|c| c.align).unwrap_or(Align::Left);
            view.print_aligned(cr.x, cr.y, cr.w, &text, align, cell_style);
        }
    }
    app.table.render_header(view, &layout, style);
    app.table.render_scrollbars(view, &layout, style);
    // Thin separator lines drawn as cells? boundary rules are separate layer.
    view.outline(rect, Line::thin(BORDER));
}

fn draw_report(app: &mut RoxyLikeApp, view: &mut View<'_>, body: Rect) {
    if body.is_empty() {
        return;
    }
    let mut y = body.y;
    let row = app.selected_row().cloned();
    match app.report_tabs.selected() {
        0 => {
            view.print_clipped(
                body.x,
                y,
                body.w,
                &format!("工程 / Project: {}", app.project),
                st(TEXT).bold(),
            );
            y += 1;
            if y < body.bottom() {
                view.print_clipped(
                    body.x,
                    y,
                    body.w,
                    &format!(
                        "已加载 / Loaded {} 行 · 当前显示 / Shown {} 行 · 筛选 / Filter: {}",
                        app.rows.len(),
                        app.display.len(),
                        app.filter_input.text()
                    ),
                    st(MUTED),
                );
            }
            y += 1;
            if y < body.bottom() {
                let detail = row
                    .as_ref()
                    .map(|r| {
                        format!(
                            "选择 / Selected: {} ({}) — {}",
                            r.name, r.sender, r.receivers
                        )
                    })
                    .unwrap_or_else(|| "选择 / Selected: —".into());
                view.print_clipped(body.x, y, body.w, &detail, st(DIM));
            }
            y += 1;
            if y < body.bottom() {
                view.print_clipped(
                    body.x,
                    y,
                    body.w,
                    &format!("最近操作 / Last: {}", app.last_action),
                    st(MUTED),
                );
            }
        }
        1 => {
            view.print_clipped(
                body.x,
                y,
                body.w,
                "校验 / Validation: 0 错误 errors · 2 警告 warnings",
                st(GREEN).bold(),
            );
            y += 1;
            if y < body.bottom() {
                view.print_clipped(
                    body.x,
                    y,
                    body.w,
                    "警告: 2 个信号周期为 0 / 2 signals have cycle 0",
                    st(AMBER),
                );
            }
            y += 1;
            if y < body.bottom() {
                view.print_clipped(
                    body.x,
                    y,
                    body.w,
                    &format!("最近操作 / Last: {}", app.last_action),
                    st(MUTED),
                );
            }
        }
        _ => {
            view.print_clipped(
                body.x,
                y,
                body.w,
                "导出 / Export: CSV · ARXML · FIBEX · DBC",
                st(TEXT).bold(),
            );
            y += 1;
            if y < body.bottom() {
                view.print_clipped(body.x, y, body.w, "通过顶部 导出 菜单调用 Windows 原生保存对话框 / Use the Export menu for native save dialogs", st(MUTED));
            }
            y += 1;
            if y < body.bottom() {
                view.print_clipped(
                    body.x,
                    y,
                    body.w,
                    "取消不会产生错误或状态残留 / Cancel is side-effect free",
                    st(DIM),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_overlay_layer(
    app: &mut RoxyLikeApp,
    view: &mut View<'_>,
    layer: &canvat::OverlayLayer<Focus>,
    base: BaseLayout,
    bounds: Rect,
    button_style: &ControlStyle,
    field_style: &ControlStyle,
    popup_style: &PopupStyle,
) {
    let id = layer.id;
    let rect = layer.rect;
    if let Some((_, idx)) = app.menu_layer
        && app.menu_layer.is_some_and(|(mid, _)| mid == id)
    {
        app.menus[idx].render(view, rect, popup_style);
        return;
    }
    if app.context_layer == Some(id) {
        app.context_menu.render(view, rect, popup_style);
        return;
    }
    if app.inspector_select_layer == Some(id) {
        let layout = app.inspector_select.popup_layout(
            base.inspector_select,
            bounds,
            8,
            PopupPlacement::Below,
            1,
        );
        app.inspector_select
            .render_popup(view, layout.rect, popup_style);
        return;
    }
    if app.inspector_multi_layer == Some(id) {
        let layout = app.inspector_multi.popup_layout(
            base.inspector_multi,
            bounds,
            8,
            PopupPlacement::Below,
            1,
        );
        app.inspector_multi
            .render_popup(view, layout.rect, popup_style);
        return;
    }
    if app.editor_select_layer == Some(id) {
        if let Some(modal) = app
            .editor_layer
            .and_then(|mid| app.layers.get(mid).map(|l| l.rect))
        {
            let layout = app.editor_ecu.popup_layout(
                editor_layout(modal).ecu,
                bounds,
                7,
                PopupPlacement::Below,
                0,
            );
            app.editor_ecu.render_popup(view, layout.rect, popup_style);
        }
        return;
    }
    if app.editor_multi_layer == Some(id) {
        if let Some(modal) = app
            .editor_layer
            .and_then(|mid| app.layers.get(mid).map(|l| l.rect))
        {
            let layout = app.editor_receivers.popup_layout(
                editor_layout(modal).receivers,
                bounds,
                7,
                PopupPlacement::Below,
                0,
            );
            app.editor_receivers
                .render_popup(view, layout.rect, popup_style);
        }
        return;
    }
    if app.palette_layer == Some(id) {
        let pl = palette_layout(rect);
        view.fill_char(rect, ' ', Style::new().bg(DIALOG_BG));
        view.outline(rect, Line::medium(CYAN));
        view.print(
            rect.x + 2,
            rect.y + 1,
            "命令面板 / Command Palette",
            st(CYAN).bold(),
        );
        let options = TextInputOptions::default()
            .styles(
                st(TEXT).bold(),
                Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
                st(DIM),
                Style::new().fg(INPUT_BG).bg(CYAN).bold(),
            )
            .placeholder("输入命令名称… / Type a command…")
            .cursor_shape(CursorShape::Block)
            .blink_half_period(5)
            .background(Style::new().bg(INPUT_BG));
        let _ = app
            .palette
            .input_mut()
            .render(view, pl.input, app.ticks, &options);
        app.palette.set_viewport(pl.list.h);
        app.palette.render(view, pl.list, popup_style);
        return;
    }
    if app.tooltip_layer == Some(id) {
        view.fill_char(rect, ' ', Style::new().bg(DIALOG_BG));
        view.outline(rect, Line::thin(AMBER));
        view.print(
            rect.x + 2,
            rect.y + 1,
            "按 Enter 或双击编辑当前帧。",
            st(TEXT),
        );
        view.print(
            rect.x + 2,
            rect.y + 2,
            "Enter / double-click to edit the frame.",
            st(MUTED),
        );
        return;
    }
    if app.confirm_layer == Some(id) {
        view.fill_char(rect, ' ', Style::new().bg(DIALOG_BG));
        view.outline(rect, Line::medium(AMBER));
        view.print(
            rect.x + 2,
            rect.y + 1,
            "未保存的更改 / Unsaved changes",
            st(AMBER).bold(),
        );
        view.print_clipped(
            rect.x + 3,
            rect.y + 3,
            rect.w.saturating_sub(6),
            "工程有未保存的修改，退出前要保存吗？",
            st(TEXT),
        );
        view.print_clipped(
            rect.x + 3,
            rect.y + 4,
            rect.w.saturating_sub(6),
            "Save changes before quitting?",
            st(MUTED),
        );
        let cl = confirm_layout(rect);
        app.confirm_save
            .render(view, cl.save, "保存 Save", button_style);
        app.confirm_discard
            .render(view, cl.discard, "放弃 Discard", button_style);
        app.confirm_cancel
            .render(view, cl.cancel, "取消 Cancel", button_style);
        return;
    }
    if app.editor_layer == Some(id) {
        view.fill_char(rect, ' ', Style::new().bg(DIALOG_BG));
        view.outline(rect, Line::medium(CYAN));
        let ed = editor_layout(rect);
        view.print(
            rect.x + 2,
            rect.y + 1,
            "编辑帧 / Edit Frame",
            st(CYAN).bold(),
        );
        view.print(rect.x + 3, rect.y + 3, "名称 / Name", st(MUTED));
        let input_opts = TextInputOptions::default()
            .styles(
                st(TEXT).bold(),
                Style::new().fg(BRIGHT).bg(SELECT_BG).bold(),
                st(DIM),
                Style::new().fg(INPUT_BG).bg(CYAN).bold(),
            )
            .placeholder("帧名称 / Frame name…")
            .cursor_shape(CursorShape::Block)
            .blink_half_period(5)
            .background(Style::new().bg(INPUT_BG));
        let _ = app
            .editor_name
            .render(view, ed.name, app.ticks, &input_opts);
        view.print(rect.x + 3, rect.y + 6, "发送 ECU / Sender ECU", st(MUTED));
        app.editor_ecu
            .render_field(view, ed.ecu, "选择 ECU…", field_style);
        view.print(rect.x + 3, rect.y + 9, "接收者 / Receivers", st(MUTED));
        app.editor_receivers.render_field(
            view,
            ed.receivers,
            "选择接收者…",
            "全部 ECU / All",
            field_style,
        );
        view.print_clipped(
            rect.x + 3,
            rect.y + 11,
            rect.w.saturating_sub(6),
            &format!(
                "接收者已选 / Receivers checked: {}",
                app.editor_receivers.checked_count()
            ),
            st(DIM),
        );
        app.editor_save
            .render(view, ed.save, "保存 Save", button_style);
        app.editor_cancel
            .render(view, ed.cancel, "取消 Cancel", button_style);
        view.print_clipped(
            rect.x + 3,
            rect.bottom().saturating_sub(4),
            rect.w.saturating_sub(6),
            "Tab 切换字段 · Enter 打开下拉/勾选 · Esc 关闭",
            st(DIM),
        );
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
    println!("canvat ROXY-like P0 acceptance demo");
    println!(
        "usage: cargo run --example roxy_like -- [--window | --terminal | --dump] [--size=WxH]"
    );
    println!("  --window      run in a native Win32 Direct2D window (default when available)");
    println!("  --terminal    run in the terminal (TUI)");
    println!("  --dump        render one frame as plain text and exit");
    println!("  --size=WxH    startup grid size (default 120x34, minimum 90x26)");
    println!("  -h, --help    show this help");
    println!(
        "controls: Tab focus, type filter, arrows navigate, Enter edit/activate, Ctrl+K palette, right-click menu, Esc close"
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
    let mut size = (DEFAULT_W, DEFAULT_H);
    for arg in &args {
        match arg.as_str() {
            "--window" | "-w" => mode = Mode::Window,
            "--terminal" | "-t" => mode = Mode::Terminal,
            "--dump" => mode = Mode::Dump,
            "--help" | "-h" => {
                help();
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
                let app = RoxyLikeApp::new();
                let cfg = canvat::RuntimeConfig::default().tick_rate(Duration::from_secs(3600));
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
                let app = RoxyLikeApp::new();
                let cfg = canvat::WindowConfig::new(
                    "ROXY-like — roxy-demo — 通信矩阵工作台",
                    size.0,
                    size.1,
                )
                .min_size(MIN_W, MIN_H)
                .icon_path(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("assets")
                        .join("roxy_like.ico"),
                )
                // Long tick: background progress updates arrive through the
                // wake handle (Event::Wake), not through periodic ticks.
                .tick_rate(Duration::from_secs(3600))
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

fn run_dump(w: u16, h: u16) {
    let w = w.max(MIN_W);
    let h = h.max(MIN_H);
    let mut app = RoxyLikeApp::new();
    app.table.select_row(0);
    app.table.select_cell(0, 0);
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
