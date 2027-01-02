//! Maintenance through the production session boundary runs under the limits of
//! the session it is given, can be cancelled there, and never lands inside a
//! transaction the user has open.
//!
//! Every object is temporary and synthetic, so nothing outlives a session.
//! Missing fixture access is an explicit skip; these checks do not start, stop
//! or modify shared database fixtures.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::target::{
    DEFAULT_OBJECT_TREE_LOCK_TIMEOUT, DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT,
};
use ignatius::connection::{
    ConnectionArgs, ConnectionTarget, EnvSnapshot, SessionTimeoutKind, resolve,
};
use ignatius::diagnostics::DiagnosticKind;
use ignatius::ops::{MaintenanceKind, MaintenanceOptions, ReindexScope};
use ignatius::postgres::session::StatementCancellation;
use ignatius::postgres::{Session, session};
use ignatius::query::result::{ExecutionStatus, JobId, TransactionState};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long rebuilding the slow index takes at the least: each of its rows
/// sleeps once.
const REBUILD: Duration = Duration::from_millis(12 * 50);

/// Makes every row sleep so long that a rebuild takes a minute. A test that cuts
/// one short then has time to do it, on a slow machine too.
const SLOWER: &str = "SET ignatius_test.nap = '5'";

fn target() -> Option<ConnectionTarget> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    }
    Some(
        resolve(
            Some(&uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &Config::default().connection,
        )
        .expect("synthetic fixture target resolves"),
    )
}

async fn open(target: &ConnectionTarget) -> Session {
    tokio::time::timeout(
        Duration::from_secs(60),
        session::connect(target, Duration::ZERO),
    )
    .await
    .expect("fixture connection is bounded")
    .expect("disposable fixture connects")
}

/// Runs `sql` and returns the first value of its last statement, if any.
async fn run(session: &Session, sql: &str) -> Option<String> {
    let execution = session.execute(sql, 10, JobId(9800)).await;
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{execution:?}"
    );
    let rows = &execution.statements.last()?.result_set.as_ref()?.rows;
    rows.first()?.first()?.raw().map(str::to_owned)
}

/// A session with a temporary table whose index takes [`REBUILD`] to rebuild.
async fn slow_fixture() -> Option<Session> {
    let session = open(&target()?).await;
    run(
        &session,
        "SET ignatius_test.nap = '0.05'; \
         CREATE FUNCTION pg_temp.slow_key(value integer) RETURNS integer \
         LANGUAGE plpgsql IMMUTABLE AS $$ BEGIN \
         PERFORM pg_catalog.pg_sleep( \
             pg_catalog.current_setting('ignatius_test.nap')::double precision); \
         RETURN value; END $$; \
         CREATE TEMP TABLE slow_maintenance (id integer); \
         INSERT INTO slow_maintenance SELECT generate_series(1, 12); \
         CREATE INDEX slow_maintenance_key ON slow_maintenance (pg_temp.slow_key(id))",
    )
    .await;
    Some(session)
}

fn reindex() -> MaintenanceOptions {
    MaintenanceOptions {
        kind: MaintenanceKind::Reindex {
            concurrently: false,
            scope: ReindexScope::Table,
        },
        target: Some("slow_maintenance".into()),
        confirm_production: false,
    }
}

async fn index_file(session: &Session) -> String {
    run(
        session,
        "SELECT pg_relation_filenode('slow_maintenance_key')",
    )
    .await
    .expect("the index has a storage file")
}

#[tokio::test]
async fn maintenance_runs_for_as_long_as_its_own_session_allows() {
    let Some(session) = slow_fixture().await else {
        return;
    };
    let never = StatementCancellation::new();
    let before = index_file(&session).await;

    // A limit shorter than the rebuild ends it, and is reported beforehand.
    run(&session, SLOWER).await;
    session
        .set_session_timeout(SessionTimeoutKind::Statement, Duration::from_secs(2))
        .await
        .expect("the limit is set");
    let limits = session.maintenance_limits().await.expect("limits are read");
    assert_eq!(limits.statement_timeout, "2s");
    let stopped = session
        .execute_maintenance_cancellable(&reindex(), &never)
        .await
        .expect_err("the rebuild outlasts two seconds");
    assert_eq!(stopped.kind, DiagnosticKind::Cancelled);
    assert!(
        stopped.headline.contains("statement timeout"),
        "{}",
        stopped.headline
    );
    assert_eq!(index_file(&session).await, before, "nothing was rebuilt");

    // With no limit the same command finishes, and adds none of its own.
    session
        .set_session_timeout(SessionTimeoutKind::Statement, Duration::ZERO)
        .await
        .expect("the limit is lifted");
    run(&session, "SET ignatius_test.nap = '0.05'").await;
    let started = Instant::now();
    session
        .execute_maintenance_cancellable(&reindex(), &never)
        .await
        .expect("the rebuild finishes");
    assert!(started.elapsed() >= REBUILD, "{:?}", started.elapsed());
    assert_ne!(index_file(&session).await, before, "the index was rebuilt");
    let limits = session.maintenance_limits().await.expect("limits are read");
    assert_eq!(
        limits.describe(),
        "statement_timeout none, lock_timeout none"
    );
}

/// Why the workbench does not run maintenance on the object tree's session.
#[tokio::test]
async fn notices_a_run_returns_are_not_counted_as_abandoned() {
    let Some(target) = target() else { return };
    let session = open(&target).await;
    run(&session, "CREATE TEMP TABLE noticed (id integer)").await;
    let before = session.notice_checkpoint().totals;
    let result = session
        .execute_maintenance(&MaintenanceOptions {
            kind: MaintenanceKind::Analyze { verbose: true },
            target: Some("pg_temp.noticed".to_owned()),
            ..reindex()
        })
        .await
        .expect("the synthetic table can be analysed");
    assert!(!result.notices.is_empty(), "VERBOSE reports what it did");
    assert_eq!(session.notice_checkpoint().totals, before);
}

#[tokio::test]
async fn the_limits_read_are_the_ones_the_server_holds_for_that_session() {
    let Some(target) = target() else {
        return;
    };
    let tree = open(&target.for_object_tree()).await;
    let limits = tree.maintenance_limits().await.expect("limits are read");
    let seconds = |limit: Duration| format!("{}s", limit.as_secs());
    assert_eq!(
        limits.statement_timeout,
        seconds(DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT)
    );
    assert_eq!(
        limits.lock_timeout,
        seconds(DEFAULT_OBJECT_TREE_LOCK_TIMEOUT)
    );

    // A `SET` typed in the editor counts, though no setting here recorded it.
    let query = open(&target).await;
    run(&query, "SET statement_timeout = '7min'").await;
    let limits = query.maintenance_limits().await.expect("limits are read");
    assert_eq!(limits.statement_timeout, "7min");
    let major: u32 = run(&query, "SHOW server_version_num")
        .await
        .and_then(|version| version.parse::<u32>().ok())
        .expect("a version number")
        / 10_000;
    assert_eq!(limits.transaction_timeout.is_some(), major >= 17);
}

#[tokio::test]
async fn running_and_waiting_maintenance_can_both_be_cancelled() {
    let Some(session) = slow_fixture().await else {
        return;
    };
    let observer = open(&target().expect("the fixture has a target")).await;
    let session = Arc::new(session);
    let before = index_file(&session).await;
    run(&session, SLOWER).await;
    let start = |cancellation: &StatementCancellation| {
        let (session, cancellation) = (Arc::clone(&session), cancellation.clone());
        tokio::spawn(async move {
            session
                .execute_maintenance_cancellable(&reindex(), &cancellation)
                .await
        })
    };

    let running = StatementCancellation::new();
    let first = start(&running);
    let rebuilding = format!(
        "SELECT count(*) FROM pg_stat_activity WHERE pid = {} AND wait_event = 'PgSleep'",
        session.info().backend_pid
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while run(&observer, &rebuilding).await.as_deref() != Some("1") {
        assert!(Instant::now() < deadline, "the rebuild never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The session is busy, so the limits are not guessed at.
    assert_eq!(
        session.maintenance_limits().await,
        Err("the query connection is busy".to_owned())
    );
    let waiting = StatementCancellation::new();
    let second = start(&waiting);
    tokio::time::sleep(Duration::from_millis(50)).await;

    waiting.request_cancel().await.expect("withdrawn");
    let withdrawn = second.await.expect("joins").expect_err("it never ran");
    assert_eq!(withdrawn.kind, DiagnosticKind::Cancelled);
    assert!(
        withdrawn.headline.contains("before it was sent"),
        "{}",
        withdrawn.headline
    );

    running.request_cancel().await.expect("delivered");
    let stopped = first.await.expect("joins").expect_err("it was cancelled");
    assert_eq!(stopped.kind, DiagnosticKind::Cancelled);
    assert!(
        stopped.headline.contains("user request"),
        "{}",
        stopped.headline
    );
    assert_eq!(index_file(&session).await, before, "nothing was rebuilt");
}

#[tokio::test]
async fn maintenance_refuses_to_start_inside_an_open_transaction() {
    let Some(session) = slow_fixture().await else {
        return;
    };
    let before = index_file(&session).await;
    run(
        &session,
        "BEGIN; CREATE TEMP TABLE maintenance_marker (id int)",
    )
    .await;

    let refused = session
        .execute_maintenance_cancellable(&reindex(), &StatementCancellation::new())
        .await
        .expect_err("a transaction is open");
    assert!(
        refused.headline.contains("not outside a transaction"),
        "{}",
        refused.headline
    );
    assert_eq!(
        session.maintenance_limits().await,
        Err("a transaction is open on the query connection".to_owned())
    );

    // The user's transaction is still open, with its work in it.
    let after = session
        .execute("SELECT count(*) FROM maintenance_marker", 10, JobId(9801))
        .await;
    assert_eq!(after.status, ExecutionStatus::Succeeded);
    assert_eq!(after.transaction, TransactionState::Open);
    run(&session, "ROLLBACK").await;
    assert_eq!(index_file(&session).await, before, "nothing was rebuilt");
}

/// PostgreSQL would rebuild it all the same. The editor sends its SQL this way, and
/// `toggle-read-only` switches the session.
#[tokio::test]
async fn the_editor_rebuilds_no_index_while_the_session_is_read_only() {
    let Some(session) = slow_fixture().await else {
        return;
    };
    let before = index_file(&session).await;
    let rebuild = "REINDEX TABLE slow_maintenance";

    assert!(
        session
            .set_session_read_only(true)
            .await
            .expect("read-only")
    );
    let refused = session
        .execute_for_workbench(rebuild, None, 10, JobId(9801))
        .await;
    assert_eq!(refused.status, ExecutionStatus::Failed);
    let error = refused.error.expect("a refusal");
    assert_eq!(error.kind, DiagnosticKind::Usage);
    assert!(error.headline.contains("REINDEX"), "{}", error.headline);
    assert_eq!(index_file(&session).await, before);

    assert!(
        !session
            .set_session_read_only(false)
            .await
            .expect("read-write")
    );
    let ran = session
        .execute_for_workbench(rebuild, None, 10, JobId(9802))
        .await;
    assert_eq!(ran.status, ExecutionStatus::Succeeded, "{:?}", ran.error);
    assert_ne!(index_file(&session).await, before);
}
