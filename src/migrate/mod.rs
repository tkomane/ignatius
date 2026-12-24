//! Forward-only migration discovery, checksums, planning and rendering.
//!
//! The domain is pure. It reads files into bounded snapshots and compares them
//! with ledger rows supplied by the session layer; it never applies SQL.

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::{is_identifier_start, quote_identifier, unquoted_identifier_end};
use crate::query::statements;
use crate::query::value::{ReportText, sanitize_for_display};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Ledger table created on first apply.
pub const LEDGER_TABLE: &str = "ignatius_schema_migrations";

/// Advisory lock key that serializes concurrent runners.
pub const ADVISORY_LOCK_KEY: i64 = 0x4947_4E41_5449_5553;

/// Largest number of migration files accepted.
pub const MAX_MIGRATIONS: usize = 1000;

/// Largest migration file accepted.
pub const MAX_MIGRATION_BYTES: usize = 4 * 1024 * 1024;

/// Where the ledger is, or where the first apply creates it.
///
/// Resolved once per run, so a migration that changes `search_path` cannot
/// change which table the runner reads and writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ledger {
    /// The ledger exists in this schema.
    Found(String),
    /// No ledger exists. The first apply creates it in this schema, the first
    /// one on the search path, when there is one.
    Absent(Option<String>),
}

impl Ledger {
    /// Decides from every ledger table in the database, given in search path
    /// order with whether that path reaches it, and the current schema.
    ///
    /// # Errors
    ///
    /// Refuses when a ledger exists only where the search path does not reach:
    /// reading it as absent would run applied migrations again.
    pub fn locate(
        ledgers: Vec<(String, bool)>,
        current_schema: Option<String>,
    ) -> Result<Self, Diagnostic> {
        if let Some((schema, _)) = ledgers.iter().find(|(_, reached)| *reached) {
            return Ok(Self::Found(schema.clone()));
        }
        let Some((first, _)) = ledgers.first() else {
            return Ok(Self::Absent(current_schema));
        };
        let schemas: Vec<String> = ledgers
            .iter()
            .map(|(schema, _)| quote_identifier(schema))
            .collect();
        Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "a migration ledger exists in schema {}, which this session's search_path does not reach",
                schemas.join(", ")
            ),
            "finding the migration ledger",
        )
        .likely_cause(
            "this role has another search_path than the one that applied the migrations, or no USAGE on the schema",
        )
        .next_action(format!(
            "connect with a search_path that includes {}; for a separate ledger, first create {LEDGER_TABLE} in the schema that should hold it",
            quote_identifier(first)
        )))
    }

    /// The qualified, quoted ledger table in `schema`.
    #[must_use]
    pub fn table(schema: &str) -> String {
        format!("{}.{LEDGER_TABLE}", quote_identifier(schema))
    }
}

/// One migration file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationFile {
    /// Numeric version used for ordering.
    pub version: u64,
    /// Version exactly as written in the file name (`001`).
    pub raw_version: String,
    /// Name after the version prefix.
    pub name: String,
    /// Path on disk.
    pub path: PathBuf,
    /// Raw SQL text.
    pub sql: String,
    /// Lowercase SHA-256 of the raw bytes.
    pub checksum: String,
}

/// One applied ledger row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MigrationRecord {
    /// Version text as stored.
    pub version: String,
    /// Name as stored.
    pub name: String,
    /// SHA-256 recorded at apply time.
    pub checksum: String,
    /// Server timestamp rendered as text.
    pub applied_at: String,
    /// Duration in milliseconds.
    pub execution_ms: i64,
}

/// State of one migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MigrationState {
    /// File and ledger agree.
    Applied,
    /// File exists, no ledger row.
    Pending,
    /// Ledger row exists, file checksum differs.
    Drifted,
    /// Ledger row exists, file is gone.
    Missing,
}

impl MigrationState {
    /// Stable lowercase label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Pending => "pending",
            Self::Drifted => "drifted",
            Self::Missing => "missing",
        }
    }
}

/// One migration applied in this run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppliedMigration {
    /// Version text.
    pub version: String,
    /// Migration name.
    pub name: String,
    /// SHA-256 recorded with the ledger row.
    pub checksum: String,
    /// Server execution duration in milliseconds.
    pub execution_ms: i64,
}

/// Result of applying a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MigrationApplyReport {
    /// Migrations applied in order.
    pub applied: Vec<AppliedMigration>,
    /// Pending migrations that were already ahead of `--to`.
    pub skipped: usize,
}

/// One row of a plan, combining a file, a ledger row or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationEntry {
    /// Version used for ordering.
    pub version: u64,
    /// File, when present.
    pub file: Option<MigrationFile>,
    /// Ledger row, when present.
    pub record: Option<MigrationRecord>,
    /// Derived state.
    pub state: MigrationState,
}

impl MigrationEntry {
    /// Display name, preferring the file and falling back to the ledger.
    #[must_use]
    pub fn name(&self) -> &str {
        self.file.as_ref().map_or_else(
            || self.record.as_ref().map_or("", |r| r.name.as_str()),
            |f| f.name.as_str(),
        )
    }

    /// Version text as written on disk or in the ledger.
    #[must_use]
    pub fn raw_version(&self) -> &str {
        self.file.as_ref().map_or_else(
            || self.record.as_ref().map_or("", |r| r.version.as_str()),
            |f| f.raw_version.as_str(),
        )
    }
}

/// A complete migration plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPlan {
    /// Entries in version order.
    pub entries: Vec<MigrationEntry>,
}

impl MigrationPlan {
    /// Builds a plan by matching files with records.
    ///
    /// # Errors
    ///
    /// Refuses duplicate versions and ledger versions that are not numeric.
    pub fn new(
        files: Vec<MigrationFile>,
        records: Vec<MigrationRecord>,
    ) -> Result<Self, Diagnostic> {
        let mut by_version: std::collections::BTreeMap<u64, MigrationFile> =
            std::collections::BTreeMap::new();
        for file in files {
            if by_version.insert(file.version, file.clone()).is_some() {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!(
                        "migration version {} appears more than once",
                        file.raw_version
                    ),
                    "planning migrations",
                )
                .next_action("give every migration a unique numeric prefix"));
            }
        }

        let mut ledger: std::collections::BTreeMap<u64, MigrationRecord> =
            std::collections::BTreeMap::new();
        for record in records {
            let version: u64 = record.version.parse().map_err(|_| {
                Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("ledger version {:?} is not numeric", record.version),
                    "planning migrations",
                )
                .likely_cause("the ledger was edited outside this tool")
            })?;
            if ledger.insert(version, record).is_some() {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "the migration ledger contains a duplicate version",
                    "planning migrations",
                ));
            }
        }

        let mut entries = Vec::new();
        for (version, file) in &by_version {
            match ledger.remove(version) {
                Some(record) if record.checksum == file.checksum => {
                    entries.push(MigrationEntry {
                        version: *version,
                        file: Some(file.clone()),
                        record: Some(record),
                        state: MigrationState::Applied,
                    });
                }
                Some(record) => {
                    entries.push(MigrationEntry {
                        version: *version,
                        file: Some(file.clone()),
                        record: Some(record),
                        state: MigrationState::Drifted,
                    });
                }
                None => entries.push(MigrationEntry {
                    version: *version,
                    file: Some(file.clone()),
                    record: None,
                    state: MigrationState::Pending,
                }),
            }
        }
        for (version, record) in ledger {
            entries.push(MigrationEntry {
                version,
                file: None,
                record: Some(record),
                state: MigrationState::Missing,
            });
        }
        entries.sort_by_key(|entry| entry.version);
        Ok(Self { entries })
    }

    /// Pending entries in order, optionally capped at a version.
    #[must_use]
    pub fn pending(&self, up_to: Option<u64>) -> Vec<&MigrationEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.state == MigrationState::Pending)
            .filter(|entry| up_to.is_none_or(|version| entry.version <= version))
            .collect()
    }

    /// Drifted entries.
    #[must_use]
    pub fn drifted(&self) -> Vec<&MigrationEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.state == MigrationState::Drifted)
            .collect()
    }

    /// Missing entries.
    #[must_use]
    pub fn missing(&self) -> Vec<&MigrationEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.state == MigrationState::Missing)
            .collect()
    }

    /// Applied entries.
    #[must_use]
    pub fn applied(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state == MigrationState::Applied)
            .count()
    }

    /// Whether the plan can be applied without repair.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.drifted().is_empty() && self.missing().is_empty()
    }

    /// Refuses when a pending file would begin or end a transaction.
    ///
    /// # Errors
    ///
    /// Names the first such file, statement and line.
    pub fn refuse_transaction_control(&self, up_to: Option<u64>) -> Result<(), Diagnostic> {
        for file in self
            .pending(up_to)
            .into_iter()
            .filter_map(|e| e.file.as_ref())
        {
            if let Some(found) = transaction_control(&file.sql) {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!(
                        "migration {} contains transaction control: {} on line {}",
                        file.raw_version, found.statement, found.line
                    ),
                    "applying migrations",
                )
                .likely_cause("the runner owns the transaction around each migration")
                .next_action("remove that statement from the file; nothing was applied"));
            }
        }
        Ok(())
    }
}

/// Adds to a failure which migrations of the run were already committed.
#[must_use]
pub fn with_committed(mut failure: Diagnostic, committed: &[AppliedMigration]) -> Diagnostic {
    let versions: Vec<&str> = committed
        .iter()
        .map(|migration| migration.version.as_str())
        .collect();
    let committed = match versions[..] {
        [] => "this run committed no earlier migration".to_owned(),
        _ => format!(
            "this run already committed {}, which stay applied",
            versions.join(", ")
        ),
    };
    failure.next_action = Some(match failure.next_action {
        Some(next) => format!("{committed}; {next}"),
        None => committed,
    });
    failure
}

/// Names of files that look like migrations but are not read, because their
/// name does not end in `.sql`, sorted.
///
/// # Errors
///
/// Returns a usage diagnostic when the directory cannot be read.
pub fn ignored(directory: &Path) -> Result<Vec<String>, Diagnostic> {
    let mut names: Vec<String> = directory_paths(directory)?
        .into_iter()
        .filter(|path| {
            let numbered = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.split_once('_'))
                .is_some_and(|(version, _)| {
                    !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit())
                });
            let sql = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("sql"));
            path.is_file() && !is_sql(path) && (numbered || sql)
        })
        .filter_map(|path| {
            path.file_name()
                .map(|name| sanitize_for_display(&name.to_string_lossy()))
        })
        .collect();
    names.sort();
    Ok(names)
}

fn is_sql(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("sql")
}

fn directory_paths(directory: &Path) -> Result<Vec<PathBuf>, Diagnostic> {
    std::fs::read_dir(directory)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect()
        })
        .map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "failed to read migration directory {}: {error}",
                    directory.display()
                ),
                "discovering migrations",
            )
            .likely_cause("the directory does not exist or cannot be read")
            .next_action("pass an existing directory with --dir")
        })
}

/// Discovers and parses every `.sql` file in a directory.
///
/// # Errors
///
/// Returns a usage diagnostic for an unreadable directory, a bad file name, a
/// file over [`MAX_MIGRATION_BYTES`], too many files, or invalid UTF-8.
pub fn discover(directory: &Path) -> Result<Vec<MigrationFile>, Diagnostic> {
    let mut paths = directory_paths(directory)?;
    paths.retain(|path| path.is_file() && is_sql(path));
    paths.sort();
    if paths.len() > MAX_MIGRATIONS {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("more than {MAX_MIGRATIONS} migration files were found"),
            "discovering migrations",
        ));
    }

    let mut files = Vec::new();
    for path in paths {
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("failed to inspect {}: {error}", path.display()),
                "discovering migrations",
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "refusing to follow the migration symlink {}",
                    path.display()
                ),
                "discovering migrations",
            ));
        }
        if metadata.len() as usize > MAX_MIGRATION_BYTES {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "{} is {} bytes, over the {MAX_MIGRATION_BYTES}-byte migration bound",
                    path.display(),
                    metadata.len()
                ),
                "discovering migrations",
            ));
        }
        let (version, raw_version, name) = parse_file_name(&path)?;
        let bytes = std::fs::read(&path).map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("failed to read {}: {error}", path.display()),
                "discovering migrations",
            )
        })?;
        let sql = String::from_utf8(bytes.clone()).map_err(|_| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("{} is not valid UTF-8", path.display()),
                "discovering migrations",
            )
        })?;
        files.push(MigrationFile {
            version,
            raw_version,
            name,
            path,
            sql,
            checksum: checksum(&bytes),
        });
    }
    Ok(files)
}

fn parse_file_name(path: &Path) -> Result<(u64, String, String), Diagnostic> {
    let file_name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    let Some((raw_version, name)) = file_name.split_once('_') else {
        return Err(bad_name(path));
    };
    if raw_version.is_empty() || !raw_version.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(bad_name(path));
    }
    let version: u64 = raw_version.parse().map_err(|_| bad_name(path))?;
    if name.trim().is_empty() {
        return Err(bad_name(path));
    }
    Ok((version, raw_version.to_owned(), name.to_owned()))
}

fn bad_name(path: &Path) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!(
            "migration file {} does not start with a numeric version and a name",
            path.display()
        ),
        "discovering migrations",
    )
    .likely_cause("the file name is not `<version>_<name>.sql`")
    .next_action("rename it, for example `001_create_users.sql`")
}

/// Lowercase SHA-256 of raw bytes.
#[must_use]
pub fn checksum(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

/// A statement that begins or ends a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransactionControl {
    /// The words that open the statement, for example `END`.
    pub statement: &'static str,
    /// One-based line it starts on.
    pub line: usize,
}

/// Finds the first statement that begins or ends a transaction.
///
/// Only the words that open a statement count, so `ON COMMIT DROP` and a column
/// called `release` are not refused. The statements inside a `BEGIN ATOMIC`
/// body belong to the function. SQL is also read as PostgreSQL reads it with
/// `standard_conforming_strings` off.
#[must_use]
pub fn transaction_control(sql: &str) -> Option<TransactionControl> {
    let (start, statement) = control_in(&statements::split(sql))
        .or_else(|| control_in(&statements::legacy_reading(sql)?))?;
    Some(TransactionControl {
        statement,
        line: 1 + sql[..start].matches('\n').count(),
    })
}

fn control_in(statements: &[statements::Statement]) -> Option<(usize, &'static str)> {
    // How many `BEGIN ATOMIC` and `CASE` are open where a statement starts.
    let mut open = 0;
    for statement in statements {
        let words = bare_words(&statement.text);
        let opening: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        if open == 0 {
            let found = match opening[..] {
                ["BEGIN", ..] => Some("BEGIN"),
                ["START", ..] => Some("START TRANSACTION"),
                ["COMMIT", ..] => Some("COMMIT"),
                ["END", ..] => Some("END"),
                ["ROLLBACK", ..] => Some("ROLLBACK"),
                ["ABORT", ..] => Some("ABORT"),
                ["SAVEPOINT", ..] => Some("SAVEPOINT"),
                ["RELEASE", ..] => Some("RELEASE"),
                ["PREPARE", "TRANSACTION", ..] => Some("PREPARE TRANSACTION"),
                _ => None,
            };
            if let Some(found) = found {
                return Some((statement.start + words[0].start, found));
            }
        }
        let routine = matches!(
            opening[..],
            ["CREATE", "FUNCTION" | "PROCEDURE", ..]
                | ["CREATE", "OR", "REPLACE", "FUNCTION" | "PROCEDURE", ..]
        );
        for (index, word) in words.iter().enumerate() {
            let next = words.get(index + 1).map(|word| word.text.as_str());
            match word.text.as_str() {
                "BEGIN" if open == 0 && routine && next == Some("ATOMIC") => open = 1,
                "CASE" if open > 0 && !word.label => open += 1,
                "END" if open > 0 && !word.label => open -= 1,
                _ => {}
            }
        }
    }
    None
}

/// An unquoted word outside parentheses.
struct BareWord {
    /// The word in upper case.
    text: String,
    /// Byte offset in the statement.
    start: usize,
    /// Whether it can only be a name, because it follows `AS` or a dot.
    label: bool,
}

fn bare_words(statement: &str) -> Vec<BareWord> {
    let bytes = statement.as_bytes();
    let mut words: Vec<BareWord> = Vec::new();
    let mut depth = 0usize;
    let mut dot = false;
    let mut i = 0;
    while i < bytes.len() {
        i = match bytes[i] {
            b'-' if bytes.get(i + 1) == Some(&b'-') => statements::skip_line_comment(statement, i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => statements::skip_block_comment(statement, i),
            b'\'' => statements::skip_single_quoted(statement, i),
            b'"' => statements::skip_double_quoted(statement, i),
            b'$' => statements::skip_dollar_quoted(statement, i).max(i + 1),
            byte if is_identifier_start(byte) => {
                let end = unquoted_identifier_end(bytes, i);
                if depth == 0 {
                    let label = dot || words.last().is_some_and(|word| word.text == "AS");
                    words.push(BareWord {
                        text: statement[i..end].to_ascii_uppercase(),
                        start: i,
                        label,
                    });
                }
                dot = false;
                end
            }
            byte => {
                match byte {
                    b'(' => depth += 1,
                    b')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                dot = byte == b'.' || (dot && byte.is_ascii_whitespace());
                i + 1
            }
        };
    }
    words
}

/// Renders the plan as a table.
#[must_use]
pub fn render_status_table(plan: &MigrationPlan) -> String {
    let mut output = ReportText::default();
    output.push_str("VERSION  STATE    NAME\n");
    for entry in &plan.entries {
        let _ = writeln!(
            output,
            "{:<8} {:<8} {}",
            entry.raw_version(),
            entry.state.label(),
            entry.name()
        );
    }
    let pending = plan.pending(None).len();
    if pending == 0 && plan.is_clean() {
        output.push_str("No pending migrations.\n");
    } else if !plan.is_clean() {
        output.push_str("Drift or missing files must be repaired before apply.\n");
    }
    output.into_string()
}

/// Renders the plan as JSON.
///
/// # Errors
///
/// Returns the serializer error, which for this model means a defect.
pub fn render_status_json(plan: &MigrationPlan) -> Result<String, serde_json::Error> {
    render_plan_json(plan, None)
}

/// Renders the plan as JSON without the pending migrations after `up_to`.
///
/// # Errors
///
/// Returns the serializer error, which for this model means a defect.
pub fn render_plan_json(
    plan: &MigrationPlan,
    up_to: Option<u64>,
) -> Result<String, serde_json::Error> {
    #[derive(Serialize)]
    struct Entry<'a> {
        version: &'a str,
        name: &'a str,
        state: MigrationState,
        checksum: Option<&'a str>,
        applied_checksum: Option<&'a str>,
        applied_at: Option<&'a str>,
    }
    #[derive(Serialize)]
    struct Report<'a> {
        version: u32,
        clean: bool,
        applied: usize,
        pending: usize,
        drifted: usize,
        missing: usize,
        entries: Vec<Entry<'a>>,
    }
    let entries = plan
        .entries
        .iter()
        .filter(|entry| {
            entry.state != MigrationState::Pending
                || up_to.is_none_or(|version| entry.version <= version)
        })
        .map(|entry| Entry {
            version: entry.raw_version(),
            name: entry.name(),
            state: entry.state,
            checksum: entry.file.as_ref().map(|file| file.checksum.as_str()),
            applied_checksum: entry.record.as_ref().map(|record| record.checksum.as_str()),
            applied_at: entry
                .record
                .as_ref()
                .map(|record| record.applied_at.as_str()),
        })
        .collect();
    serde_json::to_string_pretty(&Report {
        version: 1,
        clean: plan.is_clean(),
        applied: plan.applied(),
        pending: plan.pending(up_to).len(),
        drifted: plan.drifted().len(),
        missing: plan.missing().len(),
        entries,
    })
}

/// Renders the pending plan as reviewable SQL.
#[must_use]
pub fn render_plan_sql(plan: &MigrationPlan, up_to: Option<u64>) -> String {
    let pending = plan.pending(up_to);
    if pending.is_empty() {
        return "-- No pending migrations.\n".to_owned();
    }
    let mut output = String::new();
    for entry in pending {
        let Some(file) = entry.file.as_ref() else {
            continue;
        };
        output.push_str(&format!(
            "-- ---- {} {} ({}) ----\n",
            file.raw_version,
            sanitize_for_display(&file.name),
            file.checksum
        ));
        output.push_str(file.sql.trim_end());
        if statements::ends_in_line_comment(file.sql.trim_end()) {
            output.push('\n');
        }
        if !file.sql.trim_end().ends_with(';') {
            output.push(';');
        }
        output.push_str("\n\n");
    }
    output
}

/// Renders the pending plan as a table.
#[must_use]
pub fn render_plan_table(plan: &MigrationPlan, up_to: Option<u64>) -> String {
    let pending = plan.pending(up_to);
    if pending.is_empty() {
        return "No pending migrations.\n".to_owned();
    }
    let mut output = String::from("ORDER  VERSION  NAME\n");
    for (index, entry) in pending.iter().enumerate() {
        output.push_str(&format!(
            "{:<6} {:<8} {}\n",
            index + 1,
            entry.raw_version(),
            entry.name()
        ));
    }
    output
}

#[cfg(test)]
mod tests;
