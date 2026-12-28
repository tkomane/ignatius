//! Pure, bounded structured filtering over retained [`ResultSet`] rows.
//!
//! Nothing here executes SQL, touches disk, or allocates unboundedly. Plain
//! substring searches (`alice`, `12:30:00`, `https://...`) keep working
//! identically while column predicates (`status:=failed`, `amount:>100`,
//! `deleted_at:null`, `name:"foo bar"`) and exclusions (`!debug`) narrow
//! retained rows in memory.

use crate::query::copy_sql::MAX_COPY_SQL_BYTES;
use crate::query::identifiers::quote_identifier;
use crate::query::identifiers::quote_literal;
use crate::query::result::ResultSet;
use crate::query::value::{Cell, sanitize_for_display};
use std::collections::HashSet;

/// Maximum number of whitespace-separated terms evaluated per filter expression.
pub const MAX_FILTER_TERMS: usize = 16;

/// Maximum UTF-8 byte length admitted for a filter expression.
pub const MAX_FILTER_LEN: usize = 1024;

/// Maximum distinct result columns expanded for an unqualified search/exclusion
/// term when compiling an active Results filter into PostgreSQL `WHERE` SQL.
pub const MAX_SQL_FILTER_ANY_COLUMNS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumericCmp {
    Gt,
    Ge,
    Lt,
    Le,
}

impl NumericCmp {
    const fn matches(self, cell_value: f64, target: f64) -> bool {
        match self {
            Self::Gt => cell_value > target,
            Self::Ge => cell_value >= target,
            Self::Lt => cell_value < target,
            Self::Le => cell_value <= target,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum ColumnFilterOp {
    Contains(String),
    Equals(String),
    NotEquals(String),
    StartsWith(String),
    EndsWith(String),
    IsNull,
    IsNotNull,
    IsEmpty,
    IsNotEmpty,
    Numeric { cmp: NumericCmp, value: f64 },
    NumericRange { min: f64, max: f64 },
}

fn contains_case_insensitive(haystack: &str, lower_needle: &str) -> bool {
    if lower_needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && lower_needle.is_ascii() {
        let h = haystack.as_bytes();
        let n = lower_needle.as_bytes();
        return h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(lower_needle)
}

fn equals_case_insensitive(value: &str, lower_needle: &str) -> bool {
    if value.is_ascii() && lower_needle.is_ascii() {
        return value.eq_ignore_ascii_case(lower_needle);
    }
    value.to_lowercase() == lower_needle
}

fn starts_with_case_insensitive(value: &str, lower_prefix: &str) -> bool {
    if value.is_ascii() && lower_prefix.is_ascii() {
        return value
            .as_bytes()
            .get(..lower_prefix.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(lower_prefix.as_bytes()));
    }
    value.to_lowercase().starts_with(lower_prefix)
}

fn ends_with_case_insensitive(value: &str, lower_suffix: &str) -> bool {
    if value.is_ascii() && lower_suffix.is_ascii() {
        let v = value.as_bytes();
        let s = lower_suffix.as_bytes();
        return v
            .len()
            .checked_sub(s.len())
            .is_some_and(|start| v[start..].eq_ignore_ascii_case(s));
    }
    value.to_lowercase().ends_with(lower_suffix)
}

impl ColumnFilterOp {
    fn matches_cell(&self, cell: &Cell) -> bool {
        match self {
            Self::Contains(needle) => contains_case_insensitive(&cell.display(), needle),
            Self::Equals(needle) => match cell {
                Cell::Text(raw) => equals_case_insensitive(raw, needle),
                Cell::Null => false,
            },
            Self::NotEquals(needle) => match cell {
                Cell::Text(raw) => !equals_case_insensitive(raw, needle),
                Cell::Null => true,
            },
            Self::StartsWith(prefix) => match cell {
                Cell::Text(raw) => starts_with_case_insensitive(raw, prefix),
                Cell::Null => false,
            },
            Self::EndsWith(suffix) => match cell {
                Cell::Text(raw) => ends_with_case_insensitive(raw, suffix),
                Cell::Null => false,
            },
            Self::IsNull => matches!(cell, Cell::Null),
            Self::IsNotNull => !matches!(cell, Cell::Null),
            Self::IsEmpty => matches!(cell, Cell::Text(raw) if raw.is_empty()),
            Self::IsNotEmpty => matches!(cell, Cell::Text(raw) if !raw.is_empty()),
            Self::Numeric { cmp, value } => match cell {
                Cell::Text(raw) => raw
                    .trim()
                    .parse::<f64>()
                    .is_ok_and(|parsed| parsed.is_finite() && cmp.matches(parsed, *value)),
                Cell::Null => false,
            },
            Self::NumericRange { min, max } => match cell {
                Cell::Text(raw) => raw
                    .trim()
                    .parse::<f64>()
                    .is_ok_and(|parsed| parsed.is_finite() && (*min..=*max).contains(&parsed)),
                Cell::Null => false,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum FilterTerm {
    AnyContains(String),
    AnyExcludes(String),
    Column {
        columns: Vec<usize>,
        op: ColumnFilterOp,
    },
    Unsatisfied,
}

/// Parsed structured filter compiled against a specific [`ResultSet`] header.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedResultFilter {
    terms: Vec<FilterTerm>,
    /// Column names explicitly referenced with structured operators that do not
    /// exist in the active [`ResultSet`].
    pub unknown_columns: Vec<String>,
    /// Whether the input exceeded [`MAX_FILTER_TERMS`] or [`MAX_FILTER_LEN`].
    pub truncated: bool,
}

impl ParsedResultFilter {
    /// Parses `raw` against `columns` (matching column names case-insensitively).
    #[must_use]
    pub fn parse(raw: &str, columns: &[String]) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self {
                terms: Vec::new(),
                unknown_columns: Vec::new(),
                truncated: false,
            };
        }

        let mut truncated = false;
        let bounded = if trimmed.len() > MAX_FILTER_LEN {
            truncated = true;
            let mut end = MAX_FILTER_LEN;
            while end > 0 && !trimmed.is_char_boundary(end) {
                end -= 1;
            }
            &trimmed[..end]
        } else {
            trimmed
        };

        let tokens = tokenize_filter(bounded);
        let mut terms = Vec::new();
        let mut unknown_columns = Vec::new();

        for token in tokens {
            if terms.len() >= MAX_FILTER_TERMS {
                truncated = true;
                break;
            }
            if token.raw.is_empty() {
                continue;
            }
            if token.fully_quoted {
                terms.push(FilterTerm::AnyContains(token.unquoted.to_lowercase()));
                continue;
            }
            if let Some(negated) = token.raw.strip_prefix('!')
                && !negated.is_empty()
            {
                terms.push(FilterTerm::AnyExcludes(
                    unquote_value(negated).to_lowercase(),
                ));
                continue;
            }

            if let Some((col_name, rhs, col_was_quoted)) = split_column_token(&token.raw) {
                let matching_cols: Vec<usize> = columns
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| name.eq_ignore_ascii_case(&col_name))
                    .map(|(index, _)| index)
                    .collect();

                if !matching_cols.is_empty() {
                    let op = parse_column_op(rhs);
                    terms.push(FilterTerm::Column {
                        columns: matching_cols,
                        op,
                    });
                    continue;
                }

                if col_was_quoted || has_explicit_column_operator(rhs) {
                    if !unknown_columns.iter().any(|known| known == &col_name) {
                        unknown_columns.push(col_name);
                    }
                    terms.push(FilterTerm::Unsatisfied);
                    continue;
                }
            }

            terms.push(FilterTerm::AnyContains(token.unquoted.to_lowercase()));
        }

        Self {
            terms,
            unknown_columns,
            truncated,
        }
    }

    /// Returns whether `row` satisfies every parsed term.
    #[must_use]
    pub fn matches_row(&self, row: &[Cell]) -> bool {
        if self.terms.is_empty() {
            return true;
        }
        self.terms.iter().all(|term| match term {
            FilterTerm::AnyContains(needle) => row
                .iter()
                .any(|cell| contains_case_insensitive(&cell.display(), needle)),
            FilterTerm::AnyExcludes(needle) => !row
                .iter()
                .any(|cell| contains_case_insensitive(&cell.display(), needle)),
            FilterTerm::Column { columns, op } => columns
                .iter()
                .any(|&index| row.get(index).is_some_and(|cell| op.matches_cell(cell))),
            FilterTerm::Unsatisfied => false,
        })
    }
}

/// Returns retained row indices of `set` matching `filter`.
#[must_use]
pub fn filter_rows(set: &ResultSet, filter: &str) -> Vec<usize> {
    if !set.is_available() {
        return Vec::new();
    }
    if filter.trim().is_empty() {
        return (0..set.rows.len()).collect();
    }
    let parsed = ParsedResultFilter::parse(filter, &set.columns);
    set.rows
        .iter()
        .enumerate()
        .filter(|(_, row)| parsed.matches_row(row))
        .map(|(index, _)| index)
        .collect()
}

/// Builds a structured filter expression matching the selected cell (`col:=val`
/// or `col:null`).
#[must_use]
pub fn build_cell_filter_expression(column: &str, cell: &Cell) -> String {
    let col_part = format_filter_atom(column, true);
    match cell {
        Cell::Null => format!("{col_part}:null"),
        Cell::Text(raw) => {
            let val_part = format_filter_atom(raw, false);
            format!("{col_part}:={val_part}")
        }
    }
}

/// Builds a structured exclusion expression for the selected cell (`col:!=val`
/// or `col:!null`).
#[must_use]
pub fn build_cell_exclude_expression(column: &str, cell: &Cell) -> String {
    let col_part = format_filter_atom(column, true);
    match cell {
        Cell::Null => format!("{col_part}:!null"),
        Cell::Text(raw) => {
            let val_part = format_filter_atom(raw, false);
            format!("{col_part}:!={val_part}")
        }
    }
}

/// Builds a `col:null` or `col:!null` filter expression for a column.
#[must_use]
pub fn build_column_null_expression(column: &str, is_null: bool) -> String {
    let col_part = format_filter_atom(column, true);
    if is_null {
        format!("{col_part}:null")
    } else {
        format!("{col_part}:!null")
    }
}

/// Appends `term` to `existing` idempotently within [`MAX_FILTER_TERMS`] and
/// [`MAX_FILTER_LEN`].
pub fn append_filter_term(existing: &str, term: &str) -> Result<String, &'static str> {
    let trimmed_existing = existing.trim();
    let trimmed_term = term.trim();
    if trimmed_term.is_empty() {
        return Ok(trimmed_existing.to_owned());
    }
    if trimmed_existing.is_empty() {
        if trimmed_term.len() > MAX_FILTER_LEN {
            return Err("filter exceeds 1024-byte limit");
        }
        return Ok(trimmed_term.to_owned());
    }
    let existing_tokens = tokenize_filter(trimmed_existing);
    if existing_tokens.iter().any(|tok| tok.raw == trimmed_term) {
        return Ok(trimmed_existing.to_owned());
    }
    if existing_tokens.len() >= MAX_FILTER_TERMS {
        return Err("filter already has the maximum 16 terms");
    }
    let combined = format!("{trimmed_existing} {trimmed_term}");
    if combined.len() > MAX_FILTER_LEN {
        return Err("filter exceeds 1024-byte limit");
    }
    Ok(combined)
}

fn format_filter_atom(value: &str, is_column: bool) -> String {
    let needs_quotes = value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '"' || ch == '\\' || (is_column && ch == ':'))
        || value.starts_with('!');
    if !needs_quotes {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        if ch == '"' || ch == '\\' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

#[derive(Debug, Clone)]
struct Token {
    raw: String,
    unquoted: String,
    fully_quoted: bool,
}

fn tokenize_filter(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut raw = String::new();
    let mut unquoted = String::new();
    let mut in_quotes = false;
    let mut saw_quote = false;
    let mut saw_unquoted = false;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            raw.push(ch);
            unquoted.push(ch);
            escaped = false;
            continue;
        }
        if in_quotes && ch == '\\' {
            raw.push(ch);
            escaped = true;
            continue;
        }
        if ch == '"' {
            raw.push(ch);
            in_quotes = !in_quotes;
            saw_quote = true;
            continue;
        }
        if ch.is_whitespace() && !in_quotes {
            if !raw.is_empty() {
                tokens.push(Token {
                    raw: std::mem::take(&mut raw),
                    unquoted: std::mem::take(&mut unquoted),
                    fully_quoted: saw_quote && !saw_unquoted,
                });
                saw_quote = false;
                saw_unquoted = false;
            }
            continue;
        }
        if !in_quotes {
            saw_unquoted = true;
        }
        raw.push(ch);
        unquoted.push(ch);
    }
    if !raw.is_empty() {
        tokens.push(Token {
            raw,
            unquoted,
            fully_quoted: saw_quote && !saw_unquoted,
        });
    }
    tokens
}

fn split_column_token(raw: &str) -> Option<(String, &str, bool)> {
    if let Some(after_open) = raw.strip_prefix('"') {
        let mut col = String::new();
        let mut escaped = false;
        for (idx, ch) in after_open.char_indices() {
            if escaped {
                col.push(ch);
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == '"' {
                let rest = &after_open[idx + 1..];
                let rhs = rest.strip_prefix(':')?;
                if col.is_empty() {
                    return None;
                }
                return Some((col, rhs, true));
            }
            col.push(ch);
        }
        return None;
    }

    let (lhs, rhs) = raw.split_once(':')?;
    if lhs.is_empty() {
        return None;
    }
    Some((lhs.to_owned(), rhs, false))
}

fn parse_numeric_range(rhs: &str) -> Option<(f64, f64)> {
    let (left, right) = rhs.split_once("..")?;
    let min = left.trim().parse::<f64>().ok()?;
    let max = right.trim().parse::<f64>().ok()?;
    (min.is_finite() && max.is_finite() && min <= max).then_some((min, max))
}

fn has_explicit_column_operator(rhs: &str) -> bool {
    if rhs.starts_with('=')
        || rhs.starts_with("!=")
        || rhs.strip_prefix('^').is_some_and(|rest| !rest.is_empty())
        || rhs.strip_prefix('$').is_some_and(|rest| !rest.is_empty())
        || rhs.eq_ignore_ascii_case("null")
        || rhs.eq_ignore_ascii_case("is:null")
        || rhs.eq_ignore_ascii_case("!null")
        || rhs.eq_ignore_ascii_case("notnull")
        || rhs.eq_ignore_ascii_case("is:notnull")
        || rhs.eq_ignore_ascii_case("empty")
        || rhs.eq_ignore_ascii_case("is:empty")
        || rhs.eq_ignore_ascii_case("!empty")
        || rhs.eq_ignore_ascii_case("notempty")
        || rhs.eq_ignore_ascii_case("is:notempty")
        || parse_numeric_range(rhs).is_some()
    {
        return true;
    }
    for prefix in [">=", "<=", ">", "<"] {
        if let Some(rest) = rhs.strip_prefix(prefix)
            && rest.trim().parse::<f64>().is_ok_and(f64::is_finite)
        {
            return true;
        }
    }
    false
}

fn parse_column_op(rhs: &str) -> ColumnFilterOp {
    if rhs.eq_ignore_ascii_case("null") || rhs.eq_ignore_ascii_case("is:null") {
        return ColumnFilterOp::IsNull;
    }
    if rhs.eq_ignore_ascii_case("!null")
        || rhs.eq_ignore_ascii_case("notnull")
        || rhs.eq_ignore_ascii_case("is:notnull")
    {
        return ColumnFilterOp::IsNotNull;
    }
    if rhs.eq_ignore_ascii_case("empty") || rhs.eq_ignore_ascii_case("is:empty") {
        return ColumnFilterOp::IsEmpty;
    }
    if rhs.eq_ignore_ascii_case("!empty")
        || rhs.eq_ignore_ascii_case("notempty")
        || rhs.eq_ignore_ascii_case("is:notempty")
    {
        return ColumnFilterOp::IsNotEmpty;
    }
    if let Some(val) = rhs.strip_prefix("!=") {
        return ColumnFilterOp::NotEquals(unquote_value(val).to_lowercase());
    }
    if let Some(val) = rhs.strip_prefix('=') {
        return ColumnFilterOp::Equals(unquote_value(val).to_lowercase());
    }
    if let Some(prefix) = rhs.strip_prefix('^')
        && !prefix.is_empty()
    {
        return ColumnFilterOp::StartsWith(unquote_value(prefix).to_lowercase());
    }
    if let Some(suffix) = rhs.strip_prefix('$')
        && !suffix.is_empty()
    {
        return ColumnFilterOp::EndsWith(unquote_value(suffix).to_lowercase());
    }
    if let Some((min, max)) = parse_numeric_range(rhs) {
        return ColumnFilterOp::NumericRange { min, max };
    }
    for (prefix, cmp) in [
        (">=", NumericCmp::Ge),
        ("<=", NumericCmp::Le),
        (">", NumericCmp::Gt),
        ("<", NumericCmp::Lt),
    ] {
        if let Some(rest) = rhs.strip_prefix(prefix)
            && let Ok(value) = rest.trim().parse::<f64>()
            && value.is_finite()
        {
            return ColumnFilterOp::Numeric { cmp, value };
        }
    }
    ColumnFilterOp::Contains(unquote_value(rhs).to_lowercase())
}

fn unquote_value(raw: &str) -> String {
    let (trimmed, was_quoted) =
        if let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            (inner, true)
        } else if let Some(inner) = raw.strip_prefix('"') {
            (inner, true)
        } else {
            (raw, false)
        };
    if !was_quoted {
        return trimmed.to_owned();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut escaped = false;
    for ch in trimmed.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_sql_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '%' => out.push_str("\\%"),
            '_' => out.push_str("\\_"),
            other => out.push(other),
        }
    }
    out
}

/// `<column> ILIKE <pattern> ESCAPE <backslash>`, with both literals portable.
fn ilike(column: &str, pattern: &str) -> String {
    format!(
        "{column}::text ILIKE {} ESCAPE {}",
        quote_literal(pattern),
        quote_literal("\\")
    )
}

/// Both sides of a comparison that ignores case, as the filter on screen does. A
/// value without letters is compared as it is. `concat` gives the text that the
/// grid shows, where a cast to `text` does not: `t` for a boolean, an address
/// without `/128`, and the spaces at the end of a `char(n)`.
fn any_case(column: &str, value: &str) -> (String, String) {
    let literal = quote_literal(value);
    if !value.chars().any(|c| c.is_lowercase() || c.is_uppercase()) {
        return (column.to_owned(), literal);
    }
    (
        format!("lower(concat({column}))"),
        format!("lower({literal})"),
    )
}

fn format_sql_number(value: f64) -> String {
    let normalized = if value == 0.0 { 0.0 } else { value };
    normalized.to_string()
}

fn build_column_sql_predicate(quoted_col: &str, op: &ColumnFilterOp) -> String {
    match op {
        ColumnFilterOp::IsNull => format!("{quoted_col} IS NULL"),
        ColumnFilterOp::IsNotNull => format!("{quoted_col} IS NOT NULL"),
        ColumnFilterOp::IsEmpty => format!("{quoted_col}::text = ''"),
        ColumnFilterOp::IsNotEmpty => format!("{quoted_col}::text <> ''"),
        ColumnFilterOp::Equals(val) => {
            let (column, value) = any_case(quoted_col, val);
            format!("{column} = {value}")
        }
        ColumnFilterOp::NotEquals(val) => {
            let (column, value) = any_case(quoted_col, val);
            format!("{column} IS DISTINCT FROM {value}")
        }
        ColumnFilterOp::StartsWith(prefix) => {
            ilike(quoted_col, &format!("{}%", escape_sql_like_pattern(prefix)))
        }
        ColumnFilterOp::EndsWith(suffix) => {
            ilike(quoted_col, &format!("%{}", escape_sql_like_pattern(suffix)))
        }
        ColumnFilterOp::Contains(needle) => ilike(
            quoted_col,
            &format!("%{}%", escape_sql_like_pattern(needle)),
        ),
        ColumnFilterOp::Numeric { cmp, value } => {
            let symbol = match cmp {
                NumericCmp::Gt => ">",
                NumericCmp::Ge => ">=",
                NumericCmp::Lt => "<",
                NumericCmp::Le => "<=",
            };
            format!("{quoted_col} {symbol} {}", format_sql_number(*value))
        }
        ColumnFilterOp::NumericRange { min, max } => {
            format!(
                "{quoted_col} BETWEEN {} AND {}",
                format_sql_number(*min),
                format_sql_number(*max)
            )
        }
    }
}

fn parse_column_op_exact(rhs: &str) -> ColumnFilterOp {
    if rhs.eq_ignore_ascii_case("null") || rhs.eq_ignore_ascii_case("is:null") {
        return ColumnFilterOp::IsNull;
    }
    if rhs.eq_ignore_ascii_case("!null")
        || rhs.eq_ignore_ascii_case("notnull")
        || rhs.eq_ignore_ascii_case("is:notnull")
    {
        return ColumnFilterOp::IsNotNull;
    }
    if rhs.eq_ignore_ascii_case("empty") || rhs.eq_ignore_ascii_case("is:empty") {
        return ColumnFilterOp::IsEmpty;
    }
    if rhs.eq_ignore_ascii_case("!empty")
        || rhs.eq_ignore_ascii_case("notempty")
        || rhs.eq_ignore_ascii_case("is:notempty")
    {
        return ColumnFilterOp::IsNotEmpty;
    }
    if let Some(val) = rhs.strip_prefix("!=") {
        return ColumnFilterOp::NotEquals(unquote_value(val));
    }
    if let Some(val) = rhs.strip_prefix('=') {
        return ColumnFilterOp::Equals(unquote_value(val));
    }
    if let Some(prefix) = rhs.strip_prefix('^')
        && !prefix.is_empty()
    {
        return ColumnFilterOp::StartsWith(unquote_value(prefix));
    }
    if let Some(suffix) = rhs.strip_prefix('$')
        && !suffix.is_empty()
    {
        return ColumnFilterOp::EndsWith(unquote_value(suffix));
    }
    if let Some((min, max)) = parse_numeric_range(rhs) {
        return ColumnFilterOp::NumericRange { min, max };
    }
    for (prefix, cmp) in [
        (">=", NumericCmp::Ge),
        ("<=", NumericCmp::Le),
        (">", NumericCmp::Gt),
        ("<", NumericCmp::Lt),
    ] {
        if let Some(rest) = rhs.strip_prefix(prefix)
            && let Ok(value) = rest.trim().parse::<f64>()
            && value.is_finite()
        {
            return ColumnFilterOp::Numeric { cmp, value };
        }
    }
    ColumnFilterOp::Contains(unquote_value(rhs))
}

fn unique_quoted_columns(columns: &[&str]) -> Result<Vec<String>, String> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for &col in columns {
        if col.contains('\0') {
            return Err("column name contains a NUL byte".to_owned());
        }
        if col.is_empty() {
            return Err("column name must not be empty".to_owned());
        }
        if seen.insert(col) {
            out.push(quote_identifier(col));
        }
    }
    Ok(out)
}

/// Compiles a non-empty structured Results filter expression into a bounded,
/// query-ready PostgreSQL `WHERE ...` clause against `columns`.
///
/// Nothing here executes SQL or mutates state. Refuses empty filters, unknown
/// explicit column names, truncated filters (`> MAX_FILTER_TERMS` or
/// `> MAX_FILTER_LEN`), unqualified terms across more than
/// [`MAX_SQL_FILTER_ANY_COLUMNS`] unique columns, NUL bytes, and SQL exceeding
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_filter_where_clause(raw: &str, columns: &[String]) -> Result<String, String> {
    if raw.contains('\0') {
        return Err("filter expression contains a NUL byte".to_owned());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("no active filter expression is present".to_owned());
    }
    if columns.is_empty() {
        return Err("no result columns are available".to_owned());
    }
    if trimmed.len() > MAX_FILTER_LEN {
        return Err(format!(
            "active filter exceeds the {MAX_FILTER_LEN}-byte limit"
        ));
    }

    let tokens: Vec<Token> = tokenize_filter(trimmed)
        .into_iter()
        .filter(|tok| !tok.raw.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err("no active filter expression is present".to_owned());
    }
    if tokens.len() > MAX_FILTER_TERMS {
        return Err(format!(
            "active filter exceeds the {MAX_FILTER_TERMS}-term limit"
        ));
    }

    let all_col_refs: Vec<&str> = columns.iter().map(String::as_str).collect();
    let all_quoted_cols = unique_quoted_columns(&all_col_refs)?;

    let mut clauses: Vec<String> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.fully_quoted {
            if all_quoted_cols.len() > MAX_SQL_FILTER_ANY_COLUMNS {
                return Err(format!(
                    "unqualified filter SQL supports at most {MAX_SQL_FILTER_ANY_COLUMNS} columns"
                ));
            }
            let escaped = escape_sql_like_pattern(&token.unquoted);
            let parts: Vec<String> = all_quoted_cols
                .iter()
                .map(|qcol| ilike(qcol, &format!("%{escaped}%")))
                .collect();
            if parts.len() == 1 {
                clauses.push(parts.into_iter().next().unwrap_or_default());
            } else {
                clauses.push(format!("({})", parts.join(" OR ")));
            }
            continue;
        }

        if let Some(negated) = token.raw.strip_prefix('!')
            && !negated.is_empty()
        {
            if all_quoted_cols.len() > MAX_SQL_FILTER_ANY_COLUMNS {
                return Err(format!(
                    "unqualified filter SQL supports at most {MAX_SQL_FILTER_ANY_COLUMNS} columns"
                ));
            }
            let needle = unquote_value(negated);
            let escaped = escape_sql_like_pattern(&needle);
            let parts: Vec<String> = all_quoted_cols
                .iter()
                .map(|qcol| {
                    format!(
                        "COALESCE({qcol}::text, '') ILIKE {} ESCAPE {}",
                        quote_literal(&format!("%{escaped}%")),
                        quote_literal("\\")
                    )
                })
                .collect();
            clauses.push(format!("NOT ({})", parts.join(" OR ")));
            continue;
        }

        if let Some((col_name, rhs, col_was_quoted)) = split_column_token(&token.raw) {
            let matching_cols: Vec<&str> = columns
                .iter()
                .filter(|name| name.eq_ignore_ascii_case(&col_name))
                .map(String::as_str)
                .collect();

            if !matching_cols.is_empty() {
                let quoted_matches = unique_quoted_columns(&matching_cols)?;
                let op = parse_column_op_exact(rhs);
                let parts: Vec<String> = quoted_matches
                    .iter()
                    .map(|qcol| build_column_sql_predicate(qcol, &op))
                    .collect();
                if parts.len() == 1 {
                    clauses.push(parts.into_iter().next().unwrap_or_default());
                } else {
                    clauses.push(format!("({})", parts.join(" OR ")));
                }
                continue;
            }

            if col_was_quoted || has_explicit_column_operator(rhs) {
                return Err(format!(
                    "unknown filter column '{}'",
                    sanitize_for_display(&col_name)
                ));
            }
        }

        if all_quoted_cols.len() > MAX_SQL_FILTER_ANY_COLUMNS {
            return Err(format!(
                "unqualified filter SQL supports at most {MAX_SQL_FILTER_ANY_COLUMNS} columns"
            ));
        }
        let escaped = escape_sql_like_pattern(&token.unquoted);
        let parts: Vec<String> = all_quoted_cols
            .iter()
            .map(|qcol| ilike(qcol, &format!("%{escaped}%")))
            .collect();
        if parts.len() == 1 {
            clauses.push(parts.into_iter().next().unwrap_or_default());
        } else {
            clauses.push(format!("({})", parts.join(" OR ")));
        }
    }

    let sql = format!("WHERE {}", clauses.join(" AND "));
    if sql.len() > MAX_COPY_SQL_BYTES {
        return Err("generated WHERE clause exceeds the 1 MiB limit".to_owned());
    }
    Ok(sql)
}

#[cfg(test)]
mod tests;
