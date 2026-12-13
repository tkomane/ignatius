//! Pure, bounded statement-level SQL editor transforms and copy extraction.

use crate::query::format::{MAX_FORMAT_BYTES, format_sql};
use crate::query::highlight::{TokenKind, tokens};
use crate::query::identifiers::unquoted_identifier_end;
use crate::query::statements::statement_at;
use std::ops::Range;

/// Maximum UTF-8 byte length inspected by statement-level editor transforms (1 MiB).
pub const MAX_STATEMENT_OP_BYTES: usize = 1024 * 1024;

/// A single atomic range replacement plus mapped cursor produced by a statement transform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementEdit {
    /// Byte range inside the source buffer to replace.
    pub range: Range<usize>,
    /// Replacement text preserving the surrounding buffer's line endings.
    pub replacement: String,
    /// Updated caret byte offset inside the post-edit buffer.
    pub cursor: usize,
    /// Whether `replacement` differs from the original slice.
    pub changed: bool,
}

/// Active SQL statement extracted for value-free OSC 52 confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementCopy {
    /// Raw SQL statement text (including trailing `;` when terminated).
    pub text: String,
    /// 1-based starting line in the active editor.
    pub start_line: usize,
    /// 1-based ending line in the active editor.
    pub end_line: usize,
    /// UTF-8 byte length of `text`.
    pub bytes: usize,
    /// Unicode scalar count of `text`.
    pub characters: usize,
}

/// Reason a statement-level editor transform or copy was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatementOpError {
    /// Buffer or statement exceeded [`MAX_STATEMENT_OP_BYTES`].
    TooLarge,
    /// No non-empty statement was found at the caret.
    NoStatement,
    /// Underlying SQL formatter refused the active statement.
    FormatRefused(String),
    /// Only `SELECT` and `VALUES` queries can be wrapped in a CTE.
    NotWrappableInCte,
    /// Only `SELECT`, `VALUES`, and `WITH` queries can be wrapped in `SELECT count(*)`.
    NotWrappableInCount,
}

impl StatementOpError {
    /// User-facing status notice with zero source text leakage.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::TooLarge => {
                "Statement action skipped: active SQL exceeds the 1 MiB limit.".to_owned()
            }
            Self::NoStatement => "Place the cursor inside a SQL statement first.".to_owned(),
            Self::FormatRefused(reason) => reason.clone(),
            Self::NotWrappableInCte => {
                "Wrap in CTE supports SELECT or VALUES queries without an existing WITH clause."
                    .to_owned()
            }
            Self::NotWrappableInCount => {
                "Wrap in count(*) supports SELECT, VALUES, or WITH queries.".to_owned()
            }
        }
    }
}

/// Formats only the statement under `cursor`, leaving neighbors untouched.
pub fn format_statement_at(sql: &str, cursor: usize) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES.min(MAX_FORMAT_BYTES) {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let original_slice = &sql[stmt.start..stmt.end];
    let rel_cursor = cursor.saturating_sub(stmt.start).min(stmt.text.len());
    let formatted = format_sql(&stmt.text, rel_cursor)
        .map_err(|err| StatementOpError::FormatRefused(err.message(&stmt.text)))?;

    let (replacement, mapped_rel_cursor) =
        if original_slice.contains("\r\n") || sql.contains("\r\n") {
            let crlf_text = formatted.text.replace('\n', "\r\n");
            let extra_cr = formatted.text[..formatted.cursor.min(formatted.text.len())]
                .bytes()
                .filter(|&b| b == b'\n')
                .count();
            (crlf_text, formatted.cursor + extra_cr)
        } else {
            (formatted.text, formatted.cursor)
        };

    let changed = replacement != original_slice;
    let mapped_cursor = stmt.start + mapped_rel_cursor.min(replacement.len());
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement,
        cursor: mapped_cursor,
        changed,
    })
}

#[derive(Debug, Clone, Copy)]
struct LineSpan {
    start: usize,
    content_end: usize,
    span_end: usize,
}

fn line_spans(sql: &str) -> Vec<LineSpan> {
    let bytes = sql.as_bytes();
    let mut spans = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let content_end = if i > start && bytes[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            spans.push(LineSpan {
                start,
                content_end,
                span_end: i + 1,
            });
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() || spans.is_empty() {
        spans.push(LineSpan {
            start,
            content_end: bytes.len(),
            span_end: bytes.len(),
        });
    }
    spans
}

fn line_index_for_offset(spans: &[LineSpan], offset: usize) -> usize {
    spans
        .iter()
        .position(|span| offset < span.span_end || span.span_end == span.start)
        .unwrap_or_else(|| spans.len().saturating_sub(1))
}

fn is_comment_line(sql: &str, span: LineSpan) -> bool {
    sql[span.start..span.content_end]
        .trim_start()
        .starts_with("--")
}

/// Toggles `-- ` SQL comments on the active statement, or uncomments the
/// contiguous `--` comment block under `cursor`.
pub fn toggle_statement_comment_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    if sql.trim().is_empty() {
        return Err(StatementOpError::NoStatement);
    }

    let spans = line_spans(sql);
    let clamped_cursor = cursor.min(sql.len());
    let cur_line = line_index_for_offset(&spans, clamped_cursor);

    if is_comment_line(sql, spans[cur_line]) {
        let mut first = cur_line;
        while first > 0 && is_comment_line(sql, spans[first - 1]) {
            first -= 1;
        }
        let mut last = cur_line;
        while last + 1 < spans.len() && is_comment_line(sql, spans[last + 1]) {
            last += 1;
        }
        return Ok(uncomment_line_range(
            sql,
            &spans[first..=last],
            clamped_cursor,
        ));
    }

    let stmt = statement_at(sql, clamped_cursor).ok_or(StatementOpError::NoStatement)?;
    let first = line_index_for_offset(&spans, stmt.start);
    let end_probe = stmt.end.saturating_sub(1).max(stmt.start);
    let last = line_index_for_offset(&spans, end_probe);
    Ok(comment_line_range(
        sql,
        &spans[first..=last],
        clamped_cursor,
    ))
}

fn comment_line_range(sql: &str, block: &[LineSpan], cursor: usize) -> StatementEdit {
    let range_start = block[0].start;
    let range_end = block[block.len() - 1].content_end;
    let mut replacement = String::with_capacity(range_end - range_start + block.len() * 3);
    let mut mapped_cursor = cursor;

    for (idx, span) in block.iter().enumerate() {
        if idx > 0 {
            let prev_end = block[idx - 1].content_end;
            replacement.push_str(&sql[prev_end..span.start]);
        }
        let content = &sql[span.start..span.content_end];
        if content.trim().is_empty() {
            replacement.push_str(content);
            continue;
        }
        let indent_bytes: usize = content
            .chars()
            .take_while(|ch| ch.is_whitespace())
            .map(char::len_utf8)
            .sum();
        let anchor = span.start + indent_bytes;
        if cursor >= anchor {
            mapped_cursor += 3;
        }
        replacement.push_str(&content[..indent_bytes]);
        replacement.push_str("-- ");
        replacement.push_str(&content[indent_bytes..]);
    }

    StatementEdit {
        range: range_start..range_end,
        replacement,
        cursor: mapped_cursor,
        changed: true,
    }
}

fn uncomment_line_range(sql: &str, block: &[LineSpan], cursor: usize) -> StatementEdit {
    let range_start = block[0].start;
    let range_end = block[block.len() - 1].content_end;
    let mut replacement = String::with_capacity(range_end - range_start);
    let mut delta_before_cursor: isize = 0;

    for (idx, span) in block.iter().enumerate() {
        if idx > 0 {
            let prev_end = block[idx - 1].content_end;
            replacement.push_str(&sql[prev_end..span.start]);
        }
        let content = &sql[span.start..span.content_end];
        let indent_bytes: usize = content
            .chars()
            .take_while(|ch| ch.is_whitespace())
            .map(char::len_utf8)
            .sum();
        let anchor = span.start + indent_bytes;
        let rest = &content[indent_bytes..];
        let strip = if rest.starts_with("-- ") {
            3
        } else if rest.starts_with("--") {
            2
        } else {
            0
        };
        if cursor >= anchor + strip {
            delta_before_cursor -= strip as isize;
        } else if cursor > anchor {
            delta_before_cursor -= (cursor - anchor) as isize;
        }
        replacement.push_str(&content[..indent_bytes]);
        replacement.push_str(&rest[strip..]);
    }

    let mapped = if delta_before_cursor.is_negative() {
        cursor.saturating_sub(delta_before_cursor.unsigned_abs())
    } else {
        cursor.saturating_add(delta_before_cursor.unsigned_abs())
    };
    StatementEdit {
        range: range_start..range_end,
        replacement,
        cursor: mapped,
        changed: true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WrapKind {
    Cte,
    Count,
}

fn ensure_post_edit_within_limit(
    sql_len: usize,
    replaced_len: usize,
    replacement_len: usize,
) -> Result<(), StatementOpError> {
    if sql_len
        .saturating_sub(replaced_len)
        .saturating_add(replacement_len)
        > MAX_STATEMENT_OP_BYTES
    {
        Err(StatementOpError::TooLarge)
    } else {
        Ok(())
    }
}

fn wrap_query_statement_at(
    sql: &str,
    cursor: usize,
    kind: WrapKind,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let slice = &sql[stmt.start..stmt.end];
    let eol = if slice.contains("\r\n") || sql.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let (leading_comments, body) = split_leading_line_comments(slice);
    let Some(keyword) = first_sql_keyword(body) else {
        return Err(match kind {
            WrapKind::Cte => StatementOpError::NotWrappableInCte,
            WrapKind::Count => StatementOpError::NotWrappableInCount,
        });
    };
    let is_select_or_values =
        keyword.eq_ignore_ascii_case("SELECT") || keyword.eq_ignore_ascii_case("VALUES");
    let is_with = keyword.eq_ignore_ascii_case("WITH");
    match kind {
        WrapKind::Cte if !is_select_or_values => {
            return Err(StatementOpError::NotWrappableInCte);
        }
        WrapKind::Count if !(is_select_or_values || is_with) => {
            return Err(StatementOpError::NotWrappableInCount);
        }
        _ => {}
    }

    let trimmed_body = body.trim();
    let indented_body = trimmed_body
        .lines()
        .map(|line| {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() {
                String::new()
            } else {
                format!("  {line}")
            }
        })
        .collect::<Vec<_>>()
        .join(eol);

    let (replacement, relative_cursor) = match kind {
        WrapKind::Cte => (
            format!(
                "{leading_comments}WITH base AS ({eol}{indented_body}{eol}){eol}SELECT *{eol}FROM base"
            ),
            leading_comments.len() + "WITH ".len(),
        ),
        WrapKind::Count => (
            format!(
                "{leading_comments}SELECT count(*) AS row_count{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT count(*) AS ".len(),
        ),
    };
    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let mapped_cursor = stmt.start + relative_cursor;
    let changed = replacement != slice;
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement,
        cursor: mapped_cursor,
        changed,
    })
}

/// Wraps a `SELECT` or `VALUES` statement under `cursor` in `WITH base AS (...) SELECT * FROM base`.
pub fn wrap_statement_in_cte_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::Cte)
}

/// Wraps a `SELECT`, `VALUES`, or `WITH` statement under `cursor` in `SELECT count(*) AS row_count FROM (...) AS sub`.
pub fn wrap_statement_in_count_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::Count)
}

fn transform_statement_keywords_at(
    sql: &str,
    cursor: usize,
    uppercase: bool,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let slice = &sql[stmt.start..stmt.end];
    let bytes = slice.as_bytes();
    let lexed = tokens(slice);

    let mut replacement = String::with_capacity(slice.len());
    let mut last = 0usize;
    for token in lexed {
        if token.kind != TokenKind::Keyword {
            continue;
        }
        let preceded_by_dot = token.start > 0 && bytes[token.start - 1] == b'.';
        let preceded_by_cast =
            token.start >= 2 && bytes.get(token.start - 2..token.start) == Some(b"::");
        if preceded_by_dot || preceded_by_cast {
            continue;
        }
        replacement.push_str(&slice[last..token.start]);
        if uppercase {
            replacement.push_str(&slice[token.start..token.end].to_ascii_uppercase());
        } else {
            replacement.push_str(&slice[token.start..token.end].to_ascii_lowercase());
        }
        last = token.end;
    }
    replacement.push_str(&slice[last..]);

    let changed = replacement != slice;
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement,
        cursor: cursor.min(sql.len()),
        changed,
    })
}

/// Uppercases lexer-recognized SQL keywords in the active statement under `cursor`.
pub fn uppercase_statement_keywords_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    transform_statement_keywords_at(sql, cursor, true)
}

/// Lowercases lexer-recognized SQL keywords in the active statement under `cursor`.
pub fn lowercase_statement_keywords_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    transform_statement_keywords_at(sql, cursor, false)
}

/// Duplicates only the active statement under `cursor`, separated by a blank line.
pub fn duplicate_statement_at(sql: &str, cursor: usize) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let eol = if sql.contains("\r\n") { "\r\n" } else { "\n" };

    let (range_end, first_part, copy_part) = if stmt.terminated {
        let semi_pos = sql[stmt.end..]
            .bytes()
            .position(|b| b == b';')
            .map(|rel| stmt.end + rel);
        let end = semi_pos.map_or(stmt.end, |pos| pos + 1);
        (
            end,
            sql[stmt.start..end].to_owned(),
            format!("{};", &sql[stmt.start..stmt.end]),
        )
    } else {
        (
            stmt.end,
            format!("{};", &sql[stmt.start..stmt.end]),
            sql[stmt.start..stmt.end].to_owned(),
        )
    };

    let replacement = format!("{first_part}{eol}{eol}{copy_part}");
    ensure_post_edit_within_limit(sql.len(), range_end - stmt.start, replacement.len())?;
    let mapped_cursor = stmt.start + first_part.len() + 2 * eol.len();
    Ok(StatementEdit {
        range: stmt.start..range_end,
        replacement,
        cursor: mapped_cursor,
        changed: true,
    })
}

fn split_leading_line_comments(slice: &str) -> (&str, &str) {
    let bytes = slice.as_bytes();
    let mut split_at = 0usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let next_nl = bytes[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |rel| pos + rel + 1);
        let line = slice[pos..next_nl].trim();
        if line.is_empty() || line.starts_with("--") {
            split_at = next_nl;
            pos = next_nl;
        } else {
            break;
        }
    }
    (&slice[..split_at], &slice[split_at..])
}

fn first_sql_keyword(body: &str) -> Option<&str> {
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
        } else if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if bytes[i] == b'(' {
            i += 1;
        } else {
            break;
        }
    }
    let start = i;
    if start >= bytes.len() {
        return None;
    }
    let end = unquoted_identifier_end(bytes, start);
    (end > start).then(|| &body[start..end])
}

/// Extracts the active statement under `cursor` for value-free OSC 52 confirmation.
pub fn extract_statement_for_copy(
    sql: &str,
    cursor: usize,
) -> Result<StatementCopy, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let text = if stmt.terminated {
        format!("{};", stmt.text)
    } else {
        stmt.text
    };
    if text.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let start_line = sql[..stmt.start].bytes().filter(|&b| b == b'\n').count() + 1;
    let end_probe = stmt.end.saturating_sub(1).max(stmt.start);
    let end_line = sql[..end_probe].bytes().filter(|&b| b == b'\n').count() + 1;
    let bytes = text.len();
    let characters = text.chars().count();
    Ok(StatementCopy {
        text,
        start_line,
        end_line,
        bytes,
        characters,
    })
}

#[cfg(test)]
mod tests;
