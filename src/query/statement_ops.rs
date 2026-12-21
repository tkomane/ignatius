//! Pure, bounded statement-level SQL editor transforms and copy extraction.

use crate::query::format::{MAX_FORMAT_BYTES, format_sql};
use crate::query::highlight::{TokenKind, is_word_byte, tokens};
use crate::query::identifiers::{is_identifier_start, unquoted_identifier_end};
use crate::query::statements::{
    Statement, ends_in_line_comment, legacy_reading, skip_block_comment, skip_dollar_quoted,
    skip_double_quoted, skip_line_comment, skip_single_quoted, statement_at, terminated,
};
use std::ops::Range;

/// Maximum UTF-8 byte length inspected by statement-level editor transforms (1 MiB).
pub const MAX_STATEMENT_OP_BYTES: usize = 1024 * 1024;

/// Default row cap appended by `toggle_statement_limit_at`.
pub const DEFAULT_STATEMENT_LIMIT: usize = 100;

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
    /// Only `SELECT`, `VALUES`, and `WITH` queries support toggling a trailing `LIMIT`.
    NotLimitable,
    /// Query uses `OFFSET`, `FETCH`, `FOR UPDATE/SHARE`, or a non-simple `LIMIT` clause.
    ComplexLimitClause,
    /// Statement head does not support `EXPLAIN (ANALYZE, BUFFERS)` toggling.
    NotExplainable,
    /// Query head cannot be wrapped in a subquery (`SELECT * FROM (...) AS sub`).
    NotWrappableInSubquery,
    /// Query head cannot be wrapped in `CREATE TEMP TABLE tmp_result AS`.
    NotWrappableInTempTable,
    /// Transaction-control and non-transactional statements cannot wrap in `BEGIN ... ROLLBACK`.
    NotWrappableInTransaction,
    /// Statement contains `--` line comments that cannot be collapsed onto one line.
    CannotMinifyWithLineComment,
    /// Statement contains a multi-line string literal, identifier, or block comment.
    CannotMinifyMultilineToken,
    /// Only `SELECT` statements support toggling `DISTINCT`.
    NotDistinctToggleable,
    /// Query uses `DISTINCT ON (...)`, which cannot be removed by simple toggle.
    ComplexDistinctClause,
    /// Only `INSERT`, `UPDATE`, `DELETE`, or `MERGE` statements support toggling `RETURNING *`.
    NotReturningToggleable,
    /// Statement already uses a custom `RETURNING` projection.
    ComplexReturningClause,
    /// Query head cannot be wrapped in `jsonb_agg(to_jsonb(sub.*))`.
    NotWrappableInJsonAgg,
    /// Statement cannot be wrapped inside a PL/pgSQL `DO` block.
    NotWrappableInDoBlock,
    /// Query head cannot be wrapped in `SELECT EXISTS (...) AS has_rows`.
    NotWrappableInExists,
    /// Query head cannot be wrapped in `CREATE OR REPLACE TEMP VIEW`.
    NotWrappableInTempView,
    /// Query head cannot be wrapped in `WITH base AS MATERIALIZED (...)`.
    NotWrappableInMaterializedCte,
    /// Statement does not support toggling a trailing `FOR UPDATE SKIP LOCKED` clause.
    NotForUpdateToggleable,
    /// Statement uses a non-simple or targeted row-locking clause (`FOR SHARE`, `OF ...`, etc.).
    ComplexLockClause,
    /// Query head cannot be wrapped in `WITH base AS NOT MATERIALIZED (...)`.
    NotWrappableInNotMaterializedCte,
    /// Query head cannot be wrapped with `row_number() OVER ()`.
    NotWrappableInRowNumber,
    /// Statement head cannot be wrapped in `PREPARE ignatius_stmt AS`.
    NotWrappableInPrepare,
    /// Only `INSERT` statements support toggling `ON CONFLICT DO NOTHING`.
    NotOnConflictToggleable,
    /// Statement uses a targeted or `DO UPDATE` `ON CONFLICT` clause.
    ComplexOnConflictClause,
    /// Query head cannot be wrapped in `SELECT NOT EXISTS (...) AS is_empty`.
    NotWrappableInNotExists,
    /// Query head cannot be wrapped in `jsonb_pretty(COALESCE(jsonb_agg(...)))`.
    NotWrappableInJsonPretty,
    /// Statement head cannot be wrapped in `EXPLAIN (FORMAT JSON)`.
    NotWrappableInExplainJson,
    /// Statement head does not support toggling `FETCH FIRST 100 ROWS ONLY`.
    NotFetchFirstToggleable,
    /// Statement has a `LIMIT`, `OFFSET`, `FOR UPDATE/SHARE`, `WITH TIES`, or non-simple `FETCH` clause.
    ComplexFetchClause,
    /// Statement head cannot be wrapped in `EXPLAIN (ANALYZE, BUFFERS)`.
    NotWrappableInExplainAnalyzeBuffers,
    /// Query head cannot be wrapped in `SELECT to_jsonb(sub.*) AS row_json`.
    NotWrappableInRowJson,
    /// Query head cannot be wrapped in `count(DISTINCT sub.*)`.
    NotWrappableInDistinctCount,
    /// Statement head does not support toggling `OFFSET 100`.
    NotOffsetToggleable,
    /// Statement has a `FETCH`, `FOR UPDATE/SHARE`, or non-trailing/complex `OFFSET` clause.
    ComplexOffsetClause,
    /// Statement head cannot be wrapped in `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)`.
    NotWrappableInExplainAnalyzeJson,
    /// Query head cannot be wrapped in an MD5 result checksum query.
    NotWrappableInResultChecksum,
    /// Query head cannot be wrapped in `DECLARE ignatius_cur CURSOR FOR`.
    NotWrappableInDeclareCursor,
    /// Statement does not support toggling a trailing `FOR SHARE` clause.
    NotForShareToggleable,
    /// Statement head cannot be wrapped in `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)`.
    NotWrappableInExplainVerboseSettings,
    /// Query head cannot be wrapped to surface duplicate rows.
    NotWrappableInDuplicateRows,
    /// Query head cannot be wrapped in `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS`.
    NotWrappableInTempTableDrop,
    /// Statement does not support toggling a trailing `FOR NO KEY UPDATE` clause.
    NotForNoKeyUpdateToggleable,
    /// Statement head cannot be wrapped in `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)`.
    NotWrappableInExplainAnalyzeVerbose,
    /// Query head cannot be wrapped in a random sample query.
    NotWrappableInSampleRows,
    /// Query head cannot be wrapped in `SELECT DISTINCT *`.
    NotWrappableInDistinctRows,
    /// Statement does not support toggling a trailing `FOR KEY SHARE` clause.
    NotForKeyShareToggleable,
    /// Statement head cannot be wrapped in `EXPLAIN (COSTS OFF)`.
    NotWrappableInExplainCostsOff,
    /// Statement head cannot be wrapped in `EXPLAIN (ANALYZE, BUFFERS, WAL)`.
    NotWrappableInExplainWal,
    /// Query head cannot be wrapped in a single-row `LIMIT 1` subquery.
    NotWrappableInFirstRow,
    /// Statement does not contain a toggleable top-level `UNION` / `UNION ALL` clause.
    NotUnionAllToggleable,
    /// Top-level `UNION` uses `DISTINCT`, mixed `ALL`, or intervening comments.
    ComplexUnionClause,
    /// Statement head cannot be wrapped in `EXPLAIN (FORMAT YAML)`.
    NotWrappableInExplainYaml,
    /// Statement head cannot be wrapped in `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)`.
    NotWrappableInExplainNoTiming,
    /// Statement head cannot be wrapped in `EXPLAIN (FORMAT XML)`.
    NotWrappableInExplainXml,
    /// Statement does not support toggling `NOWAIT` on a simple row-locking `FOR` clause.
    NotNowaitToggleable,
    /// Statement head cannot be wrapped in `EXPLAIN (SUMMARY ON)`.
    NotWrappableInExplainSummary,
    /// Statement head cannot be wrapped in `EXPLAIN (SETTINGS ON)`.
    NotWrappableInExplainSettings,
    /// Statement head cannot be wrapped in `EXPLAIN (VERBOSE)`.
    NotWrappableInExplainVerbose,
    /// Statement does not support toggling `SKIP LOCKED` on a simple row-locking `FOR` clause.
    NotSkipLockedToggleable,
    /// Statement head cannot be wrapped in `EXPLAIN (BUFFERS)`.
    NotWrappableInExplainBuffers,
    /// Query head cannot be wrapped in a per-column NULL profile query.
    NotWrappableInColumnNulls,
    /// Statement does not contain a toggleable top-level `INTERSECT` / `INTERSECT ALL` clause.
    NotIntersectAllToggleable,
    /// Top-level `INTERSECT` uses `DISTINCT`, mixed `ALL`, or intervening comments.
    ComplexIntersectClause,
    /// Statement does not contain a toggleable top-level `EXCEPT` / `EXCEPT ALL` clause.
    NotExceptAllToggleable,
    /// Top-level `EXCEPT` uses `DISTINCT`, mixed `ALL`, or intervening comments.
    ComplexExceptClause,
    /// Statement is not one that takes `CONCURRENTLY`.
    NotConcurrentlyToggleable,
    /// `CONCURRENTLY` cannot be added or removed without guessing at the statement.
    ComplexConcurrentlyClause,
    /// Statement is not an `ALTER TABLE ... ADD` of a `CHECK` or `FOREIGN KEY` constraint.
    NotNotValidToggleable,
    /// `NOT VALID` cannot be added or removed without guessing at the statement.
    ComplexNotValidClause,
    /// Statement is not a `DROP` that takes `IF EXISTS`.
    NotIfExistsToggleable,
    /// A comment sits inside `IF EXISTS`.
    ComplexIfExistsClause,
    /// Statement is not a `CREATE` that takes `IF NOT EXISTS`.
    NotIfNotExistsToggleable,
    /// The index is unnamed, or a comment sits inside `IF NOT EXISTS`.
    ComplexIfNotExistsClause,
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
                "Wrap in count(*) supports SELECT, VALUES, or read-only WITH queries.".to_owned()
            }
            Self::NotLimitable => {
                "Toggle LIMIT supports SELECT, VALUES, or WITH queries.".to_owned()
            }
            Self::ComplexLimitClause => {
                "Statement has an OFFSET, FETCH, FOR UPDATE/SHARE, or non-simple LIMIT clause; edit it directly."
                    .to_owned()
            }
            Self::NotExplainable => {
                "Toggle EXPLAIN supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInSubquery => {
                "Wrap in subquery supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInTempTable => {
                "Wrap in TEMP TABLE supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInTransaction => {
                "Active statement cannot be wrapped in BEGIN ... ROLLBACK.".to_owned()
            }
            Self::CannotMinifyWithLineComment => {
                "Cannot minify a statement with -- line comments; strip comments first."
                    .to_owned()
            }
            Self::CannotMinifyMultilineToken => {
                "Cannot minify a statement containing multi-line comments or string literals."
                    .to_owned()
            }
            Self::NotDistinctToggleable => {
                "Toggle DISTINCT supports SELECT statements.".to_owned()
            }
            Self::ComplexDistinctClause => {
                "Statement uses DISTINCT ON (...); edit it directly.".to_owned()
            }
            Self::NotReturningToggleable => {
                "Toggle RETURNING * supports INSERT, UPDATE, DELETE, or MERGE statements."
                    .to_owned()
            }
            Self::ComplexReturningClause => {
                "Statement already has a custom RETURNING clause; edit it directly.".to_owned()
            }
            Self::NotWrappableInJsonAgg => {
                "Wrap in jsonb_agg supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInDoBlock => {
                "Active statement cannot be wrapped in a PL/pgSQL DO block.".to_owned()
            }
            Self::NotWrappableInExists => {
                "Wrap in EXISTS supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInTempView => {
                "Wrap in TEMP VIEW supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInMaterializedCte => {
                "Wrap in MATERIALIZED CTE supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotForUpdateToggleable => {
                "Toggle FOR UPDATE SKIP LOCKED supports SELECT, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::ComplexLockClause => {
                "Statement uses a complex or targeted row-locking clause; edit the FOR clause directly."
                    .to_owned()
            }
            Self::NotWrappableInNotMaterializedCte => {
                "Wrap in NOT MATERIALIZED CTE supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotWrappableInRowNumber => {
                "Wrap with row_number() supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInPrepare => {
                "Wrap in PREPARE supports SELECT, VALUES, WITH, TABLE, INSERT, UPDATE, DELETE, or MERGE statements."
                    .to_owned()
            }
            Self::NotOnConflictToggleable => {
                "Toggle ON CONFLICT DO NOTHING supports INSERT statements.".to_owned()
            }
            Self::ComplexOnConflictClause => {
                "Statement uses a targeted or DO UPDATE ON CONFLICT clause; edit it directly."
                    .to_owned()
            }
            Self::NotWrappableInNotExists => {
                "Wrap in NOT EXISTS supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInJsonPretty => {
                "Wrap in jsonb_pretty supports SELECT, VALUES, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInExplainJson => {
                "Wrap in EXPLAIN (FORMAT JSON) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotFetchFirstToggleable => {
                "Toggle FETCH FIRST supports SELECT, VALUES, WITH, or TABLE queries.".to_owned()
            }
            Self::ComplexFetchClause => {
                "Statement has a LIMIT, OFFSET, FOR UPDATE/SHARE, WITH TIES, or non-simple FETCH clause; edit it directly."
                    .to_owned()
            }
            Self::NotWrappableInExplainAnalyzeBuffers => {
                "Only SELECT, VALUES, WITH, TABLE, INSERT, UPDATE, or DELETE statements can be wrapped in EXPLAIN (ANALYZE, BUFFERS)."
                    .to_owned()
            }
            Self::NotWrappableInRowJson => {
                "Only SELECT, VALUES, TABLE, or read-only WITH queries can be wrapped in to_jsonb(sub.*)."
                    .to_owned()
            }
            Self::NotWrappableInDistinctCount => {
                "Only SELECT, VALUES, TABLE, or read-only WITH queries can be wrapped in count(DISTINCT sub.*)."
                    .to_owned()
            }
            Self::NotOffsetToggleable => {
                "Only SELECT, VALUES, WITH, or TABLE queries support toggling OFFSET.".to_owned()
            }
            Self::ComplexOffsetClause => {
                "Cannot toggle OFFSET on a query with FETCH, row-locking FOR, or a non-trailing/complex OFFSET clause."
                    .to_owned()
            }
            Self::NotWrappableInExplainAnalyzeJson => {
                "Only SELECT, VALUES, WITH, TABLE, INSERT, UPDATE, or DELETE statements can be wrapped in EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)."
                    .to_owned()
            }
            Self::NotWrappableInResultChecksum => {
                "Wrap in result checksum supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotWrappableInDeclareCursor => {
                "Wrap in DECLARE CURSOR supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotForShareToggleable => {
                "Toggle FOR SHARE supports SELECT, TABLE, or read-only WITH queries.".to_owned()
            }
            Self::NotWrappableInExplainVerboseSettings => {
                "Wrap in EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInDuplicateRows => {
                "Wrap in duplicate rows supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotWrappableInTempTableDrop => {
                "Wrap in TEMP TABLE ON COMMIT DROP supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotForNoKeyUpdateToggleable => {
                "Toggle FOR NO KEY UPDATE supports SELECT, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotWrappableInExplainAnalyzeVerbose => {
                "Wrap in EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInSampleRows => {
                "Wrap in sample rows supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotWrappableInDistinctRows => {
                "Wrap in distinct rows supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotForKeyShareToggleable => {
                "Toggle FOR KEY SHARE supports SELECT, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotWrappableInExplainCostsOff => {
                "Wrap in EXPLAIN (COSTS OFF) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInExplainWal => {
                "Wrap in EXPLAIN (ANALYZE, BUFFERS, WAL) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInFirstRow => {
                "Wrap in first row supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotUnionAllToggleable => {
                "Toggle UNION ALL supports SELECT, VALUES, TABLE, or read-only WITH queries containing a top-level UNION."
                    .to_owned()
            }
            Self::ComplexUnionClause => {
                "Toggle UNION ALL refused UNION DISTINCT, mixed UNION/UNION ALL, or intervening comments."
                    .to_owned()
            }
            Self::NotWrappableInExplainYaml => {
                "Wrap in EXPLAIN (FORMAT YAML) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInExplainNoTiming => {
                "Wrap in EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInExplainXml => {
                "Wrap in EXPLAIN (FORMAT XML) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotNowaitToggleable => {
                "Toggle NOWAIT requires a SELECT, TABLE, or read-only WITH query with a trailing FOR row-locking clause."
                    .to_owned()
            }
            Self::NotWrappableInExplainSummary => {
                "Wrap in EXPLAIN (SUMMARY ON) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInExplainSettings => {
                "Wrap in EXPLAIN (SETTINGS ON) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInExplainVerbose => {
                "Wrap in EXPLAIN (VERBOSE) supports SELECT, WITH, VALUES, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotSkipLockedToggleable => {
                "Toggle SKIP LOCKED requires a SELECT, TABLE, or read-only WITH query with a trailing FOR row-locking clause."
                    .to_owned()
            }
            Self::NotWrappableInExplainBuffers => {
                "Wrap in EXPLAIN (BUFFERS) supports SELECT, VALUES, WITH, TABLE, INSERT, UPDATE, DELETE, MERGE, REFRESH, or EXECUTE statements."
                    .to_owned()
            }
            Self::NotWrappableInColumnNulls => {
                "Wrap in column NULL profile supports SELECT, VALUES, TABLE, or read-only WITH queries."
                    .to_owned()
            }
            Self::NotIntersectAllToggleable => {
                "Toggle INTERSECT ALL supports SELECT, VALUES, TABLE, or read-only WITH queries containing a top-level INTERSECT."
                    .to_owned()
            }
            Self::ComplexIntersectClause => {
                "Statement uses INTERSECT DISTINCT, mixed INTERSECT/INTERSECT ALL, or comments between INTERSECT and ALL; edit it directly."
                    .to_owned()
            }
            Self::NotExceptAllToggleable => {
                "Toggle EXCEPT ALL supports SELECT, VALUES, TABLE, or read-only WITH queries containing a top-level EXCEPT."
                    .to_owned()
            }
            Self::ComplexExceptClause => {
                "Statement uses EXCEPT DISTINCT, mixed EXCEPT/EXCEPT ALL, or comments between EXCEPT and ALL; edit it directly."
                    .to_owned()
            }
            Self::NotConcurrentlyToggleable => {
                "Toggle CONCURRENTLY supports CREATE [UNIQUE] INDEX, DROP INDEX, REFRESH MATERIALIZED VIEW, or REINDEX INDEX/TABLE/SCHEMA/DATABASE statements."
                    .to_owned()
            }
            Self::ComplexConcurrentlyClause => {
                "Statement has a REINDEX option list, several index names, CASCADE, WITH NO DATA, or a comment next to CONCURRENTLY; edit it directly."
                    .to_owned()
            }
            Self::NotNotValidToggleable => {
                "Toggle NOT VALID supports ALTER TABLE ... ADD [CONSTRAINT name] CHECK or FOREIGN KEY statements."
                    .to_owned()
            }
            Self::ComplexNotValidClause => {
                "Statement has several ALTER TABLE actions, a NOT VALID that is not last, or a comment inside NOT VALID; edit it directly."
                    .to_owned()
            }
            Self::NotIfExistsToggleable => {
                "Toggle IF EXISTS supports DROP TABLE, VIEW, MATERIALIZED VIEW, FOREIGN TABLE, INDEX, SEQUENCE, SCHEMA, FUNCTION, PROCEDURE, ROUTINE, AGGREGATE, TYPE, DOMAIN, EXTENSION, TRIGGER, POLICY, RULE, ROLE, USER, COLLATION, STATISTICS, PUBLICATION, or DATABASE statements."
                    .to_owned()
            }
            Self::ComplexIfExistsClause => {
                "Statement has a comment inside IF EXISTS; edit it directly."
                    .to_owned()
            }
            Self::NotIfNotExistsToggleable => {
                "Toggle IF NOT EXISTS supports CREATE TABLE, FOREIGN TABLE, INDEX, SEQUENCE, SCHEMA, EXTENSION, or MATERIALIZED VIEW statements; views, functions, and procedures use OR REPLACE instead."
                    .to_owned()
            }
            Self::ComplexIfNotExistsClause => {
                "Statement has an unnamed index or a comment inside IF NOT EXISTS; edit it directly."
                    .to_owned()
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
        if bytes[i] == b'\n' || (bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
            let content_end = if bytes[i] == b'\n' && i > start && bytes[i - 1] == b'\r' {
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
    Subquery,
    TempTable,
    JsonAgg,
    Exists,
    TempView,
    MaterializedCte,
    NotMaterializedCte,
    RowNumber,
    Prepare,
    NotExists,
    JsonPretty,
    ExplainJson,
    ExplainAnalyzeBuffers,
    RowJson,
    DistinctCount,
    ExplainAnalyzeJson,
    ResultChecksum,
    DeclareCursor,
    ExplainVerboseSettings,
    DuplicateRows,
    TempTableDrop,
    ExplainAnalyzeVerbose,
    SampleRows,
    DistinctRows,
    ExplainCostsOff,
    ExplainWal,
    FirstRow,
    ExplainYaml,
    ExplainNoTiming,
    ExplainXml,
    ExplainSummary,
    ExplainSettings,
    ExplainVerbose,
    ExplainBuffers,
    ColumnNulls,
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
    // A body that reads differently with standard_conforming_strings off is not
    // wrapped: the keyword checks below would be judging the wrong text.
    let Some(keyword) = first_sql_keyword(body).filter(|_| legacy_reading(body).is_none()) else {
        return Err(match kind {
            WrapKind::Cte => StatementOpError::NotWrappableInCte,
            WrapKind::Count => StatementOpError::NotWrappableInCount,
            WrapKind::Subquery => StatementOpError::NotWrappableInSubquery,
            WrapKind::TempTable => StatementOpError::NotWrappableInTempTable,
            WrapKind::JsonAgg => StatementOpError::NotWrappableInJsonAgg,
            WrapKind::Exists => StatementOpError::NotWrappableInExists,
            WrapKind::TempView => StatementOpError::NotWrappableInTempView,
            WrapKind::MaterializedCte => StatementOpError::NotWrappableInMaterializedCte,
            WrapKind::NotMaterializedCte => StatementOpError::NotWrappableInNotMaterializedCte,
            WrapKind::RowNumber => StatementOpError::NotWrappableInRowNumber,
            WrapKind::Prepare => StatementOpError::NotWrappableInPrepare,
            WrapKind::NotExists => StatementOpError::NotWrappableInNotExists,
            WrapKind::JsonPretty => StatementOpError::NotWrappableInJsonPretty,
            WrapKind::ExplainJson => StatementOpError::NotWrappableInExplainJson,
            WrapKind::ExplainAnalyzeBuffers => {
                StatementOpError::NotWrappableInExplainAnalyzeBuffers
            }
            WrapKind::RowJson => StatementOpError::NotWrappableInRowJson,
            WrapKind::DistinctCount => StatementOpError::NotWrappableInDistinctCount,
            WrapKind::ExplainAnalyzeJson => StatementOpError::NotWrappableInExplainAnalyzeJson,
            WrapKind::ResultChecksum => StatementOpError::NotWrappableInResultChecksum,
            WrapKind::DeclareCursor => StatementOpError::NotWrappableInDeclareCursor,
            WrapKind::ExplainVerboseSettings => {
                StatementOpError::NotWrappableInExplainVerboseSettings
            }
            WrapKind::DuplicateRows => StatementOpError::NotWrappableInDuplicateRows,
            WrapKind::TempTableDrop => StatementOpError::NotWrappableInTempTableDrop,
            WrapKind::ExplainAnalyzeVerbose => {
                StatementOpError::NotWrappableInExplainAnalyzeVerbose
            }
            WrapKind::SampleRows => StatementOpError::NotWrappableInSampleRows,
            WrapKind::DistinctRows => StatementOpError::NotWrappableInDistinctRows,
            WrapKind::ExplainCostsOff => StatementOpError::NotWrappableInExplainCostsOff,
            WrapKind::ExplainWal => StatementOpError::NotWrappableInExplainWal,
            WrapKind::FirstRow => StatementOpError::NotWrappableInFirstRow,
            WrapKind::ExplainYaml => StatementOpError::NotWrappableInExplainYaml,
            WrapKind::ExplainNoTiming => StatementOpError::NotWrappableInExplainNoTiming,
            WrapKind::ExplainXml => StatementOpError::NotWrappableInExplainXml,
            WrapKind::ExplainSummary => StatementOpError::NotWrappableInExplainSummary,
            WrapKind::ExplainSettings => StatementOpError::NotWrappableInExplainSettings,
            WrapKind::ExplainVerbose => StatementOpError::NotWrappableInExplainVerbose,
            WrapKind::ExplainBuffers => StatementOpError::NotWrappableInExplainBuffers,
            WrapKind::ColumnNulls => StatementOpError::NotWrappableInColumnNulls,
        });
    };
    let is_select_or_values =
        keyword.eq_ignore_ascii_case("SELECT") || keyword.eq_ignore_ascii_case("VALUES");
    let is_with = keyword.eq_ignore_ascii_case("WITH");
    let is_table = keyword.eq_ignore_ascii_case("TABLE");
    let is_dml = keyword.eq_ignore_ascii_case("INSERT")
        || keyword.eq_ignore_ascii_case("UPDATE")
        || keyword.eq_ignore_ascii_case("DELETE")
        || keyword.eq_ignore_ascii_case("MERGE");
    let is_explain_target = is_select_or_values
        || is_with
        || is_table
        || is_dml
        || keyword.eq_ignore_ascii_case("REFRESH")
        || keyword.eq_ignore_ascii_case("EXECUTE");
    // PREPARE and EXPLAIN take data-modifying statements by design. Every other
    // wrap reads rows, so it takes a `WITH` only when that changes no data.
    let is_read_with = is_with && !with_modifies_data(body);
    match kind {
        WrapKind::Cte if !is_select_or_values => {
            return Err(StatementOpError::NotWrappableInCte);
        }
        WrapKind::Count if !(is_select_or_values || is_read_with) => {
            return Err(StatementOpError::NotWrappableInCount);
        }
        WrapKind::Subquery if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInSubquery);
        }
        WrapKind::TempTable if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInTempTable);
        }
        WrapKind::JsonAgg if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInJsonAgg);
        }
        WrapKind::Exists if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInExists);
        }
        WrapKind::TempView if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInTempView);
        }
        WrapKind::MaterializedCte if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInMaterializedCte);
        }
        WrapKind::NotMaterializedCte if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInNotMaterializedCte);
        }
        WrapKind::RowNumber if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInRowNumber);
        }
        WrapKind::Prepare if !(is_select_or_values || is_with || is_table || is_dml) => {
            return Err(StatementOpError::NotWrappableInPrepare);
        }
        WrapKind::NotExists if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInNotExists);
        }
        WrapKind::JsonPretty if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInJsonPretty);
        }
        WrapKind::ExplainJson if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainJson);
        }
        WrapKind::ExplainAnalyzeBuffers if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainAnalyzeBuffers);
        }
        WrapKind::RowJson if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInRowJson);
        }
        WrapKind::DistinctCount if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInDistinctCount);
        }
        WrapKind::ExplainAnalyzeJson if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainAnalyzeJson);
        }
        WrapKind::ResultChecksum if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInResultChecksum);
        }
        WrapKind::DeclareCursor if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInDeclareCursor);
        }
        WrapKind::ExplainVerboseSettings if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainVerboseSettings);
        }
        WrapKind::DuplicateRows if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInDuplicateRows);
        }
        WrapKind::TempTableDrop if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInTempTableDrop);
        }
        WrapKind::ExplainAnalyzeVerbose if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainAnalyzeVerbose);
        }
        WrapKind::SampleRows if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInSampleRows);
        }
        WrapKind::DistinctRows if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInDistinctRows);
        }
        WrapKind::ExplainCostsOff if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainCostsOff);
        }
        WrapKind::ExplainWal if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainWal);
        }
        WrapKind::FirstRow if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInFirstRow);
        }
        WrapKind::ExplainYaml if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainYaml);
        }
        WrapKind::ExplainNoTiming if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainNoTiming);
        }
        WrapKind::ExplainXml if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainXml);
        }
        WrapKind::ExplainSummary if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainSummary);
        }
        WrapKind::ExplainSettings if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainSettings);
        }
        WrapKind::ExplainVerbose if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainVerbose);
        }
        WrapKind::ExplainBuffers if !is_explain_target => {
            return Err(StatementOpError::NotWrappableInExplainBuffers);
        }
        WrapKind::ColumnNulls if !(is_select_or_values || is_read_with || is_table) => {
            return Err(StatementOpError::NotWrappableInColumnNulls);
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
        WrapKind::Subquery => (
            format!("{leading_comments}SELECT *{eol}FROM ({eol}{indented_body}{eol}) AS sub"),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::TempTable => (
            format!("{leading_comments}CREATE TEMP TABLE tmp_result AS{eol}{trimmed_body}"),
            leading_comments.len() + "CREATE TEMP TABLE ".len(),
        ),
        WrapKind::JsonAgg => (
            format!(
                "{leading_comments}SELECT COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb) AS rows_json{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::Exists => (
            format!("{leading_comments}SELECT EXISTS ({eol}{indented_body}{eol}) AS has_rows"),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::TempView => (
            format!(
                "{leading_comments}CREATE OR REPLACE TEMP VIEW tmp_view AS{eol}{indented_body}"
            ),
            leading_comments.len() + "CREATE OR REPLACE TEMP VIEW ".len(),
        ),
        WrapKind::MaterializedCte => (
            format!(
                "{leading_comments}WITH base AS MATERIALIZED ({eol}{indented_body}{eol}){eol}SELECT * FROM base"
            ),
            leading_comments.len() + "WITH ".len(),
        ),
        WrapKind::NotMaterializedCte => (
            format!(
                "{leading_comments}WITH base AS NOT MATERIALIZED ({eol}{indented_body}{eol}){eol}SELECT * FROM base"
            ),
            leading_comments.len() + "WITH ".len(),
        ),
        WrapKind::RowNumber => (
            format!(
                "{leading_comments}SELECT row_number() OVER () AS row_num, sub.*{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::Prepare => (
            format!("{leading_comments}PREPARE ignatius_stmt AS{eol}{trimmed_body}"),
            leading_comments.len() + "PREPARE ".len(),
        ),
        WrapKind::NotExists => (
            format!("{leading_comments}SELECT NOT EXISTS ({eol}{indented_body}{eol}) AS is_empty"),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::JsonPretty => (
            format!(
                "{leading_comments}SELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)) AS rows_json{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::ExplainJson => (
            format!("{leading_comments}EXPLAIN (FORMAT JSON){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (FORMAT JSON)".len(),
        ),
        WrapKind::ExplainAnalyzeBuffers => (
            format!("{leading_comments}EXPLAIN (ANALYZE, BUFFERS){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (ANALYZE, BUFFERS)".len(),
        ),
        WrapKind::RowJson => (
            format!(
                "{leading_comments}SELECT to_jsonb(sub.*) AS row_json{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::DistinctCount => (
            format!(
                "{leading_comments}SELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::ExplainAnalyzeJson => (
            format!("{leading_comments}EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)".len(),
        ),
        WrapKind::ResultChecksum => (
            format!(
                "{leading_comments}SELECT count(*) AS row_count, md5(COALESCE(string_agg(md5(sub.*::text), '' ORDER BY sub.*::text), '')) AS result_md5{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::DeclareCursor => (
            format!("{leading_comments}DECLARE ignatius_cur CURSOR FOR{eol}{trimmed_body}"),
            leading_comments.len() + "DECLARE ".len(),
        ),
        WrapKind::ExplainVerboseSettings => (
            format!(
                "{leading_comments}EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON){eol}{trimmed_body}"
            ),
            leading_comments.len() + "EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)".len(),
        ),
        WrapKind::DuplicateRows => (
            format!(
                "{leading_comments}SELECT to_jsonb(sub.*) AS row_json, count(*) AS duplicate_count{eol}FROM ({eol}{indented_body}{eol}) AS sub{eol}GROUP BY to_jsonb(sub.*){eol}HAVING count(*) > 1{eol}ORDER BY duplicate_count DESC"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::TempTableDrop => (
            format!(
                "{leading_comments}CREATE TEMP TABLE tmp_result ON COMMIT DROP AS{eol}{trimmed_body}"
            ),
            leading_comments.len() + "CREATE TEMP TABLE ".len(),
        ),
        WrapKind::ExplainAnalyzeVerbose => (
            format!(
                "{leading_comments}EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON){eol}{trimmed_body}"
            ),
            leading_comments.len()
                + "EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)".len(),
        ),
        WrapKind::SampleRows => (
            format!(
                "{leading_comments}SELECT *{eol}FROM ({eol}{indented_body}{eol}) AS sub{eol}ORDER BY random(){eol}LIMIT 20"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::DistinctRows => (
            format!(
                "{leading_comments}SELECT DISTINCT *{eol}FROM ({eol}{indented_body}{eol}) AS sub"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::ExplainCostsOff => (
            format!("{leading_comments}EXPLAIN (COSTS OFF){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (COSTS OFF)".len(),
        ),
        WrapKind::ExplainWal => (
            format!("{leading_comments}EXPLAIN (ANALYZE, BUFFERS, WAL){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (ANALYZE, BUFFERS, WAL)".len(),
        ),
        WrapKind::FirstRow => (
            format!(
                "{leading_comments}SELECT *{eol}FROM ({eol}{indented_body}{eol}) AS sub{eol}LIMIT 1"
            ),
            leading_comments.len() + "SELECT ".len(),
        ),
        WrapKind::ExplainYaml => (
            format!("{leading_comments}EXPLAIN (FORMAT YAML){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (FORMAT YAML)".len(),
        ),
        WrapKind::ExplainNoTiming => (
            format!("{leading_comments}EXPLAIN (ANALYZE, BUFFERS, TIMING OFF){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)".len(),
        ),
        WrapKind::ExplainXml => (
            format!("{leading_comments}EXPLAIN (FORMAT XML){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (FORMAT XML)".len(),
        ),
        WrapKind::ExplainSummary => (
            format!("{leading_comments}EXPLAIN (SUMMARY ON){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (SUMMARY ON)".len(),
        ),
        WrapKind::ExplainSettings => (
            format!("{leading_comments}EXPLAIN (SETTINGS ON){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (SETTINGS ON)".len(),
        ),
        WrapKind::ExplainVerbose => (
            format!("{leading_comments}EXPLAIN (VERBOSE){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (VERBOSE)".len(),
        ),
        WrapKind::ExplainBuffers => (
            format!("{leading_comments}EXPLAIN (BUFFERS){eol}{trimmed_body}"),
            leading_comments.len() + "EXPLAIN (BUFFERS)".len(),
        ),
        WrapKind::ColumnNulls => (
            format!(
                "{leading_comments}SELECT kv.key AS column_name, count(*) AS total_rows, count(*) FILTER (WHERE json_typeof(kv.value) = 'null') AS null_or_json_null_count, count(*) FILTER (WHERE json_typeof(kv.value) <> 'null') AS other_value_count{eol}FROM ({eol}{indented_body}{eol}) AS sub{eol}CROSS JOIN LATERAL json_each(to_json(sub.*)) WITH ORDINALITY AS kv(key, value, ordinality){eol}GROUP BY kv.ordinality, kv.key{eol}ORDER BY kv.ordinality"
            ),
            leading_comments.len() + "SELECT ".len(),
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

/// Wraps a `SELECT`, `VALUES`, or read-only `WITH` statement under `cursor` in `SELECT count(*) AS row_count FROM (...) AS sub`.
pub fn wrap_statement_in_count_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::Count)
}

/// Wraps a `SELECT`, `VALUES`, read-only `WITH`, or `TABLE` statement under `cursor` in `SELECT * FROM (...) AS sub`.
pub fn wrap_statement_in_subquery_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::Subquery)
}

/// Wraps a `SELECT`, `VALUES`, read-only `WITH`, or `TABLE` statement under `cursor` in `CREATE TEMP TABLE tmp_result AS ...`.
pub fn wrap_statement_in_temp_table_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::TempTable)
}

/// Wraps a `SELECT`, `VALUES`, read-only `WITH`, or `TABLE` statement under `cursor` in
/// `SELECT COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb) AS rows_json FROM (...) AS sub`.
pub fn wrap_statement_in_json_agg_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::JsonAgg)
}

/// Wrap the active query statement in `SELECT EXISTS (...) AS has_rows`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExists`].
pub fn wrap_statement_in_exists_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::Exists)
}

/// Wrap the active query statement in `CREATE OR REPLACE TEMP VIEW tmp_view AS ...`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInTempView`].
pub fn wrap_statement_in_temp_view_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::TempView)
}

/// Wrap the active query statement in `WITH base AS MATERIALIZED (...) SELECT * FROM base`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInMaterializedCte`].
pub fn wrap_statement_in_materialized_cte_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::MaterializedCte)
}

/// Wrap the active query statement in `WITH base AS NOT MATERIALIZED (...) SELECT * FROM base`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInNotMaterializedCte`].
pub fn wrap_statement_in_not_materialized_cte_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::NotMaterializedCte)
}

/// Wrap the active query statement with `SELECT row_number() OVER () AS row_num, sub.* FROM (...) AS sub`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInRowNumber`].
pub fn wrap_statement_in_row_number_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::RowNumber)
}

/// Wrap the active query or DML statement in `PREPARE ignatius_stmt AS ...`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInPrepare`].
pub fn wrap_statement_in_prepare_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::Prepare)
}

/// Wrap the active query statement in `SELECT NOT EXISTS (...) AS is_empty`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInNotExists`].
pub fn wrap_statement_in_not_exists_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::NotExists)
}

/// Wrap the active query statement in `SELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)) AS rows_json FROM (...) AS sub`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInJsonPretty`].
pub fn wrap_statement_in_json_pretty_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::JsonPretty)
}

/// Wrap the active SQL statement in `EXPLAIN (FORMAT JSON)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainJson`].
pub fn wrap_statement_in_explain_json_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainJson)
}

/// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainAnalyzeBuffers`].
pub fn wrap_statement_in_explain_analyze_buffers_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainAnalyzeBuffers)
}

/// Wrap the active query statement in `SELECT to_jsonb(sub.*) AS row_json FROM (...) AS sub`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInRowJson`].
pub fn wrap_statement_in_row_json_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::RowJson)
}

/// Wrap the active query statement in `SELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows FROM (...) AS sub`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInDistinctCount`].
pub fn wrap_statement_in_distinct_count_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::DistinctCount)
}

/// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainAnalyzeJson`].
pub fn wrap_statement_in_explain_analyze_json_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainAnalyzeJson)
}

/// Wrap the active query statement in an order-independent MD5 result checksum query.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInResultChecksum`].
pub fn wrap_statement_in_result_checksum_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ResultChecksum)
}

/// Wrap the active query statement in `DECLARE ignatius_cur CURSOR FOR ...`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInDeclareCursor`].
pub fn wrap_statement_in_declare_cursor_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::DeclareCursor)
}

/// Wrap the active SQL statement in `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainVerboseSettings`].
pub fn wrap_statement_in_explain_verbose_settings_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainVerboseSettings)
}

/// Wrap the active query statement in a grouping query that surfaces duplicate rows and counts.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInDuplicateRows`].
pub fn wrap_statement_in_duplicate_rows_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::DuplicateRows)
}

/// Wrap the active query statement in `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInTempTableDrop`].
pub fn wrap_statement_in_temp_table_drop_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::TempTableDrop)
}

/// Wrap the active statement in `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainAnalyzeVerbose`].
pub fn wrap_statement_in_explain_analyze_verbose_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainAnalyzeVerbose)
}

/// Wrap the active query statement in `SELECT * FROM (...) AS sub ORDER BY random() LIMIT 20`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInSampleRows`].
pub fn wrap_statement_in_sample_rows_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::SampleRows)
}

/// Wrap the active query statement in `SELECT DISTINCT * FROM (...) AS sub`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInDistinctRows`].
pub fn wrap_statement_in_distinct_rows_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::DistinctRows)
}

/// Wrap the active statement in `EXPLAIN (COSTS OFF)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainCostsOff`].
pub fn wrap_statement_in_explain_costs_off_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainCostsOff)
}

/// Wrap the active statement in `EXPLAIN (ANALYZE, BUFFERS, WAL)`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainWal`].
pub fn wrap_statement_in_explain_wal_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainWal)
}

/// Wrap the active query statement in `SELECT * FROM (...) AS sub LIMIT 1`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInFirstRow`].
pub fn wrap_statement_in_first_row_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::FirstRow)
}

/// Wrap the active statement in `EXPLAIN (FORMAT YAML)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainYaml`].
pub fn wrap_statement_in_explain_yaml_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainYaml)
}

/// Wrap the active statement in `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainNoTiming`].
pub fn wrap_statement_in_explain_no_timing_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainNoTiming)
}

/// Wrap the active statement in `EXPLAIN (FORMAT XML)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainXml`].
pub fn wrap_statement_in_explain_xml_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainXml)
}

/// Wrap the active statement in `EXPLAIN (SUMMARY ON)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainSummary`].
pub fn wrap_statement_in_explain_summary_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainSummary)
}

/// Wrap the active statement in `EXPLAIN (SETTINGS ON)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainSettings`].
pub fn wrap_statement_in_explain_settings_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainSettings)
}

/// Wrap the active statement in `EXPLAIN (VERBOSE)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainVerbose`].
pub fn wrap_statement_in_explain_verbose_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainVerbose)
}

/// Wrap the active statement in `EXPLAIN (BUFFERS)` while preserving leading comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInExplainBuffers`].
pub fn wrap_statement_in_explain_buffers_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ExplainBuffers)
}

/// Wrap the active query statement in a per-column NULL profile using
/// `json_each(to_json(sub.*))`. A data-modifying `WITH` is refused.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`], or
/// [`StatementOpError::NotWrappableInColumnNulls`].
pub fn wrap_statement_in_column_nulls_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    wrap_query_statement_at(sql, cursor, WrapKind::ColumnNulls)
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
            terminated(&sql[stmt.start..stmt.end], eol),
        )
    } else {
        (
            stmt.end,
            terminated(&sql[stmt.start..stmt.end], eol),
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
            .position(|&b| matches!(b, b'\n' | b'\r'))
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
            i = skip_line_comment(body, i);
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
        terminated(&stmt.text, if sql.contains("\r\n") { "\r\n" } else { "\n" })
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

#[derive(Debug, Clone, Copy)]
struct TopToken<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

fn scan_top_level_tokens(slice: &str) -> Vec<TopToken<'_>> {
    let bytes = slice.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'\'' => i = skip_single_quoted(slice, i),
            b'e' | b'E'
                if bytes.get(i + 1) == Some(&b'\'') && (i == 0 || !is_word_byte(bytes[i - 1])) =>
            {
                i = skip_single_quoted(slice, i + 1);
            }
            b'"' => i = skip_double_quoted(slice, i),
            b'$' => {
                let after = skip_dollar_quoted(slice, i);
                if after > i {
                    i = after;
                } else {
                    let mut j = i + 1;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    if depth == 0 {
                        let end = j.max(i + 1);
                        out.push(TopToken {
                            start: i,
                            end,
                            text: &slice[i..end],
                        });
                    }
                    i = j.max(i + 1);
                }
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => i = skip_line_comment(slice, i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = skip_block_comment(slice, i),
            b'(' | b'[' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            c if c.is_ascii_digit() => {
                let mut j = i;
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_')
                {
                    j += 1;
                }
                if depth == 0 {
                    out.push(TopToken {
                        start: i,
                        end: j,
                        text: &slice[i..j],
                    });
                }
                i = j;
            }
            c if is_word_byte(c) => {
                let end = unquoted_identifier_end(bytes, i);
                if depth == 0 && end > i {
                    out.push(TopToken {
                        start: i,
                        end,
                        text: &slice[i..end],
                    });
                }
                i = end.max(i + 1);
            }
            _ => {
                let mut next = i + 1;
                while next < bytes.len() && !slice.is_char_boundary(next) {
                    next += 1;
                }
                if depth == 0 {
                    out.push(TopToken {
                        start: i,
                        end: next,
                        text: &slice[i..next],
                    });
                }
                i = next;
            }
        }
    }
    out
}

/// Ends a trailing `--` comment that an edit left in front of remaining text, so
/// removing a clause cannot turn what follows it into part of the comment.
fn close_comment(sql: &str, mut edit: StatementEdit) -> StatementEdit {
    let after = &sql[edit.range.end..];
    if edit.changed
        && !after.is_empty()
        && !after.starts_with(['\n', '\r'])
        && ends_in_line_comment(&format!("{}{}", &sql[..edit.range.start], edit.replacement))
    {
        edit.replacement
            .push_str(if sql.contains("\r\n") { "\r\n" } else { "\n" });
    }
    edit
}

/// Appends `LIMIT 100` to an active `SELECT`, `VALUES`, or `WITH` statement,
/// or removes a trailing simple `LIMIT <n|ALL>` clause.
pub fn toggle_statement_limit_at(
    sql: &str,
    cursor: usize,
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

    let (_, body) = split_leading_line_comments(slice);
    let Some(keyword) = first_sql_keyword(body) else {
        return Err(StatementOpError::NotLimitable);
    };
    if !(keyword.eq_ignore_ascii_case("SELECT")
        || keyword.eq_ignore_ascii_case("VALUES")
        || keyword.eq_ignore_ascii_case("WITH"))
    {
        return Err(StatementOpError::NotLimitable);
    }

    let top_tokens = scan_top_level_tokens(slice);
    for (idx, tok) in top_tokens.iter().enumerate() {
        if tok.text.eq_ignore_ascii_case("OFFSET") || tok.text.eq_ignore_ascii_case("FETCH") {
            return Err(StatementOpError::ComplexLimitClause);
        }
        if tok.text.eq_ignore_ascii_case("FOR")
            && top_tokens.get(idx + 1).is_some_and(|next| {
                next.text.eq_ignore_ascii_case("UPDATE")
                    || next.text.eq_ignore_ascii_case("SHARE")
                    || next.text.eq_ignore_ascii_case("NO")
                    || next.text.eq_ignore_ascii_case("KEY")
            })
        {
            return Err(StatementOpError::ComplexLimitClause);
        }
    }

    let limit_indices: Vec<usize> = top_tokens
        .iter()
        .enumerate()
        .filter(|(_, tok)| tok.text.eq_ignore_ascii_case("LIMIT"))
        .map(|(idx, _)| idx)
        .collect();
    if limit_indices.len() > 1 {
        return Err(StatementOpError::ComplexLimitClause);
    }

    let replacement = if let Some(&limit_idx) = limit_indices.first() {
        let val_tok = top_tokens
            .get(limit_idx + 1)
            .ok_or(StatementOpError::ComplexLimitClause)?;
        if top_tokens.len() != limit_idx + 2 {
            return Err(StatementOpError::ComplexLimitClause);
        }
        let is_simple_limit = (!val_tok.text.is_empty()
            && val_tok.text.bytes().all(|b| b.is_ascii_digit()))
            || val_tok.text.eq_ignore_ascii_case("ALL");
        if !is_simple_limit {
            return Err(StatementOpError::ComplexLimitClause);
        }

        let limit_start = top_tokens[limit_idx].start;
        let bytes = slice.as_bytes();
        let mut cut_start = limit_start;
        while cut_start > 0 && matches!(bytes[cut_start - 1], b' ' | b'\t') {
            cut_start -= 1;
        }
        if cut_start > 0 && bytes[cut_start - 1] == b'\n' {
            cut_start -= 1;
            if cut_start > 0 && bytes[cut_start - 1] == b'\r' {
                cut_start -= 1;
            }
        }
        let mut rebuilt = String::with_capacity(slice.len());
        rebuilt.push_str(&slice[..cut_start]);
        rebuilt.push_str(&slice[val_tok.end..]);
        rebuilt
    } else if slice.contains('\n') || ends_in_line_comment(slice) {
        format!("{slice}{eol}LIMIT {DEFAULT_STATEMENT_LIMIT}")
    } else {
        format!("{slice} LIMIT {DEFAULT_STATEMENT_LIMIT}")
    };

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(replacement.len());
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + rel_cursor,
            changed,
        },
    ))
}

/// Wraps the active SQL statement under `cursor` in `BEGIN; ... ROLLBACK;`.
pub fn wrap_statement_in_transaction_at(
    sql: &str,
    cursor: usize,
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
    let top_tokens = scan_top_level_tokens(body);
    let first = top_tokens
        .first()
        .map(|t| t.text)
        .ok_or(StatementOpError::NotWrappableInTransaction)?;
    let second = top_tokens.get(1).map(|t| t.text).unwrap_or("");

    let blocked_first = [
        "BEGIN",
        "START",
        "COMMIT",
        "END",
        "ROLLBACK",
        "ABORT",
        "SAVEPOINT",
        "RELEASE",
        "PREPARE",
        "VACUUM",
        "CLUSTER",
        "REINDEX",
        "DISCARD",
        "LISTEN",
        "UNLISTEN",
    ]
    .iter()
    .any(|kw| first.eq_ignore_ascii_case(kw));
    let blocked_pair = ((first.eq_ignore_ascii_case("CREATE")
        || first.eq_ignore_ascii_case("DROP"))
        && (second.eq_ignore_ascii_case("DATABASE") || second.eq_ignore_ascii_case("TABLESPACE")))
        || (first.eq_ignore_ascii_case("ALTER") && second.eq_ignore_ascii_case("SYSTEM"));
    let has_concurrently = top_tokens
        .iter()
        .any(|tok| tok.text.eq_ignore_ascii_case("CONCURRENTLY"));
    if blocked_first || blocked_pair || has_concurrently {
        return Err(StatementOpError::NotWrappableInTransaction);
    }

    let range_end = if stmt.terminated {
        sql[stmt.end..]
            .bytes()
            .position(|b| b == b';')
            .map_or(stmt.end, |rel| stmt.end + rel + 1)
    } else {
        stmt.end
    };

    let trimmed_body = body.trim();
    let closed_body = terminated(trimmed_body, eol);
    let replacement = format!("{leading_comments}BEGIN;{eol}{closed_body}{eol}ROLLBACK;");
    ensure_post_edit_within_limit(sql.len(), range_end - stmt.start, replacement.len())?;
    let relative_cursor = leading_comments.len() + "BEGIN;".len() + eol.len();
    Ok(StatementEdit {
        range: stmt.start..range_end,
        replacement,
        cursor: stmt.start + relative_cursor,
        changed: true,
    })
}

fn should_insert_space_around_block_comment(prev: Option<u8>, next: Option<u8>) -> bool {
    let (Some(p), Some(n)) = (prev, next) else {
        return false;
    };
    if p.is_ascii_whitespace() || n.is_ascii_whitespace() {
        return false;
    }
    ((is_word_byte(p) || p.is_ascii_digit()) && (is_word_byte(n) || n.is_ascii_digit()))
        || (p == b'-' && n == b'-')
        || (p == b'/' && n == b'*')
}

/// Removes `--` line comments and nested `/* ... */` block comments from the
/// active SQL statement while preserving strings, identifiers, and dollar quotes.
pub fn strip_statement_comments_at(
    sql: &str,
    cursor: usize,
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

    let bytes = slice.as_bytes();
    let mut lines: Vec<String> = Vec::new();
    let mut cur_line = String::new();
    let mut line_had_comment = false;
    let mut line_had_non_ws = false;
    let mut i = 0usize;

    let flush_line = |lines: &mut Vec<String>,
                      cur: &mut String,
                      had_comment: &mut bool,
                      had_non_ws: &mut bool| {
        if *had_comment {
            while cur.ends_with([' ', '\t', '\r']) {
                cur.pop();
            }
            if !*had_non_ws && cur.is_empty() {
                cur.clear();
                *had_comment = false;
                *had_non_ws = false;
                return;
            }
        } else if cur.ends_with('\r') {
            cur.pop();
        }
        lines.push(std::mem::take(cur));
        *had_comment = false;
        *had_non_ws = false;
    };

    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                let end = skip_single_quoted(slice, i);
                let seg = &slice[i..end];
                push_multiline_literal(&mut lines, &mut cur_line, seg, &mut line_had_non_ws);
                i = end;
            }
            b'e' | b'E'
                if bytes.get(i + 1) == Some(&b'\'') && (i == 0 || !is_word_byte(bytes[i - 1])) =>
            {
                let end = skip_single_quoted(slice, i + 1);
                let seg = &slice[i..end];
                push_multiline_literal(&mut lines, &mut cur_line, seg, &mut line_had_non_ws);
                i = end;
            }
            b'"' => {
                let end = skip_double_quoted(slice, i);
                let seg = &slice[i..end];
                push_multiline_literal(&mut lines, &mut cur_line, seg, &mut line_had_non_ws);
                i = end;
            }
            b'$' => {
                let after = skip_dollar_quoted(slice, i);
                if after > i {
                    let seg = &slice[i..after];
                    push_multiline_literal(&mut lines, &mut cur_line, seg, &mut line_had_non_ws);
                    i = after;
                } else {
                    cur_line.push('$');
                    line_had_non_ws = true;
                    i += 1;
                }
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                line_had_comment = true;
                while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                line_had_comment = true;
                let end = skip_block_comment(slice, i);
                let prev_byte = cur_line.as_bytes().last().copied();
                let next_byte = bytes.get(end).copied();
                if should_insert_space_around_block_comment(prev_byte, next_byte) {
                    cur_line.push(' ');
                }
                i = end;
            }
            b @ (b'\n' | b'\r') if b == b'\n' || bytes.get(i + 1) != Some(&b'\n') => {
                flush_line(
                    &mut lines,
                    &mut cur_line,
                    &mut line_had_comment,
                    &mut line_had_non_ws,
                );
                i += 1;
            }
            _ => {
                let mut next = i + 1;
                while next < bytes.len() && !slice.is_char_boundary(next) {
                    next += 1;
                }
                let ch_str = &slice[i..next];
                if !ch_str.trim().is_empty() {
                    line_had_non_ws = true;
                }
                cur_line.push_str(ch_str);
                i = next;
            }
        }
    }
    flush_line(
        &mut lines,
        &mut cur_line,
        &mut line_had_comment,
        &mut line_had_non_ws,
    );

    let replacement = lines.join(eol).trim().to_owned();
    if replacement.is_empty() {
        return Err(StatementOpError::NoStatement);
    }
    let changed = replacement != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(replacement.len());
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement,
        cursor: stmt.start + rel_cursor,
        changed,
    })
}

fn push_multiline_literal(
    lines: &mut Vec<String>,
    cur_line: &mut String,
    seg: &str,
    line_had_non_ws: &mut bool,
) {
    *line_had_non_ws = true;
    let parts: Vec<&str> = seg.split('\n').collect();
    if parts.len() == 1 {
        cur_line.push_str(seg);
        return;
    }
    for (idx, part) in parts.iter().enumerate() {
        let cleaned = part.trim_end_matches('\r');
        if idx == 0 {
            cur_line.push_str(cleaned);
            lines.push(std::mem::take(cur_line));
        } else if idx + 1 == parts.len() {
            cur_line.push_str(cleaned);
        } else {
            lines.push(cleaned.to_owned());
        }
    }
}

/// Collapses whitespace outside literals and inline block comments onto one line.
///
/// Refuses `--` line comments and any multi-line literal, identifier, or block
/// comment that would be corrupted by flattening.
pub fn minify_statement_at(sql: &str, cursor: usize) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let slice = &sql[stmt.start..stmt.end];
    let bytes = slice.as_bytes();
    let mut out = String::with_capacity(slice.len());
    let mut pending_space = false;
    let mut i = 0usize;

    let push_protected = |out: &mut String, pending: &mut bool, seg: &str| {
        if *pending && !out.is_empty() {
            out.push(' ');
        }
        *pending = false;
        out.push_str(seg);
    };

    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                let end = skip_single_quoted(slice, i);
                let seg = &slice[i..end];
                if seg.contains('\n') || seg.contains('\r') {
                    return Err(StatementOpError::CannotMinifyMultilineToken);
                }
                push_protected(&mut out, &mut pending_space, seg);
                i = end;
            }
            b'e' | b'E'
                if bytes.get(i + 1) == Some(&b'\'') && (i == 0 || !is_word_byte(bytes[i - 1])) =>
            {
                let end = skip_single_quoted(slice, i + 1);
                let seg = &slice[i..end];
                if seg.contains('\n') || seg.contains('\r') {
                    return Err(StatementOpError::CannotMinifyMultilineToken);
                }
                push_protected(&mut out, &mut pending_space, seg);
                i = end;
            }
            b'"' => {
                let end = skip_double_quoted(slice, i);
                let seg = &slice[i..end];
                if seg.contains('\n') || seg.contains('\r') {
                    return Err(StatementOpError::CannotMinifyMultilineToken);
                }
                push_protected(&mut out, &mut pending_space, seg);
                i = end;
            }
            b'$' => {
                let after = skip_dollar_quoted(slice, i);
                if after > i {
                    let seg = &slice[i..after];
                    if seg.contains('\n') || seg.contains('\r') {
                        return Err(StatementOpError::CannotMinifyMultilineToken);
                    }
                    push_protected(&mut out, &mut pending_space, seg);
                    i = after;
                } else {
                    push_protected(&mut out, &mut pending_space, "$");
                    i += 1;
                }
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                return Err(StatementOpError::CannotMinifyWithLineComment);
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let end = skip_block_comment(slice, i);
                let seg = &slice[i..end];
                if seg.contains('\n') || seg.contains('\r') {
                    return Err(StatementOpError::CannotMinifyMultilineToken);
                }
                push_protected(&mut out, &mut pending_space, seg);
                i = end;
            }
            b if b.is_ascii_whitespace() => {
                if !out.is_empty() {
                    pending_space = true;
                }
                i += 1;
            }
            _ => {
                let mut next = i + 1;
                while next < bytes.len() && !slice.is_char_boundary(next) {
                    next += 1;
                }
                push_protected(&mut out, &mut pending_space, &slice[i..next]);
                i = next;
            }
        }
    }

    let changed = out != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(out.len());
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement: out,
        cursor: stmt.start + rel_cursor,
        changed,
    })
}

fn skip_ws_and_comments(text: &str, mut i: usize) -> usize {
    let bytes = text.as_bytes();
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
        } else if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i = skip_line_comment(text, i);
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_block_comment(text, i);
        } else {
            break;
        }
    }
    i
}

fn skip_balanced_parens(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'(') {
        return None;
    }
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => i = skip_single_quoted(text, i),
            b'e' | b'E'
                if bytes.get(i + 1) == Some(&b'\'') && (i == 0 || !is_word_byte(bytes[i - 1])) =>
            {
                i = skip_single_quoted(text, i + 1);
            }
            b'"' => i = skip_double_quoted(text, i),
            b'$' => {
                let after = skip_dollar_quoted(text, i);
                i = if after > i { after } else { i + 1 };
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => i = skip_line_comment(text, i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = skip_block_comment(text, i),
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// Toggles `EXPLAIN (ANALYZE, BUFFERS)` on the active statement under `cursor`,
/// stripping modern `EXPLAIN (...)` or legacy `EXPLAIN [ANALYZE|ANALYSE|VERBOSE]` prefixes when present.
pub fn toggle_statement_explain_at(
    sql: &str,
    cursor: usize,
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
    let trimmed_body = body.trim_start();
    let keyword = first_sql_keyword(trimmed_body).ok_or(StatementOpError::NotExplainable)?;

    let replacement = if keyword.eq_ignore_ascii_case("EXPLAIN") {
        let mut pos = unquoted_identifier_end(trimmed_body.as_bytes(), 0);
        pos = skip_ws_and_comments(trimmed_body, pos);
        if trimmed_body.as_bytes().get(pos) == Some(&b'(') {
            let after =
                skip_balanced_parens(trimmed_body, pos).ok_or(StatementOpError::NotExplainable)?;
            pos = skip_ws_and_comments(trimmed_body, after);
        } else {
            loop {
                let bytes = trimmed_body.as_bytes();
                let Some(&b) = bytes.get(pos) else {
                    break;
                };
                if !is_word_byte(b) {
                    break;
                }
                let end = unquoted_identifier_end(bytes, pos);
                let opt = &trimmed_body[pos..end];
                if opt.eq_ignore_ascii_case("ANALYZE")
                    || opt.eq_ignore_ascii_case("ANALYSE")
                    || opt.eq_ignore_ascii_case("VERBOSE")
                {
                    pos = skip_ws_and_comments(trimmed_body, end);
                } else {
                    break;
                }
            }
        }
        let inner = trimmed_body[pos..].trim_start();
        if inner.is_empty() {
            return Err(StatementOpError::NotExplainable);
        }
        format!("{leading_comments}{inner}")
    } else if [
        "SELECT", "WITH", "VALUES", "TABLE", "INSERT", "UPDATE", "DELETE", "MERGE", "REFRESH",
        "EXECUTE",
    ]
    .iter()
    .any(|head| keyword.eq_ignore_ascii_case(head))
    {
        format!("{leading_comments}EXPLAIN (ANALYZE, BUFFERS){eol}{trimmed_body}")
    } else {
        return Err(StatementOpError::NotExplainable);
    };

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + leading_comments.len(),
            changed,
        },
    ))
}

fn consume_line_break_at(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes.get(i) == Some(&b'\r') && bytes.get(i + 1) == Some(&b'\n') {
        Some(i + 2)
    } else if bytes.get(i) == Some(&b'\n') {
        Some(i + 1)
    } else {
        None
    }
}

/// Deletes only the active SQL statement under `cursor` (including its `;` terminator
/// and redundant blank separator lines) without touching sibling statements.
pub fn delete_statement_at(sql: &str, cursor: usize) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let bytes = sql.as_bytes();
    let mut start = stmt.start;
    let mut end = if stmt.terminated {
        sql[stmt.end..]
            .bytes()
            .position(|b| b == b';')
            .map_or(stmt.end, |rel| stmt.end + rel + 1)
    } else {
        stmt.end
    };

    while end < bytes.len() && matches!(bytes[end], b' ' | b'\t') {
        end += 1;
    }

    if sql[end..].trim().is_empty() {
        end = sql.len();
    } else if let Some(after_first) = consume_line_break_at(bytes, end) {
        end = after_first;
        let mut scan = end;
        while scan < bytes.len() && matches!(bytes[scan], b' ' | b'\t') {
            scan += 1;
        }
        if let Some(after_second) = consume_line_break_at(bytes, scan) {
            end = after_second;
        }
    }

    if end == sql.len() && start > 0 {
        let mut trimmed_start = start;
        while trimmed_start > 0 && matches!(bytes[trimmed_start - 1], b' ' | b'\t') {
            trimmed_start -= 1;
        }
        if trimmed_start == 0 {
            start = 0;
        } else {
            let mut probe = trimmed_start;
            while probe > 0 && bytes[probe - 1] == b'\n' {
                probe -= 1;
                if probe > 0 && bytes[probe - 1] == b'\r' {
                    probe -= 1;
                }
                while probe > 0 && matches!(bytes[probe - 1], b' ' | b'\t') {
                    probe -= 1;
                }
                start = probe;
                if probe == 0 || !matches!(bytes[probe - 1], b'\n') {
                    break;
                }
            }
        }
    }

    Ok(StatementEdit {
        range: start..end,
        replacement: String::new(),
        cursor: start,
        changed: true,
    })
}

/// Toggles `DISTINCT` right after the top-level `SELECT` keyword on the active statement.
pub fn toggle_statement_distinct_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    let slice = &sql[stmt.start..stmt.end];
    let top_tokens = scan_top_level_tokens(slice);
    let select_tok = top_tokens
        .first()
        .filter(|tok| tok.text.eq_ignore_ascii_case("SELECT"))
        .ok_or(StatementOpError::NotDistinctToggleable)?;

    let replacement = match top_tokens.get(1) {
        Some(tok) if tok.text.eq_ignore_ascii_case("DISTINCT") => {
            if top_tokens
                .get(2)
                .is_some_and(|next| next.text.eq_ignore_ascii_case("ON"))
            {
                return Err(StatementOpError::ComplexDistinctClause);
            }
            let bytes = slice.as_bytes();
            let mut cut_start = tok.start;
            let mut cut_end = tok.end;
            let mut after = cut_end;
            while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
                after += 1;
            }
            if after < bytes.len() && !matches!(bytes[after], b'\r' | b'\n') {
                cut_end = after;
            } else {
                while cut_start > 0 && matches!(bytes[cut_start - 1], b' ' | b'\t') {
                    cut_start -= 1;
                }
            }
            format!("{}{}", &slice[..cut_start], &slice[cut_end..])
        }
        Some(tok) if tok.text.eq_ignore_ascii_case("ALL") => {
            format!("{}DISTINCT{}", &slice[..tok.start], &slice[tok.end..])
        }
        _ => format!(
            "{} DISTINCT{}",
            &slice[..select_tok.end],
            &slice[select_tok.end..]
        ),
    };

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(replacement.len());
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + rel_cursor,
            changed,
        },
    ))
}

/// Toggles a trailing `RETURNING *` clause on an active `INSERT`, `UPDATE`, `DELETE`, or `MERGE` statement.
pub fn toggle_statement_returning_at(
    sql: &str,
    cursor: usize,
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
    let top_tokens = scan_top_level_tokens(slice);
    let head = top_tokens
        .first()
        .map(|tok| tok.text)
        .ok_or(StatementOpError::NotReturningToggleable)?;
    if !["INSERT", "UPDATE", "DELETE", "MERGE"]
        .iter()
        .any(|kw| head.eq_ignore_ascii_case(kw))
    {
        return Err(StatementOpError::NotReturningToggleable);
    }

    let returning_indices: Vec<usize> = top_tokens
        .iter()
        .enumerate()
        .filter(|(_, tok)| tok.text.eq_ignore_ascii_case("RETURNING"))
        .map(|(idx, _)| idx)
        .collect();
    if returning_indices.len() > 1 {
        return Err(StatementOpError::ComplexReturningClause);
    }

    let replacement = if let Some(&ret_idx) = returning_indices.first() {
        let star_tok = top_tokens
            .get(ret_idx + 1)
            .ok_or(StatementOpError::ComplexReturningClause)?;
        if top_tokens.len() != ret_idx + 2 || star_tok.text != "*" {
            return Err(StatementOpError::ComplexReturningClause);
        }
        let bytes = slice.as_bytes();
        let mut cut_start = top_tokens[ret_idx].start;
        while cut_start > 0 && matches!(bytes[cut_start - 1], b' ' | b'\t') {
            cut_start -= 1;
        }
        if cut_start > 0 && bytes[cut_start - 1] == b'\n' {
            cut_start -= 1;
            if cut_start > 0 && bytes[cut_start - 1] == b'\r' {
                cut_start -= 1;
            }
        }
        format!("{}{}", &slice[..cut_start], &slice[star_tok.end..])
    } else if slice.contains('\n') || ends_in_line_comment(slice) {
        format!("{slice}{eol}RETURNING *")
    } else {
        format!("{slice} RETURNING *")
    };

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(replacement.len());
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + rel_cursor,
            changed,
        },
    ))
}

/// Wraps the active statement under `cursor` in a collision-safe PL/pgSQL `DO` block.
pub fn wrap_statement_in_do_block_at(
    sql: &str,
    cursor: usize,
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
    let keyword = first_sql_keyword(body).ok_or(StatementOpError::NotWrappableInDoBlock)?;
    if [
        "DO",
        "BEGIN",
        "START",
        "COMMIT",
        "END",
        "ROLLBACK",
        "ABORT",
        "SAVEPOINT",
        "RELEASE",
        "VACUUM",
        "CLUSTER",
        "REINDEX",
    ]
    .iter()
    .any(|blocked| keyword.eq_ignore_ascii_case(blocked))
    {
        return Err(StatementOpError::NotWrappableInDoBlock);
    }

    let trimmed_body = body.trim();
    if trimmed_body.is_empty() {
        return Err(StatementOpError::NotWrappableInDoBlock);
    }

    let tag = if !trimmed_body.contains("$$") {
        "$$".to_owned()
    } else if !trimmed_body.contains("$do$") {
        "$do$".to_owned()
    } else {
        let mut n = 1usize;
        loop {
            let candidate = format!("$do_{n}$");
            if !trimmed_body.contains(&candidate) {
                break candidate;
            }
            n += 1;
        }
    };

    let mut indented_body = trimmed_body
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
    if ends_in_line_comment(trimmed_body) {
        indented_body.push_str(eol);
        indented_body.push_str("  ;");
    } else {
        indented_body.push(';');
    }

    let replacement =
        format!("{leading_comments}DO {tag}{eol}BEGIN{eol}{indented_body}{eol}END{eol}{tag}");
    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement,
        cursor: stmt.start + leading_comments.len() + format!("DO {tag}{eol}BEGIN{eol}  ").len(),
        changed,
    })
}

struct DepthZeroToken {
    start: usize,
    end: usize,
    word: Option<String>,
}

fn scan_depth_zero_tokens(statement: &str) -> Vec<DepthZeroToken> {
    let bytes = statement.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b if b.is_ascii_whitespace() => {
                i += 1;
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i = skip_line_comment(statement, i);
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = skip_block_comment(statement, i);
            }
            b'\'' => {
                let end = skip_single_quoted(statement, i);
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end,
                        word: None,
                    });
                }
                i = end;
            }
            b'"' => {
                let end = skip_double_quoted(statement, i);
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end,
                        word: None,
                    });
                }
                i = end;
            }
            b'$' => {
                let after = skip_dollar_quoted(statement, i);
                let end = if after == i { i + 1 } else { after };
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end,
                        word: None,
                    });
                }
                i = end;
            }
            b'(' => {
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end: i + 1,
                        word: None,
                    });
                }
                depth += 1;
                i += 1;
            }
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end: i + 1,
                        word: None,
                    });
                }
                i += 1;
            }
            b if (b == b'e' || b == b'E') && bytes.get(i + 1) == Some(&b'\'') => {
                let end = skip_single_quoted(statement, i + 1);
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end,
                        word: None,
                    });
                }
                i = end;
            }
            b if is_identifier_start(b) => {
                let end = unquoted_identifier_end(bytes, i);
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end,
                        word: Some(statement[i..end].to_ascii_uppercase()),
                    });
                }
                i = end;
            }
            _ => {
                let ch_len = statement[i..].chars().next().map_or(1, char::len_utf8);
                let end = i + ch_len;
                if depth == 0 {
                    out.push(DepthZeroToken {
                        start: i,
                        end,
                        word: None,
                    });
                }
                i = end;
            }
        }
    }

    out
}

/// The index of the token after a CTE's optional `SEARCH` and `CYCLE` clauses,
/// where `next` is the token after its body. Reading the clauses by position
/// lets them name columns after keywords such as `update`.
fn after_search_and_cycle(sql: &str, tokens: &[DepthZeroToken], mut next: usize) -> usize {
    let is_word = |index: usize, word: &str| {
        tokens
            .get(index)
            .is_some_and(|t| t.word.as_deref() == Some(word))
    };
    // Steps over `column [, ...] SET column`, given its first column.
    let after_set_column = |mut column: usize| {
        while tokens
            .get(column + 1)
            .is_some_and(|t| &sql[t.start..t.end] == ",")
        {
            column += 2;
        }
        column + 3
    };
    // SEARCH { BREADTH | DEPTH } FIRST BY column [, ...] SET column
    if is_word(next, "SEARCH") {
        next = after_set_column(next + 4);
    }
    // CYCLE column [, ...] SET column [ TO value DEFAULT value ] USING column
    if is_word(next, "CYCLE") {
        next = (after_set_column(next + 1)..tokens.len())
            .find(|index| is_word(*index, "USING"))
            .map_or(tokens.len(), |using| using + 2);
    }
    next
}

/// Whether a `WITH` statement changes data, in a CTE body or in the statement
/// that follows the list. Matching on position keeps `FOR UPDATE`, literals and
/// columns named after these keywords readable.
fn with_modifies_data(statement: &str) -> bool {
    let is_dml = |token: Option<&DepthZeroToken>| {
        matches!(
            token.and_then(|t| t.word.as_deref()),
            Some("INSERT" | "UPDATE" | "DELETE" | "MERGE")
        )
    };
    let mut pending = vec![statement];
    while let Some(sql) = pending.pop() {
        let tokens = scan_depth_zero_tokens(sql);
        // A statement wrapped in parentheses is still that statement.
        if let Some(open) = tokens.first().filter(|t| &sql[t.start..t.end] == "(") {
            let close = tokens.get(1).map_or(sql.len(), |t| t.start);
            pending.push(&sql[open.end..close]);
        }
        for (index, open) in tokens.iter().enumerate() {
            // Only a CTE body follows `AS (` or `AS [NOT] MATERIALIZED (`.
            let opens_body = &sql[open.start..open.end] == "("
                && index > 0
                && matches!(
                    tokens[index - 1].word.as_deref(),
                    Some("AS" | "MATERIALIZED")
                );
            if !opens_body {
                continue;
            }
            // The next depth-zero token is the matching parenthesis.
            let close = tokens.get(index + 1);
            let body = &sql[open.end..close.map_or(sql.len(), |t| t.start)];
            let first = scan_depth_zero_tokens(body);
            let follows = after_search_and_cycle(sql, &tokens, index + 2);
            if is_dml(first.first()) || is_dml(tokens.get(follows)) {
                return true;
            }
            if first.first().and_then(|t| t.word.as_deref()) == Some("WITH") {
                pending.push(body);
            }
        }
    }
    false
}

/// Toggle a trailing `FOR UPDATE SKIP LOCKED` clause on the active query statement.
///
/// Removes `FOR UPDATE`, `FOR UPDATE NOWAIT`, or `FOR UPDATE SKIP LOCKED` when present,
/// appends `FOR UPDATE SKIP LOCKED` otherwise, and refuses non-query statements, a
/// data-modifying `WITH`, or targeted / non-exclusive locking clauses such as `FOR SHARE` or
/// `FOR UPDATE OF table`.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotForUpdateToggleable`], or [`StatementOpError::ComplexLockClause`].
pub fn toggle_statement_for_update_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_statement_row_lock_at(
        sql,
        cursor,
        &["UPDATE"],
        "FOR UPDATE SKIP LOCKED",
        StatementOpError::NotForUpdateToggleable,
    )
}

/// Toggles a `FOR SHARE` row-locking clause on the active `SELECT`, `TABLE`, or read-only `WITH` statement.
///
/// Removes an existing simple `FOR SHARE` / `FOR SHARE NOWAIT` / `FOR SHARE SKIP LOCKED` clause,
/// or appends `FOR SHARE` cleanly. Refuses non-query statements and `FOR UPDATE` or table-targeted
/// lock clauses.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotForShareToggleable`], or [`StatementOpError::ComplexLockClause`].
pub fn toggle_statement_for_share_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_statement_row_lock_at(
        sql,
        cursor,
        &["SHARE"],
        "FOR SHARE",
        StatementOpError::NotForShareToggleable,
    )
}

/// Toggles a `FOR NO KEY UPDATE` row-locking clause on the active `SELECT`, `TABLE`, or read-only `WITH` statement.
///
/// Removes an existing simple `FOR NO KEY UPDATE` / `FOR NO KEY UPDATE NOWAIT` /
/// `FOR NO KEY UPDATE SKIP LOCKED` clause, or appends `FOR NO KEY UPDATE` cleanly.
/// Refuses non-query statements and other or table-targeted lock clauses.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotForNoKeyUpdateToggleable`], or [`StatementOpError::ComplexLockClause`].
pub fn toggle_statement_for_no_key_update_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_statement_row_lock_at(
        sql,
        cursor,
        &["NO", "KEY", "UPDATE"],
        "FOR NO KEY UPDATE",
        StatementOpError::NotForNoKeyUpdateToggleable,
    )
}

/// Toggles a `FOR KEY SHARE` row-locking clause on the active `SELECT`, `TABLE`, or read-only `WITH` statement.
///
/// Removes an existing simple `FOR KEY SHARE` / `FOR KEY SHARE NOWAIT` /
/// `FOR KEY SHARE SKIP LOCKED` clause, or appends `FOR KEY SHARE` cleanly.
/// Refuses non-query statements and other or table-targeted lock clauses.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotForKeyShareToggleable`], or [`StatementOpError::ComplexLockClause`].
pub fn toggle_statement_for_key_share_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_statement_row_lock_at(
        sql,
        cursor,
        &["KEY", "SHARE"],
        "FOR KEY SHARE",
        StatementOpError::NotForKeyShareToggleable,
    )
}

fn toggle_statement_row_lock_at(
    sql: &str,
    cursor: usize,
    lock_words: &[&str],
    default_clause: &str,
    not_toggleable_err: StatementOpError,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    if stmt.text.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    if stmt.is_effectively_empty() {
        return Err(StatementOpError::NoStatement);
    }

    let top_tokens = scan_depth_zero_tokens(&stmt.text);
    let first_word = top_tokens.first().and_then(|t| t.word.as_deref());
    let is_supported_query = match first_word {
        Some("SELECT" | "TABLE") => true,
        Some("WITH") => !with_modifies_data(&stmt.text),
        _ => false,
    };
    if !is_supported_query {
        return Err(not_toggleable_err);
    }

    let eol = if sql.contains("\r\n") { "\r\n" } else { "\n" };

    if let Some(for_idx) = top_tokens
        .iter()
        .position(|t| t.word.as_deref() == Some("FOR"))
    {
        let tail_words: Vec<Option<&str>> = top_tokens[for_idx..]
            .iter()
            .map(|t| t.word.as_deref())
            .collect();
        let matches_lock = tail_words.len() > lock_words.len()
            && tail_words[1..1 + lock_words.len()]
                .iter()
                .zip(lock_words.iter())
                .all(|(tok, expected)| *tok == Some(*expected));
        let is_simple_lock = matches_lock
            && matches!(
                &tail_words[1 + lock_words.len()..],
                [] | [Some("NOWAIT")] | [Some("SKIP"), Some("LOCKED")]
            );
        if !is_simple_lock {
            return Err(StatementOpError::ComplexLockClause);
        }

        let prev_end = top_tokens
            .get(for_idx.saturating_sub(1))
            .map_or(0, |t| t.end);
        let for_start = top_tokens[for_idx].start;
        let between_trimmed_len = stmt.text[prev_end..for_start]
            .trim_end_matches(|c: char| c.is_ascii_whitespace())
            .len();
        let cut_start = stmt.start + prev_end + between_trimmed_len;
        let cut_end = stmt.start + top_tokens.last().map_or(for_start, |t| t.end);

        return Ok(close_comment(
            sql,
            StatementEdit {
                range: cut_start..cut_end,
                replacement: String::new(),
                cursor: cut_start,
                changed: true,
            },
        ));
    }

    let Some(last_tok) = top_tokens.last() else {
        return Err(StatementOpError::NoStatement);
    };
    let insert_at = stmt.start + last_tok.end;
    let is_multiline = stmt.text[..last_tok.end].contains('\n');
    let addition = if is_multiline {
        format!("{eol}{default_clause}")
    } else {
        format!(" {default_clause}")
    };
    ensure_post_edit_within_limit(sql.len(), 0, addition.len())?;
    let new_cursor = insert_at + addition.len();

    Ok(close_comment(
        sql,
        StatementEdit {
            range: insert_at..insert_at,
            replacement: addition,
            cursor: new_cursor,
            changed: true,
        },
    ))
}

/// Toggles an `ON CONFLICT DO NOTHING` clause on the active `INSERT` statement.
///
/// Removes an existing untargeted `ON CONFLICT DO NOTHING` clause (preserving any trailing
/// `RETURNING` clause), or inserts `ON CONFLICT DO NOTHING` before `RETURNING` (or at statement
/// end). Refuses non-`INSERT` statements and targeted or `DO UPDATE` conflict clauses.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotOnConflictToggleable`], or
/// [`StatementOpError::ComplexOnConflictClause`].
pub fn toggle_statement_on_conflict_do_nothing_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    if stmt.text.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    if stmt.is_effectively_empty() {
        return Err(StatementOpError::NoStatement);
    }

    let top_tokens = scan_depth_zero_tokens(&stmt.text);
    if top_tokens.first().and_then(|t| t.word.as_deref()) != Some("INSERT") {
        return Err(StatementOpError::NotOnConflictToggleable);
    }

    let on_conflict_indices: Vec<usize> = top_tokens
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| {
            pair[0].word.as_deref() == Some("ON") && pair[1].word.as_deref() == Some("CONFLICT")
        })
        .map(|(idx, _)| idx)
        .collect();
    if on_conflict_indices.len() > 1 {
        return Err(StatementOpError::ComplexOnConflictClause);
    }

    let returning_positions: Vec<usize> = top_tokens
        .iter()
        .enumerate()
        .filter(|(_, tok)| tok.word.as_deref() == Some("RETURNING"))
        .map(|(idx, _)| idx)
        .collect();
    if returning_positions.len() > 1 {
        return Err(StatementOpError::ComplexOnConflictClause);
    }
    let returning_idx = returning_positions.first().copied();

    if let Some(&on_idx) = on_conflict_indices.first() {
        if returning_idx.is_some_and(|ret| ret <= on_idx) {
            return Err(StatementOpError::ComplexOnConflictClause);
        }
        let clause_end = returning_idx.unwrap_or(top_tokens.len());
        let clause_words: Vec<Option<&str>> = top_tokens[on_idx..clause_end]
            .iter()
            .map(|t| t.word.as_deref())
            .collect();
        if !matches!(
            clause_words.as_slice(),
            [Some("ON"), Some("CONFLICT"), Some("DO"), Some("NOTHING")]
        ) {
            return Err(StatementOpError::ComplexOnConflictClause);
        }

        let prev_end = top_tokens
            .get(on_idx.saturating_sub(1))
            .map_or(0, |t| t.end);
        let on_start = top_tokens[on_idx].start;
        let nothing_end = top_tokens[on_idx + 3].end;
        let between_trimmed_len = stmt.text[prev_end..on_start]
            .trim_end_matches(|c: char| c.is_ascii_whitespace())
            .len();
        let cut_start = stmt.start + prev_end + between_trimmed_len;
        let cut_end = stmt.start + nothing_end;

        return Ok(close_comment(
            sql,
            StatementEdit {
                range: cut_start..cut_end,
                replacement: String::new(),
                cursor: cut_start,
                changed: true,
            },
        ));
    }

    let eol = if sql.contains("\r\n") { "\r\n" } else { "\n" };
    let (insert_at, addition) = if let Some(ret_idx) = returning_idx {
        let prev_idx = ret_idx
            .checked_sub(1)
            .ok_or(StatementOpError::NotOnConflictToggleable)?;
        let prev_tok = top_tokens
            .get(prev_idx)
            .ok_or(StatementOpError::NotOnConflictToggleable)?;
        let before_ret = &stmt.text[prev_tok.end..top_tokens[ret_idx].start];
        let trimmed_comment_len = before_ret
            .trim_end_matches(|c: char| c.is_ascii_whitespace())
            .len();
        let anchor = prev_tok.end + trimmed_comment_len;
        let insert_at = stmt.start + anchor;
        let is_multiline = stmt.text[..top_tokens[ret_idx].start].contains('\n')
            || ends_in_line_comment(&stmt.text[..anchor]);
        let addition = if is_multiline {
            format!("{eol}ON CONFLICT DO NOTHING")
        } else {
            " ON CONFLICT DO NOTHING".to_owned()
        };
        (insert_at, addition)
    } else {
        let last_tok = top_tokens.last().ok_or(StatementOpError::NoStatement)?;
        let insert_at = stmt.start + last_tok.end;
        let is_multiline = stmt.text[..last_tok.end].contains('\n');
        let addition = if is_multiline {
            format!("{eol}ON CONFLICT DO NOTHING")
        } else {
            " ON CONFLICT DO NOTHING".to_owned()
        };
        (insert_at, addition)
    };

    ensure_post_edit_within_limit(sql.len(), 0, addition.len())?;
    let addition_len = addition.len();
    Ok(close_comment(
        sql,
        StatementEdit {
            range: insert_at..insert_at,
            replacement: addition,
            cursor: insert_at + addition_len,
            changed: true,
        },
    ))
}

/// Toggles `FETCH FIRST 100 ROWS ONLY` on the active `SELECT`, `VALUES`, `WITH`,
/// or `TABLE` statement under `cursor`, removing an existing simple trailing
/// `FETCH FIRST|NEXT [<n>] ROW|ROWS ONLY` clause when present.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotFetchFirstToggleable`], or
/// [`StatementOpError::ComplexFetchClause`].
pub fn toggle_statement_fetch_first_at(
    sql: &str,
    cursor: usize,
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

    let (_, body) = split_leading_line_comments(slice);
    let Some(keyword) = first_sql_keyword(body) else {
        return Err(StatementOpError::NotFetchFirstToggleable);
    };
    if !(keyword.eq_ignore_ascii_case("SELECT")
        || keyword.eq_ignore_ascii_case("VALUES")
        || keyword.eq_ignore_ascii_case("WITH")
        || keyword.eq_ignore_ascii_case("TABLE"))
    {
        return Err(StatementOpError::NotFetchFirstToggleable);
    }

    let top_tokens = scan_top_level_tokens(slice);
    for (idx, tok) in top_tokens.iter().enumerate() {
        if tok.text.eq_ignore_ascii_case("LIMIT") || tok.text.eq_ignore_ascii_case("OFFSET") {
            return Err(StatementOpError::ComplexFetchClause);
        }
        if tok.text.eq_ignore_ascii_case("FOR")
            && top_tokens.get(idx + 1).is_some_and(|next| {
                next.text.eq_ignore_ascii_case("UPDATE")
                    || next.text.eq_ignore_ascii_case("SHARE")
                    || next.text.eq_ignore_ascii_case("NO")
                    || next.text.eq_ignore_ascii_case("KEY")
            })
        {
            return Err(StatementOpError::ComplexFetchClause);
        }
    }

    let fetch_indices: Vec<usize> = top_tokens
        .iter()
        .enumerate()
        .filter(|(_, tok)| tok.text.eq_ignore_ascii_case("FETCH"))
        .map(|(idx, _)| idx)
        .collect();
    if fetch_indices.len() > 1 {
        return Err(StatementOpError::ComplexFetchClause);
    }

    let replacement = if let Some(&fetch_idx) = fetch_indices.first() {
        let rem = top_tokens.len() - fetch_idx;
        let is_valid_count = |tok: &TopToken<'_>| {
            !tok.text.is_empty() && tok.text.bytes().all(|b| b.is_ascii_digit())
        };
        let is_first_or_next = |tok: &TopToken<'_>| {
            tok.text.eq_ignore_ascii_case("FIRST") || tok.text.eq_ignore_ascii_case("NEXT")
        };
        let is_row_or_rows = |tok: &TopToken<'_>| {
            tok.text.eq_ignore_ascii_case("ROW") || tok.text.eq_ignore_ascii_case("ROWS")
        };
        let simple_len_matches = match rem {
            5 => {
                is_first_or_next(&top_tokens[fetch_idx + 1])
                    && is_valid_count(&top_tokens[fetch_idx + 2])
                    && is_row_or_rows(&top_tokens[fetch_idx + 3])
                    && top_tokens[fetch_idx + 4].text.eq_ignore_ascii_case("ONLY")
            }
            4 => {
                is_first_or_next(&top_tokens[fetch_idx + 1])
                    && is_row_or_rows(&top_tokens[fetch_idx + 2])
                    && top_tokens[fetch_idx + 3].text.eq_ignore_ascii_case("ONLY")
            }
            _ => false,
        };
        if !simple_len_matches {
            return Err(StatementOpError::ComplexFetchClause);
        }

        let only_end = top_tokens[top_tokens.len() - 1].end;
        let fetch_start = top_tokens[fetch_idx].start;
        let bytes = slice.as_bytes();
        let mut cut_start = fetch_start;
        while cut_start > 0 && matches!(bytes[cut_start - 1], b' ' | b'\t') {
            cut_start -= 1;
        }
        if cut_start > 0 && bytes[cut_start - 1] == b'\n' {
            cut_start -= 1;
            if cut_start > 0 && bytes[cut_start - 1] == b'\r' {
                cut_start -= 1;
            }
        }
        let mut rebuilt = String::with_capacity(slice.len());
        rebuilt.push_str(&slice[..cut_start]);
        rebuilt.push_str(&slice[only_end..]);
        rebuilt
    } else if slice.contains('\n') || ends_in_line_comment(slice) {
        format!("{slice}{eol}FETCH FIRST {DEFAULT_STATEMENT_LIMIT} ROWS ONLY")
    } else {
        format!("{slice} FETCH FIRST {DEFAULT_STATEMENT_LIMIT} ROWS ONLY")
    };

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(replacement.len());
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + rel_cursor,
            changed,
        },
    ))
}

/// Toggle `OFFSET 100` on the active SQL query under `cursor` while preserving
/// compatible preceding `LIMIT` clauses and trailing comments.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotOffsetToggleable`], or
/// [`StatementOpError::ComplexOffsetClause`].
pub fn toggle_statement_offset_at(
    sql: &str,
    cursor: usize,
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

    let (_, body) = split_leading_line_comments(slice);
    let Some(keyword) = first_sql_keyword(body) else {
        return Err(StatementOpError::NotOffsetToggleable);
    };
    if !(keyword.eq_ignore_ascii_case("SELECT")
        || keyword.eq_ignore_ascii_case("VALUES")
        || keyword.eq_ignore_ascii_case("WITH")
        || keyword.eq_ignore_ascii_case("TABLE"))
    {
        return Err(StatementOpError::NotOffsetToggleable);
    }

    let top_tokens = scan_top_level_tokens(slice);
    for (idx, tok) in top_tokens.iter().enumerate() {
        if tok.text.eq_ignore_ascii_case("FETCH") {
            return Err(StatementOpError::ComplexOffsetClause);
        }
        if tok.text.eq_ignore_ascii_case("FOR")
            && top_tokens.get(idx + 1).is_some_and(|next| {
                next.text.eq_ignore_ascii_case("UPDATE")
                    || next.text.eq_ignore_ascii_case("SHARE")
                    || next.text.eq_ignore_ascii_case("NO")
                    || next.text.eq_ignore_ascii_case("KEY")
            })
        {
            return Err(StatementOpError::ComplexOffsetClause);
        }
    }

    let offset_indices: Vec<usize> = top_tokens
        .iter()
        .enumerate()
        .filter(|(_, tok)| tok.text.eq_ignore_ascii_case("OFFSET"))
        .map(|(idx, _)| idx)
        .collect();
    if offset_indices.len() > 1 {
        return Err(StatementOpError::ComplexOffsetClause);
    }

    let replacement = if let Some(&offset_idx) = offset_indices.first() {
        let rem = top_tokens.len() - offset_idx;
        let is_valid_count = |tok: &TopToken<'_>| {
            !tok.text.is_empty() && tok.text.bytes().all(|b| b.is_ascii_digit())
        };
        let is_row_or_rows = |tok: &TopToken<'_>| {
            tok.text.eq_ignore_ascii_case("ROW") || tok.text.eq_ignore_ascii_case("ROWS")
        };
        let simple_len_matches = match rem {
            2 => is_valid_count(&top_tokens[offset_idx + 1]),
            3 => {
                is_valid_count(&top_tokens[offset_idx + 1])
                    && is_row_or_rows(&top_tokens[offset_idx + 2])
            }
            _ => false,
        };
        if !simple_len_matches {
            return Err(StatementOpError::ComplexOffsetClause);
        }

        let offset_end = top_tokens[top_tokens.len() - 1].end;
        let offset_start = top_tokens[offset_idx].start;
        let bytes = slice.as_bytes();
        let mut cut_start = offset_start;
        while cut_start > 0 && matches!(bytes[cut_start - 1], b' ' | b'\t') {
            cut_start -= 1;
        }
        if cut_start > 0 && bytes[cut_start - 1] == b'\n' {
            cut_start -= 1;
            if cut_start > 0 && bytes[cut_start - 1] == b'\r' {
                cut_start -= 1;
            }
        }
        let mut rebuilt = String::with_capacity(slice.len());
        rebuilt.push_str(&slice[..cut_start]);
        rebuilt.push_str(&slice[offset_end..]);
        rebuilt
    } else if slice.contains('\n') || ends_in_line_comment(slice) {
        format!("{slice}{eol}OFFSET {DEFAULT_STATEMENT_LIMIT}")
    } else {
        format!("{slice} OFFSET {DEFAULT_STATEMENT_LIMIT}")
    };

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    let rel_cursor = cursor.saturating_sub(stmt.start).min(replacement.len());
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + rel_cursor,
            changed,
        },
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetOpKind {
    Union,
    Intersect,
    Except,
}

fn toggle_set_op_all_at(
    sql: &str,
    cursor: usize,
    op: SetOpKind,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let (keyword, not_toggleable_err, complex_err) = match op {
        SetOpKind::Union => (
            "UNION",
            StatementOpError::NotUnionAllToggleable,
            StatementOpError::ComplexUnionClause,
        ),
        SetOpKind::Intersect => (
            "INTERSECT",
            StatementOpError::NotIntersectAllToggleable,
            StatementOpError::ComplexIntersectClause,
        ),
        SetOpKind::Except => (
            "EXCEPT",
            StatementOpError::NotExceptAllToggleable,
            StatementOpError::ComplexExceptClause,
        ),
    };
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    if stmt.text.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    if stmt.is_effectively_empty() {
        return Err(StatementOpError::NoStatement);
    }

    let slice = &sql[stmt.start..stmt.end];
    let top_tokens = scan_depth_zero_tokens(slice);
    let Some(first) = top_tokens.first() else {
        return Err(StatementOpError::NoStatement);
    };
    let is_supported_query = match first.word.as_deref() {
        Some("SELECT" | "VALUES" | "TABLE") => true,
        Some("WITH") => !with_modifies_data(slice),
        None => &slice[first.start..first.end] == "(",
        _ => false,
    };
    if !is_supported_query {
        return Err(not_toggleable_err);
    }

    let mut set_ops: Vec<(usize, Option<usize>, usize)> = Vec::new();
    for (idx, tok) in top_tokens.iter().enumerate() {
        if tok.word.as_deref() != Some(keyword) {
            continue;
        }
        let next = top_tokens.get(idx + 1);
        match next.and_then(|n| n.word.as_deref()) {
            Some("DISTINCT") => return Err(complex_err),
            Some("ALL") => {
                let all_tok = next.expect("checked Some");
                let gap = &slice[tok.end..all_tok.start];
                if !gap.bytes().all(|b| b.is_ascii_whitespace()) {
                    return Err(complex_err);
                }
                set_ops.push((tok.start, Some(all_tok.end), tok.end));
            }
            _ => set_ops.push((tok.start, None, tok.end)),
        }
    }
    if set_ops.is_empty() {
        return Err(not_toggleable_err);
    }
    let first_is_all = set_ops[0].1.is_some();
    if set_ops
        .iter()
        .any(|(_, all_end, _)| all_end.is_some() != first_is_all)
    {
        return Err(complex_err);
    }

    let mut replacement = slice.to_owned();
    for &(_op_start, all_end, op_end) in set_ops.iter().rev() {
        if let Some(end) = all_end {
            replacement.replace_range(op_end..end, "");
        } else {
            replacement.insert_str(op_end, " ALL");
        }
    }

    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    let changed = replacement != slice;
    let first_op_start = set_ops[0].0.min(replacement.len());
    Ok(close_comment(
        sql,
        StatementEdit {
            range: stmt.start..stmt.end,
            replacement,
            cursor: stmt.start + first_op_start,
            changed,
        },
    ))
}

/// Toggles top-level `UNION` and `UNION ALL` keywords in the active query statement.
///
/// Ignores nested `UNION` operators inside parenthesized subqueries, CTEs, strings,
/// and comments. Refuses `UNION DISTINCT`, mixed `UNION` / `UNION ALL` chains, or
/// comments situated directly between `UNION` and `ALL`. A `WITH` must be read-only.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotUnionAllToggleable`], or [`StatementOpError::ComplexUnionClause`].
pub fn toggle_statement_union_all_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_set_op_all_at(sql, cursor, SetOpKind::Union)
}

/// Toggles top-level `INTERSECT` and `INTERSECT ALL` keywords in the active query statement.
///
/// Ignores nested `INTERSECT` operators inside parenthesized subqueries, CTEs, strings,
/// and comments. Refuses `INTERSECT DISTINCT`, mixed `INTERSECT` / `INTERSECT ALL` chains, or
/// comments situated directly between `INTERSECT` and `ALL`. A `WITH` must be read-only.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotIntersectAllToggleable`], or [`StatementOpError::ComplexIntersectClause`].
pub fn toggle_statement_intersect_all_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_set_op_all_at(sql, cursor, SetOpKind::Intersect)
}

/// Toggles top-level `EXCEPT` and `EXCEPT ALL` keywords in the active query statement.
///
/// Ignores nested `EXCEPT` operators inside parenthesized subqueries, CTEs, strings,
/// and comments. Refuses `EXCEPT DISTINCT`, mixed `EXCEPT` / `EXCEPT ALL` chains, or
/// comments situated directly between `EXCEPT` and `ALL`. A `WITH` must be read-only.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotExceptAllToggleable`], or [`StatementOpError::ComplexExceptClause`].
pub fn toggle_statement_except_all_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_set_op_all_at(sql, cursor, SetOpKind::Except)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowLockSuffix {
    Nowait,
    SkipLocked,
}

fn toggle_row_lock_suffix_at(
    sql: &str,
    cursor: usize,
    suffix: RowLockSuffix,
) -> Result<StatementEdit, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let not_toggleable = match suffix {
        RowLockSuffix::Nowait => StatementOpError::NotNowaitToggleable,
        RowLockSuffix::SkipLocked => StatementOpError::NotSkipLockedToggleable,
    };
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    if stmt.text.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    if stmt.is_effectively_empty() {
        return Err(StatementOpError::NoStatement);
    }

    let top_tokens = scan_depth_zero_tokens(&stmt.text);
    let first_word = top_tokens.first().and_then(|t| t.word.as_deref());
    let is_supported_query = match first_word {
        Some("SELECT" | "TABLE") => true,
        Some("WITH") => !with_modifies_data(&stmt.text),
        _ => false,
    };
    if !is_supported_query {
        return Err(not_toggleable);
    }

    let Some(for_idx) = top_tokens
        .iter()
        .position(|t| t.word.as_deref() == Some("FOR"))
    else {
        return Err(not_toggleable);
    };

    let tail_words: Vec<Option<&str>> = top_tokens[for_idx..]
        .iter()
        .map(|t| t.word.as_deref())
        .collect();
    let lock_len = if tail_words.starts_with(&[Some("FOR"), Some("UPDATE")])
        || tail_words.starts_with(&[Some("FOR"), Some("SHARE")])
    {
        1
    } else if tail_words.starts_with(&[Some("FOR"), Some("KEY"), Some("SHARE")]) {
        2
    } else if tail_words.starts_with(&[Some("FOR"), Some("NO"), Some("KEY"), Some("UPDATE")]) {
        3
    } else {
        return Err(StatementOpError::ComplexLockClause);
    };

    let after_lock = &tail_words[1 + lock_len..];
    let prev_tok = &top_tokens[for_idx + lock_len];
    match (suffix, after_lock) {
        (RowLockSuffix::Nowait, []) => {
            let insert_at = stmt.start + prev_tok.end;
            let addition = " NOWAIT";
            ensure_post_edit_within_limit(sql.len(), 0, addition.len())?;
            Ok(close_comment(
                sql,
                StatementEdit {
                    range: insert_at..insert_at,
                    replacement: addition.to_owned(),
                    cursor: insert_at + addition.len(),
                    changed: true,
                },
            ))
        }
        (RowLockSuffix::Nowait, [Some("NOWAIT")]) => {
            let nowait_tok = &top_tokens[for_idx + 1 + lock_len];
            let gap = &stmt.text[prev_tok.end..nowait_tok.start];
            if !gap.bytes().all(|b| b.is_ascii_whitespace()) {
                return Err(StatementOpError::ComplexLockClause);
            }
            let cut_start = stmt.start + prev_tok.end;
            let cut_end = stmt.start + nowait_tok.end;
            Ok(close_comment(
                sql,
                StatementEdit {
                    range: cut_start..cut_end,
                    replacement: String::new(),
                    cursor: cut_start,
                    changed: true,
                },
            ))
        }
        (RowLockSuffix::SkipLocked, []) => {
            let insert_at = stmt.start + prev_tok.end;
            let addition = " SKIP LOCKED";
            ensure_post_edit_within_limit(sql.len(), 0, addition.len())?;
            Ok(close_comment(
                sql,
                StatementEdit {
                    range: insert_at..insert_at,
                    replacement: addition.to_owned(),
                    cursor: insert_at + addition.len(),
                    changed: true,
                },
            ))
        }
        (RowLockSuffix::SkipLocked, [Some("SKIP"), Some("LOCKED")]) => {
            let skip_tok = &top_tokens[for_idx + 1 + lock_len];
            let locked_tok = &top_tokens[for_idx + 2 + lock_len];
            let gap1 = &stmt.text[prev_tok.end..skip_tok.start];
            let gap2 = &stmt.text[skip_tok.end..locked_tok.start];
            if !gap1.bytes().all(|b| b.is_ascii_whitespace())
                || !gap2.bytes().all(|b| b.is_ascii_whitespace())
            {
                return Err(StatementOpError::ComplexLockClause);
            }
            let cut_start = stmt.start + prev_tok.end;
            let cut_end = stmt.start + locked_tok.end;
            Ok(close_comment(
                sql,
                StatementEdit {
                    range: cut_start..cut_end,
                    replacement: String::new(),
                    cursor: cut_start,
                    changed: true,
                },
            ))
        }
        _ => Err(StatementOpError::ComplexLockClause),
    }
}

/// Toggles `NOWAIT` on a simple trailing `FOR UPDATE`, `FOR NO KEY UPDATE`, `FOR SHARE`, or
/// `FOR KEY SHARE` clause in the active `SELECT`, `TABLE`, or read-only `WITH` statement.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotNowaitToggleable`], or [`StatementOpError::ComplexLockClause`].
pub fn toggle_statement_nowait_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_row_lock_suffix_at(sql, cursor, RowLockSuffix::Nowait)
}

/// Toggles `SKIP LOCKED` on a simple trailing `FOR UPDATE`, `FOR NO KEY UPDATE`, `FOR SHARE`, or
/// `FOR KEY SHARE` clause in the active `SELECT`, `TABLE`, or read-only `WITH` statement.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotSkipLockedToggleable`], or [`StatementOpError::ComplexLockClause`].
pub fn toggle_statement_skip_locked_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    toggle_row_lock_suffix_at(sql, cursor, RowLockSuffix::SkipLocked)
}

#[cfg(test)]
mod tests;

/// The statement under `cursor`, bounded and non-empty.
fn ddl_statement_at(sql: &str, cursor: usize) -> Result<Statement, StatementOpError> {
    if sql.len() > MAX_STATEMENT_OP_BYTES {
        return Err(StatementOpError::TooLarge);
    }
    let stmt = statement_at(sql, cursor).ok_or(StatementOpError::NoStatement)?;
    if stmt.is_effectively_empty() {
        return Err(StatementOpError::NoStatement);
    }
    Ok(stmt)
}

/// Replaces `stmt` with `replacement`, leaving the caret at `offset` inside it.
fn ddl_edit(
    sql: &str,
    stmt: &Statement,
    replacement: String,
    offset: usize,
) -> Result<StatementEdit, StatementOpError> {
    ensure_post_edit_within_limit(sql.len(), stmt.end - stmt.start, replacement.len())?;
    Ok(StatementEdit {
        range: stmt.start..stmt.end,
        replacement,
        cursor: stmt.start + offset,
        changed: true,
    })
}

fn word_at(toks: &[DepthZeroToken], index: usize) -> Option<&str> {
    toks.get(index).and_then(|tok| tok.word.as_deref())
}

fn is_whitespace_gap(slice: &str, from: usize, to: usize) -> bool {
    slice[from..to]
        .bytes()
        .all(|byte| byte.is_ascii_whitespace())
}

/// Removes `run` when it directly follows `toks[anchor]`, otherwise inserts it
/// there. Returns the edited slice, the caret offset in it, and whether the run
/// was added.
fn toggle_keyword_run_after(
    slice: &str,
    toks: &[DepthZeroToken],
    anchor: usize,
    run: &[&str],
    complex: StatementOpError,
) -> Result<(String, usize, bool), StatementOpError> {
    let at = toks[anchor].end;
    let present = run
        .iter()
        .enumerate()
        .all(|(offset, word)| word_at(toks, anchor + 1 + offset) == Some(*word));
    let mut edited = slice.to_owned();
    if present {
        let span = &toks[anchor..=anchor + run.len()];
        if !span
            .windows(2)
            .all(|pair| is_whitespace_gap(slice, pair[0].end, pair[1].start))
        {
            return Err(complex);
        }
        edited.replace_range(at..toks[anchor + run.len()].end, "");
        Ok((edited, at, false))
    } else {
        let inserted = format!(" {}", run.join(" "));
        edited.insert_str(at, &inserted);
        Ok((edited, at + inserted.len(), true))
    }
}

/// A statement form that takes `CONCURRENTLY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrentlyTarget {
    CreateIndex,
    DropIndex,
    Reindex,
    RefreshMaterializedView,
}

/// The form of `statement` and the token `CONCURRENTLY` follows.
fn concurrently_head(toks: &[DepthZeroToken]) -> Option<(ConcurrentlyTarget, usize)> {
    use ConcurrentlyTarget::{CreateIndex, DropIndex, RefreshMaterializedView, Reindex};
    match (word_at(toks, 0), word_at(toks, 1), word_at(toks, 2)) {
        (Some("CREATE"), Some("INDEX"), _) => Some((CreateIndex, 1)),
        (Some("CREATE"), Some("UNIQUE"), Some("INDEX")) => Some((CreateIndex, 2)),
        (Some("DROP"), Some("INDEX"), _) => Some((DropIndex, 1)),
        (Some("REINDEX"), Some("INDEX" | "TABLE" | "SCHEMA" | "DATABASE"), _) => Some((Reindex, 1)),
        (Some("REFRESH"), Some("MATERIALIZED"), Some("VIEW")) => Some((RefreshMaterializedView, 2)),
        _ => None,
    }
}

/// Which `CONCURRENTLY` form a single statement is, if it is one.
#[must_use]
pub fn concurrently_target(statement: &str) -> Option<ConcurrentlyTarget> {
    concurrently_head(&scan_depth_zero_tokens(statement)).map(|(target, _)| target)
}

/// Toggles `CONCURRENTLY` on the active `CREATE INDEX`, `DROP INDEX`,
/// `REFRESH MATERIALIZED VIEW`, or `REINDEX` statement.
///
/// This is a text edit: it knows nothing about the session transaction state
/// (the index forms fail inside a transaction block), partitioned tables, or the
/// unique index a concurrent refresh needs.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotConcurrentlyToggleable`], or
/// [`StatementOpError::ComplexConcurrentlyClause`].
pub fn toggle_statement_concurrently_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    let stmt = ddl_statement_at(sql, cursor)?;
    let slice = &sql[stmt.start..stmt.end];
    let toks = scan_depth_zero_tokens(slice);
    let complex = StatementOpError::ComplexConcurrentlyClause;
    let word = |index| word_at(&toks, index);
    let Some((_, anchor)) = concurrently_head(&toks) else {
        let option_list = word(0) == Some("REINDEX")
            && toks
                .get(1)
                .is_some_and(|tok| &slice[tok.start..tok.end] == "(");
        return Err(if option_list {
            complex
        } else {
            StatementOpError::NotConcurrentlyToggleable
        });
    };
    // A second `CONCURRENTLY` elsewhere means the shape is not one of the above.
    if (0..toks.len()).any(|index| index != anchor + 1 && word(index) == Some("CONCURRENTLY")) {
        return Err(complex);
    }
    if word(anchor + 1) != Some("CONCURRENTLY") {
        let several_or_cascade = word(0) == Some("DROP")
            && toks.iter().any(|tok| {
                &slice[tok.start..tok.end] == "," || tok.word.as_deref() == Some("CASCADE")
            });
        let without_data = word(0) == Some("REFRESH")
            && toks
                .iter()
                .rev()
                .take(3)
                .map(|tok| tok.word.as_deref())
                .eq([Some("DATA"), Some("NO"), Some("WITH")]);
        if several_or_cascade || without_data {
            return Err(complex);
        }
    }
    let (edited, offset, _) =
        toggle_keyword_run_after(slice, &toks, anchor, &["CONCURRENTLY"], complex)?;
    ddl_edit(sql, &stmt, edited, offset)
}

/// The token after the table name in `ALTER TABLE [IF EXISTS] [ONLY] name [*]`.
fn alter_table_action_at(slice: &str, toks: &[DepthZeroToken]) -> usize {
    let is = |index: usize, text: &str| {
        toks.get(index)
            .is_some_and(|tok| &slice[tok.start..tok.end] == text)
    };
    let mut index = 2;
    if word_at(toks, index) == Some("IF") && word_at(toks, index + 1) == Some("EXISTS") {
        index += 2;
    }
    if word_at(toks, index) == Some("ONLY") {
        index += 1;
    }
    if is(index, "(") {
        // `ONLY (name)`: the name sits inside the parentheses.
        index += 2;
    } else {
        index += 1;
        while is(index, ".") {
            index += 2;
        }
    }
    if is(index, "*") {
        index += 1;
    }
    index
}

/// Toggles a trailing `NOT VALID` on the active `ALTER TABLE ... ADD CHECK` or
/// `ADD FOREIGN KEY` statement.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotNotValidToggleable`], or
/// [`StatementOpError::ComplexNotValidClause`].
pub fn toggle_statement_not_valid_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    let stmt = ddl_statement_at(sql, cursor)?;
    let slice = &sql[stmt.start..stmt.end];
    let toks = scan_depth_zero_tokens(slice);
    let word = |index| word_at(&toks, index);
    let constraint_kind = |index| matches!(word(index), Some("CHECK" | "FOREIGN"));
    // `ADD` must start the action: further on it can be a constraint's name.
    let action = alter_table_action_at(slice, &toks);
    let adds_constraint = word(action) == Some("ADD")
        && (constraint_kind(action + 1)
            || (word(action + 1) == Some("CONSTRAINT") && constraint_kind(action + 3)));
    if word(0) != Some("ALTER") || word(1) != Some("TABLE") || !adds_constraint {
        return Err(StatementOpError::NotNotValidToggleable);
    }
    let complex = StatementOpError::ComplexNotValidClause;
    let not_valid = |index| word(index) == Some("NOT") && word(index + 1) == Some("VALID");
    let tail = toks.len().saturating_sub(2);
    if toks.iter().any(|tok| &slice[tok.start..tok.end] == ",") || (0..tail).any(not_valid) {
        return Err(complex);
    }
    let mut edited = slice.to_owned();
    let offset = if not_valid(tail) {
        // A comment on either side of `NOT` would be deleted with the clause,
        // or would swallow what follows it.
        let from = toks[tail - 1].end;
        if !is_whitespace_gap(slice, from, toks[tail].start)
            || !is_whitespace_gap(slice, toks[tail].end, toks[tail + 1].start)
        {
            return Err(complex);
        }
        edited.replace_range(from..toks[tail + 1].end, "");
        from
    } else {
        let at = toks[toks.len() - 1].end;
        edited.insert_str(at, " NOT VALID");
        // An unterminated literal or parenthesis would absorb the clause.
        let after = scan_depth_zero_tokens(&edited);
        let landed = after.len() == toks.len() + 2
            && word_at(&after, toks.len()) == Some("NOT")
            && word_at(&after, toks.len() + 1) == Some("VALID");
        if !landed {
            return Err(StatementOpError::NotNotValidToggleable);
        }
        at + " NOT VALID".len()
    };
    ddl_edit(sql, &stmt, edited, offset)
}

/// Toggles `IF EXISTS` on the active `DROP` statement.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotIfExistsToggleable`], or
/// [`StatementOpError::ComplexIfExistsClause`].
pub fn toggle_statement_if_exists_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    let stmt = ddl_statement_at(sql, cursor)?;
    let slice = &sql[stmt.start..stmt.end];
    let toks = scan_depth_zero_tokens(slice);
    let word = |index| word_at(&toks, index);
    if word(0) != Some("DROP") {
        return Err(StatementOpError::NotIfExistsToggleable);
    }
    let anchor = match (word(1), word(2)) {
        (Some("MATERIALIZED"), Some("VIEW")) | (Some("FOREIGN"), Some("TABLE")) => 2,
        (Some("INDEX"), Some("CONCURRENTLY")) => 2,
        (Some("USER"), Some("MAPPING")) => return Err(StatementOpError::NotIfExistsToggleable),
        (
            Some(
                "TABLE" | "VIEW" | "INDEX" | "SEQUENCE" | "SCHEMA" | "FUNCTION" | "PROCEDURE"
                | "ROUTINE" | "AGGREGATE" | "TYPE" | "DOMAIN" | "EXTENSION" | "TRIGGER" | "POLICY"
                | "RULE" | "ROLE" | "USER" | "COLLATION" | "STATISTICS" | "PUBLICATION"
                | "DATABASE",
            ),
            _,
        ) => 1,
        _ => return Err(StatementOpError::NotIfExistsToggleable),
    };
    let (edited, offset, _) = toggle_keyword_run_after(
        slice,
        &toks,
        anchor,
        &["IF", "EXISTS"],
        StatementOpError::ComplexIfExistsClause,
    )?;
    ddl_edit(sql, &stmt, edited, offset)
}

/// Toggles `IF NOT EXISTS` on the active `CREATE` statement.
///
/// # Errors
///
/// Returns [`StatementOpError::TooLarge`], [`StatementOpError::NoStatement`],
/// [`StatementOpError::NotIfNotExistsToggleable`], or
/// [`StatementOpError::ComplexIfNotExistsClause`].
pub fn toggle_statement_if_not_exists_at(
    sql: &str,
    cursor: usize,
) -> Result<StatementEdit, StatementOpError> {
    let stmt = ddl_statement_at(sql, cursor)?;
    let slice = &sql[stmt.start..stmt.end];
    let toks = scan_depth_zero_tokens(slice);
    let word = |index| word_at(&toks, index);
    let refused = StatementOpError::NotIfNotExistsToggleable;
    if word(0) != Some("CREATE") {
        return Err(refused);
    }
    let complex = StatementOpError::ComplexIfNotExistsClause;
    let mut modifiers = 0;
    while modifiers < 2
        && matches!(
            word(1 + modifiers),
            Some("GLOBAL" | "LOCAL" | "TEMP" | "TEMPORARY" | "UNLOGGED")
        )
    {
        modifiers += 1;
    }
    let sequence_modifiers = modifiers == 0
        || (modifiers == 1 && matches!(word(1), Some("TEMP" | "TEMPORARY" | "UNLOGGED")));
    let index_at = if word(1) == Some("UNIQUE") { 2 } else { 1 };
    let anchor = if word(index_at) == Some("INDEX") {
        let anchor = if word(index_at + 1) == Some("CONCURRENTLY") {
            index_at + 1
        } else {
            index_at
        };
        // PostgreSQL requires a name after `IF NOT EXISTS`.
        if word(anchor + 1) == Some("ON") {
            return Err(complex);
        }
        anchor
    } else if word(1 + modifiers) == Some("TABLE")
        || (sequence_modifiers && word(1 + modifiers) == Some("SEQUENCE"))
    {
        1 + modifiers
    } else {
        match (word(1), word(2)) {
            (Some("FOREIGN"), Some("TABLE")) | (Some("MATERIALIZED"), Some("VIEW")) => 2,
            (Some("SCHEMA" | "EXTENSION"), _) => 1,
            _ => return Err(refused),
        }
    };
    let (edited, offset, _) =
        toggle_keyword_run_after(slice, &toks, anchor, &["IF", "NOT", "EXISTS"], complex)?;
    ddl_edit(sql, &stmt, edited, offset)
}
