//! Pure query-ready SQL predicate and JSON row builders over retained result cells.
//!
//! Nothing here connects to a database, mutates an editor, or writes to a
//! clipboard. Values are escaped conservatively as PostgreSQL text literals or
//! serialized as compact JSON with explicit bounds and NUL-byte checks.

use crate::query::identifiers::quote_identifier;
use crate::query::identifiers::quote_literal;
use crate::query::number_order::NumberKey;
use crate::query::value::{Cell, NULL_MARKER, display_width, sanitize_for_display};
use std::collections::HashSet;

/// Maximum UTF-8 byte length permitted for generated SQL or JSON copy payloads.
pub const MAX_COPY_SQL_BYTES: usize = 1024 * 1024;

/// Default cap on distinct non-NULL values admitted into a generated `IN (...)` list.
pub const DEFAULT_IN_LIST_MAX_VALUES: usize = 200;

/// Maximum data rows admitted into a copied Markdown table.
pub const MAX_MARKDOWN_COPY_ROWS: usize = 200;

/// Maximum data rows or values admitted into multi-row table/column copy or CTE builders.
pub const MAX_TABLE_COPY_ROWS: usize = MAX_MARKDOWN_COPY_ROWS;

fn ensure_within_copy_limit(payload: &str, message: &'static str) -> Result<(), &'static str> {
    if payload.len() > MAX_COPY_SQL_BYTES {
        Err(message)
    } else {
        Ok(())
    }
}

/// Escapes a raw string into a portable PostgreSQL string literal.
///
/// Refuses NUL bytes (which PostgreSQL text queries cannot represent) and
/// payloads exceeding [`MAX_COPY_SQL_BYTES`].
fn escape_sql_literal(raw: &str) -> Result<String, &'static str> {
    if raw.contains('\0') {
        return Err("cell value contains a NUL byte");
    }
    if raw.len() > MAX_COPY_SQL_BYTES {
        return Err("cell value exceeds the 1 MiB limit");
    }
    let out = quote_literal(raw);
    if out.len() > MAX_COPY_SQL_BYTES {
        return Err("escaped SQL literal exceeds the 1 MiB limit");
    }
    Ok(out)
}

#[derive(Clone, Copy)]
enum CellComparisonOp {
    Equals,
    NotEquals,
    IsNotDistinctFrom,
    IsDistinctFrom,
    GreaterThanOrEqual,
    LessThanOrEqual,
    GreaterThan,
    LessThan,
}

fn build_cell_comparison_clause(
    column: &str,
    cell: &Cell,
    op: CellComparisonOp,
) -> Result<String, &'static str> {
    if !matches!(op, CellComparisonOp::Equals) && column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let quoted_col = quote_identifier(column);
    let sql = match cell {
        Cell::Null => {
            let pred = match op {
                CellComparisonOp::Equals => "IS NULL",
                CellComparisonOp::NotEquals => "IS NOT NULL",
                CellComparisonOp::IsNotDistinctFrom => "IS NOT DISTINCT FROM NULL",
                CellComparisonOp::IsDistinctFrom => "IS DISTINCT FROM NULL",
                CellComparisonOp::GreaterThanOrEqual => {
                    return Err("cannot build >= clause from a NULL cell");
                }
                CellComparisonOp::LessThanOrEqual => {
                    return Err("cannot build <= clause from a NULL cell");
                }
                CellComparisonOp::GreaterThan => {
                    return Err("cannot build > clause from a NULL cell");
                }
                CellComparisonOp::LessThan => {
                    return Err("cannot build < clause from a NULL cell");
                }
            };
            format!("WHERE {quoted_col} {pred}")
        }
        Cell::Text(raw) => {
            let literal = escape_sql_literal(raw)?;
            let sym = match op {
                CellComparisonOp::Equals => "=",
                CellComparisonOp::NotEquals => "<>",
                CellComparisonOp::IsNotDistinctFrom => "IS NOT DISTINCT FROM",
                CellComparisonOp::IsDistinctFrom => "IS DISTINCT FROM",
                CellComparisonOp::GreaterThanOrEqual => ">=",
                CellComparisonOp::LessThanOrEqual => "<=",
                CellComparisonOp::GreaterThan => ">",
                CellComparisonOp::LessThan => "<",
            };
            format!("WHERE {quoted_col} {sym} {literal}")
        }
    };
    let limit_err = match op {
        CellComparisonOp::Equals => "generated WHERE clause exceeds the 1 MiB limit",
        CellComparisonOp::NotEquals => "generated negated WHERE clause exceeds the 1 MiB limit",
        CellComparisonOp::IsNotDistinctFrom => {
            "generated IS NOT DISTINCT FROM clause exceeds the 1 MiB limit"
        }
        CellComparisonOp::IsDistinctFrom => {
            "generated IS DISTINCT FROM clause exceeds the 1 MiB limit"
        }
        CellComparisonOp::GreaterThanOrEqual => "generated >= clause exceeds the 1 MiB limit",
        CellComparisonOp::LessThanOrEqual => "generated <= clause exceeds the 1 MiB limit",
        CellComparisonOp::GreaterThan => "generated > clause exceeds the 1 MiB limit",
        CellComparisonOp::LessThan => "generated < clause exceeds the 1 MiB limit",
    };
    ensure_within_copy_limit(&sql, limit_err)?;
    Ok(sql)
}

/// Builds a query-ready `WHERE` clause for one retained result cell.
///
/// Emits `WHERE "col" = 'escaped'` for non-NULL values (including empty
/// strings as `''`) and `WHERE "col" IS NULL` for SQL NULL. Refuses NUL bytes
/// and payloads exceeding 1 MiB.
pub fn build_where_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::Equals)
}

/// Builds a query-ready negated `WHERE` clause for one retained result cell.
///
/// Emits `WHERE "col" <> 'escaped'` for non-NULL values (including empty
/// strings as `''`) and `WHERE "col" IS NOT NULL` for SQL NULL. Refuses empty
/// column names, NUL bytes, and payloads exceeding 1 MiB.
pub fn build_not_where_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::NotEquals)
}

/// Builds a query-ready NULL-safe `WHERE "col" IS NOT DISTINCT FROM ...`
/// predicate for one retained result cell (emitting `NULL` or an escaped literal).
pub fn build_cell_is_not_distinct_clause(
    column: &str,
    cell: &Cell,
) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::IsNotDistinctFrom)
}

/// Builds a query-ready NULL-safe `WHERE "col" IS DISTINCT FROM ...`
/// predicate for one retained result cell (emitting `NULL` or an escaped literal).
pub fn build_cell_is_distinct_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::IsDistinctFrom)
}

/// Builds a query-ready lower-bound `WHERE "col" >= 'escaped'` predicate for
/// one non-NULL retained result cell, refusing NULL cells, NUL bytes, and
/// payloads exceeding 1 MiB.
pub fn build_cell_gte_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::GreaterThanOrEqual)
}

/// Builds a query-ready upper-bound `WHERE "col" <= 'escaped'` predicate for
/// one non-NULL retained result cell, refusing NULL cells, NUL bytes, and
/// payloads exceeding 1 MiB.
pub fn build_cell_lte_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::LessThanOrEqual)
}

/// Builds a query-ready strict lower-bound `WHERE "col" > 'escaped'` predicate
/// for one non-NULL retained result cell, refusing NULL cells, NUL bytes, and
/// payloads exceeding 1 MiB.
pub fn build_cell_gt_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::GreaterThan)
}

/// Builds a query-ready strict upper-bound `WHERE "col" < 'escaped'` predicate
/// for one non-NULL retained result cell, refusing NULL cells, NUL bytes, and
/// payloads exceeding 1 MiB.
pub fn build_cell_lt_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_comparison_clause(column, cell, CellComparisonOp::LessThan)
}

/// Builds a query-ready case-insensitive `WHERE "col" ILIKE '%...%' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_ilike_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "ILIKE", false, true, true)
}

/// Builds a query-ready negated `WHERE "col" NOT ILIKE '%...%' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_not_ilike_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "NOT ILIKE", false, true, true)
}

/// Builds a query-ready case-sensitive `WHERE "col" LIKE '%...%' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_like_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "LIKE", true, true, true)
}

/// Builds a query-ready case-sensitive negated `WHERE "col" NOT LIKE '%...%' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_not_like_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "NOT LIKE", true, true, true)
}

/// Builds a query-ready case-sensitive prefix `WHERE "col" LIKE '...%' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_prefix_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "LIKE", true, false, true)
}

/// Builds a query-ready case-sensitive suffix `WHERE "col" LIKE '%...' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_suffix_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "LIKE", true, true, false)
}

/// Builds a query-ready case-insensitive prefix `WHERE "col" ILIKE '...%' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_iprefix_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "ILIKE", false, false, true)
}

/// Builds a query-ready case-insensitive suffix `WHERE "col" ILIKE '%...' ESCAPE '\'`
/// predicate for one non-NULL, non-empty retained result cell.
pub fn build_cell_isuffix_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    build_cell_pattern_predicate(column, cell, "ILIKE", false, true, false)
}

fn build_cell_pattern_predicate(
    column: &str,
    cell: &Cell,
    op: &str,
    case_sensitive: bool,
    leading_wildcard: bool,
    trailing_wildcard: bool,
) -> Result<String, &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let raw = match cell {
        Cell::Null => {
            return Err(if case_sensitive {
                "cannot build LIKE clause from a NULL cell"
            } else {
                "cannot build ILIKE clause from a NULL cell"
            });
        }
        Cell::Text(text) => {
            if text.is_empty() {
                return Err(if case_sensitive {
                    "cannot build LIKE clause from an empty cell"
                } else {
                    "cannot build ILIKE clause from an empty cell"
                });
            }
            if text.contains('\0') {
                return Err("cell value contains a NUL byte");
            }
            text
        }
    };
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '%' => escaped.push_str("\\%"),
            '_' => escaped.push_str("\\_"),
            other => escaped.push(other),
        }
    }
    let lead = if leading_wildcard { "%" } else { "" };
    let trail = if trailing_wildcard { "%" } else { "" };
    let sql = format!(
        "WHERE {} {op} {} ESCAPE {}",
        quote_identifier(column),
        quote_literal(&format!("{lead}{escaped}{trail}")),
        quote_literal("\\")
    );
    ensure_within_copy_limit(
        &sql,
        if case_sensitive {
            "generated LIKE WHERE clause exceeds the 1 MiB limit"
        } else {
            "generated ILIKE WHERE clause exceeds the 1 MiB limit"
        },
    )?;
    Ok(sql)
}

/// Builds a query-ready `"col" IN ('a', 'b', ...)` list over distinct non-NULL
/// values in encounter order, bounded by `max_values`.
///
/// Returns `(sql, count, truncated)`. Refuses cleanly when `max_values == 0`,
/// when 0 non-NULL values exist, when NUL bytes are present, or when the
/// resulting SQL exceeds 1 MiB.
fn collect_distinct_sql_literals(
    cells: &[&Cell],
    max_values: usize,
    limit_err: &'static str,
    empty_err: &'static str,
) -> Result<(Vec<String>, bool), &'static str> {
    if max_values == 0 {
        return Err(limit_err);
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut literals: Vec<String> = Vec::new();
    let mut truncated = false;

    for cell in cells {
        let Some(raw) = cell.raw() else {
            continue;
        };
        if raw.contains('\0') {
            return Err("cell value contains a NUL byte");
        }
        if seen.contains(raw) {
            continue;
        }
        if literals.len() >= max_values {
            truncated = true;
            continue;
        }
        seen.insert(raw);
        literals.push(escape_sql_literal(raw)?);
    }

    if literals.is_empty() {
        return Err(empty_err);
    }

    Ok((literals, truncated))
}

pub fn build_in_list(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let (literals, truncated) = collect_distinct_sql_literals(
        cells,
        max_values,
        "IN list limit must be at least 1",
        "no non-NULL values are available for an IN list",
    )?;
    let quoted_col = quote_identifier(column);
    let sql = format!("{quoted_col} IN ({})", literals.join(", "));
    ensure_within_copy_limit(&sql, "generated IN list exceeds the 1 MiB limit")?;
    Ok((sql, literals.len(), truncated))
}

/// Why a JSON copy refuses a result with two columns of one name.
const REPEATED_JSON_COLUMN: &str = "two columns have the same name and JSON would keep only the last one; rename one with AS in the query";

/// Why a YAML or TOML copy refuses a result with two columns of one name.
const REPEATED_KEY_COLUMN: &str = "two columns have the same name, which YAML and TOML do not allow; rename one with AS in the query";

fn ensure_unique_keys(columns: &[String]) -> Result<(), &'static str> {
    if crate::query::result::repeated_columns(columns).is_empty() {
        Ok(())
    } else {
        Err(REPEATED_KEY_COLUMN)
    }
}

fn ensure_json_columns(columns: &[String]) -> Result<(), &'static str> {
    if crate::query::result::repeated_columns(columns).is_empty() {
        Ok(())
    } else {
        Err(REPEATED_JSON_COLUMN)
    }
}

/// Builds a compact deterministic JSON object for one retained row.
///
/// Distinguishes SQL `NULL` (`null`) from an empty string (`""`) and refuses
/// repeated column names and payloads exceeding 1 MiB.
pub fn build_row_json(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    ensure_json_columns(columns)?;
    let mut map = serde_json::Map::new();
    for (index, column) in columns.iter().enumerate() {
        let value = match row.get(index) {
            Some(Cell::Text(text)) => {
                if text.len() > MAX_COPY_SQL_BYTES {
                    return Err("row JSON exceeds the 1 MiB limit");
                }
                serde_json::Value::String(text.clone())
            }
            Some(Cell::Null) | None => serde_json::Value::Null,
        };
        map.insert(column.clone(), value);
    }
    let json = serde_json::to_string(&serde_json::Value::Object(map))
        .map_err(|_| "failed to serialize row as JSON")?;
    if json.len() > MAX_COPY_SQL_BYTES {
        return Err("row JSON exceeds the 1 MiB limit");
    }
    Ok(json)
}

/// Builds a query-ready `INSERT INTO ... (...) VALUES (...);` statement for one retained row.
///
/// Uses `"table_name"` as a fallback placeholder target when `table` is `None`.
/// Distinguishes SQL `NULL` (`NULL`) from empty strings (`''`) and refuses NUL
/// bytes or payloads exceeding 1 MiB.
fn format_sql_target(table: Option<(Option<&str>, &str)>) -> Result<String, &'static str> {
    match table {
        Some((schema, relation)) => {
            if schema.is_some_and(|s| s.contains('\0')) || relation.contains('\0') {
                return Err("table name contains a NUL byte");
            }
            if relation.is_empty() {
                Ok(quote_identifier("table_name"))
            } else if let Some(schema) = schema.filter(|s| !s.is_empty()) {
                Ok(format!(
                    "{}.{}",
                    quote_identifier(schema),
                    quote_identifier(relation)
                ))
            } else {
                Ok(quote_identifier(relation))
            }
        }
        None => Ok(quote_identifier("table_name")),
    }
}

pub fn build_row_insert(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    row: &[Cell],
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for an INSERT statement");
    }
    let target = format_sql_target(table)?;

    let mut quoted_cols = Vec::with_capacity(columns.len());
    let mut values = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        quoted_cols.push(quote_identifier(column));
        let value = match row.get(index) {
            Some(Cell::Text(raw)) => escape_sql_literal(raw)?,
            Some(Cell::Null) | None => "NULL".to_owned(),
        };
        values.push(value);
    }

    let sql = format!(
        "INSERT INTO {target} ({}) VALUES ({});",
        quoted_cols.join(", "),
        values.join(", ")
    );
    ensure_within_copy_limit(&sql, "generated INSERT statement exceeds the 1 MiB limit")?;
    Ok(sql)
}

fn format_csv_field(raw: &str, quote_empty: bool) -> Result<String, &'static str> {
    if raw.contains('\0') {
        return Err("cell value contains a NUL byte");
    }
    if (quote_empty && raw.is_empty()) || raw.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(raw.len() + 2);
        out.push('"');
        for ch in raw.chars() {
            if ch == '"' {
                out.push_str("\"\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
        Ok(out)
    } else {
        Ok(raw.to_owned())
    }
}

/// Builds a two-line RFC 4180 CSV snippet (`header\nrow`) for one retained row.
///
/// Distinguishes SQL `NULL` (empty unquoted field) from an empty string (`""`)
/// and refuses NUL bytes or payloads exceeding 1 MiB.
pub fn build_row_csv(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for CSV export");
    }
    let mut header_fields = Vec::with_capacity(columns.len());
    let mut row_fields = Vec::with_capacity(columns.len());

    for (index, column) in columns.iter().enumerate() {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        header_fields.push(format_csv_field(column, true)?);
        let value = match row.get(index) {
            Some(Cell::Text(raw)) => format_csv_field(raw, true)?,
            Some(Cell::Null) | None => String::new(),
        };
        row_fields.push(value);
    }

    let csv = format!("{}\n{}", header_fields.join(","), row_fields.join(","));
    ensure_within_copy_limit(&csv, "row CSV exceeds the 1 MiB limit")?;
    Ok(csv)
}

fn format_markdown_cell(raw: &str) -> Result<String, &'static str> {
    if raw.contains('\0') {
        return Err("cell value contains a NUL byte");
    }
    let normalized = raw.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let clean = sanitize_for_display(&normalized);
    Ok(clean.replace('|', "\\|"))
}

/// Builds a GitHub Flavored Markdown table over retained rows capped at `max_rows`.
///
/// Normalizes line breaks to spaces, escapes pipe characters as `\|`, renders
/// SQL `NULL` using [`NULL_MARKER`], and returns `(markdown, included_rows, truncated)`.
pub fn build_markdown_table(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for Markdown export");
    }
    if max_rows == 0 {
        return Err("Markdown row limit must be at least 1");
    }
    if rows.is_empty() {
        return Err("no retained rows are available for Markdown export");
    }

    let mut header_cells = Vec::with_capacity(columns.len());
    let mut separator_cells = Vec::with_capacity(columns.len());
    for column in columns {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        header_cells.push(format_markdown_cell(column)?);
        separator_cells.push("---");
    }

    let mut lines = Vec::with_capacity(rows.len().min(max_rows) + 2);
    lines.push(format!("| {} |", header_cells.join(" | ")));
    lines.push(format!("| {} |", separator_cells.join(" | ")));

    let mut byte_count = lines[0].len() + 1 + lines[1].len();
    if byte_count > MAX_COPY_SQL_BYTES {
        return Err("Markdown table exceeds the 1 MiB limit");
    }

    let truncated = rows.len() > max_rows;
    let mut included = 0usize;
    for row in rows.iter().take(max_rows) {
        let mut rendered_cells = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let cell = match row.get(index) {
                Some(Cell::Text(raw)) => format_markdown_cell(raw)?,
                Some(Cell::Null) | None => NULL_MARKER.to_owned(),
            };
            rendered_cells.push(cell);
        }
        let line = format!("| {} |", rendered_cells.join(" | "));
        byte_count += 1 + line.len();
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("Markdown table exceeds the 1 MiB limit");
        }
        lines.push(line);
        included += 1;
    }

    Ok((lines.join("\n"), included, truncated))
}

fn validate_table_copy_inputs(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
    empty_cols_msg: &'static str,
    zero_limit_msg: &'static str,
    empty_rows_msg: &'static str,
) -> Result<(), &'static str> {
    if columns.is_empty() {
        return Err(empty_cols_msg);
    }
    if max_rows == 0 {
        return Err(zero_limit_msg);
    }
    if rows.is_empty() {
        return Err(empty_rows_msg);
    }
    for column in columns {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
    }
    Ok(())
}

/// Builds an RFC 4180 CSV document (`header\nrow1\n...`) over retained rows
/// capped at `max_rows`.
///
/// Distinguishes SQL `NULL` (empty unquoted field) from empty strings (`""`)
/// and refuses NUL bytes or payloads exceeding [`MAX_COPY_SQL_BYTES`].
pub fn build_table_csv(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for CSV export",
        "CSV row limit must be at least 1",
        "no retained rows are available for CSV export",
    )?;

    let mut header_fields = Vec::with_capacity(columns.len());
    for column in columns {
        header_fields.push(format_csv_field(column, true)?);
    }
    let header_line = header_fields.join(",");
    let mut byte_count = header_line.len();
    ensure_within_copy_limit(&header_line, "table CSV exceeds the 1 MiB limit")?;

    let mut lines = Vec::with_capacity(rows.len().min(max_rows) + 1);
    lines.push(header_line);

    let truncated = rows.len() > max_rows;
    let mut included = 0usize;
    for row in rows.iter().take(max_rows) {
        let mut fields = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let field = match row.get(index) {
                Some(Cell::Text(raw)) => format_csv_field(raw, true)?,
                Some(Cell::Null) | None => String::new(),
            };
            fields.push(field);
        }
        let line = fields.join(",");
        byte_count = byte_count.saturating_add(1 + line.len());
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("table CSV exceeds the 1 MiB limit");
        }
        lines.push(line);
        included += 1;
    }

    Ok((lines.join("\n"), included, truncated))
}

/// Builds a compact deterministic JSON array (`[{...}, ...]`) over retained rows
/// capped at `max_rows`.
///
/// Distinguishes SQL `NULL` (`null`) from empty strings (`""`) and refuses NUL
/// bytes or payloads exceeding [`MAX_COPY_SQL_BYTES`].
pub fn build_table_json(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for JSON export",
        "JSON row limit must be at least 1",
        "no retained rows are available for JSON export",
    )?;
    ensure_json_columns(columns)?;

    let truncated = rows.len() > max_rows;
    let mut items = Vec::with_capacity(rows.len().min(max_rows));
    let mut running_bytes = 2usize;

    for row in rows.iter().take(max_rows) {
        let mut map = serde_json::Map::new();
        for (index, column) in columns.iter().enumerate() {
            let value = match row.get(index) {
                Some(Cell::Text(text)) => {
                    if text.contains('\0') {
                        return Err("cell value contains a NUL byte");
                    }
                    running_bytes = running_bytes.saturating_add(column.len() + text.len() + 6);
                    if running_bytes > MAX_COPY_SQL_BYTES {
                        return Err("table JSON exceeds the 1 MiB limit");
                    }
                    serde_json::Value::String(text.clone())
                }
                Some(Cell::Null) | None => {
                    running_bytes = running_bytes.saturating_add(column.len() + 8);
                    serde_json::Value::Null
                }
            };
            map.insert(column.clone(), value);
        }
        items.push(serde_json::Value::Object(map));
    }

    let json = serde_json::to_string(&serde_json::Value::Array(items))
        .map_err(|_| "failed to serialize table as JSON")?;
    ensure_within_copy_limit(&json, "table JSON exceeds the 1 MiB limit")?;
    Ok((json, rows.len().min(max_rows), truncated))
}

/// Joins up to `max_values` non-NULL raw values from one column with `\n`.
///
/// Preserves encounter order (including duplicates/empty strings while skipping
/// SQL `NULL`), and refuses when `max_values == 0`, 0 non-NULL values exist, NUL
/// bytes appear, or output exceeds [`MAX_COPY_SQL_BYTES`].
pub fn build_column_values(
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if max_values == 0 {
        return Err("column copy limit must be at least 1");
    }

    let mut values: Vec<&str> = Vec::new();
    let mut truncated = false;
    let mut byte_count = 0usize;

    for cell in cells {
        let Some(raw) = cell.raw() else {
            continue;
        };
        if raw.contains('\0') {
            return Err("cell value contains a NUL byte");
        }
        if values.len() >= max_values {
            truncated = true;
            continue;
        }
        let added = if values.is_empty() {
            raw.len()
        } else {
            1 + raw.len()
        };
        byte_count = byte_count.saturating_add(added);
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("column values exceed the 1 MiB limit");
        }
        values.push(raw);
    }

    if values.is_empty() {
        return Err("no non-NULL values are available in this column");
    }

    Ok((values.join("\n"), values.len(), truncated))
}

/// Builds a standalone PostgreSQL `WITH sample (...) AS (VALUES ...) SELECT * FROM sample;`
/// CTE over retained rows capped at `max_rows`.
pub fn build_values_cte(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for a VALUES CTE",
        "VALUES CTE row limit must be at least 1",
        "no retained rows are available for a VALUES CTE",
    )?;

    let quoted_cols: Vec<String> = columns.iter().map(|col| quote_identifier(col)).collect();
    let header = format!(
        "WITH sample ({}) AS (\n    VALUES\n",
        quoted_cols.join(", ")
    );
    let footer = "\n)\nSELECT *\nFROM sample;";
    let mut byte_count = header.len() + footer.len();
    if byte_count > MAX_COPY_SQL_BYTES {
        return Err("generated VALUES CTE exceeds the 1 MiB limit");
    }

    let truncated = rows.len() > max_rows;
    let mut tuples = Vec::with_capacity(rows.len().min(max_rows));
    for row in rows.iter().take(max_rows) {
        let mut exprs = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let expr = match row.get(index) {
                Some(Cell::Text(raw)) => escape_sql_literal(raw)?,
                Some(Cell::Null) | None => "NULL".to_owned(),
            };
            exprs.push(expr);
        }
        let line = format!("        ({})", exprs.join(", "));
        let sep = if tuples.is_empty() { 0 } else { 2 };
        byte_count = byte_count.saturating_add(sep + line.len());
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("generated VALUES CTE exceeds the 1 MiB limit");
        }
        tuples.push(line);
    }

    let sql = format!("{header}{}{footer}", tuples.join(",\n"));
    ensure_within_copy_limit(&sql, "generated VALUES CTE exceeds the 1 MiB limit")?;
    Ok((sql, tuples.len(), truncated))
}

/// Quotes one result column identifier for safe SQL projection insertion.
pub fn build_quoted_column_name(column: &str) -> Result<String, &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let quoted = quote_identifier(column);
    ensure_within_copy_limit(&quoted, "quoted column name exceeds the 1 MiB limit")?;
    Ok(quoted)
}

/// Quotes and comma-joins a sequence of visible result column names for SQL projection.
pub fn build_quoted_column_list(columns: &[String]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no visible columns are available");
    }
    let mut out = String::new();
    for (index, column) in columns.iter().enumerate() {
        let quoted = build_quoted_column_name(column)?;
        if index > 0 {
            out.push_str(", ");
        }
        if out.len().saturating_add(quoted.len()) > MAX_COPY_SQL_BYTES {
            return Err("quoted column list exceeds the 1 MiB limit");
        }
        out.push_str(&quoted);
    }
    Ok(out)
}

/// Formats one retained result cell as a PostgreSQL single-quoted literal or `NULL`.
///
/// Refuses NUL bytes and payloads exceeding [`MAX_COPY_SQL_BYTES`].
pub fn build_cell_sql_literal(cell: &Cell) -> Result<String, &'static str> {
    match cell {
        Cell::Null => Ok("NULL".to_owned()),
        Cell::Text(raw) => escape_sql_literal(raw),
    }
}

/// Formats an active Results column sort into a PostgreSQL `ORDER BY` clause
/// preserving `NULLS LAST` semantics.
pub fn build_order_by_clause(column: &str, ascending: bool) -> Result<String, &'static str> {
    let quoted = build_quoted_column_name(column)?;
    let dir = if ascending { "ASC" } else { "DESC" };
    let sql = format!("ORDER BY {quoted} {dir} NULLS LAST");
    ensure_within_copy_limit(&sql, "ORDER BY clause exceeds the 1 MiB limit")?;
    Ok(sql)
}

fn format_tsv_field(raw: &str) -> Result<String, &'static str> {
    if raw.contains('\0') {
        return Err("cell value contains a NUL byte");
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            '\n' | '\t' => out.push(' '),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Builds a bounded tab-separated values (`header\nrow1\n...`) table over retained rows
/// capped at `max_rows` with embedded tabs, CR, and LF flattened to single spaces.
pub fn build_table_tsv(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for TSV export",
        "TSV row limit must be at least 1",
        "no retained rows are available for TSV export",
    )?;

    let mut header_fields = Vec::with_capacity(columns.len());
    for column in columns {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        header_fields.push(format_tsv_field(column)?);
    }
    let header_line = header_fields.join("\t");
    let mut byte_count = header_line.len();
    ensure_within_copy_limit(&header_line, "table TSV exceeds the 1 MiB limit")?;

    let mut lines = Vec::with_capacity(rows.len().min(max_rows) + 1);
    lines.push(header_line);

    let truncated = rows.len() > max_rows;
    let mut included = 0usize;
    for row in rows.iter().take(max_rows) {
        let mut fields = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let field = match row.get(index) {
                Some(Cell::Text(raw)) => format_tsv_field(raw)?,
                Some(Cell::Null) | None => String::new(),
            };
            fields.push(field);
        }
        let line = fields.join("\t");
        byte_count = byte_count.saturating_add(1 + line.len());
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("table TSV exceeds the 1 MiB limit");
        }
        lines.push(line);
        included += 1;
    }

    Ok((lines.join("\n"), included, truncated))
}

/// Formats all visible columns of one retained result row as a composite
/// PostgreSQL `WHERE "col1" = ... AND "col2" IS NULL` clause.
pub fn build_row_where_clause(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for a row WHERE clause");
    }
    let mut predicates = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        let quoted_col = build_quoted_column_name(column)?;
        let predicate = match row.get(index) {
            Some(Cell::Text(raw)) => {
                let literal = escape_sql_literal(raw)?;
                format!("{quoted_col} = {literal}")
            }
            Some(Cell::Null) | None => format!("{quoted_col} IS NULL"),
        };
        predicates.push(predicate);
    }
    let sql = format!("WHERE {}", predicates.join("\n  AND "));
    ensure_within_copy_limit(&sql, "generated row WHERE clause exceeds the 1 MiB limit")?;
    Ok(sql)
}

/// Formats all visible columns of one retained result row as an escaped
/// PostgreSQL `'{"col":...}'::jsonb` literal.
pub fn build_row_jsonb_literal(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for a row JSONB literal");
    }
    for (index, column) in columns.iter().enumerate() {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        if let Some(Cell::Text(raw)) = row.get(index)
            && raw.contains('\0')
        {
            return Err("cell value contains a NUL byte");
        }
    }
    let json = build_row_json(columns, row)?;
    let literal = escape_sql_literal(&json)?;
    let sql = format!("{literal}::jsonb");
    ensure_within_copy_limit(&sql, "generated row JSONB literal exceeds the 1 MiB limit")?;
    Ok(sql)
}

/// Builds a bounded newline-delimited JSON (`NDJSON`) stream over retained rows
/// capped at `max_rows` and [`MAX_COPY_SQL_BYTES`].
pub fn build_table_ndjson(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for NDJSON export",
        "NDJSON row limit must be at least 1",
        "no retained rows are available for NDJSON export",
    )?;
    for column in columns {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
    }

    let mut lines = Vec::with_capacity(rows.len().min(max_rows));
    let mut byte_count = 0usize;
    let truncated = rows.len() > max_rows;
    let mut included = 0usize;
    for row in rows.iter().take(max_rows) {
        let line = build_row_json(columns, row)?;
        let sep = usize::from(!lines.is_empty());
        byte_count = byte_count.saturating_add(sep + line.len());
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("table NDJSON exceeds the 1 MiB limit");
        }
        lines.push(line);
        included += 1;
    }

    Ok((lines.join("\n"), included, truncated))
}

/// Builds a bounded multi-row PostgreSQL `INSERT INTO ... VALUES ...;` statement
/// over retained rows capped at `max_rows` and [`MAX_COPY_SQL_BYTES`].
pub fn build_table_insert_sql(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for an INSERT statement",
        "INSERT row limit must be at least 1",
        "no retained rows are available for an INSERT statement",
    )?;
    let target = format_sql_target(table)?;
    let mut quoted_cols = Vec::with_capacity(columns.len());
    for column in columns {
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        quoted_cols.push(quote_identifier(column));
    }

    let mut out = format!("INSERT INTO {target} ({})\nVALUES", quoted_cols.join(", "));
    let mut byte_count = out.len().saturating_add(1);
    if byte_count > MAX_COPY_SQL_BYTES {
        return Err("generated INSERT statement exceeds the 1 MiB limit");
    }

    let truncated = rows.len() > max_rows;
    let mut included = 0usize;
    for row in rows.iter().take(max_rows) {
        let mut values = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let value = match row.get(index) {
                Some(Cell::Text(raw)) => escape_sql_literal(raw)?,
                Some(Cell::Null) | None => "NULL".to_owned(),
            };
            values.push(value);
        }
        let tuple = format!("  ({})", values.join(", "));
        let prefix = if included == 0 { "\n" } else { ",\n" };
        byte_count = byte_count.saturating_add(prefix.len() + tuple.len());
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("generated INSERT statement exceeds the 1 MiB limit");
        }
        out.push_str(prefix);
        out.push_str(&tuple);
        included += 1;
    }
    out.push(';');

    Ok((out, included, truncated))
}

/// Builds a deduplicated PostgreSQL `ARRAY[...]` literal from visible non-NULL cell
/// values capped at `max_values` and [`MAX_COPY_SQL_BYTES`].
pub fn build_column_array_literal(
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    let (literals, truncated) = collect_distinct_sql_literals(
        cells,
        max_values,
        "ARRAY value limit must be at least 1",
        "no non-NULL values are available for an ARRAY literal",
    )?;
    let sql = format!("ARRAY[{}]", literals.join(", "));
    ensure_within_copy_limit(&sql, "generated ARRAY literal exceeds the 1 MiB limit")?;
    Ok((sql, literals.len(), truncated))
}

/// The `WHERE` condition that the key columns of one retained row meet.
fn key_predicate(
    columns: &[String],
    row: &[Cell],
    key_columns: &[usize],
) -> Result<String, &'static str> {
    if key_columns.is_empty() {
        return Err("selected key column is unavailable");
    }
    let mut terms = Vec::with_capacity(key_columns.len());
    for &index in key_columns {
        let column = columns
            .get(index)
            .ok_or("selected key column is unavailable")?;
        let quoted_col = build_quoted_column_name(column)?;
        terms.push(match row.get(index) {
            Some(Cell::Text(raw)) => format!("{quoted_col} = {}", escape_sql_literal(raw)?),
            Some(Cell::Null) | None => format!("{quoted_col} IS NULL"),
        });
    }
    Ok(terms.join("\n  AND "))
}

/// Builds an `UPDATE ... SET ... WHERE ...;` statement for one retained row keyed by
/// the columns at `key_columns`. The other columns are set, or the key itself when
/// there are none.
pub fn build_row_update_sql(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    row: &[Cell],
    key_columns: &[usize],
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for an UPDATE statement");
    }
    let where_clause = key_predicate(columns, row, key_columns)?;
    let target = format_sql_target(table)?;

    let only_keys = (0..columns.len()).all(|index| key_columns.contains(&index));
    let mut assignments = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        if key_columns.contains(&index) && !only_keys {
            continue;
        }
        let literal = match row.get(index) {
            Some(Cell::Text(raw)) => escape_sql_literal(raw)?,
            Some(Cell::Null) | None => "NULL".to_owned(),
        };
        assignments.push(format!("{} = {literal}", build_quoted_column_name(column)?));
    }

    let sql = format!(
        "UPDATE {target}\nSET {}\nWHERE {where_clause};",
        assignments.join(",\n    ")
    );
    ensure_within_copy_limit(&sql, "generated UPDATE statement exceeds the 1 MiB limit")?;
    Ok(sql)
}

/// Builds a `DELETE FROM ... WHERE ...;` statement for one retained row keyed by
/// the columns at `key_columns`.
pub fn build_row_delete_sql(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    row: &[Cell],
    key_columns: &[usize],
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for a DELETE statement");
    }
    let where_clause = key_predicate(columns, row, key_columns)?;
    let target = format_sql_target(table)?;
    let sql = format!("DELETE FROM {target}\nWHERE {where_clause};");
    ensure_within_copy_limit(&sql, "generated DELETE statement exceeds the 1 MiB limit")?;
    Ok(sql)
}

/// Builds an idempotent `INSERT INTO ... VALUES (...) ON CONFLICT (...) DO UPDATE SET ...;`
/// statement for one retained row keyed by `columns[key_col_index]`.
pub fn build_row_upsert_sql(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    row: &[Cell],
    key_col_index: usize,
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for an UPSERT statement");
    }
    if key_col_index >= columns.len() {
        return Err("selected key column is unavailable");
    }
    let target = format_sql_target(table)?;

    let mut quoted_cols = Vec::with_capacity(columns.len());
    let mut literals = Vec::with_capacity(columns.len());
    let mut updates = Vec::new();
    let mut conflict_col = None;

    for (index, column) in columns.iter().enumerate() {
        let quoted_col = build_quoted_column_name(column)?;
        let literal = match row.get(index) {
            Some(Cell::Text(raw)) => escape_sql_literal(raw)?,
            Some(Cell::Null) | None => "NULL".to_owned(),
        };
        if index == key_col_index {
            conflict_col = Some(quoted_col.clone());
        } else {
            updates.push(format!("{quoted_col} = EXCLUDED.{quoted_col}"));
        }
        quoted_cols.push(quoted_col);
        literals.push(literal);
    }

    let conflict_key = conflict_col.ok_or("selected key column is unavailable")?;
    let on_conflict = if updates.is_empty() {
        format!("ON CONFLICT ({conflict_key}) DO NOTHING")
    } else {
        format!(
            "ON CONFLICT ({conflict_key}) DO UPDATE\nSET {}",
            updates.join(",\n    ")
        )
    };
    let sql = format!(
        "INSERT INTO {target} ({})\nVALUES ({})\n{on_conflict};",
        quoted_cols.join(", "),
        literals.join(", ")
    );
    ensure_within_copy_limit(&sql, "generated UPSERT statement exceeds the 1 MiB limit")?;
    Ok(sql)
}

/// Joins up to `max_values` deduplicated non-NULL values from one column in encounter
/// order with `\n`, enforcing [`MAX_COPY_SQL_BYTES`].
pub fn build_column_distinct_values(
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if max_values == 0 {
        return Err("column copy limit must be at least 1");
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut values: Vec<&str> = Vec::new();
    let mut truncated = false;
    let mut byte_count = 0usize;

    for cell in cells {
        let Some(raw) = cell.raw() else {
            continue;
        };
        if raw.contains('\0') {
            return Err("cell value contains a NUL byte");
        }
        if !seen.insert(raw) {
            continue;
        }
        if values.len() >= max_values {
            truncated = true;
            continue;
        }
        let added = if values.is_empty() {
            raw.len()
        } else {
            1 + raw.len()
        };
        byte_count = byte_count.saturating_add(added);
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("distinct column values exceed the 1 MiB limit");
        }
        values.push(raw);
    }

    if values.is_empty() {
        return Err("no non-NULL values are available in this column");
    }

    Ok((values.join("\n"), values.len(), truncated))
}

/// Formats one retained result row as sanitized two-line TSV (`headers\nvalues`).
pub fn build_row_tsv(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for TSV export");
    }
    let mut header_fields = Vec::with_capacity(columns.len());
    let mut value_fields = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        if column.is_empty() {
            return Err("column name must not be empty");
        }
        header_fields.push(format_tsv_field(column)?);
        let value = match row.get(index) {
            Some(Cell::Text(raw)) => format_tsv_field(raw)?,
            Some(Cell::Null) | None => String::new(),
        };
        value_fields.push(value);
    }
    let tsv = format!("{}\n{}", header_fields.join("\t"), value_fields.join("\t"));
    ensure_within_copy_limit(&tsv, "row TSV exceeds the 1 MiB limit")?;
    Ok(tsv)
}

fn build_column_array_predicate(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
    operator: &str,
    limit_err: &'static str,
) -> Result<(String, usize, bool), &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let (array_sql, count, truncated) = build_column_array_literal(cells, max_values)?;
    let quoted_col = quote_identifier(column);
    let sql = format!("{quoted_col} {operator}({array_sql})");
    ensure_within_copy_limit(&sql, limit_err)?;
    Ok((sql, count, truncated))
}

/// Builds a PostgreSQL `"col" = ANY(ARRAY[...])` predicate from visible deduplicated
/// non-NULL column values capped at `max_values` and [`MAX_COPY_SQL_BYTES`].
pub fn build_column_any_clause(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    build_column_array_predicate(
        column,
        cells,
        max_values,
        "= ANY",
        "generated = ANY predicate exceeds the 1 MiB limit",
    )
}

/// Builds a PostgreSQL `"col" <> ALL(ARRAY[...])` predicate from visible
/// deduplicated non-NULL column values capped at `max_values` and
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_column_not_any_clause(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    build_column_array_predicate(
        column,
        cells,
        max_values,
        "<> ALL",
        "generated <> ALL predicate exceeds the 1 MiB limit",
    )
}

/// Builds a SQL `"col" NOT IN (...)` predicate from visible deduplicated non-NULL column
/// values capped at `max_values` and [`MAX_COPY_SQL_BYTES`].
pub fn build_column_not_in_list(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let (literals, truncated) = collect_distinct_sql_literals(
        cells,
        max_values,
        "NOT IN list limit must be at least 1",
        "no non-NULL values are available for a NOT IN list",
    )?;
    let quoted_col = quote_identifier(column);
    let sql = format!("{quoted_col} NOT IN ({})", literals.join(", "));
    ensure_within_copy_limit(&sql, "generated NOT IN list exceeds the 1 MiB limit")?;
    Ok((sql, literals.len(), truncated))
}

fn is_yaml_keyword(raw: &str) -> bool {
    matches!(
        raw.to_ascii_lowercase().as_str(),
        "null" | "~" | "true" | "false" | "yes" | "no" | "on" | "off" | "y" | "n"
    )
}

fn format_yaml_key(raw: &str) -> Result<String, &'static str> {
    if raw.is_empty() {
        return Err("column name must not be empty");
    }
    if raw.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let mut chars = raw.chars();
    let bare_identifier = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !is_yaml_keyword(raw);
    if bare_identifier {
        Ok(raw.to_owned())
    } else {
        Ok(yaml_quoted(raw))
    }
}

/// Characters that JSON leaves alone and YAML refuses or reads as a line break.
const fn is_yaml_unprintable(ch: char) -> bool {
    matches!(
        ch,
        '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
    )
}

fn yaml_quoted(raw: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(raw.len() + 2);
    for ch in serde_json::Value::from(raw).to_string().chars() {
        if is_yaml_unprintable(ch) {
            let _ = write!(out, "\\u{:04X}", u32::from(ch));
        } else {
            out.push(ch);
        }
    }
    out
}

/// A string as a YAML scalar, quoted wherever YAML 1.1 or 1.2 could read the
/// bare text as a number, a word of its own or syntax. A digit, `+` or `.` in
/// front is enough for that: `0x1F`, `1_000`, `.inf`.
pub(crate) fn yaml_scalar(raw: &str) -> String {
    let needs_quotes = raw.is_empty()
        || raw.trim().len() != raw.len()
        || is_yaml_keyword(raw)
        || raw.starts_with(|ch: char| ch.is_ascii_digit() || "+.=<".contains(ch))
        || raw.chars().any(|ch| {
            ch.is_control() || is_yaml_unprintable(ch) || ":#[]{},&*!|>'\"%@`?-\\".contains(ch)
        });
    if needs_quotes {
        yaml_quoted(raw)
    } else {
        raw.to_owned()
    }
}

fn format_yaml_value(cell: Option<&Cell>) -> Result<String, &'static str> {
    match cell {
        Some(Cell::Text(raw)) if raw.contains('\0') => Err("cell value contains a NUL byte"),
        Some(Cell::Text(raw)) => Ok(yaml_scalar(raw)),
        Some(Cell::Null) | None => Ok("null".to_owned()),
    }
}

/// Formats one retained result row as a deterministic YAML 1.2 key-value document.
pub fn build_row_yaml(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for YAML export");
    }
    ensure_unique_keys(columns)?;
    let mut lines = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        let key = format_yaml_key(column)?;
        let value = format_yaml_value(row.get(index))?;
        lines.push(format!("{key}: {value}"));
    }
    let yaml = lines.join("\n");
    ensure_within_copy_limit(&yaml, "row YAML exceeds the 1 MiB limit")?;
    Ok(yaml)
}

/// Formats visible retained result rows as a bounded YAML 1.2 sequence of mappings.
pub fn build_table_yaml(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    if max_rows == 0 {
        return Err("YAML export row limit must be at least 1");
    }
    if columns.is_empty() {
        return Err("no columns are available for YAML export");
    }
    ensure_unique_keys(columns)?;
    if rows.is_empty() {
        return Err("no visible rows are available for YAML export");
    }
    let keys = columns
        .iter()
        .map(|column| format_yaml_key(column))
        .collect::<Result<Vec<_>, _>>()?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut yaml = String::new();
    for (row_index, row) in rows[..included].iter().enumerate() {
        if row_index > 0 {
            yaml.push('\n');
        }
        for (col_index, key) in keys.iter().enumerate() {
            if col_index > 0 {
                yaml.push('\n');
            }
            let prefix = if col_index == 0 { "- " } else { "  " };
            let value = format_yaml_value(row.get(col_index))?;
            yaml.push_str(prefix);
            yaml.push_str(key);
            yaml.push_str(": ");
            yaml.push_str(&value);
        }
        ensure_within_copy_limit(&yaml, "table YAML exceeds the 1 MiB limit")?;
    }
    Ok((yaml, included, truncated))
}

/// Formats visible cells of one selected result column as a compact JSON array,
/// preserving row order and SQL `NULL` as `null`, bounded by `max_values` and
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_column_json_array(
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if max_values == 0 {
        return Err("JSON array value limit must be at least 1");
    }
    if cells.is_empty() {
        return Err("no visible values are available for JSON array export");
    }
    let truncated = cells.len() > max_values;
    let included = cells.len().min(max_values);
    let mut json = String::from("[");
    for (index, cell) in cells[..included].iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        match cell {
            Cell::Null => json.push_str("null"),
            Cell::Text(raw) => {
                if raw.contains('\0') {
                    return Err("cell value contains a NUL byte");
                }
                let encoded =
                    serde_json::to_string(raw).map_err(|_| "failed to format JSON array value")?;
                json.push_str(&encoded);
            }
        }
        ensure_within_copy_limit(&json, "column JSON array exceeds the 1 MiB limit")?;
    }
    json.push(']');
    ensure_within_copy_limit(&json, "column JSON array exceeds the 1 MiB limit")?;
    Ok((json, included, truncated))
}

/// Builds a `WITH vals("col") AS (SELECT * FROM unnest(ARRAY[...]))` CTE query
/// from visible deduplicated non-NULL column values capped at `max_values`.
pub fn build_column_unnest_cte(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let (array_sql, count, truncated) = build_column_array_literal(cells, max_values)?;
    let quoted_col = quote_identifier(column);
    let sql = format!(
        "WITH vals({quoted_col}) AS (\n    SELECT * FROM unnest({array_sql})\n)\nSELECT * FROM vals;"
    );
    ensure_within_copy_limit(&sql, "generated unnest CTE exceeds the 1 MiB limit")?;
    Ok((sql, count, truncated))
}

/// Formats visible retained result rows as a compact columnar JSON object
/// (`{"col1":[...],"col2":[...]}`) preserving SQL `NULL` as `null`.
pub fn build_table_columnar_json(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for columnar JSON export",
        "columnar JSON row limit must be at least 1",
        "no retained rows are available for columnar JSON export",
    )?;
    ensure_json_columns(columns)?;
    for column in columns {
        if column.is_empty() {
            return Err("column name must not be empty");
        }
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
    }

    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut map = serde_json::Map::with_capacity(columns.len());
    let mut running_bytes = 2usize;

    for (col_index, column) in columns.iter().enumerate() {
        running_bytes = running_bytes.saturating_add(column.len() + 6);
        let mut col_values = Vec::with_capacity(included);
        for row in &rows[..included] {
            let value = match row.get(col_index) {
                Some(Cell::Text(text)) => {
                    if text.contains('\0') {
                        return Err("cell value contains a NUL byte");
                    }
                    running_bytes = running_bytes.saturating_add(text.len() + 3);
                    if running_bytes > MAX_COPY_SQL_BYTES {
                        return Err("columnar JSON exceeds the 1 MiB limit");
                    }
                    serde_json::Value::String(text.clone())
                }
                Some(Cell::Null) | None => {
                    running_bytes = running_bytes.saturating_add(5);
                    if running_bytes > MAX_COPY_SQL_BYTES {
                        return Err("columnar JSON exceeds the 1 MiB limit");
                    }
                    serde_json::Value::Null
                }
            };
            col_values.push(value);
        }
        map.insert(column.clone(), serde_json::Value::Array(col_values));
    }

    let json = serde_json::to_string(&serde_json::Value::Object(map))
        .map_err(|_| "failed to serialize table as columnar JSON")?;
    ensure_within_copy_limit(&json, "columnar JSON exceeds the 1 MiB limit")?;
    Ok((json, included, truncated))
}

/// Joins up to `max_values` distinct escaped non-NULL SQL string literals from
/// one column with `", "`, bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_column_sql_literals(
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    let (literals, truncated) = collect_distinct_sql_literals(
        cells,
        max_values,
        "SQL literal list limit must be at least 1",
        "no non-NULL values are available for SQL literals",
    )?;
    let sql = literals.join(", ");
    ensure_within_copy_limit(&sql, "column SQL literals exceed the 1 MiB limit")?;
    Ok((sql, literals.len(), truncated))
}

/// Builds a `WITH vals("col") AS (VALUES ('a'), ('b')) SELECT * FROM vals;`
/// CTE query from deduplicated visible non-NULL column values capped at `max_values`.
pub fn build_column_values_cte(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let (literals, truncated) = collect_distinct_sql_literals(
        cells,
        max_values,
        "VALUES CTE limit must be at least 1",
        "no non-NULL values are available for a VALUES CTE",
    )?;
    let count = literals.len();
    let quoted_col = quote_identifier(column);
    let rows_sql: Vec<String> = literals.into_iter().map(|lit| format!("({lit})")).collect();
    let sql = format!(
        "WITH vals({quoted_col}) AS (\n    VALUES {}\n)\nSELECT * FROM vals;",
        rows_sql.join(", ")
    );
    ensure_within_copy_limit(&sql, "generated VALUES CTE exceeds the 1 MiB limit")?;
    Ok((sql, count, truncated))
}

/// Escapes text for markup. `line_break` and `tab` stand for themselves, since
/// they are part of the value. Other control characters stay visible escapes:
/// XML 1.0 has no notation for most of them.
fn escape_markup(raw: &str, apos: &str, line_break: &str, tab: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str(apos),
            '\n' => out.push_str(line_break),
            '\t' => out.push_str(tab),
            '\r' => out.push_str("&#13;"),
            other => out.push_str(&sanitize_for_display(other.encode_utf8(&mut [0; 4]))),
        }
    }
    out
}

/// A browser folds a bare line break, so it gets a `<br>`, as from `psql --html`.
fn escape_html(raw: &str) -> String {
    escape_markup(raw, "&#39;", "<br>\n", "\t")
}

/// Line breaks and tabs are references, because a parser changes a bare one in an
/// attribute.
fn escape_xml(raw: &str) -> String {
    escape_markup(raw, "&apos;", "&#10;", "&#9;")
}

/// Formats visible retained result rows as an HTML `<table>` preserving `NULL`
/// cells as `<em>NULL</em>`, bounded by `max_rows` and [`MAX_COPY_SQL_BYTES`].
pub fn build_table_html(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for HTML export",
        "HTML row limit must be at least 1",
        "no retained rows are available for HTML export",
    )?;
    let mut header = String::from("<table>\n<thead><tr>");
    for column in columns {
        if column.is_empty() {
            return Err("column name must not be empty");
        }
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        header.push_str("<th>");
        header.push_str(&escape_html(column));
        header.push_str("</th>");
    }
    header.push_str("</tr></thead>\n<tbody>\n");
    ensure_within_copy_limit(&header, "HTML table exceeds the 1 MiB limit")?;

    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut out = header;
    for row in &rows[..included] {
        out.push_str("<tr>");
        for col_index in 0..columns.len() {
            match row.get(col_index) {
                Some(Cell::Text(text)) => {
                    if text.contains('\0') {
                        return Err("cell value contains a NUL byte");
                    }
                    out.push_str("<td>");
                    out.push_str(&escape_html(text));
                    out.push_str("</td>");
                }
                Some(Cell::Null) | None => out.push_str("<td><em>NULL</em></td>"),
            }
        }
        out.push_str("</tr>\n");
        ensure_within_copy_limit(&out, "HTML table exceeds the 1 MiB limit")?;
    }
    out.push_str("</tbody>\n</table>");
    ensure_within_copy_limit(&out, "HTML table exceeds the 1 MiB limit")?;
    Ok((out, included, truncated))
}

/// Joins up to `max_values` distinct non-NULL column values in encounter order as
/// a Markdown bulleted list (`- ...`), bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_column_markdown_list(
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if max_values == 0 {
        return Err("Markdown list limit must be at least 1");
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut lines: Vec<String> = Vec::new();
    let mut truncated = false;
    let mut byte_count = 0usize;

    for cell in cells {
        let Some(raw) = cell.raw() else {
            continue;
        };
        if raw.contains('\0') {
            return Err("cell value contains a NUL byte");
        }
        if !seen.insert(raw) {
            continue;
        }
        if lines.len() >= max_values {
            truncated = true;
            continue;
        }
        let normalized = raw.replace("\r\n", " ").replace(['\r', '\n'], " ");
        let cleaned = crate::query::value::sanitize_for_display(&normalized);
        let line = format!("- {cleaned}");
        let added = if lines.is_empty() {
            line.len()
        } else {
            1 + line.len()
        };
        byte_count = byte_count.saturating_add(added);
        if byte_count > MAX_COPY_SQL_BYTES {
            return Err("column Markdown list exceeds the 1 MiB limit");
        }
        lines.push(line);
    }

    if lines.is_empty() {
        return Err("no non-NULL values are available for a Markdown list");
    }

    Ok((lines.join("\n"), lines.len(), truncated))
}

fn build_column_range_clause(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
    negated: bool,
) -> Result<(String, usize, bool), &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    if max_values == 0 {
        return Err(if negated {
            "NOT BETWEEN limit must be at least 1"
        } else {
            "BETWEEN limit must be at least 1"
        });
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut distinct: Vec<&str> = Vec::new();
    let mut truncated = false;
    for cell in cells {
        let Some(raw) = cell.raw() else {
            continue;
        };
        if raw.contains('\0') {
            return Err("cell value contains a NUL byte");
        }
        if !seen.insert(raw) {
            continue;
        }
        if distinct.len() >= max_values {
            truncated = true;
            continue;
        }
        distinct.push(raw);
    }

    if distinct.is_empty() {
        return Err(if negated {
            "no non-NULL values are available for a NOT BETWEEN clause"
        } else {
            "no non-NULL values are available for a BETWEEN clause"
        });
    }

    let numeric: Option<Vec<_>> = distinct
        .iter()
        .map(|&s| NumberKey::parse(s).map(|key| (key, s)))
        .collect();

    let (min_raw, max_raw) = if let Some(nums) = numeric {
        (
            nums.iter().min().map_or("", |least| least.1),
            nums.iter().max().map_or("", |most| most.1),
        )
    } else {
        let min_s = *distinct.iter().min().unwrap();
        let max_s = *distinct.iter().max().unwrap();
        (min_s, max_s)
    };

    let min_lit = escape_sql_literal(min_raw)?;
    let max_lit = escape_sql_literal(max_raw)?;
    let op = if negated { "NOT BETWEEN" } else { "BETWEEN" };
    let sql = format!(
        "WHERE {} {op} {min_lit} AND {max_lit}",
        quote_identifier(column)
    );
    ensure_within_copy_limit(
        &sql,
        if negated {
            "generated NOT BETWEEN clause exceeds the 1 MiB limit"
        } else {
            "generated BETWEEN clause exceeds the 1 MiB limit"
        },
    )?;
    Ok((sql, distinct.len(), truncated))
}

/// Builds a `WHERE "col" BETWEEN '<min>' AND '<max>'` predicate from up to
/// `max_values` distinct non-NULL column values (numeric ordering when every
/// scanned non-NULL value is a number, `Infinity` and `NaN` included, otherwise lexicographical),
/// bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_column_between_clause(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    build_column_range_clause(column, cells, max_values, false)
}

/// Builds a negated `WHERE "col" NOT BETWEEN '<min>' AND '<max>'` predicate from
/// up to `max_values` distinct non-NULL column values (numeric ordering when
/// every scanned non-NULL value is a number, `Infinity` and `NaN` included,
/// otherwise lexicographical), bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_column_not_between_clause(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    build_column_range_clause(column, cells, max_values, true)
}

/// Formats one retained result row as a vertical HTML-escaped `<table>`
/// (`Column` / `Value`) preserving `NULL` cells as `<em>NULL</em>`, bounded by
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_row_html(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for HTML export");
    }
    let mut out =
        String::from("<table>\n<thead><tr><th>Column</th><th>Value</th></tr></thead>\n<tbody>\n");
    for (col_index, column) in columns.iter().enumerate() {
        if column.is_empty() {
            return Err("column name must not be empty");
        }
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        out.push_str("<tr><th>");
        out.push_str(&escape_html(column));
        out.push_str("</th><td>");
        match row.get(col_index) {
            Some(Cell::Text(text)) => {
                if text.contains('\0') {
                    return Err("cell value contains a NUL byte");
                }
                out.push_str(&escape_html(text));
            }
            Some(Cell::Null) | None => out.push_str("<em>NULL</em>"),
        }
        out.push_str("</td></tr>\n");
        ensure_within_copy_limit(&out, "row HTML table exceeds the 1 MiB limit")?;
    }
    out.push_str("</tbody>\n</table>");
    ensure_within_copy_limit(&out, "row HTML table exceeds the 1 MiB limit")?;
    Ok(out)
}

/// Formats up to `max_rows` visible retained rows as standalone PostgreSQL
/// `VALUES (...), (...)` tuples, bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_table_sql_values(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for VALUES export",
        "VALUES row limit must be at least 1",
        "no retained rows are available for VALUES export",
    )?;

    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut out = String::from("VALUES ");
    for (row_idx, row) in rows[..included].iter().enumerate() {
        if row_idx > 0 {
            out.push_str(",\n       ");
        }
        append_sql_values_tuple(columns.len(), row, &mut out)?;
        ensure_within_copy_limit(&out, "table SQL VALUES payload exceeds the 1 MiB limit")?;
    }
    Ok((out, included, truncated))
}

fn append_sql_values_tuple(
    column_count: usize,
    row: &[Cell],
    out: &mut String,
) -> Result<(), &'static str> {
    out.push('(');
    for col_index in 0..column_count {
        if col_index > 0 {
            out.push_str(", ");
        }
        match row.get(col_index) {
            Some(Cell::Text(text)) => out.push_str(&escape_sql_literal(text)?),
            Some(Cell::Null) | None => out.push_str("NULL"),
        }
    }
    out.push(')');
    Ok(())
}

/// Formats one visible retained row as a standalone PostgreSQL `VALUES (...)`
/// tuple bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_row_sql_values(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for VALUES export");
    }
    let mut out = String::from("VALUES ");
    append_sql_values_tuple(columns.len(), row, &mut out)?;
    ensure_within_copy_limit(&out, "row SQL VALUES payload exceeds the 1 MiB limit")?;
    Ok(out)
}

fn format_toml_basic_string(raw: &str, nul_err: &'static str) -> Result<String, &'static str> {
    use std::fmt::Write as _;

    if raw.contains('\0') {
        return Err(nul_err);
    }
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\x08' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\x0c' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

fn format_toml_key(column: &str) -> Result<String, &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    if column
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(column.to_owned())
    } else {
        format_toml_basic_string(column, "column name contains a NUL byte")
    }
}

fn append_toml_row_fields(
    out: &mut String,
    keys: &[String],
    row: &[Cell],
) -> Result<(), &'static str> {
    for (col_index, key) in keys.iter().enumerate() {
        if col_index > 0 || (!out.is_empty() && !out.ends_with('\n')) {
            out.push('\n');
        }
        match row.get(col_index) {
            Some(Cell::Text(text)) => {
                let quoted = format_toml_basic_string(text, "cell value contains a NUL byte")?;
                out.push_str(key);
                out.push_str(" = ");
                out.push_str(&quoted);
            }
            Some(Cell::Null) | None => {
                out.push_str("# ");
                out.push_str(key);
                out.push_str(" = null");
            }
        }
    }
    Ok(())
}

/// Formats one retained result row as a TOML 1.0 key-value document (preserving
/// SQL `NULL` fields as explicit `# key = null` comments), bounded by
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_row_toml(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for TOML export");
    }
    ensure_unique_keys(columns)?;
    let keys = columns
        .iter()
        .map(|column| format_toml_key(column))
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = String::new();
    append_toml_row_fields(&mut out, &keys, row)?;
    ensure_within_copy_limit(&out, "row TOML exceeds the 1 MiB limit")?;
    Ok(out)
}

/// Formats up to `max_rows` visible retained rows as a TOML 1.0 `[[rows]]`
/// array of tables (with SQL `NULL` fields emitted as `# key = null` comments),
/// bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_table_toml(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for TOML export",
        "TOML export row limit must be at least 1",
        "no retained rows are available for TOML export",
    )?;
    ensure_unique_keys(columns)?;
    let keys = columns
        .iter()
        .map(|column| format_toml_key(column))
        .collect::<Result<Vec<_>, _>>()?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut out = String::new();
    for (row_idx, row) in rows[..included].iter().enumerate() {
        if row_idx > 0 {
            out.push_str("\n\n");
        }
        out.push_str("[[rows]]\n");
        append_toml_row_fields(&mut out, &keys, row)?;
        ensure_within_copy_limit(&out, "table TOML exceeds the 1 MiB limit")?;
    }
    Ok((out, included, truncated))
}

fn append_xml_row(
    out: &mut String,
    columns: &[String],
    row: &[Cell],
    row_indent: &str,
    limit_err: &'static str,
) -> Result<(), &'static str> {
    out.push_str(row_indent);
    out.push_str("<row>\n");
    for (col_index, column) in columns.iter().enumerate() {
        if column.is_empty() {
            return Err("column name must not be empty");
        }
        if column.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        let col_name = escape_xml(column);
        out.push_str(row_indent);
        out.push_str("  <column name=\"");
        out.push_str(&col_name);
        match row.get(col_index) {
            Some(Cell::Text(text)) => {
                if text.contains('\0') {
                    return Err("cell value contains a NUL byte");
                }
                out.push_str("\">");
                out.push_str(&escape_xml(text));
                out.push_str("</column>\n");
            }
            Some(Cell::Null) | None => {
                out.push_str("\" null=\"true\"/>\n");
            }
        }
        ensure_within_copy_limit(out, limit_err)?;
    }
    out.push_str(row_indent);
    out.push_str("</row>\n");
    ensure_within_copy_limit(out, limit_err)?;
    Ok(())
}

/// Formats one retained result row as an XML `<row>` element with entity-escaped
/// names/values and explicit `null="true"` attributes for SQL NULLs, bounded by
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_row_xml(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for XML export");
    }
    let mut out = String::new();
    append_xml_row(
        &mut out,
        columns,
        row,
        "",
        "row XML exceeds the 1 MiB limit",
    )?;
    if out.ends_with('\n') {
        out.pop();
    }
    ensure_within_copy_limit(&out, "row XML exceeds the 1 MiB limit")?;
    Ok(out)
}

/// Formats up to `max_rows` visible retained rows as an XML `<table>` document
/// with entity-escaped `<column name="...">` elements and `null="true"` for SQL
/// NULLs, bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_table_xml(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for XML export",
        "XML export row limit must be at least 1",
        "no retained rows are available for XML export",
    )?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut out = String::from("<table>\n");
    for row in &rows[..included] {
        append_xml_row(
            &mut out,
            columns,
            row,
            "  ",
            "table XML exceeds the 1 MiB limit",
        )?;
    }
    out.push_str("</table>");
    ensure_within_copy_limit(&out, "table XML exceeds the 1 MiB limit")?;
    Ok((out, included, truncated))
}

fn sanitize_ascii_cell(raw: &str, nul_err: &'static str) -> Result<String, &'static str> {
    if raw.contains('\0') {
        return Err(nul_err);
    }
    Ok(crate::query::value::sanitize_for_display(raw).replace(['\r', '\n', '\t'], " "))
}

/// Formats up to `max_rows` visible retained rows as a plain ASCII box table
/// (`+---+`, `| col |`) bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_table_ascii(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for ASCII export",
        "ASCII export row limit must be at least 1",
        "no retained rows are available for ASCII export",
    )?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);

    let mut clean_cols = Vec::with_capacity(columns.len());
    for col in columns {
        if col.is_empty() {
            return Err("column name must not be empty");
        }
        clean_cols.push(sanitize_ascii_cell(col, "column name contains a NUL byte")?);
    }
    let mut widths: Vec<usize> = clean_cols
        .iter()
        .map(|col| display_width(col).max(1))
        .collect();

    let mut clean_rows = Vec::with_capacity(included);
    for row in &rows[..included] {
        let mut cells = Vec::with_capacity(columns.len());
        for (col_idx, width) in widths.iter_mut().enumerate() {
            let text = match row.get(col_idx) {
                Some(Cell::Text(val)) => {
                    sanitize_ascii_cell(val, "result cell value contains a NUL byte")?
                }
                Some(Cell::Null) | None => "NULL".to_owned(),
            };
            let w = display_width(&text);
            if w > *width {
                *width = w;
            }
            cells.push(text);
        }
        clean_rows.push(cells);
    }

    let mut border = String::from("+");
    for w in &widths {
        for _ in 0..(*w + 2) {
            border.push('-');
        }
        border.push('+');
    }

    let append_row = |out: &mut String, cells: &[String]| {
        out.push('|');
        for (idx, cell) in cells.iter().enumerate() {
            out.push(' ');
            out.push_str(cell);
            let pad = widths[idx].saturating_sub(display_width(cell));
            for _ in 0..pad {
                out.push(' ');
            }
            out.push_str(" |");
        }
    };

    let mut out = String::new();
    out.push_str(&border);
    out.push('\n');
    append_row(&mut out, &clean_cols);
    out.push('\n');
    out.push_str(&border);
    ensure_within_copy_limit(&out, "table ASCII payload exceeds the 1 MiB limit")?;
    for cells in &clean_rows {
        out.push('\n');
        append_row(&mut out, cells);
        ensure_within_copy_limit(&out, "table ASCII payload exceeds the 1 MiB limit")?;
    }
    out.push('\n');
    out.push_str(&border);
    ensure_within_copy_limit(&out, "table ASCII payload exceeds the 1 MiB limit")?;
    Ok((out, included, truncated))
}

/// Formats one retained result row as a vertical 2-column plain ASCII box table
/// (`+--------+-------+`, `| Column | Value |`) bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_row_ascii(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for ASCII export");
    }
    let mut pairs = Vec::with_capacity(columns.len());
    let mut col_w = "Column".len();
    let mut val_w = "Value".len();
    for (idx, col) in columns.iter().enumerate() {
        if col.is_empty() {
            return Err("column name must not be empty");
        }
        let clean_col = sanitize_ascii_cell(col, "column name contains a NUL byte")?;
        let clean_val = match row.get(idx) {
            Some(Cell::Text(val)) => {
                sanitize_ascii_cell(val, "result cell value contains a NUL byte")?
            }
            Some(Cell::Null) | None => "NULL".to_owned(),
        };
        col_w = col_w.max(display_width(&clean_col));
        val_w = val_w.max(display_width(&clean_val));
        pairs.push((clean_col, clean_val));
    }

    let border = format!("+{}+{}+", "-".repeat(col_w + 2), "-".repeat(val_w + 2));
    let append_pair = |out: &mut String, left: &str, right: &str| {
        out.push_str("| ");
        out.push_str(left);
        for _ in 0..col_w.saturating_sub(display_width(left)) {
            out.push(' ');
        }
        out.push_str(" | ");
        out.push_str(right);
        for _ in 0..val_w.saturating_sub(display_width(right)) {
            out.push(' ');
        }
        out.push_str(" |");
    };

    let mut out = String::new();
    out.push_str(&border);
    out.push('\n');
    append_pair(&mut out, "Column", "Value");
    out.push('\n');
    out.push_str(&border);
    ensure_within_copy_limit(&out, "row ASCII payload exceeds the 1 MiB limit")?;
    for (col_name, val_text) in &pairs {
        out.push('\n');
        append_pair(&mut out, col_name, val_text);
        ensure_within_copy_limit(&out, "row ASCII payload exceeds the 1 MiB limit")?;
    }
    out.push('\n');
    out.push_str(&border);
    ensure_within_copy_limit(&out, "row ASCII payload exceeds the 1 MiB limit")?;
    Ok(out)
}

/// Formats up to `max_rows` visible retained rows as a classic PostgreSQL `psql`
/// aligned table (` col1 | col2\n------+------\n ... \n(N rows)`) bounded by
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_table_psql(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for psql table export",
        "psql table export row limit must be at least 1",
        "no retained rows are available for psql table export",
    )?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);

    let mut clean_cols = Vec::with_capacity(columns.len());
    for col in columns {
        if col.is_empty() {
            return Err("column name must not be empty");
        }
        clean_cols.push(sanitize_ascii_cell(col, "column name contains a NUL byte")?);
    }
    let mut widths: Vec<usize> = clean_cols
        .iter()
        .map(|col| display_width(col).max(1))
        .collect();

    let mut clean_rows = Vec::with_capacity(included);
    for row in &rows[..included] {
        let mut cells = Vec::with_capacity(columns.len());
        for (col_idx, width) in widths.iter_mut().enumerate() {
            let text = match row.get(col_idx) {
                Some(Cell::Text(val)) => {
                    sanitize_ascii_cell(val, "result cell value contains a NUL byte")?
                }
                Some(Cell::Null) | None => "NULL".to_owned(),
            };
            let w = display_width(&text);
            if w > *width {
                *width = w;
            }
            cells.push(text);
        }
        clean_rows.push(cells);
    }

    let mut sep = String::new();
    for (idx, w) in widths.iter().enumerate() {
        if idx > 0 {
            sep.push('+');
        }
        for _ in 0..(*w + 2) {
            sep.push('-');
        }
    }

    let append_psql_row = |out: &mut String, cells: &[String]| {
        for (idx, cell) in cells.iter().enumerate() {
            out.push(' ');
            out.push_str(cell);
            if idx + 1 < cells.len() {
                let pad = widths[idx].saturating_sub(display_width(cell));
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str(" |");
            }
        }
    };

    let mut out = String::new();
    append_psql_row(&mut out, &clean_cols);
    out.push('\n');
    out.push_str(&sep);
    ensure_within_copy_limit(&out, "table psql payload exceeds the 1 MiB limit")?;
    for cells in &clean_rows {
        out.push('\n');
        append_psql_row(&mut out, cells);
        ensure_within_copy_limit(&out, "table psql payload exceeds the 1 MiB limit")?;
    }
    out.push('\n');
    if included == 1 {
        out.push_str("(1 row)");
    } else {
        out.push_str(&format!("({included} rows)"));
    }
    ensure_within_copy_limit(&out, "table psql payload exceeds the 1 MiB limit")?;
    Ok((out, included, truncated))
}

fn render_psql_expanded_rows(
    columns: &[String],
    rows: &[&[Cell]],
    limit_err: &'static str,
) -> Result<String, &'static str> {
    let mut clean_cols = Vec::with_capacity(columns.len());
    for col in columns {
        if col.is_empty() {
            return Err("column name must not be empty");
        }
        clean_cols.push(sanitize_ascii_cell(col, "column name contains a NUL byte")?);
    }

    let tag_max_len = display_width(&format!("-[ RECORD {} ]", rows.len()));
    let mut key_w = clean_cols
        .iter()
        .map(|c| display_width(c))
        .max()
        .unwrap_or(1)
        .max(tag_max_len);
    let mut val_w = 1usize;

    let mut clean_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let mut cells = Vec::with_capacity(clean_cols.len());
        for col_idx in 0..clean_cols.len() {
            let text = match row.get(col_idx) {
                Some(Cell::Text(val)) => {
                    sanitize_ascii_cell(val, "result cell value contains a NUL byte")?
                }
                Some(Cell::Null) | None => "NULL".to_owned(),
            };
            val_w = val_w.max(display_width(&text));
            cells.push(text);
        }
        clean_rows.push(cells);
    }
    key_w = key_w.max(1);

    let val_dashes = "-".repeat(val_w + 1);
    let mut out = String::new();
    for (rec_idx, cells) in clean_rows.iter().enumerate() {
        if rec_idx > 0 {
            out.push('\n');
        }
        let label = format!("-[ RECORD {} ]", rec_idx + 1);
        let label_dashes = "-".repeat((key_w + 1).saturating_sub(display_width(&label)));
        out.push_str(&label);
        out.push_str(&label_dashes);
        out.push('+');
        out.push_str(&val_dashes);
        ensure_within_copy_limit(&out, limit_err)?;
        for (col_idx, val_text) in cells.iter().enumerate() {
            let col_name = &clean_cols[col_idx];
            out.push('\n');
            out.push_str(col_name);
            for _ in 0..key_w.saturating_sub(display_width(col_name)) {
                out.push(' ');
            }
            out.push_str(" | ");
            out.push_str(val_text);
            ensure_within_copy_limit(&out, limit_err)?;
        }
    }
    Ok(out)
}

/// Formats one visible retained row as PostgreSQL `psql \x` expanded display
/// (`-[ RECORD 1 ]-+---...`) bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_row_psql_expanded(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for psql expanded export");
    }
    render_psql_expanded_rows(
        columns,
        &[row],
        "row psql expanded payload exceeds the 1 MiB limit",
    )
}

/// Formats up to `max_rows` visible retained rows as PostgreSQL `psql \x` expanded
/// records (`-[ RECORD 1 ]`, `-[ RECORD 2 ]`, ...) bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_table_psql_expanded(
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for psql expanded export",
        "psql expanded export row limit must be at least 1",
        "no retained rows are available for psql expanded export",
    )?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let out = render_psql_expanded_rows(
        columns,
        &rows[..included],
        "table psql expanded payload exceeds the 1 MiB limit",
    )?;
    Ok((out, included, truncated))
}

fn escape_copy_text_field(raw: &str) -> Result<String, &'static str> {
    if raw.contains('\0') {
        return Err("cell value contains a NUL byte");
    }
    if raw.len() > MAX_COPY_SQL_BYTES {
        return Err("cell value exceeds the 1 MiB limit");
    }
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\x0b' => out.push_str("\\v"),
            other => out.push(other),
        }
    }
    ensure_within_copy_limit(&out, "escaped COPY field exceeds the 1 MiB limit")?;
    Ok(out)
}

fn render_copy_stdin_rows(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    rows: &[&[Cell]],
    limit_err: &'static str,
) -> Result<String, &'static str> {
    let target = format_sql_target(table)?;
    let mut quoted_cols = Vec::with_capacity(columns.len());
    for col in columns {
        if col.is_empty() {
            return Err("column name must not be empty");
        }
        if col.contains('\0') {
            return Err("column name contains a NUL byte");
        }
        quoted_cols.push(quote_identifier(col));
    }

    let mut out = format!("COPY {target} ({}) FROM STDIN;", quoted_cols.join(", "));
    ensure_within_copy_limit(&out, limit_err)?;
    for row in rows {
        out.push('\n');
        for col_idx in 0..columns.len() {
            if col_idx > 0 {
                out.push('\t');
            }
            match row.get(col_idx) {
                Some(Cell::Text(raw)) => out.push_str(&escape_copy_text_field(raw)?),
                Some(Cell::Null) | None => out.push_str("\\N"),
            }
        }
        ensure_within_copy_limit(&out, limit_err)?;
    }
    out.push_str("\n\\.");
    ensure_within_copy_limit(&out, limit_err)?;
    Ok(out)
}

/// Formats one visible retained row as a PostgreSQL `COPY ... FROM STDIN;` text block
/// terminated by `\.`, bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_row_copy_stdin(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    row: &[Cell],
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for COPY export");
    }
    render_copy_stdin_rows(
        table,
        columns,
        &[row],
        "row COPY payload exceeds the 1 MiB limit",
    )
}

/// Formats up to `max_rows` visible retained rows as a PostgreSQL `COPY ... FROM STDIN;`
/// text block terminated by `\.`, bounded by [`MAX_COPY_SQL_BYTES`].
pub fn build_table_copy_stdin(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for COPY export",
        "COPY export row limit must be at least 1",
        "no retained rows are available for COPY export",
    )?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let out = render_copy_stdin_rows(
        table,
        columns,
        &rows[..included],
        "table COPY payload exceeds the 1 MiB limit",
    )?;
    Ok((out, included, truncated))
}

/// The one size refusal of the UPSERT, typed CTE and CREATE TABLE exports.
pub const TABLE_EXPORT_TOO_LARGE: &str = "generated export exceeds the 1 MiB limit";

/// Server types a cast cannot name faithfully: pseudo-types, and types whose
/// input function refuses every value.
const UNCASTABLE_TYPES: [&str; 13] = [
    "record",
    "void",
    "unknown",
    "cstring",
    "anyarray",
    "anycompatiblearray",
    "gtsvector",
    "pg_brin_bloom_summary",
    "pg_brin_minmax_multi_summary",
    "pg_dependencies",
    "pg_mcv_list",
    "pg_ndistinct",
    "pg_node_tree",
];

/// Whether the server writes this type, or array of it, as float text that
/// `extra_float_digits` below 1 rounds. The geometric types are float based.
#[must_use]
pub fn is_float_text_type(name: &str) -> bool {
    matches!(
        name.strip_prefix('_').unwrap_or(name),
        "float4" | "float8" | "point" | "line" | "lseg" | "box" | "path" | "polygon" | "circle"
    )
}

fn export_literal(cell: Option<&Cell>) -> Result<String, &'static str> {
    match cell {
        Some(Cell::Text(raw)) => escape_sql_literal(raw).map_err(|reason| {
            if raw.contains('\0') {
                reason
            } else {
                TABLE_EXPORT_TOO_LARGE
            }
        }),
        Some(Cell::Null) | None => Ok("NULL".to_owned()),
    }
}

fn quote_export_column(column: &str) -> Result<String, &'static str> {
    if column.is_empty() {
        return Err("column name must not be empty");
    }
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    Ok(quote_identifier(column))
}

/// Quotes each server type name, by position, refusing a missing or unusable one.
fn quote_export_types(
    columns: &[String],
    column_types: &[Option<&str>],
) -> Result<Vec<String>, &'static str> {
    const UNAVAILABLE: &str = "column types are unavailable for this result";
    if column_types.len() != columns.len() {
        return Err(UNAVAILABLE);
    }
    let names = column_types
        .iter()
        .map(|name| name.ok_or(UNAVAILABLE))
        .collect::<Result<Vec<_>, _>>()?;
    names
        .into_iter()
        .map(|name| {
            if name.contains('\0') {
                return Err("column type contains a NUL byte");
            }
            // An array type is named after its element with a leading underscore.
            let element = name.strip_prefix('_').unwrap_or(name);
            if name.is_empty() || UNCASTABLE_TYPES.contains(&element) {
                return Err("column type cannot be written as a cast");
            }
            Ok(quote_identifier(name))
        })
        .collect()
}

fn push_export_line(out: &mut String, separator: &str, line: &str) -> Result<(), &'static str> {
    if out.len() + separator.len() + line.len() > MAX_COPY_SQL_BYTES {
        return Err(TABLE_EXPORT_TOO_LARGE);
    }
    out.push_str(separator);
    out.push_str(line);
    Ok(())
}

/// Builds one `INSERT ... ON CONFLICT` statement over up to `max_rows` rows,
/// keyed by the column at `key_col_index`.
///
/// `columns` must already be the target table's column names. The key's
/// uniqueness is not checked against the server.
///
/// # Errors
///
/// Refuses empty input, a NULL or repeated key among the included rows, a NUL
/// byte, and output over [`MAX_COPY_SQL_BYTES`].
pub fn build_table_upsert_sql(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    rows: &[&[Cell]],
    key_col_index: usize,
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for an UPSERT statement");
    }
    if max_rows == 0 {
        return Err("UPSERT row limit must be at least 1");
    }
    if rows.is_empty() {
        return Err("no retained rows are available for an UPSERT statement");
    }
    if key_col_index >= columns.len() {
        return Err("selected key column is unavailable");
    }
    let quoted = columns
        .iter()
        .map(|column| quote_export_column(column))
        .collect::<Result<Vec<_>, _>>()?;
    let target = format_sql_target(table)?;

    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    let mut keys = HashSet::with_capacity(included);
    for row in &rows[..included] {
        let Some(key) = row.get(key_col_index).and_then(Cell::raw) else {
            return Err("key column contains NULL in an included row");
        };
        if !keys.insert(key) {
            return Err("key column has duplicate values in the included rows");
        }
    }

    let mut out = String::new();
    push_export_line(
        &mut out,
        "",
        &format!("INSERT INTO {target} ({})\nVALUES", quoted.join(", ")),
    )?;
    for (number, row) in rows[..included].iter().enumerate() {
        let values = (0..columns.len())
            .map(|index| export_literal(row.get(index)))
            .collect::<Result<Vec<_>, _>>()?;
        let separator = if number == 0 { "\n" } else { ",\n" };
        push_export_line(&mut out, separator, &format!("  ({})", values.join(", ")))?;
    }
    let updates = quoted
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != key_col_index)
        .map(|(_, column)| format!("{column} = EXCLUDED.{column}"))
        .collect::<Vec<_>>();
    let key = &quoted[key_col_index];
    let conflict = if updates.is_empty() {
        format!("ON CONFLICT ({key}) DO NOTHING;")
    } else {
        format!(
            "ON CONFLICT ({key}) DO UPDATE\nSET {};",
            updates.join(",\n    ")
        )
    };
    push_export_line(&mut out, "\n", &conflict)?;
    Ok((out, included, truncated))
}

/// Builds a `VALUES` CTE whose first row casts every cell to the server type at
/// the same position, which fixes the type of the whole column.
///
/// Type names are bare `pg_type` names, so type modifiers are not carried and a
/// domain is reported by the server as its base type.
///
/// # Errors
///
/// Refuses empty input, missing or unusable types, a NUL byte, and output over
/// [`MAX_COPY_SQL_BYTES`].
pub fn build_typed_values_cte(
    columns: &[String],
    column_types: &[Option<&str>],
    rows: &[&[Cell]],
    max_rows: usize,
) -> Result<(String, usize, bool), &'static str> {
    validate_table_copy_inputs(
        columns,
        rows,
        max_rows,
        "no columns are available for a VALUES CTE",
        "VALUES CTE row limit must be at least 1",
        "no retained rows are available for a VALUES CTE",
    )?;
    let types = quote_export_types(columns, column_types)?;
    let quoted: Vec<String> = columns.iter().map(|col| quote_identifier(col)).collect();

    let footer = "\n)\nSELECT *\nFROM sample;";
    let mut out = String::new();
    push_export_line(
        &mut out,
        "",
        &format!("WITH sample ({}) AS (\n    VALUES\n", quoted.join(", ")),
    )?;
    let truncated = rows.len() > max_rows;
    let included = rows.len().min(max_rows);
    for (number, row) in rows[..included].iter().enumerate() {
        let mut values = Vec::with_capacity(columns.len());
        for (index, type_name) in types.iter().enumerate() {
            let value = export_literal(row.get(index))?;
            values.push(if number == 0 {
                format!("{value}::{type_name}")
            } else {
                value
            });
        }
        let separator = if number == 0 { "" } else { ",\n" };
        push_export_line(
            &mut out,
            separator,
            &format!("        ({})", values.join(", ")),
        )?;
    }
    push_export_line(&mut out, "", footer)?;
    Ok((out, included, truncated))
}

/// Builds a `CREATE TABLE` statement for a result's shape: names and bare server
/// types only, with no type modifiers, constraints, defaults or indexes.
///
/// # Errors
///
/// Refuses empty or duplicate names, missing or unusable types, a NUL byte, and
/// output over [`MAX_COPY_SQL_BYTES`].
pub fn build_result_create_table_sql(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    column_types: &[Option<&str>],
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for a CREATE TABLE statement");
    }
    let quoted = columns
        .iter()
        .map(|column| quote_export_column(column))
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen = HashSet::with_capacity(columns.len());
    if !columns.iter().all(|column| seen.insert(column.as_str())) {
        return Err("result has duplicate column names");
    }
    let target = format_sql_target(table)?;
    let types = quote_export_types(columns, column_types)?;

    let mut out = String::new();
    push_export_line(&mut out, "", &format!("CREATE TABLE {target} ("))?;
    for (number, (column, type_name)) in quoted.iter().zip(&types).enumerate() {
        let separator = if number == 0 { "\n" } else { ",\n" };
        push_export_line(&mut out, separator, &format!("    {column} {type_name}"))?;
    }
    push_export_line(&mut out, "\n", ");")?;
    Ok(out)
}

#[cfg(test)]
mod tests;
