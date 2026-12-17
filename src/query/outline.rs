//! Pure offline SQL statement outline extraction for quick editor navigation.

use crate::query::classify::{Impact, classify};
use crate::query::statements::{Statement, split};
use crate::query::value::{sanitize_for_display, truncate_to_width};

/// Maximum editor buffer size inspected by the statement outline (1 MiB).
pub const MAX_OUTLINE_BYTES: usize = 1_048_576;

/// Maximum number of statements included in one outline overlay.
pub const MAX_OUTLINE_STATEMENTS: usize = 500;

/// Maximum SQL lines retained per statement preview in the outline.
pub const MAX_OUTLINE_PREVIEW_LINES: usize = 24;

/// Maximum UTF-8 bytes retained across all preview lines of a single item.
pub const MAX_OUTLINE_PREVIEW_BYTES: usize = 2048;

const SUMMARY_MAX_WIDTH: usize = 72;
const NAME_MAX_WIDTH: usize = 48;
const PREVIEW_LINE_MAX_WIDTH: usize = 160;

/// One statement entry in an extracted SQL outline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    /// 1-based ordinal statement number in the editor buffer.
    pub index: usize,
    /// Optional label parsed from an immediately leading `-- @name:` comment.
    pub name: Option<String>,
    /// Compact sanitized single-line SQL snippet for list display and filtering.
    pub summary: String,
    /// Advisory impact classification from leading SQL keywords.
    pub impact: Impact,
    /// Inclusive UTF-8 byte start offset in the source editor text.
    pub start_offset: usize,
    /// Exclusive UTF-8 byte end offset in the source editor text (before `;`).
    pub end_offset: usize,
    /// 1-based starting line number in the editor buffer.
    pub start_line: usize,
    /// 1-based ending line number in the editor buffer.
    pub end_line: usize,
    /// Bounded, display-sanitized SQL preview lines for Spotlight rendering.
    pub preview_lines: Vec<String>,
}

/// Result of extracting an outline from an editor SQL buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementOutline {
    /// Bounded list of non-empty statements in buffer order.
    pub items: Vec<OutlineItem>,
    /// True when the buffer contained more than [`MAX_OUTLINE_STATEMENTS`] statements.
    pub truncated: bool,
    /// Total non-empty statements found (capped or complete within [`MAX_OUTLINE_BYTES`]).
    pub total_statements: usize,
    /// True when the source buffer exceeded [`MAX_OUTLINE_BYTES`] and was not parsed.
    pub exceeded_max_bytes: bool,
}

/// Extracts a bounded statement outline from `sql` without touching any database or disk.
#[must_use]
pub fn extract_outline(sql: &str) -> StatementOutline {
    if sql.len() > MAX_OUTLINE_BYTES {
        return StatementOutline {
            items: Vec::new(),
            truncated: false,
            total_statements: 0,
            exceeded_max_bytes: true,
        };
    }

    let statements = split(sql);
    let total_statements = statements.len();
    let truncated = total_statements > MAX_OUTLINE_STATEMENTS;
    let line_starts = compute_line_starts(sql);

    let items = statements
        .into_iter()
        .take(MAX_OUTLINE_STATEMENTS)
        .enumerate()
        .map(|(idx, stmt)| build_outline_item(idx + 1, &stmt, &line_starts))
        .collect();

    StatementOutline {
        items,
        truncated,
        total_statements,
        exceeded_max_bytes: false,
    }
}

/// Chooses the 0-based outline item index matching or nearest preceding `cursor`.
#[must_use]
pub fn active_item_index(outline: &StatementOutline, cursor: usize) -> Option<usize> {
    if outline.items.is_empty() {
        return None;
    }
    if let Some(exact) = outline
        .items
        .iter()
        .position(|item| cursor >= item.start_offset && cursor <= item.end_offset)
    {
        return Some(exact);
    }
    if let Some(preceding) = outline
        .items
        .iter()
        .rposition(|item| item.start_offset <= cursor)
    {
        return Some(preceding);
    }
    Some(0)
}

fn build_outline_item(index: usize, stmt: &Statement, line_starts: &[usize]) -> OutlineItem {
    let name = extract_statement_name(&stmt.text);
    let summary = build_summary(&stmt.text);
    let impact = classify(stmt);
    let start_line = line_for_offset(line_starts, stmt.start);
    let end_offset_inclusive = stmt.end.saturating_sub(1).max(stmt.start);
    let end_line = line_for_offset(line_starts, end_offset_inclusive);
    let preview_lines = build_preview_lines(&stmt.text);

    OutlineItem {
        index,
        name,
        summary,
        impact,
        start_offset: stmt.start,
        end_offset: stmt.end,
        start_line,
        end_line,
        preview_lines,
    }
}

fn compute_line_starts(sql: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (idx, byte) in sql.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

fn line_for_offset(line_starts: &[usize], offset: usize) -> usize {
    line_starts.partition_point(|&start| start <= offset).max(1)
}

fn extract_statement_name(text: &str) -> Option<String> {
    let mut found = None;
    for raw_line in crate::query::statements::lines(text) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(after_dashes) = trimmed.strip_prefix("--") else {
            break;
        };
        let comment = after_dashes.trim_start();
        if comment
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("@name:"))
        {
            let raw_name = comment[6..].trim();
            let clean = sanitize_for_display(raw_name);
            let clean = clean.trim();
            if !clean.is_empty() {
                let bounded = if clean.chars().count() > NAME_MAX_WIDTH {
                    truncate_to_width(clean, NAME_MAX_WIDTH, true)
                } else {
                    clean.to_owned()
                };
                found = Some(bounded);
            }
        }
    }
    found
}

fn build_summary(text: &str) -> String {
    let mut body_parts = Vec::new();
    let mut in_leading_comments = true;

    for raw_line in crate::query::statements::lines(text) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if in_leading_comments && trimmed.starts_with("--") {
            continue;
        }
        in_leading_comments = false;
        body_parts.push(trimmed);
    }

    let joined = if body_parts.is_empty() {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        body_parts
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };

    let clean = sanitize_for_display(&joined);
    truncate_to_width(&clean, SUMMARY_MAX_WIDTH, true)
}

fn build_preview_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut used_bytes = 0usize;
    let mut clipped = false;

    for raw_line in crate::query::statements::lines(text) {
        if lines.len() >= MAX_OUTLINE_PREVIEW_LINES {
            clipped = true;
            break;
        }
        let clean = sanitize_for_display(raw_line.trim_end_matches('\r'));
        let line = truncate_to_width(&clean, PREVIEW_LINE_MAX_WIDTH, true);
        let next_bytes = used_bytes + line.len() + usize::from(!lines.is_empty());
        if next_bytes > MAX_OUTLINE_PREVIEW_BYTES {
            let remaining = MAX_OUTLINE_PREVIEW_BYTES
                .saturating_sub(used_bytes + usize::from(!lines.is_empty()));
            if remaining >= 4 {
                let cut = floor_char_boundary(&line, remaining.saturating_sub(3));
                lines.push(format!("{}...", &line[..cut]));
            }
            clipped = true;
            break;
        }
        used_bytes = next_bytes;
        lines.push(line);
    }

    if clipped && lines.len() < MAX_OUTLINE_PREVIEW_LINES {
        lines.push("... (preview truncated)".to_owned());
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    let mut idx = max_bytes.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

#[cfg(test)]
mod tests;
