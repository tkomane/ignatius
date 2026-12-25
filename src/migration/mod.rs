//! Pure schema diffing, visual table designer, and transactional migration generator.
//!
//! This module implements the domain logic for Feature
//! `030-visual-schema-designer-and-migrations` (`M6: Full pgAdmin Replacement Parity`).
//! It contains no filesystem, terminal, or network dependencies:
//! [`SchemaSnapshot`] structures represent tables, columns, constraints, indexes and
//! sequences extracted from `pg_catalog`, while [`SchemaDiff`] computes deterministic
//! differences and synthesizes reviewable, transactional PostgreSQL migration scripts
//! (`BEGIN; ... COMMIT;`), visual tree representations (`+`, `~`, `-`), and JSON reports.
//!
//! The script changes the *source* schema into the shape of the *target* schema.

use crate::query::value::{ReportText, sanitize_for_display};
use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::postgres::metadata::quote_identifier;

#[cfg(test)]
mod tests;

/// What a comparison covers, for the sentence that reports no differences.
pub const COMPARED: &str = "tables, columns, constraints, indexes and sequences";

/// What a comparison never covers. Every output names it, so that no output can
/// be read as "the schemas are the same" about something nobody looked at.
pub const NOT_COMPARED: [&str; 18] = [
    "column order",
    "names, validation and inheritance of NOT NULL constraints",
    "names of sequences behind identity columns",
    "views",
    "functions and procedures",
    "triggers",
    "rules",
    "types, domains, collations, operators and text search objects",
    "row-level security",
    "partitions and inherited tables",
    "foreign tables",
    "objects of extensions",
    "comments",
    "owners and privileges",
    "storage settings, UNLOGGED and CLUSTER",
    "replica identity",
    "statistics objects",
    "current values of sequences",
];

/// The attributes of a sequence, whether it stands alone or behind an identity column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceOptions {
    /// Integer type.
    pub data_type: String,
    /// `START WITH`.
    pub start: i64,
    /// `INCREMENT BY`.
    pub increment: i64,
    /// `MINVALUE`.
    pub min: i64,
    /// `MAXVALUE`.
    pub max: i64,
    /// `CACHE`.
    pub cache: i64,
    /// Whether it wraps around.
    pub cycle: bool,
}

impl SequenceOptions {
    /// Each option as the clause that sets it, without the type.
    fn clauses(&self) -> [String; 6] {
        [
            format!("INCREMENT BY {}", self.increment),
            format!("MINVALUE {}", self.min),
            format!("MAXVALUE {}", self.max),
            format!("START WITH {}", self.start),
            format!("CACHE {}", self.cache),
            if self.cycle { "CYCLE" } else { "NO CYCLE" }.to_owned(),
        ]
    }
}

/// A sequence that is not the inner part of an identity column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceDef {
    /// Sequence name.
    pub name: String,
    /// Its attributes.
    pub options: SequenceOptions,
    /// The table and column that own it.
    pub owned_by: Option<(String, String)>,
}

/// `GENERATED ... AS IDENTITY`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityDef {
    /// `ALWAYS` rather than `BY DEFAULT`.
    pub always: bool,
    /// The sequence behind the column.
    pub options: SequenceOptions,
}

impl IdentityDef {
    const fn kind(&self) -> &'static str {
        if self.always { "ALWAYS" } else { "BY DEFAULT" }
    }

    fn clause(&self) -> String {
        format!(
            "GENERATED {} AS IDENTITY ({})",
            self.kind(),
            self.options.clauses().join(" ")
        )
    }
}

/// `GENERATED ALWAYS AS (expression)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedDef {
    /// The expression.
    pub expression: String,
    /// `STORED` rather than `VIRTUAL`.
    pub stored: bool,
}

impl GeneratedDef {
    fn clause(&self) -> String {
        format!(
            "GENERATED ALWAYS AS ({}) {}",
            self.expression,
            if self.stored { "STORED" } else { "VIRTUAL" }
        )
    }
}

/// Column specification within a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDef {
    /// Column identifier.
    pub name: String,
    /// SQL data type with a collation other than the type's own, for example
    /// `integer` or `text COLLATE "C"`.
    pub data_type: String,
    /// Whether `NULL` values are permitted.
    pub is_nullable: bool,
    /// Default expression if configured, e.g. `now()` or `'active'::text`.
    pub default_expr: Option<String>,
    /// Identity, when the column is one.
    pub identity: Option<IdentityDef>,
    /// Generation expression, when the column is generated.
    pub generated: Option<GeneratedDef>,
    /// Whether this column participates in the primary key. The constraint list
    /// holds the key itself.
    pub is_pk: bool,
}

impl ColumnDef {
    /// The type and every column clause, as they follow the name in
    /// `CREATE TABLE` and `ADD COLUMN`.
    #[must_use]
    pub fn clause(&self) -> String {
        let mut clause = self.data_type.clone();
        if !self.is_nullable {
            clause.push_str(" NOT NULL");
        }
        if let Some(default) = &self.default_expr {
            let _ = write!(clause, " DEFAULT {default}");
        }
        if let Some(identity) = &self.identity {
            let _ = write!(clause, " {}", identity.clause());
        }
        if let Some(generated) = &self.generated {
            let _ = write!(clause, " {}", generated.clause());
        }
        clause
    }
}

/// Category of PostgreSQL constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintKind {
    /// `PRIMARY KEY` constraint.
    PrimaryKey,
    /// `FOREIGN KEY` constraint.
    ForeignKey,
    /// `UNIQUE` constraint.
    Unique,
    /// `CHECK` constraint.
    Check,
    /// Other / unrecognized constraint type.
    Other,
}

impl ConstraintKind {
    /// Human-readable label for diff reporting.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PrimaryKey => "PRIMARY KEY",
            Self::ForeignKey => "FOREIGN KEY",
            Self::Unique => "UNIQUE",
            Self::Check => "CHECK",
            Self::Other => "CONSTRAINT",
        }
    }
}

/// Table constraint definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstraintDef {
    /// Constraint name (e.g. `fk_orders_customer_id`).
    pub name: String,
    /// Constraint kind.
    pub kind: ConstraintKind,
    /// Exact constraint definition SQL (e.g. `FOREIGN KEY (customer_id) REFERENCES customers(id)`).
    pub definition: String,
    /// The columns of its own table that it uses.
    pub columns: Vec<String>,
    /// For a foreign key to the same schema, the unique index it relies on. An
    /// index that backs a constraint has the name of that constraint.
    pub relies_on: Option<String>,
}

/// Table index definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexDef {
    /// Index name (e.g. `idx_orders_customer`).
    pub name: String,
    /// Full `CREATE INDEX` definition SQL statement.
    pub definition: String,
    /// The columns it uses, in its key, expressions or predicate.
    pub columns: Vec<String>,
    /// Whether the index is usable. A failed `CREATE INDEX CONCURRENTLY` leaves
    /// one that is not.
    pub is_valid: bool,
}

/// Complete structural definition of a database table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableDef {
    /// Schema name (`public`, `reporting`, etc.).
    pub schema: String,
    /// Table name.
    pub name: String,
    /// Column definitions in ordinal order.
    pub columns: Vec<ColumnDef>,
    /// Constraint definitions sorted by name.
    pub constraints: Vec<ConstraintDef>,
    /// Secondary index definitions sorted by name.
    pub indexes: Vec<IndexDef>,
    /// Partition key, for example `RANGE (day)`, of a partitioned table.
    pub partition_key: Option<String>,
    /// Every table below a partitioned one, in any schema, as SQL names it.
    pub partitions: Vec<String>,
}

/// Snapshot of all tables, columns, constraints, indexes and sequences in a schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaSnapshot {
    /// Schema name.
    pub schema: String,
    /// Tables contained within the schema.
    pub tables: Vec<TableDef>,
    /// Sequences, without those behind identity columns.
    pub sequences: Vec<SequenceDef>,
    /// Tables that are not compared: partitions, inherited, typed and foreign
    /// tables, and those of an extension.
    pub left_out: Vec<String>,
    /// Types, routines and views, described by kind and name. They are not
    /// compared; a script may need one that the other side does not have.
    pub others: BTreeSet<String>,
}

impl SchemaSnapshot {
    /// Creates an empty schema snapshot for the given schema name.
    #[must_use]
    pub fn empty(schema: &str) -> Self {
        Self {
            schema: schema.to_owned(),
            tables: Vec::new(),
            sequences: Vec::new(),
            left_out: Vec::new(),
            others: BTreeSet::new(),
        }
    }

    /// Finds a table by its exact name.
    #[must_use]
    pub fn find_table(&self, name: &str) -> Option<&TableDef> {
        self.tables.iter().find(|t| t.name == name)
    }
}

/// Differences detected in a single column between two versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDiff {
    /// The column in the source.
    pub old: ColumnDef,
    /// The column in the target.
    pub new: ColumnDef,
}

impl ColumnDiff {
    /// Whether the data type changed.
    #[must_use]
    pub fn type_changed(&self) -> bool {
        self.old.data_type != self.new.data_type
    }

    /// Whether nullability changed.
    #[must_use]
    pub fn nullability_changed(&self) -> bool {
        self.old.is_nullable != self.new.is_nullable
    }

    /// Whether the default expression changed.
    #[must_use]
    pub fn default_changed(&self) -> bool {
        self.old.default_expr != self.new.default_expr
    }

    /// Whether PostgreSQL can only make the change by dropping the column and
    /// adding it again: it can turn a stored generated column into a plain one,
    /// and nothing else about how a column is generated.
    #[must_use]
    pub fn needs_replacement(&self) -> bool {
        self.old.generated != self.new.generated
            && !(self.new.generated.is_none()
                && self.old.generated.as_ref().is_some_and(|g| g.stored))
    }

    fn differs(&self) -> bool {
        self.type_changed()
            || self.nullability_changed()
            || self.default_changed()
            || self.old.identity != self.new.identity
            || self.old.generated != self.new.generated
    }

    fn describe(&self) -> String {
        let null = |nullable: bool| if nullable { "NULL" } else { "NOT NULL" };
        let mut changes = Vec::new();
        if self.type_changed() {
            changes.push(format!(
                "type: {} -> {}",
                self.old.data_type, self.new.data_type
            ));
        }
        if self.nullability_changed() {
            changes.push(format!(
                "null: {} -> {}",
                null(self.old.is_nullable),
                null(self.new.is_nullable)
            ));
        }
        let mut other = |what: &str, old: Option<String>, new: Option<String>| {
            if old != new {
                let none = || "none".to_owned();
                changes.push(format!(
                    "{what}: {} -> {}",
                    old.unwrap_or_else(none),
                    new.unwrap_or_else(none)
                ));
            }
        };
        other(
            "default",
            self.old.default_expr.clone(),
            self.new.default_expr.clone(),
        );
        let identity = |column: &ColumnDef| column.identity.as_ref().map(IdentityDef::clause);
        other("identity", identity(&self.old), identity(&self.new));
        let generated = |column: &ColumnDef| column.generated.as_ref().map(GeneratedDef::clause);
        other("generated", generated(&self.old), generated(&self.new));
        changes.join(", ")
    }
}

/// Structural differences detected within a single table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableDiff {
    /// Table name.
    pub table_name: String,
    /// New columns added in target.
    pub added_columns: Vec<ColumnDef>,
    /// Columns dropped from source.
    pub dropped_columns: Vec<String>,
    /// Existing columns that differ.
    pub modified_columns: Vec<ColumnDiff>,
    /// Constraints to add. One that changed is also in `dropped_constraints`.
    pub added_constraints: Vec<ConstraintDef>,
    /// Constraints to drop from the source.
    pub dropped_constraints: Vec<ConstraintDef>,
    /// Indexes to create. One that changed is also in `dropped_indexes`.
    pub added_indexes: Vec<IndexDef>,
    /// Indexes to drop from the source.
    pub dropped_indexes: Vec<IndexDef>,
    /// Source and target partition key, when they differ. PostgreSQL cannot
    /// change it, so the script says so instead.
    pub partition_key: Option<(Option<String>, Option<String>)>,
}

impl TableDiff {
    /// Whether this table has any differences.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.change_count() == 0
    }

    /// Count of total individual changes in this table.
    #[must_use]
    pub fn change_count(&self) -> usize {
        let names = |added: Vec<&String>, dropped: Vec<&String>| {
            added
                .into_iter()
                .chain(dropped)
                .collect::<BTreeSet<_>>()
                .len()
        };
        self.added_columns.len()
            + self.dropped_columns.len()
            + self.modified_columns.len()
            + names(
                self.added_constraints.iter().map(|c| &c.name).collect(),
                self.dropped_constraints.iter().map(|c| &c.name).collect(),
            )
            + names(
                self.added_indexes.iter().map(|i| &i.name).collect(),
                self.dropped_indexes.iter().map(|i| &i.name).collect(),
            )
            + usize::from(self.partition_key.is_some())
    }
}

/// Things that are the same on both sides and that the script must still drop
/// and make again, because something they rely on changes. Each has its table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rebuilt {
    /// Generated columns that use a column whose type changes.
    pub columns: Vec<(String, ColumnDef)>,
    /// Constraints on a replaced column, and foreign keys on a column whose type
    /// changes or to a replaced key.
    pub constraints: Vec<(String, ConstraintDef)>,
    /// Indexes on a replaced column.
    pub indexes: Vec<(String, IndexDef)>,
}

/// Complete structural differences between two schemas or schema versions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchemaDiff {
    /// Source / base schema name. The script changes this one.
    pub source_schema: String,
    /// Target / desired schema name.
    pub target_schema: String,
    /// Entire tables added in target.
    pub added_tables: Vec<TableDef>,
    /// Tables dropped from source.
    pub dropped_tables: Vec<String>,
    /// Partitions of the dropped tables. PostgreSQL drops them too, in any
    /// schema and with their rows, without `CASCADE`.
    pub dropped_partitions: Vec<String>,
    /// Tables present in both with internal column, constraint, or index differences.
    pub modified_tables: Vec<TableDiff>,
    /// Sequences only the target has.
    pub added_sequences: Vec<SequenceDef>,
    /// Sequences only the source has.
    pub dropped_sequences: Vec<String>,
    /// Source and target of each sequence that differs.
    pub modified_sequences: Vec<(SequenceDef, SequenceDef)>,
    /// What else the script has to drop and make again.
    pub rebuilt: Rebuilt,
    /// Tables on either side that were not compared.
    pub left_out: Vec<String>,
    /// Types, routines and views that only the target has. The script does not
    /// create them and may need them.
    pub missing: Vec<String>,
}

impl SchemaDiff {
    /// Whether nothing that is compared differs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total_changes() == 0
    }

    /// Total number of changes.
    #[must_use]
    pub fn total_changes(&self) -> usize {
        self.added_tables.len()
            + self.dropped_tables.len()
            + self.added_sequences.len()
            + self.dropped_sequences.len()
            + self.modified_sequences.len()
            + self
                .modified_tables
                .iter()
                .map(TableDiff::change_count)
                .sum::<usize>()
    }

    /// What was not compared, one sentence a line.
    #[must_use]
    pub fn limits(&self) -> Vec<String> {
        let mut limits = vec![format!("Not compared: {}.", NOT_COMPARED.join(", "))];
        if !self.left_out.is_empty() {
            limits.push(format!(
                "Tables left out for that reason: {}.",
                self.left_out.join(", ")
            ));
        }
        if !self.dropped_partitions.is_empty() {
            limits.push(format!(
                "Partitions that are dropped with their table, rows included: {}.",
                self.dropped_partitions.join(", ")
            ));
        }
        if !self.missing.is_empty() {
            limits.push(format!(
                "Only in {}, and not created by the script: {}.",
                self.target_schema,
                self.missing.join(", ")
            ));
        }
        limits
    }
}

/// Options controlling migration script generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationOptions {
    /// Wrap generated migration statements in `BEGIN; ... COMMIT;`.
    pub use_transaction: bool,
    /// Include descriptive commentary on operations.
    pub include_comments: bool,
}

impl Default for MigrationOptions {
    fn default() -> Self {
        Self {
            use_transaction: true,
            include_comments: true,
        }
    }
}

/// Computes the structural difference from `source` to `target`.
#[must_use]
pub fn compute_schema_diff(source: &SchemaSnapshot, target: &SchemaSnapshot) -> SchemaDiff {
    let mut diff = SchemaDiff {
        source_schema: source.schema.clone(),
        target_schema: target.schema.clone(),
        ..SchemaDiff::default()
    };
    // A name that one side leaves out is in no list: `DROP TABLE` for a table
    // that is a partition on the other side would lose it.
    let left_out = |name: &String| source.left_out.contains(name) || target.left_out.contains(name);

    for wanted in target.tables.iter().filter(|t| !left_out(&t.name)) {
        match source.find_table(&wanted.name) {
            None => diff.added_tables.push(wanted.clone()),
            Some(present) => {
                let table = compute_table_diff(present, wanted);
                if !table.is_empty() {
                    diff.modified_tables.push(table);
                }
            }
        }
    }
    for present in source.tables.iter().filter(|t| !left_out(&t.name)) {
        if target.find_table(&present.name).is_none() {
            diff.dropped_tables.push(present.name.clone());
            diff.dropped_partitions
                .extend(present.partitions.iter().cloned());
        }
    }

    for wanted in &target.sequences {
        match source.sequences.iter().find(|s| s.name == wanted.name) {
            None => diff.added_sequences.push(wanted.clone()),
            Some(present) if present != wanted => {
                diff.modified_sequences
                    .push((present.clone(), wanted.clone()));
            }
            Some(_) => {}
        }
    }
    for present in &source.sequences {
        if !target.sequences.iter().any(|s| s.name == present.name) {
            diff.dropped_sequences.push(present.name.clone());
        }
    }

    diff.added_tables.sort_by(|a, b| a.name.cmp(&b.name));
    diff.dropped_tables.sort();
    diff.dropped_partitions.sort();
    diff.modified_tables
        .sort_by(|a, b| a.table_name.cmp(&b.table_name));
    diff.rebuilt = compute_rebuilt(source, target, &diff.modified_tables);
    let left_out: BTreeSet<&String> = source.left_out.iter().chain(&target.left_out).collect();
    diff.left_out = left_out.into_iter().cloned().collect();
    diff.missing = target.others.difference(&source.others).cloned().collect();
    diff
}

/// Splits two lists of named things into those to add and those to drop. One
/// that has the same name and is not `same` is in both.
fn compare_named<T: Clone>(
    source: &[T],
    target: &[T],
    name: impl Fn(&T) -> &String,
    same: impl Fn(&T, &T) -> bool,
) -> (Vec<T>, Vec<T>) {
    let kept = |item: &T, others: &[T], same: &dyn Fn(&T, &T) -> bool| {
        others
            .iter()
            .any(|other| name(other) == name(item) && same(item, other))
    };
    let added = target
        .iter()
        .filter(|wanted| !kept(wanted, source, &|a, b| same(b, a)))
        .cloned()
        .collect();
    let dropped = source
        .iter()
        .filter(|present| !kept(present, target, &same))
        .cloned()
        .collect();
    (added, dropped)
}

/// Computes internal differences between two versions of the same table.
fn compute_table_diff(source: &TableDef, target: &TableDef) -> TableDiff {
    let mut diff = TableDiff {
        table_name: target.name.clone(),
        ..TableDiff::default()
    };
    for wanted in &target.columns {
        match source.columns.iter().find(|c| c.name == wanted.name) {
            None => diff.added_columns.push(wanted.clone()),
            Some(present) => {
                let column = ColumnDiff {
                    old: present.clone(),
                    new: wanted.clone(),
                };
                if column.differs() {
                    diff.modified_columns.push(column);
                }
            }
        }
    }
    // Generated columns first, as the script has to drop them.
    for generated in [true, false] {
        for present in &source.columns {
            if present.generated.is_some() == generated
                && !target.columns.iter().any(|c| c.name == present.name)
            {
                diff.dropped_columns.push(present.name.clone());
            }
        }
    }
    (diff.added_constraints, diff.dropped_constraints) = compare_named(
        &source.constraints,
        &target.constraints,
        |c| &c.name,
        |present, wanted| present.definition == wanted.definition,
    );
    // An unusable index in the target is no shape to copy, one in the source is
    // a difference.
    (diff.added_indexes, diff.dropped_indexes) = compare_named(
        &source.indexes,
        &target.indexes,
        |i| &i.name,
        |present, wanted| {
            present.definition == wanted.definition && (present.is_valid || !wanted.is_valid)
        },
    );
    if source.partition_key != target.partition_key {
        diff.partition_key = Some((source.partition_key.clone(), target.partition_key.clone()));
    }
    diff
}

fn compute_rebuilt(
    source: &SchemaSnapshot,
    target: &SchemaSnapshot,
    modified: &[TableDiff],
) -> Rebuilt {
    let mut rebuilt = Rebuilt::default();
    // The unique indexes that go away, by name: one namespace per schema.
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    let unchanged = TableDiff::default();
    let pairs: Vec<(&TableDef, &TableDef, &TableDiff)> = source
        .tables
        .iter()
        .filter_map(|present| {
            let wanted = target.find_table(&present.name)?;
            let diff = modified
                .iter()
                .find(|diff| diff.table_name == present.name)
                .unwrap_or(&unchanged);
            Some((present, wanted, diff))
        })
        .collect();

    for (present, wanted, diff) in &pairs {
        let retyped: Vec<&str> = diff
            .modified_columns
            .iter()
            .filter(|column| column.type_changed() && !column.needs_replacement())
            .map(|column| column.new.name.as_str())
            .collect();
        let changed = |name: &str| diff.modified_columns.iter().any(|c| c.new.name == name);
        let mut replaced: Vec<&str> = diff
            .modified_columns
            .iter()
            .filter(|column| column.needs_replacement())
            .map(|column| column.new.name.as_str())
            .collect();
        for column in &wanted.columns {
            // The text decides, so a column may be made again without need.
            // Leaving one out would make the script fail.
            let uses_retyped = column.generated.as_ref().is_some_and(|generated| {
                retyped
                    .iter()
                    .any(|name| generated.expression.contains(name))
            });
            let is_new = !present.columns.iter().any(|c| c.name == column.name);
            if uses_retyped && !is_new && !changed(&column.name) {
                replaced.push(&column.name);
                rebuilt.columns.push((wanted.name.clone(), column.clone()));
            }
        }
        let on_replaced =
            |columns: &[String]| columns.iter().any(|c| replaced.contains(&c.as_str()));
        gone.extend(diff.dropped_constraints.iter().map(|c| c.name.as_str()));
        gone.extend(diff.dropped_indexes.iter().map(|i| i.name.as_str()));
        // Both ends of a foreign key can change their type, and one of them is first.
        let on_retyped = |constraint: &ConstraintDef| {
            constraint.kind == ConstraintKind::ForeignKey
                && constraint
                    .columns
                    .iter()
                    .any(|c| retyped.contains(&c.as_str()))
        };
        for constraint in &present.constraints {
            if (on_replaced(&constraint.columns) || on_retyped(constraint))
                && !diff.dropped_constraints.contains(constraint)
            {
                gone.insert(&constraint.name);
                rebuilt
                    .constraints
                    .push((present.name.clone(), constraint.clone()));
            }
        }
        for index in &present.indexes {
            if on_replaced(&index.columns) && !diff.dropped_indexes.contains(index) {
                gone.insert(&index.name);
                rebuilt.indexes.push((present.name.clone(), index.clone()));
            }
        }
    }
    for (present, _, diff) in &pairs {
        for constraint in &present.constraints {
            let entry = (present.name.clone(), constraint.clone());
            if constraint
                .relies_on
                .as_ref()
                .is_some_and(|index| gone.contains(index.as_str()))
                && !diff.dropped_constraints.contains(constraint)
                && !rebuilt.constraints.contains(&entry)
            {
                rebuilt.constraints.push(entry);
            }
        }
    }
    rebuilt
}

/// Writes the statements of one script, all of them against one schema.
struct Script {
    schema: String,
    comments: bool,
    sql: String,
}

impl Script {
    fn name(&self, name: &str) -> String {
        format!("{}.{}", self.schema, quote_identifier(name))
    }

    fn line(&mut self, statement: &str) {
        self.sql.push_str(statement);
        self.sql.push_str(";\n");
    }

    fn alter(&mut self, table: &str, action: &str) {
        let statement = format!("ALTER TABLE {} {action}", self.name(table));
        self.line(&statement);
    }

    fn alter_column(&mut self, table: &str, column: &str, action: &str) {
        self.alter(
            table,
            &format!("ALTER COLUMN {} {action}", quote_identifier(column)),
        );
    }

    /// A line break in a name would end the comment and run the rest.
    fn comment(&mut self, text: &str) {
        if self.comments {
            let _ = writeln!(self.sql, "-- {}", sanitize_for_display(text));
        }
    }

    fn limits(&mut self, diff: &SchemaDiff) {
        for limit in diff.limits() {
            for line in wrapped(&limit) {
                self.comment(&line);
            }
        }
    }

    fn add_constraint(&mut self, table: &str, constraint: &ConstraintDef) {
        self.alter(
            table,
            &format!(
                "ADD CONSTRAINT {} {}",
                quote_identifier(&constraint.name),
                constraint.definition
            ),
        );
    }

    fn add_column(&mut self, table: &str, column: &ColumnDef) {
        self.alter(
            table,
            &format!(
                "ADD COLUMN {} {}",
                quote_identifier(&column.name),
                column.clause()
            ),
        );
    }

    /// Everything that must be gone before a new thing can take its place.
    fn drop_old(&mut self, diff: &SchemaDiff) {
        for (present, wanted) in &diff.modified_sequences {
            // Or it would go with a table or column that is dropped below.
            if present.owned_by.is_some() && present.owned_by != wanted.owned_by {
                let statement = format!("ALTER SEQUENCE {} OWNED BY NONE", self.name(&wanted.name));
                self.line(&statement);
            }
        }
        let constraints: Vec<(&String, &ConstraintDef)> = diff
            .modified_tables
            .iter()
            .flat_map(|table| {
                table
                    .dropped_constraints
                    .iter()
                    .map(move |constraint| (&table.table_name, constraint))
            })
            .chain(diff.rebuilt.constraints.iter().map(|(t, c)| (t, c)))
            .collect();
        // Foreign keys first: they rely on the keys. Then the tables, because one of
        // them can have a foreign key to a key that is dropped after it.
        for foreign in [true, false] {
            if !foreign && !diff.dropped_tables.is_empty() {
                // One statement, because they may refer to each other. Without
                // CASCADE it stops at a view or table that this diff did not name.
                let names: Vec<String> = diff.dropped_tables.iter().map(|t| self.name(t)).collect();
                self.line(&format!("DROP TABLE IF EXISTS {}", names.join(", ")));
            }
            for (table, constraint) in &constraints {
                if (constraint.kind == ConstraintKind::ForeignKey) == foreign {
                    self.alter(
                        table,
                        &format!(
                            "DROP CONSTRAINT IF EXISTS {}",
                            quote_identifier(&constraint.name)
                        ),
                    );
                }
            }
        }
        let indexes = diff
            .modified_tables
            .iter()
            .flat_map(|table| &table.dropped_indexes)
            .chain(diff.rebuilt.indexes.iter().map(|(_, index)| index));
        for index in indexes {
            let statement = format!("DROP INDEX IF EXISTS {}", self.name(&index.name));
            self.line(&statement);
        }
        for (table, column) in &diff.rebuilt.columns {
            self.comment(&format!(
                "Generated column {table}.{} uses a column whose type changes; it is dropped and added again",
                column.name
            ));
            self.alter(
                table,
                &format!("DROP COLUMN {}", quote_identifier(&column.name)),
            );
        }
        for table in &diff.modified_tables {
            let name = &table.table_name;
            // PostgreSQL does not drop a column that a generated one uses. So the
            // columns that stop being generated come first, then the generated
            // ones that go, then the others.
            for column in &table.modified_columns {
                self.drop_old_attributes(name, column);
            }
            self.drop_replaced(name, &table.modified_columns, true);
            for column in &table.dropped_columns {
                self.alter(
                    name,
                    &format!("DROP COLUMN IF EXISTS {}", quote_identifier(column)),
                );
            }
            self.drop_replaced(name, &table.modified_columns, false);
        }
        for sequence in &diff.dropped_sequences {
            let statement = format!("DROP SEQUENCE IF EXISTS {}", self.name(sequence));
            self.line(&statement);
        }
    }

    fn drop_replaced(&mut self, table: &str, columns: &[ColumnDiff], generated: bool) {
        for column in columns {
            if column.needs_replacement() && column.old.generated.is_some() == generated {
                self.comment(&format!(
                    "PostgreSQL cannot change how {table}.{} is generated; it is dropped and added again",
                    column.new.name
                ));
                self.alter(
                    table,
                    &format!("DROP COLUMN {}", quote_identifier(&column.new.name)),
                );
            }
        }
    }

    fn drop_old_attributes(&mut self, table: &str, column: &ColumnDiff) {
        if column.needs_replacement() {
            return;
        }
        let name = &column.new.name;
        // A default that cannot be cast to the new type stops the change of type.
        if column.old.default_expr.is_some() && (column.default_changed() || column.type_changed())
        {
            self.alter_column(table, name, "DROP DEFAULT");
        }
        if column.old.identity.is_some() && column.new.identity.is_none() {
            self.alter_column(table, name, "DROP IDENTITY");
        }
        if column.old.generated.is_some() && column.new.generated.is_none() {
            self.alter_column(table, name, "DROP EXPRESSION");
        }
    }

    fn sequences(&mut self, diff: &SchemaDiff) {
        let added = diff.added_sequences.iter().map(|s| ("CREATE", s));
        let changed = diff
            .modified_sequences
            .iter()
            .filter(|(present, wanted)| present.options != wanted.options)
            .map(|(_, wanted)| ("ALTER", wanted));
        for (verb, sequence) in added.chain(changed) {
            let statement = format!(
                "{verb} SEQUENCE {} AS {} {}",
                self.name(&sequence.name),
                sequence.options.data_type,
                sequence.options.clauses().join(" ")
            );
            self.line(&statement);
        }
    }

    fn sequence_owners(&mut self, diff: &SchemaDiff) {
        let changed = diff
            .modified_sequences
            .iter()
            .filter(|(present, wanted)| present.owned_by != wanted.owned_by)
            .map(|(_, wanted)| wanted);
        for sequence in diff.added_sequences.iter().chain(changed) {
            if let Some((table, column)) = &sequence.owned_by {
                let statement = format!(
                    "ALTER SEQUENCE {} OWNED BY {}.{}",
                    self.name(&sequence.name),
                    self.name(table),
                    quote_identifier(column)
                );
                self.line(&statement);
            }
        }
    }

    fn create_table(&mut self, table: &TableDef) {
        self.comment(&format!("Create table {}", table.name));
        let columns: Vec<String> = table
            .columns
            .iter()
            .map(|c| format!("\n    {} {}", quote_identifier(&c.name), c.clause()))
            .collect();
        let mut statement = format!(
            "CREATE TABLE {} ({}\n)",
            self.name(&table.name),
            columns.join(",")
        );
        if let Some(key) = &table.partition_key {
            self.comment("Its partitions are not created");
            let _ = write!(statement, " PARTITION BY {key}");
        }
        self.line(&statement);
    }

    /// Generated columns come last: they use the others in their new form, and
    /// PostgreSQL does not change the type of a column that one uses.
    fn change_columns(&mut self, table: &TableDiff) {
        let name = &table.table_name;
        let changes = table.modified_columns.iter();
        let (replaced, changed): (Vec<_>, Vec<_>) = changes.partition(|c| c.needs_replacement());
        let new: Vec<&ColumnDef> = table
            .added_columns
            .iter()
            .chain(replaced.iter().map(|column| &column.new))
            .collect();
        for column in new.iter().filter(|c| c.generated.is_none()) {
            self.add_column(name, column);
        }
        for column in changed {
            self.change_column(name, column);
        }
        for column in new.iter().filter(|c| c.generated.is_some()) {
            self.add_column(name, column);
        }
    }

    fn change_column(&mut self, table: &str, column: &ColumnDiff) {
        let (old, new) = (&column.old, &column.new);
        if column.type_changed() {
            let mut action = format!("TYPE {}", new.data_type);
            if !converts_without_cast(&old.data_type, &new.data_type) {
                self.comment(&format!(
                    "The values of {table}.{} are cast from {} to {}, which can shorten or round them",
                    new.name, old.data_type, new.data_type
                ));
                let _ = write!(
                    action,
                    " USING {}::{}",
                    quote_identifier(&new.name),
                    new.data_type
                );
            } else if rounds(&old.data_type, &new.data_type) {
                self.comment(&format!(
                    "The values of {table}.{} change from {} to {}, and PostgreSQL rounds what does not fit",
                    new.name, old.data_type, new.data_type
                ));
            }
            self.alter_column(table, &new.name, &action);
        }
        if column.nullability_changed() {
            let action = if new.is_nullable { "DROP" } else { "SET" };
            self.alter_column(table, &new.name, &format!("{action} NOT NULL"));
        }
        if (column.default_changed() || column.type_changed())
            && let Some(default) = &new.default_expr
        {
            self.alter_column(table, &new.name, &format!("SET DEFAULT {default}"));
        }
        match (&old.identity, &new.identity) {
            (None, Some(identity)) => {
                self.comment(&format!(
                    "The new sequence of {table}.{} starts at {}; move it past the existing values before you insert",
                    new.name, identity.options.start
                ));
                self.alter_column(table, &new.name, &format!("ADD {}", identity.clause()));
            }
            (Some(present), Some(wanted)) if present != wanted => self.alter_column(
                table,
                &new.name,
                &format!(
                    "SET GENERATED {} SET {}",
                    wanted.kind(),
                    wanted.options.clauses().join(" SET ")
                ),
            ),
            _ => {}
        }
    }

    fn constraints_and_indexes(&mut self, diff: &SchemaDiff) {
        let constraints: Vec<(&String, &ConstraintDef)> = diff
            .added_tables
            .iter()
            .flat_map(|table| table.constraints.iter().map(move |c| (&table.name, c)))
            .chain(diff.modified_tables.iter().flat_map(|table| {
                table
                    .added_constraints
                    .iter()
                    .map(move |c| (&table.table_name, c))
            }))
            .chain(diff.rebuilt.constraints.iter().map(|(t, c)| (t, c)))
            .collect();
        let foreign = |c: &ConstraintDef| c.kind == ConstraintKind::ForeignKey;
        for (table, constraint) in constraints.iter().filter(|(_, c)| !foreign(c)) {
            self.add_constraint(table, constraint);
        }
        let indexes = diff
            .added_tables
            .iter()
            .flat_map(|table| &table.indexes)
            .chain(diff.modified_tables.iter().flat_map(|t| &t.added_indexes))
            .chain(diff.rebuilt.indexes.iter().map(|(_, index)| index));
        for index in indexes {
            self.line(index.definition.trim_end_matches(';'));
        }
        // Last, because a foreign key needs its table and its unique index.
        for (table, constraint) in constraints.iter().filter(|(_, c)| foreign(c)) {
            self.add_constraint(table, constraint);
        }
    }
}

/// A type as `format_type` writes it: the name, the numbers in parentheses and
/// whether it is an array. The numbers can stand inside the name, as in
/// `timestamp(3) without time zone[]`.
fn type_parts(data_type: &str) -> (String, Option<&str>, bool) {
    let plain = data_type.split(" COLLATE ").next().unwrap_or_default();
    let element = plain.trim_end_matches("[]");
    let is_array = element.len() < plain.len();
    match element.split_once('(') {
        Some((name, rest)) => {
            let (numbers, suffix) = rest.split_once(')').unwrap_or((rest, ""));
            (format!("{name}{suffix}"), Some(numbers), is_array)
        }
        None => (element.to_owned(), None, is_array),
    }
}

/// Whether PostgreSQL changes the type without `USING`: between two lengths of
/// one type, and to a character type. A value that is too long then stops the
/// script, where a cast would cut it off and say nothing.
fn converts_without_cast(old: &str, new: &str) -> bool {
    let ((old, _, old_array), (new, _, new_array)) = (type_parts(old), type_parts(new));
    old_array == new_array
        && (old == new || matches!(new.as_str(), "text" | "character varying" | "character"))
}

/// Whether a change that needs no cast can round a value, where a text that is
/// too long is an error. `numeric(5,0)` stores 1.5 as 2 without a word.
fn rounds(old: &str, new: &str) -> bool {
    // The digits kept after the decimal point of a number or of the seconds.
    let digits = |data_type: &str| {
        let (name, numbers, _) = type_parts(data_type);
        let (unlimited, numbers) = match name.as_str() {
            "numeric" => (
                i32::MAX,
                numbers.map(|n| n.split_once(',').map_or("0", |n| n.1)),
            ),
            name if name.starts_with("time") || name.starts_with("interval") => (6, numbers),
            _ => return None,
        };
        numbers.map_or(Some(unlimited), |n| n.trim().parse().ok())
    };
    matches!((digits(old), digits(new)), (Some(old), Some(new)) if new < old)
}

/// Generates a reviewable, transactional SQL migration script that changes the
/// source schema into the shape of the target schema.
#[must_use]
pub fn generate_migration_sql(diff: &SchemaDiff, options: &MigrationOptions) -> String {
    let mut script = Script {
        schema: quote_identifier(&diff.source_schema),
        comments: true,
        sql: String::new(),
    };
    if diff.is_empty() {
        script.comment(&format!("No differences in {COMPARED}."));
        script.limits(diff);
        return script.sql;
    }

    script.comments = options.include_comments;
    script.comment(&format!(
        "Ignatius Migration: {} -> {}",
        diff.source_schema, diff.target_schema
    ));
    script.comment(&format!("Total changes: {}", diff.total_changes()));
    script.comment(&format!(
        "Run it on the source: it changes schema {} there into the shape of {} in the target.",
        diff.source_schema, diff.target_schema
    ));
    script.limits(diff);

    // The definitions name the objects of their own schema without it.
    let path = &script.schema;
    let set_path = if options.use_transaction {
        format!("BEGIN;\n\nSET LOCAL search_path TO {path};\n")
    } else {
        format!("SET search_path TO {path};\n")
    };
    script.sql.push_str(&set_path);

    script.drop_old(diff);
    script.sequences(diff);
    for table in &diff.added_tables {
        script.create_table(table);
    }
    for table in &diff.modified_tables {
        script.change_columns(table);
    }
    for (table, column) in &diff.rebuilt.columns {
        script.add_column(table, column);
    }
    script.sequence_owners(diff);
    script.constraints_and_indexes(diff);
    for table in &diff.modified_tables {
        if let Some((old, new)) = &table.partition_key {
            let none = "not partitioned";
            script.comments = true;
            script.comment(&format!(
                "NOT DONE: partitioning of {} ({} -> {}). PostgreSQL cannot change it; the table must be made again.",
                table.table_name,
                old.as_deref().unwrap_or(none),
                new.as_deref().unwrap_or(none)
            ));
        }
    }

    script.sql.push_str(if options.use_transaction {
        "\nCOMMIT;\n"
    } else {
        "RESET search_path;\n"
    });
    script.sql
}

/// Breaks a sentence into lines of about 90 characters at its spaces.
fn wrapped(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let line = lines.last_mut().expect("there is always a line");
        if !line.is_empty() && line.chars().count() + word.chars().count() > 90 {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

/// Renders a human-readable visual tree showing schema additions (`+`), modifications (`~`), and removals (`-`).
#[must_use]
pub fn render_diff_tree(diff: &SchemaDiff, use_unicode: bool) -> String {
    let (t_branch, l_branch, v_line) = if use_unicode {
        ("├── ", "└── ", "│   ")
    } else {
        ("|-- ", "\\-- ", "|   ")
    };

    let mut out = ReportText::default();
    let _ = writeln!(
        out,
        "Schema Diff: {} -> {} ({} change(s))",
        diff.source_schema,
        diff.target_schema,
        diff.total_changes()
    );
    if diff.is_empty() {
        let _ = writeln!(out, "  No differences in {COMPARED}.");
    }

    // Each entry is its heading and the lines below it.
    let mut entries: Vec<(String, Vec<String>)> = Vec::new();
    for table in &diff.added_tables {
        let mut lines: Vec<String> = table
            .columns
            .iter()
            .map(|c| format!("+ {} {}", c.name, c.clause()))
            .collect();
        lines.extend(table.constraints.iter().map(added_constraint));
        lines.extend(table.indexes.iter().map(added_index));
        entries.push((format!("+ Table {}", table.name), lines));
    }
    for table in &diff.modified_tables {
        entries.push((
            format!(
                "~ Table {} ({} change(s))",
                table.table_name,
                table.change_count()
            ),
            describe_table_diff(table),
        ));
    }
    for name in &diff.dropped_tables {
        entries.push((format!("- Table {name} (dropped)"), Vec::new()));
    }
    for sequence in &diff.added_sequences {
        entries.push((format!("+ Sequence {}", sequence.name), Vec::new()));
    }
    for (present, wanted) in &diff.modified_sequences {
        let describe = |sequence: &SequenceDef| {
            let owner = sequence
                .owned_by
                .as_ref()
                .map_or_else(|| "NONE".to_owned(), |(t, c)| format!("{t}.{c}"));
            format!(
                "AS {} {} OWNED BY {owner}",
                sequence.options.data_type,
                sequence.options.clauses().join(" ")
            )
        };
        entries.push((
            format!("~ Sequence {}", wanted.name),
            vec![format!("{} -> {}", describe(present), describe(wanted))],
        ));
    }
    for name in &diff.dropped_sequences {
        entries.push((format!("- Sequence {name} (dropped)"), Vec::new()));
    }

    for (index, (heading, lines)) in entries.iter().enumerate() {
        let branch = if index + 1 == entries.len() {
            l_branch
        } else {
            t_branch
        };
        let _ = writeln!(out, "  {branch}{heading}");
        for line in lines {
            let _ = writeln!(out, "  {v_line}    {line}");
        }
    }
    for limit in diff.limits() {
        for line in wrapped(&limit) {
            let _ = writeln!(out, "  {line}");
        }
    }
    out.into_string()
}

fn added_constraint(constraint: &ConstraintDef) -> String {
    format!(
        "+ Constraint {} ({}) {}",
        constraint.name,
        constraint.kind.label(),
        constraint.definition
    )
}

fn added_index(index: &IndexDef) -> String {
    format!("+ Index {} ({})", index.name, index.definition)
}

fn describe_table_diff(table: &TableDiff) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some((old, new)) = &table.partition_key {
        let none = "none";
        lines.push(format!(
            "~ Partition key ({} -> {})",
            old.as_deref().unwrap_or(none),
            new.as_deref().unwrap_or(none)
        ));
    }
    for column in &table.added_columns {
        lines.push(format!(
            "+ Column {} {} (new)",
            column.name,
            column.clause()
        ));
    }
    for column in &table.modified_columns {
        lines.push(format!(
            "~ Column {} ({})",
            column.new.name,
            column.describe()
        ));
    }
    for column in &table.dropped_columns {
        lines.push(format!("- Column {column} (dropped)"));
    }
    for constraint in &table.dropped_constraints {
        let wanted = table
            .added_constraints
            .iter()
            .find(|c| c.name == constraint.name);
        lines.push(match wanted {
            Some(wanted) => format!(
                "~ Constraint {} ({} -> {})",
                constraint.name, constraint.definition, wanted.definition
            ),
            None => format!("- Constraint {}", constraint.name),
        });
    }
    let dropped = |name: &str| table.dropped_constraints.iter().any(|c| c.name == name);
    lines.extend(
        table
            .added_constraints
            .iter()
            .filter(|c| !dropped(&c.name))
            .map(added_constraint),
    );
    for index in &table.dropped_indexes {
        let wanted = table.added_indexes.iter().find(|i| i.name == index.name);
        let unusable = if index.is_valid { "" } else { ", unusable" };
        lines.push(match wanted {
            Some(wanted) => format!(
                "~ Index {} ({}{unusable} -> {})",
                index.name, index.definition, wanted.definition
            ),
            None => format!("- Index {}", index.name),
        });
    }
    let dropped = |name: &str| table.dropped_indexes.iter().any(|i| i.name == name);
    lines.extend(
        table
            .added_indexes
            .iter()
            .filter(|i| !dropped(&i.name))
            .map(added_index),
    );
    lines
}

/// Renders a machine-readable JSON diff report (`schema_version: 1`).
#[must_use]
pub fn render_diff_json(diff: &SchemaDiff) -> String {
    #[derive(serde::Serialize)]
    struct Added<'a> {
        name: &'a str,
        columns: usize,
    }
    #[derive(serde::Serialize)]
    struct Modified<'a> {
        name: &'a str,
        added_columns: usize,
        dropped_columns: usize,
        modified_columns: usize,
        added_constraints: usize,
        dropped_constraints: usize,
        added_indexes: usize,
        dropped_indexes: usize,
        partition_key_changed: bool,
    }
    #[derive(serde::Serialize)]
    struct Report<'a> {
        schema_version: u32,
        source_schema: &'a str,
        target_schema: &'a str,
        total_changes: usize,
        added_tables: Vec<Added<'a>>,
        dropped_tables: &'a [String],
        dropped_partitions: &'a [String],
        modified_tables: Vec<Modified<'a>>,
        added_sequences: Vec<&'a str>,
        dropped_sequences: &'a [String],
        modified_sequences: Vec<&'a str>,
        not_compared: [&'a str; NOT_COMPARED.len()],
        tables_left_out: &'a [String],
        only_in_target_and_not_created: &'a [String],
    }
    let report = Report {
        schema_version: 1,
        source_schema: &diff.source_schema,
        target_schema: &diff.target_schema,
        total_changes: diff.total_changes(),
        added_tables: diff
            .added_tables
            .iter()
            .map(|table| Added {
                name: &table.name,
                columns: table.columns.len(),
            })
            .collect(),
        dropped_tables: &diff.dropped_tables,
        dropped_partitions: &diff.dropped_partitions,
        modified_tables: diff
            .modified_tables
            .iter()
            .map(|table| Modified {
                name: &table.table_name,
                added_columns: table.added_columns.len(),
                dropped_columns: table.dropped_columns.len(),
                modified_columns: table.modified_columns.len(),
                added_constraints: table.added_constraints.len(),
                dropped_constraints: table.dropped_constraints.len(),
                added_indexes: table.added_indexes.len(),
                dropped_indexes: table.dropped_indexes.len(),
                partition_key_changed: table.partition_key.is_some(),
            })
            .collect(),
        added_sequences: diff
            .added_sequences
            .iter()
            .map(|s| s.name.as_str())
            .collect(),
        dropped_sequences: &diff.dropped_sequences,
        modified_sequences: diff
            .modified_sequences
            .iter()
            .map(|(_, wanted)| wanted.name.as_str())
            .collect(),
        not_compared: NOT_COMPARED,
        tables_left_out: &diff.left_out,
        only_in_target_and_not_created: &diff.missing,
    };
    let text = serde_json::to_string_pretty(&report).expect("strings and numbers serialize");
    let mut json = String::with_capacity(text.len() + 1);
    // JSON may hold DEL and the bidirectional controls as they are, and a
    // terminal would act on them. They only occur inside strings.
    for character in text.chars() {
        let alone = character.to_string();
        if character == '\n' || sanitize_for_display(&alone) == alone {
            json.push(character);
        } else {
            for unit in character.encode_utf16(&mut [0; 2]) {
                let _ = write!(json, "\\u{unit:04x}");
            }
        }
    }
    json.push('\n');
    json
}

/// One column draft in the visual Table Designer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlueprintColumn {
    /// Column name.
    pub name: String,
    /// Data type.
    pub data_type: String,
    /// Primary key flag.
    pub is_pk: bool,
    /// NOT NULL flag.
    pub not_null: bool,
    /// UNIQUE flag.
    pub is_unique: bool,
    /// Default expression if any.
    pub default_expr: String,
}

impl Default for BlueprintColumn {
    fn default() -> Self {
        Self {
            name: "id".to_owned(),
            data_type: "bigint".to_owned(),
            is_pk: true,
            not_null: true,
            is_unique: true,
            default_expr: String::new(),
        }
    }
}

/// Interactive table draft model for the Visual Table Designer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableBlueprint {
    /// Schema name.
    pub schema: String,
    /// Table name.
    pub table_name: String,
    /// Draft columns.
    pub columns: Vec<BlueprintColumn>,
    /// Currently focused column index in the form.
    pub focused_column: usize,
}

impl Default for TableBlueprint {
    fn default() -> Self {
        Self {
            schema: "public".to_owned(),
            table_name: "new_table".to_owned(),
            columns: vec![
                BlueprintColumn {
                    name: "id".to_owned(),
                    data_type: "bigint".to_owned(),
                    is_pk: true,
                    not_null: true,
                    is_unique: true,
                    default_expr: "GENERATED ALWAYS AS IDENTITY".to_owned(),
                },
                BlueprintColumn {
                    name: "name".to_owned(),
                    data_type: "text".to_owned(),
                    is_pk: false,
                    not_null: true,
                    is_unique: false,
                    default_expr: String::new(),
                },
                BlueprintColumn {
                    name: "created_at".to_owned(),
                    data_type: "timestamp with time zone".to_owned(),
                    is_pk: false,
                    not_null: true,
                    is_unique: false,
                    default_expr: "now()".to_owned(),
                },
            ],
            focused_column: 0,
        }
    }
}

impl TableBlueprint {
    /// Synthesizes real-time DDL SQL for the table designer preview panel.
    #[must_use]
    pub fn to_create_table_sql(&self) -> String {
        let mut sql = format!(
            "CREATE TABLE {}.{} (\n",
            quote_identifier(&self.schema),
            quote_identifier(&self.table_name)
        );
        for (i, col) in self.columns.iter().enumerate() {
            let mut line = format!("    {} {}", quote_identifier(&col.name), col.data_type);
            if col.is_pk {
                line.push_str(" PRIMARY KEY");
            } else {
                if col.not_null {
                    line.push_str(" NOT NULL");
                }
                if col.is_unique {
                    line.push_str(" UNIQUE");
                }
            }
            if !col.default_expr.trim().is_empty() {
                let trimmed = col.default_expr.trim();
                if trimmed.to_ascii_uppercase().starts_with("GENERATED ") {
                    let _ = write!(line, " {trimmed}");
                } else {
                    let _ = write!(line, " DEFAULT {trimmed}");
                }
            }
            if i + 1 < self.columns.len() {
                line.push(',');
            }
            let _ = writeln!(sql, "{line}");
        }
        sql.push_str(");\n");
        sql
    }
}
