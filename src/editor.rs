//! Grid-first code editor state, language adapter trait and renderer.
//!
//! [`CodeEditorState`] is a lightweight, zero-dependency code editor for
//! canvat's character grid. It builds on the same cell-grid model as
//! [`TextInputState`] but adds the pieces a real script
//! editor needs: line numbers, gutters, undo/redo, multi-cursor editing,
//! optional soft wrapping, line operations, folding, syntax highlighting spans,
//! literal/regex search & replace, diagnostics, breakpoints, debug lines,
//! completion popups and signature hints.
//!
//! Language-specific behaviour is injected through [`CodeLanguage`]. The
//! editor never hardcodes a script language: applications supply a language
//! adapter (for example roxy-can's `.rxcan` lexer/catalog) or use
//! [`SimpleLanguage`] for C-like scripts with comments, strings, numbers,
//! keywords and brace folding. Enter/newline rules are language-driven too via
//! the optional [`CodeLanguage::newline_edit`] hook returning a generic
//! [`NewlineEdit`] replacement range/text/caret; when it returns `None`, the
//! editor falls back to its generic auto-indent and selection/multi-cursor
//! newline behavior.
//!
//! Editor styling is theme-derived: [`CodeEditorStyle::from_theme`] and
//! [`CodeEditorStyle::from_palette`] map every surface, overlay, popup and
//! syntax style from the active [`ThemePalette`], while
//! [`CodeEditorStyle::dark`] / [`CodeEditorStyle::orange`] /
//! [`CodeEditorStyle::roxy`] are convenience wrappers for [`Theme::dark`] /
//! [`Theme::orange`] / [`Theme::roxy`]. All presets therefore stay coherent
//! with theme chrome and custom palette overrides.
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
//! use canvat::{
//!     CodeEditorOptions, CodeEditorState, CodeEditorStyle, Rect, SimpleLanguage, Theme,
//! };
//!
//! let mut editor = CodeEditorState::with_text("on start {\n    print(1);\n}\n");
//! let lang = SimpleLanguage::new(["on", "start", "print"]).with_name("rxcan");
//! let theme = Theme::orange(); // or Theme::roxy(), Theme::dark()
//! let style = CodeEditorStyle::from_theme(&theme);
//! // In `App::draw(view)`:
//! // editor.render(view, Rect::new(0, 0, 80, 24), &lang, &style, ticks);
//! ```

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::app::{Key, KeyEvent, MouseButton, MouseEvent, MouseKind};
use crate::buffer::{View, char_width, text_width};
use crate::color::Color;
use crate::completion::{CompletionOutcome, CompletionPopupState, CompletionPopupStyle};
use crate::input::{TextInputOptions, TextInputState};
use crate::lines::Line;
use crate::rect::{Align, Rect};
use crate::style::Style;
use crate::theme::{Theme, ThemePalette};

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

/// Generic replacement edit returned by [`CodeLanguage::newline_edit`] for
/// Enter.
///
/// Indices are Unicode scalar (`char`) offsets matching cursor/selection APIs.
/// `start..end` is the replaced document range (clamped by the editor), and
/// `caret` is the cursor position relative to `start`, as a char offset inside
/// `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewlineEdit {
    /// Inclusive start char index of the replaced range.
    pub start: usize,
    /// Exclusive end char index of the replaced range.
    pub end: usize,
    /// Replacement text inserted for `start..end`.
    pub insert: String,
    /// Cursor position relative to `start`, in chars within `insert`.
    pub caret: usize,
}

impl NewlineEdit {
    /// Replace `start..end` with `insert`, placing the caret `caret` chars
    /// after `start` inside the inserted text.
    pub fn replace(start: usize, end: usize, insert: impl Into<String>, caret: usize) -> Self {
        Self {
            start,
            end,
            insert: insert.into(),
            caret,
        }
    }

    /// Insert `insert` at char index `at` without deleting existing text,
    /// placing the caret `caret` chars after `at` inside the inserted text.
    pub fn insert(at: usize, insert: impl Into<String>, caret: usize) -> Self {
        Self::replace(at, at, insert, caret)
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
///
/// Derive from a theme with [`SyntaxStyles::from_theme`] /
/// [`SyntaxStyles::from_palette`] so syntax colors follow the active palette;
/// [`SyntaxStyles::dark`], [`SyntaxStyles::orange`] and
/// [`SyntaxStyles::roxy`] are convenience wrappers for the presets.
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
    /// Derive syntax styles from raw palette tokens.
    ///
    /// Uses only palette foreground colors with AA contrast on the theme's
    /// editor page/surface/highlight backgrounds: [`ThemePalette::text`] for
    /// ordinary tokens and [`ThemePalette::accent`] for emphasized/special
    /// categories when it stays AA-readable on every surface, otherwise
    /// falling back to [`ThemePalette::text`] (light small accents such as
    /// Orange Clay and Roxy periwinkle fall back to readable Ink where they do
    /// not meet AA on every editor surface). Semantic
    /// colors (warning/error/success/info) are never used for non-semantic
    /// syntax decoration.
    pub fn from_palette(p: &ThemePalette) -> Self {
        let accent = syntax_accent(p);
        Self {
            comment: Style::new().fg(accent).italic(),
            string: Style::new().fg(accent),
            number: Style::new().fg(p.text),
            keyword: Style::new().fg(accent).bold(),
            function: Style::new().fg(p.text).bold(),
            type_name: Style::new().fg(accent).bold(),
            variable: Style::new().fg(p.text),
            operator: Style::new().fg(p.text),
            bracket: Style::new().fg(p.text),
            constant: Style::new().fg(accent).bold(),
            attribute: Style::new().fg(accent).italic(),
        }
    }

    /// Derive syntax styles from a [`Theme`] palette.
    pub fn from_theme(theme: &Theme) -> Self {
        Self::from_palette(&theme.palette)
    }

    /// Dark syntax palette derived from [`Theme::dark`].
    pub fn dark() -> Self {
        Self::from_theme(&Theme::dark())
    }

    /// Orange syntax palette derived from [`Theme::orange`].
    pub fn orange() -> Self {
        Self::from_theme(&Theme::orange())
    }

    /// Roxy syntax palette derived from [`Theme::roxy`].
    pub fn roxy() -> Self {
        Self::from_theme(&Theme::roxy())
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
///
/// Build it with [`CodeEditorStyle::from_theme`] or
/// [`CodeEditorStyle::from_palette`] so every surface, text, selection,
/// cursor, popup, diagnostic and syntax color is derived from the active
/// [`ThemePalette`]. [`CodeEditorStyle::dark`], [`CodeEditorStyle::orange`]
/// and [`CodeEditorStyle::roxy`] are convenience wrappers for [`Theme::dark`],
/// [`Theme::orange`] and [`Theme::roxy`].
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
    /// Completion item detail text on the selected row (readable hierarchy on
    /// the selected background).
    pub popup_selected_detail: Style,
    /// Completion item detail text on unselected rows.
    pub popup_detail: Style,
    /// Signature hint text.
    pub signature: Style,
    /// Diagnostic underline/error marker.
    pub diagnostic_error: Style,
    /// Syntax category styles.
    pub syntax: SyntaxStyles,
}

fn relative_luminance(color: Color) -> f64 {
    let (r, g, b) = color.resolve((0, 0, 0));
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn contrast_ratio(a: Color, b: Color) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Accent ink for syntax categories: use [`ThemePalette::accent`] only if it
/// keeps WCAG AA contrast on every editor background, otherwise fall back to
/// [`ThemePalette::text`]. This keeps the dark cyan syntax accent while the
/// light Orange Clay and Roxy periwinkle accents (small accents only) fall
/// back to readable Ink.
fn syntax_accent(p: &ThemePalette) -> Color {
    let surfaces = [
        p.background,
        p.panel,
        p.panel_alt,
        p.selection_row,
        p.accent_bg,
        p.error_bg,
    ];
    if surfaces
        .iter()
        .all(|&surface| contrast_ratio(p.accent, surface) >= 4.5)
    {
        p.accent
    } else {
        p.text
    }
}

/// Foreground for primary-colored fills (cursor, selected popup row, current
/// search match): pick the palette text or page background whichever contrasts
/// more with [`ThemePalette::primary`]. For the Orange Ink and Roxy deep-navy
/// primaries this selects pale page text; for the dark cyan primary it selects
/// the dark page.
fn on_primary(p: &ThemePalette) -> Color {
    if contrast_ratio(p.text, p.primary) >= contrast_ratio(p.background, p.primary) {
        p.text
    } else {
        p.background
    }
}

impl CodeEditorStyle {
    /// Derive the complete editor style from raw palette tokens.
    ///
    /// Every editor surface, overlay, popup and syntax color is mapped from
    /// [`ThemePalette`] so custom palette overrides automatically propagate to
    /// the editor and the Orange/Roxy light palettes stay within their
    /// color systems with WCAG AA text contrast. Primary actions/active states
    /// (cursor, selected popup item, current search match) use
    /// [`ThemePalette::primary`] with a contrast-selected foreground (Orange
    /// Ink and Roxy deep navy get pale page text); the error line uses
    /// [`ThemePalette::error_bg`] and the breakpoint uses
    /// [`ThemePalette::error`] semantically.
    pub fn from_palette(p: &ThemePalette) -> Self {
        let primary_fg = on_primary(p);
        Self {
            background: Style::new().fg(p.text).bg(p.background),
            text: Style::new().fg(p.text),
            gutter: Style::new().fg(p.muted).bg(p.panel),
            gutter_text: Style::new().fg(p.muted),
            active_line: Style::new().bg(p.panel),
            active_gutter: Style::new().bg(p.panel_alt),
            current_line_number: Style::new().fg(p.strong).bold(),
            selection: Style::new().bg(p.selection_row),
            cursor: Style::new().fg(primary_fg).bg(p.primary),
            debug_line: Style::new().bg(p.panel_alt),
            issue_line: Style::new().bg(p.error_bg),
            breakpoint: Style::new().fg(p.error).bold(),
            fold_marker: Style::new().fg(p.muted),
            fold_placeholder: Style::new().fg(p.muted).bg(p.panel),
            search_match: Style::new().bg(p.accent_bg),
            search_match_current: Style::new().fg(primary_fg).bg(p.primary).bold(),
            popup: Style::new().fg(p.text).bg(p.popup),
            popup_selected: Style::new().fg(primary_fg).bg(p.primary).bold(),
            // Secondary tone on primary: Orange Parchment #F0EEE6 on Ink
            // (AA 15.87), Roxy #EDF0F7 on navy #1E2840 (AA 12.85), and dark
            // navy on cyan (AA 8.68), distinct from the selected label while
            // staying comfortably readable.
            popup_selected_detail: Style::new().fg(p.panel_alt).bg(p.primary).italic(),
            popup_detail: Style::new().fg(p.muted),
            signature: Style::new().fg(p.text).bg(p.popup),
            diagnostic_error: Style::new().fg(p.text).bg(p.error_bg).bold().underline(),
            syntax: SyntaxStyles::from_palette(p),
        }
    }

    /// Derive the editor style from a [`Theme`] palette.
    pub fn from_theme(theme: &Theme) -> Self {
        Self::from_palette(&theme.palette)
    }

    /// Dark editor palette derived from [`Theme::dark`].
    pub fn dark() -> Self {
        Self::from_theme(&Theme::dark())
    }

    /// Orange editor palette derived from [`Theme::orange`].
    pub fn orange() -> Self {
        Self::from_theme(&Theme::orange())
    }

    /// Roxy editor palette derived from [`Theme::roxy`].
    pub fn roxy() -> Self {
        Self::from_theme(&Theme::roxy())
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
    /// Soft-wrap long logical lines at the available code viewport width
    /// (default `false`). When enabled, horizontal scrolling is disabled and
    /// logical lines expand into multiple visual rows.
    pub soft_wrap: bool,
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
            soft_wrap: false,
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
    /// Treat the query as a regular expression (default `false` = literal).
    ///
    /// The built-in zero-dependency regex engine supports literals, `.`,
    /// character classes `[...]`, grouping `(...)` / `(?:...)`, alternation
    /// `|`, anchors `^` / `$` (line-aware), quantifiers `*`, `+`, `?` (with
    /// optional lazy `*?` / `+?` / `??`) and escapes (`\\`, `\n`, `\t`,
    /// `\d`, `\w`, `\s` and their negated uppercase forms). Matching uses a
    /// Thompson NFA, so it is linear-time and avoids catastrophic backtracking.
    /// In regex mode replacements expand capture references: `$0` / `$&`
    /// (whole match), `$1`, `$2`, ... (capture groups), `${1}` and `$$`
    /// (literal `$`). Invalid patterns set [`CodeEditorState::search_error`]
    /// and preserve the previous matches.
    pub regex: bool,
}

/// One search match in document character indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// Inclusive start char index.
    pub start: usize,
    /// Exclusive end char index.
    pub end: usize,
}

type CaptureRanges = Vec<Option<(usize, usize)>>;
type MatchCaptures = Vec<CaptureRanges>;

/// A cursor and optional selection anchor in document char indices.
///
/// `cursor` is the active end; `anchor` is the fixed selection end (`None`
/// when there is no selection). Used by [`CodeEditorState::cursors`] and
/// [`CodeEditorState::set_cursors`] to inspect or configure multi-cursor
/// state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct EditorCursor {
    /// Active caret position (Unicode scalar index).
    pub cursor: usize,
    /// Selection anchor (`None` when only a caret is present).
    pub anchor: Option<usize>,
}

impl EditorCursor {
    /// Create a caret-only cursor at `cursor`.
    pub const fn new(cursor: usize) -> Self {
        Self {
            cursor,
            anchor: None,
        }
    }

    /// Create a cursor with a selection anchor.
    pub const fn with_selection(anchor: usize, cursor: usize) -> Self {
        Self {
            cursor,
            anchor: Some(anchor),
        }
    }

    /// Normalized `(start, end)` selection range, if any.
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
    /// First visible row index into visual rows (same as the fold-aware line
    /// list when soft wrap is off; counts wrapped visual rows when on).
    pub scroll_row: usize,
    /// First visible code display column (always `0` while soft wrap is on).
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

    /// Optional language-specific Enter/newline edit.
    ///
    /// Called for a single-cursor Enter (including when a selection exists)
    /// with the current document text, primary caret char index and editor
    /// tab width. Returning `Some` with a [`NewlineEdit`] replaces the
    /// returned char range with its text and places the caret relative to the
    /// inserted text; returning `None` falls back to the editor's generic newline,
    /// auto-indent and selection/multi-cursor behavior. This hook is the
    /// extension point for language-specific Enter rules (for example custom
    /// block expansion) without hardcoding any language syntax in the editor.
    fn newline_edit(&self, _text: &str, _caret: usize, _tab_width: u16) -> Option<NewlineEdit> {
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

/// Split one logical line's chars into visual segments for soft wrapping.
/// `width == 0` disables wrapping (one segment covering the whole line).
/// Unicode clusters (combining marks / ZWJ sequences) and wide glyphs are
/// kept intact; tabs expand against the local column of each visual row.
fn line_segments(chars: &[char], width: u16, tab_width: u16) -> Vec<(usize, usize)> {
    if width == 0 {
        return vec![(0, chars.len())];
    }
    let width = width.max(1);
    let tab = tab_width.max(1);
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut col = 0u16;
    let mut i = 0usize;
    while i < chars.len() {
        let j = next_cluster(chars, i);
        let w = if j == i + 1 && chars[i] == '\t' {
            tab - (col % tab)
        } else {
            chars[i..j]
                .iter()
                .map(|&c| char_width(c))
                .fold(0u16, |a, b| a.saturating_add(b))
        };
        if w > 0 && col > 0 && col.saturating_add(w) > width {
            out.push((start, i));
            start = i;
            col = 0;
            continue;
        }
        col = col.saturating_add(w);
        i = j;
        if col >= width && i < chars.len() {
            out.push((start, i));
            start = i;
            col = 0;
        }
    }
    out.push((start, chars.len()));
    out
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
    /// Capture ranges (slots `0..=groups` per match) aligned with `matches`.
    captures: MatchCaptures,
    current: Option<usize>,
    /// Last regex compilation error, shown in the search bar.
    regex_error: Option<String>,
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
            captures: Vec::new(),
            current: None,
            regex_error: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CompletionPopup {
    /// Range replaced on acceptance (char indices).
    start: usize,
    /// Exclusive end of the replaced range.
    end: usize,
    /// Shared reusable completion popup state/renderer/navigation.
    state: CompletionPopupState,
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
    extra_cursors: Vec<EditorCursor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditKind {
    Char,
    Backspace,
    Delete,
    Other,
}

#[derive(Clone, Debug)]
struct CursorEditSpec {
    owner: usize,
    start: usize,
    end: usize,
    insert: String,
    caret_offset: usize,
}

#[derive(Clone, Debug)]
struct MergedCursorEdit {
    start: usize,
    end: usize,
    insert: String,
    caret_offset: usize,
    owners: Vec<usize>,
}

/// One visual row produced by soft-wrapping a logical line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VisualRow {
    line_idx: usize,
    seg_start: usize,
    seg_end: usize,
    seg_idx: usize,
    seg_count: usize,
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
    /// Additional cursors/selections for simultaneous multi-cursor editing.
    extra_cursors: Vec<EditorCursor>,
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
            extra_cursors: Vec::new(),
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

    /// Set editor options. Toggling [`CodeEditorOptions::soft_wrap`] keeps the
    /// top visible logical line and resets horizontal scroll; enabling soft
    /// wrap forces `scroll_col` to `0` and clamps `scroll_row` to visual rows.
    pub fn set_options(&mut self, options: CodeEditorOptions) {
        if options == self.options {
            return;
        }
        let old_soft = self.options.soft_wrap;
        let saved_top_line = if self.viewport_cols > 0 {
            let visible = self.visible_lines_with();
            let rows = self.visual_rows_with_width(&visible, self.viewport_cols);
            rows.get(self.scroll_row)
                .map(|r| r.line_idx)
                .or_else(|| visible.get(self.scroll_row).copied())
        } else {
            None
        };
        self.options = options;
        if self.options.soft_wrap {
            self.scroll_col = 0;
        }
        if old_soft != self.options.soft_wrap {
            self.preferred_col = None;
            if self.viewport_cols > 0 {
                let visible = self.visible_lines_with();
                let rows = self.visual_rows_with_width(&visible, self.viewport_cols);
                if let Some(line) = saved_top_line {
                    if self.options.soft_wrap {
                        if let Some(idx) = rows
                            .iter()
                            .position(|r| r.line_idx == line && r.seg_idx == 0)
                        {
                            self.scroll_row = idx;
                        }
                    } else if let Some(idx) = visible.iter().position(|&l| l == line) {
                        self.scroll_row = idx;
                    }
                }
            }
            self.preferred_col = None;
        }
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
        self.extra_cursors.clear();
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
        self.extra_cursors.clear();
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
        self.extra_cursors.clear();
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

    // ------------------------------------------------------------ multi-cursor

    /// Additional cursors/selections in document order (excluding the primary
    /// cursor returned by [`Self::cursor`] / [`Self::selection`]).
    pub fn extra_cursors(&self) -> &[EditorCursor] {
        &self.extra_cursors
    }

    /// All cursors including the primary, sorted by document position.
    pub fn cursors(&self) -> Vec<EditorCursor> {
        let mut all = self.cursor_states_ordered();
        all.sort_by_key(|c| {
            let start = c.selection().map(|(s, _)| s).unwrap_or(c.cursor);
            let end = c.selection().map(|(_, e)| e).unwrap_or(c.cursor);
            (start, end, c.cursor)
        });
        all.dedup();
        all
    }

    /// Number of active cursors (primary + extras).
    pub fn cursor_count(&self) -> usize {
        1 + self.extra_cursors.len()
    }

    /// Remove all extra cursors (keeps the primary cursor/selection).
    pub fn clear_extra_cursors(&mut self) {
        if !self.extra_cursors.is_empty() {
            self.extra_cursors.clear();
            self.last_edit = None;
            self.pending_events.push(EditorEvent::CursorMoved);
        }
    }

    /// Add a caret-only cursor at `index` (clamped). Returns `true` if added.
    pub fn add_cursor(&mut self, index: usize) -> bool {
        let idx = index.min(self.char_len);
        if self.cursor == idx && self.anchor.is_none()
            || self
                .extra_cursors
                .iter()
                .any(|c| c.cursor == idx && c.anchor.is_none())
        {
            return false;
        }
        self.extra_cursors.push(EditorCursor::new(idx));
        self.last_edit = None;
        self.needs_language_refresh = true;
        self.normalize_extra_cursors();
        self.pending_events.push(EditorEvent::CursorMoved);
        true
    }

    /// Add a cursor with a selection range `anchor..cursor` (clamped).
    /// Returns `true` if added.
    pub fn add_cursor_selection(&mut self, anchor: usize, cursor: usize) -> bool {
        let anchor = anchor.min(self.char_len);
        let cursor = cursor.min(self.char_len);
        if anchor == cursor {
            return self.add_cursor(cursor);
        }
        let state = EditorCursor::with_selection(anchor, cursor);
        let range = state.selection();
        if (self.selection() == range && self.cursor == cursor)
            || self
                .extra_cursors
                .iter()
                .any(|c| c.selection() == range && c.cursor == cursor)
        {
            return false;
        }
        self.extra_cursors.push(state);
        self.last_edit = None;
        self.needs_language_refresh = true;
        self.normalize_extra_cursors();
        self.pending_events.push(EditorEvent::CursorMoved);
        true
    }

    /// Toggle a caret at `index`: removes an existing extra cursor anchored at
    /// `index`, otherwise adds one. The primary cursor itself is never removed.
    /// Returns `true` if the multi-cursor set changed.
    pub fn toggle_cursor(&mut self, index: usize) -> bool {
        let idx = index.min(self.char_len);
        if let Some(pos) = self
            .extra_cursors
            .iter()
            .position(|c| c.cursor == idx || c.anchor == Some(idx))
        {
            self.extra_cursors.remove(pos);
            self.last_edit = None;
            self.pending_events.push(EditorEvent::CursorMoved);
            return true;
        }
        if self.cursor == idx && self.anchor.is_none() {
            return false;
        }
        self.extra_cursors.push(EditorCursor::new(idx));
        self.last_edit = None;
        self.needs_language_refresh = true;
        self.normalize_extra_cursors();
        self.pending_events.push(EditorEvent::CursorMoved);
        true
    }

    /// Replace the full cursor set. The first entry becomes the primary cursor
    /// (or an empty caret at 0 when `cursors` is empty); remaining entries
    /// become extra cursors. Duplicate cursors are removed.
    pub fn set_cursors(&mut self, cursors: &[EditorCursor]) {
        let before = self.marker();
        self.extra_cursors.clear();
        if let Some(first) = cursors.first() {
            self.cursor = first.cursor.min(self.char_len);
            self.anchor = first
                .anchor
                .map(|a| a.min(self.char_len))
                .filter(|&a| a != self.cursor);
            for c in cursors.iter().skip(1) {
                self.extra_cursors.push(EditorCursor {
                    cursor: c.cursor.min(self.char_len),
                    anchor: c.anchor.map(|a| a.min(self.char_len)),
                });
            }
        } else {
            self.cursor = 0;
            self.anchor = None;
        }
        self.preferred_col = None;
        self.last_edit = None;
        self.normalize_extra_cursors();
        self.needs_language_refresh = true;
        self.ensure_cursor_visible_basic();
        self.pending_events.push(EditorEvent::CursorMoved);
        self.emit_diff(before);
    }

    /// Copy all non-empty selection texts (primary and extras) in document
    /// order, one entry per selection.
    pub fn selected_texts(&self) -> Vec<String> {
        let mut ranges: Vec<(usize, usize)> = self
            .cursor_states_ordered()
            .into_iter()
            .filter_map(|c| c.selection())
            .filter(|&(s, e)| s < e)
            .collect();
        ranges.sort_unstable();
        ranges.dedup();
        ranges
            .into_iter()
            .map(|(s, e)| {
                let a = char_to_byte(&self.text, s);
                let b = char_to_byte(&self.text, e);
                self.text[a..b].to_string()
            })
            .collect()
    }

    fn add_cursor_vertical(&mut self, delta: i32) -> bool {
        if delta == 0 || self.line_count() == 0 {
            return false;
        }
        let states = self.cursor_states_ordered();
        let line0s = states
            .iter()
            .map(|c| self.line_col_at(c.cursor).line as usize - 1);
        let edge = if delta < 0 {
            line0s.min().unwrap_or(0)
        } else {
            line0s.max().unwrap_or(0)
        };
        let raw = edge as i32 + delta;
        if raw < 0 || raw >= self.line_count() as i32 {
            return false;
        }
        let target = raw as usize;
        let target_col = self
            .preferred_col
            .unwrap_or_else(|| self.cursor_local_display_col());
        let (start, end) = self.line_bounds(target);
        let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
        let offset = char_offset_for_display_col(&chars, target_col, self.options.tab_width);
        self.add_cursor(start + offset)
    }

    /// Add the next occurrence of the current word/selection as a cursor
    /// selection (`Ctrl+D`). Returns `true` when the word or an occurrence was
    /// selected/added.
    pub fn add_next_occurrence(&mut self) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        if chars.is_empty() {
            return false;
        }
        let mut changed = false;
        if self.selection().is_none() {
            let Some((start, end)) = self.word_range_at(self.cursor) else {
                return false;
            };
            self.anchor = Some(start);
            self.cursor = end;
            self.preferred_col = None;
            self.last_edit = None;
            self.needs_language_refresh = true;
            changed = true;
        }
        let Some((start, end)) = self.selection() else {
            return changed;
        };
        let needle: Vec<char> = chars[start..end].to_vec();
        if needle.is_empty() {
            return changed;
        }
        let search_from = self
            .cursor_states_ordered()
            .into_iter()
            .filter_map(|c| c.selection().map(|(_, e)| e).or(Some(c.cursor)))
            .max()
            .unwrap_or(end);
        if needle.len() <= chars.len() {
            let mut i = search_from.min(chars.len());
            while i + needle.len() <= chars.len() {
                if chars[i..i + needle.len()] == needle[..] {
                    let added = self.add_cursor_selection(i, i + needle.len());
                    changed |= added;
                    break;
                }
                i += 1;
            }
        }
        if changed {
            self.preferred_col = None;
            self.last_edit = None;
            self.ensure_cursor_visible_basic();
            self.needs_language_refresh = true;
            self.pending_events.push(EditorEvent::CursorMoved);
        }
        changed
    }

    fn cursor_states_ordered(&self) -> Vec<EditorCursor> {
        let mut out = Vec::with_capacity(1 + self.extra_cursors.len());
        out.push(EditorCursor {
            cursor: self.cursor.min(self.char_len),
            anchor: self.anchor.map(|a| a.min(self.char_len)),
        });
        for c in &self.extra_cursors {
            out.push(EditorCursor {
                cursor: c.cursor.min(self.char_len),
                anchor: c.anchor.map(|a| a.min(self.char_len)),
            });
        }
        out
    }

    fn all_selection_ranges(&self) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = self
            .cursor_states_ordered()
            .into_iter()
            .filter_map(|c| c.selection())
            .filter(|&(s, e)| s < e)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn normalize_extra_cursors(&mut self) {
        let primary = EditorCursor {
            cursor: self.cursor.min(self.char_len),
            anchor: self
                .anchor
                .map(|a| a.min(self.char_len))
                .filter(|&a| a != self.cursor),
        };
        for c in &mut self.extra_cursors {
            c.cursor = c.cursor.min(self.char_len);
            c.anchor = c
                .anchor
                .map(|a| a.min(self.char_len))
                .filter(|&a| a != c.cursor);
        }
        self.extra_cursors.retain(|c| *c != primary);
        self.extra_cursors.sort_by_key(|c| {
            let start = c.selection().map(|(s, _)| s).unwrap_or(c.cursor);
            let end = c.selection().map(|(_, e)| e).unwrap_or(c.cursor);
            (start, end, c.cursor)
        });
        self.extra_cursors.dedup();
    }

    fn word_range_at(&self, index: usize) -> Option<(usize, usize)> {
        let chars: Vec<char> = self.text.chars().collect();
        if chars.is_empty() {
            return None;
        }
        let len = chars.len();
        let mut probe = index.min(len.saturating_sub(1));
        if !is_word_char(chars[probe]) {
            if probe > 0 && is_word_char(chars[probe - 1]) {
                probe -= 1;
            } else {
                let mut j = index.min(len);
                while j < len && !is_word_char(chars[j]) {
                    j += 1;
                }
                if j >= len {
                    return None;
                }
                probe = j;
            }
        }
        let mut start = probe;
        while start > 0 && is_word_char(chars[start - 1]) {
            start -= 1;
        }
        let mut end = probe + 1;
        while end < len && is_word_char(chars[end]) {
            end += 1;
        }
        Some((start, end))
    }

    fn apply_cursor_edit_specs(&mut self, mut specs: Vec<CursorEditSpec>, kind: EditKind) -> bool {
        let total_owners = 1 + self.extra_cursors.len();
        if specs.is_empty()
            || !specs
                .iter()
                .any(|s| s.start.min(s.end) < s.start.max(s.end) || !s.insert.is_empty())
        {
            return false;
        }
        specs.sort_by_key(|s| (s.start.min(s.end), s.end.max(s.start), s.owner));
        let char_len = self.char_len;
        let mut merged: Vec<MergedCursorEdit> = Vec::new();
        for spec in specs {
            let a = spec.start.min(char_len);
            let b = spec.end.min(char_len);
            let (start, end) = if a <= b { (a, b) } else { (b, a) };
            let mut merged_into = false;
            if let Some(last) = merged.last_mut() {
                let overlaps = start < last.end || (start == last.start && end == last.end);
                if overlaps {
                    if end > last.end {
                        last.end = end;
                    }
                    if last.insert.is_empty() && last.caret_offset == 0 && !spec.insert.is_empty() {
                        last.insert = spec.insert.clone();
                        last.caret_offset = spec.caret_offset;
                    }
                    last.owners.push(spec.owner);
                    merged_into = true;
                }
            }
            if !merged_into {
                merged.push(MergedCursorEdit {
                    start,
                    end,
                    insert: spec.insert,
                    caret_offset: spec.caret_offset,
                    owners: vec![spec.owner],
                });
            }
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut out = String::with_capacity(self.text.len() + 16);
        let mut out_len = 0usize;
        let mut pos = 0usize;
        let mut results: Vec<(usize, Option<usize>)> = vec![(0, None); total_owners];
        let mut assigned = vec![false; total_owners];
        for edit in &merged {
            let start = edit.start.min(chars.len()).max(pos);
            let end = edit.end.min(chars.len()).max(start);
            for &ch in &chars[pos..start] {
                out.push(ch);
                out_len += 1;
            }
            let base = out_len;
            let insert_chars: Vec<char> = edit.insert.chars().collect();
            for &ch in &insert_chars {
                out.push(ch);
                out_len += 1;
            }
            let caret = base + edit.caret_offset.min(insert_chars.len());
            for &owner in &edit.owners {
                if owner < results.len() {
                    results[owner] = (caret, None);
                    assigned[owner] = true;
                }
            }
            pos = end;
        }
        for &ch in &chars[pos..] {
            out.push(ch);
        }

        self.begin_edit(kind);
        self.text = out;
        self.extra_cursors.clear();
        self.anchor = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        let total_len = self.char_len;
        if let Some(&(cursor, _)) = results.first() {
            self.cursor = cursor.min(total_len);
        }
        for (owner, &(cursor, _)) in results.iter().enumerate().skip(1) {
            if assigned.get(owner).copied().unwrap_or(false) {
                self.extra_cursors
                    .push(EditorCursor::new(cursor.min(total_len)));
            }
        }
        self.normalize_extra_cursors();
        self.finish_edit();
        true
    }

    fn insert_specs(&self, insert: &str, caret_offset: usize) -> Vec<CursorEditSpec> {
        let insert_len = insert.chars().count();
        let caret_offset = caret_offset.min(insert_len);
        self.cursor_states_ordered()
            .into_iter()
            .enumerate()
            .map(|(owner, c)| {
                let (start, end) = c.selection().unwrap_or((c.cursor, c.cursor));
                CursorEditSpec {
                    owner,
                    start,
                    end,
                    insert: insert.to_string(),
                    caret_offset,
                }
            })
            .collect()
    }

    fn passive_spec(cur: usize, owner: usize) -> CursorEditSpec {
        CursorEditSpec {
            owner,
            start: cur,
            end: cur,
            insert: String::new(),
            caret_offset: 0,
        }
    }

    /// Copy selected text. With multiple cursors, all non-empty selections are
    /// returned in document order joined by `\n` (single selection unchanged).
    pub fn copy_selection(&self) -> Option<String> {
        let texts = self.selected_texts();
        if texts.is_empty() {
            None
        } else {
            Some(texts.join("\n"))
        }
    }

    /// Cut selected text, returning it and deleting the selection(s) as one
    /// undo group.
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
            extra_cursors: self.extra_cursors.clone(),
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
            extra_cursors: self.extra_cursors.clone(),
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
        self.extra_cursors.clear();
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

    /// Last regex compilation error, if the query is an invalid regex.
    ///
    /// While set, the previous valid matches/current selection are preserved;
    /// the search bar renders an error row and [`Self::replace_current`] /
    /// [`Self::replace_all`] refuse to modify the document until the pattern
    /// is fixed or regex mode is disabled.
    pub fn search_error(&self) -> Option<&str> {
        self.search.regex_error.as_deref()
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
        self.search.captures.clear();
        self.search.current = None;
        self.search.regex_error = None;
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
            self.anchor == Some(m.start) && self.cursor == m.end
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
            self.anchor == Some(m.start) && self.cursor == m.end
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
        if self.search.regex_error.is_some() {
            return false;
        }
        self.recompute_search();
        if self.search.regex_error.is_some() {
            return false;
        }
        let Some(index) = self.search.current else {
            return false;
        };
        let Some(m) = self.search.matches.get(index).copied() else {
            return false;
        };
        let before = self.marker();
        let template = self.search.replacement.text().to_string();
        let replacement = if self.search.options.regex {
            let chars: Vec<char> = self.text.chars().collect();
            let captures = self
                .search
                .captures
                .get(index)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            expand_replacement(&template, captures, &chars)
        } else {
            template
        };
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
        if self.search.regex_error.is_some() {
            return 0;
        }
        self.recompute_search();
        if self.search.regex_error.is_some() {
            return 0;
        }
        let matches = self.search.matches.clone();
        if matches.is_empty() {
            return 0;
        }
        let before = self.marker();
        self.push_undo_snapshot();
        let template = self.search.replacement.text().to_string();
        let chars: Vec<char> = self.text.chars().collect();
        let captures = self.search.captures.clone();
        let mut out = String::new();
        let mut pos = 0usize;
        let mut replaced = 0usize;
        for (idx, m) in matches.iter().enumerate() {
            let start = m.start.min(chars.len());
            let end = m.end.min(chars.len());
            if start < pos || start > end {
                continue;
            }
            out.extend(chars[pos..start].iter());
            if self.search.options.regex {
                let cap_slice = captures.get(idx).map(Vec::as_slice).unwrap_or(&[]);
                out.push_str(&expand_replacement(&template, cap_slice, &chars));
            } else {
                out.push_str(&template);
            }
            pos = end;
            replaced += 1;
        }
        out.extend(chars[pos..].iter());
        self.text = out;
        self.cursor = 0;
        self.anchor = None;
        self.extra_cursors.clear();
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
        replaced
    }

    // ------------------------------------------------------------- completion

    /// Current completion popup items, if open.
    pub fn completion_items(&self) -> Option<&[CompletionItem]> {
        self.completion.as_ref().map(|p| p.state.items())
    }

    /// Index of the selected completion item.
    pub fn completion_selected(&self) -> Option<usize> {
        self.completion.as_ref().map(|p| p.state.selected())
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
            extra_cursors: self.extra_cursors.clone(),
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
        self.extra_cursors = snapshot.extra_cursors;
        self.preferred_col = None;
        self.revision = self.revision.wrapping_add(1);
        self.recompute_lines();
        self.cursor = self.cursor.min(self.char_len);
        self.anchor = self.anchor.map(|a| a.min(self.char_len));
        for cursor in &mut self.extra_cursors {
            cursor.cursor = cursor.cursor.min(self.char_len);
            cursor.anchor = cursor.anchor.map(|a| a.min(self.char_len));
        }
        self.normalize_extra_cursors();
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
        let specs = self.insert_specs(&insert, insert.chars().count());
        self.apply_cursor_edit_specs(specs, kind)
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
        self.extra_cursors.clear();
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
        let states = self.cursor_states_ordered();
        if !states.iter().any(|c| c.selection().is_some()) {
            return false;
        }
        let specs: Vec<CursorEditSpec> = states
            .into_iter()
            .enumerate()
            .map(|(owner, c)| {
                if let Some((start, end)) = c.selection() {
                    CursorEditSpec {
                        owner,
                        start,
                        end,
                        insert: String::new(),
                        caret_offset: 0,
                    }
                } else {
                    Self::passive_spec(c.cursor, owner)
                }
            })
            .collect();
        self.apply_cursor_edit_specs(specs, kind)
    }

    fn refresh_language_internal(&mut self, lang: &dyn CodeLanguage, explicit: bool) {
        self.needs_language_refresh = false;
        if self.search.open || !self.focused {
            self.completion = None;
            self.signature = None;
            return;
        }
        let prev_selected = self
            .completion
            .as_ref()
            .map(|p| p.state.selected())
            .unwrap_or(0);
        let result = lang.completions(&CompletionContext {
            text: &self.text,
            caret: self.cursor,
            explicit,
        });
        if let Some(result) = result {
            if result.items.is_empty() {
                self.completion = None;
            } else {
                let start = result.start.min(self.char_len);
                let end = result.end.min(self.char_len).max(start);
                let item_count = result.items.len();
                let mut state = CompletionPopupState::with_items(result.items);
                let selected = if explicit {
                    0
                } else {
                    prev_selected.min(item_count - 1)
                };
                state.select(selected);
                self.completion = Some(CompletionPopup { start, end, state });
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
        let Some(item) = popup.state.item(index).cloned() else {
            return false;
        };
        let before = self.marker();
        self.replace_range_with_kind(popup.start, popup.end, &item.insert, EditKind::Other);
        let insert_len = item.insert.chars().count();
        self.cursor = popup.start.min(self.char_len) + item.caret.min(insert_len);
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
        if self.search.options.regex {
            let pattern = self.search.query.text().to_string();
            if pattern.is_empty() {
                self.search.regex_error = None;
                self.search.matches.clear();
                self.search.captures.clear();
                self.search.current = None;
                return;
            }
            match CompiledRegex::compile(&pattern, self.search.options.case_sensitive) {
                Ok(regex) => {
                    let chars: Vec<char> = self.text.chars().collect();
                    let (matches, captures) =
                        regex.find_all(&chars, self.search.options.whole_word);
                    self.search.regex_error = None;
                    self.search.matches = matches;
                    self.search.captures = captures;
                }
                Err(err) => {
                    // Preserve the previous valid matches/current selection.
                    self.search.regex_error = Some(err);
                    return;
                }
            }
        } else {
            self.search.regex_error = None;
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
            self.search.captures = vec![Vec::new(); self.search.matches.len()];
        }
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
        self.extra_cursors.clear();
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
        let rows = self.visual_rows_current();
        let row_idx = self
            .visual_location_in_rows(&rows, self.cursor)
            .map(|(r, _)| r);
        if let Some(idx) = row_idx
            && self.viewport_rows > 0
        {
            let rows_h = self.viewport_rows as usize;
            if idx < self.scroll_row {
                self.scroll_row = idx;
            } else if idx >= self.scroll_row + rows_h {
                self.scroll_row = idx + 1 - rows_h;
            }
        }
        if self.options.soft_wrap {
            self.scroll_col = 0;
        } else if self.viewport_cols > 0 {
            let cursor_col = self.display_col_at_cursor();
            let cols = self.viewport_cols;
            if cursor_col < self.scroll_col {
                self.scroll_col = cursor_col;
            } else if cursor_col >= self.scroll_col.saturating_add(cols) {
                self.scroll_col = cursor_col.saturating_add(1).saturating_sub(cols);
            }
        }
    }

    fn effective_wrap_width(&self) -> u16 {
        if self.options.soft_wrap && self.viewport_cols > 0 {
            self.viewport_cols
        } else {
            0
        }
    }

    fn visual_rows_with_width(&self, visible: &[usize], wrap_width: u16) -> Vec<VisualRow> {
        let width = if self.options.soft_wrap && wrap_width > 0 {
            wrap_width
        } else {
            0
        };
        let mut out = Vec::new();
        for &line_idx in visible {
            let (start, end) = self.line_bounds(line_idx);
            let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
            let segs = line_segments(&chars, width, self.options.tab_width);
            let count = segs.len();
            for (seg_idx, (seg_start, seg_end)) in segs.into_iter().enumerate() {
                out.push(VisualRow {
                    line_idx,
                    seg_start,
                    seg_end,
                    seg_idx,
                    seg_count: count,
                });
            }
        }
        out
    }

    fn visual_rows_current(&self) -> Vec<VisualRow> {
        let visible = self.visible_lines_with();
        self.visual_rows_with_width(&visible, self.effective_wrap_width())
    }

    /// Map a document char index to `(visual_row_index, local_display_col)`
    /// in `rows`, using visual-row-local tab stops.
    fn visual_location_in_rows(&self, rows: &[VisualRow], index: usize) -> Option<(usize, u16)> {
        let index = index.min(self.char_len);
        let line_idx = self.line_col_at(index).line as usize - 1;
        let (line_start, line_end) = self.line_bounds(line_idx);
        let line_len = line_end.saturating_sub(line_start);
        let offset = index.saturating_sub(line_start).min(line_len);
        let chars: Vec<char> = self.text.chars().skip(line_start).take(line_len).collect();
        let mut last = None;
        for (ri, row) in rows.iter().enumerate() {
            if row.line_idx != line_idx {
                continue;
            }
            let seg_end = row.seg_end.min(chars.len());
            let seg_start = row.seg_start.min(seg_end);
            let seg_chars = &chars[seg_start..seg_end];
            let local_off = offset.saturating_sub(seg_start).min(seg_chars.len());
            let col = display_col_of_prefix(seg_chars, local_off, self.options.tab_width);
            last = Some((ri, col));
            if offset < row.seg_end || (offset == row.seg_end && row.seg_idx + 1 == row.seg_count) {
                return Some((ri, col));
            }
        }
        last
    }

    fn cursor_screen_rect_for_index(
        &self,
        layout: &EditorLayout,
        rows: &[VisualRow],
        index: usize,
    ) -> Rect {
        let area = layout.code_area;
        if area.is_empty() {
            return Rect::default();
        }
        let Some((row_idx, col)) = self.visual_location_in_rows(rows, index) else {
            return Rect::default();
        };
        if row_idx < self.scroll_row || row_idx >= self.scroll_row + area.h as usize {
            return Rect::default();
        }
        let soft = self.options.soft_wrap;
        let rel_col = if soft {
            col.min(area.w.saturating_sub(1))
        } else {
            if col < self.scroll_col || col >= self.scroll_col.saturating_add(area.w) {
                return Rect::default();
            }
            col.saturating_sub(self.scroll_col)
        };
        if rel_col >= area.w {
            return Rect::default();
        }
        let x = area.x + rel_col;
        let y = area.y + (row_idx - self.scroll_row) as u16;
        Rect::new(x, y, 1, 1)
    }

    fn cursor_local_display_col(&self) -> u16 {
        let rows = self.visual_rows_current();
        self.visual_location_in_rows(&rows, self.cursor)
            .map(|(_, col)| col)
            .unwrap_or_else(|| self.display_col_at_cursor())
    }

    /// Map a document char index to `(visual_row_index, local_display_col)`
    /// relative to the current viewport; useful for host overlays.
    pub fn cursor_screen_rect_at(&self, rect: Rect, index: usize) -> Rect {
        let layout = self.layout(rect);
        let visible = self.visible_lines_with();
        let rows = self.visual_rows_with_width(&visible, layout.code_area.w);
        self.cursor_screen_rect_for_index(&layout, &rows, index)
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

fn draw_cursor_cell(view: &mut View<'_>, rect: Rect, cursor_style: Style) {
    if rect.is_empty() {
        return;
    }
    let abs_x = view.abs_rect().x + rect.x;
    let abs_y = view.abs_rect().y + rect.y;
    let cell = view.buf.cell(abs_x, abs_y);
    let ch = if cell.ch == '\0' || cell.ch == ' ' {
        ' '
    } else {
        cell.ch
    };
    let mut s = String::new();
    s.push(ch);
    view.print(rect.x, rect.y, &s, cursor_style);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClassItem {
    Range(char, char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CharClass {
    negated: bool,
    items: Vec<ClassItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RepeatKind {
    Star,
    Plus,
    Optional,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RegexAst {
    Empty,
    Char(char),
    Dot,
    Class(CharClass),
    AnchorStart,
    AnchorEnd,
    Seq(Vec<RegexAst>),
    Alt(Vec<RegexAst>),
    Repeat {
        node: Box<RegexAst>,
        kind: RepeatKind,
        greedy: bool,
    },
    Group {
        index: Option<usize>,
        node: Box<RegexAst>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inst {
    Char(char),
    Dot,
    Class(CharClass),
    AnchorStart,
    AnchorEnd,
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    Match,
}

struct RegexParser {
    chars: Vec<char>,
    pos: usize,
    groups: usize,
}

impl RegexParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn parse_alt(&mut self) -> Result<RegexAst, String> {
        let mut alts = vec![self.parse_seq()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            alts.push(self.parse_seq()?);
        }
        if alts.len() == 1 {
            Ok(alts.pop().unwrap())
        } else {
            Ok(RegexAst::Alt(alts))
        }
    }

    fn parse_seq(&mut self) -> Result<RegexAst, String> {
        let mut parts = Vec::new();
        while let Some(c) = self.peek() {
            if c == ')' || c == '|' {
                break;
            }
            let atom = self.parse_atom()?;
            parts.push(self.parse_quantifier(atom)?);
        }
        if parts.is_empty() {
            Ok(RegexAst::Empty)
        } else if parts.len() == 1 {
            Ok(parts.pop().unwrap())
        } else {
            Ok(RegexAst::Seq(parts))
        }
    }

    fn parse_quantifier(&mut self, atom: RegexAst) -> Result<RegexAst, String> {
        let kind = match self.peek() {
            Some('*') => RepeatKind::Star,
            Some('+') => RepeatKind::Plus,
            Some('?') => RepeatKind::Optional,
            _ => return Ok(atom),
        };
        self.pos += 1;
        let greedy = if self.peek() == Some('?') && !matches!(atom, RegexAst::Empty) {
            self.pos += 1;
            false
        } else {
            true
        };
        if matches!(self.peek(), Some('*' | '+' | '?')) {
            return Err("multiple quantifiers".into());
        }
        Ok(RegexAst::Repeat {
            node: Box::new(atom),
            kind,
            greedy,
        })
    }

    fn parse_atom(&mut self) -> Result<RegexAst, String> {
        let c = self
            .next()
            .ok_or_else(|| "unexpected end of pattern".to_string())?;
        match c {
            '(' => {
                if self.peek() == Some('?') {
                    self.pos += 1;
                    match self.next() {
                        Some(':') => {
                            let node = self.parse_alt()?;
                            if self.next() != Some(')') {
                                return Err("unclosed group".into());
                            }
                            Ok(RegexAst::Group {
                                index: None,
                                node: Box::new(node),
                            })
                        }
                        Some(other) => Err(format!("unsupported group syntax '(?{other}'")),
                        None => Err("unclosed group".into()),
                    }
                } else {
                    self.groups += 1;
                    let index = self.groups;
                    let node = self.parse_alt()?;
                    if self.next() != Some(')') {
                        return Err("unclosed group".into());
                    }
                    Ok(RegexAst::Group {
                        index: Some(index),
                        node: Box::new(node),
                    })
                }
            }
            '[' => Ok(RegexAst::Class(self.parse_class()?)),
            '.' => Ok(RegexAst::Dot),
            '^' => Ok(RegexAst::AnchorStart),
            '$' => Ok(RegexAst::AnchorEnd),
            '\\' => self.parse_escape_atom(),
            '*' | '+' | '?' => Err("dangling quantifier".into()),
            ')' => Err("unmatched ')'".into()),
            other => Ok(RegexAst::Char(other)),
        }
    }

    fn parse_escape_atom(&mut self) -> Result<RegexAst, String> {
        let c = self
            .next()
            .ok_or_else(|| "trailing backslash".to_string())?;
        match c {
            'd' => Ok(RegexAst::Class(CharClass {
                negated: false,
                items: vec![ClassItem::Digit],
            })),
            'D' => Ok(RegexAst::Class(CharClass {
                negated: false,
                items: vec![ClassItem::NotDigit],
            })),
            'w' => Ok(RegexAst::Class(CharClass {
                negated: false,
                items: vec![ClassItem::Word],
            })),
            'W' => Ok(RegexAst::Class(CharClass {
                negated: false,
                items: vec![ClassItem::NotWord],
            })),
            's' => Ok(RegexAst::Class(CharClass {
                negated: false,
                items: vec![ClassItem::Space],
            })),
            'S' => Ok(RegexAst::Class(CharClass {
                negated: false,
                items: vec![ClassItem::NotSpace],
            })),
            'n' => Ok(RegexAst::Char('\n')),
            'r' => Ok(RegexAst::Char('\r')),
            't' => Ok(RegexAst::Char('\t')),
            '1'..='9' => Err("backreferences are not supported".into()),
            other => Ok(RegexAst::Char(other)),
        }
    }

    fn parse_class_escape(&mut self) -> Result<ClassItem, String> {
        let c = self
            .next()
            .ok_or_else(|| "unclosed character class".to_string())?;
        Ok(match c {
            'd' => ClassItem::Digit,
            'D' => ClassItem::NotDigit,
            'w' => ClassItem::Word,
            'W' => ClassItem::NotWord,
            's' => ClassItem::Space,
            'S' => ClassItem::NotSpace,
            'n' => ClassItem::Range('\n', '\n'),
            'r' => ClassItem::Range('\r', '\r'),
            't' => ClassItem::Range('\t', '\t'),
            other => ClassItem::Range(other, other),
        })
    }

    fn parse_class(&mut self) -> Result<CharClass, String> {
        let mut negated = false;
        if self.peek() == Some('^') {
            negated = true;
            self.pos += 1;
        }
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = self
                .next()
                .ok_or_else(|| "unclosed character class".to_string())?;
            if c == ']' && !first {
                break;
            }
            first = false;
            if c == '\\' {
                items.push(self.parse_class_escape()?);
                continue;
            }
            if self.peek() == Some('-') && self.chars.get(self.pos + 1).is_some_and(|&n| n != ']') {
                self.pos += 1;
                let end_raw = self
                    .next()
                    .ok_or_else(|| "unclosed character class".to_string())?;
                let end = if end_raw == '\\' {
                    match self
                        .next()
                        .ok_or_else(|| "unclosed character class".to_string())?
                    {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        other => other,
                    }
                } else {
                    end_raw
                };
                if end < c {
                    return Err("invalid character range".into());
                }
                items.push(ClassItem::Range(c, end));
            } else {
                items.push(ClassItem::Range(c, c));
            }
        }
        if items.is_empty() {
            return Err("empty character class".into());
        }
        Ok(CharClass { negated, items })
    }
}

fn emit_regex_ast(ast: &RegexAst, prog: &mut Vec<Inst>) {
    match ast {
        RegexAst::Empty => {}
        RegexAst::Char(c) => prog.push(Inst::Char(*c)),
        RegexAst::Dot => prog.push(Inst::Dot),
        RegexAst::Class(class) => prog.push(Inst::Class(class.clone())),
        RegexAst::AnchorStart => prog.push(Inst::AnchorStart),
        RegexAst::AnchorEnd => prog.push(Inst::AnchorEnd),
        RegexAst::Seq(parts) => {
            for part in parts {
                emit_regex_ast(part, prog);
            }
        }
        RegexAst::Alt(alts) => {
            if alts.len() == 1 {
                emit_regex_ast(&alts[0], prog);
                return;
            }
            let mut jumps = Vec::new();
            for (i, alt) in alts.iter().enumerate() {
                if i + 1 < alts.len() {
                    let split = prog.len();
                    prog.push(Inst::Split(0, 0));
                    let body = prog.len();
                    emit_regex_ast(alt, prog);
                    let jump = prog.len();
                    prog.push(Inst::Jump(0));
                    let next = prog.len();
                    prog[split] = Inst::Split(body, next);
                    jumps.push(jump);
                } else {
                    emit_regex_ast(alt, prog);
                }
            }
            let end = prog.len();
            for jump in jumps {
                if let Inst::Jump(target) = &mut prog[jump] {
                    *target = end;
                }
            }
        }
        RegexAst::Repeat { node, kind, greedy } => match kind {
            RepeatKind::Star => {
                let split = prog.len();
                prog.push(Inst::Split(0, 0));
                let body = prog.len();
                emit_regex_ast(node, prog);
                prog.push(Inst::Jump(split));
                let after = prog.len();
                prog[split] = if *greedy {
                    Inst::Split(body, after)
                } else {
                    Inst::Split(after, body)
                };
            }
            RepeatKind::Plus => {
                let body = prog.len();
                emit_regex_ast(node, prog);
                let split = prog.len();
                prog.push(Inst::Split(0, 0));
                let after = prog.len();
                prog[split] = if *greedy {
                    Inst::Split(body, after)
                } else {
                    Inst::Split(after, body)
                };
            }
            RepeatKind::Optional => {
                let split = prog.len();
                prog.push(Inst::Split(0, 0));
                let body = prog.len();
                emit_regex_ast(node, prog);
                let after = prog.len();
                prog[split] = if *greedy {
                    Inst::Split(body, after)
                } else {
                    Inst::Split(after, body)
                };
            }
        },
        RegexAst::Group { index, node } => {
            if let Some(index) = index {
                prog.push(Inst::Save(2 * index));
                emit_regex_ast(node, prog);
                prog.push(Inst::Save(2 * index + 1));
            } else {
                emit_regex_ast(node, prog);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CompiledRegex {
    prog: Vec<Inst>,
    groups: usize,
    case_sensitive: bool,
}

#[derive(Clone)]
struct VmThread {
    pc: usize,
    caps: Vec<Option<usize>>,
}

impl CompiledRegex {
    fn compile(pattern: &str, case_sensitive: bool) -> Result<Self, String> {
        if pattern.is_empty() {
            return Ok(Self {
                prog: vec![Inst::Save(0), Inst::Save(1), Inst::Match],
                groups: 0,
                case_sensitive,
            });
        }
        let mut parser = RegexParser {
            chars: pattern.chars().collect(),
            pos: 0,
            groups: 0,
        };
        let ast = parser.parse_alt()?;
        if parser.pos < parser.chars.len() {
            return Err("unmatched ')'".into());
        }
        let groups = parser.groups;
        let mut prog = Vec::new();
        prog.push(Inst::Save(0));
        emit_regex_ast(&ast, &mut prog);
        prog.push(Inst::Save(1));
        prog.push(Inst::Match);
        Ok(Self {
            prog,
            groups,
            case_sensitive,
        })
    }

    fn char_eq(&self, a: char, b: char) -> bool {
        if self.case_sensitive {
            a == b
        } else {
            chars_eq_ignore_case(a, b)
        }
    }

    fn char_in_range(&self, ch: char, start: char, end: char) -> bool {
        if ch >= start && ch <= end {
            return true;
        }
        if self.case_sensitive {
            return false;
        }
        for lower in ch.to_lowercase() {
            if lower >= start && lower <= end {
                return true;
            }
        }
        for upper in ch.to_uppercase() {
            if upper >= start && upper <= end {
                return true;
            }
        }
        false
    }

    fn class_matches(&self, class: &CharClass, ch: char) -> bool {
        let hit = class.items.iter().any(|item| match item {
            ClassItem::Range(a, b) => self.char_in_range(ch, *a, *b),
            ClassItem::Digit => ch.is_ascii_digit(),
            ClassItem::NotDigit => !ch.is_ascii_digit(),
            ClassItem::Word => is_word_char(ch),
            ClassItem::NotWord => !is_word_char(ch),
            ClassItem::Space => ch.is_whitespace(),
            ClassItem::NotSpace => !ch.is_whitespace(),
        });
        if class.negated { !hit } else { hit }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_thread(
        &self,
        list: &mut Vec<VmThread>,
        pc: usize,
        mut caps: Vec<Option<usize>>,
        pos: usize,
        chars: &[char],
        seen: &mut [u32],
        generation: u32,
    ) {
        if pc >= self.prog.len() || seen[pc] == generation {
            return;
        }
        seen[pc] = generation;
        match &self.prog[pc] {
            Inst::Jump(target) => {
                self.add_thread(list, *target, caps, pos, chars, seen, generation);
            }
            Inst::Split(a, b) => {
                self.add_thread(list, *a, caps.clone(), pos, chars, seen, generation);
                self.add_thread(list, *b, caps, pos, chars, seen, generation);
            }
            Inst::Save(slot) => {
                if *slot < caps.len() {
                    caps[*slot] = Some(pos);
                }
                self.add_thread(list, pc + 1, caps, pos, chars, seen, generation);
            }
            Inst::AnchorStart => {
                if pos == 0 || chars.get(pos.saturating_sub(1)) == Some(&'\n') {
                    self.add_thread(list, pc + 1, caps, pos, chars, seen, generation);
                }
            }
            Inst::AnchorEnd => {
                if pos == chars.len() || chars.get(pos) == Some(&'\n') {
                    self.add_thread(list, pc + 1, caps, pos, chars, seen, generation);
                }
            }
            _ => list.push(VmThread { pc, caps }),
        }
    }

    fn find_from(&self, chars: &[char], from: usize) -> Option<Vec<Option<usize>>> {
        let n = chars.len();
        if from > n {
            return None;
        }
        let slots = 2 * (self.groups + 1);
        let mut clist: Vec<VmThread> = Vec::new();
        let mut nlist: Vec<VmThread> = Vec::new();
        let mut matched: Option<Vec<Option<usize>>> = None;
        let mut seen = vec![0u32; self.prog.len()];
        let mut generation = 0u32;
        let mut pos = from;
        loop {
            if matched.is_none() {
                generation = generation.wrapping_add(1);
                if generation == 0 {
                    seen.fill(0);
                    generation = 1;
                }
                for thread in &clist {
                    seen[thread.pc] = generation;
                }
                let mut caps = vec![None; slots];
                if !caps.is_empty() {
                    caps[0] = Some(pos);
                }
                self.add_thread(&mut clist, 0, caps, pos, chars, &mut seen, generation);
            }
            generation = generation.wrapping_add(1);
            if generation == 0 {
                seen.fill(0);
                generation = 1;
            }
            let current = std::mem::take(&mut clist);
            let mut cut = false;
            for thread in current {
                if cut {
                    continue;
                }
                match &self.prog[thread.pc] {
                    Inst::Match => {
                        matched = Some(thread.caps);
                        cut = true;
                    }
                    Inst::Char(expected) => {
                        if pos < n && self.char_eq(chars[pos], *expected) {
                            self.add_thread(
                                &mut nlist,
                                thread.pc + 1,
                                thread.caps,
                                pos + 1,
                                chars,
                                &mut seen,
                                generation,
                            );
                        }
                    }
                    Inst::Dot => {
                        if pos < n && chars[pos] != '\n' {
                            self.add_thread(
                                &mut nlist,
                                thread.pc + 1,
                                thread.caps,
                                pos + 1,
                                chars,
                                &mut seen,
                                generation,
                            );
                        }
                    }
                    Inst::Class(class) if pos < n && self.class_matches(class, chars[pos]) => {
                        self.add_thread(
                            &mut nlist,
                            thread.pc + 1,
                            thread.caps,
                            pos + 1,
                            chars,
                            &mut seen,
                            generation,
                        );
                    }
                    _ => {}
                }
            }
            if pos >= n {
                break;
            }
            if nlist.is_empty() {
                if matched.is_some() {
                    break;
                }
                pos += 1;
                continue;
            }
            clist = std::mem::take(&mut nlist);
            pos += 1;
        }
        matched
    }

    fn find_all(&self, chars: &[char], whole_word: bool) -> (Vec<SearchMatch>, MatchCaptures) {
        let mut matches = Vec::new();
        let mut captures = Vec::new();
        let mut start = 0usize;
        while start <= chars.len() {
            let Some(caps) = self.find_from(chars, start) else {
                break;
            };
            let s = caps.first().and_then(|v| *v).unwrap_or(start);
            let e = caps.get(1).and_then(|v| *v).unwrap_or(s);
            let word_ok = !whole_word
                || (s <= e
                    && (s == 0 || !is_word_char(chars[s - 1]))
                    && (e >= chars.len() || !is_word_char(chars[e])));
            if word_ok {
                let mut cap_pairs = Vec::with_capacity(self.groups + 1);
                for group in 0..=self.groups {
                    let a = caps.get(2 * group).and_then(|v| *v);
                    let b = caps.get(2 * group + 1).and_then(|v| *v);
                    cap_pairs.push(match (a, b) {
                        (Some(a), Some(b)) if a <= b => Some((a, b)),
                        _ => None,
                    });
                }
                matches.push(SearchMatch { start: s, end: e });
                captures.push(cap_pairs);
                if e > s {
                    start = e;
                } else if e < chars.len() {
                    start = e + 1;
                } else {
                    break;
                }
            } else if s < chars.len() {
                start = s + 1;
            } else {
                break;
            }
        }
        (matches, captures)
    }
}

fn expand_replacement(
    template: &str,
    captures: &[Option<(usize, usize)>],
    chars: &[char],
) -> String {
    let mut out = String::new();
    let chars_t: Vec<char> = template.chars().collect();
    let mut i = 0usize;
    let group_text = |index: usize| -> String {
        captures
            .get(index)
            .and_then(|v| *v)
            .map(|(a, b)| {
                let a = a.min(chars.len());
                let b = b.min(chars.len()).max(a);
                chars[a..b].iter().collect()
            })
            .unwrap_or_default()
    };
    while i < chars_t.len() {
        let c = chars_t[i];
        if c != '$' {
            out.push(c);
            i += 1;
            continue;
        }
        if i + 1 >= chars_t.len() {
            out.push('$');
            break;
        }
        let n = chars_t[i + 1];
        if n == '$' {
            out.push('$');
            i += 2;
        } else if n == '&' {
            out.push_str(&group_text(0));
            i += 2;
        } else if n.is_ascii_digit() {
            let mut j = i + 1;
            let mut idx = 0usize;
            while j < chars_t.len() && chars_t[j].is_ascii_digit() {
                idx = idx
                    .saturating_mul(10)
                    .saturating_add(chars_t[j] as usize - '0' as usize);
                j += 1;
            }
            out.push_str(&group_text(idx));
            i = j;
        } else if n == '{' {
            let mut j = i + 2;
            let mut idx = 0usize;
            let mut digits = 0usize;
            while j < chars_t.len() && chars_t[j].is_ascii_digit() {
                idx = idx
                    .saturating_mul(10)
                    .saturating_add(chars_t[j] as usize - '0' as usize);
                digits += 1;
                j += 1;
            }
            if digits > 0 && chars_t.get(j) == Some(&'}') {
                out.push_str(&group_text(idx));
                i = j + 1;
            } else {
                out.push('$');
                i += 1;
            }
        } else {
            out.push('$');
            i += 1;
        }
    }
    out
}

fn editor_completion_popup_style(style: &CodeEditorStyle) -> CompletionPopupStyle {
    CompletionPopupStyle {
        background: style.popup,
        border: Line::thin(style.popup_detail.fg),
        selected: style.popup_selected,
        selected_detail: style.popup_selected_detail,
        detail: style.popup_detail,
    }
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
        self.extra_cursors.clear();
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
            self.extra_cursors.clear();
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
            self.extra_cursors.clear();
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
        if delta == 0 || self.line_count() == 0 {
            return;
        }
        let rows = self.visual_rows_current();
        let Some((row_idx, current_col)) = self.visual_location_in_rows(&rows, self.cursor) else {
            return;
        };
        let target_row = (row_idx as i32 + delta).clamp(0, rows.len() as i32 - 1) as usize;
        if target_row == row_idx {
            return;
        }
        let target_col = self.preferred_col.unwrap_or(current_col);
        let row = rows[target_row];
        let (line_start, line_end) = self.line_bounds(row.line_idx);
        let chars: Vec<char> = self
            .text
            .chars()
            .skip(line_start)
            .take(line_end.saturating_sub(line_start))
            .collect();
        let seg_end = row.seg_end.min(chars.len());
        let seg_start = row.seg_start.min(seg_end);
        let seg_chars = &chars[seg_start..seg_end];
        let offset = char_offset_for_display_col(seg_chars, target_col, self.options.tab_width);
        self.move_to(line_start + seg_start + offset, extend);
        self.preferred_col = Some(target_col);
    }

    fn move_home(&mut self, extend: bool, whole_doc: bool) {
        if whole_doc {
            self.move_to(0, extend);
            return;
        }
        if self.options.soft_wrap {
            let rows = self.visual_rows_current();
            if let Some((row_idx, _)) = self.visual_location_in_rows(&rows, self.cursor) {
                let row = rows[row_idx];
                let (line_start, line_end) = self.line_bounds(row.line_idx);
                let chars: Vec<char> = self
                    .text
                    .chars()
                    .skip(line_start)
                    .take(line_end.saturating_sub(line_start))
                    .collect();
                let seg_end = row.seg_end.min(chars.len());
                let seg_start = row.seg_start.min(seg_end);
                let seg_chars = &chars[seg_start..seg_end];
                let first_non_ws = seg_chars
                    .iter()
                    .position(|c| !c.is_whitespace())
                    .unwrap_or(seg_chars.len());
                let current_off = self
                    .cursor
                    .saturating_sub(line_start + seg_start)
                    .min(seg_chars.len());
                let target_off = if current_off == first_non_ws {
                    0
                } else {
                    first_non_ws
                };
                self.move_to(line_start + seg_start + target_off, extend);
                return;
            }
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
        if self.options.soft_wrap {
            let rows = self.visual_rows_current();
            if let Some((row_idx, _)) = self.visual_location_in_rows(&rows, self.cursor) {
                let row = rows[row_idx];
                let (line_start, _) = self.line_bounds(row.line_idx);
                self.move_to(line_start + row.seg_end, extend);
                return;
            }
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
        if !self.extra_cursors.is_empty() {
            let chars: Vec<char> = self.text.chars().collect();
            let states = self.cursor_states_ordered();
            let mut any = false;
            let specs: Vec<CursorEditSpec> = states
                .into_iter()
                .enumerate()
                .map(|(owner, c)| {
                    if let Some((start, end)) = c.selection() {
                        any = true;
                        CursorEditSpec {
                            owner,
                            start,
                            end,
                            insert: String::new(),
                            caret_offset: 0,
                        }
                    } else if c.cursor > 0 {
                        let from = prev_cluster(&chars, c.cursor);
                        if from < c.cursor {
                            any = true;
                            CursorEditSpec {
                                owner,
                                start: from,
                                end: c.cursor,
                                insert: String::new(),
                                caret_offset: 0,
                            }
                        } else {
                            Self::passive_spec(c.cursor, owner)
                        }
                    } else {
                        Self::passive_spec(c.cursor, owner)
                    }
                })
                .collect();
            if !any {
                return false;
            }
            return self.apply_cursor_edit_specs(specs, EditKind::Backspace);
        }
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
        if !self.extra_cursors.is_empty() {
            let chars: Vec<char> = self.text.chars().collect();
            let len = chars.len();
            let states = self.cursor_states_ordered();
            let mut any = false;
            let specs: Vec<CursorEditSpec> = states
                .into_iter()
                .enumerate()
                .map(|(owner, c)| {
                    if let Some((start, end)) = c.selection() {
                        any = true;
                        CursorEditSpec {
                            owner,
                            start,
                            end,
                            insert: String::new(),
                            caret_offset: 0,
                        }
                    } else if c.cursor < len {
                        any = true;
                        let to = if chars[c.cursor] == '\n' {
                            c.cursor + 1
                        } else {
                            next_cluster(&chars, c.cursor)
                        };
                        CursorEditSpec {
                            owner,
                            start: c.cursor,
                            end: to,
                            insert: String::new(),
                            caret_offset: 0,
                        }
                    } else {
                        Self::passive_spec(c.cursor, owner)
                    }
                })
                .collect();
            if !any {
                return false;
            }
            return self.apply_cursor_edit_specs(specs, EditKind::Delete);
        }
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
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let states = self.cursor_states_ordered();
        let mut any = false;
        let specs: Vec<CursorEditSpec> = states
            .into_iter()
            .enumerate()
            .map(|(owner, c)| {
                if let Some((start, end)) = c.selection() {
                    any = true;
                    return CursorEditSpec {
                        owner,
                        start,
                        end,
                        insert: String::new(),
                        caret_offset: 0,
                    };
                }
                let mut i = c.cursor.min(len);
                let mut range = None;
                if direction > 0 {
                    if i < len {
                        while i < len && !is_word_char(chars[i]) {
                            i += 1;
                        }
                        while i < len && is_word_char(chars[i]) {
                            i += 1;
                        }
                        if i > c.cursor {
                            range = Some((c.cursor, i));
                        }
                    }
                } else if i > 0 {
                    while i > 0 && !is_word_char(chars[i - 1]) {
                        i -= 1;
                    }
                    while i > 0 && is_word_char(chars[i - 1]) {
                        i -= 1;
                    }
                    if i < c.cursor {
                        range = Some((i, c.cursor));
                    }
                }
                if let Some((start, end)) = range {
                    any = true;
                    CursorEditSpec {
                        owner,
                        start,
                        end,
                        insert: String::new(),
                        caret_offset: 0,
                    }
                } else {
                    Self::passive_spec(c.cursor, owner)
                }
            })
            .collect();
        if !any {
            return false;
        }
        self.apply_cursor_edit_specs(specs, EditKind::Other)
    }

    fn indent_text_for_newline(&self, index: usize, lang: &dyn CodeLanguage) -> String {
        let pos = self.line_col_at(index);
        let line0 = pos.line as usize - 1;
        let (line_start, line_end) = self.line_bounds(line0);
        let line_chars: Vec<char> = self
            .text
            .chars()
            .skip(line_start)
            .take(line_end - line_start)
            .collect();
        let cursor_off = index.saturating_sub(line_start).min(line_chars.len());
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
        insert
    }

    fn insert_newline(&mut self, lang: &dyn CodeLanguage) -> bool {
        let before = self.marker();
        let specs: Vec<CursorEditSpec> = if self.extra_cursors.is_empty() {
            if let Some(edit) = lang.newline_edit(&self.text, self.cursor, self.options.tab_width) {
                let char_len = self.char_len;
                let mut start = edit.start.min(char_len);
                let mut end = edit.end.min(char_len);
                if start > end {
                    std::mem::swap(&mut start, &mut end);
                }
                vec![CursorEditSpec {
                    owner: 0,
                    start,
                    end,
                    insert: edit.insert,
                    caret_offset: edit.caret,
                }]
            } else {
                self.default_newline_specs(lang)
            }
        } else {
            self.default_newline_specs(lang)
        };
        let changed = self.apply_cursor_edit_specs(specs, EditKind::Other);
        if changed {
            self.emit_diff(before);
        }
        changed
    }

    fn default_newline_specs(&self, lang: &dyn CodeLanguage) -> Vec<CursorEditSpec> {
        self.cursor_states_ordered()
            .into_iter()
            .enumerate()
            .map(|(owner, c)| {
                let insert = self.indent_text_for_newline(c.cursor, lang);
                let caret = insert.chars().count();
                let (start, end) = c.selection().unwrap_or((c.cursor, c.cursor));
                CursorEditSpec {
                    owner,
                    start,
                    end,
                    insert,
                    caret_offset: caret,
                }
            })
            .collect()
    }

    fn handle_char(&mut self, ch: char, lang: &dyn CodeLanguage) -> bool {
        let before = self.marker();
        let chars: Vec<char> = self.text.chars().collect();
        let next = chars.get(self.cursor).copied();
        if self.options.auto_close_brackets
            && self.extra_cursors.is_empty()
            && self.selection().is_none()
        {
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
        self.extra_cursors.clear();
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
        let col = self.cursor_local_display_col();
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
        self.extra_cursors.clear();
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
        self.extra_cursors.clear();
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
        self.extra_cursors.clear();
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

        if let Some(mut popup) = self.completion.clone() {
            match popup.state.handle_key(key) {
                CompletionOutcome::Changed => {
                    self.completion = Some(popup);
                    handled = true;
                    suppress_refresh = true;
                }
                CompletionOutcome::Accept(index) => {
                    self.completion = Some(popup);
                    handled = self.accept_completion(lang, index);
                    suppress_refresh = true;
                }
                CompletionOutcome::Close => {
                    self.completion = None;
                    self.needs_language_refresh = false;
                    handled = true;
                    suppress_refresh = true;
                }
                CompletionOutcome::Ignored => {}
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
        if !key.ctrl && !key.alt && key.key == Key::Esc && !self.extra_cursors.is_empty() {
            self.clear_extra_cursors();
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled: true,
                changed: false,
            };
        }
        if key.ctrl && key.alt && !key.shift && matches!(key.key, Key::Up | Key::Down) {
            handled = self.add_cursor_vertical(if key.key == Key::Up { -1 } else { 1 });
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled,
                changed: false,
            };
        }
        if key.ctrl && !key.alt && !key.shift && key.is_ctrl('d') {
            handled = self.add_next_occurrence();
            self.last_activity = ticks;
            self.emit_diff(before);
            return EditorOutcome {
                handled,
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
        if key.alt && !key.ctrl && matches!(key.key, Key::Char('r' | 'R')) {
            self.search.options.regex = !self.search.options.regex;
            self.recompute_search();
            self.pending_events.push(EditorEvent::SearchChanged);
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
        let base_h = if self.search.open {
            if self.search.replace_mode { 2 } else { 1 }
        } else {
            0
        };
        let show_error = self.search.open && self.search.regex_error.is_some() && rect.h > base_h;
        let search_h = (base_h + u16::from(show_error)).min(rect.h);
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
        let mut regex_rect = Rect::default();
        let mut error_rect = Rect::default();
        let mut replace_btn = Rect::default();
        let mut all_btn = Rect::default();
        if search_h > 0 && rect.w > 0 {
            let row0_y = rect.y;
            let label_w = 5u16.min(rect.w);
            let avail = rect.w.saturating_sub(label_w);
            let btn_w = if avail >= 16 { 6 } else { 0 };
            let regex_w = if avail >= 20 { 4 } else { 0 };
            let query_w = avail
                .saturating_sub(btn_w * 2 + regex_w)
                .max(1)
                .min(avail.max(1));
            query_rect = Rect::new(rect.x.saturating_add(label_w), row0_y, query_w, 1);
            let mut x = query_rect.right();
            if regex_w > 0 {
                regex_rect = Rect::new(x, row0_y, regex_w, 1);
                x = x.saturating_add(regex_w);
            }
            if btn_w > 0 {
                prev_rect = Rect::new(x, row0_y, btn_w, 1);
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
            if show_error && search_h > base_h {
                error_rect = Rect::new(rect.x, rect.y + base_h, rect.w, 1);
            }
        }
        EditorLayout {
            rect,
            search_bar,
            search_query: query_rect,
            search_replace: replace_rect,
            search_prev: prev_rect,
            search_next: next_rect,
            search_regex: regex_rect,
            search_error: error_rect,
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
        let rows = self.visual_rows_with_width(&visible, layout.code_area.w);
        let max_scroll = rows.len().saturating_sub(layout.code_area.h as usize);
        self.scroll_row = self.scroll_row.min(max_scroll);

        view.fill_char(rect, ' ', style.background);
        if self.search.open && !layout.search_bar.is_empty() {
            self.render_search_bar(view, &layout, style, ticks);
        }
        if !layout.gutter.is_empty() {
            view.fill_char(layout.gutter, ' ', style.gutter);
        }

        let cursor_line = self.cursor().line as usize - 1;
        let cursor_rect = self.cursor_screen_rect_for_index(&layout, &rows, self.cursor);
        let visible_rows = layout.code_area.h as usize;
        for row in 0..visible_rows {
            let Some(&vrow) = rows.get(self.scroll_row + row) else {
                break;
            };
            let line_idx = vrow.line_idx;
            let y = layout.code_area.y + row as u16;
            let line_no = line_idx as u32 + 1;
            let active = line_idx == cursor_line;
            let is_debug = self.debug_line == Some(line_no);
            let is_issue = self.line_has_issue(line_no);
            let first_seg = vrow.seg_idx == 0;

            // Row backgrounds (every visual row of the logical line).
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

            // Gutter contents (breakpoint/fold/line number on first visual row).
            let is_folded = self.collapsed.contains_key(&line_idx);
            let foldable = self
                .fold_ranges
                .get(line_idx)
                .and_then(|range| *range)
                .is_some_and(|(start, end)| start == line_idx && end > line_idx);
            if first_seg {
                if let Some(bp_x) = layout.bp_x
                    && self.breakpoints.contains(&line_no)
                {
                    view.print(bp_x, y, "●", style.breakpoint);
                }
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
            }

            // Code text.
            self.render_code_segment(view, &layout, y, vrow, is_folded, style);
        }

        // Cursor + IME anchor.
        let visible_cursor = self.cursor_visible(ticks);
        if !cursor_rect.is_empty() {
            if !self.composition.is_empty() {
                let preedit_style = style.text.underline();
                let chars: Vec<char> = self.composition.chars().collect();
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
            } else {
                if visible_cursor {
                    draw_cursor_cell(view, cursor_rect, style.cursor);
                }
                view.set_ime_position(cursor_rect.x, cursor_rect.y);
            }
        }
        if visible_cursor {
            for extra in &self.extra_cursors {
                let rect = self.cursor_screen_rect_for_index(&layout, &rows, extra.cursor);
                if rect.is_empty() || rect == cursor_rect {
                    continue;
                }
                draw_cursor_cell(view, rect, style.cursor);
            }
        }

        // Completion popup and signature hint.
        if let Some(mut popup) = self.completion.clone()
            && !layout.rect.is_empty()
        {
            let popup_style = editor_completion_popup_style(style);
            let _ = popup
                .state
                .render(view, cursor_rect, layout.rect, &popup_style);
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
        if !layout.search_regex.is_empty() {
            let active = self.search.options.regex;
            let st = if active {
                style.current_line_number
            } else {
                style.gutter_text
            };
            if active {
                view.fill_char(layout.search_regex, ' ', style.active_gutter);
            }
            view.print_aligned(
                layout.search_regex.x,
                row0,
                layout.search_regex.w,
                ".*",
                Align::Center,
                st,
            );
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
        if !layout.search_error.is_empty()
            && let Some(error) = self.search.regex_error.as_deref()
        {
            let text = format!("! {error}");
            view.print_clipped(
                layout.search_error.x,
                layout.search_error.y,
                layout.search_error.w,
                &text,
                style.diagnostic_error,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_code_segment(
        &self,
        view: &mut View<'_>,
        layout: &EditorLayout,
        y: u16,
        row: VisualRow,
        folded: bool,
        style: &CodeEditorStyle,
    ) {
        let area = layout.code_area;
        if area.is_empty() {
            return;
        }
        let line_idx = row.line_idx;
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
        let selections = self.all_selection_ranges();
        let search_ranges = self.line_search_ranges(line_idx, line_start, chars.len());
        let soft = self.options.soft_wrap;
        let scroll = if soft { 0 } else { self.scroll_col };
        let mut display_col = 0u16;
        let mut span_idx = 0usize;
        let mut search_idx = 0usize;
        let tab_width = self.options.tab_width.max(1);
        let seg_start = row.seg_start.min(chars.len());
        let seg_end = row.seg_end.min(chars.len()).max(seg_start);
        for (rel_i, &ch) in chars[seg_start..seg_end].iter().enumerate() {
            let i = seg_start + rel_i;
            let width = if ch == '\t' {
                tab_width - (display_col % tab_width)
            } else {
                char_width(ch)
            };
            if width == 0 {
                continue;
            }
            let char_style = if ch == '\t' {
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
            if selections.iter().any(|&(s, e)| global >= s && global < e) {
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
            if display_col + width > scroll && display_col < scroll + area.w {
                let rel = display_col.saturating_sub(scroll);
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
            if display_col >= scroll.saturating_add(area.w) {
                break;
            }
        }
        if folded && row.seg_idx + 1 == row.seg_count {
            let x = area.x + display_col.saturating_sub(scroll);
            if x < area.right() && display_col >= scroll {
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

    /// Cursor cell rectangle for a given editor `rect` in the same coordinate
    /// space passed to [`Self::render`]. Empty when the cursor is scrolled out
    /// of view.
    pub fn cursor_rect(&self, rect: Rect) -> Rect {
        let layout = self.layout(rect);
        let visible = self.visible_lines_with();
        let rows = self.visual_rows_with_width(&visible, layout.code_area.w);
        self.cursor_screen_rect_for_index(&layout, &rows, self.cursor)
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

        // Completion popup hover/click/wheel uses the shared popup primitive.
        if let Some(mut popup) = self.completion.clone() {
            let visible = self.visible_lines_with();
            let rows = self.visual_rows_with_width(&visible, layout.code_area.w);
            let cursor_rect = self.cursor_screen_rect_for_index(&layout, &rows, self.cursor);
            match popup.state.handle_mouse(cursor_rect, layout.rect, event) {
                CompletionOutcome::Accept(index) => {
                    self.completion = Some(popup);
                    self.accept_completion(lang, index);
                    self.last_activity = self.ticks;
                    self.emit_diff(before);
                    return EditorOutcome {
                        handled: true,
                        changed: self.revision != before.0,
                    };
                }
                CompletionOutcome::Changed => {
                    self.completion = Some(popup);
                    self.last_activity = self.ticks;
                    self.emit_diff(before);
                    return EditorOutcome {
                        handled: true,
                        changed: false,
                    };
                }
                CompletionOutcome::Close => {
                    self.completion = None;
                    self.needs_language_refresh = false;
                    self.last_activity = self.ticks;
                    self.emit_diff(before);
                    return EditorOutcome {
                        handled: true,
                        changed: false,
                    };
                }
                CompletionOutcome::Ignored => {
                    if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                        self.completion = None;
                        self.needs_language_refresh = false;
                    }
                }
            }
        }

        // Wheel scrolling anywhere in the editor.
        match event.kind {
            MouseKind::ScrollUp | MouseKind::ScrollDown if area.contains(event.x, event.y) => {
                if event.shift {
                    if !self.options.soft_wrap {
                        if matches!(event.kind, MouseKind::ScrollUp) {
                            self.scroll_col = self.scroll_col.saturating_sub(WHEEL_COLS as u16);
                        } else {
                            self.scroll_col = self.scroll_col.saturating_add(WHEEL_COLS as u16);
                        }
                    }
                } else if matches!(event.kind, MouseKind::ScrollUp) {
                    self.scroll_row = self.scroll_row.saturating_sub(WHEEL_LINES);
                } else {
                    self.scroll_row = self.scroll_row.saturating_add(WHEEL_LINES);
                }
                handled = true;
            }
            MouseKind::ScrollLeft | MouseKind::ScrollRight if area.contains(event.x, event.y) => {
                if !self.options.soft_wrap {
                    if matches!(event.kind, MouseKind::ScrollLeft) {
                        self.scroll_col = self.scroll_col.saturating_sub(WHEEL_COLS as u16);
                    } else {
                        self.scroll_col = self.scroll_col.saturating_add(WHEEL_COLS as u16);
                    }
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
                } else if layout.search_regex.contains(event.x, event.y) {
                    self.search.options.regex = !self.search.options.regex;
                    self.recompute_search();
                    self.pending_events.push(EditorEvent::SearchChanged);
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

        self.ensure_folds(lang);
        let visible = self.visible_lines_with();
        let rows = self.visual_rows_with_width(&visible, layout.code_area.w);

        // Gutter clicks.
        if !layout.gutter.is_empty() && layout.gutter.contains(event.x, event.y) {
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                let row = (event.y - layout.gutter.y) as usize;
                if let Some(&vrow) = rows.get(self.scroll_row + row) {
                    let line_idx = vrow.line_idx;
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
                        self.extra_cursors.clear();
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
                MouseKind::Down(MouseButton::Left) if event.alt => {
                    let idx = self.index_at_screen(&layout, &rows, event.x, event.y);
                    self.dragging = false;
                    handled = self.toggle_cursor(idx);
                    self.needs_language_refresh = true;
                }
                MouseKind::Down(MouseButton::Left) => {
                    let idx = self.index_at_screen(&layout, &rows, event.x, event.y);
                    self.dragging = true;
                    self.extra_cursors.clear();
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
                    let idx = self.index_at_screen(&layout, &rows, event.x, event.y);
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

    fn index_at_screen(&self, layout: &EditorLayout, rows: &[VisualRow], x: u16, y: u16) -> usize {
        let area = layout.code_area;
        if area.is_empty() || rows.is_empty() {
            return self.cursor.min(self.char_len);
        }
        let clamped_y = y.clamp(area.y, area.bottom().saturating_sub(1));
        let row = (clamped_y - area.y) as usize;
        let row_idx = (self.scroll_row + row).min(rows.len() - 1);
        let vrow = rows[row_idx];
        let line_idx = vrow.line_idx;
        let (start, end) = self.line_bounds(line_idx);
        let chars: Vec<char> = self.text.chars().skip(start).take(end - start).collect();
        if self.options.soft_wrap {
            let seg_end = vrow.seg_end.min(chars.len());
            let seg_start = vrow.seg_start.min(seg_end);
            let seg_chars = &chars[seg_start..seg_end];
            let target_col = if x < area.x {
                0
            } else {
                (x - area.x).min(area.w.saturating_sub(1))
            };
            let off = char_offset_for_display_col(seg_chars, target_col, self.options.tab_width);
            start + seg_start + off
        } else {
            let target_col = if x < area.x {
                self.scroll_col
            } else {
                self.scroll_col
                    .saturating_add((x - area.x).min(area.w.saturating_sub(1)))
            };
            let off = char_offset_for_display_col(&chars, target_col, self.options.tab_width);
            start + off
        }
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
    search_regex: Rect,
    search_error: Rect,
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

    struct NewlineInsertLanguage;

    impl CodeLanguage for NewlineInsertLanguage {
        fn name(&self) -> &str {
            "newline-insert"
        }

        fn newline_edit(&self, _text: &str, caret: usize, tab_width: u16) -> Option<NewlineEdit> {
            let insert = format!("\n{}", " ".repeat(tab_width as usize));
            let caret_offset = insert.chars().count();
            Some(NewlineEdit::insert(caret, insert, caret_offset))
        }
    }

    struct NewlineReplaceLanguage;

    impl CodeLanguage for NewlineReplaceLanguage {
        fn name(&self) -> &str {
            "newline-replace"
        }

        fn newline_edit(&self, text: &str, _caret: usize, _tab_width: u16) -> Option<NewlineEdit> {
            text.starts_with("old")
                .then(|| NewlineEdit::replace(0, 3, "new\n  ", 6))
        }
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
    fn newline_edit_hook_applies_language_insert_cursor_and_replacement() {
        // Language hook inserts custom text at the primary caret and places
        // the cursor at a relative char offset inside the inserted text.
        let lang = NewlineInsertLanguage;
        let mut editor = CodeEditorState::with_text("foo");
        editor.set_options(CodeEditorOptions {
            tab_width: 2,
            ..CodeEditorOptions::default()
        });
        editor.set_cursor_index(2);
        editor.handle_key(key(Key::Enter), 0, &lang);
        assert_eq!(editor.text(), "fo\n  o");
        assert_eq!(editor.cursor(), LineCol::new(2, 3));

        // Returned replacement range can replace a selection range; the
        // selection is cleared and the caret follows the relative offset.
        let lang = NewlineReplaceLanguage;
        let mut editor = CodeEditorState::with_text("oldtext");
        editor.select_range(0, 3);
        assert_eq!(editor.selected_text(), Some("old"));
        editor.handle_key(key(Key::Enter), 0, &lang);
        assert_eq!(editor.text(), "new\n  text");
        assert_eq!(editor.cursor(), LineCol::new(2, 3));
        assert!(editor.selection().is_none());

        // Hook returning None falls back to default newline behavior, including
        // selection replacement.
        let lang = SimpleLanguage::default();
        let mut editor = CodeEditorState::with_text("abc");
        editor.select_range(0, 3);
        editor.handle_key(key(Key::Enter), 0, &lang);
        assert_eq!(editor.text(), "\n");
        assert_eq!(editor.cursor(), LineCol::new(2, 1));

        // Default Enter behavior has no built-in bracket-pair expansion and
        // keeps multi-cursor newline insertion intact.
        let mut editor = CodeEditorState::with_text("on message BrakeInfo {}");
        let between = editor
            .text()
            .chars()
            .position(|c| c == '}')
            .expect("closing brace");
        editor.set_cursor_index(between);
        editor.handle_key(key(Key::Enter), 0, &lang);
        assert_eq!(editor.text(), "on message BrakeInfo {\n    }");
        assert_eq!(editor.cursor(), LineCol::new(2, 5));

        let mut editor = CodeEditorState::with_text("a\nb");
        editor.set_cursors(&[EditorCursor::new(0), EditorCursor::new(2)]);
        editor.handle_key(key(Key::Enter), 0, &lang);
        assert_eq!(editor.text(), "\na\n\nb");
        assert_eq!(editor.cursor_count(), 2);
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
            regex: false,
        });
        assert_eq!(editor.search_matches().len(), 2); // foo and foo in food
        editor.set_search_options(SearchOptions {
            case_sensitive: false,
            whole_word: true,
            regex: false,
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
    fn completion_popup_selected_detail_is_aa_readable_across_themes() {
        fn contrast(a: crate::color::Color, b: crate::color::Color) -> f64 {
            let lum = |c: crate::color::Color| {
                let (r, g, b) = c.resolve((0, 0, 0));
                let linear = |v: u8| {
                    let s = f64::from(v) / 255.0;
                    if s <= 0.04045 {
                        s / 12.92
                    } else {
                        ((s + 0.055) / 1.055).powf(2.4)
                    }
                };
                0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
            };
            let (la, lb) = (lum(a), lum(b));
            (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
        }

        let lang = TestLanguage;
        let rect = Rect::new(0, 0, 40, 8);
        for theme in [
            crate::Theme::orange(),
            crate::Theme::roxy(),
            crate::Theme::dark(),
        ] {
            let p = theme.palette;
            let style = CodeEditorStyle::from_theme(&theme);
            let mut editor = CodeEditorState::with_text("");
            editor.handle_key(alt(Key::Char('/')), 0, &lang);
            assert_eq!(editor.completion_selected(), Some(0));

            let mut buf = Buffer::new(40, 8);
            let metrics = {
                let mut view = buf.view();
                editor.render(&mut view, rect, &lang, &style, 1)
            };
            let anchor = metrics.cursor_rect;
            let state = &editor.completion.as_ref().unwrap().state;
            let layout = state.layout(anchor, rect).expect("completion popup layout");
            let selected_row = layout.rect.y;
            let detail_x = layout.rect.x + layout.label_width + 2;

            // Selected row label/detail use explicit theme-derived styles with
            // AA contrast; detail is visually distinct from both label and the
            // unselected detail color, and never uses the semantic error color.
            let label_cell = buf.cell(layout.rect.x + 1, selected_row);
            let detail_cell = buf.cell(detail_x, selected_row);
            assert_eq!(detail_cell.ch, 'b'); // "builtin" detail starts here
            assert_eq!(
                detail_cell.style.fg, style.popup_selected_detail.fg,
                "selected detail should use popup_selected_detail"
            );
            assert_eq!(detail_cell.style.bg, p.primary);
            assert_eq!(label_cell.style.bg, p.primary);
            assert_ne!(detail_cell.style.fg, label_cell.style.fg);
            assert_ne!(
                detail_cell.style.fg, style.popup_detail.fg,
                "selected detail must not reuse the unselected muted detail color"
            );
            assert_ne!(
                detail_cell.style.fg, p.error,
                "selected detail must not use the semantic error color"
            );
            assert!(
                contrast(detail_cell.style.fg, detail_cell.style.bg) >= 4.5,
                "selected detail contrast is below AA: {theme:?}"
            );
            assert!(
                contrast(label_cell.style.fg, label_cell.style.bg) >= 4.5,
                "selected label contrast is below AA: {theme:?}"
            );

            // Unselected row detail remains readable via the unselected color.
            let unselected_detail = buf.cell(detail_x, selected_row + 1);
            assert_eq!(unselected_detail.ch, 'b');
            assert_eq!(unselected_detail.style.fg, style.popup_detail.fg);
            assert_eq!(unselected_detail.style.bg, style.popup.bg);
            assert!(contrast(unselected_detail.style.fg, unselected_detail.style.bg) >= 4.5);
        }
    }

    #[test]
    fn completion_popup_reuses_shared_primitive_for_mouse_and_border() {
        let lang = TestLanguage;
        let mut editor = CodeEditorState::with_text("");
        editor.handle_key(alt(Key::Char('/')), 0, &lang);
        assert_eq!(editor.completion_selected(), Some(0));
        let rect = Rect::new(0, 0, 40, 8);
        let style = CodeEditorStyle::dark();
        let mut buf = Buffer::new(40, 8);
        let metrics = {
            let mut view = buf.view();
            editor.render(&mut view, rect, &lang, &style, 1)
        };
        let anchor = metrics.cursor_rect;
        let popup_rect = editor
            .completion
            .as_ref()
            .unwrap()
            .state
            .popup_rect(anchor, rect)
            .expect("completion popup geometry");
        assert!(!popup_rect.is_empty());
        // The reusable primitive draws a boundary rule using the editor popup
        // detail color as the border.
        assert_eq!(
            buf.horizontal_rule(popup_rect.x, popup_rect.y),
            Some(Line::thin(style.popup_detail.fg))
        );
        // Hover selects the second candidate via the shared mouse handler.
        let hover = mouse(popup_rect.x + 1, popup_rect.y + 1, MouseKind::Move, 0);
        let outcome = editor.handle_mouse(rect, hover, &lang);
        assert!(outcome.handled);
        assert_eq!(editor.completion_selected(), Some(1));
        // Left click accepts the hovered row.
        let click = mouse(
            popup_rect.x + 1,
            popup_rect.y + 1,
            MouseKind::Down(MouseButton::Left),
            1,
        );
        let outcome = editor.handle_mouse(rect, click, &lang);
        assert!(outcome.handled);
        assert!(outcome.changed);
        assert!(editor.completion_items().is_none());
        assert_eq!(editor.text(), "println()");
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
        // The cursor cell uses the primary cursor color; check the rest of
        // the debug line background next to it.
        assert_eq!(
            buf.cell(metrics.code.x + 1, 0).style.bg,
            style.debug_line.bg
        );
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

    #[test]
    fn multi_cursor_api_mouse_editing_copy_paste_and_undo() {
        let lang = SimpleLanguage::default();
        let mut editor = CodeEditorState::with_text("foo bar\nfoo baz");
        editor.set_cursors(&[
            EditorCursor::with_selection(0, 3),
            EditorCursor::with_selection(8, 11),
        ]);
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(editor.cursors().len(), 2);
        assert_eq!(editor.extra_cursors().len(), 1);
        assert_eq!(
            editor.selected_texts(),
            vec!["foo".to_string(), "foo".to_string()]
        );
        assert_eq!(editor.copy_selection().as_deref(), Some("foo\nfoo"));

        // One multi-cursor replacement is a single undo group.
        editor.insert_text("X");
        assert_eq!(editor.text(), "X bar\nX baz");
        assert_eq!(editor.cursor(), LineCol::new(1, 2));
        assert_eq!(editor.extra_cursors(), &[EditorCursor::new(7)]);
        assert!(editor.undo());
        assert_eq!(editor.text(), "foo bar\nfoo baz");
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(editor.selection(), Some((0, 3)));
        assert_eq!(editor.extra_cursors()[0].selection(), Some((8, 11)));
        assert!(editor.redo());
        assert_eq!(editor.text(), "X bar\nX baz");

        // Paste/insert at multiple carets and backspace/delete all cursors.
        let mut ed = CodeEditorState::with_text("aa\nbb");
        ed.set_cursors(&[EditorCursor::new(2), EditorCursor::new(5)]);
        ed.paste("!");
        assert_eq!(ed.text(), "aa!\nbb!");
        assert_eq!(ed.cursor_count(), 2);

        let mut ed = CodeEditorState::with_text("aa\nbb");
        ed.set_cursors(&[EditorCursor::new(2), EditorCursor::new(5)]);
        let outcome = ed.handle_key(key(Key::Backspace), 0, &lang);
        assert!(outcome.changed);
        assert_eq!(ed.text(), "a\nb");
        assert_eq!(ed.cursor_count(), 2);
        assert!(ed.undo());
        assert_eq!(ed.text(), "aa\nbb");

        let mut ed = CodeEditorState::with_text("ab\ncd");
        ed.set_cursors(&[EditorCursor::new(0), EditorCursor::new(3)]);
        ed.handle_key(key(Key::Delete), 0, &lang);
        assert_eq!(ed.text(), "b\nd");

        // Copy/cut with multiple selections and paste at multiple cursors.
        let mut ed = CodeEditorState::with_text("foo foo");
        ed.set_cursors(&[
            EditorCursor::with_selection(0, 3),
            EditorCursor::with_selection(4, 7),
        ]);
        assert_eq!(ed.copy_selection().as_deref(), Some("foo\nfoo"));
        assert_eq!(ed.cut_selection().as_deref(), Some("foo\nfoo"));
        assert_eq!(ed.text(), " ");
        assert!(ed.undo());
        assert_eq!(ed.text(), "foo foo");
        ed.set_cursors(&[EditorCursor::new(0), EditorCursor::new(4)]);
        ed.paste("X");
        assert_eq!(ed.text(), "Xfoo Xfoo");

        // Public add/toggle/clear APIs and Alt+Click toggling.
        let mut ed = CodeEditorState::with_text("abc\ndef");
        assert!(ed.add_cursor(5));
        assert_eq!(ed.cursor_count(), 2);
        assert!(ed.toggle_cursor(5));
        assert_eq!(ed.cursor_count(), 1);
        assert!(!ed.toggle_cursor(0));
        assert!(ed.add_cursor_selection(0, 2));
        assert_eq!(ed.extra_cursors().len(), 1);
        ed.clear_extra_cursors();
        assert_eq!(ed.cursor_count(), 1);

        let (_, metrics) = render(&mut ed, &lang, 40, 8, 0);
        let code = metrics.code;
        let alt_down = MouseEvent {
            alt: true,
            ..mouse(code.x + 2, code.y, MouseKind::Down(MouseButton::Left), 1)
        };
        let outcome = ed.handle_mouse(Rect::new(0, 0, 40, 8), alt_down, &lang);
        assert!(outcome.handled);
        assert_eq!(ed.cursor_count(), 2);
        let outcome = ed.handle_mouse(Rect::new(0, 0, 40, 8), alt_down, &lang);
        assert!(outcome.handled);
        assert_eq!(ed.cursor_count(), 1);
    }

    #[test]
    fn multi_cursor_keyboard_add_next_and_vertical_and_render() {
        let lang = SimpleLanguage::default();
        let mut editor = CodeEditorState::with_text("foo bar foo baz foo");
        assert_eq!(editor.cursor_index(), 0);
        assert!(editor.add_next_occurrence());
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(editor.selection(), Some((0, 3)));
        assert_eq!(editor.extra_cursors()[0].selection(), Some((8, 11)));
        assert!(editor.add_next_occurrence());
        assert_eq!(editor.cursor_count(), 3);
        assert_eq!(editor.extra_cursors()[1].selection(), Some((16, 19)));

        let mut editor = CodeEditorState::with_text("x x");
        editor.set_cursor_index(0);
        let ctrl_d = KeyEvent {
            key: Key::Char('d'),
            ctrl: true,
            alt: false,
            shift: false,
        };
        let outcome = editor.handle_key(ctrl_d, 0, &lang);
        assert!(outcome.handled);
        assert_eq!(editor.cursor_count(), 2);

        let mut editor = CodeEditorState::with_text("abcd\nx\nabcdef");
        editor.set_cursor_index(2);
        let down = KeyEvent {
            key: Key::Down,
            ctrl: true,
            alt: true,
            shift: false,
        };
        assert!(editor.handle_key(down, 0, &lang).handled);
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(editor.extra_cursors()[0].cursor, 6);
        assert!(editor.handle_key(down, 1, &lang).handled);
        assert_eq!(editor.cursor_count(), 3);
        assert_eq!(editor.extra_cursors()[1].cursor, 9);

        let mut editor = CodeEditorState::with_text("abcd\nx\nabcdef");
        editor.set_cursor_index(9); // line 3 col 3
        let up = KeyEvent {
            key: Key::Up,
            ctrl: true,
            alt: true,
            shift: false,
        };
        assert!(editor.handle_key(up, 2, &lang).handled);
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(editor.extra_cursors()[0].cursor, 6);
        assert!(editor.handle_key(up, 3, &lang).handled);
        assert_eq!(editor.cursor_count(), 3);
        assert_eq!(editor.extra_cursors()[0].cursor, 2);
        // Escape clears extra cursors while keeping the primary.
        let _ = editor.handle_key(
            KeyEvent {
                key: Key::Esc,
                ctrl: false,
                alt: false,
                shift: false,
            },
            3,
            &lang,
        );
        assert_eq!(editor.cursor_count(), 1);

        // Extra cursor cells and selection highlights render.
        let style = CodeEditorStyle::dark();
        let mut editor = CodeEditorState::with_text("abc\ndef\nghi");
        editor.set_cursors(&[
            EditorCursor::with_selection(0, 2),
            EditorCursor::with_selection(5, 7),
        ]);
        let mut buf = Buffer::new(30, 6);
        let metrics = {
            let mut view = buf.view();
            editor.render(&mut view, Rect::new(0, 0, 30, 6), &lang, &style, 0)
        };
        assert_eq!(buf.cell(metrics.code.x, 0).style.bg, style.selection.bg);
        assert_eq!(buf.cell(metrics.code.x + 1, 1).style.bg, style.selection.bg);
        // Primary cursor at end of selection (index 2 on line 1) and extra
        // cursor at index 7 (line 2, col 3) both get cursor styling.
        let p = editor.cursor_screen_rect_at(Rect::new(0, 0, 30, 6), 2);
        let e = editor.cursor_screen_rect_at(Rect::new(0, 0, 30, 6), 7);
        assert!(!p.is_empty());
        assert!(!e.is_empty());
        assert_eq!(buf.cell(p.x, p.y).style.bg, style.cursor.bg);
        assert_eq!(buf.cell(e.x, e.y).style.bg, style.cursor.bg);
        assert_eq!(buf.cell(p.x, p.y).style.fg, style.cursor.fg);
        assert_eq!(buf.cell(e.x, e.y).style.fg, style.cursor.fg);
        // Reveal + render keeps primary cursor in view.
        editor.reveal(3, 1);
        let (_, metrics) = render(&mut editor, &lang, 30, 6, 0);
        assert!(!metrics.cursor_rect.is_empty());
        assert_eq!(editor.cursor(), LineCol::new(3, 1));
    }

    #[test]
    fn soft_wrap_render_vertical_mouse_selection_debug_and_search() {
        let lang = SimpleLanguage::new(["let"]);
        let opts = CodeEditorOptions {
            soft_wrap: true,
            ..Default::default()
        };
        let mut editor = CodeEditorState::with_text("0123456789ABCDEF");
        editor.set_options(opts);
        // Total width 13: gutter is 5 cells (bp+fold+2 digits+separator),
        // leaving an 8-cell code viewport -> wraps after 8 chars.
        let (buf, metrics) = render(&mut editor, &lang, 13, 4, 0);
        assert_eq!(metrics.code.w, 8);
        assert_eq!(metrics.scroll_col, 0);
        assert!(row_text(&buf, 0).contains("01234567"));
        assert!(row_text(&buf, 1).contains("89ABCDEF"));
        assert!(row_text(&buf, 0).contains('1'));
        // Continuation row has no repeated line number.
        let second_row_gutter = (0..metrics.code.x)
            .map(|x| buf.cell(x, 1).ch)
            .collect::<String>();
        assert!(!second_row_gutter.contains('1'));

        // Vertical movement follows visual rows and preserves the visual col.
        editor.set_cursor_index(2);
        editor.handle_key(key(Key::Down), 0, &lang);
        assert_eq!(editor.cursor_index(), 10);
        editor.handle_key(key(Key::Up), 1, &lang);
        assert_eq!(editor.cursor_index(), 2);
        editor.handle_key(key(Key::Home), 2, &lang);
        assert_eq!(editor.cursor_index(), 0);
        editor.handle_key(key(Key::End), 3, &lang);
        assert_eq!(editor.cursor_index(), 8);

        // Mouse mapping and drag selection across wrapped visual rows.
        let rect = Rect::new(0, 0, 13, 4);
        let code = metrics.code;
        let click_top = mouse(code.x + 2, code.y, MouseKind::Down(MouseButton::Left), 1);
        editor.handle_mouse(rect, click_top, &lang);
        assert_eq!(editor.cursor_index(), 2);
        let drag_bottom = mouse(
            code.x + 3,
            code.y + 1,
            MouseKind::Drag(MouseButton::Left),
            0,
        );
        editor.handle_mouse(rect, drag_bottom, &lang);
        assert_eq!(editor.selection(), Some((2, 11)));
        let _ = editor.handle_mouse(
            rect,
            mouse(code.x + 3, code.y + 1, MouseKind::Up(MouseButton::Left), 0),
            &lang,
        );
        // Horizontal wheel scrolling is disabled while soft-wrapped.
        editor.handle_mouse(
            rect,
            mouse(code.x + 1, code.y, MouseKind::ScrollRight, 0),
            &lang,
        );
        let (_, metrics) = render(&mut editor, &lang, 13, 4, 0);
        assert_eq!(metrics.scroll_col, 0);

        // Breakpoint/debug/issue backgrounds cover every visual row of the
        // logical line; line number and breakpoint appear only on row 0.
        editor.set_cursor_index(0);
        editor.set_breakpoints(&[1]);
        editor.set_debug_line(Some(1));
        let (buf, metrics) = render(&mut editor, &lang, 13, 4, 0);
        assert_eq!(buf.cell(0, 0).ch, '●');
        assert_eq!(
            buf.cell(metrics.code.x + 1, 0).style.bg,
            CodeEditorStyle::dark().debug_line.bg
        );
        assert_eq!(
            buf.cell(metrics.code.x, 1).style.bg,
            CodeEditorStyle::dark().debug_line.bg
        );
        assert_ne!(buf.cell(0, 1).ch, '●');

        // Search highlight crosses the wrap boundary: query "6789" covers
        // cols 6-7 on row 0 and cols 0-1 on row 1.
        editor.open_search(false);
        editor.set_search_query("6789");
        let style = CodeEditorStyle::dark();
        let mut buf = Buffer::new(13, 4);
        let metrics = {
            let mut view = buf.view();
            editor.render(&mut view, Rect::new(0, 0, 13, 4), &lang, &style, 0)
        };
        assert_eq!(metrics.code.y, 1); // search bar occupies one row
        let row0 = metrics.code.y;
        let row1 = metrics.code.y + 1;
        assert_eq!(
            buf.cell(metrics.code.x + 6, row0).style.bg,
            style.search_match_current.bg
        );
        assert_eq!(
            buf.cell(metrics.code.x + 7, row0).style.bg,
            style.search_match_current.bg
        );
        assert_eq!(
            buf.cell(metrics.code.x, row1).style.bg,
            style.search_match_current.bg
        );
        assert_eq!(
            buf.cell(metrics.code.x + 1, row1).style.bg,
            style.search_match_current.bg
        );
    }

    #[test]
    fn soft_wrap_scroll_reveal_and_option_toggle() {
        let lang = SimpleLanguage::default();
        let text = (0..10)
            .map(|_| "0123456789ABCDEF".to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut editor = CodeEditorState::with_text(text);
        let opts = CodeEditorOptions {
            soft_wrap: true,
            ..Default::default()
        };
        editor.set_options(opts);
        let rect = Rect::new(0, 0, 13, 3);
        let (_, _) = {
            let (buf, metrics) = render(&mut editor, &lang, 13, 3, 0);
            assert_eq!(metrics.code.w, 8);
            let _ = buf;
            (buf, metrics)
        };
        // Reveal on line 8, column 3 wraps to visual row 14 and scrolls.
        editor.reveal(8, 3);
        let (_, metrics) = render(&mut editor, &lang, 13, 3, 0);
        assert_eq!(metrics.scroll_row, 12);
        assert_eq!(metrics.scroll_col, 0);
        assert!(!metrics.cursor_rect.is_empty());
        editor.reveal(8, 10);
        let (_, metrics) = render(&mut editor, &lang, 13, 3, 0);
        assert_eq!(metrics.scroll_row, 13);
        assert!(!metrics.cursor_rect.is_empty());

        // Scroll down with wheel, then toggle wrap off/on: top logical line
        // is preserved when reflowing.
        editor.reveal(1, 1);
        render(&mut editor, &lang, 13, 3, 0);
        let wheel = mouse(1, 1, MouseKind::ScrollDown, 0);
        editor.handle_mouse(rect, wheel, &lang);
        let (_, metrics) = render(&mut editor, &lang, 13, 3, 0);
        assert_eq!(metrics.scroll_row, 3);
        let mut off = editor.options();
        off.soft_wrap = false;
        editor.set_options(off);
        let (_, metrics) = render(&mut editor, &lang, 13, 3, 0);
        assert_eq!(metrics.scroll_row, 1);
        assert_eq!(metrics.scroll_col, 0);
        let mut on = editor.options();
        on.soft_wrap = true;
        editor.set_options(on);
        let (_, metrics) = render(&mut editor, &lang, 13, 3, 0);
        assert_eq!(metrics.scroll_row, 2);

        // Wide CJK glyphs stay intact across a wrap boundary.
        let mut cjk = CodeEditorState::with_text("中文中文");
        let opts = CodeEditorOptions {
            soft_wrap: true,
            ..Default::default()
        };
        cjk.set_options(opts);
        let (buf, metrics) = render(&mut cjk, &lang, 9, 4, 0); // code width 4
        assert_eq!(metrics.code.w, 4);
        assert!(row_text(&buf, 0).contains("中文"));
        assert!(row_text(&buf, 1).contains("中文"));
        // Click on the second visual row lands at the third scalar char.
        let rect = Rect::new(0, 0, 9, 4);
        cjk.handle_mouse(
            rect,
            mouse(
                metrics.code.x,
                metrics.code.y + 1,
                MouseKind::Down(MouseButton::Left),
                1,
            ),
            &lang,
        );
        assert_eq!(cjk.cursor_index(), 2);
    }

    #[test]
    fn regex_search_options_replace_and_invalid_errors() {
        let lang = SimpleLanguage::default();
        let mut editor = CodeEditorState::with_text("abc 123\nfoo_bar\nfoo foo\nstart end");
        let regex_opts = SearchOptions {
            case_sensitive: true,
            whole_word: false,
            regex: true,
        };
        editor.set_search_options(regex_opts);
        editor.set_search_query("foo|123");
        assert_eq!(editor.search_error(), None);
        let matches: Vec<(usize, usize)> = editor
            .search_matches()
            .iter()
            .map(|m| (m.start, m.end))
            .collect();
        assert_eq!(matches, vec![(4, 7), (8, 11), (16, 19), (20, 23)]);

        // Anchors, classes, quantifiers and groups.
        editor.set_search_query("^[a-z]+");
        assert_eq!(editor.search_matches().len(), 4);
        editor.set_search_query(r"\d+");
        assert_eq!(editor.search_matches().len(), 1);
        editor.set_search_query("o{2}");
        assert!(editor.search_matches().is_empty()); // braces are literal unless compiled

        // Case-insensitive regex default.
        let mut ci = CodeEditorState::with_text("Foo FOO food");
        ci.set_search_options(SearchOptions {
            case_sensitive: false,
            whole_word: false,
            regex: true,
        });
        ci.set_search_query("foo");
        assert_eq!(ci.search_matches().len(), 3);
        ci.set_search_options(SearchOptions {
            case_sensitive: false,
            whole_word: true,
            regex: true,
        });
        assert_eq!(ci.search_matches().len(), 2);

        // Replacement with capture groups, $0 / $$ and replace_current.
        let mut editor = CodeEditorState::with_text("name: alice, age: 30");
        editor.open_search(true);
        editor.set_search_options(SearchOptions {
            case_sensitive: true,
            whole_word: false,
            regex: true,
        });
        editor.set_search_query(r"([a-z]+): ([a-z0-9]+)");
        editor.set_search_replacement("$2($1)");
        assert_eq!(editor.search_matches().len(), 2);
        assert_eq!(editor.replace_all(), 2);
        assert_eq!(editor.text(), "alice(name), 30(age)");
        assert!(editor.undo());
        assert_eq!(editor.text(), "name: alice, age: 30");
        assert!(editor.search_next());
        editor.set_search_replacement("[$0|$$]");
        assert!(editor.replace_current());
        assert_eq!(editor.text(), "[name: alice|$], age: 30");

        // Invalid regex exposes an error, preserves old matches/current and
        // refuses replacement; fixing the pattern recovers.
        let mut editor = CodeEditorState::with_text("foo foo");
        editor.open_search(false);
        editor.set_search_options(SearchOptions {
            case_sensitive: true,
            whole_word: false,
            regex: true,
        });
        editor.set_search_query("foo");
        let old_matches: Vec<SearchMatch> = editor.search_matches().to_vec();
        let old_current = editor.selection();
        editor.set_search_query("(foo");
        assert!(editor.search_error().is_some());
        assert_eq!(editor.search_matches(), old_matches.as_slice());
        assert_eq!(editor.selection(), old_current);
        editor.set_search_replacement("X");
        assert_eq!(editor.replace_all(), 0);
        assert_eq!(editor.text(), "foo foo");
        let (buf, metrics) = render(&mut editor, &lang, 40, 8, 0);
        assert_eq!(metrics.search_bar.h, 2);
        assert!(row_text(&buf, 1).contains("unclosed group"));
        editor.set_search_query("fo+");
        assert_eq!(editor.search_error(), None);
        assert_eq!(editor.search_matches().len(), 2);
        editor.set_search_query("(a+)+b");
        assert_eq!(editor.search_matches().len(), 0);
        assert_eq!(editor.search_error(), None);

        // Search bar regex toggle button switches regex mode on click.
        let mut editor = CodeEditorState::with_text("foo");
        editor.open_search(false);
        editor.set_search_query("f.o");
        assert!(editor.search_matches().is_empty());
        let rect = Rect::new(0, 0, 40, 8);
        let _ = render(&mut editor, &lang, 40, 8, 0);
        let layout = editor.layout(rect);
        assert!(!layout.search_regex.is_empty());
        let click = mouse(
            layout.search_regex.x + 1,
            layout.search_regex.y,
            MouseKind::Down(MouseButton::Left),
            1,
        );
        editor.handle_mouse(rect, click, &lang);
        assert!(editor.search_options().regex);
        assert_eq!(editor.search_matches().len(), 1);
    }
}
