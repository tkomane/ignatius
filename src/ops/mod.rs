//! Domain engine for asynchronous LISTEN/NOTIFY monitoring and guarded maintenance operations (`033-listen-notify-and-maintenance-ops`).
//!
//! Provides pure models for PostgreSQL pub/sub messaging, vacuum/analyze/reindex maintenance SQL
//! synthesis, lock level risk assessment, and live progress reporting telemetry.

#[cfg(test)]
mod tests;

use crate::query::identifiers::{parse_object_name, quote_identifier};
use crate::query::value::ReportText;
use serde::{Deserialize, Serialize};

/// An asynchronous pub/sub event received from PostgreSQL via `LISTEN`/`NOTIFY`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PubSubNotification {
    /// Formatted UTC timestamp when the notification arrived.
    pub timestamp: String,
    /// Channel topic name.
    pub channel: String,
    /// Process ID (PID) of the server backend that dispatched `NOTIFY`.
    pub sender_pid: u32,
    /// Notification payload string (text or JSON).
    pub payload: String,
}

/// What arrived on a connection and was not taken yet, up to a limit.
///
/// Beyond the limit the oldest gives way to the newest. What gives way is
/// counted, so that a reader can say that something is missing.
#[derive(Debug)]
pub struct NotificationQueue {
    waiting: std::collections::VecDeque<PubSubNotification>,
    limit: usize,
    dropped: u64,
    /// How many ever arrived. The last one waiting has this number.
    arrived: u64,
}

/// What is waiting in a [`NotificationQueue`], which keeps it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NotificationLog {
    /// The notifications, oldest first.
    pub events: Vec<PubSubNotification>,
    /// How many older ones were dropped.
    pub dropped: u64,
    /// The number of the last one, for [`NotificationQueue::forget`].
    pub through: u64,
}

/// What [`NotificationQueue::take`] hands over.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TakenNotifications {
    /// The notifications, oldest first.
    pub events: Vec<PubSubNotification>,
    /// How many arrived before these and were dropped since the last take.
    pub dropped: u64,
}

impl NotificationQueue {
    /// An empty queue that keeps the newest `limit` notifications.
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        Self {
            waiting: std::collections::VecDeque::new(),
            limit,
            dropped: 0,
            arrived: 0,
        }
    }

    /// Changes how many are kept. What is over the new limit is dropped.
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        self.drop_oldest();
    }

    /// Adds the newest notification.
    pub fn push(&mut self, event: PubSubNotification) {
        self.arrived = self.arrived.saturating_add(1);
        self.waiting.push_back(event);
        self.drop_oldest();
    }

    fn drop_oldest(&mut self) {
        while self.waiting.len() > self.limit {
            self.waiting.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    /// A copy of what is waiting, which stays in the queue.
    #[must_use]
    pub fn waiting(&self) -> Vec<PubSubNotification> {
        self.waiting.iter().cloned().collect()
    }

    /// A copy of what is waiting, with what a reader needs to forget it.
    #[must_use]
    pub fn log(&self) -> NotificationLog {
        NotificationLog {
            events: self.waiting(),
            dropped: self.dropped,
            through: self.arrived,
        }
    }

    /// Drops what a reader has seen, up to and with the number `through`. What
    /// arrived later stays.
    pub fn forget(&mut self, through: u64) {
        let gone = self.arrived - self.waiting.len() as u64;
        self.dropped = self.dropped.min(gone.saturating_sub(through));
        let seen = usize::try_from(through.saturating_sub(gone)).unwrap_or(usize::MAX);
        self.waiting.drain(..seen.min(self.waiting.len()));
    }

    /// Empties the queue and starts a new count of what was dropped.
    pub fn take(&mut self) -> TakenNotifications {
        TakenNotifications {
            events: std::mem::take(&mut self.waiting).into(),
            dropped: std::mem::take(&mut self.dropped),
        }
    }
}

/// A pub/sub channel being actively monitored or available for listening.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationChannel {
    /// Channel name.
    pub name: String,
    /// Whether the channel currently has an active `LISTEN` subscription.
    pub active: bool,
    /// Number of notifications received on this channel during the session.
    pub message_count: usize,
}

/// Reindex operation scope level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReindexScope {
    /// Reindex a single table.
    Table,
    /// Reindex a single index.
    Index,
    /// Reindex an entire schema.
    Schema,
    /// Reindex the current database.
    Database,
}

/// The specific database maintenance command to perform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MaintenanceKind {
    /// Table garbage collection and space reclamation (`VACUUM`).
    Vacuum {
        /// Whether to rewrite the entire relation on disk to reclaim maximum space (`FULL`).
        full: bool,
        /// Whether to freeze transaction IDs (`FREEZE`).
        freeze: bool,
        /// Whether to print progress details and dead tuple statistics (`VERBOSE`).
        verbose: bool,
        /// Whether to update optimizer table statistics during vacuum (`ANALYZE`).
        analyze: bool,
    },
    /// Optimizer query statistics collection (`ANALYZE`).
    Analyze {
        /// Whether to print progress details (`VERBOSE`).
        verbose: bool,
    },
    /// Index rebuild to eliminate btree bloat and fragmentation (`REINDEX`).
    Reindex {
        /// Whether to build the new index without locking out concurrent writes (`CONCURRENTLY`).
        concurrently: bool,
        /// Scope of the reindex operation.
        scope: ReindexScope,
    },
    /// Cluster table according to an index (`CLUSTER`).
    Cluster {
        /// Whether to print progress details (`VERBOSE`).
        verbose: bool,
    },
}

impl MaintenanceKind {
    /// Whether a production target must confirm this operation first.
    ///
    /// True for the operations whose `AccessExclusiveLock` can make readers
    /// wait: `VACUUM FULL` and `CLUSTER` on the table, and `REINDEX` without
    /// `CONCURRENTLY` on each index it rebuilds. The CLI, the workbench and
    /// `Session::execute_maintenance` all ask here.
    #[must_use]
    pub const fn needs_production_confirmation(&self) -> bool {
        match self {
            Self::Vacuum { full, .. } => *full,
            Self::Reindex { concurrently, .. } => !*concurrently,
            Self::Cluster { .. } => true,
            Self::Analyze { .. } => false,
        }
    }

    /// Returns the primary SQL keyword command name.
    #[must_use]
    pub const fn command_name(&self) -> &'static str {
        match self {
            Self::Vacuum { .. } => "VACUUM",
            Self::Analyze { .. } => "ANALYZE",
            Self::Reindex { .. } => "REINDEX",
            Self::Cluster { .. } => "CLUSTER",
        }
    }

    /// Returns human-readable operation summary with options.
    #[must_use]
    pub fn display_name(&self) -> String {
        match self {
            Self::Vacuum {
                full,
                freeze,
                verbose,
                analyze,
            } => {
                let mut parts = Vec::new();
                if *full {
                    parts.push("FULL");
                }
                if *freeze {
                    parts.push("FREEZE");
                }
                if *verbose {
                    parts.push("VERBOSE");
                }
                if *analyze {
                    parts.push("ANALYZE");
                }
                if parts.is_empty() {
                    "VACUUM".to_owned()
                } else {
                    format!("VACUUM ({})", parts.join(", "))
                }
            }
            Self::Analyze { verbose } => {
                if *verbose {
                    "ANALYZE (VERBOSE)".to_owned()
                } else {
                    "ANALYZE".to_owned()
                }
            }
            Self::Reindex {
                concurrently,
                scope,
            } => {
                let scope_name = match scope {
                    ReindexScope::Table => "TABLE",
                    ReindexScope::Index => "INDEX",
                    ReindexScope::Schema => "SCHEMA",
                    ReindexScope::Database => "DATABASE",
                };
                if *concurrently {
                    format!("REINDEX {scope_name} CONCURRENTLY")
                } else {
                    format!("REINDEX {scope_name}")
                }
            }
            Self::Cluster { verbose } => {
                if *verbose {
                    "CLUSTER (VERBOSE)".to_owned()
                } else {
                    "CLUSTER".to_owned()
                }
            }
        }
    }
}

/// Execution options for a database maintenance task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaintenanceOptions {
    /// Kind of maintenance operation.
    pub kind: MaintenanceKind,
    /// Target relation or identifier (e.g. `"public"."orders"`), or None for entire database.
    pub target: Option<String>,
    /// Whether the user confirmed this operation for a production target. The
    /// session refuses one that needs it and does not have it.
    pub confirm_production: bool,
}

/// What the maintenance screen will work on.
///
/// The whole database is a choice of its own. An empty name must never mean it,
/// or clearing a field would turn one locked table into all of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MaintenanceTarget {
    /// Nothing is chosen, so nothing can run.
    #[default]
    Unset,
    /// The connected database, as each command reads having no table name.
    Database,
    /// One relation, written as `name` or `schema.name`.
    Relation(String),
}

/// The server-side time limits on a maintenance run, as PostgreSQL reports them
/// on the session that will run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenanceLimits {
    /// `statement_timeout`, where `0` means none.
    pub statement_timeout: String,
    /// `lock_timeout`, where `0` means none.
    pub lock_timeout: String,
    /// `transaction_timeout`, which PostgreSQL has from version 17.
    pub transaction_timeout: Option<String>,
}

impl MaintenanceLimits {
    /// The limits in words. `transaction_timeout` is named only when it is set,
    /// because reaching it closes the connection as well.
    #[must_use]
    pub fn describe(&self) -> String {
        let value = |setting: &str| match setting {
            "0" => "none".to_owned(),
            other => other.to_owned(),
        };
        let mut text = format!(
            "statement_timeout {}, lock_timeout {}",
            value(&self.statement_timeout),
            value(&self.lock_timeout)
        );
        if let Some(limit) = self.transaction_timeout.as_deref().filter(|&t| t != "0") {
            text.push_str(&format!(", transaction_timeout {limit}"));
        }
        text
    }
}

/// Live progress telemetry entry reported from `pg_stat_progress_*` system views.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaintenanceProgressEntry {
    /// Server backend process ID.
    pub pid: u32,
    /// Database name.
    pub datname: String,
    /// Relation / table name being processed.
    pub relname: Option<String>,
    /// Command being executed (`VACUUM`, `CREATE INDEX`, `CLUSTER`).
    pub command: String,
    /// Current execution phase. `None` when PostgreSQL hides it, as it does for
    /// an operation of another role.
    pub phase: Option<String>,
    /// Total number of heap blocks to process.
    pub heap_blks_total: Option<i64>,
    /// Heap blocks already scanned.
    pub heap_blks_scanned: Option<i64>,
    /// Heap blocks already vacuumed.
    pub heap_blks_vacuumed: Option<i64>,
    /// Number of index vacuum passes completed.
    pub index_vacuum_count: Option<i64>,
    /// Computed progress percentage if total blocks is non-zero.
    pub percent: Option<f64>,
}

impl MaintenanceProgressEntry {
    /// The phase, or `unknown` when PostgreSQL hides it.
    #[must_use]
    pub fn phase_label(&self) -> &str {
        self.phase.as_deref().unwrap_or("unknown")
    }
}

/// Result summary of an executed maintenance operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaintenanceResult {
    /// Executed SQL command string.
    pub executed_sql: String,
    /// Whether the command succeeded.
    pub success: bool,
    /// Elapsed execution duration in milliseconds.
    pub elapsed_ms: f64,
    /// Notices and verbal diagnostics emitted by PostgreSQL.
    pub notices: Vec<String>,
    /// Optional status or error message.
    pub message: String,
}

/// What PostgreSQL did with a maintenance command that it did not refuse.
///
/// `VACUUM` and `ANALYZE` on a table that the role may not maintain, or on a
/// view, end without an error: the only sign is a warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceOutcome {
    /// No warning came.
    Done,
    /// A warning came that does not say a table was skipped.
    Warned,
    /// The command covered many tables and left some out.
    SomeSkipped,
    /// The table that was named was skipped, or a partition of it.
    TargetSkipped,
}

impl MaintenanceOutcome {
    /// Reads the outcome from the warnings of the command.
    ///
    /// The word is looked for in English. In another language of `lc_messages`
    /// a skip counts as a warning, which still never reads as done.
    #[must_use]
    pub fn read(options: &MaintenanceOptions, notices: &[crate::query::Notice]) -> Self {
        let mut warnings = notices
            .iter()
            // The severity can be translated. Class 01 of SQLSTATE cannot.
            .filter(|notice| {
                notice.severity == "WARNING"
                    || notice
                        .code
                        .as_deref()
                        .is_some_and(|code| code.starts_with("01"))
            })
            .peekable();
        if warnings.peek().is_none() {
            return Self::Done;
        }
        if !warnings.any(|notice| notice.message.contains("skipping")) {
            return Self::Warned;
        }
        let names_one = options.target.is_some()
            && !matches!(
                options.kind,
                MaintenanceKind::Reindex {
                    scope: ReindexScope::Schema | ReindexScope::Database,
                    ..
                }
            );
        if names_one {
            Self::TargetSkipped
        } else {
            Self::SomeSkipped
        }
    }

    /// The sentence that reports it. The warnings themselves are shown beside it.
    #[must_use]
    pub fn message(self, elapsed_ms: f64) -> String {
        match self {
            Self::Done => format!("Maintenance completed successfully in {elapsed_ms:.2} ms"),
            Self::Warned => {
                format!("Maintenance ended in {elapsed_ms:.2} ms with a warning from PostgreSQL")
            }
            Self::SomeSkipped => format!(
                "Maintenance ended in {elapsed_ms:.2} ms, but PostgreSQL skipped some tables; its warnings name them"
            ),
            Self::TargetSkipped => {
                "PostgreSQL skipped this table or a part of it; its warning says why".to_owned()
            }
        }
    }
}

/// Estimates the table lock severity required by the maintenance operation.
#[must_use]
pub fn estimate_maintenance_lock_level(kind: &MaintenanceKind) -> &'static str {
    match kind {
        MaintenanceKind::Vacuum { full: true, .. } => {
            "AccessExclusiveLock (Locks reads and writes)"
        }
        MaintenanceKind::Vacuum { .. } => {
            "ShareUpdateExclusiveLock (Allows concurrent reads and writes)"
        }
        MaintenanceKind::Analyze { .. } => {
            "ShareUpdateExclusiveLock (Allows concurrent reads and writes)"
        }
        MaintenanceKind::Reindex {
            concurrently: true, ..
        } => "ShareUpdateExclusiveLock (Allows concurrent reads and writes)",
        MaintenanceKind::Reindex {
            concurrently: false,
            ..
        } => "AccessExclusiveLock (Locks reads and writes)",
        MaintenanceKind::Cluster { .. } => "AccessExclusiveLock (Locks reads and writes)",
    }
}

/// Builds the SQL statement for a database maintenance task.
///
/// # Errors
/// Returns an error string if a mandatory target is omitted, or a relation target
/// is not a readable `name` or `schema.name`.
pub fn build_maintenance_sql(opts: &MaintenanceOptions) -> Result<String, String> {
    match &opts.kind {
        MaintenanceKind::Vacuum {
            full,
            freeze,
            verbose,
            analyze,
        } => {
            let mut flags = Vec::new();
            if *full {
                flags.push("FULL");
            }
            if *freeze {
                flags.push("FREEZE");
            }
            if *verbose {
                flags.push("VERBOSE");
            }
            if *analyze {
                flags.push("ANALYZE");
            }

            let opt_clause = if flags.is_empty() {
                String::new()
            } else {
                format!(" ({})", flags.join(", "))
            };

            if let Some(target) = &opts.target {
                let quoted_target = quote_relation_target(target)?;
                Ok(format!("VACUUM{opt_clause} {quoted_target};"))
            } else {
                Ok(format!("VACUUM{opt_clause};"))
            }
        }
        MaintenanceKind::Analyze { verbose } => {
            let opt_clause = if *verbose { " (VERBOSE)" } else { "" };
            if let Some(target) = &opts.target {
                let quoted_target = quote_relation_target(target)?;
                Ok(format!("ANALYZE{opt_clause} {quoted_target};"))
            } else {
                Ok(format!("ANALYZE{opt_clause};"))
            }
        }
        MaintenanceKind::Reindex {
            concurrently,
            scope,
        } => {
            let conc_clause = if *concurrently { " CONCURRENTLY" } else { "" };
            match scope {
                ReindexScope::Table => {
                    let target = opts
                        .target
                        .as_ref()
                        .ok_or_else(|| "reindex table requires a target table name".to_string())?;
                    Ok(format!(
                        "REINDEX TABLE{conc_clause} {};",
                        quote_relation_target(target)?
                    ))
                }
                ReindexScope::Index => {
                    let target = opts
                        .target
                        .as_ref()
                        .ok_or_else(|| "reindex index requires a target index name".to_string())?;
                    Ok(format!(
                        "REINDEX INDEX{conc_clause} {};",
                        quote_relation_target(target)?
                    ))
                }
                ReindexScope::Schema => {
                    let target = opts.target.as_ref().ok_or_else(|| {
                        "reindex schema requires a target schema name".to_string()
                    })?;
                    Ok(format!(
                        "REINDEX SCHEMA{conc_clause} {};",
                        quote_name(target)
                    ))
                }
                // PostgreSQL 14 and 15 require the name, and no version takes an
                // expression there, so the session fills it in from the server.
                ReindexScope::Database => {
                    let target = opts.target.as_ref().ok_or_else(|| {
                        "reindex database requires the connected database name".to_string()
                    })?;
                    Ok(format!(
                        "REINDEX DATABASE{conc_clause} {};",
                        quote_name(target)
                    ))
                }
            }
        }
        MaintenanceKind::Cluster { verbose } => {
            let opt_clause = if *verbose { " (VERBOSE)" } else { "" };
            if let Some(target) = &opts.target {
                Ok(format!(
                    "CLUSTER{opt_clause} {};",
                    quote_relation_target(target)?
                ))
            } else {
                Ok(format!("CLUSTER{opt_clause};"))
            }
        }
    }
}

/// Safely quotes a relation name (e.g. `public.orders` -> `"public"."orders"`).
///
/// # Errors
/// Returns an error string when a quoted part is malformed or a part is empty.
pub fn quote_relation_target(raw: &str) -> Result<String, String> {
    let (schema, name) =
        parse_object_name(raw).map_err(|e| format!("cannot read the relation name {raw}: {e}"))?;
    Ok(match schema {
        Some(schema) => format!("{}.{}", quote_identifier(&schema), quote_identifier(&name)),
        None => quote_identifier(&name),
    })
}

/// Quotes `raw`, which may already be written as a quoted identifier. Anything
/// else, including a stray `"`, is part of the name itself.
fn quote_name(raw: &str) -> String {
    let written = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .filter(|inner| !inner.replace("\"\"", "").contains('"'));
    quote_identifier(&written.map_or_else(|| raw.to_owned(), |inner| inner.replace("\"\"", "\"")))
}

/// Builds a `LISTEN <channel>;` SQL statement.
#[must_use]
pub fn build_listen_sql(channel: &str) -> String {
    format!("LISTEN {};", quote_name(channel))
}

/// Builds an `UNLISTEN <channel>;` SQL statement.
#[must_use]
pub fn build_unlisten_sql(channel: &str) -> String {
    if channel == "*" {
        "UNLISTEN *;".to_string()
    } else {
        format!("UNLISTEN {};", quote_name(channel))
    }
}

/// Builds a `NOTIFY <channel>, '<payload>';` SQL statement.
#[must_use]
pub fn build_notify_sql(channel: &str, payload: Option<&str>) -> String {
    let channel = quote_name(channel);
    if let Some(p) = payload {
        let payload = crate::query::identifiers::quote_literal(p);
        format!("NOTIFY {channel}, {payload};")
    } else {
        format!("NOTIFY {channel};")
    }
}

/// What the table says when nothing arrived.
pub const NO_NOTIFICATIONS: &str = "No pub/sub notifications received.\n";

/// The two heading lines of the notification table.
pub const NOTIFICATION_HEADING: &str = "\
TIME                     │ CHANNEL        │ PID    │ PAYLOAD
─────────────────────────┼────────────────┼────────┼──────────────────────────────────
";

/// Formats received pub/sub notifications as an aligned plain-text table.
#[must_use]
pub fn render_notifications_table(events: &[PubSubNotification]) -> String {
    if events.is_empty() {
        return NO_NOTIFICATIONS.to_owned();
    }
    format!("{NOTIFICATION_HEADING}{}", render_notification_rows(events))
}

/// The rows of the notification table, without its heading.
#[must_use]
pub fn render_notification_rows(events: &[PubSubNotification]) -> String {
    let mut out = ReportText::default();
    for ev in events {
        let _ = writeln!(
            out,
            "{:<24} │ {:<14} │ {:<6} │ {}",
            ev.timestamp, ev.channel, ev.sender_pid, ev.payload
        );
    }
    out.into_string()
}

/// Formats received pub/sub notifications as line-delimited JSON (JSONL).
#[must_use]
pub fn render_notifications_jsonl(events: &[PubSubNotification]) -> String {
    let mut out = String::new();
    for ev in events {
        if let Ok(line) = serde_json::to_string(ev) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// Formats active maintenance progress telemetry into an aligned table.
#[must_use]
pub fn render_maintenance_progress_table(entries: &[MaintenanceProgressEntry]) -> String {
    if entries.is_empty() {
        return "No active vacuum, reindex, or maintenance operations currently running."
            .to_string();
    }
    let mut out = ReportText::default();
    out.push_str("PID    │ COMMAND │ RELATION             │ PHASE                │ PROGRESS  │ BLOCKS SCANNED\n");
    out.push_str("───────┼─────────┼──────────────────────┼──────────────────────┼───────────┼────────────────\n");
    for e in entries {
        let rel = e.relname.as_deref().unwrap_or("-");
        let pct_str = e
            .percent
            .map(|p| format!("{p:.1}%"))
            .unwrap_or_else(|| "-".to_string());
        let blks = match (e.heap_blks_scanned, e.heap_blks_total) {
            (Some(s), Some(t)) if t > 0 => format!("{s} / {t}"),
            (Some(s), _) => format!("{s}"),
            _ => "-".to_string(),
        };
        let _ = writeln!(
            out,
            "{:<6} │ {:<7} │ {:<20} │ {:<20} │ {:<9} │ {}",
            e.pid,
            e.command,
            rel,
            e.phase_label(),
            pct_str,
            blks
        );
    }
    if entries.iter().any(|entry| entry.phase.is_none()) {
        out.push_str(
            "Another role runs the operations with an unknown phase. Membership in pg_read_all_stats shows their progress.\n",
        );
    }
    out.into_string()
}

/// Formats active maintenance progress telemetry as structured JSON.
#[must_use]
pub fn render_maintenance_progress_json(entries: &[MaintenanceProgressEntry]) -> String {
    serde_json::to_string_pretty(entries).unwrap_or_else(|_| "[]".to_string())
}
