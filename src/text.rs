//! Text wrapping, styled spans and measurement helpers.
//!
//! All widths are measured in character cells. CJK wide characters can break
//! between any two characters, while Latin words are kept together and break
//! at spaces when possible (hard-breaking words wider than the line). Control
//! characters with zero display width are ignored, and `\n` forces a line
//! break.

use crate::buffer::{View, char_width, text_width};
use crate::style::Style;

/// A styled text run used by wrapped-text helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSpan<'a> {
    /// Text content of this run.
    pub text: &'a str,
    /// Style applied to the run.
    pub style: Style,
}

impl<'a> TextSpan<'a> {
    /// Create a styled text run.
    pub const fn new(text: &'a str, style: Style) -> Self {
        Self { text, style }
    }
}

impl<'a> From<(&'a str, Style)> for TextSpan<'a> {
    fn from((text, style): (&'a str, Style)) -> Self {
        Self { text, style }
    }
}

/// Options for [`View::print_wrapped`] and [`View::print_wrapped_spans`].
#[derive(Clone, Copy, Debug)]
pub struct WrapOptions<'a> {
    /// Maximum number of lines to print. Text beyond this limit is truncated;
    /// use [`WrapOptions::ellipsis`] to show a truncation marker.
    pub max_lines: u16,
    /// Marker appended to the last visible line when text is truncated.
    /// `None` (default) truncates without a marker.
    pub ellipsis: Option<&'a str>,
}

impl Default for WrapOptions<'_> {
    fn default() -> Self {
        Self {
            max_lines: u16::MAX,
            ellipsis: None,
        }
    }
}

impl<'a> WrapOptions<'a> {
    /// Default wrap options: no line limit and no ellipsis.
    pub const fn new() -> Self {
        Self {
            max_lines: u16::MAX,
            ellipsis: None,
        }
    }

    /// Limit output to `max_lines` rows.
    pub const fn max_lines(mut self, max_lines: u16) -> Self {
        self.max_lines = max_lines;
        self
    }

    /// Append `ellipsis` to the last line when text is truncated.
    pub const fn ellipsis(mut self, ellipsis: &'a str) -> Self {
        self.ellipsis = Some(ellipsis);
        self
    }
}

#[derive(Clone, Copy)]
struct StyledChar {
    ch: char,
    style: Style,
    width: u16,
}

enum Token {
    Newline,
    Space(StyledChar),
    Wide(StyledChar),
    Word(Vec<StyledChar>),
}

fn tokenize(spans: &[TextSpan<'_>]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut word: Vec<StyledChar> = Vec::new();

    fn flush_word(tokens: &mut Vec<Token>, word: &mut Vec<StyledChar>) {
        if !word.is_empty() {
            tokens.push(Token::Word(std::mem::take(word)));
        }
    }

    for span in spans {
        for ch in span.text.chars() {
            match ch {
                '\n' => {
                    flush_word(&mut tokens, &mut word);
                    tokens.push(Token::Newline);
                }
                ' ' => {
                    flush_word(&mut tokens, &mut word);
                    tokens.push(Token::Space(StyledChar {
                        ch,
                        style: span.style,
                        width: 1,
                    }));
                }
                _ => {
                    let width = char_width(ch);
                    if width == 0 {
                        continue;
                    }
                    if width > 1 {
                        flush_word(&mut tokens, &mut word);
                        tokens.push(Token::Wide(StyledChar {
                            ch,
                            style: span.style,
                            width,
                        }));
                    } else {
                        word.push(StyledChar {
                            ch,
                            style: span.style,
                            width,
                        });
                    }
                }
            }
        }
    }
    flush_word(&mut tokens, &mut word);
    tokens
}

fn push_line(lines: &mut Vec<Vec<StyledChar>>, mut line: Vec<StyledChar>) {
    while line.last().is_some_and(|c| c.ch == ' ') {
        line.pop();
    }
    lines.push(line);
}

fn layout_lines(
    spans: &[TextSpan<'_>],
    width: u16,
    max_lines: u16,
    ellipsis: Option<&str>,
) -> Vec<Vec<StyledChar>> {
    let max = width.max(1) as usize;
    let tokens = tokenize(spans);
    let mut lines: Vec<Vec<StyledChar>> = Vec::new();
    let mut current: Vec<StyledChar> = Vec::new();
    let mut current_w = 0usize;

    let flush =
        |lines: &mut Vec<Vec<StyledChar>>, current: &mut Vec<StyledChar>, current_w: &mut usize| {
            push_line(lines, std::mem::take(current));
            *current_w = 0;
        };

    for token in tokens {
        match token {
            Token::Newline => flush(&mut lines, &mut current, &mut current_w),
            Token::Space(sc) => {
                if current.is_empty() {
                    continue;
                }
                if current_w + sc.width as usize <= max {
                    current.push(sc);
                    current_w += sc.width as usize;
                } else {
                    flush(&mut lines, &mut current, &mut current_w);
                }
            }
            Token::Wide(sc) => {
                let w = sc.width as usize;
                if current_w + w > max && !current.is_empty() {
                    flush(&mut lines, &mut current, &mut current_w);
                }
                current.push(sc);
                current_w += w;
            }
            Token::Word(chars) => {
                let word_w: usize = chars.iter().map(|c| c.width as usize).sum();
                if current_w + word_w > max && !current.is_empty() {
                    flush(&mut lines, &mut current, &mut current_w);
                }
                for sc in chars {
                    let w = sc.width as usize;
                    if current_w + w > max && !current.is_empty() {
                        flush(&mut lines, &mut current, &mut current_w);
                    }
                    current.push(sc);
                    current_w += w;
                }
            }
        }
    }
    if !current.is_empty() {
        flush(&mut lines, &mut current, &mut current_w);
    }

    let limit = max_lines as usize;
    if limit == 0 {
        return Vec::new();
    }
    if lines.len() <= limit {
        return lines;
    }
    lines.truncate(limit);

    if let Some(ellipsis) = ellipsis
        && !ellipsis.is_empty()
    {
        let ell_w = text_width(ellipsis) as usize;
        if ell_w <= max {
            let fallback_style = spans
                .iter()
                .find_map(|s| s.text.chars().next().map(|_| s.style))
                .unwrap_or(Style::DEFAULT);
            let target = max - ell_w;
            if let Some(last) = lines.last_mut() {
                // Trim trailing spaces before fitting the marker.
                while last.last().is_some_and(|c| c.ch == ' ') {
                    last.pop();
                }
                let mut line_w: usize = last.iter().map(|c| c.width as usize).sum();
                while line_w > target {
                    let Some(removed) = last.pop() else {
                        break;
                    };
                    line_w -= removed.width as usize;
                }
                let style = last.last().map(|c| c.style).unwrap_or(fallback_style);
                for ch in ellipsis.chars() {
                    let w = char_width(ch);
                    if w == 0 {
                        continue;
                    }
                    last.push(StyledChar {
                        ch,
                        style,
                        width: w,
                    });
                }
            }
        }
    }
    lines
}

/// Wrap plain text into display lines of at most `width` cells.
///
/// CJK characters may break between any two characters; Latin words move to
/// the next line when possible and are hard-broken only if wider than `width`.
/// Trailing spaces are trimmed and leading spaces on wrapped lines are
/// dropped.
pub fn wrap_text(text: &str, width: u16) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let lines = layout_lines(
        &[TextSpan::new(text, Style::DEFAULT)],
        width,
        u16::MAX,
        None,
    );
    lines
        .into_iter()
        .map(|line| line.into_iter().map(|c| c.ch).collect())
        .collect()
}

/// Number of display lines plain text occupies when wrapped to `width`.
pub fn wrap_line_count(text: &str, width: u16) -> usize {
    if width == 0 {
        return 0;
    }
    layout_lines(
        &[TextSpan::new(text, Style::DEFAULT)],
        width,
        u16::MAX,
        None,
    )
    .len()
}

/// Number of display lines styled spans occupy when wrapped to `width`.
pub fn wrap_spans_line_count(spans: &[TextSpan<'_>], width: u16) -> usize {
    if width == 0 {
        return 0;
    }
    layout_lines(spans, width, u16::MAX, None).len()
}

impl View<'_> {
    /// Print wrapped styled text starting at `(x, y)`.
    ///
    /// Returns the number of rows actually printed (limited by `options`,
    /// the view's bottom edge and the wrapped content). Text is clipped to the
    /// view horizontally using [`View::print_spans`] overlay style semantics.
    pub fn print_wrapped_spans(
        &mut self,
        x: u16,
        y: u16,
        width: u16,
        spans: &[TextSpan<'_>],
        options: WrapOptions<'_>,
    ) -> u16 {
        if width == 0 || y >= self.height() || x >= self.width() || spans.is_empty() {
            return 0;
        }
        let avail_rows = self.height() - y;
        let max_lines = options.max_lines.min(avail_rows);
        if max_lines == 0 {
            return 0;
        }
        let lines = layout_lines(spans, width, max_lines, options.ellipsis);
        let mut printed = 0u16;
        for line in lines {
            let mut runs: Vec<(String, Style)> = Vec::new();
            for sc in line {
                if let Some((text, style)) = runs.last_mut()
                    && *style == sc.style
                {
                    text.push(sc.ch);
                } else {
                    runs.push((sc.ch.to_string(), sc.style));
                }
            }
            let refs: Vec<(&str, Style)> =
                runs.iter().map(|(s, style)| (s.as_str(), *style)).collect();
            self.print_spans(x, y + printed, &refs);
            printed += 1;
        }
        printed
    }

    /// Print wrapped plain text starting at `(x, y)` with a single style.
    ///
    /// Returns the number of rows actually printed.
    pub fn print_wrapped(
        &mut self,
        x: u16,
        y: u16,
        width: u16,
        text: &str,
        style: Style,
        options: WrapOptions<'_>,
    ) -> u16 {
        self.print_wrapped_spans(x, y, width, &[TextSpan::new(text, style)], options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;

    #[test]
    fn wraps_mixed_text_by_display_width() {
        let lines = wrap_text("canvat 中英混排 demo", 10);
        assert!(lines.iter().all(|l| text_width(l) <= 10));
        assert!(lines.iter().all(|l| l == l.trim()));
        let joined: String = lines.iter().map(|l| l.replace(' ', "")).collect();
        assert_eq!(joined, "canvat中英混排demo");
    }

    #[test]
    fn wraps_english_at_word_boundaries() {
        assert_eq!(wrap_text("alpha beta gamma", 10), ["alpha beta", "gamma"]);
        assert_eq!(
            wrap_text("supercalifragilistic", 8),
            ["supercal", "ifragili", "stic"]
        );
    }

    #[test]
    fn wraps_cjk_anywhere_and_honors_newlines() {
        assert_eq!(
            wrap_text("中英文混排测试\nABC", 6),
            ["中英文", "混排测", "试", "ABC"]
        );
        assert_eq!(wrap_line_count("中英文混排测试", 8), 2);
        assert_eq!(wrap_line_count("", 10), 0);
        assert_eq!(wrap_line_count("abc", 0), 0);
    }

    #[test]
    fn prints_styled_wrapped_spans_and_honors_view_bounds() {
        let mut buf = Buffer::new(8, 2);
        {
            let mut v = buf.view();
            let spans = [
                TextSpan::new("ab", Style::new().fg(Color::rgb(1, 2, 3))),
                TextSpan::new("中", Style::new().fg(Color::rgb(4, 5, 6))),
                TextSpan::new("cd", Style::new().fg(Color::rgb(1, 2, 3))),
            ];
            let n = v.print_wrapped_spans(0, 0, 5, &spans, WrapOptions::new());
            assert_eq!(n, 2);
        }
        assert_eq!(buf.cell(0, 0).ch, 'a');
        assert_eq!(buf.cell(2, 0).ch, '中');
        assert_eq!(buf.cell(2, 0).style.fg, Color::rgb(4, 5, 6));
        assert_eq!(buf.cell(0, 1).ch, 'c');
    }

    #[test]
    fn truncates_with_ellipsis() {
        let mut buf = Buffer::new(8, 1);
        {
            let mut v = buf.view();
            let n = v.print_wrapped(
                0,
                0,
                6,
                "hello world",
                Style::new(),
                WrapOptions::new().max_lines(1).ellipsis("…"),
            );
            assert_eq!(n, 1);
        }
        let line: String = (0..6).map(|x| buf.cell(x, 0).ch).collect();
        assert_eq!(line, "hello…");
    }
}
