//! Pure domain models and deterministic PRNG fixture generation for synthetic database seeding.

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::{quote_identifier, quote_literal};
use crate::query::value::{ReportText, sanitize_for_display};
use crate::sync::TableKey;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Fast, deterministic, reproducible 64-bit pseudo-random number generator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterministicPrng {
    state: u64,
}

impl DeterministicPrng {
    /// Creates a new PRNG initialized with the given 64-bit seed.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x517c_c1b7_2722_0a95
            } else {
                seed
            },
        }
    }

    /// Generates next pseudo-random 64-bit unsigned integer.
    pub fn next_u64(&mut self) -> u64 {
        // Linear congruential generator with Knuth's 64-bit constants
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        // The low bits of this generator repeat after a few steps, and a choice
        // between a few values uses only those.
        self.state ^ (self.state >> 32)
    }

    /// Generates next integer in range `[min, max]`.
    pub fn next_range(&mut self, min: i64, max: i64) -> i64 {
        if min >= max {
            return min;
        }
        let diff = (max - min + 1) as u64;
        let r = self.next_u64() % diff;
        min + r as i64
    }

    /// Chooses a random element from a non-empty slice.
    pub fn choose<'a, T>(&mut self, slice: &'a [T]) -> Option<&'a T> {
        if slice.is_empty() {
            None
        } else {
            let idx = (self.next_u64() as usize) % slice.len();
            Some(&slice[idx])
        }
    }
}

/// Generation strategy for synthesizing column values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeedStrategy {
    /// Monotonically increasing sequence (for primary keys and serials).
    IntegerSequence { start: i64, step: i64 },
    /// Bounded integer range.
    IntegerRange { min: i64, max: i64 },
    /// Fixed-point decimal number.
    NumericDecimal {
        min_cents: i64,
        max_cents: i64,
        scale: u32,
    },
    /// RFC 4122 v4 UUID string.
    UuidV4,
    /// Human person name.
    PersonName,
    /// Email address.
    Email,
    /// Company or organization name.
    CompanyName,
    /// Phone number.
    PhoneNumber,
    /// Street address.
    Address,
    /// City name.
    City,
    /// Country name.
    Country,
    /// Boolean flag with specified percentage probability of `true`.
    BooleanRatio { true_percent: u8 },
    /// Calendar date.
    DateRange { start_year: i32, end_year: i32 },
    /// Timestamp with timezone.
    TimestampRange { start_year: i32, end_year: i32 },
    /// Choice from an enumerated list of valid strings.
    EnumChoice { choices: Vec<String> },
    /// One of the values generated for the parent column.
    ForeignKeySample {
        parent_table: TableKey,
        parent_column: String,
    },
    /// Constant generic text.
    ConstantText { text: String },
    /// No values exist for this type. The text shown instead is not valid for it.
    Unsupported,
}

impl SeedStrategy {
    /// Human-readable strategy name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::IntegerSequence { .. } => "IntegerSequence",
            Self::IntegerRange { .. } => "IntegerRange",
            Self::NumericDecimal { .. } => "NumericDecimal",
            Self::UuidV4 => "UuidV4",
            Self::PersonName => "PersonName",
            Self::Email => "Email",
            Self::CompanyName => "CompanyName",
            Self::PhoneNumber => "PhoneNumber",
            Self::Address => "Address",
            Self::City => "City",
            Self::Country => "Country",
            Self::BooleanRatio { .. } => "BooleanRatio",
            Self::DateRange { .. } => "DateRange",
            Self::TimestampRange { .. } => "TimestampRange",
            Self::EnumChoice { .. } => "EnumChoice",
            Self::ForeignKeySample { .. } => "ForeignKeySample",
            Self::ConstantText { .. } => "ConstantText",
            Self::Unsupported => "Unsupported type",
        }
    }
}

/// The values generated so far for each column that a foreign key points at.
pub type ReferencePools = HashMap<(TableKey, String), Vec<String>>;

/// Complete row tuples generated so far for each parent composite key.
type CompositeReferencePools = HashMap<(TableKey, Vec<String>), Vec<Vec<String>>>;

/// A multi-column foreign-key constraint whose columns must be sampled together
/// as one complete tuple from the referenced parent table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositeForeignKey {
    /// Constraint name, used in diagnostics.
    pub name: String,
    /// Child column names in constraint declaration order (`conkey`).
    pub columns: Vec<String>,
    /// Referenced parent table.
    pub parent_table: TableKey,
    /// Referenced parent column names in the matching order (`confkey`).
    pub parent_columns: Vec<String>,
}

/// Column metadata and assigned synthetic generation strategy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnGenerator {
    /// Column name in table.
    pub name: String,
    /// PostgreSQL data type as reported by catalog.
    pub data_type: String,
    /// Whether column allows NULL values.
    pub is_nullable: bool,
    /// Whether column is part of primary key.
    pub is_primary_key: bool,
    /// Assigned generation strategy.
    pub strategy: SeedStrategy,
}

impl ColumnGenerator {
    /// Infers default strategy based on column name, data type, constraints, and foreign key references.
    #[must_use]
    pub fn infer(
        column_name: &str,
        data_type: &str,
        is_pk: bool,
        is_nullable: bool,
        fk_ref: Option<(&TableKey, &str)>,
        enum_values: Option<&[String]>,
    ) -> Self {
        if let Some((parent_tbl, parent_col)) = fk_ref {
            return Self {
                name: column_name.to_string(),
                data_type: data_type.to_string(),
                is_nullable,
                is_primary_key: is_pk,
                strategy: SeedStrategy::ForeignKeySample {
                    parent_table: parent_tbl.clone(),
                    parent_column: parent_col.to_string(),
                },
            };
        }

        if let Some(choices) = enum_values
            && !choices.is_empty()
        {
            return Self {
                name: column_name.to_string(),
                data_type: data_type.to_string(),
                is_nullable,
                is_primary_key: is_pk,
                strategy: SeedStrategy::EnumChoice {
                    choices: choices.to_vec(),
                },
            };
        }

        let strategy = match TypeFamily::of(data_type) {
            TypeFamily::Integer if is_pk => SeedStrategy::IntegerSequence { start: 1, step: 1 },
            TypeFamily::Integer => SeedStrategy::IntegerRange {
                min: 1,
                max: 10_000,
            },
            TypeFamily::Number { integer_digits } => {
                // The largest whole number the column holds, so that rounding
                // to its scale cannot overflow it.
                let largest = 10_i64.pow(integer_digits.min(3)) - 1;
                SeedStrategy::NumericDecimal {
                    min_cents: 500.min(largest * 100),
                    max_cents: 99_900.min(largest * 100),
                    scale: 2,
                }
            }
            TypeFamily::Boolean => SeedStrategy::BooleanRatio { true_percent: 50 },
            TypeFamily::Uuid => SeedStrategy::UuidV4,
            TypeFamily::Timestamp => SeedStrategy::TimestampRange {
                start_year: 2024,
                end_year: 2026,
            },
            TypeFamily::Date => SeedStrategy::DateRange {
                start_year: 2024,
                end_year: 2026,
            },
            TypeFamily::Text => Self::infer_text(column_name),
            TypeFamily::Unsupported => SeedStrategy::Unsupported,
        };

        Self {
            name: column_name.to_string(),
            data_type: data_type.to_string(),
            is_nullable,
            is_primary_key: is_pk,
            strategy,
        }
    }

    /// A text column can hold anything, so its name decides.
    fn infer_text(column_name: &str) -> SeedStrategy {
        let name = column_name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if name == "uuid" || name.ends_with("_uuid") {
            SeedStrategy::UuidV4
        } else if has(&["email"]) {
            SeedStrategy::Email
        } else if has(&["phone", "mobile", "tel"]) {
            SeedStrategy::PhoneNumber
        } else if has(&["company", "organization"]) {
            SeedStrategy::CompanyName
        } else if has(&["city"]) {
            SeedStrategy::City
        } else if has(&["country"]) {
            SeedStrategy::Country
        } else if has(&["address", "street"]) {
            SeedStrategy::Address
        } else if has(&["name"]) {
            SeedStrategy::PersonName
        } else if has(&["price", "amount", "total", "cost", "salary", "balance"]) {
            SeedStrategy::NumericDecimal {
                min_cents: 500,
                max_cents: 99_900,
                scale: 2,
            }
        } else {
            SeedStrategy::ConstantText {
                text: format!("sample_{column_name}"),
            }
        }
    }

    /// Generates a single SQL-escaped literal string representation for a row.
    /// It is no longer than the column allows.
    pub fn generate_sql_literal(
        &self,
        prng: &mut DeterministicPrng,
        row_idx: usize,
        references: &ReferencePools,
    ) -> String {
        let literal = self.generate_unlimited(prng, row_idx, references);
        match text_limit(&self.data_type) {
            // The quotes make this count generous, and then nothing is cut.
            Some(limit) if literal.chars().count() > limit => {
                let value = bare_value(&literal);
                quote_literal(&value.chars().take(limit).collect::<String>())
            }
            _ => literal,
        }
    }

    fn generate_unlimited(
        &self,
        prng: &mut DeterministicPrng,
        row_idx: usize,
        references: &ReferencePools,
    ) -> String {
        match &self.strategy {
            SeedStrategy::IntegerSequence { start, step } => {
                let val = start + (row_idx as i64 * step);
                val.to_string()
            }
            SeedStrategy::IntegerRange { min, max } => {
                let val = prng.next_range(*min, *max);
                val.to_string()
            }
            SeedStrategy::NumericDecimal {
                min_cents,
                max_cents,
                scale,
            } => {
                let cents = prng.next_range(*min_cents, *max_cents);
                let divisor = 10_i64.pow(*scale);
                let integer = cents / divisor;
                let fraction = (cents % divisor).abs();
                format!("{integer}.{fraction:02}")
            }
            SeedStrategy::UuidV4 => {
                let p1 = prng.next_u64();
                let p2 = prng.next_u64();
                // Format into RFC 4122 v4 UUID shape
                let d1 = (p1 >> 32) as u32;
                let d2 = (p1 >> 16) as u16;
                let d3 = (p1 & 0x0fff) as u16 | 0x4000; // version 4
                let d4 = ((p2 >> 48) & 0x3fff) as u16 | 0x8000; // variant 1
                let d5 = p2 & 0x0000_ffff_ffff_ffff;
                format!("'{d1:08x}-{d2:04x}-{d3:04x}-{d4:04x}-{d5:012x}'")
            }
            SeedStrategy::PersonName => {
                const FIRSTS: &[&str] = &[
                    "Alex", "Jordan", "Taylor", "Morgan", "Sam", "Chris", "Pat", "Riley", "Robin",
                    "Casey", "Logan", "Jesse", "Avery", "Cameron", "Quinn", "Skyler", "Rowan",
                ];
                const LASTS: &[&str] = &[
                    "Smith",
                    "Johnson",
                    "Williams",
                    "Brown",
                    "Jones",
                    "Garcia",
                    "Miller",
                    "Davis",
                    "Rodriguez",
                    "Martinez",
                    "Hernandez",
                    "Lopez",
                    "Gonzalez",
                    "Wilson",
                    "Anderson",
                ];
                let first = prng.choose(FIRSTS).copied().unwrap_or("John");
                let last = prng.choose(LASTS).copied().unwrap_or("Doe");
                format!("'{first} {last}'")
            }
            SeedStrategy::Email => {
                const DOMAINS: &[&str] = &[
                    "example.com",
                    "test.org",
                    "fixtures.net",
                    "sample.io",
                    "ignatius.dev",
                ];
                let user_id = prng.next_range(100, 9999);
                let domain = prng.choose(DOMAINS).copied().unwrap_or("example.com");
                format!("'user{user_id}@{domain}'")
            }
            SeedStrategy::CompanyName => {
                const ADJS: &[&str] = &[
                    "Apex", "Summit", "Quantum", "Nexus", "Vertex", "Pinnacle", "Vanguard",
                    "Horizon",
                ];
                const NOUNS: &[&str] = &[
                    "Technologies",
                    "Solutions",
                    "Industries",
                    "Enterprises",
                    "Logistics",
                    "Systems",
                ];
                let adj = prng.choose(ADJS).copied().unwrap_or("Global");
                let noun = prng.choose(NOUNS).copied().unwrap_or("Services");
                format!("'{adj} {noun}'")
            }
            SeedStrategy::PhoneNumber => {
                let area = prng.next_range(200, 999);
                let mid = prng.next_range(100, 999);
                let last = prng.next_range(1000, 9999);
                format!("'+1-{area}-{mid}-{last}'")
            }
            SeedStrategy::Address => {
                let num = prng.next_range(10, 9999);
                const STREETS: &[&str] = &[
                    "Main St",
                    "Market St",
                    "Oak Ave",
                    "Pine Rd",
                    "Cedar Blvd",
                    "Elm St",
                    "Broadway",
                ];
                let street = prng.choose(STREETS).copied().unwrap_or("Main St");
                format!("'{num} {street}'")
            }
            SeedStrategy::City => {
                const CITIES: &[&str] = &[
                    "Springfield",
                    "Riverdale",
                    "Centerville",
                    "Franklin",
                    "Greenville",
                    "Bristol",
                    "Fairview",
                    "Salem",
                ];
                let city = prng.choose(CITIES).copied().unwrap_or("Metropolis");
                format!("'{city}'")
            }
            SeedStrategy::Country => {
                const COUNTRIES: &[&str] = &[
                    "United States",
                    "United Kingdom",
                    "Germany",
                    "France",
                    "Canada",
                    "Australia",
                    "Japan",
                    "Netherlands",
                ];
                let country = prng.choose(COUNTRIES).copied().unwrap_or("United States");
                format!("'{country}'")
            }
            SeedStrategy::BooleanRatio { true_percent } => {
                let roll = prng.next_range(1, 100);
                if roll <= *true_percent as i64 {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            SeedStrategy::DateRange {
                start_year,
                end_year,
            } => {
                let year = prng.next_range(*start_year as i64, *end_year as i64);
                let month = prng.next_range(1, 12);
                let day = prng.next_range(1, 28);
                format!("'{year:04}-{month:02}-{day:02}'")
            }
            SeedStrategy::TimestampRange {
                start_year,
                end_year,
            } => {
                let year = prng.next_range(*start_year as i64, *end_year as i64);
                let month = prng.next_range(1, 12);
                let day = prng.next_range(1, 28);
                let hour = prng.next_range(0, 23);
                let minute = prng.next_range(0, 59);
                let second = prng.next_range(0, 59);
                format!("'{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}+00'")
            }
            SeedStrategy::EnumChoice { choices } => {
                let choice = prng
                    .choose(choices)
                    .map(String::as_str)
                    .unwrap_or("DEFAULT");
                quote_literal(choice)
            }
            SeedStrategy::ForeignKeySample {
                parent_table,
                parent_column,
            } => {
                let parent = (parent_table.clone(), parent_column.clone());
                if let Some(pool) = references.get(&parent)
                    && !pool.is_empty()
                {
                    let sampled = prng.choose(pool).unwrap();
                    sampled.clone()
                } else {
                    // Fallback to sequential ID 1 if pool is empty
                    "1".to_string()
                }
            }
            SeedStrategy::ConstantText { text } => quote_literal(text),
            SeedStrategy::Unsupported => quote_literal(&format!("sample_{}", self.name)),
        }
    }
}

/// The PostgreSQL types that a strategy has valid values for.
enum TypeFamily {
    Integer,
    Number { integer_digits: u32 },
    Boolean,
    Uuid,
    Timestamp,
    Date,
    Text,
    Unsupported,
}

impl TypeFamily {
    /// Reads a type as `format_type` writes it, such as `numeric(4,2)`. The
    /// whole name has to match: `interval` and `point` also contain `int`.
    fn of(data_type: &str) -> Self {
        let (name, modifier) = split_modifier(data_type);
        match name.as_str() {
            "smallint" | "integer" | "bigint" | "int" | "serial" | "bigserial" => Self::Integer,
            "numeric" | "decimal" => Self::Number {
                integer_digits: match modifier.as_slice() {
                    [] => u32::MAX,
                    [precision, scale @ ..] => {
                        let scale = scale.first().copied().unwrap_or(0);
                        u32::try_from(precision - scale).unwrap_or(0)
                    }
                },
            },
            "real" | "double precision" | "money" => Self::Number {
                integer_digits: u32::MAX,
            },
            "boolean" | "bool" => Self::Boolean,
            "uuid" => Self::Uuid,
            "date" => Self::Date,
            "timestamp"
            | "timestamptz"
            | "timestamp with time zone"
            | "timestamp without time zone" => Self::Timestamp,
            "text" | "character varying" | "varchar" | "character" | "char" | "bpchar" | "name"
            | "citext" => Self::Text,
            _ if name.ends_with(".citext") => Self::Text,
            _ => Self::Unsupported,
        }
    }
}

/// Splits `timestamp(3) with time zone` into the name and the modifier. The
/// type `"char"` keeps its quotes, and so stays apart from `char`.
fn split_modifier(data_type: &str) -> (String, Vec<i64>) {
    let lower = data_type.to_ascii_lowercase();
    if let Some((before, rest)) = lower.split_once('(')
        && let Some((inside, after)) = rest.split_once(')')
    {
        let numbers = inside
            .split(',')
            .filter_map(|number| number.trim().parse().ok())
            .collect();
        (format!("{before}{after}"), numbers)
    } else {
        (lower, Vec::new())
    }
}

/// The most characters a text column holds.
fn text_limit(data_type: &str) -> Option<usize> {
    let (name, modifier) = split_modifier(data_type);
    match name.as_str() {
        "character varying" | "varchar" | "character" | "char" | "bpchar" => {
            usize::try_from(*modifier.first()?).ok()
        }
        _ => None,
    }
}

/// Every column that has no valid values, as `schema.table.column (type)`.
#[must_use]
pub fn unsupported_columns(tables: &[TableGenerator]) -> Vec<String> {
    tables
        .iter()
        .flat_map(|table| {
            table
                .columns
                .iter()
                .filter(|column| column.strategy == SeedStrategy::Unsupported)
                .map(|column| {
                    format!(
                        "{}.{} ({})",
                        table.key.display(),
                        column.name,
                        column.data_type
                    )
                })
        })
        .collect()
}

/// Refuses an insert that PostgreSQL would reject anyway, naming the columns.
///
/// # Errors
///
/// Returns the refusal when a column has a type without values.
pub fn refuse_unsupported_columns(tables: &[TableGenerator]) -> Result<(), Diagnostic> {
    let columns = unsupported_columns(tables);
    if columns.is_empty() {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        "nothing was inserted, because seed has no values for the type of some columns",
        "inserting synthetic fixtures",
    )
    .likely_cause(columns.join(", "))
    .next_action("choose other tables with --table"))
}

/// Lists every composite foreign key that cannot be satisfied by complete
/// parent tuples generated earlier in the given table order.
#[must_use]
pub fn unsupported_composite_fks(tables: &[TableGenerator]) -> Vec<String> {
    let table_index: HashMap<&TableKey, (usize, &TableGenerator)> = tables
        .iter()
        .enumerate()
        .map(|(index, table)| (&table.key, (index, table)))
        .collect();
    let mut issues = Vec::new();
    for (child_idx, table) in tables.iter().enumerate() {
        let child_cols: HashMap<&str, usize> = table
            .columns
            .iter()
            .enumerate()
            .map(|(idx, col)| (col.name.as_str(), idx))
            .collect();
        let mut claimed: HashMap<&str, &str> = HashMap::new();
        for fk in &table.composite_foreign_keys {
            let label = format!("{} ({})", table.key.display(), fk.name);
            if fk.columns.len() < 2 || fk.columns.len() != fk.parent_columns.len() {
                issues.push(format!(
                    "{label}: composite foreign key columns and referenced columns must match and have at least 2 entries"
                ));
                continue;
            }
            let mut seen_child = std::collections::HashSet::new();
            let mut bad_child = false;
            for col in &fk.columns {
                if !seen_child.insert(col.as_str()) {
                    issues.push(format!("{label}: duplicate child column {col:?}"));
                    bad_child = true;
                } else if !child_cols.contains_key(col.as_str()) {
                    issues.push(format!(
                        "{label}: child column {col:?} is missing from the table plan"
                    ));
                    bad_child = true;
                } else if let Some(other) = claimed.insert(col.as_str(), fk.name.as_str()) {
                    issues.push(format!(
                        "{label}: column {col:?} overlaps composite foreign key {other:?}"
                    ));
                    bad_child = true;
                }
            }
            if bad_child {
                continue;
            }
            if fk.parent_table == table.key {
                issues.push(format!(
                    "{label}: self-referential composite foreign keys are not supported"
                ));
                continue;
            }
            let Some(&(parent_idx, parent)) = table_index.get(&fk.parent_table) else {
                issues.push(format!(
                    "{label}: referenced parent table {} is not in the seed plan",
                    fk.parent_table.display()
                ));
                continue;
            };
            if parent_idx > child_idx {
                issues.push(format!(
                    "{label}: referenced parent table {} is seeded after this table (cycle or ordering conflict)",
                    fk.parent_table.display()
                ));
                continue;
            }
            for parent_col in &fk.parent_columns {
                if !parent.columns.iter().any(|col| col.name == *parent_col) {
                    issues.push(format!(
                        "{label}: referenced column {parent_col:?} is missing from {}",
                        fk.parent_table.display()
                    ));
                }
            }
        }
    }
    issues
}

/// Refuses composite foreign keys that cannot be seeded with complete parent tuples.
///
/// # Errors
///
/// Returns the refusal naming each unsupported composite foreign key constraint.
pub fn refuse_unsupported_composite_fks(tables: &[TableGenerator]) -> Result<(), Diagnostic> {
    let issues = unsupported_composite_fks(tables);
    if issues.is_empty() {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        "nothing was inserted, because seed cannot satisfy some composite foreign keys",
        "inserting synthetic fixtures",
    )
    .likely_cause(issues.join("; "))
    .next_action("include referenced parent tables in dependency order or exclude the child table with --table"))
}

/// The value inside a generated literal, for the data exports.
fn bare_value(literal: &str) -> String {
    let inside = |text: &str| {
        let inner = text.strip_prefix('\'')?.strip_suffix('\'')?;
        Some(inner.replace("''", "'"))
    };
    match literal.strip_prefix('E').and_then(inside) {
        Some(escaped) => escaped.replace("\\\\", "\\"),
        None => inside(literal).unwrap_or_else(|| literal.to_string()),
    }
}

/// One field of the CSV export, quoted where a reader would otherwise split it.
fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Table synthetic generator configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableGenerator {
    /// Table identifier.
    pub key: TableKey,
    /// Column generators.
    pub columns: Vec<ColumnGenerator>,
    /// Whether one of the columns is an identity column.
    pub has_identity: bool,
    /// Multi-column foreign keys whose values are sampled as complete parent tuples.
    #[serde(default)]
    pub composite_foreign_keys: Vec<CompositeForeignKey>,
}

impl TableGenerator {
    /// Whether `column_name` is assigned by a composite foreign key on this table.
    #[must_use]
    pub fn is_composite_fk_column(&self, column_name: &str) -> bool {
        self.composite_foreign_keys
            .iter()
            .any(|fk| fk.columns.iter().any(|name| name == column_name))
    }
}

/// Generated synthetic data rows for a single table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedTableData {
    /// Table identifier.
    pub key: TableKey,
    /// Column names.
    pub columns: Vec<String>,
    /// Whether the rows give a value to an identity column, which PostgreSQL
    /// refuses for `GENERATED ALWAYS` unless the statement says so.
    pub sets_identity: bool,
    /// Rows of string values (unquoted for display/CSV/JSON, SQL literals for SQL).
    pub rows: Vec<Vec<String>>,
}

impl GeneratedTableData {
    /// Renders one INSERT at a time, in the same order used by the exported script.
    pub(crate) fn insert_statements(&self) -> impl Iterator<Item = String> {
        let columns = self
            .columns
            .iter()
            .map(|c| quote_identifier(c))
            .collect::<Vec<_>>()
            .join(", ");
        let overriding = if self.sets_identity {
            " OVERRIDING SYSTEM VALUE"
        } else {
            ""
        };
        let header = format!(
            "INSERT INTO {} ({columns}){overriding} VALUES\n",
            self.key.qualified_sql()
        );
        self.rows.chunks(100).map(move |chunk| {
            let mut statement = header.clone();
            for (index, row) in chunk.iter().enumerate() {
                let values = row.join(", ");
                let terminator = if index + 1 == chunk.len() { ";" } else { "," };
                let _ = writeln!(statement, "  ({values}){terminator}");
            }
            statement
        })
    }
}

/// Comprehensive report and container of synthesized test fixtures.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FixtureReport {
    /// 64-bit PRNG seed used.
    pub seed: u64,
    /// Target schema name, if scoped.
    pub schema: Option<String>,
    /// Per-table generated fixture datasets.
    pub tables: Vec<GeneratedTableData>,
    /// Total row count generated across all tables.
    pub total_rows: usize,
    /// Generation duration in milliseconds.
    pub duration_ms: u64,
}

impl FixtureReport {
    /// Generates executable transactional SQL script (`BEGIN; ... INSERT ...; COMMIT;`).
    #[must_use]
    pub fn render_sql(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "-- Ignatius Synthetic Test Fixtures");
        let _ = writeln!(
            out,
            "-- Generated with deterministic seed: {} | Total Rows: {}",
            self.seed, self.total_rows
        );
        let _ = writeln!(out, "BEGIN;");
        let _ = writeln!(out);

        for table in &self.tables {
            if table.rows.is_empty() {
                continue;
            }
            let _ = writeln!(
                out,
                "-- Fixtures for table: {} ({} rows)",
                sanitize_for_display(&table.key.display()),
                table.rows.len()
            );

            for statement in table.insert_statements() {
                out.push_str(&statement);
            }
            let _ = writeln!(out);
        }

        let _ = writeln!(out, "COMMIT;");
        out
    }

    /// Generates structured newline-delimited JSON (NDJSON) per table.
    #[must_use]
    pub fn render_jsonl(&self) -> String {
        let mut out = String::new();
        for table in &self.tables {
            for row in &table.rows {
                let mut map = serde_json::Map::new();
                for (col, val) in table.columns.iter().zip(row.iter()) {
                    let clean_val = bare_value(val);
                    map.insert(col.clone(), serde_json::Value::String(clean_val));
                }
                let mut obj = serde_json::Map::new();
                obj.insert(
                    "_table".to_string(),
                    serde_json::Value::String(table.key.display()),
                );
                obj.insert("data".to_string(), serde_json::Value::Object(map));
                if let Ok(line) = serde_json::to_string(&obj) {
                    let _ = writeln!(out, "{line}");
                }
            }
        }
        out
    }

    /// Generates standard CSV format per table.
    #[must_use]
    pub fn render_csv(&self) -> String {
        let mut out = String::new();
        for table in &self.tables {
            let _ = writeln!(
                out,
                "# Table: {}",
                sanitize_for_display(&table.key.display())
            );
            let names: Vec<String> = table.columns.iter().map(|name| csv_field(name)).collect();
            let _ = writeln!(out, "{}", names.join(","));
            for row in &table.rows {
                let fields: Vec<String> = row
                    .iter()
                    .map(|literal| csv_field(&bare_value(literal)))
                    .collect();
                let _ = writeln!(out, "{}", fields.join(","));
            }
            let _ = writeln!(out);
        }
        out
    }

    /// Generates an aligned tabular summary of synthesized fixtures.
    #[must_use]
    pub fn render_table(&self) -> String {
        let mut out = ReportText::default();
        let _ = writeln!(out, "=== Ignatius Synthetic Fixture Generator ===");
        let _ = writeln!(
            out,
            "Seed: {} | Total Tables: {} | Total Rows: {} | Generation Time: {}ms",
            self.seed,
            self.tables.len(),
            self.total_rows,
            self.duration_ms
        );
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "{:<16} {:<24} {:>10} {:>10} {:<30}",
            "SCHEMA", "TABLE", "COLUMNS", "ROWS", "FIRST COLUMN SAMPLE"
        );
        let _ = writeln!(out, "{}", "-".repeat(94));

        for t in &self.tables {
            let sample = t
                .rows
                .first()
                .and_then(|r| r.first())
                .cloned()
                .unwrap_or_else(|| "-".to_string());
            let _ = writeln!(
                out,
                "{:<16} {:<24} {:>10} {:>10} {:<30}",
                crate::sync::truncate_str(&t.key.schema, 16),
                crate::sync::truncate_str(&t.key.table, 24),
                t.columns.len(),
                t.rows.len(),
                crate::sync::truncate_str(&sample, 30)
            );
        }
        let _ = writeln!(out);
        out.into_string()
    }
}

/// Executes fixture generation across ordered tables using a deterministic PRNG.
///
/// Composite foreign keys are sampled as complete parent key tuples so child
/// rows never mix values from different parent rows. Call
/// [`refuse_unsupported_composite_fks`] before inserting into a live database.
#[must_use]
pub fn generate_fixtures(
    tables: &[TableGenerator],
    rows_per_table: usize,
    seed: u64,
) -> FixtureReport {
    let start = std::time::Instant::now();
    let mut prng = DeterministicPrng::new(seed);
    let mut generated_tables = Vec::with_capacity(tables.len());
    // Each column that a foreign key points at, which need not be the primary key.
    let mut references: ReferencePools = tables
        .iter()
        .flat_map(|table| &table.columns)
        .filter_map(|column| match &column.strategy {
            SeedStrategy::ForeignKeySample {
                parent_table,
                parent_column,
            } => Some(((parent_table.clone(), parent_column.clone()), Vec::new())),
            _ => None,
        })
        .collect();
    // Each parent column tuple referenced by a composite foreign key.
    let mut composite_references: CompositeReferencePools = tables
        .iter()
        .flat_map(|table| &table.composite_foreign_keys)
        .map(|fk| {
            (
                (fk.parent_table.clone(), fk.parent_columns.clone()),
                Vec::new(),
            )
        })
        .collect();
    let mut total_rows = 0;

    for table in tables {
        let mut table_rows = Vec::with_capacity(rows_per_table);
        let column_names: Vec<String> = table.columns.iter().map(|c| c.name.clone()).collect();
        let col_index: HashMap<&str, usize> = table
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| (column.name.as_str(), index))
            .collect();
        let composite_fk_cols: std::collections::HashSet<&str> = table
            .composite_foreign_keys
            .iter()
            .flat_map(|fk| fk.columns.iter().map(String::as_str))
            .collect();
        // Record which composite reference pools this table populates after each row completes.
        let parent_tuple_specs: Vec<(Vec<String>, Vec<usize>)> = composite_references
            .keys()
            .filter(|(parent_table, parent_columns)| {
                parent_table == &table.key
                    && parent_columns
                        .iter()
                        .all(|col| col_index.contains_key(col.as_str()))
            })
            .map(|(_, parent_columns)| {
                let indices = parent_columns
                    .iter()
                    .map(|col| col_index[col.as_str()])
                    .collect();
                (parent_columns.clone(), indices)
            })
            .collect();

        let mut draws: Vec<ParentDraw> = table
            .composite_foreign_keys
            .iter()
            .filter(|fk| fk.columns.len() >= 2 && fk.columns.len() == fk.parent_columns.len())
            .filter_map(|fk| {
                let columns = fk
                    .columns
                    .iter()
                    .map(|name| col_index.get(name.as_str()).copied())
                    .collect::<Option<Vec<usize>>>()?;
                let pool = composite_references
                    .get(&(fk.parent_table.clone(), fk.parent_columns.clone()))?;
                let mut draw = ParentDraw::new(pool, &table.columns, columns);
                if fk.parent_table == table.key {
                    // Its parents are the rows above, so there is no set to take once.
                    draw.left = None;
                    draw.own_rows = fk
                        .parent_columns
                        .iter()
                        .map(|name| col_index.get(name.as_str()).copied())
                        .collect();
                }
                Some(draw)
            })
            .collect();

        for row_idx in 0..rows_per_table {
            let mut row_vals = Vec::with_capacity(table.columns.len());
            for col in &table.columns {
                let val = if composite_fk_cols.contains(col.name.as_str()) {
                    String::new()
                } else {
                    col.generate_sql_literal(&mut prng, row_idx, &references)
                };
                if !composite_fk_cols.contains(col.name.as_str())
                    && let Some(pool) = references.get_mut(&(table.key.clone(), col.name.clone()))
                {
                    // At once, so that a table can refer to its own rows.
                    pool.push(val.clone());
                }
                row_vals.push(val);
            }

            // Fill each composite FK atomically from one complete parent tuple.
            for draw in &mut draws {
                if let Some(tuple) = draw.next(&mut prng) {
                    for (&idx, value) in draw.columns.iter().zip(tuple) {
                        row_vals[idx] = value;
                    }
                } else if draw.all_nullable {
                    for &idx in &draw.columns {
                        row_vals[idx] = "NULL".to_owned();
                    }
                }
            }

            // Never leave an empty placeholder (e.g. for an unsupported, invalid-arity,
            // missing-parent, or unfilled non-nullable composite FK) in emitted SQL or pools.
            for (idx, col) in table.columns.iter().enumerate() {
                if row_vals[idx].is_empty() {
                    row_vals[idx] = col.generate_sql_literal(&mut prng, row_idx, &references);
                }
            }

            // Record composite-FK-assigned columns into single-column reference pools too.
            for col in &table.columns {
                if composite_fk_cols.contains(col.name.as_str())
                    && let Some(pool) = references.get_mut(&(table.key.clone(), col.name.clone()))
                {
                    pool.push(row_vals[col_index[col.name.as_str()]].clone());
                }
            }
            // Record completed parent row tuples for downstream composite FKs.
            for (parent_columns, indices) in &parent_tuple_specs {
                let tuple = indices.iter().map(|&idx| row_vals[idx].clone()).collect();
                if let Some(pool) =
                    composite_references.get_mut(&(table.key.clone(), parent_columns.clone()))
                {
                    pool.push(tuple);
                }
            }

            for draw in &mut draws {
                if let Some(own) = &draw.own_rows {
                    let parent = own.iter().map(|&idx| row_vals[idx].clone()).collect();
                    draw.admit(&table.columns, parent);
                }
            }

            table_rows.push(row_vals);
            total_rows += 1;
        }

        generated_tables.push(GeneratedTableData {
            key: table.key.clone(),
            columns: column_names,
            sets_identity: table.has_identity,
            rows: table_rows,
        });
    }

    FixtureReport {
        seed,
        schema: None,
        tables: generated_tables,
        total_rows,
        duration_ms: start.elapsed().as_millis() as u64,
    }
}

/// Gives the rows of one table their parent rows for one composite foreign key.
struct ParentDraw {
    /// Where the columns of the key stand in the child.
    columns: Vec<usize>,
    /// Whether a row may do without a parent.
    all_nullable: bool,
    /// The parent rows whose values the child can hold.
    parents: Vec<Vec<String>>,
    /// The parents still to take, when the key is part of the child's primary key.
    /// Each is taken once then, because a second time could repeat that key.
    left: Option<Vec<usize>>,
    /// Where the parent's columns stand when the key points at its own table.
    own_rows: Option<Vec<usize>>,
}

impl ParentDraw {
    fn new(pool: &[Vec<String>], child: &[ColumnGenerator], columns: Vec<usize>) -> Self {
        let mut draw = Self {
            all_nullable: columns.iter().all(|&idx| child[idx].is_nullable),
            left: columns
                .iter()
                .any(|&idx| child[idx].is_primary_key)
                .then(Vec::new),
            columns,
            parents: Vec::new(),
            own_rows: None,
        };
        for parent in pool {
            draw.admit(child, parent.clone());
        }
        draw
    }

    /// Adds a parent row, unless it holds a NULL that the child cannot.
    fn admit(&mut self, child: &[ColumnGenerator], parent: Vec<String>) {
        let fits = parent.len() == self.columns.len()
            && parent
                .iter()
                .zip(&self.columns)
                .all(|(value, &idx)| child[idx].is_nullable || !value.eq_ignore_ascii_case("NULL"));
        if fits {
            self.parents.push(parent);
        }
    }

    /// The next parent row. Taking each once uses as many random numbers as drawing
    /// freely, so a table after this one that does not refer to it keeps its rows.
    fn next(&mut self, prng: &mut DeterministicPrng) -> Option<Vec<String>> {
        if self.parents.is_empty() {
            return None;
        }
        let drawn = prng.next_u64() as usize;
        let Some(left) = &mut self.left else {
            return Some(self.parents[drawn % self.parents.len()].clone());
        };
        if left.is_empty() {
            left.extend(0..self.parents.len());
        }
        let parent = left.swap_remove(drawn % left.len());
        Some(self.parents[parent].clone())
    }
}

#[cfg(test)]
mod tests;
