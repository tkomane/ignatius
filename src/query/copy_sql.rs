//! Pure query-ready SQL predicate and JSON row builders over retained result cells.
//!
//! Nothing here connects to a database, mutates an editor, or writes to a
//! clipboard. Values are escaped conservatively as PostgreSQL text literals or
//! serialized as compact JSON with explicit bounds and NUL-byte checks.

use crate::query::identifiers::quote_identifier;
use crate::query::value::{Cell, NULL_MARKER, sanitize_for_display};
use std::collections::HashSet;

/// Maximum UTF-8 byte length permitted for generated SQL or JSON copy payloads.
pub const MAX_COPY_SQL_BYTES: usize = 1024 * 1024;

/// Default cap on distinct non-NULL values admitted into a generated `IN (...)` list.
pub const DEFAULT_IN_LIST_MAX_VALUES: usize = 200;

/// Maximum data rows admitted into a copied Markdown table.
pub const MAX_MARKDOWN_COPY_ROWS: usize = 200;

fn ensure_within_copy_limit(payload: &str, message: &'static str) -> Result<(), &'static str> {
    if payload.len() > MAX_COPY_SQL_BYTES {
        Err(message)
    } else {
        Ok(())
    }
}

/// Escapes a raw string into a PostgreSQL single-quoted literal (`'...'`).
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
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\'' {
            out.push_str("''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    if out.len() > MAX_COPY_SQL_BYTES {
        return Err("escaped SQL literal exceeds the 1 MiB limit");
    }
    Ok(out)
}

/// Builds a query-ready `WHERE` clause for one retained result cell.
///
/// Emits `WHERE "col" = 'escaped'` for non-NULL values (including empty
/// strings as `''`) and `WHERE "col" IS NULL` for SQL NULL. Refuses NUL bytes
/// and payloads exceeding 1 MiB.
pub fn build_where_clause(column: &str, cell: &Cell) -> Result<String, &'static str> {
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    let quoted_col = quote_identifier(column);
    let sql = match cell {
        Cell::Null => format!("WHERE {quoted_col} IS NULL"),
        Cell::Text(raw) => {
            let literal = escape_sql_literal(raw)?;
            format!("WHERE {quoted_col} = {literal}")
        }
    };
    if sql.len() > MAX_COPY_SQL_BYTES {
        return Err("generated WHERE clause exceeds the 1 MiB limit");
    }
    Ok(sql)
}

/// Builds a query-ready `"col" IN ('a', 'b', ...)` list over distinct non-NULL
/// values in encounter order, bounded by `max_values`.
///
/// Returns `(sql, count, truncated)`. Refuses cleanly when `max_values == 0`,
/// when 0 non-NULL values exist, when NUL bytes are present, or when the
/// resulting SQL exceeds 1 MiB.
pub fn build_in_list(
    column: &str,
    cells: &[&Cell],
    max_values: usize,
) -> Result<(String, usize, bool), &'static str> {
    if column.contains('\0') {
        return Err("column name contains a NUL byte");
    }
    if max_values == 0 {
        return Err("IN list limit must be at least 1");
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
        return Err("no non-NULL values are available for an IN list");
    }

    let quoted_col = quote_identifier(column);
    let sql = format!("{quoted_col} IN ({})", literals.join(", "));
    if sql.len() > MAX_COPY_SQL_BYTES {
        return Err("generated IN list exceeds the 1 MiB limit");
    }
    Ok((sql, literals.len(), truncated))
}

/// Builds a compact deterministic JSON object for one retained row.
///
/// Distinguishes SQL `NULL` (`null`) from an empty string (`""`) and refuses
/// payloads exceeding 1 MiB.
pub fn build_row_json(columns: &[String], row: &[Cell]) -> Result<String, &'static str> {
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
pub fn build_row_insert(
    table: Option<(Option<&str>, &str)>,
    columns: &[String],
    row: &[Cell],
) -> Result<String, &'static str> {
    if columns.is_empty() {
        return Err("no columns are available for an INSERT statement");
    }
    let target = match table {
        Some((schema, relation)) => {
            if schema.is_some_and(|s| s.contains('\0')) || relation.contains('\0') {
                return Err("table name contains a NUL byte");
            }
            if relation.is_empty() {
                quote_identifier("table_name")
            } else if let Some(schema) = schema.filter(|s| !s.is_empty()) {
                format!(
                    "{}.{}",
                    quote_identifier(schema),
                    quote_identifier(relation)
                )
            } else {
                quote_identifier(relation)
            }
        }
        None => quote_identifier("table_name"),
    };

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

#[cfg(test)]
mod tests;
