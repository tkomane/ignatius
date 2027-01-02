//! The PostgreSQL session: connecting, executing, cancelling.
//!
//! Design notes that matter:
//!
//! - Statements are executed one at a time through the simple query protocol, so
//!   values arrive in the server's own text rendering. That preserves numeric
//!   precision, timestamp offsets, and every extension type without this client
//!   needing to know the type exists.
//! - Rows beyond the cap are consumed without retention. Individual values and
//!   driver frames still allocate; a row cap is not a process-memory ceiling.
//! - Cancellation uses PostgreSQL's own cancellation request on a second
//!   connection. Nothing is ever replayed or retried.
//! - Whether the connection is really encrypted is read back from the server
//!   through `pg_stat_ssl` rather than assumed from the requested mode.

use crate::connection::{ConnectionTarget, Endpoint, Host, SslMode, TargetSessionAttrs};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::postgres::dropped::read_past_drops;
use crate::postgres::error::{
    from_connect_error, from_parameterized_query_error, from_query_error, safe_sqlstate,
};
use crate::postgres::notices::{Notices, Operation};
use crate::postgres::settings::{
    Doubt, Leaves, Probe, READ_ONLY_PROBE, SessionSettings, left_behind_note, probe_for_left,
};
use crate::postgres::tls::{KeyExchange, TlsState, client_config, observed_connector};
use crate::query::result::RetentionReason;
use crate::query::result::retention_budget::{
    DescriptionAdmission, RetentionBudget, RowAdmission, TypeAdmission,
};
use crate::query::result::{
    Execution, ExecutionStatus, JobId, Notice, NoticeCheckpoint, NoticeReport, NoticeScope,
    Reported, ResultSet, StatementResult,
};
use crate::query::session_state::{Answered, SessionTrace};
use crate::query::statements;
use crate::query::value::Cell;
use crate::sync::preflight::TableShape;
use crate::sync::{SyncTableProgress, SyncTableStatus, TableKey};
use futures_util::StreamExt;
use secrecy::ExposeSecret;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, MutexGuard, TryLockError, watch};
use tokio_postgres::tls::{MakeTlsConnect, TlsConnect};
use tokio_postgres::{
    AsyncMessage, Client, SimpleColumn, Socket, Transaction, config::SslMode as PgSslMode,
    types::Type,
};

/// What is known about a live session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxControlOutcome {
    /// Server-confirmed transaction state after the attempt.
    pub transaction: crate::query::result::TransactionState,
    /// Server-confirmed isolation level read back when a transaction starts cleanly.
    pub isolation: Option<crate::query::tx::IsolationLevel>,
    /// Diagnostic if the control statement was refused or failed.
    pub error: Option<Diagnostic>,
    /// What the ended transaction left for other clients of a proxy.
    pub left_behind: Option<String>,
}

/// What is known about a live session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// Safe display form of the target: never contains a password.
    pub target: String,
    /// Database name in use.
    pub database: String,
    /// Role in use.
    pub user: String,
    /// Server version string as the server reports it.
    pub server_version: String,
    /// Backend process id, useful when asking a DBA about a session.
    pub backend_pid: String,
    /// The server's declared `search_path` setting.
    pub search_path: String,
    /// Whether the session is read-only at the server.
    pub read_only: bool,
    /// The protection actually in force.
    pub tls: TlsState,
    /// The user's classification of this database.
    pub environment: crate::connection::Environment,
    /// Session `statement_timeout` applied by Ignatius, when configured.
    pub statement_timeout: Option<Duration>,
    /// Session `lock_timeout` applied by Ignatius, when configured.
    pub lock_timeout: Option<Duration>,
    /// Session `idle_in_transaction_session_timeout` applied by Ignatius, when configured.
    pub idle_in_transaction_session_timeout: Option<Duration>,
}

impl SessionInfo {
    /// Read/write posture as words, for the status bar.
    #[must_use]
    pub const fn posture(&self) -> &'static str {
        if self.read_only {
            "read-only"
        } else {
            "read-write"
        }
    }
}

/// How many notifications wait to be taken before the oldest is dropped.
pub const KEPT_NOTIFICATIONS: usize = 500;

/// How much an export hands to its sink before it lets another task run.
const EXPORT_YIELD_BYTES: usize = 64 * 1024;

/// Where the connection task leaves notifications for whoever reads them.
#[derive(Debug)]
pub(super) struct NotificationInbox {
    queue: std::sync::Mutex<crate::ops::NotificationQueue>,
    /// Something arrived, or nothing more will.
    changed: tokio::sync::Notify,
}

impl NotificationInbox {
    fn new() -> Self {
        Self {
            queue: std::sync::Mutex::new(crate::ops::NotificationQueue::new(KEPT_NOTIFICATIONS)),
            changed: tokio::sync::Notify::new(),
        }
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, crate::ops::NotificationQueue> {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A live connection to PostgreSQL.
#[derive(Debug)]
pub struct Session {
    client: Client,
    /// Serializes user SQL and opportunistic reads on the shared connection.
    user_sql_gate: UserSqlGate,
    info: SessionInfo,
    connected_endpoint: Endpoint,
    tls: crate::postgres::tls::TlsOptions,
    notices: Arc<Notices>,
    notifications: Arc<NotificationInbox>,
    notice_privacy: Arc<AtomicBool>,
    connection_lost: Arc<AtomicBool>,
    /// The task that carries every message between the client and the server.
    driver: tokio::task::AbortHandle,
    /// What was not sent, because a proxy lends the server session to others.
    held_back: SessionSettings,
    /// Where to open a second connection to the proxy that answers this one. `None`
    /// if the server session is this client's own until it disconnects.
    lent_by: Option<Box<ConnectionTarget>>,
    /// What typed SQL left on the server session. Only kept when that is lent.
    trace: std::sync::Mutex<SessionTrace>,
}

/// The revision of user SQL on one backend and whether it still holds the gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UserSqlActivity {
    pub(crate) epoch: u64,
    pub(crate) active: bool,
}

#[derive(Debug, Default)]
struct UserSqlGate {
    mutex: Mutex<()>,
    activity: watch::Sender<UserSqlActivity>,
}

impl UserSqlGate {
    async fn lock(&self) -> UserSqlGuard<'_> {
        let guard = self.mutex.lock().await;
        let epoch = self.activity.borrow().epoch.wrapping_add(1);
        self.activity.send_replace(UserSqlActivity {
            epoch,
            active: true,
        });
        UserSqlGuard {
            guard: Some(guard),
            activity: &self.activity,
            epoch: Some(epoch),
        }
    }

    fn try_lock(&self) -> Result<UserSqlGuard<'_>, TryLockError> {
        Ok(UserSqlGuard {
            guard: Some(self.mutex.try_lock()?),
            activity: &self.activity,
            epoch: None,
        })
    }
}

struct UserSqlGuard<'a> {
    guard: Option<MutexGuard<'a, ()>>,
    activity: &'a watch::Sender<UserSqlActivity>,
    epoch: Option<u64>,
}

impl Drop for UserSqlGuard<'_> {
    fn drop(&mut self) {
        // A woken observer can attempt the gate immediately. A new user job
        // may acquire it first and announce a newer epoch in the meantime.
        drop(self.guard.take());
        self.activity.send_if_modified(|activity| match self.epoch {
            Some(epoch) if epoch == activity.epoch => {
                activity.active = false;
                true
            }
            Some(_) => false,
            // An observer deferred by a catalogue reader also needs a wakeup.
            None => true,
        });
    }
}

#[derive(Debug, Clone, Copy)]
enum QueryPrivacy {
    Ordinary,
    Parameterized,
}

struct BufferedQuery {
    privacy: QueryPrivacy,
    structure: Option<super::structured::EditSettings>,
}

/// What PostgreSQL answered to one statement.
struct Answer {
    result_set: Option<ResultSet>,
    rows_affected: Option<u64>,
    notices: Vec<Notice>,
    /// It asked to commit, and the transaction was rolled back instead.
    rolled_back: bool,
}

impl QueryPrivacy {
    fn diagnostic(self, error: &tokio_postgres::Error, statement_number: usize) -> Diagnostic {
        match self {
            Self::Ordinary => from_query_error(error, statement_number),
            Self::Parameterized => from_parameterized_query_error(error, statement_number),
        }
    }
}

pub(super) const PRIVATE_NOTICE_MESSAGE: &str =
    "Server notice text omitted to protect parameter values.";

pub(super) fn private_notice(code: Option<&str>) -> Notice {
    Notice {
        severity: "NOTICE".to_owned(),
        message: PRIVATE_NOTICE_MESSAGE.to_owned(),
        code: code.and_then(safe_sqlstate).map(str::to_owned),
        ..Notice::default()
    }
}

/// Refuses a call that would leave out an argument that was given for it.
fn refuse_unused_argument(
    routine: &crate::routine::RoutineSignature,
    args: &std::collections::BTreeMap<String, crate::routine::RoutineArgument>,
) -> Result<(), Diagnostic> {
    match crate::routine::unused_argument(routine, args) {
        None => Ok(()),
        Some(reason) => Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("the routine was not called: {reason}"),
            "executing routine",
        )
        .next_action(crate::routine::accepted_arguments(routine))),
    }
}

fn activate_notice_privacy(notices: &Notices, privacy: &AtomicBool) {
    notices.activate_privacy(privacy);
}

/// Plan result and the existing post-request transaction facts.
#[derive(Debug)]
pub struct PlanResponse {
    /// Structured server JSON or the original diagnostic.
    pub result: Result<String, Diagnostic>,
    /// State observed by the preserved final probe.
    pub transaction: crate::query::result::TransactionState,
    /// Whether this physical session closed.
    pub connection_lost: bool,
}

/// One thing that happened while streaming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// The column names, once, before any row.
    Columns(Vec<String>),
    /// One row.
    Row(Vec<Cell>),
}

/// Why a stream stopped early.
#[derive(Debug)]
pub enum StreamStop {
    /// The server, or the shape of the result, ended it.
    Server(Box<Diagnostic>),
    /// The destination could not be written.
    Sink(std::io::Error),
}

/// A handle that can cancel the session's running statement from elsewhere.
///
/// Cancellation opens its own connection, which is why it can work while the
/// session is busy. It asks the server to cancel; the server decides.
#[derive(Clone)]
pub struct CancelHandle {
    token: tokio_postgres::CancelToken,
    tls: crate::postgres::tls::TlsOptions,
    server: Option<&'static str>,
}

impl std::fmt::Debug for CancelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The driver's token is not Debug, and it holds connection details that
        // have no business appearing in a log line.
        f.debug_struct("CancelHandle")
            .field("sslmode", &self.tls.mode)
            .finish_non_exhaustive()
    }
}

const CANCEL_TIMEOUT: Duration = Duration::from_secs(5);

async fn run_cancel_with_timeout<F>(timeout: Duration, delivery: F) -> Result<(), Diagnostic>
where
    F: std::future::Future<Output = Result<(), tokio_postgres::Error>>,
{
    match tokio::time::timeout(timeout, delivery).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => Err(Diagnostic::new(
            DiagnosticKind::Connection,
            "the cancellation request could not be delivered",
            "cancelling the running statement",
        )
        .likely_cause(err.to_string())
        .next_action(
            "the statement may still be running on the server; it can be stopped with \
             pg_cancel_backend() by an administrator",
        )),
        Err(_) => Err(Diagnostic::new(
            DiagnosticKind::Connection,
            "the cancellation request timed out waiting for the server",
            "cancelling the running statement",
        )
        .likely_cause(format!(
            "the server did not confirm closing the cancellation connection within {} seconds",
            timeout.as_secs()
        ))
        .next_action(
            "the statement may still be running on the server; retry cancellation or stop it \
             with pg_cancel_backend() by an administrator",
        )),
    }
}

impl CancelHandle {
    /// Names the server when it cannot be reached, for an operation that uses two.
    const fn on(mut self, server: &'static str) -> Self {
        self.server = Some(server);
        self
    }

    /// Sends a cancellation request for whatever the session is running.
    ///
    /// Returning `Ok` means the server received the request and closed the
    /// cancellation socket, not that the statement has stopped. The interface
    /// says "Cancellation requested" until the server confirms with SQLSTATE
    /// 57014.
    pub async fn cancel(&self) -> Result<(), Diagnostic> {
        let tls = client_config(&self.tls)?;
        run_cancel_with_timeout(CANCEL_TIMEOUT, async {
            match tls {
                None => self.token.cancel_query(tokio_postgres::NoTls).await,
                Some(config) => {
                    self.token
                        .cancel_query(tokio_postgres_rustls::MakeRustlsConnect::new(config))
                        .await
                }
            }
        })
        .await
    }
}

/// Cancellation for one operation that may still be waiting for the user SQL gate.
/// A PostgreSQL cancel packet is eligible only while its statement is admitted.
/// A sync can have a statement admitted on each of its two servers.
#[derive(Clone, Default)]
pub struct StatementCancellation {
    state: Arc<StatementCancelState>,
}

#[derive(Default)]
struct StatementCancelState {
    cancelled: AtomicBool,
    commit_sent: AtomicBool,
    notify: tokio::sync::Notify,
    executing: std::sync::Mutex<Vec<Arc<CancelHandle>>>,
}

impl std::fmt::Debug for StatementCancellation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatementCancellation")
            .field("cancelled", &self.is_cancelled())
            .finish_non_exhaustive()
    }
}

impl StatementCancellation {
    /// Creates a handle for a new operation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the operator has requested cancellation of this operation.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.state.cancelled.load(Ordering::SeqCst)
    }

    /// Whether both handles represent the same operation.
    #[must_use]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }

    /// Whether the operation's `COMMIT` was sent. Cancelling can no longer undo
    /// its work then, and only PostgreSQL's answer tells whether it was kept.
    #[must_use]
    pub fn is_commit_sent(&self) -> bool {
        self.state.commit_sent.load(Ordering::SeqCst)
    }

    /// Withdraws an unsubmitted operation or asks PostgreSQL to cancel an admitted one.
    pub async fn request_cancel(&self) -> Result<(), Diagnostic> {
        let handles = {
            let executing = self
                .state
                .executing
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.state.cancelled.store(true, Ordering::SeqCst);
            self.state.notify.notify_waiters();
            executing.clone()
        };
        // Every server is asked, even when another one cannot be reached.
        let deliveries =
            futures_util::future::join_all(handles.iter().map(|handle| handle.cancel())).await;
        let mut unreached = Vec::new();
        let mut failure = None;
        for (handle, delivery) in handles.iter().zip(deliveries) {
            if let Err(undelivered) = delivery {
                unreached.extend(handle.server);
                failure.get_or_insert(undelivered);
            }
        }
        match failure {
            None => Ok(()),
            Some(undelivered) if unreached.is_empty() => Err(undelivered),
            Some(undelivered) => Err(undelivered.next_action(format!(
                "a statement may still be running on {}; it can be stopped with \
                 pg_cancel_backend() by an administrator",
                unreached.join(" and ")
            ))),
        }
    }

    pub(super) fn admit(&self, handle: CancelHandle) -> Option<ExecutingCancelGuard<'_>> {
        let mut executing = self
            .state
            .executing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.is_cancelled() {
            return None;
        }
        let handle = Arc::new(handle);
        executing.push(Arc::clone(&handle));
        Some(ExecutingCancelGuard {
            state: &self.state,
            handle,
        })
    }

    /// Settles whether the operation may send its `COMMIT`. Once this returns
    /// true no cancel packet is sent, so none can reach the commit.
    fn admit_commit(&self) -> bool {
        let _executing = self
            .state
            .executing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let admitted = !self.is_cancelled();
        self.state.commit_sent.store(admitted, Ordering::SeqCst);
        admitted
    }

    /// Runs `work` until it answers, or drops it once cancellation is requested.
    /// What it had already sent is then still with the server.
    async fn until_requested<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let notified = self.state.notify.notified();
        tokio::pin!(notified);
        // Register before checking the flag, so a cancellation in between the
        // check and select cannot leave this waiter queued behind a long read.
        notified.as_mut().enable();
        if self.is_cancelled() {
            return None;
        }
        tokio::select! {
            biased;
            () = &mut notified => None,
            answer = work => Some(answer),
        }
    }
}

pub(super) struct ExecutingCancelGuard<'a> {
    state: &'a StatementCancelState,
    handle: Arc<CancelHandle>,
}

impl Drop for ExecutingCancelGuard<'_> {
    fn drop(&mut self) {
        self.state
            .executing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|executing| !Arc::ptr_eq(executing, &self.handle));
    }
}

/// Why a catalogue read could not use the shared query backend safely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogueDeferral {
    /// Another operation holds the backend for user SQL or a catalogue read.
    Busy,
    /// An open or failed transaction belongs to the user.
    Transaction,
    /// PostgreSQL did not confirm the transaction state.
    StateUnknown,
}

impl CatalogueDeferral {
    pub(crate) const TITLE: &str = "Catalogue deferred";

    /// A short recovery hint for the workbench.
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Busy => "Reload when idle.",
            Self::Transaction => "End transaction, then reload.",
            Self::StateUnknown => "State unknown. Retry later.",
        }
    }

    /// The operator-facing explanation and recovery action.
    #[must_use]
    pub fn message(self) -> String {
        format!("{}. {}", Self::TITLE, self.hint())
    }
}

/// The selected physical session retired before this import was sent.
pub(crate) fn import_session_changed() -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Connection,
        "the import connection changed before COPY started",
        "starting the reviewed import",
    )
    .next_action("open the import wizard and review the current destination")
}

/// Transfer failures can contain copied values in any server-supplied field.
enum TransferOperation {
    Import,
    Export,
    Sync,
    Seed,
}

impl TransferOperation {
    fn error(self, err: &tokio_postgres::Error, phase: &str) -> Diagnostic {
        let (attempted, unknown_outcome, next_action) = match self {
            Self::Import => (
                "importing data",
                "whether the import committed is not known from this connection",
                "reconnect and check the data; no import is retried automatically",
            ),
            Self::Export => (
                "exporting data",
                "the server did not confirm completion of the export request",
                "reconnect and check the source before continuing; no export is retried automatically",
            ),
            Self::Sync => (
                "synchronizing data",
                "the transfer outcome is unknown from this connection",
                "reconnect and check the destination before continuing; no transfer is retried automatically",
            ),
            Self::Seed => (
                "inserting synthetic fixtures",
                "the server did not acknowledge the operation",
                "reconnect and check the destination before continuing; no insert is retried automatically",
            ),
        };
        use tokio_postgres::error::{DbError, ErrorPosition, Severity};

        let protected_values = if matches!(self, Self::Export) {
            "exported values and query inputs"
        } else {
            "input values"
        };
        let db = err.as_db_error();
        let connection_lost = err.is_closed()
            || (matches!(self, Self::Export | Self::Sync | Self::Seed)
                && matches!(
                    db.and_then(tokio_postgres::error::DbError::parsed_severity),
                    Some(Severity::Fatal | Severity::Panic)
                ));
        let mut diagnostic = if connection_lost {
            Diagnostic::new(
                DiagnosticKind::Connection,
                format!("the connection closed during {phase}"),
                attempted,
            )
            .likely_cause(unknown_outcome)
            .next_action(next_action)
        } else if let Some(db) = db {
            let (kind, headline) = if *db.code() == tokio_postgres::error::SqlState::QUERY_CANCELED
            {
                (
                    DiagnosticKind::Cancelled,
                    format!("PostgreSQL cancelled {phase}"),
                )
            } else {
                (DiagnosticKind::Query, format!("{phase} failed"))
            };
            Diagnostic::new(kind, headline, attempted).technical(
                "Privacy",
                format!("server diagnostic text omitted to protect {protected_values}"),
            )
        } else {
            Diagnostic::new(
                DiagnosticKind::Query,
                format!(
                    "{phase} failed (driver diagnostic text omitted to protect {protected_values})"
                ),
                attempted,
            )
        };
        if let Some(state) = db.and_then(|db| safe_sqlstate(db.code().code())) {
            diagnostic = diagnostic.technical("SQLSTATE", state);
        }
        if matches!(self, Self::Export)
            && let Some(ErrorPosition::Original(position)) = db.and_then(DbError::position)
        {
            diagnostic = diagnostic.at_position(*position);
        }
        match self {
            Self::Import | Self::Export => diagnostic.in_statement(1),
            Self::Sync | Self::Seed => diagnostic,
        }
    }
}

/// A definitive server rejection can be reported as such. Any missing or
/// ambiguous COMMIT acknowledgment requires the caller to verify the destination.
fn transfer_commit_error(
    error: &tokio_postgres::Error,
    operation: TransferOperation,
    phase: &str,
) -> Diagnostic {
    let mut diagnostic = operation.error(error, phase);
    let unknown = diagnostic.kind == DiagnosticKind::Connection
        || error
            .code()
            .and_then(|state| safe_sqlstate(state.code()))
            .is_none_or(|state| state.starts_with("08") || state == "40003");
    if unknown {
        diagnostic.kind = DiagnosticKind::Connection;
        diagnostic.headline = format!("{phase} outcome is unknown");
        diagnostic = diagnostic
            .likely_cause("the destination did not confirm whether the transaction committed")
            .next_action("reconnect and check the destination before retrying; no transfer is retried automatically");
    }
    diagnostic
}

/// What a cancelled sync may claim. `COMMIT` was not sent, so nothing was kept
/// either way. `destination` is `None` when nothing was begun there.
fn sync_cancelled(source_stopped: bool, destination_rolled_back: Option<bool>) -> Diagnostic {
    let silent = match (source_stopped, destination_rolled_back) {
        (true, None | Some(true)) => {
            return Diagnostic::new(
                DiagnosticKind::Cancelled,
                "the sync was cancelled, and nothing was committed",
                "synchronizing data",
            )
            .likely_cause(if destination_rolled_back.is_some() {
                "PostgreSQL confirmed that the source stopped and the destination rolled back"
            } else {
                "PostgreSQL confirmed that the source stopped"
            });
        }
        (true, Some(false)) => "the destination",
        (false, None | Some(true)) => "the source",
        (false, Some(false)) => "the source and the destination",
    };
    Diagnostic::new(
        DiagnosticKind::Connection,
        format!("{silent} did not confirm the cancellation, so a statement may still be running"),
        "synchronizing data",
    )
    .likely_cause("the connection failed before PostgreSQL answered")
    .next_action(format!(
        "check {silent} with ignatius activity, and stop it with pg_cancel_backend(); \
         no commit was sent, so nothing was kept"
    ))
}

/// A failure while working on one table. Its name is not a copied value.
fn sync_table_error(error: &tokio_postgres::Error, phase: &str, table: &TableKey) -> Diagnostic {
    TransferOperation::Sync.error(error, &format!("{phase} of {}", table.display()))
}

/// What one sync did, or what its dry run counted.
#[derive(Default)]
struct SyncedTables {
    progress: Vec<SyncTableProgress>,
    triggers: Vec<String>,
    sequences: Vec<String>,
}

/// Reads the destination tables and refuses what could not hold the source rows.
async fn check_sync_destination(
    transaction: &Transaction<'_>,
    source: &[TableShape],
    options: &crate::sync::SyncOptions<'_>,
) -> Result<Vec<TableShape>, Diagnostic> {
    let keys: Vec<TableKey> = source.iter().map(|table| table.key.clone()).collect();
    let shapes = crate::postgres::sync_tables::read(transaction, &keys, options.truncate)
        .await
        .map_err(|e| TransferOperation::Sync.error(&e, "destination table check"))?;
    crate::sync::preflight::check_destination(source, &shapes, options.allow_triggers)?;
    Ok(shapes)
}

/// Truncates the destination tables together, or locks them against a change of
/// their columns or triggers. `ONLY` leaves inheritance children alone, because
/// they were not selected.
async fn hold_sync_destination(
    transaction: &Transaction<'_>,
    shapes: &[TableShape],
    truncate_order: &[TableKey],
    options: &crate::sync::SyncOptions<'_>,
) -> Result<(), Diagnostic> {
    if !options.truncate {
        for table in shapes {
            let lock = format!(
                "LOCK TABLE {} IN ROW EXCLUSIVE MODE",
                table.key.qualified_sql()
            );
            transaction
                .batch_execute(&lock)
                .await
                .map_err(|e| sync_table_error(&e, "destination lock", &table.key))?;
        }
        return Ok(());
    }
    let names = truncate_order
        .iter()
        .filter_map(|key| shapes.iter().find(|table| table.key == *key))
        .map(TableShape::own_rows_sql)
        .collect::<Vec<_>>()
        .join(", ");
    let cascade = if options.cascade { " CASCADE" } else { "" };
    transaction
        .batch_execute(&format!("TRUNCATE TABLE {names}{cascade}"))
        .await
        .map_err(|error| {
            let diagnostic = TransferOperation::Sync.error(&error, "destination truncate");
            if error.code() == Some(&tokio_postgres::error::SqlState::FEATURE_NOT_SUPPORTED) {
                diagnostic
                    .likely_cause(
                        "a table outside the selection references one that would be truncated",
                    )
                    .next_action("select that table too, or pass --cascade to empty it as well")
            } else {
                diagnostic
            }
        })
}

impl Session {
    /// The driver client, for catalog readers in sibling modules.
    #[must_use]
    pub(super) const fn client(&self) -> &Client {
        &self.client
    }

    /// Facts about this session.
    #[must_use]
    pub const fn info(&self) -> &SessionInfo {
        &self.info
    }

    /// Concrete endpoint this session actually connected to.
    #[must_use]
    pub const fn connected_endpoint(&self) -> &Endpoint {
        &self.connected_endpoint
    }

    /// A handle for cancelling from another task.
    #[must_use]
    pub fn cancel_handle(&self) -> CancelHandle {
        CancelHandle {
            token: self.client.cancel_token(),
            tls: self.tls.clone(),
            server: None,
        }
    }

    /// Whether the connection has been lost.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.client.is_closed() || self.connection_lost.load(Ordering::SeqCst)
    }

    /// Ends the connection as if the network had. The server rolls back a
    /// transaction that is open on it, and later requests get an error.
    pub(crate) fn disconnect(&self) {
        self.connection_lost.store(true, Ordering::SeqCst);
        self.driver.abort();
        self.notifications.changed.notify_one();
    }

    /// Takes the gate for a change that stays on the server session.
    ///
    /// Everything that sets or resets something for the rest of the session goes
    /// through here, so that nothing reaches another client of a proxy. It is
    /// refused before anything is sent. Callers must be in autocommit.
    async fn lock_to_leave(&self, change: Leaves) -> Result<UserSqlGuard<'_>, Diagnostic> {
        let guard = self.user_sql_gate.lock().await;
        self.check_lasts(change).await?;
        Ok(guard)
    }

    /// Refuses `change` if a proxy lends the server session to other clients and
    /// does not keep such a change for each of them.
    async fn check_lasts(&self, change: Leaves) -> Result<(), Diagnostic> {
        let Some(target) = &self.lent_by else {
            return Ok(());
        };
        let probe = change.probe();
        match what_lasts(&self.client, target, &self.tls, probe).await {
            Some(Lasts::Everything | Lasts::TheSetting) => Ok(()),
            // The request that follows says so better.
            _ if self.is_closed() => Ok(()),
            found => Err(change.refused_when_shared(target, found.is_some())),
        }
    }

    /// Notes a statement that the server carried out, if other clients can get the
    /// server session after it. `private` SQL holds values of parameters.
    fn trace_statement(&self, sql: &str, answered: Answered, private: bool) {
        if self.lent_by.is_some() {
            self.trace().ran(sql, answered, private);
        }
    }

    /// Notes that a statement failed. In an open transaction the end decides.
    fn trace_failure(&self, transaction: crate::query::result::TransactionState) {
        if transaction == crate::query::result::TransactionState::Autocommit {
            self.trace().failed_and_idle();
        }
    }

    fn trace(&self) -> std::sync::MutexGuard<'_, SessionTrace> {
        self.trace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Warns of what typed SQL left on the server session, if the proxy lends that
    /// to other clients too. Each thing is said once.
    ///
    /// Nothing is said while a transaction is open: it can still be rolled back, and
    /// the proxy cannot be asked, because it keeps the session for this client until
    /// then.
    pub(crate) async fn left_behind(&self) -> Option<String> {
        let target = self.lent_by.as_ref()?;
        let traced = self.trace().take()?;
        if self.is_closed() {
            return None;
        }
        let ask = |probe| what_lasts(&self.client, target, &self.tls, probe);
        let mut known = match ask(None).await {
            Some(Lasts::Everything) => return None,
            found => found.is_some(),
        };
        let mut left = Vec::new();
        for one in traced.left {
            // A pool too full to answer once is not asked again: each try can wait.
            if known && let Some(probe) = probe_for_left(&one) {
                match ask(Some(probe)).await {
                    Some(Lasts::Everything | Lasts::TheSetting) => continue,
                    found => known = found.is_some(),
                }
            }
            left.push(one);
        }
        let doubt = if !known {
            Some(Doubt::Unasked)
        } else if traced.unsure {
            Some(Doubt::Unfinished)
        } else {
            None
        };
        (!left.is_empty()).then(|| left_behind_note(&left, doubt, traced.private))
    }

    /// As [`Self::lock_to_leave`], for a control of the client.
    ///
    /// The connection works, and the client takes [`DiagnosticKind::Connection`]
    /// for one that does not.
    async fn lock_to_set(&self, change: Leaves) -> Result<UserSqlGuard<'_>, Diagnostic> {
        self.lock_to_leave(change).await.map_err(|mut refusal| {
            refusal.kind = DiagnosticKind::Usage;
            refusal
        })
    }

    /// Updates the session's PostgreSQL `search_path` safely via
    /// [`crate::connection::format_set_search_path_sql`]. `SHOW` reads the
    /// authoritative setting while preserving transaction setup.
    pub async fn set_search_path(&self, schemas: &[String]) -> Result<String, Diagnostic> {
        if schemas.is_empty() || schemas.len() > crate::connection::MAX_SEARCH_PATH_SCHEMAS {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "search_path must list between 1 and {} schemas",
                    crate::connection::MAX_SEARCH_PATH_SCHEMAS
                ),
                "updating session search_path",
            ));
        }
        let _guard = self.lock_to_set(Leaves::Setting("search_path")).await?;
        let sql = crate::connection::format_set_search_path_sql(schemas);
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?;
        let row = single_row(&self.client, "SHOW search_path")
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "PostgreSQL did not report the search_path setting",
                    "reading updated search_path",
                )
            })?;
        Ok(row.get("search_path").unwrap_or_default().to_owned())
    }

    /// Executes one explicit transaction or savepoint control statement without
    /// modifying query history or retrying, returning the refreshed server
    /// [`crate::query::result::TransactionState`].
    pub async fn execute_transaction_control(
        &self,
        operation: &crate::query::tx::TxOperation,
    ) -> TxControlOutcome {
        let sql = match crate::query::tx::build_tx_sql(operation) {
            Ok(sql) => sql,
            Err(reason) => {
                let transaction = if self.is_closed() {
                    crate::query::result::TransactionState::Unknown
                } else {
                    self.transaction_state().await
                };
                return TxControlOutcome {
                    transaction,
                    isolation: None,
                    error: Some(Diagnostic::new(
                        DiagnosticKind::Usage,
                        reason,
                        operation.action_label(),
                    )),
                    left_behind: None,
                };
            }
        };
        let _guard = self.user_sql_gate.lock().await;
        // PostgreSQL answers a COMMIT in a failed transaction with a rollback.
        let failed = self.lent_by.is_some()
            && self.transaction_state().await == crate::query::result::TransactionState::Failed;
        let error = match self.client.batch_execute(&sql).await {
            Ok(()) => {
                use crate::query::tx::TxOperation;
                let committed = matches!(operation, TxOperation::Commit) && !failed;
                let ended = matches!(operation, TxOperation::Commit | TxOperation::Rollback);
                self.trace_statement(
                    &sql,
                    Answered {
                        idle: ended,
                        committed,
                        rolled_back: ended && !committed,
                    },
                    false,
                );
                None
            }
            Err(err) => {
                let mut diag = from_query_error(&err, 0);
                diag.attempted = operation.action_label().to_owned();
                if self.is_closed() {
                    diag.kind = DiagnosticKind::Connection;
                }
                Some(diag)
            }
        };
        let transaction = if self.is_closed() {
            crate::query::result::TransactionState::Unknown
        } else {
            self.transaction_state().await
        };
        if error.is_some() {
            self.trace_failure(transaction);
        }
        let isolation = if error.is_none()
            && transaction == crate::query::result::TransactionState::Open
            && matches!(
                operation,
                crate::query::tx::TxOperation::Begin
                    | crate::query::tx::TxOperation::BeginWithIsolation(_)
            ) {
            single_row(&self.client, "SHOW transaction_isolation")
                .await
                .ok()
                .flatten()
                .and_then(|row| {
                    row.get("transaction_isolation")
                        .and_then(crate::query::tx::IsolationLevel::from_pg_setting)
                })
        } else {
            None
        };
        TxControlOutcome {
            transaction,
            isolation,
            error,
            left_behind: self.left_behind().await,
        }
    }

    /// Updates `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL ...`
    /// serialized under `user_sql_gate` and reads back PostgreSQL's authoritative
    /// `SHOW default_transaction_isolation` string.
    pub async fn set_session_isolation(
        &self,
        level: crate::query::tx::IsolationLevel,
    ) -> Result<String, Diagnostic> {
        let _guard = self.lock_to_set(Leaves::Isolation).await?;
        let sql = crate::query::tx::format_set_session_isolation_sql(level);
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?;
        let row = single_row(&self.client, "SHOW default_transaction_isolation")
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "PostgreSQL did not report default_transaction_isolation",
                    "reading updated default_transaction_isolation",
                )
            })?;
        Ok(row
            .get("default_transaction_isolation")
            .unwrap_or_default()
            .to_owned())
    }

    /// Updates a live session timeout (`statement_timeout`, `lock_timeout`, or
    /// `idle_in_transaction_session_timeout`) serialized under `user_sql_gate`
    /// and reads back PostgreSQL's authoritative `SHOW` string.
    pub async fn set_session_timeout(
        &self,
        kind: crate::connection::SessionTimeoutKind,
        duration: Duration,
    ) -> Result<String, Diagnostic> {
        if duration > crate::connection::MAX_TIMEOUT_DURATION {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "timeout exceeds maximum of 24h (86400s)",
                format!("updating session {}", kind.setting_name()),
            ));
        }
        let _guard = self
            .lock_to_set(Leaves::Setting(kind.setting_name()))
            .await?;
        let sql = kind.format_set_sql(duration);
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?;
        let show_sql = format!("SHOW {}", kind.setting_name());
        let row = single_row(&self.client, &show_sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    format!("PostgreSQL did not report {}", kind.setting_name()),
                    format!("reading updated {}", kind.setting_name()),
                )
            })?;
        Ok(row.get(kind.setting_name()).unwrap_or_default().to_owned())
    }

    /// Updates `SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY | READ WRITE`
    /// under `user_sql_gate` and returns the effective read-only state observed
    /// from `default_transaction_read_only` and `pg_is_in_recovery()`.
    pub async fn set_session_read_only(&self, read_only: bool) -> Result<bool, Diagnostic> {
        let _guard = self.lock_to_set(Leaves::ReadOnly).await?;
        let sql = crate::connection::format_set_read_only_sql(read_only);
        self.client
            .batch_execute(sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?;
        let row = single_row(
            &self.client,
            "SELECT current_setting('default_transaction_read_only') AS ro, \
             pg_is_in_recovery()::text AS in_recovery",
        )
        .await
        .map_err(|err| from_query_error(&err, 0))?
        .ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Query,
                "PostgreSQL did not report session read-only state",
                "reading updated default_transaction_read_only",
            )
        })?;
        let ro = matches!(row.get("ro"), Some("on" | "t" | "true"));
        let in_recovery = matches!(row.get("in_recovery"), Some("t" | "true"));
        Ok(ro || in_recovery)
    }

    /// Applies or resets one session setting and reads it back with `SHOW`.
    ///
    /// Inside a transaction block the change is transactional: `ROLLBACK`, or
    /// `ROLLBACK TO SAVEPOINT`, restores the old value after this returned the
    /// new one. Callers must be in autocommit.
    async fn apply_session_guc_setting(
        &self,
        setting: &'static str,
        validated: Option<String>,
    ) -> Result<String, Diagnostic> {
        let _guard = self.lock_to_set(Leaves::Setting(setting)).await?;
        match validated {
            Some(value) => {
                self.client
                    .query_one(
                        "SELECT pg_catalog.set_config($1, $2, false)",
                        &[&setting, &value],
                    )
                    .await
                    .map_err(|err| from_query_error(&err, 0))?;
            }
            None => {
                let reset_sql = format!("RESET {setting}");
                self.client
                    .batch_execute(&reset_sql)
                    .await
                    .map_err(|err| from_query_error(&err, 0))?;
            }
        }
        let show_sql = format!("SHOW {setting}");
        let row = single_row(&self.client, &show_sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    format!("PostgreSQL did not report updated {setting}"),
                    format!("reading updated {setting}"),
                )
            })?;
        Ok(row.get(0).unwrap_or_default().to_owned())
    }

    /// Updates or resets PostgreSQL's session `TimeZone` under `user_sql_gate`
    /// and reads back PostgreSQL's authoritative `SHOW TimeZone` setting.
    pub async fn set_session_timezone(&self, timezone: Option<&str>) -> Result<String, Diagnostic> {
        let validated = match timezone {
            Some(raw) => crate::connection::parse_timezone_input(raw).map_err(|reason| {
                Diagnostic::new(DiagnosticKind::Usage, reason, "updating session TimeZone")
            })?,
            None => None,
        };
        self.apply_session_guc_setting("TimeZone", validated).await
    }

    /// Updates or resets PostgreSQL's session `application_name` under
    /// `user_sql_gate` and reads back `SHOW application_name`.
    pub async fn set_application_name(&self, name: Option<&str>) -> Result<String, Diagnostic> {
        let validated = match name {
            Some(raw) => {
                crate::connection::validate_application_name_input(raw).map_err(|reason| {
                    Diagnostic::new(
                        DiagnosticKind::Usage,
                        reason,
                        "updating session application_name",
                    )
                })?
            }
            None => None,
        };
        self.apply_session_guc_setting("application_name", validated)
            .await
    }

    /// Switches or resets PostgreSQL's effective session `ROLE` under
    /// `user_sql_gate` and reads back `SELECT current_user::text`.
    pub async fn set_session_role(&self, role: Option<&str>) -> Result<String, Diagnostic> {
        let validated = match role {
            Some(raw) => crate::connection::parse_role_name_input(raw).map_err(|reason| {
                Diagnostic::new(DiagnosticKind::Usage, reason, "updating session ROLE")
            })?,
            None => None,
        };
        let _guard = self.lock_to_set(Leaves::Role).await?;
        let sql = match validated {
            Some(name) => format!("SET ROLE {}", crate::query::quote_identifier(&name)),
            None => "RESET ROLE".to_owned(),
        };
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|err| from_query_error(&err, 0))?;
        let row = single_row(&self.client, "SELECT current_user::text")
            .await
            .map_err(|err| from_query_error(&err, 0))?
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "PostgreSQL did not report effective session role",
                    "reading updated current_user",
                )
            })?;
        Ok(row.get(0).unwrap_or_default().to_owned())
    }

    /// Updates or resets PostgreSQL's session `work_mem` under `user_sql_gate`
    /// and reads back `SHOW work_mem`.
    pub async fn set_work_mem(&self, work_mem: Option<&str>) -> Result<String, Diagnostic> {
        let validated = match work_mem {
            Some(raw) => crate::connection::parse_work_mem_input(raw).map_err(|reason| {
                Diagnostic::new(DiagnosticKind::Usage, reason, "updating session work_mem")
            })?,
            None => None,
        };
        self.apply_session_guc_setting("work_mem", validated).await
    }

    /// Updates or resets one configured `SessionPlannerGuc` variant under
    /// `user_sql_gate` and reads back `SHOW <guc>`.
    ///
    /// Inside a transaction block the change is transactional and `ROLLBACK`
    /// reverts it, so callers must be in autocommit.
    pub async fn set_planner_guc(
        &self,
        kind: crate::connection::SessionPlannerGuc,
        value: Option<&str>,
    ) -> Result<String, Diagnostic> {
        let validated = match value {
            Some(raw) => kind.parse_input(raw).map_err(|reason| {
                Diagnostic::new(
                    DiagnosticKind::Usage,
                    reason,
                    format!("updating session {}", kind.guc_name()),
                )
            })?,
            None => None,
        };
        self.apply_session_guc_setting(kind.guc_name(), validated)
            .await
    }

    /// Payload-only compatibility boundary for idle notices. Does not drain
    /// active operations or erase cumulative accounting. First-party consumers
    /// use [`Self::take_connection_notice_report`] instead.
    pub fn take_notices(&self) -> Vec<Notice> {
        self.take_connection_notice_report()
            .map_or_else(Vec::new, |report| report.unattributed)
    }

    /// Moves one bounded idle report; active statement spending is untouched.
    pub fn take_connection_notice_report(&self) -> Option<NoticeReport> {
        self.notices.take_idle()
    }

    /// Committed client accounting for this physical connection, without payload.
    #[must_use]
    pub fn notice_checkpoint(&self) -> NoticeCheckpoint {
        self.notices.checkpoint()
    }

    /// Nonmutating counts observed at actual retirement, including uncommitted
    /// active/idle accounting. It does not reset spending or imply later delivery.
    #[must_use]
    pub fn notice_retirement_counts(&self) -> crate::query::result::NoticeCounts {
        self.notices.retirement_counts()
    }

    /// Schemas visible to this session, with counts by object kind.
    pub async fn schemas(
        &self,
    ) -> Result<Vec<crate::postgres::metadata::SchemaSummary>, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::schemas(&self.client)).await
    }

    /// Objects of one kind inside one schema.
    pub async fn objects(
        &self,
        schema: &str,
        kind: crate::postgres::metadata::ObjectKind,
    ) -> Result<Vec<crate::postgres::metadata::ObjectSummary>, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::objects(&self.client, schema, kind)).await
    }

    /// Columns of a relation.
    pub async fn columns(
        &self,
        schema: &str,
        relation: &str,
    ) -> Result<Vec<crate::postgres::metadata::ColumnInfo>, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::columns(&self.client, schema, relation)).await
    }

    /// Resolves a result source and reads the live facts required for a cell update.
    pub async fn update_relation(
        &self,
        schema: Option<&str>,
        relation: &str,
    ) -> Result<crate::postgres::metadata::UpdateRelation, Diagnostic> {
        crate::postgres::metadata::update_relation(&self.client, schema, relation).await
    }

    /// Check the effective transaction access mode and resolve the update target
    /// on the query backend, serialized with user SQL.
    pub(crate) async fn update_relation_for_workbench(
        &self,
        schema: Option<&str>,
        relation: &str,
    ) -> (
        Result<crate::postgres::metadata::UpdateRelation, Diagnostic>,
        Option<crate::query::result::TransactionState>,
    ) {
        const CHECKING_POSTURE: &str = "checking whether the query session is read-only";
        let _gate = self.user_sql_gate.lock().await;
        // SHOW reads the effective setting without establishing a query
        // snapshot. An intentional refusal leaves the transaction untouched.
        let result = match single_row(&self.client, "SHOW transaction_read_only").await {
            Ok(row) => match row
                .as_ref()
                .filter(|row| row.len() == 1)
                .and_then(|row| row.try_get(0).ok().flatten())
            {
                Some("off") => self.update_relation(schema, relation).await,
                Some("on") => {
                    return (
                        Err(Diagnostic::new(
                            DiagnosticKind::Query,
                            "the server session is read-only",
                            CHECKING_POSTURE,
                        )),
                        None,
                    );
                }
                _ => Err(Diagnostic::new(
                    DiagnosticKind::Query,
                    "the server's read-only setting could not be confirmed",
                    CHECKING_POSTURE,
                )),
            },
            Err(error) => Err(from_query_error(&error, 0)),
        };
        // A probe or lookup can fail inside an open transaction.
        let transaction = if result.is_err() {
            Some(self.transaction_state().await)
        } else {
            None
        };
        (result, transaction)
    }

    /// Reads the key of a result's source for a statement that is only drafted.
    ///
    /// Like [`Self::update_relation_for_workbench`], without the question whether the
    /// session may write.
    pub(crate) async fn relation_for_draft(
        &self,
        schema: Option<&str>,
        relation: &str,
    ) -> (
        Result<crate::postgres::metadata::UpdateRelation, Diagnostic>,
        Option<crate::query::result::TransactionState>,
    ) {
        let _gate = self.user_sql_gate.lock().await;
        let result = self.update_relation(schema, relation).await;
        let transaction = if result.is_err() {
            Some(self.transaction_state().await)
        } else {
            None
        };
        (result, transaction)
    }

    /// Reads the one catalogue snapshot used for local completion.
    pub async fn completion_catalog(
        &self,
    ) -> Result<crate::query::completion::CompletionCatalog, Diagnostic> {
        crate::postgres::metadata::completion_catalog(&self.client).await
    }

    pub(crate) fn user_sql_activity(&self) -> watch::Receiver<UserSqlActivity> {
        self.user_sql_gate.activity.subscribe()
    }

    pub(crate) fn user_sql_epoch(&self) -> u64 {
        self.user_sql_gate.activity.borrow().epoch
    }

    /// Observes effective resolution on the user backend with T046 admission.
    pub(crate) async fn read_effective_namespace(
        &self,
        names: &[String],
    ) -> Result<
        (
            u64,
            Result<crate::query::completion::EffectiveNamespace, Diagnostic>,
        ),
        CatalogueDeferral,
    > {
        self.read_shared_catalogue(async {
            let epoch = self.user_sql_epoch();
            let observed =
                crate::postgres::metadata::effective_completion_namespace(&self.client, names)
                    .await;
            // Successful row-stream exhaustion already consumed ReadyForQuery.
            // An error can end the read earlier, so drain it under the gate.
            if observed.is_err() {
                self.check_catalogue_autocommit().await?;
            }
            if self.is_closed() {
                return Err(CatalogueDeferral::StateUnknown);
            }
            Ok((epoch, observed))
        })
        .await?
    }

    /// Polls a catalogue read on the user connection only with verified autocommit.
    /// The gate covers both the status response and every query in the read.
    pub(crate) async fn read_shared_catalogue<T>(
        &self,
        read: impl std::future::Future<Output = T>,
    ) -> Result<T, CatalogueDeferral> {
        let _gate = self
            .user_sql_gate
            .try_lock()
            .map_err(|_| CatalogueDeferral::Busy)?;
        self.check_catalogue_autocommit().await?;
        Ok(read.await)
    }

    async fn check_catalogue_autocommit(&self) -> Result<(), CatalogueDeferral> {
        use crate::query::result::TransactionState;
        match self.transaction_state().await {
            TransactionState::Autocommit => Ok(()),
            TransactionState::Open | TransactionState::Failed => {
                Err(CatalogueDeferral::Transaction)
            }
            TransactionState::Unknown => Err(CatalogueDeferral::StateUnknown),
        }
    }

    /// Reads the live schema and foreign-key relationship graph for ER diagram rendering.
    pub async fn schema_graph(
        &self,
        schema: Option<&str>,
    ) -> Result<crate::diagram::SchemaGraph, Diagnostic> {
        self.refuse_in_open_transaction("the diagram").await?;
        read_past_drops(|| crate::postgres::metadata::schema_graph(&self.client, schema)).await
    }

    /// Generates a deterministic DDL bundle for a single object or an entire schema.
    pub async fn generate_ddl(
        &self,
        schema: &str,
        object: Option<&str>,
    ) -> Result<crate::ddl::DdlBundle, Diagnostic> {
        self.read_catalogue("the DDL script", "generating DDL", || {
            crate::postgres::metadata::generate_ddl(&self.client, schema, object)
        })
        .await
    }

    /// Reads the live server activity, lock contention, and database health telemetry.
    pub async fn server_activity(
        &self,
    ) -> Result<crate::activity::ServerActivitySnapshot, Diagnostic> {
        crate::postgres::metadata::server_activity(&self.client).await
    }

    /// Reads the live roles, table Row-Level Security posture/policies, and privilege grants.
    pub async fn security_audit(
        &self,
        schema: Option<&str>,
    ) -> Result<crate::audit::SecurityAuditSnapshot, Diagnostic> {
        self.refuse_in_open_transaction("the security audit")
            .await?;
        read_past_drops(|| crate::postgres::metadata::security_audit(&self.client, schema)).await
    }

    /// Reads the bounded retention and growth audit from catalog statistics.
    pub async fn growth_snapshot(
        &self,
        options: &crate::growth::GrowthOptions,
    ) -> Result<crate::growth::GrowthSnapshot, Diagnostic> {
        read_past_drops(|| crate::postgres::growth::growth_snapshot(&self.client, options)).await
    }

    /// Reads the bounded partition tree for a schema, or for one table in it.
    pub async fn partition_snapshot(
        &self,
        schema: Option<&str>,
        table: Option<&str>,
    ) -> Result<crate::partition::PartitionSnapshot, Diagnostic> {
        read_past_drops(|| {
            crate::postgres::partition::partition_snapshot(&self.client, schema, table)
        })
        .await
    }

    /// Reads the bounded logical replication and slot safety overview.
    pub async fn replication_overview(
        &self,
    ) -> Result<crate::replication::ReplicationReport, Diagnostic> {
        self.refuse_in_open_transaction("the replication report")
            .await?;
        crate::postgres::replication::replication_report(&self.client).await
    }

    /// Reads the bounded cluster settings, HBA rules, extensions, tablespaces, and FDWs overview.
    pub async fn cluster_overview(&self) -> Result<crate::cluster::ClusterReport, Diagnostic> {
        self.refuse_in_open_transaction("the cluster report")
            .await?;
        crate::postgres::cluster::cluster_report(&self.client).await
    }

    /// Reads one keyset-paginated data page and primary-key metadata for a table.
    pub async fn browse_table_page(
        &self,
        request: &crate::crud::BrowseRequest,
    ) -> Result<crate::postgres::crud::BrowsePageResult, Diagnostic> {
        // A view or filter can evaluate functions in the user session.
        let _gate = self.user_sql_gate.lock().await;
        self.refuse_in_users_transaction("the data browser").await?;
        crate::postgres::crud::browse_table_page(&self.client, request).await
    }

    /// Captures an extended `EXPLAIN (BUFFERS, WAL, SETTINGS, FORMAT JSON)` snapshot.
    ///
    /// With `analyze`, the statement runs inside `BEGIN` and `ROLLBACK`, so it
    /// holds the session's SQL gate like a benchmark does and refuses to start
    /// unless the server reports the session outside a transaction block.
    pub async fn explain_extended(
        &self,
        sql: &str,
        analyze: bool,
        label: &str,
    ) -> Result<crate::plandiff::PlanSnapshot, Diagnostic> {
        if !analyze {
            return crate::postgres::plandiff::explain_extended(&self.client, sql, false, label)
                .await;
        }
        let _gate = self.user_sql_gate.lock().await;
        self.require_autocommit(
            "the analysed plan comparison",
            "comparing analysed plans",
            "benchmark or plan statement",
        )
        .await?;
        crate::postgres::plandiff::explain_extended(&self.client, sql, true, label).await
    }

    /// Refuses unless the server reports the session outside a transaction.
    ///
    /// Called with the SQL gate held or exclusive access to the session before
    /// starting an owned transaction. Ending a caller's transaction here could
    /// commit or discard unrelated work.
    async fn require_autocommit(
        &self,
        what: &str,
        task: &str,
        statement: &str,
    ) -> Result<(), Diagnostic> {
        use crate::query::result::TransactionState;
        match self.transaction_state().await {
            TransactionState::Autocommit => Ok(()),
            TransactionState::Unknown if self.is_closed() => Err(Diagnostic::new(
                DiagnosticKind::Connection,
                format!("{what} did not start, because the connection is closed"),
                task,
            )
            .next_action(format!("reconnect, then try again; no {statement} was sent"))),
            TransactionState::Unknown => Err(Diagnostic::new(
                DiagnosticKind::Query,
                format!("{what} did not start, because the session's transaction state could not be read"),
                task,
            )
            .next_action(format!("try again; no {statement} was sent"))),
            state => Err(Diagnostic::new(
                DiagnosticKind::Query,
                format!("{what} did not start, because the session is not outside a transaction"),
                task,
            )
            .likely_cause(format!(
                "the server reports the session's transaction state as: {}",
                state.label()
            ))
            .next_action(
                format!("end the transaction in the workbench, then try again; no {statement} was sent"),
            )),
        }
    }

    /// Refuses a request for a screen while a transaction of the user is open here.
    ///
    /// A screen uses the user's session only when the server allowed no second
    /// connection. Its request would then run inside that transaction, and one
    /// that fails would undo the user's work. The activity list and the schema
    /// snapshot are read there all the same: they ask the catalogue alone, and
    /// who waits for a lock of this transaction is a fair question inside it.
    ///
    /// Ignatius opens transactions of its own here too, such as for a schema
    /// comparison or a benchmark. They end before the SQL gate is free, so what is
    /// open once this holds the gate belongs to the user. A caller that holds the
    /// gate already uses [`Self::refuse_in_users_transaction`].
    async fn refuse_in_open_transaction(&self, what: &str) -> Result<(), Diagnostic> {
        use crate::query::result::TransactionState;
        match self.transaction_state().await {
            TransactionState::Open | TransactionState::Failed => {
                let _gate = self.user_sql_gate.lock().await;
                self.refuse_in_users_transaction(what).await
            }
            // The request itself reports a lost connection, and the console of a
            // pooler has no transactions.
            TransactionState::Autocommit | TransactionState::Unknown => Ok(()),
        }
    }

    /// The same for a caller that holds the SQL gate.
    async fn refuse_in_users_transaction(&self, what: &str) -> Result<(), Diagnostic> {
        use crate::query::result::TransactionState;
        match self.transaction_state().await {
            TransactionState::Open | TransactionState::Failed => {
                self.require_autocommit(what, "reading for a screen", "request")
                    .await
            }
            TransactionState::Autocommit | TransactionState::Unknown => Ok(()),
        }
    }

    /// Runs `work`, which uses this session, as one step `cancellation` can stop.
    ///
    /// After a request to cancel no further step starts, so a command made of
    /// several stops between them too. The session must have no other user, as
    /// in a CLI command: `work` waits for the SQL gate by itself, and a request
    /// made meanwhile would stop the statement it is waiting for.
    pub(crate) async fn run_cancellable<T>(
        &self,
        cancellation: &StatementCancellation,
        work: impl Future<Output = Result<T, Diagnostic>>,
    ) -> Result<T, Diagnostic> {
        let _executing = cancellation.admit(self.cancel_handle()).ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Cancelled,
                "the command was cancelled before its next statement was sent",
                "running a command",
            )
        })?;
        work.await
    }

    /// Executes warmup and measured iterations of one SQL statement and returns benchmark statistics.
    ///
    /// The run holds the session's SQL gate from start to finish, so no
    /// workbench statement, `\watch` iteration or other benchmark can land
    /// between its `BEGIN` and `ROLLBACK` (or start a transaction its
    /// `ROLLBACK` would end); they wait for it, and it waits for them. Under
    /// the gate the server is asked whether the session is inside a
    /// transaction block, and the benchmark refuses to start unless it is not.
    pub async fn run_benchmark(
        &self,
        sql: &str,
        config: &crate::bench::BenchConfig,
        label: &str,
    ) -> Result<crate::bench::BenchStats, Diagnostic> {
        self.run_benchmark_inner(sql, config, label, None).await
    }

    /// Executes warmup and measured iterations of one SQL statement with
    /// non-blocking cancellation support.
    pub async fn run_benchmark_cancellable(
        &self,
        sql: &str,
        config: &crate::bench::BenchConfig,
        label: &str,
        cancel: &crate::postgres::bench::BenchmarkCancelHandle,
    ) -> Result<crate::bench::BenchStats, Diagnostic> {
        self.run_benchmark_inner(sql, config, label, Some(cancel))
            .await
    }

    async fn run_benchmark_inner(
        &self,
        sql: &str,
        config: &crate::bench::BenchConfig,
        label: &str,
        cancel: Option<&crate::postgres::bench::BenchmarkCancelHandle>,
    ) -> Result<crate::bench::BenchStats, Diagnostic> {
        let _gate = if let Some(cancel) = cancel {
            self.wait_for_user_sql(cancel)
                .await
                .ok_or_else(crate::postgres::bench::cancelled_diagnostic)?
        } else {
            self.user_sql_gate.lock().await
        };
        if cancel.is_some_and(crate::postgres::bench::BenchmarkCancelHandle::is_cancelled) {
            return Err(crate::postgres::bench::cancelled_diagnostic());
        }
        self.require_autocommit(
            "the benchmark",
            "starting a query benchmark",
            "benchmark or plan statement",
        )
        .await?;
        if cancel.is_some_and(crate::postgres::bench::BenchmarkCancelHandle::is_cancelled) {
            return Err(crate::postgres::bench::cancelled_diagnostic());
        }
        self.refuse_despite_read_only(sql, QueryPrivacy::Ordinary, 1)
            .await?;
        match cancel {
            Some(cancel) => {
                crate::postgres::bench::run_benchmark_with_cancel(
                    &self.client,
                    sql,
                    config,
                    label,
                    self.cancel_handle(),
                    cancel,
                )
                .await
            }
            None => crate::postgres::bench::run_benchmark(&self.client, sql, config, label).await,
        }
    }

    /// Refuses a schema that does not exist in this database.
    pub async fn require_schema(&self, schema: &str, attempted: &str) -> Result<(), Diagnostic> {
        crate::postgres::metadata::require_schema(&self.client, schema, attempted).await
    }

    /// Captures a bounded canonical PostgreSQL schema snapshot for drift detection.
    pub async fn capture_schema_snapshot(
        &self,
        schema: Option<&str>,
    ) -> Result<crate::snapshot::SchemaSnapshot, Diagnostic> {
        read_past_drops(|| crate::postgres::snapshot::capture_schema_snapshot(&self.client, schema))
            .await
    }

    /// Reads the bounded read-only fleet observation through a fresh session.
    pub(crate) async fn fleet_probe(
        self,
        sslmode: &'static str,
        schema: Option<&str>,
    ) -> Result<crate::fleet::Observation, crate::fleet::Issue> {
        crate::postgres::fleet::inspect(&self.client, &self.info, sslmode, schema).await
    }

    /// Whether a database with this exact name exists on the server.
    pub async fn drill_database_exists(&self, name: &str) -> Result<bool, Diagnostic> {
        crate::postgres::drill::database_exists(&self.client, name).await
    }

    /// Whether the connected role may create a scratch database.
    pub async fn drill_can_create_database(&self) -> Result<bool, Diagnostic> {
        crate::postgres::drill::can_create_database(&self.client).await
    }

    /// Creates an empty scratch database from `template0`.
    pub async fn drill_create_database(&self, name: &str) -> Result<(), Diagnostic> {
        crate::postgres::drill::create_database(&self.client, name).await
    }

    /// The identity of a database, which its name alone does not prove.
    pub async fn drill_database_oid(&self, name: &str) -> Result<Option<u32>, Diagnostic> {
        crate::postgres::drill::database_oid(&self.client, name).await
    }

    /// Terminates connections to a scratch database and drops it, if the name
    /// still belongs to the database with this identity.
    pub async fn drill_drop_database(
        &self,
        name: &str,
        oid: u32,
    ) -> Result<crate::postgres::drill::ScratchDrop, Diagnostic> {
        crate::postgres::drill::drop_database(&self.client, name, oid).await
    }

    /// Counts user relations in the connected database.
    pub async fn drill_user_relation_count(&self) -> Result<u64, Diagnostic> {
        crate::postgres::drill::user_relation_count(&self.client).await
    }

    /// Measures the connected database in bytes.
    pub async fn drill_database_size(&self) -> Result<u64, Diagnostic> {
        crate::postgres::drill::database_size(&self.client).await
    }

    /// Reads a complete schema snapshot for schema diffing and migrations.
    pub async fn schema_snapshot(
        &self,
        schema: &str,
    ) -> Result<crate::migration::SchemaSnapshot, Diagnostic> {
        self.read_catalogue("the schema comparison", "comparing schemas", || {
            crate::postgres::metadata::schema_snapshot(&self.client, schema, None)
        })
        .await
    }

    /// Computes structural differences between two schemas.
    pub async fn schema_diff(
        &self,
        source_schema: &str,
        target_schema: &str,
    ) -> Result<crate::migration::SchemaDiff, Diagnostic> {
        self.read_catalogue("the schema comparison", "comparing schemas", || {
            crate::postgres::metadata::schema_diff(&self.client, source_schema, target_schema)
        })
        .await
    }

    /// Runs catalogue reads in one read-only transaction of their own: they see
    /// one state of the catalogue, and the `search_path` they set ends with it.
    async fn read_catalogue<T, F>(
        &self,
        what: &str,
        task: &str,
        reads: impl Fn() -> F,
    ) -> Result<T, Diagnostic>
    where
        F: Future<Output = Result<T, Diagnostic>>,
    {
        let _gate = self.user_sql_gate.lock().await;
        self.require_autocommit(what, task, "catalogue query")
            .await?;
        read_past_drops(|| async {
            self.client
                .batch_execute("BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                .await
                .map_err(|error| from_query_error(&error, 1))?;
            let result = reads().await;
            self.client
                .batch_execute("ROLLBACK")
                .await
                .map_err(|error| from_query_error(&error, 1))?;
            result
        })
        .await
    }

    /// Reads live query execution statistics from pg_stat_statements.
    pub async fn query_performance(
        &self,
        sort_order: crate::perf::PerformanceSortOrder,
        limit: usize,
    ) -> Result<crate::perf::QueryPerformanceSnapshot, Diagnostic> {
        self.query_performance_from(sort_order, limit, 0).await
    }

    /// The same, for statements that ran at least `min_calls` times.
    pub async fn query_performance_from(
        &self,
        sort_order: crate::perf::PerformanceSortOrder,
        limit: usize,
        min_calls: u64,
    ) -> Result<crate::perf::QueryPerformanceSnapshot, Diagnostic> {
        self.refuse_in_open_transaction("the statement report")
            .await?;
        crate::postgres::metadata::query_performance(&self.client, sort_order, limit, min_calls)
            .await
    }

    /// Resets execution statistics in pg_stat_statements.
    pub async fn reset_performance_stats(&self) -> Result<(), Diagnostic> {
        self.refuse_in_open_transaction("the reset").await?;
        crate::postgres::metadata::reset_performance_stats(&self.client).await
    }

    /// Queries the database catalog for index redundancy, bloat metrics, and unindexed foreign keys.
    pub async fn analyze_indexes(
        &self,
        min_size_bytes: u64,
    ) -> Result<crate::advisor::AdvisorReport, Diagnostic> {
        self.refuse_in_open_transaction("the index report").await?;
        crate::postgres::metadata::analyze_indexes(&self.client, min_size_bytes).await
    }

    /// Tests a hypothetical index against a query using the HypoPG extension.
    pub async fn test_hypothetical_index(
        &self,
        query_text: &str,
        create_index_sql: &str,
    ) -> Result<crate::advisor::HypoIndexTestResult, Diagnostic> {
        self.refuse_in_open_transaction("the index test").await?;
        self.check_lasts(Leaves::HypotheticalIndex).await?;
        crate::postgres::metadata::test_hypothetical_index(
            &self.client,
            query_text,
            create_index_sql,
        )
        .await
    }

    /// Queries PostgreSQL telemetry catalogs for checkpointer, WAL, transaction, and replication statistics.
    pub async fn wal_and_transaction_telemetry(
        &self,
    ) -> Result<crate::telemetry::TelemetryReport, Diagnostic> {
        self.refuse_in_open_transaction("the WAL report").await?;
        crate::postgres::metadata::wal_and_transaction_telemetry(&self.client).await
    }

    /// Queries connection pool metrics, server connection saturation, and waiting client forensics.
    pub async fn connection_pool_telemetry(&self) -> Result<crate::pool::PoolReport, Diagnostic> {
        self.refuse_in_open_transaction("the connection report")
            .await?;
        crate::postgres::metadata::connection_pool_telemetry(&self.client).await
    }

    /// Analyzes schema columns for PII candidates and generates data masking recommendations.
    pub async fn analyze_data_masking(
        &self,
        schema: Option<&str>,
    ) -> Result<crate::mask::MaskReport, Diagnostic> {
        self.refuse_in_open_transaction("the masking report")
            .await?;
        read_past_drops(|| crate::postgres::metadata::analyze_data_masking(&self.client, schema))
            .await
    }

    /// Discovers table dependencies (foreign keys) and constructs a topological graph.
    pub async fn discover_table_dependencies(
        &self,
        schema: Option<&str>,
    ) -> Result<crate::sync::DependencyGraph, Diagnostic> {
        let _guard = self.user_sql_gate.lock().await;
        self.refuse_in_users_transaction("the sync plan").await?;
        read_past_drops(|| {
            crate::postgres::metadata::discover_table_dependencies(&self.client, schema)
        })
        .await
    }

    /// Discovers exactly the tables that `schema` and `names` stand for, and
    /// refuses a name that fits no table or more than one.
    pub async fn discover_selected_tables(
        &self,
        schema: Option<&str>,
        names: &[String],
    ) -> Result<crate::sync::DependencyGraph, Diagnostic> {
        let _guard = self.user_sql_gate.lock().await;
        crate::postgres::metadata::discover_selected_tables(&self.client, schema, names).await
    }

    /// Analyzes database catalog to build a synthetic seeding plan with inferred generators.
    pub async fn analyze_seed_plan(
        &self,
        schema: Option<&str>,
    ) -> Result<Vec<crate::seed::TableGenerator>, Diagnostic> {
        let _guard = self.user_sql_gate.lock().await;
        self.refuse_in_users_transaction("the seed plan").await?;
        read_past_drops(|| crate::postgres::metadata::analyze_seed_plan(&self.client, schema)).await
    }

    /// Makes a seed plan fit for a direct insert: refuses columns it has no
    /// values for, and starts each generated key after the rows already there.
    pub async fn prepare_seed_insert(
        &self,
        tables: &mut [crate::seed::TableGenerator],
    ) -> Result<(), Diagnostic> {
        crate::seed::refuse_unsupported_columns(tables)?;
        let _guard = self.user_sql_gate.lock().await;
        for table in tables.iter_mut() {
            let key = table.key.clone();
            for column in &mut table.columns {
                let crate::seed::SeedStrategy::IntegerSequence { start, .. } = &mut column.strategy
                else {
                    continue;
                };
                let sql = format!(
                    "SELECT max({})::int8 FROM {}",
                    crate::query::identifiers::quote_identifier(&column.name),
                    key.qualified_sql()
                );
                let phase = format!("reading the last key of {}", key.display());
                let last: Option<i64> = self
                    .client
                    .query_one(&sql, &[])
                    .await
                    .map_err(|e| TransferOperation::Seed.error(&e, &phase))?
                    .get(0);
                *start = (*start).max(last.unwrap_or(0).saturating_add(1));
            }
        }
        crate::seed::share_first_numbers(tables);
        Ok(())
    }

    /// Generates the rows for a direct insert, apart from the keys that the tables hold
    /// already. Each round looks the generated keys up, and the next one avoids those found.
    pub async fn generate_seed_insert(
        &self,
        tables: &[crate::seed::TableGenerator],
        rows: usize,
        seed: u64,
    ) -> Result<(crate::seed::FixtureReport, crate::seed::SeedFindings), Diagnostic> {
        let _guard = self.user_sql_gate.lock().await;
        let mut beside = crate::seed::Beside::default();
        loop {
            let (report, mut findings) = crate::seed::generate_beside(tables, rows, seed, &beside);
            if !findings.refused.is_empty() {
                return Ok((report, findings));
            }
            let mut is_new = false;
            for (table, data) in tables.iter().zip(&report.tables) {
                for lookup in crate::seed::lookups(table, data) {
                    let Some(held) = self.find_seed_keys(table, &lookup).await? else {
                        findings.notes.push(format!(
                            "{} cannot be read by this role, so seed does not know which keys it \
                             holds. PostgreSQL rejects the rows if one is there already",
                            table.key.display()
                        ));
                        break;
                    };
                    let known = (table.key.clone(), lookup.columns);
                    let known = beside.held.entry(known).or_default();
                    for (key, _) in held.into_iter().filter_map(|at| lookup.keys.get(at)) {
                        is_new |= known.insert(key.clone());
                    }
                }
            }
            if !is_new {
                return Ok((report, findings));
            }
            beside.round += 1;
        }
    }

    /// The places of the keys in `lookup` that some row of the table has, or `None` where the
    /// role may insert into the table and not read it.
    async fn find_seed_keys(
        &self,
        table: &crate::seed::TableGenerator,
        lookup: &crate::seed::Lookup,
    ) -> Result<Option<Vec<usize>>, Diagnostic> {
        if lookup.keys.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let parts = lookup.columns.iter().enumerate();
        let (mut arrays, mut names, mut tests) = (Vec::new(), Vec::new(), Vec::new());
        for (part, column) in parts {
            let column = &table.columns[*column];
            arrays.push(format!("${}::text[]", part + 1));
            names.push(format!("v{part}"));
            // The type is that under a domain, and PostgreSQL does not compare a domain over
            // an enum with its enum.
            tests.push(format!(
                "held.{}::{type_name} = new.v{part}::{type_name}",
                crate::query::identifiers::quote_identifier(&column.name),
                type_name = column.data_type
            ));
        }
        let sql = format!(
            "SELECT new.place FROM unnest({}) WITH ORDINALITY AS new({}, place) \
             WHERE EXISTS (SELECT 1 FROM {} held WHERE {})",
            arrays.join(", "),
            names.join(", "),
            table.key.qualified_sql(),
            tests.join(" AND ")
        );
        let values: Vec<Vec<&str>> = (0..lookup.columns.len())
            .map(|part| {
                let keys = lookup.keys.iter();
                keys.map(|(_, values)| values[part].as_str()).collect()
            })
            .collect();
        let values: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = values
            .iter()
            .map(|values| values as &(dyn tokio_postgres::types::ToSql + Sync))
            .collect();
        let phase = format!("looking for the new keys in {}", table.key.display());
        let rows = match self.client.query(&sql, &values).await {
            Err(e)
                if e.code() == Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE) =>
            {
                return Ok(None);
            }
            // A value that its type does not have, such as the `1` for want of a parent. No
            // row can hold it, and the insert will say so after the notices.
            Err(e) if e.code().is_some_and(|code| code.code().starts_with("22")) => Vec::new(),
            rows => rows.map_err(|e| TransferOperation::Seed.error(&e, &phase))?,
        };
        let places = rows.iter().map(|row| row.get::<_, i64>(0) - 1);
        Ok(Some(
            places.filter_map(|at| usize::try_from(at).ok()).collect(),
        ))
    }

    /// Commits the generated inserts together and returns their server-reported row count.
    pub async fn execute_synthetic_seed(
        &mut self,
        report: &crate::seed::FixtureReport,
    ) -> Result<u64, Diagnostic> {
        if report.tables.iter().all(|table| table.rows.is_empty()) {
            return Ok(0);
        }
        self.require_autocommit(
            "the synthetic seed insert",
            "inserting synthetic fixtures",
            "INSERT",
        )
        .await?;
        let transaction = self
            .client
            .transaction()
            .await
            .map_err(|e| TransferOperation::Seed.error(&e, "synthetic seed begin"))?;
        let mut inserted = 0;
        for (key, statement) in report.tables.iter().flat_map(|table| {
            table
                .insert_statements()
                .map(|statement| (&table.key, statement))
        }) {
            match transaction.execute_typed(&statement, &[]).await {
                Ok(rows) => inserted += rows,
                Err(error) => {
                    let phase = format!("synthetic seed insert into {}", key.display());
                    let diagnostic = TransferOperation::Seed.error(&error, &phase);
                    return Err(if transaction.rollback().await.is_ok() {
                        diagnostic.likely_cause("PostgreSQL confirmed the synthetic seed rollback")
                    } else {
                        diagnostic
                            .likely_cause(
                                "PostgreSQL did not acknowledge the synthetic seed rollback",
                            )
                            .next_action(
                                "check the destination and its transaction state before continuing",
                            )
                    });
                }
            }
        }
        transaction.commit().await.map_err(|error| {
            transfer_commit_error(&error, TransferOperation::Seed, "synthetic seed commit")
        })?;
        Ok(inserted)
    }

    /// Copies one table in an owned destination transaction, or counts source rows in dry-run.
    pub async fn copy_table_to_target(
        &self,
        target_session: &mut Session,
        table: &TableKey,
        truncate: bool,
        cascade: bool,
        dry_run: bool,
    ) -> Result<SyncTableProgress, Diagnostic> {
        let tables = std::slice::from_ref(table);
        let options = crate::sync::SyncOptions {
            truncate,
            cascade,
            dry_run,
            ..Default::default()
        };
        let mut copied = self
            .copy_from_snapshot(
                Some(target_session),
                tables,
                tables,
                &options,
                &StatementCancellation::new(),
            )
            .await?;
        Ok(copied
            .progress
            .pop()
            .expect("single-table sync returns one table"))
    }

    /// Runs reads that need only the source. Once cancelled, this returns after
    /// the source has answered that it stopped, or says that it did not.
    async fn read_sync_source<T>(
        &self,
        cancellation: &StatementCancellation,
        read: impl Future<Output = Result<T, Diagnostic>>,
    ) -> Result<T, Diagnostic> {
        let answer = {
            let _executing = cancellation.admit(self.cancel_handle().on("the source"));
            cancellation.until_requested(read).await
        };
        match answer {
            Some(answer) if !cancellation.is_cancelled() => answer,
            _ => Err(sync_cancelled(
                self.client.transaction_status().await.is_ok(),
                None,
            )),
        }
    }

    /// Runs the whole copy, or the count of a dry run, in one read-only snapshot
    /// of the source, so that the tables agree with each other.
    async fn copy_from_snapshot(
        &self,
        destination: Option<&mut Session>,
        insert_order: &[TableKey],
        truncate_order: &[TableKey],
        options: &crate::sync::SyncOptions<'_>,
        cancellation: &StatementCancellation,
    ) -> Result<SyncedTables, Diagnostic> {
        self.require_autocommit("the sync", "synchronizing data", "source read")
            .await?;
        let copied = async {
            let source = self
                .read_sync_source(cancellation, self.open_sync_source(insert_order))
                .await?;
            let Some(destination) = destination else {
                return self
                    .read_sync_source(cancellation, async {
                        let mut progress = Vec::with_capacity(source.len());
                        for table in &source {
                            progress.push(self.count_sync_table(table).await?);
                        }
                        Ok(SyncedTables {
                            progress,
                            ..Default::default()
                        })
                    })
                    .await;
            };
            self.write_sync_tables(destination, &source, truncate_order, options, cancellation)
                .await
        }
        .await;
        // Read only, so there is nothing to keep. If the connection is gone, the
        // server has ended the transaction already.
        let _ = self.client.batch_execute("ROLLBACK").await;
        copied
    }

    /// Opens the source transaction and describes its tables.
    ///
    /// The locks come before the first query, which takes the snapshot, so no
    /// table can be altered or truncated between the two. As in `pg_dump`,
    /// `row_security = off` makes PostgreSQL refuse to filter rows, and the
    /// transaction may wait idle while the destination works.
    async fn open_sync_source(&self, tables: &[TableKey]) -> Result<Vec<TableShape>, Diagnostic> {
        self.client
            .batch_execute(
                "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY; \
                 SET LOCAL row_security = off; \
                 SET LOCAL idle_in_transaction_session_timeout = 0",
            )
            .await
            .map_err(|e| TransferOperation::Sync.error(&e, "source begin"))?;
        for table in tables {
            let lock = format!("LOCK TABLE {} IN ACCESS SHARE MODE", table.qualified_sql());
            self.client
                .batch_execute(&lock)
                .await
                .map_err(|e| sync_table_error(&e, "source lock", table))?;
        }
        let shapes = crate::postgres::sync_tables::read(&self.client, tables, false)
            .await
            .map_err(|e| TransferOperation::Sync.error(&e, "source table check"))?;
        crate::sync::preflight::check_source(&shapes)?;
        Ok(shapes)
    }

    /// Lets a cancellation reach the source while the guard lives.
    fn admit_sync_source<'a>(
        &self,
        cancellation: &'a StatementCancellation,
    ) -> Result<ExecutingCancelGuard<'a>, Diagnostic> {
        cancellation
            .admit(self.cancel_handle().on("the source"))
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagnosticKind::Cancelled,
                    "the copy was cancelled before it was sent",
                    "synchronizing data",
                )
            })
    }

    async fn count_sync_table(&self, table: &TableShape) -> Result<SyncTableProgress, Diagnostic> {
        let start = Instant::now();
        let count_sql = format!("SELECT count(*) FROM {}", table.own_rows_sql());
        let row = self
            .client
            .query_one(&count_sql, &[])
            .await
            .map_err(|e| sync_table_error(&e, "source dry-run count", &table.key))?;
        let count: i64 = row.get(0);
        Ok(SyncTableProgress {
            key: table.key.clone(),
            status: SyncTableStatus::DryRun,
            rows_copied: count as u64,
            bytes_transferred: 0,
            duration_ms: start.elapsed().as_millis() as u64,
            message: Some("Dry run: rows counted, nothing written".to_string()),
        })
    }

    /// The COPY resources leave scope before the caller can roll back the transaction.
    async fn stream_sync_table(
        &self,
        transaction: &Transaction<'_>,
        table: &TableShape,
        cancellation: &StatementCancellation,
    ) -> Result<SyncTableProgress, Diagnostic> {
        use futures_util::SinkExt;

        let start = Instant::now();
        let source_executing = self.admit_sync_source(cancellation)?;
        let key = &table.key;
        let (copy_out_sql, copy_in_sql) = table.copy_statements();

        let stream = self
            .client
            .copy_out(&copy_out_sql)
            .await
            .map_err(|e| sync_table_error(&e, "source COPY startup", key))?;
        let sink = transaction
            .copy_in(&copy_in_sql)
            .await
            .map_err(|e| sync_table_error(&e, "destination COPY startup", key))?;

        let mut stream = std::pin::pin!(stream);
        let mut sink = std::pin::pin!(sink);

        let mut bytes_transferred: u64 = 0;
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| sync_table_error(&e, "source COPY read", key))?;
            bytes_transferred += chunk.len() as u64;
            if let Err(error) = sink.as_mut().send(chunk).await {
                // Otherwise the source would send the rest of the table before
                // it reads the ROLLBACK.
                let _ = self.cancel_handle().cancel().await;
                return Err(sync_table_error(&error, "destination COPY write", key));
            }
        }
        drop(source_executing);
        let rows_copied = sink
            .finish()
            .await
            .map_err(|e| sync_table_error(&e, "destination COPY completion", key))?;

        Ok(SyncTableProgress {
            key: key.clone(),
            status: SyncTableStatus::Completed,
            rows_copied,
            bytes_transferred,
            duration_ms: start.elapsed().as_millis() as u64,
            message: None,
        })
    }

    /// The exclusive borrow owns every request on the destination through COMMIT.
    /// A dry run makes the same checks in a read-only transaction and ends it.
    ///
    /// A cancellation drops the statements that are still running, which also
    /// ends an unfinished COPY FROM. `ROLLBACK` then waits behind them, so its
    /// answer proves that the destination stopped. An empty query proves the
    /// same for the source.
    async fn write_sync_tables(
        &self,
        destination: &mut Session,
        source: &[TableShape],
        truncate_order: &[TableKey],
        options: &crate::sync::SyncOptions<'_>,
        cancellation: &StatementCancellation,
    ) -> Result<SyncedTables, Diagnostic> {
        destination
            .require_autocommit(
                "the destination sync",
                "synchronizing data",
                "destination write",
            )
            .await?;
        let destination_handle = destination.cancel_handle().on("the destination");
        // Only a dry run states the access mode. READ WRITE would undo a session
        // that was opened read-only.
        let mut transaction = destination.client.build_transaction();
        if options.dry_run {
            transaction = transaction.read_only(true);
        }
        let transaction = transaction
            .start()
            .await
            .map_err(|e| TransferOperation::Sync.error(&e, "destination begin"))?;
        let copy = async {
            // A role, a database or a standby can make the session read-only.
            let read_only: String = transaction
                .query_one("SELECT current_setting('transaction_read_only')", &[])
                .await
                .and_then(|row| row.try_get(0))
                .map_err(|e| TransferOperation::Sync.error(&e, "destination access mode"))?;
            if !options.dry_run && read_only == "on" {
                return Err(crate::sync::read_only_destination(
                    "the server opens its sessions read-only, as a standby does, or a role or database with default_transaction_read_only",
                ));
            }
            let session_local = source.iter().all(|table| table.key.schema == "pg_temp");
            if !session_local && self.same_sync_database(&transaction).await? {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "source and destination are the same PostgreSQL database",
                    "synchronizing data",
                )
                .next_action("select a different destination database"));
            }
            transaction
                .batch_execute("SET LOCAL row_security = off")
                .await
                .map_err(|e| TransferOperation::Sync.error(&e, "destination setup"))?;
            let shapes = check_sync_destination(&transaction, source, options).await?;
            let mut copied = SyncedTables {
                sequences: shapes
                    .iter()
                    .flat_map(|table| table.sequences.iter().cloned())
                    .collect(),
                ..Default::default()
            };
            if options.dry_run {
                let _executing = self.admit_sync_source(cancellation)?;
                for table in source {
                    copied.progress.push(self.count_sync_table(table).await?);
                }
                return Ok(copied);
            }
            hold_sync_destination(&transaction, &shapes, truncate_order, options).await?;
            // Nothing can change the tables now, so this check is the one that counts.
            // The first one refused before anything was locked or truncated.
            let shapes = check_sync_destination(&transaction, source, options).await?;
            copied.triggers = crate::sync::preflight::triggers_of(&shapes);
            for table in source {
                copied.progress.push(
                    self.stream_sync_table(&transaction, table, cancellation)
                        .await?,
                );
            }
            Ok(copied)
        };
        let copied = {
            // Withdrawn before ROLLBACK or COMMIT, so that neither is cancelled.
            let _executing = cancellation.admit(destination_handle);
            cancellation.until_requested(copy).await
        };
        let copied = match copied {
            Some(Ok(copied)) if cancellation.admit_commit() => copied,
            Some(Err(mut diagnostic)) if !cancellation.is_cancelled() => {
                if transaction.rollback().await.is_err() {
                    diagnostic = diagnostic
                        .likely_cause("PostgreSQL did not acknowledge the destination rollback")
                        .next_action(
                            "check the destination and its transaction state before continuing",
                        );
                } else if diagnostic.kind == DiagnosticKind::Connection {
                    diagnostic = diagnostic
                        .likely_cause("PostgreSQL confirmed the destination rollback")
                        .next_action("reconnect before starting another sync");
                }
                return Err(diagnostic);
            }
            _ => {
                let (rolled_back, source) =
                    tokio::join!(transaction.rollback(), self.client.transaction_status());
                return Err(sync_cancelled(source.is_ok(), Some(rolled_back.is_ok())));
            }
        };
        transaction.commit().await.map_err(|error| {
            transfer_commit_error(&error, TransferOperation::Sync, "destination commit")
        })?;
        Ok(copied)
    }

    /// A fresh database-scoped marker identifies the actual destination through aliases.
    async fn same_sync_database(&self, transaction: &Transaction<'_>) -> Result<bool, Diagnostic> {
        use std::hash::{BuildHasher, RandomState};

        // Two int4 keys appear as unsigned OIDs with objsubid 2 in pg_locks.
        const HELD: &str = "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_locks \
            WHERE locktype = 'advisory' AND granted AND objsubid = 2 \
            AND database = (SELECT oid FROM pg_catalog.pg_database WHERE datname = pg_catalog.current_database()) \
            AND classid = $1 AND objid = $2 AND pid = COALESCE($3, pg_catalog.pg_backend_pid()))";
        const ACQUIRE: &str = "SELECT pg_catalog.pg_backend_pid(), pg_catalog.pg_try_advisory_xact_lock($1::int4, $2::int4)";
        let marker = RandomState::new().hash_one(());
        let high = (marker >> 32) as u32;
        let low = marker as u32;
        let collision = || {
            Diagnostic::new(
                DiagnosticKind::Query,
                "could not reserve a fresh destination database marker",
                "checking the sync destination",
            )
        };
        // PostgreSQL permits reentrant locks. A session-level lock already held
        // by this backend would outlive the transaction, so refuse that collision.
        let held = transaction
            .query_one(HELD, &[&high, &low, &None::<i32>])
            .await
            .map_err(|e| TransferOperation::Sync.error(&e, "destination identity check"))?;
        if held.get::<_, bool>(0) {
            return Err(collision());
        }
        let acquired = transaction
            .query_one(ACQUIRE, &[&(high as i32), &(low as i32)])
            .await
            .map_err(|e| TransferOperation::Sync.error(&e, "destination identity check"))?;
        if !acquired.get::<_, bool>(1) {
            return Err(collision());
        }
        let pid: i32 = acquired.get(0);
        let observed = self
            .client
            .query_one(HELD, &[&high, &low, &Some(pid)])
            .await
            .map_err(|e| TransferOperation::Sync.error(&e, "source identity check"))?;
        Ok(observed.get(0))
    }

    /// Executes an end-to-end topological cross-database copy and synchronization pipeline.
    ///
    /// Cancelling asks both servers to stop, until the destination `COMMIT` is
    /// sent. It is reported as cancelled only once both have answered.
    pub async fn execute_sync_pipeline(
        &self,
        target_session: Option<&mut Session>,
        options: &crate::sync::SyncOptions<'_>,
        cancellation: &StatementCancellation,
    ) -> Result<crate::sync::SyncReport, Diagnostic> {
        let start = std::time::Instant::now();
        let graph = self
            .read_sync_source(
                cancellation,
                self.discover_selected_tables(options.schema, options.tables),
            )
            .await?;
        let plan = graph.compute_sync_plan();

        let target_endpoint = target_session
            .as_deref()
            .unwrap_or(self)
            .info
            .target
            .clone();
        let copied = if plan.insert_order.is_empty() {
            SyncedTables::default()
        } else {
            if target_session.is_none() && !options.dry_run {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "a target database connection is required for data synchronization",
                    "synchronizing data",
                ));
            }
            self.copy_from_snapshot(
                target_session,
                &plan.insert_order,
                &plan.truncate_order,
                options,
                cancellation,
            )
            .await?
        };

        let progress = &copied.progress;
        Ok(crate::sync::SyncReport {
            source_endpoint: self.info.target.clone(),
            target_endpoint,
            total_rows: progress.iter().map(|p| p.rows_copied).sum(),
            total_bytes: progress.iter().map(|p| p.bytes_transferred).sum(),
            total_duration_ms: start.elapsed().as_millis() as u64,
            has_cycles: plan.has_cycles,
            dry_run: options.dry_run,
            triggers: copied.triggers,
            sequences: copied.sequences,
            table_progress: copied.progress,
        })
    }

    /// Discovers routine signatures in the database with optional schema and name filtering.
    pub async fn discover_routines(
        &self,
        schema: Option<&str>,
        routine_name: Option<&str>,
    ) -> Result<Vec<crate::routine::RoutineSignature>, Diagnostic> {
        self.refuse_in_open_transaction("the routine list").await?;
        read_past_drops(|| {
            crate::postgres::metadata::discover_routines(&self.client, schema, routine_name)
        })
        .await
    }

    /// Finds the one routine that `readings` of a typed name stand for.
    ///
    /// Several matches are refused with each signature, because choosing one
    /// could call the wrong routine and keep what it changed. Nothing is called.
    pub async fn find_routine(
        &self,
        readings: &[crate::query::identifiers::RoutineReading],
    ) -> Result<crate::routine::RoutineSignature, Diagnostic> {
        let attempted = "finding the routine to call";
        let mut found = Vec::new();
        for reading in readings {
            if reading.argument_types.is_none() {
                found.extend(
                    self.discover_routines(Some(&reading.schema), Some(&reading.name))
                        .await?,
                );
                continue;
            }
            match crate::postgres::metadata::routine_by_signature(
                &self.client,
                &reading.to_string(),
            )
            .await
            {
                Ok(routine) => found.extend(routine),
                // The text is a whole name that exists, so it need not also
                // read as argument types.
                Err(_) if !found.is_empty() => {}
                Err(mut diagnostic) if diagnostic.kind == DiagnosticKind::Query => {
                    diagnostic.kind = DiagnosticKind::Usage;
                    diagnostic.headline =
                        format!("cannot look up routine {reading}: {}", diagnostic.headline);
                    diagnostic.attempted = attempted.to_owned();
                    diagnostic.statement_number = None;
                    diagnostic.position = None;
                    return Err(diagnostic.next_action(
                        "check the argument types. One outside the search path needs its schema, as in app.mood",
                    ));
                }
                Err(diagnostic) => return Err(diagnostic),
            }
        }

        let signatures = |routines: &[crate::routine::RoutineSignature]| {
            let listed: Vec<_> = routines.iter().map(|r| r.identity.as_str()).collect();
            crate::query::value::sanitize_for_display(&listed.join("; "))
        };
        if found.len() > 1 {
            let refusal = Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "{} routines match, so none was called: {}",
                    found.len(),
                    signatures(&found)
                ),
                attempted,
            );
            return Err(match readings {
                // Without quotes, a listed signature would be read both ways again.
                [name, signature] => refusal
                    .likely_cause("this text is one routine's whole name and another's signature")
                    .next_action(format!(
                        "quote the name: {signature} is the signature, and {name} is the whole name"
                    )),
                _ => refusal
                    .likely_cause(
                        "the name is overloaded, and only the argument types tell them apart",
                    )
                    .next_action(
                        "pass one of these signatures in place of the name, in single quotes for the shell",
                    ),
            });
        }
        if let Some(routine) = found.pop() {
            return Ok(routine);
        }

        // The last reading is the signature when there is one.
        let typed = readings.last().map(ToString::to_string).unwrap_or_default();
        let missing = Diagnostic::new(
            DiagnosticKind::Usage,
            format!("routine {typed} not found"),
            attempted,
        );
        let overloads = match readings.last() {
            Some(reading) if reading.argument_types.is_some() => {
                self.discover_routines(Some(&reading.schema), Some(&reading.name))
                    .await?
            }
            _ => Vec::new(),
        };
        Err(if overloads.is_empty() {
            missing
                .likely_cause(
                    "the function or procedure name does not exist in the specified schema",
                )
                .next_action("verify the schema and routine name in the object tree")
        } else {
            missing
                .likely_cause("a routine with that name exists, but not with these argument types")
                .next_action(format!("pass one of these: {}", signatures(&overloads)))
        })
    }

    /// The lower of `limit` and the session's own `statement_timeout`, in milliseconds.
    ///
    /// A limit of the client is a ceiling. It never gives a statement more time
    /// than the user, the role or the database allows.
    async fn at_most_statement_timeout(&self, limit: u64) -> Result<u64, Diagnostic> {
        let row = self
            .client
            .query_one(
                "SELECT setting::bigint FROM pg_catalog.pg_settings \
                 WHERE name OPERATOR(pg_catalog.=) 'statement_timeout'",
                &[],
            )
            .await
            .map_err(|error| from_query_error(&error, 0))?;
        let session = u64::try_from(row.get::<_, i64>(0)).unwrap_or(0);
        Ok(if session == 0 {
            limit
        } else {
            session.min(limit)
        })
    }

    /// Ends the transaction of a routine call that failed before any `COMMIT` was
    /// sent, and says whether the server confirmed the rollback.
    ///
    /// Where the connection is gone, `diagnostic` says so instead. Nothing was
    /// kept then either, because PostgreSQL never commits for a lost client.
    async fn roll_back_routine_call(&self, diagnostic: &mut Diagnostic) -> bool {
        const NOT_KEPT: &str = "the server, a proxy or the network ended the session. No COMMIT \
                                was sent, so PostgreSQL rolls the call back";
        const RECONNECT: &str =
            "reconnect before calling it again. Nothing is retried automatically.";

        if diagnostic.kind == DiagnosticKind::Connection {
            diagnostic.headline =
                "the connection closed during the routine call, so its changes were not kept"
                    .to_owned();
            diagnostic.likely_cause = Some(NOT_KEPT.to_owned());
            diagnostic.next_action = Some(RECONNECT.to_owned());
            return false;
        }
        if self.client.batch_execute("ROLLBACK").await.is_ok() {
            return true;
        }
        let (then, next) = if self.is_closed() {
            (
                ". The connection then closed, and its changes were not kept",
                RECONNECT,
            )
        } else {
            (
                ". Rollback could not be confirmed",
                "check the connection and transaction state before continuing",
            )
        };
        diagnostic.headline.push_str(then);
        diagnostic.next_action = Some(next.to_owned());
        false
    }

    /// Calls one routine, with its changes rolled back or kept, and captures its notices.
    ///
    /// A call with an argument that no parameter takes, or one PostgreSQL could
    /// not resolve, is refused before anything is sent.
    ///
    /// One that would run another overload is refused before the call is sent.
    ///
    /// The call holds the session's SQL gate and refuses to start unless the
    /// server reports the session outside a transaction block. Inside one, the
    /// rollback would end the caller's transaction and discard its work, and a
    /// call whose changes should be kept would only join it.
    pub async fn call_routine(
        &self,
        call: &crate::routine::RoutineCall,
        cancellation: &StatementCancellation,
    ) -> Result<crate::routine::RoutineExecutionResult, Diagnostic> {
        let crate::routine::RoutineCall { routine, options } = call;
        refuse_unused_argument(routine, &options.args)?;
        if let Some(reason) = crate::routine::call_refusal(routine, &options.args) {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("the routine was not called: {reason}"),
                "executing routine",
            ));
        }
        check_routine_timeout_semantics(routine, options)?;
        let withdrawn = || {
            Diagnostic::new(
                DiagnosticKind::Cancelled,
                "the routine call was cancelled before it was sent",
                "executing routine",
            )
        };
        let _gate = self
            .wait_for_user_sql(cancellation)
            .await
            .ok_or_else(withdrawn)?;
        self.require_autocommit("the routine call", "executing routine", "routine call")
            .await?;
        let _executing = cancellation
            .admit(self.cancel_handle())
            .ok_or_else(withdrawn)?;
        super::overload::check(&self.client, &self.notices, routine, &options.args).await?;
        if cancellation.is_cancelled() {
            return Err(withdrawn());
        }
        let timeout_ms = match options.timeout_ms {
            Some(limit) => Some(self.at_most_statement_timeout(limit).await?),
            None => None,
        };
        let sql = crate::routine::build_test_harness_sql_with_timeout(
            routine,
            &options.args,
            options.rollback_savepoint,
            timeout_ms,
        );

        let (query_messages, elapsed_ms, captured_notices) = if let Some(timeout_ms) = timeout_ms {
            // PostgreSQL starts the statement_timeout timer once per simple-query
            // protocol message using the value in effect before the message begins.
            // Sending BEGIN + SET LOCAL in its own message ensures the timeout applies
            // to the routine call itself and vanishes when the transaction ends.
            let timeout_sql = crate::routine::local_statement_timeout_sql(timeout_ms);
            let setup_sql = if options.rollback_savepoint {
                format!("BEGIN;\n{timeout_sql}\nSAVEPOINT ignatius_routine_test;")
            } else {
                format!("BEGIN;\n{timeout_sql}")
            };
            if let Err(error) = self.client.batch_execute(&setup_sql).await {
                let diagnostic = from_query_error(&error, 1);
                if !self.is_closed() {
                    let _ = self.client.batch_execute("ROLLBACK").await;
                }
                return Err(diagnostic);
            }

            // A cancel that arrived while the limit was set stopped nothing.
            if cancellation.is_cancelled() {
                self.client
                    .batch_execute("ROLLBACK")
                    .await
                    .map_err(|error| from_query_error(&error, 1))?;
                return Err(withdrawn());
            }

            let call_sql = crate::routine::build_routine_call_sql(routine, &options.args);
            let operation = self.notices.begin(crate::query::result::NoticeScope::Query);
            let start = std::time::Instant::now();
            let query_messages = match self.client.simple_query(&call_sql).await {
                Ok(messages) => messages,
                Err(error) => {
                    let mut diagnostic = from_query_error(&error, 1);
                    let rolled_back = self.roll_back_routine_call(&mut diagnostic).await;
                    if rolled_back
                        && !options.rollback_savepoint
                        && !cancellation.is_cancelled()
                        && error.code() == Some(&tokio_postgres::error::SqlState::QUERY_CANCELED)
                    {
                        let limit = std::time::Duration::from_millis(timeout_ms).as_secs_f64();
                        diagnostic.headline.push_str(&format!(
                            ". The call had {limit} s, and its changes were not kept"
                        ));
                    }
                    return Err(diagnostic);
                }
            };
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

            let finish_sql = if options.rollback_savepoint {
                "ROLLBACK TO SAVEPOINT ignatius_routine_test;\nROLLBACK;"
            } else {
                "COMMIT;"
            };
            if let Err(error) = self.client.batch_execute(finish_sql).await {
                let mut diagnostic = from_query_error(&error, 1);
                if options.rollback_savepoint {
                    self.roll_back_routine_call(&mut diagnostic).await;
                } else if diagnostic.kind == DiagnosticKind::Connection {
                    diagnostic.headline = "the connection closed during the routine call, so \
                                               whether its changes were kept is unknown"
                        .to_owned();
                }
                return Err(diagnostic);
            }

            // A deferred trigger speaks at the commit, which belongs to the call.
            (query_messages, elapsed_ms, operation.deliver_statement())
        } else {
            let operation = self.notices.begin(crate::query::result::NoticeScope::Query);
            let start = std::time::Instant::now();
            let query_messages = match self.client.simple_query(&sql).await {
                Ok(messages) => messages,
                Err(error) => {
                    let mut diagnostic = from_query_error(&error, 1);
                    if options.rollback_savepoint {
                        // An error skips the harness's own ROLLBACK, which would
                        // leave the session inside its failed transaction.
                        self.roll_back_routine_call(&mut diagnostic).await;
                    } else if diagnostic.kind == DiagnosticKind::Connection {
                        diagnostic.headline = "the connection closed during the routine call, so \
                                                   whether its changes were kept is unknown"
                            .to_owned();
                    }
                    return Err(diagnostic);
                }
            };
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            let captured_notices = operation.deliver_statement();
            (query_messages, elapsed_ms, captured_notices)
        };

        let notices = captured_notices
            .into_iter()
            .map(|n| crate::routine::RoutineNotice {
                severity: n.severity,
                message: n.message,
                detail: n.detail,
                hint: n.hint,
                context: n.context,
            })
            .collect();

        let mut columns = Vec::new();
        let mut rows = Vec::new();

        for msg in query_messages {
            match msg {
                // Arrives also when no row follows.
                tokio_postgres::SimpleQueryMessage::RowDescription(described) => {
                    columns = described
                        .iter()
                        .map(|column| column.name().to_owned())
                        .collect();
                }
                tokio_postgres::SimpleQueryMessage::Row(row) => {
                    rows.push(
                        (0..row.len())
                            .map(|i| Cell::from_option(row.get(i)))
                            .collect(),
                    );
                }
                _ => {}
            }
        }

        Ok(crate::routine::RoutineExecutionResult {
            routine_name: format!("{}.{}", routine.schema, routine.name),
            success: true,
            columns,
            rows,
            notices,
            elapsed_ms,
            rolled_back: options.rollback_savepoint,
            executed_sql: sql,
        })
    }

    /// Profiles a PL/pgSQL routine with `plpgsql_check`, or with the built-in
    /// static inspection when the extension is absent, fails or finds nothing.
    /// The report says which one its findings came from.
    ///
    /// It also calls the routine once, rolled back, with `args`, and with the
    /// default or NULL for each parameter that has none there. An argument that
    /// no parameter takes is refused, and then nothing is done.
    /// The report says so when that call fails, because the rest still stands,
    /// and when it is not made, because only a trigger can run the routine.
    pub async fn profile_routine(
        &self,
        routine: &crate::routine::RoutineSignature,
        args: &std::collections::BTreeMap<String, crate::routine::RoutineArgument>,
    ) -> Result<crate::routine::RoutineProfileReport, Diagnostic> {
        refuse_unused_argument(routine, args)?;
        self.refuse_in_open_transaction("the routine profile")
            .await?;
        let extension_schema: Option<String> = self
            .client
            .query_opt(
                "SELECT n.nspname::text FROM pg_catalog.pg_extension e \
                 JOIN pg_catalog.pg_namespace n ON n.oid = e.extnamespace \
                 WHERE e.extname = 'plpgsql_check'",
                &[],
            )
            .await
            .map_err(|error| from_query_error(&error, 1))?
            .map(|row| row.get(0));

        let mut findings = Vec::new();
        let mut plpgsql_check_error = None;
        if let Some(extension_schema) = &extension_schema {
            match self.plpgsql_check(extension_schema, routine).await {
                Ok(checked) => findings = checked,
                Err(error) => plpgsql_check_error = Some(error),
            }
        }
        let analyzer = if findings.is_empty() {
            findings = crate::routine::static_inspect_routine_source(routine);
            crate::routine::RoutineAnalyzer::Builtin
        } else {
            crate::routine::RoutineAnalyzer::PlpgsqlCheck
        };

        let sample = crate::routine::RoutineCall {
            routine: routine.clone(),
            options: crate::routine::RoutineExecutionOptions {
                args: args.clone(),
                rollback_savepoint: true,
                timeout_ms: Some(10000),
            },
        };
        let skipped = routine.trigger_only_reason();
        let mut report = crate::routine::RoutineProfileReport {
            routine: routine.clone(),
            findings,
            analyzer,
            invocation_sql: None,
            notices: Vec::new(),
            elapsed_ms: None,
            sample_call_error: None,
            sample_call_skipped: skipped.map(str::to_owned),
            rolled_back: skipped.is_none(),
            has_plpgsql_check: extension_schema.is_some(),
            plpgsql_check_error,
        };
        if skipped.is_some() {
            return Ok(report);
        }
        match self
            .call_routine(&sample, &StatementCancellation::new())
            .await
        {
            Ok(result) => {
                report.elapsed_ms = Some(result.elapsed_ms);
                report.notices = result.notices;
                report.invocation_sql = Some(result.executed_sql);
                report.rolled_back = result.rolled_back;
            }
            Err(diagnostic) => {
                report.invocation_sql = Some(crate::routine::build_routine_call_sql(
                    routine,
                    &sample.options.args,
                ));
                report.sample_call_error = Some(diagnostic.into());
            }
        }
        Ok(report)
    }

    /// Asks the `plpgsql_check` extension about one routine.
    ///
    /// The extension refuses a table trigger function without a table, so it is
    /// given each one whose triggers use the function. An event trigger function
    /// has none, and the extension refuses to be given one.
    async fn plpgsql_check(
        &self,
        extension_schema: &str,
        routine: &crate::routine::RoutineSignature,
    ) -> Result<Vec<crate::routine::ProfileFinding>, crate::routine::RoutineCallError> {
        let needs_table =
            routine.language == "plpgsql" && routine.return_type.as_deref() == Some("trigger");
        let has_trigger = needs_table
            && self
                .client
                .query_one(&crate::routine::has_trigger_sql(&routine.identity), &[])
                .await
                .map_err(|error| from_query_error(&error, 1))?
                .get(0);
        let sql = crate::routine::plpgsql_check_sql(
            extension_schema,
            &routine.identity,
            has_trigger && !crate::routine::comment_names_checked_table(&routine.source),
        );
        let checked = self.client.query(&sql, &[]).await.and_then(|rows| {
            rows.iter()
                .map(|row| {
                    let table: Option<String> = row.try_get("table_name")?;
                    let triggers: Option<Vec<String>> = row.try_get("triggers")?;
                    let line: Option<i32> = row.try_get("lineno")?;
                    Ok(crate::routine::ProfileFinding {
                        code: "plpgsql_check".to_owned(),
                        severity: crate::routine::plpgsql_check_severity(row.try_get("level")?),
                        message: row.try_get("message")?,
                        line: line.and_then(|line| usize::try_from(line).ok()),
                        statement: row.try_get("statement")?,
                        detail: row.try_get("detail")?,
                        hint: row.try_get("hint")?,
                        tables: table
                            .zip(triggers)
                            .map(|(name, triggers)| crate::routine::CheckedTable { name, triggers })
                            .into_iter()
                            .collect(),
                    })
                })
                .collect()
        });
        match checked {
            Ok(findings) => Ok(crate::routine::merge_tables(findings)),
            Err(error) => {
                let refused =
                    error.code() == Some(&tokio_postgres::error::SqlState::INVALID_PARAMETER_VALUE);
                let mut error: crate::routine::RoutineCallError =
                    from_query_error(&error, 1).into();
                if refused && needs_table && !has_trigger {
                    error.message.push_str(
                        ". No trigger uses this function, so there is no table to check it against",
                    );
                }
                Err(error)
            }
        }
    }

    /// Returns the captured asynchronous notifications received since the connection opened (`033-listen-notify-and-maintenance-ops`).
    ///
    /// Only the newest [`KEPT_NOTIFICATIONS`] are kept until they are taken. The
    /// answer counts the older ones.
    pub async fn notifications(&self) -> crate::ops::TakenNotifications {
        self.notifications.queue().waiting()
    }

    /// Forgets the first `received` notifications, dropped ones included, and
    /// keeps those that arrived after them.
    pub fn forget_notifications(&self, received: u64) {
        self.notifications.queue().forget(received);
    }

    /// Takes the notifications that arrived since the last call, with a count of
    /// those that were dropped because too many were waiting.
    pub fn take_notifications(&self) -> crate::ops::TakenNotifications {
        self.notifications.queue().take()
    }

    /// Changes how many notifications wait to be taken before the oldest is
    /// dropped.
    pub fn keep_notifications(&self, limit: usize) {
        self.notifications.queue().set_limit(limit);
    }

    /// Returns once a notification arrived or the connection ended, also when
    /// that happened after the last call.
    pub async fn notification_arrived(&self) {
        self.notifications.changed.notified().await;
    }

    /// Executes a database maintenance operation (VACUUM, ANALYZE, REINDEX, CLUSTER) with notice and duration telemetry (`033-listen-notify-and-maintenance-ops`).
    ///
    /// It runs under this session's own `statement_timeout` and `lock_timeout`.
    /// Nothing here sets or restores a limit, so whoever opened the session
    /// decides how long maintenance may take.
    pub async fn execute_maintenance(
        &self,
        options: &crate::ops::MaintenanceOptions,
    ) -> Result<crate::ops::MaintenanceResult, Diagnostic> {
        let _gate = self.user_sql_gate.lock().await;
        self.execute_maintenance_locked(options).await
    }

    /// [`Self::execute_maintenance`] on a session the user is also working in.
    ///
    /// It can be cancelled, and it refuses to start inside a transaction:
    /// `VACUUM` cannot run there, and the others would hold their locks until
    /// the user ended it.
    pub async fn execute_maintenance_cancellable(
        &self,
        options: &crate::ops::MaintenanceOptions,
        cancellation: &StatementCancellation,
    ) -> Result<crate::ops::MaintenanceResult, Diagnostic> {
        let withdrawn = || {
            Diagnostic::new(
                DiagnosticKind::Cancelled,
                "maintenance was cancelled before it was sent",
                "executing maintenance command",
            )
        };
        let _gate = self
            .wait_for_user_sql(cancellation)
            .await
            .ok_or_else(withdrawn)?;
        self.require_autocommit(
            "maintenance",
            "executing maintenance command",
            "maintenance command",
        )
        .await?;
        let _execution = cancellation
            .admit(self.cancel_handle())
            .ok_or_else(withdrawn)?;
        self.execute_maintenance_locked(options).await
    }

    /// Reads the time limits a maintenance run on this session would have.
    ///
    /// The server is asked, because a role or database default and a `SET` typed
    /// in the editor both count and neither is known here.
    ///
    /// # Errors
    ///
    /// Returns a reason fit for the screen when the session is busy, is inside a
    /// transaction, or does not answer.
    pub async fn maintenance_limits(&self) -> Result<crate::ops::MaintenanceLimits, String> {
        let row = self
            .read_shared_catalogue(single_row(
                &self.client,
                "SELECT current_setting('statement_timeout') AS statement, \
                 current_setting('lock_timeout') AS lock, \
                 current_setting('transaction_timeout', true) AS transaction",
            ))
            .await
            .map_err(|deferral| {
                match deferral {
                    CatalogueDeferral::Busy => "the query connection is busy",
                    CatalogueDeferral::Transaction => {
                        "a transaction is open on the query connection"
                    }
                    CatalogueDeferral::StateUnknown => {
                        "the query connection's transaction state is unknown"
                    }
                }
                .to_owned()
            })?
            .map_err(|err| from_query_error(&err, 0).headline)?
            .ok_or_else(|| "PostgreSQL did not report them".to_owned())?;
        let read = |name: &str| row.get(name).map(str::to_owned);
        match (read("statement"), read("lock")) {
            (Some(statement_timeout), Some(lock_timeout)) => Ok(crate::ops::MaintenanceLimits {
                statement_timeout,
                lock_timeout,
                transaction_timeout: read("transaction"),
            }),
            _ => Err("PostgreSQL did not report them".to_owned()),
        }
    }

    async fn execute_maintenance_locked(
        &self,
        options: &crate::ops::MaintenanceOptions,
    ) -> Result<crate::ops::MaintenanceResult, Diagnostic> {
        check_maintenance_session_guards(&self.info, options)?;
        let mut options = options.clone();
        if options.target.is_none()
            && matches!(
                options.kind,
                crate::ops::MaintenanceKind::Reindex {
                    scope: crate::ops::ReindexScope::Database,
                    ..
                }
            )
        {
            // The server's answer, because a pooler can map the requested name
            // to another database.
            let row = single_row(&self.client, "SELECT pg_catalog.current_database()")
                .await
                .map_err(|e| from_query_error(&e, 1))?;
            options.target = row
                .as_ref()
                .and_then(|row| row.get(0))
                .map(crate::query::identifiers::quote_identifier);
        }
        let sql = crate::ops::build_maintenance_sql(&options).map_err(|e| {
            Diagnostic::new(DiagnosticKind::Usage, e, "validating maintenance options")
        })?;

        let operation = self.notices.begin(crate::query::result::NoticeScope::Query);

        let start = std::time::Instant::now();
        let query_res = self.client.simple_query(&sql).await;
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

        match query_res {
            Ok(_) => {
                let captured = operation.deliver_statement();
                let outcome = crate::ops::MaintenanceOutcome::read(&options, &captured);
                Ok(crate::ops::MaintenanceResult {
                    executed_sql: sql,
                    success: outcome != crate::ops::MaintenanceOutcome::TargetSkipped,
                    elapsed_ms,
                    notices: captured.into_iter().map(Notice::into_text).collect(),
                    message: outcome.message(elapsed_ms),
                })
            }
            Err(e) => {
                // The error shows none of them, so they count as abandoned.
                drop(operation.take_statement());
                let mut diagnostic = from_query_error(&e, 1);
                if diagnostic.kind == DiagnosticKind::Connection {
                    diagnostic.headline =
                        "the connection was lost during maintenance; its outcome is unknown"
                            .to_owned();
                }
                Err(diagnostic)
            }
        }
    }

    /// Queries active maintenance progress telemetry from pg_stat_progress_* (`033-listen-notify-and-maintenance-ops`).
    pub async fn query_maintenance_progress(
        &self,
    ) -> Result<Vec<crate::ops::MaintenanceProgressEntry>, Diagnostic> {
        self.refuse_in_open_transaction("the progress list").await?;
        crate::postgres::metadata::query_maintenance_progress(&self.client).await
    }

    /// Subscribes to an asynchronous pub/sub channel using LISTEN (`033-listen-notify-and-maintenance-ops`).
    pub async fn listen_channel(&self, channel: &str) -> Result<(), Diagnostic> {
        self.refuse_in_open_transaction("LISTEN").await?;
        self.check_lasts(Leaves::Subscription).await?;
        let sql = crate::ops::build_listen_sql(channel);
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|e| from_query_error(&e, 1))
    }

    /// The channels this session listens on, however it came to do so. `None` when
    /// the server does not say, for example in a failed transaction.
    pub async fn listening_channels(&self) -> Option<Vec<String>> {
        let rows = self
            .client
            .query(
                "SELECT channel::text FROM pg_catalog.pg_listening_channels() AS channel ORDER BY 1",
                &[],
            )
            .await
            .ok()?;
        Some(rows.iter().map(|row| row.get(0)).collect())
    }

    /// Unsubscribes from an asynchronous pub/sub channel using UNLISTEN (`033-listen-notify-and-maintenance-ops`).
    pub async fn unlisten_channel(&self, channel: &str) -> Result<(), Diagnostic> {
        self.refuse_in_open_transaction("UNLISTEN").await?;
        self.check_lasts(Leaves::Subscription).await?;
        let sql = crate::ops::build_unlisten_sql(channel);
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|e| from_query_error(&e, 1))
    }

    /// Dispatches an asynchronous notification using NOTIFY (`033-listen-notify-and-maintenance-ops`).
    pub async fn notify_channel(
        &self,
        channel: &str,
        payload: Option<&str>,
    ) -> Result<(), Diagnostic> {
        self.refuse_in_open_transaction("NOTIFY").await?;
        let sql = crate::ops::build_notify_sql(channel, payload);
        self.client
            .batch_execute(&sql)
            .await
            .map_err(|e| from_query_error(&e, 1))
    }

    /// The columns of the table that an import can name, in the order of the table.
    /// None when there is no such table.
    pub async fn import_columns(
        &self,
        schema: &str,
        table: &str,
    ) -> Result<Vec<crate::transfer::header::TargetColumn>, Diagnostic> {
        let _guard = self.user_sql_gate.lock().await;
        crate::postgres::metadata::import_columns(&self.client, schema, table).await
    }

    /// Executes a bulk data import using `COPY ... FROM STDIN`.
    ///
    /// A transactional import owns its transaction and must start in autocommit.
    /// Dry-run requires acknowledged rollback.
    pub async fn execute_import(
        &self,
        options: &crate::transfer::ImportOptions,
        data: &[u8],
    ) -> Result<crate::transfer::ImportResult, Diagnostic> {
        self.execute_import_from(options, data).await
    }

    /// [`Self::execute_import`] from a source that is read as it is sent, so its
    /// size is not a limit. A source that fails part way loads nothing.
    pub async fn execute_import_from(
        &self,
        options: &crate::transfer::ImportOptions,
        source: impl std::io::Read,
    ) -> Result<crate::transfer::ImportResult, Diagnostic> {
        self.execute_import_while_current(options, source, || true)
            .await
    }

    /// Executes on this captured session while its one-shot admission remains current.
    pub(crate) async fn execute_import_while_current(
        &self,
        options: &crate::transfer::ImportOptions,
        source: impl std::io::Read,
        current: impl Fn() -> bool,
    ) -> Result<crate::transfer::ImportResult, Diagnostic> {
        if options.dry_run && !options.transactional {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "dry-run import requires a transaction",
                "importing data",
            )
            .next_action("enable transactional import; no COPY was started"));
        }

        let _guard = self.user_sql_gate.lock().await;
        // A previous query can outlive this approval while it holds the gate.
        if !current() {
            return Err(import_session_changed());
        }
        let start = std::time::Instant::now();

        if options.transactional {
            self.require_autocommit("the transaction-wrapped import", "importing data", "COPY")
                .await?;
            if !current() {
                return Err(import_session_changed());
            }
            self.client
                .batch_execute("BEGIN;")
                .await
                .map_err(|e| from_query_error(&e, 1))?;
        }

        // BEGIN may have waited for the server after admission. Only this empty,
        // client-owned wrapper may be rolled back when the approval has expired.
        let copied = if current() {
            self.copy_import(options, source).await
        } else {
            Err(import_session_changed())
        };
        let (rows, bytes_processed) = match copied {
            Ok(counts) => counts,
            Err(mut diagnostic) => {
                if options.transactional && self.client.batch_execute("ROLLBACK;").await.is_err() {
                    diagnostic
                        .headline
                        .push_str(". Rollback could not be confirmed");
                    diagnostic = diagnostic.next_action(
                        "check the connection and transaction state before continuing",
                    );
                }
                return Err(diagnostic);
            }
        };

        let status = if options.dry_run {
            self.client.batch_execute("ROLLBACK;").await.map_err(|_| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "dry-run import completed, but rollback could not be confirmed",
                    "rolling back dry-run import",
                )
                .likely_cause("the server did not acknowledge ROLLBACK")
                .next_action("check the transaction state before continuing")
            })?;
            format!("Dry-run successful: verified {rows} rows (rolled back)")
        } else if options.transactional {
            self.client
                .batch_execute("COMMIT;")
                .await
                .map_err(|error| TransferOperation::Import.error(&error, "import commit"))?;
            format!("Committed {rows} rows")
        } else {
            format!("Imported {rows} rows")
        };

        Ok(crate::transfer::ImportResult {
            rows_imported: rows,
            bytes_processed,
            elapsed_ms: start.elapsed().as_millis() as u64,
            status,
        })
    }

    /// Owns the COPY sink so it drops before a caller attempts transaction cleanup.
    async fn copy_import(
        &self,
        options: &crate::transfer::ImportOptions,
        source: impl std::io::Read,
    ) -> Result<(u64, u64), Diagnostic> {
        use futures_util::SinkExt;
        use std::io::BufRead;

        let refused = |error: &_| TransferOperation::Import.error(error, "COPY import");
        let unreadable = |error: std::io::Error| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                "the import file could not be read to its end; nothing was imported",
                "importing data",
            )
            .likely_cause(error.to_string())
            .next_action("check the file, then import it again")
        };
        let mut source = std::io::BufReader::with_capacity(64 * 1024, source);
        let mut bytes = 0;
        if options.format == crate::transfer::TransferFormat::Tsv && options.has_header {
            bytes += crate::transfer::skip_text_header(&mut source).map_err(unreadable)?;
        }
        let copy_sql = crate::transfer::build_copy_from_sql(options);
        let sink = self.client.copy_in(&copy_sql).await.map_err(|error| {
            let mut diagnostic = refused(&error);
            // No part of the file was sent yet, so this message holds none of it. It
            // names the table or column that is missing.
            if let Some(db) = error.as_db_error()
                && diagnostic.kind == DiagnosticKind::Query
            {
                diagnostic.headline = format!("COPY import failed: {}", db.message());
                diagnostic
                    .technical
                    .retain(|field| field.label != "Privacy");
            }
            diagnostic
        })?;
        let mut sink = std::pin::pin!(sink.with_completion());
        loop {
            // Returning drops the sink, which makes PostgreSQL discard the COPY.
            let chunk = source.fill_buf().map_err(unreadable)?;
            let length = chunk.len();
            if length == 0 {
                break;
            }
            let chunk = bytes::Bytes::copy_from_slice(chunk);
            sink.as_mut()
                .send(chunk)
                .await
                .map_err(|error| refused(&error))?;
            source.consume(length);
            bytes += length as u64;
        }
        let rows = sink.finish().await.map_err(|error| refused(&error))?;
        Ok((rows, bytes))
    }

    /// Executes a bulk data export using `COPY ... TO STDOUT`.
    ///
    /// Buffers the data until PostgreSQL confirms completion of the COPY request.
    pub async fn execute_export(
        &self,
        options: &crate::transfer::ExportOptions,
    ) -> Result<Vec<u8>, Diagnostic> {
        let mut buffer = Vec::new();
        self.execute_export_to(options, |chunk| {
            buffer.extend_from_slice(chunk);
            Ok(())
        })
        .await?;
        Ok(buffer)
    }

    /// Delivers COPY chunks to a sink and returns the byte count after PostgreSQL
    /// confirms completion. The sink must defer publication until success.
    pub(crate) async fn execute_export_to(
        &self,
        options: &crate::transfer::ExportOptions,
        mut write: impl FnMut(&[u8]) -> Result<(), Diagnostic>,
    ) -> Result<u64, Diagnostic> {
        if let Some(refusal) =
            crate::transfer::text_header_refusal(options, &self.info.server_version)
        {
            return Err(refusal);
        }
        let _guard = self.user_sql_gate.lock().await;
        let copy_sql = crate::transfer::build_copy_to_sql(options)?;
        let stream = self
            .client
            .copy_out(&copy_sql)
            .await
            .map_err(|e| TransferOperation::Export.error(&e, "COPY export startup"))?;

        let mut stream = std::pin::pin!(stream.with_completion());
        let mut bytes_written = 0;
        let mut unyielded = 0;

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| {
                TransferOperation::Export.error(&e, "COPY export data or completion")
            })?;
            if !chunk.is_empty() {
                write(&chunk)?;
                bytes_written += chunk.len() as u64;
                // A server that is never slower than the sink would otherwise
                // keep whoever polls this from seeing anything else, such as
                // Ctrl+C.
                unyielded += chunk.len();
                if unyielded >= EXPORT_YIELD_BYTES {
                    unyielded = 0;
                    tokio::task::yield_now().await;
                }
            }
        }

        Ok(bytes_written)
    }

    /// Indexes on a relation.
    pub async fn indexes(
        &self,
        schema: &str,
        relation: &str,
    ) -> Result<Vec<crate::postgres::metadata::ObjectSummary>, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::indexes(&self.client, schema, relation)).await
    }

    /// The definition of one object, as text.
    pub async fn definition(
        &self,
        object: &crate::postgres::metadata::ObjectSummary,
    ) -> Result<crate::postgres::metadata::Definition, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::definition(&self.client, object)).await
    }

    /// What an object depends on, and what depends on it.
    pub async fn dependencies(
        &self,
        object: &crate::postgres::metadata::ObjectSummary,
    ) -> Result<crate::postgres::metadata::Dependencies, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::dependencies(&self.client, object)).await
    }

    /// Reads one statement's structured PostgreSQL plan (payload-only compatibility).
    /// Use [`Self::explain_reported`] for observed notice accounting.
    ///
    /// This is deliberately separate from [`Self::execute`]. The generated
    /// EXPLAIN command must not become an ordinary result, history entry, or
    /// export, and keeping the boundary here makes that distinction visible at
    /// the only place that can send it to PostgreSQL.
    pub async fn explain(&self, sql: &str, analyze: bool) -> Result<String, Diagnostic> {
        self.explain_reported(sql, analyze).await.value.result
    }

    /// Plan outcome plus observed notice accounting on every return path.
    pub async fn explain_reported(&self, sql: &str, analyze: bool) -> Reported<PlanResponse> {
        let _gate = self.user_sql_gate.lock().await;
        self.explain_locked(sql, analyze).await
    }

    pub(crate) async fn explain_cancellable_for_workbench(
        &self,
        sql: &str,
        analyze: bool,
        cancellation: &StatementCancellation,
    ) -> Option<Reported<PlanResponse>> {
        let _gate = self.wait_for_user_sql(cancellation).await?;
        let _execution = cancellation.admit(self.cancel_handle())?;
        Some(self.explain_locked(sql, analyze).await)
    }

    async fn explain_locked(&self, sql: &str, analyze: bool) -> Reported<PlanResponse> {
        let operation = self.notices.begin(NoticeScope::Plan);
        let result = self.explain_inner(sql, analyze).await;
        let connection_lost = self.is_closed();
        let transaction = if connection_lost {
            crate::query::result::TransactionState::Unknown
        } else {
            self.transaction_state().await
        };
        Reported {
            value: PlanResponse {
                result,
                transaction,
                connection_lost,
            },
            notice_report: operation.finish(),
        }
    }

    async fn explain_inner(&self, sql: &str, analyze: bool) -> Result<String, Diagnostic> {
        const PLAIN_OPTIONS: &str = "ANALYZE false, COSTS true, SUMMARY true, FORMAT JSON";
        const ANALYZE_OPTIONS: &str =
            "ANALYZE true, COSTS true, SUMMARY true, TIMING true, FORMAT JSON";
        let statement = format!(
            "EXPLAIN ({}) {}",
            if analyze {
                ANALYZE_OPTIONS
            } else {
                PLAIN_OPTIONS
            },
            sql.trim()
        );
        let stream = self
            .client
            .simple_query_raw(&statement)
            .await
            .map_err(|err| from_query_error(&err, 1))?;
        tokio::pin!(stream);

        let mut payload = None;
        while let Some(message) = stream.next().await {
            let message = message.map_err(|err| from_query_error(&err, 1))?;
            if let tokio_postgres::SimpleQueryMessage::Row(row) = message {
                if payload.is_some() {
                    return Err(Diagnostic::new(
                        DiagnosticKind::Query,
                        "PostgreSQL returned more than one plan row",
                        "reading a structured query plan",
                    )
                    .next_action("try one statement at a time"));
                }
                let Some(value) = row.get(0) else {
                    return Err(Diagnostic::new(
                        DiagnosticKind::Query,
                        "PostgreSQL returned an empty plan row",
                        "reading a structured query plan",
                    )
                    .next_action("check the PostgreSQL version and EXPLAIN permissions"));
                };
                if value.len() > crate::query::plan::MAX_PLAN_JSON_BYTES {
                    return Err(Diagnostic::new(
                        DiagnosticKind::Query,
                        "the query plan exceeded the client display bound",
                        "reading a structured query plan",
                    )
                    .likely_cause(format!(
                        "the JSON response is larger than {} bytes",
                        crate::query::plan::MAX_PLAN_JSON_BYTES
                    ))
                    .next_action(
                        "simplify the statement or inspect its plan with PostgreSQL tools",
                    ));
                }
                payload = Some(value.to_owned());
            }
        }

        payload.ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Query,
                "PostgreSQL returned no query plan",
                "reading a structured query plan",
            )
            .next_action("check the PostgreSQL version and EXPLAIN permissions")
        })
    }

    /// Extensions installed in this database.
    pub async fn extensions(
        &self,
    ) -> Result<Vec<crate::postgres::metadata::ObjectSummary>, Diagnostic> {
        read_past_drops(|| crate::postgres::metadata::extensions(&self.client)).await
    }

    /// Reads ReadyForQuery using an empty Query on this backend.
    /// The user retains the opportunity to set transaction characteristics
    /// before submitting a statement that takes a snapshot.
    pub(crate) async fn transaction_state(&self) -> crate::query::result::TransactionState {
        use crate::query::result::TransactionState;
        use tokio_postgres::TransactionStatus;

        match self.client.transaction_status().await {
            Ok(TransactionStatus::Idle) => TransactionState::Autocommit,
            Ok(TransactionStatus::InTransaction) => TransactionState::Open,
            Ok(TransactionStatus::FailedTransaction) => TransactionState::Failed,
            Err(_) => TransactionState::Unknown,
        }
    }

    /// Names the settings that are not in force, because a proxy lends the server
    /// session to other clients too.
    #[must_use]
    pub fn held_back(&self) -> Vec<&'static str> {
        self.held_back.names()
    }

    /// Opens a transaction for the one statement that follows, if it needs one,
    /// and says whether it did.
    ///
    /// It needs one to be held to read-only, or to be given the settings that were
    /// [held back](connect_holding_back). A setting made for the session is a
    /// request of its own, and a proxy that pools by transaction can answer the
    /// next request from another server session, which never saw it. One
    /// transaction stays on one server session, and its settings end with it.
    ///
    /// Send the statement only once this has succeeded. Without the transaction
    /// nothing would hold it. After an error, closing the connection ends the
    /// transaction.
    pub(crate) async fn begin_statement(&self, read_only: bool) -> Result<bool, Diagnostic> {
        if !read_only && self.held_back.is_empty() {
            return Ok(false);
        }
        let sql = self.held_back.for_transaction(read_only);
        self.statement_step(&sql, "opening a transaction for the statement")
            .await?;
        let opened = Answered {
            idle: false,
            committed: false,
            rolled_back: false,
        };
        self.trace_statement("BEGIN", opened, false);
        Ok(true)
    }

    /// Ends the transaction that [`Self::begin_statement`] opened.
    pub(crate) async fn commit_statement(&self) -> Result<(), Diagnostic> {
        self.statement_step("COMMIT", "ending the statement's transaction")
            .await?;
        let committed = Answered {
            idle: true,
            committed: true,
            rolled_back: false,
        };
        self.trace_statement("COMMIT", committed, false);
        Ok(())
    }

    async fn statement_step(&self, sql: &str, attempted: &str) -> Result<(), Diagnostic> {
        self.client.batch_execute(sql).await.map_err(|error| {
            let mut diagnostic = from_query_error(&error, 0);
            attempted.clone_into(&mut diagnostic.attempted);
            diagnostic
        })
    }

    async fn wait_for_user_sql(
        &self,
        cancellation: &StatementCancellation,
    ) -> Option<UserSqlGuard<'_>> {
        cancellation
            .until_requested(self.user_sql_gate.lock())
            .await
    }

    /// Streams a single statement's rows without retaining any of them.
    ///
    /// The full result is not retained. Individual values, driver frames,
    /// the bounded notice inbox and downstream encoders still allocate; this
    /// is not a process-memory ceiling. The sink receives events in order and
    /// may fail. This compatibility adapter returns payload only; use
    /// [`Self::stream_reported`] for observed notice accounting.
    pub async fn stream(
        &self,
        sql: &str,
        sink: &mut dyn FnMut(StreamEvent) -> std::io::Result<()>,
    ) -> Result<u64, StreamStop> {
        self.stream_reported(sql, sink).await.value
    }

    /// Streams unchanged Query protocol bytes and returns accounting on every stop.
    pub async fn stream_reported(
        &self,
        sql: &str,
        sink: &mut dyn FnMut(StreamEvent) -> std::io::Result<()>,
    ) -> Reported<Result<u64, StreamStop>> {
        let _gate = self.user_sql_gate.lock().await;
        let operation = self.notices.begin(NoticeScope::Export);
        let value = self.stream_bound(sql, sink, QueryPrivacy::Ordinary).await;
        Reported {
            value,
            notice_report: operation.finish(),
        }
    }

    async fn stream_bound(
        &self,
        sql: &str,
        sink: &mut dyn FnMut(StreamEvent) -> std::io::Result<()>,
        privacy: QueryPrivacy,
    ) -> Result<u64, StreamStop> {
        self.refuse_despite_read_only(sql, privacy, 1)
            .await
            .map_err(|refusal| StreamStop::Server(Box::new(refusal)))?;
        let stream = self
            .client
            .simple_query_raw(sql)
            .await
            .map_err(|err| StreamStop::Server(Box::new(privacy.diagnostic(&err, 1))))?;
        tokio::pin!(stream);

        let mut rows = 0u64;
        let mut seen_columns = false;
        let mut completed = 0usize;
        let mut failed = false;

        let ended = loop {
            let message = match stream.next().await {
                None => break Ok(rows),
                Some(Ok(message)) => message,
                Some(Err(err)) => {
                    // The driver also refuses a COPY, which the server carries out.
                    failed = err.as_db_error().is_some();
                    break Err(StreamStop::Server(Box::new(privacy.diagnostic(&err, 1))));
                }
            };
            match message {
                tokio_postgres::SimpleQueryMessage::RowDescription(columns) => {
                    if seen_columns {
                        // A second result set cannot be appended to the first
                        // without inventing a meaning for the join.
                        break Err(StreamStop::Server(Box::new(
                            Diagnostic::new(
                                DiagnosticKind::Usage,
                                "an export needs a single result set",
                                "streaming rows to a file",
                            )
                            .likely_cause("the statement produced more than one set of rows")
                            .next_action("export one statement at a time"),
                        )));
                    }
                    seen_columns = true;
                    let names = columns.iter().map(|c| c.name().to_owned()).collect();
                    if let Err(error) = sink(StreamEvent::Columns(names)) {
                        break Err(StreamStop::Sink(error));
                    }
                }
                tokio_postgres::SimpleQueryMessage::Row(row) => {
                    let cells = (0..row.len())
                        .map(|i| Cell::from_option(row.get(i)))
                        .collect();
                    if let Err(error) = sink(StreamEvent::Row(cells)) {
                        break Err(StreamStop::Sink(error));
                    }
                    rows += 1;
                }
                tokio_postgres::SimpleQueryMessage::CommandComplete(_) => completed += 1,
                _ => {}
            }
        };

        if self.lent_by.is_some() && crate::query::session_state::leaves_something(sql) {
            let private = matches!(privacy, QueryPrivacy::Parameterized);
            // The server goes on with what this client no longer reads, and its end
            // decides what stays. Nothing else can be asked before that is read. After
            // the end there is one closed error.
            let rest = async {
                while let Some(message) = stream.next().await {
                    match message {
                        Ok(tokio_postgres::SimpleQueryMessage::CommandComplete(_)) => {
                            completed += 1;
                        }
                        Ok(_) => {}
                        Err(err) if err.is_closed() => break,
                        Err(err) => failed |= err.as_db_error().is_some(),
                    }
                }
            };
            let read = tokio::time::timeout(SECOND_CONNECTION_LIMIT, rest).await;
            let mut trace = self.trace();
            if read.is_err() {
                // Still running, so this is only what may stay.
                let idle = !trace.is_open();
                trace.ran_together(sql, usize::MAX, idle, private);
                trace.is_unsure();
            } else {
                let idle =
                    stream.transaction_status() == Some(tokio_postgres::TransactionStatus::Idle);
                let ran = if failed { completed } else { usize::MAX };
                trace.ran_together(sql, ran, idle && !failed, private);
                if failed && idle {
                    trace.failed_and_idle();
                }
            }
        }
        ended
    }

    /// Binds named values and streams the resulting simple query.
    ///
    /// The template is the only SQL descriptor retained by callers. The bound
    /// text exists only for this request and is never logged or put in history.
    /// Payload-only compatibility adapter; use the reported form for client accounting.
    pub async fn stream_with_parameters(
        &self,
        sql: &str,
        parameters: &crate::query::ParameterBindings,
        sink: &mut dyn FnMut(StreamEvent) -> std::io::Result<()>,
    ) -> Result<u64, StreamStop> {
        self.stream_with_parameters_reported(sql, parameters, sink)
            .await
            .value
    }

    /// Parameterized streaming with sticky privacy before probe, binding and adoption.
    pub async fn stream_with_parameters_reported(
        &self,
        sql: &str,
        parameters: &crate::query::ParameterBindings,
        sink: &mut dyn FnMut(StreamEvent) -> std::io::Result<()>,
    ) -> Reported<Result<u64, StreamStop>> {
        let _gate = self.user_sql_gate.lock().await;
        activate_notice_privacy(&self.notices, &self.notice_privacy);
        let operation = self.notices.begin(NoticeScope::Export);
        let value = async {
            self.require_parameter_semantics(1)
                .await
                .map_err(|error| StreamStop::Server(Box::new(error)))?;
            let bound = crate::query::discover_parameters(sql)
                .and_then(|template| template.bind(sql, parameters))
                .map_err(|error| {
                    StreamStop::Server(Box::new(
                        error.diagnostic("binding named parameters for export"),
                    ))
                })?;
            self.stream_bound(&bound, sink, QueryPrivacy::Parameterized)
                .await
        }
        .await;
        Reported {
            value,
            notice_report: operation.finish(),
        }
    }

    /// Executes every statement in a buffer, in order.
    ///
    /// Statements after a failure do not run. Results produced before the failure
    /// are kept and returned along with the diagnostic, because they happened.
    pub async fn execute(&self, sql: &str, row_cap: usize, job: JobId) -> Execution {
        self.execute_ordinary(sql, row_cap, job, false).await
    }

    /// Executes into the interactive workbench's retained result. Structured
    /// type metadata and its edit posture are observed only for this surface.
    pub async fn execute_for_workbench(
        &self,
        sql: &str,
        parameters: Option<&crate::query::ParameterBindings>,
        row_cap: usize,
        job: JobId,
    ) -> Execution {
        match parameters {
            Some(parameters) => {
                self.execute_parameterized(sql, parameters, row_cap, job, true)
                    .await
            }
            None => self.execute_ordinary(sql, row_cap, job, true).await,
        }
    }

    pub(crate) async fn execute_cancellable_for_workbench(
        &self,
        sql: &str,
        parameters: Option<&crate::query::ParameterBindings>,
        row_cap: usize,
        job: JobId,
        cancellation: &StatementCancellation,
    ) -> Option<Execution> {
        let _gate = self.wait_for_user_sql(cancellation).await?;
        let _execution = cancellation.admit(self.cancel_handle())?;
        Some(match parameters {
            Some(parameters) => {
                self.execute_parameterized_locked(sql, parameters, row_cap, job, true)
                    .await
            }
            None => self.execute_ordinary_locked(sql, row_cap, job, true).await,
        })
    }

    async fn execute_ordinary(
        &self,
        sql: &str,
        row_cap: usize,
        job: JobId,
        workbench: bool,
    ) -> Execution {
        let _operation = self.user_sql_gate.lock().await;
        self.execute_ordinary_locked(sql, row_cap, job, workbench)
            .await
    }

    async fn execute_ordinary_locked(
        &self,
        sql: &str,
        row_cap: usize,
        job: JobId,
        workbench: bool,
    ) -> Execution {
        tracing::debug!(
            target: "ignatius::query",
            "{}",
            crate::diagnostics::logging::statement_descriptor(job.0, sql)
        );
        let operation = self.notices.begin(NoticeScope::Query);
        let mut execution = self
            .execute_bound(
                sql,
                row_cap,
                job,
                QueryPrivacy::Ordinary,
                &operation,
                workbench,
            )
            .await;
        execution.notice_report = operation.finish();
        execution.notice_report.left_behind = self.left_behind().await;
        execution
    }

    /// Binds named values and executes the resulting simple query.
    ///
    /// Binding happens after the connection exists but before the statement is
    /// submitted. A binding failure is represented as a failed execution so
    /// the reducer and plain client retain their normal recovery paths.
    pub async fn execute_with_parameters(
        &self,
        sql: &str,
        parameters: &crate::query::ParameterBindings,
        row_cap: usize,
        job: JobId,
    ) -> Execution {
        self.execute_parameterized(sql, parameters, row_cap, job, false)
            .await
    }

    async fn execute_parameterized(
        &self,
        sql: &str,
        parameters: &crate::query::ParameterBindings,
        row_cap: usize,
        job: JobId,
        workbench: bool,
    ) -> Execution {
        let _operation = self.user_sql_gate.lock().await;
        self.execute_parameterized_locked(sql, parameters, row_cap, job, workbench)
            .await
    }

    async fn execute_parameterized_locked(
        &self,
        sql: &str,
        parameters: &crate::query::ParameterBindings,
        row_cap: usize,
        job: JobId,
        workbench: bool,
    ) -> Execution {
        activate_notice_privacy(&self.notices, &self.notice_privacy);
        let operation = self.notices.begin(NoticeScope::Query);
        let mut execution = async {
            tracing::debug!(
                target: "ignatius::query",
                "{}",
                crate::diagnostics::logging::statement_descriptor(job.0, sql)
            );
            let started = Instant::now();
            if let Err(diagnostic) = self.require_parameter_semantics(1).await {
                return self
                    .failed_execution(job, started, Vec::new(), diagnostic)
                    .await;
            }
            let bound = match crate::query::discover_parameters(sql)
                .and_then(|template| template.bind(sql, parameters))
            {
                Ok(bound) => bound,
                Err(error) => {
                    return Execution {
                        notice_report: crate::query::result::NoticeReport::default(),
                        job,
                        statements: Vec::new(),
                        status: ExecutionStatus::Failed,
                        elapsed: started.elapsed(),
                        error: Some(error.diagnostic("binding named parameters for execution")),
                        transaction: self.transaction_state().await,
                    };
                }
            };
            let mut execution = self
                .execute_bound(
                    &bound,
                    row_cap,
                    job,
                    QueryPrivacy::Parameterized,
                    &operation,
                    workbench,
                )
                .await;
            execution.elapsed = started.elapsed();
            execution
        }
        .await;
        execution.notice_report = operation.finish();
        execution.notice_report.left_behind = self.left_behind().await;
        execution
    }

    /// Checks the live lexer setting while the user-SQL gate is held.
    ///
    /// A connection-time snapshot is insufficient: preceding SQL can change
    /// this setting. The probe never changes it and uses the value-free error
    /// route even when PostgreSQL cannot answer (for example a failed txn).
    async fn require_parameter_semantics(&self, statement_number: usize) -> Result<(), Diagnostic> {
        let messages = self
            .client
            .simple_query("SHOW standard_conforming_strings")
            .await
            .map_err(|error| {
                let mut diagnostic = from_parameterized_query_error(&error, statement_number);
                if self.is_closed() || super::error::backend_reported_termination(&error) {
                    diagnostic.kind = DiagnosticKind::Connection;
                }
                diagnostic.attempted = format!(
                    "checking standard_conforming_strings before statement {statement_number}"
                );
                diagnostic.headline = match diagnostic.kind {
                    DiagnosticKind::Cancelled => "the server cancelled the string-semantics check; the requested statement was not sent",
                    DiagnosticKind::Connection => "the connection closed during the string-semantics check; the requested statement was not sent",
                    _ => "the string-semantics check failed; the requested statement was not sent (server text omitted for privacy)",
                }.to_owned();
                if diagnostic.kind == DiagnosticKind::Connection {
                    diagnostic.likely_cause = Some("the connection ended before the requested statement could be sent".to_owned());
                    diagnostic.next_action = Some("reconnect and inspect any earlier statements before trying again; nothing was retried".to_owned());
                }
                diagnostic
            })?;
        let mut rows = messages.iter().filter_map(|message| match message {
            tokio_postgres::SimpleQueryMessage::Row(row) => Some(row),
            _ => None,
        });
        let setting = rows
            .next()
            .filter(|row| row.len() == 1)
            .and_then(|row| row.get(0));
        // More than one answer is an unknown response, not permission to guess.
        let setting = if rows.next().is_some() { None } else { setting };
        validate_parameter_semantics(setting, statement_number)
    }

    /// Builds an execution failure without re-entering the user-SQL gate.
    async fn failed_execution(
        &self,
        job: JobId,
        started: Instant,
        statements: Vec<StatementResult>,
        diagnostic: Diagnostic,
    ) -> Execution {
        let status = if diagnostic.kind == DiagnosticKind::Cancelled {
            ExecutionStatus::Cancelled
        } else if diagnostic.kind == DiagnosticKind::Connection || self.is_closed() {
            ExecutionStatus::ConnectionLost
        } else {
            ExecutionStatus::Failed
        };
        let transaction = if status == ExecutionStatus::ConnectionLost {
            crate::query::result::TransactionState::Unknown
        } else {
            self.transaction_state().await
        };
        self.trace_failure(transaction);
        Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job,
            statements,
            status,
            elapsed: started.elapsed(),
            error: Some(diagnostic),
            transaction,
        }
    }

    /// Refuses a command that a read-only session would carry out all the same.
    ///
    /// The server is asked, and only for such a command: a profile, a role or an
    /// earlier statement can have switched read-only on or off. A standby without
    /// the default is left to its own errors, which are about recovery.
    async fn refuse_despite_read_only(
        &self,
        sql: &str,
        privacy: QueryPrivacy,
        statement_number: usize,
    ) -> Result<(), Diagnostic> {
        if crate::query::runs_despite_read_only(sql, None).is_none() {
            return Ok(());
        }
        let attempted = "checking whether the session is read-only";
        let row = single_row(
            &self.client,
            "SELECT pg_catalog.current_setting('default_transaction_read_only'), \
             pg_catalog.current_setting('transaction_read_only'), \
             pg_catalog.current_setting('standard_conforming_strings')",
        )
        .await
        .map_err(|error| {
            let mut diagnostic = privacy.diagnostic(&error, statement_number);
            attempted.clone_into(&mut diagnostic.attempted);
            diagnostic
        })?;
        let writable = row
            .as_ref()
            .is_some_and(|row| row.get(0) == Some("off") || row.get(1) == Some("off"));
        // What stands inside a string for this server is no command.
        let strings = row.as_ref().and_then(|row| row.get(2)).map(|on| on == "on");
        let command = crate::query::runs_despite_read_only(sql, strings);
        let Some(command) = command.filter(|_| !writable) else {
            return Ok(());
        };
        Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("refusing {command} on a read-only session; it was not sent"),
            attempted,
        )
        .likely_cause(format!(
            "default_transaction_read_only is on, and PostgreSQL runs {command} even then, so \
             the server would not refuse it"
        ))
        .next_action("use a session that may write if this is intended"))
    }

    async fn execute_bound(
        &self,
        sql: &str,
        row_cap: usize,
        job: JobId,
        privacy: QueryPrivacy,
        operation: &Operation<'_>,
        workbench: bool,
    ) -> Execution {
        let started = Instant::now();
        let parsed = statements::split(sql);
        let mut results = Vec::new();
        let mut budget = RetentionBudget::new();

        if parsed.is_empty() {
            return Execution {
                notice_report: crate::query::result::NoticeReport::default(),
                job,
                statements: results,
                status: ExecutionStatus::Succeeded,
                elapsed: started.elapsed(),
                error: None,
                transaction: self.transaction_state().await,
            };
        }

        for (index, statement) in parsed.iter().enumerate() {
            // The initial check precedes binding and covers the first send.
            // No arbitrary SQL can intervene while the gate is held. A prior
            // statement in this same buffer may change the setting, however.
            if index > 0
                && matches!(privacy, QueryPrivacy::Parameterized)
                && let Err(diagnostic) = self.require_parameter_semantics(index + 1).await
            {
                return self
                    .failed_execution(job, started, results, diagnostic)
                    .await;
            }
            let structure = if workbench
                && parsed.len() == 1
                && crate::query::update::may_update_source(&statement.text)
            {
                match super::structured::edit_settings(&self.client).await {
                    Ok(value) => Some(value),
                    Err(error) => {
                        let mut diagnostic = privacy.diagnostic(&error, index + 1);
                        if matches!(
                            diagnostic.kind,
                            DiagnosticKind::Cancelled | DiagnosticKind::Connection
                        ) || self.is_closed()
                        {
                            diagnostic.attempted =
                                "checking structured-edit posture before sending SQL".into();
                            if diagnostic.kind == DiagnosticKind::Connection {
                                diagnostic.headline = "the connection closed during the structured-edit posture check, before sending the requested statement".into();
                                diagnostic = diagnostic
                                    .likely_cause("the connection ended before SQL was sent");
                            }
                            return self
                                .failed_execution(job, started, results, diagnostic)
                                .await;
                        }
                        Some(super::structured::EditSettings::default())
                    }
                }
            } else {
                workbench.then(super::structured::EditSettings::default)
            };
            if let Err(diagnostic) = self
                .refuse_despite_read_only(&statement.text, privacy, index + 1)
                .await
            {
                return self
                    .failed_execution(job, started, results, diagnostic.in_statement(index + 1))
                    .await;
            }
            operation.hold_unattributed();
            let statement_started = Instant::now();
            match self
                .execute_one(
                    &statement.text,
                    row_cap,
                    index + 1,
                    BufferedQuery { privacy, structure },
                    operation,
                    &mut budget,
                )
                .await
            {
                Ok(answer) => {
                    if answer.rolled_back {
                        let diagnostic = rolled_back_diagnostic(index + 1);
                        let mut execution = self
                            .failed_execution(job, started, results, diagnostic)
                            .await;
                        execution.status = ExecutionStatus::RolledBack;
                        return execution;
                    }
                    results.push(StatementResult {
                        result_set: answer.result_set,
                        rows_affected: answer.rows_affected,
                        elapsed: statement_started.elapsed(),
                        notices: answer.notices,
                    });
                }
                Err(diagnostic) => {
                    return self
                        .failed_execution(job, started, results, diagnostic)
                        .await;
                }
            }
        }

        let transaction = self.transaction_state().await;
        Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job,
            statements: results,
            status: ExecutionStatus::Succeeded,
            elapsed: started.elapsed(),
            error: None,
            transaction,
        }
    }

    /// Runs one statement, streaming rows and stopping retention at the cap.
    async fn execute_one(
        &self,
        sql: &str,
        row_cap: usize,
        statement_number: usize,
        query: BufferedQuery,
        operation: &Operation<'_>,
        budget: &mut RetentionBudget,
    ) -> Result<Answer, Diagnostic> {
        let stream = self
            .client
            .simple_query_raw(sql)
            .await
            .map_err(|err| query.privacy.diagnostic(&err, statement_number))?;
        tokio::pin!(stream);

        let mut result_set: Option<ResultSet> = None;
        let mut original_columns = None;
        let mut rows_affected = None;

        while let Some(message) = stream.next().await {
            match message.map_err(|err| query.privacy.diagnostic(&err, statement_number))? {
                tokio_postgres::SimpleQueryMessage::RowDescription(columns) => {
                    result_set = Some(retain_description(
                        columns.iter().map(|c| c.name()),
                        columns.len(),
                        row_cap,
                        budget,
                    ));
                    original_columns = Some(columns);
                }
                tokio_postgres::SimpleQueryMessage::Row(row) => {
                    let set = result_set.get_or_insert_with(|| {
                        retain_description(std::iter::empty(), 0, row_cap, budget)
                    });
                    retain_buffered_row(set, (0..row.len()).map(|i| row.get(i)), budget).map_err(
                        |bytes| retained_value_limit_diagnostic(statement_number, bytes),
                    )?;
                }
                tokio_postgres::SimpleQueryMessage::CommandComplete(count) => {
                    rows_affected = Some(count);
                }
                _ => {}
            }
        }

        // PostgreSQL answers a COMMIT in a failed transaction with a rollback and
        // no error. Only the command tag tells.
        let rolled_back = stream.command_tag() == Some("ROLLBACK")
            && !crate::query::classify::asks_to_roll_back(sql);
        self.trace_statement(
            sql,
            Answered {
                idle: stream.transaction_status() == Some(tokio_postgres::TransactionStatus::Idle),
                committed: stream.command_tag() == Some("COMMIT"),
                rolled_back: stream.command_tag() == Some("ROLLBACK"),
            },
            matches!(query.privacy, QueryPrivacy::Parameterized),
        );

        // Capture only the completed query phase before prepare/describe.
        // This is an observation boundary, not a causal protocol fence.
        let notices = operation.take_statement();

        // Keep the original text and column provenance from the simple
        // query. The separate prepare only enriches the column types, and a
        // failure here must never turn a successful query into a failed one,
        // nor end a transaction that the user has open.
        let may_ask = stream.transaction_status() == Some(tokio_postgres::TransactionStatus::Idle);
        if !budget.data_is_closed()
            && let Some(set) = result_set
                .as_mut()
                .filter(|set| set.is_available() && !set.columns.is_empty())
        {
            let sql = may_ask.then_some(sql);
            let original = original_columns.as_deref().unwrap_or_default();
            self.describe_columns(sql, set, budget, original, query.structure)
                .await;
        }

        operation.hold_unattributed();
        Ok(Answer {
            result_set,
            rows_affected,
            notices,
            rolled_back,
        })
    }

    /// Describes one already-received result without replaying its SQL.
    ///
    /// When `sql` is available (idle outside a transaction), a separate
    /// `prepare` looks up the column types — including custom, domain, and
    /// extension types — and stays strictly outside the query's notice
    /// attribution phase (parse/describe notices belong to the unattributed
    /// bucket). When `sql` is unavailable (inside a transaction), types are
    /// resolved locally from the wire `RowDescription` OIDs.
    async fn describe_columns(
        &self,
        sql: Option<&str>,
        set: &mut ResultSet,
        budget: &mut RetentionBudget,
        original: &[SimpleColumn],
        structure: Option<super::structured::EditSettings>,
    ) {
        let types: Vec<Option<Type>> = match sql {
            Some(sql) => {
                let Ok(statement) = self.client.prepare(sql).await else {
                    return;
                };
                let columns = statement.columns();
                if columns.len() != set.columns.len()
                    || columns
                        .iter()
                        .zip(&set.columns)
                        .any(|(column, name)| column.name() != name)
                    || structure.is_some()
                        && (original.len() != columns.len()
                            || original.iter().zip(columns).any(|(wire, prepared)| {
                                wire.type_oid() != prepared.type_().oid()
                                    || wire.type_modifier() != prepared.type_modifier()
                            }))
                {
                    return;
                }
                columns
                    .iter()
                    .map(|column| Some(column.type_().clone()))
                    .collect()
            }
            None => original
                .iter()
                .map(|column| Type::from_oid(column.type_oid()))
                .collect(),
        };
        if types.len() != set.columns.len()
            || !matches!(
                budget.admit_type_names(
                    types.len(),
                    types.iter().map(|type_| type_.as_ref().map(Type::name))
                ),
                TypeAdmission::Admitted { .. }
            )
        {
            return;
        }
        let _ = set.set_column_types(
            types
                .iter()
                .map(|type_| type_.as_ref().map(|type_| type_.name().to_owned()))
                .collect(),
        );
        if let Some(before) = structure {
            super::structured::describe(&self.client, set, &types, original, budget, before).await;
        }
    }

    /// Reads every applied migration ledger row.
    ///
    /// A missing ledger table is an empty ledger, not an error: a database that
    /// has never used this runner is a normal starting state. A ledger that the
    /// search path does not reach is refused, see [`crate::migrate::Ledger`].
    pub async fn migration_records(
        &self,
    ) -> Result<Vec<crate::migrate::MigrationRecord>, Diagnostic> {
        let ledger = self.migration_ledger().await?;
        self.ledger_records(&ledger).await
    }

    async fn migration_ledger(&self) -> Result<crate::migrate::Ledger, Diagnostic> {
        let rows = self
            .client
            .query(
                "SELECT found.schema, found.place IS NOT NULL \
                 FROM (SELECT n.nspname::text AS schema, pg_catalog.array_position( \
                           pg_catalog.current_schemas(false)::text[], n.nspname::text) AS place \
                       FROM pg_catalog.pg_class c \
                       JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                       WHERE c.relname = $1 AND c.relkind IN ('r', 'p') \
                         AND n.nspname !~ '^pg_') found \
                 ORDER BY found.place NULLS LAST, found.schema",
                &[&crate::migrate::LEDGER_TABLE],
            )
            .await
            .map_err(|error| from_query_error(&error, 1))?;
        let current: Option<String> = self
            .client
            .query_one("SELECT pg_catalog.current_schema()::text", &[])
            .await
            .map_err(|error| from_query_error(&error, 1))?
            .get(0);
        crate::migrate::Ledger::locate(
            rows.iter().map(|row| (row.get(0), row.get(1))).collect(),
            current,
        )
    }

    async fn ledger_records(
        &self,
        ledger: &crate::migrate::Ledger,
    ) -> Result<Vec<crate::migrate::MigrationRecord>, Diagnostic> {
        let crate::migrate::Ledger::Found(schema) = ledger else {
            return Ok(Vec::new());
        };
        let rows = self
            .client
            .query(
                &format!(
                    "SELECT version, name, checksum, applied_at::text, execution_ms \
                     FROM {} ORDER BY version",
                    crate::migrate::Ledger::table(schema)
                ),
                &[],
            )
            .await
            .map_err(|error| from_query_error(&error, 1))?;
        Ok(rows
            .into_iter()
            .map(|row| crate::migrate::MigrationRecord {
                version: row.get(0),
                name: row.get(1),
                checksum: row.get(2),
                applied_at: row.get(3),
                execution_ms: row.get(4),
            })
            .collect())
    }

    /// Applies pending migrations in one transaction each.
    ///
    /// The ledger is read again after the advisory lock, so a second runner
    /// cannot apply the same version between planning and writing. Drift or a
    /// missing applied file refuses the whole run before the first write.
    ///
    /// Every file starts with the settings and role this session had before the
    /// first one, so a run applies the same schema whether files go together or
    /// one at a time.
    ///
    /// Cancelling rolls back the migration that is running and starts no other.
    /// Those already committed stay, as they do when a later one fails.
    pub async fn apply_migrations(
        &self,
        files: Vec<crate::migrate::MigrationFile>,
        up_to: Option<u64>,
        allow_production: bool,
        cancellation: &StatementCancellation,
    ) -> Result<crate::migrate::MigrationApplyReport, Diagnostic> {
        if self.info.environment.is_production() && !allow_production {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "refusing to apply migrations to a production target",
                "applying migrations",
            )
            .likely_cause("the target is classified as production")
            .next_action("review `ignatius migrate plan` first, then pass --allow-production"));
        }
        let _gate = self.lock_to_leave(Leaves::MigrationLock).await?;
        self.client
            .execute(
                "SELECT pg_advisory_lock($1)",
                &[&crate::migrate::ADVISORY_LOCK_KEY],
            )
            .await
            .map_err(|error| from_query_error(&error, 1))?;

        let result = self
            .apply_migrations_locked(files, up_to, cancellation)
            .await;
        let _ = self
            .client
            .execute(
                "SELECT pg_advisory_unlock($1)",
                &[&crate::migrate::ADVISORY_LOCK_KEY],
            )
            .await;
        result
    }

    async fn apply_migrations_locked(
        &self,
        files: Vec<crate::migrate::MigrationFile>,
        up_to: Option<u64>,
        cancellation: &StatementCancellation,
    ) -> Result<crate::migrate::MigrationApplyReport, Diagnostic> {
        let ledger = self.migration_ledger().await?;
        let records = self.ledger_records(&ledger).await?;
        let plan = crate::migrate::MigrationPlan::new(files, records)?;
        let drifted = plan.drifted();
        let missing = plan.missing();
        if !drifted.is_empty() || !missing.is_empty() {
            let versions: Vec<&str> = drifted
                .iter()
                .chain(missing.iter())
                .map(|entry| entry.raw_version())
                .collect();
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "migration ledger does not match the files: {}",
                    versions.join(", ")
                ),
                "applying migrations",
            )
            .likely_cause("an applied migration was edited, or its file was removed")
            .next_action("restore the exact applied bytes before applying anything"));
        }

        plan.refuse_transaction_control(up_to)?;
        let schema = match ledger {
            crate::migrate::Ledger::Found(schema)
            | crate::migrate::Ledger::Absent(Some(schema)) => schema,
            crate::migrate::Ledger::Absent(None) => {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "there is no schema to create the migration ledger in",
                    "applying migrations",
                )
                .likely_cause("this session's search_path names no schema that exists")
                .next_action("connect with a search_path that names an existing schema"));
            }
        };
        let table = crate::migrate::Ledger::table(&schema);

        // Only after the ledger and files agree does anything write. The
        // table is created here rather than before the check so a refused run
        // leaves the schema untouched.
        self.client
            .batch_execute(&format!(
                "CREATE TABLE IF NOT EXISTS {table} (
                    version text PRIMARY KEY,
                    name text NOT NULL,
                    checksum text NOT NULL,
                    applied_at timestamptz NOT NULL DEFAULT now(),
                    execution_ms bigint NOT NULL
                )"
            ))
            .await
            .map_err(|error| from_query_error(&error, 1))?;
        let baseline = self.migration_baseline().await?;

        let pending = plan.pending(up_to);
        let skipped = plan.pending(None).len().saturating_sub(pending.len());
        let mut applied = Vec::new();
        for entry in pending {
            let Some(file) = entry.file.as_ref() else {
                continue;
            };
            match self
                .apply_migration(file, &table, &baseline, cancellation)
                .await
            {
                Ok(done) => applied.push(done),
                Err(error) => {
                    let _ = self.client.batch_execute("ROLLBACK;").await;
                    return Err(crate::migrate::with_committed(error, &applied));
                }
            }
        }
        Ok(crate::migrate::MigrationApplyReport { applied, skipped })
    }

    /// Applies one file and its ledger row in one transaction. On an error the
    /// caller rolls back.
    async fn apply_migration(
        &self,
        file: &crate::migrate::MigrationFile,
        table: &str,
        baseline: &MigrationBaseline,
        cancellation: &StatementCancellation,
    ) -> Result<crate::migrate::AppliedMigration, Diagnostic> {
        const LOCK_LIMIT: &str = "SET LOCAL lock_timeout = '5s'";
        let failed = |what: &str, attempted: &str, mut diagnostic: Diagnostic| {
            diagnostic.headline = format!(
                "migration {} {what}: {}",
                file.raw_version, diagnostic.headline
            );
            diagnostic.attempted = format!("{attempted} migration {}", file.raw_version);
            diagnostic
        };
        let query_failed = |what: &'static str, attempted: &'static str| {
            move |error: tokio_postgres::Error| failed(what, attempted, from_query_error(&error, 1))
        };
        self.client
            .batch_execute(&format!("BEGIN; {LOCK_LIMIT}"))
            .await
            .map_err(query_failed("did not start", "applying"))?;
        let transaction = self
            .transaction_id()
            .await
            .map_err(query_failed("did not start", "applying"))?;
        // A request that arrived between two statements stopped neither.
        if cancellation.is_cancelled() {
            return Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                format!("cancelled before migration {} was sent", file.raw_version),
                "applying migrations",
            )
            .next_action("run `ignatius migrate status` to see what is pending"));
        }
        let started = std::time::Instant::now();
        self.client
            .batch_execute(&file.sql)
            .await
            .map_err(query_failed("failed", "applying"))?;
        // The file was read for transaction control before the run. This asks
        // the server, so that no reading of the file has to be trusted.
        if self
            .transaction_id()
            .await
            .map_err(query_failed("failed", "applying"))?
            != transaction
        {
            return Err(Diagnostic::new(
                DiagnosticKind::Query,
                format!(
                    "migration {} ended the transaction it ran in and was not recorded",
                    file.raw_version
                ),
                format!("applying migration {}", file.raw_version),
            )
            .likely_cause("a statement in the file commits or rolls back")
            .next_action("check what the file changed before running it again: a part of it may be committed"));
        }
        // Deferred checks run under the file's own settings, not the restored ones.
        self.client
            .batch_execute("SET CONSTRAINTS ALL IMMEDIATE")
            .await
            .map_err(query_failed("failed", "applying"))?;
        let elapsed = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        self.restore_migration_baseline(baseline)
            .await
            .map_err(|error| {
                failed(
                    "was rolled back, because the session settings could not be restored",
                    "applying",
                    error,
                )
            })?;
        self.client
            .batch_execute(LOCK_LIMIT)
            .await
            .map_err(query_failed("could not be recorded", "recording"))?;
        self.client
            .execute(
                &format!(
                    "INSERT INTO {table} (version, name, checksum, execution_ms) \
                     VALUES ($1, $2, $3, $4)"
                ),
                &[&file.raw_version, &file.name, &file.checksum, &elapsed],
            )
            .await
            .map_err(query_failed("could not be recorded", "recording"))?;
        self.client
            .batch_execute("COMMIT;")
            .await
            .map_err(|error| {
                query_failed("could not be committed", "committing")(error)
                    .next_action("run `ignatius migrate status` to see whether it was kept")
            })?;
        Ok(crate::migrate::AppliedMigration {
            version: file.raw_version.clone(),
            name: file.name.clone(),
            checksum: file.checksum.clone(),
            execution_ms: elapsed,
        })
    }

    async fn transaction_id(&self) -> Result<String, tokio_postgres::Error> {
        self.client
            .query_one("SELECT pg_catalog.pg_current_xact_id()::text", &[])
            .await
            .map(|row| row.get(0))
    }

    async fn migration_baseline(&self) -> Result<MigrationBaseline, Diagnostic> {
        let role = self
            .client
            .query_one("SELECT pg_catalog.current_setting('role')", &[])
            .await
            .map_err(|error| from_query_error(&error, 1))?
            .get(0);
        Ok(MigrationBaseline {
            role,
            settings: self.changeable_settings().await?,
        })
    }

    async fn changeable_settings(&self) -> Result<Vec<(String, String)>, Diagnostic> {
        Ok(self
            .client
            .query(
                "SELECT s.name::text, pg_catalog.current_setting(s.name) \
                 FROM pg_catalog.pg_settings s \
                 WHERE s.context IN ('user', 'superuser') AND s.name !~ '^transaction_' \
                 ORDER BY s.name",
                &[],
            )
            .await
            .map_err(|error| from_query_error(&error, 1))?
            .iter()
            .map(|row| (row.get(0), row.get(1)))
            .collect())
    }

    /// Puts role and settings back to what they were before the first file.
    async fn restore_migration_baseline(
        &self,
        baseline: &MigrationBaseline,
    ) -> Result<(), Diagnostic> {
        // `RESET ALL` also clears custom settings, which pg_settings does not list.
        self.client
            .batch_execute("RESET SESSION AUTHORIZATION; RESET ALL")
            .await
            .map_err(|error| from_query_error(&error, 1))?;
        let mut restore = vec![("role".to_owned(), baseline.role.clone())];
        let now = self.changeable_settings().await?;
        restore.extend(
            baseline
                .settings
                .iter()
                .filter(|setting| !now.contains(setting))
                .cloned(),
        );
        for (name, value) in &restore {
            self.client
                .execute(
                    "SELECT pg_catalog.set_config($1, $2, false)",
                    &[name, value],
                )
                .await
                .map_err(|error| from_query_error(&error, 1))?;
        }
        Ok(())
    }
}

/// The role and settings every migration starts with.
struct MigrationBaseline {
    role: String,
    settings: Vec<(String, String)>,
}

/// The actual borrowed-name admission boundary, before owned names/type slots.
fn retain_description<'a>(
    names: impl Iterator<Item = &'a str> + Clone,
    source_columns: usize,
    cap: usize,
    budget: &mut RetentionBudget,
) -> ResultSet {
    match budget.admit_description(names.clone()) {
        DescriptionAdmission::Admitted { .. } => {
            ResultSet::new(names.map(str::to_owned).collect(), cap)
        }
        DescriptionAdmission::Unavailable => ResultSet::unavailable(source_columns, cap),
    }
}

/// Counts each delivered row once, without owned copies for a refused row.
fn retain_buffered_row<'a>(
    set: &mut ResultSet,
    cells: impl Iterator<Item = Option<&'a str>> + Clone,
    budget: &mut RetentionBudget,
) -> Result<(), usize> {
    if !set.is_available() {
        set.discard_row(RetentionReason::DescriptionUnavailable);
    } else if set.retained() >= set.cap {
        set.discard_row(RetentionReason::RowCap);
    } else {
        match budget.admit_row(cells.clone()) {
            RowAdmission::Admitted { .. } => {
                set.push(cells.map(Cell::from_option).collect());
            }
            RowAdmission::DataLimit => set.discard_row(RetentionReason::RetainedResultLimit),
            RowAdmission::OversizedCell { bytes } => return Err(bytes),
        }
    }
    Ok(())
}

fn validate_parameter_semantics(
    setting: Option<&str>,
    statement_number: usize,
) -> Result<(), Diagnostic> {
    if setting == Some("on") {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Query,
        "named parameters require standard_conforming_strings = on",
        format!("checking standard_conforming_strings before statement {statement_number}"),
    )
    .in_statement(statement_number)
    .likely_cause("the server did not confirm the supported string-literal semantics")
    .next_action("restore standard_conforming_strings = on separately, then run the statement again; nothing was changed or retried"))
}

/// For a `COMMIT`, `END` or `PREPARE TRANSACTION` that was answered with a rollback.
fn rolled_back_diagnostic(statement_number: usize) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Query,
        "the transaction was rolled back, not committed",
        format!("running statement {statement_number}"),
    )
    .in_statement(statement_number)
    .likely_cause(
        "the transaction had failed before this statement, so PostgreSQL answered with ROLLBACK",
    )
    .next_action(
        "none of its changes were kept. Find the statement that failed, then run the whole \
         transaction again",
    )
}

fn retained_value_limit_diagnostic(statement_number: usize, bytes: usize) -> Diagnostic {
    let limit = crate::query::value::MAX_RETAINED_VALUE_BYTES;
    Diagnostic::new(
        DiagnosticKind::Query,
        "a result value is too large to retain",
        format!("retaining result values from statement {statement_number}"),
    )
    .in_statement(statement_number)
    .likely_cause(format!(
        "one server-rendered value is {bytes} bytes; the retained-value limit is {limit} bytes"
    ))
    .next_action(
        "check the effects of any writes before running the statement again. For reads, use \
         streaming export as csv, tsv, ndjson or insert, or select a smaller value.",
    )
    .technical("Limit", limit.to_string())
}

/// Refuses a per-call `timeout_ms` on a non-rollback procedure call.
///
/// Applying `SET LOCAL statement_timeout` requires wrapping the call in an
/// explicit `BEGIN ... COMMIT` block, which changes transaction semantics for
/// procedures that manage their own `COMMIT`/`ROLLBACK` statements (PostgreSQL
/// rejects them with SQLSTATE `2D000`).
fn check_routine_timeout_semantics(
    routine: &crate::routine::RoutineSignature,
    options: &crate::routine::RoutineExecutionOptions,
) -> Result<(), Diagnostic> {
    if options.timeout_ms.is_some()
        && !options.rollback_savepoint
        && routine.kind == crate::routine::RoutineKind::Procedure
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "cannot combine a per-call timeout with non-rollback procedure execution",
            "executing routine",
        )
        .likely_cause(
            "applying SET LOCAL statement_timeout requires an explicit transaction block, \
             which breaks procedures that execute internal COMMIT or ROLLBACK",
        )
        .next_action(
            "enable rollback for a bounded test call, or configure the session statement_timeout instead",
        ));
    }
    Ok(())
}

/// Refuses maintenance when the session is read-only or when a locking
/// operation targets production without confirmation.
///
/// The CLI and the workbench check first; this is the backstop for any caller
/// that reaches [`Session::execute_maintenance`] directly.
fn check_maintenance_session_guards(
    info: &SessionInfo,
    options: &crate::ops::MaintenanceOptions,
) -> Result<(), Diagnostic> {
    if info.read_only {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing {} on a read-only session",
                options.kind.display_name()
            ),
            "executing maintenance command",
        )
        .likely_cause(
            "PostgreSQL executes VACUUM, ANALYZE, REINDEX, and CLUSTER even when \
             default_transaction_read_only = on, so the server would not refuse it",
        )
        .next_action("connect without read-only mode to run maintenance"));
    }
    if info.environment.is_production()
        && options.kind.needs_production_confirmation()
        && !options.confirm_production
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing {} against a production database without confirmation",
                options.kind.display_name()
            ),
            "executing maintenance command",
        )
        .likely_cause("it takes AccessExclusiveLock, which blocks concurrent reads and writes")
        .next_action("confirm the operation for production, then run it again"));
    }
    Ok(())
}

/// Opens a session, applying the resolved target's policy.
/// Payload-only compatibility adapter. Use [`connect_reported`] for accounting.
///
/// `statement_timeout` limits every later statement on the session when the
/// target sets no limit of its own. Zero sets none. How long connecting may take
/// is [`ConnectionTarget::connect_timeout`], not this.
pub async fn connect(
    target: &ConnectionTarget,
    statement_timeout: Duration,
) -> Result<Session, Diagnostic> {
    connect_reported(target, statement_timeout).await.value
}

/// Connects with a report on bootstrap failure, preserving successful idle notices.
pub async fn connect_reported(
    target: &ConnectionTarget,
    statement_timeout: Duration,
) -> Reported<Result<Session, Diagnostic>> {
    connect_with(target, statement_timeout, WhenShared::Refuse).await
}

/// As [`connect_reported`], for a caller that needs no setting to last.
///
/// A proxy that pools by transaction lends one server session to many clients,
/// and a setting made on it reaches the next of them. Behind such a proxy this
/// sends none. [`Session::begin_statement`] then gives them to one statement.
pub(crate) async fn connect_holding_back(
    target: &ConnectionTarget,
    statement_timeout: Duration,
) -> Reported<Result<Session, Diagnostic>> {
    connect_with(target, statement_timeout, WhenShared::HoldBack).await
}

/// As [`connect_reported`], for a command that only reads the catalogue or
/// statistics. Read-only adds nothing to it, so it is no reason to refuse where a
/// proxy cannot keep it.
pub(crate) async fn connect_to_read(
    target: &ConnectionTarget,
    statement_timeout: Duration,
) -> Reported<Result<Session, Diagnostic>> {
    connect_with(target, statement_timeout, WhenShared::Read).await
}

/// The sentence for settings that [`Session::held_back`] names.
#[must_use]
pub fn held_back_note(names: &[&str]) -> String {
    format!(
        "{} not set: a proxy may share this server session with other clients.",
        names.join(", ")
    )
}

/// What becomes of the settings asked for when a proxy lends the server session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhenShared {
    /// They have to last. Send them if they do, and refuse to go on if they do not.
    /// The limit that the caller adds is only left out then.
    Refuse,
    /// As `Refuse`, for a caller that never writes and so does without read-only.
    Read,
    /// The caller does without, or gives them to one statement.
    HoldBack,
}

async fn connect_with(
    target: &ConnectionTarget,
    statement_timeout: Duration,
    when_shared: WhenShared,
) -> Reported<Result<Session, Diagnostic>> {
    let mut observed = None;
    let value = async {
        // A backstop, not a feature. Every path that opens a connection is supposed
        // to have run `connection::cloud::authenticate` first; a path that forgot
        // would otherwise connect without the token and fall through to the password
        // prompt, asking a person for something no person has. Failing here instead
        // makes the omission loud and keeps the prompt honest.
        if target.auth.is_some() && target.password.is_none() {
            return Err(Diagnostic::new(
                crate::diagnostics::DiagnosticKind::Internal,
                "a connection using a cloud identity provider was opened without a credential",
                "connecting to PostgreSQL",
            )
            .likely_cause(
                "this is a defect in this build: a code path opened a connection without asking \
                 the provider for a token first",
            )
            .next_action("report it, and connect without --auth as a way through in the meantime")
            .technical_opt("Provider", target.auth.clone()));
        }

        let candidates = target.candidate_targets();
        if candidates.len() == 1 {
            return connect_candidate(
                &candidates[0],
                statement_timeout,
                when_shared,
                &mut observed,
            )
            .await;
        }

        let mut attempts = Vec::with_capacity(candidates.len());
        for candidate in &candidates {
            match connect_candidate(candidate, statement_timeout, when_shared, &mut observed).await
            {
                Ok(session) => return Ok(session),
                Err(diagnostic) => {
                    let endpoint = format!("{}:{}", candidate.host.display(), candidate.port);
                    attempts.push((endpoint, summarize_attempt_error(&diagnostic)));
                }
            }
        }
        Err(multi_host_failure_diagnostic(target, &attempts))
    }
    .await;
    let notice_report = if value.is_err() {
        observed
            .and_then(|notices: Arc<Notices>| notices.take_idle())
            .unwrap_or_else(|| NoticeReport::empty(NoticeScope::Connection))
    } else {
        NoticeReport::empty(NoticeScope::Connection)
    };
    Reported {
        value,
        notice_report,
    }
}

async fn connect_candidate(
    target: &ConnectionTarget,
    statement_timeout: Duration,
    when_shared: WhenShared,
    observed: &mut Option<Arc<Notices>>,
) -> Result<Session, Diagnostic> {
    let tls = crate::postgres::tls::TlsOptions {
        mode: target.sslmode,
        root_cert: target.root_cert.clone(),
        client_cert: target.client_cert.clone(),
        client_key: target.client_key.clone(),
    };
    let notice_privacy = Arc::new(AtomicBool::new(false));
    let ((client, notices, notifications, connection_lost, driver), key_exchange) =
        open(target, &tls, &notice_privacy, None).await?;

    *observed = Some(Arc::clone(&notices));

    // Applied before anything else runs, and enforced by the server rather than
    // by this client guessing at what a statement does.
    let mut asked = SessionSettings::asked_by(target);
    let mut settings = asked.clone();
    settings.limit_statements(statement_timeout);
    let mut held_back = SessionSettings::default();
    let mut own = None;
    if !settings.is_empty() {
        let direct = server_process_id(&client)
            .await
            .map_err(|err| from_connect_error(&err, target))?
            == client.process_id();
        own = Some(direct);
        if !direct {
            if when_shared == WhenShared::Read {
                asked.read_only = false;
            }
            let lasts = match when_shared {
                WhenShared::HoldBack => Some(Lasts::Nothing),
                WhenShared::Read if asked.is_empty() => Some(Lasts::Nothing),
                WhenShared::Read | WhenShared::Refuse => {
                    let probe = target.read_only.then_some(READ_ONLY_PROBE);
                    what_lasts(&client, target, &tls, probe).await
                }
            };
            own = Some(lasts == Some(Lasts::Everything));
            let kept = match lasts {
                Some(Lasts::Everything) => settings.clone(),
                Some(Lasts::TheSetting) if asked == SessionSettings::READ_ONLY => asked,
                // The caller's own limit is not worth refusing to connect for.
                found if when_shared != WhenShared::HoldBack && !asked.is_empty() => {
                    return Err(asked.refused_when_shared(target, found.is_some()));
                }
                _ => SessionSettings::default(),
            };
            held_back = settings.without(&kept);
            settings = kept;
        }
        if !settings.is_empty() {
            client
                .batch_execute(&settings.for_session())
                .await
                .map_err(|err| from_connect_error(&err, target))?;
        }
    }

    let (info, in_recovery) = bootstrap(&client, target, &settings, key_exchange).await?;
    let read_only = info.read_only || held_back.read_only;
    if let Err(diagnostic) = verify_target_session_attrs(target, read_only, in_recovery) {
        drop(client);
        return Err(diagnostic);
    }
    // With no setting to send, only the facts just read tell.
    let own = own.unwrap_or_else(|| info.backend_pid == client.process_id().to_string());
    let connected_endpoint = Endpoint {
        host: target.host.clone(),
        port: target.port,
    };
    Ok(Session {
        lent_by: (!own).then(|| Box::new(target.for_endpoint(&connected_endpoint))),
        client,
        user_sql_gate: UserSqlGate::default(),
        info,
        connected_endpoint,
        tls,
        notices,
        notifications,
        notice_privacy,
        connection_lost,
        driver,
        held_back,
        trace: std::sync::Mutex::default(),
    })
}

/// Opens one connection, and says how its TLS handshake exchanged keys.
/// `setting` goes to the server as the connection starts.
async fn open(
    target: &ConnectionTarget,
    tls: &crate::postgres::tls::TlsOptions,
    notice_privacy: &Arc<AtomicBool>,
    setting: Option<(&str, &str)>,
) -> Result<(Established, KeyExchange), Diagnostic> {
    let mut config = build_config(target);
    match setting {
        // Every connection has one, and it wins over the options.
        Some(("application_name", value)) => {
            config.application_name(value);
        }
        Some((name, value)) => {
            config.options(format!("-c {name}={}", value.replace(' ', "")));
        }
        None => {}
    }
    let notice_privacy = Arc::clone(notice_privacy);
    // Read once the connection is open, from the handshake that opened it. With
    // no TLS configured there is no handshake and so nothing to read.
    Ok(match observed_connector(tls)? {
        None => (
            establish(&config, tokio_postgres::NoTls, target, notice_privacy).await?,
            KeyExchange::Unknown,
        ),
        Some(connector) => {
            let observer = connector.observer();
            let opened = establish(&config, connector, target, notice_privacy).await?;
            (opened, observer.key_exchange())
        }
    })
}

/// What still holds for a client's next transaction behind a proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lasts {
    /// The client has one server session until it disconnects.
    Everything,
    /// Sessions are shared, but the proxy keeps the setting asked about for each
    /// client. PgBouncer does so for read-only from version 1.26.
    TheSetting,
    Nothing,
}

/// Finds out what lasts for `client`.
///
/// PgBouncer renames prepared statements when it pools by transaction, and then
/// sessions are shared for certain. That can be switched off, and other proxies
/// need not do it, so a second connection is compared with this one as well. If
/// the proxy keeps one server session for each client, the two are never answered
/// by the same one, however often both ask. If it lends sessions out, they meet on
/// one or are moved about. Each asks twice in a row at first, because a proxy that
/// goes round two sessions would otherwise give each connection its own.
///
/// To find out about one setting, the second connection asks for another value of it
/// than `client` has, as it opens. A proxy that does not keep it for each client
/// refuses or ignores that, so nothing is left on a server session. One that does
/// shows it to the second connection alone.
///
/// `None` if it could not be found out, for example because the pool has no
/// session left for the second connection.
async fn what_lasts(
    client: &Client,
    target: &ConnectionTarget,
    tls: &crate::postgres::tls::TlsOptions,
    probe: Option<Probe>,
) -> Option<Lasts> {
    let (name, values) = probe.unwrap_or(READ_ONLY_PROBE);
    let ask = format!("SELECT pg_catalog.pg_backend_pid(), pg_catalog.current_setting('{name}')");
    let compare = async {
        let shared = renames_statements(client).await;
        if shared && probe.is_none() {
            return Some(Lasts::Nothing);
        }
        let privacy = Arc::default();
        let mut expected = [String::new(), String::new()];
        let mut opened = None;
        if probe.is_some() {
            let here = single_row(client, &ask).await.ok()??;
            let here = here.get(1).unwrap_or_default();
            let other = values.into_iter().find(|value| *value != here)?;
            expected = [here.to_owned(), other.to_owned()];
            opened = open(target, tls, &privacy, Some((name, other))).await.ok();
        }
        let mut apart = opened.is_some();
        let ((second, ..), _) = match opened {
            Some(opened) => opened,
            None => open(target, tls, &privacy, None).await.ok()?,
        };
        let mut answered_by = [None, None];
        let mut moved = shared;
        for turn in [0, 0, 1, 1, 0, 1] {
            let row = single_row([client, &second][turn], &ask).await.ok()??;
            let process = row.get(0).map(str::to_owned);
            moved |= answered_by[turn].is_some() && answered_by[turn] != process;
            answered_by[turn] = process;
            apart &= row.get(1) == Some(expected[turn].as_str());
        }
        Some(if !moved && answered_by[0] != answered_by[1] {
            Lasts::Everything
        } else if apart {
            Lasts::TheSetting
        } else {
            Lasts::Nothing
        })
    };
    let limit = target.connect_timeout.min(SECOND_CONNECTION_LIMIT);
    tokio::time::timeout(limit, compare).await.ok().flatten()
}

/// Whether the server knows a prepared statement by a name that PgBouncer gave it.
/// If the statement is gone by the time it runs, another session was asked.
async fn renames_statements(client: &Client) -> bool {
    const NAMES: &str = "SELECT name::text FROM pg_catalog.pg_prepared_statements \
         WHERE statement LIKE '%name given by a pooler%'";
    let renamed = client.query(NAMES, &[]).await.map_or(true, |rows| {
        rows.iter()
            .any(|row| row.get::<_, &str>(0).starts_with("PGBOUNCER_"))
    });
    // The statement is closed without waiting for an answer. A client that left
    // before the answer came would make PgBouncer close the server session.
    let _ = client.simple_query("").await;
    renamed
}

/// How long [`what_lasts`] may take. A full pool makes it wait.
const SECOND_CONNECTION_LIMIT: Duration = Duration::from_secs(5);

/// The process of the server session that answers.
async fn server_process_id(client: &Client) -> Result<i32, tokio_postgres::Error> {
    let row = single_row(client, "SELECT pg_catalog.pg_backend_pid()").await?;
    Ok(row
        .as_ref()
        .and_then(|row| row.get(0))
        .and_then(|pid| pid.parse().ok())
        .unwrap_or_default())
}

fn summarize_attempt_error(diagnostic: &Diagnostic) -> String {
    let raw = match diagnostic.likely_cause.as_deref() {
        Some(cause) if !cause.is_empty() => format!("{} ({cause})", diagnostic.headline),
        _ => diagnostic.headline.clone(),
    };
    crate::diagnostics::redact_text(&raw)
}

fn multi_host_failure_diagnostic(
    target: &ConnectionTarget,
    attempts: &[(String, String)],
) -> Diagnostic {
    let endpoints: Vec<&str> = attempts.iter().map(|(ep, _)| ep.as_str()).collect();
    let details: Vec<String> = attempts
        .iter()
        .enumerate()
        .map(|(index, (endpoint, reason))| format!("{}. {endpoint}: {reason}", index + 1))
        .collect();
    let mut diagnostic = Diagnostic::new(
        DiagnosticKind::Connection,
        format!(
            "could not connect to any of the {} candidate endpoints ({})",
            attempts.len(),
            endpoints.join(", ")
        ),
        format!("connecting to {}", target.safe_display()),
    )
    .likely_cause(details.join("; "))
    .next_action(
        "check each candidate host, port, TLS configuration, and target_session_attrs policy; \
         nothing was downgraded or retried after connecting",
    );
    for (index, (endpoint, reason)) in attempts.iter().enumerate() {
        diagnostic = diagnostic.technical(
            format!("Attempt {}", index + 1),
            format!("{endpoint}: {reason}"),
        );
    }
    diagnostic
}

type Established = (
    Client,
    Arc<Notices>,
    Arc<NotificationInbox>,
    Arc<AtomicBool>,
    tokio::task::AbortHandle,
);

fn connect_diagnostic_specificity(kind: DiagnosticKind) -> u8 {
    match kind {
        DiagnosticKind::Tls | DiagnosticKind::Authentication => 3,
        DiagnosticKind::Connection => 1,
        _ => 2,
    }
}

fn select_preferred_connect_diagnostic(
    existing: Option<Diagnostic>,
    candidate: Diagnostic,
) -> Diagnostic {
    match existing {
        Some(prev)
            if connect_diagnostic_specificity(prev.kind)
                > connect_diagnostic_specificity(candidate.kind) =>
        {
            prev
        }
        _ => candidate,
    }
}

async fn connect_across_resolved_addresses<T>(
    config: &tokio_postgres::Config,
    tls: T,
    target: &ConnectionTarget,
) -> Result<(Client, tokio_postgres::Connection<Socket, T::Stream>), Diagnostic>
where
    T: MakeTlsConnect<Socket> + Clone + Send + 'static,
    T::Stream: Send + 'static,
    T::TlsConnect: Send,
    <T::TlsConnect as TlsConnect<Socket>>::Future: Send,
{
    if let Host::Tcp(host) = &target.host
        && host.parse::<std::net::IpAddr>().is_err()
        && let Ok(addrs) = tokio::net::lookup_host((host.as_str(), target.port)).await
    {
        let mut unique_ips = Vec::new();
        for addr in addrs {
            if !unique_ips.contains(&addr.ip()) {
                unique_ips.push(addr.ip());
            }
        }
        if unique_ips.len() > 1 {
            let mut best_error = None;
            for ip in unique_ips {
                let mut single = config.clone();
                single.hostaddr(ip);
                match single.connect(tls.clone()).await {
                    Ok(pair) => return Ok(pair),
                    Err(err) => {
                        best_error = Some(select_preferred_connect_diagnostic(
                            best_error,
                            from_connect_error(&err, target),
                        ));
                    }
                }
            }
            if let Some(err) = best_error {
                return Err(err);
            }
        }
    }

    config
        .connect(tls)
        .await
        .map_err(|err| from_connect_error(&err, target))
}

/// Connects, then moves the connection onto a task that forwards notices and notifications.
async fn establish<T>(
    config: &tokio_postgres::Config,
    tls: T,
    target: &ConnectionTarget,
    notice_privacy: Arc<AtomicBool>,
) -> Result<Established, Diagnostic>
where
    T: MakeTlsConnect<Socket> + Clone + Send + 'static,
    T::Stream: Send + 'static,
    T::TlsConnect: Send,
    <T::TlsConnect as TlsConnect<Socket>>::Future: Send,
{
    let attempt = tokio::time::timeout(
        target.connect_timeout,
        connect_across_resolved_addresses(config, tls, target),
    );
    let (client, mut connection) = match attempt.await {
        Ok(Ok(pair)) => pair,
        Ok(Err(diag)) => return Err(diag),
        Err(_elapsed) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Connection,
                format!(
                    "no response from {} after {} seconds",
                    target.host.display(),
                    target.connect_timeout.as_secs()
                ),
                format!("connecting to {}", target.safe_display()),
            )
            .likely_cause(
                "the host is unreachable, or a firewall is dropping packets rather than \
                 refusing them",
            )
            .next_action(
                "check the host and port, or raise connection.connect-timeout-seconds if the \
                 server is simply slow to accept",
            ));
        }
    };

    let notices = Arc::new(Notices::default());
    let notifications = Arc::new(NotificationInbox::new());
    let connection_lost = Arc::new(AtomicBool::new(false));
    let task_notices = Arc::clone(&notices);
    let task_notifications = Arc::clone(&notifications);
    let task_lost = Arc::clone(&connection_lost);

    let driver = tokio::spawn(async move {
        // Polling the connection directly, rather than awaiting it as a future,
        // is what makes server notices visible to the interface.
        let mut stream = futures_util::stream::poll_fn(move |cx| connection.poll_message(cx));
        while let Some(message) = stream.next().await {
            match message {
                Ok(AsyncMessage::Notice(notice))
                    if task_notices.parsed_call.take(
                        notice.parsed_severity(),
                        notice.message(),
                        notice.detail(),
                    ) => {}
                Ok(AsyncMessage::Notice(notice)) => {
                    task_notices.retain(&notice_privacy, (&notice).into());
                }
                Ok(AsyncMessage::Notification(n)) => {
                    let event = crate::ops::PubSubNotification {
                        timestamp: chrono::Utc::now()
                            .format("%Y-%m-%d %H:%M:%S UTC")
                            .to_string(),
                        channel: n.channel().to_string(),
                        sender_pid: n.process_id() as u32,
                        payload: n.payload().to_string(),
                    };
                    task_notifications.queue().push(event);
                    task_notifications.changed.notify_one();
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        task_lost.store(true, Ordering::SeqCst);
        task_notifications.changed.notify_one();
    });

    let driver = driver.abort_handle();
    Ok((client, notices, notifications, connection_lost, driver))
}

/// When the operating system asks an idle connection whether the other end is still there.
///
/// The usual two hours let a dead connection look alive, and firewalls and load balancers
/// drop an idle one long before that. Together these end a connection after about three
/// minutes without any answer, so a shorter interruption is survived. Only the network
/// has to answer: a server that is busy, or a session in a transaction, is left alone.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(60);
/// How long after an unanswered question the next one follows.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
/// How many unanswered questions end the connection. Windows always uses ten.
const KEEPALIVE_RETRIES: u32 = 12;

/// Builds the driver configuration from a resolved target.
fn build_config(target: &ConnectionTarget) -> tokio_postgres::Config {
    let mut config = tokio_postgres::Config::new();
    match &target.host {
        Host::Tcp(host) => {
            config.host(host);
        }
        // `host_path` exists only where Unix sockets do. Target resolution
        // already refuses a socket on platforms without them and says so, which
        // makes the second arm unreachable; it is written as a total function
        // rather than a panic so a future caller cannot turn it into a crash.
        #[cfg(unix)]
        Host::Socket(path) => {
            config.host_path(path);
        }
        #[cfg(not(unix))]
        Host::Socket(path) => {
            config.host(&path.display().to_string());
        }
    }
    config
        .port(target.port)
        .user(&target.user)
        .dbname(&target.database)
        .application_name(&target.application_name)
        .connect_timeout(target.connect_timeout)
        .keepalives_idle(KEEPALIVE_IDLE)
        .keepalives_interval(KEEPALIVE_INTERVAL)
        .keepalives_retries(KEEPALIVE_RETRIES);

    if let Some(password) = &target.password {
        config.password(password.expose_secret());
    }

    config.ssl_mode(match target.sslmode {
        SslMode::Disable => PgSslMode::Disable,
        SslMode::Prefer => PgSslMode::Prefer,
        // Require, verify-ca and verify-full all require TLS at the protocol
        // level. What differs is the certificate policy, which lives in the
        // rustls configuration, not here.
        SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull => PgSslMode::Require,
    });

    config
}

/// Reads back the facts about the session from the server itself.
async fn bootstrap(
    client: &Client,
    target: &ConnectionTarget,
    settings: &SessionSettings,
    key_exchange: KeyExchange,
) -> Result<(SessionInfo, bool), Diagnostic> {
    const FULL: &str = "SELECT current_setting('server_version') AS server_version, \
         pg_backend_pid()::text AS backend_pid, \
         current_setting('search_path') AS search_path, \
         current_setting('transaction_read_only') AS read_only, \
         pg_is_in_recovery()::text AS in_recovery, \
         coalesce((SELECT ssl::text FROM pg_stat_ssl WHERE pid = pg_backend_pid()), 'unknown') AS ssl, \
         coalesce((SELECT version FROM pg_stat_ssl WHERE pid = pg_backend_pid()), '') AS ssl_version, \
         coalesce((SELECT cipher FROM pg_stat_ssl WHERE pid = pg_backend_pid()), '') AS ssl_cipher";
    const MINIMAL: &str = "SELECT current_setting('server_version') AS server_version, \
         pg_backend_pid()::text AS backend_pid, \
         current_setting('search_path') AS search_path, \
         current_setting('transaction_read_only') AS read_only, \
         pg_is_in_recovery()::text AS in_recovery";

    // pg_stat_ssl can be restricted on a hardened server. Falling back keeps the
    // session usable, and the TLS state is then reported as unknown rather than
    // guessed from what was requested.
    let (row, has_ssl_columns) = match single_row(client, FULL).await {
        Ok(Some(row)) => (row, true),
        _ => (
            single_row(client, MINIMAL)
                .await
                .map_err(|err| from_connect_error(&err, target))?
                .ok_or_else(|| {
                    Diagnostic::new(
                        DiagnosticKind::Connection,
                        "the server accepted the connection but returned no session information",
                        "reading session state after connecting",
                    )
                    .likely_cause("a proxy or pooler may be intercepting the connection")
                    .next_action("connect directly to the PostgreSQL server to confirm")
                })?,
            false,
        ),
    };

    let get = |name: &str| -> String { row.get(name).unwrap_or_default().to_owned() };

    let tls = if target.sslmode == SslMode::Disable {
        TlsState::Disabled
    } else if !has_ssl_columns {
        TlsState::Unknown
    } else {
        match get("ssl").as_str() {
            "t" | "true" => TlsState::Active {
                version: non_empty(get("ssl_version"), "TLS"),
                cipher: non_empty(get("ssl_cipher"), "unknown cipher"),
                mode: target.sslmode,
                // The group is the client's own record of its handshake and the
                // version is the server's view of it. They are kept only when
                // the two agree on TLS 1.3, the one protocol the group is read for.
                key_exchange: key_exchange.confirmed_against(&get("ssl_version")),
            },
            "f" | "false" => TlsState::NotNegotiated,
            _ => TlsState::Unknown,
        }
    };

    let info = SessionInfo {
        target: target.safe_display(),
        database: target.database.clone(),
        user: target.user.clone(),
        server_version: get("server_version"),
        backend_pid: get("backend_pid"),
        search_path: get("search_path"),
        read_only: matches!(get("read_only").as_str(), "on" | "t" | "true"),
        tls,
        environment: target.environment.clone(),
        statement_timeout: settings.statement_timeout,
        lock_timeout: settings.lock_timeout,
        idle_in_transaction_session_timeout: settings.idle_in_transaction_session_timeout,
    };
    let in_recovery = matches!(get("in_recovery").as_str(), "t" | "true");

    Ok((info, in_recovery))
}

fn verify_target_session_attrs(
    target: &ConnectionTarget,
    read_only: bool,
    in_recovery: bool,
) -> Result<(), Diagnostic> {
    let observed = match target.target_session_attrs {
        TargetSessionAttrs::Any => return Ok(()),
        TargetSessionAttrs::ReadWrite if !read_only => return Ok(()),
        TargetSessionAttrs::ReadOnly if read_only => return Ok(()),
        TargetSessionAttrs::Primary if !in_recovery => return Ok(()),
        TargetSessionAttrs::Standby if in_recovery => return Ok(()),
        TargetSessionAttrs::ReadWrite => "read-only",
        TargetSessionAttrs::ReadOnly => "read-write",
        TargetSessionAttrs::Primary => "standby",
        TargetSessionAttrs::Standby => "primary",
    };
    let requested = target.target_session_attrs.as_str();
    Err(Diagnostic::new(
        DiagnosticKind::Connection,
        format!(
            "server is {observed}, refusing connection because target_session_attrs={requested} was requested"
        ),
        format!("verifying session attributes on {}", target.safe_display()),
    )
    .likely_cause(format!(
        "the connected PostgreSQL session reported {observed} state (transaction_read_only={}, pg_is_in_recovery={in_recovery})",
        if read_only { "on" } else { "off" }
    ))
    .next_action(format!(
        "connect to a {requested} server, or change target_session_attrs (for example --target-session-attrs any)"
    ))
    .technical("target_session_attrs", requested)
    .technical("Observed state", observed))
}

/// Runs a query expected to return exactly one row.
async fn single_row(
    client: &Client,
    sql: &str,
) -> Result<Option<tokio_postgres::SimpleQueryRow>, tokio_postgres::Error> {
    let messages = client.simple_query(sql).await?;
    Ok(messages.into_iter().find_map(|message| match message {
        tokio_postgres::SimpleQueryMessage::Row(row) => Some(row),
        _ => None,
    }))
}

fn non_empty(value: String, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_owned()
    } else {
        value
    }
}

#[cfg(test)]
mod tests;
