//! Statement boundaries.
//!
//! SQL is never split by searching for semicolons: a semicolon inside a string,
//! an identifier, a comment, a dollar-quoted function body, a `BEGIN ATOMIC` one
//! or the actions of a `CREATE RULE` is not a boundary, and treating it as one
//! silently sends the server half a statement.
//!
//! This is a lexer over PostgreSQL's own quoting rules, not a parser. It knows
//! exactly enough to find boundaries and to keep byte offsets accurate so the
//! editor can highlight the statement under the cursor and the server's reported
//! error position can be mapped back into the buffer.
//!
//! Splitting assumes `standard_conforming_strings` is `on`, the default since
//! PostgreSQL 9.1, so that backslashes escape only inside `E'...'` strings.
//! A session or a buffer can turn it off, and the client does not track that, so
//! [`legacy_reading`] also reads SQL the other way for the gates that must not
//! be fooled: classification, single-statement checks, editor wraps and source
//! mapping. It never decides what is sent. See
//! `docs/support/compatibility.md`.

use std::ops::ControlFlow;

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::{
    is_identifier_part_without_dollar, is_identifier_start, unquoted_identifier_end,
};
use crate::query::lexer;

/// One statement found in a buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// The statement text, without the trailing semicolon.
    pub text: String,
    /// Byte offset of the first character in the source buffer.
    pub start: usize,
    /// Byte offset one past the last character, excluding the semicolon.
    pub end: usize,
    /// Whether the statement was closed by an explicit semicolon.
    pub terminated: bool,
}

impl Statement {
    /// Whether the statement contains only whitespace and comments.
    #[must_use]
    pub fn is_effectively_empty(&self) -> bool {
        is_effectively_empty_str(&self.text)
    }
}

/// Whether `text` contains only whitespace and SQL comments, without allocating.
fn is_effectively_empty_str(text: &str) -> bool {
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        if rest.starts_with("--") {
            let next = skip_line_comment(rest, 0);
            rest = rest[next..].trim_start();
        } else if rest.starts_with("/*") {
            let next = skip_block_comment(rest, 0);
            rest = rest[next..].trim_start();
        } else {
            return false;
        }
    }
    true
}

/// Splits a buffer into statements, preserving byte offsets.
///
/// Empty fragments - trailing whitespace after the last semicolon, or a buffer of
/// nothing but comments - are dropped, so an accidental trailing semicolon does
/// not send an empty statement to the server.
#[must_use]
pub fn split(sql: &str) -> Vec<Statement> {
    scan(sql, Strings::Standard).statements
}

/// How a plain `'...'` literal treats a backslash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Strings {
    /// `standard_conforming_strings = on`: a backslash is an ordinary character.
    Standard,
    /// `standard_conforming_strings = off`: it escapes, as in `E'...'`.
    Legacy,
}

pub(crate) struct Scan {
    pub(crate) statements: Vec<Statement>,
    /// Every quoted segment, from its opening quote to past its closing one.
    pub(crate) segments: Vec<(usize, usize)>,
    /// Whether every string, quoted name, dollar body and comment was closed.
    pub(crate) closed: bool,
}

/// Byte range and termination flag of one non-empty statement in a buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StatementSpan {
    start: usize,
    end: usize,
    terminated: bool,
}

pub(crate) fn scan(sql: &str, strings: Strings) -> Scan {
    let mut statements = Vec::new();
    let mut segments = Vec::new();
    let closed = scan_spans(
        sql,
        strings,
        |open, end| segments.push((open, end)),
        |span| {
            statements.push(Statement {
                text: sql[span.start..span.end].to_owned(),
                start: span.start,
                end: span.end,
                terminated: span.terminated,
            });
            ControlFlow::Continue(())
        },
    );
    Scan {
        statements,
        segments,
        closed,
    }
}

fn scan_spans(
    sql: &str,
    strings: Strings,
    mut on_segment: impl FnMut(usize, usize),
    mut on_statement: impl FnMut(StatementSpan) -> ControlFlow<()>,
) -> bool {
    let mut closed = true;
    let bytes = sql.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut nesting = Nesting::Start;
    // Where a construct ends, noting one that never does.
    let mut end_of = |end: Option<usize>| {
        closed &= end.is_some();
        end.unwrap_or(sql.len())
    };

    while i < bytes.len() {
        let token = i;
        match bytes[i] {
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c' => {
                i += 1;
                continue;
            }
            b'\'' => {
                i = end_of(single_quoted(sql, i, strings, &mut on_segment));
            }
            b'"' => i = end_of(closed_double_quoted(sql, i)),
            b'$' => {
                i = match dollar_quote(sql, i) {
                    DollarQuote::Closed(end) => end,
                    DollarQuote::Unterminated => end_of(None),
                    DollarQuote::NotQuote => i + 1,
                };
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i = skip_line_comment(sql, i);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = end_of(closed_block_comment(sql, i));
                continue;
            }
            b';' if !nesting.holds_statements() => {
                if let Some(span) = statement_span(sql, start, i, true)
                    && on_statement(span).is_break()
                {
                    return closed;
                }
                i += 1;
                start = i;
                nesting = Nesting::Start;
                continue;
            }
            byte if is_identifier_start(byte) => i = unquoted_identifier_end(bytes, i),
            _ => i += 1,
        }
        nesting = nesting.after(&bytes[token..i]);
    }
    if let Some(span) = statement_span(sql, start, bytes.len(), false) {
        let _ = on_statement(span);
    }
    closed
}

/// How far a statement has got towards a part that holds statements of its own.
/// PostgreSQL's grammar has two, and neither opens inside a parenthesis:
///
/// - the body of `CREATE [OR REPLACE] {FUNCTION | PROCEDURE}` written as
///   `BEGIN ATOMIC ... END`. Its `END` stands where a statement would begin,
///   which tells it from the `END` of a `CASE` and from a column of that name;
/// - the actions of `CREATE [OR REPLACE] RULE ... DO (...; ...)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nesting {
    /// Before the first token of a statement.
    Start,
    Create,
    CreateOr,
    CreateOrReplace,
    /// After `FUNCTION` or `PROCEDURE`, with the open parentheses and whether
    /// the last token was `BEGIN`.
    Routine {
        parentheses: usize,
        begin: bool,
    },
    RoutineBody {
        /// Whether the next token begins a statement.
        fresh: bool,
    },
    /// After `RULE`, with the open parentheses. A semicolon in any of them can
    /// only separate actions, so where they open does not matter.
    Rule {
        parentheses: usize,
    },
    /// Neither, or past the routine body.
    Other,
}

impl Nesting {
    /// Whether a semicolon here belongs to the statement.
    const fn holds_statements(self) -> bool {
        matches!(
            self,
            Self::RoutineBody { .. } | Self::Rule { parentheses: 1.. }
        )
    }

    /// The state after one more token, which is no space and no comment.
    fn after(self, token: &[u8]) -> Self {
        let is = |word: &str| token.eq_ignore_ascii_case(word.as_bytes());
        let nested = |parentheses: usize| match token {
            b"(" => parentheses + 1,
            b")" => parentheses.saturating_sub(1),
            _ => parentheses,
        };
        match self {
            Self::Start if is("create") => Self::Create,
            Self::Create if is("or") => Self::CreateOr,
            Self::CreateOr if is("replace") => Self::CreateOrReplace,
            Self::Create | Self::CreateOrReplace if is("function") || is("procedure") => {
                Self::Routine {
                    parentheses: 0,
                    begin: false,
                }
            }
            Self::Create | Self::CreateOrReplace if is("rule") => Self::Rule { parentheses: 0 },
            Self::Routine {
                parentheses: 0,
                begin: true,
            } if is("atomic") => Self::RoutineBody { fresh: true },
            Self::Routine { parentheses, .. } => Self::Routine {
                parentheses: nested(parentheses),
                begin: is("begin"),
            },
            Self::RoutineBody { fresh: true } if is("end") => Self::Other,
            Self::RoutineBody { .. } => Self::RoutineBody {
                fresh: token == b";",
            },
            Self::Rule { parentheses } => Self::Rule {
                parentheses: nested(parentheses),
            },
            _ => Self::Other,
        }
    }
}

/// The statements PostgreSQL would find with `standard_conforming_strings` off,
/// when that reading lexes to the end and its quoted segments differ from those
/// of [`split`]. `None` when the readings agree, or when this one leaves
/// something open: the server then rejects the whole message before running any
/// of it.
#[must_use]
pub fn legacy_reading(sql: &str) -> Option<Vec<Statement>> {
    if !sql.contains('\\') {
        return None;
    }
    let legacy = scan(sql, Strings::Legacy);
    (legacy.closed && legacy.segments != scan(sql, Strings::Standard).segments)
        .then_some(legacy.statements)
}

/// The one statement in `sql`, when PostgreSQL would also find exactly one with
/// `standard_conforming_strings` off.
#[must_use]
pub fn single_statement(sql: &str) -> Option<Statement> {
    let mut parsed = split(sql);
    if parsed.len() != 1 || legacy_reading(sql).is_some_and(|legacy| legacy.len() != 1) {
        return None;
    }
    parsed.pop()
}

/// The refusal for SQL that is one statement as typed and another number of them
/// with `standard_conforming_strings` off, for callers that wrap one statement.
pub(crate) fn legacy_count_refusal(sql: &str, attempted: &'static str) -> Option<Diagnostic> {
    let count = legacy_reading(sql)?.len();
    (count != 1 && split(sql).len() == 1).then(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "this statement reads as {count} statements if standard_conforming_strings is off; nothing was sent"
            ),
            attempted,
        )
        .next_action("write a quote as '' and use E'...' for backslash escapes")
    })
}

fn statement_span(sql: &str, start: usize, end: usize, terminated: bool) -> Option<StatementSpan> {
    let raw = &sql[start..end];
    let leading = raw.len()
        - raw
            .trim_start_matches(|c: char| c.is_ascii() && lexer::is_space(c as u8))
            .len();
    let trimmed = lexer::trim(raw);
    if trimmed.is_empty() || is_effectively_empty_str(trimmed) {
        return None;
    }
    Some(StatementSpan {
        start: start + leading,
        end: start + leading + trimmed.len(),
        terminated,
    })
}

/// Where every statement of a buffer begins and ends, in order.
pub(crate) fn statement_ranges(sql: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    scan_spans(
        sql,
        Strings::Standard,
        |_, _| {},
        |span| {
            ranges.push((span.start, span.end));
            ControlFlow::Continue(())
        },
    );
    ranges
}

/// [`statement_range_at`] over [`statement_ranges`] that were already read.
pub(crate) fn range_at(ranges: &[(usize, usize)], byte_offset: usize) -> Option<(usize, usize)> {
    // The first statement that does not end before the offset holds it, or lies
    // beyond it, and then the one before wins.
    let next = ranges.partition_point(|&(_, end)| end < byte_offset);
    ranges
        .get(next)
        .filter(|&&(start, _)| start <= byte_offset)
        .or_else(|| ranges.get(next.checked_sub(1)?))
        .or_else(|| ranges.first())
        .copied()
}

fn statement_span_at(sql: &str, byte_offset: usize) -> Option<StatementSpan> {
    let mut first = None;
    let mut preceding = None;
    let mut containing = None;
    scan_spans(
        sql,
        Strings::Standard,
        |_, _| {},
        |span| {
            if first.is_none() {
                first = Some(span);
            }
            if byte_offset >= span.start && byte_offset <= span.end {
                containing = Some(span);
                return ControlFlow::Break(());
            }
            if span.end <= byte_offset {
                preceding = Some(span);
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        },
    );
    containing.or(preceding).or(first)
}

/// Returns the byte range `(start, end)` of the statement containing a byte
/// offset, without allocating.
///
/// Selection rules match [`statement_at`]: when the cursor sits between
/// statements, the preceding one wins; before the first statement, the first
/// wins.
#[must_use]
pub fn statement_range_at(sql: &str, byte_offset: usize) -> Option<(usize, usize)> {
    statement_span_at(sql, byte_offset).map(|span| (span.start, span.end))
}

/// Returns the statement containing a byte offset, for "run the statement at the
/// cursor". When the cursor sits between statements, the preceding one wins,
/// which matches where the user's attention is after typing a semicolon.
#[must_use]
pub fn statement_at(sql: &str, byte_offset: usize) -> Option<Statement> {
    statement_span_at(sql, byte_offset).map(|span| Statement {
        text: sql[span.start..span.end].to_owned(),
        start: span.start,
        end: span.end,
        terminated: span.terminated,
    })
}

/// Whether the quote at `quote` opens an `E'...'` string. The `e` must be a
/// token of its own: in `name'...'` or `LIKE'...'` it only ends a word, and
/// reading those as escape strings hides whatever follows them.
pub(crate) fn opens_escape_string(sql: &str, quote: usize) -> bool {
    has_string_prefix(sql, quote, b"eE")
}

/// Whether the quote at `quote` follows one of `letters` standing as a token of
/// its own.
fn has_string_prefix(sql: &str, quote: usize, letters: &[u8]) -> bool {
    let bytes = sql.as_bytes();
    let Some(prefix) = quote.checked_sub(1) else {
        return false;
    };
    letters.contains(&bytes[prefix])
        && prefix.checked_sub(1).is_none_or(|before| {
            !(is_identifier_part_without_dollar(bytes[before]) || bytes[before] == b'$')
        })
}

/// Skips a `'...'` string, honouring the `''` escape and `E'...\'` escapes.
/// An escape string includes the segments continued onto later lines.
pub(crate) fn skip_single_quoted(sql: &str, start: usize) -> usize {
    closed_single_quoted(sql, start).unwrap_or(sql.len())
}

/// The end of the string opening at `start`, or `None` when it is never closed.
pub(crate) fn closed_single_quoted(sql: &str, start: usize) -> Option<usize> {
    single_quoted(sql, start, Strings::Standard, |_, _| {})
}

/// As [`closed_single_quoted`], under either reading, reporting each quoted
/// segment so that two readings can be compared.
fn single_quoted(
    sql: &str,
    start: usize,
    strings: Strings,
    mut segment: impl FnMut(usize, usize),
) -> Option<usize> {
    let bytes = sql.as_bytes();
    let legacy = strings == Strings::Legacy;
    // A bit or hex string takes no escapes under either setting, but with the
    // setting off its continuation lines must not be read as plain strings.
    let bits = legacy && has_string_prefix(sql, start, b"bBxX");
    let escaped = opens_escape_string(sql, start) || (legacy && !bits);
    let mut open = start;
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if escaped => i += 2,
            b'\'' if bytes.get(i + 1) == Some(&b'\'') => i += 2,
            b'\'' => {
                segment(open, i + 1);
                match (escaped || bits)
                    .then(|| continuation_quote(sql, i + 1))
                    .flatten()
                {
                    Some(next) => {
                        open = next;
                        i = next + 1;
                    }
                    None => return Some(i + 1),
                }
            }
            _ => i += 1,
        }
    }
    segment(open, sql.len());
    None
}

/// The quote that continues a string closed just before `from`: PostgreSQL joins
/// quoted segments separated by whitespace and `--` comments that cross a line.
pub(crate) fn continuation_quote(sql: &str, from: usize) -> Option<usize> {
    let bytes = sql.as_bytes();
    let mut i = from;
    let mut newline = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' | b'\r' => {
                newline = true;
                i += 1;
            }
            b' ' | b'\t' | b'\x0b' | b'\x0c' => i += 1,
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i = skip_line_comment(sql, i);
                newline |= matches!(bytes[i - 1], b'\n' | b'\r');
            }
            b'\'' if newline => return Some(i),
            _ => return None,
        }
    }
    None
}

/// Skips a `"..."` quoted identifier, honouring the `""` escape.
pub(crate) fn skip_double_quoted(sql: &str, start: usize) -> usize {
    closed_double_quoted(sql, start).unwrap_or(sql.len())
}

pub(crate) fn closed_double_quoted(sql: &str, start: usize) -> Option<usize> {
    let bytes = sql.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' if bytes.get(i + 1) == Some(&b'"') => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Skips a `$tag$...$tag$` body. Returns `start` when this `$` is not a quote,
/// for example the `$1` of a parameter placeholder.
pub(crate) fn skip_dollar_quoted(sql: &str, start: usize) -> usize {
    match dollar_quote(sql, start) {
        DollarQuote::Closed(end) => end,
        DollarQuote::Unterminated => sql.len(),
        DollarQuote::NotQuote => start,
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum DollarQuote {
    Closed(usize),
    Unterminated,
    NotQuote,
}

/// Recognises a dollar quote at a token boundary. Callers scan a whole bare
/// identifier before looking for a quote at the next token.
pub(crate) fn dollar_quote(sql: &str, start: usize) -> DollarQuote {
    let bytes = sql.as_bytes();
    let mut tag_end = start + 1;
    if bytes.get(tag_end).is_some_and(u8::is_ascii_digit) {
        return DollarQuote::NotQuote;
    }
    while tag_end < bytes.len() && is_identifier_part_without_dollar(bytes[tag_end]) {
        tag_end += 1;
    }
    if bytes.get(tag_end) != Some(&b'$') {
        return DollarQuote::NotQuote;
    }
    tag_end += 1;
    // The opening tag starts and ends with ASCII dollars, so both slices are
    // on UTF-8 boundaries even though the tag scan uses PostgreSQL's byte rules.
    let tag = &sql[start..tag_end];
    sql[tag_end..]
        .find(tag)
        .map_or(DollarQuote::Unterminated, |relative| {
            DollarQuote::Closed(tag_end + relative + tag.len())
        })
}

/// Skips a `--` comment and the character that ends it. PostgreSQL ends one at
/// a carriage return as well as at a line feed.
pub(crate) fn skip_line_comment(sql: &str, start: usize) -> usize {
    sql[start..]
        .find(['\n', '\r'])
        .map_or(sql.len(), |rel| start + rel + 1)
}

/// Whether `sql` stops inside a `--` comment, so that anything appended on the
/// same line would become part of it.
pub(crate) fn ends_in_line_comment(sql: &str) -> bool {
    let bytes = sql.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        i = match bytes[i] {
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                let end = skip_line_comment(sql, i);
                if end == sql.len() && !sql.ends_with(['\n', '\r']) {
                    return true;
                }
                end
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => skip_block_comment(sql, i),
            b'\'' => skip_single_quoted(sql, i),
            b'"' => skip_double_quoted(sql, i),
            b'$' => skip_dollar_quoted(sql, i).max(i + 1),
            byte if is_identifier_start(byte) => unquoted_identifier_end(bytes, i),
            _ => i + 1,
        };
    }
    false
}

/// `text` followed by its `;`, on a new line when a trailing comment would
/// otherwise swallow it.
pub(crate) fn terminated(text: &str, eol: &str) -> String {
    if ends_in_line_comment(text) {
        format!("{text}{eol};")
    } else {
        format!("{text};")
    }
}

/// The lines of `text` as PostgreSQL sees them: a lone `\r` ends a line too.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().flat_map(|line| line.split('\r'))
}

/// Skips `/* ... */`, which PostgreSQL allows to nest.
pub(crate) fn skip_block_comment(sql: &str, start: usize) -> usize {
    closed_block_comment(sql, start).unwrap_or(sql.len())
}

pub(crate) fn closed_block_comment(sql: &str, start: usize) -> Option<usize> {
    let bytes = sql.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    while i + 1 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Removes comments, so what is left is the statement itself.
///
/// Used to decide whether a fragment is empty, and by the classifier, which must
/// never be fooled by a comment in front of a destructive statement.
pub(crate) fn strip_comments(sql: &str) -> String {
    strip_comments_in(sql, Strings::Standard)
}

/// [`strip_comments`] under either string reading.
pub(crate) fn strip_comments_in(sql: &str, strings: Strings) -> String {
    without_comments(sql, strings, true)
}

/// The keywords and plain names of a statement: comments, strings, quoted names
/// and dollar bodies are each one space.
pub(crate) fn unquoted_text(sql: &str, strings: Strings) -> String {
    without_comments(sql, strings, false)
}

fn without_comments(sql: &str, strings: Strings, keep_quoted: bool) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0usize;
    while i < bytes.len() {
        // A comment is whitespace to the server, so it leaves some behind:
        // `DELETE/**/FROM` is two words.
        let (next, space) = match bytes[i] {
            b'-' if bytes.get(i + 1) == Some(&b'-') => (skip_line_comment(sql, i), Some('\n')),
            b'/' if bytes.get(i + 1) == Some(&b'*') => (skip_block_comment(sql, i), Some(' ')),
            // Quoted text and names are copied whole, so a comment marker
            // inside one does not hide what follows.
            b'\'' => (
                single_quoted(sql, i, strings, |_, _| {}).unwrap_or(sql.len()),
                None,
            ),
            b'"' => (skip_double_quoted(sql, i), None),
            b'$' => (skip_dollar_quoted(sql, i).max(i + 1), None),
            byte if is_identifier_start(byte) => (unquoted_identifier_end(bytes, i), None),
            _ => (next_char_boundary(sql, i), None),
        };
        match space {
            Some(space) => out.push(space),
            None if !keep_quoted && matches!(bytes[i], b'\'' | b'"' | b'$') => out.push(' '),
            None => out.push_str(&sql[i..next]),
        }
        i = next;
    }
    out
}

fn next_char_boundary(sql: &str, i: usize) -> usize {
    let mut next = i + 1;
    while next < sql.len() && !sql.is_char_boundary(next) {
        next += 1;
    }
    next.min(sql.len())
}

/// Byte offset of the start of the first statement strictly after `byte_offset`.
#[must_use]
pub fn next_statement_start(sql: &str, byte_offset: usize) -> Option<usize> {
    let mut found = None;
    scan_spans(
        sql,
        Strings::Standard,
        |_, _| {},
        |span| {
            if span.start > byte_offset {
                found = Some(span.start);
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    found
}

/// Byte offset of the start of the statement containing the caret (if strictly
/// before `byte_offset`) or the immediately preceding statement's start.
#[must_use]
pub fn prev_statement_start(sql: &str, byte_offset: usize) -> Option<usize> {
    let mut found = None;
    scan_spans(
        sql,
        Strings::Standard,
        |_, _| {},
        |span| {
            if span.start < byte_offset {
                found = Some(span.start);
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        },
    );
    found
}

#[cfg(test)]
mod tests;
