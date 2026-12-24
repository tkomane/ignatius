//! Pure DDL script synthesis and bundle formatting (`027-deep-catalog-and-ddl-generator`).
//!
//! This module implements the pure domain types for `M6: Full pgAdmin Replacement Parity`
//! Feature `027-deep-catalog-and-ddl-generator`. It depends on no network, terminal, or
//! filesystem I/O: [`DdlBundle`] and [`DdlObject`] represent structured `CREATE`,
//! `ALTER`, `DROP`, and `COMMENT` statements extracted from `pg_catalog` and render them
//! into deterministic, executable PostgreSQL scripts.

use crate::query::identifiers::quote_literal;
use crate::query::value::sanitize_for_display;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::postgres::metadata::{ObjectKind, quote_identifier};

/// Maximum number of objects emitted in a single schema-wide DDL bundle before truncation.
pub const MAX_DDL_OBJECTS: usize = 500;

/// What a schema script never holds. Its header says so, because a reader could
/// take a script that runs for a complete copy.
pub const NEVER_WRITTEN: &str = "data, current values of sequences, owners, privileges, \
     security labels, publications, event triggers and names of NOT NULL constraints";

/// Kind of catalog object represented in a [`DdlObject`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DdlCategory {
    /// Installed PostgreSQL `EXTENSION`.
    Extension,
    /// Custom `ENUM`, `DOMAIN`, or composite `TYPE`.
    Type,
    /// `SEQUENCE` object.
    Sequence,
    /// Regular, partitioned, or foreign `TABLE`.
    Table,
    /// Standard `VIEW` or `MATERIALIZED VIEW`.
    View,
    /// `FUNCTION` or `PROCEDURE`.
    Routine,
    /// Standalone `INDEX`.
    Index,
}

impl DdlCategory {
    /// Human-readable section heading for multi-object DDL scripts.
    #[must_use]
    pub const fn heading(self) -> &'static str {
        match self {
            Self::Type => "Types and Domains",
            Self::Sequence => "Sequences",
            Self::Table => "Tables and Constraints",
            Self::View => "Views and Materialized Views",
            Self::Routine => "Functions and Procedures",
            Self::Index => "Indexes",
            Self::Extension => "Extensions",
        }
    }
}

/// When a statement that needs other objects can run, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DdlStage {
    /// `CREATE INDEX`. A foreign key may rely on one.
    Index,
    /// `CREATE STATISTICS`.
    Statistics,
    /// `ALTER SEQUENCE ... OWNED BY`.
    Ownership,
    /// `ADD CONSTRAINT ... FOREIGN KEY`.
    ForeignKey,
    /// `CREATE RULE`.
    Rule,
    /// `CREATE TRIGGER`.
    Trigger,
    /// `ENABLE ROW LEVEL SECURITY` and `CREATE POLICY`.
    RowSecurity,
    /// `COMMENT ON`.
    Comment,
}

impl DdlStage {
    const ALL: [(Self, &'static str, &'static str); 8] = [
        (Self::Index, "index", "Indexes"),
        (Self::Statistics, "statistics", "Statistics"),
        (Self::Ownership, "ownership", "Sequence Owners"),
        (Self::ForeignKey, "foreign key", "Foreign Keys"),
        (Self::Rule, "rule", "Rules"),
        (Self::Trigger, "trigger", "Triggers"),
        (Self::RowSecurity, "row security", "Row-Level Security"),
        (Self::Comment, "comment", "Comments"),
    ];

    /// The stage that the catalogue query calls `label`.
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, name, _)| *name == label)
            .map(|(stage, _, _)| *stage)
    }
}

/// Deterministic DDL representation for one PostgreSQL catalog object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DdlObject {
    /// Topological category used when ordering a schema-wide DDL script.
    pub category: DdlCategory,
    /// Underlying catalog object kind when mapped to [`ObjectKind`].
    pub kind: ObjectKind,
    /// Schema name (`public`, `reporting`, etc.).
    pub schema: String,
    /// Object name.
    pub name: String,
    /// Optional `DROP ... IF EXISTS ... CASCADE;` statement.
    pub drop_statement: String,
    /// Primary `CREATE ...;` statement.
    pub create_statement: String,
    /// Statements that follow it at once.
    pub dependent_statements: Vec<String>,
    /// Statements that a schema script holds back until every object exists.
    pub late_statements: Vec<(DdlStage, String)>,
    /// Catalogue and OID, which tell objects of one script apart.
    pub id: (u32, u32),
    /// Objects that must exist before this one.
    pub needs: BTreeSet<(u32, u32)>,
}

impl DdlObject {
    /// Fully qualified `"schema"."name"` identifier.
    #[must_use]
    pub fn qualified_name(&self) -> String {
        format!(
            "{}.{}",
            quote_identifier(&self.schema),
            quote_identifier(&self.name)
        )
    }

    /// Renders this single object's complete SQL script.
    #[must_use]
    pub fn render_sql(&self, include_drop: bool) -> String {
        let mut out = String::new();
        if include_drop && !self.drop_statement.trim().is_empty() {
            push_statement(&mut out, &self.drop_statement);
            out.push('\n');
        }
        self.push_create(&mut out);
        let mut late: Vec<&(DdlStage, String)> = self.late_statements.iter().collect();
        late.sort_by_key(|(stage, _)| *stage);
        if !late.is_empty() {
            out.push('\n');
        }
        for (_, statement) in late {
            push_statement(&mut out, statement);
        }
        out
    }

    fn push_create(&self, out: &mut String) {
        push_statement(out, &self.create_statement);
        if self
            .dependent_statements
            .iter()
            .any(|statement| !statement.trim().is_empty())
        {
            out.push('\n');
        }
        for statement in &self.dependent_statements {
            push_statement(out, statement);
        }
    }
}

/// Adds one statement with its semicolon and line end. Nothing for no text.
fn push_statement(out: &mut String, statement: &str) {
    let statement = statement.trim_end();
    if statement.is_empty() {
        return;
    }
    out.push_str(statement);
    if !statement.ends_with(';') {
        out.push(';');
    }
    out.push('\n');
}

/// Collection of [`DdlObject`] definitions for a single object or an entire schema.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DdlBundle {
    /// Schema inspected (`public`, etc.).
    pub schema: String,
    /// Specific object filter if requested (`Some("orders")`).
    pub target_object: Option<String>,
    /// Objects in deterministic dependency order.
    pub objects: Vec<DdlObject>,
    /// Set if the schema contained more than [`MAX_DDL_OBJECTS`] objects.
    pub truncated_from: Option<usize>,
    /// What the catalogue holds for these objects and the script does not.
    pub not_written: Vec<String>,
    /// Objects that the script refers to and does not create.
    pub needs_outside: Vec<String>,
}

impl DdlBundle {
    /// Puts every object after those it needs, otherwise by category and name,
    /// and bounds the bundle at [`MAX_DDL_OBJECTS`].
    #[must_use]
    pub fn bounded(mut self) -> Self {
        self.objects.sort_by(|a, b| {
            (a.category, &a.schema, &a.name).cmp(&(b.category, &b.schema, &b.name))
        });
        let place: BTreeMap<(u32, u32), usize> = self
            .objects
            .iter()
            .enumerate()
            .map(|(index, object)| (object.id, index))
            .collect();
        let mut order = Vec::with_capacity(self.objects.len());
        let mut seen = vec![false; self.objects.len()];
        for index in 0..self.objects.len() {
            place_after_needs(index, &self.objects, &place, &mut seen, &mut order);
        }
        let mut objects: Vec<Option<DdlObject>> = self.objects.into_iter().map(Some).collect();
        self.objects = order
            .into_iter()
            .filter_map(|index| objects[index].take())
            .collect();
        let total = self.objects.len();
        if total > MAX_DDL_OBJECTS {
            self.objects.truncate(MAX_DDL_OBJECTS);
            self.truncated_from = Some(total);
        }
        self
    }

    /// What a reader has to know before trusting the script, one fact a line.
    /// Names are escaped, so that a line break in one cannot end a comment.
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if let Some(total) = self.truncated_from {
            notes.push(format!(
                "Truncated to {MAX_DDL_OBJECTS} of {total} objects."
            ));
        }
        for item in &self.not_written {
            notes.push(format!("Not written: {}.", sanitize_for_display(item)));
        }
        for item in &self.needs_outside {
            notes.push(format!(
                "Needed and not created here: {}.",
                sanitize_for_display(item)
            ));
        }
        notes
    }

    /// Renders the complete SQL DDL script for all objects in the bundle.
    #[must_use]
    pub fn render_sql(&self, include_drop: bool) -> String {
        let mut out = String::new();
        if self.objects.is_empty() {
            let _ = writeln!(
                out,
                "-- No matching objects found in schema {}.",
                sanitize_for_display(&quote_identifier(&self.schema))
            );
        }
        let single = self.objects.len() == 1 && self.target_object.is_some();
        if !single && !self.objects.is_empty() {
            let _ = writeln!(
                out,
                "-- Ignatius DDL Script for schema {} ({} object{})",
                sanitize_for_display(&quote_identifier(&self.schema)),
                self.objects.len(),
                if self.objects.len() == 1 { "" } else { "s" }
            );
            let _ = writeln!(
                out,
                "-- Not a complete copy: it never holds {NEVER_WRITTEN}.\n\
                 -- For a complete copy use `ignatius backup`."
            );
        }
        for note in self.notes() {
            let _ = writeln!(out, "-- {note}");
        }
        if single {
            out.push_str(&self.objects[0].render_sql(include_drop));
            return out;
        }
        if self.objects.is_empty() {
            return out;
        }
        out.push('\n');

        let _ = writeln!(
            out,
            "CREATE SCHEMA IF NOT EXISTS {};\n",
            quote_identifier(&self.schema)
        );
        if include_drop {
            out.push_str("-- Drop existing objects in reverse dependency order\n");
            for obj in self.objects.iter().rev() {
                push_statement(&mut out, &obj.drop_statement);
            }
            out.push('\n');
        }
        if self
            .objects
            .iter()
            .any(|object| object.category == DdlCategory::Routine)
        {
            out.push_str(
                "-- A function body may use an object that comes later.\n\
                 SET check_function_bodies = false;\n\n",
            );
        }

        let mut current_category: Option<DdlCategory> = None;
        for (idx, obj) in self.objects.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            if current_category != Some(obj.category) {
                let _ = writeln!(out, "-- == {} ==", obj.category.heading());
                current_category = Some(obj.category);
            }
            obj.push_create(&mut out);
        }
        for (stage, _, heading) in DdlStage::ALL {
            let mut statements = self
                .objects
                .iter()
                .flat_map(|object| &object.late_statements)
                .filter(|(at, _)| *at == stage)
                .peekable();
            if statements.peek().is_some() {
                let _ = writeln!(out, "\n-- == {heading} ==");
            }
            for (_, statement) in statements {
                push_statement(&mut out, statement);
            }
        }
        out
    }
}

/// Appends an object after everything it needs. A cycle keeps the given order.
fn place_after_needs(
    index: usize,
    objects: &[DdlObject],
    place: &BTreeMap<(u32, u32), usize>,
    seen: &mut [bool],
    order: &mut Vec<usize>,
) {
    if std::mem::replace(&mut seen[index], true) {
        return;
    }
    let mut needed: Vec<usize> = objects[index]
        .needs
        .iter()
        .filter_map(|id| place.get(id).copied())
        .collect();
    needed.sort_unstable();
    for need in needed {
        place_after_needs(need, objects, place, seen, order);
    }
    order.push(index);
}

/// Synthesizes a canonical `DROP ... IF EXISTS ... CASCADE;` statement for an [`ObjectKind`].
#[must_use]
pub fn canonical_drop_statement(
    kind: ObjectKind,
    schema: &str,
    name: &str,
    identity_args: Option<&str>,
) -> String {
    let qualified = format!("{}.{}", quote_identifier(schema), quote_identifier(name));
    match kind {
        ObjectKind::Table | ObjectKind::PartitionedTable => {
            format!("DROP TABLE IF EXISTS {qualified} CASCADE;")
        }
        ObjectKind::View => format!("DROP VIEW IF EXISTS {qualified} CASCADE;"),
        ObjectKind::MaterializedView => {
            format!("DROP MATERIALIZED VIEW IF EXISTS {qualified} CASCADE;")
        }
        ObjectKind::Sequence => format!("DROP SEQUENCE IF EXISTS {qualified} CASCADE;"),
        ObjectKind::ForeignTable => format!("DROP FOREIGN TABLE IF EXISTS {qualified} CASCADE;"),
        ObjectKind::Function => {
            if let Some(args) = identity_args {
                format!("DROP FUNCTION IF EXISTS {qualified}({args}) CASCADE;")
            } else {
                format!("DROP FUNCTION IF EXISTS {qualified} CASCADE;")
            }
        }
        ObjectKind::Index => format!("DROP INDEX IF EXISTS {qualified} CASCADE;"),
        ObjectKind::Extension => {
            format!(
                "DROP EXTENSION IF EXISTS {} CASCADE;",
                quote_identifier(name)
            )
        }
        ObjectKind::Column => format!(
            "-- Column {} cannot be dropped standalone;",
            sanitize_for_display(&qualified)
        ),
    }
}

/// Specification of `pg_sequence` attributes for [`format_sequence_ddl`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceDdlSpec<'a> {
    /// Schema name.
    pub schema: &'a str,
    /// Sequence name.
    pub name: &'a str,
    /// Sequence integer data type (`smallint`, `integer`, `bigint`).
    pub data_type: &'a str,
    /// Initial value (`START WITH`).
    pub start_value: i64,
    /// Step size (`INCREMENT BY`).
    pub increment_by: i64,
    /// Minimum value (`MINVALUE`).
    pub min_value: i64,
    /// Maximum value (`MAXVALUE`).
    pub max_value: i64,
    /// Preallocated cache count (`CACHE`).
    pub cache_size: i64,
    /// Whether the sequence wraps around (`CYCLE` vs `NO CYCLE`).
    pub is_cycled: bool,
}

/// Synthesizes a `CREATE SEQUENCE` statement from `pg_sequence` attributes.
#[must_use]
pub fn format_sequence_ddl(spec: SequenceDdlSpec<'_>) -> String {
    let cycle_clause = if spec.is_cycled { "CYCLE" } else { "NO CYCLE" };
    format!(
        "CREATE SEQUENCE {}.{}\n    AS {}\n    START WITH {}\n    INCREMENT BY {}\n    MINVALUE {}\n    MAXVALUE {}\n    CACHE {}\n    {cycle_clause};",
        quote_identifier(spec.schema),
        quote_identifier(spec.name),
        spec.data_type,
        spec.start_value,
        spec.increment_by,
        spec.min_value,
        spec.max_value,
        spec.cache_size,
    )
}

/// Synthesizes a `CREATE TYPE ... AS ENUM (...)` statement from enum labels.
#[must_use]
pub fn format_enum_ddl(schema: &str, name: &str, labels: &[String]) -> String {
    let quoted_labels: Vec<String> = labels.iter().map(|label| quote_literal(label)).collect();
    format!(
        "CREATE TYPE {}.{} AS ENUM ({});",
        quote_identifier(schema),
        quote_identifier(name),
        quoted_labels.join(", ")
    )
}

#[cfg(test)]
mod tests;
