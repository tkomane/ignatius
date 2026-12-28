//! What the client changes while it runs stays on the server session until that
//! ends. Behind a proxy that pools by transaction the next client gets the same
//! server session, so nothing may be left on it there.
//!
//! Missing fixture access is an explicit skip.

#![allow(clippy::print_stderr)]

#[path = "support/pooler.rs"]
mod pooler;

use ignatius::config::Config;
use ignatius::connection::{
    ConnectionArgs, ConnectionTarget, EnvSnapshot, SessionPlannerGuc, SessionTimeoutKind, resolve,
};
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::session::StatementCancellation;
use ignatius::postgres::{Session, session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::tx::IsolationLevel;
use pooler::Lends;
use std::time::Duration;

/// Returns the fixture's address, or skips the test.
macro_rules! uri_or_skip {
    () => {
        match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                return;
            }
        }
    };
}

fn target(uri: &str) -> ConnectionTarget {
    resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("synthetic fixture target resolves")
}

/// The fixture behind a pooler of its own with at most `sessions` server sessions.
fn pooled(uri: &str, sessions: usize, lends: Lends) -> ConnectionTarget {
    let (scheme_and_user, server_and_name) = uri.split_once('@').expect("userinfo");
    let (server, name) = server_and_name.split_once('/').expect("a database");
    let name = name.split('?').next().expect("a database");
    let address = pooler::start(server, 1, sessions, lends);
    target(&format!(
        "{scheme_and_user}@{address}/{name}?sslmode=disable"
    ))
}

/// Without a limit nothing is set as the session opens, so nothing has been found
/// out about the proxy either.
async fn open(target: &ConnectionTarget, limit: Duration) -> Session {
    session::connect(target, limit)
        .await
        .expect("the fixture accepts a connection")
}

/// Runs `sql` and returns the first value of its last statement, if any.
async fn run(session: &Session, sql: &str) -> Option<String> {
    let execution = session.execute(sql, 10, JobId(9900)).await;
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{execution:?}"
    );
    let rows = &execution.statements.last()?.result_set.as_ref()?.rows;
    rows.first()?.first()?.raw().map(str::to_owned)
}

/// Everything on a server session that the next client would find there.
const LEFT_BEHIND: &str = "SELECT concat_ws(' ', pg_backend_pid(), current_user, \
     (SELECT string_agg(name || '=' || setting, ' ' ORDER BY name) FROM pg_settings \
      WHERE source = 'session'), \
     (SELECT string_agg('listens to ' || c, ' ') FROM pg_listening_channels() c), \
     (SELECT string_agg('advisory lock ' || objid, ' ') FROM pg_locks \
      WHERE locktype = 'advisory' AND pid = pg_backend_pid()))";

/// Every way in which the client changes its session, and a word its refusal has
/// to contain.
async fn change(
    session: &Session,
    number: usize,
) -> Option<(&'static str, Result<(), Diagnostic>)> {
    use SessionPlannerGuc as Guc;
    use SessionTimeoutKind as Limit;

    let second = Duration::from_secs(7);
    let role = Some("pg_read_all_data");
    let path = ["pg_catalog".to_owned()];
    let done = |result: Result<String, Diagnostic>| result.map(drop);
    Some(match number {
        0 => ("search_path", done(session.set_search_path(&path).await)),
        1 => (
            "statement_timeout",
            done(session.set_session_timeout(Limit::Statement, second).await),
        ),
        2 => (
            "statement_timeout",
            done(
                session
                    .set_session_timeout(Limit::Statement, Duration::ZERO)
                    .await,
            ),
        ),
        3 => (
            "lock_timeout",
            done(session.set_session_timeout(Limit::Lock, second).await),
        ),
        4 => (
            "idle_in_transaction_session_timeout",
            done(
                session
                    .set_session_timeout(Limit::IdleInTransaction, second)
                    .await,
            ),
        ),
        5 => (
            "read-only",
            session.set_session_read_only(true).await.map(drop),
        ),
        6 => (
            "read-only",
            session.set_session_read_only(false).await.map(drop),
        ),
        7 => (
            "isolation",
            done(
                session
                    .set_session_isolation(IsolationLevel::Serializable)
                    .await,
            ),
        ),
        8 => (
            "TimeZone",
            done(session.set_session_timezone(Some("Asia/Tokyo")).await),
        ),
        9 => ("TimeZone", done(session.set_session_timezone(None).await)),
        10 => (
            "application_name",
            done(session.set_application_name(Some("changed")).await),
        ),
        11 => (
            "application_name",
            done(session.set_application_name(None).await),
        ),
        12 => ("ROLE", done(session.set_session_role(role).await)),
        13 => ("ROLE", done(session.set_session_role(None).await)),
        14 => ("work_mem", done(session.set_work_mem(Some("64MB")).await)),
        15 => ("work_mem", done(session.set_work_mem(None).await)),
        16 => (
            "jit",
            done(session.set_planner_guc(Guc::Jit, Some("off")).await),
        ),
        17 => ("jit", done(session.set_planner_guc(Guc::Jit, None).await)),
        18 => (
            "enable_seqscan",
            done(
                session
                    .set_planner_guc(Guc::EnableSeqscan, Some("off"))
                    .await,
            ),
        ),
        19 => (
            "row_security",
            done(session.set_planner_guc(Guc::RowSecurity, Some("off")).await),
        ),
        20 => (
            "DateStyle",
            done(session.set_planner_guc(Guc::DateStyle, Some("DMY")).await),
        ),
        21 => ("channel", session.listen_channel("pooled_channel").await),
        22 => ("channel", session.unlisten_channel("pooled_channel").await),
        23 => (
            "migration",
            session
                .apply_migrations(Vec::new(), None, false, &StatementCancellation::new())
                .await
                .map(drop),
        ),
        24 => (
            "hypothetical index",
            session
                .test_hypothetical_index("SELECT 1", "CREATE INDEX ON pg_class (relname)")
                .await
                .map(drop),
        ),
        _ => return None,
    })
}

#[test]
fn nothing_that_the_client_changes_reaches_another_client_of_the_proxy() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        for limit in [Duration::ZERO, Duration::from_secs(30)] {
            // One server session, so the other client is sure to get the same.
            let target = pooled(&uri, 1, Lends::Transaction);
            let ours = open(&target, limit).await;
            let other = open(&target, Duration::ZERO).await;
            // Of the other client's own making, so a reset would be noticed too.
            for sql in [
                "SET statement_timeout = '50s'",
                "SET work_mem = '5MB'",
                "SET jit = on",
                "SET TimeZone = 'Asia/Seoul'",
                "SET application_name = 'other'",
                "SET default_transaction_read_only = on",
                "SET ROLE pg_monitor",
            ] {
                run(&other, sql).await;
            }
            let before = run(&other, LEFT_BEHIND).await.expect("a session");
            assert!(before.contains(" pg_monitor "), "{before}");
            let mut wrong = Vec::new();
            let mut number = 0;
            while let Some((name, result)) = change(&ours, number).await {
                match result {
                    Ok(()) => wrong.push(format!("{number} {name}: accepted")),
                    Err(refusal) => {
                        let said = &refusal.headline;
                        let because =
                            "because other clients share this connection's server session";
                        if !said.contains(name) || !said.contains(because) {
                            wrong.push(format!("{number} {name}: {said}"));
                        }
                    }
                }
                let after = run(&other, LEFT_BEHIND).await.expect("a session");
                if after != before {
                    wrong.push(format!("{number} {name} left behind: {after}"));
                }
                number += 1;
            }
            assert!(wrong.is_empty(), "{before}\n{}", wrong.join("\n"));
        }
    });
}

/// PgBouncer keeps a few settings for each client. Those can still be changed.
#[test]
fn a_setting_that_the_proxy_keeps_for_each_client_can_be_changed() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let lends = Lends::TransactionKeeping(&[
        "DateStyle",
        "TimeZone",
        "application_name",
        "default_transaction_read_only",
    ]);
    runtime.block_on(async {
        for sessions in [1, 2] {
            let target = pooled(&uri, sessions, lends);
            let ours = open(&target, Duration::from_secs(30)).await;
            let other = open(&target, Duration::ZERO).await;
            let kept = "SELECT concat_ws(' ', current_setting('DateStyle'), \
                 current_setting('TimeZone'), current_setting('application_name'), \
                 current_setting('default_transaction_read_only'))";
            let before = run(&other, kept).await.expect("the settings");
            assert!(before.ends_with(" off"), "{before}");

            for read_only in [true, false, true] {
                let effective = ours.set_session_read_only(read_only).await;
                assert_eq!(effective.expect("kept apart"), read_only);
            }
            // The others are set with a prepared statement. PgBouncer prepares one
            // again on the session it is run on, which the stand-in does not.
            if sessions > 1 {
                assert_eq!(run(&other, kept).await, Some(before));
                continue;
            }
            for zone in ["GMT", "UTC", "Asia/Tokyo"] {
                let set = ours.set_session_timezone(Some(zone)).await;
                assert_eq!(set.expect("kept apart"), zone);
            }
            let set = ours.set_application_name(Some("changed")).await;
            assert_eq!(set.expect("kept apart"), "changed");
            let set = ours.set_planner_guc(SessionPlannerGuc::DateStyle, Some("DMY"));
            assert_eq!(set.await.expect("kept apart"), "ISO, DMY");
            for _ in 0..3 {
                assert_eq!(run(&other, kept).await, Some(before.clone()));
                let here = run(&ours, kept).await;
                assert_eq!(here.as_deref(), Some("ISO, DMY Asia/Tokyo changed on"));
            }
            ours.set_session_timezone(None).await.expect("kept apart");
            ours.set_application_name(None).await.expect("kept apart");

            // What it does not keep is refused as before.
            let limit = Duration::from_secs(7);
            let refused = ours
                .set_session_timeout(SessionTimeoutKind::Lock, limit)
                .await
                .expect_err("reaches other clients");
            // The client takes a connection failure for a lost connection.
            assert_eq!(refused.kind, DiagnosticKind::Usage);
            assert!(ours.set_session_role(None).await.is_err());
            assert_eq!(run(&other, "SHOW lock_timeout").await.as_deref(), Some("0"));
        }
    });
}

/// A direct connection, and a pool that keeps a session for each client.
#[test]
fn a_session_of_ones_own_can_be_changed_and_keeps_the_change() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        for (kind, target) in [
            ("direct", target(&uri)),
            ("session mode", pooled(&uri, 4, Lends::Connection)),
        ] {
            for limit in [Duration::ZERO, Duration::from_secs(30)] {
                let ours = open(&target, limit).await;
                ours.listen_channel("own_channel").await.expect(kind);
                for number in 0..=20 {
                    let (name, result) = change(&ours, number).await.expect("a change");
                    // Not a superuser's session after 12, which is no matter here.
                    result.unwrap_or_else(|error| panic!("{kind} {name}: {}", error.headline));
                }
                let left = run(&ours, LEFT_BEHIND).await.expect("a session");
                for expected in [
                    "DateStyle=ISO, DMY",
                    "default_transaction_isolation=serializable",
                    "default_transaction_read_only=off",
                    "enable_seqscan=off",
                    "idle_in_transaction_session_timeout=7000",
                    "lock_timeout=7000",
                    "search_path=pg_catalog",
                    "statement_timeout=0",
                    "listens to own_channel",
                ] {
                    assert!(left.contains(expected), "{kind} {expected}: {left}");
                }
                ours.unlisten_channel("own_channel").await.expect(kind);
            }
        }
    });
}

/// Runs SQL as it is typed, and returns the client's warning about it.
async fn warning(session: &Session, sql: &str) -> Option<String> {
    let execution = session.execute(sql, 10, JobId(9901)).await;
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{sql}: {execution:?}"
    );
    execution.notice_report.left_behind
}

/// Typed SQL, and what the warning about it has to name.
const TYPED: &[(&str, &str)] = &[
    ("SET work_mem = '7MB'", "work_mem"),
    ("BEGIN; SET lock_timeout = '7s'; COMMIT", "lock_timeout"),
    ("SELECT set_config('jit', 'off', false)", "jit"),
    ("SET ROLE pg_monitor", "the role"),
    ("LISTEN typed_channel", "the subscription"),
    ("SELECT pg_advisory_lock(4711)", "an advisory lock"),
    ("RESET work_mem", "work_mem"),
];

#[test]
fn typed_sql_that_reaches_another_client_of_the_proxy_is_warned_about() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        let target = pooled(&uri, 1, Lends::Transaction);
        let ours = open(&target, Duration::ZERO).await;
        let other = open(&target, Duration::ZERO).await;
        for (sql, named) in TYPED {
            let before = run(&other, LEFT_BEHIND).await;
            let said = warning(&ours, sql).await.unwrap_or_default();
            assert!(said.starts_with(named), "{sql}: {said}");
            assert!(said.contains("can reach other clients"), "{sql}: {said}");
            // And it is true.
            assert_ne!(run(&other, LEFT_BEHIND).await, before, "{sql}");
        }
        // Said once, not with every statement after it.
        assert_eq!(warning(&ours, "SELECT 1").await, None);

        // It happened, whatever came after it.
        let failed = ours
            .execute("SET geqo = off; SELECT 1 / 0", 10, JobId(9902))
            .await;
        assert_eq!(failed.status, ExecutionStatus::Failed);
        let said = failed.notice_report.left_behind.unwrap_or_default();
        assert!(said.starts_with("geqo can reach"), "{said}");
    });
}

#[test]
fn typed_sql_that_reaches_nobody_is_not_warned_about() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        for target in [target(&uri), pooled(&uri, 4, Lends::Connection)] {
            let ours = open(&target, Duration::ZERO).await;
            for (sql, _) in TYPED {
                assert_eq!(warning(&ours, sql).await, None, "{sql}");
            }
        }

        let shared = pooled(&uri, 1, Lends::Transaction);
        let ours = open(&shared, Duration::ZERO).await;
        let before = run(&ours, LEFT_BEHIND).await;
        for sql in [
            "BEGIN; SET LOCAL work_mem = '7MB'; COMMIT",
            "BEGIN; SET work_mem = '7MB'; ROLLBACK",
            "BEGIN; SET work_mem = '7MB'; RESET work_mem; COMMIT",
            "BEGIN; CREATE TEMP TABLE t (a int) ON COMMIT DROP; COMMIT",
            "SELECT pg_advisory_xact_lock(4711)",
        ] {
            assert_eq!(warning(&ours, sql).await, None, "{sql}");
        }
        assert_eq!(run(&ours, LEFT_BEHIND).await, before);

        let keeping = pooled(&uri, 1, Lends::TransactionKeeping(&["TimeZone"]));
        let ours = open(&keeping, Duration::ZERO).await;
        assert_eq!(warning(&ours, "SET TimeZone = 'Asia/Tokyo'").await, None);
        let said = warning(&ours, "SET TimeZone = 'GMT'; SET work_mem = '7MB'").await;
        let said = said.unwrap_or_default();
        assert!(said.starts_with("work_mem can reach"), "{said}");
    });
}

/// The end of the transaction decides, also when it is sent on its own.
#[test]
fn an_open_transaction_is_warned_about_when_it_commits() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        let target = pooled(&uri, 2, Lends::Transaction);
        let ours = open(&target, Duration::ZERO).await;
        for (end, warns) in [("ROLLBACK", false), ("COMMIT", true)] {
            assert_eq!(warning(&ours, "BEGIN").await, None);
            assert_eq!(warning(&ours, "SET work_mem = '7MB'").await, None);
            assert_eq!(warning(&ours, end).await.is_some(), warns, "{end}");
        }
    });
}

/// The only server session is busy again before the proxy could be asked.
#[test]
fn a_warning_that_could_not_be_checked_says_so() {
    let uri = uri_or_skip!();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        let target = pooled(&uri, 1, Lends::Transaction);
        let ours = open(&target, Duration::ZERO).await;
        let busy = open(&target, Duration::ZERO).await;
        let hold = async {
            // Waits for the SET, then keeps the session for longer than the check.
            tokio::time::sleep(Duration::from_millis(300)).await;
            run(&busy, "SELECT pg_sleep(7)").await;
        };
        let set = warning(&ours, "SET work_mem = '7MB'; SELECT pg_sleep(1)");
        let (said, ()) = tokio::join!(set, hold);
        let said = said.unwrap_or_default();
        assert!(said.starts_with("work_mem may reach"), "{said}");
    });
}
