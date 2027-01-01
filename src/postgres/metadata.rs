//! Reading the catalogue.
//!
//! Two rules separate this module from [`crate::postgres::session`]:
//!
//! 1. **Metadata queries use the extended protocol with bound parameters.** User
//!    SQL uses the simple protocol because that preserves the server's own text
//!    rendering, but the simple protocol has no parameter binding, and a schema
//!    or relation name is attacker-controlled input the moment anyone can create
//!    an object. Interpolating one into a catalogue query would be an injection
//!    route straight through our own threat model. Here the shapes are known and
//!    fixed, so binding costs nothing.
//! 2. **Permission is reported, not assumed.** The catalogue is readable by
//!    everyone, so an object can be listed while its contents are not readable.
//!    Each entry carries whether the current role can actually select from it,
//!    and the interface says so rather than failing when the user opens it.
//!
//! Counts are gathered in one grouped query per catalogue rather than one query
//! per schema, so opening the tree on a database with hundreds of schemas is a
//! constant number of round trips.
//!
//! PostgreSQL lists objects as they were when the statement began, but functions
//! such as `pg_get_indexdef`, `pg_relation_size` and `has_schema_privilege` look
//! at the present. They return NULL for an object that was dropped in between,
//! and such an object is left out. Where one raises an error instead, the session
//! reads again (`read_past_drops`).

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::postgres::dropped::read_past_drops;
use crate::postgres::error::from_query_error;
use std::collections::BTreeMap;
use tokio_postgres::Client;

/// A kind of database object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectKind {
    /// An ordinary table.
    Table,
    /// A view.
    View,
    /// A materialized view.
    MaterializedView,
    /// A sequence.
    Sequence,
    /// A foreign table.
    ForeignTable,
    /// A partitioned table.
    PartitionedTable,
    /// A function or procedure.
    Function,
    /// An index.
    Index,
    /// An installed extension.
    Extension,
    /// A column of a relation.
    Column,
}

impl ObjectKind {
    /// The plural noun used for the group that holds objects of this kind.
    #[must_use]
    pub const fn plural(self) -> &'static str {
        match self {
            Self::Table => "tables",
            Self::View => "views",
            Self::MaterializedView => "materialized views",
            Self::Sequence => "sequences",
            Self::ForeignTable => "foreign tables",
            Self::PartitionedTable => "partitioned tables",
            Self::Function => "functions",
            Self::Index => "indexes",
            Self::Extension => "extensions",
            Self::Column => "columns",
        }
    }

    /// The singular noun, used in detail views and messages.
    #[must_use]
    pub const fn singular(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::View => "view",
            Self::MaterializedView => "materialized view",
            Self::Sequence => "sequence",
            Self::ForeignTable => "foreign table",
            Self::PartitionedTable => "partitioned table",
            Self::Function => "function",
            Self::Index => "index",
            Self::Extension => "extension",
            Self::Column => "column",
        }
    }

    /// The `pg_class.relkind` character, for kinds that live in `pg_class`.
    #[must_use]
    pub const fn relkind(self) -> Option<&'static str> {
        match self {
            Self::Table => Some("r"),
            Self::View => Some("v"),
            Self::MaterializedView => Some("m"),
            Self::Sequence => Some("S"),
            Self::ForeignTable => Some("f"),
            Self::PartitionedTable => Some("p"),
            Self::Index => Some("i"),
            Self::Function | Self::Extension | Self::Column => None,
        }
    }

    /// Builds a kind from a `pg_class.relkind` character.
    #[must_use]
    pub fn from_relkind(value: &str) -> Option<Self> {
        match value {
            "r" => Some(Self::Table),
            "v" => Some(Self::View),
            "m" => Some(Self::MaterializedView),
            "S" => Some(Self::Sequence),
            "f" => Some(Self::ForeignTable),
            "p" => Some(Self::PartitionedTable),
            "i" => Some(Self::Index),
            _ => None,
        }
    }

    /// The kinds the object tree shows grouped beneath a schema, in order.
    pub const IN_SCHEMA: &'static [Self] = &[
        Self::Table,
        Self::PartitionedTable,
        Self::View,
        Self::MaterializedView,
        Self::Sequence,
        Self::ForeignTable,
        Self::Function,
    ];
}

/// A schema and how many of each kind of object it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaSummary {
    /// Schema name.
    pub name: String,
    /// Whether the current role may use the schema at all.
    pub usable: bool,
    /// Counts by kind. A kind absent from the map has none.
    pub counts: BTreeMap<ObjectKind, i64>,
}

impl SchemaSummary {
    /// Count for a kind, zero when there are none.
    #[must_use]
    pub fn count(&self, kind: ObjectKind) -> i64 {
        self.counts.get(&kind).copied().unwrap_or(0)
    }

    /// Total objects across every kind shown in the tree.
    #[must_use]
    pub fn total(&self) -> i64 {
        self.counts.values().sum()
    }
}

/// One object inside a schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSummary {
    /// What it is.
    pub kind: ObjectKind,
    /// Schema it lives in.
    pub schema: String,
    /// Object name, exactly as stored.
    pub name: String,
    /// Whether the current role can read it. Listed objects may be unreadable.
    pub readable: bool,
    /// A short detail: a routine's kind and return type, an extension's version.
    pub detail: Option<String>,
}

impl ObjectSummary {
    /// The name qualified and quoted so it is safe to paste into SQL.
    #[must_use]
    pub fn qualified_sql(&self) -> String {
        format!(
            "{}.{}",
            quote_identifier(&self.schema),
            quote_identifier(&self.name)
        )
    }

    /// What the tree says beside the name. A routine that may not be run is still
    /// named as a procedure or an aggregate.
    pub(crate) fn tree_detail(&self) -> Option<std::borrow::Cow<'_, str>> {
        if self.readable {
            return self.detail.as_deref().map(Into::into);
        }
        let kind = self
            .detail
            .as_deref()
            .filter(|_| self.kind == ObjectKind::Function)
            .and_then(|detail| detail.split(", ").next())
            .filter(|kind| !kind.starts_with("returns "));
        Some(kind.map_or("not readable".into(), |kind| {
            format!("{kind}, not readable").into()
        }))
    }
}

/// A column of a relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnInfo {
    /// Column name.
    pub name: String,
    /// Type as PostgreSQL formats it, for example `numeric(12,2)`.
    pub data_type: String,
    /// Whether the column accepts NULL.
    pub nullable: bool,
    /// Whether the column is part of the primary key.
    pub primary_key: bool,
    /// Column default, when one is defined.
    pub default: Option<String>,
    /// Whether an ordinary INSERT must let PostgreSQL generate this value.
    pub requires_default_on_insert: bool,
}

/// The live relation facts required before a result-cell update can be planned.
///
/// The relation name is resolved in the same session that will execute the
/// generated statement. That matters for an unqualified source query: the
/// session's effective `search_path`, not the client's assumptions, decides
/// which relation is addressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRelation {
    /// The schema selected by PostgreSQL.
    pub schema: String,
    /// The relation name exactly as stored by PostgreSQL.
    pub relation: String,
    /// The live relation kind.
    pub kind: ObjectKind,
    /// Whether the current role may select from it.
    pub readable: bool,
    /// Whether the current role may update it.
    pub writable: bool,
    /// Columns and primary-key membership in catalogue order.
    pub columns: Vec<ColumnInfo>,
}

pub use crate::query::identifiers::quote_identifier;

/// Lists schemas the current role may use, with counts by kind.
///
/// System schemas are excluded: they are noise for the job this tool does, and
/// showing them by default would bury the user's own objects.
pub async fn schemas(client: &Client) -> Result<Vec<SchemaSummary>, Diagnostic> {
    const SCHEMAS: &str = "SELECT n.nspname::text AS name, \
         has_schema_privilege(n.oid, 'USAGE') AS usable \
         FROM pg_catalog.pg_namespace n \
         WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
         ORDER BY n.nspname";

    // One grouped query for every relation kind in every schema, rather than a
    // query per schema. Opening the tree costs the same on 3 schemas and 300.
    const RELATION_COUNTS: &str = "SELECT n.nspname::text AS schema, \
         c.relkind::text AS kind, count(*)::int8 AS total \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
           AND c.relkind::text = ANY($1) \
         GROUP BY 1, 2";

    const FUNCTION_COUNTS: &str = "SELECT n.nspname::text AS schema, count(*)::int8 AS total \
         FROM pg_catalog.pg_proc p \
         JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
         WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
         GROUP BY 1";

    let rows = client
        .query(SCHEMAS, &[])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    let mut summaries: Vec<SchemaSummary> = rows
        .iter()
        .filter_map(|row| {
            Some(SchemaSummary {
                name: row.get("name"),
                usable: row.get::<_, Option<bool>>("usable")?,
                counts: BTreeMap::new(),
            })
        })
        .collect();

    let relkinds: Vec<String> = ObjectKind::IN_SCHEMA
        .iter()
        .filter_map(|kind| kind.relkind())
        .map(str::to_owned)
        .collect();

    let counts = client
        .query(RELATION_COUNTS, &[&relkinds])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    for row in counts {
        let schema: String = row.get("schema");
        let kind: String = row.get("kind");
        let total: i64 = row.get("total");
        if let Some(summary) = summaries.iter_mut().find(|s| s.name == schema)
            && let Some(kind) = ObjectKind::from_relkind(&kind)
        {
            summary.counts.insert(kind, total);
        }
    }

    let functions = client
        .query(FUNCTION_COUNTS, &[])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    for row in functions {
        let schema: String = row.get("schema");
        let total: i64 = row.get("total");
        if let Some(summary) = summaries.iter_mut().find(|s| s.name == schema) {
            summary.counts.insert(ObjectKind::Function, total);
        }
    }

    Ok(summaries)
}

/// Lists the objects of one kind inside one schema.
pub async fn objects(
    client: &Client,
    schema: &str,
    kind: ObjectKind,
) -> Result<Vec<ObjectSummary>, Diagnostic> {
    // Every name is bound, never interpolated. A schema called
    // `x'; DROP TABLE orders; --` is just a string that matches nothing.
    const RELATIONS: &str = "SELECT c.relname::text AS name, \
         COALESCE(has_table_privilege(c.oid, 'SELECT'), false) AS readable, \
         obj_description(c.oid, 'pg_class')::text AS comment \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = $1 AND c.relkind::text = $2 \
         ORDER BY c.relname";

    const FUNCTIONS: &str = "SELECT p.proname::text AS name, p.prokind::text AS prokind, \
         pg_get_function_result(p.oid)::text AS returns, \
         COALESCE(has_function_privilege(p.oid, 'EXECUTE'), false) AS readable \
         FROM pg_catalog.pg_proc p \
         JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
         WHERE n.nspname = $1 \
         ORDER BY p.proname";

    let rows = match kind.relkind() {
        Some(relkind) => client
            .query(RELATIONS, &[&schema, &relkind])
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .iter()
            .map(|row| ObjectSummary {
                kind,
                schema: schema.to_owned(),
                name: row.get::<_, String>("name"),
                readable: row.get::<_, Option<bool>>("readable").unwrap_or(false),
                detail: row.get::<_, Option<String>>("comment"),
            })
            .collect(),
        None if kind == ObjectKind::Function => client
            .query(FUNCTIONS, &[&schema])
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .iter()
            .map(|row| ObjectSummary {
                kind,
                schema: schema.to_owned(),
                name: row.get::<_, String>("name"),
                readable: row.get::<_, Option<bool>>("readable").unwrap_or(false),
                detail: routine_detail(
                    row.get::<_, &str>("prokind"),
                    row.get::<_, Option<&str>>("returns"),
                ),
            })
            .collect(),
        None => Vec::new(),
    };

    Ok(rows)
}

/// What the tree says beside a routine. The group is called functions, so every
/// other kind is named, and a procedure returns nothing.
fn routine_detail(prokind: &str, returns: Option<&str>) -> Option<String> {
    let kind = match prokind {
        "p" => Some("procedure".to_owned()),
        "a" => Some("aggregate".to_owned()),
        "w" => Some("window function".to_owned()),
        _ => None,
    };
    let returns = returns.map(|returns| format!("returns {returns}"));
    let parts: Vec<String> = kind.into_iter().chain(returns).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The columns that an import can name, in catalogue order. None when there is no
/// such table, which is for `COPY` to say.
pub(super) async fn import_columns(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<Vec<crate::transfer::header::TargetColumn>, Diagnostic> {
    let rows = client
        .query(
            "SELECT a.attname::text, a.attgenerated <> '' \
             FROM pg_catalog.pg_attribute a \
             JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = $1 AND c.relname = $2 \
               AND c.relkind IN ('r','p','f','v') \
               AND a.attnum > 0 AND NOT a.attisdropped \
             ORDER BY a.attnum",
            &[&schema, &table],
        )
        .await
        .map_err(|err| from_query_error(&err, 1))?;
    Ok(rows
        .iter()
        .map(|row| crate::transfer::header::TargetColumn {
            name: row.get(0),
            generated: row.get(1),
        })
        .collect())
}

/// Lists the columns of a relation, in catalogue order.
pub async fn columns(
    client: &Client,
    schema: &str,
    relation: &str,
) -> Result<Vec<ColumnInfo>, Diagnostic> {
    const COLUMNS: &str = "SELECT a.attname::text AS name, \
         format_type(a.atttypid, a.atttypmod)::text AS data_type, \
         a.attnotnull AS not_null, \
         coalesce(bool_or(i.indisprimary), false) AS primary_key, \
         pg_get_expr(d.adbin, d.adrelid)::text AS default_expression, \
         (a.attgenerated <> '' OR a.attidentity = 'a') AS requires_default_on_insert \
         FROM pg_catalog.pg_attribute a \
         JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         LEFT JOIN pg_catalog.pg_index i \
              ON i.indrelid = c.oid AND i.indisprimary \
              AND a.attnum = ANY(i.indkey[0: i.indnkeyatts - 1]) \
         LEFT JOIN pg_catalog.pg_attrdef d \
              ON d.adrelid = c.oid AND d.adnum = a.attnum \
         WHERE n.nspname = $1 AND c.relname = $2 \
           AND a.attnum > 0 AND NOT a.attisdropped \
         GROUP BY a.attname, a.atttypid, a.atttypmod, a.attnotnull, a.attnum, d.adbin, d.adrelid, \
                  a.attgenerated, a.attidentity \
         ORDER BY a.attnum";

    let rows = client
        .query(COLUMNS, &[&schema, &relation])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    Ok(rows
        .iter()
        .map(|row| ColumnInfo {
            name: row.get::<_, String>("name"),
            data_type: row.get::<_, String>("data_type"),
            nullable: !row.get::<_, bool>("not_null"),
            primary_key: row.get::<_, bool>("primary_key"),
            default: row.get::<_, Option<String>>("default_expression"),
            requires_default_on_insert: row.get::<_, bool>("requires_default_on_insert"),
        })
        .collect())
}

/// Resolves one source relation and reads the permission and key facts needed
/// for a generated cell update.
///
/// Unqualified names follow the session's explicit search path, with its
/// temporary schema first when PostgreSQL searches it implicitly. The `pg_temp`
/// qualifier names that same temporary schema. Names are bound parameters.
pub async fn update_relation(
    client: &Client,
    schema: Option<&str>,
    relation: &str,
) -> Result<UpdateRelation, Diagnostic> {
    let relation_query = format!(
        "SELECT n.nspname::text AS schema, \
         c.relname::text AS relation, c.relkind::text AS relkind, \
         COALESCE(has_table_privilege(c.oid, 'SELECT'), false) AS readable, \
         COALESCE(has_table_privilege(c.oid, 'UPDATE'), false) AS writable, \
         NOT {} AS shares_keys \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relname = $1 \
           AND (($2::text IS NOT NULL AND ( \
                 ($2::text = 'pg_temp' AND n.oid = pg_catalog.pg_my_temp_schema()) \
                 OR ($2::text <> 'pg_temp' AND n.nspname = $2))) \
             OR ($2::text IS NULL AND (n.nspname = ANY(pg_catalog.current_schemas(false)) \
               OR n.oid = pg_catalog.pg_my_temp_schema()))) \
         ORDER BY CASE WHEN $2::text IS NULL THEN \
                      COALESCE(pg_catalog.array_position(pg_catalog.current_schemas(false), n.nspname), 0) \
                      ELSE 0 END, n.nspname \
         LIMIT 1",
        crate::query::update::NO_INHERITANCE_CHILDREN_SQL,
    );

    let schema_value = schema.map(str::to_owned);
    let row = client
        .query_opt(&relation_query, &[&relation, &schema_value])
        .await
        .map_err(|err| from_query_error(&err, 0))?
        .ok_or_else(|| {
            let qualified = schema.map_or_else(
                || format!("unqualified relation {relation:?}"),
                |schema| {
                    format!(
                        "{}.{}",
                        quote_identifier(schema),
                        quote_identifier(relation)
                    )
                },
            );
            Diagnostic::new(
                DiagnosticKind::Query,
                format!("could not resolve {qualified} for a cell update"),
                "reading update target metadata",
            )
            .likely_cause("the relation is gone, outside the session search path, or not visible")
            .next_action("refresh the result and check the relation name and privileges")
        })?;

    let relkind: String = row.get("relkind");
    let kind = ObjectKind::from_relkind(&relkind).ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Query,
            "the selected relation kind cannot be updated from a result cell",
            "reading update target metadata",
        )
        .likely_cause(format!("PostgreSQL reported relkind {relkind:?}"))
        .next_action("edit an ordinary or partitioned table result instead")
    })?;
    let resolved_schema: String = row.get("schema");
    let resolved_relation: String = row.get("relation");
    // A primary key covers one table, and an UPDATE by key also reaches the
    // children. The shown row can be a child's, so ONLY would not be right either.
    if row.get("shares_keys") {
        return Err(Diagnostic::new(
            DiagnosticKind::Query,
            "child tables share keys",
            "reading update target metadata",
        )
        .likely_cause("the table has inheritance children, and its primary key does not cover them")
        .next_action("write UPDATE ONLY yourself, or query the child and edit the cell there"));
    }
    let columns = columns(client, &resolved_schema, &resolved_relation).await?;

    Ok(UpdateRelation {
        schema: resolved_schema,
        relation: resolved_relation,
        kind,
        readable: row.get::<_, Option<bool>>("readable").unwrap_or(false),
        writable: row.get::<_, Option<bool>>("writable").unwrap_or(false),
        columns,
    })
}

pub(crate) const COMPLETION_RELATIONS_SQL: &str = "SELECT n.nspname::text AS schema, \
     c.relname::text AS name, c.relkind::text AS relkind, \
     COALESCE(has_table_privilege(c.oid, 'SELECT'), false) AS readable \
     FROM pg_catalog.pg_class c \
     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
     WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
       AND c.relkind::text = ANY($1) \
     ORDER BY n.nspname, c.relname, c.relkind \
     LIMIT $2";

pub(crate) const COMPLETION_FUNCTIONS_SQL: &str = "SELECT n.nspname::text AS schema, \
     p.proname::text AS name, pg_get_function_result(p.oid)::text AS returns, \
     COALESCE(has_function_privilege(p.oid, 'EXECUTE'), false) AS readable \
     FROM pg_catalog.pg_proc p \
     JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
     WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
     ORDER BY n.nspname, p.proname, p.oid \
     LIMIT $1";

pub(crate) const COMPLETION_COLUMNS_SQL: &str = "SELECT n.nspname::text AS schema, c.relname::text AS relation, \
     a.attname::text AS name, format_type(a.atttypid, a.atttypmod)::text AS data_type, \
     a.attnum::int4 AS position \
     FROM pg_catalog.pg_attribute a \
     JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
     WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
       AND c.relkind::text = ANY($1) \
       AND a.attnum > 0 AND NOT a.attisdropped \
     ORDER BY n.nspname, c.relname, a.attnum \
     LIMIT $2";

/// Reads the relation and function names used by local completion in one
/// bounded snapshot. The query shapes are fixed and every value
/// that comes from the server is returned as data; no identifier is
/// interpolated into catalogue SQL. This is intentionally a separate read from
/// the tree counts: the tree can remain useful if a server role permits one
/// metadata query but not the other, and completion can say which snapshot it
/// actually has.
pub async fn completion_catalog(
    client: &Client,
) -> Result<crate::query::completion::CompletionCatalog, Diagnostic> {
    use crate::query::completion::{
        CatalogColumn, CatalogObject, CatalogObjectKind, CatalogRelation, MAX_CATALOG_COLUMNS,
        MAX_CATALOG_OBJECTS,
    };
    use std::collections::HashMap;

    let relkinds = ["r", "v", "m", "S", "f", "p"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let object_limit = (MAX_CATALOG_OBJECTS + 1) as i64;
    let column_limit = (MAX_CATALOG_COLUMNS + 1) as i64;

    // Run the three catalog queries sequentially on the single connection so a
    // cancel request (`Ctrl+C`) stops the snapshot at the waiting query instead
    // of leaving pipelined sibling queries queued to block behind the same lock.
    let relation_rows = client
        .query(COMPLETION_RELATIONS_SQL, &[&relkinds, &object_limit])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let function_rows = client
        .query(COMPLETION_FUNCTIONS_SQL, &[&object_limit])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let column_rows = client
        .query(COMPLETION_COLUMNS_SQL, &[&relkinds, &column_limit])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    let mut truncated = relation_rows.len() > MAX_CATALOG_OBJECTS
        || function_rows.len() > MAX_CATALOG_OBJECTS
        || column_rows.len() > MAX_CATALOG_COLUMNS;

    let mut objects = Vec::with_capacity(
        relation_rows
            .len()
            .saturating_add(function_rows.len())
            .min(MAX_CATALOG_OBJECTS),
    );
    for row in relation_rows.into_iter().take(MAX_CATALOG_OBJECTS) {
        let Some(kind) = CatalogObjectKind::from_relkind(row.get::<_, &str>("relkind")) else {
            continue;
        };
        objects.push(CatalogObject {
            kind,
            schema: row.get("schema"),
            name: row.get("name"),
            readable: row.get::<_, Option<bool>>("readable").unwrap_or(false),
            detail: None,
        });
    }

    for row in function_rows {
        if objects.len() >= MAX_CATALOG_OBJECTS {
            truncated = true;
            break;
        }
        objects.push(CatalogObject {
            kind: CatalogObjectKind::Function,
            schema: row.get("schema"),
            name: row.get("name"),
            readable: row.get("readable"),
            detail: row
                .get::<_, Option<String>>("returns")
                .map(|returns| format!("returns {returns}")),
        });
    }

    let mut relations = Vec::new();
    let mut relation_positions: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for row in column_rows.into_iter().take(MAX_CATALOG_COLUMNS) {
        let schema: &str = row.get("schema");
        let name: &str = row.get("relation");
        let position = if let Some(position) = relation_positions
            .get(schema)
            .and_then(|positions| positions.get(name))
        {
            *position
        } else {
            let position = relations.len();
            relation_positions
                .entry(schema.to_owned())
                .or_default()
                .insert(name.to_owned(), position);
            relations.push(CatalogRelation {
                schema: schema.to_owned(),
                name: name.to_owned(),
                columns: Vec::new(),
            });
            position
        };
        relations[position].columns.push(CatalogColumn {
            name: row.get("name"),
            data_type: row.get("data_type"),
        });
    }

    Ok(crate::query::completion::CompletionCatalog {
        objects,
        relations,
        truncated,
    })
}

/// Resolves catalogue names and the query backend's temporary names in one
/// server snapshot. The caller holds the idle query connection's SQL gate.
pub(crate) async fn effective_completion_namespace(
    client: &Client,
    names: &[String],
) -> Result<crate::query::completion::EffectiveNamespace, Diagnostic> {
    use crate::query::completion::{
        CatalogColumn, CatalogRelation, EffectiveNamespace, NamespaceRelation,
    };
    use futures_util::StreamExt;
    use std::collections::BTreeSet;

    // Rank every pg_class kind before filtering for column completion. An
    // earlier index or unreadable table still shadows a later readable table.
    // A NULL type modifier avoids invoking a type-specific typmodout function
    // in the user's session merely to display a completion.
    const NAMESPACE: &str = r#"
        WITH namespace_info AS MATERIALIZED (
            SELECT pg_catalog.current_setting('search_path') AS declared_path,
                   pg_catalog.current_schemas(true) AS effective_schemas,
                   pg_catalog.pg_my_temp_schema() AS temporary_schema
        ), namespace_order AS MATERIALIZED (
            SELECT n.oid, p.priority
            FROM namespace_info AS ns
            CROSS JOIN LATERAL pg_catalog.unnest(ns.effective_schemas)
                WITH ORDINALITY AS p(name, priority)
            JOIN pg_catalog.pg_namespace AS n ON n.nspname OPERATOR(pg_catalog.=) p.name
        ), requested(name) AS MATERIALIZED (
            SELECT pg_catalog.unnest($1::pg_catalog.text[])::pg_catalog.name
            UNION
            SELECT c.relname
            FROM pg_catalog.pg_class AS c
            CROSS JOIN namespace_info AS ns
            WHERE c.relnamespace OPERATOR(pg_catalog.=) ns.temporary_schema
        ), winner AS MATERIALIZED (
            SELECT DISTINCT ON (req.name) req.name::pg_catalog.text AS name, c.oid
            FROM requested AS req
            LEFT JOIN (
                pg_catalog.pg_class AS c
                JOIN namespace_order AS p ON p.oid OPERATOR(pg_catalog.=) c.relnamespace
            ) ON c.relname OPERATOR(pg_catalog.=) req.name
            ORDER BY req.name, p.priority NULLS LAST
        )
        SELECT declared_path, NULL::pg_catalog.text AS name,
               NULL::pg_catalog.text AS schema_name, NULL::pg_catalog.int2 AS position,
               NULL::pg_catalog.text AS column_name, NULL::pg_catalog.text AS column_type,
               NULL::pg_catalog.bool AS column_readable
        FROM namespace_info
        UNION ALL
        SELECT NULL, win.name, n.nspname::pg_catalog.text, a.attnum, a.attname::pg_catalog.text,
               CASE WHEN a.attnum IS NOT NULL THEN pg_catalog.format_type(a.atttypid, NULL) END,
               CASE WHEN a.attnum IS NOT NULL THEN
                   pg_catalog.has_column_privilege(c.oid, a.attnum, 'SELECT')
               END
        FROM winner AS win
        LEFT JOIN pg_catalog.pg_class AS c ON c.oid OPERATOR(pg_catalog.=) win.oid
         AND c.relkind OPERATOR(pg_catalog.=) ANY (ARRAY['r','p','v','m','f']::pg_catalog."char"[])
        LEFT JOIN pg_catalog.pg_namespace AS n ON n.oid OPERATOR(pg_catalog.=) c.relnamespace
        LEFT JOIN pg_catalog.pg_attribute AS a ON a.attrelid OPERATOR(pg_catalog.=) c.oid
         AND a.attnum OPERATOR(pg_catalog.>) 0 AND NOT a.attisdropped
        ORDER BY position NULLS FIRST
    "#;

    let rows = client
        .query_raw(NAMESPACE, [&names])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    tokio::pin!(rows);
    let mut declared_path = None;
    let mut relations = BTreeMap::new();
    while let Some(row) = rows.next().await {
        let row = row.map_err(|err| from_query_error(&err, 0))?;
        let Some(name) = row.get::<_, Option<&str>>("name") else {
            declared_path = row.get("declared_path");
            continue;
        };
        let winner = relations.entry(name.to_owned()).or_insert_with(|| {
            row.get::<_, Option<String>>("schema_name")
                .map(|schema| NamespaceRelation {
                    relation: CatalogRelation {
                        schema,
                        name: name.to_owned(),
                        columns: Vec::new(),
                    },
                    selectable_columns: BTreeSet::new(),
                })
        });
        if let Some(winner) = winner
            && let Some(column) = row.get::<_, Option<String>>("column_name")
        {
            if row.get::<_, Option<bool>>("column_readable") == Some(true) {
                winner.selectable_columns.insert(column.clone());
            }
            winner.relation.columns.push(CatalogColumn {
                name: column,
                data_type: row.get("column_type"),
            });
        }
    }
    let declared_path = declared_path.ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Query,
            "PostgreSQL did not report the session search path",
            "reading the completion namespace",
        )
    })?;
    Ok(EffectiveNamespace {
        declared_path,
        relations,
    })
}

/// Lists the indexes on a relation.
pub async fn indexes(
    client: &Client,
    schema: &str,
    relation: &str,
) -> Result<Vec<ObjectSummary>, Diagnostic> {
    const INDEXES: &str = "SELECT ic.relname::text AS name, \
         i.indisunique AS is_unique, i.indisprimary AS is_primary \
         FROM pg_catalog.pg_index i \
         JOIN pg_catalog.pg_class c ON c.oid = i.indrelid \
         JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = $1 AND c.relname = $2 \
         ORDER BY ic.relname";

    let rows = client
        .query(INDEXES, &[&schema, &relation])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    Ok(rows
        .iter()
        .map(|row| {
            let unique: bool = row.get("is_unique");
            let primary: bool = row.get("is_primary");
            ObjectSummary {
                kind: ObjectKind::Index,
                schema: schema.to_owned(),
                name: row.get::<_, String>("name"),
                readable: true,
                detail: Some(if primary {
                    "primary key".to_owned()
                } else if unique {
                    "unique".to_owned()
                } else {
                    "index".to_owned()
                }),
            }
        })
        .collect())
}

/// Where the text of a definition came from.
///
/// The distinction is the honest part: PostgreSQL can render a view, an index
/// and a function exactly as it will execute them, and cannot do that for a
/// table. A table's structure is therefore assembled from the catalogue and
/// labelled as such, so nobody mistakes a description for a `pg_dump` script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefinitionSource {
    /// The server rendered it, through `pg_get_viewdef` and friends.
    Server,
    /// Assembled here from catalogue rows.
    Assembled,
}

impl DefinitionSource {
    /// The sentence shown above the text.
    #[must_use]
    pub const fn note(self) -> &'static str {
        match self {
            Self::Server => "As PostgreSQL renders it.",
            Self::Assembled => {
                "Assembled from the catalogue. A description of the object, not a \
                 script that recreates it."
            }
        }
    }
}

/// An object's definition, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// What the object is.
    pub kind: ObjectKind,
    /// Schema it lives in.
    pub schema: String,
    /// Its name.
    pub name: String,
    /// Where the text came from.
    pub source: DefinitionSource,
    /// The definition itself.
    pub text: String,
    /// What drops the object before `text` makes it again. Empty for an
    /// aggregate, which `text` does not make.
    pub drop_statement: String,
}

impl Definition {
    /// A one-line heading: what this is and what it is called.
    #[must_use]
    pub fn heading(&self) -> String {
        format!(
            "{} {}.{}",
            self.kind.singular(),
            quote_identifier(&self.schema),
            quote_identifier(&self.name)
        )
    }

    /// Returns the definition text optionally prefixed by its `DROP ... IF EXISTS` statement.
    #[must_use]
    pub fn full_script(&self, include_drop: bool) -> String {
        if include_drop && !self.drop_statement.is_empty() {
            format!("{}\n\n{}", self.drop_statement, self.text)
        } else {
            self.text.clone()
        }
    }
}

/// Reads an object's definition.
///
/// Every catalogue lookup binds the schema and the name as parameters, exactly
/// as everywhere else in this module: an object named to break a client that
/// interpolates identifiers must be as safe to inspect as it is to list.
pub async fn definition(client: &Client, object: &ObjectSummary) -> Result<Definition, Diagnostic> {
    let (schema, name) = (object.schema.as_str(), object.name.as_str());
    let mut drop_statement = crate::ddl::canonical_drop_statement(object.kind, schema, name, None);
    let (source, text) = match object.kind {
        ObjectKind::View | ObjectKind::MaterializedView => {
            let rendered = one_text(
                client,
                "SELECT pg_catalog.pg_get_viewdef(c.oid, true)::text AS definition \
                 FROM pg_catalog.pg_class c \
                 JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = $1 AND c.relname = $2",
                schema,
                name,
            )
            .await?;
            let keyword = if object.kind == ObjectKind::MaterializedView {
                "CREATE MATERIALIZED VIEW"
            } else {
                "CREATE OR REPLACE VIEW"
            };
            (
                DefinitionSource::Server,
                format!(
                    "{keyword} {}.{} AS\n{}",
                    quote_identifier(schema),
                    quote_identifier(name),
                    rendered.trim_end()
                ),
            )
        }
        ObjectKind::Index => (
            DefinitionSource::Server,
            one_text(
                client,
                "SELECT pg_catalog.pg_get_indexdef(c.oid)::text AS definition \
                 FROM pg_catalog.pg_class c \
                 JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = $1 AND c.relname = $2",
                schema,
                name,
            )
            .await?,
        ),
        ObjectKind::Function => {
            let (text, drops) = every_overload(client, schema, name).await?;
            drop_statement = drops;
            (DefinitionSource::Server, text)
        }
        ObjectKind::Sequence => (
            DefinitionSource::Assembled,
            assemble_sequence(client, schema, name).await?,
        ),
        ObjectKind::Extension => (
            DefinitionSource::Assembled,
            assemble_extension(client, name).await?,
        ),
        _ => (
            DefinitionSource::Assembled,
            assemble_relation(client, schema, name).await?,
        ),
    };

    Ok(Definition {
        kind: object.kind,
        schema: object.schema.clone(),
        name: object.name.clone(),
        source,
        text,
        drop_statement,
    })
}

/// The definition of every routine with this name.
///
/// The object tree knows a routine by its name alone. Showing one of several
/// overloads could show another than the one meant, so all of them are shown.
/// The second text drops each of them, with the arguments that tell it apart.
async fn every_overload(
    client: &Client,
    schema: &str,
    name: &str,
) -> Result<(String, String), Diagnostic> {
    const OVERLOADS: &str = "SELECT p.prokind::text AS kind, \
             pg_catalog.pg_get_function_identity_arguments(p.oid)::text AS arguments, \
             CASE WHEN p.prokind <> 'a' OR count(*) OVER () = 1 \
                  THEN pg_catalog.pg_get_functiondef(p.oid)::text END AS definition \
             FROM pg_catalog.pg_proc p \
             JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
             WHERE n.nspname = $1 AND p.proname = $2 \
             ORDER BY p.pronargs, 2, p.oid";
    let rows = client
        .query(OVERLOADS, &[&schema, &name])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let mut parts = Vec::with_capacity(rows.len());
    let mut drops = Vec::new();
    for row in &rows {
        let definition: Option<String> = row.get("definition");
        if let Some(definition) = definition {
            let drop = crate::ddl::canonical_drop_statement(
                ObjectKind::Function,
                schema,
                name,
                row.get("arguments"),
            );
            drops.push(if row.get::<_, String>("kind") == "p" {
                drop.replacen("DROP FUNCTION", "DROP PROCEDURE", 1)
            } else {
                drop
            });
            // Each is a statement of its own, so all of them still run as SQL.
            let ending = if rows.len() > 1 { ";" } else { "" };
            parts.push(format!("{}{ending}", definition.trim_end()));
        } else if row.get::<_, String>("kind") == "a" {
            // NULL when the routine was dropped after the statement listed it.
            let arguments = row.get::<_, Option<String>>("arguments");
            parts.push(format!(
                "-- An aggregate takes ({}). PostgreSQL renders no definition of it.",
                crate::query::value::sanitize_for_display(&arguments.unwrap_or_default())
            ));
        }
    }
    let text = match parts.as_slice() {
        [] => return Err(no_definition(schema, name)),
        [only] => only.clone(),
        several => {
            let mut text = format!("-- {} routines have this name.\n", several.len());
            for part in several {
                text.push_str(&format!("\n{part}\n"));
            }
            text
        }
    };
    Ok((text, drops.join("\n")))
}

/// Runs a definition query that returns one text column.
async fn one_text(
    client: &Client,
    statement: &str,
    schema: &str,
    name: &str,
) -> Result<String, Diagnostic> {
    let rows = client
        .query(statement, &[&schema, &name])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    rows.first()
        .and_then(|row| row.get::<_, Option<String>>("definition"))
        .ok_or_else(|| no_definition(schema, name))
}

fn no_definition(schema: &str, name: &str) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Query,
        format!(
            "no definition for {}.{}",
            quote_identifier(schema),
            quote_identifier(name)
        ),
        "reading an object definition",
    )
    .likely_cause("the object is gone, or the role may not see it")
    .next_action("reload the object tree")
}

/// Describes a relation from its columns, constraints and indexes.
///
/// PostgreSQL renders views, indexes and functions itself and does not render
/// tables. Rather than pretend otherwise, this assembles a description in the
/// shape of the statement that would create it, and the panel says where it
/// came from.
async fn assemble_relation(
    client: &Client,
    schema: &str,
    relation: &str,
) -> Result<String, Diagnostic> {
    super::ddl::collect(client, schema, Some(relation))
        .await?
        .objects
        .iter()
        .find(|object| object.category == crate::ddl::DdlCategory::Table)
        .map(|object| object.render_sql(false))
        .ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Query,
                format!(
                    "no table {}.{}",
                    quote_identifier(schema),
                    quote_identifier(relation)
                ),
                "reading an object definition",
            )
            .likely_cause("the object is gone")
            .next_action("reload the object tree")
        })
}

/// Assembles a `CREATE SEQUENCE` statement from `pg_sequence`.
async fn assemble_sequence(
    client: &Client,
    schema: &str,
    sequence: &str,
) -> Result<String, Diagnostic> {
    let rows = client
        .query(
            "SELECT pg_catalog.format_type(s.seqtypid, NULL)::text AS data_type, \
                    s.seqstart AS start_value, \
                    s.seqincrement AS increment_by, \
                    s.seqmin AS min_value, \
                    s.seqmax AS max_value, \
                    s.seqcache AS cache_size, \
                    s.seqcycle AS is_cycled \
             FROM pg_catalog.pg_sequence s \
             JOIN pg_catalog.pg_class c ON c.oid = s.seqrelid \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = $1 AND c.relname = $2",
            &[&schema, &sequence],
        )
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let row = rows.first().ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Query,
            format!(
                "no sequence definition for {}.{}",
                quote_identifier(schema),
                quote_identifier(sequence)
            ),
            "reading a sequence definition",
        )
        .likely_cause("the sequence does not exist, or the role may not see it")
        .next_action("reload the object tree")
    })?;
    Ok(format!(
        "{}\n",
        crate::ddl::format_sequence_ddl(crate::ddl::SequenceDdlSpec {
            schema,
            name: sequence,
            data_type: &row.get::<_, String>("data_type"),
            start_value: row.get::<_, i64>("start_value"),
            increment_by: row.get::<_, i64>("increment_by"),
            min_value: row.get::<_, i64>("min_value"),
            max_value: row.get::<_, i64>("max_value"),
            cache_size: row.get::<_, i64>("cache_size"),
            is_cycled: row.get::<_, bool>("is_cycled"),
        })
    ))
}

/// Assembles a `CREATE EXTENSION` statement from `pg_extension`.
async fn assemble_extension(client: &Client, extension: &str) -> Result<String, Diagnostic> {
    let rows = client
        .query(
            "SELECT e.extname::text AS name, e.extversion::text AS version, n.nspname::text AS schema \
             FROM pg_catalog.pg_extension e \
             JOIN pg_catalog.pg_namespace n ON n.oid = e.extnamespace \
             WHERE e.extname = $1",
            &[&extension],
        )
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let row = rows.first().ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Query,
            format!(
                "no extension definition for {}",
                quote_identifier(extension)
            ),
            "reading an extension definition",
        )
        .likely_cause("the extension is not installed")
        .next_action("reload the object tree")
    })?;
    let ext_schema: String = row.get("schema");
    let ext_version: String = row.get("version");
    Ok(format!(
        "CREATE EXTENSION IF NOT EXISTS {} WITH SCHEMA {} VERSION {};\n",
        quote_identifier(extension),
        quote_identifier(&ext_schema),
        crate::query::identifiers::quote_literal(&ext_version)
    ))
}

/// What an object needs, and what needs it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dependencies {
    /// Objects this one reads from or refers to.
    pub depends_on: Vec<ObjectSummary>,
    /// Objects that read from or refer to this one.
    pub used_by: Vec<ObjectSummary>,
}

impl Dependencies {
    /// Whether nothing was found in either direction.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.depends_on.is_empty() && self.used_by.is_empty()
    }
}

/// Reads what an object depends on and what depends on it.
///
/// Each edge is labelled with the kind of edge it is rather than with a
/// direction: the list the entry appears in already says which way it points,
/// and "reads it" in a list of two directions is a sentence that has to be read
/// twice.
///
/// Two kinds of edge are followed, and the limits are worth stating because a
/// dependency answer people trust must be one they can check:
///
/// - **Rewrite rules**, which is how a view records the relations it reads.
/// - **Foreign keys**, which is how a table records the table it refers to.
///
/// Not followed: dependencies inside function bodies, which PostgreSQL does not
/// record; anything reached only at run time, such as dynamic SQL; and
/// dependencies on types, operators or extensions. What is shown is real. What
/// is missing is not proof of absence, and `docs/` says so where a user reads
/// it.
pub async fn dependencies(
    client: &Client,
    object: &ObjectSummary,
) -> Result<Dependencies, Diagnostic> {
    // A foreign key to a partitioned table has a copy for each partition, on both
    // sides. It is listed once, as it was declared.
    const USED_BY: &str = "SELECT DISTINCT n.nspname::text AS schema, \
         c.relname::text AS name, c.relkind::text AS relkind, \
         'view rule'::text AS reason \
         FROM pg_catalog.pg_depend d \
         JOIN pg_catalog.pg_rewrite r ON r.oid = d.objid \
         JOIN pg_catalog.pg_class c ON c.oid = r.ev_class \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_catalog.pg_class source ON source.oid = d.refobjid \
         JOIN pg_catalog.pg_namespace sn ON sn.oid = source.relnamespace \
         WHERE sn.nspname = $1 AND source.relname = $2 AND c.oid <> source.oid \
         UNION \
         SELECT DISTINCT n.nspname::text, c.relname::text, c.relkind::text, \
         'foreign key'::text \
         FROM pg_catalog.pg_constraint con \
         JOIN pg_catalog.pg_class c ON c.oid = con.conrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_catalog.pg_class ref ON con.confrelid = ref.oid \
           OR con.confrelid IN (SELECT pg_catalog.pg_partition_ancestors(ref.oid)) \
         JOIN pg_catalog.pg_namespace rn ON rn.oid = ref.relnamespace \
         WHERE con.contype = 'f' AND con.conparentid = 0 \
           AND rn.nspname = $1 AND ref.relname = $2 \
         ORDER BY 1, 2";

    const DEPENDS_ON: &str = "SELECT DISTINCT n.nspname::text AS schema, \
         c.relname::text AS name, c.relkind::text AS relkind, \
         'view rule'::text AS reason \
         FROM pg_catalog.pg_depend d \
         JOIN pg_catalog.pg_rewrite r ON r.oid = d.objid \
         JOIN pg_catalog.pg_class source ON source.oid = r.ev_class \
         JOIN pg_catalog.pg_namespace sn ON sn.oid = source.relnamespace \
         JOIN pg_catalog.pg_class c ON c.oid = d.refobjid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE sn.nspname = $1 AND source.relname = $2 AND c.oid <> source.oid \
         UNION \
         SELECT DISTINCT rn.nspname::text, ref.relname::text, ref.relkind::text, \
         'foreign key'::text \
         FROM pg_catalog.pg_constraint con \
         JOIN pg_catalog.pg_class c ON c.oid = con.conrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_catalog.pg_class ref ON ref.oid = con.confrelid \
         JOIN pg_catalog.pg_namespace rn ON rn.oid = ref.relnamespace \
         WHERE con.contype = 'f' AND n.nspname = $1 AND c.relname = $2 \
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint whole \
                           WHERE whole.oid = con.conparentid \
                             AND whole.conrelid = con.conrelid) \
         ORDER BY 1, 2";

    let (schema, name) = (object.schema.as_str(), object.name.as_str());
    Ok(Dependencies {
        used_by: related(client, USED_BY, schema, name).await?,
        depends_on: related(client, DEPENDS_ON, schema, name).await?,
    })
}

/// Runs one dependency query and shapes its rows as objects.
async fn related(
    client: &Client,
    statement: &str,
    schema: &str,
    name: &str,
) -> Result<Vec<ObjectSummary>, Diagnostic> {
    let rows = client
        .query(statement, &[&schema, &name])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    Ok(rows
        .iter()
        .map(|row| {
            let relkind: String = row.get("relkind");
            ObjectSummary {
                kind: ObjectKind::from_relkind(&relkind).unwrap_or(ObjectKind::Table),
                schema: row.get::<_, String>("schema"),
                name: row.get::<_, String>("name"),
                readable: true,
                detail: Some(row.get::<_, String>("reason")),
            }
        })
        .collect())
}

/// Lists installed extensions.
pub async fn extensions(client: &Client) -> Result<Vec<ObjectSummary>, Diagnostic> {
    const EXTENSIONS: &str = "SELECT e.extname::text AS name, \
         e.extversion::text AS version, n.nspname::text AS schema \
         FROM pg_catalog.pg_extension e \
         JOIN pg_catalog.pg_namespace n ON n.oid = e.extnamespace \
         ORDER BY e.extname";

    let rows = client
        .query(EXTENSIONS, &[])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    Ok(rows
        .iter()
        .map(|row| ObjectSummary {
            kind: ObjectKind::Extension,
            schema: row.get::<_, String>("schema"),
            name: row.get::<_, String>("name"),
            readable: true,
            detail: Some(format!("version {}", row.get::<_, String>("version"))),
        })
        .collect())
}

/// Reads the live schema and foreign-key relationship graph from `pg_catalog`
/// for ER diagram rendering (`026-schema-er-diagrams`).
pub async fn schema_graph(
    client: &Client,
    schema: Option<&str>,
) -> Result<crate::diagram::SchemaGraph, Diagnostic> {
    if let Some(name) = schema {
        require_user_schema(client, name, "reading a schema for its diagram").await?;
    }
    use crate::diagram::{Cardinality, DiagramColumn, DiagramTable, ForeignKeyEdge, SchemaGraph};

    const COLUMNS_QUERY: &str = DIAGRAM_COLUMNS_QUERY;
    const FK_QUERY: &str = DIAGRAM_FK_QUERY;

    let col_rows = client
        .query(COLUMNS_QUERY, &[&schema])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let fk_rows = client
        .query(FK_QUERY, &[&schema])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    let mut edges: Vec<ForeignKeyEdge> = Vec::with_capacity(fk_rows.len());
    let mut fk_columns: std::collections::BTreeSet<(String, String, String)> =
        std::collections::BTreeSet::new();

    for row in &fk_rows {
        let constraint_name: String = row.get("constraint_name");
        let source_schema: String = row.get("source_schema");
        let source_table: String = row.get("source_table");
        let source_columns: Vec<String> = row.get("source_columns");
        let target_schema: String = row.get("target_schema");
        let target_table: String = row.get("target_table");
        let target_columns: Vec<String> = row.get("target_columns");
        let is_one_to_one: bool = row.get("is_one_to_one");
        let is_nullable: bool = row.get("is_nullable");

        for col in &source_columns {
            fk_columns.insert((source_schema.clone(), source_table.clone(), col.clone()));
        }

        edges.push(ForeignKeyEdge {
            constraint_name,
            source_schema,
            source_table,
            source_columns,
            target_schema,
            target_table,
            target_columns,
            cardinality: if is_one_to_one {
                Cardinality::OneToOne
            } else {
                Cardinality::OneToMany
            },
            nullable: is_nullable,
        });
    }

    let mut tables: Vec<DiagramTable> = Vec::new();
    for row in &col_rows {
        let tbl_schema: String = row.get("schema");
        let tbl_name: String = row.get("table_name");
        if tables
            .last()
            .is_none_or(|last| last.schema != tbl_schema || last.name != tbl_name)
        {
            tables.push(DiagramTable {
                schema: tbl_schema.clone(),
                name: tbl_name.clone(),
                columns: Vec::new(),
            });
        }
        let col_name: Option<String> = row.get("column_name");
        if let Some(col_name) = col_name {
            let data_type: Option<String> = row.get("data_type");
            let nullable: Option<bool> = row.get("nullable");
            let is_pk: bool = row.get("is_pk");
            let is_unique: bool = row.get("is_unique");
            let is_fk = fk_columns.contains(&(tbl_schema, tbl_name, col_name.clone()));
            if let Some(last) = tables.last_mut() {
                last.columns.push(DiagramColumn {
                    name: col_name,
                    data_type: data_type.unwrap_or_else(|| "unknown".to_owned()),
                    is_primary_key: is_pk,
                    is_foreign_key: is_fk,
                    is_unique,
                    nullable: nullable.unwrap_or(true),
                });
            }
        }
    }

    let kept: std::collections::BTreeSet<(String, String)> = tables
        .iter()
        .map(|t| (t.schema.clone(), t.name.clone()))
        .collect();
    edges.retain(|e| {
        kept.contains(&(e.source_schema.clone(), e.source_table.clone()))
            && kept.contains(&(e.target_schema.clone(), e.target_table.clone()))
    });

    Ok(SchemaGraph {
        tables,
        edges,
        truncated_from: None,
    }
    .bounded())
}

/// Generates a deterministic [`crate::ddl::DdlBundle`] for either one named object
/// (`object = Some(...)`) or all user objects in `schema` (`027-deep-catalog-and-ddl-generator`).
///
/// The session must be in a transaction. Every name in the script has its
/// schema, so it means the same under any `search_path`.
pub async fn generate_ddl(
    client: &Client,
    schema: &str,
    object: Option<&str>,
) -> Result<crate::ddl::DdlBundle, Diagnostic> {
    require_schema(client, schema, "generating DDL").await?;
    set_catalogue_path(client, &[]).await?;
    let bundle = super::ddl::collect(client, schema, object).await?;
    let Some(name) = object.filter(|_| bundle.objects.is_empty()) else {
        return Ok(bundle);
    };
    let qualified = format!("{}.{}", quote_identifier(schema), quote_identifier(name));
    if !bundle.not_written.is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Query,
            format!("ddl does not write {}", bundle.not_written.join(", ")),
            "generating object DDL",
        )
        .next_action("use `ignatius backup` for a copy that holds it"));
    }
    Err(Diagnostic::new(
        DiagnosticKind::Query,
        format!("no DDL definition found for {qualified}"),
        "generating object DDL",
    )
    .likely_cause("the object does not exist in that schema, or the role may not see it")
    .next_action("check the schema and object name with ignatius query or the object tree"))
}

/// Reads the live server activity, lock contention (`pg_blocking_pids` / `pg_locks`),
/// and database health metrics (`pg_stat_database`) for the Server Activity & Locks
/// Dashboard (`029-server-activity-and-locks-dashboard`).
pub async fn server_activity(
    client: &Client,
) -> Result<crate::activity::ServerActivitySnapshot, Diagnostic> {
    use crate::activity::{BackendProcess, DatabaseHealthMetrics, ServerActivitySnapshot};

    const DB_STATS_QUERY: &str = "SELECT \
         d.datname::text AS database, \
         COALESCE(d.numbackends, 0)::bigint AS active_connections, \
         COALESCE(d.xact_commit, 0)::bigint AS xact_commit, \
         COALESCE(d.xact_rollback, 0)::bigint AS xact_rollback, \
         CASE \
             WHEN COALESCE(d.blks_hit, 0) + COALESCE(d.blks_read, 0) = 0 THEN 10000::bigint \
             ELSE ((COALESCE(d.blks_hit, 0)::numeric * 10000) / (COALESCE(d.blks_hit, 0) + COALESCE(d.blks_read, 0)))::bigint \
         END AS cache_hit_bps, \
         COALESCE(d.deadlocks, 0)::bigint AS deadlocks, \
         COALESCE(d.temp_bytes, 0)::bigint AS temp_bytes \
         FROM pg_catalog.pg_stat_database d \
         WHERE d.datname = pg_catalog.current_database()";

    // PostgreSQL gives a session of another role without its `backend_type` or
    // anything it does. Only a session with a database and a role is listed
    // then, which leaves out the server's own processes.
    const ACTIVITY_QUERY: &str = "SELECT \
         a.pid AS pid, \
         pg_catalog.to_char(a.backend_start AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') AS backend_start, \
         pg_catalog.to_char(a.query_start AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') AS query_start, \
         COALESCE(a.datname::text, '-') AS database, \
         COALESCE(a.usename::text, 'system') AS username, \
         COALESCE(a.application_name::text, '') AS application_name, \
         COALESCE(pg_catalog.host(a.client_addr)::text, \
             CASE WHEN a.backend_type IS NULL THEN 'unknown' ELSE 'local' END) AS client_addr, \
         COALESCE(a.state::text, 'unknown') AS state, \
         a.wait_event_type::text AS wait_event_type, \
         a.wait_event::text AS wait_event, \
         CASE \
             WHEN COALESCE(a.query_start, a.backend_start) IS NULL THEN NULL \
             ELSE GREATEST(0, (EXTRACT(EPOCH FROM (pg_catalog.clock_timestamp() - COALESCE(a.query_start, a.backend_start))) * 1000)::bigint) \
         END AS query_age_ms, \
         CASE \
             WHEN a.xact_start IS NULL THEN NULL \
             ELSE GREATEST(0, (EXTRACT(EPOCH FROM (pg_catalog.clock_timestamp() - a.xact_start)) * 1000)::bigint) \
         END AS xact_age_ms, \
         COALESCE(a.query::text, '') AS query, \
         COALESCE(pg_catalog.pg_blocking_pids(a.pid), ARRAY[]::integer[]) AS blocked_by, \
         ( \
             SELECT l.mode::text || ' on ' || COALESCE(c.relname::text, l.locktype::text) \
             FROM pg_catalog.pg_locks l \
             LEFT JOIN pg_catalog.pg_class c ON c.oid = l.relation \
             WHERE l.pid = a.pid \
               AND (NOT l.granted OR l.mode IN ('AccessExclusiveLock', 'ExclusiveLock', 'ShareRowExclusiveLock', 'RowExclusiveLock')) \
             ORDER BY l.granted ASC, l.mode DESC \
             LIMIT 1 \
         ) AS lock_summary, \
         (a.pid = pg_catalog.pg_backend_pid()) AS is_self \
         FROM pg_catalog.pg_stat_activity a \
         WHERE (a.backend_type = 'client backend' \
                OR (a.backend_type IS NULL AND a.datid IS NOT NULL AND a.usesysid IS NOT NULL)) \
           AND (a.datname IS NULL OR a.datname = pg_catalog.current_database()) \
         ORDER BY a.pid";

    let db_rows = client
        .query(DB_STATS_QUERY, &[])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let metrics = db_rows
        .first()
        .map_or_else(DatabaseHealthMetrics::default, |row| {
            DatabaseHealthMetrics {
                database: row.get("database"),
                active_connections: row.get("active_connections"),
                xact_commit: row.get("xact_commit"),
                xact_rollback: row.get("xact_rollback"),
                cache_hit_bps: row.get("cache_hit_bps"),
                deadlocks: row.get("deadlocks"),
                temp_bytes: row.get("temp_bytes"),
            }
        });

    let act_rows = client
        .query(ACTIVITY_QUERY, &[])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    let mut backends = Vec::with_capacity(act_rows.len());
    for row in &act_rows {
        backends.push(BackendProcess {
            pid: row.get("pid"),
            backend_start: row.get("backend_start"),
            query_start: row.get("query_start"),
            database: row.get("database"),
            username: row.get("username"),
            application_name: row.get("application_name"),
            client_addr: row.get("client_addr"),
            state: row.get("state"),
            wait_event_type: row.get("wait_event_type"),
            wait_event: row.get("wait_event"),
            query_age_ms: row.get("query_age_ms"),
            xact_age_ms: row.get("xact_age_ms"),
            query: row.get("query"),
            blocked_by: row.get("blocked_by"),
            lock_summary: row.get("lock_summary"),
            is_self: row.get("is_self"),
        });
    }

    Ok(ServerActivitySnapshot {
        metrics,
        backends,
        truncated_from: None,
    }
    .bounded())
}

/// Reads the live roles (`pg_roles`, `pg_auth_members`), table Row-Level Security
/// posture and policies (`pg_class`, `pg_policy`), and table and column privilege
/// grants (`pg_class.relacl`, `pg_attribute.attacl`) for the Roles, Privileges, & RLS Auditor
/// (`031-roles-privileges-and-rls-auditor`).
pub async fn security_audit(
    client: &Client,
    schema: Option<&str>,
) -> Result<crate::audit::SecurityAuditSnapshot, Diagnostic> {
    if let Some(name) = schema {
        require_user_schema(client, name, "auditing a schema").await?;
    }
    use crate::audit::{
        RlsPolicyEntry, RoleAuditEntry, SecurityAuditSnapshot, TableGrantEntry, TableRlsAudit,
    };

    const ROLES_QUERY: &str = "SELECT \
         r.rolname::text AS name, \
         r.rolsuper AS is_superuser, \
         r.rolcanlogin AS can_login, \
         r.rolcreatedb AS can_create_db, \
         r.rolcreaterole AS can_create_role, \
         r.rolinherit AS inherit, \
         r.rolbypassrls AS bypass_rls, \
         r.rolconnlimit AS connection_limit, \
         ARRAY( \
             SELECT g.rolname::text \
             FROM pg_catalog.pg_auth_members m \
             JOIN pg_catalog.pg_roles g ON g.oid = m.roleid \
             WHERE m.member = r.oid \
             ORDER BY g.rolname \
         ) AS member_of \
         FROM pg_catalog.pg_roles r \
         WHERE r.rolname !~ '^pg_' \
         ORDER BY r.rolname";

    const TABLES_RLS_QUERY: &str = AUDIT_TABLES_RLS_QUERY;
    const POLICIES_QUERY: &str = AUDIT_POLICIES_QUERY;
    const GRANTS_QUERY: &str = AUDIT_GRANTS_QUERY;

    let role_rows = client
        .query(ROLES_QUERY, &[])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let mut roles = Vec::with_capacity(role_rows.len());
    for row in &role_rows {
        roles.push(RoleAuditEntry {
            name: row.get("name"),
            is_superuser: row.get("is_superuser"),
            can_login: row.get("can_login"),
            can_create_db: row.get("can_create_db"),
            can_create_role: row.get("can_create_role"),
            inherit: row.get("inherit"),
            bypass_rls: row.get("bypass_rls"),
            connection_limit: row.get("connection_limit"),
            member_of: row.get("member_of"),
        });
    }

    let tbl_rows = client
        .query(TABLES_RLS_QUERY, &[&schema])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let pol_rows = client
        .query(POLICIES_QUERY, &[&schema])
        .await
        .map_err(|err| from_query_error(&err, 0))?;

    let mut policies_by_table: std::collections::BTreeMap<(String, String), Vec<RlsPolicyEntry>> =
        std::collections::BTreeMap::new();
    for row in &pol_rows {
        let s: String = row.get("schema");
        let t: String = row.get("table_name");
        policies_by_table
            .entry((s.clone(), t.clone()))
            .or_default()
            .push(RlsPolicyEntry {
                schema: s,
                table: t,
                policy_name: row.get("policy_name"),
                permissive: row.get("permissive"),
                command: row.get("command"),
                roles: row.get("roles"),
                using_expr: row.get("using_expr"),
                with_check_expr: row.get("with_check_expr"),
            });
    }

    let mut tables = Vec::with_capacity(tbl_rows.len());
    for row in &tbl_rows {
        let s: String = row.get("schema");
        let t: String = row.get("table_name");
        let policies = policies_by_table
            .remove(&(s.clone(), t.clone()))
            .unwrap_or_default();
        tables.push(TableRlsAudit {
            schema: s,
            table: t,
            owner: row.get("owner"),
            rls_enabled: row.get("rls_enabled"),
            rls_forced: row.get("rls_forced"),
            policies,
        });
    }

    let grant_rows = client
        .query(GRANTS_QUERY, &[&schema])
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let mut grants = Vec::with_capacity(grant_rows.len());
    for row in &grant_rows {
        grants.push(TableGrantEntry {
            schema: row.get("schema"),
            table: row.get("table_name"),
            grantee: row.get("grantee"),
            privileges: row.get("privileges"),
            grantable: row.get("grantable"),
        });
    }

    Ok(SecurityAuditSnapshot {
        roles,
        tables,
        grants,
        truncated: false,
    }
    .bounded())
}

/// Refuses a schema that does not exist. Read as empty, it would make every object
/// of the other side a difference, and a report on it would look like a clean one.
pub(super) async fn require_schema(
    client: &Client,
    schema: &str,
    attempted: &str,
) -> Result<(), Diagnostic> {
    let row = client
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1), \
                    pg_catalog.current_database()::text",
            &[&schema],
        )
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    if row.get(0) {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        format!(
            "schema {} does not exist in database {}",
            quote_identifier(schema),
            quote_identifier(row.get(1))
        ),
        attempted,
    )
    .likely_cause("the name is misspelled, or it is in another database")
    .next_action("check the name; upper and lower case matter"))
}

/// [`require_schema`] for a report that leaves PostgreSQL's own schemas out. Their
/// names are reserved, so an empty report on one would only look like a clean one.
pub(super) async fn require_user_schema(
    client: &Client,
    schema: &str,
    attempted: &str,
) -> Result<(), Diagnostic> {
    require_schema(client, schema, attempted).await?;
    if schema != "information_schema" && !schema.starts_with("pg_") {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        format!(
            "schema {} belongs to PostgreSQL, and this report does not cover it",
            quote_identifier(schema)
        ),
        attempted,
    )
    .next_action("name one of your own schemas, or leave the schema out to cover all of them"))
}

/// Limits name lookup to `path` until the transaction ends, so that the server
/// writes every other schema's objects with their schema. Temporary tables come
/// last, or one of them would hide a table of the same name.
async fn set_catalogue_path(client: &Client, path: &[&str]) -> Result<(), Diagnostic> {
    let mut names: Vec<String> = path.iter().map(|schema| quote_identifier(schema)).collect();
    names.push("pg_temp".to_owned());
    client
        .execute(
            "SELECT pg_catalog.set_config('search_path', $1, true)",
            &[&names.join(", ")],
        )
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    Ok(())
}

/// The columns of one relation, or of every relation in a schema, by relation.
pub(super) async fn column_definitions(
    client: &Client,
    schema: &str,
    relation: Option<&str>,
) -> Result<std::collections::BTreeMap<String, Vec<ColumnRow>>, Diagnostic> {
    use crate::migration::{ColumnDef, GeneratedDef, IdentityDef, SequenceOptions};

    let rows = client
        .query(
            "SELECT c.relname::text AS relation, \
                    a.attname::text AS name, \
                    pg_catalog.format_type(a.atttypid, a.atttypmod) || \
                        CASE WHEN a.attcollation NOT IN (0, t.typcollation) \
                             THEN ' COLLATE ' || a.attcollation::pg_catalog.regcollation::text \
                             ELSE '' END AS data_type, \
                    NOT a.attnotnull AS is_nullable, \
                    pg_catalog.pg_get_expr(d.adbin, d.adrelid) AS expression, \
                    a.attgenerated::text AS generated, \
                    a.attidentity::text AS identity, \
                    a.attislocal AS is_local, \
                    pg_catalog.format_type(s.seqtypid, NULL) AS seq_type, \
                    s.seqstart, s.seqincrement, s.seqmin, s.seqmax, s.seqcache, s.seqcycle, \
                    EXISTS (SELECT 1 FROM pg_catalog.pg_index i \
                            WHERE i.indrelid = c.oid AND i.indisprimary \
                              AND a.attnum = ANY (i.indkey)) AS is_pk \
             FROM pg_catalog.pg_class c \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             JOIN pg_catalog.pg_attribute a \
               ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
             JOIN pg_catalog.pg_type t ON t.oid = a.atttypid \
             LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum \
             LEFT JOIN (pg_catalog.pg_depend dep \
                        JOIN pg_catalog.pg_sequence s ON s.seqrelid = dep.objid) \
               ON a.attidentity <> '' AND dep.deptype = 'i' \
              AND dep.classid = 'pg_catalog.pg_class'::pg_catalog.regclass \
              AND dep.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass \
              AND dep.refobjid = c.oid AND dep.refobjsubid = a.attnum \
             WHERE n.nspname = $1 AND ($2::text IS NULL OR c.relname::text = $2) \
               AND c.relkind IN ('r', 'p', 'f') \
             ORDER BY c.relname, a.attnum",
            &[&schema, &relation],
        )
        .await
        .map_err(|err| from_query_error(&err, 0))?;
    let mut found = std::collections::BTreeMap::<String, Vec<ColumnRow>>::new();
    for row in &rows {
        let expression: Option<String> = row.get("expression");
        let kind: String = row.get("generated");
        let (default_expr, generated) = match kind.as_str() {
            "" => (expression, None),
            kind => (
                None,
                expression.map(|expression| GeneratedDef {
                    expression,
                    stored: kind == "s",
                }),
            ),
        };
        let identity: String = row.get("identity");
        let sequence: Option<String> = row.get("seq_type");
        let identity = sequence.map(|data_type| IdentityDef {
            always: identity == "a",
            options: SequenceOptions {
                data_type,
                start: row.get("seqstart"),
                increment: row.get("seqincrement"),
                min: row.get("seqmin"),
                max: row.get("seqmax"),
                cache: row.get("seqcache"),
                cycle: row.get("seqcycle"),
            },
        });
        found
            .entry(row.get("relation"))
            .or_default()
            .push(ColumnRow {
                is_local: row.get("is_local"),
                column: ColumnDef {
                    name: row.get("name"),
                    data_type: row.get("data_type"),
                    is_nullable: row.get("is_nullable"),
                    default_expr,
                    identity,
                    generated,
                    is_pk: row.get("is_pk"),
                },
            });
    }
    Ok(found)
}

/// One column as [`column_definitions`] reads it.
pub(super) struct ColumnRow {
    pub(super) column: crate::migration::ColumnDef,
    /// Whether the relation defines the column itself and does not only inherit it.
    pub(super) is_local: bool,
}

/// Reads tables, columns, constraints, indexes and sequences of one schema from
/// `pg_catalog` for schema diffing and migrations (`030-visual-schema-designer-and-migrations`).
///
/// The session must be in a transaction. Definitions name objects of `schema`,
/// and those of `beside` that `schema` does not hide, without their schema, so
/// that two schemas with other names can be compared.
pub async fn schema_snapshot(
    client: &Client,
    schema: &str,
    beside: Option<&str>,
) -> Result<crate::migration::SchemaSnapshot, Diagnostic> {
    use crate::migration::{
        ConstraintDef, ConstraintKind, IndexDef, SchemaSnapshot, SequenceDef, SequenceOptions,
        TableDef,
    };

    const TABLES_QUERY: &str = "SELECT c.relname::text AS table_name, \
         pg_catalog.pg_get_partkeydef(c.oid) AS partition_key, \
         ARRAY(SELECT member.relid::text FROM pg_catalog.pg_partition_tree(c.oid) member \
               WHERE c.relkind = 'p' AND member.level > 0 ORDER BY 1) AS partitions, \
         (c.relkind = 'f' OR c.relispartition OR c.reloftype <> 0 \
          OR EXISTS (SELECT 1 FROM pg_catalog.pg_inherits h WHERE h.inhrelid = c.oid) \
          OR EXISTS (SELECT 1 FROM pg_catalog.pg_depend e \
                     WHERE e.classid = 'pg_catalog.pg_class'::pg_catalog.regclass \
                       AND e.objid = c.oid AND e.deptype = 'e')) AS left_out \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relkind IN ('r', 'p', 'f') AND n.nspname = $1 \
         ORDER BY c.relname";

    // A NOT NULL constraint has a row of its own from PostgreSQL 18 on; the
    // column says the same on every version. A constraint with a parent is made
    // by PostgreSQL together with that parent. One that was dropped since the
    // transaction began is left out first, because writing its definition fails.
    const CONSTRAINTS_QUERY: &str = "SELECT c.relname::text AS table_name, \
         con.conname::text AS constraint_name, \
         con.contype::text AS constraint_type, \
         pg_catalog.pg_get_constraintdef(con.oid)::text AS definition, \
         ARRAY(SELECT a.attname::text FROM pg_catalog.pg_attribute a \
               WHERE a.attrelid = con.conrelid AND a.attnum = ANY (con.conkey)) AS columns, \
         (SELECT i.relname::text FROM pg_catalog.pg_class i \
          WHERE con.contype = 'f' AND i.oid = con.conindid \
            AND i.relnamespace = c.relnamespace) AS relies_on \
         FROM pg_catalog.pg_constraint con \
         JOIN pg_catalog.pg_class c ON c.oid = con.conrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = $1 AND con.conparentid = 0 \
           AND con.contype IN ('p', 'u', 'c', 'f', 'x') \
           AND pg_catalog.pg_describe_object('pg_catalog.pg_constraint'::pg_catalog.regclass, \
                                             con.oid, 0) IS NOT NULL \
         ORDER BY c.relname, con.conname";

    // For a partitioned table the server writes ON ONLY, which would make an
    // index that its partitions do not have.
    const INDEXES_QUERY: &str = "SELECT c.relname::text AS table_name, \
         i.relname::text AS index_name, \
         idx.indisvalid AS is_valid, \
         CASE WHEN i.relkind = 'I' \
              THEN pg_catalog.regexp_replace(def.text, ' ON ONLY ', ' ON ') \
              ELSE def.text END AS definition, \
         ARRAY(SELECT DISTINCT a.attname::text FROM pg_catalog.pg_depend d \
               JOIN pg_catalog.pg_attribute a \
                 ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
               WHERE d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass \
                 AND d.objid = i.oid AND d.refobjid = c.oid AND d.refobjsubid > 0 \
                 AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass) AS columns \
         FROM pg_catalog.pg_index idx \
         JOIN pg_catalog.pg_class c ON c.oid = idx.indrelid \
         JOIN pg_catalog.pg_class i ON i.oid = idx.indexrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         CROSS JOIN LATERAL (SELECT pg_catalog.pg_get_indexdef(i.oid, 0, true)) AS def(text) \
         WHERE n.nspname = $1 AND NOT idx.indisprimary \
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint con \
                           WHERE con.conindid = idx.indexrelid AND con.contype <> 'f') \
         ORDER BY c.relname, i.relname";

    const SEQUENCES_QUERY: &str = "SELECT c.relname::text AS name, \
         pg_catalog.format_type(s.seqtypid, NULL) AS data_type, \
         s.seqstart, s.seqincrement, s.seqmin, s.seqmax, s.seqcache, s.seqcycle, \
         o.relname::text AS owner_table, a.attname::text AS owner_column \
         FROM pg_catalog.pg_sequence s \
         JOIN pg_catalog.pg_class c ON c.oid = s.seqrelid \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         LEFT JOIN pg_catalog.pg_depend d \
           ON d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass AND d.objid = c.oid \
          AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass AND d.deptype IN ('a', 'i') \
         LEFT JOIN pg_catalog.pg_class o \
           ON o.oid = d.refobjid AND o.relnamespace = c.relnamespace \
         LEFT JOIN pg_catalog.pg_attribute a \
           ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
         WHERE n.nspname = $1 AND d.deptype IS DISTINCT FROM 'i' \
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend e \
                           WHERE e.classid = 'pg_catalog.pg_class'::pg_catalog.regclass \
                             AND e.objid = c.oid AND e.deptype = 'e') \
         ORDER BY c.relname";

    const OTHERS_QUERY: &str = "SELECT pg_catalog.pg_describe_object(o.class, o.oid, 0) \
         FROM (SELECT 'pg_catalog.pg_type'::pg_catalog.regclass AS class, t.oid, t.typnamespace AS schema \
               FROM pg_catalog.pg_type t \
               LEFT JOIN pg_catalog.pg_class c ON c.oid = t.typrelid \
               WHERE t.typtype IN ('e', 'd', 'r') OR c.relkind = 'c' \
               UNION ALL \
               SELECT 'pg_catalog.pg_proc'::pg_catalog.regclass, p.oid, p.pronamespace \
               FROM pg_catalog.pg_proc p \
               UNION ALL \
               SELECT 'pg_catalog.pg_class'::pg_catalog.regclass, c.oid, c.relnamespace \
               FROM pg_catalog.pg_class c WHERE c.relkind IN ('v', 'm')) o \
         JOIN pg_catalog.pg_namespace n ON n.oid = o.schema \
         WHERE n.nspname = $1 \
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend e \
                           WHERE e.classid = o.class AND e.objid = o.oid \
                             AND (e.deptype = 'e' OR e.deptype = 'i' \
                                  AND e.classid = 'pg_catalog.pg_proc'::pg_catalog.regclass))";

    // What the statements above listed and is not there any more.
    const GONE_QUERY: &str = "SELECT c.relname::text \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relkind IN ('r', 'p', 'f', 'S') AND n.nspname = $1 \
           AND pg_catalog.pg_describe_object('pg_catalog.pg_class'::pg_catalog.regclass, \
                                             c.oid, 0) IS NULL";

    require_schema(client, schema, "reading a schema to compare").await?;
    let path: Vec<&str> = std::iter::once(schema).chain(beside).collect();
    set_catalogue_path(client, &path).await?;

    let query = async |sql: &str| {
        client
            .query(sql, &[&schema])
            .await
            .map_err(|err| from_query_error(&err, 0))
    };
    let mut snapshot = SchemaSnapshot::empty(schema);
    let mut columns = column_definitions(client, schema, None).await?;
    for row in &query(TABLES_QUERY).await? {
        let name: String = row.get("table_name");
        if row.get("left_out") {
            snapshot.left_out.push(name);
            continue;
        }
        snapshot.tables.push(TableDef {
            schema: schema.to_owned(),
            columns: columns
                .remove(&name)
                .unwrap_or_default()
                .into_iter()
                .map(|row| row.column)
                .collect(),
            name,
            constraints: Vec::new(),
            indexes: Vec::new(),
            partition_key: row.get("partition_key"),
            partitions: row.get("partitions"),
        });
    }
    let mut constraints = std::collections::BTreeMap::<String, Vec<ConstraintDef>>::new();
    for row in &query(CONSTRAINTS_QUERY).await? {
        let Some(definition) = row.get("definition") else {
            continue;
        };
        let kind = match row.get::<_, String>("constraint_type").as_str() {
            "p" => ConstraintKind::PrimaryKey,
            "f" => ConstraintKind::ForeignKey,
            "u" => ConstraintKind::Unique,
            "c" => ConstraintKind::Check,
            _ => ConstraintKind::Other,
        };
        constraints
            .entry(row.get("table_name"))
            .or_default()
            .push(ConstraintDef {
                name: row.get("constraint_name"),
                kind,
                definition,
                columns: row.get("columns"),
                relies_on: row.get("relies_on"),
            });
    }
    let mut indexes = std::collections::BTreeMap::<String, Vec<IndexDef>>::new();
    for row in &query(INDEXES_QUERY).await? {
        let Some(definition) = row.get("definition") else {
            continue;
        };
        indexes
            .entry(row.get("table_name"))
            .or_default()
            .push(IndexDef {
                name: row.get("index_name"),
                definition,
                columns: row.get("columns"),
                is_valid: row.get("is_valid"),
            });
    }
    for table in &mut snapshot.tables {
        table.constraints = constraints.remove(&table.name).unwrap_or_default();
        table.indexes = indexes.remove(&table.name).unwrap_or_default();
    }
    for row in &query(SEQUENCES_QUERY).await? {
        let table: Option<String> = row.get("owner_table");
        let column: Option<String> = row.get("owner_column");
        snapshot.sequences.push(SequenceDef {
            name: row.get("name"),
            options: SequenceOptions {
                data_type: row.get("data_type"),
                start: row.get("seqstart"),
                increment: row.get("seqincrement"),
                min: row.get("seqmin"),
                max: row.get("seqmax"),
                cache: row.get("seqcache"),
                cycle: row.get("seqcycle"),
            },
            owned_by: table.zip(column),
        });
    }
    for row in &query(OTHERS_QUERY).await? {
        snapshot.others.extend(row.get::<_, Option<String>>(0));
    }
    for row in &query(GONE_QUERY).await? {
        let gone: String = row.get(0);
        snapshot.tables.retain(|table| table.name != gone);
        snapshot.sequences.retain(|sequence| sequence.name != gone);
        snapshot.left_out.retain(|name| *name != gone);
    }
    Ok(snapshot)
}

/// Computes the diff between two schemas of the connected database. The session
/// must be in a transaction.
pub async fn schema_diff(
    client: &Client,
    source_schema: &str,
    target_schema: &str,
) -> Result<crate::migration::SchemaDiff, Diagnostic> {
    let source = schema_snapshot(client, source_schema, None).await?;
    // A type or function of the source schema that the target uses is the one
    // that the source names without its schema.
    let target = schema_snapshot(client, target_schema, Some(source_schema)).await?;
    Ok(crate::migration::compute_schema_diff(&source, &target))
}

/// Discovers routine signatures with parameter lists, data types, and default values.
///
/// The parameters come from the columns of `pg_proc`. The text that
/// `pg_get_function_arguments` gives cannot be taken apart again, because in
/// `double precision` nothing says whether the first word is a name.
pub async fn discover_routines(
    client: &Client,
    schema_filter: Option<&str>,
    routine_name: Option<&str>,
) -> Result<Vec<crate::routine::RoutineSignature>, Diagnostic> {
    routines_matching(client, schema_filter, routine_name, None).await
}

/// The routine whose argument types `signature` gives, as `regprocedure` reads
/// it, or `None` when no routine has them.
pub(crate) async fn routine_by_signature(
    client: &Client,
    signature: &str,
) -> Result<Option<crate::routine::RoutineSignature>, Diagnostic> {
    let sql = "SELECT $1::text::pg_catalog.regprocedure::pg_catalog.oid";
    let oid: u32 = match client.query_one(sql, &[&signature]).await {
        Ok(row) => row.get(0),
        Err(error)
            if error.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(from_query_error(&error, 1)),
    };
    Ok(routines_matching(client, None, None, Some(oid))
        .await?
        .pop())
}

async fn routines_matching(
    client: &Client,
    schema_filter: Option<&str>,
    routine_name: Option<&str>,
    oid: Option<u32>,
) -> Result<Vec<crate::routine::RoutineSignature>, Diagnostic> {
    let query = "\
        SELECT \
            p.oid AS oid, \
            n.nspname::text AS schema_name, \
            p.proname::text AS routine_name, \
            pg_catalog.quote_ident(n.nspname) || '.' || pg_catalog.quote_ident(p.proname) \
                || '(' || pg_catalog.oidvectortypes(p.proargtypes) || ')' AS identity, \
            p.prokind::text AS prokind, \
            l.lanname::text AS language_name, \
            pg_catalog.pg_get_function_result(p.oid)::text AS return_type, \
            args.names AS argument_names, \
            args.modes AS argument_modes, \
            args.types AS argument_types, \
            args.defaults AS argument_defaults, \
            p.prosrc::text AS source_code, \
            p.proretset AS is_set_returning, \
            p.prosecdef AS security_definer, \
            p.provolatile::text AS provolatile \
        FROM pg_catalog.pg_proc p \
        JOIN pg_catalog.pg_namespace n ON p.pronamespace = n.oid \
        JOIN pg_catalog.pg_language l ON p.prolang = l.oid \
        CROSS JOIN LATERAL ( \
            SELECT \
                pg_catalog.array_agg(coalesce(p.proargnames[a.n], '') ORDER BY a.n) AS names, \
                pg_catalog.array_agg(coalesce(p.proargmodes[a.n]::text, 'i') ORDER BY a.n) AS modes, \
                pg_catalog.array_agg(pg_catalog.format_type(a.type, NULL) ORDER BY a.n) AS types, \
                pg_catalog.array_agg( \
                    pg_catalog.pg_get_function_arg_default(p.oid, a.n::int) ORDER BY a.n \
                ) AS defaults \
            FROM pg_catalog.unnest(coalesce(p.proallargtypes, p.proargtypes::oid[])) \
                WITH ORDINALITY AS a(type, n) \
        ) args \
        WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') \
          AND ($1::text IS NULL OR n.nspname = $1::text) \
          AND ($2::text IS NULL OR p.proname = $2::text) \
          AND ($3::oid IS NULL OR p.oid = $3::oid) \
        ORDER BY n.nspname, p.proname, identity;";

    let rows = client
        .query(query, &[&schema_filter, &routine_name, &oid])
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    let mut routines = Vec::new();
    for row in rows {
        let schema: String = row.get("schema_name");
        let name: String = row.get("routine_name");
        let prokind_str: String = row.get("prokind");
        let kind = match prokind_str.chars().next() {
            Some('p') => crate::routine::RoutineKind::Procedure,
            Some('a') => crate::routine::RoutineKind::Aggregate,
            Some('w') => crate::routine::RoutineKind::Window,
            _ => crate::routine::RoutineKind::Function,
        };
        let language: String = row.get("language_name");
        // NULL for a procedure.
        let return_type: Option<String> = row.get("return_type");
        // All four are NULL for a routine without parameters.
        let names: Option<Vec<String>> = row.get("argument_names");
        let modes: Option<Vec<String>> = row.get("argument_modes");
        let types: Option<Vec<String>> = row.get("argument_types");
        let defaults: Option<Vec<Option<String>>> = row.get("argument_defaults");
        let params = names
            .into_iter()
            .flatten()
            .zip(modes.into_iter().flatten())
            .zip(types.into_iter().flatten())
            .zip(defaults.into_iter().flatten())
            .enumerate()
            .map(|(index, (((name, mode), data_type), default))| {
                crate::routine::RoutineParam::from_catalog(
                    index + 1,
                    name,
                    &mode,
                    data_type,
                    default,
                )
            })
            .collect();
        let source: String = row.get("source_code");
        let is_set_returning: bool = row.get("is_set_returning");
        let security_definer: bool = row.get("security_definer");
        let provolatile_str: String = row.get("provolatile");
        let volatility = match provolatile_str.chars().next() {
            Some('i') => "immutable".to_string(),
            Some('s') => "stable".to_string(),
            _ => "volatile".to_string(),
        };

        routines.push(crate::routine::RoutineSignature {
            oid: row.get("oid"),
            schema,
            name,
            identity: row.get("identity"),
            kind,
            language,
            return_type,
            is_set_returning,
            params,
            source,
            volatility,
            security_definer,
        });
    }

    Ok(routines)
}

/// Queries PostgreSQL progress reporting views for active maintenance operations (`033-listen-notify-and-maintenance-ops`).
///
/// The views cover every database, but only the tables of this one have a name
/// here. For an operation of another role they give the process and database only.
pub async fn query_maintenance_progress(
    client: &tokio_postgres::Client,
) -> Result<Vec<crate::ops::MaintenanceProgressEntry>, Diagnostic> {
    let sql = r#"
        SELECT
            p.pid,
            d.datname,
            c.relname,
            'VACUUM' AS command,
            p.phase,
            p.heap_blks_total,
            p.heap_blks_scanned,
            p.heap_blks_vacuumed,
            p.index_vacuum_count
        FROM pg_stat_progress_vacuum p
        JOIN pg_database d ON d.oid = p.datid
        LEFT JOIN pg_class c ON c.oid = p.relid AND d.datname = current_database()
        UNION ALL
        SELECT
            p.pid,
            d.datname,
            c.relname,
            'CLUSTER' AS command,
            p.phase,
            p.heap_blks_total,
            p.heap_blks_scanned,
            0::bigint AS heap_blks_vacuumed,
            0::bigint AS index_vacuum_count
        FROM pg_stat_progress_cluster p
        JOIN pg_database d ON d.oid = p.datid
        LEFT JOIN pg_class c ON c.oid = p.relid AND d.datname = current_database()
        UNION ALL
        SELECT
            p.pid,
            d.datname,
            c.relname,
            'CREATE INDEX' AS command,
            p.phase,
            p.blocks_total AS heap_blks_total,
            p.blocks_done AS heap_blks_scanned,
            0::bigint AS heap_blks_vacuumed,
            0::bigint AS index_vacuum_count
        FROM pg_stat_progress_create_index p
        JOIN pg_database d ON d.oid = p.datid
        LEFT JOIN pg_class c ON c.oid = p.relid AND d.datname = current_database();
    "#;

    let rows = client
        .query(sql, &[])
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    let mut entries = Vec::new();
    for row in rows {
        let pid: i32 = row.get("pid");
        let datname: String = row.get("datname");
        let relname: Option<String> = row.get("relname");
        let command: String = row.get("command");
        let phase: Option<String> = row.get("phase");
        let heap_blks_total: Option<i64> = row.get("heap_blks_total");
        let heap_blks_scanned: Option<i64> = row.get("heap_blks_scanned");
        let heap_blks_vacuumed: Option<i64> = row.get("heap_blks_vacuumed");
        let index_vacuum_count: Option<i64> = row.get("index_vacuum_count");

        let percent = match (heap_blks_scanned, heap_blks_total) {
            (Some(s), Some(t)) if t > 0 => {
                Some(((s as f64) / (t as f64) * 100.0).clamp(0.0, 100.0))
            }
            _ => None,
        };

        entries.push(crate::ops::MaintenanceProgressEntry {
            pid: pid as u32,
            datname,
            relname,
            command,
            phase,
            heap_blks_total,
            heap_blks_scanned,
            heap_blks_vacuumed,
            index_vacuum_count,
            percent,
        });
    }

    Ok(entries)
}

/// Gathers query execution telemetry from pg_stat_statements.
pub async fn query_performance(
    client: &Client,
    sort_order: crate::perf::PerformanceSortOrder,
    limit: usize,
    min_calls: u64,
) -> Result<crate::perf::QueryPerformanceSnapshot, Diagnostic> {
    use crate::perf::{PerformanceSortOrder, QueryPerformanceSnapshot, StatStatementEntry};

    // 1. Check if pg_stat_statements extension is installed
    const EXTENSION_CHECK_SQL: &str =
        "SELECT 1 FROM pg_catalog.pg_extension WHERE extname = 'pg_stat_statements'";
    let ext_rows = client
        .query(EXTENSION_CHECK_SQL, &[])
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    if ext_rows.is_empty() {
        return Ok(QueryPerformanceSnapshot::unavailable(
            "Extension 'pg_stat_statements' is not installed in the current database.",
        ));
    }

    // 2. Query pg_stat_statements
    //
    // PostgreSQL chooses the rows, because only it sees them all. The hit ratio
    // is the one order that starts at the bottom.
    let order = match sort_order {
        PerformanceSortOrder::MeanTime => "s.mean_exec_time DESC",
        PerformanceSortOrder::TotalTime => "s.total_exec_time DESC",
        PerformanceSortOrder::Calls => "s.calls DESC",
        PerformanceSortOrder::HitRatio => {
            "CASE WHEN s.shared_blks_hit + s.shared_blks_read = 0 THEN 1 \
             ELSE s.shared_blks_hit::float8 / (s.shared_blks_hit + s.shared_blks_read) END ASC"
        }
        PerformanceSortOrder::IoRead => "s.shared_blks_read DESC",
        PerformanceSortOrder::Rows => "s.rows DESC",
    };
    let perf_sql = format!(
        r#"
        SELECT
            s.queryid,
            COALESCE(s.query, '') AS query,
            s.calls,
            COALESCE(s.total_exec_time, 0.0)::float8 AS total_exec_time,
            COALESCE(s.min_exec_time, 0.0)::float8 AS min_exec_time,
            COALESCE(s.max_exec_time, 0.0)::float8 AS max_exec_time,
            COALESCE(s.mean_exec_time, 0.0)::float8 AS mean_exec_time,
            COALESCE(s.stddev_exec_time, 0.0)::float8 AS stddev_exec_time,
            s.rows,
            COALESCE(s.shared_blks_hit, 0) AS shared_blks_hit,
            COALESCE(s.shared_blks_read, 0) AS shared_blks_read,
            COALESCE(s.shared_blks_dirtied, 0) AS shared_blks_dirtied,
            COALESCE(s.shared_blks_written, 0) AS shared_blks_written
        FROM pg_stat_statements s
        WHERE s.dbid = (SELECT oid FROM pg_database WHERE datname = current_database())
          AND s.calls >= $2
        ORDER BY {order}, s.total_exec_time DESC, s.queryid
        LIMIT $1;
    "#
    );

    let limit_param = (limit.clamp(1, crate::perf::MAX_PERFORMANCE_QUERIES)) as i64;
    let min_calls = i64::try_from(min_calls).unwrap_or(i64::MAX);
    let rows = match client.query(&perf_sql, &[&limit_param, &min_calls]).await {
        Ok(rows) => rows,
        Err(err) => {
            return Ok(QueryPerformanceSnapshot::unavailable(format!(
                "Failed to read pg_stat_statements: {}",
                from_query_error(&err, 1).headline
            )));
        }
    };

    let mut entries = Vec::new();
    for row in rows {
        let query_id: Option<i64> = row.get("queryid");
        let query: String = row.get("query");
        let calls: i64 = row.get("calls");
        let total_exec_time: f64 = row.get("total_exec_time");
        let min_exec_time: f64 = row.get("min_exec_time");
        let max_exec_time: f64 = row.get("max_exec_time");
        let mean_exec_time: f64 = row.get("mean_exec_time");
        let stddev_exec_time: f64 = row.get("stddev_exec_time");
        let rows_count: i64 = row.get("rows");
        let shared_blks_hit: i64 = row.get("shared_blks_hit");
        let shared_blks_read: i64 = row.get("shared_blks_read");
        let shared_blks_dirtied: i64 = row.get("shared_blks_dirtied");
        let shared_blks_written: i64 = row.get("shared_blks_written");

        entries.push(StatStatementEntry {
            query_id,
            query,
            calls: calls.max(0) as u64,
            total_exec_time_ms: total_exec_time,
            min_exec_time_ms: min_exec_time,
            max_exec_time_ms: max_exec_time,
            mean_exec_time_ms: mean_exec_time,
            stddev_exec_time_ms: stddev_exec_time,
            rows: rows_count.max(0) as u64,
            shared_blks_hit: shared_blks_hit.max(0) as u64,
            shared_blks_read: shared_blks_read.max(0) as u64,
            shared_blks_dirtied: shared_blks_dirtied.max(0) as u64,
            shared_blks_written: shared_blks_written.max(0) as u64,
        });
    }

    Ok(QueryPerformanceSnapshot::new(
        entries, true, None, sort_order,
    ))
}

/// Resets execution statistics in pg_stat_statements.
pub async fn reset_performance_stats(client: &Client) -> Result<(), Diagnostic> {
    client
        .execute("SELECT pg_stat_statements_reset();", &[])
        .await
        .map_err(|e| from_query_error(&e, 1))?;
    Ok(())
}

/// Whether the index `idx`, of the access method `am`, finds the rows of its table
/// that the foreign key `c` is about.
///
/// It compares column numbers, so quoting plays no part, and the order of the
/// columns among themselves does not matter for equality. A partial index counts
/// only when it leaves out nothing but NULL, which no foreign key check looks for.
macro_rules! index_supports_foreign_key {
    () => {
        r#"(am.amname <> 'brin'
        AND idx.indnkeyatts >= pg_catalog.cardinality(c.conkey)
        AND c.conkey <@ (idx.indkey::int2[])[0:pg_catalog.cardinality(c.conkey) - 1]
        AND (idx.indpred IS NULL
             OR pg_catalog.pg_get_expr(idx.indpred, idx.indrelid) IN (
                 SELECT pg_catalog.format('(%I IS NOT NULL)', a.attname)
                 FROM pg_catalog.pg_attribute a
                 WHERE a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey)
             )))"#
    };
}

/// Every index of the user's tables, with what decides whether another index can
/// replace it. Arrays keep the order of the key columns.
const ADVISOR_INDEXES_SQL: &str = concat!(
    r#"
SELECT
    n.nspname::text AS schema_name,
    t.relname::text AS table_name,
    i.relname::text AS index_name,
    am.amname::text AS access_method,
    pg_catalog.pg_relation_size(i.oid) AS size_bytes,
    COALESCE(stat.idx_scan, 0) AS scans,
    pg_catalog.pg_get_expr(idx.indpred, idx.indrelid) AS predicate,
    idx.indpred IS NOT NULL AS is_partial,
    COALESCE(i.reloptions, '{}') AS storage_options,
    (idx.indisunique OR idx.indisprimary OR idx.indisexclusion OR idx.indisreplident
        OR i.relispartition
        OR EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c WHERE c.conindid = i.oid)
    ) AS enforces,
    (idx.indisvalid AND idx.indisready AND idx.indislive) AS usable,
    ARRAY(
        SELECT c.oid
        FROM pg_catalog.pg_constraint c
        WHERE c.contype = 'f' AND c.conrelid = idx.indrelid
          AND "#,
    index_supports_foreign_key!(),
    r#"
    ) AS foreign_keys,
    ARRAY(
        SELECT pg_catalog.pg_get_indexdef(i.oid, k, true)
        FROM pg_catalog.generate_series(1, idx.indnkeyatts::integer) AS k ORDER BY k
    ) AS key_definitions,
    ARRAY(
        SELECT pg_catalog.pg_get_indexdef(i.oid, k, true)
        FROM pg_catalog.generate_series(idx.indnkeyatts + 1, idx.indnatts::integer) AS k ORDER BY k
    ) AS included,
    ARRAY(
        SELECT idx.indclass[k - 1]
        FROM pg_catalog.generate_series(1, idx.indnkeyatts::integer) AS k ORDER BY k
    ) AS operator_classes,
    ARRAY(
        SELECT idx.indcollation[k - 1]
        FROM pg_catalog.generate_series(1, idx.indnkeyatts::integer) AS k ORDER BY k
    ) AS collations,
    ARRAY(
        SELECT idx.indoption[k - 1]
        FROM pg_catalog.generate_series(1, idx.indnkeyatts::integer) AS k ORDER BY k
    ) AS sort_options,
    ARRAY(
        SELECT COALESCE(a.attoptions::text, '')
        FROM pg_catalog.pg_attribute a
        WHERE a.attrelid = i.oid AND a.attnum BETWEEN 1 AND idx.indnkeyatts
        ORDER BY a.attnum
    ) AS class_options
FROM pg_catalog.pg_index idx
JOIN pg_catalog.pg_class i ON i.oid = idx.indexrelid
JOIN pg_catalog.pg_class t ON t.oid = idx.indrelid
JOIN pg_catalog.pg_namespace n ON n.oid = t.relnamespace
JOIN pg_catalog.pg_am am ON am.oid = i.relam
LEFT JOIN pg_catalog.pg_stat_user_indexes stat ON stat.indexrelid = idx.indexrelid
WHERE n.nspname NOT IN ('pg_catalog', 'pg_toast', 'information_schema')
  AND t.relkind = 'r'
ORDER BY n.nspname, t.relname, pg_catalog.pg_relation_size(i.oid) DESC, i.relname
"#
);

/// Size and row count of each B-tree, with the measured width of its columns. A
/// width is NULL when the table was never analyzed or when `pg_stats` hides it.
const ADVISOR_BLOAT_SQL: &str = r#"
SELECT
    n.nspname::text AS schema_name,
    t.relname::text AS table_name,
    i.relname::text AS index_name,
    pg_catalog.pg_relation_size(i.oid) AS total_bytes,
    i.reltuples::float8 AS reltuples,
    i.relpages AS relpages,
    pg_catalog.current_setting('block_size')::integer AS block_size,
    COALESCE((
        SELECT option_value::integer
        FROM pg_catalog.pg_options_to_table(i.reloptions)
        WHERE option_name = 'fillfactor'
    ), 90) AS fillfactor,
    columns.widths,
    columns.null_fractions,
    columns.type_lengths,
    columns.alignments
FROM pg_catalog.pg_class i
JOIN pg_catalog.pg_index idx ON idx.indexrelid = i.oid
JOIN pg_catalog.pg_class t ON t.oid = idx.indrelid
JOIN pg_catalog.pg_namespace n ON n.oid = t.relnamespace
JOIN pg_catalog.pg_am am ON am.oid = i.relam
CROSS JOIN LATERAL (
    SELECT
        pg_catalog.array_agg(s.avg_width ORDER BY ia.attnum) AS widths,
        pg_catalog.array_agg(s.null_frac::float8 ORDER BY ia.attnum) AS null_fractions,
        pg_catalog.array_agg(ia.attlen ORDER BY ia.attnum) AS type_lengths,
        pg_catalog.array_agg(
            CASE ia.attalign WHEN 'c' THEN 1 WHEN 's' THEN 2 WHEN 'i' THEN 4 ELSE 8 END
            ORDER BY ia.attnum
        ) AS alignments
    FROM pg_catalog.pg_attribute ia
    -- An expression has no table column. Its statistics are kept for the index.
    LEFT JOIN pg_catalog.pg_attribute ta
        ON ta.attrelid = idx.indrelid
       AND ta.attnum = idx.indkey[ia.attnum - 1]
       AND ta.attnum > 0
    LEFT JOIN pg_catalog.pg_stats s
        ON s.schemaname = n.nspname
       AND s.tablename = CASE WHEN ta.attnum IS NULL THEN i.relname ELSE t.relname END
       AND s.attname = COALESCE(ta.attname, ia.attname)
       AND NOT s.inherited
    WHERE ia.attrelid = i.oid
) AS columns
WHERE am.amname = 'btree'
  AND n.nspname NOT IN ('pg_catalog', 'pg_toast', 'information_schema')
  AND t.relkind = 'r'
  AND i.relpages > 5
ORDER BY pg_catalog.pg_relation_size(i.oid) DESC, i.relname
"#;

/// Foreign keys whose columns do not lead a usable index of the child table.
/// Partitions are listed one by one, because that is where an index can be built
/// without blocking.
const ADVISOR_FOREIGN_KEYS_SQL: &str = concat!(
    r#"
SELECT
    c.conname::text AS constraint_name,
    n.nspname::text AS schema_name,
    child.relname::text AS child_table,
    parent.relname::text AS parent_table,
    ARRAY(
        SELECT a.attname::text
        FROM pg_catalog.unnest(c.conkey) WITH ORDINALITY AS k(attnum, ord)
        JOIN pg_catalog.pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.attnum
        ORDER BY k.ord
    ) AS fk_columns
FROM pg_catalog.pg_constraint c
JOIN pg_catalog.pg_class child ON child.oid = c.conrelid
JOIN pg_catalog.pg_class parent ON parent.oid = c.confrelid
JOIN pg_catalog.pg_namespace n ON n.oid = child.relnamespace
WHERE c.contype = 'f'
  AND child.relkind = 'r'
  AND n.nspname NOT IN ('pg_catalog', 'pg_toast', 'information_schema')
  -- A reference to a partitioned table has one more row for each partition.
  AND NOT EXISTS (
      SELECT 1 FROM pg_catalog.pg_constraint whole
      WHERE whole.oid = c.conparentid AND whole.conrelid = c.conrelid
  )
  AND NOT EXISTS (
      SELECT 1
      FROM pg_catalog.pg_index idx
      JOIN pg_catalog.pg_class i ON i.oid = idx.indexrelid
      JOIN pg_catalog.pg_am am ON am.oid = i.relam
      WHERE idx.indrelid = c.conrelid
        AND idx.indisvalid AND idx.indisready AND idx.indislive
        AND "#,
    index_supports_foreign_key!(),
    r#"
  )
ORDER BY n.nspname, child.relname, c.conname
"#
);

/// Reads one index, or `None` when it was dropped while the query ran.
fn index_facts(row: &tokio_postgres::Row) -> Option<crate::advisor::IndexFacts> {
    use crate::advisor::{IndexFacts, IndexKey};

    let texts = |name: &str| -> Option<Vec<String>> {
        row.get::<_, Vec<Option<String>>>(name)
            .into_iter()
            .collect()
    };
    let definitions = texts("key_definitions")?;
    let operator_classes: Vec<u32> = row.get("operator_classes");
    let collations: Vec<u32> = row.get("collations");
    let sort_options: Vec<i16> = row.get("sort_options");
    let class_options: Vec<String> = row.get("class_options");
    let predicate: Option<String> = row.get("predicate");
    if row.get::<_, bool>("is_partial") && predicate.is_none() {
        return None;
    }
    let keys = definitions
        .into_iter()
        .enumerate()
        .map(|(at, definition)| {
            Some(IndexKey {
                definition,
                operator_class: *operator_classes.get(at)?,
                collation: *collations.get(at)?,
                sort_options: *sort_options.get(at)?,
                class_options: class_options.get(at)?.clone(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(IndexFacts {
        schema: row.get("schema_name"),
        table: row.get("table_name"),
        index_name: row.get("index_name"),
        access_method: row.get("access_method"),
        keys,
        included: texts("included")?,
        predicate,
        storage_options: row.get("storage_options"),
        enforces: row.get("enforces"),
        foreign_keys: row.get("foreign_keys"),
        usable: row.get("usable"),
        size_bytes: row.get::<_, Option<i64>>("size_bytes")?.max(0) as u64,
        scans: row.get::<_, i64>("scans").max(0) as u64,
    })
}

/// What one B-tree could give back, or why that is not known.
enum BloatEstimate {
    Bloated(crate::advisor::IndexBloatMetric),
    Tight,
    NotEstimated,
}

/// Compares the size of a B-tree with what a fresh build of it would need.
/// `None` when it was dropped while the query ran.
fn estimate_bloat(row: &tokio_postgres::Row, min_size_bytes: u64) -> Option<BloatEstimate> {
    use crate::advisor::{IndexBloatMetric, StoredColumn, expected_btree_pages};

    let total_bytes = row.get::<_, Option<i64>>("total_bytes")?.max(0) as u64;
    let widths: Vec<Option<i32>> = row.get("widths");
    let null_fractions: Vec<Option<f64>> = row.get("null_fractions");
    let type_lengths: Vec<i16> = row.get("type_lengths");
    let alignments: Vec<i32> = row.get("alignments");
    let columns = widths
        .iter()
        .enumerate()
        .map(|(at, width)| {
            Some(StoredColumn {
                average_width: (*width)?,
                null_fraction: (*null_fractions.get(at)?)?,
                type_length: *type_lengths.get(at)?,
                alignment: usize::try_from(*alignments.get(at)?).ok()?,
            })
        })
        .collect::<Option<Vec<_>>>();
    let block_size = row.get::<_, i32>("block_size").max(1) as usize;
    let expected = columns.and_then(|columns| {
        expected_btree_pages(
            row.get("reltuples"),
            &columns,
            row.get::<_, i32>("fillfactor").max(1) as u32,
            block_size,
        )
    });
    let Some(expected) = expected else {
        return Some(BloatEstimate::NotEstimated);
    };
    let pages = row.get::<_, i32>("relpages").max(0) as u64;
    let wasted_bytes = pages
        .saturating_sub(expected)
        .saturating_mul(block_size as u64)
        .min(total_bytes);
    let bloat_pct = (wasted_bytes as f64 / total_bytes.max(1) as f64 * 100.0).clamp(0.0, 99.9);
    if bloat_pct < 25.0 || wasted_bytes < min_size_bytes {
        return Some(BloatEstimate::Tight);
    }
    Some(BloatEstimate::Bloated(IndexBloatMetric {
        schema: row.get("schema_name"),
        table: row.get("table_name"),
        index_name: row.get("index_name"),
        total_bytes,
        wasted_bytes,
        bloat_pct,
    }))
}

/// Queries the database catalog for index redundancy, bloat metrics, and unindexed foreign keys.
pub async fn analyze_indexes(
    client: &Client,
    min_size_bytes: u64,
) -> Result<crate::advisor::AdvisorReport, Diagnostic> {
    use crate::advisor::{AdvisorReport, UnindexedForeignKey, redundant_indexes};
    use crate::telemetry::missing::MissingPart;

    const EXT_CHECK: &str = "SELECT 1 FROM pg_catalog.pg_extension WHERE extname = 'hypopg'";
    let mut report = AdvisorReport {
        hypopg_installed: !client
            .query(EXT_CHECK, &[])
            .await
            .map_err(|e| from_query_error(&e, 1))?
            .is_empty(),
        ..AdvisorReport::default()
    };

    // A failed part is left out below, so each one is read past drops by itself.
    let read = |sql: &'static str| {
        read_past_drops(move || async move {
            client
                .query(sql, &[])
                .await
                .map_err(|error| from_query_error(&error, 1))
        })
    };

    let indexes: Vec<_> = read(ADVISOR_INDEXES_SQL)
        .await?
        .iter()
        .filter_map(index_facts)
        .collect();
    report.redundant_indexes = redundant_indexes(&indexes, min_size_bytes);

    match read(ADVISOR_BLOAT_SQL).await {
        Ok(rows) => {
            for estimate in rows
                .iter()
                .filter_map(|row| estimate_bloat(row, min_size_bytes))
            {
                match estimate {
                    BloatEstimate::Bloated(metric) => report.bloated_indexes.push(metric),
                    BloatEstimate::Tight => {}
                    BloatEstimate::NotEstimated => report.bloat_not_estimated += 1,
                }
            }
        }
        Err(error) => report
            .not_available
            .push(MissingPart::new("bloated_indexes", error.headline)),
    }

    match read(ADVISOR_FOREIGN_KEYS_SQL).await {
        Ok(rows) => {
            report.unindexed_foreign_keys = rows
                .iter()
                .map(|row| UnindexedForeignKey {
                    constraint_name: row.get("constraint_name"),
                    schema: row.get("schema_name"),
                    child_table: row.get("child_table"),
                    columns: row.get("fk_columns"),
                    parent_table: row.get("parent_table"),
                })
                .collect();
        }
        Err(error) => report
            .not_available
            .push(MissingPart::new("unindexed_foreign_keys", error.headline)),
    }

    Ok(report)
}

/// Tests a proposed index against a query using the HypoPG extension.
pub async fn test_hypothetical_index(
    client: &Client,
    query_text: &str,
    create_index_sql: &str,
) -> Result<crate::advisor::HypoIndexTestResult, Diagnostic> {
    use crate::advisor::HypoIndexTestResult;

    // Check if hypopg is available
    const EXT_CHECK: &str = "SELECT 1 FROM pg_catalog.pg_extension WHERE extname = 'hypopg'";
    let hypopg_installed = client
        .query(EXT_CHECK, &[])
        .await
        .map(|rows| !rows.is_empty())
        .unwrap_or(false);

    if !hypopg_installed {
        return Ok(HypoIndexTestResult {
            proposed_index_sql: create_index_sql.to_string(),
            query_text: query_text.to_string(),
            hypo_available: false,
            original_cost: 0.0,
            hypo_cost: 0.0,
            cost_reduction_pct: 0.0,
            used_in_plan: false,
            notice: Some(
                "HypoPG extension is not installed in the target database. Run 'CREATE EXTENSION hypopg;' to enable hypothetical index profiling.".into(),
            ),
        });
    }

    // 1. Measure baseline plan cost
    let baseline_explain_sql = format!("EXPLAIN (FORMAT JSON) {}", query_text);
    let baseline_plan = explain_plan(client, &baseline_explain_sql).await?;
    let orig_cost = total_cost(&baseline_plan)?;

    // 2. Create hypothetical index
    let created = client
        .query(
            "SELECT indexname::text FROM hypopg_create_index($1);",
            &[&create_index_sql],
        )
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    // 3. Measure plan cost with hypothetical index active
    let hypo_plan = explain_plan(client, &baseline_explain_sql).await;

    // 4. Always reset HypoPG state
    let _ = client.execute("SELECT hypopg_reset();", &[]).await;

    let hypo_plan = hypo_plan?;
    let hypo_cost = total_cost(&hypo_plan)?;
    let used_in_plan = created.iter().any(|row| {
        row.get::<_, Option<&str>>(0)
            .is_some_and(|index| plan_uses_index(&hypo_plan, index))
    });

    let savings_pct = if orig_cost > 0.0 && hypo_cost < orig_cost {
        ((orig_cost - hypo_cost) / orig_cost * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    Ok(HypoIndexTestResult {
        proposed_index_sql: create_index_sql.to_string(),
        query_text: query_text.to_string(),
        hypo_available: true,
        original_cost: orig_cost,
        hypo_cost,
        cost_reduction_pct: savings_pct,
        used_in_plan,
        notice: None,
    })
}

async fn explain_plan(client: &Client, explain: &str) -> Result<serde_json::Value, Diagnostic> {
    let json = super::plandiff::explain_json(client, explain).await?;
    serde_json::from_str(&json).map_err(|_| super::plandiff::invalid_plan_response())
}

fn total_cost(plan: &serde_json::Value) -> Result<f64, Diagnostic> {
    plan.pointer("/0/Plan/Total Cost")
        .and_then(serde_json::Value::as_f64)
        .ok_or_else(super::plandiff::invalid_plan_response)
}

/// Whether any node of the plan reads the index with this name.
fn plan_uses_index(plan: &serde_json::Value, index: &str) -> bool {
    match plan {
        serde_json::Value::Object(node) => {
            node.get("Index Name").and_then(serde_json::Value::as_str) == Some(index)
                || node.values().any(|value| plan_uses_index(value, index))
        }
        serde_json::Value::Array(items) => items.iter().any(|value| plan_uses_index(value, index)),
        _ => false,
    }
}

/// Queries PostgreSQL telemetry catalogs for checkpointer, WAL, database transaction,
/// XID freeze, and replication standby operational metrics.
pub async fn wal_and_transaction_telemetry(
    client: &tokio_postgres::Client,
) -> Result<crate::telemetry::TelemetryReport, Diagnostic> {
    use crate::telemetry::missing::MissingPart;
    use crate::telemetry::{
        CheckpointerStats, DatabaseXactStats, ReplicationStandby, TelemetryReport, WalStats,
        XidFreezeMetric,
    };

    let mut not_available = Vec::new();
    // A part that fails leaves the others standing, but never without a word.
    let mut missing = |part: &str, error: &tokio_postgres::Error| {
        not_available.push(MissingPart::new(part, from_query_error(error, 1).headline));
    };

    // 1. Detect if pg_stat_checkpointer exists (PostgreSQL 17+)
    let checkpointer_exists_row = client
        .query_opt(
            "SELECT 1 FROM pg_catalog.pg_class c \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'pg_catalog' AND c.relname = 'pg_stat_checkpointer';",
            &[],
        )
        .await
        .map_err(|e| from_query_error(&e, 1))?;
    let has_stat_checkpointer = checkpointer_exists_row.is_some();

    let checkpointer = if has_stat_checkpointer {
        let ckpt_row = client
            .query_opt(
                "SELECT num_timed::bigint, num_requested::bigint, write_time::float8, \
                 sync_time::float8, buffers_written::bigint \
                 FROM pg_catalog.pg_stat_checkpointer;",
                &[],
            )
            .await
            .map_err(|e| from_query_error(&e, 1))?;

        let bgw_row = client
            .query_opt(
                "SELECT buffers_clean::bigint, buffers_alloc::bigint \
                 FROM pg_catalog.pg_stat_bgwriter;",
                &[],
            )
            .await
            .map_err(|e| from_query_error(&e, 1))?;

        let (timed, req, w_time, s_time, ckpt_bufs) = if let Some(r) = ckpt_row {
            (
                r.get::<_, i64>(0).max(0) as u64,
                r.get::<_, i64>(1).max(0) as u64,
                r.get::<_, f64>(2).max(0.0),
                r.get::<_, f64>(3).max(0.0),
                r.get::<_, i64>(4).max(0) as u64,
            )
        } else {
            (0, 0, 0.0, 0.0, 0)
        };

        let (clean_bufs, alloc_bufs) = if let Some(r) = bgw_row {
            (
                r.get::<_, i64>(0).max(0) as u64,
                r.get::<_, i64>(1).max(0) as u64,
            )
        } else {
            (0, 0)
        };

        CheckpointerStats {
            timed_checkpoints: timed,
            requested_checkpoints: req,
            write_time_ms: w_time,
            sync_time_ms: s_time,
            buffers_checkpoint: ckpt_bufs,
            buffers_clean: clean_bufs,
            buffers_backend: None,
            buffers_backend_fsync: None,
            buffers_alloc: alloc_bufs,
        }
    } else {
        let bgw_row = client
            .query_opt(
                "SELECT checkpoints_timed::bigint, checkpoints_req::bigint, \
                 checkpoint_write_time::float8, checkpoint_sync_time::float8, \
                 buffers_checkpoint::bigint, buffers_clean::bigint, \
                 buffers_backend::bigint, buffers_backend_fsync::bigint, \
                 buffers_alloc::bigint \
                 FROM pg_catalog.pg_stat_bgwriter;",
                &[],
            )
            .await
            .map_err(|e| from_query_error(&e, 1))?;

        if let Some(r) = bgw_row {
            CheckpointerStats {
                timed_checkpoints: r.get::<_, i64>(0).max(0) as u64,
                requested_checkpoints: r.get::<_, i64>(1).max(0) as u64,
                write_time_ms: r.get::<_, f64>(2).max(0.0),
                sync_time_ms: r.get::<_, f64>(3).max(0.0),
                buffers_checkpoint: r.get::<_, i64>(4).max(0) as u64,
                buffers_clean: r.get::<_, i64>(5).max(0) as u64,
                buffers_backend: Some(r.get::<_, i64>(6).max(0) as u64),
                buffers_backend_fsync: Some(r.get::<_, i64>(7).max(0) as u64),
                buffers_alloc: r.get::<_, i64>(8).max(0) as u64,
            }
        } else {
            CheckpointerStats::default()
        }
    };

    // 2. WAL and Archiver Metrics
    let lsn_row = client
        .query_opt(
            "SELECT CASE WHEN pg_is_in_recovery() THEN pg_last_wal_replay_lsn()::text \
             ELSE pg_current_wal_lsn()::text END AS lsn;",
            &[],
        )
        .await
        .map_err(|e| from_query_error(&e, 1))?;
    let current_lsn = lsn_row
        .and_then(|r| r.get::<_, Option<String>>(0))
        .unwrap_or_else(|| "0/0".to_string());

    // PostgreSQL 18 moved the WAL times from pg_stat_wal to pg_stat_io.
    let version: i32 = client
        .query_one(
            "SELECT pg_catalog.current_setting('server_version_num')::int4",
            &[],
        )
        .await
        .map_err(|e| from_query_error(&e, 1))?
        .get(0);
    let (write_time, sync_time) = if version >= 180_000 {
        (
            "(SELECT sum(write_time) FROM pg_catalog.pg_stat_io WHERE object = 'wal' AND context = 'normal')",
            "(SELECT sum(fsync_time) FROM pg_catalog.pg_stat_io WHERE object = 'wal' AND context = 'normal')",
        )
    } else {
        ("wal_write_time", "wal_sync_time")
    };
    let wal_sql = format!(
        "SELECT wal_records::bigint, wal_fpi::bigint, wal_bytes::numeric::text, \
         wal_buffers_full::bigint, \
         CASE WHEN timed THEN {write_time}::float8 END, \
         CASE WHEN timed THEN {sync_time}::float8 END \
         FROM pg_catalog.pg_stat_wal, \
         (SELECT pg_catalog.current_setting('track_wal_io_timing')::boolean AS timed) setting"
    );
    let wal_row = client
        .query_opt(&wal_sql, &[])
        .await
        .unwrap_or_else(|error| {
            missing("wal_counters", &error);
            None
        });
    let wal_count = |index: usize| {
        let count = wal_row.as_ref()?.get::<_, Option<i64>>(index)?;
        Some(count.max(0) as u64)
    };
    let wal_time = |index: usize| {
        let time = wal_row.as_ref()?.get::<_, Option<f64>>(index)?;
        Some(time.max(0.0))
    };

    let arch_row = client
        .query_opt(
            "SELECT archived_count::bigint, failed_count::bigint, \
             last_archived_wal::text, last_failed_wal::text \
             FROM pg_catalog.pg_stat_archiver;",
            &[],
        )
        .await
        .unwrap_or_else(|error| {
            missing("archiver", &error);
            None
        });

    let (arch_count, fail_count, last_arch, last_fail) = if let Some(r) = arch_row {
        (
            Some(r.get::<_, i64>(0).max(0) as u64),
            Some(r.get::<_, i64>(1).max(0) as u64),
            r.get::<_, Option<String>>(2),
            r.get::<_, Option<String>>(3),
        )
    } else {
        (None, None, None, None)
    };

    let wal = WalStats {
        current_lsn,
        wal_records: wal_count(0),
        wal_fpi: wal_count(1),
        wal_bytes: wal_row
            .as_ref()
            .and_then(|row| row.get::<_, Option<String>>(2)?.parse().ok()),
        wal_buffers_full: wal_count(3),
        wal_write_time_ms: wal_time(4),
        wal_sync_time_ms: wal_time(5),
        archived_count: arch_count,
        failed_count: fail_count,
        last_archived_wal: last_arch,
        last_failed_wal: last_fail,
    };

    // 3. Database Transaction Telemetry
    let db_rows = client
        .query(TELEMETRY_DATABASES_SQL, &[])
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    let truncated_databases = db_rows.len() > crate::telemetry::MAX_TELEMETRY_DATABASES;
    let mut databases =
        Vec::with_capacity(db_rows.len().min(crate::telemetry::MAX_TELEMETRY_DATABASES));
    for r in db_rows
        .into_iter()
        .take(crate::telemetry::MAX_TELEMETRY_DATABASES)
    {
        databases.push(DatabaseXactStats {
            database_name: r.get::<_, String>(0),
            xact_commit: r.get::<_, i64>(1).max(0) as u64,
            xact_rollback: r.get::<_, i64>(2).max(0) as u64,
            deadlocks: r.get::<_, i64>(3).max(0) as u64,
            conflicts: r.get::<_, i64>(4).max(0) as u64,
            temp_files: r.get::<_, i64>(5).max(0) as u64,
            temp_bytes: r.get::<_, i64>(6).max(0) as u64,
        });
    }

    // 4. Transaction ID (XID) Freeze Forensics
    let freeze_rows = client
        .query(
            "SELECT d.datname::text, age(d.datfrozenxid)::bigint AS datfrozenxid_age, \
             current_setting('autovacuum_freeze_max_age')::bigint AS autovacuum_freeze_max_age, \
             d.datname = current_database() \
             FROM pg_catalog.pg_database d \
             WHERE d.datallowconn \
             ORDER BY age(d.datfrozenxid) DESC;",
            &[],
        )
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    // Query the oldest table in the connected database
    let oldest_table_row = client
        .query_opt(
            "SELECT c.relname::text, age(c.relfrozenxid)::bigint \
             FROM pg_catalog.pg_class c \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE c.relkind IN ('r', 'm') \
               AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast') \
             ORDER BY age(c.relfrozenxid) DESC LIMIT 1;",
            &[],
        )
        .await
        .unwrap_or_else(|error| {
            missing("oldest_table", &error);
            None
        });

    let oldest_table =
        oldest_table_row.map(|r| (r.get::<_, String>(0), r.get::<_, i64>(1).max(0) as u64));

    const EMERGENCY_AUTOVAC_LIMIT: f64 = 2_000_000_000.0;
    let mut xid_freeze = Vec::with_capacity(freeze_rows.len());
    for r in freeze_rows {
        let age_val = r.get::<_, i64>(1).max(0) as u64;
        let freeze_max = r.get::<_, i64>(2).max(1) as u64;
        let wraparound_pct = ((age_val as f64 / EMERGENCY_AUTOVAC_LIMIT) * 100.0).clamp(0.0, 100.0);
        let oldest = oldest_table.as_ref().filter(|_| r.get(3));
        xid_freeze.push(XidFreezeMetric {
            database_name: r.get::<_, String>(0),
            datfrozenxid_age: age_val,
            autovacuum_freeze_max_age: freeze_max,
            wraparound_pct,
            oldest_table_name: oldest.map(|(name, _)| name.clone()),
            oldest_table_age: oldest.map(|(_, age)| *age),
        });
    }

    // 5. Streaming Replication Standbys
    let rep_rows = client
        .query(
            "SELECT pid::int4, client_addr::text, COALESCE(application_name, '')::text, \
             COALESCE(state, 'unknown')::text, COALESCE(sync_state, 'unknown')::text, \
             sent_lsn::text, \
             pg_wal_lsn_diff(sent_lsn, write_lsn)::bigint, \
             pg_wal_lsn_diff(sent_lsn, flush_lsn)::bigint, \
             pg_wal_lsn_diff(sent_lsn, replay_lsn)::bigint, \
             EXTRACT(EPOCH FROM replay_lag)::float8 * 1000.0 \
             FROM pg_catalog.pg_stat_replication;",
            &[],
        )
        .await
        .unwrap_or_else(|error| {
            missing("standbys", &error);
            Vec::new()
        });

    let mut standbys = Vec::with_capacity(rep_rows.len());
    for r in rep_rows {
        let lag = |index: usize| {
            r.get::<_, Option<i64>>(index)
                .map(|bytes| bytes.max(0) as u64)
        };
        standbys.push(ReplicationStandby {
            pid: r.get::<_, i32>(0).max(0) as u32,
            client_addr: r.get::<_, Option<String>>(1),
            application_name: r.get::<_, String>(2),
            state: r.get::<_, String>(3),
            sync_state: r.get::<_, String>(4),
            sent_lsn: r.get::<_, Option<String>>(5),
            write_lag_bytes: lag(6),
            flush_lag_bytes: lag(7),
            replay_lag_bytes: lag(8),
            replay_lag_ms: r.get::<_, Option<f64>>(9),
        });
    }

    Ok(TelemetryReport {
        checkpointer,
        wal,
        databases,
        xid_freeze,
        standbys,
        truncated_databases,
        not_available,
    })
}

/// Queries connection pool metrics, server connection capacity/headroom, and blocked client forensics.
/// Supports both PgBouncer pooler environments and native PostgreSQL instances.
pub async fn connection_pool_telemetry(
    client: &tokio_postgres::Client,
) -> Result<crate::pool::PoolReport, Diagnostic> {
    use crate::pool::{ClientWaitMetric, PgBouncerPool, PoolReport, ServerConnectionStats};
    use crate::telemetry::missing::MissingPart;

    let mut not_available = Vec::new();

    // 1. Check if connected to a PgBouncer admin console or direct PostgreSQL.
    // PgBouncer console responds to SHOW POOLS and SHOW STATS.
    let pgbouncer_pools_res = client.query("SHOW POOLS;", &[]).await;

    let (is_pgbouncer, pools, truncated_pools) = match pgbouncer_pools_res {
        Ok(rows) => {
            let truncated = rows.len() > crate::pool::MAX_POOL_ROWS;
            let mut pools = Vec::with_capacity(rows.len().min(crate::pool::MAX_POOL_ROWS));
            for r in rows.into_iter().take(crate::pool::MAX_POOL_ROWS) {
                let db_name: String = r.try_get("database").unwrap_or_else(|_| "-".to_string());
                let user_name: String = r.try_get("user").unwrap_or_else(|_| "-".to_string());
                let cl_active = decode_pgbouncer_i64(&r, "cl_active");
                let cl_waiting = decode_pgbouncer_i64(&r, "cl_waiting");
                let sv_active = decode_pgbouncer_i64(&r, "sv_active");
                let sv_idle = decode_pgbouncer_i64(&r, "sv_idle");
                let sv_used = decode_pgbouncer_i64(&r, "sv_used");
                let sv_tested = decode_pgbouncer_i64(&r, "sv_tested");
                let sv_login = decode_pgbouncer_i64(&r, "sv_login");
                let maxwait = decode_pgbouncer_i64(&r, "maxwait");
                let pool_mode: String = r
                    .try_get("pool_mode")
                    .unwrap_or_else(|_| "transaction".to_string());

                pools.push(PgBouncerPool {
                    database: db_name,
                    user: user_name,
                    cl_active: cl_active.max(0) as u64,
                    cl_waiting: cl_waiting.max(0) as u64,
                    sv_active: sv_active.max(0) as u64,
                    sv_idle: sv_idle.max(0) as u64,
                    sv_used: sv_used.max(0) as u64,
                    sv_tested: sv_tested.max(0) as u64,
                    sv_login: sv_login.max(0) as u64,
                    maxwait_seconds: maxwait.max(0) as f64,
                    avg_query_time_ms: 0.0,
                    pool_mode,
                });
            }
            (true, pools, truncated)
        }
        Err(_) => {
            // Native PostgreSQL fallback: group pg_stat_activity by datname, usename
            let rows = client
                .query(POOL_GROUPS_SQL, &[])
                .await
                .map_err(|e| from_query_error(&e, 1))?;

            let truncated = rows.len() > crate::pool::MAX_POOL_ROWS;
            let mut pools = Vec::with_capacity(rows.len().min(crate::pool::MAX_POOL_ROWS));
            for r in rows.into_iter().take(crate::pool::MAX_POOL_ROWS) {
                pools.push(PgBouncerPool {
                    database: r.get::<_, String>(0),
                    user: r.get::<_, String>(1),
                    cl_active: r.get::<_, i64>(2).max(0) as u64,
                    cl_waiting: r.get::<_, i64>(3).max(0) as u64,
                    sv_active: r.get::<_, i64>(4).max(0) as u64,
                    sv_idle: r.get::<_, i64>(5).max(0) as u64,
                    sv_used: r.get::<_, i64>(6).max(0) as u64,
                    sv_tested: r.get::<_, i64>(7).max(0) as u64,
                    sv_login: r.get::<_, i64>(8).max(0) as u64,
                    maxwait_seconds: r.get::<_, f64>(9).max(0.0),
                    avg_query_time_ms: r.get::<_, f64>(10).max(0.0),
                    pool_mode: r.get::<_, String>(11),
                });
            }
            (false, pools, truncated)
        }
    };

    // 2. Server connection capacity, state breakdown, and headroom. PostgreSQL
    // hides the type and state of other roles' sessions from a role without
    // pg_read_all_stats. Those with a database and a role still hold a slot.
    let server_stats = {
        let stats_query = "SELECT \
            COUNT(*)::bigint AS total_connections, \
            COUNT(*) FILTER (WHERE state = 'active')::bigint AS active, \
            COUNT(*) FILTER (WHERE state = 'idle')::bigint AS idle, \
            COUNT(*) FILTER (WHERE state = 'idle in transaction')::bigint AS idle_in_transaction, \
            COUNT(*) FILTER (WHERE state = 'idle in transaction (aborted)')::bigint AS idle_in_transaction_aborted, \
            COUNT(*) FILTER (WHERE state = 'fastpath function call')::bigint AS fastpath, \
            COUNT(*) FILTER (WHERE state = 'disabled')::bigint AS disabled, \
            current_setting('max_connections')::bigint AS max_connections, \
            current_setting('superuser_reserved_connections')::bigint AS superuser_reserved_connections, \
            COUNT(*) FILTER (WHERE backend_type IS NULL)::bigint AS hidden \
            FROM pg_catalog.pg_stat_activity \
            WHERE backend_type = 'client backend' \
               OR (backend_type IS NULL AND datid IS NOT NULL AND usesysid IS NOT NULL);";

        match client.query_one(stats_query, &[]).await {
            Ok(row) => Some(ServerConnectionStats {
                total_connections: row.get::<_, i64>(0).max(0) as u64,
                hidden: row.get::<_, i64>(9).max(0) as u64,
                active: row.get::<_, i64>(1).max(0) as u64,
                idle: row.get::<_, i64>(2).max(0) as u64,
                idle_in_transaction: row.get::<_, i64>(3).max(0) as u64,
                idle_in_transaction_aborted: row.get::<_, i64>(4).max(0) as u64,
                fastpath: row.get::<_, i64>(5).max(0) as u64,
                disabled: row.get::<_, i64>(6).max(0) as u64,
                max_connections: row.get::<_, i64>(7).max(0) as u64,
                superuser_reserved_connections: row.get::<_, i64>(8).max(0) as u64,
            }),
            Err(error) => {
                not_available.push(MissingPart::new(
                    "server_stats",
                    from_query_error(&error, 1).headline,
                ));
                None
            }
        }
    };

    // 3. Waiting or lock-blocked client forensics
    let (waiting_clients, truncated_waiting_clients) = {
        let rows = client
            .query(POOL_WAITING_CLIENTS_SQL, &[])
            .await
            .unwrap_or_else(|error| {
                not_available.push(MissingPart::new(
                    "waiting_clients",
                    from_query_error(&error, 1).headline,
                ));
                Vec::new()
            });

        let truncated = rows.len() > crate::pool::MAX_WAITING_CLIENTS;
        let mut metrics = Vec::with_capacity(rows.len().min(crate::pool::MAX_WAITING_CLIENTS));
        for r in rows.into_iter().take(crate::pool::MAX_WAITING_CLIENTS) {
            metrics.push(ClientWaitMetric {
                pid: r.get::<_, i32>(0).max(0) as u32,
                database: r.get::<_, String>(1),
                user: r.get::<_, String>(2),
                application_name: r.get::<_, String>(3),
                client_addr: Some(r.get::<_, String>(4)),
                wait_event_type: r.get::<_, Option<String>>(5),
                wait_event: r.get::<_, Option<String>>(6),
                query: r.get::<_, String>(7),
                state: r.get::<_, String>(8),
                duration_seconds: r.get::<_, f64>(9).max(0.0),
            });
        }
        (metrics, truncated)
    };

    Ok(PoolReport {
        is_pgbouncer,
        server_stats,
        pools,
        waiting_clients,
        truncated_pools,
        truncated_waiting_clients,
        not_available,
    })
}

/// Queries PostgreSQL catalog for tables and columns, scoring them with PII detection
/// heuristics to generate automated masking rules and view policies.
pub async fn analyze_data_masking(
    client: &tokio_postgres::Client,
    schema: Option<&str>,
) -> Result<crate::mask::MaskReport, Diagnostic> {
    use crate::mask::{MaskReport, MaskRule, PiiCandidate, PiiType, TableMaskPolicy};
    use std::collections::HashMap;

    if let Some(name) = schema {
        let exists = client
            .query(
                "SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1::text",
                &[&name],
            )
            .await
            .map_err(|e| from_query_error(&e, 1))?;
        if exists.is_empty() {
            return Err(Diagnostic::new(
                DiagnosticKind::Query,
                format!("schema \"{name}\" does not exist"),
                "looking for sensitive columns",
            )
            .next_action("check the name; it is case-sensitive"));
        }
    }

    // information_schema leaves out every table that the role has no privilege on,
    // so "nothing found" could mean "nothing seen". The catalog names them all.
    let columns_query = "SELECT \
        n.nspname::text, \
        c.relname::text, \
        a.attname::text, \
        pg_catalog.format_type(a.atttypid, NULL)::text \
        FROM pg_catalog.pg_attribute a \
        JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
        WHERE c.relkind IN ('r', 'p') \
          AND a.attnum > 0 \
          AND NOT a.attisdropped \
          AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast') \
          AND NOT pg_catalog.pg_is_other_temp_schema(n.oid) \
          AND ($1::text IS NULL OR n.nspname = $1::text) \
        ORDER BY n.nspname, c.relname, a.attnum;";

    let rows = client
        .query(columns_query, &[&schema])
        .await
        .map_err(|e| from_query_error(&e, 1))?;

    let columns_checked = rows.len();
    let mut candidates = Vec::new();
    let mut table_rules: HashMap<(String, String), Vec<(String, MaskRule)>> = HashMap::new();
    let mut table_cols: HashMap<(String, String), Vec<String>> = HashMap::new();

    for r in rows {
        let sch: String = r.get(0);
        let tbl: String = r.get(1);
        let col: String = r.get(2);
        let dtype: String = r.get(3);

        table_cols
            .entry((sch.clone(), tbl.clone()))
            .or_default()
            .push(col.clone());

        if let Some(pii) = PiiType::infer_from_name(&col) {
            let rule = pii.default_rule();
            let confidence = if col.eq_ignore_ascii_case(pii.label()) {
                95
            } else {
                85
            };
            candidates.push(PiiCandidate {
                schema: sch.clone(),
                table: tbl.clone(),
                column: col.clone(),
                data_type: dtype,
                pii_type: pii,
                rule: rule.clone(),
                confidence,
            });
            table_rules.entry((sch, tbl)).or_default().push((col, rule));
        }
    }

    let tables_checked = table_cols.len();
    let mut policies = Vec::with_capacity(table_rules.len());
    for ((sch, tbl), rules) in table_rules {
        let all_columns = table_cols
            .remove(&(sch.clone(), tbl.clone()))
            .unwrap_or_default();
        policies.push(TableMaskPolicy {
            schema: sch,
            table: tbl,
            all_columns,
            column_rules: rules,
        });
    }

    policies.sort_by(|a, b| (&a.schema, &a.table).cmp(&(&b.schema, &b.table)));

    Ok(MaskReport {
        candidates,
        policies,
        tables_checked,
        columns_checked,
    })
}

/// Discovers table dependencies (foreign keys) and constructs a topological graph.
///
/// A partitioned table is one table here. Its partitions are never listed beside
/// it, and a foreign key of a partition counts for the whole table.
pub async fn discover_table_dependencies(
    client: &Client,
    schema: Option<&str>,
) -> Result<crate::sync::DependencyGraph, Diagnostic> {
    use crate::sync::{DependencyGraph, ForeignKeyEdge, TableKey};

    let tables_sql = r#"
        SELECT
            ns.nspname::text AS schema_name,
            c.relname::text AS table_name
        FROM pg_class c
        JOIN pg_namespace ns ON ns.oid = c.relnamespace
        WHERE c.relkind IN ('r', 'p')
          AND NOT c.relispartition
          AND c.relpersistence IN ('p', 'u')
          AND ($1::text IS NULL OR ns.nspname = $1)
          AND ns.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        ORDER BY ns.nspname, c.relname;
    "#;
    let table_rows = client
        .query(tables_sql, &[&schema])
        .await
        .map_err(|e| from_query_error(&e, 0))?;

    let mut tables = Vec::with_capacity(table_rows.len());
    for row in table_rows {
        let s: String = row.get("schema_name");
        let t: String = row.get("table_name");
        tables.push(TableKey::new(s, t));
    }

    let fks_sql = r#"
        SELECT
            con.conname::text AS constraint_name,
            ns_src.nspname::text AS from_schema,
            c_src.relname::text AS from_table,
            ns_dst.nspname::text AS to_schema,
            c_dst.relname::text AS to_table
        FROM pg_constraint con
        JOIN pg_class c_src ON c_src.oid = COALESCE(pg_partition_root(con.conrelid), con.conrelid)
        JOIN pg_namespace ns_src ON ns_src.oid = c_src.relnamespace
        JOIN pg_class c_dst ON c_dst.oid = COALESCE(pg_partition_root(con.confrelid), con.confrelid)
        JOIN pg_namespace ns_dst ON ns_dst.oid = c_dst.relnamespace
        WHERE con.contype = 'f'
          AND c_src.relpersistence IN ('p', 'u')
          AND c_dst.relpersistence IN ('p', 'u')
          AND ($1::text IS NULL OR ns_src.nspname = $1)
          AND ns_src.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
          AND ns_dst.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        ORDER BY ns_src.nspname, c_src.relname, con.conname;
    "#;
    let fk_rows = client
        .query(fks_sql, &[&schema])
        .await
        .map_err(|e| from_query_error(&e, 0))?;

    let mut edges = Vec::with_capacity(fk_rows.len());
    for row in fk_rows {
        let constraint_name: String = row.get("constraint_name");
        let from_schema: String = row.get("from_schema");
        let from_table: String = row.get("from_table");
        let to_schema: String = row.get("to_schema");
        let to_table: String = row.get("to_table");
        edges.push(ForeignKeyEdge {
            from: TableKey::new(from_schema, from_table),
            to: TableKey::new(to_schema, to_table),
            constraint_name,
        });
    }

    Ok(DependencyGraph::build(&tables, &edges))
}

/// Discovers the tables that `schema` and `names` stand for.
///
/// # Errors
///
/// Refuses a name that fits no table or several, and a schema without tables.
pub async fn discover_selected_tables(
    client: &Client,
    schema: Option<&str>,
    names: &[String],
) -> Result<crate::sync::DependencyGraph, Diagnostic> {
    use crate::sync::preflight::{SelectionError, select_tables};

    // Every schema is read, so that a name can be refused as ambiguous.
    let graph = discover_table_dependencies(client, None).await?;
    let known: Vec<_> = graph.nodes.iter().map(|node| node.key.clone()).collect();
    let refuse =
        |headline: String| Diagnostic::new(DiagnosticKind::Usage, headline, "choosing the tables");
    match select_tables(&known, schema, names) {
        Ok(chosen) => Ok(graph.restricted_to(&chosen)),
        Err(SelectionError::Unusable(reason)) => Err(refuse(format!("cannot use --table {reason}"))
            .next_action(
                "pass name or schema.name, and quote a part that contains a dot, for example '\"my.schema\".orders'",
            )),
        Err(SelectionError::Ambiguous(tables)) => {
            let shown: Vec<_> = tables.iter().map(crate::sync::TableKey::display).collect();
            Err(refuse(format!(
                "--table {} fits more than one table",
                tables[0].table
            ))
            .likely_cause(format!("it could mean {}", shown.join(" or ")))
            .next_action("pass schema.name, or add --schema"))
        }
        Err(SelectionError::EmptySchema(schema)) => {
            let exists = client
                .query_opt("SELECT 1 FROM pg_namespace WHERE nspname = $1", &[&schema])
                .await
                .map_err(|e| from_query_error(&e, 0))?
                .is_some();
            Err(refuse(if exists {
                format!("the schema {schema} has no tables of its own to use")
            } else {
                format!("there is no schema named {schema}")
            })
            .likely_cause(if exists {
                "only ordinary and partitioned tables count; a partition belongs to its partitioned table"
            } else {
                "--schema takes the exact name, with the same upper and lower case"
            }))
        }
        Err(SelectionError::NoMatch { schema, table }) => {
            // The same name can still be something else, such as a partition.
            let other = client
                .query_opt(
                    r#"
        SELECT c.relkind::text AS relkind, c.relispartition,
               root_ns.nspname::text AS root_schema, root.relname::text AS root_table
        FROM pg_class c
        JOIN pg_namespace ns ON ns.oid = c.relnamespace
        LEFT JOIN pg_class root ON root.oid = pg_partition_root(c.oid)
        LEFT JOIN pg_namespace root_ns ON root_ns.oid = root.relnamespace
        WHERE c.relname = $1 AND ($2::text IS NULL OR ns.nspname = $2)
        ORDER BY c.relispartition DESC, ns.nspname
        LIMIT 1"#,
                    &[&table, &schema],
                )
                .await
                .map_err(|e| from_query_error(&e, 0))?;
            let shown = match &schema {
                Some(schema) => format!("{schema}.{table}"),
                None => table,
            };
            let diagnostic = refuse(format!("no table is named {shown}"));
            Err(match other {
                Some(row) if row.get("relispartition") => {
                    let root = crate::sync::TableKey::new(
                        row.get::<_, String>("root_schema"),
                        row.get::<_, String>("root_table"),
                    )
                    .display();
                    diagnostic
                        .likely_cause(format!("it is a partition, and its rows belong to {root}"))
                        .next_action(format!("pass --table {root}"))
                }
                Some(_) => diagnostic
                    .likely_cause("something has this name, but not an ordinary, partitioned or permanent table"),
                None => diagnostic.likely_cause(
                    "--table takes the exact name, with the same upper and lower case, or schema.name",
                ),
            })
        }
    }
}

/// Analyzes PostgreSQL tables, constraints, foreign keys, and column types to build
/// an ordered synthetic fixture generation plan respecting referential integrity.
pub async fn analyze_seed_plan(
    client: &Client,
    schema: Option<&str>,
) -> Result<Vec<crate::seed::TableGenerator>, Diagnostic> {
    use crate::seed::{ColumnGenerator, SeedStrategy, TableGenerator};
    use crate::sync::TableKey;
    use std::collections::HashMap;

    let graph = discover_table_dependencies(client, schema).await?;
    if graph.nodes.is_empty() {
        return Ok(Vec::new());
    }
    let plan = graph.compute_sync_plan();

    // Discover columns, data types, nullability, primary keys, and foreign keys
    let cols_sql = r#"
        SELECT
            ns.nspname::text AS schema_name,
            c.relname::text AS table_name,
            a.attname::text AS column_name,
            format_type(COALESCE(NULLIF(t.typbasetype, 0), t.oid),
                        CASE WHEN t.typbasetype <> 0 THEN t.typtypmod ELSE a.atttypmod END)::text AS data_type,
            NOT a.attnotnull AS is_nullable,
            a.attidentity <> '' AS is_identity,
            COALESCE(pk.is_pk, false) AS is_pk,
            EXISTS (
                SELECT 1 FROM pg_constraint con
                JOIN pg_attribute g ON g.attrelid = con.conrelid AND g.attnum = ANY(con.conkey)
                WHERE con.contype = 'p' AND con.conrelid = c.oid AND g.attgenerated <> ''
            ) AS computes_key,
            ARRAY(
                SELECT e.enumlabel::text FROM pg_enum e
                WHERE e.enumtypid = COALESCE(NULLIF(t.typbasetype, 0), t.oid)
                ORDER BY e.enumsortorder
            ) AS enum_choices,
            fk.parent_schema,
            fk.parent_table,
            fk.parent_column
        FROM pg_class c
        JOIN pg_namespace ns ON ns.oid = c.relnamespace
        JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
            AND a.attgenerated = '' -- PostgreSQL computes these and refuses a value
        JOIN pg_type t ON t.oid = a.atttypid
        LEFT JOIN (
            SELECT conrelid, unnest(conkey) AS attnum, true AS is_pk
            FROM pg_constraint
            WHERE contype = 'p'
        ) pk ON pk.conrelid = c.oid AND pk.attnum = a.attnum
        -- At most one, so that a column with two foreign keys is listed once. A
        -- foreign key to a partitioned table has a copy for each partition.
        LEFT JOIN LATERAL (
            SELECT
                ns_dst.nspname::text AS parent_schema,
                c_dst.relname::text AS parent_table,
                a_dst.attname::text AS parent_column
            FROM pg_constraint con
            JOIN pg_class c_dst ON c_dst.oid = con.confrelid
            JOIN pg_namespace ns_dst ON ns_dst.oid = c_dst.relnamespace
            JOIN pg_attribute a_dst ON a_dst.attrelid = con.confrelid AND a_dst.attnum = con.confkey[1]
            WHERE con.contype = 'f' AND array_length(con.conkey, 1) = 1
              AND con.conparentid = 0
              AND con.conrelid = c.oid AND con.conkey[1] = a.attnum
              AND c_dst.relpersistence IN ('p', 'u')
            ORDER BY con.conname
            LIMIT 1
        ) fk ON true
        WHERE c.relkind IN ('r', 'p')
          AND NOT c.relispartition
          AND c.relpersistence IN ('p', 'u')
          AND ($1::text IS NULL OR ns.nspname = $1)
          AND ns.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        ORDER BY ns.nspname, c.relname, a.attnum;
    "#;
    let col_rows = client
        .query(cols_sql, &[&schema])
        .await
        .map_err(|e| from_query_error(&e, 0))?;

    let mut table_cols: HashMap<TableKey, TableGenerator> = HashMap::new();
    for row in col_rows {
        let schema_name: String = row.get("schema_name");
        let table_name: String = row.get("table_name");
        let col_name: String = row.get("column_name");
        let data_type: String = row.get("data_type");
        let is_nullable: bool = row.get("is_nullable");
        let is_pk: bool = row.get("is_pk");

        let parent_ref = match (
            row.get::<_, Option<String>>("parent_schema"),
            row.get::<_, Option<String>>("parent_table"),
            row.get::<_, Option<String>>("parent_column"),
        ) {
            (Some(ps), Some(pt), Some(pc)) => Some((TableKey::new(ps, pt), pc)),
            _ => None,
        };

        let enum_choices: Vec<String> = row.get("enum_choices");

        let mut col = ColumnGenerator::infer(
            &col_name,
            &data_type,
            is_pk,
            is_nullable,
            parent_ref.as_ref().map(|(tk, c)| (tk, c.as_str())),
            Some(&enum_choices),
        );
        let is_identity: bool = row.get("is_identity");
        if is_identity && parent_ref.is_none() {
            col.strategy = SeedStrategy::IntegerSequence { start: 1, step: 1 };
        }

        let key = TableKey::new(schema_name, table_name);
        let table = table_cols
            .entry(key.clone())
            .or_insert_with(|| TableGenerator {
                key,
                columns: Vec::new(),
                has_identity: false,
                computes_key: row.get("computes_key"),
                composite_foreign_keys: Vec::new(),
                unique_keys: Vec::new(),
            });
        table.has_identity |= is_identity;
        table.columns.push(col);
    }

    // Discover multi-column foreign keys in exact constraint ordinality order.
    let composite_fks_sql = r#"
        SELECT
            con.conname::text AS constraint_name,
            src_ns.nspname::text AS child_schema,
            src_cls.relname::text AS child_table,
            ARRAY(
                SELECT att.attname::text
                FROM unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord)
                JOIN pg_catalog.pg_attribute att
                  ON att.attrelid = con.conrelid AND att.attnum = k.attnum
                ORDER BY k.ord
            ) AS child_columns,
            tgt_ns.nspname::text AS parent_schema,
            tgt_cls.relname::text AS parent_table,
            ARRAY(
                SELECT att.attname::text
                FROM unnest(con.confkey) WITH ORDINALITY AS k(attnum, ord)
                JOIN pg_catalog.pg_attribute att
                  ON att.attrelid = con.confrelid AND att.attnum = k.attnum
                ORDER BY k.ord
            ) AS parent_columns,
            con.confmatchtype = 'f' AS match_full
        FROM pg_catalog.pg_constraint con
        JOIN pg_catalog.pg_class src_cls ON src_cls.oid = con.conrelid
        JOIN pg_catalog.pg_namespace src_ns ON src_ns.oid = src_cls.relnamespace
        JOIN pg_catalog.pg_class tgt_cls ON tgt_cls.oid = con.confrelid
        JOIN pg_catalog.pg_namespace tgt_ns ON tgt_ns.oid = tgt_cls.relnamespace
        WHERE con.contype = 'f'
          AND array_length(con.conkey, 1) > 1
          AND con.conparentid = 0
          AND src_cls.relkind IN ('r', 'p')
          AND NOT src_cls.relispartition
          AND src_cls.relpersistence IN ('p', 'u')
          AND tgt_cls.relpersistence IN ('p', 'u')
          AND ($1::text IS NULL OR src_ns.nspname = $1)
          AND src_ns.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        ORDER BY src_ns.nspname, src_cls.relname, con.conname;
    "#;
    let fk_rows = client
        .query(composite_fks_sql, &[&schema])
        .await
        .map_err(|e| from_query_error(&e, 0))?;
    let mut full_keys: Vec<(TableKey, Vec<String>)> = Vec::new();
    for row in fk_rows {
        let child_key = TableKey::new(
            row.get::<_, String>("child_schema"),
            row.get::<_, String>("child_table"),
        );
        if let Some(table) = table_cols.get_mut(&child_key) {
            table
                .composite_foreign_keys
                .push(crate::seed::CompositeForeignKey {
                    name: row.get("constraint_name"),
                    columns: row.get("child_columns"),
                    parent_table: TableKey::new(
                        row.get::<_, String>("parent_schema"),
                        row.get::<_, String>("parent_table"),
                    ),
                    parent_columns: row.get("parent_columns"),
                });
            if row.get("match_full") {
                full_keys.push((child_key, row.get("child_columns")));
            }
        }
    }
    // Unique constraints and indexes. Of an index on an expression, such as `lower(email)`,
    // the columns count that it reads, because another text mostly gives another value. A
    // generated column stands for those it is made of: PostgreSQL 14 notes them at the
    // column, and later versions at its expression.
    let unique_sql = r#"
        WITH made AS (
            SELECT def.adrelid AS relation, def.adnum AS attnum, d.refobjsubid AS source
            FROM pg_catalog.pg_attrdef def
            JOIN pg_catalog.pg_attribute a ON a.attrelid = def.adrelid AND a.attnum = def.adnum
            JOIN pg_catalog.pg_depend d
              ON d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass
             AND d.refobjid = def.adrelid AND d.refobjsubid NOT IN (0, def.adnum)
             AND ((d.classid = 'pg_catalog.pg_attrdef'::pg_catalog.regclass AND d.objid = def.oid)
                  OR (d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass
                      AND d.objid = def.adrelid AND d.objsubid = def.adnum))
            WHERE a.attgenerated <> ''
        ), keys AS (
            SELECT i.*, ic.relname AS index_name,
                (i.indkey::integer[])[0:i.indnkeyatts - 1] AS plain,
                ARRAY(
                    SELECT d.refobjsubid FROM pg_catalog.pg_depend d
                    WHERE d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass
                      AND d.objid = i.indexrelid
                      AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass
                      AND d.refobjid = i.indrelid AND d.refobjsubid > 0
                ) AS read
            FROM pg_catalog.pg_index i
            JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid
            WHERE i.indisunique AND NOT i.indisprimary
              AND NOT (i.indexprs IS NOT NULL AND i.indpred IS NOT NULL)
        )
        SELECT
            ns.nspname::text AS schema_name,
            c.relname::text AS table_name,
            ARRAY(
                SELECT a.attname::text
                FROM pg_catalog.pg_attribute a
                WHERE a.attrelid = c.oid AND a.attnum IN (
                    SELECT COALESCE(made.source, part.attnum)
                    FROM unnest(CASE WHEN k.indexprs IS NULL THEN k.plain ELSE k.read END)
                         AS part(attnum)
                    LEFT JOIN made ON made.relation = c.oid AND made.attnum = part.attnum)
                ORDER BY a.attnum
            ) AS key_columns,
            ARRAY(
                SELECT a.attname::text
                FROM pg_catalog.pg_attribute a
                WHERE k.indpred IS NOT NULL AND a.attrelid = c.oid
                  AND a.attnum = ANY (k.read)
                  AND (a.attnum <> ALL (k.indkey::integer[]) OR k.read <@ k.indkey::integer[])
            ) AS only_where,
            COALESCE((to_jsonb(k) ->> 'indnullsnotdistinct')::boolean, false) AS empty_repeats
        FROM keys k
        JOIN pg_catalog.pg_class c ON c.oid = k.indrelid
        JOIN pg_catalog.pg_namespace ns ON ns.oid = c.relnamespace
        WHERE c.relkind IN ('r', 'p')
          AND NOT c.relispartition
          AND ($1::text IS NULL OR ns.nspname = $1)
          AND ns.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
        ORDER BY ns.nspname, c.relname, k.index_name;
    "#;
    let unique_rows = client
        .query(unique_sql, &[&schema])
        .await
        .map_err(|e| from_query_error(&e, 0))?;
    for row in unique_rows {
        let key = TableKey::new(
            row.get::<_, String>("schema_name"),
            row.get::<_, String>("table_name"),
        );
        if let Some(table) = table_cols.get_mut(&key) {
            table.unique_keys.push(crate::seed::UniqueKey {
                columns: row.get("key_columns"),
                only_where: row.get("only_where"),
                empty_repeats: row.get("empty_repeats"),
            });
        }
    }

    // MATCH FULL refuses a key that is empty in part. So where one column always has a
    // value, or gets it from another key, the others need one too.
    for (child_key, columns) in full_keys {
        let Some(table) = table_cols.get_mut(&child_key) else {
            continue;
        };
        let holders = |name: &String| {
            let keys = table.composite_foreign_keys.iter();
            keys.filter(|fk| fk.columns.contains(name)).count()
        };
        let is_shared = columns.iter().any(|name| holders(name) > 1);
        let mut found: Vec<&mut ColumnGenerator> = table
            .columns
            .iter_mut()
            .filter(|column| columns.contains(&column.name))
            .collect();
        if is_shared || found.iter().any(|column| !column.is_nullable) {
            for column in &mut found {
                column.is_nullable = false;
            }
        }
    }

    // Assemble in topological insertion order (parents first)
    let mut result = Vec::with_capacity(plan.insert_order.len());
    for key in &plan.insert_order {
        result.extend(table_cols.remove(key));
    }

    // Append any remaining tables
    result.extend(table_cols.into_values());

    Ok(result)
}

/// The columns that an index only includes stand in `indkey` after the key.
pub(crate) const DIAGRAM_COLUMNS_QUERY: &str = "SELECT \
     n.nspname::text AS schema, \
     c.relname::text AS table_name, \
     a.attname::text AS column_name, \
     pg_catalog.format_type(a.atttypid, a.atttypmod)::text AS data_type, \
     NOT a.attnotnull AS nullable, \
     COALESCE(BOOL_OR(i.indisprimary), false) AS is_pk, \
     COALESCE(BOOL_OR(i.indisunique AND NOT i.indisprimary AND i.indnkeyatts = 1 \
         AND i.indpred IS NULL AND i.indisvalid), false) AS is_unique \
     FROM pg_catalog.pg_class c \
     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
     LEFT JOIN pg_catalog.pg_attribute a \
       ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
     LEFT JOIN pg_catalog.pg_index i \
       ON i.indrelid = c.oid AND a.attnum = ANY ((i.indkey::smallint[])[0:i.indnkeyatts - 1]) \
     WHERE c.relkind IN ('r', 'p') \
       AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
       AND ($1::text IS NULL OR n.nspname = $1) \
     GROUP BY n.nspname, c.relname, a.attnum, a.attname, a.atttypid, a.atttypmod, a.attnotnull \
     ORDER BY n.nspname, c.relname, a.attnum";

/// A foreign key to a partitioned table has a copy in the same table for each
/// partition, and only the declared one is an edge.
pub(crate) const DIAGRAM_FK_QUERY: &str = "SELECT \
     con.conname::text AS constraint_name, \
     src_ns.nspname::text AS source_schema, \
     src_cls.relname::text AS source_table, \
     ARRAY( \
         SELECT att.attname::text \
         FROM unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord) \
         JOIN pg_catalog.pg_attribute att \
           ON att.attrelid = con.conrelid AND att.attnum = k.attnum \
         ORDER BY k.ord \
     ) AS source_columns, \
     tgt_ns.nspname::text AS target_schema, \
     tgt_cls.relname::text AS target_table, \
     ARRAY( \
         SELECT att.attname::text \
         FROM unnest(con.confkey) WITH ORDINALITY AS k(attnum, ord) \
         JOIN pg_catalog.pg_attribute att \
           ON att.attrelid = con.confrelid AND att.attnum = k.attnum \
         ORDER BY k.ord \
     ) AS target_columns, \
     EXISTS( \
         SELECT 1 FROM pg_catalog.pg_index idx \
         WHERE idx.indrelid = con.conrelid \
           AND idx.indisunique \
           AND idx.indpred IS NULL \
           AND idx.indisvalid \
           AND con.conkey @> (idx.indkey::smallint[])[0:idx.indnkeyatts - 1] \
     ) AS is_one_to_one, \
     EXISTS( \
         SELECT 1 FROM unnest(con.conkey) AS k(attnum) \
         JOIN pg_catalog.pg_attribute att \
           ON att.attrelid = con.conrelid AND att.attnum = k.attnum \
         WHERE NOT att.attnotnull \
     ) AS is_nullable \
     FROM pg_catalog.pg_constraint con \
     JOIN pg_catalog.pg_class src_cls ON src_cls.oid = con.conrelid \
     JOIN pg_catalog.pg_namespace src_ns ON src_ns.oid = src_cls.relnamespace \
     JOIN pg_catalog.pg_class tgt_cls ON tgt_cls.oid = con.confrelid \
     JOIN pg_catalog.pg_namespace tgt_ns ON tgt_ns.oid = tgt_cls.relnamespace \
     WHERE con.contype = 'f' \
       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint whole \
                       WHERE whole.oid = con.conparentid AND whole.conrelid = con.conrelid) \
       AND src_ns.nspname !~ '^pg_' AND src_ns.nspname <> 'information_schema' \
       AND tgt_ns.nspname !~ '^pg_' AND tgt_ns.nspname <> 'information_schema' \
       AND ($1::text IS NULL OR src_ns.nspname = $1 OR tgt_ns.nspname = $1) \
     ORDER BY src_ns.nspname, src_cls.relname, con.conname";

pub(crate) const AUDIT_TABLES_RLS_QUERY: &str = "SELECT \
     n.nspname::text AS schema, \
     c.relname::text AS table_name, \
     pg_catalog.pg_get_userbyid(c.relowner)::text AS owner, \
     c.relrowsecurity AS rls_enabled, \
     c.relforcerowsecurity AS rls_forced \
     FROM pg_catalog.pg_class c \
     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
     WHERE c.relkind IN ('r', 'p') \
       AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
       AND ($1::text IS NULL OR n.nspname = $1) \
     ORDER BY n.nspname, c.relname";

pub(crate) const AUDIT_POLICIES_QUERY: &str = "SELECT \
     n.nspname::text AS schema, \
     c.relname::text AS table_name, \
     p.polname::text AS policy_name, \
     p.polpermissive AS permissive, \
     CASE p.polcmd \
         WHEN '*' THEN 'ALL' \
         WHEN 'r' THEN 'SELECT' \
         WHEN 'a' THEN 'INSERT' \
         WHEN 'w' THEN 'UPDATE' \
         WHEN 'd' THEN 'DELETE' \
         ELSE p.polcmd::text \
     END AS command, \
     CASE \
         WHEN p.polroles = ARRAY[0::oid] THEN ARRAY[]::text[] \
         ELSE ARRAY( \
             SELECT r.rolname::text \
             FROM unnest(p.polroles) AS roid \
             JOIN pg_catalog.pg_roles r ON r.oid = roid \
             ORDER BY r.rolname \
         ) \
     END AS roles, \
     pg_catalog.pg_get_expr(p.polqual, p.polrelid)::text AS using_expr, \
     pg_catalog.pg_get_expr(p.polwithcheck, p.polrelid)::text AS with_check_expr \
     FROM pg_catalog.pg_policy p \
     JOIN pg_catalog.pg_class c ON c.oid = p.polrelid \
     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
     WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
       AND ($1::text IS NULL OR n.nspname = $1) \
     ORDER BY n.nspname, c.relname, p.polname";

// What `information_schema.role_table_grants` and `role_column_grants` show a
// superuser, and the materialized views and `MAINTAIN` that those views leave out.
// To any other role they show only the grants which the role gave or got. A grant
// on columns is written as GRANT takes it: `SELECT (email, phone)`.
pub(crate) const AUDIT_GRANTS_QUERY: &str = "WITH relations AS ( \
         SELECT c.oid, n.nspname, c.relname, c.relowner, \
             COALESCE(c.relacl, pg_catalog.acldefault('r', c.relowner)) AS acl \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relkind IN ('r', 'v', 'm', 'f', 'p') \
           AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
           AND ($1::text IS NULL OR n.nspname = $1) \
     ), column_grants AS ( \
         SELECT t.oid, t.nspname, t.relname, t.relowner, a.grantee, a.privilege_type, \
             att.attnum, att.attname, bool_or(a.is_grantable) AS is_grantable \
         FROM relations t \
         JOIN pg_catalog.pg_attribute att ON att.attrelid = t.oid AND NOT att.attisdropped \
         CROSS JOIN LATERAL pg_catalog.aclexplode(att.attacl) a \
         GROUP BY t.oid, t.nspname, t.relname, t.relowner, a.grantee, a.privilege_type, \
             att.attnum, att.attname \
     ), grants AS ( \
         SELECT t.oid, t.nspname, t.relname, t.relowner, a.grantee, \
             a.privilege_type COLLATE \"C\" AS privilege, a.is_grantable \
         FROM relations t \
         CROSS JOIN LATERAL pg_catalog.aclexplode(t.acl) a \
         UNION ALL \
         SELECT g.oid, g.nspname, g.relname, g.relowner, g.grantee, \
             pg_catalog.format('%s (%s)', g.privilege_type, \
                 pg_catalog.string_agg(pg_catalog.quote_ident(g.attname), ', ' \
                     ORDER BY g.attnum)) COLLATE \"C\", \
             g.is_grantable \
         FROM column_grants g \
         GROUP BY g.oid, g.nspname, g.relname, g.relowner, g.grantee, g.privilege_type, \
             g.is_grantable \
     ) \
     SELECT \
     g.nspname::text AS schema, \
     g.relname::text AS table_name, \
     COALESCE(r.rolname, 'PUBLIC')::text AS grantee, \
     ARRAY_AGG(DISTINCT g.privilege ORDER BY g.privilege) AS privileges, \
     COALESCE(ARRAY_AGG(DISTINCT g.privilege ORDER BY g.privilege) \
         FILTER (WHERE g.is_grantable \
                    OR pg_catalog.pg_has_role(g.grantee, g.relowner, 'USAGE')), \
         ARRAY[]::text[]) AS grantable \
     FROM grants g \
     LEFT JOIN pg_catalog.pg_roles r ON r.oid = g.grantee \
     WHERE g.grantee = 0 OR r.oid IS NOT NULL \
     GROUP BY g.oid, g.nspname, g.relname, g.grantee, r.rolname \
     ORDER BY g.nspname, g.relname, COALESCE(r.rolname, 'PUBLIC')";

pub(crate) const TELEMETRY_DATABASES_SQL: &str = "SELECT datname::text, xact_commit::bigint, xact_rollback::bigint, \
     deadlocks::bigint, conflicts::bigint, temp_files::bigint, \
     temp_bytes::bigint \
     FROM pg_catalog.pg_stat_database \
     WHERE datname IS NOT NULL \
     ORDER BY (xact_commit + xact_rollback) DESC LIMIT 51;";

pub(crate) const POOL_GROUPS_SQL: &str = "SELECT \
    COALESCE(datname::text, '[global]') AS database, \
    COALESCE(usename::text, '[unknown]') AS username, \
    COUNT(*) FILTER (WHERE state = 'active')::bigint AS cl_active, \
    COUNT(*) FILTER (WHERE wait_event_type IS NOT NULL AND state = 'active')::bigint AS cl_waiting, \
    COUNT(*) FILTER (WHERE state = 'active')::bigint AS sv_active, \
    COUNT(*) FILTER (WHERE state = 'idle')::bigint AS sv_idle, \
    COUNT(*) FILTER (WHERE state = 'idle in transaction')::bigint AS sv_used, \
    0::bigint AS sv_tested, \
    0::bigint AS sv_login, \
    COALESCE(MAX(EXTRACT(EPOCH FROM (clock_timestamp() - state_change))) FILTER (WHERE state = 'active' AND wait_event_type IS NOT NULL), 0.0)::float8 AS maxwait, \
    0.0::float8 AS avg_query, \
    'direct'::text AS pool_mode \
    FROM pg_catalog.pg_stat_activity \
    WHERE backend_type = 'client backend' \
    GROUP BY datname, usename \
    ORDER BY cl_active DESC, sv_idle DESC LIMIT 51;";

pub(crate) const POOL_WAITING_CLIENTS_SQL: &str = "SELECT \
    pid::int4, \
    COALESCE(datname::text, '-') AS database, \
    COALESCE(usename::text, 'unknown') AS username, \
    COALESCE(application_name::text, '') AS application_name, \
    COALESCE(host(client_addr)::text, 'local') AS client_addr, \
    wait_event_type::text AS wait_event_type, \
    wait_event::text AS wait_event, \
    COALESCE(query::text, '') AS query, \
    COALESCE(state::text, 'unknown') AS state, \
    GREATEST(0.0, EXTRACT(EPOCH FROM (clock_timestamp() - COALESCE(query_start, state_change)))::float8) AS duration_seconds \
    FROM pg_catalog.pg_stat_activity \
    WHERE backend_type = 'client backend' \
      AND wait_event_type IS NOT NULL \
      AND wait_event_type != 'Activity' \
      AND wait_event_type != 'Client' \
    ORDER BY duration_seconds DESC \
    LIMIT 51;";

/// Row accessor for integer metrics emitted by PgBouncer's `SHOW POOLS` console,
/// which may type counters as `INT8`, `INT4`, `INT2`, or `TEXT` across versions.
pub(crate) trait PgBouncerIntSource {
    fn try_get_i64(&self, column: &str) -> Option<i64>;
    fn try_get_i32(&self, column: &str) -> Option<i32>;
    fn try_get_i16(&self, column: &str) -> Option<i16>;
    fn try_get_str(&self, column: &str) -> Option<&str>;
}

impl PgBouncerIntSource for tokio_postgres::Row {
    fn try_get_i64(&self, column: &str) -> Option<i64> {
        self.try_get::<_, Option<i64>>(column).ok().flatten()
    }

    fn try_get_i32(&self, column: &str) -> Option<i32> {
        self.try_get::<_, Option<i32>>(column).ok().flatten()
    }

    fn try_get_i16(&self, column: &str) -> Option<i16> {
        self.try_get::<_, Option<i16>>(column).ok().flatten()
    }

    fn try_get_str(&self, column: &str) -> Option<&str> {
        self.try_get::<_, Option<&str>>(column).ok().flatten()
    }
}

/// Decodes a PgBouncer integer metric regardless of wire type (`INT8`, `INT4`,
/// `INT2`, or `TEXT`), returning `0` for `NULL`, missing columns, or non-integer text.
pub(crate) fn decode_pgbouncer_i64(source: &impl PgBouncerIntSource, column: &str) -> i64 {
    if let Some(value) = source.try_get_i64(column) {
        return value;
    }
    if let Some(value) = source.try_get_i32(column) {
        return i64::from(value);
    }
    if let Some(value) = source.try_get_i16(column) {
        return i64::from(value);
    }
    if let Some(text) = source.try_get_str(column)
        && let Ok(value) = text.trim().parse::<i64>()
    {
        return value;
    }
    0
}

#[cfg(test)]
mod tests;
