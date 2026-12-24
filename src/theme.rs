//! High-contrast dark and Plan 9 Acme-inspired warm cream light theme presets.
//!
//! [`Theme`] bundles matching [`ControlStyle`], [`TableStyle`],
//! [`DialogStyle`], [`TooltipStyle`], [`FieldStyle`] and [`PopupStyle`]
//! presets so applications can style framework primitives without redefining
//! every color. All framework styles are derived from the theme's raw
//! [`ThemePalette`], which is also public so applications can paint their own
//! panels, buttons, status bars and charts with the same colors:
//!
//! ```
//! use canvat::{Style, Theme};
//!
//! let theme = Theme::light();
//! let p = theme.palette;
//!
//! // Framework styles are ready to use:
//! let control = &theme.control;
//!
//! // Application-drawn surfaces reuse the same palette:
//! let panel = p.panel_style();
//! let button = p.button_style();
//! let border = Style::new().fg(p.border).bg(p.panel);
//! let series = p.series[0];
//! ```
//!
//! Applications remain free to start from a preset and override individual
//! palette tokens or framework style fields.

use crate::color::Color;
use crate::controls::PopupStyle;
use crate::dialog::DialogStyle;
use crate::field::FieldStyle;
use crate::lines::Line;
use crate::markdown::MarkdownStyle;
use crate::overlay::Backdrop;
use crate::style::Style;
use crate::table::TableStyle;
use crate::tooltip::TooltipStyle;
use crate::tree::TreeStyle;
use crate::widgets::ControlStyle;

/// Raw color tokens shared by [`Theme`] presets and application-drawn UI.
///
/// The palette is deliberately domain-neutral: it covers surface hierarchy
/// (app background, status bar, panels, headers, inputs, popups, tables,
/// buttons and selection rows), borders, text hierarchy, semantic colors and
/// chart/data series colors. Every token is a plain [`Color`] (except
/// `state_label`, which is a [`Style`]) so applications can compose them
/// directly into [`Style`]s, vector [`Fill`](crate::Fill)s or palette lookups
/// for self-drawn panels and charts.
///
/// Use the `*_style` helpers (for example [`ThemePalette::panel_style`],
/// [`ThemePalette::button_style`], [`ThemePalette::table_row_style`]) for
/// ready-made `fg = text, bg = surface` styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePalette {
    /// Application/window background.
    pub background: Color,
    /// Status bar background.
    pub status_bar: Color,
    /// Primary panel/dialog background.
    pub panel: Color,
    /// Alternating/secondary panel background.
    pub panel_alt: Color,
    /// Table header and section-header background.
    pub header: Color,
    /// Text/numeric input background.
    pub input: Color,
    /// Popup/menu/dropdown background.
    pub popup: Color,
    /// Primary table row background.
    pub table_row: Color,
    /// Alternating table row background.
    pub table_alt: Color,
    /// Button normal background.
    pub button: Color,
    /// Selected/highlighted row background.
    pub selection_row: Color,
    /// Strong border color (dialogs, popups, outlines).
    pub border: Color,
    /// Subtle border/grid-rule color.
    pub border_soft: Color,
    /// Primary body text color.
    pub text: Color,
    /// Bright/emphasized text color.
    pub strong: Color,
    /// Muted/secondary text color.
    pub muted: Color,
    /// Dim/disabled text color.
    pub dim: Color,
    /// Primary accent color (focus, links, active controls).
    pub accent: Color,
    /// Accent-tinted background (hover, focus tint, badges).
    pub accent_bg: Color,
    /// Warning color.
    pub warning: Color,
    /// Warning-tinted background.
    pub warning_bg: Color,
    /// Error/danger color.
    pub error: Color,
    /// Error-tinted background.
    pub error_bg: Color,
    /// Success/ok color.
    pub success: Color,
    /// Success-tinted background.
    pub success_bg: Color,
    /// Informational color.
    pub info: Color,
    /// Informational-tinted background.
    pub info_bg: Color,
    /// Chart grid line color.
    pub chart_grid: Color,
    /// Eight-color chart/data series palette.
    ///
    /// Entries are ordered by hue family (blue, green, yellow, red, purple,
    /// cyan, pink/magenta, neutral) and spaced in perceptual OKLab color for
    /// clear line/series discrimination. Dark-theme colors are brighter and
    /// light-theme colors darker so every entry keeps strong contrast against
    /// [`ThemePalette::table_row`].
    pub series: [Color; 8],
    /// Eight-color state-series palette (run/sim/status lanes).
    pub state_series: [Color; 8],
    /// State lane/block background.
    pub state_bg: Color,
    /// Neutral/idle state color.
    pub state_neutral: Color,
    /// State label style (foreground and emphasis).
    pub state_label: Style,
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self::dark()
    }
}

impl ThemePalette {
    /// High-contrast dark palette.
    pub const fn dark() -> Self {
        Self {
            background: Color::rgb(5, 9, 16),
            status_bar: Color::rgb(14, 24, 38),
            panel: Color::rgb(16, 26, 42),
            panel_alt: Color::rgb(22, 34, 52),
            header: Color::rgb(24, 56, 92),
            input: Color::rgb(8, 14, 24),
            popup: Color::rgb(16, 26, 42),
            table_row: Color::rgb(12, 20, 33),
            table_alt: Color::rgb(18, 30, 48),
            button: Color::rgb(36, 62, 94),
            selection_row: Color::rgb(34, 78, 128),
            border: Color::rgb(96, 150, 205),
            border_soft: Color::rgb(44, 64, 88),
            text: Color::rgb(232, 240, 250),
            strong: Color::rgb(255, 255, 255),
            muted: Color::rgb(150, 166, 190),
            dim: Color::rgb(100, 115, 140),
            accent: Color::rgb(96, 202, 255),
            accent_bg: Color::rgb(34, 78, 128),
            warning: Color::rgb(255, 200, 86),
            warning_bg: Color::rgb(74, 56, 22),
            error: Color::rgb(255, 110, 110),
            error_bg: Color::rgb(74, 28, 34),
            success: Color::rgb(78, 221, 150),
            success_bg: Color::rgb(20, 58, 42),
            info: Color::rgb(126, 176, 232),
            info_bg: Color::rgb(24, 48, 76),
            chart_grid: Color::rgb(42, 62, 86),
            series: [
                Color::rgb(0, 166, 244),
                Color::rgb(45, 181, 92),
                Color::rgb(208, 170, 89),
                Color::rgb(253, 102, 110),
                Color::rgb(192, 190, 255),
                Color::rgb(7, 238, 238),
                Color::rgb(245, 114, 237),
                Color::rgb(133, 133, 133),
            ],
            state_series: [
                Color::rgb(78, 221, 150),
                Color::rgb(96, 202, 255),
                Color::rgb(255, 200, 86),
                Color::rgb(255, 110, 110),
                Color::rgb(190, 140, 255),
                Color::rgb(86, 214, 214),
                Color::rgb(255, 150, 200),
                Color::rgb(150, 166, 190),
            ],
            state_bg: Color::rgb(22, 34, 52),
            state_neutral: Color::rgb(100, 115, 140),
            state_label: Style::new().fg(Color::rgb(245, 249, 255)).bold(),
        }
    }

    /// Plan 9 Acme-inspired warm cream light palette.
    ///
    /// Uses Acme's classic `#FFFFEA` paper background, black body text,
    /// restrained warm-gray borders, a soft sage-blue selection/highlight and
    /// muted ink accents/semantic colors. Every surface, control, menu, table,
    /// gutter and chart-series token is included so framework styles stay
    /// coherent without per-widget overrides.
    pub const fn light() -> Self {
        Self {
            background: Color::rgb(255, 255, 234),    // #FFFFEA Acme paper
            status_bar: Color::rgb(228, 228, 202),    // #E4E4CA
            panel: Color::rgb(242, 242, 216),         // #F2F2D8
            panel_alt: Color::rgb(232, 232, 206),     // #E8E8CE
            header: Color::rgb(208, 208, 180),        // #D0D0B4
            input: Color::rgb(255, 255, 246),         // #FFFFF6
            popup: Color::rgb(240, 240, 210),         // #F0F0D2
            table_row: Color::rgb(255, 255, 240),     // #FFFFF0
            table_alt: Color::rgb(242, 242, 214),     // #F2F2D6
            button: Color::rgb(194, 194, 164),        // #C2C2A4
            selection_row: Color::rgb(198, 220, 214), // #C6DCD6 soft sage-blue
            border: Color::rgb(70, 70, 58),           // #46463A dark warm gray
            border_soft: Color::rgb(176, 176, 152),   // #B0B098
            text: Color::rgb(0, 0, 0),                // #000000 Acme black text
            strong: Color::rgb(0, 0, 0),              // #000000
            muted: Color::rgb(78, 78, 66),            // #4E4E42
            dim: Color::rgb(100, 100, 88),            // #646458
            accent: Color::rgb(24, 84, 122),          // #18547A muted ink blue
            accent_bg: Color::rgb(198, 220, 224),     // #C6DCE0
            warning: Color::rgb(128, 78, 0),          // #804E00 dark amber
            warning_bg: Color::rgb(247, 232, 198),    // #F7E8C6
            error: Color::rgb(154, 36, 36),           // #9A2424 deep brick red
            error_bg: Color::rgb(246, 218, 214),      // #F6DAD6
            success: Color::rgb(28, 104, 58),         // #1C683A forest green
            success_bg: Color::rgb(212, 232, 212),    // #D4E8D4
            info: Color::rgb(24, 92, 104),            // #185C68 muted teal
            info_bg: Color::rgb(210, 232, 232),       // #D2E8E8
            chart_grid: Color::rgb(212, 212, 188),    // #D4D4BC
            series: [
                Color::rgb(1, 113, 168),
                Color::rgb(32, 133, 66),
                Color::rgb(101, 76, 9),
                Color::rgb(157, 49, 57),
                Color::rgb(106, 79, 229),
                Color::rgb(4, 92, 92),
                Color::rgb(141, 10, 136),
                Color::rgb(116, 116, 116),
            ],
            state_series: [
                Color::rgb(20, 120, 70),
                Color::rgb(25, 95, 170),
                Color::rgb(160, 88, 0),
                Color::rgb(180, 25, 35),
                Color::rgb(110, 70, 165),
                Color::rgb(0, 125, 140),
                Color::rgb(170, 70, 140),
                Color::rgb(102, 102, 90),
            ],
            state_bg: Color::rgb(224, 224, 198),     // #E0E0C6
            state_neutral: Color::rgb(106, 106, 92), // #6A6A5C
            state_label: Style::new().fg(Color::rgb(0, 0, 0)).bold(),
        }
    }

    /// Text style on an arbitrary background color.
    pub const fn surface(&self, bg: Color) -> Style {
        Style::new().fg(self.text).bg(bg)
    }

    /// Text style on the application background.
    pub const fn background_style(&self) -> Style {
        self.surface(self.background)
    }

    /// Text style on the status bar.
    pub const fn status_bar_style(&self) -> Style {
        self.surface(self.status_bar)
    }

    /// Text style on the primary panel surface.
    pub const fn panel_style(&self) -> Style {
        self.surface(self.panel)
    }

    /// Text style on the alternating/secondary panel surface.
    pub const fn panel_alt_style(&self) -> Style {
        self.surface(self.panel_alt)
    }

    /// Header text style on the header surface.
    pub const fn header_style(&self) -> Style {
        Style::new().fg(self.strong).bg(self.header).bold()
    }

    /// Text style on an input surface.
    pub const fn input_style(&self) -> Style {
        self.surface(self.input)
    }

    /// Text style on a popup surface.
    pub const fn popup_style(&self) -> Style {
        self.surface(self.popup)
    }

    /// Text style for primary table rows.
    pub const fn table_row_style(&self) -> Style {
        self.surface(self.table_row)
    }

    /// Text style for alternating table rows.
    pub const fn table_alt_style(&self) -> Style {
        self.surface(self.table_alt)
    }

    /// Normal button style (dark text on the button surface in light themes,
    /// light text in dark themes).
    pub const fn button_style(&self) -> Style {
        Style::new().fg(self.text).bg(self.button).bold()
    }

    /// Selected-row style.
    pub const fn selection_row_style(&self) -> Style {
        Style::new().fg(self.strong).bg(self.selection_row)
    }
}

/// Coherent light/dark visual theme preset.
///
/// [`Theme::dark`] is a high-contrast deep-blue palette, while
/// [`Theme::light`] is a Plan 9 Acme-inspired warm cream palette (`#FFFFEA`
/// paper, black text, restrained warm-gray borders and soft sage-blue
/// selection/highlights). Every framework
/// style (`control`, `table`, `dialog`, `tooltip`, `field`, `popup`,
/// `backdrop`, `markdown`) is derived from the embedded [`ThemePalette`], so
/// application-drawn panels, buttons and charts can share the same tokens
/// instead of maintaining a separate hex palette. Tooltip text is always
/// normal weight in both presets; pass a custom `TooltipStyle` when a
/// different font modifier is desired.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Raw palette tokens shared by the framework styles and app-drawn UI.
    pub palette: ThemePalette,
    /// Buttons, checkboxes, switches, radios, sliders, progress and tabs.
    pub control: ControlStyle,
    /// Virtualized table headers, selection and scrollbars.
    pub table: TableStyle,
    /// Hierarchical tree rows, prefixes, selection, drop hover and scrollbars.
    pub tree: TreeStyle,
    /// Confirm/message dialog background, border, text and buttons.
    pub dialog: DialogStyle,
    /// Tooltip background, normal-weight text and outer border.
    pub tooltip: TooltipStyle,
    /// Text/numeric form field labels, input backgrounds, help and errors.
    pub field: FieldStyle,
    /// Dropdown, menu and selection popup colors.
    pub popup: PopupStyle,
    /// Default modal backdrop (opaque theme background by default).
    pub backdrop: Backdrop,
    /// Markdown rich-text styles (headings, links, code, quotes, lists).
    pub markdown: MarkdownStyle,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

const fn controls_from_palette(p: &ThemePalette) -> ControlStyle {
    ControlStyle {
        normal: Style::new().fg(p.text).bg(p.button).bold(),
        hover: Style::new().fg(p.strong).bg(p.accent_bg).bold(),
        active: Style::new().fg(p.background).bg(p.warning).bold(),
        focused: Style::new()
            .fg(p.background)
            .bg(p.accent)
            .bold()
            .underline(),
        disabled: Style::new().fg(p.dim).bg(p.panel_alt).dim(),
    }
}

const fn danger_from_palette(p: &ThemePalette) -> ControlStyle {
    ControlStyle {
        normal: Style::new().fg(p.background).bg(p.error).bold(),
        hover: Style::new().fg(p.error).bg(p.error_bg).bold(),
        active: Style::new().fg(p.background).bg(p.error).bold(),
        focused: Style::new().fg(p.error).bg(p.error_bg).bold().underline(),
        disabled: Style::new().fg(p.dim).bg(p.panel_alt).dim(),
    }
}

impl Theme {
    /// High-contrast dark theme preset.
    pub const fn dark() -> Self {
        let p = ThemePalette::dark();
        let control = controls_from_palette(&p);
        let danger = danger_from_palette(&p);
        Self {
            palette: p,
            control,
            table: TableStyle {
                header_style: Style::new().fg(p.strong).bg(p.header).bold(),
                header_sort_style: Style::new().fg(p.background).bg(p.warning).bold(),
                row_style: Style::new().fg(p.text).bg(p.table_row),
                row_alt_style: Style::new().fg(p.text).bg(p.table_alt),
                selected_row_style: Style::new().fg(p.strong).bg(p.selection_row),
                selected_cell_style: Style::new()
                    .fg(p.warning)
                    .bg(p.selection_row)
                    .bold()
                    .underline(),
                scrollbar_track_style: Style::new().fg(p.dim).bg(p.table_row),
                scrollbar_thumb_style: Style::new().fg(p.accent).bg(p.table_row).bold(),
                vertical_lines: true,
                vertical_body_lines: false,
                vertical_line: Line::thin(p.border_soft),
            },
            tree: TreeStyle {
                row_style: Style::new().fg(p.text).bg(p.table_row),
                row_alt_style: Style::new().fg(p.text).bg(p.table_alt),
                selected_row_style: Style::new().fg(p.strong).bg(p.selection_row),
                prefix_style: Style::new().fg(p.muted),
                marker_style: Style::new().fg(p.accent).bold(),
                drop_valid_style: Style::new().fg(p.strong).bg(p.accent_bg).bold().underline(),
                drop_valid_line: Line::thick(p.accent),
                drop_invalid_style: Style::new().fg(p.error).bg(p.error_bg).bold().underline(),
                drop_invalid_line: Line::thick(p.error),
                scrollbar_track_style: Style::new().fg(p.dim).bg(p.table_row),
                scrollbar_thumb_style: Style::new().fg(p.accent).bg(p.table_row).bold(),
            },
            dialog: DialogStyle {
                background: Style::new().fg(p.text).bg(p.panel),
                border: Line::medium(p.border),
                title: Style::new().fg(p.accent).bold(),
                message: Style::new().fg(p.text),
                buttons: control,
                danger,
            },
            tooltip: TooltipStyle {
                background: Style::new().fg(p.text).bg(p.panel_alt),
                text: Style::new().fg(p.text),
                border: Line::thin(p.border),
            },
            field: FieldStyle {
                label: Style::new().fg(p.muted),
                label_focused: Style::new().fg(p.accent).bold(),
                label_disabled: Style::new().fg(p.dim),
                text: Style::new().fg(p.text),
                text_disabled: Style::new().fg(p.dim),
                text_error: Style::new().fg(p.error).bold(),
                placeholder: Style::new().fg(p.dim),
                selection: Style::new().fg(p.background).bg(p.accent).bold(),
                cursor: Style::new().fg(p.background).bg(p.accent).bold(),
                field: Style::new().bg(p.input),
                field_focused: Style::new().bg(p.selection_row),
                field_error: Style::new().bg(p.error_bg),
                field_disabled: Style::new().bg(p.panel_alt),
                help: Style::new().fg(p.muted),
                error: Style::new().fg(p.error).bold(),
            },
            popup: PopupStyle {
                background: Style::new().fg(p.text).bg(p.popup),
                border: Line::medium(p.border),
                text: Style::new().fg(p.text),
                hover: Style::new().fg(p.strong).bg(p.accent_bg).bold(),
                selected: Style::new().fg(p.background).bg(p.accent).bold(),
                disabled: Style::new().fg(p.dim).dim(),
                muted: Style::new().fg(p.muted),
                section: Style::new().fg(p.accent).bold(),
                separator: Style::new().fg(p.border),
                danger: Style::new().fg(p.error).bold(),
            },
            backdrop: Backdrop::Opaque(Style::new().bg(p.background)),
            markdown: MarkdownStyle {
                body: Style::new().fg(p.text),
                headings: [
                    Style::new().fg(p.accent).bold().underline(),
                    Style::new().fg(p.accent).bold(),
                    Style::new().fg(p.info).bold(),
                    Style::new().fg(p.warning).bold(),
                    Style::new().fg(p.strong).bold(),
                    Style::new().fg(p.muted).bold(),
                ],
                strong: Style::new().bold(),
                emphasis: Style::new().italic(),
                code: Style::new().fg(p.warning).bg(p.panel_alt),
                code_block: Style::new().fg(p.text).bg(p.status_bar),
                quote: Style::new().fg(p.muted).italic(),
                link: Style::new().fg(p.accent).underline(),
                bullet: Style::new().fg(p.accent).bold(),
                rule: Line::thin(p.border_soft),
            },
        }
    }

    /// Plan 9 Acme-inspired warm cream light theme preset.
    pub const fn light() -> Self {
        let p = ThemePalette::light();
        let control = controls_from_palette(&p);
        let danger = danger_from_palette(&p);
        Self {
            palette: p,
            control,
            table: TableStyle {
                header_style: Style::new().fg(p.strong).bg(p.header).bold(),
                header_sort_style: Style::new().fg(p.background).bg(p.warning).bold(),
                row_style: Style::new().fg(p.text).bg(p.table_row),
                row_alt_style: Style::new().fg(p.text).bg(p.table_alt),
                selected_row_style: Style::new().fg(p.strong).bg(p.selection_row),
                selected_cell_style: Style::new()
                    .fg(p.warning)
                    .bg(p.selection_row)
                    .bold()
                    .underline(),
                scrollbar_track_style: Style::new().fg(p.dim).bg(p.table_row),
                scrollbar_thumb_style: Style::new().fg(p.accent).bg(p.table_row).bold(),
                vertical_lines: true,
                vertical_body_lines: false,
                vertical_line: Line::thin(p.border_soft),
            },
            tree: TreeStyle {
                row_style: Style::new().fg(p.text).bg(p.table_row),
                row_alt_style: Style::new().fg(p.text).bg(p.table_alt),
                selected_row_style: Style::new().fg(p.strong).bg(p.selection_row),
                prefix_style: Style::new().fg(p.muted),
                marker_style: Style::new().fg(p.accent).bold(),
                drop_valid_style: Style::new().fg(p.strong).bg(p.accent_bg).bold().underline(),
                drop_valid_line: Line::thick(p.accent),
                drop_invalid_style: Style::new().fg(p.error).bg(p.error_bg).bold().underline(),
                drop_invalid_line: Line::thick(p.error),
                scrollbar_track_style: Style::new().fg(p.dim).bg(p.table_row),
                scrollbar_thumb_style: Style::new().fg(p.accent).bg(p.table_row).bold(),
            },
            dialog: DialogStyle {
                background: Style::new().fg(p.text).bg(p.panel),
                border: Line::medium(p.border),
                title: Style::new().fg(p.accent).bold(),
                message: Style::new().fg(p.text),
                buttons: control,
                danger,
            },
            tooltip: TooltipStyle {
                background: Style::new().fg(p.text).bg(p.panel_alt),
                text: Style::new().fg(p.text),
                border: Line::thin(p.border),
            },
            field: FieldStyle {
                label: Style::new().fg(p.muted),
                label_focused: Style::new().fg(p.accent).bold(),
                label_disabled: Style::new().fg(p.dim),
                text: Style::new().fg(p.text),
                text_disabled: Style::new().fg(p.dim),
                text_error: Style::new().fg(p.error).bold(),
                placeholder: Style::new().fg(p.dim),
                selection: Style::new().fg(p.background).bg(p.accent).bold(),
                cursor: Style::new().fg(p.background).bg(p.accent).bold(),
                field: Style::new().bg(p.input),
                field_focused: Style::new().bg(p.selection_row),
                field_error: Style::new().bg(p.error_bg),
                field_disabled: Style::new().bg(p.panel_alt),
                help: Style::new().fg(p.muted),
                error: Style::new().fg(p.error).bold(),
            },
            popup: PopupStyle {
                background: Style::new().fg(p.text).bg(p.popup),
                border: Line::medium(p.border),
                text: Style::new().fg(p.text),
                hover: Style::new().fg(p.strong).bg(p.accent_bg).bold(),
                selected: Style::new().fg(p.background).bg(p.accent).bold(),
                disabled: Style::new().fg(p.dim).dim(),
                muted: Style::new().fg(p.muted),
                section: Style::new().fg(p.accent).bold(),
                separator: Style::new().fg(p.border),
                danger: Style::new().fg(p.error).bold(),
            },
            backdrop: Backdrop::Opaque(Style::new().bg(p.background)),
            markdown: MarkdownStyle {
                body: Style::new().fg(p.text),
                headings: [
                    Style::new().fg(p.accent).bold().underline(),
                    Style::new().fg(p.accent).bold(),
                    Style::new().fg(p.info).bold(),
                    Style::new().fg(p.warning).bold(),
                    Style::new().fg(p.strong).bold(),
                    Style::new().fg(p.muted).bold(),
                ],
                strong: Style::new().bold(),
                emphasis: Style::new().italic(),
                code: Style::new().fg(p.warning).bg(p.panel_alt),
                code_block: Style::new().fg(p.text).bg(p.status_bar),
                quote: Style::new().fg(p.muted).italic(),
                link: Style::new().fg(p.accent).underline(),
                bullet: Style::new().fg(p.accent).bold(),
                rule: Line::thin(p.border_soft),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Mods;

    fn luminance(color: Color) -> f32 {
        let (r, g, b) = color.resolve((0, 0, 0));
        fn linear(v: u8) -> f32 {
            let s = v as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn oklab(color: Color) -> (f32, f32, f32) {
        let (r, g, b) = color.resolve((0, 0, 0));
        fn linear(v: u8) -> f64 {
            let s = v as f64 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        let (r, g, b) = (linear(r), linear(g), linear(b));
        let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
        let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
        let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;
        let (l_, m_, s_) = (l.cbrt(), m.cbrt(), s.cbrt());
        let ok_l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
        let ok_a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
        let ok_b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;
        (ok_l as f32, ok_a as f32, ok_b as f32)
    }

    fn oklab_distance(a: Color, b: Color) -> f32 {
        let (al, aa, ab) = oklab(a);
        let (bl, ba, bb) = oklab(b);
        ((al - bl).powi(2) + (aa - ba).powi(2) + (ab - bb).powi(2)).sqrt()
    }

    fn opaque_bg(backdrop: Backdrop) -> Color {
        match backdrop {
            Backdrop::Opaque(style) | Backdrop::OpaqueLocal(style) => style.bg,
            other => panic!("expected opaque backdrop, got {other:?}"),
        }
    }

    #[test]
    fn theme_presets_are_distinct_and_tooltips_normal_weight() {
        let dark = Theme::dark();
        let light = Theme::light();
        assert_eq!(Theme::default(), dark);
        assert_eq!(ThemePalette::default(), ThemePalette::dark());
        assert_eq!(dark.palette, ThemePalette::dark());
        assert_eq!(light.palette, ThemePalette::light());
        assert_ne!(dark.palette, light.palette);
        assert_ne!(dark.control.normal, light.control.normal);
        assert_ne!(dark.table.header_style, light.table.header_style);
        assert_ne!(dark.table.row_style, dark.table.row_alt_style);
        assert_ne!(light.table.row_style, light.table.row_alt_style);
        assert_ne!(dark.table.row_style, light.table.row_style);
        assert_ne!(dark.tree.row_style, light.tree.row_style);
        assert_ne!(dark.tree.drop_valid_line, light.tree.drop_valid_line);
        assert_ne!(dark.tree.drop_invalid_line, light.tree.drop_invalid_line);
        assert_ne!(
            dark.table.selected_row_style.bg,
            dark.table.row_alt_style.bg
        );
        assert_ne!(
            light.table.selected_row_style.bg,
            light.table.row_alt_style.bg
        );
        assert_ne!(dark.dialog.background, light.dialog.background);
        assert_ne!(dark.tooltip.background, light.tooltip.background);
        assert_ne!(dark.field.field, light.field.field);
        assert_ne!(dark.popup.background, light.popup.background);
        assert_ne!(dark.backdrop, light.backdrop);
        assert_ne!(dark.markdown.link, light.markdown.link);
        assert!(!dark.tooltip.text.mods.contains(Mods::BOLD));
        assert!(!light.tooltip.text.mods.contains(Mods::BOLD));
        assert_ne!(dark.control.normal.fg, dark.control.normal.bg);
        assert_ne!(light.control.normal.fg, light.control.normal.bg);
        assert_ne!(dark.control.normal.bg, dark.palette.panel);
        assert_ne!(light.control.normal.bg, light.palette.panel);
    }

    #[test]
    fn palette_tokens_drive_all_framework_styles() {
        for theme in [Theme::dark(), Theme::light()] {
            let p = theme.palette;

            // Control states come from palette surfaces/semantic colors.
            assert_eq!(theme.control.normal.bg, p.button);
            assert_eq!(theme.control.normal.fg, p.text);
            assert_eq!(theme.control.hover.bg, p.accent_bg);
            assert_eq!(theme.control.hover.fg, p.strong);
            assert_eq!(theme.control.active.bg, p.warning);
            assert_eq!(theme.control.focused.bg, p.accent);
            assert_eq!(theme.control.disabled.bg, p.panel_alt);
            assert_eq!(theme.control.disabled.fg, p.dim);

            // Table styles.
            assert_eq!(theme.table.header_style.bg, p.header);
            assert_eq!(theme.table.header_sort_style.bg, p.warning);
            assert_eq!(theme.table.row_style.bg, p.table_row);
            assert_eq!(theme.table.row_alt_style.bg, p.table_alt);
            assert_eq!(theme.table.row_style.fg, p.text);
            assert_eq!(theme.table.selected_row_style.bg, p.selection_row);
            assert_eq!(theme.table.selected_cell_style.bg, p.selection_row);
            assert_eq!(theme.table.scrollbar_track_style.bg, p.table_row);
            assert_eq!(theme.table.scrollbar_track_style.fg, p.dim);
            assert_eq!(theme.table.scrollbar_thumb_style.fg, p.accent);
            assert_eq!(theme.table.scrollbar_thumb_style.bg, p.table_row);
            assert!(theme.table.vertical_lines);
            assert!(!theme.table.vertical_body_lines);
            assert_eq!(theme.table.vertical_line, Line::thin(p.border_soft));

            // Tree styles.
            assert_eq!(theme.tree.row_style.bg, p.table_row);
            assert_eq!(theme.tree.row_alt_style.bg, p.table_alt);
            assert_eq!(theme.tree.selected_row_style.bg, p.selection_row);
            assert_eq!(theme.tree.prefix_style.fg, p.muted);
            assert_eq!(theme.tree.marker_style.fg, p.accent);
            assert!(theme.tree.marker_style.mods.contains(Mods::BOLD));
            assert_eq!(theme.tree.drop_valid_style.bg, p.accent_bg);
            assert_eq!(theme.tree.drop_valid_style.fg, p.strong);
            assert_eq!(theme.tree.drop_valid_line, Line::thick(p.accent));
            assert_eq!(theme.tree.drop_invalid_style.bg, p.error_bg);
            assert_eq!(theme.tree.drop_invalid_style.fg, p.error);
            assert_eq!(theme.tree.drop_invalid_line, Line::thick(p.error));
            assert_eq!(theme.tree.scrollbar_track_style.bg, p.table_row);
            assert_eq!(theme.tree.scrollbar_thumb_style.fg, p.accent);

            // Dialog and danger buttons.
            assert_eq!(theme.dialog.background.bg, p.panel);
            assert_eq!(theme.dialog.border.color, p.border);
            assert_eq!(theme.dialog.title.fg, p.accent);
            assert_eq!(theme.dialog.message.fg, p.text);
            assert_eq!(theme.dialog.buttons, theme.control);
            assert_eq!(theme.dialog.danger.normal.bg, p.error);
            assert_eq!(theme.dialog.danger.hover.bg, p.error_bg);
            assert_eq!(theme.dialog.danger.hover.fg, p.error);

            // Tooltip.
            assert_eq!(theme.tooltip.background.bg, p.panel_alt);
            assert_eq!(theme.tooltip.background.fg, p.text);
            assert_eq!(theme.tooltip.text.fg, p.text);
            assert_eq!(theme.tooltip.border.color, p.border);

            // Field.
            assert_eq!(theme.field.label.fg, p.muted);
            assert_eq!(theme.field.label_focused.fg, p.accent);
            assert_eq!(theme.field.text.fg, p.text);
            assert_eq!(theme.field.text_error.fg, p.error);
            assert_eq!(theme.field.placeholder.fg, p.dim);
            assert_eq!(theme.field.selection.bg, p.accent);
            assert_eq!(theme.field.cursor.bg, p.accent);
            assert_eq!(theme.field.field.bg, p.input);
            assert_eq!(theme.field.field_focused.bg, p.selection_row);
            assert_eq!(theme.field.field_error.bg, p.error_bg);
            assert_eq!(theme.field.field_disabled.bg, p.panel_alt);
            assert_eq!(theme.field.help.fg, p.muted);
            assert_eq!(theme.field.error.fg, p.error);

            // Popup.
            assert_eq!(theme.popup.background.bg, p.popup);
            assert_eq!(theme.popup.border.color, p.border);
            assert_eq!(theme.popup.text.fg, p.text);
            assert_eq!(theme.popup.hover.bg, p.accent_bg);
            assert_eq!(theme.popup.selected.bg, p.accent);
            assert_eq!(theme.popup.disabled.fg, p.dim);
            assert_eq!(theme.popup.muted.fg, p.muted);
            assert_eq!(theme.popup.section.fg, p.accent);
            assert!(theme.popup.section.mods.contains(Mods::BOLD));
            assert_eq!(theme.popup.separator.fg, p.border);
            assert_eq!(theme.popup.danger.fg, p.error);

            // Backdrop and markdown.
            assert_eq!(opaque_bg(theme.backdrop), p.background);
            assert_eq!(theme.markdown.body.fg, p.text);
            assert_eq!(theme.markdown.headings[0].fg, p.accent);
            assert_eq!(theme.markdown.headings[2].fg, p.info);
            assert_eq!(theme.markdown.headings[3].fg, p.warning);
            assert_eq!(theme.markdown.code.fg, p.warning);
            assert_eq!(theme.markdown.code.bg, p.panel_alt);
            assert_eq!(theme.markdown.code_block.bg, p.status_bar);
            assert_eq!(theme.markdown.quote.fg, p.muted);
            assert_eq!(theme.markdown.link.fg, p.accent);
            assert_eq!(theme.markdown.bullet.fg, p.accent);
            assert_eq!(theme.markdown.rule.color, p.border_soft);

            // Style helpers.
            assert_eq!(
                p.background_style(),
                Style::new().fg(p.text).bg(p.background)
            );
            assert_eq!(
                p.status_bar_style(),
                Style::new().fg(p.text).bg(p.status_bar)
            );
            assert_eq!(p.panel_style(), Style::new().fg(p.text).bg(p.panel));
            assert_eq!(p.panel_alt_style(), Style::new().fg(p.text).bg(p.panel_alt));
            assert_eq!(
                p.header_style(),
                Style::new().fg(p.strong).bg(p.header).bold()
            );
            assert_eq!(p.input_style(), Style::new().fg(p.text).bg(p.input));
            assert_eq!(p.popup_style(), Style::new().fg(p.text).bg(p.popup));
            assert_eq!(p.table_row_style(), Style::new().fg(p.text).bg(p.table_row));
            assert_eq!(p.table_alt_style(), Style::new().fg(p.text).bg(p.table_alt));
            assert_eq!(
                p.button_style(),
                Style::new().fg(p.text).bg(p.button).bold()
            );
            assert_eq!(
                p.selection_row_style(),
                Style::new().fg(p.strong).bg(p.selection_row)
            );
            assert_eq!(p.surface(p.header), Style::new().fg(p.text).bg(p.header));
        }
    }

    #[test]
    fn palette_tokens_are_complete_and_coherent() {
        for p in [ThemePalette::dark(), ThemePalette::light()] {
            assert_ne!(p.background, p.panel);
            assert_ne!(p.panel, p.panel_alt);
            assert_ne!(p.panel, p.button);
            assert_ne!(p.header, p.panel);
            assert_ne!(p.input, p.panel);
            assert_ne!(p.popup, p.background);
            assert_ne!(p.table_row, p.table_alt);
            assert_ne!(p.table_row, p.selection_row);
            assert_ne!(p.border, p.border_soft);
            assert_ne!(p.text, p.muted);
            assert_ne!(p.muted, p.dim);
            assert_ne!(p.accent, p.accent_bg);
            assert_ne!(p.warning, p.error);
            assert_ne!(p.error, p.success);
            assert_ne!(p.success, p.info);
            assert_ne!(p.state_bg, p.state_neutral);
            assert_eq!(p.series.len(), 8);
            assert_eq!(p.state_series.len(), 8);
            for color in p.series.into_iter().chain(p.state_series) {
                assert_ne!(color, Color::Reset);
            }
            // No duplicate entries inside each series palette.
            for (i, a) in p.series.iter().enumerate() {
                for b in &p.series[i + 1..] {
                    assert_ne!(a, b);
                }
            }
            for (i, a) in p.state_series.iter().enumerate() {
                for b in &p.state_series[i + 1..] {
                    assert_ne!(a, b);
                }
            }
            assert!(p.state_label.mods.contains(Mods::BOLD));
        }
    }

    #[test]
    fn series_colors_are_perceptually_spaced_and_contrast_with_table_row() {
        for theme in [Theme::dark(), Theme::light()] {
            let p = theme.palette;
            for &color in &p.series {
                let ratio = contrast(color, p.table_row);
                assert!(
                    ratio >= 4.5,
                    "series color {color:?} contrast {ratio:.2} against table row is too low"
                );
            }
            for i in 0..p.series.len() {
                for j in i + 1..p.series.len() {
                    let distance = oklab_distance(p.series[i], p.series[j]);
                    assert!(
                        distance >= 0.10,
                        "series[{i}] and series[{j}] are too close perceptually: {distance:.3}"
                    );
                }
            }
        }
    }

    #[test]
    fn light_and_dark_have_clear_surface_contrast() {
        for theme in [Theme::dark(), Theme::light()] {
            let p = theme.palette;
            let button_panel = contrast(theme.control.normal.bg, p.panel);
            assert!(
                button_panel >= 1.45,
                "button/panel contrast too low: {button_panel}"
            );
            let button_row = contrast(theme.control.normal.bg, p.table_row);
            assert!(
                button_row >= 1.45,
                "button/table-row contrast too low: {button_row}"
            );
            assert!(
                contrast(p.table_row, p.table_alt) >= 1.08,
                "table row/alt contrast too low"
            );
            assert!(
                contrast(p.panel, p.background) >= 1.08,
                "panel/app-background contrast too low"
            );
            assert!(
                contrast(theme.field.field.bg, p.panel) >= 1.08,
                "field/panel contrast too low"
            );
            assert!(
                contrast(theme.popup.background.bg, p.background) >= 1.08,
                "popup/background contrast too low"
            );
            assert!(
                contrast(theme.table.selected_row_style.bg, theme.table.row_style.bg) >= 1.15,
                "selection/table-row contrast too low"
            );
            assert!(
                contrast(theme.dialog.background.bg, p.background) >= 1.08,
                "dialog/background contrast too low"
            );
            for style in [
                theme.control.normal,
                theme.control.hover,
                theme.control.active,
                theme.control.focused,
                theme.dialog.background,
                theme.tooltip.background,
                theme.popup.background,
                theme.table.row_style,
                theme.table.row_alt_style,
                theme.table.selected_row_style,
                theme.table.header_style,
            ] {
                assert_ne!(style.fg, style.bg);
                assert_ne!(style.fg, Color::Reset);
                assert_ne!(style.bg, Color::Reset);
            }
            assert_ne!(theme.field.field.bg, Color::Reset);
            assert_ne!(theme.field.field_focused.bg, Color::Reset);
            assert_ne!(theme.field.field_error.bg, Color::Reset);
            assert_ne!(theme.field.field_disabled.bg, Color::Reset);
        }
    }

    #[test]
    fn light_palette_is_plan9_acme_cream() {
        let p = ThemePalette::light();
        assert_eq!(p.background, Color::hex(0xFFFFEA));
        assert_eq!(p.text, Color::rgb(0, 0, 0));
        assert_eq!(p.strong, Color::rgb(0, 0, 0));
        // Default remains the dark preset; only the light palette changes.
        assert_eq!(Theme::default(), Theme::dark());
        assert_eq!(ThemePalette::default(), ThemePalette::dark());

        // Cream surfaces keep warm paper tinting (red == green, blue lower)
        // and remain clearly separated.
        for surface in [
            p.background,
            p.status_bar,
            p.panel,
            p.panel_alt,
            p.header,
            p.input,
            p.popup,
            p.table_row,
            p.table_alt,
            p.button,
            p.state_bg,
        ] {
            let (r, g, b) = surface.resolve((0, 0, 0));
            assert_eq!(r, g, "cream surface {surface:?} should be warm neutral");
            assert!(b < r, "cream surface {surface:?} should have a yellow tint");
        }

        // WCAG readability on every primary light surface.
        for surface in [
            p.background,
            p.status_bar,
            p.panel,
            p.panel_alt,
            p.header,
            p.input,
            p.popup,
            p.table_row,
            p.table_alt,
            p.button,
            p.selection_row,
            p.state_bg,
        ] {
            assert!(
                contrast(p.text, surface) >= 7.0,
                "black text contrast on {surface:?} is too low"
            );
        }
        for surface in [p.background, p.panel, p.table_row, p.panel_alt, p.popup] {
            assert!(contrast(p.muted, surface) >= 4.5);
            assert!(contrast(p.dim, surface) >= 4.5);
        }
        for accent in [p.accent, p.warning, p.error, p.success, p.info] {
            assert!(contrast(accent, p.background) >= 4.5);
            assert!(contrast(accent, p.panel) >= 4.5);
        }
        assert!(contrast(p.accent, p.selection_row) >= 4.5);
        assert!(contrast(p.accent, p.accent_bg) >= 4.5);
        assert!(contrast(p.error, p.error_bg) >= 4.5);
        assert!(contrast(p.warning, p.warning_bg) >= 4.5);
        assert!(contrast(p.success, p.success_bg) >= 4.5);
        assert!(contrast(p.info, p.info_bg) >= 4.5);
    }
}
