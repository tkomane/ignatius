//! Async PostgreSQL metadata and keyset-paginated data browser adapter.
//!
//! Provides read-only column and primary-key inspection against `pg_catalog`
//! (`pg_attribute` and `pg_index`) plus bounded keyset-paginated `SELECT`
//! execution returning both [`ResultSet`] and [`BrowsePage`].

use tokio_postgres::{Client, SimpleQueryMessage};

use crate::crud::{
    BrowsePage, BrowseRequest, KeyReach, KeysetCursor, PageDirection, ROW_ADDRESS, SortAnchor,
    build_browse_sql, cursor_for_row_of,
};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::postgres::error::from_query_error;
use crate::query::identifiers::quote_identifier;
use crate::query::result::ResultSet;
use crate::query::value::{Cell, MAX_RETAINED_VALUE_BYTES, NULL_MARKER};

const COLUMNS_SQL: &str = r#"
SELECT a.attname::text AS column_name
FROM pg_catalog.pg_attribute a
JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = $1
  AND c.relname = $2
  AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
  AND a.attnum > 0
  AND NOT a.attisdropped
ORDER BY a.attnum
"#;

const PRIMARY_KEY_SQL: &str = r#"
SELECT a.attname::text AS column_name
FROM pg_catalog.pg_index i
JOIN pg_catalog.pg_class c ON c.oid = i.indrelid
JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
CROSS JOIN LATERAL pg_catalog.generate_subscripts(i.indkey, 1) AS k(pos)
JOIN pg_catalog.pg_attribute a
  ON a.attrelid = c.oid
 AND a.attnum = i.indkey[k.pos]
WHERE n.nspname = $1
  AND c.relname = $2
  AND i.indisprimary
  AND NOT a.attisdropped
ORDER BY k.pos
"#;

/// A view, or a table stored by some extensions, has no system column `ctid`.
const HAS_CTID_SQL: &str = r#"
SELECT EXISTS (
    SELECT 1
    FROM pg_catalog.pg_attribute a
    JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1
      AND c.relname = $2
      AND a.attname = 'ctid'
      AND a.attnum < 0
) AS has_ctid
"#;

/// Whether a relation has inheritance children, whether one of them can hold NULL in a
/// key column, and whether the role may read the address of a row. PostgreSQL does not
/// enforce NOT NULL on a foreign table. The children of a partitioned table do not count: its primary
/// key spans them all.
const KEY_REACH_SQL: &str = r#"
WITH RECURSIVE child AS (
    SELECT i.inhrelid AS oid
    FROM pg_catalog.pg_inherits i
    JOIN pg_catalog.pg_class c ON c.oid = i.inhparent
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1
      AND c.relname = $2
      AND c.relkind <> 'p'
    UNION
    SELECT i.inhrelid
    FROM pg_catalog.pg_inherits i
    JOIN child ON i.inhparent = child.oid
)
SELECT EXISTS (SELECT 1 FROM child) AS shared,
       EXISTS (
           SELECT 1
           FROM child
           JOIN pg_catalog.pg_class c ON c.oid = child.oid
           JOIN pg_catalog.pg_attribute a ON a.attrelid = child.oid
           WHERE a.attname = ANY($3::text[])
             AND a.attnum > 0
             AND (NOT a.attnotnull OR c.relkind = 'f')
       ) AS nullable,
       COALESCE((
           -- A view has no such columns, and asking about one it lacks is an error.
           SELECT pg_catalog.bool_and(
               pg_catalog.has_column_privilege(c.oid, a.attname::text, 'SELECT'))
           FROM pg_catalog.pg_class c
           JOIN pg_catalog.pg_attribute a
             ON a.attrelid = c.oid
            AND a.attname IN ('tableoid', 'ctid')
           JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
           WHERE n.nspname = $1
             AND c.relname = $2
       ), false) AS addressed
"#;

/// Which of these columns the session prints in a way that does not lead back to
/// the stored value: floats with `extra_float_digits` below 1 (`float4`,
/// `float8`), and `timestamptz` with a time zone abbreviation. A domain, an array,
/// a range, a multirange or a composite type that holds such a type counts as one.
const INEXACT_TEXT_SQL: &str = r#"
WITH RECURSIVE part AS (
    SELECT a.attnum, a.attname, a.atttypid AS oid
    FROM pg_catalog.pg_attribute a
    JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1
      AND c.relname = $2
      AND a.attname = ANY($3::text[])
      AND a.attnum > 0
    UNION
    SELECT part.attnum, part.attname, inner_type.oid
    FROM part
    JOIN pg_catalog.pg_type t ON t.oid = part.oid
    LEFT JOIN pg_catalog.pg_range r ON t.oid IN (r.rngtypid, r.rngmultitypid)
    CROSS JOIN LATERAL (
        VALUES (t.typbasetype), (t.typelem), (r.rngsubtype)
        UNION ALL
        SELECT f.atttypid
        FROM pg_catalog.pg_attribute f
        WHERE f.attrelid = t.typrelid AND f.attnum > 0 AND NOT f.attisdropped
    ) AS inner_type(oid)
    WHERE inner_type.oid <> 0
)
SELECT attname::text AS column_name
FROM part
WHERE (oid IN (700, 701)
        AND pg_catalog.current_setting('extra_float_digits')::integer < 1)
    OR (oid = 1184
        AND pg_catalog.current_setting('DateStyle') NOT LIKE 'ISO%')
ORDER BY attnum
"#;

/// Combined result of a keyset-paginated browse query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowsePageResult {
    /// Structured browse page summary with plain-ASCII renderers.
    pub page: BrowsePage,
    /// Repo-standard retained result set (`Cell::Null` / `Cell::Text`).
    pub result_set: ResultSet,
    /// Exact read-only SQL query submitted to PostgreSQL.
    pub sql: String,
    /// Whether additional rows exist beyond this page in the forward direction.
    pub has_more: bool,
    /// Derived keyset cursor for advancing to the next page, when `has_more` is true.
    pub next_cursor: Option<KeysetCursor>,
    /// Derived keyset cursor for stepping backward to the previous page, when `has_prev` is true.
    pub prev_cursor: Option<KeysetCursor>,
}

/// Inspects a table's visible column names (in `attnum` order) and primary-key
/// column names (in key order).
pub async fn inspect_table_columns_and_pk(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<(Vec<String>, Vec<String>), Diagnostic> {
    if schema.trim().is_empty() || table.trim().is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "schema and table names cannot be empty",
            "inspecting table columns and primary key",
        )
        .next_action("provide non-empty schema and table names"));
    }

    let col_rows = client
        .query(COLUMNS_SQL, &[&schema, &table])
        .await
        .map_err(|err| from_query_error(&err, 1))?;

    if col_rows.is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Query,
            format!("table \"{schema}\".\"{table}\" was not found or has no visible columns"),
            "inspecting table columns and primary key",
        )
        .next_action("verify the schema and table names and your SELECT privileges"));
    }

    let mut columns = Vec::with_capacity(col_rows.len());
    for row in &col_rows {
        let name: String = row.try_get("column_name").map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                format!("column metadata row had unexpected type: {err}"),
                "inspecting table columns",
            )
        })?;
        columns.push(name);
    }

    let pk_rows = client
        .query(PRIMARY_KEY_SQL, &[&schema, &table])
        .await
        .map_err(|err| from_query_error(&err, 2))?;

    let mut pk_columns = Vec::with_capacity(pk_rows.len());
    for row in &pk_rows {
        let name: String = row.try_get("column_name").map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                format!("primary key metadata row had unexpected type: {err}"),
                "inspecting table primary key",
            )
        })?;
        pk_columns.push(name);
    }

    Ok((columns, pk_columns))
}

async fn relation_has_ctid(client: &Client, schema: &str, table: &str) -> Result<bool, Diagnostic> {
    client
        .query_one(HAS_CTID_SQL, &[&schema, &table])
        .await
        .map(|row| row.get("has_ctid"))
        .map_err(|err| from_query_error(&err, 1))
}

/// How many rows one primary key of this relation can name.
async fn key_reach(client: &Client, req: &BrowseRequest) -> Result<KeyReach, Diagnostic> {
    if req.pk_columns.is_empty() {
        return Ok(KeyReach::OneRow);
    }
    let row = client
        .query_one(KEY_REACH_SQL, &[&req.schema, &req.table, &req.pk_columns])
        .await
        .map_err(|err| from_query_error(&err, 1))?;
    Ok(if row.get("shared") {
        KeyReach::Shared {
            nullable: row.get("nullable"),
            addressed: row.get("addressed"),
        }
    } else {
        KeyReach::OneRow
    })
}

/// The condition that finds the row a cursor names.
fn row_condition(cursor: &KeysetCursor) -> String {
    cursor
        .pk_columns
        .iter()
        .zip(&cursor.pk_values)
        .map(|(column, value)| {
            let column = quote_identifier(column);
            value.as_deref().map_or_else(
                || format!("{column} IS NULL"),
                |value| {
                    format!(
                        "{column} = {}",
                        crate::query::identifiers::quote_literal(value)
                    )
                },
            )
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Reads `columns` of at most two rows that match `condition`.
async fn matching_rows(
    client: &Client,
    req: &BrowseRequest,
    columns: &str,
    condition: &str,
) -> Result<Vec<Vec<Option<String>>>, Diagnostic> {
    let sql = format!(
        "SELECT {columns} FROM {}.{} WHERE {condition} LIMIT 2;",
        quote_identifier(&req.schema),
        quote_identifier(&req.table),
    );
    let messages = client
        .simple_query(&sql)
        .await
        .map_err(|err| from_query_error(&err, 1))?;
    Ok(messages
        .iter()
        .filter_map(|message| match message {
            SimpleQueryMessage::Row(row) => Some(
                (0..row.len())
                    .map(|at| row.get(at).map(str::to_owned))
                    .collect(),
            ),
            _ => None,
        })
        .collect())
}

/// Completes a cursor that holds only the key, as `browse --after` can give it, on a
/// relation where several rows can share that key. Refuses when they do.
async fn find_row_address(
    client: &Client,
    req: &mut BrowseRequest,
    reach: KeyReach,
) -> Result<(), Diagnostic> {
    let Some(cursor) = &req.cursor else {
        return Ok(());
    };
    if reach == KeyReach::OneRow
        || cursor.pk_columns != req.pk_columns
        || cursor.pk_values.len() != req.pk_columns.len()
    {
        return Ok(());
    }
    let address = if reach.is_addressed() {
        "tableoid, ctid"
    } else {
        "1"
    };
    let mut rows = matching_rows(client, req, address, &row_condition(cursor)).await?;
    if rows.len() > 1 {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "several rows have the key to continue from",
            "paging through a table with inheritance children",
        )
        .likely_cause("the table and its children each hold a row with this key")
        .next_action(if reach.is_addressed() {
            "pass every value of the cursor that the page printed: the key, tableoid and ctid"
        } else {
            "ask for SELECT on the whole table, or continue from a key that one row has"
        }));
    }
    if reach.is_addressed() {
        // Without a row that has this key, every address lies between its neighbours.
        let address = rows
            .pop()
            .unwrap_or_else(|| ["0", "(0,0)"].map(|value| Some(value.to_owned())).into());
        let columns = reach.row_columns(&req.pk_columns);
        if let Some(cursor) = &mut req.cursor {
            cursor.pk_columns = columns;
            cursor.pk_values.extend(address);
        }
    }
    Ok(())
}

/// How a page or a script writes a key value that is NULL: as the table prints it, as
/// `jq` prints it, and as `jq` joins it.
const NULL_SPELLINGS: [&str; 3] = [NULL_MARKER, "null", ""];

/// Reads NULL where a cursor from the command line has only a spelling of it. The row
/// itself says whether its key is NULL or a text that looks the same.
async fn restore_null_keys(
    client: &Client,
    req: &mut BrowseRequest,
    reach: KeyReach,
) -> Result<(), Diagnostic> {
    let Some(cursor) = &req.cursor else {
        return Ok(());
    };
    let keys = req.pk_columns.len();
    let spelled = |value: &Option<String>| {
        value
            .as_deref()
            .is_some_and(|value| NULL_SPELLINGS.contains(&value))
    };
    if !matches!(
        reach,
        KeyReach::Shared {
            nullable: true,
            addressed: true
        }
    ) || cursor.pk_columns != reach.row_columns(&req.pk_columns)
        || cursor.pk_values.len() != cursor.pk_columns.len()
        || !cursor.pk_values[..keys].iter().any(spelled)
    {
        return Ok(());
    }
    let is_null = req
        .pk_columns
        .iter()
        .map(|column| format!("{} IS NULL", quote_identifier(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let address = KeysetCursor {
        pk_columns: cursor.pk_columns[keys..].to_vec(),
        pk_values: cursor.pk_values[keys..].to_vec(),
        sort: None,
    };
    let rows = matching_rows(client, req, &is_null, &row_condition(&address)).await?;
    let Some(row) = rows.first() else {
        return Err(row_is_gone());
    };
    if let Some(cursor) = &mut req.cursor {
        for (value, is_null) in cursor.pk_values.iter_mut().zip(row) {
            if spelled(value) && is_null.as_deref() == Some("t") {
                *value = None;
            }
        }
    }
    Ok(())
}

fn row_is_gone() -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        "the row to continue from is not in the table",
        "paging through a table",
    )
    .likely_cause("it was changed or deleted, or the value is not the one a page printed")
    .next_action("start again from the first page, or continue from a row that exists")
}

/// Drops a cursor that names several rows, or a row without a key, for a role that
/// cannot read the address of the row.
async fn keep_if_one_row(
    client: &Client,
    req: &BrowseRequest,
    reach: KeyReach,
    cursor: Option<KeysetCursor>,
) -> Result<Option<KeysetCursor>, Diagnostic> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    if reach == KeyReach::OneRow || reach.is_addressed() {
        return Ok(Some(cursor));
    }
    // Without the address, `--after` could not tell a NULL key from a text like it.
    if cursor.pk_values.contains(&None) {
        return Ok(None);
    }
    let rows = matching_rows(client, req, "1", &row_condition(&cursor)).await?;
    Ok((rows.len() < 2).then_some(cursor))
}

/// Refuses to continue from a value that was rounded on its way to the client,
/// because the next page would then skip or repeat rows.
async fn refuse_inexact_cursor(client: &Client, req: &BrowseRequest) -> Result<(), Diagnostic> {
    let mut names: Vec<&str> = req.pk_columns.iter().map(String::as_str).collect();
    names.extend(req.sort_outside_key());
    let inexact = client
        .query(INEXACT_TEXT_SQL, &[&req.schema, &req.table, &names])
        .await
        .map_err(|err| from_query_error(&err, 1))?;
    let Some(row) = inexact.first() else {
        return Ok(());
    };
    let column: String = row.get("column_name");
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        format!("cannot continue from a value of \"{column}\", because this session rounds it"),
        "paging through a table",
    )
    .likely_cause("extra_float_digits is below 1, or DateStyle is not ISO")
    .next_action("reset extra_float_digits and DateStyle for this session or role"))
}

/// Reads the sort value of the row that the cursor names, when the caller knows
/// only its primary key, as `browse --after` does.
async fn read_missing_sort_value(
    client: &Client,
    req: &mut BrowseRequest,
) -> Result<(), Diagnostic> {
    let Some(sort) = req.sort_outside_key().map(str::to_owned) else {
        return Ok(());
    };
    let Some(cursor) = &req.cursor else {
        return Ok(());
    };
    if cursor.sort.is_some() || cursor.pk_values.len() != cursor.pk_columns.len() {
        // A wrong number of values is refused with its own words below.
        return Ok(());
    }
    let condition = row_condition(cursor);
    let rows = matching_rows(client, req, &quote_identifier(&sort), &condition).await?;
    let Some(value) = rows.into_iter().next().and_then(|mut row| row.pop()) else {
        return Err(row_is_gone());
    };
    if let Some(cursor) = &mut req.cursor {
        cursor.sort = Some(SortAnchor {
            column: sort,
            value,
        });
    }
    Ok(())
}

/// Executes a bounded read-only keyset browse query and returns the trimmed page,
/// [`ResultSet`], and derived navigation cursors.
pub async fn browse_table_page(
    client: &Client,
    req: &BrowseRequest,
) -> Result<BrowsePageResult, Diagnostic> {
    let mut effective_req = req.clone();
    if effective_req.columns.is_empty() {
        let (cols, pks) = inspect_table_columns_and_pk(client, &req.schema, &req.table).await?;
        effective_req.columns = cols;
        if effective_req.pk_columns.is_empty() {
            effective_req.pk_columns = pks;
        }
    }

    if effective_req.pk_columns.is_empty() {
        effective_req.has_ctid = relation_has_ctid(client, &req.schema, &req.table).await?;
    }
    let reach = key_reach(client, &effective_req).await?;
    if effective_req.cursor.is_some() {
        refuse_inexact_cursor(client, &effective_req).await?;
        find_row_address(client, &mut effective_req, reach).await?;
        restore_null_keys(client, &mut effective_req, reach).await?;
        read_missing_sort_value(client, &mut effective_req).await?;
    }

    let sql = build_browse_sql(&effective_req, reach)?;
    let page_size = effective_req.effective_page_size();
    let reverse_rows = effective_req.needs_row_reversal();

    let messages = client
        .simple_query(&sql)
        .await
        .map_err(|err| from_query_error(&err, 1))?;

    let mut result_columns: Option<Vec<String>> = None;
    let mut raw_text_rows: Vec<Vec<Option<String>>> = Vec::new();
    let mut raw_cell_rows: Vec<Vec<Cell>> = Vec::new();

    for message in messages {
        match message {
            SimpleQueryMessage::RowDescription(cols) => {
                result_columns = Some(cols.iter().map(|c| c.name().to_owned()).collect());
            }
            SimpleQueryMessage::Row(row) => {
                let mut text_row = Vec::with_capacity(row.len());
                let mut cell_row = Vec::with_capacity(row.len());
                for i in 0..row.len() {
                    let val = row.get(i);
                    let cell = Cell::from_option_bounded(val).map_err(|bytes| {
                        Diagnostic::new(
                            DiagnosticKind::Query,
                            format!(
                                "browsed cell value is {bytes} bytes, exceeding the {MAX_RETAINED_VALUE_BYTES}-byte limit"
                            ),
                            "retaining browsed table row",
                        )
                        .next_action("exclude oversized columns from the projection or stream to export")
                    })?;
                    text_row.push(val.map(str::to_owned));
                    cell_row.push(cell);
                }
                raw_text_rows.push(text_row);
                raw_cell_rows.push(cell_row);
            }
            SimpleQueryMessage::CommandComplete(_) => {}
            _ => {}
        }
    }

    let mut columns = result_columns.unwrap_or_else(|| effective_req.columns.clone());
    let fetched_extra = raw_text_rows.len() > page_size;
    raw_text_rows.truncate(page_size);
    raw_cell_rows.truncate(page_size);

    if reverse_rows {
        raw_text_rows.reverse();
        raw_cell_rows.reverse();
    }

    let (has_more, has_prev) = match effective_req.direction {
        PageDirection::Next => (fetched_extra, effective_req.cursor.is_some()),
        PageDirection::Prev => {
            if effective_req.cursor.is_some() {
                (!raw_text_rows.is_empty(), fetched_extra)
            } else {
                (fetched_extra, false)
            }
        }
    };

    let next_cursor = if has_more {
        raw_text_rows
            .last()
            .and_then(|row| cursor_for_row_of(&effective_req, reach, &columns, row))
    } else {
        None
    };

    let prev_cursor = if has_prev {
        raw_text_rows
            .first()
            .and_then(|row| cursor_for_row_of(&effective_req, reach, &columns, row))
    } else {
        None
    };

    let next_cursor = keep_if_one_row(client, &effective_req, reach, next_cursor).await?;
    let prev_cursor = keep_if_one_row(client, &effective_req, reach, prev_cursor).await?;

    // The address of a row is for the cursor. It is not a column of the table.
    if reach.is_addressed() {
        let shown = columns.len().saturating_sub(ROW_ADDRESS.len());
        columns.truncate(shown);
        raw_text_rows.iter_mut().for_each(|row| row.truncate(shown));
        raw_cell_rows.iter_mut().for_each(|row| row.truncate(shown));
    }

    let mut result_set = ResultSet::new(columns.clone(), page_size);
    // The simple query returns text only; a separate prepare names the types.
    // Without them a reviewed draft treats every column as possibly rounded.
    if let Ok(statement) = client.prepare(&sql).await {
        let _ = result_set.set_column_types(
            statement
                .columns()
                .iter()
                .take(columns.len())
                .map(|column| Some(column.type_().name().to_owned()))
                .collect(),
        );
    }
    for cell_row in raw_cell_rows {
        let _ = result_set.push(cell_row);
    }

    let page = BrowsePage {
        schema: effective_req.schema,
        table: effective_req.table,
        columns,
        pk_columns: effective_req.pk_columns,
        rows: raw_text_rows,
        page_size,
        has_more,
        has_prev,
        next_cursor: next_cursor.clone(),
        prev_cursor: prev_cursor.clone(),
        key_reach: reach,
    };

    Ok(BrowsePageResult {
        page,
        result_set,
        sql,
        has_more,
        next_cursor,
        prev_cursor,
    })
}
