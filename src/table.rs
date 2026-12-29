//! Virtualized data table geometry, scrolling, selection and hit-testing.
//!
//! [`TableState`] owns column definitions, row count, vertical/horizontal
//! scroll, row/cell selection and sort state. Content remains application
//! drawn: use [`TableState::layout`], [`TableState::visible_rows`],
//! [`TableState::cell_span`] / [`TableState::row_rect`] and the provided
//! [`TableState::render_rows`] / [`TableState::render_cell_text`] /
//! [`TableState::render_header`] / [`TableState::render_scrollbars`] helpers
//! to draw only visible rows and columns (10,000+ rows are fine).
//! [`TableState::cell_rect`] returns the clipped visible rectangle; use
//! [`TableState::cell_span`] / [`TableState::column_span`] /
//! [`TableState::header_cell_span`] (or [`TableState::render_cell_text`]) when
//! drawing text so clipped columns scroll/align against their full width. [`TableStyle`] owns alternating row
//! backgrounds (`row_style` / `row_alt_style`), selected row/cell styles and
//! default header-only vertical column/edge rules (`vertical_lines`,
//! `vertical_body_lines`, `vertical_line`) drawn on cell boundaries through
//! the rule layer. With scrollbar reservation enabled, the vertical lane width
//! is reserved as before while the bottom horizontal lane is reserved and
//! drawn only when scrollable columns actually overflow `body_w`; fitting
//! columns reclaim that row for `body`/`vbar`, and `reserve_scrollbars(false)`
//! reserves neither lane.
//!
//! # Auto-fitting columns
//!
//! Hosts measure each column's widest cell text (including custom cell padding
//! and using [`text_width`] for CJK/wide text) and store the
//! values with [`TableState::set_column_content_width`] /
//! [`TableState::set_column_content_widths`]. [`TableState::auto_fit_column`]
//! and [`TableState::auto_fit_columns`] then fit each column to the larger of
//! its stored content width and its header title width (including the 2-cell
//! ` ↑` / ` ↓` sort arrow when that column is sorted), clamped to the column's
//! `min_width` / `max_width`. The stored widths are also used when the user
//! double-clicks a resizable header divider, which auto-fits the column to the
//! left of that divider without toggling sort or selecting a cell. Recompute
//! and store the widths again whenever the row data changes (for example after
//! reloading a trace/table), then call [`TableState::auto_fit_columns`].
//!
//! ```
//! use canvat::{TableColumn, TableState, text_width};
//!
//! let rows = [["SPX", "421.50"], ["QQQ", "512.25"]];
//! let mut table = TableState::new(vec![
//!     TableColumn::new("Symbol", 12).min_width(3).max_width(12),
//!     TableColumn::new("Price", 12).right().min_width(3).max_width(12),
//! ]);
//! table.set_row_count(rows.len());
//! let content_widths = [0, 1].map(|col| {
//!     rows.iter()
//!         .map(|row| text_width(row[col]))
//!         .max()
//!         .unwrap_or(0)
//! });
//! table.set_column_content_widths(content_widths);
//! assert!(table.auto_fit_columns());
//! assert_eq!(table.columns()[0].width, 6); // "Symbol"
//! assert_eq!(table.columns()[1].width, 6); // "421.50"
//! ```
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Rect, TableColumn, TableState, Theme};
//!
//! let columns = vec![
//!     TableColumn::new("Symbol", 10),
//!     TableColumn::new("Price", 10).right(),
//! ];
//! let mut table = TableState::new(columns);
//! table.set_row_count(1_000);
//! let style = Theme::roxy().table;
//!
//! let mut buf = Buffer::new(40, 8);
//! let mut view = buf.view();
//! let layout = table.layout(Rect::new(0, 0, 40, 8));
//! table.render_rows(&mut view, &layout, &style);
//! table.render_header(&mut view, &layout, &style);
//! table.render_scrollbars(&mut view, &layout, &style);
//!
//! // Only visible rows are materialized; application draws each cell's text.
//! for row in table.visible_rows() {
//!     table.render_cell_text(&mut view, &layout, row, 0, "SPX", style.row_style);
//! }
//! assert_eq!(table.visible_rows().count(), layout.body.h as usize);
//! assert!(!layout.vbar.is_empty());
//! ```

use std::ops::Range;

use crate::app::{Context, Key, MouseButton, MouseEvent, MouseKind, PointerShape};
use crate::buffer::{View, char_width, text_width};
use crate::color::Color;
use crate::lines::Line;
use crate::rect::{Align, Rect};
use crate::scrollbar::ScrollbarStyle;
use crate::style::{Mods, Style};
use crate::widgets::ScrollState;

const HEADER_RESIZE_HALF_WIDTH: f32 = 0.5;

/// One table column definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    /// Header label.
    pub title: String,
    /// Current width in cells.
    pub width: u16,
    /// Minimum width when resizing.
    pub min_width: u16,
    /// Maximum width when resizing.
    pub max_width: u16,
    /// Cell content / header alignment.
    pub align: Align,
    /// Whether clicking the header sorts/toggles this column.
    pub sortable: bool,
    /// Whether the column can be resized by dragging its header edge.
    pub resizable: bool,
}

impl TableColumn {
    /// Create a left-aligned, sortable, resizable column with `width` cells.
    pub fn new(title: impl Into<String>, width: u16) -> Self {
        let width = width.max(1);
        Self {
            title: title.into(),
            width,
            min_width: 3.min(width),
            max_width: u16::MAX,
            align: Align::Left,
            sortable: true,
            resizable: true,
        }
    }

    /// Set alignment.
    pub const fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Right-align content.
    pub const fn right(self) -> Self {
        self.align(Align::Right)
    }

    /// Set whether the column is sortable.
    pub const fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    /// Set whether the column is resizable.
    pub const fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Set minimum resize width.
    pub const fn min_width(mut self, width: u16) -> Self {
        self.min_width = if width == 0 { 1 } else { width };
        self
    }

    /// Set maximum resize width.
    pub const fn max_width(mut self, width: u16) -> Self {
        self.max_width = if width == 0 { 1 } else { width };
        self
    }
}

/// Horizontal clipping geometry for a visible table column, header cell or
/// data cell.
///
/// Existing rectangle helpers ([`TableState::column_rect`],
/// [`TableState::header_cell_rect`], [`TableState::cell_rect`]) return only the
/// clipped visible rectangle (`visible`). Hosts that draw aligned or custom
/// cell content need the unclipped column width and how many cells are clipped
/// off each side; they are exposed here by [`TableState::column_span`],
/// [`TableState::header_cell_span`] and [`TableState::cell_span`].
///
/// `full_x` is the unclipped content origin in table/view coordinates: it can
/// be negative (or smaller than the fixed-column boundary) when the column is
/// scrolled off the left edge, and `full_x + full_width` is the unclipped right
/// edge. `clip_left + visible.w + clip_right == full_width`. Text aligned
/// within the full width and then clipped to `visible` should use
/// [`TableColumnSpan::render_text`] /
/// [`TableColumnSpan::render_text_ellipsis`] rather than aligning in
/// `visible.w` (which makes text stick to the viewport edge while scrolling).
///
/// # Example
///
/// ```
/// use canvat::{Buffer, Rect, Style, TableColumn, TableState, TableStyle};
///
/// let mut table = TableState::new(vec![TableColumn::new("0123456789", 20)]);
/// table.set_row_count(1);
/// let area = Rect::new(0, 0, 12, 4); // body_w = 11 (vbar reserved)
/// let _ = table.layout(area);
/// assert!(table.scroll_h_to(3));
/// let layout = table.layout(area);
/// let span = table.cell_span(&layout, 0, 0).unwrap();
/// assert_eq!(span.full_width, 20);
/// assert_eq!(span.clip_left, 3);
/// assert_eq!(span.visible, Rect::new(0, 1, 11, 1));
///
/// let mut buf = Buffer::new(12, 4);
/// let mut view = buf.view();
/// table.render_rows(&mut view, &layout, &TableStyle::default());
/// table.render_cell_text(&mut view, &layout, 0, 0, "0123456789abcdefghij", Style::new());
/// assert_eq!(buf.cell(0, 1).ch, '3');
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableColumnSpan {
    /// Visible clipped rectangle in table/view coordinates (header, body
    /// column or single data cell vertical range).
    pub visible: Rect,
    /// Unclipped left edge x of the full column in table/view coordinates.
    /// May be negative or lie under fixed columns when partially scrolled off.
    pub full_x: i32,
    /// Full unclipped column width in cells.
    pub full_width: u16,
    /// Cells clipped off the left edge of the full column (kept off-screen,
    /// past the scrollable viewport or under fixed columns).
    pub clip_left: u16,
    /// Cells clipped off the right edge of the full column (past the viewport
    /// or fixed-column clip boundary).
    pub clip_right: u16,
}

impl TableColumnSpan {
    /// Unclipped right edge x of the full column (`full_x + full_width`).
    pub const fn full_right(&self) -> i32 {
        self.full_x.saturating_add(self.full_width as i32)
    }

    /// Draw `text` in this span, aligned in the full unclipped column width
    /// and clipped on both left/right to [`TableColumnSpan::visible`].
    ///
    /// The visible first line of the span is first cleared to spaces while
    /// preserving existing cell styles (so stale glyphs from previous frames
    /// do not remain), then `text` is drawn with overlay style semantics.
    /// Text wider than `full_width` is truncated at the column's right edge;
    /// opaque wide characters that straddle a clip boundary are skipped.
    /// Returns the visible rectangle.
    pub fn render_text(&self, view: &mut View<'_>, text: &str, align: Align, style: Style) -> Rect {
        self.render_text_inner(view, text, align, style, None);
        self.visible
    }

    /// Same as [`TableColumnSpan::render_text`], but appends `ellipsis` when
    /// `text` exceeds `full_width` (ignored if the marker itself is wider
    /// than `full_width`). The ellipsis is placed at the full column's right
    /// edge and is clipped together with the text while scrolling.
    pub fn render_text_ellipsis(
        &self,
        view: &mut View<'_>,
        text: &str,
        align: Align,
        style: Style,
        ellipsis: &str,
    ) -> Rect {
        self.render_text_inner(view, text, align, style, Some(ellipsis));
        self.visible
    }

    fn render_text_inner(
        &self,
        view: &mut View<'_>,
        text: &str,
        align: Align,
        style: Style,
        ellipsis: Option<&str>,
    ) {
        if self.visible.is_empty() || self.full_width == 0 {
            return;
        }
        let mut vis = view.region(Rect::new(self.visible.x, self.visible.y, self.visible.w, 1));
        let clear_w = vis.width();
        if clear_w == 0 {
            return;
        }
        vis.clear_glyphs(Rect::new(0, 0, clear_w, 1));

        let truncated = ellipsis
            .filter(|e| !e.is_empty())
            .and_then(|e| ellipsize_text(text, self.full_width, e));
        let source = truncated.as_deref().unwrap_or(text);
        let tw = text_width(source).min(self.full_width);
        let offset = match align {
            Align::Left => 0,
            Align::Center => (self.full_width - tw) / 2,
            Align::Right => self.full_width - tw,
        };
        let full_w = self.full_width as u32;
        let clip_start = self.clip_left as u32;
        let clip_end = clip_start + self.visible.w as u32;
        let mut pos = offset as u32;
        for ch in source.chars() {
            let w = char_width(ch) as u32;
            if w == 0 {
                continue;
            }
            if pos + w > full_w {
                break;
            }
            if pos >= clip_end {
                break;
            }
            if pos >= clip_start && pos + w <= clip_end {
                let lx = (pos - clip_start) as u16;
                if !vis.put_overlay(lx, 0, ch, style) {
                    break;
                }
            }
            pos += w;
        }
    }
}

fn ellipsize_text(text: &str, width: u16, ellipsis: &str) -> Option<String> {
    if text_width(text) <= width {
        return None;
    }
    let ell_w = text_width(ellipsis);
    if ell_w == 0 || ell_w > width {
        return None;
    }
    let target = width - ell_w;
    let mut out = String::new();
    let mut used = 0u16;
    for ch in text.chars() {
        let w = char_width(ch);
        if w == 0 {
            continue;
        }
        if used.saturating_add(w) > target {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push_str(ellipsis);
    Some(out)
}

/// Current sort column/direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortState {
    /// Sorted column index.
    pub col: usize,
    /// `true` ascending, `false` descending.
    pub ascending: bool,
}

/// Which part of a table a cell position hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableHit {
    /// Header cell of column `col`.
    HeaderCell {
        /// Column index.
        col: usize,
    },
    /// Resize handle around the right boundary of a resizable header cell
    /// (±1/2 character cell on each side of the divider line).
    HeaderResize {
        /// Column index.
        col: usize,
    },
    /// Data cell at filtered row `row` and column `col`.
    Cell {
        /// Row index in the current (filtered) row set.
        row: usize,
        /// Column index.
        col: usize,
    },
    /// Vertical scrollbar lane.
    VScrollbar,
    /// Horizontal scrollbar lane.
    HScrollbar,
}

/// Event produced by [`TableState::handle_key`] / [`TableState::handle_mouse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableEvent {
    /// Selection moved to / clicked on `(row, col)`.
    SelectCell {
        /// Row index.
        row: usize,
        /// Column index.
        col: usize,
    },
    /// Double-click or `Enter` on `(row, col)`.
    ActivateCell {
        /// Row index.
        row: usize,
        /// Column index.
        col: usize,
    },
    /// Right-click context menu request on `(row, col)`.
    ContextMenu {
        /// Row index.
        row: usize,
        /// Column index.
        col: usize,
    },
    /// Header cell clicked on a non-sortable column.
    HeaderClick {
        /// Column index.
        col: usize,
    },
    /// Sort state changed for `col` (now ascending or descending).
    SortChanged {
        /// Column index.
        col: usize,
        /// New ascending flag.
        ascending: bool,
    },
    /// Sorting was cleared for `col` (third click in the three-state cycle);
    /// the application should restore its original row order.
    SortCleared {
        /// Column index whose sort was cleared.
        col: usize,
    },
    /// Column width changed by manual resize dragging or by double-click
    /// auto-fit on a header resize boundary.
    ColumnResized {
        /// Column index.
        col: usize,
        /// New width in cells.
        width: u16,
    },
    /// Vertical or horizontal scroll position changed.
    Scrolled,
    /// `Esc` pressed while table focused.
    Cancel,
}

/// Resolved table geometry for an area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableLayout {
    /// Full table area passed to [`TableState::layout`].
    pub area: Rect,
    /// Fixed header row (`h == 1` when shown).
    pub header: Rect,
    /// Data body excluding header and scrollbar lanes.
    pub body: Rect,
    /// Vertical scrollbar lane (may be empty).
    pub vbar: Rect,
    /// Horizontal scrollbar lane. Reserved and non-empty only when
    /// [`TableState::reserve_scrollbars`](TableState::set_reserve_scrollbars)
    /// is enabled and the scrollable columns actually overflow the body width
    /// (taking fixed columns into account); otherwise empty and the bottom row
    /// remains available to `body` / `vbar`.
    pub hbar: Rect,
    /// Width occupied by visible fixed columns inside the body.
    pub fixed_width: u16,
}

/// Visual styles used by built-in table helpers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableStyle {
    /// Header background and normal header text.
    pub header_style: Style,
    /// Header style for the currently sorted column.
    pub header_sort_style: Style,
    /// Background style for data rows with an even index (`row % 2 == 0`),
    /// painted across the full table width by [`TableState::render_rows`].
    /// `Style::DEFAULT` leaves the existing background untouched.
    pub row_style: Style,
    /// Background style for data rows with an odd index (`row % 2 == 1`),
    /// painted across the full table width by [`TableState::render_rows`].
    /// `Style::DEFAULT` disables the alternating stripe.
    pub row_alt_style: Style,
    /// Background/highlight for selected rows. Always takes precedence over
    /// [`TableStyle::row_style`] / [`TableStyle::row_alt_style`].
    pub selected_row_style: Style,
    /// Style for the selected cell.
    pub selected_cell_style: Style,
    /// Themed vector scrollbar style: track fill clears/fills the lanes, thumb
    /// fill draws the proportional thumb, and optional border strokes the
    /// outer lane rectangle. Use [`Theme::scrollbar_style`](crate::Theme::scrollbar_style)
    /// / [`ThemePalette::scrollbar_style`](crate::ThemePalette::scrollbar_style)
    /// for the active theme.
    pub scrollbar_style: ScrollbarStyle,
    /// Draw vertical column/border rules on cell boundaries in the table
    /// header (default `true`). Rules are drawn through the boundary-rule
    /// layer, never occupying cells or changing column widths/text positions.
    /// This is the master vertical-line switch: setting it to `false`
    /// disables both header and body rules.
    pub vertical_lines: bool,
    /// Also draw vertical column/border rules in the data body below the
    /// header (default `false`, i.e. header-only). Only takes effect when
    /// [`TableStyle::vertical_lines`] is also `true`.
    pub vertical_body_lines: bool,
    /// Color and weight of vertical table rules when
    /// [`TableStyle::vertical_lines`] is enabled. `TableStyle::default()` uses
    /// `Line::thin(Color::Reset)`; [`Theme`](crate::Theme) presets use
    /// `ThemePalette::border_soft`.
    pub vertical_line: Line,
}

impl Default for TableStyle {
    fn default() -> Self {
        Self {
            header_style: Style::new().reversed().bold(),
            header_sort_style: Style::new().reversed().bold().underline(),
            row_style: Style::new(),
            row_alt_style: Style::new(),
            selected_row_style: Style::new().reversed(),
            selected_cell_style: Style::new().bold().underline(),
            scrollbar_style: ScrollbarStyle::default(),
            vertical_lines: true,
            vertical_body_lines: false,
            vertical_line: Line::thin(Color::Reset),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    ColumnResize {
        col: usize,
        start_x: u16,
        start_width: u16,
    },
    VScroll {
        grab: f32,
    },
    HScroll {
        grab: f32,
    },
}

#[derive(Clone, Copy, Debug)]
struct ColumnSlice {
    x: u16,
    w: u16,
    full_x: i32,
    full_width: u16,
    clip_left: u16,
    clip_right: u16,
}

impl ColumnSlice {
    fn span(self, y: u16, h: u16) -> TableColumnSpan {
        TableColumnSpan {
            visible: Rect::new(self.x, y, self.w, h),
            full_x: self.full_x,
            full_width: self.full_width,
            clip_left: self.clip_left,
            clip_right: self.clip_right,
        }
    }
}

/// Virtualized table state: columns, rows, selection, sorting, scrolling and
/// hit-testing/events; cell contents are drawn by the application (use
/// [`TableState::cell_span`] / [`TableState::render_cell_text`] for
/// clipping-correct horizontal scrolling and fixed-column boundaries).
#[derive(Clone, Debug)]
pub struct TableState {
    columns: Vec<TableColumn>,
    rows_len: usize,
    selected_row: Option<usize>,
    selected_col: usize,
    sort: Option<SortState>,
    /// When `true` (default), a third header click on a descending-sorted
    /// column clears sorting (none -> ascending -> descending -> none). When
    /// `false`, sorting toggles only between ascending and descending.
    clear_sort_on_third_click: bool,
    scroll: ScrollState,
    /// Continuous horizontal scroll offset in cells across the scrollable
    /// (non-fixed) columns.
    h_offset: u16,
    row_height: u16,
    fixed_columns: usize,
    show_header: bool,
    reserve_scrollbars: bool,
    /// Host-supplied measured content width (in cells) per column, used by
    /// [`TableState::auto_fit_column`] / [`TableState::auto_fit_columns`] and
    /// double-click header-resize auto-fit.
    content_widths: Vec<Option<u16>>,
    last_layout: TableLayout,
    drag: Option<Drag>,
}

impl TableState {
    /// Create an empty table with `columns` (header shown, scrollbar lanes reserved).
    pub fn new(columns: Vec<TableColumn>) -> Self {
        let mut scroll = ScrollState::new();
        scroll.set_len(0);
        let content_widths = vec![None; columns.len()];
        Self {
            columns,
            rows_len: 0,
            selected_row: None,
            selected_col: 0,
            sort: None,
            clear_sort_on_third_click: true,
            scroll,
            h_offset: 0,
            row_height: 1,
            fixed_columns: 0,
            show_header: true,
            reserve_scrollbars: true,
            content_widths,
            last_layout: TableLayout::default(),
            drag: None,
        }
    }

    /// Set row height in cells (default 1; allows 2-line rows).
    pub fn set_row_height(&mut self, height: u16) {
        self.row_height = height.max(1);
    }

    /// Builder variant of [`TableState::set_row_height`].
    pub fn row_height(mut self, height: u16) -> Self {
        self.set_row_height(height);
        self
    }

    /// Show or hide the fixed header row.
    pub fn set_show_header(&mut self, show: bool) {
        self.show_header = show;
    }

    /// Builder variant of [`TableState::set_show_header`].
    pub fn show_header(mut self, show: bool) -> Self {
        self.set_show_header(show);
        self
    }

    /// Enable or disable scrollbar lane reservation (default `true`).
    ///
    /// When enabled, the vertical lane width is reserved as before, while the
    /// horizontal lane is reserved and drawn only when fixed-column /
    /// scrollable-column content actually overflows `body_w`. When disabled,
    /// neither lane is reserved and more cells are given to the body.
    pub fn set_reserve_scrollbars(&mut self, reserve: bool) {
        self.reserve_scrollbars = reserve;
    }

    /// Number of leading columns kept fixed (not horizontally scrolled).
    pub fn set_fixed_columns(&mut self, count: usize) {
        self.fixed_columns = count.min(self.columns.len());
    }

    /// Number of fixed leading columns.
    pub const fn fixed_columns(&self) -> usize {
        self.fixed_columns
    }

    /// Columns.
    pub fn columns(&self) -> &[TableColumn] {
        &self.columns
    }

    /// Mutable columns.
    pub fn columns_mut(&mut self) -> &mut [TableColumn] {
        &mut self.columns
    }

    /// Number of columns.
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// Replace columns (selection column and horizontal scroll are clamped;
    /// stored host content widths are reset to `None` for the new columns).
    pub fn set_columns(&mut self, columns: Vec<TableColumn>) {
        self.content_widths = vec![None; columns.len()];
        self.columns = columns;
        self.fixed_columns = self.fixed_columns.min(self.columns.len());
        if self.columns.is_empty() {
            self.selected_col = 0;
            self.h_offset = 0;
        } else if self.selected_col >= self.columns.len() {
            self.selected_col = self.columns.len() - 1;
        }
        self.clamp_h_offset();
    }

    /// Number of data rows in the current filtered row set.
    pub const fn row_count(&self) -> usize {
        self.rows_len
    }

    /// Replace the row count (for example after filtering), clamping
    /// selection and scroll offset.
    ///
    /// Repeated calls with the same or a larger row count preserve the user's
    /// current scroll position: only a selection that is actually clamped
    /// (because its row no longer exists) is scrolled back into view.
    pub fn set_row_count(&mut self, len: usize) {
        self.rows_len = len;
        self.scroll.set_len(len);
        let mut selection_clamped = false;
        if len == 0 {
            selection_clamped = self.selected_row.take().is_some();
        } else if self.selected_row.is_some_and(|r| r >= len) {
            self.selected_row = Some(len - 1);
            selection_clamped = true;
        }
        if selection_clamped && let Some(r) = self.selected_row {
            self.scroll.ensure_visible(r);
        }
    }

    /// Visible row range (vertical virtualization).
    pub fn visible_rows(&self) -> Range<usize> {
        let start = self.scroll.offset().min(self.rows_len);
        let end = start
            .saturating_add(self.scroll.viewport() as usize)
            .min(self.rows_len);
        start..end
    }

    /// Vertical scroll offset (first visible row index).
    pub const fn row_offset(&self) -> usize {
        self.scroll.offset()
    }

    /// Vertical scroll state.
    pub const fn scroll(&self) -> &ScrollState {
        &self.scroll
    }

    /// Current selection `(row, col)`.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.selected_row.map(|r| (r, self.selected_col))
    }

    /// Selected row index.
    pub const fn selected_row(&self) -> Option<usize> {
        self.selected_row
    }

    /// Selected/focused column index.
    pub const fn selected_col(&self) -> usize {
        self.selected_col
    }

    /// True if `row` is the selected row.
    pub fn is_row_selected(&self, row: usize) -> bool {
        self.selected_row == Some(row)
    }

    /// True if `(row, col)` is the selected cell.
    pub fn is_cell_selected(&self, row: usize, col: usize) -> bool {
        self.selected_row == Some(row) && self.selected_col == col
    }

    /// Select a row (clamped to `0..row_count`). Returns `true` if selection changed.
    pub fn select_row(&mut self, row: usize) -> bool {
        if self.rows_len == 0 {
            return false;
        }
        let next = row.min(self.rows_len - 1);
        let changed = self.selected_row != Some(next);
        self.selected_row = Some(next);
        self.scroll.ensure_visible(next);
        changed
    }

    /// Select cell `(row, col)` (both clamped). Returns `true` if changed.
    pub fn select_cell(&mut self, row: usize, col: usize) -> bool {
        let row_changed = self.select_row(row);
        let col_changed = self.select_col(col);
        row_changed || col_changed
    }

    fn select_col(&mut self, col: usize) -> bool {
        if self.columns.is_empty() {
            return false;
        }
        let next = col.min(self.columns.len() - 1);
        let changed = next != self.selected_col;
        self.selected_col = next;
        self.ensure_col_visible(next);
        changed
    }

    /// Clear row selection.
    pub fn clear_selection(&mut self) -> bool {
        self.selected_row.take().is_some()
    }

    /// Ensure the selected row is inside the viewport.
    pub fn ensure_selection_visible(&mut self) {
        if let Some(row) = self.selected_row {
            self.scroll.ensure_visible(row);
        }
        let col = self.selected_col;
        self.ensure_col_visible(col);
    }

    /// Current sort state.
    pub const fn sort(&self) -> Option<SortState> {
        self.sort
    }

    /// Set or clear sort state explicitly.
    pub fn set_sort(&mut self, sort: Option<SortState>) {
        self.sort = sort.filter(|s| s.col < self.columns.len());
    }

    /// Enable or disable clearing sorting on the third click of the same
    /// header (default: enabled). With three-state sorting, header clicks
    /// cycle none -> ascending -> descending -> none; disabling this makes
    /// clicks toggle only between ascending and descending.
    pub fn set_clear_sort_on_third_click(&mut self, enabled: bool) {
        self.clear_sort_on_third_click = enabled;
    }

    /// Builder variant of [`TableState::set_clear_sort_on_third_click`].
    pub fn clear_sort_on_third_click(mut self, enabled: bool) -> Self {
        self.set_clear_sort_on_third_click(enabled);
        self
    }

    /// Cycle sorting on `col`: none/other column -> ascending; ascending ->
    /// descending; descending -> cleared (`None`) when
    /// [`TableState::clear_sort_on_third_click`] is enabled (default), or back
    /// to ascending when disabled. Returns the new sort state, or `None` if
    /// the column is not sortable or sorting was cleared.
    pub fn toggle_sort(&mut self, col: usize) -> Option<SortState> {
        let column = self.columns.get(col)?;
        if !column.sortable {
            return None;
        }
        let state = match self.sort {
            Some(s) if s.col == col && s.ascending => Some(SortState {
                col,
                ascending: false,
            }),
            Some(s) if s.col == col && !s.ascending => {
                if self.clear_sort_on_third_click {
                    self.sort = None;
                    return None;
                }
                Some(SortState {
                    col,
                    ascending: true,
                })
            }
            _ => Some(SortState {
                col,
                ascending: true,
            }),
        };
        self.sort = state;
        state
    }

    /// Set a column width (clamped to its min/max). Returns `true` if changed.
    pub fn set_column_width(&mut self, col: usize, width: u16) -> bool {
        let Some(column) = self.columns.get_mut(col) else {
            return false;
        };
        let max_w = column.max_width.max(column.min_width.max(1));
        let next = width.clamp(column.min_width.max(1), max_w);
        let changed = next != column.width;
        column.width = next;
        if changed {
            self.clamp_h_offset();
        }
        changed
    }

    /// Store the measured content width (in cells) for column `col`.
    ///
    /// The value is supplied by the host (typically the maximum
    /// [`text_width`] over that column's cells, including
    /// any custom cell padding the application draws). It does not change the
    /// column width until [`TableState::auto_fit_column`] or
    /// [`TableState::auto_fit_columns`] is called, but it is retained for
    /// later double-click auto-fit on the column's right header boundary.
    /// Out-of-range column indices are ignored.
    pub fn set_column_content_width(&mut self, col: usize, width: u16) {
        if let Some(slot) = self.content_widths.get_mut(col) {
            *slot = Some(width);
        }
    }

    /// Replace all stored measured content widths from an iterator.
    ///
    /// Widths are matched to columns in order; extra entries are ignored and
    /// missing entries reset the remaining columns to `None`. Does not change
    /// column widths by itself; call [`TableState::auto_fit_columns`] (or
    /// [`TableState::auto_fit_column`] per column) afterwards.
    pub fn set_column_content_widths<I>(&mut self, widths: I)
    where
        I: IntoIterator<Item = u16>,
    {
        self.content_widths.clear();
        self.content_widths.resize(self.columns.len(), None);
        for (slot, width) in self.content_widths.iter_mut().zip(widths) {
            *slot = Some(width);
        }
    }

    /// Clear the stored content width for `col` (out-of-range ignored).
    pub fn clear_column_content_width(&mut self, col: usize) {
        if let Some(slot) = self.content_widths.get_mut(col) {
            *slot = None;
        }
    }

    /// Clear all stored host content widths.
    pub fn clear_column_content_widths(&mut self) {
        self.content_widths.fill(None);
    }

    /// Stored measured content width for `col`, if the host set one.
    pub fn column_content_width(&self, col: usize) -> Option<u16> {
        self.content_widths.get(col).copied().flatten()
    }

    fn header_required_width(&self, col: usize) -> Option<u16> {
        let column = self.columns.get(col)?;
        let mut width = text_width(&column.title);
        if self.sort.is_some_and(|sort| sort.col == col) {
            width = width.saturating_add(2); // " ↑" / " ↓"
        }
        Some(width)
    }

    /// Compute the auto-fit width for column `col` without changing state.
    ///
    /// The target is the maximum of the stored host content width
    /// ([`TableState::set_column_content_width`]) and the header title width
    /// (including the 2-cell sort arrow when this column is currently sorted),
    /// clamped to the column's `min_width..=max_width` constraints (with
    /// `min_width` taking precedence if the configured range is inverted).
    /// Returns `None` for an out-of-range column.
    pub fn auto_fit_column_width(&self, col: usize) -> Option<u16> {
        let column = self.columns.get(col)?;
        let header_w = self.header_required_width(col).unwrap_or(0);
        let content_w = self.column_content_width(col).unwrap_or(0);
        let desired = header_w.max(content_w).max(1);
        let min_w = column.min_width.max(1);
        let max_w = column.max_width.max(min_w);
        Some(desired.clamp(min_w, max_w))
    }

    /// Auto-fit column `col` to the stored content width and header title
    /// (plus current sort arrow), clamped to its min/max constraints.
    ///
    /// Returns `true` if the column width changed. Out-of-range columns return
    /// `false`. Horizontal scroll offset is re-clamped through
    /// [`TableState::set_column_width`].
    pub fn auto_fit_column(&mut self, col: usize) -> bool {
        let Some(width) = self.auto_fit_column_width(col) else {
            return false;
        };
        self.set_column_width(col, width)
    }

    /// Auto-fit every column using its stored content width and header title,
    /// respecting each column's min/max constraints. Returns `true` if any
    /// column width changed.
    pub fn auto_fit_columns(&mut self) -> bool {
        let mut changed = false;
        for col in 0..self.columns.len() {
            changed |= self.auto_fit_column(col);
        }
        changed
    }

    /// Horizontal scroll offset in cells (continuous, not column-aligned).
    pub fn h_scroll(&self) -> u16 {
        self.h_offset.min(self.h_scroll_max())
    }

    /// Maximum horizontal scroll offset in cells: the overflow of the
    /// scrollable columns beyond the scrollable viewport width.
    pub fn h_scroll_max(&self) -> u16 {
        let (prefixes, view_w, scrollable) = self.h_metrics();
        if scrollable == 0 || view_w == 0 {
            return 0;
        }
        let total = *prefixes.last().unwrap_or(&0);
        total.saturating_sub(view_w as u32).min(u16::MAX as u32) as u16
    }

    fn h_metrics(&self) -> (Vec<u32>, u16, usize) {
        let fixed_n = self.fixed_columns.min(self.columns.len());
        let body_w = self.last_layout.body.w.max(self.last_layout.header.w);
        let fixed_total: u32 = self.columns[..fixed_n].iter().map(|c| c.width as u32).sum();
        let fixed_vis = fixed_total.min(body_w as u32) as u16;
        let view_w = body_w.saturating_sub(fixed_vis);
        let mut prefixes = Vec::with_capacity(self.columns.len() - fixed_n + 1);
        let mut acc = 0u32;
        prefixes.push(0);
        for col in &self.columns[fixed_n..] {
            acc += col.width as u32;
            prefixes.push(acc);
        }
        let scrollable = self.columns.len() - fixed_n;
        (prefixes, view_w, scrollable)
    }

    fn clamp_h_offset(&mut self) {
        let max = self.h_scroll_max();
        self.h_offset = self.h_offset.min(max);
    }

    /// Scroll horizontally by `delta_cells` cells (positive reveals content to
    /// the right, continuous off-grid offset). Returns `true` if the offset
    /// changed.
    pub fn scroll_h_by(&mut self, delta_cells: i32) -> bool {
        if delta_cells == 0 {
            return false;
        }
        let max = self.h_scroll_max();
        let next = (self.h_offset as i64 + delta_cells as i64).clamp(0, max as i64) as u16;
        let changed = next != self.h_offset;
        self.h_offset = next;
        changed
    }

    /// Scroll horizontally directly to a continuous cell offset (clamped to
    /// `0..=h_scroll_max`). Returns `true` if the offset changed.
    pub fn scroll_h_to(&mut self, cells: u16) -> bool {
        let next = cells.min(self.h_scroll_max());
        let changed = next != self.h_offset;
        self.h_offset = next;
        changed
    }

    /// Scroll vertically by `delta` rows.
    pub fn scroll_rows_by(&mut self, delta: i32) -> bool {
        self.scroll.scroll_by(delta)
    }

    /// Scroll vertically to a row offset.
    pub fn scroll_rows_to(&mut self, offset: usize) -> bool {
        self.scroll.scroll_to(offset)
    }

    fn ensure_col_visible(&mut self, col: usize) {
        let fixed_n = self.fixed_columns.min(self.columns.len());
        if col >= self.columns.len() || col < fixed_n {
            return;
        }
        let k = col - fixed_n;
        let (prefixes, view_w, scrollable) = self.h_metrics();
        if scrollable == 0 || view_w == 0 {
            return;
        }
        let total = *prefixes.last().unwrap_or(&0);
        let max_off = total.saturating_sub(view_w as u32);
        if max_off == 0 {
            self.h_offset = 0;
            return;
        }
        let width = self.columns[col].width as u32;
        let start = prefixes[k];
        let end = start.saturating_add(width);
        let cur = (self.h_offset as u32).min(max_off);
        let view_start = cur;
        let view_end = cur.saturating_add(view_w as u32);
        if start >= view_start && end <= view_end {
            self.h_offset = cur as u16;
            return;
        }
        let target = if start < view_start || width >= view_w as u32 {
            start
        } else {
            end.saturating_sub(view_w as u32)
        };
        self.h_offset = target.min(max_off) as u16;
    }

    /// Compute resolved table geometry for `area`, clamping scroll positions
    /// and updating the vertical viewport. Call before drawing or handling
    /// keyboard navigation.
    ///
    /// Selection changes keep the selected row/cell visible, but repeated
    /// layout calls do not pin scrolling to the selection: wheel, scrollbar
    /// and drag scrolling may move beyond the selected row while preserving
    /// the selection.
    ///
    /// With scrollbar reservation enabled, the vertical lane width is always
    /// reserved when space allows (unchanged behavior), but the bottom
    /// horizontal lane is reserved only when the scrollable columns actually
    /// overflow the body width under the current [`fixed_columns`]
    /// ([`set_fixed_columns`]) / scrollable-column semantics. When all columns
    /// fit, `hbar` is empty and the recovered row is used by `body` and
    /// `vbar`; `reserve_scrollbars(false)` reserves neither lane. This decision
    /// is computed directly from `area` and the current columns, independent
    /// of any previous layout, so column resizing or area changes do not lag
    /// or oscillate across frames.
    ///
    /// [`fixed_columns`]: TableState::fixed_columns
    /// [`set_fixed_columns`]: TableState::set_fixed_columns
    pub fn layout(&mut self, area: Rect) -> TableLayout {
        if area.is_empty() {
            let layout = TableLayout {
                area,
                ..TableLayout::default()
            };
            self.last_layout = layout;
            return layout;
        }
        let header_h = u16::from(self.show_header && area.h >= 1);
        let vbar_w = u16::from(self.reserve_scrollbars && area.w >= 4);
        let body_w = area.w.saturating_sub(vbar_w);
        let fixed_n = self.fixed_columns.min(self.columns.len());
        let fixed_total: u32 = self.columns[..fixed_n].iter().map(|c| c.width as u32).sum();
        let fixed_vis = fixed_total.min(body_w as u32);
        let scrollable_view_w = (body_w as u32).saturating_sub(fixed_vis);
        let scrollable_total: u32 = self.columns[fixed_n..].iter().map(|c| c.width as u32).sum();
        let has_h_overflow = self.columns.len().saturating_sub(fixed_n) > 0
            && scrollable_view_w > 0
            && scrollable_total > scrollable_view_w;
        let hbar_h = u16::from(
            self.reserve_scrollbars
                && area.h >= header_h.saturating_add(2)
                && area.w >= 2
                && has_h_overflow,
        );
        let body_h = area.h.saturating_sub(header_h).saturating_sub(hbar_h);
        let header = if header_h > 0 {
            Rect::new(area.x, area.y, body_w, 1)
        } else {
            Rect::new(area.x, area.y, body_w, 0)
        };
        let body = Rect::new(area.x, area.y + header_h, body_w, body_h);
        let vbar = if vbar_w > 0 && body_h > 0 {
            Rect::new(area.right() - 1, body.y, 1, body_h)
        } else {
            Rect::new(area.right(), body.y, 0, 0)
        };
        let hbar = if hbar_h > 0 && body_w > 0 {
            Rect::new(area.x, area.bottom() - 1, body_w, 1)
        } else {
            Rect::new(area.x, area.bottom(), body_w, 0)
        };
        let fixed_width = fixed_vis as u16;

        self.last_layout = TableLayout {
            area,
            header,
            body,
            vbar,
            hbar,
            fixed_width,
        };
        let rows_vp = body_h / self.row_height.max(1);
        self.scroll.set_viewport(rows_vp);
        self.scroll.set_len(self.rows_len);
        self.clamp_h_offset();
        self.last_layout
    }

    /// Last layout computed by [`TableState::layout`].
    pub const fn last_layout(&self) -> &TableLayout {
        &self.last_layout
    }

    /// True while a header column resize or scrollbar drag is in progress.
    /// While this is set the caller must keep forwarding `MouseKind::Drag` /
    /// `Up` events to [`TableState::handle_mouse`] even when the pointer
    /// leaves the table area so the drag continues under the window's mouse
    /// capture.
    pub const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Cancel any active header-resize or scrollbar drag. Returns `true` if a
    /// drag was active. Call this on window blur, `Esc`, or when closing a
    /// table/popup so [`TableState::pointer_shape_at`] returns
    /// [`PointerShape::Arrow`]. `Esc` in [`TableState::handle_key`] also
    /// cancels an active drag.
    pub fn cancel_drag(&mut self) -> bool {
        let was_dragging = self.drag.is_some();
        self.drag = None;
        was_dragging
    }

    /// Pointer shape appropriate for the table at cell position `(x, y)`
    /// (integer-cell approximation; use [`TableState::pointer_shape_at_mouse`]
    /// for half-cell header resize precision).
    ///
    /// Returns [`PointerShape::ResizeHorizontal`] when `(x, y)` hits the
    /// resizable header-column boundary (`TableHit::HeaderResize`, the same
    /// hit-test used for starting a column resize) or while a column-resize
    /// drag is active — including when the pointer leaves the table/header
    /// under mouse capture. Returns [`PointerShape::Arrow`] otherwise (inside
    /// data/header cells, outside the table, or after the drag ends/is
    /// cancelled).
    pub fn pointer_shape_at(&self, layout: &TableLayout, x: u16, y: u16) -> PointerShape {
        if matches!(self.drag, Some(Drag::ColumnResize { .. })) {
            return PointerShape::ResizeHorizontal;
        }
        if matches!(self.hit(layout, x, y), Some(TableHit::HeaderResize { .. })) {
            PointerShape::ResizeHorizontal
        } else {
            PointerShape::Arrow
        }
    }

    /// Fractional-pointer variant of [`TableState::pointer_shape_at`].
    ///
    /// Uses [`MouseEvent::fx`] / [`MouseEvent::fy`] so the header column
    /// resize handle covers ±1/2 character cell around the divider line.
    pub fn pointer_shape_at_mouse(&self, layout: &TableLayout, event: MouseEvent) -> PointerShape {
        if matches!(self.drag, Some(Drag::ColumnResize { .. })) {
            return PointerShape::ResizeHorizontal;
        }
        if matches!(
            self.hit_mouse(layout, event),
            Some(TableHit::HeaderResize { .. })
        ) {
            PointerShape::ResizeHorizontal
        } else {
            PointerShape::Arrow
        }
    }

    /// Apply [`TableState::pointer_shape_at`] to the cursor request on `ctx`
    /// (`ResizeHorizontal` over resize handles/active column-resize drag,
    /// otherwise default `Arrow`). Use [`TableState::pointer_shape_at_mouse`]
    /// for fractional pointer events.
    pub fn apply_pointer_shape(&self, ctx: &mut Context, layout: &TableLayout, x: u16, y: u16) {
        ctx.set_cursor(self.pointer_shape_at(layout, x, y));
    }

    /// Fractional-pointer variant of [`TableState::apply_pointer_shape`].
    pub fn apply_pointer_shape_mouse(
        &self,
        ctx: &mut Context,
        layout: &TableLayout,
        event: MouseEvent,
    ) {
        ctx.set_cursor(self.pointer_shape_at_mouse(layout, event));
    }

    fn column_slice(&self, layout: &TableLayout, col: usize) -> Option<ColumnSlice> {
        let column = self.columns.get(col)?;
        let full_width = column.width;
        if full_width == 0 {
            return None;
        }
        let body_w = layout.body.w.max(layout.header.w);
        if body_w == 0 {
            return None;
        }
        let body_x = layout.body.x as u32;
        let fixed_n = self.fixed_columns.min(self.columns.len());
        if col < fixed_n {
            let start: u32 = self.columns[..col].iter().map(|c| c.width as u32).sum();
            let fixed_vis = layout.fixed_width as u32;
            if start >= fixed_vis {
                return None;
            }
            let end = start.saturating_add(full_width as u32).min(fixed_vis);
            let w = end.saturating_sub(start) as u16;
            if w == 0 {
                return None;
            }
            let x = (body_x + start) as u16;
            return Some(ColumnSlice {
                x,
                w,
                full_x: x as i32,
                full_width,
                clip_left: 0,
                clip_right: full_width.saturating_sub(w),
            });
        }
        let scrollable_view_w = body_w.saturating_sub(layout.fixed_width) as u32;
        if scrollable_view_w == 0 {
            return None;
        }
        let start: u32 = self.columns[fixed_n..col]
            .iter()
            .map(|c| c.width as u32)
            .sum();
        let viewport_left = body_x as i64 + layout.fixed_width as i64;
        let viewport_right = body_x as i64 + body_w as i64;
        let full_start = viewport_left + start as i64 - self.h_offset as i64;
        let full_end = full_start + full_width as i64;
        let vis_start = full_start.max(viewport_left);
        let vis_end = full_end.min(viewport_right);
        if vis_end <= vis_start {
            return None;
        }
        let clip_left = (vis_start - full_start).clamp(0, u16::MAX as i64) as u16;
        let clip_right = (full_end - vis_end).clamp(0, u16::MAX as i64) as u16;
        let w = (vis_end - vis_start) as u16;
        Some(ColumnSlice {
            x: vis_start as u16,
            w,
            full_x: full_start.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            full_width,
            clip_left,
            clip_right,
        })
    }

    /// Clipping-aware horizontal geometry of column `col` over the body, or
    /// `None` if the column is hidden/scrolled out horizontally.
    ///
    /// Unlike [`TableState::column_rect`], this exposes the full unclipped
    /// width, full content origin `full_x` and left/right clipped cell counts
    /// so host renderers can align text in the full column width and clip it
    /// to `visible` while horizontally scrolling or behind fixed columns.
    pub fn column_span(&self, layout: &TableLayout, col: usize) -> Option<TableColumnSpan> {
        self.column_slice(layout, col)
            .map(|slice| slice.span(layout.body.y, layout.body.h))
    }

    /// Clipping-aware horizontal geometry of header cell `col`, or `None` if
    /// the header is hidden or the column is scrolled out horizontally.
    pub fn header_cell_span(&self, layout: &TableLayout, col: usize) -> Option<TableColumnSpan> {
        if layout.header.is_empty() {
            return None;
        }
        self.column_slice(layout, col)
            .map(|slice| slice.span(layout.header.y, 1))
    }

    /// Visible rectangle of column `col` in the body (width clipped at the
    /// viewport edges), or `None` if hidden/scrolled out.
    pub fn column_rect(&self, layout: &TableLayout, col: usize) -> Option<Rect> {
        self.column_span(layout, col).map(|span| span.visible)
    }

    /// Visible rectangle of header cell `col` (clipped at the viewport edges
    /// and fixed-column boundary). Use [`TableState::header_cell_span`] when
    /// you need the unclipped width/clip offsets.
    pub fn header_cell_rect(&self, layout: &TableLayout, col: usize) -> Option<Rect> {
        self.header_cell_span(layout, col).map(|span| span.visible)
    }

    /// Row rectangle across the visible body width for a visible data row.
    pub fn row_rect(&self, layout: &TableLayout, row: usize) -> Option<Rect> {
        if !self.visible_rows().contains(&row) || layout.body.is_empty() {
            return None;
        }
        let rh = self.row_height.max(1);
        let y = layout.body.y + (row - self.scroll.offset()) as u16 * rh;
        let h = rh.min(layout.body.bottom().saturating_sub(y));
        (h > 0).then(|| Rect::new(layout.body.x, y, layout.body.w, h))
    }

    /// Full-width rectangle for rendering a row as one cross-column text
    /// region, for example an expanded detail/signal sub-row.
    ///
    /// This is the visible-body span equivalent of [`TableState::row_rect`]:
    /// it starts at `layout.body.x` and covers the full `layout.body.w`,
    /// spanning both visible fixed columns and the horizontally scrolled /
    /// clipped scrollable viewport. It respects the current vertical scroll
    /// offset, [`TableState::row_height`] and clipping at `layout.body.bottom`,
    /// excludes the vertical scrollbar lane (`layout.vbar`) and horizontal
    /// scrollbar lane (`layout.hbar`), and returns `None` for rows outside the
    /// current visible range. Render text directly into this rect with
    /// [`View::print_clipped`] / [`View::print_spans`] without computing
    /// per-column cell rectangles.
    pub fn row_span_rect(&self, layout: &TableLayout, row: usize) -> Option<Rect> {
        self.row_rect(layout, row)
    }

    /// Clipping-aware geometry of data cell `(row, col)`, or `None` if the
    /// row is outside the visible vertical range or the column is outside the
    /// horizontal viewport.
    ///
    /// Use this (or [`TableState::render_cell_text`]) instead of
    /// [`TableState::cell_rect`] when drawing text: `visible` is clipped to
    /// the viewport/fixed boundary, while `full_width`/`clip_left` preserve
    /// the unclipped column geometry so content moves with horizontal scroll
    /// and aligns against the full column instead of sticking to the clipped
    /// rectangle.
    pub fn cell_span(
        &self,
        layout: &TableLayout,
        row: usize,
        col: usize,
    ) -> Option<TableColumnSpan> {
        let row_r = self.row_rect(layout, row)?;
        let slice = self.column_slice(layout, col)?;
        Some(slice.span(row_r.y, row_r.h))
    }

    /// Visible rectangle of data cell `(row, col)` (clipped at the body and
    /// horizontal viewport edges), or `None` if row/column is not visible.
    pub fn cell_rect(&self, layout: &TableLayout, row: usize, col: usize) -> Option<Rect> {
        self.cell_span(layout, row, col).map(|span| span.visible)
    }

    /// Render single-line cell text for `(row, col)` using the column's
    /// alignment, clipping it correctly to the visible cell span.
    ///
    /// The text is aligned within the full unclipped column width and clipped
    /// on both sides to the visible portion (respecting fixed columns and
    /// continuous horizontal scroll), so partially clipped columns scroll
    /// smoothly and never overwrite fixed columns or neighbouring columns.
    /// The visible cell row is first cleared to spaces while preserving its
    /// existing style (row background/selection), then text is drawn with
    /// `style` overlay semantics. Returns the visible rectangle, or `None` if
    /// the row/column is currently not visible. Text wider than the column is
    /// clipped; see [`TableState::render_cell_text_ellipsis`] for an ellipsis
    /// marker.
    pub fn render_cell_text(
        &self,
        view: &mut View<'_>,
        layout: &TableLayout,
        row: usize,
        col: usize,
        text: &str,
        style: Style,
    ) -> Option<Rect> {
        let span = self.cell_span(layout, row, col)?;
        let align = self.columns[col].align;
        Some(span.render_text(view, text, align, style))
    }

    /// Same as [`TableState::render_cell_text`], but appends `ellipsis` when
    /// `text` exceeds the full column width.
    #[allow(clippy::too_many_arguments)]
    pub fn render_cell_text_ellipsis(
        &self,
        view: &mut View<'_>,
        layout: &TableLayout,
        row: usize,
        col: usize,
        text: &str,
        style: Style,
        ellipsis: &str,
    ) -> Option<Rect> {
        let span = self.cell_span(layout, row, col)?;
        let align = self.columns[col].align;
        Some(span.render_text_ellipsis(view, text, align, style, ellipsis))
    }

    /// Indices of currently visible columns.
    pub fn visible_columns(&self, layout: &TableLayout) -> Vec<usize> {
        (0..self.columns.len())
            .filter(|&c| self.column_slice(layout, c).is_some())
            .collect()
    }

    /// Resolve which column covers body x coordinate `x`.
    pub fn column_at(&self, layout: &TableLayout, x: u16) -> Option<usize> {
        for col in 0..self.columns.len() {
            if let Some(span) = self.column_span(layout, col)
                && x >= span.visible.x
                && x < span.visible.right()
            {
                return Some(col);
            }
        }
        None
    }

    /// Resolve which visible row covers body y coordinate `y`.
    pub fn row_at(&self, layout: &TableLayout, y: u16) -> Option<usize> {
        if layout.body.is_empty() || !layout.body.contains(layout.body.x, y) {
            return None;
        }
        let row = self.scroll.offset() + ((y - layout.body.y) / self.row_height.max(1)) as usize;
        (row < self.rows_len && layout.body.contains(layout.body.x, y)).then_some(row)
    }

    fn header_resize_col(&self, layout: &TableLayout, fx: f32) -> Option<usize> {
        if layout.header.is_empty() {
            return None;
        }
        let header_x0 = layout.header.x as f32;
        let header_x1 = layout.header.right() as f32;
        if fx < header_x0 || fx > header_x1 {
            return None;
        }
        for col in 0..self.columns.len() {
            let col_def = &self.columns[col];
            if !col_def.resizable {
                continue;
            }
            let Some(span) = self.column_span(layout, col) else {
                continue;
            };
            let cx = span.visible.x;
            let cw = span.visible.w;
            let full_width_visible = cw == col_def.width && span.clip_left == 0;
            if !full_width_visible || cw < 2 {
                continue;
            }
            let boundary = cx.saturating_add(cw) as f32;
            if (fx - boundary).abs() <= HEADER_RESIZE_HALF_WIDTH {
                return Some(col);
            }
        }
        None
    }

    fn hit_at(&self, layout: &TableLayout, x: u16, y: u16, fx: f32) -> Option<TableHit> {
        if layout.area.is_empty() || !layout.area.contains(x, y) {
            return None;
        }
        if !layout.vbar.is_empty() && layout.vbar.contains(x, y) && self.scroll.can_scroll() {
            return Some(TableHit::VScrollbar);
        }
        if !layout.hbar.is_empty() && layout.hbar.contains(x, y) && self.can_h_scroll() {
            return Some(TableHit::HScrollbar);
        }
        if !layout.header.is_empty() && layout.header.contains(x, y) {
            if let Some(col) = self.header_resize_col(layout, fx) {
                return Some(TableHit::HeaderResize { col });
            }
            let col = self.column_at(layout, x)?;
            return Some(TableHit::HeaderCell { col });
        }
        if !layout.body.is_empty() && layout.body.contains(x, y) {
            let col = self.column_at(layout, x)?;
            let row = self.row_at(layout, y)?;
            return Some(TableHit::Cell { row, col });
        }
        None
    }

    /// Hit-test `(x, y)` inside `layout` (integer-cell approximation).
    ///
    /// Header column resize handles cover ±1/2 character cell around the
    /// divider line; at integer coordinates the adjacent cells on both sides
    /// are approximated using their cell centers, so both hit the handle. Use
    /// [`TableState::hit_mouse`] for fractional precision from
    /// [`MouseEvent::fx`] / [`MouseEvent::fy`].
    pub fn hit(&self, layout: &TableLayout, x: u16, y: u16) -> Option<TableHit> {
        self.hit_at(layout, x, y, x as f32 + 0.5)
    }

    /// Fractional-pointer variant of [`TableState::hit`].
    ///
    /// Uses [`MouseEvent::fx`] / [`MouseEvent::fy`] so header column resize
    /// handles cover half a character cell on each side of the divider line.
    pub fn hit_mouse(&self, layout: &TableLayout, event: MouseEvent) -> Option<TableHit> {
        self.hit_at(layout, event.x, event.y, event.fx())
    }

    fn can_h_scroll(&self) -> bool {
        self.h_scroll_max() > 0
    }

    fn begin_vscroll_drag(&mut self, layout: &TableLayout, fy: f32) -> bool {
        if layout.vbar.is_empty() || layout.vbar.h == 0 || self.rows_len == 0 {
            return false;
        }
        let max_off = self.scroll.max_offset();
        if max_off == 0 {
            return false;
        }
        let lane = layout.vbar.h as f32;
        let pointer = ((fy - layout.vbar.y as f32) / lane).clamp(0.0, 1.0);
        let thumb_frac = (self.scroll.viewport() as f32 / self.rows_len as f32).clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let current_start = if travel > 0.0 {
            (self.scroll.offset() as f32 / max_off as f32).clamp(0.0, 1.0) * travel
        } else {
            0.0
        };
        let grab = if pointer >= current_start && pointer <= current_start + thumb_frac {
            (pointer - current_start).clamp(0.0, thumb_frac)
        } else {
            thumb_frac * 0.5
        };
        self.drag = Some(Drag::VScroll { grab });
        self.apply_vscroll_drag(layout, fy, grab)
    }

    fn apply_vscroll_drag(&mut self, layout: &TableLayout, fy: f32, grab: f32) -> bool {
        if layout.vbar.is_empty() || layout.vbar.h == 0 {
            return false;
        }
        let max_off = self.scroll.max_offset();
        if max_off == 0 || self.rows_len == 0 {
            return false;
        }
        let lane = layout.vbar.h as f32;
        let pointer = ((fy - layout.vbar.y as f32) / lane).clamp(0.0, 1.0);
        let thumb_frac = (self.scroll.viewport() as f32 / self.rows_len as f32).clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let target = if travel > 0.0 {
            let start = (pointer - grab).clamp(0.0, travel);
            ((start / travel) * max_off as f32)
                .round()
                .clamp(0.0, max_off as f32) as usize
        } else {
            0
        };
        self.scroll.scroll_to(target)
    }

    fn begin_hscroll_drag(&mut self, layout: &TableLayout, fx: f32) -> bool {
        if layout.hbar.is_empty() || layout.hbar.w == 0 {
            return false;
        }
        let (prefixes, view_w, scrollable) = self.h_metrics();
        if scrollable == 0 {
            return false;
        }
        let total = *prefixes.last().unwrap_or(&0);
        let max_off = self.h_scroll_max();
        if max_off == 0 || total == 0 {
            return false;
        }
        let lane = layout.hbar.w as f32;
        let pointer = ((fx - layout.hbar.x as f32) / lane).clamp(0.0, 1.0);
        let thumb_frac = (view_w as f32 / total as f32).clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let current_start = if travel > 0.0 {
            (self.h_offset.min(max_off) as f32 / max_off as f32) * travel
        } else {
            0.0
        };
        let grab = if pointer >= current_start && pointer <= current_start + thumb_frac {
            (pointer - current_start).clamp(0.0, thumb_frac)
        } else {
            thumb_frac * 0.5
        };
        self.drag = Some(Drag::HScroll { grab });
        self.apply_hscroll_drag(layout, fx, grab)
    }

    fn apply_hscroll_drag(&mut self, layout: &TableLayout, fx: f32, grab: f32) -> bool {
        if layout.hbar.is_empty() || layout.hbar.w == 0 {
            return false;
        }
        let (prefixes, view_w, scrollable) = self.h_metrics();
        if scrollable == 0 {
            return false;
        }
        let total = *prefixes.last().unwrap_or(&0);
        let max_off = self.h_scroll_max();
        if max_off == 0 || total == 0 {
            return false;
        }
        let lane = layout.hbar.w as f32;
        let pointer = ((fx - layout.hbar.x as f32) / lane).clamp(0.0, 1.0);
        let thumb_frac = (view_w as f32 / total as f32).clamp(0.0, 1.0);
        let travel = (1.0 - thumb_frac).max(0.0);
        let target = if travel > 0.0 {
            let start = (pointer - grab).clamp(0.0, travel);
            ((start / travel) * max_off as f32)
                .round()
                .clamp(0.0, max_off as f32) as u16
        } else {
            0
        };
        let changed = target != self.h_offset;
        self.h_offset = target;
        changed
    }

    /// Handle a mouse event against `area` (layout is computed internally).
    ///
    /// Active header-resize and scrollbar drags continue regardless of where
    /// the pointer is; keep forwarding `Drag`/`Up` events even outside `area`
    /// (see [`TableState::is_dragging`]) so the window's mouse capture keeps
    /// the drag alive.
    pub fn handle_mouse(&mut self, area: Rect, event: MouseEvent) -> Option<TableEvent> {
        let layout = self.layout(area);

        // Continue an in-progress column resize or scrollbar drag.
        if let Some(drag) = self.drag {
            match drag {
                Drag::ColumnResize {
                    col,
                    start_x,
                    start_width,
                } => match event.kind {
                    MouseKind::Drag(MouseButton::Left) => {
                        let delta = event.x as i32 - start_x as i32;
                        let width = (start_width as i32 + delta).max(1) as u16;
                        if self.set_column_width(col, width) {
                            return Some(TableEvent::ColumnResized {
                                col,
                                width: self.columns[col].width,
                            });
                        }
                        return None;
                    }
                    MouseKind::Up(MouseButton::Left) => {
                        self.drag = None;
                        return None;
                    }
                    _ => {}
                },
                Drag::VScroll { .. } | Drag::HScroll { .. } => {}
            }
        }
        if let Some(Drag::VScroll { grab }) = self.drag {
            match event.kind {
                MouseKind::Drag(MouseButton::Left) => {
                    return self
                        .apply_vscroll_drag(&layout, event.fy(), grab)
                        .then_some(TableEvent::Scrolled);
                }
                MouseKind::Up(MouseButton::Left) => {
                    self.drag = None;
                    return None;
                }
                _ => {}
            }
        }
        if let Some(Drag::HScroll { grab }) = self.drag {
            match event.kind {
                MouseKind::Drag(MouseButton::Left) => {
                    return self
                        .apply_hscroll_drag(&layout, event.fx(), grab)
                        .then_some(TableEvent::Scrolled);
                }
                MouseKind::Up(MouseButton::Left) => {
                    self.drag = None;
                    return None;
                }
                _ => {}
            }
        }

        // Wheel scrolling anywhere inside the table (3 rows / columns per
        // notch).
        if layout.area.contains(event.x, event.y) {
            match event.kind {
                MouseKind::ScrollUp => {
                    let changed = if event.shift {
                        self.scroll_h_by(-ScrollState::WHEEL_STEP)
                    } else {
                        self.scroll.scroll_by(-ScrollState::WHEEL_STEP)
                    };
                    return changed.then_some(TableEvent::Scrolled);
                }
                MouseKind::ScrollDown => {
                    let changed = if event.shift {
                        self.scroll_h_by(ScrollState::WHEEL_STEP)
                    } else {
                        self.scroll.scroll_by(ScrollState::WHEEL_STEP)
                    };
                    return changed.then_some(TableEvent::Scrolled);
                }
                MouseKind::ScrollLeft => {
                    let changed = self.scroll_h_by(-ScrollState::WHEEL_STEP);
                    return changed.then_some(TableEvent::Scrolled);
                }
                MouseKind::ScrollRight => {
                    let changed = self.scroll_h_by(ScrollState::WHEEL_STEP);
                    return changed.then_some(TableEvent::Scrolled);
                }
                _ => {}
            }
        }

        let hit = self.hit_mouse(&layout, event)?;
        match hit {
            TableHit::VScrollbar => match event.kind {
                MouseKind::Down(MouseButton::Left) => self
                    .begin_vscroll_drag(&layout, event.fy())
                    .then_some(TableEvent::Scrolled),
                _ => None,
            },
            TableHit::HScrollbar => match event.kind {
                MouseKind::Down(MouseButton::Left) => self
                    .begin_hscroll_drag(&layout, event.fx())
                    .then_some(TableEvent::Scrolled),
                _ => None,
            },
            TableHit::HeaderResize { col } => {
                if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                    if event.clicks >= 2 {
                        // Double-click on a column's right resize boundary
                        // auto-fits the left/preceding column only; never
                        // starts a drag, toggles sort or selects a cell.
                        self.drag = None;
                        if self.auto_fit_column(col) {
                            return Some(TableEvent::ColumnResized {
                                col,
                                width: self.columns[col].width,
                            });
                        }
                        return None;
                    }
                    self.drag = Some(Drag::ColumnResize {
                        col,
                        start_x: event.x,
                        start_width: self.columns[col].width,
                    });
                }
                None
            }
            TableHit::HeaderCell { col } => {
                if !matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                    return None;
                }
                if self.columns[col].sortable {
                    let was_sorted_here = self.sort.is_some_and(|s| s.col == col);
                    match self.toggle_sort(col) {
                        Some(sort) => Some(TableEvent::SortChanged {
                            col: sort.col,
                            ascending: sort.ascending,
                        }),
                        None if was_sorted_here => Some(TableEvent::SortCleared { col }),
                        None => None,
                    }
                } else {
                    Some(TableEvent::HeaderClick { col })
                }
            }
            TableHit::Cell { row, col } => match event.kind {
                MouseKind::Down(MouseButton::Left) => {
                    self.selected_row = Some(row);
                    self.selected_col = col;
                    self.scroll.ensure_visible(row);
                    self.ensure_col_visible(col);
                    if event.clicks >= 2 {
                        Some(TableEvent::ActivateCell { row, col })
                    } else {
                        Some(TableEvent::SelectCell { row, col })
                    }
                }
                MouseKind::Down(MouseButton::Right) => {
                    self.selected_row = Some(row);
                    self.selected_col = col;
                    self.scroll.ensure_visible(row);
                    self.ensure_col_visible(col);
                    Some(TableEvent::ContextMenu { row, col })
                }
                _ => None,
            },
        }
    }

    /// Handle a navigation key for a focused table. Call [`TableState::layout`]
    /// first so the viewport dimensions are known.
    pub fn handle_key(&mut self, key: Key) -> Option<TableEvent> {
        let col_count = self.columns.len();
        match key {
            Key::Esc => {
                self.cancel_drag();
                Some(TableEvent::Cancel)
            }
            Key::Enter => {
                let row = self
                    .selected_row
                    .or_else(|| (self.rows_len > 0).then_some(0))?;
                if self.selected_row.is_none() {
                    self.select_row(row);
                }
                Some(TableEvent::ActivateCell {
                    row,
                    col: self.selected_col.min(col_count.saturating_sub(1)),
                })
            }
            Key::Up | Key::Down => {
                if self.rows_len == 0 {
                    return None;
                }
                let up = matches!(key, Key::Up);
                let next = match self.selected_row {
                    Some(r) if up => r.saturating_sub(1),
                    Some(r) => (r + 1).min(self.rows_len - 1),
                    None if up => self.rows_len - 1,
                    None => 0,
                };
                if self.selected_row == Some(next) && self.selected_row.is_some() {
                    return None;
                }
                self.selected_row = Some(next);
                self.scroll.ensure_visible(next);
                Some(TableEvent::SelectCell {
                    row: next,
                    col: self.selected_col,
                })
            }
            Key::PageUp | Key::PageDown => {
                if self.rows_len == 0 {
                    return None;
                }
                let step = self.scroll.viewport().max(1) as i64;
                let delta = if matches!(key, Key::PageUp) {
                    -step
                } else {
                    step
                };
                let current = match self.selected_row {
                    Some(r) => r as i64,
                    None if delta > 0 => -1,
                    None => self.rows_len as i64,
                };
                let next = (current + delta).clamp(0, self.rows_len as i64 - 1) as usize;
                if self.selected_row == Some(next) {
                    return None;
                }
                self.selected_row = Some(next);
                self.scroll.ensure_visible(next);
                Some(TableEvent::SelectCell {
                    row: next,
                    col: self.selected_col,
                })
            }
            Key::Home | Key::End => {
                if self.rows_len == 0 {
                    return None;
                }
                let next = if matches!(key, Key::Home) {
                    0
                } else {
                    self.rows_len - 1
                };
                if self.selected_row == Some(next) {
                    return None;
                }
                self.selected_row = Some(next);
                self.scroll.ensure_visible(next);
                Some(TableEvent::SelectCell {
                    row: next,
                    col: self.selected_col,
                })
            }
            Key::Left | Key::Right => {
                if col_count == 0 {
                    return None;
                }
                let delta = if matches!(key, Key::Left) { -1i32 } else { 1 };
                let next =
                    (self.selected_col as i32 + delta).clamp(0, col_count as i32 - 1) as usize;
                let col_changed = next != self.selected_col;
                if col_changed {
                    self.selected_col = next;
                    self.ensure_col_visible(next);
                }
                if let Some(row) = self.selected_row {
                    Some(TableEvent::SelectCell { row, col: next })
                } else if col_changed || self.h_scroll() > 0 {
                    Some(TableEvent::Scrolled)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Render full-width row backgrounds for all visible data rows.
    ///
    /// Paint order is: selected row (`selected_row_style`) over the alternating
    /// row styles (`row_style` for even rows, `row_alt_style` for odd rows).
    /// Alternation uses the data row index in the current (filtered) row set.
    /// Each row spans the entire table width (`layout.area.x..right`), including
    /// any space outside the body columns and the vertical scrollbar lane.
    /// Before applying row styles, all characters in the visible body/hbar
    /// region are cleared to spaces while preserving each cell's existing
    /// style, so previously drawn columns/glyphs never remain after scrolling
    /// or content changes. Rows whose resolved style is [`Style::DEFAULT`]
    /// then skip the style fill so the underlying background is preserved
    /// (glyphs are still cleared), which makes stripes opt-in.
    ///
    /// Call this once before drawing cell text/header/scrollbars. Cell text
    /// drawn afterwards should either leave its background as `Color::Reset`
    /// or use [`TableState::cell_style`] so the row background shows through;
    /// [`TableState::render_cell_text`] clears only the visible cell row it
    /// draws and preserves those backgrounds.
    pub fn render_rows(&self, view: &mut View<'_>, layout: &TableLayout, style: &TableStyle) {
        if !layout.area.is_empty() && !layout.body.is_empty() {
            // Erase stale glyphs across the whole body/hbar region first,
            // preserving existing backgrounds, so horizontal scrolling across
            // columns cannot leave remnants from previous frames.
            let clear_rect = Rect::new(
                layout.area.x,
                layout.body.y,
                layout.area.w,
                layout.area.bottom().saturating_sub(layout.body.y),
            );
            view.clear_glyphs(clear_rect);
            for row in self.visible_rows() {
                let Some(row_rect) = self.row_rect(layout, row) else {
                    continue;
                };
                let row_style = self.row_style_for(row, style);
                if row_style == Style::DEFAULT {
                    continue;
                }
                let full_row = Rect::new(layout.area.x, row_rect.y, layout.area.w, row_rect.h);
                view.fill_style(full_row, row_style);
            }
        }
        self.render_bodyside_vertical_lines(view, layout, style);
    }

    /// Draw the boundary rules for one table region (header or body) when the
    /// region is non-empty.
    fn draw_vertical_lines_in_region(
        &self,
        view: &mut View<'_>,
        layout: &TableLayout,
        region: Rect,
        line: Line,
    ) {
        if region.is_empty() || region.w == 0 || region.h == 0 {
            return;
        }
        let left = region.x;
        let width = region.w;
        let mut boundaries = vec![0u16, width];
        for col in 0..self.columns.len() {
            let Some(span) = self.column_span(layout, col) else {
                continue;
            };
            let x = span.visible.x;
            let w = span.visible.w;
            let start = x.saturating_sub(left).min(width);
            let end = x.saturating_add(w).saturating_sub(left).min(width);
            boundaries.push(start);
            boundaries.push(end);
        }
        boundaries.sort_unstable();
        boundaries.dedup();
        let mut layer = view.region(region);
        for dx in boundaries {
            layer.vline(dx, 0, region.h, line);
        }
    }

    fn render_bodyside_vertical_lines(
        &self,
        view: &mut View<'_>,
        layout: &TableLayout,
        style: &TableStyle,
    ) {
        if style.vertical_lines && style.vertical_body_lines {
            self.draw_vertical_lines_in_region(view, layout, layout.body, style.vertical_line);
        }
    }

    /// Draw vertical column and table-edge rules on cell boundaries using the
    /// boundary-rule layer (`View::vline`).
    ///
    /// By default ([`TableStyle::vertical_lines`] `true`,
    /// [`TableStyle::vertical_body_lines`] `false`), rules are drawn at the
    /// header's left/right edges and every visible column boundary, spanning
    /// only the header row. Set [`TableStyle::vertical_body_lines`] to `true`
    /// to also draw them across the visible data-body rows
    /// ([`TableStyle::vertical_lines`] remains the master switch). Fixed
    /// columns, continuous horizontal scroll clipping and the scrollbar lanes
    /// are respected (rules stay within the header/body width and never cover
    /// the vertical scrollbar lane). Rules never occupy cells or change column
    /// widths/text positions.
    ///
    /// [`TableState::render_header`] calls the header portion automatically and
    /// [`TableState::render_rows`] calls the body portion only when
    /// `vertical_body_lines` is enabled; use this method directly for custom
    /// table renderers that still want the built-in vertical rules.
    pub fn render_vertical_lines(
        &self,
        view: &mut View<'_>,
        layout: &TableLayout,
        style: &TableStyle,
    ) {
        if !style.vertical_lines || layout.area.is_empty() {
            return;
        }
        self.draw_vertical_lines_in_region(view, layout, layout.header, style.vertical_line);
        self.render_bodyside_vertical_lines(view, layout, style);
    }

    /// Resolve the row style for `row`: selected rows use
    /// `selected_row_style`, otherwise odd rows use `row_alt_style` and even
    /// rows use `row_style`.
    pub fn row_style_for(&self, row: usize, style: &TableStyle) -> Style {
        if self.selected_row == Some(row) {
            style.selected_row_style
        } else if row % 2 == 1 {
            style.row_alt_style
        } else {
            style.row_style
        }
    }

    /// Render the fixed header row with column titles, alignment and sort
    /// indicators (` ↑` / ` ↓`).
    ///
    /// Titles are aligned within each column's full unclipped width and then
    /// clipped on both sides to the visible header span (including fixed
    /// columns and continuous horizontal scroll), so partially scrolled
    /// headers move with their column and never re-align to the clipped edge
    /// or overlap adjacent/fixed columns.
    pub fn render_header(&self, view: &mut View<'_>, layout: &TableLayout, style: &TableStyle) {
        if layout.header.is_empty() {
            return;
        }
        view.fill_char(layout.header, ' ', style.header_style);
        for col in 0..self.columns.len() {
            let Some(span) = self.header_cell_span(layout, col) else {
                continue;
            };
            let col_def = &self.columns[col];
            let sorted = self.sort.is_some_and(|s| s.col == col);
            let mut title = col_def.title.clone();
            if sorted {
                let arrow = if self.sort.is_some_and(|s| s.ascending) {
                    " ↑"
                } else {
                    " ↓"
                };
                title.push_str(arrow);
            }
            let eff = if sorted {
                style.header_sort_style
            } else {
                style.header_style
            };
            span.render_text(view, &title, col_def.align, eff);
        }
        if style.vertical_lines {
            self.draw_vertical_lines_in_region(view, layout, layout.header, style.vertical_line);
        }
    }

    /// Render vertical and horizontal pixel-vector scrollbar lanes when
    /// content overflows.
    ///
    /// Both lanes use [`TableStyle::scrollbar_style`]: lane cells are cleared
    /// to the track fill color (theme page background), the track/thumb are
    /// drawn through [`View::vector`] with fractional thumb geometry, and the
    /// optional lane border is stroked around each outer lane rectangle
    /// (purely visual; hit/drag geometry is unchanged). When both scrollbars
    /// are drawn, the shared bottom-right corner cell is cleared to the track
    /// background as well. [`TableState::render_scrollbars_chars`] provides
    /// the character-cell variant.
    pub fn render_scrollbars(&self, view: &mut View<'_>, layout: &TableLayout, style: &TableStyle) {
        let scrollbar = style.scrollbar_style;
        let draw_v = !layout.vbar.is_empty() && self.scroll.can_scroll();
        if draw_v {
            self.scroll.draw_scrollbar(view, layout.vbar, &scrollbar);
        }
        if layout.hbar.is_empty() || !self.can_h_scroll() {
            return;
        }
        let (prefixes, view_w, _) = self.h_metrics();
        let total = *prefixes.last().unwrap_or(&0);
        let bar_w = layout.hbar.w as f64;
        if bar_w <= 0.0 || total == 0 {
            return;
        }
        let thumb_w = ((view_w as f64 * bar_w) / total as f64)
            .min(bar_w)
            .max(f64::EPSILON);
        let max_off = self.h_scroll_max() as f64;
        if max_off <= 0.0 {
            return;
        }
        let travel = (bar_w - thumb_w).max(0.0);
        let start = (self.h_offset as f64 / max_off).clamp(0.0, 1.0) * travel;
        scrollbar.draw_horizontal(view, layout.hbar, start as f32, thumb_w as f32);
        if draw_v && !layout.area.is_empty() {
            view.fill_char(
                Rect::new(layout.area.right() - 1, layout.area.bottom() - 1, 1, 1),
                ' ',
                Style::new().bg(scrollbar.track.color),
            );
        }
    }

    /// Character-cell variant of [`TableState::render_scrollbars`]: vertical
    /// track/thumb use `│`/`█` and horizontal use `─`/`█`.
    pub fn render_scrollbars_chars(
        &self,
        view: &mut View<'_>,
        layout: &TableLayout,
        style: &TableStyle,
    ) {
        let scrollbar = style.scrollbar_style;
        let draw_v = !layout.vbar.is_empty() && self.scroll.can_scroll();
        if draw_v {
            self.scroll
                .draw_scrollbar_chars(view, layout.vbar, &scrollbar);
        }
        if layout.hbar.is_empty() || !self.can_h_scroll() {
            return;
        }
        let (prefixes, view_w, _) = self.h_metrics();
        let total = *prefixes.last().unwrap_or(&0);
        let bar_w = layout.hbar.w as usize;
        if bar_w == 0 || total == 0 {
            return;
        }
        let thumb_w = ((view_w as u64 * bar_w as u64) / total as u64).max(1) as usize;
        let thumb_w = thumb_w.min(bar_w);
        let max_off = self.h_scroll_max() as usize;
        if max_off == 0 {
            return;
        }
        let travel = bar_w - thumb_w;
        let start = (self.h_offset as usize * travel) / max_off;
        let track = "─";
        let thumb = "█";
        let track_style = scrollbar.char_track_style();
        let thumb_style = scrollbar.char_thumb_style();
        let mut bar = view.region(layout.hbar);
        for x in 0..layout.hbar.w {
            let xi = x as usize;
            let (ch, st) = if xi >= start && xi < start + thumb_w {
                (thumb, thumb_style)
            } else {
                (track, track_style)
            };
            bar.print(x, 0, ch, st);
        }
        if draw_v && !layout.area.is_empty() {
            view.fill_char(
                Rect::new(layout.area.right() - 1, layout.area.bottom() - 1, 1, 1),
                ' ',
                Style::new().bg(scrollbar.track.color),
            );
        }
    }

    /// Convenience: overlay the selected-row/cell or alternating row style
    /// over `base` for custom cell renderers.
    ///
    /// Selected rows (and the selected cell) take precedence over the
    /// alternating row background. For unselected rows the stripe's background
    /// color (or foreground when `REVERSED`) is applied on top of `base` when
    /// explicitly set; `Style::DEFAULT` stripes leave `base` unchanged.
    pub fn cell_style(&self, row: usize, col: usize, base: Style, style: &TableStyle) -> Style {
        if self.selected_row == Some(row) {
            let base_mods = base.mods;
            if self.selected_col == col {
                let mut s = style.selected_cell_style;
                s.mods = s.mods.union(base_mods);
                s
            } else {
                let mut s = style.selected_row_style;
                s.mods = s.mods.union(base_mods);
                s
            }
        } else {
            let row_style = self.row_style_for(row, style);
            if row_style == Style::DEFAULT {
                return base;
            }
            let bg = if row_style.mods.contains(Mods::REVERSED) {
                row_style.fg
            } else {
                row_style.bg
            };
            if bg.is_reset() {
                base
            } else {
                Style { bg, ..base }
            }
        }
    }

    /// Truncate text to fit a cell width for custom cell renderers.
    pub fn clip_text(text: &str, width: u16) -> String {
        let mut out = String::new();
        let mut used = 0u16;
        for ch in text.chars() {
            let w = crate::buffer::char_width(ch);
            if used.saturating_add(w) > width {
                break;
            }
            out.push(ch);
            used += w;
        }
        out
    }

    /// Width of a text prefix capped to `width`.
    pub fn text_fit(text: &str, width: u16) -> u16 {
        text_width(text).min(width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::style::Mods;

    fn mouse_frac(
        x: u16,
        y: u16,
        x_frac: u8,
        y_frac: u8,
        kind: MouseKind,
        clicks: u8,
    ) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac,
            y_frac,
            kind,
            clicks,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    fn mouse_click(x: u16, y: u16, right: bool, clicks: u8) -> MouseEvent {
        mouse_frac(
            x,
            y,
            0,
            0,
            MouseKind::Down(if right {
                MouseButton::Right
            } else {
                MouseButton::Left
            }),
            clicks,
        )
    }

    #[test]
    fn row_span_rect_spans_visible_columns_and_excludes_scrollbars() {
        let columns: Vec<TableColumn> = (0..5)
            .map(|i| TableColumn::new(format!("C{i}"), 10))
            .collect();
        let mut table = TableState::new(columns);
        table.set_row_count(20);
        table.set_fixed_columns(2);
        let area = Rect::new(2, 3, 28, 7);
        table.layout(area);
        assert!(table.scroll_rows_by(2));
        assert!(table.scroll_h_by(7));
        let layout = table.layout(area);
        assert!(!layout.body.is_empty());
        assert!(!layout.vbar.is_empty());
        assert!(!layout.hbar.is_empty());

        let span = table.row_span_rect(&layout, 3).unwrap();
        assert_eq!(span, table.row_rect(&layout, 3).unwrap());
        assert_eq!(
            span,
            Rect::new(layout.body.x, layout.body.y + 1, layout.body.w, 1)
        );
        assert_eq!(span.x, area.x);
        // Covers fixed + scrolled visible columns and stays out of scrollbar lanes.
        assert_eq!(span.right(), layout.body.right());
        assert!(span.right() <= layout.vbar.x);
        assert!(span.bottom() <= layout.hbar.y);
        let visible = table.visible_columns(&layout);
        assert!(visible.len() >= 2);
        let min_x = visible
            .iter()
            .filter_map(|&col| table.cell_rect(&layout, 3, col))
            .map(|rect| rect.x)
            .min()
            .unwrap();
        let max_right = visible
            .iter()
            .filter_map(|&col| table.cell_rect(&layout, 3, col))
            .map(|rect| rect.right())
            .max()
            .unwrap();
        assert_eq!(min_x, span.x);
        assert_eq!(max_right, span.right());

        // Hidden rows return None; row height is respected and clipped.
        assert_eq!(table.row_span_rect(&layout, 0), None);
        table.set_row_height(2);
        table.scroll_rows_by(-2);
        let layout = table.layout(area);
        let span = table.row_span_rect(&layout, 0).unwrap();
        assert_eq!(span.h, 2.min(layout.body.h));
        assert_eq!(table.row_span_rect(&layout, 20), None);
    }

    #[test]
    fn table_resize_pointer_shape_and_cursor_reset() {
        use crate::app::{Context, PointerShape};
        let mut table = TableState::new(vec![
            TableColumn::new("ID", 8),
            TableColumn::new("Fixed", 8).resizable(false),
            TableColumn::new("Name", 10),
        ]);
        table.set_row_count(5);
        let area = Rect::new(0, 0, 40, 10);
        let layout = table.layout(area);
        let h0 = table.header_cell_rect(&layout, 0).unwrap();
        let h1 = table.header_cell_rect(&layout, 1).unwrap();
        let cell = table.cell_rect(&layout, 1, 0).unwrap();
        let resize_x = h0.right() - 1;

        // Resize handle hit region maps to horizontal-resize pointer.
        assert_eq!(
            table.hit(&layout, resize_x, h0.y),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(
            table.pointer_shape_at(&layout, resize_x, h0.y),
            PointerShape::ResizeHorizontal
        );
        // Header cell body, data cells, non-resizable edges and outside the
        // table stay default arrow.
        assert_eq!(
            table.pointer_shape_at(&layout, h0.x + 1, h0.y),
            PointerShape::Arrow
        );
        assert_eq!(
            table.pointer_shape_at(&layout, cell.x + 1, cell.y),
            PointerShape::Arrow
        );
        let h1_resize_x = h1.right() - 1;
        assert_ne!(
            table.hit(&layout, h1_resize_x, h1.y),
            Some(TableHit::HeaderResize { col: 1 })
        );
        assert_eq!(
            table.pointer_shape_at(&layout, h1_resize_x, h1.y),
            PointerShape::Arrow
        );
        assert_eq!(
            table.pointer_shape_at(&layout, area.right() + 5, area.y),
            PointerShape::Arrow
        );

        // Cursor request on Context: ResizeHorizontal over the handle, Arrow
        // elsewhere, and reset_cursor restores default Arrow.
        let mut ctx = Context::new(80, 24);
        table.apply_pointer_shape(&mut ctx, &layout, resize_x, h0.y);
        assert_eq!(ctx.take_cursor(), Some(PointerShape::ResizeHorizontal));
        table.apply_pointer_shape(&mut ctx, &layout, cell.x + 1, cell.y);
        assert_eq!(ctx.take_cursor(), Some(PointerShape::Arrow));
        ctx.set_cursor(PointerShape::ResizeHorizontal);
        ctx.reset_cursor();
        assert_eq!(ctx.take_cursor(), Some(PointerShape::Arrow));

        // Active column-resize drag keeps the resize pointer even when the
        // pointer leaves the header/table.
        let down = mouse_frac(
            resize_x,
            h0.y,
            200,
            0,
            MouseKind::Down(MouseButton::Left),
            1,
        );
        assert_eq!(table.handle_mouse(area, down), None);
        assert!(table.is_dragging());
        assert_eq!(
            table.pointer_shape_at(&layout, 200, 200),
            PointerShape::ResizeHorizontal
        );
        let up = MouseEvent {
            x: 200,
            y: 200,
            kind: MouseKind::Up(MouseButton::Left),
            ..down
        };
        assert_eq!(table.handle_mouse(area, up), None);
        assert!(!table.is_dragging());
        assert_eq!(
            table.pointer_shape_at(&layout, 200, 200),
            PointerShape::Arrow
        );
        // Releasing while still over the handle keeps resize hover shape.
        assert_eq!(table.handle_mouse(area, down), None);
        assert_eq!(table.handle_mouse(area, up), None);
        assert_eq!(
            table.pointer_shape_at(&layout, resize_x, h0.y),
            PointerShape::ResizeHorizontal
        );

        // Explicit cancel_drag and Esc cancel both clear drag + resize shape.
        assert_eq!(table.handle_mouse(area, down), None);
        assert!(table.cancel_drag());
        assert!(!table.cancel_drag());
        assert!(!table.is_dragging());
        assert_eq!(
            table.pointer_shape_at(&layout, 200, 200),
            PointerShape::Arrow
        );
        assert_eq!(table.handle_mouse(area, down), None);
        assert!(table.is_dragging());
        assert_eq!(table.handle_key(Key::Esc), Some(TableEvent::Cancel));
        assert!(!table.is_dragging());
        assert_eq!(
            table.pointer_shape_at(&layout, 200, 200),
            PointerShape::Arrow
        );
    }

    #[test]
    fn table_virtualizes_10000_rows_and_20_columns() {
        let columns: Vec<TableColumn> = (0..20)
            .map(|i| TableColumn::new(format!("C{i:02}"), 8))
            .collect();
        let mut table = TableState::new(columns);
        table.set_fixed_columns(1);
        table.set_row_count(10_000);
        let area = Rect::new(0, 0, 60, 20);
        let layout = table.layout(area);
        assert_eq!(layout.header.y, 0);
        assert_eq!(layout.body.y, 1);
        assert_eq!(layout.vbar.w, 1);
        assert_eq!(layout.hbar.h, 1);
        assert_eq!(table.visible_rows(), 0..18);
        assert!(table.h_scroll_max() > 0);

        // Fixed column 0 stays at the left; scrollable columns follow it.
        assert_eq!(table.column_rect(&layout, 0), Some(Rect::new(0, 1, 8, 18)));
        assert_eq!(table.column_rect(&layout, 1), Some(Rect::new(8, 1, 8, 18)));
        // Column 7 is clipped at the body's right edge; columns beyond are hidden.
        assert_eq!(table.column_rect(&layout, 7), Some(Rect::new(56, 1, 3, 18)));
        assert_eq!(table.column_rect(&layout, 8), None);
        assert_eq!(table.visible_rows().len(), 18);
        assert!(table.cell_rect(&layout, 17, 1).is_some());
        assert!(table.cell_rect(&layout, 18, 1).is_none());
        assert!(table.cell_rect(&layout, 9_999, 1).is_none());

        // Horizontal scrolling by cells keeps header and rows aligned.
        assert!(table.scroll_h_to(8));
        let layout2 = table.layout(area);
        assert_eq!(table.column_rect(&layout2, 1), None);
        let c2 = table.column_rect(&layout2, 2).unwrap();
        let h2 = table.header_cell_rect(&layout2, 2).unwrap();
        let cell = table.cell_rect(&layout2, 0, 2).unwrap();
        assert_eq!(c2.x, 8);
        assert_eq!(h2.x, cell.x);
        assert_eq!(h2.w, cell.w);
    }

    #[test]
    fn table_keyboard_selection_and_filter_recount() {
        let mut table = TableState::new(vec![
            TableColumn::new("ID", 6),
            TableColumn::new("Name", 10),
        ]);
        table.set_row_count(10_000);
        let area = Rect::new(0, 0, 40, 10);
        table.layout(area);
        assert_eq!(
            table.handle_key(Key::Down),
            Some(TableEvent::SelectCell { row: 0, col: 0 })
        );
        assert_eq!(
            table.handle_key(Key::Down),
            Some(TableEvent::SelectCell { row: 1, col: 0 })
        );
        assert_eq!(
            table.handle_key(Key::PageDown),
            Some(TableEvent::SelectCell {
                row: 1 + table.scroll.viewport() as usize,
                col: 0
            })
        );
        assert_eq!(
            table.handle_key(Key::End),
            Some(TableEvent::SelectCell { row: 9_999, col: 0 })
        );
        let visible = table.visible_rows();
        assert!(visible.contains(&9_999));
        assert_eq!(visible.end, 10_000);
        assert_eq!(
            table.handle_key(Key::Enter),
            Some(TableEvent::ActivateCell { row: 9_999, col: 0 })
        );
        assert_eq!(
            table.handle_key(Key::Home),
            Some(TableEvent::SelectCell { row: 0, col: 0 })
        );
        assert_eq!(
            table.handle_key(Key::Right),
            Some(TableEvent::SelectCell { row: 0, col: 1 })
        );
        assert_eq!(table.handle_key(Key::Esc), Some(TableEvent::Cancel));

        // Filtering recomputes row count and clamps selection/scroll.
        table.select_row(500);
        table.set_row_count(5);
        assert_eq!(table.selected_row(), Some(4));
        let layout = table.layout(area);
        assert!(table.visible_rows().end <= 5);
        assert!(table.cell_rect(&layout, 4, 0).is_some());
        assert!(table.cell_rect(&layout, 5, 0).is_none());
    }

    #[test]
    fn table_header_resize_uses_half_cell_each_side_of_divider() {
        use crate::app::{Context, PointerShape};
        let mut table = TableState::new(vec![
            TableColumn::new("ID", 6),
            TableColumn::new("Name", 10),
        ]);
        table.set_row_count(5);
        let area = Rect::new(0, 0, 30, 8);
        let layout = table.layout(area);
        let h0 = table.header_cell_rect(&layout, 0).unwrap();
        let boundary = h0.right();
        let y = h0.y;
        let down = |x, x_frac| mouse_frac(x, y, x_frac, 0, MouseKind::Down(MouseButton::Left), 1);

        // ±1/2 cell around the divider: right half of the last character of
        // column 0 and left half of the first character of column 1 resize
        // column 0.
        assert_eq!(
            table.hit_mouse(&layout, down(boundary - 1, 128)),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(
            table.hit_mouse(&layout, down(boundary, 0)),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(
            table.hit_mouse(&layout, down(boundary, 128)),
            Some(TableHit::HeaderResize { col: 0 })
        );
        // Just beyond on either side falls back to the header cells.
        assert_eq!(
            table.hit_mouse(&layout, down(boundary - 1, 127)),
            Some(TableHit::HeaderCell { col: 0 })
        );
        assert_eq!(
            table.hit_mouse(&layout, down(boundary, 129)),
            Some(TableHit::HeaderCell { col: 1 })
        );
        assert_eq!(
            table.pointer_shape_at_mouse(&layout, down(boundary - 1, 128)),
            PointerShape::ResizeHorizontal
        );
        assert_eq!(
            table.pointer_shape_at_mouse(&layout, down(boundary, 128)),
            PointerShape::ResizeHorizontal
        );
        assert_eq!(
            table.pointer_shape_at_mouse(&layout, down(boundary, 129)),
            PointerShape::Arrow
        );

        // Integer-cell API approximates via cell centers: both cells adjacent
        // to the divider hit the resize handle, while the earlier cell past
        // the last character falls back to a header cell.
        assert_eq!(
            table.hit(&layout, boundary - 1, y),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(
            table.hit(&layout, boundary, y),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(
            table.hit(&layout, boundary - 2, y),
            Some(TableHit::HeaderCell { col: 0 })
        );
        assert_eq!(
            table.pointer_shape_at(&layout, boundary - 1, y),
            PointerShape::ResizeHorizontal
        );
        assert_eq!(
            table.pointer_shape_at(&layout, boundary, y),
            PointerShape::ResizeHorizontal
        );
        assert_eq!(
            table.pointer_shape_at(&layout, boundary - 2, y),
            PointerShape::Arrow
        );

        let mut ctx = Context::new(80, 24);
        table.apply_pointer_shape_mouse(&mut ctx, &layout, down(boundary - 1, 200));
        assert_eq!(ctx.take_cursor(), Some(PointerShape::ResizeHorizontal));

        // Dragging can start from the left half (right edge of column 0) or
        // the right half (left edge of column 1).
        assert_eq!(table.handle_mouse(area, down(boundary - 1, 200)), None);
        assert!(table.is_dragging());
        assert_eq!(
            table.handle_mouse(
                area,
                mouse_frac(boundary + 2, y, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(TableEvent::ColumnResized { col: 0, width: 9 })
        );
        assert_eq!(
            table.handle_mouse(
                area,
                mouse_frac(boundary + 2, y, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert!(!table.is_dragging());

        assert!(table.set_column_width(0, 6));
        assert_eq!(table.handle_mouse(area, down(boundary, 50)), None);
        assert!(table.is_dragging());
        assert_eq!(
            table.handle_mouse(
                area,
                mouse_frac(boundary + 3, y, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(TableEvent::ColumnResized { col: 0, width: 9 })
        );
    }

    #[test]
    fn table_mouse_click_double_right_header_sort_and_resize() {
        let mut table = TableState::new(vec![
            TableColumn::new("ID", 6),
            TableColumn::new("Name", 12).sortable(false),
            TableColumn::new("Value", 10).right(),
        ]);
        table.set_row_count(100);
        let area = Rect::new(0, 0, 40, 12);
        let layout = table.layout(area);
        let cell = table.cell_rect(&layout, 2, 1).unwrap();
        assert_eq!(
            table.handle_mouse(area, mouse_click(cell.x + 1, cell.y, false, 1)),
            Some(TableEvent::SelectCell { row: 2, col: 1 })
        );
        assert!(table.is_cell_selected(2, 1));
        assert_eq!(
            table.handle_mouse(area, mouse_click(cell.x + 1, cell.y, false, 2)),
            Some(TableEvent::ActivateCell { row: 2, col: 1 })
        );
        assert_eq!(
            table.handle_mouse(area, mouse_click(cell.x + 1, cell.y, true, 1)),
            Some(TableEvent::ContextMenu { row: 2, col: 1 })
        );

        // Header sort cycles none -> asc -> desc -> cleared, then asc again.
        let h0 = table.header_cell_rect(&layout, 0).unwrap();
        let h1 = table.header_cell_rect(&layout, 1).unwrap();
        assert_eq!(
            table.handle_mouse(area, mouse_click(h0.x + 1, h0.y, false, 1)),
            Some(TableEvent::SortChanged {
                col: 0,
                ascending: true
            })
        );
        assert_eq!(
            table.handle_mouse(area, mouse_click(h0.x + 1, h0.y, false, 1)),
            Some(TableEvent::SortChanged {
                col: 0,
                ascending: false
            })
        );
        assert_eq!(
            table.handle_mouse(area, mouse_click(h0.x + 1, h0.y, false, 1)),
            Some(TableEvent::SortCleared { col: 0 })
        );
        assert_eq!(table.sort(), None);
        assert_eq!(
            table.handle_mouse(area, mouse_click(h0.x + 1, h0.y, false, 1)),
            Some(TableEvent::SortChanged {
                col: 0,
                ascending: true
            })
        );
        assert_eq!(
            table.handle_mouse(area, mouse_click(h1.x + 1, h1.y, false, 1)),
            Some(TableEvent::HeaderClick { col: 1 })
        );

        // Resize handle on the right edge of header col 0; drag grows width.
        let resize_x = h0.right() - 1;
        assert_eq!(
            table.hit(&layout, resize_x, h0.y),
            Some(TableHit::HeaderResize { col: 0 })
        );
        let resize_start_x = h0.right();
        assert_eq!(
            table.handle_mouse(area, mouse_click(resize_start_x, h0.y, false, 1)),
            None
        );
        let drag = MouseEvent {
            x: resize_start_x + 3,
            y: h0.y,
            x_frac: 0,
            y_frac: 0,
            kind: MouseKind::Drag(MouseButton::Left),
            clicks: 0,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        };
        assert_eq!(
            table.handle_mouse(area, drag),
            Some(TableEvent::ColumnResized { col: 0, width: 9 })
        );
        assert_eq!(table.columns()[0].width, 9);
        assert!(table.set_column_width(0, 5000));
        assert_eq!(table.columns()[0].width, 5000);
        assert!(table.set_column_width(0, 1));
        assert_eq!(table.columns()[0].width, table.columns()[0].min_width);
    }

    #[test]
    fn table_auto_fit_columns_respects_content_header_and_constraints() {
        let mut table = TableState::new(vec![
            TableColumn::new("ID", 12).min_width(3).max_width(20),
            TableColumn::new("Name", 10).min_width(6).max_width(12),
            TableColumn::new("Tiny", 8).min_width(6),
            TableColumn::new("Totals", 5),
            TableColumn::new("Clamped", 7).min_width(10).max_width(4),
        ]);
        // Header-only widths (no stored content widths yet): header title is
        // used and min/max constraints apply (an inverted range lets min win).
        assert_eq!(table.auto_fit_column_width(0), Some(3)); // "ID" (2) < min 3
        assert_eq!(table.auto_fit_column_width(1), Some(6)); // "Name" (4) < min 6
        assert_eq!(table.auto_fit_column_width(3), Some(6)); // "Totals"
        assert_eq!(table.auto_fit_column_width(4), Some(10)); // min 10 wins over max 4
        assert_eq!(table.auto_fit_column_width(99), None);
        assert!(!table.auto_fit_column(99));

        table.set_column_content_width(99, 40); // out of range ignored
        table.set_column_content_widths([7, 20, 2, 1, 1, 99]);
        assert_eq!(table.column_content_width(0), Some(7));
        assert_eq!(table.column_content_width(3), Some(1));
        assert_eq!(table.column_content_width(5), None);

        assert_eq!(table.auto_fit_column_width(0), Some(7));
        assert_eq!(table.auto_fit_column_width(1), Some(12)); // clamped to max 12
        assert_eq!(table.auto_fit_column_width(2), Some(6)); // clamped to min 6
        assert_eq!(table.auto_fit_column_width(3), Some(6)); // header wins over content
        assert_eq!(table.auto_fit_column_width(4), Some(10)); // min wins

        // Single-column auto-fit only changes that column.
        assert!(table.auto_fit_column(0));
        assert_eq!(table.columns()[0].width, 7);
        assert_eq!(table.columns()[1].width, 10);
        assert!(!table.auto_fit_column(0));

        // All-column auto-fit applies every target and is idempotent.
        assert!(table.auto_fit_columns());
        let widths: Vec<u16> = table.columns().iter().map(|c| c.width).collect();
        assert_eq!(widths, vec![7, 12, 6, 6, 10]);
        assert!(!table.auto_fit_columns());

        // Repeated auto-fit after content width changes picks up new widths
        // and clamps to min/max again.
        table.set_column_content_width(0, 16);
        table.set_column_content_width(1, 5); // min 6
        table.set_column_content_width(2, 9);
        assert!(table.auto_fit_columns());
        let widths: Vec<u16> = table.columns().iter().map(|c| c.width).collect();
        assert_eq!(widths, vec![16, 6, 9, 6, 10]);
        assert!(!table.auto_fit_columns());

        // Clearing one or all stored widths falls back to header-only fit.
        table.clear_column_content_width(0);
        assert_eq!(table.column_content_width(0), None);
        assert_eq!(table.auto_fit_column_width(0), Some(3)); // "ID" (2) < min 3
        assert!(table.auto_fit_column(0));
        assert_eq!(table.columns()[0].width, 3);
        table.clear_column_content_widths();
        assert_eq!(table.column_content_width(1), None);
        assert_eq!(table.auto_fit_column_width(1), Some(6));
    }

    #[test]
    fn table_auto_fit_accounts_for_sort_arrow_and_resets_with_columns() {
        let mut table = TableState::new(vec![
            TableColumn::new("ID", 10).min_width(3),
            TableColumn::new("Val", 10).min_width(3),
        ]);
        table.set_column_content_widths([1, 1]);
        table.set_sort(Some(SortState {
            col: 0,
            ascending: true,
        }));
        assert_eq!(table.auto_fit_column_width(0), Some(4)); // "ID ↑"
        assert_eq!(table.auto_fit_column_width(1), Some(3)); // "Val"
        assert!(table.auto_fit_columns());
        assert_eq!(table.columns()[0].width, 4);
        assert_eq!(table.columns()[1].width, 3);

        table.set_sort(Some(SortState {
            col: 0,
            ascending: false,
        }));
        assert_eq!(table.auto_fit_column_width(0), Some(4)); // "ID ↓"
        table.set_sort(None);
        assert_eq!(table.auto_fit_column_width(0), Some(3));
        assert!(table.auto_fit_column(0));
        assert_eq!(table.columns()[0].width, 3);

        // Replacing columns clears stored content widths (header-only again).
        table.set_columns(vec![TableColumn::new("New", 8)]);
        assert_eq!(table.column_content_width(0), None);
        assert_eq!(table.auto_fit_column_width(0), Some(3));
    }

    #[test]
    fn table_auto_fit_column_clamps_horizontal_scroll() {
        let mut table = TableState::new(vec![
            TableColumn::new("A", 20),
            TableColumn::new("B", 20),
            TableColumn::new("C", 20),
        ]);
        table.set_row_count(5);
        let area = Rect::new(0, 0, 25, 8);
        let _ = table.layout(area);
        assert!(table.h_scroll_max() > 0);
        assert!(table.scroll_h_to(30));
        assert_eq!(table.h_scroll(), 30);

        table.set_column_content_widths([5, 5, 5]);
        assert!(table.auto_fit_columns());
        let layout = table.layout(area);
        assert!(layout.hbar.is_empty());
        assert_eq!(table.h_scroll_max(), 0);
        assert_eq!(table.h_scroll(), 0);
    }

    #[test]
    fn table_double_click_header_resize_auto_fits_left_column_without_side_effects() {
        let mut table = TableState::new(vec![
            TableColumn::new("Short", 14).min_width(3).max_width(20),
            TableColumn::new("WideCol", 16).max_width(18),
            TableColumn::new("Tail", 12),
        ]);
        table.set_row_count(20);
        table.set_column_content_widths([5, 11, 2]);
        let sort = SortState {
            col: 1,
            ascending: true,
        };
        table.set_sort(Some(sort));
        table.select_cell(3, 1);

        let area = Rect::new(0, 0, 60, 12);
        let layout = table.layout(area);
        let h0 = table.header_cell_rect(&layout, 0).unwrap();
        let y = h0.y;
        let boundary = h0.right();
        // Real double-click sequence: first click starts a resize drag, its
        // release ends the drag without moving the column, then the second
        // click (clicks == 2) auto-fits instead of dragging/sorting/selecting.
        let first_down = mouse_frac(boundary, y, 0, 0, MouseKind::Down(MouseButton::Left), 1);
        assert_eq!(table.handle_mouse(area, first_down), None);
        assert!(table.is_dragging());
        assert_eq!(
            table.handle_mouse(
                area,
                mouse_frac(boundary, y, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert!(!table.is_dragging());
        let dbl = mouse_frac(boundary, y, 0, 0, MouseKind::Down(MouseButton::Left), 2);
        assert_eq!(
            table.hit_mouse(&layout, dbl),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(
            table.handle_mouse(area, dbl),
            Some(TableEvent::ColumnResized { col: 0, width: 5 })
        );
        assert_eq!(table.columns()[0].width, 5);
        assert_eq!(table.columns()[1].width, 16);
        assert_eq!(table.columns()[2].width, 12);
        assert!(!table.is_dragging());
        assert_eq!(table.sort(), Some(sort));
        assert_eq!(table.selection(), Some((3, 1)));

        // Repeating the double-click when already fitted is a no-op: no
        // resize event, no drag, no sort/selection side effect. Recompute the
        // boundary because the layout changed after the first auto-fit.
        let layout = table.layout(area);
        let h0 = table.header_cell_rect(&layout, 0).unwrap();
        assert_eq!(h0.w, 5);
        let repeat = mouse_frac(h0.right(), y, 0, 0, MouseKind::Down(MouseButton::Left), 2);
        assert_eq!(
            table.hit_mouse(&layout, repeat),
            Some(TableHit::HeaderResize { col: 0 })
        );
        assert_eq!(table.handle_mouse(area, repeat), None);
        assert!(!table.is_dragging());
        assert_eq!(table.sort(), Some(sort));
        assert_eq!(table.selection(), Some((3, 1)));

        // Double-click the col1/col2 divider: only the left column (col1)
        // auto-fits; sorting and selection stay untouched.
        let h1 = table.header_cell_rect(&layout, 1).unwrap();
        let boundary1 = h1.right();
        let dbl1 = mouse_frac(boundary1, y, 0, 0, MouseKind::Down(MouseButton::Left), 2);
        assert_eq!(
            table.hit_mouse(&layout, dbl1),
            Some(TableHit::HeaderResize { col: 1 })
        );
        assert_eq!(
            table.handle_mouse(area, dbl1),
            Some(TableEvent::ColumnResized { col: 1, width: 11 })
        );
        assert_eq!(table.columns()[1].width, 11);
        assert_eq!(table.columns()[2].width, 12);
        assert_eq!(table.sort(), Some(sort));
        assert_eq!(table.selection(), Some((3, 1)));

        // Last column right boundary also fits the left column to its header.
        let layout = table.layout(area);
        let h2 = table.header_cell_rect(&layout, 2).unwrap();
        let boundary2 = h2.right();
        let dbl2 = mouse_frac(boundary2, y, 0, 0, MouseKind::Down(MouseButton::Left), 2);
        assert_eq!(
            table.hit_mouse(&layout, dbl2),
            Some(TableHit::HeaderResize { col: 2 })
        );
        assert_eq!(
            table.handle_mouse(area, dbl2),
            Some(TableEvent::ColumnResized { col: 2, width: 4 })
        );
        assert_eq!(table.columns()[2].width, 4);
        assert_eq!(table.sort(), Some(sort));
        assert_eq!(table.selection(), Some((3, 1)));

        // Single-click boundary still starts a drag-resize as before.
        let layout = table.layout(area);
        let h0 = table.header_cell_rect(&layout, 0).unwrap();
        let boundary = h0.right();
        let down1 = mouse_frac(boundary, y, 0, 0, MouseKind::Down(MouseButton::Left), 1);
        assert_eq!(table.handle_mouse(area, down1), None);
        assert!(table.is_dragging());
        assert_eq!(
            table.handle_mouse(
                area,
                mouse_frac(boundary + 2, y, 0, 0, MouseKind::Drag(MouseButton::Left), 0)
            ),
            Some(TableEvent::ColumnResized { col: 0, width: 7 })
        );
        assert_eq!(
            table.handle_mouse(
                area,
                mouse_frac(boundary + 2, y, 0, 0, MouseKind::Up(MouseButton::Left), 0)
            ),
            None
        );
        assert!(!table.is_dragging());
        assert_eq!(table.sort(), Some(sort));
        assert_eq!(table.selection(), Some((3, 1)));
    }

    #[test]
    fn table_column_span_tracks_full_geometry_and_clips_wide_columns() {
        let mut table = TableState::new(vec![TableColumn::new("abcdefghijklmnopqrst", 30)]);
        table.set_row_count(2);
        let area = Rect::new(0, 0, 20, 6);
        let layout = table.layout(area);
        assert_eq!(table.h_scroll_max(), 11); // body_w = 19 (vbar reserved)

        let span = table.cell_span(&layout, 0, 0).unwrap();
        assert_eq!(span.visible, Rect::new(0, 1, 19, 1));
        assert_eq!(span.full_x, 0);
        assert_eq!(span.full_width, 30);
        assert_eq!(span.full_right(), 30);
        assert_eq!(span.clip_left, 0);
        assert_eq!(span.clip_right, 11);
        assert_eq!(
            table.column_rect(&layout, 0),
            table.column_span(&layout, 0).map(|s| s.visible)
        );
        let hspan = table.header_cell_span(&layout, 0).unwrap();
        assert_eq!(hspan.visible, Rect::new(0, 0, 19, 1));
        assert_eq!(hspan.full_x, 0);
        assert_eq!(hspan.full_width, 30);
        assert_eq!(hspan.clip_left, 0);
        assert_eq!(hspan.clip_right, 11);
        assert_eq!(
            table.column_span(&layout, 0).unwrap().visible,
            Rect::new(0, 1, 19, 4)
        );

        assert!(table.scroll_h_to(3));
        let layout = table.layout(area);
        let span = table.cell_span(&layout, 0, 0).unwrap();
        assert_eq!(span.visible, Rect::new(0, 1, 19, 1));
        assert_eq!(span.full_x, -3);
        assert_eq!(span.full_width, 30);
        assert_eq!(span.clip_left, 3);
        assert_eq!(span.clip_right, 8);
        assert_eq!(span.clip_left + span.visible.w + span.clip_right, 30);
        let hspan = table.header_cell_span(&layout, 0).unwrap();
        assert_eq!(hspan.visible, Rect::new(0, 0, 19, 1));
        assert_eq!(hspan.full_x, -3);
        assert_eq!(hspan.clip_left, 3);
        assert_eq!(hspan.clip_right, 8);

        assert!(table.scroll_h_to(99));
        assert_eq!(table.h_scroll(), 11);
        let layout = table.layout(area);
        let span = table.cell_span(&layout, 0, 0).unwrap();
        assert_eq!(span.visible, Rect::new(0, 1, 19, 1));
        assert_eq!(span.full_x, -11);
        assert_eq!(span.clip_left, 11);
        assert_eq!(span.clip_right, 0);
        assert_eq!(table.header_cell_span(&layout, 0).unwrap().clip_left, 11);
    }

    #[test]
    fn table_column_spans_tile_viewport_with_fixed_boundary_without_overlap() {
        let mut table = TableState::new(vec![
            TableColumn::new("Fixed", 8),
            TableColumn::new("Long", 20),
            TableColumn::new("Tail", 6),
        ]);
        table.set_fixed_columns(1);
        table.set_row_count(3);
        let area = Rect::new(0, 0, 21, 6); // body_w 20: fixed 8 + scroll view 12
        let _ = table.layout(area);
        assert_eq!(table.h_scroll_max(), 14);

        // Partial scroll: long column starts under the fixed column; clip_left
        // includes cells hidden behind the fixed boundary, visible starts at x=8.
        assert!(table.scroll_h_to(2));
        let layout = table.layout(area);
        let fixed = table.cell_span(&layout, 0, 0).unwrap();
        assert_eq!(fixed.visible, Rect::new(0, 1, 8, 1));
        assert_eq!(fixed.full_x, 0);
        assert_eq!(fixed.full_width, 8);
        assert_eq!(fixed.clip_left, 0);
        assert_eq!(fixed.clip_right, 0);
        let long = table.cell_span(&layout, 0, 1).unwrap();
        assert_eq!(long.visible, Rect::new(8, 1, 12, 1));
        assert_eq!(long.full_x, 6);
        assert_eq!(long.full_width, 20);
        assert_eq!(long.clip_left, 2);
        assert_eq!(long.clip_right, 6);
        let fixed_row2 = table.cell_span(&layout, 2, 0).unwrap();
        assert_eq!((fixed_row2.visible.x, fixed_row2.visible.w), (0, 8));
        assert_eq!(fixed_row2.visible.y, fixed.visible.y + 2);

        // Across every scroll offset, visible spans are contiguous, stay inside
        // the body, never overlap, and the fixed column remains at x=0..8.
        for offset in 0..=table.h_scroll_max() {
            table.scroll_h_to(offset);
            let layout = table.layout(area);
            let fixed = table.cell_span(&layout, 0, 0).unwrap();
            assert_eq!(fixed.visible, Rect::new(0, 1, 8, 1));
            let mut prev_right = None;
            for col in table.visible_columns(&layout) {
                let span = table.cell_span(&layout, 0, col).unwrap();
                let header = table.header_cell_span(&layout, col).unwrap();
                assert_eq!(span.visible.x, header.visible.x);
                assert_eq!(span.visible.w, header.visible.w);
                assert_eq!(span.clip_left, header.clip_left);
                assert_eq!(span.clip_right, header.clip_right);
                if let Some(prev_right) = prev_right {
                    assert!(span.visible.x >= prev_right, "overlap at offset {offset}");
                }
                assert!(span.visible.right() <= layout.body.right());
                assert_eq!(
                    span.clip_left + span.visible.w + span.clip_right,
                    span.full_width
                );
                prev_right = Some(span.visible.right());
            }
            assert_eq!(prev_right, Some(layout.body.right()));
        }
    }

    #[test]
    fn table_render_cell_text_and_header_follow_wide_column_scroll() {
        let title = "abcdefghijklmnopqrst";
        let text = "0123456789ABCDEFGHIJKLMNOPQRST";
        let mut table = TableState::new(vec![TableColumn::new(title, 30)]);
        table.set_row_count(1);
        let area = Rect::new(0, 0, 12, 4); // body_w 11, h_scroll_max 19
        let style = TableStyle::default();
        assert_eq!(table.layout(area).body.w, 11);
        assert_eq!(table.h_scroll_max(), 19);

        for offset in [0u16, 1, 5, 10, 19] {
            table.scroll_h_to(offset);
            let layout = table.layout(area);
            let span = table.cell_span(&layout, 0, 0).unwrap();
            assert_eq!(span.visible, Rect::new(0, 1, 11, 1));
            assert_eq!(span.full_x, -(offset as i32));
            assert_eq!(span.clip_left, offset);
            assert_eq!(span.clip_right, 30 - offset - 11);

            let mut buf = Buffer::new(12, 4);
            {
                let mut view = buf.view();
                table.render_rows(&mut view, &layout, &style);
                table.render_cell_text(&mut view, &layout, 0, 0, text, Style::new());
                table.render_header(&mut view, &layout, &style);
            }
            let body: String = (0..11).map(|x| buf.cell(x, 1).ch).collect();
            let expected_body: String = text.chars().skip(offset as usize).take(11).collect();
            assert_eq!(body, expected_body, "body at offset {offset}");
            let header: String = (0..11).map(|x| buf.cell(x, 0).ch).collect();
            let expected_header: String = (0..11)
                .map(|x| title.chars().nth(offset as usize + x).unwrap_or(' '))
                .collect();
            assert_eq!(header, expected_header, "header at offset {offset}");
        }
    }

    #[test]
    fn table_render_text_aligns_to_full_column_not_clipped_rect() {
        let area = Rect::new(0, 0, 12, 4); // visible body_w 11
        let style = TableStyle::default();
        let cases = [
            (
                TableColumn::new("ABC", 30).right(),
                "RIGHT",
                "RIGHT",
                25u16,
                19u16,
                "        ABC",
                "      RIGHT",
            ),
            (
                TableColumn::new("CENTER", 30).align(Align::Center),
                "CENTER",
                "MID",
                12u16,
                10u16,
                "  CENTER   ",
                "   MID     ",
            ),
        ];
        for (column, title, text, _title_off, offset, expected_header, expected_body) in cases {
            let mut table = TableState::new(vec![column]);
            table.set_row_count(1);
            assert_eq!(table.h_scroll_max(), 0);
            let _ = table.layout(area);
            assert_eq!(table.h_scroll_max(), 19);
            table.scroll_h_to(offset);
            let layout = table.layout(area);
            let mut buf = Buffer::new(12, 4);
            {
                let mut view = buf.view();
                table.render_rows(&mut view, &layout, &style);
                table.render_cell_text(&mut view, &layout, 0, 0, text, Style::new());
                table.render_header(&mut view, &layout, &style);
            }
            let header: String = (0..11).map(|x| buf.cell(x, 0).ch).collect();
            let body: String = (0..11).map(|x| buf.cell(x, 1).ch).collect();
            assert_eq!(header, expected_header, "header {title} at {offset}");
            assert_eq!(body, expected_body, "body {text} at {offset}");
        }
    }

    #[test]
    fn table_column_span_render_text_clips_ellipsis_and_wide_chars() {
        let mut buf = Buffer::new(10, 2);
        // Left-clipped text: visible covers full-column cells 1..6.
        let left_clipped = TableColumnSpan {
            visible: Rect::new(1, 0, 5, 1),
            full_x: 0,
            full_width: 6,
            clip_left: 1,
            clip_right: 0,
        };
        {
            let mut view = buf.view();
            left_clipped.render_text(&mut view, "abcdef", Align::Left, Style::new());
        }
        let row: String = (0..10).map(|x| buf.cell(x, 0).ch).collect();
        assert_eq!(row, " bcdef    ");

        // Reusing the cell overwrites/clears the previous longer text and
        // truncates with ellipsis at the full column's right edge.
        {
            let mut view = buf.view();
            left_clipped.render_text_ellipsis(
                &mut view,
                "abcdefghij",
                Align::Left,
                Style::new(),
                "…",
            );
        }
        let row: String = (0..10).map(|x| buf.cell(x, 0).ch).collect();
        assert_eq!(row, " bcde…    ");

        // Wide characters straddling clip boundaries are skipped cleanly.
        let right_clipped = TableColumnSpan {
            visible: Rect::new(0, 1, 3, 1),
            full_x: 0,
            full_width: 6,
            clip_left: 0,
            clip_right: 3,
        };
        {
            let mut view = buf.view();
            right_clipped.render_text(&mut view, "中中中", Align::Left, Style::new());
        }
        assert_eq!(buf.cell(0, 1).ch, '中');
        assert_eq!(buf.cell(1, 1).ch, '\0');
        assert_eq!(buf.cell(2, 1).ch, ' ');
        assert_eq!(buf.cell(3, 1).ch, ' ');

        let left_wide = TableColumnSpan {
            visible: Rect::new(0, 0, 5, 1),
            full_x: -1,
            full_width: 6,
            clip_left: 1,
            clip_right: 0,
        };
        buf.clear();
        {
            let mut view = buf.view();
            left_wide.render_text(&mut view, "中中中", Align::Left, Style::new());
        }
        assert_eq!(buf.cell(0, 0).ch, ' ');
        assert_eq!(buf.cell(1, 0).ch, '中');
        assert_eq!(buf.cell(2, 0).ch, '\0');
        assert_eq!(buf.cell(3, 0).ch, '中');
        assert_eq!(buf.cell(4, 0).ch, '\0');
        assert_eq!(buf.cell(5, 0).ch, ' ');
    }

    #[test]
    fn table_horizontal_scroll_fixed_boundary_and_rerender_leave_no_remnants() {
        fn render_frame(table: &mut TableState, buf: &mut Buffer, area: Rect, texts: &[&str; 3]) {
            let layout = table.layout(area);
            let style = TableStyle::default();
            let mut view = buf.view();
            table.render_rows(&mut view, &layout, &style);
            for row in table.visible_rows() {
                for (col, text) in texts.iter().enumerate().take(table.column_count()) {
                    table.render_cell_text(&mut view, &layout, row, col, text, Style::new());
                }
            }
            table.render_header(&mut view, &layout, &style);
        }

        let mut table = TableState::new(vec![
            TableColumn::new("FIXED", 8),
            TableColumn::new("LONGHEADER", 20),
            TableColumn::new("TAIL", 6),
        ]);
        table.set_fixed_columns(1);
        table.set_row_count(1);
        let texts = ["FIXEDCOL", "0123456789ABCDEFGHIJ", "TAILTX"];
        let area = Rect::new(0, 0, 21, 6);
        let mut buf = Buffer::new(21, 6);
        let _ = table.layout(area);

        table.scroll_h_to(5);
        render_frame(&mut table, &mut buf, area, &texts);
        let layout = table.layout(area);
        let y = layout.body.y;
        let body: String = (0..20).map(|x| buf.cell(x, y).ch).collect();
        assert_eq!(body, "FIXEDCOL56789ABCDEFG");
        let header: String = (0..20).map(|x| buf.cell(x, layout.header.y).ch).collect();
        assert_eq!(header, "FIXED   EADER       ");

        // Re-render into the same buffer without clearing it: fixed column stays
        // intact, scrolling columns shift by clip_left, and no old glyphs remain.
        table.scroll_h_to(12);
        render_frame(&mut table, &mut buf, area, &texts);
        let layout = table.layout(area);
        let body: String = (0..20).map(|x| buf.cell(x, y).ch).collect();
        assert_eq!(body, "FIXEDCOLCDEFGHIJTAIL");
        let header: String = (0..20).map(|x| buf.cell(x, layout.header.y).ch).collect();
        assert_eq!(header, "FIXED           TAIL");
        assert!(!header.contains("EADER"));
        assert!(!body.contains("56789"));
    }

    #[test]
    fn table_sort_cycle_can_disable_clearing_and_renders_arrows() {
        let mut table = TableState::new(vec![
            TableColumn::new("Name", 12),
            TableColumn::new("Value", 10).right(),
        ]);
        table.set_row_count(10);
        table.set_clear_sort_on_third_click(false);
        assert_eq!(
            table.toggle_sort(0),
            Some(SortState {
                col: 0,
                ascending: true
            })
        );
        assert_eq!(
            table.toggle_sort(0),
            Some(SortState {
                col: 0,
                ascending: false
            })
        );
        // Disabled three-state clearing toggles back to ascending.
        assert_eq!(
            table.toggle_sort(0),
            Some(SortState {
                col: 0,
                ascending: true
            })
        );
        assert_eq!(table.toggle_sort(5), None);
        assert!(table.sort().is_some());

        let area = Rect::new(0, 0, 30, 8);
        let layout = table.layout(area);
        let mut buf = Buffer::new(30, 8);
        {
            let mut v = buf.view();
            table.render_header(&mut v, &layout, &TableStyle::default());
        }
        let asc: String = (0..12).map(|x| buf.cell(x, 0).ch).collect();
        assert!(asc.contains("Name ↑"), "ascending header: {asc:?}");

        table.set_sort(Some(SortState {
            col: 0,
            ascending: false,
        }));
        {
            let mut v = buf.view();
            table.render_header(&mut v, &layout, &TableStyle::default());
        }
        let desc: String = (0..12).map(|x| buf.cell(x, 0).ch).collect();
        assert!(desc.contains("Name ↓"), "descending header: {desc:?}");

        // Explicit set_sort(None) still clears sorting.
        table.set_sort(None);
        assert_eq!(table.sort(), None);
        {
            let mut v = buf.view();
            table.render_header(&mut v, &layout, &TableStyle::default());
        }
        let plain: String = (0..12).map(|x| buf.cell(x, 0).ch).collect();
        assert!(!plain.contains('↑') && !plain.contains('↓'));
    }

    #[test]
    fn horizontal_scrollbar_reserved_only_on_horizontal_overflow() {
        // Fitting columns: no horizontal lane; the recovered bottom row goes
        // to body and vertical scrollbar (vertical reservation is unchanged).
        let columns = vec![TableColumn::new("A", 6), TableColumn::new("B", 6)];
        let mut table = TableState::new(columns);
        table.set_row_count(20);
        let area = Rect::new(2, 3, 20, 5);
        let layout = table.layout(area);
        assert!(layout.hbar.is_empty());
        assert_eq!(layout.hbar.h, 0);
        assert_eq!(layout.header, Rect::new(2, 3, 19, 1));
        assert_eq!(layout.body, Rect::new(2, 4, 19, 4));
        assert_eq!(layout.vbar, Rect::new(21, 4, 1, 4));
        assert_eq!(table.h_scroll_max(), 0);
        assert_eq!(table.visible_rows().len(), 4);

        // Rendering draws only the vertical vector lane (no empty hbar layer).
        let style = TableStyle::default();
        let mut buf = Buffer::new(22, 8);
        {
            let mut view = buf.view();
            table.render_rows(&mut view, &layout, &style);
            table.render_header(&mut view, &layout, &style);
            table.render_scrollbars(&mut view, &layout, &style);
        }
        assert_eq!(buf.vectors().len(), 1);
        assert_eq!(buf.vectors()[0].rect(), layout.vbar);

        // Fixed column + scrollable columns: exact fit (fixed 10 + scrollable
        // 20 = body_w 30 after the 1-cell vbar) needs no hbar; one cell less
        // overflows and reserves the bottom row immediately.
        let columns = vec![
            TableColumn::new("F", 10),
            TableColumn::new("S1", 10),
            TableColumn::new("S2", 10),
        ];
        let mut table = TableState::new(columns);
        table.set_fixed_columns(1);
        table.set_row_count(3);

        let exact = table.layout(Rect::new(0, 0, 31, 6));
        assert_eq!(exact.body.w, 30);
        assert_eq!(table.h_scroll_max(), 0);
        assert!(exact.hbar.is_empty());
        assert_eq!(exact.body.h, 5);
        assert_eq!(exact.vbar.h, 5);

        let overflow = table.layout(Rect::new(0, 0, 30, 6));
        assert_eq!(table.h_scroll_max(), 1);
        assert_eq!(overflow.hbar, Rect::new(0, 5, 29, 1));
        assert_eq!(overflow.body, Rect::new(0, 1, 29, 4));
        assert_eq!(overflow.vbar, Rect::new(29, 1, 1, 4));

        // Switching width back and forth is immediate and stable: layout uses
        // only the current area/columns, never the previous layout.
        assert_eq!(table.layout(Rect::new(0, 0, 31, 6)), exact);
        assert_eq!(table.layout(Rect::new(0, 0, 30, 6)), overflow);
        for _ in 0..4 {
            assert_eq!(table.layout(Rect::new(0, 0, 31, 6)), exact);
            assert!(table.last_layout().hbar.is_empty());
        }

        // Fixed columns already fill body_w: no scrollable viewport exists
        // (matching h_scroll_max's existing fixed_columns/body_w semantics),
        // so no horizontal lane is reserved even with scrollable columns.
        let mut filled =
            TableState::new(vec![TableColumn::new("F", 12), TableColumn::new("S", 10)]);
        filled.set_fixed_columns(1);
        filled.set_row_count(5);
        let filled_layout = filled.layout(Rect::new(0, 0, 12, 4));
        assert_eq!(filled_layout.body.w, 11);
        assert_eq!(filled_layout.fixed_width, 11);
        assert_eq!(filled.h_scroll_max(), 0);
        assert!(filled_layout.hbar.is_empty());
        assert_eq!(filled_layout.body.h, 3);

        // reserve_scrollbars(false) still reserves neither lane even when
        // horizontal content overflows (scrolling APIs still work).
        let columns = vec![
            TableColumn::new("A", 10),
            TableColumn::new("B", 10),
            TableColumn::new("C", 10),
        ];
        let mut no_reserve = TableState::new(columns);
        no_reserve.set_reserve_scrollbars(false);
        no_reserve.set_row_count(20);
        let area = Rect::new(0, 0, 25, 5);
        let layout = no_reserve.layout(area);
        assert!(layout.hbar.is_empty());
        assert!(layout.vbar.is_empty());
        assert_eq!(layout.body, Rect::new(0, 1, 25, 4));
        assert!(no_reserve.h_scroll_max() > 0);

        // With reservation enabled the same table draws the hbar only when
        // rows/columns overflow; header + 2 rows is the minimum height for it.
        let mut reserve = TableState::new(vec![
            TableColumn::new("A", 10),
            TableColumn::new("B", 10),
            TableColumn::new("C", 10),
        ]);
        reserve.set_row_count(20);
        let layout = reserve.layout(area);
        assert_eq!(layout.hbar, Rect::new(0, 4, 24, 1));
        assert_eq!(layout.body, Rect::new(0, 1, 24, 3));
        assert_eq!(layout.vbar, Rect::new(24, 1, 1, 3));
        let too_short = reserve.layout(Rect::new(0, 0, 25, 2));
        assert!(too_short.hbar.is_empty());
        assert_eq!(too_short.body.h, 1);

        // Column resize changes overflow immediately on the next layout call
        // without requiring a dummy layout pass or leaving stale body rows.
        let mut resized = TableState::new(vec![TableColumn::new("A", 8), TableColumn::new("B", 8)]);
        resized.set_row_count(10);
        let area = Rect::new(0, 0, 20, 5); // body_w = 19 with vbar
        let fit = resized.layout(area);
        assert!(fit.hbar.is_empty());
        assert_eq!(fit.body.h, 4);
        resized.columns_mut()[1].width = 12; // 8 + 12 = 20 > 19
        let overflow = resized.layout(area);
        assert_eq!(resized.h_scroll_max(), 1);
        assert_eq!(overflow.hbar, Rect::new(0, 4, 19, 1));
        assert_eq!(overflow.body.h, 3);
        assert_eq!(overflow.vbar.h, 3);
        resized.columns_mut()[1].width = 8;
        let fit_again = resized.layout(area);
        assert!(fit_again.hbar.is_empty());
        assert_eq!(fit_again.body.h, 4);
        assert_eq!(fit_again.vbar.h, 4);
        assert_eq!(resized.h_scroll_max(), 0);
        for _ in 0..3 {
            assert_eq!(resized.layout(area), fit_again);
        }
    }

    #[test]
    fn horizontal_scroll_is_continuous_with_partial_columns() {
        let mut columns = vec![TableColumn::new("Fixed", 20)];
        columns.extend([20u16, 20, 20, 20, 11].map(|w| TableColumn::new("C", w)));
        let mut table = TableState::new(columns);
        table.set_fixed_columns(1);
        table.set_row_count(10);
        // vbar reserves 1 cell, so area 106 gives body_w 105; fixed 20 leaves
        // 85 cells for 91 cells of scrollable columns: max offset = 6.
        let area = Rect::new(0, 0, 106, 10);
        let layout = table.layout(area);
        assert_eq!(table.h_scroll_max(), 6);
        assert_eq!(table.column_rect(&layout, 0), Some(Rect::new(0, 1, 20, 8)));
        assert_eq!(table.h_scroll(), 0);

        assert!(table.scroll_h_to(3));
        assert_eq!(table.h_scroll(), 3);
        // Left edge of the first scrollable column and right edge of the last
        // column are partially clipped without leaving blank space.
        let first = table.column_rect(&layout, 1).unwrap();
        assert_eq!(first, Rect::new(20, 1, 17, 8));
        let last = table.column_rect(&layout, 5).unwrap();
        assert_eq!(last.right(), layout.body.x + 105);
        assert_eq!(table.header_cell_rect(&layout, 3).unwrap().x, 57);
        assert_eq!(table.header_cell_rect(&layout, 3).unwrap().w, 20);

        // Clamps to the exact overflow; moving by cells is continuous.
        assert!(table.scroll_h_to(100));
        assert_eq!(table.h_scroll(), 6);
        let last = table.column_rect(&layout, 5).unwrap();
        assert_eq!(last, Rect::new(94, 1, 11, 8));
        assert_eq!(last.right(), layout.body.x + 105);
        assert!(table.scroll_h_by(-2));
        assert_eq!(table.h_scroll(), 4);

        // Selection reveals columns at continuous offsets without overshooting.
        assert!(table.select_cell(0, 5));
        assert_eq!(table.h_scroll(), 6);
        assert!(table.select_cell(0, 1));
        assert_eq!(table.h_scroll(), 0);
        assert_eq!(table.column_rect(&layout, 0), Some(Rect::new(0, 1, 20, 8)));
    }

    #[test]
    fn selected_row_does_not_pin_scrolling() {
        let columns: Vec<TableColumn> = (0..4)
            .map(|i| TableColumn::new(format!("Col{i}"), 8))
            .collect();
        let mut table = TableState::new(columns);
        table.set_row_count(100);
        let area = Rect::new(0, 0, 24, 8);
        table.layout(area);
        assert!(table.select_row(2));
        table.layout(area);
        assert_eq!(table.row_offset(), 0);

        // Wheel scrolling may move the selected row out of view.
        let wheel = MouseEvent {
            x: 2,
            y: 3,
            x_frac: 0,
            y_frac: 0,
            kind: MouseKind::ScrollDown,
            clicks: 0,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        };
        for _ in 0..20 {
            table.handle_mouse(area, wheel);
        }
        let offset = table.row_offset();
        assert!(offset > 2);
        assert_eq!(table.selected_row(), Some(2));

        // Recomputing layout (as draw() does) must not snap back to the
        // selected row; the selection is still preserved if scrolled back.
        table.layout(area);
        assert_eq!(table.row_offset(), offset);
        assert_eq!(table.selected_row(), Some(2));
        table.scroll_rows_to(0);
        table.layout(area);
        assert_eq!(table.row_offset(), 0);
        assert_eq!(table.selected_row(), Some(2));
    }

    #[test]
    fn selected_row_not_pinned_by_repeated_set_row_count() {
        let columns: Vec<TableColumn> = (0..4)
            .map(|i| TableColumn::new(format!("Col{i}"), 8))
            .collect();
        let mut table = TableState::new(columns);
        table.set_row_count(100);
        let area = Rect::new(0, 0, 24, 8);
        table.layout(area);
        assert!(table.select_row(2));
        table.layout(area);

        // Wheel the selected row out of view.
        let wheel = MouseEvent {
            x: 2,
            y: 3,
            x_frac: 0,
            y_frac: 0,
            kind: MouseKind::ScrollDown,
            clicks: 0,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        };
        for _ in 0..20 {
            table.handle_mouse(area, wheel);
        }
        let offset = table.row_offset();
        assert!(offset > 2);
        assert!(!table.visible_rows().contains(&2));
        assert_eq!(table.selected_row(), Some(2));

        // Same/larger row-count updates (e.g. live Trace stream) must not
        // snap back to the selected row.
        table.set_row_count(100);
        assert_eq!(table.row_offset(), offset);
        assert_eq!(table.selected_row(), Some(2));
        table.set_row_count(150);
        assert_eq!(table.row_offset(), offset);
        assert_eq!(table.selected_row(), Some(2));

        // Shrinking so the selected row is clipped clamps the selection and
        // ensures the clamped row is visible.
        assert!(table.select_row(80));
        table.scroll_rows_to(0);
        assert!(!table.visible_rows().contains(&80));
        table.set_row_count(50);
        assert_eq!(table.selected_row(), Some(49));
        assert!(table.visible_rows().contains(&49));
        assert!(table.row_offset() <= 49);
        assert!(49 < table.row_offset() + table.scroll().viewport() as usize);

        // Empty row count clears selection.
        table.set_row_count(0);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.row_offset(), 0);
    }

    #[test]
    fn table_scrollbars_wheel_shift_wheel_and_header_render() {
        let columns: Vec<TableColumn> = (0..8)
            .map(|i| TableColumn::new(format!("Col{i}"), 8))
            .collect();
        let mut table = TableState::new(columns);
        table.set_row_count(100);
        let area = Rect::new(0, 0, 24, 8);
        let layout = table.layout(area);
        assert!(!layout.vbar.is_empty());
        assert!(!layout.hbar.is_empty());
        assert!(table.h_scroll_max() > 0);

        // Vertical wheel scrolls rows by the unified 3-row step.
        let wheel = MouseEvent {
            x: 2,
            y: 3,
            x_frac: 0,
            y_frac: 0,
            kind: MouseKind::ScrollDown,
            clicks: 0,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        };
        assert_eq!(table.handle_mouse(area, wheel), Some(TableEvent::Scrolled));
        assert_eq!(table.row_offset(), 3);

        // Shift+wheel scrolls columns by 3.
        let shift_wheel = MouseEvent {
            shift: true,
            ..wheel
        };
        assert_eq!(
            table.handle_mouse(area, shift_wheel),
            Some(TableEvent::Scrolled)
        );
        assert_eq!(table.h_scroll(), 3);
        // Horizontal wheel scrolls columns without Shift by 3.
        let right_wheel = MouseEvent {
            kind: MouseKind::ScrollRight,
            ..wheel
        };
        assert_eq!(
            table.handle_mouse(area, right_wheel),
            Some(TableEvent::Scrolled)
        );
        assert_eq!(table.h_scroll(), 6);
        let left_wheel = MouseEvent {
            kind: MouseKind::ScrollLeft,
            ..wheel
        };
        assert_eq!(
            table.handle_mouse(area, left_wheel),
            Some(TableEvent::Scrolled)
        );
        assert_eq!(table.h_scroll(), 3);
        // Wheel up scrolls back by 3 rows.
        let up_wheel = MouseEvent {
            kind: MouseKind::ScrollUp,
            ..wheel
        };
        assert_eq!(
            table.handle_mouse(area, up_wheel),
            Some(TableEvent::Scrolled)
        );
        assert_eq!(table.row_offset(), 0);

        // Scrollbar click jumps and drag updates.
        let vclick = mouse_click(layout.vbar.x, layout.vbar.bottom() - 1, false, 1);
        assert_eq!(table.handle_mouse(area, vclick), Some(TableEvent::Scrolled));
        assert!(table.row_offset() > 1);
        let hclick = mouse_click(layout.hbar.right() - 1, layout.hbar.y, false, 1);
        let _ = table.handle_mouse(area, hclick);
        assert!(table.h_scroll() > 0);

        // Render header, scrollbars and selected-row styling.
        table.set_row_count(100);
        table.select_cell(0, 0);
        let layout = table.layout(area);
        let mut buf = Buffer::new(24, 8);
        {
            let mut v = buf.view();
            let style = TableStyle::default();
            table.render_header(&mut v, &layout, &style);
            table.render_scrollbars(&mut v, &layout, &style);
        }
        let header_row: String = (0..8).map(|x| buf.cell(x, 0).ch).collect();
        assert!(header_row.contains("Col"));
        assert!(buf.cell(0, 0).style.mods.contains(Mods::REVERSED));
        // Default scrollbars are pixel-vector layers (one per overflowing axis).
        assert!(!buf.vectors().is_empty());
        assert_eq!(buf.cell(layout.vbar.x, layout.vbar.y).ch, ' ');
        assert_eq!(buf.cell(layout.hbar.x, layout.hbar.y).ch, ' ');
        {
            let mut v = buf.view();
            let style = TableStyle::default();
            table.render_scrollbars_chars(&mut v, &layout, &style);
        }
        let vb = buf.cell(layout.vbar.x, layout.vbar.y).ch;
        assert!(vb == '│' || vb == '█');
        let hb = buf.cell(layout.hbar.x, layout.hbar.y).ch;
        assert!(hb == '─' || hb == '█');

        let style = TableStyle::default();
        let plain = Style::new().fg(crate::Color::rgb(1, 2, 3));
        let sel = table.cell_style(0, 0, plain, &style);
        assert!(sel.mods.contains(Mods::BOLD));
        assert!(sel.mods.contains(Mods::UNDERLINE));
        let other = table.cell_style(0, 1, plain, &style);
        assert!(other.mods.contains(Mods::REVERSED));
    }

    #[test]
    fn table_vertical_lines_default_header_only_and_body_opt_in() {
        let columns = vec![
            TableColumn::new("A", 6),
            TableColumn::new("B", 6),
            TableColumn::new("C", 6),
        ];
        let mut table = TableState::new(columns);
        table.set_reserve_scrollbars(false);
        table.set_row_count(3);
        let area = Rect::new(0, 0, 18, 5);
        let layout = table.layout(area);
        assert_eq!(layout.header, Rect::new(0, 0, 18, 1));
        assert_eq!(layout.body, Rect::new(0, 1, 18, 4));

        let default_style = TableStyle::default();
        assert!(default_style.vertical_lines);
        assert!(!default_style.vertical_body_lines);
        assert_eq!(default_style.vertical_line, Line::thin(Color::Reset));

        // Default: header + body rendered -> rules only in the header row
        // (including left/right table edges); no body vertical rules.
        let mut enabled = Buffer::new(18, 5);
        {
            let mut view = enabled.view();
            table.render_rows(&mut view, &layout, &default_style);
            table.render_header(&mut view, &layout, &default_style);
            view.print(1, 1, "data", Style::new());
        }
        for x in [0, 6, 12, 18] {
            assert_eq!(
                enabled.vertical_rule(x, 0),
                Some(Line::thin(Color::Reset)),
                "missing default header rule at x={x}"
            );
            for y in 1..5 {
                assert_eq!(
                    enabled.vertical_rule(x, y),
                    None,
                    "default body rule must be absent at ({x}, {y})"
                );
            }
        }

        // render_header alone draws header rules; render_rows alone (default
        // body opt-in off) draws no rules at all.
        let mut header_only = Buffer::new(18, 5);
        {
            let mut view = header_only.view();
            table.render_header(&mut view, &layout, &default_style);
        }
        for x in [0, 6, 12, 18] {
            assert_eq!(
                header_only.vertical_rule(x, 0),
                Some(Line::thin(Color::Reset))
            );
            for y in 1..5 {
                assert_eq!(header_only.vertical_rule(x, y), None);
            }
        }
        let mut rows_only = Buffer::new(18, 5);
        {
            let mut view = rows_only.view();
            table.render_rows(&mut view, &layout, &default_style);
        }
        for x in [0, 6, 12, 18] {
            for y in 0..5 {
                assert_eq!(rows_only.vertical_rule(x, y), None);
            }
        }

        // Explicit body opt-in with custom rule style: both header and body
        // get rules, still on the rules layer only.
        let line = Line::medium(Color::rgb(10, 20, 30));
        let style = TableStyle {
            vertical_lines: true,
            vertical_body_lines: true,
            vertical_line: line,
            ..TableStyle::default()
        };
        let mut styled = Buffer::new(18, 5);
        {
            let mut view = styled.view();
            table.render_rows(&mut view, &layout, &style);
            table.render_header(&mut view, &layout, &style);
            view.print(1, 1, "data", Style::new());
        }
        // render_rows alone with body opt-in draws body rules (not header).
        let mut body_only = Buffer::new(18, 5);
        {
            let mut view = body_only.view();
            table.render_rows(&mut view, &layout, &style);
        }
        for x in [0, 6, 12, 18] {
            assert_eq!(body_only.vertical_rule(x, 0), None);
            for y in 1..5 {
                assert_eq!(body_only.vertical_rule(x, y), Some(line));
            }
        }

        // Master switch off: no header or body rules even if body flag on.
        let off = TableStyle {
            vertical_lines: false,
            ..style
        };
        let mut disabled = Buffer::new(18, 5);
        {
            let mut view = disabled.view();
            table.render_rows(&mut view, &layout, &off);
            table.render_header(&mut view, &layout, &off);
            view.print(1, 1, "data", Style::new());
        }

        // Boundaries at table edges and every column boundary, spanning the
        // header and visible data/body rows when body lines are enabled.
        for x in [0, 6, 12, 18] {
            for y in 0..5 {
                assert_eq!(
                    styled.vertical_rule(x, y),
                    Some(line),
                    "missing rule at ({x}, {y})"
                );
                assert_eq!(disabled.vertical_rule(x, y), None);
            }
        }
        for x in [1, 5, 7, 11, 13, 17] {
            for y in 0..5 {
                assert_eq!(styled.vertical_rule(x, y), None);
                assert_eq!(enabled.vertical_rule(x, y), None);
            }
        }

        // Rules are boundary geometry, not inserted glyph columns: cell
        // contents/styles and column widths/positions are identical.
        for y in 0..5 {
            for x in 0..18 {
                assert_ne!(styled.cell(x, y).ch, '│');
                assert_eq!(enabled.cell(x, y).ch, disabled.cell(x, y).ch);
                assert_eq!(enabled.cell(x, y).style, disabled.cell(x, y).style);
                assert_eq!(styled.cell(x, y).ch, disabled.cell(x, y).ch);
                assert_eq!(styled.cell(x, y).style, disabled.cell(x, y).style);
            }
        }
        assert_eq!(styled.cell(1, 1).ch, 'd');
        assert_eq!(styled.cell(1, 1).style, disabled.cell(1, 1).style);
        assert_eq!(styled.cell(0, 0).ch, 'A');
        assert_eq!(
            table.columns().iter().map(|c| c.width).collect::<Vec<_>>(),
            vec![6, 6, 6]
        );
    }

    #[test]
    fn table_vertical_lines_follow_fixed_columns_and_horizontal_scroll() {
        let columns = (0..4)
            .map(|i| TableColumn::new(format!("C{i}"), 10))
            .collect();
        let mut table = TableState::new(columns);
        table.set_reserve_scrollbars(false);
        table.set_fixed_columns(1);
        table.set_row_count(2);
        let area = Rect::new(0, 0, 30, 4);
        table.layout(area);
        assert!(table.scroll_h_by(4));
        let layout = table.layout(area);
        let style = TableStyle {
            vertical_lines: true,
            vertical_body_lines: true,
            vertical_line: Line::thick(Color::rgb(50, 60, 70)),
            ..TableStyle::default()
        };
        let mut buf = Buffer::new(30, 4);
        {
            let mut view = buf.view();
            table.render_rows(&mut view, &layout, &style);
            table.render_header(&mut view, &layout, &style);
        }
        // Fixed column 0..10, scrolled columns clipped at 10..30:
        // boundaries at 0, 10 (fixed edge), 16, 26, 30 (viewport edge).
        for x in [0, 10, 16, 26, 30] {
            for y in 0..4 {
                assert_eq!(
                    buf.vertical_rule(x, y),
                    Some(style.vertical_line),
                    "missing rule at ({x}, {y})"
                );
            }
        }
        for x in [4, 11, 20, 29] {
            assert_eq!(buf.vertical_rule(x, 1), None);
        }
    }

    #[test]
    fn table_render_rows_paints_stripes_and_selection_overrides() {
        let mut table = TableState::new(vec![TableColumn::new("A", 4), TableColumn::new("B", 4)]);
        table.set_row_count(6);
        table.select_row(3);
        let area = Rect::new(1, 2, 12, 7);
        let layout = table.layout(area);
        assert!(!layout.vbar.is_empty());

        let row_even = Style::new().bg(crate::Color::rgb(10, 20, 30));
        let row_odd = Style::new().bg(crate::Color::rgb(40, 50, 60));
        let row_sel = Style::new().bg(crate::Color::rgb(70, 80, 90));
        let style = TableStyle {
            row_style: row_even,
            row_alt_style: row_odd,
            selected_row_style: row_sel,
            ..TableStyle::default()
        };
        let mut buf = Buffer::new(20, 12);
        {
            let mut v = buf.view();
            table.render_rows(&mut v, &layout, &style);
        }
        let y0 = layout.body.y;
        // Even / odd / selected rows use their respective backgrounds.
        assert_eq!(buf.cell(area.x, y0).style.bg, row_even.bg);
        assert_eq!(buf.cell(area.x, y0 + 1).style.bg, row_odd.bg);
        // Selected row 3 overrides the odd stripe and spans the whole table
        // width, including the vertical scrollbar lane.
        assert_eq!(buf.cell(area.x, y0 + 3).style.bg, row_sel.bg);
        assert_eq!(buf.cell(area.right() - 1, y0 + 3).style.bg, row_sel.bg);
        assert_eq!(buf.cell(area.right() - 1, y0 + 1).style.bg, row_odd.bg);
        // Header row is untouched.
        assert_eq!(buf.cell(area.x, area.y).style, Style::DEFAULT);

        // cell_style carries the stripe background and selection priority.
        let base = Style::new().fg(crate::Color::rgb(200, 200, 200));
        assert_eq!(table.cell_style(0, 0, base, &style).bg, row_even.bg);
        assert_eq!(table.cell_style(1, 0, base, &style).bg, row_odd.bg);
        let sel = table.cell_style(3, 1, base, &style);
        assert_eq!(sel.bg, row_sel.bg);
        let sel_cell = table.cell_style(3, 0, base, &style);
        assert!(sel_cell.mods.contains(Mods::BOLD));
        // Default (Style::DEFAULT) stripes leave the background untouched.
        let plain_style = TableStyle::default();
        table.clear_selection();
        assert_eq!(table.cell_style(1, 0, base, &plain_style), base);
    }
}
