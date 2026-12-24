//! What a sync checks before it writes: the selection, and that each
//! destination table can hold exactly the rows of its source table.

use super::TableKey;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::{parse_object_name, quote_identifier};

const TASK: &str = "checking what the sync would copy";
/// How many problems one message lists before it only counts the rest.
const LISTED: usize = 5;

/// One column of a table, as its own server describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnShape {
    /// Column name.
    pub name: String,
    /// The type as PostgreSQL writes it, for messages.
    pub data_type: String,
    /// What makes two types the same on two servers. `data_type` cannot say
    /// so, because it depends on each session's `search_path`.
    pub type_identity: Vec<Option<String>>,
    /// The expression of a generated column.
    pub generated: Option<String>,
    /// Whether binary COPY sends this value as an object id of its own server.
    pub holds_object_ids: bool,
}

/// What a sync needs to know about a table on one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableShape {
    /// The table.
    pub key: TableKey,
    /// `pg_class.relkind`, or `None` when the table does not exist.
    pub relkind: Option<String>,
    /// Whether row-level security applies to this role.
    pub row_security: bool,
    /// Whether one of its partitions is a foreign table.
    pub foreign_partition: bool,
    /// Enabled user triggers that the sync would fire.
    pub triggers: Vec<String>,
    /// Sequences owned by its columns.
    pub sequences: Vec<String>,
    /// Columns in table order.
    pub columns: Vec<ColumnShape>,
}

impl TableShape {
    fn is_partitioned(&self) -> bool {
        self.relkind.as_deref() == Some("p")
    }

    /// The table in a statement that must not reach inheritance children. A
    /// partitioned table always means its partitions, which hold its rows.
    #[must_use]
    pub fn own_rows_sql(&self) -> String {
        let only = if self.is_partitioned() { "" } else { "ONLY " };
        format!("{only}{}", self.key.qualified_sql())
    }

    fn copied_columns(&self) -> String {
        self.columns
            .iter()
            .filter(|column| column.generated.is_none())
            .map(|column| quote_identifier(&column.name))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The two COPY statements, both with the source's column list, so that a
    /// value always reaches the column of the same name.
    #[must_use]
    pub fn copy_statements(&self) -> (String, String) {
        let table = self.key.qualified_sql();
        let columns = self.copied_columns();
        let list = if columns.is_empty() {
            String::new()
        } else {
            format!(" ({columns})")
        };
        // PostgreSQL refuses COPY from a partitioned table by name.
        let source = if self.is_partitioned() {
            format!("(SELECT {columns} FROM {table})")
        } else {
            format!("{table}{list}")
        };
        (
            format!("COPY {source} TO STDOUT (FORMAT BINARY)"),
            format!("COPY {table}{list} FROM STDIN (FORMAT BINARY)"),
        )
    }
}

fn refusal(headline: impl Into<String>, problems: &[String], next: &str) -> Diagnostic {
    let mut cause = problems[..problems.len().min(LISTED)].join("; ");
    if problems.len() > LISTED {
        cause.push_str(&format!("; and {} more", problems.len() - LISTED));
    }
    Diagnostic::new(DiagnosticKind::Usage, headline, TASK)
        .likely_cause(cause)
        .next_action(next)
}

fn refuse_any(problems: &[String], headline: &str, next: &str) -> Result<(), Diagnostic> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(refusal(headline, problems, next))
    }
}

/// Refuses a source that would not give every row, or not the same values.
///
/// # Errors
///
/// Returns the refusal, naming the tables.
pub fn check_source(tables: &[TableShape]) -> Result<(), Diagnostic> {
    refuse_filtered_rows(tables, "source")?;
    let object_ids: Vec<String> = tables
        .iter()
        .flat_map(|table| {
            let key = table.key.display();
            table
                .columns
                .iter()
                .filter(|column| column.holds_object_ids && column.generated.is_none())
                .map(move |column| format!("{key}.{} is {}", column.name, column.data_type))
        })
        .collect();
    refuse_any(
        &object_ids,
        "nothing was copied, because a column holds object ids that mean something else on another server",
        "choose other tables with --table, and copy this one with ignatius export and import",
    )
}

/// Refuses a destination that could not hold exactly the source rows. Both
/// slices describe the same tables in the same order.
///
/// # Errors
///
/// Returns the refusal, naming the tables.
pub fn check_destination(
    source: &[TableShape],
    destination: &[TableShape],
    allow_triggers: bool,
) -> Result<(), Diagnostic> {
    let mut problems = Vec::new();
    for (from, to) in source.iter().zip(destination) {
        let key = from.key.display();
        match to.relkind.as_deref() {
            None => problems.push(format!("{key} does not exist on the destination")),
            Some("r" | "p") if to.foreign_partition => problems.push(format!(
                "{key} has a foreign table as a partition on the destination, which is outside its transaction"
            )),
            Some("r" | "p") => problems.extend(column_differences(from, to)),
            Some(_) => problems.push(format!("{key} is not a table on the destination")),
        }
    }
    refuse_any(
        &problems,
        "nothing was copied, because the destination tables do not match the source",
        "give both sides the same tables, columns and types, or choose other tables with --table",
    )?;
    refuse_filtered_rows(destination, "destination")?;
    if allow_triggers {
        return Ok(());
    }
    refuse_triggers(destination)
}

/// A role under row-level security sees only some rows. `pg_dump` refuses too.
fn refuse_filtered_rows(tables: &[TableShape], side: &str) -> Result<(), Diagnostic> {
    let filtered: Vec<String> = tables
        .iter()
        .filter(|table| table.row_security)
        .map(|table| table.key.display())
        .collect();
    refuse_any(
        &filtered,
        &format!(
            "nothing was copied, because row-level security on the {side} applies to this role, so rows could be missing"
        ),
        "connect as the table owner or as a role with BYPASSRLS, or choose other tables with --table",
    )
}

/// A trigger can change or drop the copied rows, or write to other tables.
fn refuse_triggers(destination: &[TableShape]) -> Result<(), Diagnostic> {
    refuse_any(
        &triggers_of(destination),
        "nothing was copied, because triggers on the destination would run and could change the rows",
        "disable the triggers on the destination, or pass --allow-triggers to let them run",
    )
}

/// The triggers a sync into these tables fires, each with its table.
#[must_use]
pub fn triggers_of(destination: &[TableShape]) -> Vec<String> {
    destination
        .iter()
        .flat_map(|table| {
            let key = table.key.display();
            table
                .triggers
                .iter()
                .map(move |trigger| format!("{trigger} on {key}"))
        })
        .collect()
}

fn column_differences(from: &TableShape, to: &TableShape) -> Vec<String> {
    let key = from.key.display();
    let mut problems = Vec::new();
    for column in &from.columns {
        let name = &column.name;
        let Some(other) = to.columns.iter().find(|other| other.name == *name) else {
            problems.push(format!("{key}.{name} exists only on the source"));
            continue;
        };
        match (&column.generated, &other.generated) {
            _ if column.type_identity != other.type_identity => {
                let (left, right) = (&column.data_type, &other.data_type);
                problems.push(if left == right {
                    format!("{key}.{name} is {left} on both sides, but these are different types")
                } else {
                    format!("{key}.{name} is {left} on the source and {right} on the destination")
                });
            }
            (Some(_), None) => {
                problems.push(format!("{key}.{name} is generated only on the source"));
            }
            (None, Some(_)) => {
                problems.push(format!("{key}.{name} is generated only on the destination"));
            }
            (Some(left), Some(right)) if left != right => {
                problems.push(format!(
                    "{key}.{name} is generated from different expressions"
                ));
            }
            _ => {}
        }
    }
    problems.extend(
        to.columns
            .iter()
            .filter(|other| !from.columns.iter().any(|column| column.name == other.name))
            .map(|other| format!("{key}.{} exists only on the destination", other.name)),
    );
    problems
}

/// Why a selection was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionError {
    /// The name does not parse, or contradicts the schema.
    Unusable(String),
    /// The schema holds no table that could be selected.
    EmptySchema(String),
    /// No table has this name.
    NoMatch {
        /// The schema that was asked for, if any.
        schema: Option<String>,
        /// The table name.
        table: String,
    },
    /// A name without a schema fits several tables.
    Ambiguous(Vec<TableKey>),
}

/// Picks exactly the named tables, in the order of `tables`. A name stands for
/// one table, so nothing is selected that was not asked for.
///
/// # Errors
///
/// Returns why the first unusable name was refused.
pub fn select_tables(
    tables: &[TableKey],
    schema: Option<&str>,
    names: &[String],
) -> Result<Vec<TableKey>, SelectionError> {
    let in_schema: Vec<&TableKey> = tables
        .iter()
        .filter(|key| schema.is_none_or(|schema| key.schema == schema))
        .collect();
    if let Some(schema) = schema
        && in_schema.is_empty()
    {
        return Err(SelectionError::EmptySchema(schema.to_owned()));
    }
    if names.is_empty() {
        return Ok(in_schema.into_iter().cloned().collect());
    }
    let mut chosen = std::collections::HashSet::new();
    for raw in names {
        let (named_schema, table) = parse_object_name(raw)
            .map_err(|error| SelectionError::Unusable(format!("{raw}: {error}")))?;
        if let (Some(named), Some(schema)) = (named_schema.as_deref(), schema)
            && named != schema
        {
            return Err(SelectionError::Unusable(format!(
                "{raw}: it is not in the schema {schema}"
            )));
        }
        let matches: Vec<&&TableKey> = in_schema
            .iter()
            .filter(|key| {
                key.table == table
                    && named_schema
                        .as_ref()
                        .is_none_or(|named| key.schema == *named)
            })
            .collect();
        match matches.as_slice() {
            [only] => {
                chosen.insert((**only).clone());
            }
            [] => {
                return Err(SelectionError::NoMatch {
                    schema: named_schema.or_else(|| schema.map(str::to_owned)),
                    table,
                });
            }
            several => {
                return Err(SelectionError::Ambiguous(
                    several.iter().map(|key| (**key).clone()).collect(),
                ));
            }
        }
    }
    Ok(tables
        .iter()
        .filter(|key| chosen.contains(*key))
        .cloned()
        .collect())
}
