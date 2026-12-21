//! High-contrast light and dark theme presets.
//!
//! [`Theme`] bundles matching [`ControlStyle`], [`TableStyle`],
//! [`DialogStyle`], [`TooltipStyle`], [`FieldStyle`] and [`PopupStyle`]
//! presets so applications can style the framework primitives without
//! redefining every color. Applications remain free to start from a preset
//! and override individual fields.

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
use crate::widgets::ControlStyle;

/// Coherent light/dark visual theme preset.
///
/// [`Theme::dark`] is a high-contrast deep-blue palette, while
/// [`Theme::light`] is a high-contrast pale/blue palette. Tooltip text is
/// always normal weight in both presets; pass a custom `TooltipStyle` when a
/// different font modifier is desired.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Buttons, checkboxes, switches, radios, sliders, progress and tabs.
    pub control: ControlStyle,
    /// Virtualized table headers, selection and scrollbars.
    pub table: TableStyle,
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

impl Theme {
    /// High-contrast dark theme preset.
    pub const fn dark() -> Self {
        let danger = Style::new()
            .fg(Color::rgb(255, 225, 225))
            .bg(Color::rgb(120, 36, 48))
            .bold();
        Self {
            control: ControlStyle {
                normal: Style::new()
                    .fg(Color::rgb(238, 243, 250))
                    .bg(Color::rgb(30, 48, 72))
                    .bold(),
                hover: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(45, 85, 125))
                    .bold(),
                active: Style::new()
                    .fg(Color::rgb(10, 18, 30))
                    .bg(Color::rgb(255, 198, 86))
                    .bold(),
                focused: Style::new()
                    .fg(Color::rgb(10, 18, 30))
                    .bg(Color::rgb(96, 202, 255))
                    .bold()
                    .underline(),
                disabled: Style::new()
                    .fg(Color::rgb(100, 115, 140))
                    .bg(Color::rgb(22, 32, 48))
                    .dim(),
            },
            table: TableStyle {
                header_style: Style::new()
                    .fg(Color::rgb(245, 248, 252))
                    .bg(Color::rgb(24, 56, 92))
                    .bold(),
                header_sort_style: Style::new()
                    .fg(Color::rgb(18, 28, 42))
                    .bg(Color::rgb(255, 200, 86))
                    .bold(),
                row_style: Style::new()
                    .fg(Color::rgb(226, 234, 246))
                    .bg(Color::rgb(12, 20, 33)),
                row_alt_style: Style::new()
                    .fg(Color::rgb(226, 234, 246))
                    .bg(Color::rgb(17, 28, 45)),
                selected_row_style: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(34, 78, 128)),
                selected_cell_style: Style::new()
                    .fg(Color::rgb(255, 214, 110))
                    .bg(Color::rgb(34, 78, 128))
                    .bold()
                    .underline(),
                scrollbar_track_style: Style::new()
                    .fg(Color::rgb(76, 96, 122))
                    .bg(Color::rgb(12, 22, 34)),
                scrollbar_thumb_style: Style::new()
                    .fg(Color::rgb(112, 190, 255))
                    .bg(Color::rgb(12, 22, 34))
                    .bold(),
            },
            dialog: DialogStyle {
                background: Style::new()
                    .fg(Color::rgb(236, 242, 250))
                    .bg(Color::rgb(16, 26, 42)),
                border: Line::medium(Color::rgb(255, 200, 86)),
                title: Style::new().fg(Color::rgb(255, 205, 96)).bold(),
                message: Style::new().fg(Color::rgb(232, 240, 250)),
                buttons: ControlStyle {
                    normal: Style::new()
                        .fg(Color::rgb(245, 249, 255))
                        .bg(Color::rgb(30, 62, 98))
                        .bold(),
                    hover: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(46, 92, 140))
                        .bold(),
                    active: Style::new()
                        .fg(Color::rgb(10, 18, 30))
                        .bg(Color::rgb(96, 202, 255))
                        .bold(),
                    focused: Style::new()
                        .fg(Color::rgb(10, 18, 30))
                        .bg(Color::rgb(255, 200, 86))
                        .bold()
                        .underline(),
                    disabled: Style::new()
                        .fg(Color::rgb(100, 115, 140))
                        .bg(Color::rgb(22, 32, 48))
                        .dim(),
                },
                danger: ControlStyle {
                    normal: danger,
                    hover: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(165, 48, 62))
                        .bold(),
                    active: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(215, 68, 82))
                        .bold(),
                    focused: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(150, 42, 56))
                        .bold()
                        .underline(),
                    disabled: Style::new()
                        .fg(Color::rgb(150, 110, 115))
                        .bg(Color::rgb(42, 30, 34))
                        .dim(),
                },
            },
            tooltip: TooltipStyle {
                background: Style::new()
                    .fg(Color::rgb(240, 244, 250))
                    .bg(Color::rgb(20, 32, 50)),
                text: Style::new().fg(Color::rgb(240, 244, 250)),
                border: Line::thin(Color::rgb(255, 200, 86)),
            },
            field: FieldStyle {
                label: Style::new().fg(Color::rgb(185, 202, 224)),
                label_focused: Style::new().fg(Color::rgb(255, 205, 96)).bold(),
                label_disabled: Style::new().fg(Color::rgb(110, 125, 150)),
                text: Style::new().fg(Color::rgb(242, 246, 252)),
                text_disabled: Style::new().fg(Color::rgb(110, 125, 150)),
                text_error: Style::new().fg(Color::rgb(255, 110, 110)).bold(),
                placeholder: Style::new().fg(Color::rgb(120, 138, 165)),
                selection: Style::new()
                    .fg(Color::rgb(10, 18, 30))
                    .bg(Color::rgb(255, 200, 86))
                    .bold(),
                cursor: Style::new()
                    .fg(Color::rgb(10, 18, 30))
                    .bg(Color::rgb(96, 202, 255))
                    .bold(),
                field: Style::new().bg(Color::rgb(10, 18, 30)),
                field_focused: Style::new().bg(Color::rgb(26, 48, 74)),
                field_error: Style::new().bg(Color::rgb(60, 22, 28)),
                field_disabled: Style::new().bg(Color::rgb(20, 28, 42)),
                help: Style::new().fg(Color::rgb(130, 148, 175)),
                error: Style::new().fg(Color::rgb(255, 110, 110)).bold(),
            },
            popup: PopupStyle {
                background: Style::new()
                    .fg(Color::rgb(238, 243, 250))
                    .bg(Color::rgb(16, 26, 42)),
                border: Line::medium(Color::rgb(96, 202, 255)),
                text: Style::new().fg(Color::rgb(238, 243, 250)),
                hover: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(34, 76, 120))
                    .bold(),
                selected: Style::new()
                    .fg(Color::rgb(10, 18, 30))
                    .bg(Color::rgb(255, 200, 86))
                    .bold(),
                disabled: Style::new().fg(Color::rgb(110, 125, 150)).dim(),
                muted: Style::new().fg(Color::rgb(150, 166, 190)),
                danger: Style::new().fg(Color::rgb(255, 110, 110)).bold(),
            },
            backdrop: Backdrop::Opaque(Style::new().bg(Color::rgb(5, 9, 16))),
            markdown: MarkdownStyle {
                body: Style::new().fg(Color::rgb(232, 240, 250)),
                headings: [
                    Style::new().fg(Color::rgb(255, 200, 86)).bold().underline(),
                    Style::new().fg(Color::rgb(96, 202, 255)).bold().underline(),
                    Style::new().fg(Color::rgb(96, 202, 255)).bold(),
                    Style::new().fg(Color::rgb(255, 200, 86)).bold(),
                    Style::new().fg(Color::rgb(255, 255, 255)).bold(),
                    Style::new().fg(Color::rgb(150, 166, 190)).bold(),
                ],
                strong: Style::new().bold(),
                emphasis: Style::new().italic(),
                code: Style::new()
                    .fg(Color::rgb(255, 200, 86))
                    .bg(Color::rgb(24, 34, 48)),
                code_block: Style::new()
                    .fg(Color::rgb(220, 228, 238))
                    .bg(Color::rgb(16, 24, 36)),
                quote: Style::new().fg(Color::rgb(150, 166, 190)).italic(),
                link: Style::new().fg(Color::rgb(96, 202, 255)).underline(),
                bullet: Style::new().fg(Color::rgb(255, 200, 86)).bold(),
                rule: Line::thin(Color::rgb(90, 110, 135)),
            },
        }
    }

    /// High-contrast light theme preset.
    pub const fn light() -> Self {
        let danger = Style::new()
            .fg(Color::rgb(255, 244, 244))
            .bg(Color::rgb(176, 42, 54))
            .bold();
        Self {
            control: ControlStyle {
                normal: Style::new()
                    .fg(Color::rgb(15, 25, 40))
                    .bg(Color::rgb(224, 232, 244))
                    .bold(),
                hover: Style::new()
                    .fg(Color::rgb(5, 15, 30))
                    .bg(Color::rgb(184, 210, 240))
                    .bold(),
                active: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(25, 90, 165))
                    .bold(),
                focused: Style::new()
                    .fg(Color::rgb(10, 20, 35))
                    .bg(Color::rgb(150, 205, 250))
                    .bold()
                    .underline(),
                disabled: Style::new()
                    .fg(Color::rgb(115, 125, 140))
                    .bg(Color::rgb(236, 240, 246))
                    .dim(),
            },
            table: TableStyle {
                header_style: Style::new()
                    .fg(Color::rgb(5, 20, 40))
                    .bg(Color::rgb(190, 212, 238))
                    .bold(),
                header_sort_style: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(22, 92, 168))
                    .bold(),
                row_style: Style::new()
                    .fg(Color::rgb(15, 25, 40))
                    .bg(Color::rgb(248, 250, 253)),
                row_alt_style: Style::new()
                    .fg(Color::rgb(15, 25, 40))
                    .bg(Color::rgb(232, 239, 248)),
                selected_row_style: Style::new()
                    .fg(Color::rgb(10, 30, 60))
                    .bg(Color::rgb(196, 222, 250)),
                selected_cell_style: Style::new()
                    .fg(Color::rgb(10, 30, 60))
                    .bg(Color::rgb(160, 205, 248))
                    .bold()
                    .underline(),
                scrollbar_track_style: Style::new()
                    .fg(Color::rgb(130, 145, 165))
                    .bg(Color::rgb(224, 232, 244)),
                scrollbar_thumb_style: Style::new()
                    .fg(Color::rgb(35, 100, 175))
                    .bg(Color::rgb(224, 232, 244))
                    .bold(),
            },
            dialog: DialogStyle {
                background: Style::new()
                    .fg(Color::rgb(15, 25, 40))
                    .bg(Color::rgb(245, 248, 252)),
                border: Line::medium(Color::rgb(20, 86, 150)),
                title: Style::new().fg(Color::rgb(10, 62, 118)).bold(),
                message: Style::new().fg(Color::rgb(15, 25, 40)),
                buttons: ControlStyle {
                    normal: Style::new()
                        .fg(Color::rgb(10, 25, 45))
                        .bg(Color::rgb(218, 228, 240))
                        .bold(),
                    hover: Style::new()
                        .fg(Color::rgb(5, 15, 30))
                        .bg(Color::rgb(185, 212, 240))
                        .bold(),
                    active: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(20, 90, 165))
                        .bold(),
                    focused: Style::new()
                        .fg(Color::rgb(10, 25, 45))
                        .bg(Color::rgb(165, 210, 250))
                        .bold()
                        .underline(),
                    disabled: Style::new()
                        .fg(Color::rgb(120, 130, 145))
                        .bg(Color::rgb(235, 239, 245))
                        .dim(),
                },
                danger: ControlStyle {
                    normal: danger,
                    hover: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(200, 48, 60))
                        .bold(),
                    active: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(130, 20, 32))
                        .bold(),
                    focused: Style::new()
                        .fg(Color::rgb(255, 255, 255))
                        .bg(Color::rgb(180, 42, 56))
                        .bold()
                        .underline(),
                    disabled: Style::new()
                        .fg(Color::rgb(150, 120, 125))
                        .bg(Color::rgb(240, 230, 232))
                        .dim(),
                },
            },
            tooltip: TooltipStyle {
                background: Style::new()
                    .fg(Color::rgb(15, 25, 40))
                    .bg(Color::rgb(248, 250, 252)),
                text: Style::new().fg(Color::rgb(15, 25, 40)),
                border: Line::thin(Color::rgb(30, 90, 155)),
            },
            field: FieldStyle {
                label: Style::new().fg(Color::rgb(45, 65, 90)),
                label_focused: Style::new().fg(Color::rgb(12, 78, 145)).bold(),
                label_disabled: Style::new().fg(Color::rgb(125, 135, 150)),
                text: Style::new().fg(Color::rgb(10, 20, 35)),
                text_disabled: Style::new().fg(Color::rgb(120, 130, 145)),
                text_error: Style::new().fg(Color::rgb(180, 25, 35)).bold(),
                placeholder: Style::new().fg(Color::rgb(120, 135, 155)),
                selection: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(25, 95, 170))
                    .bold(),
                cursor: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(25, 95, 170))
                    .bold(),
                field: Style::new().bg(Color::rgb(255, 255, 255)),
                field_focused: Style::new().bg(Color::rgb(232, 242, 255)),
                field_error: Style::new().bg(Color::rgb(255, 232, 234)),
                field_disabled: Style::new().bg(Color::rgb(236, 240, 245)),
                help: Style::new().fg(Color::rgb(85, 100, 120)),
                error: Style::new().fg(Color::rgb(180, 25, 35)).bold(),
            },
            popup: PopupStyle {
                background: Style::new()
                    .fg(Color::rgb(15, 25, 40))
                    .bg(Color::rgb(250, 252, 255)),
                border: Line::medium(Color::rgb(20, 86, 150)),
                text: Style::new().fg(Color::rgb(15, 25, 40)),
                hover: Style::new()
                    .fg(Color::rgb(5, 15, 30))
                    .bg(Color::rgb(205, 225, 248))
                    .bold(),
                selected: Style::new()
                    .fg(Color::rgb(255, 255, 255))
                    .bg(Color::rgb(25, 95, 170))
                    .bold(),
                disabled: Style::new().fg(Color::rgb(130, 140, 155)).dim(),
                muted: Style::new().fg(Color::rgb(85, 100, 120)),
                danger: Style::new().fg(Color::rgb(180, 25, 35)).bold(),
            },
            backdrop: Backdrop::Opaque(Style::new().bg(Color::rgb(236, 242, 250))),
            markdown: MarkdownStyle {
                body: Style::new().fg(Color::rgb(15, 25, 40)),
                headings: [
                    Style::new().fg(Color::rgb(10, 62, 118)).bold().underline(),
                    Style::new().fg(Color::rgb(20, 86, 150)).bold().underline(),
                    Style::new().fg(Color::rgb(20, 86, 150)).bold(),
                    Style::new().fg(Color::rgb(120, 70, 0)).bold(),
                    Style::new().fg(Color::rgb(15, 25, 40)).bold(),
                    Style::new().fg(Color::rgb(85, 100, 120)).bold(),
                ],
                strong: Style::new().bold(),
                emphasis: Style::new().italic(),
                code: Style::new()
                    .fg(Color::rgb(120, 40, 0))
                    .bg(Color::rgb(236, 240, 246)),
                code_block: Style::new()
                    .fg(Color::rgb(20, 30, 45))
                    .bg(Color::rgb(232, 238, 246)),
                quote: Style::new().fg(Color::rgb(85, 100, 120)).italic(),
                link: Style::new().fg(Color::rgb(20, 90, 170)).underline(),
                bullet: Style::new().fg(Color::rgb(20, 86, 150)).bold(),
                rule: Line::thin(Color::rgb(130, 145, 165)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Mods;

    #[test]
    fn theme_presets_are_distinct_and_tooltips_normal_weight() {
        let dark = Theme::dark();
        let light = Theme::light();
        assert_eq!(Theme::default(), dark);
        assert_ne!(dark.control.normal, light.control.normal);
        assert_ne!(dark.table.header_style, light.table.header_style);
        assert_ne!(dark.table.row_style, dark.table.row_alt_style);
        assert_ne!(light.table.row_style, light.table.row_alt_style);
        assert_ne!(dark.table.row_style, light.table.row_style);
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
    }
}
