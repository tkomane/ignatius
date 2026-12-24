//! QA contract: a proxy that pools by transaction, from the user's side.
//!
//! A refused change must leave nothing behind and leave the client usable, what is
//! not shared must work as before, and the advice in the message must work. Set
//! `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

#[path = "support/pooler.rs"]
mod pooler;

use ignatius::config::Config;
use ignatius::connection::{
    ConnectionArgs, ConnectionTarget, EnvSnapshot, SessionPlannerGuc as Guc, SessionTimeoutKind,
    resolve,
};
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::{Session, session};
use ignatius::query::result::{ExecutionStatus, JobId};
use pooler::Lends;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "qa_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Login, address and database of a URI.
fn parts(uri: &str) -> (&str, &str, &str) {
    let (login, rest) = uri.rsplit_once('@').expect("a login in the URI");
    let (address, name) = rest.split_once('/').expect("a database in the URI");
    (login, address, name.split('?').next().expect("a database"))
}

/// The fixture behind a pooler of its own.
fn pooled(uri: &str, processes: usize, sessions: usize, lends: Lends) -> String {
    let (login, address, name) = parts(uri);
    let address = pooler::start(address, processes, sessions, lends);
    format!("{login}@{address}/{name}?sslmode=disable")
}

fn target(uri: &str) -> ConnectionTarget {
    resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("the target resolves")
}

async fn open(uri: &str) -> Session {
    session::connect(&target(uri), Duration::ZERO)
        .await
        .expect("connect")
}

/// Runs `sql` and returns the first value of its last statement, if any.
async fn run(session: &Session, sql: &str) -> Option<String> {
    let execution = session.execute(sql, 10, JobId(1)).await;
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{sql}: {execution:?}"
    );
    let rows = &execution.statements.last()?.result_set.as_ref()?.rows;
    rows.first()?.first()?.raw().map(str::to_owned)
}

const CHANGED: &str = "SELECT coalesce(string_agg(name || '=' || setting, ' ' ORDER BY name), '') \
     FROM pg_settings WHERE source = 'session'";

fn ignatius(arguments: &[&str]) -> Output {
    let state = tempfile::tempdir().expect("a private directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGOPTIONS",
    ] {
        command.env_remove(key);
    }
    command.args(arguments).output().expect("run ignatius")
}

/// Every setting that has a control of its own in the client.
const EVERY_SETTING: &[Guc] = &[
    Guc::Jit,
    Guc::EnableSeqscan,
    Guc::EnableIndexscan,
    Guc::EnableIndexonlyscan,
    Guc::EnableBitmapscan,
    Guc::EnableSort,
    Guc::EnableHashagg,
    Guc::EnableHashjoin,
    Guc::EnableNestloop,
    Guc::EnableMergejoin,
    Guc::EnableMaterial,
    Guc::EnableMemoize,
    Guc::EnableIncrementalSort,
    Guc::EnableGathermerge,
    Guc::EnableParallelHash,
    Guc::EnablePartitionPruning,
    Guc::EnableParallelAppend,
    Guc::EnablePartitionwiseJoin,
    Guc::EnablePartitionwiseAggregate,
    Guc::ParallelWorkers,
    Guc::JoinCollapseLimit,
    Guc::FromCollapseLimit,
    Guc::GeqoThreshold,
    Guc::EnableTidscan,
    Guc::EnableAsyncAppend,
    Guc::Geqo,
    Guc::DefaultStatisticsTarget,
    Guc::SeqPageCost,
    Guc::RandomPageCost,
    Guc::MaintenanceWorkMem,
    Guc::EffectiveCacheSize,
    Guc::PlanCacheMode,
    Guc::ConstraintExclusion,
    Guc::ParallelLeaderParticipation,
    Guc::HashMemMultiplier,
    Guc::CpuTupleCost,
    Guc::ParallelSetupCost,
    Guc::ParallelTupleCost,
    Guc::JitAboveCost,
    Guc::CpuIndexTupleCost,
    Guc::CpuOperatorCost,
    Guc::JitInlineAboveCost,
    Guc::JitOptimizeAboveCost,
    Guc::MinParallelTableScanSize,
    Guc::MinParallelIndexScanSize,
    Guc::CursorTupleFraction,
    Guc::GeqoEffort,
    Guc::JitExpressions,
    Guc::JitTupleDeforming,
    Guc::GeqoSelectionBias,
    Guc::GeqoSeed,
    Guc::SynchronousCommit,
    Guc::ByteaOutput,
    Guc::IntervalStyle,
    Guc::ExtraFloatDigits,
    Guc::ClientMinMessages,
    Guc::QuoteAllIdentifiers,
    Guc::CheckFunctionBodies,
    Guc::RowSecurity,
    Guc::DateStyle,
    Guc::ParallelMaintenanceWorkers,
    Guc::EffectiveIoConcurrency,
    Guc::VacuumCostDelay,
];

/// A reset is a change as well: it would undo what another client set.
#[test]
fn no_setting_of_the_client_escapes_the_check() {
    let Some(uri) = uri_or_skip() else { return };
    let pooled = pooled(&uri, 1, 1, Lends::Transaction);
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(async {
            let (ours, other) = (open(&pooled).await, open(&pooled).await);
            // Another client's own choices, which a reset would undo.
            run(&other, "SET jit = off").await;
            run(&other, "SET geqo_effort = 3").await;
            let before = run(&other, CHANGED).await.expect("a list");
            assert_eq!(before, "geqo_effort=3 jit=off");

            let mut accepted = Vec::new();
            for setting in EVERY_SETTING {
                match ours.set_planner_guc(*setting, None).await {
                    Ok(value) => accepted.push(format!("{} = {value}", setting.guc_name())),
                    Err(refusal) => {
                        let headline = refusal.headline;
                        assert!(headline.contains(setting.guc_name()), "{headline}");
                    }
                }
            }
            assert!(accepted.is_empty(), "{accepted:?}");
            assert_eq!(run(&other, CHANGED).await, Some(before));
        });
}

fn text(refusal: &Diagnostic) -> String {
    format!(
        "{} {} {} {}",
        refusal.headline,
        refusal.attempted,
        refusal.likely_cause.as_deref().unwrap_or_default(),
        refusal.next_action.as_deref().unwrap_or_default()
    )
}

/// What the message advises has to work there, and leave nothing behind.
#[test]
fn the_advice_in_the_refusal_works_on_the_same_connection() {
    let Some(uri) = uri_or_skip() else { return };
    let (login, ..) = parts(&uri);
    let password = login.rsplit_once(':').expect("a password").1.to_owned();
    let pooled = pooled(&uri, 1, 1, Lends::Transaction);
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(async {
            let (ours, other) = (open(&pooled).await, open(&pooled).await);
            let limit = Duration::from_secs(7);
            let refusals = [
                (
                    ours.set_session_timeout(SessionTimeoutKind::Lock, limit)
                        .await
                        .expect_err("shared"),
                    "SET LOCAL lock_timeout",
                    "BEGIN; SET LOCAL lock_timeout = '7s'; SHOW lock_timeout;",
                    "7s",
                ),
                (
                    ours.set_session_role(Some("pg_monitor"))
                        .await
                        .expect_err("shared"),
                    "SET LOCAL ROLE",
                    "BEGIN; SET LOCAL ROLE pg_monitor; SELECT current_user;",
                    "pg_monitor",
                ),
                (
                    ours.set_session_read_only(true).await.expect_err("shared"),
                    "BEGIN READ ONLY",
                    "BEGIN READ ONLY; SHOW transaction_read_only;",
                    "on",
                ),
            ];
            for (refusal, advice, sql, expected) in refusals {
                let said = text(&refusal);
                assert!(said.contains(advice), "{said}");
                assert!(!said.contains(&password), "a message holds the password");
                // The client takes the kind Connection for a lost connection.
                assert_eq!(refusal.kind, DiagnosticKind::Usage, "{said}");
                assert_eq!(run(&ours, sql).await.as_deref(), Some(expected));
                run(&ours, "COMMIT").await;
            }
            assert!(!ours.is_closed());
            assert_eq!(run(&other, CHANGED).await.as_deref(), Some(""));
            let user = run(&other, "SELECT (current_user = session_user)::text").await;
            assert_eq!(user.as_deref(), Some("true"));
        });
}

/// The only server session is busy, so nothing can be found out. The change is
/// refused in bounded time, says that it is not certain, and the client goes on.
#[test]
fn a_full_pool_refuses_in_time_and_the_connection_goes_on() {
    let Some(uri) = uri_or_skip() else { return };
    let pooled = pooled(&uri, 1, 1, Lends::Transaction);
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(async {
            let (ours, busy) = (open(&pooled).await, open(&pooled).await);
            run(&busy, "BEGIN").await;
            // Without the refusal this waits until the pool has a session again.
            let change = ours.set_work_mem(Some("64MB"));
            let refusal = tokio::time::timeout(Duration::from_secs(20), change)
                .await
                .expect("an answer in bounded time")
                .expect_err("not known to be this client's own");
            assert!(refusal.headline.contains("may share"), "{refusal:?}");
            let said = text(&refusal);
            assert!(said.contains("try again"), "{said}");
            run(&busy, "COMMIT").await;

            assert_eq!(run(&ours, "SELECT 42::text").await.as_deref(), Some("42"));
            assert_eq!(run(&busy, CHANGED).await.as_deref(), Some(""));
        });
}

/// Finding out needs a second connection. A direct one must not need it: here the
/// server allows this role a single one.
#[test]
fn a_direct_connection_is_changed_without_a_second_connection() {
    let Some(uri) = uri_or_skip() else { return };
    let role = unique("single");
    let (_, address, name) = parts(&uri);
    let single = format!("postgres://{role}:{role}@{address}/{name}?sslmode=disable");
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(async {
            let admin = open(&uri).await;
            run(
                &admin,
                &format!("CREATE ROLE {role} LOGIN PASSWORD '{role}' CONNECTION LIMIT 1"),
            )
            .await;
            let ours = open(&single).await;
            assert!(
                session::connect(&target(&single), Duration::ZERO)
                    .await
                    .is_err(),
                "a second connection must be impossible for this test"
            );
            let path = ["pg_catalog".to_owned()];
            assert!(ours.set_search_path(&path).await.is_ok());
            assert_eq!(ours.set_work_mem(Some("64MB")).await.expect("set"), "64MB");
            assert!(ours.set_session_read_only(true).await.expect("set"));
            assert!(ours.set_session_role(None).await.is_ok());
            ours.listen_channel("qa_channel").await.expect("listen");
            ours.unlisten_channel("qa_channel").await.expect("unlisten");
            let changed = run(&ours, CHANGED).await.expect("a list");
            assert!(changed.contains("work_mem=65536"), "{changed}");
            drop(ours);
            let sessions =
                format!("SELECT count(*)::text FROM pg_stat_activity WHERE usename = '{role}'");
            let deadline = Instant::now() + Duration::from_secs(20);
            while run(&admin, &sessions).await.as_deref() != Some("0") {
                assert!(Instant::now() < deadline, "the session stays open");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            run(&admin, &format!("DROP ROLE {role}")).await;
        });
}

/// `migrate apply` is refused where its lock could stay behind, before it writes
/// anything, and works directly and through a pool in session mode.
#[test]
fn migrate_apply_changes_nothing_on_a_shared_session_and_works_on_its_own() {
    let Some(uri) = uri_or_skip() else { return };
    let (login, address, _) = parts(&uri);
    let database = unique("migrate");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let admin = runtime.block_on(async {
        let admin = open(&uri).await;
        run(&admin, &format!("CREATE DATABASE {database}")).await;
        admin
    });
    let direct = format!("{login}@{address}/{database}?sslmode=disable");
    let directory = tempfile::tempdir().expect("a directory");
    let files = directory.path().to_str().expect("a printable path");
    std::fs::write(
        directory.path().join("0001_first.sql"),
        "CREATE TABLE first (a int);\n",
    )
    .expect("a migration");
    let tables = "SELECT coalesce(string_agg(relname, ' ' ORDER BY relname), 'none') \
         FROM pg_class WHERE relkind = 'r' AND relnamespace = 'public'::regnamespace";
    let found = || runtime.block_on(async { run(&open(&direct).await, tables).await });

    // One and several PgBouncer processes.
    for processes in [1, 2] {
        let shared = pooled(&direct, processes, 2, Lends::Transaction);
        let refused = ignatius(&["migrate", "apply", &shared, "--dir", files]);
        let said = String::from_utf8_lossy(&refused.stderr);
        assert_eq!(refused.status.code(), Some(4), "{said}");
        assert!(refused.stdout.is_empty());
        assert!(said.contains("no migration was applied"), "{said}");
        assert!(said.contains("session mode"), "{said}");
        assert_eq!(found().as_deref(), Some("none"));
    }

    let own = pooled(&direct, 1, 4, Lends::Connection);
    let applied = ignatius(&["migrate", "apply", &own, "--dir", files]);
    let said = String::from_utf8_lossy(&applied.stderr);
    assert_eq!(applied.status.code(), Some(0), "{said}");
    assert_eq!(
        found().as_deref(),
        Some("first ignatius_schema_migrations"),
        "{said}"
    );

    std::fs::write(
        directory.path().join("0002_second.sql"),
        "CREATE TABLE second (a int);\n",
    )
    .expect("a migration");
    let applied = ignatius(&["migrate", "apply", &direct, "--dir", files]);
    let said = String::from_utf8_lossy(&applied.stderr);
    assert_eq!(applied.status.code(), Some(0), "{said}");
    assert_eq!(
        found().as_deref(),
        Some("first ignatius_schema_migrations second")
    );

    runtime.block_on(run(
        &admin,
        &format!("DROP DATABASE {database} WITH (FORCE)"),
    ));
}
