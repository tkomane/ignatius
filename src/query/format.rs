//! Conservative, local SQL formatting.
//!
//! Formatting is a presentation aid, not a parser and not a query rewrite. The
//! pieces come from `query::lexer`, which reads as PostgreSQL does. The formatter
//! copies protected regions exactly, and changes
//! only whitespace and layout outside them. Ambiguous input is refused rather
//! than guessed.

use crate::query::lexer;
use std::fmt;

/// The largest source buffer the formatter will derive a second string from.
pub const MAX_FORMAT_BYTES: usize = 1024 * 1024;

/// A deterministic formatted buffer and the cursor position that belongs in it.
#[derive(PartialEq, Eq)]
pub struct FormattedSql {
    /// The formatted SQL text.
    pub text: String,
    /// A UTF-8-safe byte offset mapped from the source cursor.
    pub cursor: usize,
}

impl fmt::Debug for FormattedSql {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FormattedSql")
            .field("text", &"<hidden>")
            .field("cursor", &self.cursor)
            .finish()
    }
}

/// A protected lexical region that could not be closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectedRegion {
    /// A single-quoted string literal.
    StringLiteral,
    /// A double-quoted identifier.
    QuotedIdentifier,
    /// A dollar-quoted body.
    DollarQuotedBody,
    /// A nested block comment.
    BlockComment,
}

impl ProtectedRegion {
    /// Plain-language label for refusal and diagnostic text.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::StringLiteral => "string literal",
            Self::QuotedIdentifier => "quoted identifier",
            Self::DollarQuotedBody => "dollar-quoted body",
            Self::BlockComment => "block comment",
        }
    }
}

/// Why formatting was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatError {
    /// The source is over the bounded formatter input size.
    TooLarge {
        /// Raw UTF-8 byte count.
        bytes: usize,
    },
    /// A protected region has no closing delimiter.
    Unterminated {
        /// The protected region kind.
        kind: ProtectedRegion,
        /// Source byte where the region began.
        position: usize,
    },
}

impl FormatError {
    /// Safe wording suitable for a visible notice. It never includes source
    /// text, only a kind, count, and source location.
    #[must_use]
    pub fn message(self, source: &str) -> String {
        match self {
            Self::TooLarge { bytes } => format!(
                "Format skipped: the buffer is {bytes} bytes, over the 1 MiB limit. Save the query as a file, then format a smaller buffer."
            ),
            Self::Unterminated { kind, position } => {
                let (line, column) = source_position(source, position);
                format!(
                    "Format skipped: the {} at line {line}, column {column} is not closed. Close it, then format again.",
                    kind.label()
                )
            }
        }
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes } => {
                write!(f, "format input is {bytes} bytes, over the 1 MiB limit")
            }
            Self::Unterminated { kind, .. } => {
                write!(f, "unterminated {}", kind.label())
            }
        }
    }
}

impl std::error::Error for FormatError {}

/// Formats a complete SQL buffer and maps a source cursor into the result.
///
/// The cursor is clamped to a character boundary if a caller supplies an
/// invalid byte offset. The application editor already guarantees a valid
/// offset; clamping keeps this pure boundary safe for other callers too.
pub fn format_sql(source: &str, cursor: usize) -> Result<FormattedSql, FormatError> {
    if source.len() > MAX_FORMAT_BYTES {
        return Err(FormatError::TooLarge {
            bytes: source.len(),
        });
    }

    let cursor = clamp_cursor(source, cursor);
    let tokens = scan(source)?;
    if tokens.is_empty() || tokens.iter().all(|token| token.is_comment()) {
        return Ok(FormattedSql {
            text: source.to_owned(),
            cursor,
        });
    }

    let mut renderer = Renderer::new(source, &tokens, cursor);
    renderer.render();
    let (text, mapped_cursor) = renderer.finish();
    Ok(FormattedSql {
        text,
        cursor: mapped_cursor,
    })
}

/// Returns whether a source buffer contains only complete comments and
/// whitespace. An unterminated protected region is not comment-only, because
/// callers need to report the refusal rather than silently treating it as an
/// empty buffer.
pub(crate) fn is_comment_only(source: &str) -> bool {
    scan(source).is_ok_and(|tokens| tokens.iter().all(|token| token.is_comment()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Word,
    Number,
    StringLiteral,
    QuotedIdentifier,
    DollarQuoted,
    Parameter,
    LineComment,
    BlockComment,
    Symbol,
}

impl TokenKind {
    const fn is_atom(self) -> bool {
        matches!(
            self,
            Self::Word
                | Self::Number
                | Self::StringLiteral
                | Self::QuotedIdentifier
                | Self::DollarQuoted
                | Self::Parameter
        )
    }

    const fn is_comment(self) -> bool {
        matches!(self, Self::LineComment | Self::BlockComment)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Token {
    start: usize,
    end: usize,
    kind: TokenKind,
    line_break_before: bool,
}

impl Token {
    fn text(self, source: &str) -> &str {
        &source[self.start..self.end]
    }

    const fn is_comment(self) -> bool {
        self.kind.is_comment()
    }
}

/// The style's maximum visible indentation. Deeply nested SQL stays bounded
/// instead of consuming a whole narrow terminal with spaces.
const MAX_INDENT: usize = 40;

/// Pre-allocated spaces matching [`MAX_INDENT`] so indentation never allocates.
const INDENT_SPACES: &str = "                                        ";

/// Longest SQL keyword recognised by the formatter (`"intersect"`, `"returning"`).
const MAX_KEYWORD_LEN: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clause {
    None,
    With,
    Select,
    From,
    Where,
    Join,
    On,
    Group,
    Having,
    Order,
    Values,
    Set,
    Returning,
    Other,
}

impl Clause {
    const fn accepts_top_level_list(self) -> bool {
        matches!(
            self,
            Self::With | Self::Select | Self::From | Self::Values | Self::Set | Self::Returning
        )
    }

    const fn boolean_predicate(self) -> bool {
        matches!(self, Self::Where | Self::On | Self::Having)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PreviousToken {
    kind: TokenKind,
    start: usize,
    end: usize,
    unary_operator: bool,
}

impl PreviousToken {
    fn text(self, source: &str) -> &str {
        &source[self.start..self.end]
    }
}

struct Renderer<'a> {
    source: &'a str,
    tokens: &'a [Token],
    output: String,
    source_cursor: usize,
    mapped_cursor: Option<usize>,
    previous_source_end: usize,
    line_started: bool,
    parens: Vec<bool>,
    clause_stack: Vec<Clause>,
    clause: Clause,
    between_pending: bool,
    previous: Option<PreviousToken>,
    pending_indent: Option<usize>,
    trailing_newline: bool,
}

impl<'a> Renderer<'a> {
    fn new(source: &'a str, tokens: &'a [Token], source_cursor: usize) -> Self {
        Self {
            source,
            tokens,
            output: String::with_capacity(source.len().saturating_add(64)),
            source_cursor,
            mapped_cursor: None,
            previous_source_end: 0,
            line_started: false,
            parens: Vec::new(),
            clause_stack: Vec::new(),
            clause: Clause::None,
            between_pending: false,
            previous: None,
            pending_indent: None,
            trailing_newline: source.ends_with(['\n', '\r']),
        }
    }

    fn render(&mut self) {
        for (index, token) in self.tokens.iter().copied().enumerate() {
            self.map_gap(token.start);
            match token.kind {
                TokenKind::LineComment => self.render_line_comment(token),
                TokenKind::BlockComment => self.render_block_comment(token),
                TokenKind::StringLiteral
                | TokenKind::QuotedIdentifier
                | TokenKind::DollarQuoted
                | TokenKind::Parameter
                | TokenKind::Number
                | TokenKind::Word => self.render_atom(token),
                TokenKind::Symbol => {
                    self.render_symbol(token, index);
                }
            }
            self.previous_source_end = token.end;
        }
    }

    fn finish(mut self) -> (String, usize) {
        self.trim_trailing_spaces();
        if self.line_started {
            if self.trailing_newline {
                self.output.push('\n');
            }
        } else if !self.trailing_newline && self.output.ends_with('\n') {
            self.output.pop();
        }
        if self.mapped_cursor.is_none() {
            self.mapped_cursor = Some(self.output.len());
        }
        let cursor = self
            .mapped_cursor
            .unwrap_or_default()
            .min(self.output.len());
        let cursor = clamp_cursor(&self.output, cursor);
        (self.output, cursor)
    }

    fn render_line_comment(&mut self, token: Token) {
        if token.line_break_before && self.line_started {
            self.newline();
        } else if self.line_started {
            self.space();
        }
        self.write_raw(token, self.indent());
        self.map_inside_or_after(token);
        self.newline();
        self.previous = Some(PreviousToken {
            kind: token.kind,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
    }

    fn render_block_comment(&mut self, token: Token) {
        if token.line_break_before && self.line_started {
            self.newline();
        } else if self.line_started {
            self.space();
        }
        self.write_raw(token, self.indent());
        self.map_inside_or_after(token);
        self.previous = Some(PreviousToken {
            kind: token.kind,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
    }

    fn render_atom(&mut self, token: Token) {
        let text = token.text(self.source);
        let mut lower_buf = [0u8; MAX_KEYWORD_LEN];
        let lower = if token.kind == TokenKind::Word {
            lower_keyword(text, &mut lower_buf)
        } else {
            None
        };
        let clause = lower.and_then(major_clause);
        let is_major = clause.is_some();
        let in_query = self.in_query_context();

        if let Some(word) = lower {
            if is_major && in_query && self.should_break_before_major(word) {
                self.newline_to(self.query_indent());
            } else if is_boolean_word(word)
                && self.clause.boolean_predicate()
                && !self.between_pending
                && self.line_started
            {
                self.newline_to(self.continuation_indent());
            }
        }

        let space_before = self.needs_space_before(token.kind, text);
        self.write_spaced(token, self.indent(), space_before);
        self.map_inside_or_after(token);

        if let Some(word) = lower {
            if word == "between" {
                self.between_pending = true;
            } else if (word == "and" && self.between_pending) || is_major || word == "or" {
                self.between_pending = false;
            }
        }
        if let Some(clause) = clause
            && in_query
        {
            self.clause = clause;
        }
        self.previous = Some(PreviousToken {
            kind: token.kind,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
    }

    fn render_symbol(&mut self, token: Token, index: usize) {
        let text = token.text(self.source);
        match text {
            "(" => self.render_open_paren(token, index),
            ")" => self.render_close_paren(token),
            "," => self.render_comma(token),
            ";" => self.render_semicolon(token),
            _ => self.render_operator(token),
        }
    }

    fn render_open_paren(&mut self, token: Token, index: usize) {
        let text = token.text(self.source);
        let query = self
            .tokens
            .get(index + 1)
            .filter(|next| next.kind == TokenKind::Word)
            .is_some_and(|next| {
                let mut buf = [0u8; MAX_KEYWORD_LEN];
                lower_keyword(next.text(self.source), &mut buf).is_some_and(|word| {
                    matches!(
                        word,
                        "select" | "with" | "values" | "insert" | "update" | "delete"
                    )
                })
            });
        let space_before = self.needs_space_before_paren();
        self.write_spaced(token, self.indent(), space_before);
        self.map_inside_or_after(token);
        self.parens.push(query);
        if query {
            self.clause_stack.push(self.clause);
            self.clause = Clause::None;
        }
        self.previous = Some(PreviousToken {
            kind: TokenKind::Symbol,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
        let _ = text;
    }

    fn render_close_paren(&mut self, token: Token) {
        let query = self.parens.pop().unwrap_or(false);
        if query && self.line_started && !self.previous_is_open_paren() {
            self.newline_to(self.query_indent());
        }
        self.trim_trailing_spaces();
        self.write_spaced(token, self.indent(), false);
        self.map_inside_or_after(token);
        if query {
            self.clause = self.clause_stack.pop().unwrap_or(Clause::None);
        }
        self.previous = Some(PreviousToken {
            kind: TokenKind::Symbol,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
    }

    fn render_comma(&mut self, token: Token) {
        self.trim_trailing_spaces();
        self.write_raw(token, self.indent());
        self.map_inside_or_after(token);
        let list =
            self.parens.last().is_none_or(|query| *query) && self.clause.accepts_top_level_list();
        if list {
            self.newline_to(self.continuation_indent());
        } else {
            self.space();
        }
        self.previous = Some(PreviousToken {
            kind: TokenKind::Symbol,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
    }

    fn render_semicolon(&mut self, token: Token) {
        self.trim_trailing_spaces();
        self.write_raw(token, self.indent());
        self.map_inside_or_after(token);
        self.newline();
        self.clause = Clause::None;
        self.between_pending = false;
        self.previous = Some(PreviousToken {
            kind: TokenKind::Symbol,
            start: token.start,
            end: token.end,
            unary_operator: false,
        });
    }

    fn render_operator(&mut self, token: Token) {
        let text = token.text(self.source);
        let unary = is_unary_operator(
            text,
            self.previous.map(|previous| previous.text(self.source)),
        );
        let tight = is_tight_operator(text);
        // Two operators typed apart stay apart: joined, `- -1` is a comment and
        // `- ~1` is another operator.
        let after_unary = self
            .previous
            .is_some_and(|previous| previous.unary_operator)
            && self.tokens_are_apart(token)
            && text.starts_with(|c| "~!@#^&|`?+-*/%<>=".contains(c));
        let space_before = after_unary
            || (!tight
                && !unary
                && self.line_started
                && !self.previous_is_open_paren()
                && !self.previous_is_comma())
            || (unary
                && self.line_started
                && self
                    .previous
                    .is_some_and(|previous| previous.kind.is_atom()));
        self.write_spaced(token, self.indent(), space_before);
        self.map_inside_or_after(token);
        if !tight && !unary {
            self.space();
        }
        self.previous = Some(PreviousToken {
            kind: TokenKind::Symbol,
            start: token.start,
            end: token.end,
            unary_operator: unary,
        });
    }

    /// Whether something was typed between the previous token and `token`.
    fn tokens_are_apart(&self, token: Token) -> bool {
        self.previous
            .is_some_and(|previous| previous.end < token.start)
    }

    fn should_break_before_major(&self, word: &str) -> bool {
        if !self.line_started {
            return false;
        }
        if word == "join"
            && self.previous.is_some_and(|previous| {
                previous.kind == TokenKind::Word && is_join_modifier(previous.text(self.source))
            })
        {
            return false;
        }
        true
    }

    fn needs_space_before(&self, kind: TokenKind, text: &str) -> bool {
        let Some(previous) = self.previous else {
            return false;
        };
        let previous_text = previous.text(self.source);
        if previous.kind.is_comment() {
            return self.line_started;
        }
        if kind.is_atom() && previous.kind.is_atom() {
            return true;
        }
        if kind.is_atom() && previous_text == ")" {
            return true;
        }
        if kind == TokenKind::Word && is_operator_text(previous_text) {
            return true;
        }
        if previous.unary_operator {
            return false;
        }
        if kind == TokenKind::Symbol && text == "[" {
            return false;
        }
        if kind == TokenKind::Symbol && is_tight_operator(text) {
            return false;
        }
        if previous.kind == TokenKind::Symbol && is_tight_operator(previous_text) {
            return false;
        }
        false
    }

    fn needs_space_before_paren(&self) -> bool {
        let Some(previous) = self.previous else {
            return false;
        };
        let text = previous.text(self.source);
        if text == ")" {
            return true;
        }
        if previous.kind != TokenKind::Word {
            return false;
        }
        let mut buf = [0u8; MAX_KEYWORD_LEN];
        lower_keyword(text, &mut buf).is_some_and(|word| {
            matches!(
                word,
                "in" | "exists"
                    | "from"
                    | "where"
                    | "values"
                    | "returning"
                    | "select"
                    | "not"
                    | "join"
                    | "left"
                    | "right"
                    | "full"
                    | "inner"
                    | "cross"
            )
        })
    }

    fn write_raw(&mut self, token: Token, indent: usize) {
        self.ensure_line(indent);
        self.output.push_str(token.text(self.source));
        self.line_started = !self.output.ends_with('\n');
    }

    fn write_spaced(&mut self, token: Token, indent: usize, space_before: bool) {
        self.ensure_line(indent);
        if space_before {
            self.space();
        }
        self.output.push_str(token.text(self.source));
        self.line_started = !self.output.ends_with('\n');
    }

    fn ensure_line(&mut self, indent: usize) {
        if !self.line_started {
            let indent = self.pending_indent.take().unwrap_or(indent).min(MAX_INDENT);
            self.output.push_str(&INDENT_SPACES[..indent]);
            self.line_started = true;
        }
    }

    fn newline(&mut self) {
        self.trim_trailing_spaces();
        if self.line_started {
            self.output.push('\n');
        }
        self.line_started = false;
        self.pending_indent = None;
    }

    fn newline_to(&mut self, indent: usize) {
        self.newline();
        self.pending_indent = Some(indent.min(MAX_INDENT));
    }

    fn space(&mut self) {
        if self.line_started && !self.output.ends_with([' ', '\n']) {
            self.output.push(' ');
        }
    }

    fn trim_trailing_spaces(&mut self) {
        while self.output.ends_with(' ') {
            self.output.pop();
        }
    }

    fn map_gap(&mut self, next_start: usize) {
        if self.mapped_cursor.is_none()
            && self.source_cursor >= self.previous_source_end
            && self.source_cursor < next_start
        {
            self.mapped_cursor = Some(self.output.len());
        }
    }

    fn map_inside_or_after(&mut self, token: Token) {
        if self.mapped_cursor.is_some() {
            return;
        }
        if self.source_cursor < token.start || self.source_cursor > token.end {
            return;
        }
        let offset = self.source_cursor.saturating_sub(token.start);
        self.mapped_cursor =
            Some(self.output.len().saturating_sub(token.end - token.start) + offset);
    }

    fn indent(&self) -> usize {
        self.query_indent()
    }

    fn query_indent(&self) -> usize {
        self.parens.iter().filter(|query| **query).count() * 2
    }

    fn continuation_indent(&self) -> usize {
        self.query_indent() + 2
    }

    fn in_query_context(&self) -> bool {
        self.parens.is_empty() || self.parens.iter().any(|query| *query)
    }

    fn previous_is_open_paren(&self) -> bool {
        self.previous
            .is_some_and(|previous| previous.text(self.source) == "(")
    }

    fn previous_is_comma(&self) -> bool {
        self.previous
            .is_some_and(|previous| previous.text(self.source) == ",")
    }
}

fn scan(source: &str) -> Result<Vec<Token>, FormatError> {
    let mut tokens = Vec::new();
    let mut line_break_before = false;

    for piece in lexer::lexemes(source) {
        let text = &source[piece.start..piece.end];
        let kind = match piece.kind {
            lexer::Kind::Space => {
                line_break_before |= text.contains(['\n', '\r']);
                continue;
            }
            lexer::Kind::LineComment => TokenKind::LineComment,
            lexer::Kind::BlockComment => TokenKind::BlockComment,
            lexer::Kind::String => TokenKind::StringLiteral,
            lexer::Kind::QuotedIdentifier => TokenKind::QuotedIdentifier,
            lexer::Kind::DollarQuoted => TokenKind::DollarQuoted,
            lexer::Kind::Parameter => TokenKind::Parameter,
            lexer::Kind::Number => TokenKind::Number,
            lexer::Kind::Word => TokenKind::Word,
            lexer::Kind::Operator | lexer::Kind::Symbol => TokenKind::Symbol,
        };
        if !piece.closed {
            let kind = match piece.kind {
                lexer::Kind::QuotedIdentifier => ProtectedRegion::QuotedIdentifier,
                lexer::Kind::DollarQuoted => ProtectedRegion::DollarQuotedBody,
                lexer::Kind::BlockComment => ProtectedRegion::BlockComment,
                _ => ProtectedRegion::StringLiteral,
            };
            return Err(FormatError::Unterminated {
                kind,
                position: piece.start,
            });
        }
        tokens.push(Token {
            start: piece.start,
            end: piece.end,
            kind,
            line_break_before,
        });
        // A `--` comment always ends its line.
        line_break_before = kind == TokenKind::LineComment;
    }
    Ok(tokens)
}

fn major_clause(word: &str) -> Option<Clause> {
    Some(match word {
        "with" => Clause::With,
        "select" => Clause::Select,
        "from" => Clause::From,
        "where" => Clause::Where,
        "join" | "left" | "right" | "full" | "inner" | "cross" => Clause::Join,
        "on" => Clause::On,
        "group" => Clause::Group,
        "having" => Clause::Having,
        "order" => Clause::Order,
        "values" => Clause::Values,
        "set" => Clause::Set,
        "returning" => Clause::Returning,
        "insert" | "update" | "delete" | "merge" | "union" | "except" | "intersect" | "limit"
        | "offset" | "fetch" | "for" => Clause::Other,
        _ => return None,
    })
}

fn lower_keyword<'a>(word: &str, buf: &'a mut [u8; MAX_KEYWORD_LEN]) -> Option<&'a str> {
    let bytes = word.as_bytes();
    if bytes.len() > MAX_KEYWORD_LEN {
        return None;
    }
    for (slot, &byte) in buf.iter_mut().zip(bytes) {
        if !byte.is_ascii() {
            return None;
        }
        *slot = byte.to_ascii_lowercase();
    }
    std::str::from_utf8(&buf[..bytes.len()]).ok()
}

fn is_boolean_word(word: &str) -> bool {
    matches!(word, "and" | "or")
}

fn is_join_modifier(word: &str) -> bool {
    let mut buf = [0u8; MAX_KEYWORD_LEN];
    lower_keyword(word, &mut buf)
        .is_some_and(|lower| matches!(lower, "left" | "right" | "full" | "inner" | "cross"))
}

fn is_operator_text(text: &str) -> bool {
    matches!(
        text,
        "=" | "<"
            | ">"
            | "<="
            | ">="
            | "<>"
            | "!="
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "||"
            | "&&"
            | "->"
            | "->>"
            | "#>"
            | "#>>"
            | "@>"
            | "<@"
            | "?&"
            | "?|"
            | "~"
            | "~*"
            | "!~"
            | "!~*"
            | "^@"
    )
}

fn is_tight_operator(text: &str) -> bool {
    matches!(
        text,
        "." | "::" | "->" | "->>" | "#>" | "#>>" | "#-" | "[" | "]"
    )
}

fn is_unary_operator(text: &str, previous: Option<&str>) -> bool {
    matches!(text, "+" | "-" | "~")
        && previous.is_none_or(|previous| {
            let mut buf = [0u8; MAX_KEYWORD_LEN];
            lower_keyword(previous, &mut buf).is_some_and(|previous| {
                matches!(
                    previous,
                    "(" | "["
                        | ","
                        | "="
                        | "+"
                        | "-"
                        | "*"
                        | "/"
                        | "%"
                        | "and"
                        | "or"
                        | "not"
                        | "select"
                        | "where"
                        | "having"
                        | "on"
                        | "when"
                        | "then"
                        | "else"
                        | "returning"
                        | "values"
                        | "set"
                )
            })
        })
}

fn source_position(source: &str, position: usize) -> (usize, usize) {
    let position = clamp_cursor(source, position);
    let before = &source[..position];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit_once('\n')
        .map_or(before.chars().count(), |(_, last)| last.chars().count())
        + 1;
    (line, column)
}

fn clamp_cursor(source: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(source.len());
    while cursor > 0 && !source.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
}

#[cfg(test)]
mod tests;
