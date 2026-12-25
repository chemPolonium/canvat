//! High-contrast dark and actual Claude/Anthropic warm paper light theme presets.
//!
//! [`Theme`] bundles matching [`ControlStyle`], [`TableStyle`],
//! [`DialogStyle`], [`TooltipStyle`], [`FieldStyle`] and [`PopupStyle`]
//! presets so applications can style framework primitives without redefining
//! every color. All framework styles are derived from the theme's raw
//! [`ThemePalette`], which is also public so applications can paint their own
//! panels, buttons, status bars and charts with the same colors. Editor styles
//! are derived from the same tokens via
//! [`crate::CodeEditorStyle::from_theme`] /
//! [`crate::CodeEditorStyle::from_palette`] (and the matching
//! [`crate::SyntaxStyles`] helpers):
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
    /// Neutral/secondary button background (primary actions use `primary`).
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
    /// Subtle/decorative text color (never used for readable or disabled text).
    pub dim: Color,
    /// Primary accent color (small highlight/focus accents).
    pub accent: Color,
    /// Hover variant of the accent color (small interactive accents).
    pub accent_hover: Color,
    /// Focus variant of the accent color (focus highlights).
    pub accent_focus: Color,
    /// Accent-tinted background (focus tint, badges, small highlights).
    pub accent_bg: Color,
    /// Primary brand/action surface (main buttons and active states).
    pub primary: Color,
    /// Secondary action/highlight surface.
    pub secondary: Color,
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
            accent_hover: Color::rgb(96, 202, 255),
            accent_focus: Color::rgb(96, 202, 255),
            accent_bg: Color::rgb(34, 78, 128),
            primary: Color::rgb(96, 202, 255),
            secondary: Color::rgb(34, 78, 128),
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

    /// Actual Claude/Anthropic warm paper light palette.
    ///
    /// Uses measured Claude UI colors: Ink/Charcoal `#141413` body text and
    /// primary-action surface with Ivory `#FAF9F5` page/button text, White
    /// `#FFFFFF` raised cards/inputs/popups, Cream `#F5F4ED`, Parchment
    /// `#F0EEE6`, Oat `#E8E6DC`, Sand `#DEDCD1`, borders `#D1CFC5`/`#DEDCD1`,
    /// readable secondary text `#5E5D59`, Graphite `#30302E`, subtle
    /// `#87867F` (decorative/non-critical only), and Mid Gray `#B0AEA5`.
    /// Clay `#D97757` is only a small accent (hover `#C6613F`, focus
    /// `#C46849`), never a large primary button fill. Semantic colors are
    /// muted Olive `#788C5D` success (no bright neon green), Sky `#6A9BCC`
    /// info, Error `#BF4D43`, switch blue `#2C84DB` and the listed soft
    /// pastels for gentle semantic tints.
    pub const fn light() -> Self {
        Self {
            background: Color::rgb(250, 249, 245),    // #FAF9F5 Ivory page
            status_bar: Color::rgb(245, 244, 237),    // #F5F4ED Cream
            panel: Color::rgb(255, 255, 255),         // #FFFFFF White raised card
            panel_alt: Color::rgb(240, 238, 230),     // #F0EEE6 Parchment
            header: Color::rgb(232, 230, 220),        // #E8E6DC Oat
            input: Color::rgb(255, 255, 255),         // #FFFFFF White input
            popup: Color::rgb(255, 255, 255),         // #FFFFFF White popup
            table_row: Color::rgb(255, 255, 255),     // #FFFFFF White row
            table_alt: Color::rgb(245, 244, 237),     // #F5F4ED Cream stripe
            button: Color::rgb(232, 230, 220),        // #E8E6DC Oat secondary button
            selection_row: Color::rgb(222, 220, 209), // #DEDCD1 Sand selection
            border: Color::rgb(209, 207, 197),        // #D1CFC5 border
            border_soft: Color::rgb(222, 220, 209),   // #DEDCD1 soft border
            text: Color::rgb(20, 20, 19),             // #141413 Ink
            strong: Color::rgb(20, 20, 19),           // #141413 Ink
            muted: Color::rgb(94, 93, 89),            // #5E5D59 secondary text (AA)
            dim: Color::rgb(135, 134, 127),           // #87867F subtle (decorative only)
            accent: Color::rgb(217, 119, 87),         // #D97757 Clay small accent
            accent_hover: Color::rgb(198, 97, 63),    // #C6613F Clay hover
            accent_focus: Color::rgb(196, 104, 73),   // #C46849 Clay focus
            accent_bg: Color::rgb(235, 201, 183),     // #EBC9B7 pastel Clay tint
            primary: Color::rgb(20, 20, 19),          // #141413 Ink primary action
            secondary: Color::rgb(232, 230, 220),     // #E8E6DC Oat secondary action
            warning: Color::rgb(198, 97, 63),         // #C6613F muted Clay warning
            warning_bg: Color::rgb(235, 201, 183),    // #EBC9B7 pastel warning tint
            error: Color::rgb(191, 77, 67),           // #BF4D43 Claude Error
            error_bg: Color::rgb(235, 201, 183),      // #EBC9B7 pastel error tint
            success: Color::rgb(120, 140, 93),        // #788C5D muted Olive success
            success_bg: Color::rgb(188, 209, 202),    // #BCD1CA pastel sage tint
            info: Color::rgb(106, 155, 204),          // #6A9BCC Sky info
            info_bg: Color::rgb(203, 202, 219),       // #CBCADB pastel lavender tint
            chart_grid: Color::rgb(222, 220, 209),    // #DEDCD1 Sand grid
            series: [
                Color::rgb(217, 119, 87),  // #D97757 Clay
                Color::rgb(44, 132, 219),  // #2C84DB switch blue
                Color::rgb(120, 140, 93),  // #788C5D Olive
                Color::rgb(191, 77, 67),   // #BF4D43 Error
                Color::rgb(130, 125, 189), // #827DBD pastel purple
                Color::rgb(98, 153, 135),  // #629987 teal
                Color::rgb(48, 48, 46),    // #30302E Graphite
                Color::rgb(20, 20, 19),    // #141413 Ink
            ],
            state_series: [
                Color::rgb(120, 140, 93),  // #788C5D Olive
                Color::rgb(106, 155, 204), // #6A9BCC Sky
                Color::rgb(217, 119, 87),  // #D97757 Clay
                Color::rgb(191, 77, 67),   // #BF4D43 Error
                Color::rgb(130, 125, 189), // #827DBD pastel purple
                Color::rgb(98, 153, 135),  // #629987 teal
                Color::rgb(235, 201, 183), // #EBC9B7 pastel Clay
                Color::rgb(20, 20, 19),    // #141413 Ink
            ],
            state_bg: Color::rgb(240, 238, 230), // #F0EEE6 Parchment
            state_neutral: Color::rgb(176, 174, 165), // #B0AEA5 Mid Gray
            state_label: Style::new().fg(Color::rgb(20, 20, 19)).bold(), // Ink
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

    /// Neutral/secondary button style (`text` on `button`); the light
    /// preset's primary action style is exposed as `Theme::control.normal`.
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
/// [`Theme::light`] is the actual Claude/Anthropic warm paper palette
/// (`#FAF9F5` Ivory page, `#FFFFFF` White raised cards/inputs, `#F0EEE6`
/// Parchment, `#E8E6DC` Oat, `#DEDCD1` Sand, `#141413` Ink text and primary
/// buttons with `#FAF9F5` Ivory text, `#5E5D59` readable secondary text,
/// `#D97757` Clay reserved for small accents/focus, and muted Olive `#788C5D`
/// success). Every framework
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

const fn light_controls_from_palette(p: &ThemePalette) -> ControlStyle {
    ControlStyle {
        // Main action: Ink #141413 with Ivory #FAF9F5 text (never Clay fill).
        normal: Style::new().fg(p.background).bg(p.primary).bold(),
        // Small Clay hover accent; Ink text keeps AA contrast on #C6613F.
        hover: Style::new().fg(p.text).bg(p.accent_hover).bold(),
        active: Style::new()
            .fg(p.background)
            .bg(p.primary)
            .bold()
            .underline(),
        // Small Clay focus accent; Ink text keeps AA contrast on #C46849.
        focused: Style::new()
            .fg(p.text)
            .bg(p.accent_focus)
            .bold()
            .underline(),
        // Disabled stays clearly readable: secondary #5E5D59 on Parchment.
        disabled: Style::new().fg(p.muted).bg(p.panel_alt),
    }
}

const fn light_danger_from_palette(p: &ThemePalette) -> ControlStyle {
    ControlStyle {
        normal: Style::new().fg(p.background).bg(p.error).bold(),
        hover: Style::new().fg(p.text).bg(p.error_bg).bold(),
        active: Style::new().fg(p.background).bg(p.error).bold().underline(),
        focused: Style::new().fg(p.text).bg(p.error_bg).bold().underline(),
        disabled: Style::new().fg(p.muted).bg(p.panel_alt),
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

    /// Actual Claude/Anthropic warm paper light theme preset.
    ///
    /// Page is Ivory `#FAF9F5`; raised cards, inputs and popups are White
    /// `#FFFFFF`; controls use neutral Oat/Parchment/Sand surfaces with Ink
    /// `#141413` text. Primary buttons use Ink background with Ivory text,
    /// never a large Clay fill; Clay `#D97757` is limited to small accents
    /// (hover `#C6613F`, focus `#C46849`) while success uses muted Olive
    /// `#788C5D`. Disabled controls keep `#5E5D59` secondary text on
    /// Parchment for clear WCAG AA readability.
    pub const fn light() -> Self {
        let p = ThemePalette::light();
        let control = light_controls_from_palette(&p);
        let danger = light_danger_from_palette(&p);
        Self {
            palette: p,
            control,
            table: TableStyle {
                header_style: Style::new().fg(p.text).bg(p.header).bold(),
                // Active sort uses the Ink primary action surface.
                header_sort_style: Style::new().fg(p.background).bg(p.primary).bold(),
                row_style: Style::new().fg(p.text).bg(p.table_row),
                row_alt_style: Style::new().fg(p.text).bg(p.table_alt),
                selected_row_style: Style::new().fg(p.text).bg(p.selection_row),
                selected_cell_style: Style::new()
                    .fg(p.text)
                    .bg(p.selection_row)
                    .bold()
                    .underline(),
                scrollbar_track_style: Style::new().fg(p.muted).bg(p.table_row),
                scrollbar_thumb_style: Style::new().fg(p.text).bg(p.table_row).bold(),
                vertical_lines: true,
                vertical_body_lines: false,
                vertical_line: Line::thin(p.border_soft),
            },
            tree: TreeStyle {
                row_style: Style::new().fg(p.text).bg(p.table_row),
                row_alt_style: Style::new().fg(p.text).bg(p.table_alt),
                selected_row_style: Style::new().fg(p.text).bg(p.selection_row),
                prefix_style: Style::new().fg(p.muted),
                marker_style: Style::new().fg(p.text).bold(),
                drop_valid_style: Style::new().fg(p.text).bg(p.accent_bg).bold().underline(),
                drop_valid_line: Line::thick(p.accent),
                drop_invalid_style: Style::new().fg(p.text).bg(p.error_bg).bold().underline(),
                drop_invalid_line: Line::thick(p.error),
                scrollbar_track_style: Style::new().fg(p.muted).bg(p.table_row),
                scrollbar_thumb_style: Style::new().fg(p.text).bg(p.table_row).bold(),
            },
            dialog: DialogStyle {
                background: Style::new().fg(p.text).bg(p.panel),
                border: Line::medium(p.border),
                title: Style::new().fg(p.text).bold(),
                message: Style::new().fg(p.text),
                buttons: control,
                danger,
            },
            tooltip: TooltipStyle {
                background: Style::new().fg(p.text).bg(p.panel),
                text: Style::new().fg(p.text),
                border: Line::thin(p.border),
            },
            field: FieldStyle {
                label: Style::new().fg(p.muted),
                label_focused: Style::new().fg(p.text).bold(),
                label_disabled: Style::new().fg(p.muted),
                text: Style::new().fg(p.text),
                text_disabled: Style::new().fg(p.muted),
                text_error: Style::new().fg(p.error).bold(),
                // Placeholder remains readable secondary text (#5E5D59), not subtle.
                placeholder: Style::new().fg(p.muted),
                selection: Style::new().fg(p.text).bg(p.accent_bg).bold(),
                cursor: Style::new().fg(p.text).bg(p.accent).bold(),
                field: Style::new().bg(p.input),
                field_focused: Style::new().bg(p.secondary),
                field_error: Style::new().bg(p.input),
                field_disabled: Style::new().bg(p.panel_alt),
                help: Style::new().fg(p.muted),
                error: Style::new().fg(p.error).bold(),
            },
            popup: PopupStyle {
                background: Style::new().fg(p.text).bg(p.popup),
                border: Line::medium(p.border),
                text: Style::new().fg(p.text),
                hover: Style::new().fg(p.text).bg(p.secondary).bold(),
                selected: Style::new().fg(p.background).bg(p.primary).bold(),
                disabled: Style::new().fg(p.muted),
                muted: Style::new().fg(p.muted),
                section: Style::new().fg(p.muted).bold(),
                separator: Style::new().fg(p.border),
                danger: Style::new().fg(p.error).bold(),
            },
            backdrop: Backdrop::Opaque(Style::new().bg(p.background)),
            markdown: MarkdownStyle {
                body: Style::new().fg(p.text),
                headings: [
                    Style::new().fg(p.text).bold().underline(),
                    Style::new().fg(p.text).bold(),
                    Style::new().fg(p.text).bold(),
                    Style::new().fg(p.text).bold(),
                    Style::new().fg(p.text).bold(),
                    Style::new().fg(p.muted).bold(),
                ],
                strong: Style::new().bold(),
                emphasis: Style::new().italic(),
                code: Style::new().fg(p.text).bg(p.panel_alt),
                code_block: Style::new().fg(p.text).bg(p.status_bar),
                quote: Style::new().fg(p.muted).italic(),
                link: Style::new().fg(p.text).bold().underline(),
                bullet: Style::new().fg(p.text).bold(),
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

    fn actual_claude_colors() -> [Color; 24] {
        [
            Color::hex(0x141413), // Ink / Charcoal
            Color::hex(0xFAF9F5), // Ivory
            Color::hex(0xFFFFFF), // White
            Color::hex(0xF5F4ED), // Cream
            Color::hex(0xF0EEE6), // Parchment
            Color::hex(0xE8E6DC), // Oat
            Color::hex(0xDEDCD1), // Sand
            Color::hex(0xD1CFC5), // border
            Color::hex(0x5E5D59), // secondary text
            Color::hex(0x30302E), // Graphite
            Color::hex(0x87867F), // subtle (decorative only)
            Color::hex(0xB0AEA5), // Mid Gray
            Color::hex(0xD97757), // Clay
            Color::hex(0xC6613F), // Clay hover
            Color::hex(0xC46849), // Clay focus
            Color::hex(0x6A9BCC), // Sky / Blue
            Color::hex(0x788C5D), // Olive
            Color::hex(0xBF4D43), // Error
            Color::hex(0x2C84DB), // switch blue
            Color::hex(0xEBC9B7), // pastel Clay
            Color::hex(0xBCD1CA), // pastel Sage
            Color::hex(0xCBCADB), // pastel Lavender
            Color::hex(0x827DBD), // purple
            Color::hex(0x629987), // teal
        ]
    }

    fn palette_colors(p: &ThemePalette) -> [Color; 38] {
        [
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
            p.border,
            p.border_soft,
            p.text,
            p.strong,
            p.muted,
            p.dim,
            p.accent,
            p.accent_hover,
            p.accent_focus,
            p.accent_bg,
            p.primary,
            p.secondary,
            p.warning,
            p.warning_bg,
            p.error,
            p.error_bg,
            p.success,
            p.success_bg,
            p.info,
            p.info_bg,
            p.chart_grid,
            p.series[0],
            p.series[1],
            p.series[2],
            p.state_bg,
            p.state_neutral,
            p.state_label.fg,
        ]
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
        let theme = Theme::dark();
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

        // Actual Claude light theme: Ink primary buttons with Ivory text,
        // neutral secondary surfaces, Clay limited to small accent/focus,
        // readable disabled controls and semantic colors kept semantic.
        let theme = Theme::light();
        let p = theme.palette;
        assert_eq!(theme.control.normal.bg, p.primary);
        assert_eq!(theme.control.normal.fg, p.background);
        assert_eq!(theme.control.normal.bg, Color::hex(0x141413)); // Ink
        assert_eq!(theme.control.normal.fg, Color::hex(0xFAF9F5)); // Ivory
        assert_ne!(theme.control.normal.bg, p.accent); // never Clay fill
        assert_eq!(theme.control.hover.bg, p.accent_hover);
        assert_eq!(theme.control.hover.fg, p.text);
        assert_eq!(theme.control.active.bg, p.primary);
        assert_eq!(theme.control.active.fg, p.background);
        assert_eq!(theme.control.focused.bg, p.accent_focus);
        assert_eq!(theme.control.focused.fg, p.text);
        assert_eq!(theme.control.disabled.bg, p.panel_alt);
        assert_eq!(theme.control.disabled.fg, p.muted);
        assert!(!theme.control.disabled.mods.contains(Mods::DIM));
        assert_ne!(theme.control.active.bg, p.warning);

        assert_eq!(theme.table.header_style.bg, p.header);
        assert_eq!(theme.table.header_style.fg, p.text);
        assert_eq!(theme.table.header_sort_style.bg, p.primary);
        assert_eq!(theme.table.header_sort_style.fg, p.background);
        assert_eq!(theme.table.row_style.bg, p.table_row);
        assert_eq!(theme.table.row_alt_style.bg, p.table_alt);
        assert_eq!(theme.table.row_style.fg, p.text);
        assert_eq!(theme.table.selected_row_style.bg, p.selection_row);
        assert_eq!(theme.table.selected_row_style.fg, p.text);
        assert_eq!(theme.table.selected_cell_style.bg, p.selection_row);
        assert_eq!(theme.table.selected_cell_style.fg, p.text);
        assert_eq!(theme.table.scrollbar_track_style.fg, p.muted);
        assert_eq!(theme.table.scrollbar_thumb_style.fg, p.text);
        assert_eq!(theme.table.vertical_line, Line::thin(p.border_soft));

        assert_eq!(theme.tree.row_style.bg, p.table_row);
        assert_eq!(theme.tree.row_alt_style.bg, p.table_alt);
        assert_eq!(theme.tree.selected_row_style.bg, p.selection_row);
        assert_eq!(theme.tree.prefix_style.fg, p.muted);
        assert_eq!(theme.tree.marker_style.fg, p.text);
        assert_eq!(theme.tree.drop_valid_style.bg, p.accent_bg);
        assert_eq!(theme.tree.drop_valid_style.fg, p.text);
        assert_eq!(theme.tree.drop_valid_line, Line::thick(p.accent));
        assert_eq!(theme.tree.drop_invalid_style.bg, p.error_bg);
        assert_eq!(theme.tree.drop_invalid_style.fg, p.text);
        assert_eq!(theme.tree.drop_invalid_line, Line::thick(p.error));

        assert_eq!(theme.dialog.background.bg, p.panel);
        assert_eq!(theme.dialog.border.color, p.border);
        assert_eq!(theme.dialog.title.fg, p.text);
        assert_eq!(theme.dialog.message.fg, p.text);
        assert_eq!(theme.dialog.buttons, theme.control);
        assert_eq!(theme.dialog.danger.normal.bg, p.error);
        assert_eq!(theme.dialog.danger.normal.fg, p.background);
        assert_eq!(theme.dialog.danger.hover.bg, p.error_bg);
        assert_eq!(theme.dialog.danger.hover.fg, p.text);
        assert_eq!(theme.dialog.danger.disabled.bg, p.panel_alt);
        assert_eq!(theme.dialog.danger.disabled.fg, p.muted);

        // Elevated tooltip uses White raised surface with Ink text.
        assert_eq!(theme.tooltip.background.bg, p.panel);
        assert_eq!(theme.tooltip.background.fg, p.text);
        assert_eq!(theme.tooltip.text.fg, p.text);
        assert_eq!(theme.tooltip.border.color, p.border);

        assert_eq!(theme.field.label.fg, p.muted);
        assert_eq!(theme.field.label_focused.fg, p.text);
        assert_eq!(theme.field.label_disabled.fg, p.muted);
        assert_eq!(theme.field.text.fg, p.text);
        assert_eq!(theme.field.text_error.fg, p.error);
        assert_eq!(theme.field.text_disabled.fg, p.muted);
        // Placeholder/hints use readable secondary text, never subtle dim.
        assert_eq!(theme.field.placeholder.fg, p.muted);
        assert_eq!(theme.field.selection.bg, p.accent_bg);
        assert_eq!(theme.field.selection.fg, p.text);
        assert_eq!(theme.field.cursor.bg, p.accent);
        assert_eq!(theme.field.cursor.fg, p.text);
        assert_eq!(theme.field.field.bg, p.input);
        assert_eq!(theme.field.field_focused.bg, p.secondary);
        assert_eq!(theme.field.field_error.bg, p.input);
        assert_eq!(theme.field.field_disabled.bg, p.panel_alt);
        assert_eq!(theme.field.help.fg, p.muted);
        assert_eq!(theme.field.error.fg, p.error);

        assert_eq!(theme.popup.background.bg, p.popup);
        assert_eq!(theme.popup.background.fg, p.text);
        assert_eq!(theme.popup.border.color, p.border);
        assert_eq!(theme.popup.text.fg, p.text);
        assert_eq!(theme.popup.hover.bg, p.secondary);
        assert_eq!(theme.popup.hover.fg, p.text);
        assert_eq!(theme.popup.selected.bg, p.primary);
        assert_eq!(theme.popup.selected.fg, p.background);
        assert_eq!(theme.popup.disabled.fg, p.muted);
        assert_eq!(theme.popup.muted.fg, p.muted);
        assert_eq!(theme.popup.section.fg, p.muted);
        assert_eq!(theme.popup.separator.fg, p.border);
        assert_eq!(theme.popup.danger.fg, p.error);

        assert_eq!(opaque_bg(theme.backdrop), p.background);
        assert_eq!(theme.markdown.body.fg, p.text);
        assert_eq!(theme.markdown.headings[0].fg, p.text);
        assert_eq!(theme.markdown.headings[2].fg, p.text);
        assert_eq!(theme.markdown.headings[3].fg, p.text);
        assert_eq!(theme.markdown.code.fg, p.text);
        assert_eq!(theme.markdown.code.bg, p.panel_alt);
        assert_eq!(theme.markdown.code_block.bg, p.status_bar);
        assert_eq!(theme.markdown.quote.fg, p.muted);
        assert_eq!(theme.markdown.link.fg, p.text);
        assert_eq!(theme.markdown.bullet.fg, p.text);
        assert_eq!(theme.markdown.rule.color, p.border_soft);

        // Style helpers.
        for p in [Theme::dark().palette, Theme::light().palette] {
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
            // White inputs may share the White raised-card surface, but never
            // the Ivory page background.
            assert_ne!(p.input, p.background);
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
        // Dark theme keeps its perceptual spacing + >=4.5 contrast contract.
        let dark = Theme::dark();
        let p = dark.palette;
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

        // Actual Claude light palette stays within the measured Claude color
        // set; chart lines keep >=3:1 non-text contrast against White rows and
        // both data/state series remain perceptually spaced.
        let light = Theme::light();
        let p = light.palette;
        let allowed = actual_claude_colors();
        for &color in &p.series {
            assert!(
                allowed.contains(&color),
                "non-Claude series color {color:?}"
            );
            let ratio = contrast(color, p.table_row);
            assert!(
                ratio >= 3.0,
                "light series color {color:?} contrast {ratio:.2} is too low"
            );
        }
        for &color in &p.state_series {
            assert!(
                allowed.contains(&color),
                "non-Claude state series color {color:?}"
            );
        }
        for series in [&p.series, &p.state_series] {
            for i in 0..series.len() {
                for j in i + 1..series.len() {
                    assert_ne!(series[i], series[j]);
                    let distance = oklab_distance(series[i], series[j]);
                    assert!(
                        distance >= 0.05,
                        "Claude series[{i}] and series[{j}] are too close: {distance:.3}"
                    );
                }
            }
        }
    }

    #[test]
    fn light_and_dark_have_clear_surface_contrast() {
        // Claude light surfaces are intentionally subtle warm neutrals (Ivory
        // page, White raised cards/inputs, Parchment/Cream/Oat/Sand surfaces),
        // while dark keeps stronger deep-blue separation.
        for (theme, min_surface) in [(Theme::dark(), 1.08_f32), (Theme::light(), 1.04_f32)] {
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
                contrast(p.panel, p.background) >= min_surface,
                "panel/app-background contrast too low: {}",
                contrast(p.panel, p.background)
            );
            let field_against = if theme == Theme::light() {
                p.background
            } else {
                p.panel
            };
            assert!(
                contrast(theme.field.field.bg, field_against) >= min_surface,
                "field/surface contrast too low: {}",
                contrast(theme.field.field.bg, field_against)
            );
            assert!(
                contrast(theme.popup.background.bg, p.background) >= min_surface,
                "popup/background contrast too low: {}",
                contrast(theme.popup.background.bg, p.background)
            );
            assert!(
                contrast(theme.table.selected_row_style.bg, theme.table.row_style.bg) >= 1.15,
                "selection/table-row contrast too low"
            );
            assert!(
                contrast(theme.dialog.background.bg, p.background) >= min_surface,
                "dialog/background contrast too low: {}",
                contrast(theme.dialog.background.bg, p.background)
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
    fn light_palette_is_actual_claude_theme() {
        use crate::buffer::Buffer;
        use crate::editor::{CodeEditorStyle, SyntaxKind};
        use crate::rect::Rect;
        use crate::widgets::ButtonState;

        let p = ThemePalette::light();
        let allowed = actual_claude_colors();
        assert_eq!(p.background, Color::hex(0xFAF9F5)); // Ivory page
        assert_eq!(p.status_bar, Color::hex(0xF5F4ED)); // Cream
        assert_eq!(p.panel, Color::hex(0xFFFFFF)); // White raised card
        assert_eq!(p.panel_alt, Color::hex(0xF0EEE6)); // Parchment
        assert_eq!(p.header, Color::hex(0xE8E6DC)); // Oat
        assert_eq!(p.input, Color::hex(0xFFFFFF)); // White input
        assert_eq!(p.popup, Color::hex(0xFFFFFF)); // White popup
        assert_eq!(p.table_row, Color::hex(0xFFFFFF));
        assert_eq!(p.table_alt, Color::hex(0xF5F4ED));
        assert_eq!(p.button, Color::hex(0xE8E6DC)); // Oat secondary button
        assert_eq!(p.selection_row, Color::hex(0xDEDCD1)); // Sand
        assert_eq!(p.border, Color::hex(0xD1CFC5));
        assert_eq!(p.border_soft, Color::hex(0xDEDCD1));
        assert_eq!(p.text, Color::hex(0x141413)); // Ink
        assert_eq!(p.strong, Color::hex(0x141413));
        assert_eq!(p.muted, Color::hex(0x5E5D59)); // secondary text
        assert_eq!(p.dim, Color::hex(0x87867F)); // subtle decorative only
        assert_eq!(p.accent, Color::hex(0xD97757)); // Clay
        assert_eq!(p.accent_hover, Color::hex(0xC6613F));
        assert_eq!(p.accent_focus, Color::hex(0xC46849));
        assert_eq!(p.accent_bg, Color::hex(0xEBC9B7));
        assert_eq!(p.primary, Color::hex(0x141413)); // Ink main action
        assert_eq!(p.secondary, Color::hex(0xE8E6DC)); // Oat
        assert_eq!(p.warning, Color::hex(0xC6613F));
        assert_eq!(p.error, Color::hex(0xBF4D43));
        assert_eq!(p.error_bg, Color::hex(0xEBC9B7));
        assert_eq!(p.success, Color::hex(0x788C5D)); // muted Olive
        assert_eq!(p.success_bg, Color::hex(0xBCD1CA));
        assert_eq!(p.info, Color::hex(0x6A9BCC));
        assert_eq!(p.info_bg, Color::hex(0xCBCADB));
        assert_eq!(p.chart_grid, Color::hex(0xDEDCD1));
        assert_eq!(p.state_bg, Color::hex(0xF0EEE6));
        assert_eq!(p.state_neutral, Color::hex(0xB0AEA5));
        assert_eq!(p.state_label.fg, Color::hex(0x141413));
        // Explicitly reject the old neon-green success and orange button fill.
        assert_ne!(p.success, Color::hex(0x3AA76D));
        assert_ne!(p.primary, Color::hex(0xD97757));

        // Every light palette/editor/syntax color comes from the measured
        // Claude/Anthropic color set.
        for color in palette_colors(&p)
            .into_iter()
            .chain(p.series)
            .chain(p.state_series)
        {
            assert!(
                allowed.contains(&color),
                "light palette color {color:?} is outside the Claude color set"
            );
        }

        // Default remains dark; only the light preset changes.
        assert_eq!(Theme::default(), Theme::dark());
        assert_eq!(ThemePalette::default(), ThemePalette::dark());

        let light = Theme::light();
        // Readable body/secondary text meets WCAG AA on every neutral surface.
        for surface in [
            p.background,
            p.panel,
            p.panel_alt,
            p.header,
            p.input,
            p.popup,
            p.table_row,
            p.table_alt,
            p.selection_row,
            p.border,
            p.state_bg,
        ] {
            assert!(
                contrast(p.text, surface) >= 7.0,
                "body text contrast on {surface:?} is too low"
            );
        }
        for surface in [
            p.background,
            p.panel,
            p.panel_alt,
            p.header,
            p.input,
            p.popup,
            p.table_row,
            p.table_alt,
            p.selection_row,
            p.state_bg,
        ] {
            assert!(
                contrast(p.muted, surface) >= 4.5,
                "secondary text contrast on {surface:?} is too low"
            );
        }

        // Primary buttons are Ink + Ivory, never Clay; Clay stays a small
        // accent/focus/hover token. Disabled controls remain clearly readable
        // without the DIM modifier and never use gray on Clay.
        assert_eq!(light.control.normal.bg, Color::hex(0x141413));
        assert_eq!(light.control.normal.fg, Color::hex(0xFAF9F5));
        assert_eq!(light.control.hover.bg, Color::hex(0xC6613F));
        assert_eq!(light.control.hover.fg, p.text);
        assert_eq!(light.control.focused.bg, Color::hex(0xC46849));
        assert_eq!(light.control.focused.fg, p.text);
        assert_eq!(light.control.disabled.bg, p.panel_alt);
        assert_eq!(light.control.disabled.fg, p.muted);
        assert!(!light.control.disabled.mods.contains(Mods::DIM));
        assert_ne!(light.control.normal.bg, p.accent);
        assert_ne!(light.control.disabled.bg, p.accent);
        assert_eq!(light.dialog.danger.normal.bg, p.error);
        assert_eq!(light.dialog.danger.normal.fg, p.background);
        assert_eq!(light.dialog.danger.disabled.bg, p.panel_alt);
        assert_eq!(light.dialog.danger.disabled.fg, p.muted);
        assert!(!light.dialog.danger.disabled.mods.contains(Mods::DIM));

        // Disabled/placeholder/hint text all use readable secondary #5E5D59,
        // never subtle #87867F or Clay backgrounds.
        assert_eq!(light.field.label_disabled.fg, p.muted);
        assert_eq!(light.field.text_disabled.fg, p.muted);
        assert_eq!(light.field.placeholder.fg, p.muted);
        assert_eq!(light.field.help.fg, p.muted);
        assert_eq!(light.field.field_disabled.bg, p.panel_alt);
        assert_eq!(light.popup.disabled.fg, p.muted);
        assert_eq!(light.popup.muted.fg, p.muted);
        assert_eq!(light.popup.section.fg, p.muted);
        assert_eq!(light.field.label.fg, p.muted);
        assert_eq!(light.tree.prefix_style.fg, p.muted);
        assert_eq!(light.markdown.quote.fg, p.muted);
        assert_eq!(light.field.label_focused.fg, p.text);
        assert_eq!(light.field.text.fg, p.text);
        assert_eq!(light.field.text_error.fg, p.error);
        assert_eq!(light.field.error.fg, p.error);
        assert_eq!(light.dialog.title.fg, p.text);
        assert_eq!(light.dialog.message.fg, p.text);
        assert_eq!(light.popup.background.fg, p.text);
        assert_eq!(light.popup.text.fg, p.text);
        assert_eq!(light.tooltip.background.fg, p.text);
        assert_eq!(light.tooltip.text.fg, p.text);
        assert!(!light.tooltip.text.mods.contains(Mods::BOLD));

        // Audit every fg/bg pair used by light framework styles for AA on the
        // backgrounds they actually render on.
        for style in [
            light.control.normal,
            light.control.hover,
            light.control.active,
            light.control.focused,
            light.control.disabled,
            light.dialog.danger.normal,
            light.dialog.danger.hover,
            light.dialog.danger.active,
            light.dialog.danger.focused,
            light.dialog.danger.disabled,
            light.table.header_style,
            light.table.header_sort_style,
            light.table.row_style,
            light.table.row_alt_style,
            light.table.selected_row_style,
            light.table.selected_cell_style,
            light.tree.row_style,
            light.tree.row_alt_style,
            light.tree.selected_row_style,
            light.tree.drop_valid_style,
            light.tree.drop_invalid_style,
            light.dialog.background,
            light.tooltip.background,
            light.popup.background,
            light.popup.hover,
            light.popup.selected,
            light.markdown.code,
            light.markdown.code_block,
        ] {
            assert_ne!(style.fg, Color::Reset);
            assert_ne!(style.bg, Color::Reset);
            assert!(
                contrast(style.fg, style.bg) >= 4.5,
                "light style {style:?} contrast {:.2} is below AA",
                contrast(style.fg, style.bg)
            );
        }
        // fg-only styles checked against their containing surfaces.
        for (fg, bg, label) in [
            (
                light.table.scrollbar_track_style.fg,
                p.table_row,
                "scrollbar track",
            ),
            (
                light.table.scrollbar_thumb_style.fg,
                p.table_row,
                "scrollbar thumb",
            ),
            (light.tree.prefix_style.fg, p.table_row, "tree prefix"),
            (
                light.tree.prefix_style.fg,
                p.selection_row,
                "tree selected prefix",
            ),
            (light.tree.marker_style.fg, p.selection_row, "tree marker"),
            (
                light.dialog.title.fg,
                light.dialog.background.bg,
                "dialog title",
            ),
            (
                light.dialog.message.fg,
                light.dialog.background.bg,
                "dialog message",
            ),
            (
                light.tooltip.text.fg,
                light.tooltip.background.bg,
                "tooltip text",
            ),
            (light.field.label.fg, p.panel, "field label"),
            (light.field.label.fg, p.background, "field label on page"),
            (
                light.field.label_disabled.fg,
                p.background,
                "disabled label",
            ),
            (light.field.label_focused.fg, p.background, "focused label"),
            (light.field.text.fg, light.field.field.bg, "field text"),
            (
                light.field.text_disabled.fg,
                light.field.field_disabled.bg,
                "disabled field text",
            ),
            (
                light.field.text_error.fg,
                light.field.field_error.bg,
                "error field text",
            ),
            (
                light.field.placeholder.fg,
                light.field.field.bg,
                "placeholder",
            ),
            (
                light.field.placeholder.fg,
                light.field.field_focused.bg,
                "focused placeholder",
            ),
            (
                light.field.placeholder.fg,
                light.field.field_disabled.bg,
                "disabled placeholder",
            ),
            (light.field.help.fg, light.field.field.bg, "field help"),
            (light.field.error.fg, light.field.field.bg, "field error"),
            (
                light.field.error.fg,
                light.field.field_error.bg,
                "field error background",
            ),
            (
                light.popup.disabled.fg,
                light.popup.background.bg,
                "popup disabled",
            ),
            (
                light.popup.muted.fg,
                light.popup.background.bg,
                "popup muted",
            ),
            (
                light.popup.section.fg,
                light.popup.background.bg,
                "popup section",
            ),
            (
                light.popup.danger.fg,
                light.popup.background.bg,
                "popup danger",
            ),
            (light.markdown.body.fg, p.background, "markdown body"),
            (light.markdown.headings[0].fg, p.background, "markdown h1"),
            (light.markdown.headings[2].fg, p.background, "markdown h3"),
            (light.markdown.headings[5].fg, p.background, "markdown h6"),
            (light.markdown.quote.fg, p.background, "markdown quote"),
            (light.markdown.link.fg, p.background, "markdown link"),
            (light.markdown.bullet.fg, p.background, "markdown bullet"),
        ] {
            assert!(
                contrast(fg, bg) >= 4.5,
                "light {label} contrast {:.2} is below AA",
                contrast(fg, bg)
            );
        }

        // Rendered disabled button carries the readable Oat/Parchment colors.
        let mut disabled = ButtonState::new();
        disabled.set_enabled(false);
        let mut buf = Buffer::new(12, 1);
        {
            let mut view = buf.view();
            disabled.render(
                &mut view,
                Rect::new(0, 0, 10, 1),
                "Disabled",
                &light.control,
            );
        }
        let cell = buf.cell(0, 0);
        assert_eq!(cell.style.fg, p.muted);
        assert_eq!(cell.style.bg, p.panel_alt);
        assert!(!cell.style.mods.contains(Mods::DIM));
        assert!(contrast(cell.style.fg, cell.style.bg) >= 4.5);

        // Semantic roles: muted Olive success (never bright green), Sky info,
        // Error red and Clay only as a small accent/focus color.
        assert_eq!(p.success, Color::hex(0x788C5D));
        assert_eq!(p.info, Color::hex(0x6A9BCC));
        assert_eq!(p.error, Color::hex(0xBF4D43));
        assert_eq!(p.accent, Color::hex(0xD97757));
        assert_ne!(light.control.normal.bg, p.accent);
        assert_eq!(light.table.selected_cell_style.fg, p.text);
        assert_ne!(light.table.selected_cell_style.fg, p.accent);
        assert_eq!(light.markdown.link.fg, p.text);
        assert_eq!(light.markdown.code.fg, p.text);
        assert_eq!(light.markdown.code.bg, p.panel_alt);
        assert_eq!(light.markdown.headings[0].fg, p.text);
        assert_eq!(light.markdown.headings[3].fg, p.text);

        // Raised card/input/tooltip/popup surfaces are White, page is Ivory.
        assert_eq!(light.palette.background, Color::hex(0xFAF9F5));
        assert_eq!(light.palette.panel, Color::hex(0xFFFFFF));
        assert_eq!(light.palette.popup, Color::hex(0xFFFFFF));
        assert_eq!(light.dialog.background.bg, Color::hex(0xFFFFFF));
        assert_eq!(light.tooltip.background.bg, Color::hex(0xFFFFFF));
        assert_eq!(light.field.field.bg, Color::hex(0xFFFFFF));

        // CodeEditorStyle::light uses only measured Claude colors and keeps all
        // editor/syntax text at WCAG AA on its backgrounds.
        let ed = CodeEditorStyle::light();
        assert_eq!(ed.background.bg, p.background);
        assert_eq!(ed.background.fg, p.text);
        assert_eq!(ed.text.fg, p.text);
        assert_eq!(ed.gutter.bg, p.panel);
        assert_eq!(ed.popup.bg, p.popup);
        assert_eq!(ed.popup_selected.bg, p.primary);
        assert_eq!(ed.popup_selected.fg, p.background);
        assert_eq!(ed.selection.bg, p.selection_row);
        assert_eq!(ed.search_match.bg, p.accent_bg);
        assert_eq!(ed.search_match_current.bg, p.primary);
        assert_eq!(ed.search_match_current.fg, p.background);
        assert_eq!(ed.breakpoint.fg, p.error);

        let editor_styles = [
            ed.background,
            ed.text,
            ed.gutter,
            ed.gutter_text,
            ed.active_line,
            ed.active_gutter,
            ed.current_line_number,
            ed.selection,
            ed.cursor,
            ed.debug_line,
            ed.issue_line,
            ed.breakpoint,
            ed.fold_marker,
            ed.fold_placeholder,
            ed.search_match,
            ed.search_match_current,
            ed.popup,
            ed.popup_selected,
            ed.popup_selected_detail,
            ed.popup_detail,
            ed.signature,
            ed.diagnostic_error,
        ];
        for style in editor_styles {
            for color in [style.fg, style.bg] {
                assert!(
                    color.is_reset() || allowed.contains(&color),
                    "editor light style color {color:?} is outside the Claude color set"
                );
            }
            if !style.bg.is_reset() && !style.fg.is_reset() {
                assert!(contrast(style.fg, style.bg) >= 4.5);
            }
        }
        assert_eq!(ed.popup_selected_detail.fg, p.panel_alt);
        assert_eq!(ed.popup_selected_detail.bg, p.primary);
        assert_ne!(ed.popup_selected_detail.fg, ed.popup_selected.fg);
        assert_ne!(ed.popup_selected_detail.fg, p.muted);
        assert_ne!(ed.popup_selected_detail.fg, p.error);
        for kind in [
            SyntaxKind::Comment,
            SyntaxKind::String,
            SyntaxKind::Number,
            SyntaxKind::Keyword,
            SyntaxKind::Function,
            SyntaxKind::Type,
            SyntaxKind::Variable,
            SyntaxKind::Operator,
            SyntaxKind::Bracket,
            SyntaxKind::Constant,
            SyntaxKind::Attribute,
        ] {
            let style = ed.syntax.style(kind);
            assert!(allowed.contains(&style.fg));
            for bg in [
                p.background,
                p.panel,
                p.panel_alt,
                p.selection_row,
                p.accent_bg,
                p.error_bg,
            ] {
                assert!(
                    contrast(style.fg, bg) >= 4.5,
                    "syntax {kind:?} contrast on {bg:?} too low"
                );
            }
        }
    }

    #[test]
    fn editor_styles_derive_from_theme_palette() {
        use crate::editor::{CodeEditorStyle, SyntaxKind, SyntaxStyles};

        assert_eq!(
            CodeEditorStyle::light(),
            CodeEditorStyle::from_theme(&Theme::light())
        );
        assert_eq!(
            CodeEditorStyle::dark(),
            CodeEditorStyle::from_theme(&Theme::dark())
        );
        assert_eq!(
            SyntaxStyles::light(),
            SyntaxStyles::from_theme(&Theme::light())
        );
        assert_eq!(
            SyntaxStyles::dark(),
            SyntaxStyles::from_theme(&Theme::dark())
        );

        for theme in [Theme::light(), Theme::dark()] {
            let p = theme.palette;
            let ed = CodeEditorStyle::from_theme(&theme);
            assert_eq!(ed, CodeEditorStyle::from_palette(&p));
            assert_eq!(ed.syntax, SyntaxStyles::from_palette(&p));
            assert_eq!(ed.syntax, SyntaxStyles::from_theme(&theme));

            // Every editor color is a token from the active theme palette;
            // nothing is hardcoded outside the selected theme.
            let allowed = palette_colors(&p);
            let editor_styles = [
                ed.background,
                ed.text,
                ed.gutter,
                ed.gutter_text,
                ed.active_line,
                ed.active_gutter,
                ed.current_line_number,
                ed.selection,
                ed.cursor,
                ed.debug_line,
                ed.issue_line,
                ed.breakpoint,
                ed.fold_marker,
                ed.fold_placeholder,
                ed.search_match,
                ed.search_match_current,
                ed.popup,
                ed.popup_selected,
                ed.popup_selected_detail,
                ed.popup_detail,
                ed.signature,
                ed.diagnostic_error,
            ];
            for style in editor_styles {
                for color in [style.fg, style.bg] {
                    assert!(
                        color.is_reset() || allowed.contains(&color),
                        "editor color {color:?} is not a token from palette {p:?}"
                    );
                }
            }
            for kind in [
                SyntaxKind::Comment,
                SyntaxKind::String,
                SyntaxKind::Number,
                SyntaxKind::Keyword,
                SyntaxKind::Function,
                SyntaxKind::Type,
                SyntaxKind::Variable,
                SyntaxKind::Operator,
                SyntaxKind::Bracket,
                SyntaxKind::Constant,
                SyntaxKind::Attribute,
            ] {
                let fg = ed.syntax.style(kind).fg;
                assert!(
                    allowed.contains(&fg),
                    "syntax color {fg:?} is not a token from the theme palette"
                );
            }

            let on_primary = if contrast(p.text, p.primary) >= contrast(p.background, p.primary) {
                p.text
            } else {
                p.background
            };
            assert!(contrast(on_primary, p.primary) >= 4.5);

            // Field-by-field palette mapping for backgrounds, text, surfaces,
            // selections and overlays.
            assert_eq!(ed.background.fg, p.text);
            assert_eq!(ed.background.bg, p.background);
            assert_eq!(ed.text.fg, p.text);
            assert_eq!(ed.gutter.fg, p.muted);
            assert_eq!(ed.gutter.bg, p.panel);
            assert_eq!(ed.gutter_text.fg, p.muted);
            assert_eq!(ed.active_line.bg, p.panel);
            assert_eq!(ed.active_gutter.bg, p.panel_alt);
            assert_eq!(ed.current_line_number.fg, p.strong);
            assert_eq!(ed.selection.bg, p.selection_row);
            assert_eq!(ed.cursor.bg, p.primary);
            assert_eq!(ed.cursor.fg, on_primary);
            assert_eq!(ed.debug_line.bg, p.panel_alt);
            assert_eq!(ed.issue_line.bg, p.error_bg);
            assert_eq!(ed.breakpoint.fg, p.error);
            assert_eq!(ed.fold_marker.fg, p.muted);
            assert_eq!(ed.fold_placeholder.fg, p.muted);
            assert_eq!(ed.fold_placeholder.bg, p.panel);
            assert_eq!(ed.search_match.bg, p.accent_bg);
            assert_eq!(ed.search_match_current.bg, p.primary);
            assert_eq!(ed.search_match_current.fg, on_primary);
            assert_eq!(ed.popup.fg, p.text);
            assert_eq!(ed.popup.bg, p.popup);
            assert_eq!(ed.popup_selected.bg, p.primary);
            assert_eq!(ed.popup_selected.fg, on_primary);
            assert_eq!(ed.popup_selected_detail.fg, p.panel_alt);
            assert_eq!(ed.popup_selected_detail.bg, p.primary);
            assert_ne!(ed.popup_selected_detail.fg, ed.popup_selected.fg);
            assert_eq!(ed.popup_detail.fg, p.muted);
            assert_eq!(ed.signature.fg, p.text);
            assert_eq!(ed.signature.bg, p.popup);
            assert_eq!(ed.diagnostic_error.fg, p.text);
            assert_eq!(ed.diagnostic_error.bg, p.error_bg);

            let syntax_surfaces = [
                p.background,
                p.panel,
                p.panel_alt,
                p.selection_row,
                p.accent_bg,
                p.error_bg,
            ];
            let accent_ink = if syntax_surfaces
                .iter()
                .all(|&bg| contrast(p.accent, bg) >= 4.5)
            {
                p.accent
            } else {
                p.text
            };
            assert_eq!(ed.syntax.comment.fg, accent_ink);
            assert_eq!(ed.syntax.string.fg, accent_ink);
            assert_eq!(ed.syntax.number.fg, p.text);
            assert_eq!(ed.syntax.keyword.fg, accent_ink);
            assert_eq!(ed.syntax.function.fg, p.text);
            assert_eq!(ed.syntax.type_name.fg, accent_ink);
            assert_eq!(ed.syntax.variable.fg, p.text);
            assert_eq!(ed.syntax.operator.fg, p.text);
            assert_eq!(ed.syntax.bracket.fg, p.text);
            assert_eq!(ed.syntax.constant.fg, accent_ink);
            assert_eq!(ed.syntax.attribute.fg, accent_ink);

            // All text-bearing editor styles keep WCAG AA contrast against the
            // palette surfaces they render on, and syntax inks stay readable on
            // page/surface/selection/error-line backgrounds in both presets.
            assert!(contrast(ed.background.fg, ed.background.bg) >= 4.5);
            assert!(contrast(ed.gutter.fg, ed.gutter.bg) >= 4.5);
            assert!(contrast(ed.gutter_text.fg, ed.gutter.bg) >= 4.5);
            assert!(contrast(ed.cursor.fg, ed.cursor.bg) >= 4.5);
            assert!(contrast(ed.popup.fg, ed.popup.bg) >= 4.5);
            assert!(contrast(ed.popup_selected.fg, ed.popup_selected.bg) >= 4.5);
            assert!(contrast(ed.popup_selected_detail.fg, ed.popup_selected_detail.bg) >= 4.5);
            assert!(contrast(ed.popup_detail.fg, ed.popup.bg) >= 4.5);
            assert!(contrast(ed.signature.fg, ed.signature.bg) >= 4.5);
            assert!(contrast(ed.diagnostic_error.fg, ed.diagnostic_error.bg) >= 4.5);
            assert!(contrast(ed.search_match_current.fg, ed.search_match_current.bg) >= 4.5);
            assert!(contrast(ed.current_line_number.fg, p.panel_alt) >= 4.5);
            assert!(contrast(ed.fold_marker.fg, p.panel) >= 4.5);
            assert!(contrast(ed.fold_marker.fg, p.panel_alt) >= 4.5);
            assert!(contrast(ed.fold_placeholder.fg, ed.fold_placeholder.bg) >= 4.5);
            assert!(contrast(ed.breakpoint.fg, p.panel) >= 3.0);
            assert!(contrast(ed.breakpoint.fg, p.panel_alt) >= 3.0);
            for bg in [
                p.background,
                p.panel,
                p.panel_alt,
                p.selection_row,
                p.accent_bg,
                p.error_bg,
            ] {
                assert!(contrast(ed.text.fg, bg) >= 4.5);
                for kind in [
                    SyntaxKind::Comment,
                    SyntaxKind::String,
                    SyntaxKind::Number,
                    SyntaxKind::Keyword,
                    SyntaxKind::Function,
                    SyntaxKind::Type,
                    SyntaxKind::Variable,
                    SyntaxKind::Operator,
                    SyntaxKind::Bracket,
                    SyntaxKind::Constant,
                    SyntaxKind::Attribute,
                ] {
                    let fg = ed.syntax.style(kind).fg;
                    assert!(
                        contrast(fg, bg) >= 4.5,
                        "syntax {kind:?} contrast on {bg:?} is too low"
                    );
                }
            }
        }

        // Primary is Ink in light and cyan in dark; in both cases the
        // contrast helper picks the page background (Ivory/dark) as foreground
        // (light syntax accent Clay falls back to readable Ink).
        let light = CodeEditorStyle::light();
        let dark = CodeEditorStyle::dark();
        assert_eq!(light.cursor.fg, ThemePalette::light().background);
        assert_eq!(dark.cursor.fg, ThemePalette::dark().background);
        assert_eq!(light.popup_selected.fg, ThemePalette::light().background);
        assert_eq!(dark.popup_selected.fg, ThemePalette::dark().background);
        assert_eq!(light.background.bg, Color::hex(0xFAF9F5));
        assert_eq!(dark.background.bg, ThemePalette::dark().background);
        assert_eq!(
            light.syntax.comment.fg,
            ThemePalette::light().text,
            "light Clay accent is not readable as syntax text; Ink fallback is used"
        );
        assert_eq!(dark.syntax.comment.fg, ThemePalette::dark().accent);

        // Custom palette overrides propagate directly to every derived field,
        // proving the editor style is not hardcoded.
        let mut custom = ThemePalette::light();
        custom.background = Color::hex(0xFFFFFF);
        custom.panel = Color::hex(0xFAFAFA);
        custom.panel_alt = Color::hex(0xF0F0F0);
        custom.popup = Color::hex(0xFCFCFC);
        custom.primary = Color::hex(0x223344);
        custom.accent = Color::hex(0x102030);
        custom.muted = Color::hex(0x555555);
        custom.selection_row = Color::hex(0xE8E8E8);
        custom.accent_bg = Color::hex(0xF5E5E0);
        custom.error_bg = Color::hex(0xF5E5E0);
        custom.error = Color::hex(0xAA3333);
        custom.text = Color::hex(0x101010);
        let ed = CodeEditorStyle::from_palette(&custom);
        assert_eq!(ed.background.bg, custom.background);
        assert_eq!(ed.gutter.bg, custom.panel);
        assert_eq!(ed.active_gutter.bg, custom.panel_alt);
        assert_eq!(ed.popup.bg, custom.popup);
        assert_eq!(ed.cursor.bg, custom.primary);
        assert_eq!(ed.popup_selected.bg, custom.primary);
        assert_eq!(ed.popup_selected_detail.fg, custom.panel_alt);
        assert_eq!(ed.popup_selected_detail.bg, custom.primary);
        assert_eq!(ed.selection.bg, custom.selection_row);
        assert_eq!(ed.search_match.bg, custom.accent_bg);
        assert_eq!(ed.diagnostic_error.bg, custom.error_bg);
        assert_eq!(ed.breakpoint.fg, custom.error);
        assert_eq!(ed.gutter_text.fg, custom.muted);
        assert_eq!(ed.syntax.comment.fg, custom.accent);
        assert_eq!(ed.syntax.number.fg, custom.text);
    }
}
