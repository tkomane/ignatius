//! Statement boundaries.
//!
//! SQL is never split by searching for semicolons: a semicolon inside a string,
//! an identifier, a comment or a dollar-quoted function body is not a boundary,
//! and treating it as one silently sends the server half a statement.
//!
//! This is a lexer over PostgreSQL's own quoting rules, not a parser. It knows
//! exactly enough to find boundaries and to keep byte offsets accurate so the
//! editor can highlight the statement under the cursor and the server's reported
//! error position can be mapped back into the buffer.
//!
//! Assumption: `standard_conforming_strings` is `on`, the default since
//! PostgreSQL 9.1. Backslashes therefore escape only inside `E'...'` strings.
//! This is stated in `docs/support/compatibility.md`.

use crate::query::identifiers::{
    is_identifier_part_without_dollar, is_identifier_start, unquoted_identifier_end,
};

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
        let text = self.text.trim_start();
        if text.starts_with("--") || text.starts_with("/*") {
            strip_comments(text).trim().is_empty()
        } else {
            text.is_empty()
        }
    }
}

/// Splits a buffer into statements, preserving byte offsets.
///
/// Empty fragments - trailing whitespace after the last semicolon, or a buffer of
/// nothing but comments - are dropped, so an accidental trailing semicolon does
/// not send an empty statement to the server.
#[must_use]
pub fn split(sql: &str) -> Vec<Statement> {
    let mut statements = Vec::new();
    let bytes = sql.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'\'' => i = skip_single_quoted(sql, i),
            b'"' => i = skip_double_quoted(sql, i),
            b'$' => {
                let after = skip_dollar_quoted(sql, i);
                i = if after == i { i + 1 } else { after };
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => i = skip_line_comment(sql, i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = skip_block_comment(sql, i),
            b';' => {
                push_statement(&mut statements, sql, start, i, true);
                i += 1;
                start = i;
            }
            byte if is_identifier_start(byte) => i = unquoted_identifier_end(bytes, i),
            _ => i += 1,
        }
    }
    push_statement(&mut statements, sql, start, bytes.len(), false);
    statements
}

fn push_statement(
    statements: &mut Vec<Statement>,
    sql: &str,
    start: usize,
    end: usize,
    terminated: bool,
) {
    let raw = &sql[start..end];
    let leading = raw.len() - raw.trim_start().len();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let statement = Statement {
        text: trimmed.to_owned(),
        start: start + leading,
        end: start + leading + trimmed.len(),
        terminated,
    };
    if statement.is_effectively_empty() {
        return;
    }
    statements.push(statement);
}

/// Returns the statement containing a byte offset, for "run the statement at the
/// cursor". When the cursor sits between statements, the preceding one wins,
/// which matches where the user's attention is after typing a semicolon.
#[must_use]
pub fn statement_at(sql: &str, byte_offset: usize) -> Option<Statement> {
    let statements = split(sql);
    statements
        .iter()
        .find(|s| byte_offset >= s.start && byte_offset <= s.end)
        .or_else(|| statements.iter().rev().find(|s| s.end <= byte_offset))
        .or_else(|| statements.first())
        .cloned()
}

/// Whether the quote at `quote` opens an `E'...'` string. The `e` must be a
/// token of its own: in `name'...'` or `LIKE'...'` it only ends a word, and
/// reading those as escape strings hides whatever follows them.
pub(crate) fn opens_escape_string(sql: &str, quote: usize) -> bool {
    let bytes = sql.as_bytes();
    let Some(prefix) = quote.checked_sub(1) else {
        return false;
    };
    matches!(bytes[prefix], b'e' | b'E')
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
    let bytes = sql.as_bytes();
    let escaped = opens_escape_string(sql, start);
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if escaped => i += 2,
            b'\'' if bytes.get(i + 1) == Some(&b'\'') => i += 2,
            b'\'' => match escaped.then(|| continuation_quote(sql, i + 1)).flatten() {
                Some(next) => i = next + 1,
                None => return Some(i + 1),
            },
            _ => i += 1,
        }
    }
    None
}

/// The quote that continues a string closed just before `from`: PostgreSQL joins
/// quoted segments separated by whitespace and `--` comments that cross a line.
fn continuation_quote(sql: &str, from: usize) -> Option<usize> {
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
    let bytes = sql.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' if bytes.get(i + 1) == Some(&b'"') => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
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
                return i;
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// Removes comments, so what is left is the statement itself.
///
/// Used to decide whether a fragment is empty, and by the classifier, which must
/// never be fooled by a comment in front of a destructive statement.
pub(crate) fn strip_comments(sql: &str) -> String {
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
            b'\'' => (skip_single_quoted(sql, i), None),
            b'"' => (skip_double_quoted(sql, i), None),
            b'$' => (skip_dollar_quoted(sql, i).max(i + 1), None),
            byte if is_identifier_start(byte) => (unquoted_identifier_end(bytes, i), None),
            _ => (next_char_boundary(sql, i), None),
        };
        match space {
            Some(space) => out.push(space),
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
    split(sql)
        .into_iter()
        .find(|statement| statement.start > byte_offset)
        .map(|statement| statement.start)
}

/// Byte offset of the start of the statement containing the caret (if strictly
/// before `byte_offset`) or the immediately preceding statement's start.
#[must_use]
pub fn prev_statement_start(sql: &str, byte_offset: usize) -> Option<usize> {
    split(sql)
        .into_iter()
        .rfind(|statement| statement.start < byte_offset)
        .map(|statement| statement.start)
}

#[cfg(test)]
mod tests;
