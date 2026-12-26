//! Text wrapping, styled spans and measurement helpers.
//!
//! All widths are measured in character cells. CJK wide characters can break
//! between any two characters, while Latin words are kept together and break
//! at spaces when possible (hard-breaking words wider than the line). Common
//! CJK line-break prohibition rules (kinsoku) are applied, tabs expand to
//! configurable tab stops, combining marks / ZWJ sequences stay attached to
//! their base character, and `\n` forces a line break.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Style, WrapOptions, text_width, wrap_text};
//!
//! let lines = wrap_text("Hello 世界, wrapping test", 10);
//! assert!(!lines.is_empty());
//! assert!(lines.iter().all(|line| text_width(line) <= 10));
//!
//! let mut buf = Buffer::new(12, 3);
//! let mut view = buf.view();
//! let rows = view.print_wrapped(
//!     0,
//!     0,
//!     10,
//!     "one two three four",
//!     Style::new(),
//!     WrapOptions::new().max_lines(2),
//! );
//! assert!(rows <= 2);
//! ```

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

/// How whitespace is handled when wrapping text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhitespaceMode {
    /// Keep spaces as written inside a line; only line-leading spaces after a
    /// wrap and trailing spaces at line ends are trimmed.
    #[default]
    Preserve,
    /// Collapse runs of spaces (and tabs) into a single space.
    Collapse,
    /// Drop all spaces and tabs completely.
    Ignore,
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
    /// Style for the ellipsis marker. `None` inherits the style of the last
    /// retained character (or the first span if the line is empty).
    pub ellipsis_style: Option<Style>,
    /// Whitespace handling policy.
    pub whitespace: WhitespaceMode,
    /// Tab stop width in cells (`\t` advances to the next multiple). `0`
    /// ignores tabs.
    pub tab_width: u16,
}

impl Default for WrapOptions<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> WrapOptions<'a> {
    /// Default wrap options: no line limit, no ellipsis, preserved whitespace,
    /// 4-cell tab stops.
    pub const fn new() -> Self {
        Self {
            max_lines: u16::MAX,
            ellipsis: None,
            ellipsis_style: None,
            whitespace: WhitespaceMode::Preserve,
            tab_width: 4,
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

    /// Use an explicit style for the ellipsis marker.
    pub const fn ellipsis_style(mut self, style: Style) -> Self {
        self.ellipsis_style = Some(style);
        self
    }

    /// Set the whitespace handling policy.
    pub const fn whitespace(mut self, whitespace: WhitespaceMode) -> Self {
        self.whitespace = whitespace;
        self
    }

    /// Set the tab stop width in cells (`0` ignores tabs).
    pub const fn tab_width(mut self, tab_width: u16) -> Self {
        self.tab_width = tab_width;
        self
    }
}

#[derive(Clone, Copy)]
struct DChar {
    ch: char,
    style: Style,
    width: u16,
    joins_prev: bool,
}

impl DChar {
    fn new(ch: char, style: Style, joins_prev: bool) -> Self {
        Self {
            ch,
            style,
            width: char_width(ch),
            joins_prev,
        }
    }
}

enum Token {
    Newline,
    Space(Style),
    Tab(Style),
    /// An atomic cluster (wide char, promoted grapheme sequence, ...).
    Cluster(Vec<DChar>),
    /// A sequence of single-width characters forming a Latin-style word.
    Word(Vec<DChar>),
}

fn is_extend_char(ch: char) -> bool {
    let c = ch as u32;
    ch == '\u{200D}' // ZWJ
        || (0x1F3FB..=0x1F3FF).contains(&c) // emoji skin tone modifiers
        || (0xE0020..=0xE007F).contains(&c) // tag characters
        || (ch != '\n' && ch != '\r' && ch != '\t' && char_width(ch) == 0)
}

fn tokenize(spans: &[TextSpan<'_>], whitespace: WhitespaceMode) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut word: Vec<DChar> = Vec::new();
    let mut join_next = false;
    let mut last_was_space = false;

    fn flush_word(tokens: &mut Vec<Token>, word: &mut Vec<DChar>) {
        if !word.is_empty() {
            tokens.push(Token::Word(std::mem::take(word)));
        }
    }

    fn append_to_last_cluster(tokens: &mut Vec<Token>, word: &mut Vec<DChar>, dc: DChar) {
        if !word.is_empty() {
            word.push(dc);
        } else if let Some(Token::Cluster(chars)) = tokens.last_mut() {
            chars.push(dc);
        } else if let Some(Token::Space(style)) = tokens.last_mut() {
            let style = *style;
            flush_word(tokens, word);
            tokens.push(Token::Cluster(vec![
                DChar {
                    ch: ' ',
                    style,
                    width: 1,
                    joins_prev: false,
                },
                dc,
            ]));
        }
        // Marks after tabs/newlines or at the start of the text have no base
        // cluster and are ignored.
    }

    for span in spans {
        let style = span.style;
        for ch in span.text.chars() {
            if ch == '\r' {
                continue;
            }
            if is_extend_char(ch) || join_next {
                let dc = DChar::new(ch, style, true);
                if is_extend_char(ch) && !join_next {
                    append_to_last_cluster(&mut tokens, &mut word, dc);
                } else if !word.is_empty() {
                    word.push(dc);
                } else if let Some(Token::Cluster(chars)) = tokens.last_mut() {
                    chars.push(dc);
                } else {
                    // A non-extend char after ZWJ cannot happen unless the
                    // base was ignored; start a fresh word.
                    word.push(DChar::new(ch, style, false));
                }
                join_next = ch == '\u{200D}';
                last_was_space = false;
                continue;
            }
            match ch {
                '\n' => {
                    flush_word(&mut tokens, &mut word);
                    tokens.push(Token::Newline);
                    last_was_space = false;
                }
                ' ' => {
                    flush_word(&mut tokens, &mut word);
                    match whitespace {
                        WhitespaceMode::Ignore => {}
                        WhitespaceMode::Collapse => {
                            if !last_was_space {
                                tokens.push(Token::Space(style));
                                last_was_space = true;
                            }
                        }
                        WhitespaceMode::Preserve => {
                            tokens.push(Token::Space(style));
                            last_was_space = true;
                        }
                    }
                }
                '\t' => {
                    flush_word(&mut tokens, &mut word);
                    match whitespace {
                        WhitespaceMode::Ignore => {}
                        WhitespaceMode::Collapse => {
                            if !last_was_space {
                                tokens.push(Token::Space(style));
                                last_was_space = true;
                            }
                        }
                        WhitespaceMode::Preserve => {
                            tokens.push(Token::Tab(style));
                            last_was_space = true;
                        }
                    }
                }
                _ => {
                    last_was_space = false;
                    let dc = DChar::new(ch, style, false);
                    if dc.width > 1 {
                        flush_word(&mut tokens, &mut word);
                        tokens.push(Token::Cluster(vec![dc]));
                    } else {
                        word.push(dc);
                    }
                }
            }
        }
    }
    flush_word(&mut tokens, &mut word);
    tokens
}

fn line_width(line: &[DChar]) -> usize {
    line.iter().map(|c| c.width as usize).sum()
}

fn push_line(lines: &mut Vec<Vec<DChar>>, mut line: Vec<DChar>) {
    while line.last().is_some_and(|c| c.ch == ' ') {
        line.pop();
    }
    lines.push(line);
}

/// Start index of the last display cluster in `line`, or 0 if it is the only
/// cluster.
fn last_cluster_start(line: &[DChar]) -> usize {
    let mut i = line.len();
    while i > 0 {
        i -= 1;
        if i > 0 && line[i].joins_prev {
            continue;
        }
        return i;
    }
    0
}

fn no_line_start(ch: char) -> bool {
    matches!(
        ch,
        '。' | '，'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '）'
            | '】'
            | '》'
            | '」'
            | '』'
            | '〉'
            | '〕'
            | '］'
            | '｝'
            | '”'
            | '’'
            | '…'
            | '—'
            | '.'
            | ','
            | ';'
            | ':'
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
    )
}

fn no_line_end(ch: char) -> bool {
    matches!(
        ch,
        '（' | '【'
            | '《'
            | '「'
            | '『'
            | '〈'
            | '〔'
            | '［'
            | '｛'
            | '“'
            | '‘'
            | '('
            | '['
            | '{'
    )
}

fn layout_lines(spans: &[TextSpan<'_>], width: u16, options: &WrapOptions<'_>) -> Vec<Vec<DChar>> {
    let max = width.max(1) as usize;
    let tokens = tokenize(spans, options.whitespace);
    let mut lines: Vec<Vec<DChar>> = Vec::new();
    let mut current: Vec<DChar> = Vec::new();
    let mut current_w = 0usize;

    let flush = |lines: &mut Vec<Vec<DChar>>, current: &mut Vec<DChar>, current_w: &mut usize| {
        push_line(lines, std::mem::take(current));
        *current_w = 0;
    };

    // Break before an atomic token, applying basic CJK line-break prohibitions:
    // closing punctuation must not start a line (move the previous cluster to
    // the new line with it), and opening punctuation must not end a line (move
    // it to the new line before the next token).
    let break_before = |lines: &mut Vec<Vec<DChar>>,
                        current: &mut Vec<DChar>,
                        current_w: &mut usize,
                        next_first: Option<char>| {
        if current.is_empty() {
            return;
        }
        let mut carry: Vec<DChar> = Vec::new();
        if let Some(ch) = next_first
            && no_line_start(ch)
        {
            let start = last_cluster_start(current);
            if start > 0 {
                carry = current.split_off(start);
                *current_w = line_width(current);
            }
        }
        if let Some(last) = current.last()
            && no_line_end(last.ch)
        {
            let start = last_cluster_start(current);
            if start > 0 {
                let mut moved = current.split_off(start);
                *current_w = line_width(current);
                moved.extend(carry);
                carry = moved;
            }
        }
        flush(lines, current, current_w);
        for dc in carry {
            *current_w += dc.width as usize;
            current.push(dc);
        }
    };

    for token in tokens {
        match token {
            Token::Newline => flush(&mut lines, &mut current, &mut current_w),
            Token::Space(style) => {
                if current.is_empty() {
                    continue;
                }
                if current_w < max {
                    current.push(DChar {
                        ch: ' ',
                        style,
                        width: 1,
                        joins_prev: false,
                    });
                    current_w += 1;
                } else {
                    flush(&mut lines, &mut current, &mut current_w);
                }
            }
            Token::Tab(style) => {
                if options.tab_width == 0 || current.is_empty() {
                    continue;
                }
                let tw = options.tab_width as usize;
                let mut spaces = tw - (current_w % tw);
                while spaces > 0 {
                    if current_w + 1 > max {
                        flush(&mut lines, &mut current, &mut current_w);
                        break;
                    }
                    current.push(DChar {
                        ch: ' ',
                        style,
                        width: 1,
                        joins_prev: false,
                    });
                    current_w += 1;
                    spaces -= 1;
                }
            }
            Token::Cluster(chars) => {
                let w = line_width(&chars);
                if !current.is_empty() && current_w + w > max {
                    let first = chars.first().map(|c| c.ch);
                    break_before(&mut lines, &mut current, &mut current_w, first);
                }
                current.extend(chars);
                current_w += w;
            }
            Token::Word(chars) => {
                let word_w = line_width(&chars);
                if !current.is_empty() && current_w + word_w > max {
                    break_before(&mut lines, &mut current, &mut current_w, None);
                }
                for dc in chars {
                    if dc.width > 0 && current_w + dc.width as usize > max && !current.is_empty() {
                        flush(&mut lines, &mut current, &mut current_w);
                    }
                    current.push(dc);
                    current_w += dc.width as usize;
                }
            }
        }
    }
    if !current.is_empty() {
        flush(&mut lines, &mut current, &mut current_w);
    }

    let limit = options.max_lines as usize;
    if limit == 0 {
        return Vec::new();
    }
    if lines.len() <= limit {
        return lines;
    }
    lines.truncate(limit);

    if let Some(ellipsis) = options.ellipsis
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
                while last.last().is_some_and(|c| c.ch == ' ') {
                    last.pop();
                }
                let mut lw: usize = line_width(last);
                while lw > target {
                    let start = last_cluster_start(last);
                    let removed = last.split_off(start);
                    let removed_w = line_width(&removed);
                    if removed_w == 0 {
                        break;
                    }
                    lw -= removed_w;
                }
                let style = options
                    .ellipsis_style
                    .or_else(|| last.last().map(|c| c.style))
                    .unwrap_or(fallback_style);
                for ch in ellipsis.chars() {
                    let w = char_width(ch);
                    if w == 0 {
                        continue;
                    }
                    last.push(DChar {
                        ch,
                        style,
                        width: w,
                        joins_prev: false,
                    });
                }
            }
        }
    }
    lines
}

/// Wrap plain text into display lines of at most `width` cells using the
/// default options (preserved whitespace, 4-cell tab stops, no line limit).
pub fn wrap_text(text: &str, width: u16) -> Vec<String> {
    wrap_text_with(text, width, WrapOptions::new())
}

/// Wrap plain text into display lines using explicit [`WrapOptions`].
pub fn wrap_text_with(text: &str, width: u16, options: WrapOptions<'_>) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let spans = [TextSpan::new(text, Style::DEFAULT)];
    layout_lines(&spans, width, &options)
        .into_iter()
        .map(|line| line.into_iter().map(|c| c.ch).collect())
        .collect()
}

/// Number of display lines plain text occupies when wrapped to `width` with
/// default options.
pub fn wrap_line_count(text: &str, width: u16) -> usize {
    wrap_line_count_with(text, width, WrapOptions::new())
}

/// Number of display lines plain text occupies with explicit [`WrapOptions`].
pub fn wrap_line_count_with(text: &str, width: u16, options: WrapOptions<'_>) -> usize {
    if width == 0 {
        return 0;
    }
    let spans = [TextSpan::new(text, Style::DEFAULT)];
    layout_lines(&spans, width, &options).len()
}

/// Number of display lines styled spans occupy when wrapped to `width`.
pub fn wrap_spans_line_count(spans: &[TextSpan<'_>], width: u16) -> usize {
    if width == 0 {
        return 0;
    }
    layout_lines(spans, width, &WrapOptions::new()).len()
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
        let effective = WrapOptions {
            max_lines,
            ..options
        };
        let lines = layout_lines(spans, width, &effective);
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
    fn cjk_kinsoku_avoids_leading_closing_and_trailing_opening_punctuation() {
        // Closing punctuation must not start a line; the previous char moves
        // down with it.
        let lines = wrap_text("中文字符测试。", 8);
        assert_eq!(lines, ["中文字符", "测试。"]);
        // Opening punctuation must not end a line; it moves to the next line
        // with the following text.
        let lines = wrap_text("中文字符（测试）", 8);
        assert_eq!(lines, ["中文字符", "（测试）"]);
    }

    #[test]
    fn whitespace_modes_and_tabs() {
        let spans = [TextSpan::new("a  b\tc", Style::new())];
        let opts = WrapOptions::new();
        let lines = layout_lines(&spans, 40, &opts);
        let text: String = lines[0].iter().map(|c| c.ch).collect();
        assert_eq!(text, "a  b    c");

        let opts = WrapOptions::new().whitespace(WhitespaceMode::Collapse);
        let lines = layout_lines(&spans, 40, &opts);
        let text: String = lines[0].iter().map(|c| c.ch).collect();
        assert_eq!(text, "a b c");

        let opts = WrapOptions::new().whitespace(WhitespaceMode::Ignore);
        let lines = layout_lines(&spans, 40, &opts);
        let text: String = lines[0].iter().map(|c| c.ch).collect();
        assert_eq!(text, "abc");

        let lines = layout_lines(
            &[TextSpan::new("x\ty", Style::new())],
            40,
            &WrapOptions::new().tab_width(8),
        );
        let text: String = lines[0].iter().map(|c| c.ch).collect();
        assert_eq!(text, "x       y");
    }

    #[test]
    fn preserves_combining_marks_and_zwj_sequences() {
        let text = "e\u{301}\u{1F469}\u{200D}\u{1F4BB}";
        let lines = wrap_text(text, 6);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], text);

        // ZWJ sequences stay in one cluster even when wider than the line.
        let emoji = "\u{1F469}\u{200D}\u{1F4BB}";
        let lines = wrap_text(emoji, 2);
        assert_eq!(lines, [emoji]);

        // A combining mark never gets separated from its base character.
        let bmp = "e\u{301}";
        let lines = wrap_text(bmp, 1);
        assert_eq!(lines, [bmp]);
        let lines = wrap_text("e\u{301} x", 2);
        assert_eq!(lines, ["e\u{301}", "x"]);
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
    fn truncates_with_ellipsis_and_custom_style() {
        let mut buf = Buffer::new(8, 1);
        let ell_style = Style::new().fg(Color::rgb(9, 8, 7));
        {
            let mut v = buf.view();
            let n = v.print_wrapped(
                0,
                0,
                6,
                "hello world",
                Style::new(),
                WrapOptions::new()
                    .max_lines(1)
                    .ellipsis("…")
                    .ellipsis_style(ell_style),
            );
            assert_eq!(n, 1);
        }
        let line: String = (0..6).map(|x| buf.cell(x, 0).ch).collect();
        assert_eq!(line, "hello…");
        assert_eq!(buf.cell(5, 0).style.fg, Color::rgb(9, 8, 7));
    }
}
