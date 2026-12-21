//! Grid-first code editor state, language adapter trait and renderer.
//!
//! [`CodeEditorState`] is a lightweight, zero-dependency code editor for
//! canvat's character grid. It builds on the same cell-grid model as
//! [`TextInputState`] but adds the pieces a real script
//! editor needs: line numbers, gutters, undo/redo, line operations, folding,
//! syntax highlighting spans, search/replace, diagnostics, breakpoints, debug
//! lines, completion popups and signature hints.
//!
//! Language-specific behaviour is injected through [`CodeLanguage`]. The
//! editor never hardcodes a script language: applications supply a language
//! adapter (for example roxy-can's `.rxcan` lexer/catalog) or use
//! [`SimpleLanguage`] for C-like scripts with comments, strings, numbers,
//! keywords and brace folding.
//!
//! Coordinates:
//! * Editing ranges/cursors are Unicode scalar (`char`) indices, matching
//!   [`TextInputState`].
//! * [`LineCol`] is 1-based line and 1-based Unicode scalar column, matching
//!   typical compiler diagnostics. Rendering converts scalar columns to
//!   display cells (tabs expand to the next `tab_width` stop, CJK glyphs use
//!   two cells).
//!
//! ```no_run
//! use canvat::{CodeEditorOptions, CodeEditorState, CodeEditorStyle, Rect, SimpleLanguage};
//!
//! let mut editor = CodeEditorState::with_text("on start {\n    print(1);\n}\n");
//! let lang = SimpleLanguage::new(["on", "start", "print"]).with_name("rxcan");
//! let style = CodeEditorStyle::dark();
//! // In `App::draw(view)`:
//! // editor.render(view, Rect::new(0, 0, 80, 24), &lang, &style, ticks);
//! ```

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::app::{Key, KeyEvent, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, char_width, text_width};
use crate::color::Color;
use crate::input::{TextInputOptions, TextInputState};
use crate::rect::{Align, Rect};
use crate::style::Style;

const MAX_UNDO: usize = 256;
const WHEEL_LINES: usize = 3;
const WHEEL_COLS: usize = 4;

// ---------------------------------------------------------------------------
// Public data types
// ---------------------------------------------------------------------------

/// A 1-based line/column position.
///
/// `col` counts Unicode scalar values within the line (not display cells and
/// not bytes), matching the script compiler's diagnostics. Use
/// [`CodeEditorState::line_col_at`] / [`CodeEditorState::char_index_at`] to
/// convert to/from character indices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LineCol {
    /// 1-based line number.
    pub line: u32,
    /// 1-based Unicode scalar column.
    pub col: u32,
}

impl LineCol {
    /// Construct a 1-based line/column position.
    pub const fn new(line: u32, col: u32) -> Self {
        Self { line, col }
    }
}

/// Severity of an editor diagnostic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiagnosticSeverity {
    /// Compile/check error.
    #[default]
    Error,
    /// Warning.
    Warning,
    /// Informational message.
    Info,
}

/// One diagnostic anchored to a line/column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// 1-based line.
    pub line: u32,
    /// Optional 1-based Unicode scalar start column.
    pub col: Option<u32>,
    /// Optional 1-based exclusive end column.
    pub end_col: Option<u32>,
    /// Severity.
    pub severity: DiagnosticSeverity,
    /// Human-readable message.
    pub message: String,
}

impl Diagnostic {
    /// Create an error diagnostic at `line` (and optional `col`).
    pub fn error(line: u32, col: Option<u32>, message: impl Into<String>) -> Self {
        Self {
            line,
            col,
            end_col: None,
            severity: DiagnosticSeverity::Error,
            message: message.into(),
        }
    }

    /// Create a warning diagnostic at `line` (and optional `col`).
    pub fn warning(line: u32, col: Option<u32>, message: impl Into<String>) -> Self {
        Self {
            line,
            col,
            end_col: None,
            severity: DiagnosticSeverity::Warning,
            message: message.into(),
        }
    }
}

/// Syntax category used by [`CodeLanguage::highlight`] spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SyntaxKind {
    /// Comment (line or block).
    Comment,
    /// String literal.
    String,
    /// Numeric literal.
    Number,
    /// Language keyword.
    Keyword,
    /// Function name/call.
    Function,
    /// Type / message / class-like name.
    Type,
    /// Ordinary identifier/variable.
    Variable,
    /// Operator or punctuation.
    Operator,
    /// Bracket / delimiter.
    Bracket,
    /// Constant / literal name.
    Constant,
    /// Attribute / annotation / preprocessor-like token.
    Attribute,
}

/// A syntax span within one line, in 0-based Unicode scalar columns
/// (`start..end`, end exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntaxSpan {
    /// Start scalar column within the line.
    pub start: u32,
    /// Exclusive end scalar column within the line.
    pub end: u32,
    /// Syntax category.
    pub kind: SyntaxKind,
}

impl SyntaxSpan {
    /// Create a syntax span.
    pub const fn new(start: u32, end: u32, kind: SyntaxKind) -> Self {
        Self { start, end, kind }
    }
}

/// Styles for syntax categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntaxStyles {
    /// Comments.
    pub comment: Style,
    /// Strings.
    pub string: Style,
    /// Numbers.
    pub number: Style,
    /// Keywords.
    pub keyword: Style,
    /// Function names.
    pub function: Style,
    /// Types/messages.
    pub type_name: Style,
    /// Variables/identifiers.
    pub variable: Style,
    /// Operators/punctuation.
    pub operator: Style,
    /// Brackets.
    pub bracket: Style,
    /// Constants.
    pub constant: Style,
    /// Attributes.
    pub attribute: Style,
}

impl SyntaxStyles {
    /// Dark syntax palette.
    pub fn dark() -> Self {
        Self {
            comment: Style::new().fg(Color::rgb(106, 122, 140)),
            string: Style::new().fg(Color::rgb(143, 211, 168)),
            number: Style::new().fg(Color::rgb(230, 180, 85)),
            keyword: Style::new().fg(Color::rgb(108, 182, 255)),
            function: Style::new().fg(Color::rgb(199, 125, 255)),
            type_name: Style::new().fg(Color::rgb(79, 214, 196)),
            variable: Style::new().fg(Color::rgb(214, 226, 240)),
            operator: Style::new().fg(Color::rgb(147, 164, 184)),
            bracket: Style::new().fg(Color::rgb(147, 164, 184)),
            constant: Style::new().fg(Color::rgb(230, 180, 85)),
            attribute: Style::new().fg(Color::rgb(255, 184, 108)),
        }
    }

    /// Light syntax palette.
    pub fn light() -> Self {
        Self {
            comment: Style::new().fg(Color::rgb(122, 135, 150)),
            string: Style::new().fg(Color::rgb(31, 122, 82)),
            number: Style::new().fg(Color::rgb(154, 91, 0)),
            keyword: Style::new().fg(Color::rgb(31, 95, 174)),
            function: Style::new().fg(Color::rgb(123, 63, 176)),
            type_name: Style::new().fg(Color::rgb(0, 122, 108)),
            variable: Style::new().fg(Color::rgb(38, 49, 63)),
            operator: Style::new().fg(Color::rgb(91, 107, 124)),
            bracket: Style::new().fg(Color::rgb(91, 107, 124)),
            constant: Style::new().fg(Color::rgb(154, 91, 0)),
            attribute: Style::new().fg(Color::rgb(161, 95, 0)),
        }
    }

    /// Style for a syntax category.
    pub const fn style(&self, kind: SyntaxKind) -> Style {
        match kind {
            SyntaxKind::Comment => self.comment,
            SyntaxKind::String => self.string,
            SyntaxKind::Number => self.number,
            SyntaxKind::Keyword => self.keyword,
            SyntaxKind::Function => self.function,
            SyntaxKind::Type => self.type_name,
            SyntaxKind::Variable => self.variable,
            SyntaxKind::Operator => self.operator,
            SyntaxKind::Bracket => self.bracket,
            SyntaxKind::Constant => self.constant,
            SyntaxKind::Attribute => self.attribute,
        }
    }
}

/// Complete visual style for [`CodeEditorState::render`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeEditorStyle {
    /// Editor background and default text style.
    pub background: Style,
    /// Default (unhighlighted) code text.
    pub text: Style,
    /// Gutter background.
    pub gutter: Style,
    /// Normal line number text.
    pub gutter_text: Style,
    /// Active line background.
    pub active_line: Style,
    /// Active gutter background.
    pub active_gutter: Style,
    /// Current line number text.
    pub current_line_number: Style,
    /// Selection overlay (background and/or modifiers).
    pub selection: Style,
    /// Cursor overlay.
    pub cursor: Style,
    /// Debug line background.
    pub debug_line: Style,
    /// Diagnostic/issue line background.
    pub issue_line: Style,
    /// Breakpoint marker.
    pub breakpoint: Style,
    /// Fold marker (`▾` / `▸`).
    pub fold_marker: Style,
    /// Fold placeholder (`…`).
    pub fold_placeholder: Style,
    /// Search match highlight.
    pub search_match: Style,
    /// Current search match highlight.
    pub search_match_current: Style,
    /// Completion/signature popup background.
    pub popup: Style,
    /// Selected completion item.
    pub popup_selected: Style,
    /// Completion item detail text.
    pub popup_detail: Style,
    /// Signature hint text.
    pub signature: Style,
    /// Diagnostic underline/error marker.
    pub diagnostic_error: Style,
    /// Syntax category styles.
    pub syntax: SyntaxStyles,
}

impl CodeEditorStyle {
    /// Dark editor palette.
    pub fn dark() -> Self {
        Self {
            background: Style::new()
                .fg(Color::rgb(214, 226, 240))
                .bg(Color::rgb(13, 20, 29)),
            text: Style::new().fg(Color::rgb(214, 226, 240)),
            gutter: Style::new()
                .fg(Color::rgb(93, 106, 122))
                .bg(Color::rgb(10, 16, 24)),
            gutter_text: Style::new().fg(Color::rgb(93, 106, 122)),
            active_line: Style::new().bg(Color::rgb(19, 34, 52)),
            active_gutter: Style::new().bg(Color::rgb(17, 26, 37)),
            current_line_number: Style::new().fg(Color::rgb(205, 216, 228)).bold(),
            selection: Style::new().bg(Color::rgb(31, 63, 102)),
            cursor: Style::new().reversed(),
            debug_line: Style::new().bg(Color::rgb(54, 46, 20)),
            issue_line: Style::new().bg(Color::rgb(58, 25, 30)),
            breakpoint: Style::new().fg(Color::rgb(239, 107, 107)).bold(),
            fold_marker: Style::new().fg(Color::rgb(143, 160, 179)),
            fold_placeholder: Style::new()
                .fg(Color::rgb(143, 160, 179))
                .bg(Color::rgb(20, 35, 52)),
            search_match: Style::new().bg(Color::rgb(92, 74, 30)),
            search_match_current: Style::new().bg(Color::rgb(158, 118, 34)),
            popup: Style::new()
                .fg(Color::rgb(205, 216, 228))
                .bg(Color::rgb(16, 24, 36)),
            popup_selected: Style::new()
                .fg(Color::rgb(232, 240, 248))
                .bg(Color::rgb(20, 35, 52)),
            popup_detail: Style::new().fg(Color::rgb(106, 122, 140)),
            signature: Style::new()
                .fg(Color::rgb(205, 216, 228))
                .bg(Color::rgb(16, 24, 36)),
            diagnostic_error: Style::new().fg(Color::rgb(255, 107, 107)).underline(),
            syntax: SyntaxStyles::dark(),
        }
    }

    /// Light editor palette.
    pub fn light() -> Self {
        Self {
            background: Style::new()
                .fg(Color::rgb(38, 49, 63))
                .bg(Color::rgb(255, 255, 255)),
            text: Style::new().fg(Color::rgb(38, 49, 63)),
            gutter: Style::new()
                .fg(Color::rgb(138, 149, 165))
                .bg(Color::rgb(238, 242, 247)),
            gutter_text: Style::new().fg(Color::rgb(138, 149, 165)),
            active_line: Style::new().bg(Color::rgb(242, 247, 253)),
            active_gutter: Style::new().bg(Color::rgb(230, 237, 246)),
            current_line_number: Style::new().fg(Color::rgb(36, 49, 66)).bold(),
            selection: Style::new().bg(Color::rgb(207, 226, 250)),
            cursor: Style::new().reversed(),
            debug_line: Style::new().bg(Color::rgb(251, 243, 217)),
            issue_line: Style::new().bg(Color::rgb(253, 232, 232)),
            breakpoint: Style::new().fg(Color::rgb(214, 69, 69)).bold(),
            fold_marker: Style::new().fg(Color::rgb(82, 97, 116)),
            fold_placeholder: Style::new()
                .fg(Color::rgb(82, 97, 116))
                .bg(Color::rgb(238, 242, 247)),
            search_match: Style::new().bg(Color::rgb(250, 226, 166)),
            search_match_current: Style::new().bg(Color::rgb(244, 196, 92)),
            popup: Style::new()
                .fg(Color::rgb(36, 50, 68))
                .bg(Color::rgb(247, 249, 251)),
            popup_selected: Style::new()
                .fg(Color::rgb(31, 41, 55))
                .bg(Color::rgb(232, 241, 253)),
            popup_detail: Style::new().fg(Color::rgb(122, 135, 150)),
            signature: Style::new()
                .fg(Color::rgb(36, 50, 68))
                .bg(Color::rgb(247, 249, 251)),
            diagnostic_error: Style::new().fg(Color::rgb(214, 69, 69)).underline(),
            syntax: SyntaxStyles::light(),
        }
    }
}

impl Default for CodeEditorStyle {
    fn default() -> Self {
        Self::dark()
    }
}

/// Editor behaviour options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeEditorOptions {
    /// Show the line-number column (default `true`).
    pub line_numbers: bool,
    /// Show the breakpoint gutter column (default `true`).
    pub breakpoint_gutter: bool,
    /// Show the fold gutter column (default `true`).
    pub fold_gutter: bool,
    /// Tab/indent width in cells (default `4`).
    pub tab_width: u16,
    /// Auto-indent new lines from the current line and opening brackets.
    pub auto_indent: bool,
    /// Auto-close brackets/quotes and skip over existing closing pairs.
    pub auto_close_brackets: bool,
    /// Cursor blink half-period in ticks (`0` disables blinking).
    pub blink_half_period: u32,
}

impl Default for CodeEditorOptions {
    fn default() -> Self {
        Self {
            line_numbers: true,
            breakpoint_gutter: true,
            fold_gutter: true,
            tab_width: 4,
            auto_indent: true,
            auto_close_brackets: true,
            blink_half_period: 5,
        }
    }
}

/// Comment syntax used by `Ctrl+/` toggling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommentTokens<'a> {
    /// Line-comment prefix (for example `//`). Empty disables toggling.
    pub line: &'a str,
    /// Optional block comment delimiters.
    pub block: Option<(&'a str, &'a str)>,
}

impl CommentTokens<'static> {
    /// C-style `//` and `/* ... */` comments.
    pub const fn c_style() -> Self {
        Self {
            line: "//",
            block: Some(("/*", "*/")),
        }
    }
}

/// A completion candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    /// Short label shown in the popup.
    pub label: String,
    /// Secondary detail text (type, unit, description).
    pub detail: String,
    /// Text inserted on acceptance.
    pub insert: String,
    /// Cursor offset in Unicode scalar values from the insertion start.
    pub caret: usize,
    /// Sort rank (lower first; items are otherwise kept in provider order).
    pub rank: i32,
}

impl CompletionItem {
    /// Create a completion item inserting `insert` with the caret at its end.
    pub fn new(label: impl Into<String>, insert: impl Into<String>) -> Self {
        let label = label.into();
        let insert = insert.into();
        let caret = insert.chars().count();
        Self {
            label,
            detail: String::new(),
            insert,
            caret,
            rank: 0,
        }
    }

    /// Set detail text.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Set insertion caret offset (scalar chars from insertion start).
    pub const fn caret(mut self, caret: usize) -> Self {
        self.caret = caret;
        self
    }

    /// Set sort rank.
    pub const fn rank(mut self, rank: i32) -> Self {
        self.rank = rank;
        self
    }
}

/// Completion result returned by [`CodeLanguage::completions`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionResult {
    /// Start of the range replaced on acceptance (char index).
    pub start: usize,
    /// Exclusive end of the range replaced on acceptance (char index).
    pub end: usize,
    /// Candidates in display order.
    pub items: Vec<CompletionItem>,
}

impl CompletionResult {
    /// Create a completion result for `items`.
    pub fn new(start: usize, end: usize, items: Vec<CompletionItem>) -> Self {
        Self { start, end, items }
    }
}

/// Context passed to [`CodeLanguage::completions`].
#[derive(Clone, Copy, Debug)]
pub struct CompletionContext<'a> {
    /// Current document text.
    pub text: &'a str,
    /// Caret position as a Unicode scalar index.
    pub caret: usize,
    /// `true` for an explicit request (`Alt+/`).
    pub explicit: bool,
}

/// Function signature hint returned by [`CodeLanguage::signature`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    /// Function name.
    pub name: String,
    /// Argument labels.
    pub args: Vec<String>,
    /// Active argument index.
    pub active: usize,
}

impl SignatureHelp {
    /// Create a signature hint.
    pub fn new(
        name: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
        active: usize,
    ) -> Self {
        Self {
            name: name.into(),
            args: args.into_iter().map(Into::into).collect(),
            active,
        }
    }
}

/// Context passed to [`CodeLanguage::signature`].
#[derive(Clone, Copy, Debug)]
pub struct SignatureContext<'a> {
    /// Current document text.
    pub text: &'a str,
    /// Caret position as a Unicode scalar index.
    pub caret: usize,
}

/// Kind of an outline entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutlineKind {
    /// Event handler (`on ...`).
    Handler,
    /// Function declaration.
    Function,
    /// Variable/constant declaration.
    Variable,
    /// Other symbol.
    Other,
}

/// One outline entry returned by [`CodeLanguage::outline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineItem {
    /// Display label.
    pub label: String,
    /// Symbol kind.
    pub kind: OutlineKind,
    /// 1-based line.
    pub line: u32,
    /// 1-based column.
    pub col: u32,
    /// Nesting depth (0 for top level).
    pub depth: u16,
}

impl OutlineItem {
    /// Create an outline item.
    pub fn new(label: impl Into<String>, kind: OutlineKind, line: u32, col: u32) -> Self {
        Self {
            label: label.into(),
            kind,
            line,
            col,
            depth: 0,
        }
    }
}

/// Quick-insert snippet returned by [`CodeLanguage::snippets`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    /// Display label.
    pub label: String,
    /// Secondary description.
    pub detail: String,
    /// Text inserted at the caret.
    pub insert: String,
    /// Cursor offset in scalar chars from the insertion start.
    pub caret: usize,
}

impl Snippet {
    /// Create a snippet.
    pub fn new(label: impl Into<String>, insert: impl Into<String>, caret: usize) -> Self {
        Self {
            label: label.into(),
            detail: String::new(),
            insert: insert.into(),
            caret,
        }
    }

    /// Set detail text.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

/// Search options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// Case-sensitive matching (default `false`).
    pub case_sensitive: bool,
    /// Match whole words only (default `false`).
    pub whole_word: bool,
}

/// One search match in document character indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// Inclusive start char index.
    pub start: usize,
    /// Exclusive end char index.
    pub end: usize,
}

/// Events emitted by editor input/state changes; drain with
/// [`CodeEditorState::drain_events`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    /// Document text changed.
    Changed,
    /// Cursor or selection changed.
    CursorMoved,
    /// `Ctrl+S` was pressed (application saves/applies as appropriate).
    SaveRequested,
    /// User toggled a breakpoint on this 1-based line.
    BreakpointToggled(u32),
    /// A completion item was accepted.
    CompletionAccepted,
    /// Search query/options/current match changed.
    SearchChanged,
    /// A fold was opened or closed.
    FoldChanged,
}

/// Result of [`CodeEditorState::handle_key`] / [`CodeEditorState::handle_mouse`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorOutcome {
    /// Whether the editor consumed the event.
    pub handled: bool,
    /// Whether document text changed.
    pub changed: bool,
}

/// Metrics/geometry returned by [`CodeEditorState::render`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorMetrics {
    /// Full editor rectangle passed to `render`.
    pub rect: Rect,
    /// Search/replace bar rectangle (empty when closed).
    pub search_bar: Rect,
    /// Gutter rectangle.
    pub gutter: Rect,
    /// Code text viewport rectangle.
    pub code: Rect,
    /// Cursor cell rectangle (empty if scrolled out of view).
    pub cursor_rect: Rect,
    /// Cursor 1-based line/column.
    pub cursor: LineCol,
    /// Visible row count.
    pub viewport_rows: u16,
    /// Visible code column count.
    pub viewport_cols: u16,
    /// First visible row index into the visible (fold-aware) line list.
    pub scroll_row: usize,
    /// First visible code display column.
    pub scroll_col: u16,
}

/// Language adapter implemented by applications.
///
/// Only `highlight` and the optional context-aware hooks are required to
/// provide a full editor experience. The default `fold_range` implements
/// brace folding for C-like scripts.
pub trait CodeLanguage {
    /// Language name used as a cache key.
    fn name(&self) -> &str {
        "text"
    }

    /// Highlight spans per line (0-based line order; spans use 0-based scalar
    /// columns within each line). Returning fewer lines than the document is
    /// fine; missing lines render with the default text style.
    fn highlight(&self, _text: &str) -> Vec<Vec<SyntaxSpan>> {
        Vec::new()
    }

    /// Optional custom indentation width (spaces) for a new line after Enter.
    fn indent_for(&self, _text: &str, _line: u32, _col: u32) -> Option<u32> {
        None
    }

    /// Return the 1-based inclusive `(first_line, last_line)` fold range
    /// starting at `line`. Hidden lines are `first_line + 1 ..= last_line`;
    /// the placeholder stays on `first_line`. The default performs C-like
    /// brace matching.
    fn fold_range(&self, text: &str, line: u32) -> Option<(u32, u32)> {
        brace_fold_range(text, line)
    }

    /// Comment syntax for `Ctrl+/`.
    fn comment_tokens(&self) -> CommentTokens<'_> {
        CommentTokens::c_style()
    }

    /// Context-aware completion candidates.
    fn completions(&self, _ctx: &CompletionContext<'_>) -> Option<CompletionResult> {
        None
    }

    /// Function signature hint at the caret.
    fn signature(&self, _ctx: &SignatureContext<'_>) -> Option<SignatureHelp> {
        None
    }

    /// Outline symbols (handlers/functions/variables).
    fn outline(&self, _text: &str) -> Vec<OutlineItem> {
        Vec::new()
    }

    /// Quick-insert snippets.
    fn snippets(&self) -> &[Snippet] {
        &[]
    }
}

// ---------------------------------------------------------------------------
// SimpleLanguage: built-in C-like lexer + brace folding
// ---------------------------------------------------------------------------

/// Built-in simple C-like language adapter.
///
/// Supports `//` line comments, optional `/* ... */` block comments, `"`/`'`
/// strings, decimal/float/hex numbers, keywords, function calls (identifier
/// followed by `(`), variables, operators and brackets. Applications with
/// richer needs (like roxy-can's catalog) implement [`CodeLanguage`] directly.
#[derive(Clone, Debug)]
pub struct SimpleLanguage {
    name: String,
    keywords: HashSet<String>,
    line_comment: Option<String>,
    block_comments: bool,
    functions: bool,
}

impl Default for SimpleLanguage {
    fn default() -> Self {
        Self {
            name: "text".to_string(),
            keywords: HashSet::new(),
            line_comment: Some("//".to_string()),
            block_comments: true,
            functions: true,
        }
    }
}

impl SimpleLanguage {
    /// Create a simple language with the given keywords.
    pub fn new<I, S>(keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut lang = Self::default();
        for keyword in keywords {
            lang.keywords.insert(keyword.into());
        }
        lang
    }

    /// Set the language name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Add a keyword.
    pub fn keyword(mut self, keyword: impl Into<String>) -> Self {
        self.keywords.insert(keyword.into());
        self
    }

    /// Set the line-comment prefix (default `//`; empty disables).
    pub fn line_comment(mut self, prefix: impl Into<String>) -> Self {
        let prefix = prefix.into();
        self.line_comment = if prefix.is_empty() {
            None
        } else {
            Some(prefix)
        };
        self
    }

    /// Enable or disable `/* ... */` block comments.
    pub const fn block_comments(mut self, enabled: bool) -> Self {
        self.block_comments = enabled;
        self
    }

    /// Enable or disable classifying `name(` identifiers as functions.
    pub const fn functions(mut self, enabled: bool) -> Self {
        self.functions = enabled;
        self
    }
}

impl CodeLanguage for SimpleLanguage {
    fn name(&self) -> &str {
        &self.name
    }

    fn highlight(&self, text: &str) -> Vec<Vec<SyntaxSpan>> {
        let line_comment = self.line_comment.as_deref().filter(|s| !s.is_empty());
        let mut block_comment = false;
        let mut out = Vec::new();
        for line in text.split('\n') {
            let chars: Vec<char> = line.chars().collect();
            let spans = highlight_simple_line(
                &chars,
                &mut block_comment,
                &self.keywords,
                line_comment,
                self.block_comments,
                self.functions,
            );
            out.push(spans);
        }
        out
    }

    fn comment_tokens(&self) -> CommentTokens<'_> {
        CommentTokens {
            line: self.line_comment.as_deref().unwrap_or(""),
            block: self.block_comments.then_some(("/*", "*/")),
        }
    }
}

fn push_span(spans: &mut Vec<SyntaxSpan>, start: usize, end: usize, kind: SyntaxKind) {
    if start >= end {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.kind == kind
        && last.end as usize == start
    {
        last.end = end as u32;
        return;
    }
    spans.push(SyntaxSpan::new(start as u32, end as u32, kind));
}

fn chars_starts_with(chars: &[char], at: usize, pat: &str) -> bool {
    pat.chars()
        .enumerate()
        .all(|(i, ch)| chars.get(at + i) == Some(&ch))
}

fn highlight_simple_line(
    chars: &[char],
    block_comment: &mut bool,
    keywords: &HashSet<String>,
    line_comment: Option<&str>,
    block_comments: bool,
    functions: bool,
) -> Vec<SyntaxSpan> {
    let mut spans = Vec::new();
    let len = chars.len();
    let mut i = 0usize;
    while i < len {
        if *block_comment {
            let start = i;
            let mut closed = false;
            while i < len {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    *block_comment = false;
                    closed = true;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, SyntaxKind::Comment);
            if !closed {
                break;
            }
            continue;
        }
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if let Some(prefix) = line_comment
            && chars_starts_with(chars, i, prefix)
        {
            push_span(&mut spans, i, len, SyntaxKind::Comment);
            break;
        }
        if block_comments && c == '/' && chars.get(i + 1) == Some(&'*') {
            let start = i;
            i += 2;
            *block_comment = true;
            let mut closed = false;
            while i < len {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    *block_comment = false;
                    closed = true;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, SyntaxKind::Comment);
            if !closed {
                break;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            let start = i;
            let quote = c;
            i += 1;
            let mut escape = false;
            while i < len {
                let ch = chars[i];
                i += 1;
                if escape {
                    escape = false;
                } else if ch == '\\' {
                    escape = true;
                } else if ch == quote {
                    break;
                }
            }
            push_span(&mut spans, start, i, SyntaxKind::String);
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            if c == '0' && matches!(chars.get(i + 1), Some('x' | 'X')) {
                i += 2;
                while i < len && chars[i].is_ascii_hexdigit() {
                    i += 1;
                }
            } else {
                while i < len && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i + 1 < len && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < len && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            push_span(&mut spans, start, i, SyntaxKind::Number);
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = if keywords.contains(&word) {
                SyntaxKind::Keyword
            } else if functions {
                let mut j = i;
                while j < len && chars[j].is_whitespace() {
                    j += 1;
                }
                if chars.get(j) == Some(&'(') {
                    SyntaxKind::Function
                } else {
                    SyntaxKind::Variable
                }
            } else {
                SyntaxKind::Variable
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }
        if matches!(c, '(' | ')' | '[' | ']' | '{' | '}') {
            push_span(&mut spans, i, i + 1, SyntaxKind::Bracket);
            i += 1;
            continue;
        }
        if matches!(
            c,
            '+' | '-'
                | '*'
                | '/'
                | '%'
                | '='
                | '<'
                | '>'
                | '!'
                | '&'
                | '|'
                | '^'
                | '~'
                | '?'
                | ':'
                | '.'
                | ','
                | ';'
        ) {
            push_span(&mut spans, i, i + 1, SyntaxKind::Operator);
            i += 1;
            continue;
        }
        i += 1;
    }
    spans
}

/// Default C-like brace folding: if `line` (1-based) ends with `{` (ignoring
/// trailing whitespace), return the 1-based inclusive `(line, closing_line)`
/// range, skipping strings and comments while matching braces.
pub fn brace_fold_range(text: &str, line: u32) -> Option<(u32, u32)> {
    if line == 0 {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut line_no = 1u32;
    let mut start = 0usize;
    while line_no < line {
        let pos = chars[start..].iter().position(|&c| c == '\n')?;
        start += pos + 1;
        line_no += 1;
    }
    let mut end = start;
    while end < chars.len() && chars[end] != '\n' {
        end += 1;
    }
    let line_chars = &chars[start..end];
    let open = line_chars.iter().rposition(|&c| c == '{')?;
    if !line_chars[open + 1..].iter().all(|c| c.is_whitespace()) {
        return None;
    }
    let mut depth = 0i32;
    let mut close_line = line;
    let mut quote: Option<char> = None;
    let mut escape = false;
    let mut block_comment = false;
    let mut line_comment = false;
    let mut i = start + open;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if line_comment {
            if c == '\n' {
                line_comment = false;
                close_line += 1;
            }
            i += 1;
            continue;
        }
        if block_comment {
            if c == '*' && next == Some('/') {
                block_comment = false;
                i += 2;
                continue;
            }
            if c == '\n' {
                close_line += 1;
            }
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == q || c == '\n' {
                quote = None;
                if c == '\n' {
                    close_line += 1;
                }
            }
            i += 1;
            continue;
        }
        if c == '/' && next == Some('/') {
            line_comment = true;
            i += 2;
            continue;
        }
        if c == '/' && next == Some('*') {
            block_comment = true;
            i += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == '\n' {
            close_line += 1;
            i += 1;
            continue;
        }
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return (close_line > line).then_some((line, close_line));
            }
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn normalize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(ch),
            c if c < ' ' || c == '\x7f' => {}
            c => out.push(c),
        }
    }
    out
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn is_cluster_extend(ch: char) -> bool {
    let c = ch as u32;
    ch == '\u{200D}'
        || (0x1F3FB..=0x1F3FF).contains(&c)
        || (0xE0020..=0xE007F).contains(&c)
        || (ch != '\n' && ch != '\r' && ch != '\t' && char_width(ch) == 0)
}

fn prev_cluster(chars: &[char], idx: usize) -> usize {
    if idx == 0 {
        return 0;
    }
    let mut i = idx - 1;
    while i > 0 && (is_cluster_extend(chars[i]) || chars[i - 1] == '\u{200D}') {
        i -= 1;
    }
    i
}

fn next_cluster(chars: &[char], idx: usize) -> usize {
    if idx >= chars.len() {
        return chars.len();
    }
    let mut i = idx + 1;
    while i < chars.len() && (is_cluster_extend(chars[i]) || chars[i - 1] == '\u{200D}') {
        i += 1;
    }
    i
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn decimal_digits(mut n: usize) -> u16 {
    if n == 0 {
        return 1;
    }
    let mut digits = 0u16;
    while n > 0 {
        digits += 1;
        n /= 10;
    }
    digits
}

fn chars_eq_ignore_case(a: char, b: char) -> bool {
    if a == b {
        return true;
    }
    let mut al = a.to_lowercase();
    let mut bl = b.to_lowercase();
    loop {
        match (al.next(), bl.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

fn display_col_of_prefix(chars: &[char], char_offset: usize, tab_width: u16) -> u16 {
    let tab_width = tab_width.max(1);
    let mut col = 0u16;
    for &ch in chars.iter().take(char_offset.min(chars.len())) {
        if ch == '\t' {
            let rem = col % tab_width;
            col = col.saturating_add(tab_width - rem);
        } else {
            col = col.saturating_add(char_width(ch));
        }
    }
    col
}

fn char_offset_for_display_col(chars: &[char], target: u16, tab_width: u16) -> usize {
    let tab_width = tab_width.max(1);
    let mut col = 0u16;
    for (i, &ch) in chars.iter().enumerate() {
        let width = if ch == '\t' {
            tab_width - (col % tab_width)
        } else {
            char_width(ch)
        };
        if width == 0 {
            continue;
        }
        if target < col + width {
            return if width <= 1 || target - col < width / 2 {
                i
            } else {
                i + 1
            };
        }
        col = col.saturating_add(width);
    }
    chars.len()
}

fn matching_pair(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        _ => None,
    }
}

fn is_closing_bracket(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}')
}

fn is_opening_bracket(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{')
}

// ---------------------------------------------------------------------------
// Search and completion internal state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchFocus {
    Query,
    Replace,
}

#[derive(Clone, Debug, PartialEq)]
struct SearchState {
    open: bool,
    replace_mode: bool,
    query: TextInputState,
    replacement: TextInputState,
    focus: SearchFocus,
    options: SearchOptions,
    matches: Vec<SearchMatch>,
    current: Option<usize>,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            replace_mode: false,
            query: TextInputState::new(),
            replacement: TextInputState::new(),
            focus: SearchFocus::Query,
            options: SearchOptions::default(),
            matches: Vec::new(),
            current: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CompletionPopup {
    result: CompletionResult,
    selected: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditKind {
    Char,
    Backspace,
    Delete,
    Other,
}

// ---------------------------------------------------------------------------
// CodeEditorState
// ---------------------------------------------------------------------------

/// Grid-first multi-line code editor state.
///
/// See the module documentation for an overview. All public ranges/cursors
/// use Unicode scalar (`char`) indices; [`LineCol`] is 1-based for diagnostics
/// and breakpoints.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeEditorState {
    text: String,
    char_len: usize,
    /// Character offsets of line starts; always starts with 0.
    line_starts: Vec<usize>,
    cursor: usize,
    anchor: Option<usize>,
    preferred_col: Option<u16>,
    revision: u64,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    last_edit: Option<EditKind>,
    breakpoints: BTreeSet<u32>,
    diagnostics: Vec<Diagnostic>,
    debug_line: Option<u32>,
    issue_line: Option<u32>,
    collapsed: BTreeMap<usize, usize>,
    fold_ranges: Vec<Option<(usize, usize)>>,
    fold_revision: u64,
    fold_language: Option<String>,
    syntax_cache: Vec<Vec<SyntaxSpan>>,
    syntax_revision: u64,
    syntax_language: Option<String>,
    search: SearchState,
    completion: Option<CompletionPopup>,
    signature: Option<SignatureHelp>,
    composition: String,
    scroll_row: usize,
    scroll_col: u16,
    scroll_to_cursor: bool,
    viewport_rows: u16,
    viewport_cols: u16,
    dragging: bool,
    focused: bool,
    ticks: u64,
    last_activity: u64,
    needs_language_refresh: bool,
    emitted_state: (u64, usize, Option<usize>),
    pending_events: Vec<EditorEvent>,
    options: CodeEditorOptions,
}

impl Default for CodeEditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl CodeEditorState {
    /// Create an empty editor.
    pub fn new() -> Self {
        Self {
            text: String::new(),
            char_len: 0,
            line_starts: vec![0],
            cursor: 0,
            anchor: None,
            preferred_col: None,
            revision: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit: None,
            breakpoints: BTreeSet::new(),
            diagnostics: Vec::new(),
            debug_line: None,
            issue_line: None,
            collapsed: BTreeMap::new(),
            fold_ranges: Vec::new(),
            fold_revision: u64::MAX,
            fold_language: None,
            syntax_cache: Vec::new(),
            syntax_revision: u64::MAX,
            syntax_language: None,
            search: SearchState::default(),
            completion: None,
            signature: None,
            composition: String::new(),
            scroll_row: 0,
            scroll_col: 0,
            scroll_to_cursor: false,
            viewport_rows: 0,
            viewport_cols: 0,
            dragging: false,
            focused: true,
            ticks: 0,
            last_activity: 0,
            needs_language_refresh: false,
            emitted_state: (u64::MAX, usize::MAX, None),
            pending_events: Vec::new(),
            options: CodeEditorOptions::default(),
        }
    }

    /// Create an editor initialized with `text`.
    pub fn with_text(text: impl AsRef<str>) -> Self {
        let mut editor = Self::new();
        editor.set_text(text, true);
        editor
    }

    /// Current editor options.
    pub const fn options(&self) -> CodeEditorOptions {
        self.options
    }

    /// Set editor options.
    pub fn set_options(&mut self, options: CodeEditorOptions) {
        self.options = options;
    }

    /// Builder variant of [`CodeEditorState::set_options`].
    pub fn with_options(mut self, options: CodeEditorOptions) -> Self {
        self.set_options(options);
        self
    }

    /// Current document text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the document text.
    ///
    /// When `reset_undo` is `true` the undo/redo stacks are cleared and the
    /// cursor moves to the beginning; otherwise the change is recorded as one
    /// undo step. Line endings are normalized to `\n`.
    pub fn set_text(&mut self, text: impl AsRef<str>, reset_undo: bool) {
        let before = self.marker();
        if !reset_undo {
            self.push_undo_snapshot();
        } else {
            self.undo_stack.clear();
            self.redo_stack.clear();
        }
        self.text = normalize_text(text.as_ref());
        self.cursor = 0;
        self.anchor = None;
        self.preferred_col = None;
        self.last_edit = None;
        self.collapsed.clear();
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.needs_language_refresh = true;
        self.completion = None;
        self.signature = None;
        self.scroll_row = 0;
        self.scroll_col = 0;
        self.scroll_to_cursor = false;
        self.emit_diff(before);
    }

    /// Number of logical lines (at least 1).
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Text of 0-based logical line `line` without its trailing newline.
    pub fn line(&self, line: usize) -> Option<&str> {
        if line >= self.line_count() {
            return None;
        }
        let (start, end) = self.line_bounds(line);
        Some(&self.text[char_to_byte(&self.text, start)..char_to_byte(&self.text, end)])
    }

    /// Current cursor as a 1-based line/column.
    pub fn cursor(&self) -> LineCol {
        self.line_col_at(self.cursor)
    }

    /// Current cursor as a Unicode scalar index.
    pub fn cursor_index(&self) -> usize {
        self.cursor
    }

    /// Selection as normalized char index range `(start, end)`.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            None
        } else if anchor < self.cursor {
            Some((anchor, self.cursor))
        } else {
            Some((self.cursor, anchor))
        }
    }

    /// Selected text.
    pub fn selected_text(&self) -> Option<&str> {
        let (start, end) = self.selection()?;
        Some(&self.text[char_to_byte(&self.text, start)..char_to_byte(&self.text, end)])
    }

    /// Convert a char index to a 1-based line/column.
    pub fn line_col_at(&self, index: usize) -> LineCol {
        let index = index.min(self.char_len);
        let line_idx = self
            .line_starts
            .partition_point(|&start| start <= index)
            .saturating_sub(1);
        let start = self.line_starts[line_idx];
        LineCol {
            line: (line_idx + 1) as u32,
            col: (index - start + 1) as u32,
        }
    }

    /// Convert a 1-based line/column to a char index, clamping to the document.
    pub fn char_index_at(&self, pos: LineCol) -> usize {
        let line_idx = (pos.line.max(1) as usize - 1).min(self.line_count() - 1);
        let (start, end) = self.line_bounds(line_idx);
        let col0 = pos.col.saturating_sub(1) as usize;
        start + col0.min(end - start)
    }

    /// Set cursor to a char index (clamped), clearing selection.
    pub fn set_cursor_index(&mut self, index: usize) {
        let before = self.marker();
        self.cursor = index.min(self.char_len);
        self.anchor = None;
        self.preferred_col = None;
        self.last_edit = None;
        self.dragging = false;
        self.needs_language_refresh = true;
        self.ensure_cursor_visible_basic();
        self.emit_diff(before);
    }

    /// Select a char index range `start..end` (clamped; empty clears selection).
    pub fn select_range(&mut self, start: usize, end: usize) {
        let before = self.marker();
        let start = start.min(self.char_len);
        let end = end.min(self.char_len);
        if start == end {
            self.cursor = start;
            self.anchor = None;
        } else {
            self.anchor = Some(start);
            self.cursor = end;
        }
        self.preferred_col = None;
        self.last_edit = None;
        self.needs_language_refresh = true;
        self.ensure_cursor_visible_basic();
        self.emit_diff(before);
    }

    /// Select the entire document.
    pub fn select_all(&mut self) {
        self.select_range(0, self.char_len);
    }

    /// Copy selected text.
    pub fn copy_selection(&self) -> Option<String> {
        self.selected_text().map(ToString::to_string)
    }

    /// Cut selected text, returning it and deleting the selection.
    pub fn cut_selection(&mut self) -> Option<String> {
        let text = self.copy_selection()?;
        let before = self.marker();
        self.delete_selection_with_kind(EditKind::Other);
        self.emit_diff(before);
        Some(text)
    }

    /// Insert text at the cursor, replacing any selection.
    pub fn insert_text(&mut self, text: &str) {
        let before = self.marker();
        self.insert_with_kind(text, EditKind::Other);
        self.emit_diff(before);
    }

    /// Paste text at the cursor, replacing any selection.
    pub fn paste(&mut self, text: &str) {
        self.insert_text(text);
    }

    /// Replace a char index range with `text`.
    pub fn replace_range(&mut self, start: usize, end: usize, text: &str) {
        let before = self.marker();
        self.replace_range_with_kind(start, end, text, EditKind::Other);
        self.emit_diff(before);
    }

    /// Undo the last edit group. Returns `true` if text changed.
    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo_stack.pop() else {
            return false;
        };
        let before = self.marker();
        self.redo_stack.push(Snapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        self.restore_snapshot(snapshot);
        self.last_edit = None;
        self.emit_diff(before);
        true
    }

    /// Redo the last undone edit. Returns `true` if text changed.
    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo_stack.pop() else {
            return false;
        };
        let before = self.marker();
        self.undo_stack.push(Snapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        self.restore_snapshot(snapshot);
        self.last_edit = None;
        self.emit_diff(before);
        true
    }

    /// Reveal a 1-based line/column: unfold if needed, move the cursor and
    /// scroll it into view on the next render/input call.
    pub fn reveal(&mut self, line: u32, col: u32) {
        let before = self.marker();
        let line0 = (line.max(1) as usize - 1).min(self.line_count() - 1);
        self.unfold_containing(line0);
        self.cursor = self.char_index_at(LineCol::new(line0 as u32 + 1, col.max(1)));
        self.anchor = None;
        self.preferred_col = None;
        self.last_edit = None;
        self.needs_language_refresh = true;
        self.ensure_cursor_visible_basic();
        self.emit_diff(before);
    }

    /// Drain queued editor events.
    pub fn drain_events(&mut self) -> Vec<EditorEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// True while a mouse selection drag is active.
    pub const fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// Focus state (controls cursor visibility and popup refresh).
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Set focus state.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.completion = None;
            self.signature = None;
        } else {
            self.needs_language_refresh = true;
        }
    }

    /// True when a search bar, completion popup or signature hint is open.
    /// Applications can use this to route `Esc`/`Tab` priority.
    pub fn has_popup(&self) -> bool {
        self.search.open || self.completion.is_some() || self.signature.is_some()
    }

    /// Whether the cursor blink is visible at `ticks`.
    pub fn cursor_visible(&self, ticks: u64) -> bool {
        if !self.focused {
            return false;
        }
        let period = self.options.blink_half_period;
        if period == 0 {
            return true;
        }
        let elapsed = ticks.saturating_sub(self.last_activity);
        (elapsed / period as u64).is_multiple_of(2)
    }

    /// Current IME composition/preedit text.
    pub fn composition(&self) -> &str {
        &self.composition
    }

    /// Set IME composition/preedit text shown inline at the caret.
    pub fn set_composition(&mut self, text: impl Into<String>) {
        self.composition = text.into();
    }

    /// Clear IME composition text.
    pub fn clear_composition(&mut self) {
        self.composition.clear();
    }

    // ------------------------------------------------------------- breakpoints

    /// Set the breakpoint lines (1-based).
    pub fn set_breakpoints(&mut self, lines: &[u32]) {
        self.breakpoints = lines.iter().copied().filter(|&line| line > 0).collect();
    }

    /// Sorted breakpoint lines (1-based).
    pub fn breakpoints(&self) -> Vec<u32> {
        self.breakpoints.iter().copied().collect()
    }

    /// True if `line` (1-based) has a breakpoint.
    pub fn is_breakpoint(&self, line: u32) -> bool {
        self.breakpoints.contains(&line)
    }

    /// Toggle a breakpoint on `line` (1-based), emitting
    /// [`EditorEvent::BreakpointToggled`]. Returns the new state.
    pub fn toggle_breakpoint(&mut self, line: u32) -> bool {
        let line = line.max(1);
        let added = if self.breakpoints.remove(&line) {
            false
        } else {
            self.breakpoints.insert(line);
            true
        };
        self.pending_events
            .push(EditorEvent::BreakpointToggled(line));
        added
    }

    // ------------------------------------------------------------- diagnostics

    /// Replace diagnostics.
    pub fn set_diagnostics(&mut self, diagnostics: Vec<Diagnostic>) {
        self.diagnostics = diagnostics;
    }

    /// Current diagnostics.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// First diagnostic, if any.
    pub fn active_issue(&self) -> Option<&Diagnostic> {
        self.diagnostics.first()
    }

    /// Set the highlighted debug line (1-based, `None` clears).
    pub fn set_debug_line(&mut self, line: Option<u32>) {
        self.debug_line = line.filter(|&l| l > 0);
    }

    /// Current debug line.
    pub const fn debug_line(&self) -> Option<u32> {
        self.debug_line
    }

    /// Set the highlighted issue line (1-based, `None` clears).
    pub fn set_issue_line(&mut self, line: Option<u32>) {
        self.issue_line = line.filter(|&l| l > 0);
    }

    /// Current issue line.
    pub const fn issue_line(&self) -> Option<u32> {
        self.issue_line
    }

    // ------------------------------------------------------------- search state

    /// True while the search/replace bar is open.
    pub const fn search_open(&self) -> bool {
        self.search.open
    }

    /// Current search query.
    pub fn search_query(&self) -> &str {
        self.search.query.text()
    }

    /// Current search replacement text.
    pub fn search_replacement(&self) -> &str {
        self.search.replacement.text()
    }

    /// Current search matches.
    pub fn search_matches(&self) -> &[SearchMatch] {
        &self.search.matches
    }

    /// Current search options.
    pub const fn search_options(&self) -> SearchOptions {
        self.search.options
    }

    /// Set search options and recompute matches.
    pub fn set_search_options(&mut self, options: SearchOptions) {
        let before = self.marker();
        self.search.options = options;
        self.recompute_search();
        self.pending_events.push(EditorEvent::SearchChanged);
        self.emit_diff(before);
    }

    /// Set the search query (does not open the bar).
    pub fn set_search_query(&mut self, query: impl AsRef<str>) {
        let before = self.marker();
        self.search.query.set_text(query.as_ref());
        self.recompute_search();
        self.pending_events.push(EditorEvent::SearchChanged);
        self.emit_diff(before);
    }

    /// Set the replacement text.
    pub fn set_search_replacement(&mut self, replacement: impl AsRef<str>) {
        self.search.replacement.set_text(replacement.as_ref());
    }

    /// Open the search bar (or replace bar when `replace_mode` is true).
    pub fn open_search(&mut self, replace_mode: bool) {
        self.search.open = true;
        self.search.replace_mode = replace_mode;
        self.search.focus = SearchFocus::Query;
        self.completion = None;
        self.signature = None;
        self.recompute_search();
        self.pending_events.push(EditorEvent::SearchChanged);
    }

    /// Close the search bar.
    pub fn close_search(&mut self) {
        if !self.search.open {
            return;
        }
        self.search.open = false;
        self.search.matches.clear();
        self.search.current = None;
        self.needs_language_refresh = true;
        self.pending_events.push(EditorEvent::SearchChanged);
    }

    /// Select the next search match (wrapping). Returns `true` if selected.
    pub fn search_next(&mut self) -> bool {
        self.recompute_search();
        let len = self.search.matches.len();
        if len == 0 {
            return false;
        }
        let selected_current = self.search.current.is_some_and(|current| {
            let m = self.search.matches[current];
            self.selection() == Some((m.start, m.end))
        });
        let next = if selected_current {
            self.search
                .current
                .map(|current| (current + 1) % len)
                .unwrap_or(0)
        } else {
            self.search.current.unwrap_or(0).min(len - 1)
        };
        self.select_search_match(next);
        true
    }

    /// Select the previous search match (wrapping). Returns `true` if selected.
    pub fn search_prev(&mut self) -> bool {
        self.recompute_search();
        let len = self.search.matches.len();
        if len == 0 {
            return false;
        }
        let selected_current = self.search.current.is_some_and(|current| {
            let m = self.search.matches[current];
            self.selection() == Some((m.start, m.end))
        });
        let prev = if selected_current {
            self.search
                .current
                .map(|current| (current + len - 1) % len)
                .unwrap_or(len - 1)
        } else {
            self.search.current.unwrap_or(0).min(len - 1)
        };
        self.select_search_match(prev);
        true
    }

    /// Replace the current search match and move to the next one.
    pub fn replace_current(&mut self) -> bool {
        self.recompute_search();
        let Some(index) = self.search.current else {
            return false;
        };
        let Some(m) = self.search.matches.get(index).copied() else {
            return false;
        };
        let before = self.marker();
        let replacement = self.search.replacement.text().to_string();
        self.replace_range_with_kind(m.start, m.end, &replacement, EditKind::Other);
        self.recompute_search();
        if !self.search.matches.is_empty() {
            let next = index.min(self.search.matches.len() - 1);
            self.select_search_match(next);
        }
        self.pending_events.push(EditorEvent::SearchChanged);
        self.emit_diff(before);
        true
    }

    /// Replace all search matches in one undo group.
    pub fn replace_all(&mut self) -> usize {
        self.recompute_search();
        let matches = self.search.matches.clone();
        if matches.is_empty() {
            return 0;
        }
        let before = self.marker();
        self.push_undo_snapshot();
        let replacement = self.search.replacement.text().to_string();
        let chars: Vec<char> = self.text.chars().collect();
        let mut out = String::new();
        let mut pos = 0usize;
        for m in &matches {
            let start = m.start.min(chars.len());
            let end = m.end.min(chars.len());
            if start < pos || start > end {
                continue;
            }
            out.extend(chars[pos..start].iter());
            out.push_str(&replacement);
            pos = end;
        }
        out.extend(chars[pos..].iter());
        self.text = out;
        self.cursor = 0;
        self.anchor = None;
        self.preferred_col = None;
        self.last_edit = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.recompute_search();
        self.needs_language_refresh = true;
        self.completion = None;
        self.signature = None;
        self.pending_events.push(EditorEvent::SearchChanged);
        self.emit_diff(before);
        matches.len()
    }

    // ------------------------------------------------------------- completion

    /// Current completion popup items, if open.
    pub fn completion_items(&self) -> Option<&[CompletionItem]> {
        self.completion.as_ref().map(|p| p.result.items.as_slice())
    }

    /// Index of the selected completion item.
    pub fn completion_selected(&self) -> Option<usize> {
        self.completion.as_ref().map(|p| p.selected)
    }

    /// Current signature hint, if any.
    pub fn signature(&self) -> Option<&SignatureHelp> {
        self.signature.as_ref()
    }

    /// Ask the language adapter for completions/signature at the current caret.
    pub fn refresh_language(&mut self, lang: &dyn CodeLanguage) {
        self.refresh_language_internal(lang, false);
    }

    /// Outline symbols from the language adapter.
    pub fn outline(&self, lang: &dyn CodeLanguage) -> Vec<OutlineItem> {
        lang.outline(&self.text)
    }

    /// Snippets from the language adapter.
    pub fn snippets<'a>(&self, lang: &'a dyn CodeLanguage) -> &'a [Snippet] {
        lang.snippets()
    }

    /// Insert a snippet at the caret and place the cursor at its `caret` offset.
    pub fn apply_snippet(&mut self, snippet: &Snippet) {
        let before = self.marker();
        let start = self
            .selection()
            .map(|(start, _)| start)
            .unwrap_or(self.cursor);
        let end = self.selection().map(|(_, end)| end).unwrap_or(self.cursor);
        self.replace_range_with_kind(start, end, &snippet.insert, EditKind::Other);
        let insert_len = snippet.insert.chars().count();
        self.cursor = start + snippet.caret.min(insert_len);
        self.anchor = None;
        self.needs_language_refresh = true;
        self.emit_diff(before);
    }

    // ------------------------------------------------------------- internals

    fn marker(&self) -> (u64, usize, Option<usize>) {
        (self.revision, self.cursor, self.anchor)
    }

    fn emit_diff(&mut self, before: (u64, usize, Option<usize>)) {
        let now = (self.revision, self.cursor, self.anchor);
        if now == self.emitted_state {
            return;
        }
        let prev = if before == self.emitted_state {
            before
        } else {
            self.emitted_state
        };
        if now.0 != prev.0 && self.revision != before.0 {
            self.pending_events.push(EditorEvent::Changed);
        }
        if (now.1, now.2) != (prev.1, prev.2) && (self.cursor, self.anchor) != (before.1, before.2)
        {
            self.pending_events.push(EditorEvent::CursorMoved);
        }
        self.emitted_state = now;
    }

    fn recompute_lines(&mut self) {
        let mut starts = vec![0usize];
        let mut count = 0usize;
        for ch in self.text.chars() {
            if ch == '\n' {
                starts.push(count + 1);
            }
            count += 1;
        }
        self.line_starts = starts;
        self.char_len = count;
    }

    fn line_bounds(&self, line: usize) -> (usize, usize) {
        let start = self.line_starts[line];
        let end = if line + 1 < self.line_starts.len() {
            self.line_starts[line + 1].saturating_sub(1)
        } else {
            self.char_len
        };
        (start, end.max(start))
    }

    fn push_undo_snapshot(&mut self) {
        self.undo_stack.push(Snapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn restore_snapshot(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.cursor = snapshot.cursor.min(self.char_len);
        self.anchor = snapshot.anchor.map(|a| a.min(self.char_len));
        self.preferred_col = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.cursor = self.cursor.min(self.char_len);
        self.anchor = self.anchor.map(|a| a.min(self.char_len));
        self.needs_language_refresh = true;
        self.completion = None;
        self.signature = None;
        self.recompute_search_if_open();
        self.ensure_cursor_visible_basic();
    }

    fn begin_edit(&mut self, kind: EditKind) {
        let coalesce = matches!(
            kind,
            EditKind::Char | EditKind::Backspace | EditKind::Delete
        ) && self.last_edit == Some(kind);
        if !coalesce {
            self.push_undo_snapshot();
        }
        self.last_edit = if matches!(kind, EditKind::Other) {
            None
        } else {
            Some(kind)
        };
    }

    fn finish_edit(&mut self) {
        self.preferred_col = None;
        self.needs_language_refresh = true;
        self.completion = None;
        self.signature = None;
        self.recompute_search_if_open();
    }

    fn insert_with_kind(&mut self, text: &str, kind: EditKind) -> bool {
        let insert = normalize_text(text);
        let (sel_start, sel_end) = self.selection().unwrap_or((self.cursor, self.cursor));
        if insert.is_empty() && sel_start == sel_end {
            return false;
        }
        self.begin_edit(kind);
        let start_b = char_to_byte(&self.text, sel_start);
        let end_b = char_to_byte(&self.text, sel_end);
        self.text.replace_range(start_b..end_b, &insert);
        let inserted = insert.chars().count();
        self.cursor = sel_start + inserted;
        self.anchor = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.finish_edit();
        true
    }

    fn replace_range_with_kind(
        &mut self,
        start: usize,
        end: usize,
        text: &str,
        kind: EditKind,
    ) -> bool {
        let start = start.min(self.char_len);
        let end = end.max(start).min(self.char_len);
        let insert = normalize_text(text);
        if start == end && insert.is_empty() {
            return false;
        }
        self.begin_edit(kind);
        let start_b = char_to_byte(&self.text, start);
        let end_b = char_to_byte(&self.text, end);
        self.text.replace_range(start_b..end_b, &insert);
        let inserted = insert.chars().count();
        self.cursor = start + inserted;
        self.anchor = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.finish_edit();
        true
    }

    fn delete_selection_with_kind(&mut self, kind: EditKind) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        self.begin_edit(kind);
        let start_b = char_to_byte(&self.text, start);
        let end_b = char_to_byte(&self.text, end);
        self.text.replace_range(start_b..end_b, "");
        self.cursor = start;
        self.anchor = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.finish_edit();
        true
    }

    fn refresh_language_internal(&mut self, lang: &dyn CodeLanguage, explicit: bool) {
        self.needs_language_refresh = false;
        if self.search.open || !self.focused {
            self.completion = None;
            self.signature = None;
            return;
        }
        let prev_selected = self.completion.as_ref().map(|p| p.selected).unwrap_or(0);
        let result = lang.completions(&CompletionContext {
            text: &self.text,
            caret: self.cursor,
            explicit,
        });
        if let Some(mut result) = result {
            if result.items.is_empty() {
                self.completion = None;
            } else {
                result.start = result.start.min(self.char_len);
                result.end = result.end.min(self.char_len).max(result.start);
                let selected = if explicit {
                    0
                } else {
                    prev_selected.min(result.items.len() - 1)
                };
                self.completion = Some(CompletionPopup { result, selected });
            }
        } else {
            self.completion = None;
        }
        self.signature = lang.signature(&SignatureContext {
            text: &self.text,
            caret: self.cursor,
        });
    }

    fn refresh_signature_only(&mut self, lang: &dyn CodeLanguage) {
        self.needs_language_refresh = false;
        self.completion = None;
        if self.search.open || !self.focused {
            self.signature = None;
            return;
        }
        self.signature = lang.signature(&SignatureContext {
            text: &self.text,
            caret: self.cursor,
        });
    }

    fn accept_completion(&mut self, lang: &dyn CodeLanguage, index: usize) -> bool {
        let Some(popup) = self.completion.clone() else {
            return false;
        };
        let Some(item) = popup.result.items.get(index).cloned() else {
            return false;
        };
        let before = self.marker();
        self.replace_range_with_kind(
            popup.result.start,
            popup.result.end,
            &item.insert,
            EditKind::Other,
        );
        let insert_len = item.insert.chars().count();
        self.cursor = popup.result.start.min(self.char_len) + item.caret.min(insert_len);
        self.cursor = self.cursor.min(self.char_len);
        self.anchor = None;
        self.completion = None;
        self.pending_events.push(EditorEvent::CompletionAccepted);
        self.refresh_signature_only(lang);
        self.emit_diff(before);
        true
    }

    fn recompute_search_if_open(&mut self) {
        if self.search.open {
            self.recompute_search();
        }
    }

    fn recompute_search(&mut self) {
        let query: Vec<char> = self.search.query.text().chars().collect();
        let matches = if query.is_empty() {
            Vec::new()
        } else {
            find_matches(
                &self.text,
                &query,
                self.search.options.case_sensitive,
                self.search.options.whole_word,
            )
        };
        self.search.matches = matches;
        if self.search.matches.is_empty() {
            self.search.current = None;
        } else {
            self.search.current = Some(
                self.search
                    .current
                    .unwrap_or(0)
                    .min(self.search.matches.len() - 1),
            );
        }
    }

    fn select_search_match(&mut self, index: usize) {
        let Some(m) = self.search.matches.get(index).copied() else {
            return;
        };
        let before = self.marker();
        self.search.current = Some(index);
        self.anchor = Some(m.start);
        self.cursor = m.end;
        self.preferred_col = None;
        self.last_edit = None;
        self.needs_language_refresh = true;
        let pos = self.line_col_at(m.start);
        self.unfold_containing(pos.line as usize - 1);
        self.ensure_cursor_visible_basic();
        self.pending_events.push(EditorEvent::SearchChanged);
        self.emit_diff(before);
    }

    fn ensure_folds(&mut self, lang: &dyn CodeLanguage) {
        let name = lang.name();
        if self.fold_revision == self.revision && self.fold_language.as_deref() == Some(name) {
            return;
        }
        let line_count = self.line_count();
        let mut ranges = vec![None; line_count];
        for line in 0..line_count {
            if let Some((start, end)) = lang.fold_range(&self.text, line as u32 + 1) {
                let start0 = start.max(1) as usize - 1;
                let end0 = end.max(1) as usize - 1;
                if start0 < line_count && end0 > start0 {
                    let end0 = end0.min(line_count - 1);
                    ranges[start0] = Some((start0, end0));
                }
            }
        }
        self.fold_ranges = ranges;
        self.fold_revision = self.revision;
        self.fold_language = Some(name.to_string());
        let mut next = BTreeMap::new();
        for (start, _end) in std::mem::take(&mut self.collapsed) {
            if let Some(Some((s, e))) = self.fold_ranges.get(start)
                && *s == start
            {
                next.insert(start, (*e).min(line_count - 1));
            }
        }
        self.collapsed = next;
    }

    fn visible_lines_with(&self) -> Vec<usize> {
        let count = self.line_count();
        let mut visible = Vec::with_capacity(count);
        let mut line = 0usize;
        while line < count {
            visible.push(line);
            let collapsed_end = self.collapsed.get(&line).copied().filter(|&end| {
                self.fold_ranges
                    .get(line)
                    .and_then(|range| *range)
                    .is_some_and(|(start, fold_end)| start == line && fold_end >= end && end > line)
            });
            if let Some(end) = collapsed_end {
                line = end + 1;
            } else {
                line += 1;
            }
        }
        visible
    }

    fn unfold_containing(&mut self, line0: usize) {
        let mut remove = Vec::new();
        for (&start, &end) in &self.collapsed {
            if line0 > start && line0 <= end {
                remove.push(start);
            }
        }
        for start in remove {
            self.collapsed.remove(&start);
        }
    }

    fn ensure_highlight(&mut self, lang: &dyn CodeLanguage) {
        let name = lang.name();
        if self.syntax_revision == self.revision && self.syntax_language.as_deref() == Some(name) {
            return;
        }
        self.syntax_cache = lang.highlight(&self.text);
        self.syntax_revision = self.revision;
        self.syntax_language = Some(name.to_string());
    }

    fn ensure_cursor_visible_basic(&mut self) {
        if self.viewport_rows == 0 && self.viewport_cols == 0 {
            self.scroll_to_cursor = true;
            return;
        }
        self.scroll_to_cursor = false;
        let cursor_line = self.cursor().line as usize - 1;
        let visible = self.visible_lines_with();
        if let Some(idx) = visible.iter().position(|&line| line == cursor_line)
            && self.viewport_rows > 0
        {
            let rows = self.viewport_rows as usize;
            if idx < self.scroll_row {
                self.scroll_row = idx;
            } else if idx >= self.scroll_row + rows {
                self.scroll_row = idx + 1 - rows;
            }
        }
        if self.viewport_cols > 0 {
            let cursor_col = self.display_col_at_cursor();
            let cols = self.viewport_cols;
            if cursor_col < self.scroll_col {
                self.scroll_col = cursor_col;
            } else if cursor_col >= self.scroll_col.saturating_add(cols) {
                self.scroll_col = cursor_col.saturating_add(1).saturating_sub(cols);
            }
        }
    }

    fn display_col_at_cursor(&self) -> u16 {
        let line0 = self.cursor().line as usize - 1;
        let (start, end) = self.line_bounds(line0);
        let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
        display_col_of_prefix(
            &chars,
            self.cursor.saturating_sub(start),
            self.options.tab_width,
        )
    }

    fn line_has_issue(&self, line1: u32) -> bool {
        if self.issue_line == Some(line1) {
            return true;
        }
        self.diagnostics.iter().any(|d| d.line == line1)
    }
}

fn find_matches(
    text: &str,
    query: &[char],
    case_sensitive: bool,
    whole_word: bool,
) -> Vec<SearchMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let qlen = query.len();
    let mut i = 0usize;
    while i + qlen <= chars.len() {
        let matched = query.iter().enumerate().all(|(k, &q)| {
            let c = chars[i + k];
            if case_sensitive {
                c == q
            } else {
                chars_eq_ignore_case(c, q)
            }
        });
        let word_ok = if matched && whole_word {
            let before_ok = i == 0 || !is_word_char(chars[i - 1]);
            let after_ok = i + qlen >= chars.len() || !is_word_char(chars[i + qlen]);
            before_ok && after_ok
        } else {
            matched
        };
        if word_ok {
            out.push(SearchMatch {
                start: i,
                end: i + qlen,
            });
            i += qlen;
        } else {
            i += 1;
        }
    }
    out
}

fn merge_overlay(base: Style, overlay: Style) -> Style {
    let mut out = base;
    if !overlay.fg.is_reset() {
        out.fg = overlay.fg;
    }
    if !overlay.bg.is_reset() {
        out.bg = overlay.bg;
    }
    if !overlay.mods.is_empty() {
        out.mods = out.mods.union(overlay.mods);
    }
    out
}

// ---------------------------------------------------------------------------
// Editing operations
// ---------------------------------------------------------------------------

impl CodeEditorState {
    fn move_to(&mut self, index: usize, extend: bool) {
        let index = index.min(self.char_len);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
            self.cursor = index;
        } else {
            self.anchor = None;
            self.cursor = index;
        }
        self.preferred_col = None;
        self.last_edit = None;
        self.needs_language_refresh = true;
    }

    fn collapse_selection_to_start(&mut self) -> bool {
        if let Some((start, _)) = self.selection() {
            self.anchor = None;
            self.cursor = start;
            self.preferred_col = None;
            self.last_edit = None;
            self.needs_language_refresh = true;
            true
        } else {
            false
        }
    }

    fn collapse_selection_to_end(&mut self) -> bool {
        if let Some((_, end)) = self.selection() {
            self.anchor = None;
            self.cursor = end;
            self.preferred_col = None;
            self.last_edit = None;
            self.needs_language_refresh = true;
            true
        } else {
            false
        }
    }

    fn move_left(&mut self, extend: bool) {
        if !extend && self.collapse_selection_to_start() {
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let target = prev_cluster(&chars, self.cursor);
        self.move_to(target, extend);
    }

    fn move_right(&mut self, extend: bool) {
        if !extend && self.collapse_selection_to_end() {
            return;
        }
        if self.cursor >= self.char_len {
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let target = next_cluster(&chars, self.cursor);
        self.move_to(target, extend);
    }

    fn move_word(&mut self, direction: i32, extend: bool) {
        if direction > 0 && !extend && self.collapse_selection_to_end() {
            return;
        }
        if direction < 0 && !extend && self.collapse_selection_to_start() {
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut i = self.cursor.min(len);
        if direction > 0 {
            if i < len && is_word_char(chars[i]) {
                while i < len && is_word_char(chars[i]) {
                    i += 1;
                }
            } else {
                while i < len && !is_word_char(chars[i]) {
                    i += 1;
                }
                while i < len && is_word_char(chars[i]) {
                    i += 1;
                }
            }
        } else if i > 0 && is_word_char(chars[i - 1]) {
            while i > 0 && is_word_char(chars[i - 1]) {
                i -= 1;
            }
        } else {
            while i > 0 && !is_word_char(chars[i - 1]) {
                i -= 1;
            }
            while i > 0 && is_word_char(chars[i - 1]) {
                i -= 1;
            }
        }
        self.move_to(i, extend);
    }

    fn move_vertical(&mut self, delta: i32, extend: bool) {
        let pos = self.cursor();
        let current_line = pos.line as usize - 1;
        let target_line =
            (current_line as i32 + delta).clamp(0, self.line_count() as i32 - 1) as usize;
        if target_line == current_line {
            return;
        }
        let target_col = self
            .preferred_col
            .unwrap_or_else(|| self.display_col_at_cursor());
        let (start, end) = self.line_bounds(target_line);
        let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
        let offset = char_offset_for_display_col(&chars, target_col, self.options.tab_width);
        let index = start + offset;
        self.move_to(index, extend);
        self.preferred_col = Some(target_col);
    }

    fn move_home(&mut self, extend: bool, whole_doc: bool) {
        if whole_doc {
            self.move_to(0, extend);
            return;
        }
        let pos = self.cursor();
        let line0 = pos.line as usize - 1;
        let (start, end) = self.line_bounds(line0);
        let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
        let first_non_ws = chars
            .iter()
            .position(|c| !c.is_whitespace())
            .unwrap_or(chars.len());
        let current_off = self.cursor.saturating_sub(start);
        let target = if current_off == first_non_ws {
            start
        } else {
            start + first_non_ws
        };
        self.move_to(target, extend);
    }

    fn move_end(&mut self, extend: bool, whole_doc: bool) {
        if whole_doc {
            self.move_to(self.char_len, extend);
            return;
        }
        let pos = self.cursor();
        let line0 = pos.line as usize - 1;
        let (_, end) = self.line_bounds(line0);
        self.move_to(end, extend);
    }

    fn delete_range_with_kind(&mut self, start: usize, end: usize, kind: EditKind) -> bool {
        let start = start.min(self.char_len);
        let end = end.max(start).min(self.char_len);
        if start == end {
            return false;
        }
        self.begin_edit(kind);
        let start_b = char_to_byte(&self.text, start);
        let end_b = char_to_byte(&self.text, end);
        self.text.replace_range(start_b..end_b, "");
        self.cursor = start;
        self.anchor = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.finish_edit();
        true
    }

    fn backspace_internal(&mut self) -> bool {
        if self.delete_selection_with_kind(EditKind::Backspace) {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let pos = self.cursor();
        let line0 = pos.line as usize - 1;
        let (line_start, _) = self.line_bounds(line0);
        let tab = self.options.tab_width.max(1) as usize;
        if self.cursor > line_start && chars[line_start..self.cursor].iter().all(|&c| c == ' ') {
            let col = self.cursor - line_start;
            let prev_stop = ((col - 1) / tab) * tab;
            let from = line_start + prev_stop;
            if from < self.cursor {
                return self.delete_range_with_kind(from, self.cursor, EditKind::Backspace);
            }
        }
        if self.options.auto_close_brackets && self.cursor < chars.len() {
            let prev = chars[self.cursor - 1];
            let next = chars[self.cursor];
            let pair = match prev {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                '"' => Some('"'),
                '\'' => Some('\''),
                _ => None,
            };
            if pair == Some(next) {
                return self.delete_range_with_kind(
                    self.cursor - 1,
                    self.cursor + 1,
                    EditKind::Backspace,
                );
            }
        }
        let from = prev_cluster(&chars, self.cursor);
        self.delete_range_with_kind(from, self.cursor, EditKind::Backspace)
    }

    fn delete_internal(&mut self) -> bool {
        if self.delete_selection_with_kind(EditKind::Delete) {
            return true;
        }
        if self.cursor >= self.char_len {
            return false;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let to = if chars[self.cursor] == '\n' {
            self.cursor + 1
        } else {
            next_cluster(&chars, self.cursor)
        };
        self.delete_range_with_kind(self.cursor, to, EditKind::Delete)
    }

    fn delete_word(&mut self, direction: i32) -> bool {
        if self.delete_selection_with_kind(EditKind::Other) {
            return true;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut i = self.cursor.min(len);
        if direction > 0 {
            if i >= len {
                return false;
            }
            while i < len && !is_word_char(chars[i]) {
                i += 1;
            }
            while i < len && is_word_char(chars[i]) {
                i += 1;
            }
            self.delete_range_with_kind(self.cursor, i, EditKind::Other)
        } else {
            if i == 0 {
                return false;
            }
            while i > 0 && !is_word_char(chars[i - 1]) {
                i -= 1;
            }
            while i > 0 && is_word_char(chars[i - 1]) {
                i -= 1;
            }
            self.delete_range_with_kind(i, self.cursor, EditKind::Other)
        }
    }

    fn insert_newline(&mut self, lang: &dyn CodeLanguage) -> bool {
        let before = self.marker();
        let pos = self.cursor();
        let line0 = pos.line as usize - 1;
        let (line_start, line_end) = self.line_bounds(line0);
        let line_chars: Vec<char> = self
            .text
            .chars()
            .skip(line_start)
            .take(line_end - line_start)
            .collect();
        let cursor_off = self.cursor.saturating_sub(line_start).min(line_chars.len());
        let before_cursor = &line_chars[..cursor_off];
        let mut indent = 0usize;
        if self.options.auto_indent {
            let tab = self.options.tab_width.max(1) as usize;
            for &ch in before_cursor {
                match ch {
                    ' ' => indent += 1,
                    '\t' => indent = (indent / tab + 1) * tab,
                    _ => break,
                }
            }
            let last_non_ws = before_cursor.iter().rev().find(|&&c| !c.is_whitespace());
            if last_non_ws.is_some_and(|&c| is_opening_bracket(c)) {
                indent += tab;
            }
            if let Some(custom) = lang.indent_for(&self.text, pos.line, pos.col) {
                indent = custom as usize;
            }
        }
        let mut insert = String::from("\n");
        insert.extend(std::iter::repeat_n(' ', indent));
        self.insert_with_kind(&insert, EditKind::Other);
        self.emit_diff(before);
        true
    }

    fn handle_char(&mut self, ch: char, lang: &dyn CodeLanguage) -> bool {
        let before = self.marker();
        let chars: Vec<char> = self.text.chars().collect();
        let next = chars.get(self.cursor).copied();
        if self.options.auto_close_brackets && self.selection().is_none() {
            if (is_closing_bracket(ch) || ch == '"' || ch == '\'') && next == Some(ch) {
                self.cursor += 1;
                self.anchor = None;
                self.preferred_col = None;
                self.last_edit = None;
                self.needs_language_refresh = true;
                self.emit_diff(before);
                return true;
            }
            if let Some(close) = matching_pair(ch).filter(|_| is_opening_bracket(ch)) {
                let next_ok = next.is_none_or(|c| {
                    c.is_whitespace() || is_closing_bracket(c) || matches!(c, ',' | ';')
                });
                if next_ok {
                    let mut s = String::new();
                    s.push(ch);
                    s.push(close);
                    self.insert_with_kind(&s, EditKind::Char);
                    self.cursor = self.cursor.saturating_sub(1);
                    self.anchor = None;
                    self.needs_language_refresh = true;
                    self.emit_diff(before);
                    return true;
                }
            }
            if ch == '"' || ch == '\'' {
                let next_ok = next.is_none_or(|c| {
                    c.is_whitespace() || is_closing_bracket(c) || matches!(c, ',' | ';')
                });
                if next_ok {
                    let mut s = String::new();
                    s.push(ch);
                    s.push(ch);
                    self.insert_with_kind(&s, EditKind::Char);
                    self.cursor = self.cursor.saturating_sub(1);
                    self.anchor = None;
                    self.needs_language_refresh = true;
                    self.emit_diff(before);
                    return true;
                }
            }
        }
        let mut buf = [0u8; 4];
        let text = ch.encode_utf8(&mut buf);
        self.insert_with_kind(text, EditKind::Char);
        self.needs_language_refresh = true;
        let _ = lang;
        self.emit_diff(before);
        true
    }

    fn selected_line_range(&self) -> (usize, usize) {
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        let start_pos = self.line_col_at(start);
        let end_pos = self.line_col_at(end);
        let first = start_pos.line as usize - 1;
        let mut last = end_pos.line as usize - 1;
        if end > start && end_pos.col == 1 && last > first {
            last -= 1;
        }
        (first.min(last), last)
    }

    fn indent_lines(&mut self, first: usize, last: usize, outdent: bool) -> bool {
        let tab = self.options.tab_width.max(1) as usize;
        let before = self.marker();
        let old = self.text.clone();
        let mut lines: Vec<String> = old.split('\n').map(ToString::to_string).collect();
        if first >= lines.len() || last >= lines.len() {
            return false;
        }
        let cursor_pos = self.cursor();
        let anchor_pos = self.anchor.map(|a| self.line_col_at(a));
        self.begin_edit(EditKind::Other);
        let mut deltas = vec![0i32; lines.len()];
        for (idx, line) in lines.iter_mut().enumerate().take(last + 1).skip(first) {
            if outdent {
                let remove = if line.starts_with('\t') {
                    1
                } else {
                    let spaces = line.chars().take_while(|&c| c == ' ').count();
                    spaces.min(tab)
                };
                if remove > 0 {
                    line.drain(..remove);
                    deltas[idx] = -(remove as i32);
                }
            } else if !line.trim().is_empty() {
                line.insert_str(0, &" ".repeat(tab));
                deltas[idx] = tab as i32;
            }
        }
        self.text = lines.join("\n");
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        let adjust = |line0: usize, col: u32| -> u32 {
            let delta = deltas.get(line0).copied().unwrap_or(0);
            ((col as i32 + delta).max(1)) as u32
        };
        self.cursor = self
            .char_index_at(LineCol::new(
                cursor_pos.line,
                adjust(cursor_pos.line as usize - 1, cursor_pos.col),
            ))
            .min(self.char_len);
        self.anchor = anchor_pos.map(|p| {
            self.char_index_at(LineCol::new(p.line, adjust(p.line as usize - 1, p.col)))
                .min(self.char_len)
        });
        self.finish_edit();
        self.emit_diff(before);
        true
    }

    fn tab_forward(&mut self) -> bool {
        if self.selection().is_some() {
            let (first, last) = self.selected_line_range();
            return self.indent_lines(first, last, false);
        }
        let before = self.marker();
        let col = self.display_col_at_cursor();
        let tab = self.options.tab_width.max(1);
        let width = tab - (col % tab);
        let spaces = " ".repeat(width as usize);
        self.insert_with_kind(&spaces, EditKind::Other);
        self.emit_diff(before);
        true
    }

    fn tab_backward(&mut self) -> bool {
        let (first, last) = self.selected_line_range();
        self.indent_lines(first, last, true)
    }

    fn toggle_comment(&mut self, lang: &dyn CodeLanguage) -> bool {
        let tokens = lang.comment_tokens();
        let prefix = tokens.line;
        if prefix.is_empty() {
            return false;
        }
        let (first, last) = self.selected_line_range();
        let before = self.marker();
        let mut lines: Vec<String> = self.text.split('\n').map(ToString::to_string).collect();
        if first >= lines.len() || last >= lines.len() {
            return false;
        }
        let non_empty: Vec<usize> = (first..=last)
            .filter(|&idx| !lines[idx].trim().is_empty())
            .collect();
        if non_empty.is_empty() {
            return false;
        }
        let all_commented = non_empty.iter().all(|&idx| {
            let line = &lines[idx];
            let indent = line.chars().take_while(|&c| c == ' ' || c == '\t').count();
            let byte = char_to_byte(line, indent);
            line[byte..].starts_with(prefix)
        });
        let cursor_pos = self.cursor();
        let anchor_pos = self.anchor.map(|a| self.line_col_at(a));
        let mut deltas = vec![0i32; lines.len()];
        self.begin_edit(EditKind::Other);
        for &idx in &non_empty {
            let line = &mut lines[idx];
            let indent = line.chars().take_while(|&c| c == ' ' || c == '\t').count();
            let byte = char_to_byte(line, indent);
            if all_commented {
                let after = byte + prefix.len();
                let mut remove_end = after;
                if line[after..].starts_with(' ') {
                    remove_end += 1;
                }
                let removed = line[byte..remove_end].chars().count() as i32;
                line.replace_range(byte..remove_end, "");
                deltas[idx] = -removed;
            } else {
                line.insert_str(byte, &format!("{prefix} "));
                deltas[idx] = (prefix.chars().count() + 1) as i32;
            }
        }
        self.text = lines.join("\n");
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        let adjust = |line0: usize, col: u32| -> u32 {
            let delta = deltas.get(line0).copied().unwrap_or(0);
            ((col as i32 + delta).max(1)) as u32
        };
        self.cursor = self
            .char_index_at(LineCol::new(
                cursor_pos.line,
                adjust(cursor_pos.line as usize - 1, cursor_pos.col),
            ))
            .min(self.char_len);
        self.anchor = anchor_pos.map(|p| {
            self.char_index_at(LineCol::new(p.line, adjust(p.line as usize - 1, p.col)))
                .min(self.char_len)
        });
        self.finish_edit();
        self.emit_diff(before);
        true
    }

    fn move_lines(&mut self, up: bool) -> bool {
        let (first, last) = self.selected_line_range();
        let line_count = self.line_count();
        if up && first == 0 {
            return false;
        }
        if !up && last + 1 >= line_count {
            return false;
        }
        let before = self.marker();
        let mut lines: Vec<String> = self.text.split('\n').map(ToString::to_string).collect();
        let block: Vec<String> = lines.drain(first..=last).collect();
        let insert_at = if up { first - 1 } else { first + 1 };
        lines.splice(insert_at..insert_at, block);
        let cursor_pos = self.cursor();
        let anchor_pos = self.anchor.map(|a| self.line_col_at(a));
        let delta = if up { -1i32 } else { 1i32 };
        self.begin_edit(EditKind::Other);
        self.text = lines.join("\n");
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        let shift_line = |line: u32| -> u32 {
            let line0 = line as usize - 1;
            if line0 >= first && line0 <= last {
                ((line as i32 + delta).max(1)) as u32
            } else {
                line
            }
        };
        self.cursor = self
            .char_index_at(LineCol::new(shift_line(cursor_pos.line), cursor_pos.col))
            .min(self.char_len);
        self.anchor = anchor_pos.map(|p| {
            self.char_index_at(LineCol::new(shift_line(p.line), p.col))
                .min(self.char_len)
        });
        self.finish_edit();
        self.emit_diff(before);
        true
    }

    fn duplicate_lines(&mut self) -> bool {
        let (first, last) = self.selected_line_range();
        let before = self.marker();
        let mut lines: Vec<String> = self.text.split('\n').map(ToString::to_string).collect();
        if first >= lines.len() || last >= lines.len() {
            return false;
        }
        let block: Vec<String> = lines[first..=last].to_vec();
        let count = block.len();
        lines.splice(last + 1..last + 1, block);
        let cursor_pos = self.cursor();
        let anchor_pos = self.anchor.map(|a| self.line_col_at(a));
        self.begin_edit(EditKind::Other);
        self.text = lines.join("\n");
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        let shift_line = |line: u32| -> u32 {
            let line0 = line as usize - 1;
            if line0 >= first && line0 <= last {
                (line as usize + count) as u32
            } else {
                line
            }
        };
        self.cursor = self
            .char_index_at(LineCol::new(shift_line(cursor_pos.line), cursor_pos.col))
            .min(self.char_len);
        self.anchor = anchor_pos.map(|p| {
            self.char_index_at(LineCol::new(shift_line(p.line), p.col))
                .min(self.char_len)
        });
        self.finish_edit();
        self.emit_diff(before);
        true
    }

    /// Toggle folding on 1-based `line`, emitting [`EditorEvent::FoldChanged`].
    pub fn toggle_fold(&mut self, line: u32, lang: &dyn CodeLanguage) -> bool {
        self.ensure_folds(lang);
        let line0 = line.max(1) as usize - 1;
        if line0 >= self.line_count() {
            return false;
        }
        let before = self.marker();
        let changed = if self.collapsed.remove(&line0).is_some() {
            true
        } else if let Some(Some((start, end))) = self.fold_ranges.get(line0).copied() {
            if start == line0 && end > line0 {
                self.collapsed.insert(line0, end);
                if let Some((cs, ce)) = self.selection() {
                    let start_line = self.line_col_at(cs).line as usize - 1;
                    let end_line = self.line_col_at(ce).line as usize - 1;
                    if (cs == ce && start_line > line0 && start_line <= end)
                        || (start_line > line0 && end_line <= end)
                    {
                        let (_, line_end) = self.line_bounds(line0);
                        self.cursor = line_end;
                        self.anchor = None;
                        self.preferred_col = None;
                        self.last_edit = None;
                        self.needs_language_refresh = true;
                    }
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed {
            self.pending_events.push(EditorEvent::FoldChanged);
            self.ensure_cursor_visible_basic();
            self.emit_diff(before);
        }
        changed
    }

    /// Current folded line starts (0-based).
    pub fn folded_lines(&self) -> Vec<u32> {
        self.collapsed.keys().map(|&line| line as u32).collect()
    }

    // ------------------------------------------------------------- key input

    /// Handle one key event. Returns whether it was consumed and whether the
    /// text changed. Emitted events are queued for [`Self::drain_events`].
    pub fn handle_key(
        &mut self,
        key: KeyEvent,
        ticks: u64,
        lang: &dyn CodeLanguage,
    ) -> EditorOutcome {
        let before = self.marker();
        self.ticks = ticks;
        let mut handled = false;
        let mut suppress_refresh = false;

        if key.ctrl && !key.alt && key.is_ctrl('s') {
            self.pending_events.push(EditorEvent::SaveRequested);
            self.last_activity = ticks;
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }

        if self.search.open {
            handled = self.handle_search_key(key, ticks, lang);
            if handled {
                self.last_activity = ticks;
            }
            self.emit_diff(before);
            return EditorOutcome {
                handled,
                changed: self.revision != before.0,
            };
        }

        if let Some(popup) = self.completion.as_mut() {
            match key.key {
                Key::Esc if !key.ctrl && !key.alt => {
                    self.completion = None;
                    self.needs_language_refresh = false;
                    handled = true;
                    suppress_refresh = true;
                }
                Key::Up if !key.ctrl && !key.alt => {
                    let len = popup.result.items.len();
                    if len > 0 {
                        popup.selected = popup.selected.saturating_sub(1);
                    }
                    handled = true;
                    suppress_refresh = true;
                }
                Key::Down if !key.ctrl && !key.alt => {
                    let len = popup.result.items.len();
                    if len > 0 {
                        popup.selected = (popup.selected + 1).min(len - 1);
                    }
                    handled = true;
                    suppress_refresh = true;
                }
                Key::Enter | Key::Tab if !key.ctrl && !key.alt => {
                    let selected = popup.selected;
                    handled = self.accept_completion(lang, selected);
                    suppress_refresh = true;
                }
                _ => {}
            }
            if handled {
                self.last_activity = ticks;
                self.emit_diff(before);
                return EditorOutcome {
                    handled,
                    changed: self.revision != before.0,
                };
            }
        }

        if !key.ctrl && !key.alt && key.key == Key::F(9) {
            let line = self.cursor().line;
            self.toggle_breakpoint(line);
            self.last_activity = ticks;
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }
        if key.alt && !key.ctrl && key.key == Key::Char('/') {
            self.refresh_language_internal(lang, true);
            self.last_activity = ticks;
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }
        if key.ctrl && !key.alt && !key.shift && key.is_ctrl('f') {
            self.open_search(false);
            self.last_activity = ticks;
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }
        if key.ctrl && !key.alt && key.is_ctrl('h') {
            self.open_search(true);
            self.last_activity = ticks;
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }
        if !key.ctrl && !key.alt && key.key == Key::F(3) {
            if key.shift {
                self.search_prev();
            } else {
                self.search_next();
            }
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled: true,
                changed: self.revision != before.0,
            };
        }
        if key.ctrl && !key.alt && !key.shift && key.is_ctrl('z') {
            self.undo();
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled: true,
                changed: self.revision != before.0,
            };
        }
        if key.ctrl
            && !key.alt
            && ((key.shift && key.is_ctrl('z')) || (!key.shift && key.is_ctrl('y')))
        {
            self.redo();
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled: true,
                changed: self.revision != before.0,
            };
        }
        if key.ctrl && !key.alt && key.is_ctrl('a') {
            self.select_all();
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }
        if key.ctrl && !key.alt && key.key == Key::Char('/') {
            handled = self.toggle_comment(lang);
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled,
                changed: self.revision != before.0,
            };
        }
        if key.alt && !key.ctrl && matches!(key.key, Key::Up | Key::Down) {
            if key.shift && key.key == Key::Down {
                handled = self.duplicate_lines();
            } else if !key.shift {
                handled = self.move_lines(key.key == Key::Up);
            }
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled,
                changed: self.revision != before.0,
            };
        }

        if key.ctrl && !key.alt {
            handled = match key.key {
                Key::Left => {
                    self.move_word(-1, key.shift);
                    true
                }
                Key::Right => {
                    self.move_word(1, key.shift);
                    true
                }
                Key::Home => {
                    self.move_home(key.shift, true);
                    true
                }
                Key::End => {
                    self.move_end(key.shift, true);
                    true
                }
                Key::Backspace => self.delete_word(-1),
                Key::Delete => self.delete_word(1),
                _ => false,
            };
        } else if !key.ctrl && !key.alt {
            handled = match key.key {
                Key::Char(ch) if ch >= ' ' && ch != '\x7f' && ch != '\t' => {
                    self.handle_char(ch, lang)
                }
                Key::Enter => self.insert_newline(lang),
                Key::Backspace => self.backspace_internal(),
                Key::Delete => self.delete_internal(),
                Key::Tab => self.tab_forward(),
                Key::BackTab => self.tab_backward(),
                Key::Left => {
                    self.move_left(key.shift);
                    true
                }
                Key::Right => {
                    self.move_right(key.shift);
                    true
                }
                Key::Up => {
                    self.move_vertical(-1, key.shift);
                    true
                }
                Key::Down => {
                    self.move_vertical(1, key.shift);
                    true
                }
                Key::PageUp => {
                    let rows = self.viewport_rows.max(1) as i32;
                    self.move_vertical(-rows, key.shift);
                    true
                }
                Key::PageDown => {
                    let rows = self.viewport_rows.max(1) as i32;
                    self.move_vertical(rows, key.shift);
                    true
                }
                Key::Home => {
                    self.move_home(key.shift, false);
                    true
                }
                Key::End => {
                    self.move_end(key.shift, false);
                    true
                }
                _ => false,
            };
        }

        if handled {
            self.last_activity = ticks;
            self.ensure_cursor_visible_basic();
            if !suppress_refresh
                && (self.revision != before.0 || self.cursor != before.1 || self.anchor != before.2)
            {
                self.refresh_language_internal(lang, false);
            }
        }
        self.emit_diff(before);
        EditorOutcome {
            handled,
            changed: self.revision != before.0,
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent, ticks: u64, _lang: &dyn CodeLanguage) -> bool {
        if key.ctrl && !key.alt && key.is_ctrl('f') {
            self.search.focus = SearchFocus::Query;
            return true;
        }
        if key.ctrl && !key.alt && key.is_ctrl('h') {
            self.search.replace_mode = true;
            self.search.focus = SearchFocus::Replace;
            return true;
        }
        if !key.ctrl && !key.alt && key.key == Key::Esc {
            self.close_search();
            return true;
        }
        if !key.ctrl && !key.alt && key.key == Key::Tab {
            if self.search.replace_mode {
                self.search.focus = if self.search.focus == SearchFocus::Query {
                    SearchFocus::Replace
                } else {
                    SearchFocus::Query
                };
            }
            return true;
        }
        if !key.ctrl && !key.alt && key.key == Key::Enter {
            if self.search.focus == SearchFocus::Replace {
                self.replace_current();
            } else if key.shift {
                self.search_prev();
            } else {
                self.search_next();
            }
            return true;
        }
        let before_query = self.search.query.text().to_string();
        let before_repl = self.search.replacement.text().to_string();
        let handled = match self.search.focus {
            SearchFocus::Query => self.search.query.handle_key(key, ticks),
            SearchFocus::Replace => self.search.replacement.handle_key(key, ticks),
        };
        if handled {
            let changed = self.search.query.text() != before_query
                || self.search.replacement.text() != before_repl;
            if changed {
                self.recompute_search();
                self.pending_events.push(EditorEvent::SearchChanged);
            }
            self.last_activity = ticks;
        }
        handled
    }

    // ------------------------------------------------------------- layout

    fn layout(&self, rect: Rect) -> EditorLayout {
        let search_h = if self.search.open {
            if self.search.replace_mode { 2 } else { 1 }
        } else {
            0
        }
        .min(rect.h);
        let search_bar = Rect::new(rect.x, rect.y, rect.w, search_h);
        let code = Rect::new(
            rect.x,
            rect.y.saturating_add(search_h),
            rect.w,
            rect.h.saturating_sub(search_h),
        );
        let line_count = self.line_count().max(1);
        let digits = decimal_digits(line_count);
        let line_no_w = if self.options.line_numbers {
            digits.max(2)
        } else {
            0
        };
        let bp_w = if self.options.breakpoint_gutter { 1 } else { 0 };
        let fold_w = if self.options.fold_gutter { 1 } else { 0 };
        let content_w = bp_w + fold_w + line_no_w;
        let gutter_w = if content_w > 0 { content_w + 1 } else { 0 };
        let gutter = Rect::new(rect.x, code.y, gutter_w.min(rect.w), code.h);
        let code_area = Rect::new(
            rect.x.saturating_add(gutter_w),
            code.y,
            rect.w.saturating_sub(gutter_w),
            code.h,
        );
        let bp_x = self.options.breakpoint_gutter.then_some(rect.x);
        let fold_x = self
            .options
            .fold_gutter
            .then_some(rect.x.saturating_add(bp_w));
        let line_no_x = self
            .options
            .line_numbers
            .then_some(rect.x.saturating_add(bp_w + fold_w));

        let mut query_rect = Rect::default();
        let mut replace_rect = Rect::default();
        let mut prev_rect = Rect::default();
        let mut next_rect = Rect::default();
        let mut replace_btn = Rect::default();
        let mut all_btn = Rect::default();
        if search_h > 0 && rect.w > 0 {
            let row0_y = rect.y;
            let label_w = 5u16.min(rect.w);
            let avail = rect.w.saturating_sub(label_w);
            let btn_w = if avail >= 16 { 6 } else { 0 };
            let query_w = avail.saturating_sub(btn_w * 2).max(1);
            query_rect = Rect::new(
                rect.x.saturating_add(label_w),
                row0_y,
                query_w.min(avail.max(1)),
                1,
            );
            if btn_w > 0 {
                prev_rect = Rect::new(query_rect.right(), row0_y, btn_w, 1);
                next_rect = Rect::new(prev_rect.right(), row0_y, btn_w, 1);
            }
            if self.search.replace_mode && search_h > 1 {
                let row1_y = rect.y + 1;
                let avail1 = rect.w.saturating_sub(label_w);
                let replace_w = if avail1 >= 19 { 9 } else { 0 };
                let all_w = if avail1 >= 19 { 5 } else { 0 };
                let repl_field_w = avail1
                    .saturating_sub(replace_w + all_w)
                    .max(1)
                    .min(avail1.max(1));
                replace_rect = Rect::new(rect.x.saturating_add(label_w), row1_y, repl_field_w, 1);
                if replace_w > 0 {
                    replace_btn = Rect::new(replace_rect.right(), row1_y, replace_w, 1);
                    all_btn = Rect::new(replace_btn.right(), row1_y, all_w, 1);
                }
            }
        }
        EditorLayout {
            rect,
            search_bar,
            search_query: query_rect,
            search_replace: replace_rect,
            search_prev: prev_rect,
            search_next: next_rect,
            search_replace_btn: replace_btn,
            search_all_btn: all_btn,
            gutter,
            code_area,
            bp_x,
            fold_x,
            line_no_x,
            line_no_w,
        }
    }

    // ------------------------------------------------------------- rendering

    /// Render the editor into `rect`.
    ///
    /// `ticks` drives cursor blinking (see
    /// [`CodeEditorOptions::blink_half_period`]).
    pub fn render(
        &mut self,
        view: &mut View<'_>,
        rect: Rect,
        lang: &dyn CodeLanguage,
        style: &CodeEditorStyle,
        ticks: u64,
    ) -> EditorMetrics {
        self.ticks = ticks;
        let layout = self.layout(rect);
        self.viewport_rows = layout.code_area.h;
        self.viewport_cols = layout.code_area.w;
        if rect.is_empty() {
            return EditorMetrics {
                rect,
                cursor: self.cursor(),
                viewport_rows: 0,
                viewport_cols: 0,
                ..EditorMetrics::default()
            };
        }
        if self.needs_language_refresh {
            self.refresh_language_internal(lang, false);
        }
        self.ensure_folds(lang);
        self.ensure_highlight(lang);
        if self.scroll_to_cursor {
            self.ensure_cursor_visible_basic();
        }
        let visible = self.visible_lines_with();
        let max_scroll = visible.len().saturating_sub(layout.code_area.h as usize);
        self.scroll_row = self.scroll_row.min(max_scroll);

        view.fill_char(rect, ' ', style.background);
        if self.search.open && !layout.search_bar.is_empty() {
            self.render_search_bar(view, &layout, style, ticks);
        }
        if !layout.gutter.is_empty() {
            view.fill_char(layout.gutter, ' ', style.gutter);
        }

        let cursor_line = self.cursor().line as usize - 1;
        let cursor_rect = self.cursor_screen_rect_with(&layout, &visible);
        let rows = layout.code_area.h as usize;
        for row in 0..rows {
            let Some(&line_idx) = visible.get(self.scroll_row + row) else {
                break;
            };
            let y = layout.code_area.y + row as u16;
            let line_no = line_idx as u32 + 1;
            let active = line_idx == cursor_line;
            let is_debug = self.debug_line == Some(line_no);
            let is_issue = self.line_has_issue(line_no);

            // Row backgrounds.
            let row_bg = if is_debug {
                Some(style.debug_line)
            } else if is_issue {
                Some(style.issue_line)
            } else if active {
                Some(style.active_line)
            } else {
                None
            };
            if let Some(bg) = row_bg
                && !layout.code_area.is_empty()
            {
                view.fill_char(
                    Rect::new(layout.code_area.x, y, layout.code_area.w, 1),
                    ' ',
                    bg,
                );
            }
            if active && !layout.gutter.is_empty() {
                view.fill_char(
                    Rect::new(layout.gutter.x, y, layout.gutter.w, 1),
                    ' ',
                    style.active_gutter,
                );
            }

            // Gutter contents.
            if let Some(bp_x) = layout.bp_x
                && self.breakpoints.contains(&line_no)
            {
                view.print(bp_x, y, "●", style.breakpoint);
            }
            let is_folded = self.collapsed.contains_key(&line_idx);
            let foldable = self
                .fold_ranges
                .get(line_idx)
                .and_then(|range| *range)
                .is_some_and(|(start, end)| start == line_idx && end > line_idx);
            if let Some(fold_x) = layout.fold_x
                && (foldable || is_folded)
            {
                view.print(
                    fold_x,
                    y,
                    if is_folded { "▸" } else { "▾" },
                    style.fold_marker,
                );
            }
            if let Some(line_x) = layout.line_no_x {
                let label = line_no.to_string();
                let st = if active {
                    style.current_line_number
                } else {
                    style.gutter_text
                };
                view.print_aligned(line_x, y, layout.line_no_w, &label, Align::Right, st);
            }

            // Code text.
            self.render_code_line(view, &layout, y, line_idx, is_folded, active, style);
        }

        // Cursor + IME anchor.
        if !cursor_rect.is_empty() {
            let visible_cursor = self.cursor_visible(ticks);
            if !self.composition.is_empty() {
                let preedit_style = style.text.underline();
                let chars: Vec<char> = self.composition.chars().collect();
                let line0 = cursor_line;
                let (start, end) = self.line_bounds(line0);
                let line_chars: Vec<char> =
                    self.text.chars().skip(start).take(end - start).collect();
                let col = display_col_of_prefix(
                    &line_chars,
                    self.cursor.saturating_sub(start),
                    self.options.tab_width,
                );
                let mut x = cursor_rect.x;
                for ch in chars {
                    if x >= layout.code_area.right() {
                        break;
                    }
                    let w = if ch == '\t' {
                        let rem =
                            (x.saturating_sub(layout.code_area.x)) % self.options.tab_width.max(1);
                        self.options.tab_width.max(1) - rem
                    } else {
                        char_width(ch).max(1)
                    };
                    let mut s = String::new();
                    s.push(if ch == '\t' { ' ' } else { ch });
                    for k in 0..w {
                        if x + k < layout.code_area.right() {
                            view.print(x + k, cursor_rect.y, &s, preedit_style);
                        }
                    }
                    x = x.saturating_add(w);
                }
                let ime_x = x.min(layout.code_area.right().saturating_sub(1));
                view.set_ime_position(ime_x, cursor_rect.y);
                let _ = col;
            } else {
                if visible_cursor {
                    let abs_x = view.abs_rect().x + cursor_rect.x;
                    let abs_y = view.abs_rect().y + cursor_rect.y;
                    let cell = view.buf.cell(abs_x, abs_y);
                    let ch = if cell.ch == '\0' || cell.ch == ' ' {
                        ' '
                    } else {
                        cell.ch
                    };
                    let mut s = String::new();
                    s.push(ch);
                    view.print(cursor_rect.x, cursor_rect.y, &s, style.cursor);
                }
                view.set_ime_position(cursor_rect.x, cursor_rect.y);
            }
        }

        // Completion popup and signature hint.
        if let Some(popup) = self.completion.clone()
            && !layout.rect.is_empty()
        {
            self.render_completion_popup(view, &layout, &cursor_rect, &popup, style);
        } else if let Some(sig) = self.signature.clone()
            && !layout.rect.is_empty()
        {
            self.render_signature(view, &layout, &cursor_rect, &sig, style);
        }

        EditorMetrics {
            rect,
            search_bar: layout.search_bar,
            gutter: layout.gutter,
            code: layout.code_area,
            cursor_rect,
            cursor: self.cursor(),
            viewport_rows: layout.code_area.h,
            viewport_cols: layout.code_area.w,
            scroll_row: self.scroll_row,
            scroll_col: self.scroll_col,
        }
    }

    fn render_search_bar(
        &mut self,
        view: &mut View<'_>,
        layout: &EditorLayout,
        style: &CodeEditorStyle,
        ticks: u64,
    ) {
        let bar = layout.search_bar;
        if bar.is_empty() {
            return;
        }
        view.fill_char(bar, ' ', style.gutter);
        let row0 = bar.y;
        view.print(bar.x, row0, "Find ", style.gutter_text);
        let query_focused = self.search.focus == SearchFocus::Query;
        let query_bg = if query_focused {
            style.active_gutter
        } else {
            style.popup
        };
        if !layout.search_query.is_empty() {
            view.fill_char(layout.search_query, ' ', query_bg);
            let opts = TextInputOptions::default()
                .styles(
                    style.text,
                    style.selection,
                    style.popup_detail,
                    style.cursor,
                )
                .background(query_bg)
                .show_cursor(self.focused && query_focused)
                .blink_half_period(self.options.blink_half_period);
            self.search
                .query
                .render(view, layout.search_query, ticks, &opts);
        }
        if !layout.search_prev.is_empty() {
            view.print(layout.search_prev.x, row0, " Prev ", style.gutter_text);
        }
        if !layout.search_next.is_empty() {
            view.print(layout.search_next.x, row0, " Next ", style.gutter_text);
        }
        if self.search.replace_mode && bar.h > 1 {
            let row1 = bar.y + 1;
            view.print(bar.x, row1, "Repl ", style.gutter_text);
            let replace_focused = self.search.focus == SearchFocus::Replace;
            let repl_bg = if replace_focused {
                style.active_gutter
            } else {
                style.popup
            };
            if !layout.search_replace.is_empty() {
                view.fill_char(layout.search_replace, ' ', repl_bg);
                let opts = TextInputOptions::default()
                    .styles(
                        style.text,
                        style.selection,
                        style.popup_detail,
                        style.cursor,
                    )
                    .background(repl_bg)
                    .show_cursor(self.focused && replace_focused)
                    .blink_half_period(self.options.blink_half_period);
                self.search
                    .replacement
                    .render(view, layout.search_replace, ticks, &opts);
            }
            if !layout.search_replace_btn.is_empty() {
                view.print(
                    layout.search_replace_btn.x,
                    row1,
                    " Replace ",
                    style.gutter_text,
                );
            }
            if !layout.search_all_btn.is_empty() {
                view.print(layout.search_all_btn.x, row1, " All ", style.gutter_text);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_code_line(
        &self,
        view: &mut View<'_>,
        layout: &EditorLayout,
        y: u16,
        line_idx: usize,
        folded: bool,
        _active: bool,
        style: &CodeEditorStyle,
    ) {
        let area = layout.code_area;
        if area.is_empty() {
            return;
        }
        let Some(line_text) = self.line(line_idx) else {
            return;
        };
        let (line_start, _line_end) = self.line_bounds(line_idx);
        let chars: Vec<char> = line_text.chars().collect();
        let spans = self
            .syntax_cache
            .get(line_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let selection = self.selection();
        let search_ranges = self.line_search_ranges(line_idx, line_start, chars.len());
        let mut display_col = 0u16;
        let mut span_idx = 0usize;
        let mut search_idx = 0usize;
        let tab_width = self.options.tab_width.max(1);
        for (i, &ch) in chars.iter().enumerate() {
            let width = if ch == '\t' {
                tab_width - (display_col % tab_width)
            } else {
                char_width(ch)
            };
            let char_style = if width == 0 {
                continue;
            } else if ch == '\t' {
                style.text
            } else {
                while span_idx < spans.len() && spans[span_idx].end as usize <= i {
                    span_idx += 1;
                }
                if let Some(span) = spans.get(span_idx)
                    && span.start as usize <= i
                    && i < span.end as usize
                {
                    style.syntax.style(span.kind)
                } else {
                    style.text
                }
            };
            let mut st = char_style;
            let global = line_start + i;
            if let Some((sel_start, sel_end)) = selection
                && global >= sel_start
                && global < sel_end
            {
                st = merge_overlay(st, style.selection);
            }
            while search_idx < search_ranges.len() && search_ranges[search_idx].1 <= i {
                search_idx += 1;
            }
            if let Some(&(s, e, current)) = search_ranges.get(search_idx)
                && i >= s
                && i < e
            {
                st = merge_overlay(
                    st,
                    if current {
                        style.search_match_current
                    } else {
                        style.search_match
                    },
                );
            }
            if display_col + width > self.scroll_col && display_col < self.scroll_col + area.w {
                let rel = display_col.saturating_sub(self.scroll_col);
                let x = area.x + rel;
                if ch == '\t' {
                    for k in 0..width {
                        if x + k < area.right() {
                            view.print(x + k, y, " ", st);
                        }
                    }
                } else {
                    let mut buf = [0u8; 4];
                    let text = ch.encode_utf8(&mut buf);
                    let max_x = area.right();
                    if x < max_x {
                        if width > 1 && x + width > max_x {
                            for k in 0..max_x.saturating_sub(x) {
                                view.print(x + k, y, " ", st);
                            }
                        } else {
                            view.print(x, y, text, st);
                        }
                    }
                }
            }
            display_col = display_col.saturating_add(width);
            if display_col >= self.scroll_col.saturating_add(area.w) {
                break;
            }
        }
        if folded {
            let x = area.x + display_col.saturating_sub(self.scroll_col);
            if x < area.right() && display_col >= self.scroll_col {
                view.print(x, y, "…", style.fold_placeholder);
            }
        }
    }

    fn line_search_ranges(
        &self,
        _line_idx: usize,
        line_start: usize,
        line_len: usize,
    ) -> Vec<(usize, usize, bool)> {
        if !self.search.open || self.search.matches.is_empty() {
            return Vec::new();
        }
        let line_end = line_start + line_len;
        let mut out = Vec::new();
        for (idx, m) in self.search.matches.iter().enumerate() {
            if m.end <= line_start || m.start >= line_end {
                continue;
            }
            let s = m.start.saturating_sub(line_start);
            let e = m.end.min(line_end).saturating_sub(line_start);
            if s < e {
                out.push((s, e, self.search.current == Some(idx)));
            }
        }
        out
    }

    fn cursor_screen_rect_with(&self, layout: &EditorLayout, visible: &[usize]) -> Rect {
        let area = layout.code_area;
        if area.is_empty() {
            return Rect::default();
        }
        let cursor_line = self.cursor().line as usize - 1;
        let Some(row) = visible
            .iter()
            .enumerate()
            .find(|&(_, &line)| line == cursor_line)
            .map(|(row, _)| row)
        else {
            return Rect::default();
        };
        if row < self.scroll_row || row >= self.scroll_row + area.h as usize {
            return Rect::default();
        }
        let col = self.display_col_at_cursor();
        if col < self.scroll_col || col >= self.scroll_col.saturating_add(area.w) {
            return Rect::default();
        }
        let x = area.x + (col - self.scroll_col);
        let y = area.y + (row - self.scroll_row) as u16;
        Rect::new(x, y, 1, 1)
    }

    /// Cursor cell rectangle for a given editor `rect` in the same coordinate
    /// space passed to [`Self::render`]. Empty when the cursor is scrolled out
    /// of view.
    pub fn cursor_rect(&self, rect: Rect) -> Rect {
        let layout = self.layout(rect);
        let visible = self.visible_lines_with();
        self.cursor_screen_rect_with(&layout, &visible)
    }

    fn render_completion_popup(
        &self,
        view: &mut View<'_>,
        layout: &EditorLayout,
        cursor_rect: &Rect,
        popup: &CompletionPopup,
        style: &CodeEditorStyle,
    ) {
        let items = &popup.result.items;
        if items.is_empty() || layout.rect.is_empty() {
            return;
        }
        let height = (items.len() as u16).min(8).min(layout.rect.h.max(1));
        if height == 0 {
            return;
        }
        let label_w = items
            .iter()
            .map(|item| text_width(&item.label))
            .max()
            .unwrap_or(0);
        let detail_w = items
            .iter()
            .filter(|item| !item.detail.is_empty())
            .map(|item| text_width(&item.detail) + 2)
            .max()
            .unwrap_or(0);
        let width = (label_w + detail_w + 2).max(10).min(layout.rect.w.max(1));
        let x = if cursor_rect.is_empty() {
            layout.rect.x
        } else {
            cursor_rect.x.min(layout.rect.right().saturating_sub(width))
        };
        let x = x.max(layout.rect.x);
        let y = if cursor_rect.is_empty() {
            layout.rect.y
        } else if cursor_rect.bottom() + height <= layout.rect.bottom() {
            cursor_rect.bottom()
        } else {
            cursor_rect.y.saturating_sub(height).max(layout.rect.y)
        };
        let popup_rect = Rect::new(x, y, width, height);
        view.fill_char(popup_rect, ' ', style.popup);
        let start = if popup.selected >= height as usize {
            popup.selected + 1 - height as usize
        } else {
            0
        };
        for row in 0..height as usize {
            let idx = start + row;
            let Some(item) = items.get(idx) else {
                break;
            };
            let row_rect = Rect::new(popup_rect.x, popup_rect.y + row as u16, width, 1);
            if idx == popup.selected {
                view.fill_char(row_rect, ' ', style.popup_selected);
            }
            let base_style = if idx == popup.selected {
                style.popup_selected
            } else {
                style.popup
            };
            let label = format!(" {}", item.label);
            view.print_clipped(row_rect.x, row_rect.y, width, &label, base_style);
            if !item.detail.is_empty() {
                let detail_x = row_rect.x + label_w + 2;
                if detail_x < row_rect.right() {
                    view.print_clipped(
                        detail_x,
                        row_rect.y,
                        row_rect.right().saturating_sub(detail_x),
                        &item.detail,
                        style.popup_detail,
                    );
                }
            }
        }
    }

    fn render_signature(
        &self,
        view: &mut View<'_>,
        layout: &EditorLayout,
        cursor_rect: &Rect,
        sig: &SignatureHelp,
        style: &CodeEditorStyle,
    ) {
        let mut text = String::new();
        text.push_str(&sig.name);
        text.push('(');
        for (i, arg) in sig.args.iter().enumerate() {
            if i > 0 {
                text.push_str(", ");
            }
            text.push_str(arg);
        }
        text.push(')');
        let width = text_width(&text).saturating_add(2).max(4);
        let width = width.min(layout.rect.w.max(1));
        let x = if cursor_rect.is_empty() {
            layout.rect.x
        } else {
            cursor_rect.x.min(layout.rect.right().saturating_sub(width))
        };
        let x = x.max(layout.rect.x);
        let y = if cursor_rect.is_empty() {
            layout.rect.y
        } else if cursor_rect.bottom() < layout.rect.bottom() {
            cursor_rect.bottom()
        } else {
            cursor_rect.y.saturating_sub(1).max(layout.rect.y)
        };
        let rect = Rect::new(x, y, width, 1);
        view.fill_char(rect, ' ', style.signature);
        view.print(rect.x + 1, rect.y, &sig.name, style.signature);
        let mut cx = rect.x + 1 + text_width(&sig.name);
        view.print(cx, rect.y, "(", style.signature);
        cx += 1;
        for (i, arg) in sig.args.iter().enumerate() {
            if i > 0 {
                view.print_clipped(
                    cx,
                    rect.y,
                    rect.right().saturating_sub(cx),
                    ", ",
                    style.signature,
                );
                cx += 2;
            }
            let active = i == sig.active;
            let st = if active {
                style.signature.bold().underline()
            } else {
                style.signature
            };
            view.print_clipped(cx, rect.y, rect.right().saturating_sub(cx), arg, st);
            cx += text_width(arg);
        }
        if cx < rect.right() {
            view.print(cx, rect.y, ")", style.signature);
        }
    }

    // ------------------------------------------------------------- mouse input

    /// Handle one mouse event against `area` (same coordinate space as
    /// [`Self::render`]). Emitted events are queued for [`Self::drain_events`].
    pub fn handle_mouse(
        &mut self,
        area: Rect,
        event: MouseEvent,
        lang: &dyn CodeLanguage,
    ) -> EditorOutcome {
        let before = self.marker();
        let layout = self.layout(area);
        if area.is_empty() {
            return EditorOutcome::default();
        }
        let mut handled = false;

        // Wheel scrolling anywhere in the editor.
        match event.kind {
            MouseKind::ScrollUp | MouseKind::ScrollDown if area.contains(event.x, event.y) => {
                let step = if event.shift { WHEEL_COLS } else { WHEEL_LINES };
                if event.shift {
                    if matches!(event.kind, MouseKind::ScrollUp) {
                        self.scroll_col = self.scroll_col.saturating_sub(step as u16);
                    } else {
                        self.scroll_col = self.scroll_col.saturating_add(step as u16);
                    }
                } else if matches!(event.kind, MouseKind::ScrollUp) {
                    self.scroll_row = self.scroll_row.saturating_sub(step);
                } else {
                    self.scroll_row = self.scroll_row.saturating_add(step);
                }
                handled = true;
            }
            MouseKind::ScrollLeft | MouseKind::ScrollRight if area.contains(event.x, event.y) => {
                if matches!(event.kind, MouseKind::ScrollLeft) {
                    self.scroll_col = self.scroll_col.saturating_sub(WHEEL_COLS as u16);
                } else {
                    self.scroll_col = self.scroll_col.saturating_add(WHEEL_COLS as u16);
                }
                handled = true;
            }
            _ => {}
        }
        if handled {
            self.last_activity = self.ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }

        // Search bar interactions.
        if self.search.open && layout.search_bar.contains(event.x, event.y) {
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                if layout.search_query.contains(event.x, event.y) {
                    self.search.focus = SearchFocus::Query;
                    handled = true;
                } else if layout.search_replace.contains(event.x, event.y) {
                    self.search.focus = SearchFocus::Replace;
                    handled = true;
                } else if layout.search_prev.contains(event.x, event.y) {
                    self.search_prev();
                    handled = true;
                } else if layout.search_next.contains(event.x, event.y) {
                    self.search_next();
                    handled = true;
                } else if layout.search_replace_btn.contains(event.x, event.y) {
                    self.replace_current();
                    handled = true;
                } else if layout.search_all_btn.contains(event.x, event.y) {
                    self.replace_all();
                    handled = true;
                } else {
                    handled = true;
                }
            }
            self.last_activity = self.ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled,
                changed: self.revision != before.0,
            };
        }

        // Completion popup click.
        if let Some(popup) = self.completion.clone() {
            let visible = self.visible_lines_with();
            let cursor_rect = self.cursor_screen_rect_with(&layout, &visible);
            if let Some(popup_rect) = self.completion_popup_rect(&layout, &cursor_rect, &popup)
                && popup_rect.contains(event.x, event.y)
                && matches!(event.kind, MouseKind::Down(MouseButton::Left))
            {
                let start = if popup.selected >= popup_rect.h as usize {
                    popup.selected + 1 - popup_rect.h as usize
                } else {
                    0
                };
                let row = (event.y - popup_rect.y) as usize;
                let idx = start + row;
                if idx < popup.result.items.len() {
                    self.accept_completion(lang, idx);
                }
                self.last_activity = self.ticks;
                self.emit_diff(before);
                return EditorOutcome {
                    handled: true,
                    changed: self.revision != before.0,
                };
            }
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                self.completion = None;
                self.needs_language_refresh = false;
            }
        }

        self.ensure_folds(lang);
        let visible = self.visible_lines_with();

        // Gutter clicks.
        if !layout.gutter.is_empty() && layout.gutter.contains(event.x, event.y) {
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                let row = (event.y - layout.gutter.y) as usize;
                if let Some(&line_idx) = visible.get(self.scroll_row + row) {
                    let line = line_idx as u32 + 1;
                    if layout.bp_x == Some(event.x) {
                        self.toggle_breakpoint(line);
                        handled = true;
                    } else if layout.fold_x == Some(event.x) {
                        handled = self.toggle_fold(line, lang);
                    } else {
                        let (line_start, _) = self.line_bounds(line_idx);
                        self.cursor = line_start;
                        self.anchor = None;
                        self.preferred_col = None;
                        self.last_edit = None;
                        self.needs_language_refresh = true;
                        handled = true;
                    }
                }
            }
            self.last_activity = self.ticks;
            if handled {
                self.refresh_language_internal(lang, false);
                self.emit_diff(before);
            }
            return EditorOutcome {
                handled,
                changed: self.revision != before.0,
            };
        }

        // Code area selection / cursor placement.
        if layout.code_area.contains(event.x, event.y) || matches!(event.kind, MouseKind::Drag(_)) {
            match event.kind {
                MouseKind::Down(MouseButton::Left) => {
                    let idx = self.index_at_screen(&layout, &visible, event.x, event.y);
                    self.dragging = true;
                    self.preferred_col = None;
                    self.last_edit = None;
                    if event.clicks >= 2 {
                        self.select_word_at(idx);
                        self.dragging = false;
                    } else {
                        self.cursor = idx;
                        self.anchor = None;
                    }
                    self.needs_language_refresh = true;
                    handled = true;
                }
                MouseKind::Drag(MouseButton::Left) if self.dragging => {
                    let idx = self.index_at_screen(&layout, &visible, event.x, event.y);
                    if self.anchor.is_none() {
                        self.anchor = Some(self.cursor);
                    }
                    self.cursor = idx;
                    self.preferred_col = None;
                    self.last_edit = None;
                    self.needs_language_refresh = true;
                    handled = true;
                }
                MouseKind::Up(MouseButton::Left) if self.dragging => {
                    self.dragging = false;
                    handled = true;
                }
                _ => {}
            }
        }
        if handled {
            self.last_activity = self.ticks;
            self.ensure_cursor_visible_basic();
            if !matches!(event.kind, MouseKind::Drag(_)) {
                self.refresh_language_internal(lang, false);
            }
            self.emit_diff(before);
        }
        EditorOutcome {
            handled,
            changed: self.revision != before.0,
        }
    }

    fn completion_popup_rect(
        &self,
        layout: &EditorLayout,
        cursor_rect: &Rect,
        popup: &CompletionPopup,
    ) -> Option<Rect> {
        let items = &popup.result.items;
        if items.is_empty() || layout.rect.is_empty() {
            return None;
        }
        let height = (items.len() as u16).min(8).min(layout.rect.h.max(1));
        if height == 0 {
            return None;
        }
        let label_w = items
            .iter()
            .map(|item| text_width(&item.label))
            .max()
            .unwrap_or(0);
        let detail_w = items
            .iter()
            .filter(|item| !item.detail.is_empty())
            .map(|item| text_width(&item.detail) + 2)
            .max()
            .unwrap_or(0);
        let width = (label_w + detail_w + 2).max(10).min(layout.rect.w.max(1));
        let x = if cursor_rect.is_empty() {
            layout.rect.x
        } else {
            cursor_rect.x.min(layout.rect.right().saturating_sub(width))
        };
        let x = x.max(layout.rect.x);
        let y = if cursor_rect.is_empty() {
            layout.rect.y
        } else if cursor_rect.bottom() + height <= layout.rect.bottom() {
            cursor_rect.bottom()
        } else {
            cursor_rect.y.saturating_sub(height).max(layout.rect.y)
        };
        Some(Rect::new(x, y, width, height))
    }

    fn index_at_screen(&self, layout: &EditorLayout, visible: &[usize], x: u16, y: u16) -> usize {
        let area = layout.code_area;
        if area.is_empty() || visible.is_empty() {
            return self.cursor.min(self.char_len);
        }
        let clamped_y = y.clamp(area.y, area.bottom().saturating_sub(1));
        let row = (clamped_y - area.y) as usize;
        let visible_idx = (self.scroll_row + row).min(visible.len() - 1);
        let line_idx = visible[visible_idx];
        let target_col = if x < area.x {
            self.scroll_col
        } else {
            self.scroll_col
                .saturating_add((x - area.x).min(area.w.saturating_sub(1)))
        };
        let (start, end) = self.line_bounds(line_idx);
        let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
        let off = char_offset_for_display_col(&chars, target_col, self.options.tab_width);
        start + off
    }

    fn select_word_at(&mut self, index: usize) {
        let chars: Vec<char> = self.text.chars().collect();
        if chars.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return;
        }
        let idx = index.min(chars.len());
        let ch = if idx < chars.len() {
            chars[idx]
        } else {
            chars[chars.len() - 1]
        };
        if is_word_char(ch) {
            let mut start = idx.min(chars.len() - 1);
            while start > 0 && is_word_char(chars[start - 1]) {
                start -= 1;
            }
            let mut end = start;
            while end < chars.len() && is_word_char(chars[end]) {
                end += 1;
            }
            self.anchor = Some(start);
            self.cursor = end;
        } else {
            self.anchor = Some(idx.min(chars.len()));
            self.cursor = (idx + 1).min(chars.len());
        }
    }
}

/// Resolved editor layout in view coordinates.
#[derive(Clone, Copy, Debug, Default)]
struct EditorLayout {
    rect: Rect,
    search_bar: Rect,
    search_query: Rect,
    search_replace: Rect,
    search_prev: Rect,
    search_next: Rect,
    search_replace_btn: Rect,
    search_all_btn: Rect,
    gutter: Rect,
    code_area: Rect,
    bp_x: Option<u16>,
    fold_x: Option<u16>,
    line_no_x: Option<u16>,
    line_no_w: u16,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::color::Color;
    use crate::style::Mods;

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    fn ctrl(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: true,
            alt: false,
            shift: false,
        }
    }

    fn alt(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            ctrl: false,
            alt: true,
            shift: false,
        }
    }

    fn mouse(x: u16, y: u16, kind: MouseKind, clicks: u8) -> MouseEvent {
        MouseEvent {
            x,
            y,
            x_frac: 0,
            y_frac: 0,
            kind,
            clicks,
            ctrl: false,
            alt: false,
            shift: false,
            wheel_x: 0,
            wheel_y: 0,
        }
    }

    fn render(
        editor: &mut CodeEditorState,
        lang: &dyn CodeLanguage,
        w: u16,
        h: u16,
        ticks: u64,
    ) -> (Buffer, EditorMetrics) {
        let mut buf = Buffer::new(w, h);
        let style = CodeEditorStyle::dark();
        let metrics = {
            let mut view = buf.view();
            editor.render(&mut view, Rect::new(0, 0, w, h), lang, &style, ticks)
        };
        (buf, metrics)
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        let mut out = String::new();
        for x in 0..buf.width() {
            let c = buf.cell(x, y);
            if c.ch != '\0' {
                out.push(c.ch);
            }
        }
        out.trim_end().to_string()
    }

    struct TestLanguage;

    impl CodeLanguage for TestLanguage {
        fn name(&self) -> &str {
            "test"
        }

        fn highlight(&self, text: &str) -> Vec<Vec<SyntaxSpan>> {
            SimpleLanguage::new(["fn", "on"])
                .with_name("test")
                .highlight(text)
        }

        fn completions(&self, ctx: &CompletionContext<'_>) -> Option<CompletionResult> {
            let chars: Vec<char> = ctx.text.chars().collect();
            if ctx.explicit {
                let start = ctx.caret.saturating_sub(2).min(ctx.caret);
                return Some(CompletionResult::new(
                    start,
                    ctx.caret,
                    vec![
                        CompletionItem::new("print", "print()").detail("builtin"),
                        CompletionItem::new("println", "println()").detail("builtin"),
                    ],
                ));
            }
            if ctx.caret >= 2
                && chars.get(ctx.caret - 2) == Some(&'p')
                && chars.get(ctx.caret - 1) == Some(&'r')
            {
                return Some(CompletionResult::new(
                    ctx.caret - 2,
                    ctx.caret,
                    vec![
                        CompletionItem::new("print", "print()")
                            .detail("builtin")
                            .caret(6),
                        CompletionItem::new("println", "println()").detail("builtin"),
                    ],
                ));
            }
            None
        }

        fn signature(&self, ctx: &SignatureContext<'_>) -> Option<SignatureHelp> {
            if ctx.text.contains("print(") {
                Some(SignatureHelp::new("print", ["value", "extra"], 1))
            } else {
                None
            }
        }

        fn outline(&self, text: &str) -> Vec<OutlineItem> {
            text.lines()
                .enumerate()
                .filter_map(|(i, line)| {
                    let trimmed = line.trim_start();
                    if trimmed.starts_with("fn ") {
                        Some(OutlineItem::new(
                            trimmed
                                .trim_start_matches("fn ")
                                .trim_end_matches('{')
                                .trim(),
                            OutlineKind::Function,
                            i as u32 + 1,
                            1,
                        ))
                    } else if trimmed.starts_with("on ") {
                        Some(OutlineItem::new(
                            trimmed.trim_end_matches('{').trim(),
                            OutlineKind::Handler,
                            i as u32 + 1,
                            1,
                        ))
                    } else {
                        None
                    }
                })
                .collect()
        }

        fn snippets(&self) -> &[Snippet] {
            use std::sync::OnceLock;
            static SNIPPETS: OnceLock<Vec<Snippet>> = OnceLock::new();
            SNIPPETS.get_or_init(|| {
                vec![Snippet {
                    label: "on timer".into(),
                    detail: "timer handler".into(),
                    insert: "on timer 100 {\n    \n}".into(),
                    caret: 0,
                }]
            })
        }
    }

    #[test]
    fn editing_undo_redo_selection_and_coalescing() {
        let mut editor = CodeEditorState::with_text("abc\ndef");
        assert_eq!(editor.line_count(), 2);
        assert_eq!(editor.line(0), Some("abc"));
        assert_eq!(editor.line(1), Some("def"));
        assert_eq!(editor.cursor(), LineCol::new(1, 1));

        editor.set_cursor_index(3);
        assert_eq!(editor.cursor(), LineCol::new(1, 4));
        editor.insert_text("\nX");
        assert_eq!(editor.text(), "abc\nX\ndef");
        assert_eq!(editor.cursor(), LineCol::new(2, 2));
        assert!(editor.undo());
        assert_eq!(editor.text(), "abc\ndef");
        assert!(editor.redo());
        assert_eq!(editor.text(), "abc\nX\ndef");

        // Selection, copy/cut/paste and range replacement.
        editor.select_range(0, 3);
        assert_eq!(editor.selected_text(), Some("abc"));
        assert_eq!(editor.copy_selection().as_deref(), Some("abc"));
        assert_eq!(editor.cut_selection().as_deref(), Some("abc"));
        assert_eq!(editor.text(), "\nX\ndef");
        editor.paste("ZZ");
        assert_eq!(editor.text(), "ZZ\nX\ndef");
        editor.replace_range(0, 2, "Q");
        assert_eq!(editor.text(), "Q\nX\ndef");

        // Consecutive character typing is coalesced into one undo group.
        let mut editor = CodeEditorState::with_text("");
        let lang = SimpleLanguage::new(["let"]);
        editor.handle_key(key(Key::Char('a')), 0, &lang);
        editor.handle_key(key(Key::Char('b')), 1, &lang);
        assert_eq!(editor.text(), "ab");
        assert!(editor.undo());
        assert_eq!(editor.text(), "");
        assert!(editor.redo());
        assert_eq!(editor.text(), "ab");

        // Line/column conversion handles a trailing empty line.
        let editor = CodeEditorState::with_text("a\n");
        assert_eq!(editor.line_count(), 2);
        assert_eq!(editor.line_col_at(2), LineCol::new(2, 1));
        assert_eq!(editor.char_index_at(LineCol::new(2, 1)), 2);
    }

    #[test]
    fn enter_auto_indent_tab_comment_and_line_operations() {
        let lang = SimpleLanguage::new(["on", "start", "let"]);
        let mut editor = CodeEditorState::with_text("on start {\n}");
        editor.set_cursor_index(10);
        editor.handle_key(key(Key::Enter), 0, &lang);
        assert_eq!(editor.text(), "on start {\n    \n}");
        assert_eq!(editor.cursor(), LineCol::new(2, 5));
        // Backspace on leading indentation removes one indent level.
        editor.handle_key(key(Key::Backspace), 1, &lang);
        assert_eq!(editor.text(), "on start {\n\n}");

        // Auto-pair and skip-over closing bracket.
        let mut editor = CodeEditorState::with_text("");
        editor.handle_key(key(Key::Char('(')), 0, &lang);
        assert_eq!(editor.text(), "()");
        assert_eq!(editor.cursor(), LineCol::new(1, 2));
        editor.handle_key(key(Key::Char(')')), 1, &lang);
        assert_eq!(editor.text(), "()");
        assert_eq!(editor.cursor(), LineCol::new(1, 3));
        editor.set_cursor_index(1);
        editor.handle_key(key(Key::Backspace), 2, &lang);
        assert_eq!(editor.text(), "");

        // Tab inserts spaces to the next tab stop; selected lines indent/outdent.
        let mut editor = CodeEditorState::with_text("a\nb\nc");
        editor.select_range(0, 5);
        editor.handle_key(key(Key::Tab), 0, &lang);
        assert_eq!(editor.text(), "    a\n    b\n    c");
        editor.handle_key(key(Key::BackTab), 1, &lang);
        assert_eq!(editor.text(), "a\nb\nc");
        editor.set_cursor_index(0);
        editor.handle_key(key(Key::Tab), 2, &lang);
        assert_eq!(editor.text(), "    a\nb\nc");

        // Comment toggle.
        let mut editor = CodeEditorState::with_text("let x = 1;");
        editor.handle_key(ctrl(Key::Char('/')), 0, &lang);
        assert_eq!(editor.text(), "// let x = 1;");
        editor.handle_key(ctrl(Key::Char('/')), 1, &lang);
        assert_eq!(editor.text(), "let x = 1;");

        // Move and duplicate lines.
        let mut editor = CodeEditorState::with_text("one\ntwo\nthree");
        editor.set_cursor_index(1); // line 1
        editor.handle_key(alt(Key::Down), 0, &lang);
        assert_eq!(editor.text(), "two\none\nthree");
        editor.handle_key(alt(Key::Up), 1, &lang);
        assert_eq!(editor.text(), "one\ntwo\nthree");
        let dup = KeyEvent {
            key: Key::Down,
            ctrl: false,
            alt: true,
            shift: true,
        };
        editor.handle_key(dup, 2, &lang);
        assert_eq!(editor.text(), "one\none\ntwo\nthree");
    }

    #[test]
    fn simple_language_highlight_and_brace_folding() {
        let lang = SimpleLanguage::new(["let", "if", "return"]).with_name("simple");
        let spans = lang.highlight("let x = 0x1F + foo(1.5); // hi\n/* a\nb */ print(\"s\")");
        assert_eq!(spans.len(), 3);
        assert!(
            spans[0]
                .iter()
                .any(|s| s.kind == SyntaxKind::Keyword && s.start == 0 && s.end == 3)
        );
        assert!(
            spans[0]
                .iter()
                .any(|s| s.kind == SyntaxKind::Number && s.start == 8 && s.end == 12)
        );
        assert!(
            spans[0]
                .iter()
                .any(|s| s.kind == SyntaxKind::Function && s.start == 15 && s.end == 18)
        );
        assert!(spans[0].iter().any(|s| s.kind == SyntaxKind::Comment));
        assert!(spans[1].iter().any(|s| s.kind == SyntaxKind::Comment));
        assert!(spans[2].iter().any(|s| s.kind == SyntaxKind::Comment));
        assert!(spans[2].iter().any(|s| s.kind == SyntaxKind::String));

        let text = "on start {\n    let x = 1;\n}\nnext\n";
        assert_eq!(brace_fold_range(text, 1), Some((1, 3)));
        assert_eq!(brace_fold_range(text, 2), None);
        assert_eq!(
            brace_fold_range("fn f() {\n  let s = \"}\";\n  // }\n}\n", 1),
            Some((1, 4))
        );

        let mut editor = CodeEditorState::with_text(text);
        assert!(editor.toggle_fold(1, &lang));
        assert_eq!(editor.folded_lines(), vec![0]);
        let (buf, _) = render(&mut editor, &lang, 30, 6, 0);
        // Folded line 2/3 are hidden; line 4 moves up and a placeholder is shown.
        let rows: Vec<String> = (0..4).map(|y| row_text(&buf, y)).collect();
        assert!(rows[0].contains("on start {"));
        assert!(rows[0].contains('…'));
        assert!(rows[1].contains("next"));
        assert!(!rows.iter().any(|r| r.contains("let x")));
        assert!(editor.toggle_fold(1, &lang));
        assert!(editor.folded_lines().is_empty());
    }

    #[test]
    fn search_replace_and_options() {
        let mut editor = CodeEditorState::with_text("foo Foo food\nFOO");
        editor.set_search_query("foo");
        assert_eq!(editor.search_matches().len(), 4);
        editor.set_search_options(SearchOptions {
            case_sensitive: true,
            whole_word: false,
        });
        assert_eq!(editor.search_matches().len(), 2); // foo and foo in food
        editor.set_search_options(SearchOptions {
            case_sensitive: false,
            whole_word: true,
        });
        assert_eq!(editor.search_matches().len(), 3); // foo, Foo, FOO
        editor.set_search_options(SearchOptions::default());

        editor.open_search(true);
        assert!(editor.search_open());
        editor.set_search_replacement("bar");
        assert!(editor.search_next());
        assert_eq!(editor.selected_text(), Some("foo"));
        assert!(editor.replace_current());
        assert_eq!(editor.text(), "bar Foo food\nFOO");
        assert_eq!(editor.replace_all(), 3);
        assert_eq!(editor.text(), "bar bar bard\nbar");
        editor.close_search();
        assert!(!editor.search_open());
        assert!(editor.search_matches().is_empty());

        let (buf, _) = render(&mut editor, &SimpleLanguage::default(), 40, 4, 0);
        assert!(row_text(&buf, 0).contains("bar bar bard"));
    }

    #[test]
    fn completion_popup_signature_and_snippets() {
        let lang = TestLanguage;
        let mut editor = CodeEditorState::with_text("p");
        editor.set_cursor_index(1);
        editor.handle_key(key(Key::Char('r')), 0, &lang);
        assert_eq!(editor.text(), "pr");
        assert_eq!(editor.completion_items().map(|i| i.len()), Some(2));
        assert_eq!(editor.completion_selected(), Some(0));
        // Down selects the second item, Up back to first.
        editor.handle_key(key(Key::Down), 1, &lang);
        assert_eq!(editor.completion_selected(), Some(1));
        editor.handle_key(key(Key::Up), 2, &lang);
        assert_eq!(editor.completion_selected(), Some(0));
        editor.handle_key(key(Key::Enter), 3, &lang);
        assert_eq!(editor.text(), "print()");
        assert_eq!(editor.cursor(), LineCol::new(1, 7));
        assert!(editor.completion_items().is_none());
        assert!(editor.signature().is_some());
        let events = editor.drain_events();
        assert!(events.contains(&EditorEvent::CompletionAccepted));

        // Explicit Alt+/ opens the list and Escape closes it without reopening.
        editor.set_text("", true);
        editor.handle_key(alt(Key::Char('/')), 4, &lang);
        assert!(editor.completion_items().is_some());
        editor.handle_key(key(Key::Esc), 5, &lang);
        assert!(editor.completion_items().is_none());
        let (_, _) = render(&mut editor, &lang, 30, 6, 6);
        assert!(editor.completion_items().is_none());

        // Outline, snippets and snippet insertion.
        let mut editor = CodeEditorState::with_text("fn helper() {\n}\non start {\n}\n");
        let outline = editor.outline(&lang);
        assert_eq!(outline.len(), 2);
        assert_eq!(outline[0].kind, OutlineKind::Function);
        assert_eq!(outline[1].kind, OutlineKind::Handler);
        let snippet = &editor.snippets(&lang)[0];
        editor.set_cursor_index(0);
        editor.apply_snippet(snippet);
        assert!(editor.text().starts_with("on timer 100 {"));
        assert_eq!(editor.cursor(), LineCol::new(1, 1));
    }

    #[test]
    fn breakpoints_diagnostics_debug_issue_and_render() {
        let lang = SimpleLanguage::new(["on", "start"]);
        let mut editor = CodeEditorState::with_text("on start {\n    print(1);\n}\n");
        editor.set_breakpoints(&[2]);
        assert_eq!(editor.breakpoints(), vec![2]);
        assert_eq!(editor.cursor().line, 1);
        editor.handle_key(key(Key::F(9)), 0, &lang);
        assert!(editor.is_breakpoint(1));
        assert!(
            editor
                .drain_events()
                .contains(&EditorEvent::BreakpointToggled(1))
        );

        editor.set_debug_line(Some(1));
        editor.set_diagnostics(vec![Diagnostic::error(2, Some(5), "boom")]);
        editor.set_issue_line(Some(2));
        let style = CodeEditorStyle::dark();
        let (buf, metrics) = render(&mut editor, &lang, 40, 8, 0);
        assert!(row_text(&buf, 0).contains("on start {"));
        assert_eq!(buf.cell(0, 0).ch, '●');
        assert_eq!(buf.cell(metrics.code.x, 0).style.bg, style.debug_line.bg);
        assert_eq!(buf.cell(metrics.code.x, 1).style.bg, style.issue_line.bg);
        assert!(row_text(&buf, 1).contains("print(1);"));
        assert!(row_text(&buf, 2).contains('}'));

        editor.set_diagnostics(Vec::new());
        editor.set_issue_line(None);
        editor.set_debug_line(None);
        editor.reveal(2, 5);
        assert_eq!(editor.cursor(), LineCol::new(2, 5));
        let rect = editor.cursor_rect(Rect::new(0, 0, 40, 8));
        assert!(!rect.is_empty());
    }

    #[test]
    fn mouse_selection_gutter_and_wheel() {
        let lang = SimpleLanguage::new(["if"]);
        let mut editor = CodeEditorState::with_text("hello world\nif x {\n    y();\n}\nend");
        let (_, metrics) = render(&mut editor, &lang, 40, 8, 0);
        let code_x = metrics.code.x;
        let y = metrics.code.y;

        // Click between characters positions the cursor.
        let down = mouse(code_x + 6, y, MouseKind::Down(MouseButton::Left), 1);
        editor.handle_mouse(Rect::new(0, 0, 40, 8), down, &lang);
        assert_eq!(editor.cursor(), LineCol::new(1, 7));
        let drag = mouse(code_x + 10, y, MouseKind::Drag(MouseButton::Left), 0);
        editor.handle_mouse(Rect::new(0, 0, 40, 8), drag, &lang);
        assert_eq!(editor.selected_text(), Some("worl"));
        let up = mouse(code_x + 10, y, MouseKind::Up(MouseButton::Left), 0);
        editor.handle_mouse(Rect::new(0, 0, 40, 8), up, &lang);

        // Double-click selects a word.
        let dbl = mouse(code_x + 7, y, MouseKind::Down(MouseButton::Left), 2);
        editor.handle_mouse(Rect::new(0, 0, 40, 8), dbl, &lang);
        assert_eq!(editor.selected_text(), Some("world"));

        // Gutter click toggles breakpoint and fold marker.
        let bp = mouse(0, y + 1, MouseKind::Down(MouseButton::Left), 1);
        editor.handle_mouse(Rect::new(0, 0, 40, 8), bp, &lang);
        assert!(editor.is_breakpoint(2));
        let fold = mouse(1, y + 1, MouseKind::Down(MouseButton::Left), 1);
        editor.handle_mouse(Rect::new(0, 0, 40, 8), fold, &lang);
        assert_eq!(editor.folded_lines(), vec![1]);

        // Wheel scrolling moves the viewport.
        editor.toggle_fold(2, &lang);
        let wheel = mouse(code_x + 1, y + 1, MouseKind::ScrollDown, 0);
        let mut editor2 = CodeEditorState::with_text("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl");
        render(&mut editor2, &lang, 30, 5, 0);
        editor2.handle_mouse(Rect::new(0, 0, 30, 5), wheel, &lang);
        let (_, metrics2) = render(&mut editor2, &lang, 30, 5, 0);
        assert!(metrics2.scroll_row > 0);
    }

    #[test]
    fn tabs_cjk_reveal_and_search_bar_render() {
        let lang = SimpleLanguage::new(["print"]);
        let mut editor = CodeEditorState::with_text("a\tb\n中文x\n");
        editor.set_cursor_index(2); // after tab
        let style = CodeEditorStyle::dark();
        let mut buf = Buffer::new(30, 6);
        {
            let mut view = buf.view();
            editor.render(&mut view, Rect::new(0, 0, 30, 6), &lang, &style, 0);
        }
        let row0 = row_text(&buf, 0);
        assert!(row0.contains("a"));
        assert!(row0.contains('b'));
        let row1 = row_text(&buf, 1);
        assert!(row1.contains('中'));
        assert!(row1.contains('文'));
        assert!(row1.contains('x'));

        // Search bar renders query/replace controls.
        editor.open_search(true);
        editor.set_search_query("中");
        let (buf, metrics) = render(&mut editor, &lang, 40, 8, 0);
        assert!(!metrics.search_bar.is_empty());
        assert!(row_text(&buf, 0).contains("Find"));
        assert!(row_text(&buf, 1).contains("Repl"));
        // Search match highlight reaches the code row below the bar.
        let code_row = metrics.code.y + 1;
        let mut highlighted = false;
        for x in metrics.code.x..metrics.code.right() {
            if buf.cell(x, code_row).style.bg == style.search_match_current.bg {
                highlighted = true;
            }
        }
        assert!(highlighted);

        // Diagnostics / issue line background style and error colors are exposed.
        assert!(style.diagnostic_error.mods.contains(Mods::UNDERLINE));
        let _ = Color::rgb(1, 2, 3);
    }
}
