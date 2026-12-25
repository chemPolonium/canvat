//! Lightweight rich text / Markdown formatting and rendering.
//!
//! [`MarkdownDocument`] parses a practical subset of Markdown (ATX headings,
//! paragraphs, bold/italic, inline code, fenced code blocks, blockquotes,
//! bullet/ordered lists, horizontal rules and `[label](destination)` links)
//! using existing [`crate::text`] wrapping rules (CJK/Latin line breaking,
//! whitespace handling, combining clusters). [`MarkdownStyle`] controls the
//! visual format of headings, links, code and other elements;
//! [`Theme`](crate::Theme) ships matching dark, Orange and Roxy presets.
//!
//! Links are rendered with [`MarkdownStyle::link`] and reported as clickable
//! [`LinkRegion`] rectangles in [`MarkdownLayout::links`] (with
//! [`MarkdownLayout::link_at`] hit testing); opening or copying the destination
//! stays an application concern.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, MarkdownStyle, Rect, render_markdown};
//!
//! let mut buf = Buffer::new(40, 6);
//! let mut view = buf.view();
//! let layout = render_markdown(
//!     &mut view,
//!     Rect::new(0, 0, 40, 6),
//!     "# Title\n\nSome **bold** and [a link](https://example.com).",
//!     &MarkdownStyle::default(),
//! );
//! assert_eq!(buf.cell(0, 0).ch, 'T');
//! assert_eq!(layout.links[0].destination, "https://example.com");
//! ```

use crate::buffer::{View, char_width, text_width};
use crate::color::Color;
use crate::lines::Line;
use crate::rect::Rect;
use crate::style::Style;
use crate::text::{WhitespaceMode, WrapOptions, wrap_text_with};

/// Semantic text format tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct InlineFlags {
    bold: bool,
    italic: bool,
    code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InlineRun {
    text: String,
    flags: InlineFlags,
    link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Block {
    Heading {
        level: u8,
        runs: Vec<InlineRun>,
    },
    Paragraph(Vec<InlineRun>),
    Quote(Vec<InlineRun>),
    ListItem {
        indent: u8,
        marker: String,
        runs: Vec<InlineRun>,
    },
    Code(Vec<String>),
    Rule,
}

/// Visual styles for [`MarkdownDocument::render`].
///
/// `headings[0..6]` style `#` through `######`. Inline styles are layered over
/// the base style (colors from the inline style override when not
/// `Color::Reset`, modifiers are unioned), and [`MarkdownStyle::rule`] draws
/// horizontal rules on cell boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkdownStyle {
    /// Normal body text.
    pub body: Style,
    /// Heading levels 1–6 (`#` through `######`).
    pub headings: [Style; 6],
    /// Strong/bold inline text.
    pub strong: Style,
    /// Emphasized/italic inline text.
    pub emphasis: Style,
    /// Inline code spans.
    pub code: Style,
    /// Fenced code block background/text.
    pub code_block: Style,
    /// Blockquote prefix and text.
    pub quote: Style,
    /// Hyperlink text (`[label](url)`).
    pub link: Style,
    /// List bullet/marker style.
    pub bullet: Style,
    /// Horizontal rule boundary line.
    pub rule: Line,
}

impl Default for MarkdownStyle {
    fn default() -> Self {
        Self::from_colors(
            Color::Reset,
            Color::rgb(255, 200, 86),
            Color::rgb(96, 202, 255),
            Color::rgb(255, 200, 86),
            Color::rgb(24, 34, 48),
            Color::rgb(220, 228, 238),
            Color::rgb(16, 24, 36),
            Color::rgb(150, 166, 190),
            Color::rgb(96, 202, 255),
            Color::rgb(90, 110, 135),
        )
    }
}

impl MarkdownStyle {
    #[allow(clippy::too_many_arguments)]
    const fn from_colors(
        body: Color,
        heading1: Color,
        heading2: Color,
        accent: Color,
        code_bg: Color,
        code_fg: Color,
        code_block_bg: Color,
        quote: Color,
        link: Color,
        rule: Color,
    ) -> Self {
        Self {
            body: Style::new().fg(body),
            headings: [
                Style::new().fg(heading1).bold().underline(),
                Style::new().fg(heading2).bold().underline(),
                Style::new().fg(heading2).bold(),
                Style::new().fg(heading1).bold(),
                Style::new().fg(body).bold(),
                Style::new().fg(quote).bold(),
            ],
            strong: Style::new().bold(),
            emphasis: Style::new().italic(),
            code: Style::new().fg(accent).bg(code_bg),
            code_block: Style::new().fg(code_fg).bg(code_block_bg),
            quote: Style::new().fg(quote).italic(),
            link: Style::new().fg(link).underline(),
            bullet: Style::new().fg(heading1).bold(),
            rule: Line::thin(rule),
        }
    }
}

/// One clickable hyperlink segment reported by [`MarkdownDocument::render`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRegion {
    /// Screen rectangle of this rendered link segment (one row high, clipped
    /// to the render area).
    pub rect: Rect,
    /// Link destination from `[label](destination)`.
    pub destination: String,
}

/// Result of laying out/rendering a [`MarkdownDocument`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownLayout {
    /// Total content height in rows (including rows clipped outside the render
    /// rect), useful for scrolling.
    pub height: u16,
    /// Visible hyperlink hit regions in painting order.
    pub links: Vec<LinkRegion>,
}

impl MarkdownLayout {
    /// Destination of a hyperlink under `(x, y)` in screen cells, if any.
    pub fn link_at(&self, x: u16, y: u16) -> Option<&str> {
        self.links
            .iter()
            .find(|link| link.rect.contains(x, y))
            .map(|link| link.destination.as_str())
    }
}

/// Parsed Markdown document that can be measured and rendered many times.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
struct TextSpanLayout {
    text: String,
    style: Style,
    link: Option<String>,
}

#[derive(Clone, Debug)]
struct LaidLine {
    x: u16,
    spans: Vec<TextSpanLayout>,
    rule: Option<Line>,
    background: Option<Style>,
}

impl MarkdownDocument {
    /// Parse a Markdown string into a document.
    pub fn parse(source: &str) -> Self {
        let lines: Vec<&str> = source
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let mut blocks = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            if line.trim().is_empty() {
                i += 1;
                continue;
            }
            if let Some(ch) = fence_open(line) {
                i += 1;
                let mut code = Vec::new();
                while i < lines.len() {
                    if fence_close(lines[i], ch) {
                        i += 1;
                        break;
                    }
                    code.push(lines[i].to_string());
                    i += 1;
                }
                blocks.push(Block::Code(code));
                continue;
            }
            if let Some((level, content)) = parse_heading(line) {
                blocks.push(Block::Heading {
                    level,
                    runs: parse_inline(content),
                });
                i += 1;
                continue;
            }
            if is_horizontal_rule(line) {
                blocks.push(Block::Rule);
                i += 1;
                continue;
            }
            if quote_content(line).is_some() {
                let mut parts = Vec::new();
                while i < lines.len() {
                    let Some(part) = quote_content(lines[i]) else {
                        break;
                    };
                    parts.push(part);
                    i += 1;
                }
                blocks.push(Block::Quote(parse_inline(&join_soft_lines(&parts))));
                continue;
            }
            if let Some((indent, marker, content)) = parse_list_item(line) {
                blocks.push(Block::ListItem {
                    indent,
                    marker,
                    runs: parse_inline(content),
                });
                i += 1;
                continue;
            }
            let mut parts = Vec::new();
            while i < lines.len() {
                let next = lines[i];
                if next.trim().is_empty() || starts_new_block(next) {
                    break;
                }
                parts.push(next);
                i += 1;
            }
            if parts.is_empty() {
                // Defensive fallback for an unrecognized block marker.
                parts.push(line);
                i += 1;
            }
            blocks.push(Block::Paragraph(parse_inline(&join_soft_lines(&parts))));
        }
        Self { blocks }
    }

    /// Create a document from Markdown source.
    pub fn new(source: &str) -> Self {
        Self::parse(source)
    }

    /// Number of parsed top-level blocks.
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Total rendered height in rows for `width` and `style`.
    pub fn height(&self, width: u16, style: &MarkdownStyle) -> u16 {
        let lines = self.layout_lines(width.max(1), style);
        lines.len().min(u16::MAX as usize) as u16
    }

    fn layout_lines(&self, width: u16, style: &MarkdownStyle) -> Vec<LaidLine> {
        let width = width.max(1);
        let mut out = Vec::new();
        let body = style.body;
        for (idx, block) in self.blocks.iter().enumerate() {
            let before = out.len();
            match block {
                Block::Heading { level, runs } => {
                    let base = apply_style(
                        body,
                        style.headings[(*level as usize).saturating_sub(1).min(5)],
                    );
                    let wrapped = wrap_runs(runs, base, width, style, WrapOptions::new());
                    for spans in wrapped {
                        out.push(LaidLine {
                            x: 0,
                            spans,
                            rule: None,
                            background: None,
                        });
                    }
                }
                Block::Paragraph(runs) => {
                    let wrapped = wrap_runs(runs, body, width, style, WrapOptions::new());
                    for spans in wrapped {
                        out.push(LaidLine {
                            x: 0,
                            spans,
                            rule: None,
                            background: None,
                        });
                    }
                }
                Block::Quote(runs) => {
                    let base = apply_style(body, style.quote);
                    let content_w = width.saturating_sub(2).max(1);
                    let wrapped = wrap_runs(runs, base, content_w, style, WrapOptions::new());
                    for spans in wrapped {
                        let mut line = vec![TextSpanLayout {
                            text: "│ ".into(),
                            style: base,
                            link: None,
                        }];
                        line.extend(spans);
                        out.push(LaidLine {
                            x: 0,
                            spans: line,
                            rule: None,
                            background: None,
                        });
                    }
                }
                Block::ListItem {
                    indent,
                    marker,
                    runs,
                } => {
                    let indent_cells = (*indent as u16).saturating_mul(2);
                    let marker_w = text_width(marker).saturating_add(1);
                    let content_w = width
                        .saturating_sub(indent_cells.saturating_add(marker_w))
                        .max(1);
                    let wrapped = wrap_runs(runs, body, content_w, style, WrapOptions::new());
                    let mut first = true;
                    for spans in wrapped {
                        if first {
                            let mut line = vec![
                                TextSpanLayout {
                                    text: marker.clone(),
                                    style: style.bullet,
                                    link: None,
                                },
                                TextSpanLayout {
                                    text: " ".into(),
                                    style: body,
                                    link: None,
                                },
                            ];
                            line.extend(spans);
                            out.push(LaidLine {
                                x: indent_cells,
                                spans: line,
                                rule: None,
                                background: None,
                            });
                            first = false;
                        } else {
                            out.push(LaidLine {
                                x: indent_cells.saturating_add(marker_w),
                                spans,
                                rule: None,
                                background: None,
                            });
                        }
                    }
                }
                Block::Code(lines) => {
                    let code_style = apply_style(body, style.code_block);
                    let content_x = 2u16.min(width.saturating_sub(1));
                    let content_w = width.saturating_sub(content_x).max(1);
                    for raw in lines {
                        if raw.is_empty() {
                            out.push(LaidLine {
                                x: content_x,
                                spans: Vec::new(),
                                rule: None,
                                background: Some(code_style),
                            });
                            continue;
                        }
                        let spans =
                            plain_spans(raw, code_style, content_w, WhitespaceMode::Preserve);
                        for line_spans in spans {
                            out.push(LaidLine {
                                x: content_x,
                                spans: line_spans,
                                rule: None,
                                background: Some(code_style),
                            });
                        }
                    }
                }
                Block::Rule => {
                    out.push(LaidLine {
                        x: 0,
                        spans: Vec::new(),
                        rule: Some(style.rule),
                        background: None,
                    });
                }
            }
            if out.len() == before {
                out.push(LaidLine {
                    x: 0,
                    spans: Vec::new(),
                    rule: None,
                    background: None,
                });
            }
            if idx + 1 < self.blocks.len() {
                let next = &self.blocks[idx + 1];
                let compact_list = matches!(block, Block::ListItem { .. })
                    && matches!(next, Block::ListItem { .. });
                if !compact_list {
                    out.push(LaidLine {
                        x: 0,
                        spans: Vec::new(),
                        rule: None,
                        background: None,
                    });
                }
            }
        }
        out
    }

    /// Render the document into `rect` and return layout/link hit regions.
    pub fn render(&self, view: &mut View<'_>, rect: Rect, style: &MarkdownStyle) -> MarkdownLayout {
        if rect.is_empty() {
            return MarkdownLayout::default();
        }
        let lines = self.layout_lines(rect.w, style);
        let height = lines.len().min(u16::MAX as usize) as u16;
        let mut links = Vec::new();
        let mut area = view.region(rect);
        for (idx, line) in lines.iter().enumerate() {
            let y = idx.min(u16::MAX as usize) as u16;
            if y >= area.height() {
                break;
            }
            if let Some(bg) = line.background {
                area.fill_char(Rect::new(0, y, area.width(), 1), ' ', bg);
            }
            if let Some(rule) = line.rule {
                area.hline(0, y, area.width(), rule);
                continue;
            }
            let mut x = line.x;
            for span in &line.spans {
                if x >= area.width() {
                    break;
                }
                let width = text_width(&span.text);
                let remaining = area.width().saturating_sub(x);
                area.print_clipped(x, y, remaining, &span.text, span.style);
                if let Some(destination) = &span.link {
                    let visible = width.min(remaining);
                    if visible > 0 {
                        links.push(LinkRegion {
                            rect: Rect::new(
                                rect.x.saturating_add(x),
                                rect.y.saturating_add(y),
                                visible,
                                1,
                            ),
                            destination: destination.clone(),
                        });
                    }
                }
                x = x.saturating_add(width);
            }
        }
        MarkdownLayout { height, links }
    }
}

/// Convenience: parse `source` and render it into `rect`.
pub fn render_markdown(
    view: &mut View<'_>,
    rect: Rect,
    source: &str,
    style: &MarkdownStyle,
) -> MarkdownLayout {
    MarkdownDocument::parse(source).render(view, rect, style)
}

fn apply_style(base: Style, layer: Style) -> Style {
    Style {
        fg: if layer.fg == Color::Reset {
            base.fg
        } else {
            layer.fg
        },
        bg: if layer.bg == Color::Reset {
            base.bg
        } else {
            layer.bg
        },
        mods: base.mods.union(layer.mods),
    }
}

fn resolve_inline_style(
    base: Style,
    flags: InlineFlags,
    link: bool,
    style: &MarkdownStyle,
) -> Style {
    let mut out = base;
    if flags.bold {
        out = apply_style(out, style.strong);
    }
    if flags.italic {
        out = apply_style(out, style.emphasis);
    }
    if flags.code {
        out = apply_style(out, style.code);
    }
    if link {
        out = apply_style(out, style.link);
    }
    out
}

struct PlainGlyph {
    ch: char,
    style: Style,
    link: Option<usize>,
}

fn wrap_runs(
    runs: &[InlineRun],
    base: Style,
    width: u16,
    style: &MarkdownStyle,
    options: WrapOptions<'_>,
) -> Vec<Vec<TextSpanLayout>> {
    let width = width.max(1);
    let mut glyphs = Vec::new();
    let mut destinations: Vec<String> = Vec::new();
    let mut plain = String::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let link_idx = run.link.as_ref().map(|dest| {
            if let Some(i) = destinations.iter().position(|d| d == dest) {
                i
            } else {
                destinations.push(dest.clone());
                destinations.len() - 1
            }
        });
        let resolved = resolve_inline_style(base, run.flags, link_idx.is_some(), style);
        for ch in run.text.chars() {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            if ch == '\t' {
                for _ in 0..4 {
                    glyphs.push(PlainGlyph {
                        ch: ' ',
                        style: resolved,
                        link: link_idx,
                    });
                    plain.push(' ');
                }
            } else {
                glyphs.push(PlainGlyph {
                    ch,
                    style: resolved,
                    link: link_idx,
                });
                plain.push(ch);
            }
        }
    }
    if glyphs.is_empty() {
        return Vec::new();
    }
    let wrapped = wrap_text_with(&plain, width, options);
    let mut cursor = 0usize;
    let mut out = Vec::with_capacity(wrapped.len());
    for line in wrapped {
        let mut spans: Vec<TextSpanLayout> = Vec::new();
        for ch in line.chars() {
            let mut found = None;
            let mut p = cursor;
            while p < glyphs.len() {
                if glyphs[p].ch == ch {
                    found = Some(p);
                    break;
                }
                p += 1;
            }
            let Some(pos) = found else {
                break;
            };
            cursor = pos + 1;
            let glyph = &glyphs[pos];
            let link = glyph.link.map(|i| destinations[i].clone());
            if let Some(last) = spans.last_mut()
                && last.style == glyph.style
                && last.link == link
            {
                last.text.push(glyph.ch);
            } else {
                spans.push(TextSpanLayout {
                    text: glyph.ch.to_string(),
                    style: glyph.style,
                    link,
                });
            }
        }
        out.push(spans);
    }
    out
}

fn plain_spans(
    text: &str,
    style: Style,
    width: u16,
    whitespace: WhitespaceMode,
) -> Vec<Vec<TextSpanLayout>> {
    let opts = WrapOptions::new().whitespace(whitespace);
    let lines = wrap_text_with(text, width.max(1), opts);
    lines
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                Vec::new()
            } else {
                vec![TextSpanLayout {
                    text: line,
                    style,
                    link: None,
                }]
            }
        })
        .collect()
}

fn join_soft_lines(lines: &[&str]) -> String {
    let mut out = String::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            let prev = out.chars().last().unwrap();
            let next = trimmed.chars().next().unwrap();
            if char_width(prev) != 2 && char_width(next) != 2 {
                out.push(' ');
            }
        }
        out.push_str(trimmed);
    }
    out
}

fn fence_open(line: &str) -> Option<char> {
    let trimmed = line.trim_start();
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    (count >= 3).then_some(ch)
}

fn fence_close(line: &str, ch: char) -> bool {
    let trimmed = line.trim_start();
    trimmed.chars().take_while(|&c| c == ch).count() >= 3
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start();
    let level = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let mut content = rest.trim();
    let without = content.trim_end_matches('#');
    if without.len() != content.len() && (without.is_empty() || without.ends_with(' ')) {
        content = without.trim_end();
    }
    Some((level as u8, content))
}

fn is_horizontal_rule(line: &str) -> bool {
    let compact: Vec<char> = line.chars().filter(|c| *c != ' ').collect();
    if compact.len() < 3 {
        return false;
    }
    let first = compact[0];
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    compact.iter().all(|&c| c == first)
}

fn quote_content(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

fn parse_list_item(line: &str) -> Option<(u8, String, &str)> {
    let mut visual = 0usize;
    let mut bytes = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => {
                visual += 1;
                bytes += 1;
            }
            '\t' => {
                visual += 4;
                bytes += 1;
            }
            _ => break,
        }
    }
    let rest = &line[bytes..];
    let indent = (visual / 2).min(16) as u8;
    for prefix in ["- ", "* ", "+ "] {
        if let Some(content) = rest.strip_prefix(prefix) {
            return Some((indent, "•".into(), content.trim_start()));
        }
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let after = &rest[digits..];
    for punct in [". ", ") "] {
        if let Some(content) = after.strip_prefix(punct) {
            return Some((
                indent,
                format!("{}.", &rest[..digits]),
                content.trim_start(),
            ));
        }
    }
    None
}

fn starts_new_block(line: &str) -> bool {
    fence_open(line).is_some()
        || parse_heading(line).is_some()
        || is_horizontal_rule(line)
        || quote_content(line).is_some()
        || parse_list_item(line).is_some()
}

fn parse_inline(text: &str) -> Vec<InlineRun> {
    let mut out = Vec::new();
    parse_inline_into(text, InlineFlags::default(), None, &mut out);
    out
}

fn parse_inline_into(text: &str, flags: InlineFlags, link: Option<&str>, out: &mut Vec<InlineRun>) {
    let mut literal = String::new();
    let mut i = 0usize;
    while i < text.len() {
        let rest = &text[i..];
        let ch = rest.chars().next().unwrap();
        if ch == '\\' {
            let mut it = rest.chars();
            it.next();
            if let Some(next) = it.next()
                && (next.is_ascii_punctuation())
            {
                literal.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
            literal.push('\\');
            i += 1;
            continue;
        }
        if ch == '`'
            && let Some(end) = text[i + 1..].find('`')
        {
            flush_literal(&mut literal, flags, link, out);
            let content = &text[i + 1..i + 1 + end];
            let mut code_flags = flags;
            code_flags.code = true;
            push_run(out, content, code_flags, link);
            i += end + 2;
            continue;
        }
        if ch == '['
            && let Some((label, destination, consumed)) = parse_link_at(rest)
        {
            flush_literal(&mut literal, flags, link, out);
            parse_inline_into(&label, flags, Some(destination.as_str()), out);
            i += consumed;
            continue;
        }
        if rest.starts_with("**") || rest.starts_with("__") {
            let delim = &rest[..2];
            if let Some(pos) = text[i + 2..].find(delim) {
                let content = &text[i + 2..i + 2 + pos];
                if !content.is_empty() {
                    flush_literal(&mut literal, flags, link, out);
                    let mut bold = flags;
                    bold.bold = true;
                    parse_inline_into(content, bold, link, out);
                    i += 2 + pos + 2;
                    continue;
                }
            }
        }
        if (ch == '*' || ch == '_') && !(ch == '_' && !underscore_delimiter_ok(text, i)) {
            let delim = &text[i..i + 1];
            if let Some(pos) = text[i + 1..].find(delim) {
                let content = &text[i + 1..i + 1 + pos];
                if !content.is_empty() && !content.chars().all(char::is_whitespace) {
                    flush_literal(&mut literal, flags, link, out);
                    let mut italic = flags;
                    italic.italic = true;
                    parse_inline_into(content, italic, link, out);
                    i += 1 + pos + 1;
                    continue;
                }
            }
        }
        literal.push(ch);
        i += ch.len_utf8();
    }
    flush_literal(&mut literal, flags, link, out);
}

fn underscore_delimiter_ok(text: &str, i: usize) -> bool {
    let prev = text[..i].chars().last();
    let next = text[i + 1..].chars().next();
    prev.is_none_or(|c| !c.is_alphanumeric()) && next.is_some_and(|c| !c.is_whitespace())
}

fn parse_link_at(text: &str) -> Option<(String, String, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'[') {
        return None;
    }
    let mut i = 1usize;
    let mut close = None;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b']' {
            close = Some(i);
            break;
        }
        i += 1;
    }
    let close = close?;
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let url_start = close + 2;
    let end_rel = text[url_start..].find(')')?;
    let url_end = url_start + end_rel;
    let mut destination = text[url_start..url_end].trim();
    if destination.starts_with('<') && destination.ends_with('>') && destination.len() >= 2 {
        destination = &destination[1..destination.len() - 1];
    }
    let label = text[1..close].to_string();
    Some((label, destination.to_string(), url_end + 1))
}

fn push_run(out: &mut Vec<InlineRun>, text: &str, flags: InlineFlags, link: Option<&str>) {
    if text.is_empty() {
        return;
    }
    let link = link.map(str::to_string);
    if let Some(last) = out.last_mut()
        && last.flags == flags
        && last.link == link
    {
        last.text.push_str(text);
    } else {
        out.push(InlineRun {
            text: text.to_string(),
            flags,
            link,
        });
    }
}

fn flush_literal(
    literal: &mut String,
    flags: InlineFlags,
    link: Option<&str>,
    out: &mut Vec<InlineRun>,
) {
    if !literal.is_empty() {
        push_run(out, literal, flags, link);
        literal.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::style::Mods;

    fn row_text(buf: &Buffer, y: u16, width: u16) -> String {
        (0..width).map(|x| buf.cell(x, y).ch).collect()
    }

    #[test]
    fn renders_headings_inline_formats_links_lists_quotes_code_and_rules() {
        let source = "# Title\n\nHello **bold** and *em* and `code` and [docs](https://example.com).\n\n- one\n- two\n\n> quoted\n\n```\nlet x = 1;\n```\n\n---";
        let doc = MarkdownDocument::parse(source);
        assert!(doc.block_count() >= 7);
        let style = MarkdownStyle::default();
        let mut buf = Buffer::new(60, 20);
        let area = Rect::new(0, 0, 60, 20);
        let layout = {
            let mut view = buf.view();
            doc.render(&mut view, area, &style)
        };
        assert!(layout.height > 10);
        let h1_row = row_text(&buf, 0, 8);
        assert!(h1_row.starts_with("Title"));
        assert!(buf.cell(0, 0).style.mods.contains(Mods::BOLD));
        assert!(buf.cell(0, 0).style.mods.contains(Mods::UNDERLINE));
        assert_eq!(buf.cell(0, 0).style.fg, style.headings[0].fg);

        let mut found_para = false;
        let mut found_link = false;
        let mut found_list = false;
        let mut found_quote = false;
        let mut found_code = false;
        for y in 0..layout.height.min(20) {
            let row = row_text(&buf, y, 60);
            if row.contains("Hello bold and em and code and docs") {
                found_para = true;
                let bx = row.find("bold").unwrap() as u16;
                assert!(buf.cell(bx, y).style.mods.contains(Mods::BOLD));
                let ix = row.find("em").unwrap() as u16;
                assert!(buf.cell(ix, y).style.mods.contains(Mods::ITALIC));
                let cx = row.find("code").unwrap() as u16;
                assert_eq!(buf.cell(cx, y).style.bg, style.code.bg);
                let dx = row.find("docs").unwrap() as u16;
                assert!(buf.cell(dx, y).style.mods.contains(Mods::UNDERLINE));
                assert_eq!(buf.cell(dx, y).style.fg, style.link.fg);
            }
            if row.starts_with("•") {
                found_list = true;
            }
            if row.starts_with("│ quoted") {
                found_quote = true;
            }
            if row.contains("let x = 1;") {
                found_code = true;
                assert_eq!(buf.cell(2, y).style.bg, style.code_block.bg);
            }
        }
        assert!(found_para && found_list && found_quote && found_code);
        assert!(!layout.links.is_empty());
        for link in &layout.links {
            assert_eq!(link.destination, "https://example.com");
            assert!(area.contains(link.rect.x, link.rect.y));
            assert_eq!(
                layout.link_at(link.rect.x, link.rect.y),
                Some("https://example.com")
            );
            found_link = true;
        }
        assert!(found_link);
        // Horizontal rule drawn on a cell boundary.
        let has_rule = (0..=20).any(|by| buf.horizontal_rule(0, by) == Some(style.rule));
        assert!(has_rule);
    }

    #[test]
    fn wraps_styled_runs_and_reports_link_regions_clipped_to_view() {
        let doc = MarkdownDocument::parse(
            "This is **bold** and [a long link](https://example.com/path) wrapped across lines.",
        );
        let style = MarkdownStyle::default();
        let mut buf = Buffer::new(18, 12);
        let area = Rect::new(0, 0, 18, 12);
        let layout = {
            let mut view = buf.view();
            doc.render(&mut view, area, &style)
        };
        assert!(layout.height >= 3);
        assert_eq!(doc.height(18, &style), layout.height);
        assert!(!layout.links.is_empty());
        let mut bold_seen = false;
        for y in 0..layout.height.min(12) {
            for x in 0..18 {
                let cell = buf.cell(x, y);
                if cell.ch == 'b' && cell.style.mods.contains(Mods::BOLD) {
                    bold_seen = true;
                }
            }
        }
        assert!(bold_seen);
        for link in &layout.links {
            assert_eq!(link.destination, "https://example.com/path");
            assert!(link.rect.right() <= 18);
            assert_eq!(
                layout.link_at(link.rect.x, link.rect.y),
                Some("https://example.com/path")
            );
        }
        // Clipping to a narrow view drops off-screen link segments.
        let mut small = Buffer::new(4, 2);
        let clipped = {
            let mut view = small.view();
            doc.render(&mut view, Rect::new(0, 0, 4, 2), &style)
        };
        assert!(clipped.links.iter().all(|l| l.rect.right() <= 4));
    }

    #[test]
    fn escapes_and_underscore_boundaries_parse_correctly() {
        let doc = MarkdownDocument::parse("snake_case and \\*literal\\* and __strong__");
        assert_eq!(doc.block_count(), 1);
        let style = MarkdownStyle::default();
        let mut buf = Buffer::new(40, 2);
        {
            let mut view = buf.view();
            doc.render(&mut view, Rect::new(0, 0, 40, 2), &style);
        }
        let row = row_text(&buf, 0, 40);
        assert!(row.starts_with("snake_case and *literal* and strong"));
        // `snake_case` must not turn into italic; `__strong__` must be bold.
        assert!(!buf.cell(0, 0).style.mods.contains(Mods::ITALIC));
        let sx = row.find("strong").unwrap() as u16;
        assert!(buf.cell(sx, 0).style.mods.contains(Mods::BOLD));
    }
}
