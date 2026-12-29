//! What was run, and the rules about keeping it.
//!
//! A history is the difference between retyping a query and pressing a key, and
//! it is also a file of SQL sitting on a disk. Both facts are taken seriously:
//!
//! - **It stays on this machine.** One file, in the local data directory, owned
//!   by the user and readable only by them on Unix. Nothing is ever sent
//!   anywhere.
//! - **A statement that mentions a credential is never written.** The check is a
//!   word list matched as substrings, plus the redaction every output path uses,
//!   which finds a password inside a connection URI. It is a heuristic rather than a
//!   guarantee, which is exactly why it is not the only control: history can be
//!   turned off in configuration, paused for a session, and cleared.
//! - **Nothing is recorded silently that the user cannot see.** `history list`
//!   prints the file, `history clear` empties it, and `config paths` says where
//!   it is.
//! - **The connection target is redacted before it is written**, using the same
//!   single implementation every other output path uses.
//!
//! The file is JSON Lines: one object per line, appended. That survives a
//! partial write of the last line, which a single JSON document would not, and
//! it can be read by anything.

use crate::config::paths::Paths;
use crate::config::schema::HistoryConfig;
use crate::diagnostics::{Diagnostic, DiagnosticKind, redact_text};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// How many past statements a session keeps in memory for its search.
///
/// The file may be far longer. This is a real bound, enforced when the history
/// is read and again as statements are added, not a limit on what is drawn.
pub const IN_MEMORY_LIMIT: usize = 200;

/// How a recorded statement ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// It succeeded.
    Succeeded,
    /// It failed.
    Failed,
    /// It asked to commit, and PostgreSQL rolled the transaction back.
    RolledBack,
    /// It was cancelled.
    Cancelled,
    /// The connection dropped, so what happened on the server is unknown.
    Unknown,
}

impl Outcome {
    /// The word shown in a listing.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Succeeded => "ok",
            Self::Failed => "failed",
            Self::RolledBack => "rolled back",
            Self::Cancelled => "cancelled",
            Self::Unknown => "unknown",
        }
    }

    /// Reads an outcome from an execution status.
    #[must_use]
    pub const fn from_status(status: &crate::query::ExecutionStatus) -> Self {
        use crate::query::ExecutionStatus as S;
        match status {
            S::Succeeded => Self::Succeeded,
            S::Failed => Self::Failed,
            S::RolledBack => Self::RolledBack,
            S::Cancelled => Self::Cancelled,
            S::ConnectionLost => Self::Unknown,
        }
    }

    /// Parses a CLI or palette status token case-insensitively.
    pub fn parse(raw: &str) -> Result<Self, Diagnostic> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ok" | "succeeded" => Ok(Self::Succeeded),
            "failed" | "error" => Ok(Self::Failed),
            "rolled-back" | "rolled back" => Ok(Self::RolledBack),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            "unknown" => Ok(Self::Unknown),
            _ => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("unknown history status {raw:?}"),
                "filtering statement history by status",
            )
            .next_action("use one of: ok, succeeded, failed, rolled-back, cancelled, unknown")),
        }
    }
}

/// One statement, as it is written to the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// When it ran, in RFC 3339 with an offset, so the file is unambiguous.
    pub at: String,
    /// The connection it ran on, already redacted.
    pub target: String,
    /// The database name.
    pub database: String,
    /// How that connection is classified, for example `production`.
    pub environment: String,
    /// The statement itself.
    pub sql: String,
    /// How it ended.
    pub outcome: Outcome,
    /// How long it took, measured client-side.
    pub elapsed_ms: u64,
}

impl Entry {
    /// Builds an entry, stamping it with the current local time.
    ///
    /// The clock is read here, at the edge, rather than anywhere a decision is
    /// made, so nothing that has to be tested depends on the time of day.
    #[must_use]
    pub fn now(
        target: &str,
        database: &str,
        environment: &str,
        sql: &str,
        outcome: Outcome,
        elapsed: std::time::Duration,
    ) -> Self {
        Self {
            at: chrono::Local::now().to_rfc3339(),
            target: redact_text(target),
            database: database.to_owned(),
            environment: environment.to_owned(),
            sql: sql.trim().to_owned(),
            outcome,
            elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        }
    }

    /// The date and time as a person reads it, without the offset noise.
    #[must_use]
    pub fn when(&self) -> String {
        chrono::DateTime::parse_from_rfc3339(&self.at).map_or_else(
            |_| self.at.clone(),
            |parsed| parsed.format("%Y-%m-%d %H:%M:%S").to_string(),
        )
    }

    /// The statement on one line, for a listing.
    #[must_use]
    pub fn one_line(&self) -> String {
        let collapsed = self.sql.split_whitespace().collect::<Vec<_>>().join(" ");
        crate::query::sanitize_for_display(&collapsed)
    }
}

/// What happened to a statement offered for recording.
///
/// Every reason is named, because "it did not appear in my history" is a
/// question the user is entitled to an answer to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// It was written.
    Written,
    /// History is off in configuration.
    Disabled,
    /// History is paused for this session.
    Paused,
    /// It mentioned a credential, so it was not written.
    LooksLikeACredential,
    /// There was nothing to write.
    Empty,
    /// The file could not be written.
    Failed,
}

impl Recorded {
    /// Whether the statement reached the file.
    #[must_use]
    pub const fn was_written(self) -> bool {
        matches!(self, Self::Written)
    }

    /// A sentence for the interface, when there is something worth saying.
    #[must_use]
    pub const fn note(self) -> Option<&'static str> {
        match self {
            Self::LooksLikeACredential => {
                Some("Not added to history: this statement mentions a credential.")
            }
            Self::Failed => Some("Not added to history: the file could not be written."),
            Self::Written | Self::Disabled | Self::Paused | Self::Empty => None,
        }
    }
}

/// The statement history, and the rules about writing to it.
#[derive(Debug, Clone)]
pub struct History {
    path: PathBuf,
    max_entries: usize,
    enabled: bool,
    paused: bool,
}

impl History {
    /// Opens the history described by the configuration.
    ///
    /// `paused` comes from the session rather than the file: `--no-history` and
    /// the in-client toggle both stop recording without changing what the user
    /// has configured.
    #[must_use]
    pub fn open(paths: &Paths, config: &HistoryConfig, paused: bool) -> Self {
        Self {
            path: paths.history_file.clone(),
            max_entries: config.max_entries,
            enabled: config.enabled,
            paused,
        }
    }

    /// A history rooted at an explicit file, for tests.
    #[must_use]
    pub fn at(path: &Path, max_entries: usize) -> Self {
        Self {
            path: path.to_path_buf(),
            max_entries,
            enabled: true,
            paused: false,
        }
    }

    /// Where the file is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether anything is being recorded at all.
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.enabled && !self.paused
    }

    /// Stops recording for this session without changing the configuration.
    pub const fn pause(&mut self) {
        self.paused = true;
    }

    /// Resumes recording, if configuration allows it at all.
    pub const fn resume(&mut self) {
        self.paused = false;
    }

    /// Whether recording is paused for this session.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Offers a statement to the history.
    ///
    /// Returns why it was not written when it was not, and never fails the
    /// caller's work: a history that cannot be written is reported, but running
    /// a query is not conditional on keeping a record of it.
    pub fn record(&self, entry: &Entry) -> Result<Recorded, Diagnostic> {
        if !self.enabled {
            return Ok(Recorded::Disabled);
        }
        if self.paused {
            return Ok(Recorded::Paused);
        }
        if entry.sql.trim().is_empty() {
            return Ok(Recorded::Empty);
        }
        if refuses(&entry.sql) {
            return Ok(Recorded::LooksLikeACredential);
        }

        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| self.failure("create", &err))?;
        }
        let line = serde_json::to_string(entry).map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                "a history entry could not be encoded",
                "recording a statement in the history",
            )
            .likely_cause(err.to_string())
        })?;

        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // The file holds SQL that was run against real databases. It is the
            // owner's, and nobody else's, from the moment it is created.
            options.mode(0o600);
        }
        let mut file = options
            .open(&self.path)
            .map_err(|err| self.failure("open", &err))?;
        // One write for the line and its end, so that two clients cannot mix them.
        file.write_all(format!("{line}\n").as_bytes())
            .map_err(|err| self.failure("write to", &err))?;

        self.prune()?;
        Ok(Recorded::Written)
    }

    /// Every entry, oldest first.
    ///
    /// A line that cannot be parsed is skipped rather than failing the read: a
    /// history damaged by a crash or by a hand edit should still give back the
    /// statements that survived.
    pub fn entries(&self) -> Result<Vec<Entry>, Diagnostic> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(self.failure("read", &err)),
        };
        Ok(text
            .lines()
            .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
            .collect())
    }

    /// The most recent entries, newest first.
    pub fn recent(&self, limit: usize) -> Result<Vec<Entry>, Diagnostic> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(self.failure("read", &err)),
        };
        Ok(text
            .lines()
            .rev()
            .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
            .take(limit)
            .collect())
    }

    /// Returns entries matching `filter`, newest first, bounded by [`MAX_HISTORY_QUERY_LIMIT`].
    ///
    /// Re-applies [`mentions_a_credential`] filtering and [`redact_text`] on read.
    pub fn search(&self, filter: &HistoryFilter) -> Result<Vec<Entry>, Diagnostic> {
        let cap = filter.limit.min(MAX_HISTORY_QUERY_LIMIT);
        let mut entries = self.entries()?;
        entries.reverse();
        let matched = entries
            .iter()
            .filter_map(sanitized_entry)
            .filter(|entry| filter_matches(entry, filter))
            .take(cap)
            .collect();
        Ok(matched)
    }

    /// Empties the history, removing the file entirely.
    pub fn clear(&self) -> Result<(), Diagnostic> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(self.failure("remove", &err)),
        }
    }

    /// Keeps the file to its configured length, newest kept.
    ///
    /// Fast paths avoid JSON parsing when raw line count is already within the
    /// bound, and validate/slice raw JSONL lines from the end without
    /// deserializing or re-serializing kept entries when trimming is needed.
    fn prune(&self) -> Result<(), Diagnostic> {
        if self.max_entries == 0 {
            return Ok(());
        }
        let raw = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(self.failure("read", &err)),
        };
        let raw_lines: Vec<&[u8]> = raw
            .split(|&byte| byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
            .filter(|line| !line.is_empty())
            .collect();
        if raw_lines.len() <= self.max_entries {
            return Ok(());
        }

        // Scan from the newest line backwards, validating exact `Entry` JSON
        // shape without heap-allocating its string fields. Stop as soon as we
        // know more than `max_entries` valid lines exist.
        let mut kept_rev: Vec<&[u8]> = Vec::with_capacity(self.max_entries);
        let mut has_excess = false;
        for &line in raw_lines.iter().rev() {
            if serde_json::from_slice::<EntryShape>(line).is_ok() {
                if kept_rev.len() < self.max_entries {
                    kept_rev.push(line);
                } else {
                    has_excess = true;
                    break;
                }
            }
        }
        if !has_excess {
            return Ok(());
        }

        let total_bytes: usize = kept_rev.iter().map(|line| line.len() + 1).sum();
        let mut output = Vec::with_capacity(total_bytes);
        for line in kept_rev.iter().rev() {
            output.extend_from_slice(line);
            output.push(b'\n');
        }
        // Written through a temporary file and renamed, so an interruption
        // leaves the old history rather than half of a new one.
        crate::platform::write_atomic(&self.path, &output)
            .map_err(|err| self.failure("rewrite", &err))?;
        Ok(())
    }

    fn failure(&self, verb: &str, error: &std::io::Error) -> Diagnostic {
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("could not {verb} {}", self.path.display()),
            "using the statement history",
        )
        .likely_cause(error.to_string())
        .next_action("check the directory's permissions, or set history.enabled = false")
    }
}

/// Words that stop a statement being written to disk.
///
/// Short and blunt on purpose. A statement about a `tokens` table is a small
/// loss; a password in a file that outlives the session is not.
const CREDENTIAL_WORDS: &[&str] = &[
    "apikey",
    "api_key",
    "credential",
    "credentials",
    "passphrase",
    "passwd",
    "password",
    "private_key",
    "pwd",
    "secret",
    "token",
];

/// Whether a statement mentions a credential and so must not be recorded.
///
/// The match is on substrings, so `password_hash`, `access_token` and
/// `user_secret` are all caught. That over-refuses: a query about a
/// `tokens_used` column is not recorded either. The trade is deliberate and one
/// way round only - a missing history entry costs a retype, and a password in a
/// file that outlives the session costs considerably more.
///
/// This is a heuristic and is documented as one, which is exactly why it is not
/// the only control: history can be disabled, paused and cleared.
#[must_use]
pub fn mentions_a_credential(sql: &str) -> bool {
    let lowered = sql.to_lowercase();
    CREDENTIAL_WORDS.iter().any(|word| lowered.contains(word))
}

/// Whether the history never writes this statement, because of a credential.
///
/// The words alone would miss a password inside a URI, as in the CONNECTION of
/// a subscription or an argument of dblink.
pub(crate) fn refuses(sql: &str) -> bool {
    mentions_a_credential(sql) || redact_text(sql) != sql
}

/// Maximum number of history entries returned by a single offline search or
/// export query.
pub const MAX_HISTORY_QUERY_LIMIT: usize = 10_000;

/// Supported output formats for offline history export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryExportFormat {
    /// One JSON object per line (`history.jsonl` shape).
    Jsonl,
    /// RFC 4180 CSV with header row.
    Csv,
    /// Plain SQL script with metadata header comments.
    Sql,
}

impl HistoryExportFormat {
    /// Parses a CLI format flag (`jsonl`, `csv`, or `sql`).
    pub fn parse(raw: &str) -> Result<Self, Diagnostic> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "jsonl" | "ndjson" | "json" => Ok(Self::Jsonl),
            "csv" => Ok(Self::Csv),
            "sql" => Ok(Self::Sql),
            _ => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("unsupported history export format {raw:?}"),
                "choosing a history export format",
            )
            .next_action("use one of: jsonl, csv, sql")),
        }
    }
}

/// Filter criteria for searching or exporting local history offline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryFilter {
    /// Case-insensitive substring filter over SQL, target, or database.
    pub query: Option<String>,
    /// Exact case-insensitive database name filter.
    pub database: Option<String>,
    /// Exact case-insensitive environment classification filter.
    pub environment: Option<String>,
    /// Execution outcome filter.
    pub outcome: Option<Outcome>,
    /// Lower-bound UTC timestamp (inclusive).
    pub since: Option<chrono::DateTime<chrono::Utc>>,
    /// Maximum number of matching entries to return (newest first).
    pub limit: usize,
}

impl Default for HistoryFilter {
    fn default() -> Self {
        Self {
            query: None,
            database: None,
            environment: None,
            outcome: None,
            since: None,
            limit: MAX_HISTORY_QUERY_LIMIT,
        }
    }
}

/// Aggregated statistics computed over local history entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryStats {
    /// Total matching entries analyzed.
    pub total: usize,
    /// Number of entries ending in `ok` / `succeeded`.
    pub succeeded: usize,
    /// Number of entries ending in `failed`.
    pub failed: usize,
    /// Number of entries ending in `rolled back`.
    #[serde(default)]
    pub rolled_back: usize,
    /// Number of entries ending in `cancelled`.
    pub cancelled: usize,
    /// Number of entries ending in `unknown`.
    pub unknown: usize,
    /// Entry counts grouped by database name.
    pub by_database: std::collections::BTreeMap<String, usize>,
    /// Entry counts grouped by environment classification.
    pub by_environment: std::collections::BTreeMap<String, usize>,
    /// Median observed client duration in milliseconds.
    pub median_elapsed_ms: Option<u64>,
    /// 95th-percentile observed client duration in milliseconds.
    pub p95_elapsed_ms: Option<u64>,
    /// Maximum observed client duration in milliseconds.
    pub max_elapsed_ms: Option<u64>,
}

impl HistoryStats {
    /// Computes deterministic outcome, target, and latency percentiles over `entries`.
    #[must_use]
    pub fn compute(entries: &[Entry]) -> Self {
        let mut stats = Self {
            total: 0,
            succeeded: 0,
            failed: 0,
            rolled_back: 0,
            cancelled: 0,
            unknown: 0,
            by_database: std::collections::BTreeMap::new(),
            by_environment: std::collections::BTreeMap::new(),
            median_elapsed_ms: None,
            p95_elapsed_ms: None,
            max_elapsed_ms: None,
        };
        let mut latencies = Vec::with_capacity(entries.len());
        for entry in entries {
            if mentions_a_credential(&entry.sql) {
                continue;
            }
            stats.total += 1;
            match entry.outcome {
                Outcome::Succeeded => stats.succeeded += 1,
                Outcome::Failed => stats.failed += 1,
                Outcome::RolledBack => stats.rolled_back += 1,
                Outcome::Cancelled => stats.cancelled += 1,
                Outcome::Unknown => stats.unknown += 1,
            }
            let db_key = if entry.database.is_empty() {
                "(none)".to_owned()
            } else {
                entry.database.clone()
            };
            *stats.by_database.entry(db_key).or_insert(0) += 1;
            let env_key = if entry.environment.is_empty() {
                "(none)".to_owned()
            } else {
                entry.environment.clone()
            };
            *stats.by_environment.entry(env_key).or_insert(0) += 1;
            latencies.push(entry.elapsed_ms);
        }
        if !latencies.is_empty() {
            latencies.sort_unstable();
            let len = latencies.len();
            stats.max_elapsed_ms = latencies.last().copied();
            let lower = latencies[(len - 1) / 2];
            let upper = latencies[len / 2];
            stats.median_elapsed_ms = Some(lower.midpoint(upper));
            let p95_idx = ((len * 95).div_ceil(100)).saturating_sub(1).min(len - 1);
            stats.p95_elapsed_ms = Some(latencies[p95_idx]);
        }
        stats
    }
}

/// Parses an RFC 3339 timestamp or `YYYY-MM-DD` UTC date for `--since`.
pub fn parse_since_timestamp(raw: &str) -> Result<chrono::DateTime<chrono::Utc>, Diagnostic> {
    let trimmed = raw.trim();
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Ok(parsed.with_timezone(&chrono::Utc));
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        && let Some(dt) = date.and_hms_opt(0, 0, 0)
    {
        return Ok(dt.and_utc());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        format!("invalid --since timestamp {raw:?}"),
        "parsing history time filter",
    )
    .next_action("provide an RFC 3339 timestamp (2026-11-28T00:00:00Z) or date (2026-11-28)"))
}

fn sanitized_entry(entry: &Entry) -> Option<Entry> {
    if mentions_a_credential(&entry.sql) {
        return None;
    }
    Some(Entry {
        at: entry.at.clone(),
        target: redact_text(&entry.target),
        database: entry.database.clone(),
        environment: entry.environment.clone(),
        sql: redact_text(&entry.sql),
        outcome: entry.outcome,
        elapsed_ms: entry.elapsed_ms,
    })
}

fn filter_matches(entry: &Entry, filter: &HistoryFilter) -> bool {
    if let Some(db) = filter
        .database
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !entry.database.eq_ignore_ascii_case(db)
    {
        return false;
    }
    if let Some(env) = filter
        .environment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !entry.environment.eq_ignore_ascii_case(env)
    {
        return false;
    }
    if let Some(outcome) = filter.outcome
        && entry.outcome != outcome
    {
        return false;
    }
    if let Some(since) = filter.since {
        let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(&entry.at) else {
            return false;
        };
        if parsed.with_timezone(&chrono::Utc) < since {
            return false;
        }
    }
    if let Some(needle) = filter
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let needle_lower = needle.to_lowercase();
        let matched = entry.sql.to_lowercase().contains(&needle_lower)
            || entry.target.to_lowercase().contains(&needle_lower)
            || entry.database.to_lowercase().contains(&needle_lower);
        if !matched {
            return false;
        }
    }
    true
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

/// `sql` as a script needs it: ended by its `;`, so that the next entry does not
/// become part of it. An entry that would take in the rest of the file, such as one
/// that never closes a quote, is written as a comment.
fn closed_sql(sql: &str) -> String {
    use crate::query::statements;
    const NEXT: &str = "SELECT 1";
    let closed = match statements::split(sql).last() {
        Some(last) if !last.terminated => statements::terminated(sql, "\n"),
        _ => sql.to_owned(),
    };
    let next_stands_alone = statements::split(&format!("{closed}\n;{NEXT}"))
        .last()
        .is_some_and(|last| last.start == closed.len() + "\n;".len());
    if next_stands_alone && !psql_reads_on(sql) {
        return closed;
    }
    let mut out = String::from("-- Not to be run, because it would take in what follows:");
    for line in statements::lines(sql) {
        out.push_str("\n-- ");
        out.push_str(line);
    }
    out
}

/// Whether `psql` would take what follows `sql` for a part of it where the server
/// would not. An open parenthesis keeps a `;` from ending a statement, a backslash
/// starts one of its own commands, and `COPY ... FROM STDIN` reads the rest as rows.
fn psql_reads_on(sql: &str) -> bool {
    use crate::query::lexer::{Kind, lexemes};
    let mut open = 0usize;
    let mut copy = false;
    let mut before = "";
    for piece in lexemes(sql) {
        let text = &sql[piece.start..piece.end];
        match piece.kind {
            Kind::Space | Kind::LineComment | Kind::BlockComment => continue,
            Kind::Symbol => match text {
                "(" => open += 1,
                ")" => open = open.saturating_sub(1),
                "\\" => return true,
                _ => {}
            },
            Kind::Word if matches!(before, "" | ";") => copy = text.eq_ignore_ascii_case("copy"),
            Kind::Word
                if copy
                    && before.eq_ignore_ascii_case("from")
                    && text.eq_ignore_ascii_case("stdin") =>
            {
                return true;
            }
            _ => {}
        }
        before = text;
    }
    open > 0
}

/// Formats sanitized history entries for offline export.
///
/// Re-applies [`mentions_a_credential`] filtering and [`redact_text`] defense-in-depth.
pub fn format_history_export(
    entries: &[Entry],
    format: HistoryExportFormat,
) -> Result<Vec<u8>, Diagnostic> {
    let mut out = String::new();
    match format {
        HistoryExportFormat::Jsonl => {
            for entry in entries.iter().filter_map(sanitized_entry) {
                let line = serde_json::to_string(&entry).map_err(|err| {
                    Diagnostic::new(
                        DiagnosticKind::Internal,
                        "a history entry could not be encoded as JSON",
                        "exporting statement history",
                    )
                    .likely_cause(err.to_string())
                })?;
                out.push_str(&line);
                out.push('\n');
            }
        }
        HistoryExportFormat::Csv => {
            out.push_str("at,target,database,environment,outcome,elapsed_ms,sql\n");
            for entry in entries.iter().filter_map(sanitized_entry) {
                out.push_str(&csv_escape(&entry.at));
                out.push(',');
                out.push_str(&csv_escape(&entry.target));
                out.push(',');
                out.push_str(&csv_escape(&entry.database));
                out.push(',');
                out.push_str(&csv_escape(&entry.environment));
                out.push(',');
                out.push_str(entry.outcome.label());
                out.push(',');
                out.push_str(&entry.elapsed_ms.to_string());
                out.push(',');
                out.push_str(&csv_escape(&entry.sql));
                out.push('\n');
            }
        }
        HistoryExportFormat::Sql => {
            out.push_str("-- Ignatius local history export (offline)\n");
            for entry in entries.iter().filter_map(sanitized_entry) {
                let target_line = entry.target.replace(['\r', '\n'], " ");
                let db_line = entry.database.replace(['\r', '\n'], " ");
                out.push_str(&format!(
                    "-- [{}] {} | {} | {} | {} ms\n",
                    entry.when(),
                    target_line,
                    db_line,
                    entry.outcome.label(),
                    entry.elapsed_ms
                ));
                out.push_str(&closed_sql(entry.sql.trim_end()));
                out.push_str("\n\n");
            }
        }
    }
    Ok(out.into_bytes())
}

/// Zero-allocation validator for JSON string fields inside [`EntryShape`].
struct JsonString;

impl<'de> Deserialize<'de> for JsonString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = JsonString;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a JSON string")
            }

            fn visit_str<E>(self, _value: &str) -> Result<Self::Value, E> {
                Ok(JsonString)
            }

            fn visit_string<E>(self, _value: String) -> Result<Self::Value, E> {
                Ok(JsonString)
            }
        }

        deserializer.deserialize_str(Visitor)
    }
}

/// Allocation-free mirror of [`Entry`] used by [`History::prune`] to validate
/// JSONL lines without cloning strings or re-serializing kept lines.
#[derive(Deserialize)]
struct EntryShape {
    #[serde(rename = "at")]
    _at: JsonString,
    #[serde(rename = "target")]
    _target: JsonString,
    #[serde(rename = "database")]
    _database: JsonString,
    #[serde(rename = "environment")]
    _environment: JsonString,
    #[serde(rename = "sql")]
    _sql: JsonString,
    #[serde(rename = "outcome")]
    _outcome: Outcome,
    #[serde(rename = "elapsed_ms")]
    _elapsed_ms: u64,
}

#[cfg(test)]
mod tests;
