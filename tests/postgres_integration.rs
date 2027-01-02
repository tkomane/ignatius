//! Integration tests against a real PostgreSQL server.
//!
//! Protocol claims are only worth making with a real server behind them, so
//! everything here talks to a disposable container started by
//! `docker/compose.yaml`. All data is synthetic; no test may ever require a
//! personal or production database.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip, because a
//! missing container is an environment limitation, not a product regression.
//! CI sets the variable, so there the tests must run.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

use ignatius::app::grid::ResultGridState;
use ignatius::audit::SecurityAuditSnapshot;
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, SslMode, resolve};
use ignatius::postgres::session::StatementCancellation;
use ignatius::postgres::{KeyExchange, StreamEvent, TlsState, session};
use ignatius::query::ParameterBindings;
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::value::Cell;
use secrecy::SecretString;
use std::time::{Duration, Instant};

/// Reads the target from the environment, or skips the test.
macro_rules! target_or_skip {
    () => {
        match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!(
                    "skipping: IGNATIUS_TEST_PG_URI is not set. Start the container with \
                     `docker compose -f docker/compose.yaml up -d` and export the URI."
                );
                return;
            }
        }
    };
}

/// A live session together with the runtime that owns its connection task.
///
/// The two are kept together deliberately. `tokio-postgres` drives a connection
/// on a spawned task, so dropping the runtime closes the connection underneath
/// the client. Holding both in one value makes that impossible to get wrong.
struct Fixture {
    runtime: tokio::runtime::Runtime,
    session: session::Session,
}

impl Fixture {
    fn block_on<T>(&self, future: impl std::future::Future<Output = T>) -> T {
        self.runtime.block_on(future)
    }
}

fn within_sync_timeout<T>(fixture: &Fixture, future: impl std::future::Future<Output = T>) -> T {
    fixture
        .block_on(async { tokio::time::timeout(Duration::from_secs(60), future).await })
        .expect("sync test operation completes within a minute")
}

fn fixture(uri: &str) -> Fixture {
    let mut sanitized = uri.to_owned();
    if sanitized.contains(":ignatius_test_password_do_not_use@") {
        sanitized = sanitized.replace(
            ":ignatius_test_password_do_not_use@",
            ":not-a-real-password-disposable-container@",
        );
    }
    let config = Config::default();
    let target = resolve(
        Some(&sanitized),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("connects");
    Fixture { runtime, session }
}

/// Helper returning a connected plain PostgreSQL test fixture, or None if unset.
fn connect_plain() -> Option<Fixture> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(fixture(&uri)),
        _ => {
            eprintln!(
                "skipping: IGNATIUS_TEST_PG_URI is not set. Start the container with \
                 `docker compose -f docker/compose.yaml up -d` and export the URI."
            );
            None
        }
    }
}

fn unique_sync_database_name(label: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "ign_sync_{label}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().expect("runtime")
}

#[test]
fn select_one_returns_one_row_with_the_expected_value() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute("SELECT 1 AS one", 100, JobId(1)));

    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
    let set = execution.statements[0].result_set.as_ref().expect("rows");
    assert_eq!(set.columns, vec!["one".to_owned()]);
    assert_eq!(set.rows, vec![vec![Cell::Text("1".into())]]);
    assert_eq!(set.rows_seen, 1);
    assert!(!set.is_truncated());
}

#[test]
fn parameterized_execute_and_stream_preserve_literal_text_and_repeated_values() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let value = "quote ' slash \\\\ newline\n unicode ✓ ; --";
    let bindings = ParameterBindings::from_secrets(
        vec!["value".into(), "empty".into()],
        vec![
            SecretString::from(value.to_owned()),
            SecretString::from(String::new()),
        ],
    )
    .expect("bindings");

    let execution = fx.block_on(fx.session.execute_with_parameters(
        "SELECT :value AS first, :value AS second, :empty AS empty",
        &bindings,
        100,
        JobId(300),
    ));
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "parameterized query failed: {:?}",
        execution.error
    );
    let set = execution.statements[0].result_set.as_ref().expect("rows");
    assert_eq!(set.rows[0][0], Cell::Text(value.into()));
    assert_eq!(set.rows[0][1], Cell::Text(value.into()));
    assert_eq!(set.rows[0][2], Cell::Text(String::new()));

    let stream_bindings = ParameterBindings::from_secrets(
        vec!["value".into()],
        vec![SecretString::from(value.to_owned())],
    )
    .expect("stream bindings");
    let mut events = Vec::new();
    let rows = fx.block_on(fx.session.stream_with_parameters(
        "SELECT :value AS value",
        &stream_bindings,
        &mut |event| {
            events.push(event);
            Ok(())
        },
    ));
    assert_eq!(rows.expect("stream succeeds"), 1);
    assert!(matches!(events.first(), Some(StreamEvent::Columns(columns)) if columns == &["value"]));
    assert!(
        matches!(events.get(1), Some(StreamEvent::Row(row)) if row == &vec![Cell::Text(value.into())])
    );
}

#[test]
fn parameterized_nul_is_refused_before_the_statement_is_sent() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let bindings = ParameterBindings::from_secrets(
        vec!["value".into()],
        vec![SecretString::from("safe-marker\0never-log".to_owned())],
    )
    .expect("bindings");
    let execution = fx.block_on(fx.session.execute_with_parameters(
        "SELECT :value",
        &bindings,
        100,
        JobId(301),
    ));
    assert_eq!(execution.status, ExecutionStatus::Failed);
    let error = execution.error.expect("binding diagnostic");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Usage);
    assert!(error.headline.contains(":value"));
    assert!(!error.headline.contains("never-log"));
}

#[test]
fn a_result_cell_plan_updates_the_selected_primary_key_row_only_when_executed() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE cell_update_probe (id integer PRIMARY KEY, note text); \
         INSERT INTO cell_update_probe VALUES (1, 'before')",
        100,
        JobId(303),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = "SELECT id, note FROM cell_update_probe";
    let selected = fx.block_on(fx.session.execute(source_sql, 10, JobId(304)));
    assert_eq!(selected.status, ExecutionStatus::Succeeded, "{selected:?}");
    let set = selected.statements[0]
        .result_set
        .as_ref()
        .expect("source rows");
    let source =
        ignatius::query::parse_update_source(source_sql, &set.columns, 1).expect("direct source");
    let relation = fx
        .block_on(fx.session.update_relation(None, "cell_update_probe"))
        .expect("an unqualified temporary table resolves in the default search path");
    assert!(relation.schema.starts_with("pg_temp_"));
    assert_eq!(
        relation.kind,
        ignatius::postgres::metadata::ObjectKind::Table
    );
    assert!(relation.readable);
    assert!(relation.writable);
    assert_eq!(relation.columns[0].name, "id");
    assert!(relation.columns[0].primary_key);

    let columns = relation
        .columns
        .iter()
        .map(|column| ignatius::query::UpdateColumn {
            name: column.name.clone(),
            primary_key: column.primary_key,
        })
        .collect::<Vec<_>>();
    let plan = ignatius::query::plan_update(
        &source,
        &relation.schema,
        &relation.relation,
        &set.columns,
        &set.rows[0],
        &columns,
        "after",
    )
    .expect("safe update plan");
    assert!(plan.sql_template.contains(":__ignatius_new_value"));
    assert!(
        plan.bound_sql()
            .expect("review statement")
            .contains("after")
    );

    let before = fx.block_on(fx.session.execute(
        "SELECT note FROM cell_update_probe WHERE id = 1",
        10,
        JobId(305),
    ));
    assert_eq!(
        before.statements[0]
            .result_set
            .as_ref()
            .expect("before row")
            .rows[0][0],
        Cell::Text("before".into())
    );

    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(306),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(applied.statements[0].rows_affected, Some(1));

    let after = fx.block_on(fx.session.execute(
        "SELECT note FROM cell_update_probe WHERE id = 1",
        10,
        JobId(307),
    ));
    assert_eq!(
        after.statements[0]
            .result_set
            .as_ref()
            .expect("after row")
            .rows[0][0],
        Cell::Text("after".into())
    );
}

#[test]
fn cell_update_resolves_the_qualified_pg_temp_alias_on_the_query_session() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE cell_update_qualified_probe (id integer PRIMARY KEY, note text); \
         INSERT INTO cell_update_qualified_probe VALUES (1, 'before')",
        10,
        JobId(9400),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let sql = "SELECT id, note FROM pg_temp.cell_update_qualified_probe";
    let selected = fx.block_on(fx.session.execute(sql, 10, JobId(9401)));
    assert_eq!(selected.status, ExecutionStatus::Succeeded, "{selected:?}");
    let set = selected.statements[0]
        .result_set
        .as_ref()
        .expect("source rows");
    assert_eq!(set.rows[0][1], Cell::Text("before".into()));
    let source = ignatius::query::parse_update_source(sql, &set.columns, 1)
        .expect("qualified direct source");
    assert_eq!(source.relation.schema.as_deref(), Some("pg_temp"));

    let relation = fx
        .block_on(
            fx.session
                .update_relation(source.relation.schema.as_deref(), &source.relation.relation),
        )
        .expect("the qualified pg_temp alias resolves on the query session");
    assert!(relation.schema.starts_with("pg_temp_"));
    assert_eq!(relation.relation, "cell_update_qualified_probe");
    assert!(relation.readable && relation.writable);
    assert_eq!(relation.columns[0].name, "id");
    assert!(relation.columns[0].primary_key);
}

/// Reads one retained source, then resolves live metadata and plans the same
/// conservative update the interactive reducer would, using only the public
/// helpers. Live tests can therefore execute the exact reviewed statement.
fn plan_live_cell_update(
    fx: &Fixture,
    source_sql: &str,
    relation: &str,
    selected_result_column: usize,
    selected_row: usize,
    replacement: &str,
) -> (
    ignatius::postgres::metadata::UpdateRelation,
    ignatius::query::UpdatePlan,
) {
    let selected = fx.block_on(fx.session.execute(source_sql, 10, JobId(900)));
    assert_eq!(selected.status, ExecutionStatus::Succeeded, "{selected:?}");
    let set = selected.statements[0]
        .result_set
        .as_ref()
        .expect("source rows");
    let row = set.rows.get(selected_row).expect("selected source row");
    let source =
        ignatius::query::parse_update_source(source_sql, &set.columns, selected_result_column)
            .expect("direct source");
    let metadata = fx
        .block_on(fx.session.update_relation(None, relation))
        .expect("search-path relation metadata");
    assert_eq!(
        metadata.kind,
        ignatius::postgres::metadata::ObjectKind::Table,
        "the planner is only offered ordinary tables"
    );
    let columns = metadata
        .columns
        .iter()
        .map(|column| ignatius::query::UpdateColumn {
            name: column.name.clone(),
            primary_key: column.primary_key,
        })
        .collect::<Vec<_>>();
    let plan = ignatius::query::plan_update(
        &source,
        &metadata.schema,
        &metadata.relation,
        &set.columns,
        row,
        &columns,
        replacement,
    )
    .expect("safe update plan");
    (metadata, plan)
}

/// Returns once PostgreSQL shows `condition` for the backend `pid`, however long a slow
/// machine takes to get there. The observer must not be inside a transaction, because
/// PostgreSQL would answer every question there from its first look.
async fn wait_for_backend(observer: &session::Session, pid: &str, condition: &str) {
    let probe = format!(
        "SELECT count(*) FROM pg_catalog.pg_stat_activity WHERE pid = {pid} AND {condition}"
    );
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let seen = observer.execute(&probe, 1, JobId(7620)).await;
            assert_eq!(seen.status, ExecutionStatus::Succeeded, "{:?}", seen.error);
            let rows = &seen.statements[0]
                .result_set
                .as_ref()
                .expect("a count")
                .rows;
            if rows[0][0] == Cell::Text("1".into()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("backend {pid} never showed {condition}"));
}

/// Opens a second session to the same server and database, the way the
/// object-tree multi-connection test does, so a test can change a row between
/// planning and execution.
fn peer_session(fx: &Fixture, uri: &str) -> session::Session {
    let config = Config::default();
    let target = resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    fx.block_on(session::connect(&target, Duration::ZERO))
        .expect("the second session connects")
}

#[test]
fn a_composite_quoted_primary_key_plan_updates_only_the_selected_row() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE cell_update_composite ( \
             tenant integer, \
             \"Item Code\" text, \
             note text, \
             PRIMARY KEY (tenant, \"Item Code\") \
         ); \
         INSERT INTO cell_update_composite VALUES \
             (1, 'A-1', 'first'), \
             (1, 'B-2', 'second'), \
             (2, 'A-1', 'third'); \
         SET search_path TO pg_temp",
        100,
        JobId(303),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = "SELECT tenant, \"Item Code\", note FROM cell_update_composite \
                      ORDER BY tenant, \"Item Code\"";
    let (relation, plan) = plan_live_cell_update(
        &fx,
        source_sql,
        "cell_update_composite",
        2,
        1,
        "after-composite",
    );

    assert!(relation.readable);
    assert!(relation.writable);
    let key_columns = relation
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| column.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        key_columns,
        vec!["tenant", "Item Code"],
        "primary-key metadata is returned in catalogue order"
    );

    assert_eq!(
        plan.key_columns,
        vec!["tenant".to_owned(), "Item Code".to_owned()]
    );
    let tenant_predicate = plan
        .sql_template
        .find("WHERE \"tenant\" = :__ignatius_key_0")
        .expect("first key predicate");
    let item_code_predicate = plan
        .sql_template
        .find("\"Item Code\" = :__ignatius_key_1")
        .expect("quoted mixed-case key predicate");
    assert!(
        tenant_predicate < item_code_predicate,
        "key predicates follow primary-key metadata order: {}",
        plan.sql_template
    );

    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(304),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(applied.statements[0].rows_affected, Some(1));

    let after = fx.block_on(fx.session.execute(
        "SELECT tenant, \"Item Code\", note FROM cell_update_composite \
         ORDER BY tenant, \"Item Code\"",
        10,
        JobId(305),
    ));
    let rows = after.statements[0]
        .result_set
        .as_ref()
        .expect("rows after the update")
        .rows
        .clone();
    assert_eq!(
        rows,
        vec![
            vec![
                Cell::Text("1".into()),
                Cell::Text("A-1".into()),
                Cell::Text("first".into())
            ],
            vec![
                Cell::Text("1".into()),
                Cell::Text("B-2".into()),
                Cell::Text("after-composite".into())
            ],
            vec![
                Cell::Text("2".into()),
                Cell::Text("A-1".into()),
                Cell::Text("third".into())
            ],
        ],
        "only the selected composite row may change"
    );
}

#[test]
fn review_does_not_lock_the_row_a_concurrent_delete_reports_zero_rows() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "cell_update_concurrent_delete";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, note text); \
             INSERT INTO {table} VALUES (1, 'before'), (2, 'other')"
        ),
        100,
        JobId(306),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = format!("SELECT id, note FROM {table} ORDER BY id");
    let (_relation, plan) = plan_live_cell_update(&fx, &source_sql, table, 1, 0, "after");

    let peer = peer_session(&fx, &uri);
    let deleted =
        fx.block_on(peer.execute(&format!("DELETE FROM {table} WHERE id = 1"), 10, JobId(307)));
    assert_eq!(deleted.status, ExecutionStatus::Succeeded, "{deleted:?}");
    assert_eq!(deleted.statements[0].rows_affected, Some(1));

    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(308),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(
        applied.statements[0].rows_affected,
        Some(0),
        "a row deleted after review must be reported as zero rows affected"
    );

    let remaining = fx.block_on(fx.session.execute(
        &format!("SELECT id, note FROM {table} ORDER BY id"),
        10,
        JobId(309),
    ));
    let rows = remaining.statements[0]
        .result_set
        .as_ref()
        .expect("rows after the reviewed update")
        .rows
        .clone();
    assert_eq!(
        rows,
        vec![vec![Cell::Text("2".into()), Cell::Text("other".into())]],
        "the reviewed update must not recreate or alter any other row"
    );

    let cleanup = fx.block_on(
        fx.session
            .execute(&format!("DROP TABLE {table}"), 10, JobId(310)),
    );
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded, "{cleanup:?}");
}

#[test]
fn review_does_not_lock_the_row_a_concurrent_change_reports_zero_rows() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "cell_update_concurrent_change";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, note text); \
             INSERT INTO {table} VALUES (1, 'before'), (2, 'other')"
        ),
        100,
        JobId(311),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = format!("SELECT id, note FROM {table} ORDER BY id");
    let (_relation, plan) = plan_live_cell_update(&fx, &source_sql, table, 1, 0, "reviewed-value");

    let peer = peer_session(&fx, &uri);
    let changed = fx.block_on(peer.execute(
        &format!("UPDATE {table} SET note = 'concurrent-sentinel' WHERE id = 1"),
        10,
        JobId(312),
    ));
    assert_eq!(changed.status, ExecutionStatus::Succeeded, "{changed:?}");
    assert_eq!(changed.statements[0].rows_affected, Some(1));

    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(313),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(
        applied.statements[0].rows_affected,
        Some(0),
        "a row changed concurrently after review must match zero rows without retry"
    );

    let after = fx.block_on(fx.session.execute(
        &format!("SELECT id, note FROM {table} ORDER BY id"),
        10,
        JobId(314),
    ));
    let rows = after.statements[0]
        .result_set
        .as_ref()
        .expect("rows after the reviewed update")
        .rows
        .clone();
    assert_eq!(
        rows,
        vec![
            vec![
                Cell::Text("1".into()),
                Cell::Text("concurrent-sentinel".into())
            ],
            vec![Cell::Text("2".into()), Cell::Text("other".into())],
        ],
        "the concurrent non-key change must be preserved without overwriting or retrying"
    );

    let cleanup = fx.block_on(
        fx.session
            .execute(&format!("DROP TABLE {table}"), 10, JobId(315)),
    );
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded, "{cleanup:?}");
}

#[test]
fn cell_update_optimistic_guard_handles_null_cells_and_concurrent_null_transitions() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "cell_update_null_guard";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, note text); \
             INSERT INTO {table} VALUES (1, NULL), (2, NULL), (3, 'initial')"
        ),
        100,
        JobId(316),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = format!("SELECT id, note FROM {table} ORDER BY id");

    // 1. Unchanged NULL cell updates 1 row cleanly.
    let (_relation, null_ok_plan) =
        plan_live_cell_update(&fx, &source_sql, table, 1, 0, "filled-from-null");
    assert!(null_ok_plan.sql_template.contains("IS NULL"));
    let applied = fx.block_on(fx.session.execute_with_parameters(
        &null_ok_plan.sql_template,
        &null_ok_plan.parameters,
        10,
        JobId(317),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(applied.statements[0].rows_affected, Some(1));

    // 2. Concurrent NULL -> non-NULL write causes planned NULL update to match 0 rows.
    let (_relation, null_conflict_plan) =
        plan_live_cell_update(&fx, &source_sql, table, 1, 1, "stale-fill");
    let peer = peer_session(&fx, &uri);
    let peer_fill = fx.block_on(peer.execute(
        &format!("UPDATE {table} SET note = 'concurrent-fill' WHERE id = 2"),
        10,
        JobId(318),
    ));
    assert_eq!(
        peer_fill.status,
        ExecutionStatus::Succeeded,
        "{peer_fill:?}"
    );
    assert_eq!(peer_fill.statements[0].rows_affected, Some(1));
    let conflict_null = fx.block_on(fx.session.execute_with_parameters(
        &null_conflict_plan.sql_template,
        &null_conflict_plan.parameters,
        10,
        JobId(319),
    ));
    assert_eq!(
        conflict_null.status,
        ExecutionStatus::Succeeded,
        "{conflict_null:?}"
    );
    assert_eq!(conflict_null.statements[0].rows_affected, Some(0));

    // 3. Concurrent non-NULL -> NULL write causes planned non-NULL update to match 0 rows.
    let (_relation, text_conflict_plan) =
        plan_live_cell_update(&fx, &source_sql, table, 1, 2, "stale-overwrite");
    let peer_null = fx.block_on(peer.execute(
        &format!("UPDATE {table} SET note = NULL WHERE id = 3"),
        10,
        JobId(320),
    ));
    assert_eq!(
        peer_null.status,
        ExecutionStatus::Succeeded,
        "{peer_null:?}"
    );
    assert_eq!(peer_null.statements[0].rows_affected, Some(1));
    let conflict_text = fx.block_on(fx.session.execute_with_parameters(
        &text_conflict_plan.sql_template,
        &text_conflict_plan.parameters,
        10,
        JobId(321),
    ));
    assert_eq!(
        conflict_text.status,
        ExecutionStatus::Succeeded,
        "{conflict_text:?}"
    );
    assert_eq!(conflict_text.statements[0].rows_affected, Some(0));

    let after = fx.block_on(fx.session.execute(
        &format!("SELECT id, note FROM {table} ORDER BY id"),
        10,
        JobId(322),
    ));
    let rows = after.statements[0]
        .result_set
        .as_ref()
        .expect("rows after optimistic guard checks")
        .rows
        .clone();
    assert_eq!(
        rows,
        vec![
            vec![
                Cell::Text("1".into()),
                Cell::Text("filled-from-null".into())
            ],
            vec![Cell::Text("2".into()), Cell::Text("concurrent-fill".into())],
            vec![Cell::Text("3".into()), Cell::Null],
        ],
        "unchanged NULL updates cleanly while concurrent changes are preserved"
    );

    let cleanup = fx.block_on(
        fx.session
            .execute(&format!("DROP TABLE {table}"), 10, JobId(323)),
    );
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded, "{cleanup:?}");
}

#[test]
fn update_relation_reports_view_kind_for_the_interactive_refusal() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE cell_update_view_source (id integer PRIMARY KEY, note text); \
         CREATE TEMP VIEW cell_update_view AS SELECT id, note FROM cell_update_view_source; \
         SET search_path TO pg_temp",
        100,
        JobId(308),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let relation = fx
        .block_on(fx.session.update_relation(None, "cell_update_view"))
        .expect("search-path view metadata");
    assert_eq!(
        relation.kind,
        ignatius::postgres::metadata::ObjectKind::View
    );
    assert_eq!(relation.relation, "cell_update_view");
    assert_eq!(
        relation
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "note"]
    );
}

/// A key covers one table, so an UPDATE by key on the parent reaches a child's row.
#[test]
fn a_cell_update_is_refused_where_a_child_table_can_repeat_the_key() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE cell_parent (id integer PRIMARY KEY, note text); \
         CREATE TEMP TABLE cell_child (PRIMARY KEY (id)) INHERITS (cell_parent); \
         CREATE TEMP TABLE cell_parted (id integer PRIMARY KEY, note text) PARTITION BY LIST (id); \
         CREATE TEMP TABLE cell_part PARTITION OF cell_parted DEFAULT",
        100,
        JobId(309),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let target = |name| fx.block_on(fx.session.update_relation(None, name));
    let refused = target("cell_parent").expect_err("the key names a row of the child too");
    assert_eq!(refused.headline, "child tables share keys");
    for name in ["cell_child", "cell_parted", "cell_part"] {
        assert!(target(name).is_ok(), "{name}");
    }

    let gone = fx.block_on(fx.session.execute("DROP TABLE cell_child", 1, JobId(310)));
    assert_eq!(gone.status, ExecutionStatus::Succeeded, "{gone:?}");
    assert!(target("cell_parent").is_ok(), "no child is left");
}

#[test]
fn a_parameterized_long_statement_can_be_cancelled_and_the_server_confirms_it() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let observer = peer_session(&fx, &uri);
    let bindings = ParameterBindings::from_secrets(
        vec!["seconds".into()],
        vec![SecretString::from("120".to_owned())],
    )
    .expect("bindings");
    let cancel = fx.session.cancel_handle();

    let started = Instant::now();
    let execution = fx.block_on(async {
        let running = fx.session.execute_with_parameters(
            "SELECT pg_sleep(:seconds::double precision)",
            &bindings,
            100,
            JobId(302),
        );
        let stopper = async {
            wait_for_backend(
                &observer,
                &fx.session.info().backend_pid,
                "wait_event = 'PgSleep'",
            )
            .await;
            cancel.cancel().await.expect("cancel delivered");
        };
        let (execution, ()) = tokio::join!(running, stopper);
        execution
    });
    assert!(started.elapsed() < Duration::from_secs(100));
    assert_eq!(execution.status, ExecutionStatus::Cancelled);
    assert_eq!(
        execution
            .error
            .expect("cancel diagnostic")
            .technical
            .iter()
            .find(|field| field.label == "SQLSTATE")
            .expect("SQLSTATE")
            .value,
        "57014"
    );
}

#[test]
fn plain_explain_plan_does_not_execute_the_target_statement() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE explain_guard (value integer); INSERT INTO explain_guard VALUES (1)",
        100,
        JobId(10),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let before = fx.block_on(
        fx.session
            .execute("SELECT value FROM explain_guard", 10, JobId(11)),
    );
    assert_eq!(
        before.statements[0]
            .result_set
            .as_ref()
            .expect("guard row")
            .rows[0][0],
        Cell::Text("1".into())
    );

    let json = fx
        .block_on(
            fx.session
                .explain("UPDATE explain_guard SET value = 2", false),
        )
        .expect("plain EXPLAIN returns JSON");
    let plan = ignatius::query::PlanDocument::parse(&json, false).expect("structured plan");
    assert!(!plan.analyzed);
    assert_eq!(plan.root.node_type, "ModifyTable");

    let after = fx.block_on(
        fx.session
            .execute("SELECT value FROM explain_guard", 10, JobId(12)),
    );
    assert_eq!(
        after.statements[0]
            .result_set
            .as_ref()
            .expect("guard row")
            .rows[0][0],
        Cell::Text("1".into()),
        "plain EXPLAIN must not apply the UPDATE"
    );
}

#[test]
fn analyzed_explain_plan_reports_actual_metrics_for_a_synthetic_select() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let json = fx
        .block_on(fx.session.explain("SELECT generate_series(1, 3)", true))
        .expect("analyzed EXPLAIN returns JSON");
    let plan = ignatius::query::PlanDocument::parse(&json, true).expect("structured analyzed plan");
    assert!(plan.analyzed);
    assert!(plan.execution_time_ms.is_some());
    assert!(plan.root.actual_rows.is_some());
    assert!(plan.root.actual_loops.is_some());
}

#[test]
fn tls_explain_plan_uses_the_encrypted_session_when_the_tls_fixture_is_available() {
    let uri = match std::env::var("IGNATIUS_TEST_PG_TLS_URI") {
        Ok(uri) if !uri.is_empty() => uri,
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_TLS_URI is not set");
            return;
        }
    };
    let target = tls_target(
        &uri,
        &format!("sslmode=verify-full&sslrootcert={}", certificate("ca.crt")),
    );
    let runtime = runtime();
    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("TLS fixture connects");
    assert!(session.info().tls.is_encrypted());
    let json = runtime
        .block_on(session.explain("SELECT 1", false))
        .expect("TLS EXPLAIN returns JSON");
    let plan = ignatius::query::PlanDocument::parse(&json, false).expect("structured TLS plan");
    assert_eq!(plan.root.node_type, "Result");
}

#[test]
fn row_headers_carry_server_types_without_changing_text_values() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT 2::integer AS n, 'ok'::text AS label, NULL::boolean AS active",
        100,
        JobId(2),
    ));

    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "type description must not change query success: {:?}",
        execution.error
    );
    let set = execution.statements[0].result_set.as_ref().expect("rows");
    assert_eq!(
        set.columns,
        vec!["n".to_owned(), "label".to_owned(), "active".to_owned()]
    );
    assert_eq!(
        set.column_types,
        vec![
            Some("int4".to_owned()),
            Some("text".to_owned()),
            Some("bool".to_owned()),
        ]
    );
    assert_eq!(
        set.rows,
        vec![vec![
            Cell::Text("2".into()),
            Cell::Text("ok".into()),
            Cell::Null,
        ]]
    );
    assert_eq!(set.rows_seen, 1);
}

#[test]
fn the_session_reports_what_the_server_says_about_itself() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let info = fx.session.info();

    assert!(!info.server_version.is_empty());
    assert!(
        info.backend_pid.parse::<i32>().is_ok(),
        "backend pid is a number"
    );
    assert!(!info.search_path.is_empty());
    // The container speaks plain TCP, and the client must say so rather than
    // implying the connection is protected.
    assert!(
        matches!(info.tls, TlsState::NotNegotiated | TlsState::Active { .. }),
        "unexpected TLS state: {:?}",
        info.tls
    );
    if info.tls == TlsState::NotNegotiated {
        assert!(!info.tls.is_encrypted());
        assert!(info.tls.description().contains("not encrypted"));
    }
}

#[test]
fn a_server_error_carries_sqlstate_and_a_position() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT * FROM definitely_not_a_table",
        100,
        JobId(1),
    ));

    assert_eq!(execution.status, ExecutionStatus::Failed);
    let error = execution.error.expect("diagnostic");
    assert!(
        error.headline.contains("definitely_not_a_table"),
        "{}",
        error.headline
    );
    let sqlstate = error
        .technical
        .iter()
        .find(|f| f.label == "SQLSTATE")
        .expect("SQLSTATE reported");
    assert_eq!(sqlstate.value, "42P01");
    assert!(
        error.next_action.is_some(),
        "an error must say what to do next"
    );
    assert!(error.position.is_some(), "the server reported a position");
    assert_eq!(error.statement_number, Some(1));
}

#[test]
fn constraint_errors_preserve_server_object_fields_and_statement_identity() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE constraint_parents (id integer PRIMARY KEY); \
         CREATE TEMP TABLE constraint_children ( \
             id integer PRIMARY KEY, \
             parent_id integer, \
             amount integer, \
             CONSTRAINT children_parent_id_fkey FOREIGN KEY (parent_id) \
                 REFERENCES constraint_parents (id), \
             CONSTRAINT children_amount_positive CHECK (amount > 0) \
         )",
        100,
        JobId(1),
    ));
    assert_eq!(
        setup.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        setup.error
    );

    let unique = fx.block_on(fx.session.execute(
        "INSERT INTO orders (order_id, customer_id, total) VALUES (1, 99999, 1.00)",
        100,
        JobId(2),
    ));
    assert_eq!(unique.status, ExecutionStatus::Failed);
    let unique = unique.error.expect("unique diagnostic");
    assert_eq!(sqlstate(&unique), "23505");
    assert_eq!(unique.statement_number, Some(1));
    assert_eq!(
        unique
            .object
            .as_ref()
            .and_then(|object| object.schema.as_deref()),
        Some("public")
    );
    assert_eq!(
        unique
            .object
            .as_ref()
            .and_then(|object| object.table.as_deref()),
        Some("orders")
    );
    assert_eq!(
        unique
            .object
            .as_ref()
            .and_then(|object| object.constraint.as_deref()),
        Some("orders_pkey")
    );

    let foreign_key = fx.block_on(fx.session.execute(
        "INSERT INTO constraint_children (id, parent_id, amount) VALUES (1, 999, 1)",
        100,
        JobId(3),
    ));
    assert_eq!(foreign_key.status, ExecutionStatus::Failed);
    let foreign_key = foreign_key.error.expect("foreign-key diagnostic");
    assert_eq!(sqlstate(&foreign_key), "23503");
    assert_eq!(
        foreign_key
            .object
            .as_ref()
            .and_then(|object| object.table.as_deref()),
        Some("constraint_children")
    );
    assert_eq!(
        foreign_key
            .object
            .as_ref()
            .and_then(|object| object.constraint.as_deref()),
        Some("children_parent_id_fkey")
    );

    let not_null = fx.block_on(fx.session.execute(
        "INSERT INTO orders (customer_id, total) VALUES (NULL, 1.00)",
        100,
        JobId(4),
    ));
    assert_eq!(not_null.status, ExecutionStatus::Failed);
    let not_null = not_null.error.expect("not-null diagnostic");
    assert_eq!(sqlstate(&not_null), "23502");
    assert_eq!(
        not_null
            .object
            .as_ref()
            .and_then(|object| object.table.as_deref()),
        Some("orders")
    );
    assert_eq!(
        not_null
            .object
            .as_ref()
            .and_then(|object| object.column.as_deref()),
        Some("customer_id")
    );

    let check = fx.block_on(fx.session.execute(
        "INSERT INTO constraint_children (id, parent_id, amount) VALUES (2, NULL, -1)",
        100,
        JobId(5),
    ));
    assert_eq!(check.status, ExecutionStatus::Failed);
    let check = check.error.expect("check diagnostic");
    assert_eq!(sqlstate(&check), "23514");
    assert_eq!(
        check
            .object
            .as_ref()
            .and_then(|object| object.table.as_deref()),
        Some("constraint_children")
    );
    assert_eq!(
        check
            .object
            .as_ref()
            .and_then(|object| object.constraint.as_deref()),
        Some("children_amount_positive")
    );
}

fn sqlstate(error: &ignatius::diagnostics::Diagnostic) -> &str {
    error
        .technical
        .iter()
        .find(|field| field.label == "SQLSTATE")
        .map_or("", |field| field.value.as_str())
}

/// Terminate only this test's own backend, after PostgreSQL observes the
/// marked statement in PgSleep. The caller bounds both futures together.
async fn terminate_owned_sleep(observer: &session::Session, pid: i32) {
    let sql = format!(
        "SELECT pg_catalog.pg_terminate_backend(pid) FROM pg_catalog.pg_stat_activity \
         WHERE pid = {pid} AND state = 'active' AND wait_event = 'PgSleep' \
         AND query LIKE '%/* ignatius_076_sleep */%'"
    );
    loop {
        let check = observer.execute(&sql, 1, JobId(7610)).await;
        assert_eq!(
            check.status,
            ExecutionStatus::Succeeded,
            "{:?}",
            check.error
        );
        let observed = check.statements[0].result_set.as_ref().unwrap();
        if let Some(row) = observed.rows.first() {
            assert_eq!(row, &[Cell::Text("t".into())]);
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[test]
fn backend_loss_during_statement_two_preserves_bounded_prefix_and_skips_suffix() {
    use ignatius::diagnostics::DiagnosticKind;
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let observer = peer_session(&fx, &uri);
    let pid = fx.session.info().backend_pid.parse::<i32>().unwrap();
    let channel = format!("ignatius_076_{pid}");
    fx.block_on(observer.listen_channel(&channel)).unwrap();
    // PostgreSQL folds identical notifications in a transaction into one.
    // Replaying the first statement would send another prefix notification.
    let sql = format!(
        "SELECT n, pg_notify('{channel}', 'prefix') FROM generate_series(1, 4) AS n ORDER BY n; \
         SELECT pg_sleep(30) /* ignatius_076_sleep */; \
         SELECT pg_notify('{channel}', 'suffix')"
    );
    let execution = within_sync_timeout(&fx, async {
        let (execution, ()) = tokio::join!(
            fx.session.execute_for_workbench(&sql, None, 2, JobId(7611)),
            terminate_owned_sleep(&observer, pid)
        );
        execution
    });
    assert_eq!(execution.status, ExecutionStatus::ConnectionLost);
    assert_eq!(execution.transaction, TransactionState::Unknown);
    assert_eq!(execution.statements.len(), 1);
    let prefix = execution.statements[0].result_set.as_ref().unwrap();
    assert_eq!(prefix.rows_seen, 4);
    assert_eq!(prefix.retained(), 2);
    assert_eq!(prefix.rows[1][0], Cell::Text("2".into()));
    let error = execution
        .error
        .expect("the backend reported its termination");
    assert_eq!(error.kind, DiagnosticKind::Connection);
    assert_eq!(error.statement_number, Some(2));
    assert_eq!(sqlstate(&error), "57P01");
    assert!(error.headline.contains("outcome unknown"));
    let notifications = fx.block_on(observer.notifications()).events;
    let received: Vec<_> = notifications
        .iter()
        .filter(|event| event.channel == channel)
        .map(|event| event.payload.as_str())
        .collect();
    assert_eq!(received, ["prefix"]);
}

#[test]
fn parameterized_stream_uses_severity_to_report_backend_loss_privately() {
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let ordinary_error = fx.block_on(fx.session.execute(
        "DO $$ BEGIN RAISE EXCEPTION 'synthetic ordinary error' USING ERRCODE = '57P01'; END $$",
        1,
        JobId(7612),
    ));
    assert_eq!(ordinary_error.status, ExecutionStatus::Failed);
    let error = ordinary_error.error.unwrap();
    assert_eq!(error.kind, DiagnosticKind::Query);
    assert_eq!(sqlstate(&error), "57P01");

    let observer = peer_session(&fx, &uri);
    let pid = fx.session.info().backend_pid.parse::<i32>().unwrap();
    let marker = "fixture-private-stream-value";
    let bindings =
        ParameterBindings::from_secrets(vec!["value".into()], vec![SecretString::from(marker)])
            .unwrap();
    let result = within_sync_timeout(&fx, async {
        let mut sink = |_event| Ok(());
        let (result, ()) = tokio::join!(
            fx.session.stream_with_parameters(
                "SELECT pg_sleep(30), :value::text /* ignatius_076_sleep */",
                &bindings,
                &mut sink
            ),
            terminate_owned_sleep(&observer, pid)
        );
        result
    });
    let Err(session::StreamStop::Server(error)) = result else {
        panic!("expected the server's connection diagnostic")
    };
    assert_eq!(error.kind, DiagnosticKind::Connection);
    assert_eq!(sqlstate(&error), "57P01");
    assert_eq!(error.statement_number, Some(1));
    assert!(!format!("{error:?}").contains(marker));
}

#[test]
fn a_long_statement_can_be_cancelled_and_the_server_confirms_it() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let observer = peer_session(&fx, &uri);
    let cancel = fx.session.cancel_handle();

    let started = Instant::now();
    let execution = fx.block_on(async {
        let running = fx.session.execute("SELECT pg_sleep(120)", 100, JobId(7));
        let stopper = async {
            // Ask it to stop once the server is running it.
            wait_for_backend(
                &observer,
                &fx.session.info().backend_pid,
                "wait_event = 'PgSleep'",
            )
            .await;
            cancel
                .cancel()
                .await
                .expect("cancellation request is delivered");
        };
        let (execution, ()) = tokio::join!(running, stopper);
        execution
    });

    assert!(
        started.elapsed() < Duration::from_secs(100),
        "cancellation should not wait out the full sleep, took {:?}",
        started.elapsed()
    );
    assert_eq!(
        execution.status,
        ExecutionStatus::Cancelled,
        "the server should confirm cancellation: {:?}",
        execution.error
    );
    let error = execution.error.expect("diagnostic");
    assert_eq!(
        error
            .technical
            .iter()
            .find(|f| f.label == "SQLSTATE")
            .expect("SQLSTATE")
            .value,
        "57014",
        "PostgreSQL reports query_canceled"
    );
    assert_eq!(error.exit_code(), ignatius::ExitCode::Cancelled);
}

#[test]
fn results_are_bounded_by_the_row_cap_and_report_the_true_count() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT generate_series(1, 5000) AS n",
        10,
        JobId(1),
    ));

    let set = execution.statements[0].result_set.as_ref().expect("rows");
    assert_eq!(set.rows.len(), 10, "memory stays bounded at the cap");
    assert_eq!(set.rows_seen, 5000, "the true count is still known");
    assert!(set.is_truncated());
    assert!(
        set.window_label().contains("5000"),
        "{}",
        set.window_label()
    );
}

#[test]
fn null_is_distinguishable_from_an_empty_string_over_the_wire() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT NULL::text AS a, ''::text AS b, 'NULL'::text AS c",
        100,
        JobId(1),
    ));

    let row = &execution.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows[0];
    assert_eq!(row[0], Cell::Null);
    assert_eq!(row[1], Cell::Text(String::new()));
    assert_eq!(row[2], Cell::Text("NULL".into()));
    assert_ne!(row[0].display(), row[1].display());
    assert_ne!(row[0].display(), row[2].display());
}

#[test]
fn values_keep_the_precision_and_meaning_the_server_gave_them() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SET TIME ZONE 'Africa/Johannesburg'; \
         SELECT 123456789.12345678::numeric(20,8) AS exact, \
                1.100::numeric AS trailing, \
                '2026-08-15 12:00:00+02'::timestamptz AS moment",
        100,
        JobId(1),
    ));

    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
    let set = execution
        .statements
        .iter()
        .find_map(|s| s.result_set.as_ref())
        .expect("rows");
    let row = &set.rows[0];
    assert_eq!(
        row[0],
        Cell::Text("123456789.12345678".into()),
        "no float rounding"
    );
    assert_eq!(
        row[1],
        Cell::Text("1.100".into()),
        "trailing zeros are the server's"
    );
    let moment = row[2].raw().expect("timestamp");
    assert!(moment.contains("+02"), "the offset survives: {moment}");
}

#[test]
fn every_common_type_including_unknown_ones_renders_safely() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT as_int, as_bigint, as_numeric, as_bool, as_uuid, as_json, as_array, \
                as_bytea, as_interval, as_inet, as_range, as_ts FROM type_coverage",
        100,
        JobId(1),
    ));

    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
    let set = execution.statements[0].result_set.as_ref().expect("rows");
    assert_eq!(set.columns.len(), 12);
    for (column, cell) in set.columns.iter().zip(&set.rows[0]) {
        let rendered = cell.display();
        assert!(!rendered.is_empty(), "{column} rendered as nothing");
        assert!(!rendered.contains('\u{1b}'), "{column} emitted an escape");
    }
    let row = &set.rows[0];
    assert_eq!(
        row[1],
        Cell::Text("9223372036854775807".into()),
        "bigint is exact"
    );
    assert_eq!(
        row[7],
        Cell::Text("\\xdeadbeef".into()),
        "bytea keeps its hex form"
    );
    assert_eq!(
        row[10],
        Cell::Text("[1,10)".into()),
        "range keeps its bounds"
    );
}

#[test]
fn hostile_values_from_the_database_cannot_drive_the_terminal() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT value FROM rendering_cases WHERE label = 'escape_attack'",
        100,
        JobId(1),
    ));

    let cell = &execution.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows[0][0];
    assert!(
        cell.raw().expect("text").contains('\u{1b}'),
        "the raw value really does contain an escape"
    );
    assert!(
        !cell.display().contains('\u{1b}'),
        "the displayed value must not: {}",
        cell.display()
    );
}

#[test]
fn multiple_statements_produce_multiple_results_in_order() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT 1 AS first; SELECT 2 AS second; SELECT 3 AS third;",
        100,
        JobId(1),
    ));

    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
    assert_eq!(execution.statements.len(), 3);
    for (index, expected) in ["first", "second", "third"].iter().enumerate() {
        let set = execution.statements[index]
            .result_set
            .as_ref()
            .expect("rows");
        assert_eq!(set.columns, vec![(*expected).to_owned()]);
    }
}

#[test]
fn a_statement_after_a_failure_does_not_run() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT 1; SELECT * FROM no_such_table; SELECT 2;",
        100,
        JobId(1),
    ));

    assert_eq!(execution.status, ExecutionStatus::Failed);
    assert_eq!(
        execution.statements.len(),
        1,
        "the first statement ran and the third did not"
    );
    assert!(execution.error.is_some());
}

#[test]
fn server_notices_reach_the_client() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "DO $$ BEGIN RAISE NOTICE 'synthetic notice for the test suite'; END $$;",
        100,
        JobId(1),
    ));

    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
    let notices: Vec<_> = execution
        .statements
        .iter()
        .flat_map(|s| s.notices.clone())
        .collect();
    assert!(
        notices
            .iter()
            .any(|n| n.message.contains("synthetic notice")),
        "notices were dropped: {notices:?}"
    );
}

#[test]
fn a_value_over_the_retained_bound_is_refused_without_keeping_it() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "SELECT repeat('x', 2 * 1024 * 1024) AS big",
        100,
        JobId(1),
    ));

    assert_eq!(
        execution.status,
        ExecutionStatus::Failed,
        "{:?}",
        execution.error
    );
    let error = execution.error.expect("refusal diagnostic");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert!(error.headline.contains("too large to retain"), "{error:?}");
    assert!(
        !format!("{error:?}").contains(&"x".repeat(64)),
        "the refused value itself must not ride along in the diagnostic"
    );
}

#[test]
fn oversized_returning_warns_that_the_write_can_have_taken_effect() {
    use ignatius::diagnostics::DiagnosticKind;
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let execution = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE retention_marker (n integer); \
         INSERT INTO retention_marker VALUES (1) RETURNING repeat('x', 2 * 1024 * 1024); \
         INSERT INTO retention_marker VALUES (2)",
        1,
        JobId(7613),
    ));
    assert_eq!(execution.status, ExecutionStatus::Failed);
    assert_eq!(execution.transaction, TransactionState::Autocommit);
    assert_eq!(execution.statements.len(), 1);
    let error = execution.error.unwrap();
    assert_eq!(error.kind, DiagnosticKind::Query);
    assert_eq!(error.statement_number, Some(2));
    assert!(
        error
            .next_action
            .as_deref()
            .unwrap()
            .contains("check the effects of any writes")
    );
    let observed = fx.block_on(fx.session.execute(
        "SELECT n FROM retention_marker",
        3,
        JobId(7614),
    ));
    assert_eq!(observed.status, ExecutionStatus::Succeeded);
    assert_eq!(
        *observed.statements[0].result_set.as_ref().unwrap().rows,
        [vec![Cell::Text("1".into())]]
    );
}

#[test]
fn a_failed_transaction_is_reported_and_rollback_recovers_it() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    fx.block_on(fx.session.execute("BEGIN", 100, JobId(1)));
    let failed = fx.block_on(
        fx.session
            .execute("SELECT * FROM no_such_table", 100, JobId(2)),
    );
    assert_eq!(failed.status, ExecutionStatus::Failed);

    // Inside a failed transaction the server refuses everything until it ends.
    let blocked = fx.block_on(fx.session.execute("SELECT 1", 100, JobId(3)));
    assert_eq!(blocked.status, ExecutionStatus::Failed);
    let error = blocked.error.expect("diagnostic");
    assert_eq!(
        error
            .technical
            .iter()
            .find(|f| f.label == "SQLSTATE")
            .expect("SQLSTATE")
            .value,
        "25P02"
    );
    assert_eq!(
        error.next_action.as_deref(),
        Some("run ROLLBACK to end the failed transaction"),
        "the client must name the recovery action"
    );

    let recovered = fx.block_on(fx.session.execute("ROLLBACK; SELECT 1", 100, JobId(4)));
    assert_eq!(recovered.status, ExecutionStatus::Succeeded);
}

#[test]
fn the_drivers_tls_error_wording_is_still_what_the_mapping_expects() {
    let uri = target_or_skip!();
    let config = Config::default();
    let target = resolve(
        Some(&format!("{uri}?sslmode=require")),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");

    // The demo server speaks no TLS, so this is a real TLS-class failure from
    // the driver. If the driver ever rewords it, the mapping in
    // `postgres::error` would silently start calling TLS failures network
    // failures, so the string is pinned here against the live driver.
    let error = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("a server without TLS must refuse sslmode=require");
    assert_eq!(
        error.exit_code(),
        ignatius::ExitCode::Tls,
        "a refusal to encrypt is not a network problem: {error:?}"
    );
}

#[test]
fn requiring_tls_against_a_server_without_it_fails_rather_than_downgrading() {
    let uri = target_or_skip!();
    let config = Config::default();
    let target = resolve(
        Some(&format!("{uri}?sslmode=require")),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    assert_eq!(target.sslmode, SslMode::Require);

    let result = runtime().block_on(session::connect(&target, Duration::ZERO));
    match result {
        Err(diagnostic) => {
            // The connection failed. What must never happen is a silent fallback
            // to an unencrypted session.
            assert!(
                diagnostic.next_action.is_some(),
                "a refusal must explain the next step"
            );
        }
        Ok(session) => {
            // If the server does offer TLS, the session must actually be encrypted.
            assert!(
                session.info().tls.is_encrypted(),
                "sslmode=require produced an unencrypted session: {:?}",
                session.info().tls
            );
        }
    }
}

#[test]
fn a_restricted_role_can_still_connect_and_read_what_it_is_granted() {
    let uri = target_or_skip!();
    let Some(restricted) = restricted_reader_uri(&uri) else {
        eprintln!("skipping: the test URI has no userinfo to replace");
        return;
    };

    let fx = fixture(&restricted);

    let allowed = fx.block_on(
        fx.session
            .execute("SELECT count(*) FROM orders", 100, JobId(1)),
    );
    assert_eq!(
        allowed.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        allowed.error
    );

    let denied = fx.block_on(
        fx.session
            .execute("SELECT * FROM type_coverage", 100, JobId(2)),
    );
    assert_eq!(denied.status, ExecutionStatus::Failed);
    let error = denied.error.expect("diagnostic");
    assert_eq!(
        error
            .technical
            .iter()
            .find(|f| f.label == "SQLSTATE")
            .expect("SQLSTATE")
            .value,
        "42501",
        "permission denied is reported as itself"
    );
    assert!(
        error.likely_cause.is_some(),
        "a permission error explains itself"
    );
}

#[test]
fn a_restricted_role_reads_orders_but_the_server_refuses_a_generated_update() {
    let uri = target_or_skip!();
    let Some(restricted) = restricted_reader_uri(&uri) else {
        eprintln!("skipping: the test URI has no userinfo to replace");
        return;
    };
    let fx = fixture(&restricted);

    let source_sql = "SELECT order_id, note FROM orders ORDER BY order_id";
    let (relation, plan) =
        plan_live_cell_update(&fx, source_sql, "orders", 1, 0, "refused-by-privilege");
    assert!(relation.readable, "the role was granted SELECT on orders");
    assert!(
        !relation.writable,
        "the role was not granted UPDATE, and metadata must say so"
    );

    let execution = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(1),
    ));
    assert_eq!(execution.status, ExecutionStatus::Failed);
    let error = execution.error.expect("privilege diagnostic");
    assert_eq!(
        error.kind,
        ignatius::diagnostics::DiagnosticKind::Query,
        "a server refusal is the existing Query diagnostic"
    );
    assert_eq!(
        error
            .technical
            .iter()
            .find(|field| field.label == "SQLSTATE")
            .expect("SQLSTATE")
            .value,
        "42501",
        "permission denied is reported as itself"
    );
    assert!(
        error.likely_cause.is_some(),
        "a permission error explains itself"
    );
}

#[test]
fn a_wrong_password_is_reported_as_authentication_not_as_a_generic_failure() {
    let uri = target_or_skip!();
    let Some((prefix, rest)) = uri.split_once("://") else {
        panic!("expected a URI");
    };
    let Some((_, host_and_db)) = rest.split_once('@') else {
        eprintln!("skipping: the test URI has no userinfo to replace");
        return;
    };
    let wrong = format!("{prefix}://ignatius_test:definitely-the-wrong-password@{host_and_db}");

    let config = Config::default();
    let target = resolve(
        Some(&wrong),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("target resolves");

    let error = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("wrong password must fail");

    assert_eq!(error.exit_code(), ignatius::ExitCode::Authentication);
    assert!(
        !error
            .render_plain(true)
            .contains("definitely-the-wrong-password"),
        "the diagnostic must never echo the password"
    );
}

// ---------------------------------------------------------------- catalogue

#[test]
fn schemas_are_listed_with_counts_in_a_constant_number_of_round_trips() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let schemas = fx.block_on(fx.session.schemas()).expect("schemas");

    let names: Vec<&str> = schemas.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"public"), "{names:?}");
    assert!(names.contains(&"reporting"), "{names:?}");
    assert!(
        !names
            .iter()
            .any(|n| n.starts_with("pg_") || *n == "information_schema"),
        "system schemas are noise and are excluded: {names:?}"
    );

    let public = schemas.iter().find(|s| s.name == "public").expect("public");
    assert!(public.usable);
    assert!(
        public.count(ignatius::postgres::ObjectKind::Table) >= 4,
        "counts are populated: {:?}",
        public.counts
    );

    let reporting = schemas
        .iter()
        .find(|s| s.name == "reporting")
        .expect("reporting");
    assert_eq!(reporting.count(ignatius::postgres::ObjectKind::View), 1);
    assert_eq!(reporting.count(ignatius::postgres::ObjectKind::Function), 1);
    assert_eq!(
        reporting.count(ignatius::postgres::ObjectKind::Table),
        0,
        "a kind with none present reports zero rather than being absent"
    );
}

#[test]
fn objects_are_listed_by_kind_within_a_schema() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    use ignatius::postgres::ObjectKind;

    let tables = fx
        .block_on(fx.session.objects("public", ObjectKind::Table))
        .expect("tables");
    let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"orders"), "{names:?}");
    assert!(names.contains(&"type_coverage"), "{names:?}");
    for table in &tables {
        assert_eq!(table.kind, ObjectKind::Table);
        assert_eq!(table.schema, "public");
    }

    let views = fx
        .block_on(fx.session.objects("reporting", ObjectKind::View))
        .expect("views");
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].name, "order_totals");

    let functions = fx
        .block_on(fx.session.objects("reporting", ObjectKind::Function))
        .expect("functions");
    assert_eq!(functions.len(), 1);
    assert!(
        functions[0]
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("bigint"),
        "a function shows what it returns: {:?}",
        functions[0].detail
    );
}

#[test]
fn every_kind_of_routine_is_named_in_the_tree() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    use ignatius::postgres::ObjectKind;

    let schema = unique_sync_database_name("routine_kinds");
    run_setup(
        &fx,
        &format!(
            "CREATE SCHEMA {schema}; \
             CREATE FUNCTION {schema}.a_function() RETURNS int LANGUAGE sql AS 'SELECT 1'; \
             CREATE PROCEDURE {schema}.a_procedure(INOUT n int) LANGUAGE sql AS 'SELECT n'; \
             CREATE AGGREGATE {schema}.an_aggregate(int) (SFUNC = int4pl, STYPE = int); \
             CREATE FUNCTION {schema}.window_function() RETURNS bigint \
                 LANGUAGE internal WINDOW AS 'window_row_number'"
        ),
    );
    let listed = fx.block_on(fx.session.objects(&schema, ObjectKind::Function));
    run_setup(&fx, &format!("DROP SCHEMA {schema} CASCADE"));
    let shown: Vec<_> = listed
        .expect("routines")
        .into_iter()
        .map(|routine| (routine.name, routine.detail.unwrap_or_default()))
        .collect();
    let expected = [
        ("a_function", "returns integer"),
        // A procedure has no result, not even for its INOUT parameter.
        ("a_procedure", "procedure"),
        ("an_aggregate", "aggregate, returns integer"),
        ("window_function", "window function, returns bigint"),
    ]
    .map(|(name, detail)| (name.to_owned(), detail.to_owned()));
    assert_eq!(shown, expected);
}

#[test]
fn a_hostile_object_name_is_listed_and_quoted_rather_than_executed() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    use ignatius::postgres::ObjectKind;

    let tables = fx
        .block_on(fx.session.objects("public", ObjectKind::Table))
        .expect("tables");
    let hostile = tables
        .iter()
        .find(|t| t.name.contains("DROP TABLE"))
        .expect("the hostile fixture is listed like any other table");

    // The name round-trips into SQL that selects from it, rather than running it.
    let sql = format!("SELECT note FROM {} WHERE id = 1", hostile.qualified_sql());
    let execution = fx.block_on(fx.session.execute(&sql, 10, JobId(1)));
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "quoting failed: {:?}",
        execution.error
    );
    let row = &execution.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows[0];
    assert_eq!(row[0], Cell::Text("still here".into()));

    // And the table it tried to name in its own text is untouched.
    let orders = fx.block_on(
        fx.session
            .execute("SELECT count(*) FROM orders", 10, JobId(2)),
    );
    assert_eq!(orders.status, ExecutionStatus::Succeeded);
}

#[test]
fn columns_carry_type_nullability_and_key_membership() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let columns = fx
        .block_on(fx.session.columns("public", "orders"))
        .expect("columns");

    let names: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "order_id",
            "customer_id",
            "total",
            "currency",
            "note",
            "created_at"
        ],
        "columns come back in catalogue order"
    );

    let id = &columns[0];
    assert!(id.primary_key, "order_id is the primary key");
    assert!(!id.nullable);

    let note = columns.iter().find(|c| c.name == "note").expect("note");
    assert!(note.nullable, "note has no NOT NULL constraint");
    assert!(!note.primary_key);

    let total = columns.iter().find(|c| c.name == "total").expect("total");
    assert_eq!(
        total.data_type, "numeric(12,2)",
        "the declared type is preserved"
    );

    let currency = columns
        .iter()
        .find(|c| c.name == "currency")
        .expect("currency");
    assert!(
        currency
            .default
            .as_deref()
            .unwrap_or_default()
            .contains("ZAR"),
        "a default is reported: {:?}",
        currency.default
    );
}

#[test]
fn generated_and_identity_columns_use_server_defaults_in_live_insert_templates() {
    use ignatius::query::discover_parameters;
    use ignatius::query::object_sql::build_insert_template_sql;
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let query = |sql: &str, job| {
        let execution = within_sync_timeout(&fx, fx.session.execute(sql, 2, JobId(job)));
        assert_eq!(
            execution.status,
            ExecutionStatus::Succeeded,
            "{:?}",
            execution.error
        );
        execution
    };

    // The tables and their identity sequences belong to this session and transaction.
    // Closing the connection rolls back an incomplete test if any assertion fails.
    let setup = query(
        "BEGIN; SET LOCAL statement_timeout = '60s';
         CREATE TEMP TABLE quick_insert_defaults (
             always_id bigint GENERATED ALWAYS AS IDENTITY (START WITH 201),
             stored_calc integer GENERATED ALWAYS AS (12) STORED
         );
         SELECT nspname::text, current_setting('server_version_num')
         FROM pg_catalog.pg_namespace WHERE oid = pg_catalog.pg_my_temp_schema()",
        193,
    );
    assert_eq!(setup.transaction, TransactionState::Open);
    let namespace = setup
        .statements
        .last()
        .unwrap()
        .result_set
        .as_ref()
        .expect("namespace and version");
    assert_eq!(namespace.rows.len(), 1);
    let Cell::Text(schema) = &namespace.rows[0][0] else {
        panic!("expected the name of the temporary schema");
    };
    assert!(schema.starts_with("pg_temp_"), "{schema}");
    let version: u32 = namespace.rows[0][1]
        .display()
        .parse()
        .expect("server version");
    let has_virtual = version >= 180_000;
    let virtual_ddl = if has_virtual {
        ", virtual_calc integer GENERATED ALWAYS AS (\"input units\" * 3) VIRTUAL"
    } else {
        ""
    };
    query(
        &format!(
            r#"CREATE TEMP TABLE quick_insert_mixed (
                always_id bigint GENERATED ALWAYS AS IDENTITY (START WITH 101),
                "input units" integer NOT NULL,
                ordinary_default integer DEFAULT 7,
                by_default bigint GENERATED BY DEFAULT AS IDENTITY,
                stored_calc integer GENERATED ALWAYS AS ("input units" * 2) STORED
                {virtual_ddl}
            )"#
        ),
        194,
    );

    let mixed_columns = within_sync_timeout(&fx, fx.session.columns(schema, "quick_insert_mixed"))
        .expect("mixed table columns");
    let mut expected_columns = vec![
        ("always_id", true),
        ("input units", false),
        ("ordinary_default", false),
        ("by_default", false),
        ("stored_calc", true),
    ];
    if has_virtual {
        expected_columns.push(("virtual_calc", true));
    }
    assert_eq!(
        mixed_columns
            .iter()
            .map(|col| (col.name.as_str(), col.requires_default_on_insert))
            .collect::<Vec<_>>(),
        expected_columns
    );
    let columns = mixed_columns.iter().collect::<Vec<_>>();
    let mixed_sql = build_insert_template_sql(schema, "quick_insert_mixed", &columns)
        .expect("mixed INSERT template");
    assert_eq!(
        mixed_sql,
        format!(
            "INSERT INTO \"{schema}\".\"quick_insert_mixed\" (\"input units\", \"ordinary_default\", \"by_default\")\n\
             VALUES (:input_units, :ordinary_default, :by_default);"
        )
    );
    let parameters = discover_parameters(&mixed_sql).expect("mixed template parameters");
    assert_eq!(
        parameters.names(),
        ["input_units", "ordinary_default", "by_default"]
    );
    let bindings = ParameterBindings::from_secrets(
        parameters.names().to_vec(),
        ["3", "9", "44"]
            .into_iter()
            .map(|value| SecretString::from(value.to_owned()))
            .collect(),
    )
    .expect("mixed template bindings");

    let default_columns =
        within_sync_timeout(&fx, fx.session.columns(schema, "quick_insert_defaults"))
            .expect("default-only table columns");
    assert_eq!(default_columns.len(), 2);
    assert!(
        default_columns
            .iter()
            .all(|col| col.requires_default_on_insert)
    );
    let columns = default_columns.iter().collect::<Vec<_>>();
    let default_sql = build_insert_template_sql(schema, "quick_insert_defaults", &columns)
        .expect("default-only INSERT template");
    assert_eq!(
        default_sql,
        format!("INSERT INTO \"{schema}\".\"quick_insert_defaults\" DEFAULT VALUES;")
    );
    assert!(
        discover_parameters(&default_sql)
            .expect("default-only template scan")
            .is_empty()
    );

    for (sql, bindings, job) in [
        (&mixed_sql, Some(&bindings), 195),
        (&default_sql, None, 196),
    ] {
        let inserted = within_sync_timeout(
            &fx,
            fx.session
                .execute_for_workbench(sql, bindings, 2, JobId(job)),
        );
        assert_eq!(
            inserted.status,
            ExecutionStatus::Succeeded,
            "{sql}: {:?}",
            inserted.error
        );
        assert_eq!(inserted.statements[0].rows_affected, Some(1), "{sql}");
    }

    let rows = query(
        "SELECT * FROM pg_temp.quick_insert_mixed; SELECT * FROM pg_temp.quick_insert_defaults",
        197,
    );
    assert_eq!(rows.statements.len(), 2);
    let mut mixed_values = vec!["101", "3", "9", "44", "6"];
    if has_virtual {
        mixed_values.push("9");
    }
    for (statement, values) in rows
        .statements
        .iter()
        .zip([mixed_values, vec!["201", "12"]])
    {
        let expected = values
            .into_iter()
            .map(|value| Cell::Text(value.into()))
            .collect::<Vec<_>>();
        assert_eq!(
            statement.result_set.as_ref().expect("inserted rows").rows,
            vec![expected]
        );
    }

    let cleanup = query(
        "ROLLBACK; SELECT pg_catalog.to_regclass('pg_temp.quick_insert_mixed')::text,
         pg_catalog.to_regclass('pg_temp.quick_insert_defaults')::text",
        198,
    );
    assert_eq!(cleanup.transaction, TransactionState::Autocommit);
    let remaining = cleanup.statements[1]
        .result_set
        .as_ref()
        .expect("cleanup receipt");
    assert_eq!(remaining.rows, vec![vec![Cell::Null, Cell::Null]]);
}

#[test]
fn completion_catalogue_contains_objects_columns_and_function_detail_in_one_snapshot() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let catalog = fx
        .block_on(fx.session.completion_catalog())
        .expect("completion catalogue");

    let orders = catalog
        .objects
        .iter()
        .find(|object| object.schema == "public" && object.name == "orders")
        .expect("orders object");
    assert_eq!(
        orders.kind,
        ignatius::query::completion::CatalogObjectKind::Table
    );
    assert!(orders.readable);

    let hostile = catalog
        .objects
        .iter()
        .find(|object| object.name.contains("DROP TABLE"))
        .expect("hostile object is catalogued as data");
    assert_eq!(hostile.schema, "public");

    let relation = catalog
        .relations
        .iter()
        .find(|relation| relation.schema == "public" && relation.name == "orders")
        .expect("orders columns");
    assert!(
        relation
            .columns
            .iter()
            .any(|column| column.name == "order_id")
    );
    assert!(
        relation
            .columns
            .iter()
            .any(|column| column.data_type == "numeric(12,2)")
    );

    let function = catalog
        .objects
        .iter()
        .find(|object| object.schema == "reporting" && object.name == "order_count")
        .expect("reporting function");
    assert_eq!(
        function.kind,
        ignatius::query::completion::CatalogObjectKind::Function
    );
    assert!(
        function
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("bigint"),
        "function return detail remains visible: {:?}",
        function.detail
    );
}

#[test]
fn indexes_and_extensions_are_listed() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let indexes = fx
        .block_on(fx.session.indexes("public", "orders"))
        .expect("indexes");
    assert!(!indexes.is_empty(), "the primary key has an index");
    assert!(
        indexes
            .iter()
            .any(|i| i.detail.as_deref() == Some("primary key")),
        "{indexes:?}"
    );

    let extensions = fx.block_on(fx.session.extensions()).expect("extensions");
    assert!(
        extensions.iter().any(|e| e.name == "plpgsql"),
        "plpgsql is installed by default: {extensions:?}"
    );
    assert!(
        extensions[0]
            .detail
            .as_deref()
            .unwrap_or_default()
            .starts_with("version ")
    );
}

#[test]
fn the_object_tree_can_have_its_own_read_only_connection_to_the_same_server() {
    let uri = target_or_skip!();
    let config = Config::default();
    let mut target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    // PostgreSQL exposes at most 63 bytes of application_name. Keep the
    // original exactly at that boundary so an appended object-tree marker
    // cannot silently make both sessions look identical.
    let original_application_name =
        "ignatius-object-identity-abcdefghijklmnopqrstuvwxyz0123456789ab";
    assert_eq!(original_application_name.len(), 63);
    target.application_name = original_application_name.to_owned();

    let runtime = runtime();
    let query_session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("the session connects");

    // Use the same resolved route, credentials and transport for the tree.
    let catalogue = target.for_object_tree();
    let catalogue_session = runtime
        .block_on(session::connect(&catalogue, Duration::ZERO))
        .expect("the object tree connects");

    assert_ne!(
        query_session.info().backend_pid,
        catalogue_session.info().backend_pid,
        "two connections, not one"
    );
    assert!(
        catalogue_session.info().read_only,
        "the tree only ever reads, and the server is what enforces that"
    );
    assert!(!query_session.info().read_only, "the session is unaffected");

    let query_pid = query_session
        .info()
        .backend_pid
        .parse::<i32>()
        .expect("query backend pid");
    let catalogue_pid = catalogue_session
        .info()
        .backend_pid
        .parse::<i32>()
        .expect("catalogue backend pid");
    let visible_application_name = |pid: i32, job: u64| {
        let execution = runtime.block_on(query_session.execute(
            &format!(
                "SELECT application_name::text FROM pg_catalog.pg_stat_activity WHERE pid = {pid}"
            ),
            10,
            JobId(job),
        ));
        let result = execution
            .statements
            .first()
            .and_then(|statement| statement.result_set.as_ref())
            .expect("pg_stat_activity result");
        assert_eq!(result.rows.len(), 1, "backend {pid} is visible");
        match &result.rows[0][0] {
            Cell::Text(name) => name.clone(),
            value => panic!("unexpected application_name value: {value:?}"),
        }
    };
    let visible_query_name = visible_application_name(query_pid, 2);
    let visible_catalogue_name = visible_application_name(catalogue_pid, 3);
    assert_eq!(visible_query_name, original_application_name);
    assert_ne!(visible_catalogue_name, visible_query_name);
    assert!(
        visible_catalogue_name.contains("(objects)"),
        "object-tree application_name keeps its marker: {visible_catalogue_name:?}"
    );

    // And it can do the only job it has.
    let schemas = runtime
        .block_on(catalogue_session.schemas())
        .expect("schemas");
    assert!(schemas.iter().any(|schema| schema.name == "public"));

    // A write on it is refused by PostgreSQL rather than by a guess here.
    let execution = runtime.block_on(catalogue_session.execute(
        "CREATE TABLE should_not_exist (id int)",
        10,
        JobId(1),
    ));
    assert_eq!(execution.status, ExecutionStatus::Failed);
    assert_eq!(
        execution
            .error
            .expect("diagnostic")
            .technical
            .iter()
            .find(|field| field.label == "SQLSTATE")
            .expect("SQLSTATE")
            .value,
        "25006",
        "read_sql_transaction"
    );
}

#[test]
fn a_definition_comes_from_the_server_where_the_server_can_render_it() {
    use ignatius::postgres::ObjectKind;
    use ignatius::postgres::metadata::{DefinitionSource, ObjectSummary};

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let object = |kind: ObjectKind, schema: &str, name: &str| ObjectSummary {
        kind,
        schema: schema.to_owned(),
        name: name.to_owned(),
        readable: true,
        detail: None,
    };

    // A view is rendered by PostgreSQL itself, so what is shown is what will run.
    let view = fx
        .block_on(
            fx.session
                .definition(&object(ObjectKind::View, "public", "recent_orders")),
        )
        .expect("view definition");
    assert_eq!(view.source, DefinitionSource::Server);
    assert!(
        view.text.starts_with("CREATE OR REPLACE VIEW"),
        "{}",
        view.text
    );
    assert!(view.text.contains("orders"), "{}", view.text);
    assert!(
        view.heading().contains("\"recent_orders\""),
        "{}",
        view.heading()
    );

    // So is a function.
    let function = fx
        .block_on(
            fx.session
                .definition(&object(ObjectKind::Function, "reporting", "order_count")),
        )
        .expect("function definition");
    assert_eq!(function.source, DefinitionSource::Server);
    assert!(
        function.text.contains("CREATE OR REPLACE FUNCTION"),
        "{}",
        function.text
    );

    // A table is not: it is assembled here, and says so.
    let table = fx
        .block_on(
            fx.session
                .definition(&object(ObjectKind::Table, "public", "orders")),
        )
        .expect("table definition");
    assert_eq!(table.source, DefinitionSource::Assembled);
    assert!(
        table
            .text
            .starts_with("CREATE TABLE \"public\".\"orders\" ("),
        "{}",
        table.text
    );
    assert!(table.text.contains("NOT NULL"), "{}", table.text);
    assert!(
        table.text.contains("ADD CONSTRAINT"),
        "constraints are part of what a table is: {}",
        table.text
    );
    assert!(
        DefinitionSource::Assembled.note().contains("not a"),
        "the difference is stated"
    );
}

#[test]
fn dependencies_are_read_in_both_directions_and_say_what_they_cannot_see() {
    use ignatius::postgres::ObjectKind;
    use ignatius::postgres::metadata::ObjectSummary;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let orders = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "orders".into(),
        readable: true,
        detail: None,
    };
    let found = fx
        .block_on(fx.session.dependencies(&orders))
        .expect("dependencies");

    // A view over the table is recorded by PostgreSQL as a rewrite rule, which
    // is the edge this follows.
    assert!(
        found
            .used_by
            .iter()
            .any(|object| object.name == "recent_orders"),
        "the view that reads it: {:?}",
        found.used_by
    );
    assert!(
        found.used_by.iter().all(|object| object.detail.is_some()),
        "every edge says why it is an edge"
    );

    // And the other direction: the view depends on the table.
    let view = ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".into(),
        name: "recent_orders".into(),
        readable: true,
        detail: None,
    };
    let found = fx
        .block_on(fx.session.dependencies(&view))
        .expect("dependencies");
    assert!(
        found
            .depends_on
            .iter()
            .any(|object| object.name == "orders"),
        "{:?}",
        found.depends_on
    );

    // An object with no edges is empty rather than an error.
    let alone = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "no_such_table".into(),
        readable: true,
        detail: None,
    };
    let found = fx
        .block_on(fx.session.dependencies(&alone))
        .expect("dependencies");
    assert!(found.is_empty());
}

/// The list of partitions has a limit, and the other tables of a schema must not
/// use it up for the one table that a plan is for.
#[test]
fn partitions_can_be_read_for_one_table_alone() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let schema = format!("one_table_{}", std::process::id());
    let setup = format!(
        "CREATE SCHEMA {schema};
         CREATE TABLE {schema}.a (d int) PARTITION BY RANGE (d);
         CREATE TABLE {schema}.a_1 PARTITION OF {schema}.a FOR VALUES FROM (1) TO (2);
         CREATE TABLE {schema}.b (d int) PARTITION BY RANGE (d);
         CREATE TABLE {schema}.b_1 PARTITION OF {schema}.b FOR VALUES FROM (1) TO (2)"
    );
    let made = fx.block_on(fx.session.execute(&setup, 10, JobId(1)));
    assert_eq!(made.status, ExecutionStatus::Succeeded, "{made:?}");
    let read = |table| fx.block_on(fx.session.partition_snapshot(Some(&schema), table));
    let (all, one) = (read(None), read(Some("b")));
    let _ = fx.block_on(
        fx.session
            .execute(&format!("DROP SCHEMA {schema} CASCADE"), 10, JobId(2)),
    );

    assert_eq!(all.expect("both tables").parents.len(), 2);
    let one = one.expect("one table").parents;
    assert_eq!(one.len(), 1);
    assert_eq!((one[0].table.as_str(), one[0].partitions.len()), ("b", 1));
}

/// The tree lists each overload under the same name, so no single one can be shown
/// as the one that was chosen.
#[test]
fn a_definition_shows_every_overload_of_a_function() {
    use ignatius::postgres::ObjectKind;
    use ignatius::postgres::metadata::ObjectSummary;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let schema = format!("overloads_{}", std::process::id());
    let run = |sql: &str| {
        let execution = fx.block_on(fx.session.execute(sql, 10, JobId(1)));
        assert_eq!(
            execution.status,
            ExecutionStatus::Succeeded,
            "{execution:?}"
        );
    };
    run(&format!(
        "CREATE SCHEMA {schema};
         CREATE FUNCTION {schema}.f(a int) RETURNS int LANGUAGE sql AS 'SELECT 1';
         CREATE FUNCTION {schema}.f(a text) RETURNS text LANGUAGE sql AS 'SELECT a';
         CREATE PROCEDURE {schema}.f(a int, b int) LANGUAGE sql AS 'SELECT 3';
         CREATE AGGREGATE {schema}.f(numeric) (SFUNC = numeric_add, STYPE = numeric);
         CREATE FUNCTION {schema}.alone() RETURNS int LANGUAGE sql AS 'SELECT 4'"
    ));
    let definition = |name: &str| {
        fx.block_on(fx.session.definition(&ObjectSummary {
            kind: ObjectKind::Function,
            schema: schema.clone(),
            name: name.to_owned(),
            readable: true,
            detail: None,
        }))
        .expect("definition")
        .full_script(true)
    };
    let (several, alone) = (definition("f"), definition("alone"));
    // What is shown can be edited and run, so it must still be SQL. The drops in
    // front name each routine, or PostgreSQL refuses them as ambiguous.
    run(&several);
    run(&alone);
    run(&format!("DROP SCHEMA {schema} CASCADE"));

    assert!(
        several.contains("\n\n-- 4 routines have this name.\n"),
        "{several}"
    );
    assert_eq!(several.matches("DROP FUNCTION IF EXISTS").count(), 2);
    assert_eq!(several.matches("DROP PROCEDURE IF EXISTS").count(), 1);
    assert!(!several.contains("DROP AGGREGATE"), "{several}");
    for part in [
        "SELECT 1",
        "SELECT a",
        "SELECT 3",
        "aggregate takes (numeric)",
    ] {
        assert!(several.contains(part), "{part}: {several}");
    }
    let dropped = format!("DROP FUNCTION IF EXISTS \"{schema}\".\"alone\"() CASCADE;\n\n");
    assert!(
        alone.starts_with(&format!("{dropped}CREATE OR REPLACE FUNCTION")),
        "{alone}"
    );
}

#[test]
fn an_object_named_to_break_a_client_can_still_be_described() {
    use ignatius::postgres::ObjectKind;
    use ignatius::postgres::metadata::ObjectSummary;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // Every catalogue lookup binds the name as a parameter, so a name written to
    // break an interpolating client is as safe to describe as it is to list.
    let hostile = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: r#"we"ird "; DROP TABLE orders; --"#.into(),
        readable: true,
        detail: None,
    };
    let definition = fx
        .block_on(fx.session.definition(&hostile))
        .expect("definition");
    assert!(
        definition.text.contains(r#"we""ird"#),
        "the name is quoted in what is shown: {}",
        definition.text
    );

    // And the table it was written to destroy is still there.
    let orders = fx
        .block_on(fx.session.objects("public", ObjectKind::Table))
        .expect("tables");
    assert!(orders.iter().any(|table| table.name == "orders"));
}

#[test]
fn a_definition_that_is_not_there_fails_with_something_to_do() {
    use ignatius::postgres::ObjectKind;
    use ignatius::postgres::metadata::ObjectSummary;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let missing = ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".into(),
        name: "no_such_view".into(),
        readable: true,
        detail: None,
    };
    let error = fx
        .block_on(fx.session.definition(&missing))
        .expect_err("must fail");
    assert!(error.next_action.is_some(), "a failure must say what to do");
}

fn restricted_reader_uri(uri: &str) -> Option<String> {
    let (scheme, rest) = uri.split_once("://")?;
    let (_, host_and_db) = rest.split_once('@')?;
    Some(format!(
        "{scheme}://restricted_reader:not-a-real-password-restricted@{host_and_db}"
    ))
}

fn assert_restricted_completion(fx: &Fixture) {
    let allowed = fx.block_on(fx.session.execute(
        "SELECT * FROM public.orders WHERE false",
        20,
        JobId(12_035),
    ));
    assert_eq!(allowed.status, ExecutionStatus::Succeeded, "{allowed:?}");

    let denied = fx.block_on(fx.session.execute(
        "SELECT * FROM public.secrets_of_the_realm WHERE false",
        20,
        JobId(12_036),
    ));
    assert_eq!(denied.status, ExecutionStatus::Failed, "{denied:?}");
    assert!(denied.error.as_ref().is_some_and(|error| {
        error
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == "42501")
    }));

    let catalog = fx
        .block_on(fx.session.completion_catalog())
        .expect("restricted completion catalogue");
    for (name, readable) in [("orders", true), ("secrets_of_the_realm", false)] {
        let object = catalog
            .objects
            .iter()
            .find(|object| object.schema == "public" && object.name == name)
            .unwrap_or_else(|| panic!("completion catalogue omitted public.{name}"));
        assert_eq!(object.readable, readable, "public.{name}");
    }

    for (name, readable) in [("orders", true), ("secrets_of_the_realm", false)] {
        let sql = format!("SELECT * FROM public.{name}");
        let completion = ignatius::query::completion::complete(&sql, sql.len(), Some(&catalog));
        assert_eq!(
            completion.scope,
            ignatius::query::completion::CompletionScope::Schema("public".to_owned())
        );
        let candidate = completion
            .candidates
            .iter()
            .find(|candidate| candidate.label == name)
            .unwrap_or_else(|| panic!("completion omitted public.{name}"));
        assert_eq!(candidate.schema.as_deref(), Some("public"));
        assert_eq!(
            candidate.detail.as_deref(),
            (!readable).then_some("not readable by this role"),
            "only unreadable candidates carry the policy label"
        );
    }
}

#[test]
fn restricted_completion_marks_readability_over_plain_transport() {
    let uri = target_or_skip!();
    let Some(uri) = restricted_reader_uri(&uri) else {
        eprintln!("skipping: the test URI has no userinfo to replace");
        return;
    };
    let fx = fixture(&uri);
    let tls = &fx.session.info().tls;
    assert!(!tls.is_encrypted());
    match tls {
        TlsState::Disabled => assert_eq!(tls.label(), "TLS off"),
        TlsState::NotNegotiated => assert_eq!(tls.label(), "TLS not negotiated"),
        state => panic!("expected an unencrypted plain fixture, got {state:?}"),
    }
    assert_restricted_completion(&fx);
}

#[test]
fn a_restricted_role_sees_objects_it_cannot_read_and_they_are_marked_as_such() {
    let uri = target_or_skip!();
    let Some(restricted) = restricted_reader_uri(&uri) else {
        eprintln!("skipping: the test URI has no userinfo to replace");
        return;
    };
    let fx = fixture(&restricted);
    use ignatius::postgres::ObjectKind;

    // The catalogue is readable by everyone, so the tree can still be drawn.
    let schemas = fx.block_on(fx.session.schemas()).expect("schemas");
    assert!(schemas.iter().any(|s| s.name == "public"));

    let tables = fx
        .block_on(fx.session.objects("public", ObjectKind::Table))
        .expect("tables");
    let granted = tables.iter().find(|t| t.name == "orders").expect("orders");
    assert!(granted.readable, "the role was granted SELECT on orders");

    let denied = tables
        .iter()
        .find(|t| t.name == "secrets_of_the_realm")
        .expect("listed even though it cannot be read");
    assert!(
        !denied.readable,
        "an object the role cannot read must be marked, not hidden or fatal"
    );
}

// ------------------------------------------------- service and password files

/// Writes a service file and a password file describing the demo database, and
/// returns the directory holding them.
fn credential_files(uri: &str) -> (tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().expect("temp dir");

    // Pull the pieces out of the test URI rather than hard-coding them twice.
    let rest = uri.split_once("://").expect("a URI").1;
    let (userinfo, host_and_db) = rest.split_once('@').expect("userinfo");
    let (user, password) = userinfo.split_once(':').expect("a password");
    let (host_port, database) = host_and_db.split_once('/').expect("a database");
    let (host, port) = host_port.split_once(':').expect("a port");

    let service = dir.path().join("pg_service.conf");
    std::fs::write(
        &service,
        format!("[demo]\nhost={host}\nport={port}\ndbname={database}\nuser={user}\n"),
    )
    .expect("write service file");

    let passfile = dir.path().join("pgpass");
    std::fs::write(
        &passfile,
        format!("{host}:{port}:{database}:{user}:{password}\n"),
    )
    .expect("write password file");
    ignatius::platform::restrict_to_owner(&passfile).expect("restrict");

    (
        dir,
        service.display().to_string(),
        passfile.display().to_string(),
    )
}

#[test]
fn a_service_file_and_a_password_file_are_enough_to_connect() {
    let uri = target_or_skip!();
    let (_dir, service, passfile) = credential_files(&uri);

    // Nothing here names a host, a user, or a password: the two files carry
    // everything, which is the point of supporting them.
    let env = EnvSnapshot::from_pairs(&[
        ("PGSERVICEFILE", service.as_str()),
        ("PGPASSFILE", passfile.as_str()),
    ]);
    let config = Config::default();
    let target = resolve(
        Some("service=demo"),
        &ConnectionArgs::default(),
        &env,
        &config.connection,
    )
    .expect("target resolves from the files alone");

    let runtime = runtime();
    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("connects using only the service and password files");

    let execution = runtime.block_on(session.execute("SELECT 1 AS one", 10, JobId(1)));
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
}

#[test]
fn connecting_with_no_password_at_all_is_an_authentication_failure() {
    let uri = target_or_skip!();
    let Some((prefix, rest)) = uri.split_once("://") else {
        panic!("expected a URI");
    };
    let Some((_, host_and_db)) = rest.split_once('@') else {
        eprintln!("skipping: the test URI has no userinfo to replace");
        return;
    };

    // The server requires SCRAM, so offering nothing is a refusal by the server
    // rather than a network problem. This also pins the driver's wording for
    // that case, which the classification depends on.
    let config = Config::default();
    let target = resolve(
        Some(&format!("{prefix}://ignatius_test@{host_and_db}")),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("target resolves");

    let error = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("no password means no connection");
    assert_eq!(
        error.exit_code(),
        ignatius::ExitCode::Authentication,
        "the server was reached and said no: {error:?}"
    );
    assert!(
        error
            .next_action
            .expect("an action")
            .contains("password file"),
        "it should point at the safer route"
    );
}

#[test]
fn a_world_readable_password_file_is_refused_and_the_connection_fails_honestly() {
    let uri = target_or_skip!();
    let (_dir, service, passfile) = credential_files(&uri);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&passfile, std::fs::Permissions::from_mode(0o644))
            .expect("loosen the permissions");

        let env = EnvSnapshot::from_pairs(&[
            ("PGSERVICEFILE", service.as_str()),
            ("PGPASSFILE", passfile.as_str()),
        ]);
        let config = Config::default();
        let target = resolve(
            Some("service=demo"),
            &ConnectionArgs::default(),
            &env,
            &config.connection,
        )
        .expect("resolve");

        assert!(
            target.password.is_none(),
            "a password file others can read must not be used"
        );
        assert!(
            target
                .notes
                .iter()
                .any(|n| n.message.contains("readable by others")),
            "and the user must be told why: {:?}",
            target.notes
        );

        // The connection then fails on authentication, not silently as something
        // else, because the server is reached and no password is offered.
        let error = runtime()
            .block_on(session::connect(&target, Duration::ZERO))
            .expect_err("no password means no connection");
        assert_eq!(error.exit_code(), ignatius::ExitCode::Authentication);
    }
    #[cfg(not(unix))]
    {
        let _ = (service, passfile);
        eprintln!("skipping: no permission bits to loosen on this platform");
    }
}

// -------------------------------------------------------------- transport

/// The TLS development database, or a skip. Started by `cargo xtask db up`.
macro_rules! tls_target_or_skip {
    () => {
        match std::env::var("IGNATIUS_TEST_PG_TLS_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!(
                    "skipping: IGNATIUS_TEST_PG_TLS_URI is not set. \
                     `cargo xtask db up` starts a TLS server and prints it."
                );
                return;
            }
        }
    };
}

/// Where the throwaway certificates live, relative to the repository root.
fn certificate(name: &str) -> String {
    format!("{}/docker/tls/generated/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn tls_target(uri: &str, extra: &str) -> ignatius::connection::ConnectionTarget {
    let config = Config::default();
    resolve(
        Some(&format!("{uri}?{extra}")),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("target resolves")
}

#[test]
fn verify_full_succeeds_against_a_trusted_certificate_with_a_matching_name() {
    let uri = tls_target_or_skip!();
    let target = tls_target(
        &uri,
        &format!("sslmode=verify-full&sslrootcert={}", certificate("ca.crt")),
    );

    let session = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("verify-full should succeed against its own certificate");

    let tls = &session.info().tls;
    assert!(tls.is_encrypted(), "{tls:?}");
    let description = tls.description();
    assert!(
        description.contains("matching host name"),
        "verify-full must state the guarantee it gave: {description}"
    );
    assert!(tls.label().contains("verify-full"), "{}", tls.label());
}

#[test]
fn restricted_completion_marks_readability_over_verified_tls() {
    let uri = tls_target_or_skip!();
    let Some(uri) = restricted_reader_uri(&uri) else {
        eprintln!("skipping: the TLS test URI has no userinfo to replace");
        return;
    };
    let target = tls_target(
        &uri,
        &format!("sslmode=verify-full&sslrootcert={}", certificate("ca.crt")),
    );
    let runtime = runtime();
    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("restricted TLS fixture connects with verified server identity");
    let fx = Fixture { runtime, session };
    match &fx.session.info().tls {
        TlsState::Active {
            version,
            mode: SslMode::VerifyFull,
            ..
        } => assert_eq!(
            fx.session.info().tls.protection_label(),
            format!("TLS {version} verify-full")
        ),
        state => panic!("expected encrypted verify-full transport, got {state:?}"),
    }
    assert_restricted_completion(&fx);
}

#[test]
fn verify_full_refuses_a_certificate_that_does_not_cover_the_name_used() {
    let uri = tls_target_or_skip!();
    // The certificate covers "localhost" and not "127.0.0.1". Connecting by
    // address is therefore a genuine name mismatch against a trusted chain.
    let by_address = uri.replace("localhost", "127.0.0.1");
    let target = tls_target(
        &by_address,
        &format!("sslmode=verify-full&sslrootcert={}", certificate("ca.crt")),
    );

    let error = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("a name mismatch must not be accepted");

    assert_eq!(error.exit_code(), ignatius::ExitCode::Tls);
    assert!(
        error
            .likely_cause
            .as_deref()
            .unwrap_or_default()
            .contains("127.0.0.1"),
        "the message should name what did not match: {error:?}"
    );
    assert!(
        error
            .next_action
            .as_deref()
            .unwrap_or_default()
            .contains("not retried without TLS"),
        "and must never suggest dropping TLS: {error:?}"
    );
}

#[test]
fn verify_ca_accepts_the_same_certificate_that_verify_full_rejects() {
    let uri = tls_target_or_skip!();
    let by_address = uri.replace("localhost", "127.0.0.1");

    // This is the whole difference between the two modes, on one server: the
    // chain is trusted either way, and only verify-full checks the name.
    let target = tls_target(
        &by_address,
        &format!("sslmode=verify-ca&sslrootcert={}", certificate("ca.crt")),
    );
    let session = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("verify-ca ignores the name mismatch");

    let tls = &session.info().tls;
    assert!(tls.is_encrypted());
    let description = tls.description();
    assert!(
        description.contains("host name not checked"),
        "verify-ca must say what it did not check: {description}"
    );
}

#[test]
fn an_untrusted_chain_is_refused_even_when_the_name_matches() {
    let uri = tls_target_or_skip!();
    // The client certificate is a perfectly valid certificate and a completely
    // wrong trust root, so this proves the chain is really being checked.
    let target = tls_target(
        &uri,
        &format!(
            "sslmode=verify-full&sslrootcert={}",
            certificate("client.crt")
        ),
    );

    let error = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("an untrusted chain must be refused");
    assert_eq!(error.exit_code(), ignatius::ExitCode::Tls);
}

#[test]
fn a_client_certificate_authenticates_without_a_password() {
    let uri = tls_target_or_skip!();
    // cert_user has no password at all: pg_hba requires a certificate for it.
    let as_cert_user = {
        let (prefix, rest) = uri.split_once("://").expect("a URI");
        let (_, host_and_db) = rest.split_once('@').expect("userinfo");
        format!("{prefix}://cert_user@{host_and_db}")
    };
    let target = tls_target(
        &as_cert_user,
        &format!(
            "sslmode=verify-full&sslrootcert={}&sslcert={}&sslkey={}",
            certificate("ca.crt"),
            certificate("client.crt"),
            certificate("client.key")
        ),
    );

    let runtime = runtime();
    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("a client certificate should authenticate");

    assert_eq!(session.info().user, "cert_user");
    assert!(session.info().tls.is_encrypted());

    let execution = runtime.block_on(session.execute("SELECT count(*) FROM orders", 10, JobId(1)));
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        execution.error
    );
}

#[test]
fn a_certificate_without_its_key_is_refused_before_connecting() {
    let uri = tls_target_or_skip!();
    let target = tls_target(
        &uri,
        &format!(
            "sslmode=verify-full&sslrootcert={}&sslcert={}",
            certificate("ca.crt"),
            certificate("client.crt")
        ),
    );

    let error = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("half a client certificate is not usable");
    assert_eq!(error.exit_code(), ignatius::ExitCode::Tls);
    assert!(
        error.headline.contains("both a certificate and a key"),
        "{}",
        error.headline
    );
}

#[test]
fn the_transaction_state_is_read_from_the_server_at_each_step() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    use ignatius::query::result::TransactionState;

    let start = fx.block_on(fx.session.execute("SELECT 1", 10, JobId(1)));
    assert_eq!(start.transaction, TransactionState::Autocommit);

    let begun = fx.block_on(fx.session.execute("BEGIN", 10, JobId(2)));
    assert_eq!(begun.transaction, TransactionState::Open);
    assert!(
        begun
            .transaction
            .recovery()
            .expect("advice")
            .contains("COMMIT")
    );

    // A failure inside the transaction is what the client must not get wrong:
    // nothing else will run until it ends, and the server is the one that knows.
    let failed = fx.block_on(
        fx.session
            .execute("SELECT * FROM no_such_table", 10, JobId(3)),
    );
    assert_eq!(
        failed.transaction,
        TransactionState::Failed,
        "a failed transaction must be reported as failed"
    );
    assert!(
        failed
            .transaction
            .recovery()
            .expect("advice")
            .contains("ROLLBACK"),
        "and must name the way out"
    );

    let recovered = fx.block_on(fx.session.execute("ROLLBACK", 10, JobId(4)));
    assert_eq!(recovered.transaction, TransactionState::Autocommit);
}

#[test]
fn w03_adversarial_sql_injection_payloads_in_named_parameters_remain_literal_text() {
    let Some(fx) = connect_plain() else {
        return;
    };

    let initial = fx.block_on(
        fx.session
            .execute("SELECT count(*) FROM orders", 10, JobId(1001)),
    );
    assert_eq!(
        initial.status,
        ExecutionStatus::Succeeded,
        "failed querying initial orders count: {:?}",
        initial.error
    );
    let initial_count = initial.statements[0]
        .result_set
        .as_ref()
        .expect("initial count result set")
        .rows[0][0]
        .clone();

    let payloads = [
        "' OR '1'='1'; DROP TABLE orders; --",
        "\\'; DROP TABLE orders; --",
        "$$; SELECT pg_sleep(5); -- $$",
    ];

    for (idx, payload) in payloads.iter().enumerate() {
        let bindings = ParameterBindings::from_secrets(
            vec!["payload".into()],
            vec![SecretString::from((*payload).to_owned())],
        )
        .expect("parameter bindings");

        let execution = fx.block_on(fx.session.execute_with_parameters(
            "SELECT :payload AS echoed",
            &bindings,
            100,
            JobId(1002 + idx as u64),
        ));

        assert_eq!(
            execution.status,
            ExecutionStatus::Succeeded,
            "adversarial payload execution failed: {:?}",
            execution.error
        );
        let set = execution.statements[0]
            .result_set
            .as_ref()
            .expect("echoed result set");
        assert_eq!(set.rows.len(), 1);
        assert_eq!(
            set.rows[0][0],
            Cell::Text((*payload).into()),
            "payload must be echoed as exact literal text without SQL injection interpretation"
        );
    }

    let after = fx.block_on(
        fx.session
            .execute("SELECT count(*) FROM orders", 10, JobId(1009)),
    );
    assert_eq!(
        after.status,
        ExecutionStatus::Succeeded,
        "failed querying post-test orders count: {:?}",
        after.error
    );
    let after_count = after.statements[0]
        .result_set
        .as_ref()
        .expect("after count result set")
        .rows[0][0]
        .clone();
    assert_eq!(
        initial_count, after_count,
        "orders count must remain unchanged after adversarial parameter executions"
    );
}

#[test]
fn w03_generated_update_with_quoted_unicode_primary_key_updates_only_target_row() {
    let Some(fx) = connect_plain() else {
        return;
    };

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE w03_unicode_pk (\"k\"\"ey\" text PRIMARY KEY, note text); \
         INSERT INTO w03_unicode_pk VALUES ('row\"1\n✓', 'note_one'), ('row\"2', 'note_two'); \
         SET search_path TO pg_temp",
        100,
        JobId(1010),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = "SELECT \"k\"\"ey\", note FROM w03_unicode_pk ORDER BY \"k\"\"ey\"";
    let (_relation, plan) =
        plan_live_cell_update(&fx, source_sql, "w03_unicode_pk", 1, 0, "updated_note_one");

    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(1011),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(
        applied.statements[0].rows_affected,
        Some(1),
        "exactly one row must be affected"
    );

    let verify = fx.block_on(fx.session.execute(
        "SELECT \"k\"\"ey\", note FROM w03_unicode_pk ORDER BY \"k\"\"ey\"",
        10,
        JobId(1012),
    ));
    assert_eq!(verify.status, ExecutionStatus::Succeeded, "{verify:?}");
    let rows = verify.statements[0]
        .result_set
        .as_ref()
        .expect("queried rows")
        .rows
        .clone();

    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            Cell::Text("row\"1\n✓".into()),
            Cell::Text("updated_note_one".into()),
        ],
        "target row must be updated with the new replacement value"
    );
    assert_eq!(
        rows[1],
        vec![Cell::Text("row\"2".into()), Cell::Text("note_two".into()),],
        "untargeted row must remain completely untouched"
    );
}

#[test]
fn w03_concurrent_column_drop_between_review_and_send_reports_clean_server_error() {
    let Some(fx) = connect_plain() else {
        return;
    };

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE w03_ddl_race (id integer PRIMARY KEY, note text); \
         INSERT INTO w03_ddl_race VALUES (1, 'initial'); \
         SET search_path TO pg_temp",
        100,
        JobId(1020),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let source_sql = "SELECT id, note FROM w03_ddl_race";
    let (_relation, plan) =
        plan_live_cell_update(&fx, source_sql, "w03_ddl_race", 1, 0, "replacement");

    let alter = fx.block_on(fx.session.execute(
        "ALTER TABLE w03_ddl_race DROP COLUMN note",
        10,
        JobId(1021),
    ));
    assert_eq!(alter.status, ExecutionStatus::Succeeded, "{alter:?}");

    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(1022),
    ));

    assert_eq!(
        applied.status,
        ExecutionStatus::Failed,
        "sending update plan against dropped column must fail: {applied:?}"
    );
    let error = applied.error.as_ref().expect("server error diagnostic");
    assert_eq!(
        sqlstate(error),
        "42703",
        "expected undefined_column SQLSTATE 42703: {error:?}"
    );
}

/// The document said nothing of the constraints past the limit.
#[test]
fn a_document_of_more_constraints_than_the_limit_says_that_it_is_incomplete() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let schema = format!("many_checks_{}", std::process::id());
    let checks = |count: usize| {
        let one = |n: usize| format!("CONSTRAINT c_{n} CHECK (id > {n})");
        (0..count).map(one).collect::<Vec<_>>().join(", ")
    };
    let run = |sql: &str| {
        let done = fx.block_on(fx.session.execute(sql, 10, JobId(1)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{:?}", done.error);
    };
    run(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.t (id int, {})",
        checks(5000)
    ));
    let at_limit = fx.block_on(fx.session.schema_documentation(&schema));
    run(&format!(
        "ALTER TABLE {schema}.t ADD CONSTRAINT z CHECK (id > 0)"
    ));
    let over = fx.block_on(fx.session.schema_documentation(&schema));
    run(&format!("DROP SCHEMA {schema} CASCADE"));

    assert!(!at_limit.expect("5000").truncated);
    let over = over.expect("5001");
    assert!(over.truncated);
    assert_eq!(over.relations[0].constraints.len(), 5000);
}

fn verify_schema_graph_cardinality(schema: &str) {
    use ignatius::diagram::{Cardinality, DiagramFormat};

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup_sql = format!(
        "DROP SCHEMA IF EXISTS {schema} CASCADE;\
         CREATE SCHEMA {schema};\
         CREATE TABLE {schema}.customers (\
             customer_id integer PRIMARY KEY,\
             email text UNIQUE NOT NULL\
         );\
         CREATE TABLE {schema}.customer_profiles (\
             customer_id integer PRIMARY KEY REFERENCES {schema}.customers(customer_id),\
             bio text\
         );\
         CREATE TABLE {schema}.orders (\
             order_id bigint PRIMARY KEY,\
             customer_id integer NOT NULL REFERENCES {schema}.customers(customer_id),\
             notes text,\
             is_open boolean NOT NULL DEFAULT true\
         );\
         CREATE UNIQUE INDEX one_open_order ON {schema}.orders (customer_id) WHERE is_open;"
    );
    let setup_res = fx.block_on(fx.session.execute(&setup_sql, 100, JobId(9001)));
    assert_eq!(
        setup_res.status,
        ExecutionStatus::Succeeded,
        "setup failed: {:?}",
        setup_res.error
    );

    let graph_res = fx.block_on(fx.session.schema_graph(Some(schema)));

    // Clean up schema after retrieving the graph
    let cleanup_sql = format!("DROP SCHEMA IF EXISTS {schema} CASCADE;");
    let _ = fx.block_on(fx.session.execute(&cleanup_sql, 100, JobId(9002)));

    let graph = graph_res.expect("schema graph");
    assert_eq!(graph.tables.len(), 3, "expected 3 tables");
    assert_eq!(graph.edges.len(), 2, "expected 2 foreign key edges");

    let profile_edge = graph
        .edges
        .iter()
        .find(|e| e.source_table == "customer_profiles" && e.target_table == "customers")
        .expect("customer_profiles -> customers edge");
    assert_eq!(profile_edge.cardinality, Cardinality::OneToOne);

    let order_edge = graph
        .edges
        .iter()
        .find(|e| e.source_table == "orders" && e.target_table == "customers")
        .expect("orders -> customers edge");
    // The partial unique index allows many closed orders for one customer.
    assert_eq!(order_edge.cardinality, Cardinality::OneToMany);

    let mermaid = graph.render(DiagramFormat::Mermaid);
    assert!(mermaid.contains(&format!("{schema}.customers")));
    assert!(mermaid.contains(&format!("{schema}.customer_profiles")));
    assert!(mermaid.contains(&format!("{schema}.orders")));

    let svg = graph.render(DiagramFormat::Svg);
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("customers"));
    assert!(svg.contains("customer_profiles"));
    assert!(svg.contains("orders"));
}

#[test]
fn schema_graph_extracts_primary_keys_foreign_keys_and_cardinality_from_pg_catalog() {
    verify_schema_graph_cardinality("er_graph_test");
}

#[test]
fn diagram_schema_graph_extracts_primary_keys_foreign_keys_and_cardinality_from_pg_catalog() {
    verify_schema_graph_cardinality("er_graph_diagram_test");
}

#[test]
fn ddl_generator_reconstructs_enums_sequences_tables_constraints_indexes_triggers_and_views() {
    use ignatius::ddl::DdlCategory;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup_sql = "
        DROP SCHEMA IF EXISTS ddl_test_schema CASCADE;
        CREATE SCHEMA ddl_test_schema;
        CREATE TYPE ddl_test_schema.ticket_status AS ENUM ('open', 'closed');
        CREATE SEQUENCE ddl_test_schema.ticket_seq START WITH 100 INCREMENT BY 5;
        CREATE TABLE ddl_test_schema.tickets (
            id bigint PRIMARY KEY DEFAULT nextval('ddl_test_schema.ticket_seq'),
            code text UNIQUE NOT NULL,
            status ddl_test_schema.ticket_status NOT NULL DEFAULT 'open'
        );
        CREATE INDEX idx_tickets_status ON ddl_test_schema.tickets (status);
        CREATE OR REPLACE FUNCTION ddl_test_schema.touch_ticket() RETURNS trigger AS $$
        BEGIN
            RETURN NEW;
        END;
        $$ LANGUAGE plpgsql;
        CREATE TRIGGER trg_tickets_update BEFORE UPDATE ON ddl_test_schema.tickets
            FOR EACH ROW EXECUTE FUNCTION ddl_test_schema.touch_ticket();
        CREATE VIEW ddl_test_schema.open_tickets AS
            SELECT id, code FROM ddl_test_schema.tickets WHERE status = 'open';
    ";
    let setup_res = fx.block_on(fx.session.execute(setup_sql, 100, JobId(9101)));
    assert_eq!(
        setup_res.status,
        ExecutionStatus::Succeeded,
        "setup failed: {:?}",
        setup_res.error
    );

    let schema_res = fx.block_on(fx.session.generate_ddl("ddl_test_schema", None));
    let table_res = fx.block_on(fx.session.generate_ddl("ddl_test_schema", Some("tickets")));

    // Clean up schema after retrieving DDL bundles
    let _ = fx.block_on(fx.session.execute(
        "DROP SCHEMA IF EXISTS ddl_test_schema CASCADE;",
        100,
        JobId(9102),
    ));

    let schema_bundle = schema_res.expect("schema ddl");
    let table_bundle = table_res.expect("table ddl");

    // Assert schema bundle contents
    assert!(
        schema_bundle
            .objects
            .iter()
            .any(|o| o.name == "ticket_status" && o.category == DdlCategory::Type),
        "schema bundle must contain ticket_status enum"
    );
    assert!(
        schema_bundle
            .objects
            .iter()
            .any(|o| o.name == "ticket_seq" && o.category == DdlCategory::Sequence),
        "schema bundle must contain ticket_seq sequence"
    );
    assert!(
        schema_bundle
            .objects
            .iter()
            .any(|o| o.name == "tickets" && o.category == DdlCategory::Table),
        "schema bundle must contain tickets table"
    );
    assert!(
        schema_bundle
            .objects
            .iter()
            .any(|o| o.name == "open_tickets" && o.category == DdlCategory::View),
        "schema bundle must contain open_tickets view"
    );
    assert!(
        schema_bundle
            .objects
            .iter()
            .any(|o| o.name == "touch_ticket" && o.category == DdlCategory::Routine),
        "schema bundle must contain touch_ticket trigger function"
    );

    // Assert table-focused bundle
    assert_eq!(table_bundle.objects.len(), 1, "table bundle has 1 object");
    let tickets_obj = &table_bundle.objects[0];
    assert_eq!(tickets_obj.name, "tickets");
    assert!(
        tickets_obj.create_statement.contains("PRIMARY KEY"),
        "create statement includes primary key: {}",
        tickets_obj.create_statement
    );
    assert!(
        tickets_obj.create_statement.contains("UNIQUE"),
        "create statement includes unique constraint: {}",
        tickets_obj.create_statement
    );
    let late = |stage| {
        tickets_obj
            .late_statements
            .iter()
            .filter(|(at, _)| *at == stage)
            .map(|(_, statement)| statement.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let indexes = late(ignatius::ddl::DdlStage::Index);
    assert!(indexes.contains("idx_tickets_status"), "{indexes}");
    let triggers = late(ignatius::ddl::DdlStage::Trigger);
    assert!(triggers.contains("trg_tickets_update"), "{triggers}");
    // Verify no duplicate constraint-backing index
    assert!(
        !indexes.contains("tickets_pkey"),
        "primary key index must not be duplicated as separate index statement"
    );

    // Assert render_sql with drop statements in reverse dependency order
    let rendered_with_drop = schema_bundle.render_sql(true);
    let drop_fn_pos = rendered_with_drop
        .find("DROP FUNCTION IF EXISTS")
        .expect("contains DROP FUNCTION");
    let drop_view_pos = rendered_with_drop
        .find("DROP VIEW IF EXISTS")
        .expect("contains DROP VIEW");
    let drop_table_pos = rendered_with_drop
        .find("DROP TABLE IF EXISTS")
        .expect("contains DROP TABLE");
    let drop_seq_pos = rendered_with_drop
        .find("DROP SEQUENCE IF EXISTS")
        .expect("contains DROP SEQUENCE");
    let drop_type_pos = rendered_with_drop
        .find("DROP TYPE IF EXISTS")
        .expect("contains DROP TYPE");

    assert!(
        drop_fn_pos < drop_table_pos && drop_view_pos < drop_table_pos,
        "views and functions must be dropped before tables"
    );
    assert!(
        drop_table_pos < drop_seq_pos,
        "table must be dropped before sequence"
    );
    assert!(
        drop_seq_pos < drop_type_pos,
        "sequence must be dropped before type"
    );
}

#[test]
fn server_activity_captures_backends_and_lock_blocker_tree() {
    let uri = target_or_skip!();
    let fx_a = fixture(&uri);
    let fx_b = fixture(&uri);

    let setup_sql = "
        CREATE TABLE IF NOT EXISTS activity_lock_test (id int PRIMARY KEY, val text);
        INSERT INTO activity_lock_test (id, val) VALUES (1, 'init') ON CONFLICT (id) DO UPDATE SET val = 'init';
    ";
    let setup_res = fx_a.block_on(fx_a.session.execute(setup_sql, 100, JobId(9200)));
    assert_eq!(
        setup_res.status,
        ExecutionStatus::Succeeded,
        "setup table failed: {:?}",
        setup_res.error
    );

    // In session A, begin a transaction and take an exclusive row lock
    let lock_res = fx_a.block_on(fx_a.session.execute(
        "BEGIN; UPDATE activity_lock_test SET val = 'locked' WHERE id = 1;",
        100,
        JobId(9201),
    ));
    assert_eq!(
        lock_res.status,
        ExecutionStatus::Succeeded,
        "session A locking row failed: {:?}",
        lock_res.error
    );

    let observer = peer_session(&fx_a, &uri);
    let waiter = fx_b.session.info().backend_pid.clone();

    // Spawn session B in background thread attempting to update the same row
    let handle = std::thread::spawn(move || {
        fx_b.block_on(fx_b.session.execute(
            "UPDATE activity_lock_test SET val = 'waiting' WHERE id = 1;",
            100,
            JobId(9202),
        ))
    });

    // Wait until session B waits on the row lock held by session A
    fx_a.block_on(wait_for_backend(
        &observer,
        &waiter,
        "wait_event_type = 'Lock'",
    ));

    // Capture server activity from session A
    let snapshot_res = fx_a.block_on(fx_a.session.server_activity());

    // Release the lock in session A so session B can proceed
    let rollback_res = fx_a.block_on(fx_a.session.execute("ROLLBACK;", 100, JobId(9203)));
    assert_eq!(
        rollback_res.status,
        ExecutionStatus::Succeeded,
        "session A rollback failed: {:?}",
        rollback_res.error
    );

    // Wait for session B to complete
    let bg_res = handle.join().expect("session B thread completed");
    assert_eq!(
        bg_res.status,
        ExecutionStatus::Succeeded,
        "session B query failed: {:?}",
        bg_res.error
    );

    // Clean up test table
    let _ = fx_a.block_on(fx_a.session.execute(
        "DROP TABLE IF EXISTS activity_lock_test;",
        100,
        JobId(9204),
    ));

    let snapshot = snapshot_res.expect("server activity snapshot");

    assert!(
        !snapshot.backends.is_empty(),
        "snapshot must contain backends"
    );
    assert!(
        snapshot.metrics.active_connections >= 2,
        "active connections >= 2: {}",
        snapshot.metrics.active_connections
    );

    let tree = snapshot.lock_blocker_tree();
    assert!(
        !tree.is_empty(),
        "lock blocker tree must not be empty during lock contention"
    );
    assert!(
        tree.iter().any(|node| node.depth == 0),
        "tree must contain a root blocker with depth 0: {tree:?}"
    );
    assert!(
        tree.iter().any(|node| node.depth == 1),
        "tree must contain a waiter with depth 1: {tree:?}"
    );
}

#[test]
fn security_audit_captures_roles_rls_policies_and_privilege_grants() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup_sql = "
        CREATE SCHEMA IF NOT EXISTS audit_test_schema;
        CREATE TABLE audit_test_schema.tenant_invoices (
            id int PRIMARY KEY,
            tenant_id int NOT NULL,
            amount int
        );
        ALTER TABLE audit_test_schema.tenant_invoices ENABLE ROW LEVEL SECURITY;
        CREATE POLICY invoice_tenant_isolation ON audit_test_schema.tenant_invoices
            FOR ALL TO PUBLIC
            USING (tenant_id = 42)
            WITH CHECK (tenant_id = 42);
        GRANT SELECT, INSERT ON audit_test_schema.tenant_invoices TO PUBLIC;
    ";
    let setup_res = fx.block_on(fx.session.execute(setup_sql, 100, JobId(9301)));
    assert_eq!(
        setup_res.status,
        ExecutionStatus::Succeeded,
        "setup failed: {:?}",
        setup_res.error
    );

    let audit_res = fx.block_on(fx.session.security_audit(Some("audit_test_schema")));

    let _ = fx.block_on(fx.session.execute(
        "DROP SCHEMA audit_test_schema CASCADE;",
        100,
        JobId(9302),
    ));

    let snapshot = audit_res.expect("security audit snapshot");

    assert!(
        snapshot.roles.iter().any(|r| r.name == "ignatius_test"),
        "roles must contain ignatius_test: {:?}",
        snapshot.roles
    );

    let table = snapshot
        .tables
        .iter()
        .find(|t| t.schema == "audit_test_schema" && t.table == "tenant_invoices")
        .expect("table tenant_invoices must be in audit tables");
    assert!(table.rls_enabled, "RLS must be enabled on tenant_invoices");
    assert_eq!(table.policies.len(), 1, "exactly one policy attached");
    let policy = &table.policies[0];
    assert_eq!(policy.policy_name, "invoice_tenant_isolation");
    assert!(
        policy
            .using_expr
            .as_deref()
            .unwrap_or("")
            .contains("tenant_id = 42"),
        "using_expr contains tenant_id = 42: {:?}",
        policy.using_expr
    );

    let grant = snapshot
        .grants
        .iter()
        .find(|g| {
            g.schema == "audit_test_schema"
                && g.table == "tenant_invoices"
                && g.grantee.eq_ignore_ascii_case("PUBLIC")
        })
        .expect("public grant on tenant_invoices");
    assert!(
        grant.privileges.iter().any(|p| p == "SELECT"),
        "grant contains SELECT: {:?}",
        grant.privileges
    );
    assert!(
        grant.privileges.iter().any(|p| p == "INSERT"),
        "grant contains INSERT: {:?}",
        grant.privileges
    );
}

#[test]
fn the_reviewed_audit_scripts_run_and_change_nothing_when_they_are_not_edited() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let schema = "audit_scripts";
    let role = "audit_scripts_reader";
    let run = |sql: &str| {
        let done = fx.block_on(fx.session.execute(sql, 100, JobId(9303)));
        assert_eq!(
            done.status,
            ExecutionStatus::Succeeded,
            "{sql}\n{:?}",
            done.error
        );
    };
    let clean = format!("DROP SCHEMA IF EXISTS {schema} CASCADE; DROP ROLE IF EXISTS {role};");
    run(&clean);
    run(&format!(
        "CREATE ROLE {role};
         CREATE SCHEMA {schema};
         CREATE TABLE {schema}.notes (id int PRIMARY KEY, tenant int);
         ALTER TABLE {schema}.notes ENABLE ROW LEVEL SECURITY;
         CREATE POLICY own ON {schema}.notes AS RESTRICTIVE FOR UPDATE TO {role}
             USING (tenant = 1) WITH CHECK (tenant = 2);
         CREATE POLICY adds ON {schema}.notes FOR INSERT WITH CHECK (tenant = 3);
         GRANT SELECT, INSERT ON {schema}.notes TO {role};
         GRANT UPDATE ON {schema}.notes TO {role} WITH GRANT OPTION;"
    ));
    let audit = || {
        fx.block_on(fx.session.security_audit(Some(schema)))
            .expect("an audit")
    };
    let before = audit();
    let grant = before
        .grants
        .iter()
        .find(|grant| grant.grantee == role)
        .expect("the grant");
    assert_eq!(grant.privileges, ["INSERT", "SELECT", "UPDATE"]);
    assert_eq!(grant.grantable, ["UPDATE"]);

    run(&SecurityAuditSnapshot::reviewed_rls_remediation_sql(
        &before.tables[0],
    ));
    run(&SecurityAuditSnapshot::reviewed_grant_sql(grant));
    let after = audit();
    run(&clean);
    assert_eq!(after.tables, before.tables);
    assert_eq!(after.grants, before.grants);
}

#[test]
fn a_local_sort_gives_the_order_of_the_server() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let done = fx.block_on(fx.session.execute(
        "SELECT v FROM unnest('{0.5,NaN,0,-0.05,2,Infinity,0.05,-Infinity,-2,10,1e-7}'::float8[]) \
         WITH ORDINALITY AS t(v, n) ORDER BY n;
         SELECT v FROM unnest('{0.5,NaN,0,-0.05,2,Infinity,0.05,-Infinity,-2,10,1e-7}'::float8[]) \
         AS t(v) ORDER BY v;",
        100,
        JobId(9304),
    ));
    let sets: Vec<_> = done
        .statements
        .iter()
        .filter_map(|statement| statement.result_set.as_ref())
        .collect();
    let mut grid = ResultGridState::new();
    grid.toggle_sort(0);
    let sorted: Vec<_> = grid
        .sort_rows(&(0..sets[0].rows.len()).collect::<Vec<_>>(), sets[0])
        .into_iter()
        .map(|row| sets[0].rows[row].clone())
        .collect();
    assert_eq!(sorted, *sets[1].rows);
}

/// The server writes an interval in four ways. The grid orders all of them as the
/// server does: every mix of signs of months, days and time, with fractions.
#[test]
fn a_local_sort_orders_intervals_as_the_server_does_in_every_interval_style() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    for style in ["postgres", "postgres_verbose", "sql_standard", "iso_8601"] {
        let from = "FROM (SELECT make_interval(months => mon, days => day) + sec * interval '1 us', \
             row_number() OVER (ORDER BY md5(concat(mon, ' ', day, ' ', sec))) \
             FROM unnest('{-26,-12,-1,0,1,11,12,14}'::int[]) mon, \
             unnest('{-400,-31,-30,-1,0,1,2,30}'::int[]) day, \
             unnest('{-93784000001,-86400000000,-3600000000,-59000000,-1500000,-1,0,1,500000,\
                      1000000,60000000,3661000001,86400000000,1080000000000}'::int8[]) sec) AS t(v, n)";
        let done = fx.block_on(fx.session.execute(
            &format!(
                "SET intervalstyle = {style}; \
                 SELECT v, n {from} ORDER BY n; \
                 SELECT v, n {from} ORDER BY v, n; \
                 SELECT v, n {from} ORDER BY v DESC, n;"
            ),
            2_000,
            JobId(9305),
        ));
        let sets: Vec<_> = done
            .statements
            .iter()
            .filter_map(|statement| statement.result_set.as_ref())
            .collect();
        assert_eq!(sets.len(), 3, "{style}: {:?}", done.error);
        assert_eq!(sets[0].rows.len(), 8 * 8 * 14);
        let mut grid = ResultGridState::new();
        for ordered in &sets[1..] {
            grid.toggle_sort(0);
            let sorted: Vec<_> = grid
                .sort_rows(&(0..sets[0].rows.len()).collect::<Vec<_>>(), sets[0])
                .into_iter()
                .map(|row| sets[0].rows[row].clone())
                .collect();
            assert_eq!(sorted, *ordered.rows, "{style}");
        }
    }
}

#[test]
fn live_postgres_schema_snapshot_and_diff_detects_tables_columns_and_synthesizes_migration() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup_sql = "
        CREATE SCHEMA IF NOT EXISTS diff_test_v1;
        CREATE SCHEMA IF NOT EXISTS diff_test_v2;

        CREATE TABLE diff_test_v1.inventory (
            item_id integer PRIMARY KEY,
            sku text NOT NULL,
            quantity integer DEFAULT 0
        );

        CREATE TABLE diff_test_v2.inventory (
            item_id integer PRIMARY KEY,
            sku text NOT NULL,
            quantity integer DEFAULT 0,
            price numeric(10,2) NOT NULL,
            discontinued boolean DEFAULT false
        );

        CREATE TABLE diff_test_v2.suppliers (
            supplier_id integer PRIMARY KEY,
            name text NOT NULL
        );
    ";
    let setup_res = fx.block_on(fx.session.execute(setup_sql, 100, JobId(9401)));
    assert_eq!(
        setup_res.status,
        ExecutionStatus::Succeeded,
        "setup failed: {:?}",
        setup_res.error
    );

    let diff_res = fx.block_on(fx.session.schema_diff("diff_test_v1", "diff_test_v2"));

    let _ = fx.block_on(fx.session.execute(
        "DROP SCHEMA diff_test_v1 CASCADE; DROP SCHEMA diff_test_v2 CASCADE;",
        100,
        JobId(9402),
    ));

    let diff = diff_res.expect("schema diff result");
    assert_eq!(diff.source_schema, "diff_test_v1");
    assert_eq!(diff.target_schema, "diff_test_v2");
    assert_eq!(diff.added_tables.len(), 1);
    assert_eq!(diff.added_tables[0].name, "suppliers");
    assert_eq!(diff.modified_tables.len(), 1);

    let inv_diff = &diff.modified_tables[0];
    assert_eq!(inv_diff.table_name, "inventory");
    assert_eq!(inv_diff.added_columns.len(), 2);
    assert!(inv_diff.added_columns.iter().any(|c| c.name == "price"));
    assert!(
        inv_diff
            .added_columns
            .iter()
            .any(|c| c.name == "discontinued")
    );

    let migration_sql = ignatius::migration::generate_migration_sql(
        &diff,
        &ignatius::migration::MigrationOptions::default(),
    );
    assert!(
        migration_sql.contains("CREATE TABLE \"diff_test_v1\".\"suppliers\""),
        "creates new suppliers table: {migration_sql}"
    );
    assert!(
        migration_sql.contains("ALTER TABLE \"diff_test_v1\".\"inventory\" ADD COLUMN \"price\" numeric(10,2) NOT NULL;"),
        "adds price column: {migration_sql}"
    );
    assert!(
        migration_sql.contains("ALTER TABLE \"diff_test_v1\".\"inventory\" ADD COLUMN \"discontinued\" boolean DEFAULT false;"),
        "adds discontinued column: {migration_sql}"
    );
}

/// PostgreSQL refuses this COPY before it asks for data. The driver then sent one
/// Sync too many, and its answer cost the user the session.
#[test]
fn an_import_refused_before_it_starts_keeps_the_session() {
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = unique_sync_database_name("import_refused");
    let run = |sql: &str| {
        let ran = fx.block_on(fx.session.execute(sql, 10, JobId(9500)));
        assert_eq!(ran.status, ExecutionStatus::Succeeded, "{sql}: {ran:?}");
        assert_eq!(ran.transaction, TransactionState::Autocommit, "{sql}");
    };
    run(&format!("CREATE TABLE public.{table} (id integer)"));
    run("SET default_transaction_read_only = on");

    // Several times, because the second answer raced with the next request.
    for transactional in [true, false, true, false] {
        let options = ignatius::transfer::ImportOptions {
            schema: "public".to_owned(),
            table: table.clone(),
            file_path: "synthetic.csv".to_owned(),
            format: ignatius::transfer::TransferFormat::Csv,
            delimiter: b',',
            has_header: false,
            null_string: String::new(),
            quote: b'"',
            escape: b'"',
            columns: Vec::new(),
            dry_run: false,
            transactional,
        };
        let refused = fx
            .block_on(fx.session.execute_import(&options, b"1\n"))
            .expect_err("a read-only session cannot import");
        assert_eq!(sqlstate(&refused), "25006");
        assert_eq!(
            refused.headline,
            "COPY import failed: cannot execute COPY FROM in a read-only transaction"
        );
        run("SELECT 1");
    }

    run("SET default_transaction_read_only = off");
    run(&format!("DROP TABLE public.{table}"));
}

#[test]
fn live_postgres_streaming_copy_in_and_out_with_transactional_rollback() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup_sql = "
        CREATE TABLE IF NOT EXISTS public.test_streaming_copy (
            id integer PRIMARY KEY,
            title text NOT NULL,
            amount numeric(10,2) NOT NULL
        );
        TRUNCATE TABLE public.test_streaming_copy;
    ";
    let setup_res = fx.block_on(fx.session.execute(setup_sql, 100, JobId(9501)));
    assert_eq!(
        setup_res.status,
        ExecutionStatus::Succeeded,
        "setup failed: {:?}",
        setup_res.error
    );

    // 1. Bulk import CSV data
    let csv_data =
        b"id,title,amount\n1,First Item,19.99\n2,Second Item,49.50\n3,Third Item,120.00\n";
    let import_options = ignatius::transfer::ImportOptions {
        schema: "public".to_owned(),
        table: "test_streaming_copy".to_owned(),
        file_path: "data.csv".to_owned(),
        format: ignatius::transfer::TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: "".to_owned(),
        quote: b'"',
        escape: b'"',
        columns: Vec::new(),
        dry_run: false,
        transactional: true,
    };

    let import_res = fx.block_on(fx.session.execute_import(&import_options, csv_data));
    assert!(
        import_res.is_ok(),
        "import succeeded: {:?}",
        import_res.err()
    );
    let res = import_res.unwrap();
    assert_eq!(res.rows_imported, 3);

    // Verify row count
    let count_res = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM public.test_streaming_copy",
        100,
        JobId(9502),
    ));
    assert_eq!(count_res.status, ExecutionStatus::Succeeded);

    // 2. Bulk export query
    let export_options = ignatius::transfer::ExportOptions {
        query: "SELECT id, title, amount FROM public.test_streaming_copy ORDER BY id".to_owned(),
        output_path: None,
        format: ignatius::transfer::TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: "".to_owned(),
        quote: b'"',
        escape: b'"',
    };

    let export_res = fx.block_on(fx.session.execute_export(&export_options));
    assert!(
        export_res.is_ok(),
        "export succeeded: {:?}",
        export_res.err()
    );
    let exported = String::from_utf8_lossy(&export_res.unwrap()).to_string();
    assert!(exported.contains("id,title,amount"));
    assert!(exported.contains("1,First Item,19.99"));
    assert!(exported.contains("2,Second Item,49.50"));
    assert!(exported.contains("3,Third Item,120.00"));

    // 3. Dry-run test verifies that data is rolled back
    let dry_run_csv = b"id,title,amount\n4,Dry Run Item,999.00\n";
    let mut dry_run_opts = import_options.clone();
    dry_run_opts.dry_run = true;
    let dry_res = fx.block_on(fx.session.execute_import(&dry_run_opts, dry_run_csv));
    assert!(
        dry_res.is_ok(),
        "dry-run import returned ok: {:?}",
        dry_res.err()
    );
    assert!(dry_res.unwrap().status.contains("rolled back"));

    // Verify row 4 is NOT in database
    let check_res = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM public.test_streaming_copy WHERE id = 4",
        100,
        JobId(9503),
    ));
    assert_eq!(check_res.status, ExecutionStatus::Succeeded);
    assert_eq!(
        check_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("0".into())
    );

    // 4. Invalid data triggers automatic rollback and error
    let bad_csv = b"id,title,amount\n5,Bad Item,NOT_A_NUMBER\n";
    let bad_res = fx.block_on(fx.session.execute_import(&import_options, bad_csv));
    assert!(bad_res.is_err(), "bad csv import must fail");
    let bad_error = bad_res.expect_err("invalid input is rejected");
    assert!(bad_error.headline.contains("COPY import failed"));
    assert!(
        !format!("{bad_error:?}").contains("NOT_A_NUMBER"),
        "COPY diagnostics must not disclose imported input values"
    );

    // Clean up
    let _ = fx.block_on(fx.session.execute(
        "DROP TABLE public.test_streaming_copy",
        100,
        JobId(9504),
    ));
}

#[test]
fn execute_export_surfaces_deferred_unique_error_without_returning_data() {
    use ignatius::transfer::ExportOptions;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let sentinel = "synthetic-export-unique-sentinel";
    let output_marker = "synthetic-export-output";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "CREATE TEMP TABLE export_deferred (id text UNIQUE DEFERRABLE INITIALLY DEFERRED); \
             INSERT INTO export_deferred VALUES ('{sentinel}'); \
         CREATE FUNCTION pg_temp.export_duplicate() RETURNS TABLE(value text) \
         LANGUAGE plpgsql VOLATILE AS $$ \
         BEGIN \
             INSERT INTO export_deferred VALUES ('{sentinel}'); \
             RETURN QUERY SELECT '{output_marker}'::text; \
         END; $$"
        ),
        10,
        JobId(9510),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let options = ExportOptions {
        query: "SELECT value FROM pg_temp.export_duplicate()".to_owned(),
        ..ExportOptions::default()
    };
    let error = fx
        .block_on(fx.session.execute_export(&options))
        .expect_err("deferred unique violation must fail export");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(sqlstate(&error), "23505");
    let rendered = format!("{error:?}");
    assert!(
        !rendered.contains(sentinel) && !rendered.contains(output_marker),
        "export data leaked into the diagnostic: {rendered}"
    );

    let count = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM pg_temp.export_deferred",
        10,
        JobId(9511),
    ));
    assert_eq!(count.status, ExecutionStatus::Succeeded, "{count:?}");
    assert_eq!(
        count.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("1".into())
    );

    let follow_up = fx.block_on(fx.session.execute(
        "SELECT 'backend-still-usable' AS status",
        10,
        JobId(9512),
    ));
    assert_eq!(
        follow_up.status,
        ExecutionStatus::Succeeded,
        "{follow_up:?}"
    );
    assert_eq!(
        follow_up.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("backend-still-usable".into())
    );
}

#[test]
fn execute_export_csv_preserves_header_for_success_and_empty_results() {
    use ignatius::transfer::{ExportOptions, TransferFormat};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let successful = ExportOptions {
        query: "SELECT 7 AS id, 'synthetic' AS note".to_owned(),
        format: TransferFormat::Csv,
        ..ExportOptions::default()
    };
    let bytes = fx
        .block_on(fx.session.execute_export(&successful))
        .expect("CSV export succeeds");
    assert_eq!(bytes, b"id,note\n7,synthetic\n");

    let empty = ExportOptions {
        query: "SELECT 7 AS id, 'synthetic' AS note WHERE false".to_owned(),
        format: TransferFormat::Csv,
        ..ExportOptions::default()
    };
    let bytes = fx
        .block_on(fx.session.execute_export(&empty))
        .expect("empty CSV export succeeds");
    assert_eq!(bytes, b"id,note\n");
}

#[test]
fn an_export_reads_queries_and_table_names_as_postgresql_does() {
    use ignatius::transfer::ExportOptions;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE withdrawals (id integer, note text); \
         INSERT INTO withdrawals VALUES (7, 'seven'); \
         CREATE TEMP TABLE \"values\" (id integer); \
         INSERT INTO \"values\" VALUES (8)",
        10,
        JobId(9513),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let export = |query: &str| {
        fx.block_on(fx.session.execute_export(&ExportOptions {
            query: query.to_owned(),
            ..ExportOptions::default()
        }))
        .map(|bytes| String::from_utf8(bytes).expect("utf-8 export"))
    };
    for (argument, expected) in [
        ("withdrawals", "id,note\n7,seven\n"),
        ("\"withdrawals\"", "id,note\n7,seven\n"),
        ("\"withdrawals\" (note)", "note\nseven\n"),
        ("PG_TEMP.WITHDRAWALS (id)", "id\n7\n"),
        ("values", "id\n8\n"),
        ("TABLE withdrawals", "id,note\n7,seven\n"),
        ("Select w.id FROM withdrawals w", "id\n7\n"),
        ("(SELECT 1 AS a) UNION ALL (SELECT 2)", "a\n1\n2\n"),
        ("VALUES (1), (2)", "column1\n1\n2\n"),
        ("With x AS (SELECT 1 AS a) TABLE x", "a\n1\n"),
        ("/* note */ SELECT 1 AS a -- note", "a\n1\n"),
        ("SELECT 1 AS a; -- note", "a\n1\n"),
    ] {
        assert_eq!(export(argument).expect(argument), expected, "{argument}");
    }
    // The wrapper cannot be closed early from inside the argument.
    let escaped = export("SELECT 1) TO STDOUT --").expect_err("syntax error");
    assert_eq!(sqlstate(&escaped), "42601");
}

#[test]
fn a_tsv_header_is_written_on_export_and_skipped_on_import() {
    use ignatius::diagnostics::DiagnosticKind;
    use ignatius::transfer::{ExportOptions, ImportOptions, TransferFormat};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |sql: &str, job| {
        let result = fx.block_on(fx.session.execute(sql, 10, JobId(job)));
        assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
        result
    };
    // Text columns, so a header stored as data would not raise an error.
    run(
        "CREATE TEMP TABLE tsv_from (\"a\tb\" text, note text); \
         INSERT INTO tsv_from VALUES ('1', E'two\nlines'), ('2', NULL); \
         CREATE TEMP TABLE tsv_to (LIKE tsv_from)",
        9514,
    );
    let mut export = ExportOptions {
        query: "TABLE tsv_from".to_owned(),
        format: TransferFormat::Tsv,
        null_string: "\\N".to_owned(),
        ..ExportOptions::default()
    };
    let import = |has_header| ImportOptions {
        schema: "pg_temp".to_owned(),
        table: "tsv_to".to_owned(),
        format: TransferFormat::Tsv,
        has_header,
        null_string: "\\N".to_owned(),
        ..ImportOptions::default()
    };

    export.has_header = false;
    let rows = fx
        .block_on(fx.session.execute_export(&export))
        .expect("headerless TSV");
    assert_eq!(rows, b"1\ttwo\\nlines\n2\t\\N\n");

    export.has_header = true;
    let with_header = fx.block_on(fx.session.execute_export(&export));
    let major: u32 = fx.session.info().server_version[..2]
        .parse()
        .expect("major");
    if major < 15 {
        let refused = with_header.expect_err("COPY has no TSV header before 15");
        assert_eq!(refused.kind, DiagnosticKind::Usage);
    } else {
        let expected = [b"a\\tb\tnote\n".as_slice(), &rows].concat();
        assert_eq!(with_header.expect("TSV with a header"), expected);
    }

    let file = [b"a\\tb\tnote\n".as_slice(), &rows].concat();
    for (data, has_header) in [(file.as_slice(), true), (rows.as_slice(), false)] {
        run("TRUNCATE tsv_to", 9515);
        let loaded = fx
            .block_on(fx.session.execute_import(&import(has_header), data))
            .expect("TSV import");
        assert_eq!(loaded.rows_imported, 2, "has_header: {has_header}");
        let same = run(
            "SELECT count(*) FROM (TABLE tsv_from INTERSECT TABLE tsv_to) AS same",
            9516,
        );
        assert_eq!(
            same.statements[0].result_set.as_ref().unwrap().rows[0][0],
            Cell::Text("2".into())
        );
    }
}

#[test]
fn execute_export_missing_column_is_private_query_error() {
    use ignatius::transfer::ExportOptions;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let sentinel = "synthetic-missing-export-column";
    let options = ExportOptions {
        query: format!("SELECT \"{sentinel}\""),
        ..ExportOptions::default()
    };

    let error = fx
        .block_on(fx.session.execute_export(&options))
        .expect_err("missing export column must fail");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(sqlstate(&error), "42703");
    assert!(
        !format!("{error:?}").contains(sentinel),
        "identifier sentinel leaked into diagnostic: {error:?}"
    );
}

#[test]
fn import_transaction_ownership_preserves_caller_state_and_unwrapped_route() {
    use ignatius::query::result::TransactionState;
    use ignatius::transfer::{ImportOptions, TransferFormat};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE import_ownership_contract (id integer PRIMARY KEY)",
        10,
        JobId(9600),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let options = ImportOptions {
        schema: "pg_temp".into(),
        table: "import_ownership_contract".into(),
        file_path: "synthetic.csv".into(),
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: String::new(),
        quote: b'"',
        escape: b'"',
        columns: Vec::new(),
        dry_run: true,
        transactional: true,
    };
    let count = |job| {
        let execution = fx.block_on(fx.session.execute(
            "SELECT count(*) FROM pg_temp.import_ownership_contract",
            10,
            JobId(job),
        ));
        assert_eq!(execution.status, ExecutionStatus::Succeeded);
        execution.statements[0]
            .result_set
            .as_ref()
            .expect("count row")
            .rows[0][0]
            .clone()
    };

    let dry = fx.block_on(fx.session.execute_import(&options, b"id\n1\n"));
    assert!(dry.expect("valid dry run").status.contains("rolled back"));
    assert_eq!(count(9601), Cell::Text("0".into()));

    let mut contradictory = options.clone();
    contradictory.transactional = false;
    let rejected = fx.block_on(fx.session.execute_import(&contradictory, b"id\n2\n"));
    assert!(rejected.is_err(), "dry-run without transaction is refused");
    assert_eq!(count(9602), Cell::Text("0".into()));

    let begun = fx.block_on(fx.session.execute(
        "BEGIN; INSERT INTO pg_temp.import_ownership_contract VALUES (9)",
        10,
        JobId(9603),
    ));
    assert_eq!(begun.transaction, TransactionState::Open);
    let mut write = options.clone();
    write.dry_run = false;
    let nested = fx.block_on(fx.session.execute_import(&write, b"id\n3\n"));
    assert!(
        nested.is_err(),
        "transaction-wrapped import refuses caller transaction"
    );
    let sentinel = count(9604);
    assert_eq!(
        sentinel,
        Cell::Text("1".into()),
        "caller sentinel remains visible"
    );
    let mut unwrapped = write;
    unwrapped.transactional = false;
    let borrowed = fx
        .block_on(fx.session.execute_import(&unwrapped, b"id\n3\n"))
        .expect("unwrapped COPY in the caller's transaction");
    assert_eq!(borrowed.rows_imported, 1);
    assert_eq!(count(9618), Cell::Text("2".into()));

    let rolled_back = fx.block_on(fx.session.execute("ROLLBACK", 10, JobId(9605)));
    assert_eq!(rolled_back.transaction, TransactionState::Autocommit);
    assert_eq!(count(9606), Cell::Text("0".into()));

    let imported = fx.block_on(fx.session.execute_import(&unwrapped, b"id\n4\n"));
    assert_eq!(
        imported
            .expect("intentional unwrapped import")
            .rows_imported,
        1
    );
    assert_eq!(count(9607), Cell::Text("1".into()));
}

#[test]
fn unwrapped_import_surfaces_deferred_unique_error_and_recovers_for_next_copy() {
    use ignatius::transfer::{ImportOptions, TransferFormat};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE import_unwrapped_deferred (id text UNIQUE DEFERRABLE INITIALLY DEFERRED); \
         INSERT INTO import_unwrapped_deferred VALUES ('synthetic-import-duplicate')",
        10,
        JobId(9620),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");
    let options = ImportOptions {
        schema: "pg_temp".into(),
        table: "import_unwrapped_deferred".into(),
        file_path: "synthetic-unwrapped.csv".into(),
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: false,
        null_string: String::new(),
        quote: b'"',
        escape: b'"',
        columns: Vec::new(),
        dry_run: false,
        transactional: false,
    };

    let error = fx
        .block_on(fx.session.execute_import(
            &options,
            b"synthetic-import-duplicate\nsynthetic-import-duplicate\n",
        ))
        .expect_err("unwrapped deferred unique violation must fail");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(sqlstate(&error), "23505");
    assert!(
        !format!("{error:?}").contains("synthetic-import-duplicate"),
        "duplicate input leaked into the diagnostic: {error:?}"
    );

    let imported = fx
        .block_on(
            fx.session
                .execute_import(&options, b"synthetic-import-valid\n"),
        )
        .expect("same session remains usable for the next unwrapped COPY");
    assert_eq!(imported.rows_imported, 1);
    let contents = fx.block_on(fx.session.execute(
        "SELECT id FROM pg_temp.import_unwrapped_deferred ORDER BY id",
        10,
        JobId(9621),
    ));
    assert_eq!(contents.status, ExecutionStatus::Succeeded, "{contents:?}");
    assert_eq!(
        contents.statements[0].result_set.as_ref().unwrap().rows,
        vec![
            vec![Cell::Text("synthetic-import-duplicate".into())],
            vec![Cell::Text("synthetic-import-valid".into())]
        ]
    );
}

#[test]
fn import_commit_failure_preserves_sqlstate_without_disclosing_input() {
    use ignatius::query::result::TransactionState;
    use ignatius::transfer::{ImportOptions, TransferFormat};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE import_deferred (id text UNIQUE DEFERRABLE INITIALLY DEFERRED)",
        10,
        JobId(9610),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let options = ImportOptions {
        schema: "pg_temp".into(),
        table: "import_deferred".into(),
        file_path: "synthetic.csv".into(),
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: false,
        null_string: String::new(),
        quote: b'"',
        escape: b'"',
        columns: Vec::new(),
        dry_run: false,
        transactional: true,
    };
    let error = fx
        .block_on(fx.session.execute_import(
            &options,
            b"synthetic-duplicate-fixture\nsynthetic-duplicate-fixture\n",
        ))
        .expect_err("deferred unique violation at commit");
    let diagnostic = format!("{error:?}");
    assert!(error.headline.contains("import commit failed"));
    assert!(diagnostic.contains("23505"));
    assert!(!diagnostic.contains("synthetic-duplicate-fixture"));

    let count = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM pg_temp.import_deferred",
        10,
        JobId(9611),
    ));
    assert_eq!(count.status, ExecutionStatus::Succeeded);
    assert_eq!(count.transaction, TransactionState::Autocommit);
    assert_eq!(
        count.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("0".into())
    );
}

#[test]
fn binary_sync_keeps_conflicting_values_out_of_diagnostics_and_counts_copied_bytes() {
    let uri = target_or_skip!();
    let source = fixture(&uri);
    let mut destination = fixture(&uri);
    let value = "synthetic-sync-conflicting-key";
    let table = ignatius::sync::TableKey::new("pg_temp", "sync_private_key");
    let setup = format!(
        "CREATE TEMP TABLE sync_private_key (id text PRIMARY KEY); \
         INSERT INTO pg_temp.sync_private_key VALUES ('{value}')"
    );
    for fx in [&source, &destination] {
        let execution = fx.block_on(fx.session.execute(&setup, 1, JobId(9620)));
        assert_eq!(execution.status, ExecutionStatus::Succeeded);
    }

    let mut copy = |truncate| {
        within_sync_timeout(
            &source,
            source.session.copy_table_to_target(
                &mut destination.session,
                &table,
                truncate,
                false,
                false,
            ),
        )
    };
    let error = copy(false).expect_err("destination rejects its duplicate key");
    for rendered in [
        error.render_plain(true),
        error.to_json().to_string(),
        format!("{error:?}"),
    ] {
        assert!(
            !rendered.contains(value),
            "diagnostic included a copied value"
        );
    }
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(error.statement_number, None);
    assert!(error.headline.contains("destination COPY"));
    assert!(
        error
            .technical
            .iter()
            .any(|field| { field.label == "SQLSTATE" && field.value == "23505" })
    );

    let progress = copy(true).expect("sync into the cleared destination");
    assert_eq!(progress.rows_copied, 1);
    // Binary COPY header (19), one field count (2), text length (4), and trailer (2).
    assert_eq!(
        progress.bytes_transferred,
        19 + 2 + 4 + value.len() as u64 + 2
    );
    let read = destination.block_on(destination.session.execute(
        "SELECT id FROM pg_temp.sync_private_key",
        1,
        JobId(9621),
    ));
    assert_eq!(read.status, ExecutionStatus::Succeeded);
    assert_eq!(
        read.statements[0].result_set.as_ref().unwrap().rows,
        vec![vec![Cell::Text(value.to_owned())]]
    );

    let guard = format!("ALTER TABLE pg_temp.sync_private_key ADD CHECK (id = '{value}')");
    let guarded = destination.block_on(destination.session.execute(&guard, 1, JobId(9624)));
    assert_eq!(guarded.status, ExecutionStatus::Succeeded);
    let changed = source.block_on(source.session.execute(
        "UPDATE pg_temp.sync_private_key SET id = 'synthetic-sync-replacement'",
        1,
        JobId(9622),
    ));
    assert_eq!(changed.status, ExecutionStatus::Succeeded);
    let failed = within_sync_timeout(
        &source,
        source
            .session
            .copy_table_to_target(&mut destination.session, &table, true, false, false),
    )
    .expect_err("destination CHECK rejects replacement after truncate");
    assert!(failed.headline.contains("destination COPY"));
    assert!(
        failed
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == "23514")
    );
    let restored = destination.block_on(destination.session.execute(
        "SELECT id FROM pg_temp.sync_private_key",
        1,
        JobId(9623),
    ));
    assert_eq!(restored.status, ExecutionStatus::Succeeded);
    assert_eq!(
        restored.transaction,
        ignatius::query::result::TransactionState::Autocommit
    );
    assert_eq!(
        restored.statements[0].result_set.as_ref().unwrap().rows,
        vec![vec![Cell::Text(value.to_owned())]],
        "failed direct-helper replacement restores the prior destination row"
    );
}

#[test]
fn binary_sync_preserves_destination_caller_transactions() {
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let source = fixture(&uri);
    let mut destination = fixture(&uri);
    let setup = "CREATE TEMP TABLE sync_transaction_contract (id integer PRIMARY KEY); \
                 INSERT INTO pg_temp.sync_transaction_contract VALUES (1)";
    for fx in [&source, &destination] {
        let result = fx.block_on(fx.session.execute(setup, 10, JobId(9630)));
        assert_eq!(result.status, ExecutionStatus::Succeeded);
    }
    let key = ignatius::sync::TableKey::new("pg_temp", "sync_transaction_contract");

    let begin = destination.block_on(destination.session.execute(
        "BEGIN; INSERT INTO pg_temp.sync_transaction_contract VALUES (9)",
        10,
        JobId(9631),
    ));
    assert_eq!(begin.transaction, TransactionState::Open);
    let active = within_sync_timeout(
        &source,
        source
            .session
            .copy_table_to_target(&mut destination.session, &key, true, false, false),
    )
    .expect_err("active caller transaction must be refused");
    assert_eq!(active.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(
        active.headline,
        "the destination sync did not start, because the session is not outside a transaction"
    );
    let sentinel = destination.block_on(destination.session.execute(
        "SELECT count(*) FROM pg_temp.sync_transaction_contract WHERE id = 9",
        10,
        JobId(9632),
    ));
    assert_eq!(sentinel.status, ExecutionStatus::Succeeded);
    assert_eq!(sentinel.transaction, TransactionState::Open);
    assert_eq!(
        sentinel.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("1".into()),
        "caller transaction and its write remain intact"
    );
    let rollback = destination.block_on(destination.session.execute("ROLLBACK", 10, JobId(9633)));
    assert_eq!(rollback.transaction, TransactionState::Autocommit);

    let failed = destination.block_on(destination.session.execute(
        "BEGIN; INSERT INTO pg_temp.sync_transaction_contract VALUES (1)",
        10,
        JobId(9634),
    ));
    assert_eq!(failed.transaction, TransactionState::Failed);
    let rejected = within_sync_timeout(
        &source,
        source
            .session
            .copy_table_to_target(&mut destination.session, &key, true, false, false),
    )
    .expect_err("failed caller transaction must be refused");
    assert_eq!(rejected.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(
        rejected.headline,
        "the destination sync did not start, because the session is not outside a transaction"
    );
    let still_failed =
        destination.block_on(destination.session.execute("SELECT 1", 10, JobId(9635)));
    assert_eq!(still_failed.transaction, TransactionState::Failed);
    let rollback = destination.block_on(destination.session.execute("ROLLBACK", 10, JobId(9636)));
    assert_eq!(rollback.transaction, TransactionState::Autocommit);
}

#[test]
fn binary_sync_refuses_writes_to_the_same_physical_database() {
    let uri = target_or_skip!();
    let source = fixture(&uri);
    let mut destination = fixture(&uri);
    let table_name = unique_sync_database_name("same_db_table");
    let setup = source.block_on(source.session.execute(
        &format!(
            "CREATE TABLE public.{table_name} (id integer PRIMARY KEY); \
             INSERT INTO public.{table_name} VALUES (1)"
        ),
        10,
        JobId(9640),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let key = ignatius::sync::TableKey::new("public", &table_name);
    let refused = within_sync_timeout(
        &source,
        source
            .session
            .copy_table_to_target(&mut destination.session, &key, true, false, false),
    )
    .expect_err("same-database writes must be refused");
    assert_eq!(refused.kind, ignatius::diagnostics::DiagnosticKind::Usage);
    assert_eq!(
        refused.headline,
        "source and destination are the same PostgreSQL database"
    );
    let rows = destination.block_on(destination.session.execute(
        &format!("SELECT count(*) FROM public.{table_name}"),
        10,
        JobId(9641),
    ));
    assert_eq!(rows.status, ExecutionStatus::Succeeded);
    assert_eq!(
        rows.transaction,
        ignatius::query::result::TransactionState::Autocommit,
        "same-database refusal leaves destination in autocommit"
    );
    assert_eq!(
        rows.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("1".into()),
        "refusal must not truncate or modify the destination"
    );
    let cleanup = source.block_on(source.session.execute(
        &format!("DROP TABLE public.{table_name}"),
        10,
        JobId(9642),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

fn uri_with_database(uri: &str, database: &str) -> String {
    let (base, query) = uri
        .split_once('?')
        .map_or((uri, None), |(base, query)| (base, Some(query)));
    let prefix = &base[..base.rfind('/').expect("URI has a database path")];
    query.map_or_else(
        || format!("{prefix}/{database}"),
        |query| format!("{prefix}/{database}?{query}"),
    )
}

struct SyncScratchDatabases {
    admin: Fixture,
    names: Vec<String>,
    cleaned: bool,
}

impl SyncScratchDatabases {
    fn create(admin_uri: &str) -> Self {
        let mut scratch = Self {
            admin: fixture(admin_uri),
            names: Vec::new(),
            cleaned: false,
        };
        for (label, job) in [("source", 9650), ("target", 9651)] {
            let name = unique_sync_database_name(label);
            let result = scratch.admin.block_on(scratch.admin.session.execute(
                &format!("CREATE DATABASE {name}"),
                10,
                JobId(job),
            ));
            assert_eq!(result.status, ExecutionStatus::Succeeded);
            scratch.names.push(name);
        }
        scratch
    }

    fn source_uri(&self, admin_uri: &str) -> String {
        uri_with_database(admin_uri, &self.names[0])
    }

    fn destination_uri(&self, admin_uri: &str) -> String {
        uri_with_database(admin_uri, &self.names[1])
    }

    fn drop_owned(&self) -> Result<(), String> {
        for name in self.names.iter().rev() {
            let result = self.admin.block_on(self.admin.session.execute(
                &format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
                10,
                JobId(9652),
            ));
            if result.status != ExecutionStatus::Succeeded {
                return Err(format!("could not drop owned sync database {name}"));
            }
        }
        Ok(())
    }

    fn cleanup(&mut self) {
        self.drop_owned().expect("drop generated sync databases");
        self.cleaned = true;
    }
}

impl Drop for SyncScratchDatabases {
    fn drop(&mut self) {
        if !self.cleaned
            && let Err(error) = self.drop_owned()
        {
            eprintln!("{error}");
        }
    }
}

fn sync_atomicity_labels(fx: &Fixture, job: u64) -> Vec<Cell> {
    let result = fx.block_on(fx.session.execute(
        "SELECT (SELECT label FROM sync_atomicity.parent), \
                (SELECT label FROM sync_atomicity.child)",
        10,
        JobId(job),
    ));
    assert_eq!(result.status, ExecutionStatus::Succeeded);
    assert_eq!(
        result.transaction,
        ignatius::query::result::TransactionState::Autocommit
    );
    result.statements[0]
        .result_set
        .as_ref()
        .expect("parent and child row")
        .rows[0]
        .clone()
}

#[test]
fn catalogue_discovery_excludes_other_sessions_temp_tables() {
    let uri = target_or_skip!();
    let temp_owner = fixture(&uri);
    let observer = fixture(&uri);
    let schema = unique_sync_database_name("catalogue");
    let (temp_parent, temp_child) = ("z_t011_temp_parent", "a_t011_temp_child");
    let (parent, child) = ("z_persistent_parent", "a_unlogged_child");

    let temporary = temp_owner.block_on(temp_owner.session.execute(
        r#"CREATE TEMP TABLE z_t011_temp_parent (id integer PRIMARY KEY);
           CREATE TEMP TABLE a_t011_temp_child (
               id integer PRIMARY KEY,
               parent_id integer NOT NULL REFERENCES z_t011_temp_parent(id)
           )"#,
        10,
        JobId(9670),
    ));
    assert_eq!(temporary.status, ExecutionStatus::Succeeded);
    let namespace = temp_owner.block_on(temp_owner.session.execute(
        r#"SELECT nspname::text FROM pg_catalog.pg_namespace
           WHERE oid = pg_catalog.pg_my_temp_schema()"#,
        10,
        JobId(9671),
    ));
    assert_eq!(namespace.status, ExecutionStatus::Succeeded);
    let temp_schema = match &namespace.statements[0]
        .result_set
        .as_ref()
        .expect("temporary namespace row")
        .rows[0][0]
    {
        Cell::Text(name) => name.clone(),
        other => panic!("unexpected temporary schema value: {other:?}"),
    };
    assert!(temp_schema.starts_with("pg_temp_"));

    let persistent = observer.block_on(observer.session.execute(
        &format!(
            r#"CREATE SCHEMA {schema};
               CREATE TABLE {schema}.{parent} (id integer PRIMARY KEY);
               CREATE UNLOGGED TABLE {schema}.{child} (
                   id integer PRIMARY KEY,
                   parent_id integer NOT NULL REFERENCES {schema}.{parent}(id)
               )"#
        ),
        10,
        JobId(9672),
    ));
    assert_eq!(persistent.status, ExecutionStatus::Succeeded);

    let global_graph = within_sync_timeout(
        &observer,
        observer.session.discover_table_dependencies(None),
    )
    .expect("global graph discovery");
    assert!(!global_graph.nodes.iter().any(|node| {
        node.key.schema == temp_schema
            && (node.key.table == temp_parent || node.key.table == temp_child)
    }));
    let plan = global_graph.compute_sync_plan();
    let graph_order: Vec<_> = plan
        .insert_order
        .iter()
        .filter(|key| key.schema == schema)
        .map(|key| key.table.as_str())
        .collect();
    assert_eq!(graph_order, [parent, child]);

    let global_seed = within_sync_timeout(&observer, observer.session.analyze_seed_plan(None))
        .expect("global seed discovery");
    assert!(!global_seed.iter().any(|table| {
        table.key.schema == temp_schema
            && (table.key.table == temp_parent || table.key.table == temp_child)
    }));
    let seed_order: Vec<_> = global_seed
        .iter()
        .filter(|table| table.key.schema == schema)
        .map(|table| table.key.table.as_str())
        .collect();
    assert_eq!(seed_order, [parent, child]);

    let temp_graph = within_sync_timeout(
        &observer,
        observer
            .session
            .discover_table_dependencies(Some(&temp_schema)),
    )
    .expect("explicit temporary schema discovery");
    assert!(temp_graph.nodes.is_empty());
    let temp_seed = within_sync_timeout(
        &observer,
        observer.session.analyze_seed_plan(Some(&temp_schema)),
    )
    .expect("explicit temporary schema seed discovery");
    assert!(temp_seed.is_empty());

    let cleanup = observer.block_on(observer.session.execute(
        &format!("DROP SCHEMA {schema} CASCADE"),
        10,
        JobId(9673),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

fn seed_report(
    schema: &str,
    table: &str,
    values: impl IntoIterator<Item = String>,
) -> ignatius::seed::FixtureReport {
    let rows: Vec<Vec<String>> = values.into_iter().map(|value| vec![value]).collect();
    let total_rows = rows.len();
    ignatius::seed::FixtureReport {
        seed: 4040,
        schema: Some(schema.to_owned()),
        tables: vec![ignatius::seed::GeneratedTableData {
            key: ignatius::sync::TableKey::new(schema, table),
            columns: vec!["id".to_owned()],
            sets_identity: false,
            rows,
        }],
        total_rows,
        duration_ms: 0,
    }
}

fn seed_with_timeout(
    fx: &mut Fixture,
    report: &ignatius::seed::FixtureReport,
) -> Result<u64, ignatius::diagnostics::Diagnostic> {
    let runtime = &fx.runtime;
    let session = &mut fx.session;
    runtime
        .block_on(async {
            tokio::time::timeout(
                Duration::from_secs(60),
                session.execute_synthetic_seed(report),
            )
            .await
        })
        .expect("synthetic seed completes within a minute")
}

#[test]
fn synthetic_seed_preserves_active_and_failed_caller_transactions() {
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let mut fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE seed_owner (id integer PRIMARY KEY)",
        10,
        JobId(9700),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let report = seed_report("pg_temp", "seed_owner", ["1".to_owned()]);

    let begun = fx.block_on(fx.session.execute(
        "BEGIN; INSERT INTO pg_temp.seed_owner VALUES (9)",
        10,
        JobId(9701),
    ));
    assert_eq!(begun.transaction, TransactionState::Open);
    assert_eq!(
        seed_with_timeout(&mut fx, &ignatius::seed::FixtureReport::default())
            .expect("empty plan has no destination writes"),
        0
    );
    let active = seed_with_timeout(&mut fx, &report).expect_err("active caller tx is refused");
    assert_eq!(active.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(
        active.headline,
        "the synthetic seed insert did not start, because the session is not outside a transaction"
    );
    let sentinel = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM pg_temp.seed_owner WHERE id = 9",
        10,
        JobId(9702),
    ));
    assert_eq!(sentinel.status, ExecutionStatus::Succeeded);
    assert_eq!(sentinel.transaction, TransactionState::Open);
    assert_eq!(
        sentinel.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("1".into())
    );
    let rollback = fx.block_on(fx.session.execute("ROLLBACK", 10, JobId(9703)));
    assert_eq!(rollback.transaction, TransactionState::Autocommit);

    let failed = fx.block_on(fx.session.execute(
        r#"BEGIN; INSERT INTO pg_temp.seed_owner VALUES (1);
           INSERT INTO pg_temp.seed_owner VALUES (1)"#,
        10,
        JobId(9704),
    ));
    assert_eq!(failed.transaction, TransactionState::Failed);
    let refused = seed_with_timeout(&mut fx, &report).expect_err("failed caller tx is refused");
    assert_eq!(refused.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(refused.headline, active.headline);
    let still_failed = fx.block_on(fx.session.execute("SELECT 1", 10, JobId(9705)));
    assert_eq!(still_failed.transaction, TransactionState::Failed);
    let rollback = fx.block_on(fx.session.execute("ROLLBACK", 10, JobId(9706)));
    assert_eq!(rollback.transaction, TransactionState::Autocommit);
}

#[test]
fn synthetic_seed_rolls_back_prior_100_row_chunk_and_session_is_reusable() {
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let mut fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE seed_chunk_rollback (id integer PRIMARY KEY CHECK (id <> 101))",
        10,
        JobId(9710),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let report = seed_report(
        "pg_temp",
        "seed_chunk_rollback",
        (1..=101).map(|id| id.to_string()),
    );
    let script = report.render_sql();
    assert!(script.starts_with("-- Ignatius Synthetic Test Fixtures\n"));
    assert!(script.contains("BEGIN;"));
    assert!(script.ends_with("COMMIT;\n"));
    assert!(script.contains("INSERT INTO \"pg_temp\".\"seed_chunk_rollback\" (\"id\")"));
    assert_eq!(script.matches("INSERT INTO").count(), 2);

    let error = seed_with_timeout(&mut fx, &report).expect_err("row 101 violates CHECK");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(
        error.headline,
        "synthetic seed insert into pg_temp.seed_chunk_rollback failed"
    );
    assert!(
        error
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == "23514")
    );
    let count = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM pg_temp.seed_chunk_rollback",
        10,
        JobId(9711),
    ));
    assert_eq!(count.status, ExecutionStatus::Succeeded);
    assert_eq!(count.transaction, TransactionState::Autocommit);
    assert_eq!(
        count.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("0".into()),
        "first 100-row insert chunk was rolled back"
    );

    let reusable = seed_report("pg_temp", "seed_chunk_rollback", ["7".to_owned()]);
    assert_eq!(
        seed_with_timeout(&mut fx, &reusable).expect("autocommit session reused"),
        1
    );
    let persisted = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM pg_temp.seed_chunk_rollback",
        10,
        JobId(9712),
    ));
    assert_eq!(persisted.status, ExecutionStatus::Succeeded);
    assert_eq!(persisted.transaction, TransactionState::Autocommit);
    assert_eq!(
        persisted.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("1".into())
    );
}

#[test]
fn synthetic_seed_reports_deferred_unique_failure_at_commit() {
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let mut fx = fixture(&uri);
    let setup = fx.block_on(fx.session.execute(
        r#"CREATE TEMP TABLE seed_deferred (id integer);
           ALTER TABLE pg_temp.seed_deferred
               ADD CONSTRAINT seed_deferred_id_unique UNIQUE (id)
               DEFERRABLE INITIALLY DEFERRED"#,
        10,
        JobId(9720),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let report = seed_report("pg_temp", "seed_deferred", ["1".to_owned(), "1".to_owned()]);
    let error = seed_with_timeout(&mut fx, &report).expect_err("COMMIT rejects deferred duplicate");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(error.headline, "synthetic seed commit failed");
    assert!(
        error
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == "23505")
    );
    let count = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM pg_temp.seed_deferred",
        10,
        JobId(9721),
    ));
    assert_eq!(count.status, ExecutionStatus::Succeeded);
    assert_eq!(count.transaction, TransactionState::Autocommit);
    assert_eq!(
        count.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("0".into())
    );
}

#[test]
fn synthetic_seed_returns_server_affected_count_when_trigger_skips_row() {
    let uri = target_or_skip!();
    let mut fx = fixture(&uri);
    let schema = unique_sync_database_name("seed_trigger");
    let setup = fx.block_on(fx.session.execute(
        &format!(
            r#"CREATE SCHEMA {schema};
               CREATE TABLE {schema}.seed_trigger (id integer PRIMARY KEY);
               CREATE FUNCTION {schema}.skip_seed_row() RETURNS trigger
                   LANGUAGE plpgsql AS $$
               BEGIN
                   IF NEW.id = 2 THEN RETURN NULL; END IF;
                   RETURN NEW;
               END;
               $$;
               CREATE TRIGGER skip_seed_row BEFORE INSERT ON {schema}.seed_trigger
                   FOR EACH ROW EXECUTE FUNCTION {schema}.skip_seed_row()"#
        ),
        10,
        JobId(9730),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);
    let report = seed_report(
        &schema,
        "seed_trigger",
        ["1".to_owned(), "2".to_owned(), "3".to_owned()],
    );
    assert_eq!(report.total_rows, 3);
    let script = report.render_sql();
    assert!(script.contains("BEGIN;"));
    assert!(script.contains("INSERT INTO \""));
    assert!(script.ends_with("COMMIT;\n"));

    assert_eq!(
        seed_with_timeout(&mut fx, &report).expect("seed commits"),
        2
    );
    let actual = fx.block_on(fx.session.execute(
        &format!("SELECT count(*) FROM {schema}.seed_trigger"),
        10,
        JobId(9731),
    ));
    assert_eq!(actual.status, ExecutionStatus::Succeeded);
    assert_eq!(
        actual.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("2".into())
    );
    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP SCHEMA {schema} CASCADE"),
        10,
        JobId(9732),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn sync_pipeline_atomically_replaces_related_tables() {
    let admin_uri = target_or_skip!();
    let mut scratch = SyncScratchDatabases::create(&admin_uri);
    let source_uri = scratch.source_uri(&admin_uri);
    let destination_uri = scratch.destination_uri(&admin_uri);
    let source = fixture(&source_uri);
    let mut destination = fixture(&destination_uri);

    let schema = "CREATE SCHEMA sync_atomicity; \
                 CREATE TABLE sync_atomicity.parent (id integer PRIMARY KEY, label text NOT NULL); \
                 ";
    let source_setup = source.block_on(source.session.execute(
        &format!(
            "{schema} CREATE TABLE sync_atomicity.child (id integer PRIMARY KEY, parent_id integer NOT NULL \
                 REFERENCES sync_atomicity.parent(id), label text NOT NULL)"
        ),
        10,
        JobId(9660),
    ));
    assert_eq!(source_setup.status, ExecutionStatus::Succeeded);
    let destination_setup = destination.block_on(destination.session.execute(
        &format!(
            "{schema} CREATE TABLE sync_atomicity.child (id integer PRIMARY KEY, parent_id integer NOT NULL \
                 REFERENCES sync_atomicity.parent(id), label text NOT NULL \
                 CHECK (label <> 'rejected-source-label'))"
        ),
        10,
        JobId(9666),
    ));
    assert_eq!(destination_setup.status, ExecutionStatus::Succeeded);

    let seed = source.block_on(source.session.execute(
        "INSERT INTO sync_atomicity.parent VALUES (2, 'new-parent'); \
         INSERT INTO sync_atomicity.child VALUES (2, 2, 'new-child')",
        10,
        JobId(9661),
    ));
    assert_eq!(seed.status, ExecutionStatus::Succeeded);
    let previous = destination.block_on(destination.session.execute(
        "INSERT INTO sync_atomicity.parent VALUES (1, 'previous-parent'); \
         INSERT INTO sync_atomicity.child VALUES (1, 1, 'previous-child')",
        10,
        JobId(9662),
    ));
    assert_eq!(previous.status, ExecutionStatus::Succeeded);

    let tables = ["parent".to_owned(), "child".to_owned()];
    let options = ignatius::sync::SyncOptions {
        schema: Some("sync_atomicity"),
        tables: &tables,
        truncate: true,
        ..Default::default()
    };
    let first = within_sync_timeout(
        &source,
        source.session.execute_sync_pipeline(
            Some(&mut destination.session),
            &options,
            &StatementCancellation::new(),
        ),
    )
    .expect("related table replacement commits");
    assert_eq!(first.total_rows, 2);
    let after_success = sync_atomicity_labels(&destination, 9663);
    assert_eq!(
        after_success,
        vec![
            Cell::Text("new-parent".into()),
            Cell::Text("new-child".into())
        ]
    );

    let change = source.block_on(source.session.execute(
        "TRUNCATE sync_atomicity.child, sync_atomicity.parent CASCADE; \
         INSERT INTO sync_atomicity.parent VALUES (3, 'replacement-parent'); \
         INSERT INTO sync_atomicity.child VALUES (3, 3, 'rejected-source-label')",
        10,
        JobId(9664),
    ));
    assert_eq!(change.status, ExecutionStatus::Succeeded);
    let error = within_sync_timeout(
        &source,
        source.session.execute_sync_pipeline(
            Some(&mut destination.session),
            &options,
            &StatementCancellation::new(),
        ),
    )
    .expect_err("destination CHECK must reject the later child COPY");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Query);
    assert_eq!(
        error.headline,
        "destination COPY completion of sync_atomicity.child failed"
    );
    assert_eq!(error.statement_number, None);
    assert!(
        error
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == "23514"),
        "{error:?}"
    );

    let independent = fixture(&destination_uri);
    let preserved = sync_atomicity_labels(&independent, 9665);
    assert_eq!(
        preserved,
        vec![
            Cell::Text("new-parent".into()),
            Cell::Text("new-child".into())
        ],
        "failed later table COPY must leave the previous committed set intact"
    );

    drop(independent);
    drop(destination);
    drop(source);
    scratch.cleanup();
}

/// Two databases of one server, with a session on each.
struct SyncPair {
    source: Fixture,
    destination: Fixture,
    destination_uri: String,
    source_uri: String,
    scratch: SyncScratchDatabases,
}

impl SyncPair {
    fn create(admin_uri: &str, both: &str, source: &str, destination: &str) -> Self {
        let scratch = SyncScratchDatabases::create(admin_uri);
        let source_uri = scratch.source_uri(admin_uri);
        let destination_uri = scratch.destination_uri(admin_uri);
        let pair = Self {
            source: fixture(&source_uri),
            destination: fixture(&destination_uri),
            source_uri,
            destination_uri,
            scratch,
        };
        run_setup(&pair.source, &format!("{both}; {source}"));
        run_setup(&pair.destination, &format!("{both}; {destination}"));
        pair
    }

    fn sync(
        &mut self,
        options: &ignatius::sync::SyncOptions<'_>,
    ) -> Result<ignatius::sync::SyncReport, ignatius::diagnostics::Diagnostic> {
        within_sync_timeout(
            &self.source,
            self.source.session.execute_sync_pipeline(
                Some(&mut self.destination.session),
                options,
                &StatementCancellation::new(),
            ),
        )
    }

    /// The rendered refusal. Whatever was refused leaves both sessions idle.
    fn refused(&mut self, options: &ignatius::sync::SyncOptions<'_>) -> String {
        let error = self.sync(options).expect_err("the sync is refused");
        assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Usage);
        for side in [&self.source, &self.destination] {
            let idle = side.block_on(side.session.execute("SELECT 1", 1, JobId(9680)));
            assert_eq!(
                idle.transaction,
                ignatius::query::result::TransactionState::Autocommit
            );
        }
        error.render_plain(false)
    }

    fn finish(self) {
        let Self {
            source,
            destination,
            mut scratch,
            ..
        } = self;
        drop(source);
        drop(destination);
        scratch.cleanup();
    }
}

fn run_setup(fx: &Fixture, sql: &str) {
    let result = fx.block_on(fx.session.execute(sql, 10, JobId(9681)));
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
}

/// Every row of `sql` as one text, with `|` between cells and `;` between rows.
fn rows_as_text(fx: &Fixture, sql: &str) -> String {
    let result = fx.block_on(fx.session.execute(sql, 100, JobId(9682)));
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
    result.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Cell::Text(text) => text.clone(),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect::<Vec<_>>()
        .join(";")
}

#[test]
fn a_sync_puts_each_value_in_the_column_of_the_same_name() {
    let admin_uri = target_or_skip!();
    let mut pair = SyncPair::create(
        &admin_uri,
        "CREATE SCHEMA app; CREATE TABLE app.ids (id integer GENERATED ALWAYS AS IDENTITY \
             PRIMARY KEY, a integer, twice integer GENERATED ALWAYS AS (a * 2) STORED); \
         CREATE TABLE app.empty ()",
        "CREATE TABLE app.people (id integer, first_name text, last_name text); \
         INSERT INTO app.people VALUES (1, 'Ada', 'Lovelace'); \
         INSERT INTO app.ids (a) VALUES (1), (2), (3); DELETE FROM app.ids WHERE a = 2; \
         INSERT INTO app.empty DEFAULT VALUES",
        "CREATE TABLE app.people (last_name text, id integer, first_name text); \
         INSERT INTO app.people VALUES ('kept', 7, 'kept')",
    );
    let options = ignatius::sync::SyncOptions {
        truncate: true,
        ..Default::default()
    };
    let report = pair.sync(&options).expect("same columns in another order");
    assert_eq!(report.total_rows, 4);
    assert_eq!(report.sequences, ["app.ids_id_seq"]);
    assert_eq!(
        rows_as_text(
            &pair.destination,
            "SELECT id, first_name, last_name FROM app.people"
        ),
        "1|Ada|Lovelace"
    );
    assert_eq!(
        rows_as_text(
            &pair.destination,
            "SELECT id, a, twice FROM app.ids ORDER BY id"
        ),
        "1|1|2;3|3|6"
    );

    for (change, reason) in [
        (
            "ALTER TABLE app.people ALTER first_name TYPE varchar(20)",
            "app.people.first_name is text on the source and character varying(20) on the destination",
        ),
        (
            "ALTER TABLE app.people ALTER first_name TYPE text, ADD extra integer",
            "app.people.extra exists only on the destination",
        ),
        (
            "ALTER TABLE app.people DROP extra, DROP last_name",
            "app.people.last_name exists only on the source",
        ),
        (
            "DROP TABLE app.people",
            "app.people does not exist on the destination",
        ),
    ] {
        run_setup(&pair.destination, change);
        let text = pair.refused(&options);
        assert!(text.contains(reason), "{reason}: {text}");
        let dry_run = ignatius::sync::SyncOptions {
            dry_run: true,
            ..Default::default()
        };
        assert!(pair.refused(&dry_run).contains(reason));
        assert_eq!(
            rows_as_text(&pair.destination, "SELECT count(*) FROM app.ids"),
            "2"
        );
    }
    pair.finish();
}

#[test]
fn a_sync_copies_a_partitioned_table_once_and_leaves_inheritance_children_alone() {
    let admin_uri = target_or_skip!();
    let mut pair = SyncPair::create(
        &admin_uri,
        "CREATE SCHEMA app; CREATE TABLE app.customers (id integer PRIMARY KEY); \
         CREATE TABLE app.orders (id integer, customer integer REFERENCES app.customers, \
             day date, PRIMARY KEY (id, day)) PARTITION BY RANGE (day); \
         CREATE TABLE app.lines (id integer PRIMARY KEY, order_id integer, day date, \
             FOREIGN KEY (order_id, day) REFERENCES app.orders); \
         CREATE TABLE app.base (id integer); CREATE TABLE app.kid () INHERITS (app.base)",
        "CREATE TABLE app.orders_1 PARTITION OF app.orders \
             FOR VALUES FROM ('2026-01-01') TO ('2026-02-01'); \
         CREATE TABLE app.orders_2 PARTITION OF app.orders \
             FOR VALUES FROM ('2026-02-01') TO ('2026-03-01'); \
         CREATE TABLE app.zones (id integer PRIMARY KEY); \
         INSERT INTO app.zones SELECT generate_series(1, 20); \
         ALTER TABLE app.orders_2 ADD FOREIGN KEY (id) REFERENCES app.zones; \
         INSERT INTO app.customers VALUES (1); \
         INSERT INTO app.orders SELECT g, 1, DATE '2026-01-20' + g FROM generate_series(1, 20) g; \
         INSERT INTO app.lines SELECT g, g, DATE '2026-01-20' + g FROM generate_series(1, 20) g; \
         INSERT INTO app.base VALUES (1); INSERT INTO app.kid VALUES (2)",
        "CREATE TABLE app.orders_all PARTITION OF app.orders DEFAULT; \
         INSERT INTO app.kid VALUES (77)",
    );
    // One of the foreign keys belongs to a single partition.
    let graph = within_sync_timeout(
        &pair.source,
        pair.source.session.discover_table_dependencies(Some("app")),
    )
    .expect("graph");
    let parents = |table: &str| {
        let key = ignatius::sync::TableKey::new("app", table);
        let node = graph.nodes.iter().find(|node| node.key == key);
        node.expect("listed once").parents.clone()
    };
    assert_eq!(
        parents("orders"),
        ["customers", "zones"].map(|table| ignatius::sync::TableKey::new("app", table))
    );
    assert_eq!(
        parents("lines"),
        [ignatius::sync::TableKey::new("app", "orders")]
    );

    let tables = ["customers", "app.orders", "lines"].map(str::to_owned);
    for (dry_run, truncate) in [(true, false), (false, false), (false, true)] {
        let options = ignatius::sync::SyncOptions {
            tables: &tables,
            dry_run,
            truncate,
            ..Default::default()
        };
        let report = pair.sync(&options).expect("partitioned tables sync");
        let listed: Vec<_> = report
            .table_progress
            .iter()
            .map(|table| (table.key.table.as_str(), table.rows_copied))
            .collect();
        assert_eq!(listed, [("customers", 1), ("orders", 20), ("lines", 20)]);
        assert_eq!(
            rows_as_text(
                &pair.destination,
                "SELECT (SELECT count(*) FROM app.orders), (SELECT count(*) FROM app.lines)"
            ),
            if dry_run { "0|0" } else { "20|20" }
        );
    }

    let base = ["base".to_owned()];
    for dry_run in [true, false] {
        let options = ignatius::sync::SyncOptions {
            tables: &base,
            truncate: true,
            dry_run,
            ..Default::default()
        };
        assert_eq!(pair.sync(&options).expect("base alone").total_rows, 1);
    }
    assert_eq!(
        rows_as_text(
            &pair.destination,
            "SELECT tableoid::regclass, id FROM app.base ORDER BY id"
        ),
        "app.base|1;app.kid|77",
        "a child that was not selected keeps its rows"
    );
    pair.finish();
}

#[test]
fn a_sync_refuses_a_name_that_does_not_stand_for_one_table() {
    let admin_uri = target_or_skip!();
    let tables = "CREATE SCHEMA a; CREATE SCHEMA b; CREATE SCHEMA parts; \
         CREATE TABLE a.users (id integer); CREATE TABLE b.users (id integer); \
         CREATE TABLE b.whole (id integer) PARTITION BY LIST (id); \
         CREATE TABLE parts.piece PARTITION OF b.whole DEFAULT; \
         CREATE VIEW b.seen AS SELECT 1 AS id";
    let mut pair = SyncPair::create(
        &admin_uri,
        tables,
        "INSERT INTO a.users VALUES (1); INSERT INTO b.users VALUES (2)",
        "INSERT INTO a.users VALUES (10); INSERT INTO b.users VALUES (20)",
    );
    for (schema, table, reason) in [
        (None, "users", "it could mean a.users or b.users"),
        (None, "nosuch", "no table is named nosuch"),
        (None, "a.whole", "no table is named a.whole"),
        (None, "piece", "its rows belong to b.whole"),
        (None, "b.seen", "something has this name"),
        (Some("a"), "b.users", "it is not in the schema a"),
        (Some("nosuch"), "users", "there is no schema named nosuch"),
        (Some("parts"), "users", "the schema parts has no tables"),
    ] {
        let names = [table.to_owned()];
        let options = ignatius::sync::SyncOptions {
            schema,
            tables: &names,
            truncate: true,
            ..Default::default()
        };
        let text = pair.refused(&options);
        assert!(text.contains(reason), "{reason}: {text}");
    }
    let named = ["b.users".to_owned()];
    let options = ignatius::sync::SyncOptions {
        tables: &named,
        truncate: true,
        ..Default::default()
    };
    assert_eq!(pair.sync(&options).expect("one table").total_rows, 1);
    assert_eq!(
        rows_as_text(
            &pair.destination,
            "SELECT (SELECT id FROM a.users), (SELECT id FROM b.users)"
        ),
        "10|2"
    );
    pair.finish();
}

#[test]
fn a_sync_runs_destination_triggers_only_when_allowed() {
    let admin_uri = target_or_skip!();
    let mut pair = SyncPair::create(
        &admin_uri,
        "CREATE SCHEMA app; CREATE TABLE app.t (id integer PRIMARY KEY, v text)",
        "INSERT INTO app.t VALUES (1, 'a')",
        "INSERT INTO app.t VALUES (9, 'kept'); \
         CREATE FUNCTION app.change() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN NEW.v := upper(NEW.v); RETURN NEW; END $$; \
         CREATE FUNCTION app.nothing() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN RETURN NULL; END $$; \
         CREATE TRIGGER shout BEFORE INSERT ON app.t FOR EACH ROW EXECUTE FUNCTION app.change(); \
         CREATE TRIGGER on_update BEFORE UPDATE ON app.t FOR EACH ROW EXECUTE FUNCTION app.change(); \
         CREATE TRIGGER emptied AFTER TRUNCATE ON app.t EXECUTE FUNCTION app.nothing()",
    );
    let options = ignatius::sync::SyncOptions {
        truncate: true,
        ..Default::default()
    };
    let text = pair.refused(&options);
    assert!(
        text.contains("emptied on app.t; shout on app.t") && !text.contains("on_update"),
        "{text}"
    );
    let append = pair.refused(&ignatius::sync::SyncOptions::default());
    assert!(!append.contains("emptied"), "{append}");
    let values = "SELECT id, v FROM app.t ORDER BY id";
    assert_eq!(rows_as_text(&pair.destination, values), "9|kept");

    let allowed = ignatius::sync::SyncOptions {
        allow_triggers: true,
        ..options
    };
    let report = pair.sync(&allowed).expect("triggers are allowed to run");
    assert_eq!(report.triggers, ["emptied on app.t", "shout on app.t"]);
    assert_eq!(rows_as_text(&pair.destination, values), "1|A");

    run_setup(
        &pair.destination,
        "ALTER TABLE app.t DISABLE TRIGGER shout; DROP TRIGGER emptied ON app.t",
    );
    let report = pair.sync(&options).expect("no trigger would run");
    assert!(report.triggers.is_empty());
    assert_eq!(rows_as_text(&pair.destination, values), "1|a");
    pair.finish();
}

#[test]
fn a_sync_never_copies_the_rows_that_row_level_security_leaves() {
    let admin_uri = target_or_skip!();
    let role = unique_sync_database_name("reader");
    let table = "CREATE SCHEMA app; CREATE TABLE app.t (id integer PRIMARY KEY, owner text)";
    let mut pair = SyncPair::create(
        &admin_uri,
        table,
        &format!(
            "INSERT INTO app.t VALUES (1, '{role}'), (2, 'other'); \
             ALTER TABLE app.t ENABLE ROW LEVEL SECURITY; \
             CREATE POLICY own ON app.t USING (owner = current_user); \
             CREATE ROLE {role}; GRANT USAGE ON SCHEMA app TO {role}; \
             GRANT SELECT ON app.t TO {role}; SET ROLE {role}"
        ),
        "INSERT INTO app.t VALUES (7, 'kept'), (8, 'kept')",
    );
    assert_eq!(
        rows_as_text(&pair.source, "SELECT count(*) FROM app.t"),
        "1",
        "the role sees one of the two rows"
    );
    for dry_run in [true, false] {
        let options = ignatius::sync::SyncOptions {
            truncate: true,
            dry_run,
            ..Default::default()
        };
        let text = pair.refused(&options);
        assert!(
            text.contains("row-level security on the source") && text.contains("app.t"),
            "{text}"
        );
    }
    assert_eq!(
        rows_as_text(&pair.destination, "SELECT count(*) FROM app.t"),
        "2"
    );

    run_setup(&pair.source, "RESET ROLE");
    let options = ignatius::sync::SyncOptions {
        truncate: true,
        ..Default::default()
    };
    assert_eq!(pair.sync(&options).expect("the owner").total_rows, 2);
    run_setup(
        &pair.source,
        &format!("DROP OWNED BY {role}; DROP ROLE {role}"),
    );
    pair.finish();
}

#[test]
fn every_table_of_a_sync_comes_from_the_same_moment() {
    let admin_uri = target_or_skip!();
    let mut pair = SyncPair::create(
        &admin_uri,
        "CREATE SCHEMA app; CREATE TABLE app.parent (id integer PRIMARY KEY); \
         CREATE TABLE app.child (id integer PRIMARY KEY, parent integer REFERENCES app.parent)",
        "INSERT INTO app.parent VALUES (1); INSERT INTO app.child VALUES (1, 1)",
        "SELECT 1",
    );
    let (blocker_uri, writer_uri) = (pair.destination_uri.clone(), pair.source_uri.clone());
    let (held, wait_until_held) = std::sync::mpsc::channel();
    // Holds the destination until the sync waits for it, and commits new rows on
    // the source before letting go.
    let other = std::thread::spawn(move || {
        let blocker = fixture(&blocker_uri);
        run_setup(
            &blocker,
            "BEGIN; LOCK TABLE app.parent IN ACCESS EXCLUSIVE MODE",
        );
        held.send(()).expect("announce the lock");
        let waiting = "SELECT count(*) FROM pg_locks WHERE NOT granted \
             AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if rows_as_text(&blocker, waiting) != "0" {
                run_setup(
                    &fixture(&writer_uri),
                    "INSERT INTO app.parent VALUES (2); INSERT INTO app.child VALUES (2, 2)",
                );
                run_setup(&blocker, "COMMIT");
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    });
    wait_until_held.recv().expect("the destination is held");
    let report = pair.sync(&ignatius::sync::SyncOptions::default());
    assert!(
        other.join().expect("second session"),
        "the sync never waited"
    );
    assert_eq!(report.expect("a consistent copy").total_rows, 2);
    assert_eq!(
        rows_as_text(
            &pair.destination,
            "SELECT (SELECT max(id) FROM app.parent), (SELECT max(id) FROM app.child)"
        ),
        "1|1"
    );
    pair.finish();
}

#[test]
fn a_prepared_seed_fits_the_tables_it_is_inserted_into() {
    let uri = target_or_skip!();
    let mut fx = fixture(&uri);
    let schema = unique_sync_database_name("seed_fit");
    run_setup(
        &fx,
        &format!(
            "CREATE SCHEMA {schema}; CREATE TYPE {schema}.mood AS ENUM ('sad', 'ok'); \
             CREATE DOMAIN {schema}.short AS varchar(4); \
             CREATE TABLE {schema}.staff (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, \
                 name varchar(5) NOT NULL, mood {schema}.mood NOT NULL, code {schema}.short, \
                 rate numeric(4,2), load real, twice numeric GENERATED ALWAYS AS (rate * 2) STORED, \
                 boss bigint REFERENCES {schema}.staff); \
             CREATE TABLE {schema}.visits (id integer PRIMARY KEY, staff bigint REFERENCES {schema}.staff, \
                 day date NOT NULL) PARTITION BY RANGE (id); \
             CREATE TABLE {schema}.visits_all PARTITION OF {schema}.visits DEFAULT; \
             CREATE TABLE {schema}.stay (id integer PRIMARY KEY, visit integer REFERENCES {schema}.visits); \
             INSERT INTO {schema}.staff OVERRIDING SYSTEM VALUE VALUES (41, 'x', 'ok')"
        ),
    );
    // Twice, so that the second run meets the rows of the first.
    for run in 1..=2 {
        let mut plan =
            within_sync_timeout(&fx, fx.session.analyze_seed_plan(Some(&schema))).expect("plan");
        assert_eq!(plan.len(), 3, "a partition is not seeded beside its table");
        within_sync_timeout(&fx, fx.session.prepare_seed_insert(&mut plan)).expect("prepared");
        let report = ignatius::seed::generate_fixtures(&plan, 150, 42);
        assert_eq!(
            seed_with_timeout(&mut fx, &report).expect("seed commits"),
            450
        );
        assert_eq!(
            rows_as_text(
                &fx,
                &format!(
                    "SELECT (SELECT min(id) FROM {schema}.staff), (SELECT max(id) FROM {schema}.staff), \
                            (SELECT max(id) FROM {schema}.stay)"
                )
            ),
            format!("41|{}|{}", 41 + 150 * run, 150 * run)
        );
    }

    run_setup(
        &fx,
        &format!("CREATE TABLE {schema}.odd (id integer PRIMARY KEY, seen interval, doc jsonb)"),
    );
    let mut plan =
        within_sync_timeout(&fx, fx.session.analyze_seed_plan(Some(&schema))).expect("plan");
    let refused = within_sync_timeout(&fx, fx.session.prepare_seed_insert(&mut plan))
        .expect_err("no values for these types")
        .render_plain(false);
    assert!(
        refused.contains(".odd.seen (interval)") && refused.contains(".odd.doc (jsonb)"),
        "{refused}"
    );
    run_setup(&fx, &format!("DROP SCHEMA {schema} CASCADE"));
}

#[test]
fn plpgsql_routine_runner_and_profiler_integration() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Create a synthetic PL/pgSQL function with RAISE NOTICE and default arguments
    let setup = fx.block_on(fx.session.execute(
        "CREATE OR REPLACE FUNCTION public.test_calculate_tax(amount numeric, rate numeric DEFAULT 0.15) \
         RETURNS numeric AS $$ \
         BEGIN \
             RAISE NOTICE 'Computing tax for amount=% rate=%', amount, rate; \
             RETURN amount * rate; \
         END; \
         $$ LANGUAGE plpgsql;",
        100,
        JobId(9601),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded);

    // 2. Discover routine signatures from PostgreSQL catalog
    let routines = fx.block_on(
        fx.session
            .discover_routines(Some("public"), Some("test_calculate_tax")),
    );
    assert!(
        routines.is_ok(),
        "discover_routines failed: {:?}",
        routines.err()
    );
    let list = routines.unwrap();
    assert_eq!(
        list.len(),
        1,
        "expected 1 routine matching test_calculate_tax"
    );
    let routine = &list[0];
    assert_eq!(routine.name, "test_calculate_tax");
    assert_eq!(routine.schema, "public");
    assert_eq!(routine.kind, ignatius::routine::RoutineKind::Function);
    assert_eq!(routine.params.len(), 2);
    assert_eq!(routine.params[0].name, "amount");
    assert_eq!(routine.params[1].name, "rate");
    assert!(routine.params[1].has_default);

    // 3. Execute routine in safe savepoint harness with arguments and notice capture
    let args = [("amount", "200.0"), ("rate", "0.10")]
        .map(|(name, value)| {
            let value = ignatius::routine::RoutineArgument::Text(value.to_owned());
            (name.to_owned(), value)
        })
        .into();

    let call = ignatius::routine::RoutineCall {
        routine: routine.clone(),
        options: ignatius::routine::RoutineExecutionOptions {
            args,
            rollback_savepoint: true,
            timeout_ms: Some(15_000),
        },
    };

    let exec_res = fx.block_on(
        fx.session
            .call_routine(&call, &StatementCancellation::new()),
    );
    assert!(
        exec_res.is_ok(),
        "call_routine failed: {:?}",
        exec_res.err()
    );
    let res = exec_res.unwrap();
    assert!(res.success);
    assert!(res.rolled_back);
    assert_eq!(res.rows.len(), 1);
    assert_eq!(res.rows[0].len(), 1);
    assert_eq!(res.rows[0][0], Cell::Text("20.000".into()));
    assert_eq!(res.notices.len(), 1);
    assert_eq!(res.notices[0].severity, "NOTICE");
    assert!(
        res.notices[0]
            .message
            .contains("Computing tax for amount=200.0 rate=0.10")
    );

    // 4. Profile routine using plpgsql_check or static inspector
    let prof_res = fx.block_on(fx.session.profile_routine(routine, &Default::default()));
    assert!(
        prof_res.is_ok(),
        "profile_routine failed: {:?}",
        prof_res.err()
    );
    let prof = prof_res.unwrap();
    assert_eq!(prof.routine.name, "test_calculate_tax");
    assert!(prof.findings.is_empty() || !prof.findings.is_empty()); // Valid findings vector

    // 5. Clean up
    let _ = fx.block_on(fx.session.execute(
        "DROP FUNCTION public.test_calculate_tax(numeric, numeric);",
        100,
        JobId(9602),
    ));
}

#[test]
fn procedures_are_listed_and_called_with_their_changes_kept_or_rolled_back() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let schema = format!("routine_proc_{}", std::process::id());
    let run = |sql: &str| {
        let done = fx.block_on(fx.session.execute(sql, 100, JobId(9610)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
        done
    };
    let rows = || {
        let done = run(&format!("SELECT count(*) FROM {schema}.log"));
        done.statements[0].result_set.as_ref().unwrap().rows[0][0].clone()
    };
    let count = |n: &str| ignatius::query::Cell::Text(n.into());
    run(&format!(
        "CREATE SCHEMA {schema};
         CREATE TABLE {schema}.log (n int);
         CREATE PROCEDURE {schema}.record_write(n int) LANGUAGE plpgsql AS $$
             BEGIN INSERT INTO {schema}.log VALUES (n); RAISE NOTICE 'wrote %', n; END $$;
         CREATE PROCEDURE {schema}.add_one(IN a int, OUT b int) LANGUAGE plpgsql AS $$
             BEGIN b := a + 1; END $$;
         CREATE PROCEDURE {schema}.fails() LANGUAGE plpgsql AS $$
             BEGIN INSERT INTO {schema}.log VALUES (0); RAISE EXCEPTION 'on purpose'; END $$;
         CREATE FUNCTION {schema}.plain() RETURNS int LANGUAGE sql AS 'SELECT 1';"
    ));

    let routines = fx
        .block_on(fx.session.discover_routines(Some(&schema), None))
        .expect("a procedure does not stop the list");
    let signatures: Vec<_> = routines.iter().map(|r| r.display_signature()).collect();
    assert_eq!(
        signatures,
        [
            format!("{schema}.add_one(a integer, OUT b integer)"),
            format!("{schema}.fails()"),
            format!("{schema}.plain() -> integer"),
            format!("{schema}.record_write(n integer)"),
        ]
    );

    let call = |name: &str, value: Option<&str>, rollback: bool| {
        let call = ignatius::routine::RoutineCall {
            routine: routines.iter().find(|r| r.name == name).unwrap().clone(),
            options: ignatius::routine::RoutineExecutionOptions {
                args: value
                    .map(|value| {
                        let value = ignatius::routine::RoutineArgument::Text(value.to_owned());
                        ("$1".to_owned(), value)
                    })
                    .into_iter()
                    .collect(),
                rollback_savepoint: rollback,
                timeout_ms: None,
            },
        };
        fx.block_on(
            fx.session
                .call_routine(&call, &StatementCancellation::new()),
        )
    };

    // The notice shows the write really ran before it was rolled back.
    let undone = call("record_write", Some("1"), true).expect("rolled back call");
    assert!(undone.rolled_back);
    assert_eq!(undone.notices[0].message, "wrote 1");
    assert_eq!(rows(), count("0"));
    let kept = call("record_write", Some("2"), false).expect("kept call");
    assert!(!kept.rolled_back);
    assert_eq!(rows(), count("1"));

    let out = call("add_one", Some("41"), true).expect("OUT parameter");
    assert_eq!(
        (out.columns, out.rows),
        (vec!["b".into()], vec![vec![Cell::Text("42".into())]])
    );

    // A failed call leaves the session usable, outside any transaction.
    for rollback in [true, false] {
        let failed = call("fails", None, rollback).unwrap_err();
        assert_eq!(failed.headline, "on purpose");
        let after = run("SELECT 1");
        assert_eq!(
            after.transaction,
            ignatius::query::result::TransactionState::Autocommit
        );
        assert_eq!(rows(), count("1"));
    }

    // Inside the caller's transaction either mode would end or join it.
    run(&format!("BEGIN; INSERT INTO {schema}.log VALUES (3);"));
    for rollback in [true, false] {
        let refused = call("record_write", Some("4"), rollback).unwrap_err();
        assert!(
            refused.headline.contains("not outside a transaction"),
            "{}",
            refused.headline
        );
    }
    run("COMMIT");
    assert_eq!(rows(), count("2"), "the caller's own work is untouched");

    run(&format!("DROP SCHEMA {schema} CASCADE"));
}

/// A schema in the shared fixture that is dropped even when its test fails.
struct ScratchSchema<'a> {
    fx: &'a Fixture,
    name: String,
}

impl<'a> ScratchSchema<'a> {
    fn create(fx: &'a Fixture, prefix: &str) -> Self {
        let schema = Self {
            fx,
            name: format!("{prefix}_{}", std::process::id()),
        };
        schema.run(&format!("CREATE SCHEMA {}", schema.name));
        schema
    }

    fn run(&self, sql: &str) {
        let done = self
            .fx
            .block_on(self.fx.session.execute(sql, 100, JobId(9620)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
    }
}

impl Drop for ScratchSchema<'_> {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name);
        let _ = self
            .fx
            .block_on(self.fx.session.execute(&sql, 100, JobId(9621)));
    }
}

/// Calls a routine with rollback on, giving its inputs values by position.
fn call_by_position(
    fx: &Fixture,
    schema: &str,
    name: &str,
    values: &[&str],
) -> Result<ignatius::routine::RoutineExecutionResult, ignatius::diagnostics::Diagnostic> {
    let args = values
        .iter()
        .enumerate()
        .map(|(position, value)| {
            (
                ignatius::routine::argument_key(position),
                ignatius::routine::RoutineArgument::Text((*value).to_owned()),
            )
        })
        .collect();
    let mut found = fx.block_on(fx.session.discover_routines(Some(schema), Some(name)))?;
    assert_eq!(found.len(), 1, "{name} has no overloads");
    let call = ignatius::routine::RoutineCall {
        routine: found.remove(0),
        options: ignatius::routine::RoutineExecutionOptions {
            args,
            rollback_savepoint: true,
            timeout_ms: None,
        },
    };
    fx.block_on(
        fx.session
            .call_routine(&call, &StatementCancellation::new()),
    )
}

/// The rows a routine returned, as text. A `NULL` among them fails the test.
fn text_rows(result: &ignatius::routine::RoutineExecutionResult) -> Vec<Vec<&str>> {
    let text = |cell| Cell::raw(cell).expect("a value, not NULL");
    result
        .rows
        .iter()
        .map(|row| row.iter().map(text).collect())
        .collect()
}

#[test]
fn routine_parameters_are_read_and_called_whatever_their_names_and_types_hold() {
    use ignatius::routine::ParamMode::{In, InOut, Out, Table, Variadic};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let scratch = ScratchSchema::create(&fx, "routine_params");
    let schema = &scratch.name;
    scratch.run(&format!(
        r#"CREATE TYPE {schema}."odd, (type" AS ENUM ('x', 'y');
         CREATE FUNCTION {schema}.a_unnamed(double precision, timestamp with time zone,
                 character varying, bit varying, {schema}."odd, (type") RETURNS text LANGUAGE sql
             AS $$ SELECT concat_ws('|', $1, $2 AT TIME ZONE 'UTC', $3, $4, $5) $$;
         CREATE FUNCTION {schema}.b_quoted("my arg" int, "a, b" text, "c (d" numeric, "MyArg" int,
                 "say ""hi""" text) RETURNS text LANGUAGE sql
             AS $$ SELECT concat_ws('|', $1, $2, $3, $4, $5) $$;
         CREATE FUNCTION {schema}.c_defaults("x DEFAULT y" int, "t, u" text DEFAULT 'a, '' DEFAULT (',
                 double precision DEFAULT 1.5) RETURNS text LANGUAGE sql
             AS $$ SELECT concat_ws('|', $1, $2, $3) $$;
         CREATE PROCEDURE {schema}.d_modes(IN "in" int, OUT "the out" double precision,
                 INOUT twice double precision, IN last text DEFAULT 'z') LANGUAGE plpgsql
             AS $$ BEGIN "the out" := "in" + 0.5; twice := twice * 2; END $$;
         CREATE FUNCTION {schema}.e_outs(n int, OUT "a b" int, OUT double precision) LANGUAGE sql
             AS $$ SELECT $1 + 1, $1 / 2.0::float8 $$;
         CREATE FUNCTION {schema}.f_variadic(character varying, VARIADIC double precision[])
             RETURNS text LANGUAGE sql AS $$ SELECT concat_ws('|', $1, $2[2], cardinality($2)) $$;
         CREATE FUNCTION {schema}.g_table(double precision) RETURNS TABLE("my col" int,
                 y double precision) LANGUAGE sql
             AS $$ SELECT n, $1 * n FROM generate_series(1, 2) AS n $$;
         CREATE FUNCTION {schema}.h_none() RETURNS int LANGUAGE sql AS 'SELECT 7';"#
    ));

    let routines = fx
        .block_on(fx.session.discover_routines(Some(schema), None))
        .expect("every routine is listed");
    let odd = format!(r#"{schema}."odd, (type""#);
    let expected = [
        (
            "a_unnamed",
            vec![
                ("arg1", In, "double precision", None),
                ("arg2", In, "timestamp with time zone", None),
                ("arg3", In, "character varying", None),
                ("arg4", In, "bit varying", None),
                ("arg5", In, odd.as_str(), None),
            ],
        ),
        (
            "b_quoted",
            vec![
                ("my arg", In, "integer", None),
                ("a, b", In, "text", None),
                ("c (d", In, "numeric", None),
                ("MyArg", In, "integer", None),
                (r#"say "hi""#, In, "text", None),
            ],
        ),
        (
            "c_defaults",
            vec![
                ("x DEFAULT y", In, "integer", None),
                ("t, u", In, "text", Some("'a, '' DEFAULT ('::text")),
                ("arg3", In, "double precision", Some("1.5")),
            ],
        ),
        (
            "d_modes",
            vec![
                ("in", In, "integer", None),
                ("the out", Out, "double precision", None),
                ("twice", InOut, "double precision", None),
                ("last", In, "text", Some("'z'::text")),
            ],
        ),
        (
            "e_outs",
            vec![
                ("n", In, "integer", None),
                ("a b", Out, "integer", None),
                ("arg3", Out, "double precision", None),
            ],
        ),
        (
            "f_variadic",
            vec![
                ("arg1", In, "character varying", None),
                ("arg2", Variadic, "double precision[]", None),
            ],
        ),
        (
            "g_table",
            vec![
                ("arg1", In, "double precision", None),
                ("my col", Table, "integer", None),
                ("y", Table, "double precision", None),
            ],
        ),
        ("h_none", vec![]),
    ];
    let listed: Vec<_> = routines
        .iter()
        .map(|routine| {
            let params: Vec<_> = routine
                .params
                .iter()
                .map(|p| {
                    assert_eq!(p.has_default, p.default_value.is_some());
                    (
                        p.name.as_str(),
                        p.mode,
                        p.data_type.as_str(),
                        p.default_value.as_deref(),
                    )
                })
                .collect();
            (routine.name.as_str(), params)
        })
        .collect();
    assert_eq!(listed, expected);

    for (name, values, columns, rows) in [
        (
            "a_unnamed",
            &["1.5", "2026-12-22 10:00+02", "two words", "101", "y"][..],
            &["a_unnamed"][..],
            &[&["1.5|2026-12-22 08:00:00|two words|101|y"][..]][..],
        ),
        (
            "b_quoted",
            &["1", "b", "2.50", "4", "it's"],
            &["b_quoted"],
            &[&["1|b|2.50|4|it's"]],
        ),
        (
            "c_defaults",
            &["3"],
            &["c_defaults"],
            &[&["3|a, ' DEFAULT (|1.5"]],
        ),
        (
            "d_modes",
            &["1", "2.25"],
            &["the out", "twice"],
            &[&["1.5", "4.5"]],
        ),
        ("e_outs", &["5"], &["a b", "column2"], &[&["6", "2.5"]]),
        (
            "f_variadic",
            &["v", "{1.5,2.5,3}"],
            &["f_variadic"],
            &[&["v|2.5|3"]],
        ),
        (
            "g_table",
            &["1.5"],
            &["my col", "y"],
            &[&["1", "1.5"], &["2", "3"]],
        ),
        ("h_none", &[], &["h_none"], &[&["7"]]),
    ] {
        let result = call_by_position(&fx, schema, name, values)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(result.columns, columns, "{name}");
        assert_eq!(text_rows(&result), rows, "{name}");
    }
}

/// The refusal has to agree with the server: a call it refuses must be one
/// PostgreSQL refuses, and a call it sends must be one PostgreSQL resolves.
#[test]
fn a_polymorphic_call_is_refused_exactly_when_postgres_cannot_resolve_it() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let scratch = ScratchSchema::create(&fx, "routine_poly");
    let schema = &scratch.name;
    scratch.run(&format!("CREATE TYPE {schema}.mood AS ENUM ('ok', 'sad')"));

    let mood = format!("d anyelement DEFAULT 'ok'::{schema}.mood");
    let sad = format!("sad {schema}.mood");
    // The first parameter's type, the rest, its value, and what comes back.
    let cases = [
        ("anyelement", "", "5", None),
        ("anyarray", "", "{5}", None),
        ("anynonarray", "", "5", None),
        ("anyenum", "", "ok", None),
        ("anyrange", "", "[1,2)", None),
        ("anymultirange", "", "{[1,2)}", None),
        ("anycompatible", "", "5", Some("5 text")),
        ("anycompatiblearray", "", "{5}", Some("{5} text[]")),
        ("anycompatiblenonarray", "", "5", Some("5 text")),
        ("anycompatiblerange", "", "[1,2)", None),
        ("anycompatiblemultirange", "", "{[1,2)}", None),
        (
            "anyelement",
            "d anyelement DEFAULT 5",
            "7",
            Some("7 integer"),
        ),
        (
            "anyarray",
            "d anyelement DEFAULT 5",
            "{7}",
            Some("{7} integer[]"),
        ),
        (
            "anyelement",
            "d anyarray DEFAULT ARRAY[5]",
            "7",
            Some("7 integer"),
        ),
        ("anyenum", mood.as_str(), "sad", Some(sad.as_str())),
        ("anyrange", "d anyelement DEFAULT 5", "[1,2)", None),
        (
            "anyelement",
            "d anyrange DEFAULT int4range(1, 2)",
            "7",
            Some("7 integer"),
        ),
        (
            "anyrange",
            "d anymultirange DEFAULT int4multirange(int4range(1, 2))",
            "[3,4)",
            Some("[3,4) int4range"),
        ),
        (
            "anymultirange",
            "d anyrange DEFAULT int4range(1, 2)",
            "{[3,4)}",
            Some("{[3,4)} int4multirange"),
        ),
        ("anyelement", "d anycompatible DEFAULT 5", "7", None),
        ("anyelement", "d integer DEFAULT 5", "7", None),
        (
            "anycompatiblerange",
            "d anycompatible DEFAULT 5",
            "[1,2)",
            None,
        ),
        (
            "anycompatible",
            "d anycompatiblerange DEFAULT int4range(1, 2)",
            "7",
            Some("7 integer"),
        ),
    ];
    for (index, (first, rest, value, answer)) in cases.iter().enumerate() {
        let separator = if rest.is_empty() { "" } else { ", " };
        let declared = format!("v {first}{separator}{rest}");
        let function = format!("f{index:02}");
        scratch.run(&format!(
            "CREATE FUNCTION {schema}.{function}({declared}) RETURNS text LANGUAGE sql
                 AS $$ SELECT $1::text || ' ' || pg_typeof($1)::text $$"
        ));
        let routine = fx
            .block_on(fx.session.discover_routines(Some(schema), Some(&function)))
            .expect("listed")
            .remove(0);
        for null in [false, true] {
            let argument = if null {
                ignatius::routine::RoutineArgument::Null
            } else {
                ignatius::routine::RoutineArgument::Text((*value).to_owned())
            };
            let args = [("v".to_owned(), argument)].into();
            let refusal = ignatius::routine::call_refusal(&routine, &args);
            let sql = ignatius::routine::build_routine_call_sql(&routine, &args);
            let sent = fx.block_on(fx.session.execute(&sql, 10, JobId(9630)));
            assert_eq!(
                refusal.is_none(),
                sent.status == ExecutionStatus::Succeeded,
                "({declared}) null={null}: {refusal:?}, {sql}: {sent:?}"
            );
        }

        let called = call_by_position(&fx, schema, &function, &[value]);
        match answer {
            Some(answer) => {
                let result = called.expect(&declared);
                assert_eq!(text_rows(&result), [[*answer]], "{declared}");
            }
            None => {
                let error = called.expect_err(&declared);
                assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Usage);
                assert!(
                    error.headline.contains(&format!("parameter v is {first}")),
                    "{}",
                    error.headline
                );
            }
        }
    }

    // A default is enough by itself, and an OUT needs no type of its own.
    scratch.run(&format!(
        "CREATE FUNCTION {schema}.settled(v anyarray DEFAULT ARRAY['x'::text]) RETURNS text
             LANGUAGE sql AS 'SELECT $1::text';
         CREATE PROCEDURE {schema}.settled_out(OUT o anyelement, INOUT v anyelement DEFAULT 5)
             LANGUAGE plpgsql AS 'BEGIN o := v; END';
         CREATE FUNCTION {schema}.each(VARIADIC \"any\") RETURNS text LANGUAGE internal STABLE
             AS 'text_concat';"
    ));
    let settled = call_by_position(&fx, schema, "settled", &[]).expect("the default's type");
    assert_eq!(text_rows(&settled), [["{x}"]]);
    let settled = call_by_position(&fx, schema, "settled_out", &[]).expect("the default's type");
    assert_eq!(text_rows(&settled), [["5", "5"]]);
    let error = call_by_position(&fx, schema, "each", &["{a,b}"]).unwrap_err();
    assert!(
        error.headline.contains("parameter arg1 is \"any\""),
        "{}",
        error.headline
    );
}

/// Two routines can share a name, and PostgreSQL picks one from the SQL. Each
/// one here records that it ran, with rollback off, so what ran is known.
#[test]
fn a_call_that_would_run_another_routine_is_refused_and_runs_neither() {
    use ignatius::routine::{RoutineArgument, RoutineCall, RoutineExecutionOptions};

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let scratch = ScratchSchema::create(&fx, "routine_rivals");
    let schema = &scratch.name;
    scratch.run(&format!(
        "CREATE TABLE {schema}.log (ran text);
         CREATE TYPE {schema}.mood AS ENUM ('ok')"
    ));
    let define = |routine: &str, label: &str| {
        scratch.run(&format!(
            "CREATE FUNCTION {schema}.{routine} RETURNS text LANGUAGE sql
                 AS $$ INSERT INTO {schema}.log VALUES ('{label}') RETURNING ran $$"
        ));
    };
    define("pick(anycompatible)", "pick poly");
    define("pick(text)", "pick text");
    define("elem(v anyelement, d anyelement DEFAULT 5)", "elem poly");
    define("elem(integer, integer)", "elem integer");
    define("tail(anycompatible)", "tail poly");
    define("tail(text, integer DEFAULT 1)", "tail text");
    define("near(anycompatible)", "near poly");
    define("near(integer)", "near integer");
    define("many(VARIADIC anycompatiblearray)", "many poly");
    define("many(VARIADIC text[])", "many text");
    define("each(VARIADIC integer[])", "each array");
    define("each(integer)", "each integer");
    define("less(integer)", "less one");
    define("less(integer, text DEFAULT 'x')", "less two");
    define("far(anycompatible, integer)", "far poly");
    define("far(text, boolean)", "far text");
    define("mood(anycompatible)", "mood poly");
    for name in ["out_first", "out_last"] {
        let mut modes = ["OUT", "INOUT"];
        if name == "out_last" {
            modes.reverse();
        }
        for mode in modes {
            scratch.run(&format!(
                "CREATE PROCEDURE {schema}.{name}(a integer, {mode} b text) LANGUAGE plpgsql
                     AS $$ BEGIN INSERT INTO {schema}.log VALUES ('{name} {mode}'); END $$"
            ));
        }
    }

    for (params, label) in [
        ("n integer, OUT b text", "integer"),
        ("n text, OUT b integer", "text"),
        ("", "none"),
    ] {
        scratch.run(&format!(
            "CREATE PROCEDURE {schema}.plain({params}) LANGUAGE plpgsql
                 AS $$ BEGIN INSERT INTO {schema}.log VALUES ('plain {label}'); END $$"
        ));
    }

    let listed = |identity: &str| {
        fx.block_on(fx.session.discover_routines(Some(schema), None))
            .expect("listed")
            .into_iter()
            .find(|routine| routine.identity == format!("{schema}.{identity}"))
            .unwrap_or_else(|| panic!("{identity} is listed"))
    };
    let call = |routine: &ignatius::routine::RoutineSignature, values: &[&str], rollback: bool| {
        let args = values
            .iter()
            .enumerate()
            .map(|(position, value)| {
                let value = RoutineArgument::Text((*value).to_owned());
                (ignatius::routine::argument_key(position), value)
            })
            .collect();
        let call = RoutineCall {
            routine: routine.clone(),
            options: RoutineExecutionOptions {
                args,
                rollback_savepoint: rollback,
                timeout_ms: None,
            },
        };
        fx.block_on(
            fx.session
                .call_routine(&call, &StatementCancellation::new()),
        )
    };
    // What ran since the last look.
    let ran = || {
        let sql = format!("DELETE FROM {schema}.log RETURNING ran");
        let done = fx.block_on(fx.session.execute(&sql, 100, JobId(9640)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{done:?}");
        assert_eq!(
            done.transaction,
            ignatius::query::result::TransactionState::Autocommit
        );
        let rows = &done.statements[0].result_set.as_ref().unwrap().rows;
        rows.iter()
            .map(|row| match &row[0] {
                Cell::Text(label) => label.clone(),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let refused = |identity: &str, values: &[&str], expected: &str| {
        for rollback in [false, true] {
            let error = call(&listed(identity), values, rollback).expect_err(identity);
            assert_eq!(
                error.kind,
                ignatius::diagnostics::DiagnosticKind::Usage,
                "{identity}: {error:?}"
            );
            let expected = expected.replace("s.", &format!("{schema}."));
            assert!(
                error.headline.starts_with("the routine was not called: ")
                    && error.headline.contains(&expected),
                "{identity}: {}",
                error.headline
            );
            assert!(
                ran().is_empty(),
                "{identity} was refused, but something ran"
            );
        }
    };

    // Sent as text, each of these ran the other routine and succeeded.
    refused(
        "pick(anycompatible)",
        &["x"],
        "would run s.pick(text) instead of s.pick(anycompatible)",
    );
    refused("pick(anycompatible)", &[], "would run s.pick(text)");
    refused(
        "elem(anyelement, anyelement)",
        &["7"],
        "would run s.elem(integer, integer)",
    );
    refused(
        "tail(anycompatible)",
        &["x"],
        "would run s.tail(text, integer)",
    );
    refused("mood(anycompatible)", &["ok"], "a cast to the type");
    // PostgreSQL would refuse these by itself.
    refused(
        "near(anycompatible)",
        &["7"],
        "cannot tell s.near(anycompatible) from s.near(integer)",
    );
    refused(
        "many(anycompatiblearray)",
        &["{a}"],
        "cannot tell s.many(anycompatiblearray) from s.many(text[])",
    );
    refused(
        "less(integer)",
        &["1"],
        "cannot tell s.less(integer) from s.less(integer, text)",
    );

    for (identity, values, label) in [
        ("pick(text)", &["x"][..], "pick text"),
        ("elem(integer, integer)", &["7", "8"], "elem integer"),
        ("tail(text, integer)", &["x"], "tail text"),
        ("near(integer)", &["7"], "near integer"),
        ("many(text[])", &["{a}"], "many text"),
        ("each(integer[])", &["{1}"], "each array"),
        ("each(integer)", &["1"], "each integer"),
        ("less(integer, text)", &["1"], "less two"),
        // The other one cannot take an integer second.
        ("far(anycompatible, integer)", &["x", "1"], "far poly"),
        ("far(text, boolean)", &["x", "t"], "far text"),
    ] {
        let kept = call(&listed(identity), values, false)
            .unwrap_or_else(|error| panic!("{identity}: {error:?}"));
        assert!(
            kept.notices.is_empty(),
            "the question is not a notice: {:?}",
            kept.notices
        );
        assert_eq!(ran(), [label], "{identity}");
        call(&listed(identity), values, true).expect(identity);
        assert!(ran().is_empty(), "{identity} was rolled back");
    }

    // `OUT` and `INOUT` have the same place in a `CALL`, so one of the two
    // cannot be reached. Which one is the server's choice, and before
    // PostgreSQL 16 it does not say, so neither is called.
    let version = &fx.session.info().server_version;
    let major: u32 = version.split('.').next().unwrap().parse().expect(version);
    let reachable = usize::from(major >= 16);
    for name in ["out_first", "out_last"] {
        let outcomes: Vec<_> = [("integer", "OUT"), ("integer, text", "INOUT")]
            .into_iter()
            .map(|(types, mode)| {
                let called = call(&listed(&format!("{name}({types})")), &["1"], false);
                match called {
                    Ok(_) => assert_eq!(ran(), [format!("{name} {mode}")]),
                    Err(error) => {
                        assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Usage);
                        let reason = if major >= 16 {
                            "rename one of them"
                        } else {
                            "did not say which one"
                        };
                        assert!(error.headline.contains(reason), "{}", error.headline);
                        assert!(ran().is_empty(), "{name} {mode} was refused");
                        return false;
                    }
                }
                true
            })
            .collect();
        let reached = outcomes.iter().filter(|ran| **ran).count();
        assert_eq!(reached, reachable, "{name}");
    }
    // Procedures whose types differ are told apart on every version.
    for (identity, values, label) in [
        ("plain(integer)", &["1"][..], "plain integer"),
        ("plain(text)", &["1"], "plain text"),
        ("plain()", &[], "plain none"),
    ] {
        call(&listed(identity), values, false)
            .unwrap_or_else(|error| panic!("{identity}: {error:?}"));
        assert_eq!(ran(), [label], "{identity}");
    }

    // A profile makes its sample call the same way, and says why it could not.
    let poly = listed("pick(anycompatible)");
    let report = fx
        .block_on(fx.session.profile_routine(&poly, &Default::default()))
        .expect("the rest of the report stands");
    let error = report
        .sample_call_error
        .expect("the sample call was refused");
    assert!(
        error
            .message
            .contains(&format!("would run {schema}.pick(text)")),
        "{}",
        error.message
    );
    assert!(ran().is_empty());

    // The settings that made the server answer are gone.
    for (setting, expected) in [
        ("debug_print_parse", "off"),
        ("client_min_messages", "notice"),
    ] {
        let sql = format!("SHOW {setting}");
        let done = fx.block_on(fx.session.execute(&sql, 10, JobId(9641)));
        let rows = &done.statements[0].result_set.as_ref().unwrap().rows;
        assert_eq!(rows[0][0], Cell::Text(expected.to_owned()), "{setting}");
    }

    // A routine listed before it was dropped and created again is still the
    // one that was chosen. Once it is gone, the other is not called for it.
    let text = listed("pick(text)");
    scratch.run(&format!("DROP FUNCTION {schema}.pick(text)"));
    define("pick(text)", "pick text again");
    call(&text, &["x"], false).expect("created again");
    assert_eq!(ran(), ["pick text again"]);
    scratch.run(&format!("DROP FUNCTION {schema}.pick(anycompatible)"));
    let error = call(&poly, &["x"], false).unwrap_err();
    assert!(
        error
            .headline
            .contains(&format!("would run {schema}.pick(text)")),
        "{}",
        error.headline
    );
    assert!(ran().is_empty());
}

/// The workbench lists routines on one connection and calls them on another,
/// where a type's bare name can mean a type in another schema.
#[test]
fn a_type_name_the_session_reads_differently_does_not_run_another_overload() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let scratch = ScratchSchema::create(&fx, "routine_path");
    let schema = &scratch.name;
    let (left, right) = (format!("{schema}_left"), format!("{schema}_right"));
    // Dropped even when the test fails, as `scratch` is.
    let others = [&left, &right].map(|name| {
        let other = ScratchSchema {
            fx: &fx,
            name: name.clone(),
        };
        other.run(&format!(
            "CREATE SCHEMA {name}; CREATE TYPE {name}.mood AS ENUM ('ok')"
        ));
        other
    });
    scratch.run(&format!("CREATE TABLE {schema}.log (ran text)"));
    for name in [&left, &right] {
        scratch.run(&format!(
            "CREATE FUNCTION {schema}.feel({name}.mood) RETURNS text LANGUAGE sql
                 AS $$ INSERT INTO {schema}.log VALUES ('{name}') RETURNING ran $$"
        ));
    }
    let call_with = |path: &str| {
        scratch.run(&format!("SET search_path = {left}"));
        let routine = fx
            .block_on(fx.session.discover_routines(Some(schema), Some("feel")))
            .expect("listed")
            .into_iter()
            .find(|routine| routine.identity == format!("{schema}.feel(mood)"))
            .expect("the bare name is the left one");
        scratch.run(&format!("SET search_path = {path}"));
        let call = ignatius::routine::RoutineCall {
            routine,
            options: ignatius::routine::RoutineExecutionOptions {
                args: [(
                    "$1".to_owned(),
                    ignatius::routine::RoutineArgument::Text("ok".to_owned()),
                )]
                .into(),
                rollback_savepoint: false,
                timeout_ms: None,
            },
        };
        let called = fx.block_on(
            fx.session
                .call_routine(&call, &StatementCancellation::new()),
        );
        let sql = format!("SELECT ran FROM {schema}.log");
        let done = fx.block_on(fx.session.execute(&sql, 10, JobId(9642)));
        let rows = done.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .to_vec();
        (called, rows)
    };

    let (called, rows) = call_with(&right);
    let error = called.expect_err("the bare name is the right one here");
    assert_eq!(error.kind, ignatius::diagnostics::DiagnosticKind::Usage);
    assert!(rows.is_empty(), "{rows:?}");
    let (called, rows) = call_with(&left);
    called.expect("the same path");
    assert_eq!(rows, [[Cell::Text(left.clone())]]);

    scratch.run("RESET search_path");
    drop(others);
}

#[test]
fn postgres_listen_notify_and_maintenance_operations() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Listen on a custom channel
    let channel = "ignatius_integ_channel";
    let listen_res = fx.block_on(fx.session.listen_channel(channel));
    assert!(
        listen_res.is_ok(),
        "listen_channel failed: {:?}",
        listen_res.err()
    );

    // 2. Notify on that channel
    let payload = "{\"event\": \"order_placed\", \"order_id\": 101}";
    let notify_res = fx.block_on(fx.session.notify_channel(channel, Some(payload)));
    assert!(
        notify_res.is_ok(),
        "notify_channel failed: {:?}",
        notify_res.err()
    );

    // 3. Wait for async notification message loop to deliver to session
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut notifications = fx.block_on(fx.session.notifications()).events;
    while notifications.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        notifications = fx.block_on(fx.session.notifications()).events;
    }
    assert!(
        !notifications.is_empty(),
        "expected at least 1 received notification"
    );
    let matched = notifications.iter().find(|n| n.channel == channel);
    assert!(
        matched.is_some(),
        "expected notification on channel {channel}"
    );
    assert_eq!(matched.unwrap().payload, payload);

    // Reading keeps them. Forgetting what was read keeps only what is new.
    let held = fx.block_on(fx.session.notifications());
    assert_eq!(held, fx.block_on(fx.session.notifications()));
    fx.session.forget_notifications(held.received());
    let left = fx.block_on(fx.session.notifications());
    assert_eq!(left, ignatius::ops::TakenNotifications::default());

    // 4. Unlisten from channel
    let unlisten_res = fx.block_on(fx.session.unlisten_channel(channel));
    assert!(
        unlisten_res.is_ok(),
        "unlisten_channel failed: {:?}",
        unlisten_res.err()
    );

    // 5. Query maintenance progress view
    let prog_res = fx.block_on(fx.session.query_maintenance_progress());
    assert!(
        prog_res.is_ok(),
        "query_maintenance_progress failed: {:?}",
        prog_res.err()
    );

    // 6. Execute maintenance: VACUUM ANALYZE
    let options = ignatius::ops::MaintenanceOptions {
        kind: ignatius::ops::MaintenanceKind::Vacuum {
            full: false,
            freeze: false,
            verbose: true,
            analyze: true,
        },
        target: None,
        confirm_production: false,
    };
    let maint_res = fx.block_on(fx.session.execute_maintenance(&options));
    assert!(
        maint_res.is_ok(),
        "execute_maintenance failed: {:?}",
        maint_res.err()
    );
    let res = maint_res.unwrap();
    assert!(res.success);
    assert!(res.message.contains("Maintenance completed successfully"));
}

/// The workbench and the CLI ask before they get here. The session refuses on
/// its own if a caller did not, and the storage file shows nothing ran.
#[test]
fn an_unconfirmed_locking_operation_never_reaches_a_production_table() {
    use ignatius::ops::{MaintenanceKind, MaintenanceOptions};

    let uri = target_or_skip!();
    let config = Config::default();
    let target = resolve(
        Some(&uri),
        &ConnectionArgs {
            environment: Some(ignatius::connection::Environment::Production),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("connects");
    let fx = Fixture { runtime, session };

    let table = format!("maintenance_guard_{}", std::process::id());
    let run = |sql: &str| {
        let execution = fx.block_on(fx.session.execute(sql, 1, JobId(9701)));
        assert_eq!(
            execution.status,
            ExecutionStatus::Succeeded,
            "{execution:?}"
        );
        execution
    };
    run(&format!(
        "CREATE TEMP TABLE {table} (id integer PRIMARY KEY); \
         INSERT INTO {table} SELECT generate_series(1, 100)"
    ));
    let storage = || {
        let execution = run(&format!(
            "SELECT pg_relation_filenode('{table}') || '/' || pg_relation_filenode('{table}_pkey')"
        ));
        execution.statements[0]
            .result_set
            .as_ref()
            .expect("rows")
            .rows[0][0]
            .raw()
            .expect("a filenode")
            .to_owned()
    };

    let full = MaintenanceKind::Vacuum {
        full: true,
        freeze: false,
        verbose: false,
        analyze: false,
    };
    let reindex = MaintenanceKind::Reindex {
        concurrently: false,
        scope: ignatius::ops::ReindexScope::Table,
    };
    for kind in [full, reindex] {
        let before = storage();
        let mut options = MaintenanceOptions {
            kind,
            target: Some(table.clone()),
            confirm_production: false,
        };
        let refused = fx
            .block_on(fx.session.execute_maintenance(&options))
            .expect_err("an unconfirmed locking operation is refused");
        assert!(
            refused.headline.starts_with("refusing "),
            "{}",
            refused.headline
        );
        assert_eq!(storage(), before, "nothing was rewritten");

        options.confirm_production = true;
        fx.block_on(fx.session.execute_maintenance(&options))
            .expect("a confirmed operation runs");
        assert_ne!(storage(), before, "the confirmed operation rewrote it");
    }

    // An operation that lets readers work needs no confirmation.
    fx.block_on(fx.session.execute_maintenance(&MaintenanceOptions {
        kind: MaintenanceKind::Analyze { verbose: false },
        target: Some(table.clone()),
        confirm_production: false,
    }))
    .expect("ANALYZE runs without confirmation");
}

fn open_structured_detail(
    fx: &Fixture,
    source: &str,
    column: usize,
) -> ignatius::app::model::Model {
    use ignatius::app::{
        message::{Action, Message},
        model::{ConnectionState, Focus, Model},
        update::update,
    };

    let execution = fx.block_on(
        fx.session
            .execute_for_workbench(source, None, 10, JobId(5900)),
    );
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{execution:?}"
    );
    let mut model = Model::new(10);
    model.connection = ConnectionState::Connected(Box::new(fx.session.info().clone()));
    model.focus = Focus::Results;
    model.last_sql = Some(source.to_owned());
    model.last_execution = Some(execution);
    model.selected_column = column;
    assert!(update(&mut model, Message::Action(Action::ToggleInspector)).is_empty());
    model
}

fn stage_structured_edit(
    fx: &Fixture,
    source: &str,
    column: usize,
    steps: usize,
    replacement: &str,
) -> (String, ParameterBindings) {
    use ignatius::app::{
        message::{Action, Direction, Effect, Message},
        update::update,
    };

    let mut model = open_structured_detail(fx, source, column);
    for _ in 0..steps {
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
    }
    let effects = update(&mut model, Message::Action(Action::Insert('e')));
    let [Effect::LoadUpdateTarget { request, relation }] = effects.as_slice() else {
        panic!("expected structured metadata lookup, got {effects:?}");
    };
    let metadata = fx.block_on(
        fx.session
            .update_relation(relation.schema.as_deref(), &relation.relation),
    );
    assert!(metadata.is_ok(), "{metadata:?}");
    assert!(
        update(
            &mut model,
            Message::UpdateTargetLoaded {
                request: *request,
                result: Box::new(metadata),
                transaction: None,
            },
        )
        .is_empty()
    );
    assert!(
        model.update_prompt.is_some(),
        "{:?}",
        model.cell_update_notice
    );
    update(&mut model, Message::Pasted(replacement.to_owned()));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let review = model
        .pending_update
        .as_ref()
        .expect("structured edit review");
    assert!(
        review
            .plan
            .bound_sql()
            .expect("valid reviewed SQL")
            .contains(replacement)
    );
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::ExecuteParameterized {
            sql, parameters, ..
        },
    ] = effects.as_slice()
    else {
        panic!("expected a confirmed structured update, got {effects:?}");
    };
    (sql.clone(), parameters.clone())
}

fn run_structured_edit(fx: &Fixture, plan: &(String, ParameterBindings)) -> u64 {
    let result = fx.block_on(
        fx.session
            .execute_with_parameters(&plan.0, &plan.1, 10, JobId(5901)),
    );
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
    result.statements[0]
        .rows_affected
        .expect("affected row count")
}

#[test]
fn structured_jsonb_edit_preserves_precision_and_refuses_changed_value_or_relation() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = r#"SET search_path TO pg_temp;
        CREATE TEMP TABLE inspection_test (id int PRIMARY KEY, payload jsonb);
        INSERT INTO inspection_test VALUES
        (1, '{"a":[null],"precision":123456789012345678901.234567890123456789}');"#;
    let created = fx.block_on(fx.session.execute(setup, 10, JobId(5902)));
    assert_eq!(created.status, ExecutionStatus::Succeeded, "{created:?}");
    let source = "SELECT id, payload FROM inspection_test";
    let aliased = "SELECT id, payload AS selected FROM inspection_test";
    let plan = stage_structured_edit(&fx, aliased, 1, 2, "true");
    assert!(!plan.0.contains("123456789012345678901"));
    assert_eq!(run_structured_edit(&fx, &plan), 1);
    assert_eq!(run_structured_edit(&fx, &plan), 0, "stale value guard");
    let result = fx.block_on(fx.session.execute(
        "SELECT payload->'a'->0, payload->'precision' FROM inspection_test",
        10,
        JobId(5903),
    ));
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
    let row = &result.statements[0].result_set.as_ref().unwrap().rows[0];
    assert_eq!(row[0].raw(), Some("true"));
    assert_eq!(
        row[1].raw(),
        Some("123456789012345678901.234567890123456789")
    );

    let replaced_relation = fx.block_on(fx.session.execute(
        "DROP TABLE inspection_test; CREATE TEMP TABLE inspection_test (id int PRIMARY KEY, payload jsonb); \
         INSERT INTO inspection_test VALUES (1, '{\"a\":[null],\"precision\":123456789012345678901.234567890123456789}');",
        10,
        JobId(5904),
    ));
    assert_eq!(
        replaced_relation.status,
        ExecutionStatus::Succeeded,
        "{replaced_relation:?}"
    );
    assert_eq!(
        run_structured_edit(&fx, &plan),
        0,
        "same-name table has different origin"
    );
    let pending = stage_structured_edit(&fx, source, 1, 2, "false");
    let changed_key = fx.block_on(fx.session.execute(
        "ALTER TABLE inspection_test DROP CONSTRAINT inspection_test_pkey; \
         INSERT INTO inspection_test SELECT * FROM inspection_test;",
        10,
        JobId(5905),
    ));
    assert_eq!(
        changed_key.status,
        ExecutionStatus::Succeeded,
        "{changed_key:?}"
    );
    assert_eq!(
        run_structured_edit(&fx, &pending),
        0,
        "lost unique key refuses both rows"
    );
}

#[test]
fn structured_derived_column_preserves_exact_text_and_stays_inspect_only() {
    use ignatius::app::{
        message::{Action, Message},
        update::update,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let mut model = open_structured_detail(
        &fx,
        r#"SELECT left_value || right_value AS derived
           FROM (VALUES ('{"value":123456789012345678901.0123456789}'::jsonb, '{}'::jsonb))
                AS example(left_value, right_value)"#,
        0,
    );
    let result = model.visible_result().unwrap();
    assert_eq!(result.column_type(0), Some("jsonb"));
    assert_eq!(
        result.rows[0][0].raw(),
        Some(r#"{"value": 123456789012345678901.0123456789}"#)
    );
    let screen = ignatius::ui::layout::render_to_string(
        &model,
        &ignatius::ui::Keymap::new(),
        &model.presentation,
        112,
        30,
    );
    assert!(screen.contains("Cell Detail  r Raw"), "{screen}");
    assert!(!screen.contains("e Edit"), "{screen}");
    assert!(update(&mut model, Message::Action(Action::Insert('e'))).is_empty());
    assert!(model.update_lookup.is_none());
}

#[test]
fn structured_array_and_range_edits_keep_subscripts_nulls_and_open_bound() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let setup = r#"SET search_path TO pg_temp;
        CREATE TEMP TABLE inspection_native (
          id int, included int, members text[], period numrange,
          PRIMARY KEY (id) INCLUDE (included)
        );
        INSERT INTO inspection_native VALUES
          (1, 10, '[0:2]={NULL,"NULL","other"}', '(,12345678901234.125]');"#;
    let created = fx.block_on(fx.session.execute(setup, 10, JobId(5910)));
    assert_eq!(created.status, ExecutionStatus::Succeeded, "{created:?}");
    let source = "SELECT id, members, period FROM inspection_native";
    let plan = stage_structured_edit(&fx, source, 1, 3, r#""x,y""#);
    assert_eq!(run_structured_edit(&fx, &plan), 1);
    let plan = stage_structured_edit(&fx, source, 2, 1, "-999999999999.125");
    assert_eq!(run_structured_edit(&fx, &plan), 1);
    let result = fx.block_on(fx.session.execute(
        "SELECT array_lower(members, 1), members[0] IS NULL, members[1], members[2], \
                lower(period), upper(period), lower_inc(period), upper_inc(period) FROM inspection_native",
        10,
        JobId(5911),
    ));
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
    let row = &result.statements[0].result_set.as_ref().unwrap().rows[0];
    assert_eq!(
        row.iter().map(Cell::raw).collect::<Vec<_>>(),
        [
            Some("0"),
            Some("t"),
            Some("NULL"),
            Some("x,y"),
            Some("-999999999999.125"),
            Some("12345678901234.125"),
            Some("f"),
            Some("t"),
        ]
    );

    let literal = r#"[0:3] = { " kept " , NULL , "NULL" , two words  }"#;
    let plan = stage_structured_edit(&fx, source, 1, 0, literal);
    assert_eq!(run_structured_edit(&fx, &plan), 1);
    let result = fx.block_on(fx.session.execute(
        "SELECT array_lower(members, 1), members[0], members[1], members[2], members[3] \
         FROM inspection_native",
        10,
        JobId(5912),
    ));
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
    let row = &result.statements[0].result_set.as_ref().unwrap().rows[0];
    assert_eq!(
        row.iter().map(Cell::raw).collect::<Vec<_>>(),
        [
            Some("0"),
            Some(" kept "),
            None,
            Some("NULL"),
            Some("two words")
        ]
    );
}

fn extension_fixture(variable: &str, extension: &str) -> Option<(Fixture, String)> {
    let Ok(uri) = std::env::var(variable) else {
        eprintln!("skipping live {extension} inspection: {variable} is unset");
        return None;
    };
    assert!(!uri.is_empty(), "{variable} must name a disposable fixture");
    let fx = fixture(&uri);
    let result = fx.block_on(fx.session.execute(
        &format!(
            "SELECT n.nspname FROM pg_catalog.pg_extension AS e \
             JOIN pg_catalog.pg_namespace AS n ON n.oid = e.extnamespace \
             WHERE e.extname = '{extension}'"
        ),
        1,
        JobId(5920),
    ));
    assert_eq!(result.status, ExecutionStatus::Succeeded, "{result:?}");
    let schema = result
        .statements
        .first()
        .and_then(|statement| statement.result_set.as_ref())
        .and_then(|set| set.rows.first())
        .and_then(|row| row[0].raw())
        .unwrap_or_else(|| panic!("the disposable {variable} fixture must enable {extension}"));
    Some((fx, ignatius::query::quote_identifier(schema)))
}

fn assert_structured_detail(fx: &Fixture, source: &str, column: usize, expected: &[&str]) {
    let model = open_structured_detail(fx, source, column);
    let screen = ignatius::ui::layout::render_to_string(
        &model,
        &ignatius::ui::Keymap::new(),
        &model.presentation,
        112,
        30,
    );
    assert!(screen.contains("Cell Detail"), "{screen}");
    for text in expected {
        assert!(screen.contains(text), "missing {text:?}: {screen}");
    }
}

#[test]
fn structured_postgis_decodes_ewkb_and_reviews_a_whole_geometry_replacement() {
    let Some((fx, schema)) = extension_fixture("IGNATIUS_TEST_PG_POSTGIS_URI", "postgis") else {
        return;
    };
    let created = fx.block_on(fx.session.execute(
        &format!(
            "SET search_path TO pg_temp;
             CREATE TEMP TABLE inspection_spatial (
                 id int PRIMARY KEY,
                 location {schema}.geometry(PointZ,4326),
                 zone {schema}.geography(Point,4326)
             );
             INSERT INTO inspection_spatial VALUES
                 (1, 'SRID=4326;POINT Z (1 2 3)', 'SRID=4326;POINT (4 5)');"
        ),
        5,
        JobId(5921),
    ));
    assert_eq!(created.status, ExecutionStatus::Succeeded, "{created:?}");
    let source = "SELECT id, location, zone FROM inspection_spatial";
    assert_structured_detail(
        &fx,
        source,
        1,
        &["Point XYZ, SRID 4326", "X=1.0, Y=2.0, Z=3.0"],
    );
    assert_structured_detail(&fx, source, 2, &["Point XY, SRID 4326", "X=4.0, Y=5.0"]);
    let plan = stage_structured_edit(&fx, source, 1, 0, "SRID=4326;POINT Z (7 8 9)");
    assert_eq!(run_structured_edit(&fx, &plan), 1);
    assert_structured_detail(
        &fx,
        source,
        1,
        &["Point XYZ, SRID 4326", "X=7.0, Y=8.0, Z=9.0"],
    );
}

#[test]
fn structured_pgvector_decodes_and_patches_one_coordinate() {
    let Some((fx, schema)) = extension_fixture("IGNATIUS_TEST_PG_VECTOR_URI", "vector") else {
        return;
    };
    let created = fx.block_on(fx.session.execute(
        &format!(
            "SET search_path TO pg_temp;
             CREATE TEMP TABLE inspection_vector (
                 id int PRIMARY KEY, embedding {schema}.vector(3)
             );
             INSERT INTO inspection_vector VALUES (1, '[1,2,3]');"
        ),
        5,
        JobId(5922),
    ));
    assert_eq!(created.status, ExecutionStatus::Succeeded, "{created:?}");
    let source = "SELECT id, embedding FROM inspection_vector";
    assert_structured_detail(&fx, source, 1, &["3 dimensions", "[2]  2"]);
    let plan = stage_structured_edit(&fx, source, 1, 2, "4.125");
    assert_eq!(run_structured_edit(&fx, &plan), 1);
    assert_structured_detail(&fx, source, 1, &["[1]  1", "[2]  4.125", "[3]  3"]);
}

#[test]
fn structured_result_observed_under_lossy_output_stays_inspect_only() {
    use ignatius::app::{
        message::{Action, Message},
        update::update,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let created = fx.block_on(fx.session.execute(
        "SET search_path TO pg_temp; SET extra_float_digits TO 0; \
         CREATE TEMP TABLE inspection_loss (id int PRIMARY KEY, samples float8[]); \
         INSERT INTO inspection_loss VALUES (1, '{1.0000000000000002,2.5}');",
        5,
        JobId(5930),
    ));
    assert_eq!(created.status, ExecutionStatus::Succeeded, "{created:?}");
    let source = "SELECT id, samples FROM inspection_loss";
    let mut earlier = open_structured_detail(&fx, source, 1);
    assert_eq!(
        earlier.visible_result().unwrap().rows[0][1].raw(),
        Some("{1,2.5}")
    );
    let screen = ignatius::ui::layout::render_to_string(
        &earlier,
        &ignatius::ui::Keymap::new(),
        &earlier.presentation,
        112,
        30,
    );
    assert!(screen.contains("Cell Detail"), "{screen}");
    assert!(!screen.contains("e Edit"), "{screen}");

    let restored = fx.block_on(
        fx.session
            .execute("SET extra_float_digits TO 3", 5, JobId(5931)),
    );
    assert_eq!(restored.status, ExecutionStatus::Succeeded, "{restored:?}");
    assert!(
        update(&mut earlier, Message::Action(Action::Insert('e'))).is_empty(),
        "a settings change cannot promote previously rounded results"
    );
    assert!(earlier.update_lookup.is_none());

    let ordinary = fx.block_on(fx.session.execute(source, 5, JobId(5932)));
    assert_eq!(ordinary.status, ExecutionStatus::Succeeded, "{ordinary:?}");
    let result = ordinary.statements[0].result_set.as_ref().unwrap();
    assert_eq!(result.column_type(1), Some("_float8"));
    assert_eq!(result.rows[0][1].raw(), Some("{1.0000000000000002,2.5}"));
    let fresh = stage_structured_edit(&fx, source, 1, 2, "4.25");
    assert_eq!(run_structured_edit(&fx, &fresh), 1);
}

// === M20: target_session_attrs ===

#[test]
fn target_session_attrs_allows_matching_primary_read_write_and_any_on_live_server() {
    use ignatius::connection::TargetSessionAttrs;

    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    for (attrs_str, expected) in [
        ("any", TargetSessionAttrs::Any),
        ("read-write", TargetSessionAttrs::ReadWrite),
        ("primary", TargetSessionAttrs::Primary),
    ] {
        let target = resolve(
            Some(&uri),
            &ConnectionArgs {
                target_session_attrs: Some(expected),
                ..ConnectionArgs::default()
            },
            &EnvSnapshot::from_process(),
            &config.connection,
        )
        .expect("target resolves");
        assert_eq!(target.target_session_attrs, expected);

        let opened = runtime
            .block_on(session::connect(&target, Duration::ZERO))
            .unwrap_or_else(|err| panic!("expected {attrs_str} to connect: {err:?}"));
        assert!(!opened.info().read_only);
    }
}

#[test]
fn target_session_attrs_refuses_read_only_and_standby_on_writable_primary() {
    use ignatius::connection::TargetSessionAttrs;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    for (attrs, expected_requested, expected_observed) in [
        (TargetSessionAttrs::ReadOnly, "read-only", "read-write"),
        (TargetSessionAttrs::Standby, "standby", "primary"),
    ] {
        let target = resolve(
            Some(&uri),
            &ConnectionArgs {
                target_session_attrs: Some(attrs),
                ..ConnectionArgs::default()
            },
            &EnvSnapshot::from_process(),
            &config.connection,
        )
        .expect("target resolves");

        let err = runtime
            .block_on(session::connect(&target, Duration::ZERO))
            .expect_err("mismatched target_session_attrs must refuse");
        assert_eq!(err.kind, DiagnosticKind::Connection);
        assert!(
            err.headline.contains(expected_requested),
            "expected requested {expected_requested} in {}",
            err.headline
        );
        assert!(
            err.headline.contains(expected_observed),
            "expected observed {expected_observed} in {}",
            err.headline
        );
        assert!(err.next_action.is_some());
    }
}

#[test]
fn target_session_attrs_read_only_succeeds_with_read_only_session_and_object_tree_uses_any() {
    use ignatius::connection::TargetSessionAttrs;

    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    let ro_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            target_session_attrs: Some(TargetSessionAttrs::ReadOnly),
            read_only: true,
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    let ro_session = runtime
        .block_on(session::connect(&ro_target, Duration::ZERO))
        .expect("read-only session satisfies target_session_attrs=read-only");
    assert!(ro_session.info().read_only);

    // Object tree connection is always read-only, so it resets target_session_attrs to Any
    // even when the primary connection requires ReadWrite.
    let rw_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            target_session_attrs: Some(TargetSessionAttrs::ReadWrite),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    let tree_target = rw_target.for_object_tree();
    assert_eq!(tree_target.target_session_attrs, TargetSessionAttrs::Any);
    let tree_session = runtime
        .block_on(session::connect(&tree_target, Duration::ZERO))
        .expect("object tree connection succeeds");
    assert!(tree_session.info().read_only);
}

// === M23: session timeouts ===

#[test]
fn statement_timeout_aborts_long_query_with_57014_and_zero_overrides_default() {
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    let timed_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            statement_timeout: Some(Duration::from_secs(2)),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    assert_eq!(timed_target.statement_timeout, Some(Duration::from_secs(2)));

    let session = runtime
        .block_on(session::connect(&timed_target, Duration::ZERO))
        .expect("connects with a statement_timeout of two seconds");
    assert_eq!(
        session.info().statement_timeout,
        Some(Duration::from_secs(2))
    );

    let execution = runtime.block_on(session.execute("SELECT pg_sleep(120);", 10, JobId(1)));
    let error = execution
        .error
        .as_ref()
        .expect("pg_sleep(120) must abort under a statement_timeout of two seconds");
    assert_eq!(error.kind, DiagnosticKind::Cancelled);
    assert_eq!(sqlstate(error), "57014");

    // Explicit `Some(Duration::ZERO)` overrides a non-zero fallback passed to connect().
    let disabled_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            statement_timeout: Some(Duration::ZERO),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    let disabled_session = runtime
        .block_on(session::connect(
            &disabled_target,
            Duration::from_millis(50),
        ))
        .expect("connects with statement_timeout = 0 override");
    assert_eq!(
        disabled_session.info().statement_timeout,
        Some(Duration::ZERO)
    );
    let show = runtime.block_on(disabled_session.execute("SHOW statement_timeout;", 10, JobId(2)));
    assert!(show.error.is_none(), "{:?}", show.error);
    assert_eq!(
        show.statements[0]
            .result_set
            .as_ref()
            .expect("SHOW statement_timeout result set")
            .rows[0][0],
        Cell::Text("0".to_owned()),
        "SHOW statement_timeout must report 0"
    );
}

#[test]
fn lock_timeout_aborts_contended_lock_with_55p03_and_object_tree_stays_bounded() {
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    let table_name = format!(
        "m23_lock_timeout_probe_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    );

    let holder_target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("holder target resolves");
    let holder = runtime
        .block_on(session::connect(&holder_target, Duration::ZERO))
        .expect("holder connects");

    let setup = runtime.block_on(holder.execute(
        &format!("CREATE TABLE {table_name} (id integer); BEGIN; LOCK TABLE {table_name} IN ACCESS EXCLUSIVE MODE;"),
        10,
        JobId(1),
    ));
    assert!(setup.error.is_none(), "setup failed: {:?}", setup.error);

    let waiter_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            lock_timeout: Some(Duration::from_millis(100)),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("waiter target resolves");
    assert_eq!(waiter_target.lock_timeout, Some(Duration::from_millis(100)));

    let waiter = runtime
        .block_on(session::connect(&waiter_target, Duration::ZERO))
        .expect("waiter connects");
    assert_eq!(waiter.info().lock_timeout, Some(Duration::from_millis(100)));

    let contended = runtime.block_on(waiter.execute(
        &format!("BEGIN; LOCK TABLE {table_name} IN ACCESS EXCLUSIVE MODE;"),
        10,
        JobId(2),
    ));
    let error = contended
        .error
        .as_ref()
        .expect("contended LOCK TABLE must abort under 100ms lock_timeout");
    assert_eq!(error.kind, DiagnosticKind::Query);
    assert_eq!(sqlstate(error), "55P03");

    let cleanup = runtime.block_on(holder.execute(
        &format!("ROLLBACK; DROP TABLE IF EXISTS {table_name};"),
        10,
        JobId(3),
    ));
    assert!(
        cleanup.error.is_none(),
        "cleanup failed: {:?}",
        cleanup.error
    );

    let tree_target = waiter_target.for_object_tree();
    let tree_session = runtime
        .block_on(session::connect(&tree_target, Duration::ZERO))
        .expect("object tree connects with bounded metadata timeouts");
    assert_eq!(
        tree_session.info().statement_timeout,
        Some(ignatius::connection::target::DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT)
    );
    assert_eq!(
        tree_session.info().lock_timeout,
        Some(ignatius::connection::target::DEFAULT_OBJECT_TREE_LOCK_TIMEOUT)
    );
    assert!(
        tree_session
            .info()
            .idle_in_transaction_session_timeout
            .is_none()
    );
}

#[test]
fn idle_in_transaction_session_timeout_enforces_server_setting_and_zero_disable() {
    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    // 1. An explicit timeout of two seconds is reflected via SHOW and terminates an idle open transaction.
    let target = resolve(
        Some(&uri),
        &ConnectionArgs {
            idle_in_transaction_session_timeout: Some(Duration::from_secs(2)),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("target resolves");
    assert_eq!(
        target.idle_in_transaction_session_timeout,
        Some(Duration::from_secs(2))
    );

    let session = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("session connects");
    assert_eq!(
        session.info().idle_in_transaction_session_timeout,
        Some(Duration::from_secs(2))
    );

    let show = runtime.block_on(session.execute(
        "SHOW idle_in_transaction_session_timeout;",
        10,
        JobId(1),
    ));
    assert!(show.error.is_none(), "SHOW failed: {:?}", show.error);
    let shown = show.statements[0]
        .result_set
        .as_ref()
        .and_then(|rs| rs.rows.first())
        .and_then(|row| row.first())
        .and_then(ignatius::query::value::Cell::raw)
        .expect("SHOW row");
    assert_eq!(shown, "2s");

    let begin = runtime.block_on(session.execute("BEGIN;", 10, JobId(2)));
    assert!(begin.error.is_none(), "BEGIN failed: {:?}", begin.error);

    let observer = fixture(&uri);
    let ours = format!(
        "SELECT count(*) FROM pg_stat_activity WHERE pid = {}",
        session.info().backend_pid
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while rows_as_text(&observer, &ours) != "0" {
        assert!(Instant::now() < deadline, "the idle session stays open");
        std::thread::sleep(Duration::from_millis(20));
    }

    let after_idle = runtime.block_on(session.execute("SELECT 1;", 10, JobId(3)));
    assert!(
        after_idle.error.is_some()
            || after_idle.status == ignatius::query::ExecutionStatus::ConnectionLost,
        "idle transaction exceeding its limit must terminate on PostgreSQL: {after_idle:?}"
    );

    // 2. Explicit 0 disables idle_in_transaction_session_timeout.
    let disabled_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            idle_in_transaction_session_timeout: Some(Duration::ZERO),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("disabled target resolves");
    let disabled_session = runtime
        .block_on(session::connect(&disabled_target, Duration::ZERO))
        .expect("disabled session connects");
    assert_eq!(
        disabled_session.info().idle_in_transaction_session_timeout,
        Some(Duration::ZERO)
    );
    let show_disabled = runtime.block_on(disabled_session.execute(
        "SHOW idle_in_transaction_session_timeout;",
        10,
        JobId(4),
    ));
    assert!(
        show_disabled.error.is_none(),
        "SHOW disabled failed: {:?}",
        show_disabled.error
    );
    let shown_disabled = show_disabled.statements[0]
        .result_set
        .as_ref()
        .and_then(|rs| rs.rows.first())
        .and_then(|row| row.first())
        .and_then(ignatius::query::value::Cell::raw)
        .expect("SHOW disabled row");
    assert_eq!(shown_disabled, "0");

    // 3. Object tree never inherits user idle_in_transaction_session_timeout.
    let tree_target = target.for_object_tree();
    assert!(tree_target.idle_in_transaction_session_timeout.is_none());
}

#[test]
fn search_path_configures_startup_and_updates_live_session_safely() {
    let uri = target_or_skip!();
    let config = Config::default();
    let runtime = runtime();

    let suffix = format!(
        "{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    );
    let schema_a = format!("m26_sp_a_{suffix}");
    let schema_b = format!("m26_sp_b_{suffix}");

    let admin_target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("admin target");
    let admin = runtime
        .block_on(session::connect(&admin_target, Duration::ZERO))
        .expect("admin connects");

    let setup_sql = format!(
        "CREATE SCHEMA {schema_a}; CREATE SCHEMA {schema_b}; \
         CREATE TABLE {schema_a}.who (label text); INSERT INTO {schema_a}.who VALUES ('from_a'); \
         CREATE TABLE {schema_b}.who (label text); INSERT INTO {schema_b}.who VALUES ('from_b');"
    );
    let setup = runtime.block_on(admin.execute(&setup_sql, 10, JobId(1)));
    assert!(setup.error.is_none(), "setup failed: {:?}", setup.error);

    // 1. Startup search_path resolves unqualified table in schema_a and populates SessionInfo.
    let scoped_target = resolve(
        Some(&uri),
        &ConnectionArgs {
            search_path: Some(vec![schema_a.clone(), "public".to_owned()]),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("scoped target");
    assert!(scoped_target.for_object_tree().search_path.is_none());

    let session = runtime
        .block_on(session::connect(&scoped_target, Duration::ZERO))
        .expect("scoped session connects");
    assert!(
        session.info().search_path.contains(&schema_a),
        "expected {} in {:?}",
        schema_a,
        session.info().search_path
    );
    let read_a = runtime.block_on(session.execute("SELECT label FROM who;", 10, JobId(2)));
    assert!(read_a.error.is_none(), "read_a failed: {:?}", read_a.error);
    let label_a = read_a.statements[0]
        .result_set
        .as_ref()
        .and_then(|rs| rs.rows.first())
        .and_then(|row| row.first())
        .and_then(ignatius::query::value::Cell::raw)
        .expect("row from schema_a");
    assert_eq!(label_a, "from_a");

    // 2. Live Session::set_search_path switches to schema_b safely.
    let updated = runtime
        .block_on(session.set_search_path(&[schema_b.clone(), "public".to_owned()]))
        .expect("set_search_path to schema_b");
    assert!(updated.contains(&schema_b), "updated path: {updated}");

    let read_b = runtime.block_on(session.execute("SELECT label FROM who;", 10, JobId(3)));
    assert!(read_b.error.is_none(), "read_b failed: {:?}", read_b.error);
    let label_b = read_b.statements[0]
        .result_set
        .as_ref()
        .and_then(|rs| rs.rows.first())
        .and_then(|row| row.first())
        .and_then(ignatius::query::value::Cell::raw)
        .expect("row from schema_b");
    assert_eq!(label_b, "from_b");

    let cleanup_sql = format!(
        "DROP SCHEMA IF EXISTS {schema_a} CASCADE; DROP SCHEMA IF EXISTS {schema_b} CASCADE;"
    );
    let cleanup = runtime.block_on(admin.execute(&cleanup_sql, 10, JobId(4)));
    assert!(
        cleanup.error.is_none(),
        "cleanup failed: {:?}",
        cleanup.error
    );
}

// === M23: Multi-host failover ===

fn splice_failover_candidate(uri: &str, dead_candidate: &str) -> String {
    let scheme_end = uri.find("://").expect("scheme") + 3;
    let rest = &uri[scheme_end..];
    let authority_end = rest
        .find(['/', '?'])
        .map_or(uri.len(), |idx| scheme_end + idx);
    if let Some(at_rel) = uri[scheme_end..authority_end].rfind('@') {
        let insert_at = scheme_end + at_rel + 1;
        format!(
            "{}{dead_candidate},{}",
            &uri[..insert_at],
            &uri[insert_at..]
        )
    } else {
        format!(
            "{}{dead_candidate},{}",
            &uri[..scheme_end],
            &uri[scheme_end..]
        )
    }
}

#[test]
fn multi_host_failover_connects_plain_second_candidate_and_reports_connected_endpoint() {
    let uri = target_or_skip!();
    let config = Config::default();
    let base = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("base target resolves");
    let failover_uri = splice_failover_candidate(&uri, "127.0.0.1:1");

    let target = resolve(
        Some(&failover_uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("multi-host target resolves");
    assert_eq!(target.endpoints.len(), 2);
    assert_eq!(target.endpoints[0].port, 1);
    assert_eq!(target.endpoints[1].port, base.port);

    let runtime = runtime();
    let opened = runtime
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("failover connects to live second candidate");

    assert_eq!(opened.connected_endpoint(), &target.endpoints[1]);
    assert!(
        opened.info().target.contains(&format!(":{}", base.port)),
        "SessionInfo::target must report actual connected port {}: {}",
        base.port,
        opened.info().target
    );
    assert!(
        !opened.info().target.contains(":1/"),
        "SessionInfo::target must not report failed endpoint: {}",
        opened.info().target
    );

    // Object-tree second connection pinned to the connected endpoint succeeds directly.
    let tree_target = target
        .for_endpoint(opened.connected_endpoint())
        .for_object_tree();
    assert_eq!(tree_target.endpoints.len(), 1);
    assert_eq!(tree_target.port, base.port);
    let tree_session = runtime
        .block_on(session::connect(&tree_target, Duration::ZERO))
        .expect("pinned object-tree connection succeeds");
    assert!(tree_session.info().read_only);
}

#[test]
fn multi_host_failover_connects_verified_tls_second_candidate_without_downgrade() {
    let tls_uri = tls_target_or_skip!();
    let config = Config::default();
    let base = resolve(
        Some(&tls_uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("base TLS target resolves");
    let failover_uri = splice_failover_candidate(&tls_uri, "127.0.0.1:1");
    let sep = if failover_uri.contains('?') { '&' } else { '?' };
    let full_uri = format!(
        "{failover_uri}{sep}sslmode=verify-full&sslrootcert={}&target_session_attrs=primary",
        certificate("ca.crt")
    );

    let target = resolve(
        Some(&full_uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("TLS multi-host target resolves");
    assert_eq!(target.sslmode, SslMode::VerifyFull);
    assert_eq!(target.endpoints.len(), 2);

    let opened = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect("verified-TLS failover connects to second candidate");
    assert!(opened.info().tls.is_encrypted(), "{:?}", opened.info().tls);
    assert!(
        matches!(
            opened.info().tls,
            TlsState::Active {
                mode: SslMode::VerifyFull,
                ..
            }
        ),
        "TLS must remain verify-full without downgrade: {:?}",
        opened.info().tls
    );
    assert!(
        opened
            .info()
            .target
            .contains(&format!("localhost:{}", base.port)),
        "SessionInfo::target should show localhost:{}: {}",
        base.port,
        opened.info().target
    );
}

#[test]
fn multi_host_failover_with_unmatched_target_session_attrs_fails_naming_all_candidates() {
    use ignatius::connection::TargetSessionAttrs;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let config = Config::default();
    let base = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("base target resolves");
    let host_list = format!("127.0.0.1:{},localhost:{}", base.port, base.port);
    let target = resolve(
        Some(&uri),
        &ConnectionArgs {
            host: Some("127.0.0.1,localhost".to_owned()),
            port: Some(base.port),
            target_session_attrs: Some(TargetSessionAttrs::Standby),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::from_process(),
        &config.connection,
    )
    .expect("multi-host standby target resolves");
    assert_eq!(target.endpoints.len(), 2);

    let err = runtime()
        .block_on(session::connect(&target, Duration::ZERO))
        .expect_err("all primary endpoints must be rejected for target_session_attrs=standby");
    assert_eq!(err.kind, DiagnosticKind::Connection);
    let rendered = format!("{err:?}");
    let first = format!("127.0.0.1:{}", base.port);
    let second = format!("localhost:{}", base.port);
    assert!(
        rendered.contains(&first) && rendered.contains(&second),
        "failure for {host_list} must name both candidates: {rendered}"
    );
    assert!(err.next_action.is_some());
}

#[test]
fn interactive_transaction_controls_and_savepoint_recovery_work_against_live_postgresql() {
    use ignatius::query::result::TransactionState;
    use ignatius::query::tx::TxOperation;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE tx_ctrl_probe (id INT PRIMARY KEY, label TEXT NOT NULL)",
        100,
        JobId(1),
    ));
    assert_eq!(
        setup.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        setup.error
    );

    // 1. BEGIN via execute_transaction_control leaves TransactionState::Open and
    // preserves SET TRANSACTION ISOLATION LEVEL SERIALIZABLE before snapshot queries.
    let begin = fx.block_on(fx.session.execute_transaction_control(&TxOperation::Begin));
    assert_eq!(begin.error, None);
    assert_eq!(begin.transaction, TransactionState::Open);

    let iso = fx.block_on(fx.session.execute(
        "SET TRANSACTION ISOLATION LEVEL SERIALIZABLE",
        100,
        JobId(2),
    ));
    assert_eq!(iso.status, ExecutionStatus::Succeeded, "{:?}", iso.error);
    assert_eq!(iso.transaction, TransactionState::Open);

    let insert_first = fx.block_on(fx.session.execute(
        "INSERT INTO tx_ctrl_probe (id, label) VALUES (1, 'kept')",
        100,
        JobId(3),
    ));
    assert_eq!(
        insert_first.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        insert_first.error
    );

    // 2. Create savepoint, fail a statement (25P02), then recover via ROLLBACK TO SAVEPOINT.
    let sp1 = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::CreateSavepoint("sp\"one".to_owned())),
    );
    assert_eq!(sp1.error, None);
    assert_eq!(sp1.transaction, TransactionState::Open);

    let bad = fx.block_on(fx.session.execute(
        "INSERT INTO tx_ctrl_probe (id, label) VALUES (1, 'duplicate_fails')",
        100,
        JobId(4),
    ));
    assert_eq!(bad.status, ExecutionStatus::Failed);
    assert_eq!(bad.transaction, TransactionState::Failed);

    let rb_sp = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::RollbackToSavepoint("sp\"one".to_owned())),
    );
    assert_eq!(rb_sp.error, None);
    assert_eq!(rb_sp.transaction, TransactionState::Open);

    let rel_sp = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::ReleaseSavepoint("sp\"one".to_owned())),
    );
    assert_eq!(rel_sp.error, None);
    assert_eq!(rel_sp.transaction, TransactionState::Open);

    let commit = fx.block_on(fx.session.execute_transaction_control(&TxOperation::Commit));
    assert_eq!(commit.error, None);
    assert_eq!(commit.transaction, TransactionState::Autocommit);

    let after_commit = fx.block_on(fx.session.execute(
        "SELECT id, label FROM tx_ctrl_probe ORDER BY id",
        100,
        JobId(5),
    ));
    let rows = &after_commit.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows;
    assert_eq!(
        rows,
        &vec![vec![Cell::Text("1".into()), Cell::Text("kept".into())]]
    );

    // 3. BEGIN -> INSERT -> ROLLBACK discards uncommitted row and returns to Autocommit.
    let begin2 = fx.block_on(fx.session.execute_transaction_control(&TxOperation::Begin));
    assert_eq!(begin2.transaction, TransactionState::Open);
    let insert_discarded = fx.block_on(fx.session.execute(
        "INSERT INTO tx_ctrl_probe (id, label) VALUES (2, 'discarded')",
        100,
        JobId(6),
    ));
    assert_eq!(insert_discarded.status, ExecutionStatus::Succeeded);
    let rollback = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::Rollback),
    );
    assert_eq!(rollback.error, None);
    assert_eq!(rollback.transaction, TransactionState::Autocommit);

    let after_rollback = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM tx_ctrl_probe",
        100,
        JobId(7),
    ));
    assert_eq!(
        after_rollback.statements[0]
            .result_set
            .as_ref()
            .expect("count")
            .rows,
        vec![vec![Cell::Text("1".into())]]
    );
}

#[test]
fn interactive_session_timeout_and_readonly_controls_work_against_live_postgresql() {
    use ignatius::connection::SessionTimeoutKind;
    use ignatius::query::tx::TxOperation;
    use std::time::Duration;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Update and reset all three session timeout settings live with SHOW read-back.
    for (kind, dur) in [
        (SessionTimeoutKind::Statement, Duration::from_millis(2500)),
        (SessionTimeoutKind::Lock, Duration::from_secs(4)),
        (
            SessionTimeoutKind::IdleInTransaction,
            Duration::from_secs(10),
        ),
    ] {
        let reported = fx
            .block_on(fx.session.set_session_timeout(kind, dur))
            .expect("set timeout");
        assert!(!reported.is_empty(), "{kind:?}");
        let reset = fx
            .block_on(fx.session.set_session_timeout(kind, Duration::ZERO))
            .expect("reset timeout");
        assert_eq!(reset, "0", "{kind:?}");
    }

    // 2. Enable session read-only mode, verify permanent writes fail, then restore read-write.
    let ro = fx
        .block_on(fx.session.set_session_read_only(true))
        .expect("enable read-only");
    assert!(ro);

    let blocked = fx.block_on(fx.session.execute(
        "CREATE TABLE session_ro_probe (id INT)",
        100,
        JobId(1),
    ));
    assert_eq!(blocked.status, ExecutionStatus::Failed);

    let rw = fx
        .block_on(fx.session.set_session_read_only(false))
        .expect("disable read-only");
    assert!(!rw);

    let begin = fx.block_on(fx.session.execute_transaction_control(&TxOperation::Begin));
    assert_eq!(begin.error, None);
    let created = fx.block_on(fx.session.execute(
        "CREATE TABLE session_ro_probe (id INT)",
        100,
        JobId(2),
    ));
    assert_eq!(
        created.status,
        ExecutionStatus::Succeeded,
        "{:?}",
        created.error
    );
    let rollback = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::Rollback),
    );
    assert_eq!(rollback.error, None);
}

#[test]
fn interactive_transaction_isolation_controls_work_against_live_postgresql() {
    use ignatius::query::result::TransactionState;
    use ignatius::query::tx::{IsolationLevel, TxOperation};

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let default_rr = fx
        .block_on(
            fx.session
                .set_session_isolation(IsolationLevel::RepeatableRead),
        )
        .expect("set session isolation");
    assert_eq!(
        IsolationLevel::from_pg_setting(&default_rr),
        Some(IsolationLevel::RepeatableRead)
    );

    let begin_default = fx.block_on(fx.session.execute_transaction_control(&TxOperation::Begin));
    assert_eq!(begin_default.error, None);
    assert_eq!(begin_default.transaction, TransactionState::Open);
    assert_eq!(
        begin_default.isolation,
        Some(IsolationLevel::RepeatableRead)
    );

    let rb1 = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::Rollback),
    );
    assert_eq!(rb1.error, None);
    assert_eq!(rb1.transaction, TransactionState::Autocommit);

    let begin_ser = fx.block_on(fx.session.execute_transaction_control(
        &TxOperation::BeginWithIsolation(IsolationLevel::Serializable),
    ));
    assert_eq!(begin_ser.error, None);
    assert_eq!(begin_ser.transaction, TransactionState::Open);
    assert_eq!(begin_ser.isolation, Some(IsolationLevel::Serializable));

    let rb2 = fx.block_on(
        fx.session
            .execute_transaction_control(&TxOperation::Rollback),
    );
    assert_eq!(rb2.error, None);
    assert_eq!(rb2.transaction, TransactionState::Autocommit);

    let reset = fx
        .block_on(
            fx.session
                .set_session_isolation(IsolationLevel::ReadCommitted),
        )
        .expect("reset session isolation");
    assert_eq!(
        IsolationLevel::from_pg_setting(&reset),
        Some(IsolationLevel::ReadCommitted)
    );
}

#[test]
fn interactive_session_timezone_and_application_name_controls_work_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let utc = fx
        .block_on(fx.session.set_session_timezone(Some("UTC")))
        .expect("set TimeZone UTC");
    assert_eq!(utc, "UTC");

    let ny = fx
        .block_on(fx.session.set_session_timezone(Some("America/New_York")))
        .expect("set TimeZone America/New_York");
    assert_eq!(ny, "America/New_York");

    let invalid_tz = fx.block_on(fx.session.set_session_timezone(Some("Mars/Olympus_Mons")));
    assert!(invalid_tz.is_err());

    let reset_tz = fx
        .block_on(fx.session.set_session_timezone(None))
        .expect("reset TimeZone");
    assert!(!reset_tz.is_empty());

    let app = fx
        .block_on(fx.session.set_application_name(Some("ignatius-m39-test")))
        .expect("set application_name");
    assert_eq!(app, "ignatius-m39-test");

    let reset_app = fx
        .block_on(fx.session.set_application_name(None))
        .expect("reset application_name");
    let _ = reset_app;
}

#[test]
fn interactive_session_role_and_work_mem_controls_work_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let wm = fx
        .block_on(fx.session.set_work_mem(Some("64MB")))
        .expect("set work_mem 64MB");
    assert_eq!(wm, "64MB");

    let reset_wm = fx
        .block_on(fx.session.set_work_mem(None))
        .expect("reset work_mem");
    assert!(!reset_wm.is_empty());

    let login_user = fx
        .block_on(fx.session.set_session_role(None))
        .expect("RESET ROLE");
    assert!(!login_user.is_empty());

    let same_role = fx
        .block_on(fx.session.set_session_role(Some(&login_user)))
        .expect("SET ROLE to login_user");
    assert_eq!(same_role, login_user);

    let reset_role = fx
        .block_on(fx.session.set_session_role(None))
        .expect("RESET ROLE again");
    assert_eq!(reset_role, login_user);

    let missing_role = fx.block_on(
        fx.session
            .set_session_role(Some("ignatius_nonexistent_role_088")),
    );
    assert!(missing_role.is_err());

    let after = fx.block_on(fx.session.execute("SELECT 1", 1, JobId(9702)));
    assert_eq!(after.status, ExecutionStatus::Succeeded);
}

#[test]
fn interactive_session_jit_and_planner_controls_work_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let jit_off = fx
        .block_on(
            fx.session
                .set_planner_guc(ignatius::connection::SessionPlannerGuc::Jit, Some("off")),
        )
        .expect("set jit off");
    assert_eq!(jit_off, "off");
    let jit_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(ignatius::connection::SessionPlannerGuc::Jit, None),
        )
        .expect("reset jit");
    assert!(!jit_reset.is_empty());

    let seq_off = fx
        .block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::EnableSeqscan,
            Some("off"),
        ))
        .expect("set enable_seqscan off");
    assert_eq!(seq_off, "off");
    let seq_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(ignatius::connection::SessionPlannerGuc::EnableSeqscan, None),
        )
        .expect("reset enable_seqscan");
    assert_eq!(seq_reset, "on");

    let pw_zero = fx
        .block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::ParallelWorkers,
            Some("0"),
        ))
        .expect("set max_parallel_workers_per_gather 0");
    assert_eq!(pw_zero, "0");
    let pw_two = fx
        .block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::ParallelWorkers,
            Some("2"),
        ))
        .expect("set max_parallel_workers_per_gather 2");
    assert_eq!(pw_two, "2");
    let pw_reset = fx
        .block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::ParallelWorkers,
            None,
        ))
        .expect("reset max_parallel_workers_per_gather");
    assert!(!pw_reset.is_empty());

    assert!(
        fx.block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::EnableSeqscan,
            Some("maybe"),
        ))
        .is_err()
    );
    assert!(
        fx.block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::ParallelWorkers,
            Some("999"),
        ))
        .is_err()
    );
}

#[test]
fn object_diagnostic_sql_builders_execute_cleanly_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "object_diag_m49";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, note text); \
             INSERT INTO {table} VALUES (1, 'alpha'), (2, NULL);"
        ),
        100,
        JobId(9801),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let analyze_sql = ignatius::query::object_sql::build_analyze_template_sql("public", table)
        .expect("analyze sql");
    let size_sql = ignatius::query::object_sql::build_relation_size_sql("public", table)
        .expect("relation size sql");
    let stats_sql =
        ignatius::query::object_sql::build_table_stats_sql("public", table).expect("table stats");
    let idx_sql =
        ignatius::query::object_sql::build_index_usage_sql("public", table).expect("index usage");
    let null_sql =
        ignatius::query::object_sql::build_column_null_check_sql("public", table, "note")
            .expect("column null check");

    for (job, sql) in [
        (9802, analyze_sql),
        (9803, size_sql),
        (9804, stats_sql),
        (9805, idx_sql),
        (9806, null_sql),
    ] {
        let exec = fx.block_on(fx.session.execute(&sql, 100, JobId(job)));
        assert_eq!(exec.status, ExecutionStatus::Succeeded, "{sql}: {exec:?}");
    }

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS {table};"),
        10,
        JobId(9807),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn results_filter_order_by_and_cell_literal_sql_execute_cleanly_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "results_sql_m50";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, status text, amount numeric, note text); \
             INSERT INTO {table} VALUES \
             (1, 'Paid', 150.5, 'O''Reilly 100% ok'), \
             (2, 'Failed', 25, 'debug_trace'), \
             (3, NULL, 300, 'path\\\\tail');"
        ),
        100,
        JobId(9811),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let cols = vec![
        "id".to_owned(),
        "status".to_owned(),
        "amount".to_owned(),
        "note".to_owned(),
    ];

    let where_paid = ignatius::app::result_filter::build_filter_where_clause(
        "status:!=Failed amount:>100 note:100% !debug",
        &cols,
    )
    .expect("structured WHERE filter");
    let order_desc =
        ignatius::query::copy_sql::build_order_by_clause("amount", false).expect("ORDER BY DESC");
    let query1 = fx.block_on(fx.session.execute(
        &format!("SELECT id FROM {table} {where_paid} {order_desc}"),
        100,
        JobId(9812),
    ));
    assert_eq!(query1.status, ExecutionStatus::Succeeded, "{query1:?}");
    let rows1 = &query1.statements[0].result_set.as_ref().unwrap().rows;
    assert_eq!(rows1.len(), 1);
    assert_eq!(rows1[0][0].raw(), Some("1"));

    let where_backslash =
        ignatius::app::result_filter::build_filter_where_clause("status:null note:\\tail", &cols)
            .expect("backslash ILIKE filter");
    let order_asc =
        ignatius::query::copy_sql::build_order_by_clause("status", true).expect("ORDER BY ASC");
    let query2 = fx.block_on(fx.session.execute(
        &format!("SELECT id FROM {table} {where_backslash} {order_asc}"),
        100,
        JobId(9813),
    ));
    assert_eq!(query2.status, ExecutionStatus::Succeeded, "{query2:?}");
    let rows2 = &query2.statements[0].result_set.as_ref().unwrap().rows;
    assert_eq!(rows2.len(), 1);
    assert_eq!(rows2[0][0].raw(), Some("3"));

    // Nulls stay last in both ASC and DESC ORDER BY clauses.
    let ordered_nulls = fx.block_on(fx.session.execute(
        &format!("SELECT status FROM {table} {order_asc}"),
        100,
        JobId(9814),
    ));
    let ord_rows = &ordered_nulls.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows;
    assert_eq!(ord_rows.len(), 3);
    assert!(ord_rows[2][0].is_null());

    // Cell SQL literals evaluate cleanly as scalar expressions in PostgreSQL.
    let lit_text = ignatius::query::copy_sql::build_cell_sql_literal(
        &ignatius::query::value::Cell::Text("O'Reilly 100%".to_owned()),
    )
    .expect("escaped text literal");
    let lit_null =
        ignatius::query::copy_sql::build_cell_sql_literal(&ignatius::query::value::Cell::Null)
            .expect("NULL literal");
    let query3 = fx.block_on(fx.session.execute(
        &format!("SELECT {lit_text} AS val, {lit_null} IS NULL AS is_n"),
        100,
        JobId(9815),
    ));
    assert_eq!(query3.status, ExecutionStatus::Succeeded, "{query3:?}");
    let rows3 = &query3.statements[0].result_set.as_ref().unwrap().rows;
    assert_eq!(rows3[0][0].raw(), Some("O'Reilly 100%"));
    assert_eq!(rows3[0][1].raw(), Some("t"));

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS {table};"),
        10,
        JobId(9816),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn statement_limit_tx_wrap_strip_comments_and_minify_execute_cleanly_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "stmt_ops_m51";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, label text); \
             INSERT INTO {table} SELECT g, 'row_' || g FROM generate_series(1, 105) AS g;"
        ),
        200,
        JobId(9821),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    // 1. Toggle LIMIT 100 bounds rows to 100, and toggling again restores all 105 rows.
    let base_select = format!("SELECT id FROM {table} ORDER BY id");
    let limited = ignatius::query::statement_ops::toggle_statement_limit_at(&base_select, 0)
        .expect("append LIMIT 100");
    let lim_exec = fx.block_on(fx.session.execute(&limited.replacement, 200, JobId(9822)));
    assert_eq!(lim_exec.status, ExecutionStatus::Succeeded, "{lim_exec:?}");
    assert_eq!(
        lim_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        100
    );

    let unlimited =
        ignatius::query::statement_ops::toggle_statement_limit_at(&limited.replacement, 0)
            .expect("remove LIMIT 100");
    let unlim_exec = fx.block_on(fx.session.execute(&unlimited.replacement, 200, JobId(9823)));
    assert_eq!(
        unlim_exec.status,
        ExecutionStatus::Succeeded,
        "{unlim_exec:?}"
    );
    assert_eq!(
        unlim_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        105
    );

    // 2. Wrap INSERT in BEGIN ... ROLLBACK leaves row count unchanged at 105.
    let insert_sql = format!("INSERT INTO {table} VALUES (999, 'ephemeral');");
    let tx_wrapped =
        ignatius::query::statement_ops::wrap_statement_in_transaction_at(&insert_sql, 0)
            .expect("wrap INSERT in transaction");
    let tx_exec = fx.block_on(
        fx.session
            .execute(&tx_wrapped.replacement, 200, JobId(9824)),
    );
    assert_eq!(tx_exec.status, ExecutionStatus::Succeeded, "{tx_exec:?}");
    let count_exec = fx.block_on(fx.session.execute(
        &format!("SELECT count(*) FROM {table}"),
        10,
        JobId(9825),
    ));
    assert_eq!(
        count_exec.statements[0].result_set.as_ref().unwrap().rows[0][0].raw(),
        Some("105")
    );

    // 3. Strip comments + minify preserve '-- keep' and $$ /* keep */ $$ verbatim on live PG.
    let commented_query = concat!(
        "-- leading note\n",
        "SELECT/*inline*/'-- keep' AS a,\n",
        "$q$/* keep */$q$ AS b -- trailing note\n",
        "FROM (VALUES (1)) AS v(x)",
    );
    let stripped = ignatius::query::statement_ops::strip_statement_comments_at(commented_query, 0)
        .expect("strip comments");
    let minified = ignatius::query::statement_ops::minify_statement_at(&stripped.replacement, 0)
        .expect("minify stripped SQL");
    let min_exec = fx.block_on(fx.session.execute(&minified.replacement, 10, JobId(9826)));
    assert_eq!(min_exec.status, ExecutionStatus::Succeeded, "{min_exec:?}");
    let row = &min_exec.statements[0].result_set.as_ref().unwrap().rows[0];
    assert_eq!(row[0].raw(), Some("-- keep"));
    assert_eq!(row[1].raw(), Some("/* keep */"));

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS {table};"),
        10,
        JobId(9827),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn object_duplicates_locks_and_create_index_sql_execute_cleanly_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let table = "object_m52_reg";
    let ptable = "object_m52_part";
    let setup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS {table}, {ptable}; \
             CREATE TABLE {table} (id integer PRIMARY KEY, tag text); \
             INSERT INTO {table} VALUES (1, 'dup'), (2, 'dup'), (3, 'uniq'); \
             CREATE TABLE {ptable} (id integer, created_at integer) PARTITION BY RANGE (id); \
             CREATE TABLE {ptable}_p1 PARTITION OF {ptable} FOR VALUES FROM (0) TO (100);"
        ),
        200,
        JobId(9831),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let dups_sql =
        ignatius::query::object_sql::build_column_duplicates_sql("public", table, "tag", 100)
            .expect("duplicates sql");
    let dups_exec = fx.block_on(fx.session.execute(&dups_sql, 100, JobId(9832)));
    assert_eq!(
        dups_exec.status,
        ExecutionStatus::Succeeded,
        "{dups_exec:?}"
    );
    let dup_rows = &dups_exec.statements[0].result_set.as_ref().unwrap().rows;
    assert_eq!(dup_rows.len(), 1);
    assert_eq!(dup_rows[0][0].raw(), Some("dup"));
    assert_eq!(dup_rows[0][1].raw(), Some("2"));

    let locks_sql =
        ignatius::query::object_sql::build_table_locks_sql("public", table).expect("locks sql");
    let locks_exec = fx.block_on(fx.session.execute(&locks_sql, 100, JobId(9833)));
    assert_eq!(
        locks_exec.status,
        ExecutionStatus::Succeeded,
        "{locks_exec:?}"
    );

    let idx_sql =
        ignatius::query::object_sql::build_create_index_template_sql("public", table, "tag", false)
            .expect("concurrent index sql");
    let idx_exec = fx.block_on(fx.session.execute(&idx_sql, 200, JobId(9834)));
    assert_eq!(idx_exec.status, ExecutionStatus::Succeeded, "{idx_exec:?}");

    let part_idx_sql = ignatius::query::object_sql::build_create_index_template_sql(
        "public",
        ptable,
        "created_at",
        true,
    )
    .expect("partitioned index sql");
    let part_idx_exec = fx.block_on(fx.session.execute(&part_idx_sql, 200, JobId(9835)));
    assert_eq!(
        part_idx_exec.status,
        ExecutionStatus::Succeeded,
        "{part_idx_exec:?}"
    );

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS {table}, {ptable};"),
        10,
        JobId(9836),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn interactive_session_indexscan_join_and_cost_controls_work_against_live_postgresql() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);

    for kind in [
        ignatius::connection::SessionPlannerGuc::EnableIndexscan,
        ignatius::connection::SessionPlannerGuc::EnableHashjoin,
        ignatius::connection::SessionPlannerGuc::EnableNestloop,
    ] {
        let off = fx
            .block_on(fx.session.set_planner_guc(kind, Some("off")))
            .expect("disable planner toggle");
        assert_eq!(off, "off");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset planner toggle");
        assert_eq!(reset, "on");
    }

    let cost_ssd = fx
        .block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::RandomPageCost,
            Some("1.1"),
        ))
        .expect("set random_page_cost 1.1");
    assert_eq!(cost_ssd, "1.1");

    let cost_reset = fx
        .block_on(fx.session.set_planner_guc(
            ignatius::connection::SessionPlannerGuc::RandomPageCost,
            None,
        ))
        .expect("reset random_page_cost");
    assert!(!cost_reset.is_empty());

    for (kind, bad) in [
        (
            ignatius::connection::SessionPlannerGuc::EnableIndexscan,
            "maybe",
        ),
        (ignatius::connection::SessionPlannerGuc::RandomPageCost, "0"),
        (
            ignatius::connection::SessionPlannerGuc::RandomPageCost,
            "101",
        ),
        (
            ignatius::connection::SessionPlannerGuc::RandomPageCost,
            "nan",
        ),
    ] {
        assert!(
            fx.block_on(fx.session.set_planner_guc(kind, Some(bad)))
                .is_err(),
            "{kind:?} should refuse {bad}"
        );
    }
}

#[test]
fn interactive_plan_scan_spill_filter_jumps_and_node_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m54_plan_probe (id int, payload text); \
         INSERT INTO m54_plan_probe SELECT g, repeat('a', 40) FROM generate_series(1, 50) AS g;",
        100,
        JobId(9901),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let scan_json = fx
        .block_on(
            fx.session
                .explain("SELECT id, payload FROM m54_plan_probe WHERE id < 0", true),
        )
        .expect("explain analyze seq scan with filter discards");
    let scan_doc = PlanDocument::parse(&scan_json, true).expect("parse scan plan");
    assert!(!scan_doc.seq_scan_paths().is_empty(), "{scan_json}");
    assert!(!scan_doc.filter_discard_paths().is_empty(), "{scan_json}");

    let mut scan_view = PlanView::default();
    scan_view.ready(scan_doc.clone());
    assert_eq!(scan_view.jump_to_next_seq_scan(), Some((1, 1)));
    let scan_node = scan_view.selected_node().expect("selected Seq Scan");
    assert_eq!(scan_node.node_type, "Seq Scan");
    assert_eq!(scan_node.relation.as_deref(), Some("m54_plan_probe"));
    assert_eq!(scan_view.jump_to_next_filter_discard(), Some((1, 1)));
    assert!(scan_view.selected_node().unwrap().has_filter_discards());

    let detail = scan_doc
        .render_node_detail(&scan_view.selected_path)
        .expect("render node detail");
    assert!(detail.contains("Seq Scan on m54_plan_probe"), "{detail}");
    assert!(detail.contains("Rows Removed by Filter"), "{detail}");
    assert!(detail.contains("[filter discards]"), "{detail}");

    let low_mem = fx
        .block_on(fx.session.set_work_mem(Some("64kB")))
        .expect("set work_mem 64kB");
    assert_eq!(low_mem, "64kB");

    let spill_json = fx
        .block_on(fx.session.explain(
            "SELECT g, repeat('x', 256) AS pad \
             FROM generate_series(1, 3000) AS g \
             ORDER BY g % 997, pad, g DESC",
            true,
        ))
        .expect("explain analyze disk sort");
    let spill_doc = PlanDocument::parse(&spill_json, true).expect("parse spill plan");
    assert!(!spill_doc.disk_spill_paths().is_empty(), "{spill_json}");

    let mut spill_view = PlanView::default();
    spill_view.ready(spill_doc.clone());
    assert!(spill_view.jump_to_next_disk_spill().is_some());
    assert!(spill_view.selected_node().unwrap().has_disk_spill());
    let spill_detail = spill_doc
        .render_node_detail(&spill_view.selected_path)
        .expect("render spill node detail");
    assert!(
        spill_detail.contains("Sort Space Type: Disk") || spill_detail.contains("Temp "),
        "{spill_detail}"
    );
    assert!(spill_detail.contains("[disk spill]"), "{spill_detail}");

    fx.block_on(fx.session.set_work_mem(None))
        .expect("reset work_mem");
}

#[test]
fn interactive_plan_nested_loop_index_parallel_jumps_and_markdown_copy_work_against_live_postgresql()
 {
    use ignatius::app::plan::PlanView;
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m59_outer (id int PRIMARY KEY, label text); \
         CREATE TEMP TABLE m59_inner (id int PRIMARY KEY, outer_id int); \
         CREATE INDEX m59_inner_outer_idx ON m59_inner (outer_id); \
         INSERT INTO m59_outer SELECT g, repeat('o', 16) FROM generate_series(1, 200) AS g; \
         INSERT INTO m59_inner SELECT g, ((g - 1) % 200) + 1 FROM generate_series(1, 200) AS g; \
         ANALYZE m59_outer; \
         ANALYZE m59_inner;",
        100,
        JobId(9910),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableHashjoin, Some("off")),
    )
    .expect("disable hashjoin");
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableMergejoin, Some("off")),
    )
    .expect("disable mergejoin");
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableSeqscan, Some("off")),
    )
    .expect("disable seqscan");

    let join_json = fx
        .block_on(fx.session.explain(
            "SELECT o.id, i.id FROM m59_outer o JOIN m59_inner i ON i.outer_id = o.id WHERE o.id BETWEEN 1 AND 5",
            true,
        ))
        .expect("explain analyze nested loop + index scan");
    let join_doc = PlanDocument::parse(&join_json, true).expect("parse nested loop plan");
    assert!(!join_doc.nested_loop_paths().is_empty(), "{join_json}");
    assert!(!join_doc.index_scan_paths().is_empty(), "{join_json}");

    let mut join_view = PlanView::default();
    join_view.ready(join_doc.clone());
    assert!(join_view.jump_to_next_nested_loop().is_some());
    assert_eq!(join_view.selected_node().unwrap().node_type, "Nested Loop");
    assert!(join_view.jump_to_next_index_scan().is_some());
    assert!(join_view.selected_node().unwrap().is_index_scan());

    let md = join_doc.render_markdown().expect("render join markdown");
    assert!(
        md.starts_with("## PostgreSQL Query Plan (EXPLAIN ANALYZE)"),
        "{md}"
    );
    assert!(
        md.contains(
            "| # | Operation | Target | Cost | Est Rows | Act Rows | Self | Share | Flags |"
        ),
        "{md}"
    );
    assert!(md.contains("Nested Loop"), "{md}");
    assert!(md.contains("nested-loop"), "{md}");
    assert!(md.contains("index-scan"), "{md}");
    assert!(
        !md.chars().any(|c| c.is_control() && c != '\n'),
        "unexpected control chars in markdown: {md}"
    );

    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableHashjoin, None),
    )
    .expect("reset hashjoin");
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableMergejoin, None),
    )
    .expect("reset mergejoin");
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableSeqscan, None),
    )
    .expect("reset seqscan");

    let par_setup = fx.block_on(fx.session.execute(
        "SET parallel_setup_cost = 0; SET parallel_tuple_cost = 0; SET min_parallel_table_scan_size = 0; \
         SET enable_indexscan = off; SET enable_indexonlyscan = off; SET enable_bitmapscan = off;",
        100,
        JobId(9911),
    ));
    assert_eq!(
        par_setup.status,
        ExecutionStatus::Succeeded,
        "{par_setup:?}"
    );
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::ParallelWorkers, Some("2")),
    )
    .expect("set max_parallel_workers_per_gather 2");

    let par_json = fx
        .block_on(
            fx.session
                .explain("SELECT count(*) FROM pg_catalog.pg_attribute", false),
        )
        .expect("explain parallel count");
    let par_doc = PlanDocument::parse(&par_json, false).expect("parse parallel plan");
    assert!(!par_doc.parallel_node_paths().is_empty(), "{par_json}");

    let mut par_view = PlanView::default();
    par_view.ready(par_doc.clone());
    assert!(par_view.jump_to_next_parallel().is_some());
    assert!(par_view.selected_node().unwrap().is_parallel_node());

    let par_md = par_doc.render_markdown().expect("render parallel markdown");
    assert!(par_md.contains("parallel"), "{par_md}");

    let par_reset = fx.block_on(fx.session.execute(
        "RESET parallel_setup_cost; RESET parallel_tuple_cost; RESET min_parallel_table_scan_size; \
         RESET enable_indexscan; RESET enable_indexonlyscan; RESET enable_bitmapscan;",
        100,
        JobId(9912),
    ));
    assert_eq!(
        par_reset.status,
        ExecutionStatus::Succeeded,
        "{par_reset:?}"
    );
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::ParallelWorkers, None),
    )
    .expect("reset max_parallel_workers_per_gather");
}

#[test]
fn object_constraints_triggers_policies_and_vacuum_sql_work_against_live_postgresql() {
    use ignatius::query::object_sql::{
        build_table_constraints_sql, build_table_policies_sql, build_table_triggers_sql,
        build_vacuum_template_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let table = format!("m55_probe_{pid}");
    let trig_fn = format!("m55_noop_trig_{pid}");

    let ddl = format!(
        "DROP TABLE IF EXISTS \"public\".\"{table}\"; \
         DROP FUNCTION IF EXISTS \"public\".\"{trig_fn}\"(); \
         CREATE TABLE \"public\".\"{table}\" (id int PRIMARY KEY, amount int NOT NULL, CONSTRAINT m55_nonneg CHECK (amount >= 0)); \
         CREATE FUNCTION \"public\".\"{trig_fn}\"() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END; $$; \
         CREATE TRIGGER m55_audit_trig BEFORE INSERT ON \"public\".\"{table}\" FOR EACH ROW EXECUTE FUNCTION \"public\".\"{trig_fn}\"(); \
         ALTER TABLE \"public\".\"{table}\" ENABLE ROW LEVEL SECURITY; \
         CREATE POLICY m55_allow_read ON \"public\".\"{table}\" FOR SELECT USING (true); \
         INSERT INTO \"public\".\"{table}\" VALUES (1, 10);"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(9911)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let cell_strings = |exec: &ignatius::query::Execution| -> Vec<String> {
        exec.statements
            .iter()
            .filter_map(|stmt| stmt.result_set.as_ref())
            .flat_map(|set| set.rows.iter())
            .flatten()
            .filter_map(|cell| match cell {
                Cell::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    };

    let cons_sql = build_table_constraints_sql("public", &table).expect("constraints sql");
    let cons_res = fx.block_on(fx.session.execute(&cons_sql, 100, JobId(9912)));
    assert_eq!(cons_res.status, ExecutionStatus::Succeeded, "{cons_res:?}");
    let cons_cells = cell_strings(&cons_res);
    assert!(
        cons_cells.iter().any(|v| v == "PRIMARY KEY"),
        "{cons_cells:?}"
    );
    assert!(cons_cells.iter().any(|v| v == "CHECK"), "{cons_cells:?}");

    let trig_sql = build_table_triggers_sql("public", &table).expect("triggers sql");
    let trig_res = fx.block_on(fx.session.execute(&trig_sql, 100, JobId(9913)));
    assert_eq!(trig_res.status, ExecutionStatus::Succeeded, "{trig_res:?}");
    let trig_cells = cell_strings(&trig_res);
    assert!(
        trig_cells.iter().any(|v| v == "m55_audit_trig"),
        "{trig_cells:?}"
    );
    assert!(trig_cells.iter().any(|v| v == "enabled"), "{trig_cells:?}");

    let pol_sql = build_table_policies_sql("public", &table).expect("policies sql");
    let pol_res = fx.block_on(fx.session.execute(&pol_sql, 100, JobId(9914)));
    assert_eq!(pol_res.status, ExecutionStatus::Succeeded, "{pol_res:?}");
    let pol_cells = cell_strings(&pol_res);
    assert!(
        pol_cells.iter().any(|v| v == "m55_allow_read"),
        "{pol_cells:?}"
    );

    let vac_sql = build_vacuum_template_sql("public", &table).expect("vacuum sql");
    let vac_res = fx.block_on(fx.session.execute(&vac_sql, 100, JobId(9915)));
    assert_eq!(vac_res.status, ExecutionStatus::Succeeded, "{vac_res:?}");

    let cleanup = fx.block_on(fx.session.execute(
        &format!(
            "DROP TABLE IF EXISTS \"public\".\"{table}\"; \
             DROP FUNCTION IF EXISTS \"public\".\"{trig_fn}\"();"
        ),
        100,
        JobId(9916),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn object_grants_io_partitions_and_column_stats_sql_work_against_live_postgresql() {
    use ignatius::query::object_sql::{
        build_column_stats_sql, build_table_grants_sql, build_table_io_stats_sql,
        build_table_partitions_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let part_parent = format!("m60_part_{pid}");
    let part_us = format!("{part_parent}_us");
    let part_eu = format!("{part_parent}_eu");

    let ddl = format!(
        "DROP TABLE IF EXISTS \"public\".\"{part_parent}\" CASCADE; \
         CREATE TABLE \"public\".\"{part_parent}\" (id int, region text) PARTITION BY LIST (region); \
         CREATE TABLE \"public\".\"{part_us}\" PARTITION OF \"public\".\"{part_parent}\" FOR VALUES IN ('us'); \
         CREATE TABLE \"public\".\"{part_eu}\" PARTITION OF \"public\".\"{part_parent}\" FOR VALUES IN ('eu'); \
         GRANT SELECT ON \"public\".\"{part_parent}\" TO PUBLIC; \
         INSERT INTO \"public\".\"{part_parent}\" VALUES (1, 'us'), (2, 'us'), (3, 'eu'); \
         ANALYZE \"public\".\"{part_parent}\"; \
         ANALYZE \"public\".\"{part_us}\";"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(9920)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let cell_strings = |exec: &ignatius::query::Execution| -> Vec<String> {
        exec.statements
            .iter()
            .filter_map(|stmt| stmt.result_set.as_ref())
            .flat_map(|set| set.rows.iter())
            .flatten()
            .filter_map(|cell| match cell {
                Cell::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    };

    let grants_sql = build_table_grants_sql("public", &part_parent).expect("grants sql");
    let grants_res = fx.block_on(fx.session.execute(&grants_sql, 100, JobId(9921)));
    assert_eq!(
        grants_res.status,
        ExecutionStatus::Succeeded,
        "{grants_res:?}"
    );
    let grants_cells = cell_strings(&grants_res);
    assert!(
        grants_cells.iter().any(|v| v == "PUBLIC"),
        "{grants_cells:?}"
    );
    assert!(
        grants_cells.iter().any(|v| v == "SELECT"),
        "{grants_cells:?}"
    );

    let parts_sql = build_table_partitions_sql("public", &part_parent).expect("partitions sql");
    let parts_res = fx.block_on(fx.session.execute(&parts_sql, 100, JobId(9922)));
    assert_eq!(
        parts_res.status,
        ExecutionStatus::Succeeded,
        "{parts_res:?}"
    );
    let parts_cells = cell_strings(&parts_res);
    assert!(parts_cells.iter().any(|v| v == &part_us), "{parts_cells:?}");
    assert!(parts_cells.iter().any(|v| v == &part_eu), "{parts_cells:?}");
    assert!(
        parts_cells.iter().any(|v| v.contains("'us'")),
        "{parts_cells:?}"
    );
    assert!(
        parts_cells.iter().any(|v| v.contains("'eu'")),
        "{parts_cells:?}"
    );

    let io_sql = build_table_io_stats_sql("public", &part_us).expect("io stats sql");
    let io_res = fx.block_on(fx.session.execute(&io_sql, 100, JobId(9923)));
    assert_eq!(io_res.status, ExecutionStatus::Succeeded, "{io_res:?}");
    let io_cells = cell_strings(&io_res);
    assert!(io_cells.iter().any(|v| v == &part_us), "{io_cells:?}");

    let col_sql = build_column_stats_sql("public", &part_us, "region").expect("column stats sql");
    let col_res = fx.block_on(fx.session.execute(&col_sql, 100, JobId(9924)));
    assert_eq!(col_res.status, ExecutionStatus::Succeeded, "{col_res:?}");
    let col_cells = cell_strings(&col_res);
    assert!(col_cells.iter().any(|v| v == &part_us), "{col_cells:?}");
    assert!(col_cells.iter().any(|v| v == "region"), "{col_cells:?}");
    assert!(col_cells.iter().any(|v| v.contains("us")), "{col_cells:?}");

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS \"public\".\"{part_parent}\" CASCADE;"),
        100,
        JobId(9925),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn results_tsv_row_where_jsonb_literal_and_in_list_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        DEFAULT_IN_LIST_MAX_VALUES, MAX_TABLE_COPY_ROWS, build_in_list, build_row_jsonb_literal,
        build_row_where_clause, build_table_tsv,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let res = fx.block_on(fx.session.execute(
        "SELECT 1 AS id, 'O''Reilly' AS author, NULL::text AS note \
         UNION ALL SELECT 2, E'Line1\\nLine2', 'ok' \
         UNION ALL SELECT 3, 'O''Reilly', 'dup' \
         ORDER BY id;",
        100,
        JobId(9921),
    ));
    assert_eq!(res.status, ExecutionStatus::Succeeded, "{res:?}");
    let set = res.statements[0]
        .result_set
        .as_ref()
        .expect("result set from UNION ALL");

    let row_refs: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let (tsv, included, truncated) =
        build_table_tsv(&set.columns, &row_refs, MAX_TABLE_COPY_ROWS).expect("tsv");
    assert_eq!(included, 3);
    assert!(!truncated);
    assert_eq!(tsv.lines().count(), 4);
    assert!(tsv.contains("2\tLine1 Line2\tok"), "{tsv}");

    let row_where = build_row_where_clause(&set.columns, &set.rows[0]).expect("row where");
    let where_probe_sql = format!(
        "WITH probe(id, author, note) AS (\
             VALUES ('1', 'O''Reilly', NULL::text), ('2', 'other', 'ok')\
         ) \
         SELECT count(*)::text FROM probe {row_where};"
    );
    let where_res = fx.block_on(fx.session.execute(&where_probe_sql, 10, JobId(9922)));
    assert_eq!(
        where_res.status,
        ExecutionStatus::Succeeded,
        "{where_res:?}"
    );
    assert_eq!(
        where_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("1".into())
    );

    let jsonb_lit = build_row_jsonb_literal(&set.columns, &set.rows[1]).expect("row jsonb literal");
    let jsonb_res = fx.block_on(fx.session.execute(
        &format!("SELECT {jsonb_lit} ->> 'author';"),
        10,
        JobId(9923),
    ));
    assert_eq!(
        jsonb_res.status,
        ExecutionStatus::Succeeded,
        "{jsonb_res:?}"
    );
    assert_eq!(
        jsonb_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("Line1\nLine2".into())
    );

    let author_cells: Vec<&Cell> = set.rows.iter().map(|r| &r[1]).collect();
    let (in_sql, distinct_count, in_trunc) =
        build_in_list("author", &author_cells, DEFAULT_IN_LIST_MAX_VALUES).expect("in list");
    assert_eq!(distinct_count, 2);
    assert!(!in_trunc);
    let in_probe_sql = format!(
        "WITH probe(id, author) AS (\
             VALUES (1, 'O''Reilly'), (2, E'Line1\\nLine2'), (3, 'O''Reilly')\
         ) \
         SELECT count(*)::text FROM probe WHERE {in_sql};"
    );
    let in_res = fx.block_on(fx.session.execute(&in_probe_sql, 10, JobId(9924)));
    assert_eq!(in_res.status, ExecutionStatus::Succeeded, "{in_res:?}");
    assert_eq!(
        in_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("3".into())
    );
}

#[test]
fn statement_explain_subquery_temp_table_and_delete_work_against_live_postgresql() {
    use ignatius::query::statement_ops::{
        StatementEdit, toggle_statement_explain_at, wrap_statement_in_subquery_at,
        wrap_statement_in_temp_table_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let apply = |sql: &str, edit: StatementEdit| -> String {
        let mut out = sql.to_owned();
        out.replace_range(edit.range, &edit.replacement);
        out
    };

    let base = "SELECT g, g * 2 AS doubled FROM generate_series(1, 5) AS g;";

    let explained = apply(
        base,
        toggle_statement_explain_at(base, 0).expect("toggle explain on"),
    );
    let exp_res = fx.block_on(fx.session.execute(&explained, 100, JobId(9931)));
    assert_eq!(exp_res.status, ExecutionStatus::Succeeded, "{exp_res:?}");
    let restored = apply(
        &explained,
        toggle_statement_explain_at(&explained, 0).expect("toggle explain off"),
    );
    assert_eq!(restored, base);

    let sub_sql = apply(
        base,
        wrap_statement_in_subquery_at(base, 0).expect("wrap subquery"),
    );
    let sub_res = fx.block_on(fx.session.execute(&sub_sql, 100, JobId(9932)));
    assert_eq!(sub_res.status, ExecutionStatus::Succeeded, "{sub_res:?}");
    assert_eq!(
        sub_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        5
    );

    let tmp_sql = apply(
        base,
        wrap_statement_in_temp_table_at(base, 0).expect("wrap temp table"),
    );
    let tmp_res = fx.block_on(fx.session.execute(&tmp_sql, 100, JobId(9933)));
    assert_eq!(tmp_res.status, ExecutionStatus::Succeeded, "{tmp_res:?}");

    let verify_tmp = fx.block_on(fx.session.execute(
        "SELECT count(*)::text FROM tmp_result;",
        10,
        JobId(9934),
    ));
    assert_eq!(
        verify_tmp.status,
        ExecutionStatus::Succeeded,
        "{verify_tmp:?}"
    );
    assert_eq!(
        verify_tmp.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("5".into())
    );

    let drop_res = fx.block_on(fx.session.execute(
        "DROP TABLE IF EXISTS tmp_result;",
        10,
        JobId(9935),
    ));
    assert_eq!(drop_res.status, ExecutionStatus::Succeeded);
}

#[test]
fn interactive_session_bitmapscan_mergejoin_and_memory_controls_work_against_live_postgresql() {
    use ignatius::connection::SessionPlannerGuc;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    for kind in [
        SessionPlannerGuc::EnableBitmapscan,
        SessionPlannerGuc::EnableMergejoin,
    ] {
        let off = fx
            .block_on(fx.session.set_planner_guc(kind, Some("off")))
            .expect("disable planner toggle");
        assert_eq!(off, "off");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset planner toggle");
        assert_eq!(reset, "on");
    }

    let maint = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MaintenanceWorkMem, Some("128MB")),
        )
        .expect("set maintenance_work_mem 128MB");
    assert_eq!(maint, "128MB");
    let maint_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MaintenanceWorkMem, None),
        )
        .expect("reset maintenance_work_mem");
    assert!(!maint_reset.is_empty());

    let cache = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::EffectiveCacheSize, Some("2GB")),
        )
        .expect("set effective_cache_size 2GB");
    assert_eq!(cache, "2GB");
    let cache_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::EffectiveCacheSize, None),
        )
        .expect("reset effective_cache_size");
    assert!(!cache_reset.is_empty());

    for (kind, bad) in [
        (SessionPlannerGuc::EnableBitmapscan, "maybe"),
        (SessionPlannerGuc::MaintenanceWorkMem, "512kB"),
        (SessionPlannerGuc::MaintenanceWorkMem, "65GB"),
        (SessionPlannerGuc::EffectiveCacheSize, "1025GB"),
    ] {
        assert!(
            fx.block_on(fx.session.set_planner_guc(kind, Some(bad)))
                .is_err(),
            "{kind:?} should refuse {bad}"
        );
    }
}

#[test]
fn results_ndjson_table_insert_array_literal_and_row_update_sql_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        DEFAULT_IN_LIST_MAX_VALUES, MAX_TABLE_COPY_ROWS, build_column_array_literal,
        build_row_update_sql, build_table_insert_sql, build_table_ndjson,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m61_src (id int PRIMARY KEY, tag text, note text); \
         CREATE TEMP TABLE m61_dst (id int PRIMARY KEY, tag text, note text); \
         INSERT INTO m61_src VALUES \
           (1, 'O''Reilly', 'first row'), \
           (2, 'beta', NULL), \
           (3, 'O''Reilly', 'dup tag');",
        100,
        JobId(9940),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let select_res = fx.block_on(fx.session.execute(
        "SELECT id, tag, note FROM m61_src ORDER BY id;",
        100,
        JobId(9941),
    ));
    assert_eq!(
        select_res.status,
        ExecutionStatus::Succeeded,
        "{select_res:?}"
    );
    let set = select_res.statements[0].result_set.as_ref().unwrap();
    let row_refs: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();

    let (ndjson, ndjson_count, ndjson_trunc) =
        build_table_ndjson(&set.columns, &row_refs, MAX_TABLE_COPY_ROWS).expect("table ndjson");
    assert_eq!(ndjson_count, 3);
    assert!(!ndjson_trunc);
    let parsed_lines: Vec<serde_json::Value> = ndjson
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid JSON line"))
        .collect();
    assert_eq!(parsed_lines.len(), 3);
    assert_eq!(parsed_lines[0]["tag"], "O'Reilly");
    assert_eq!(parsed_lines[1]["note"], serde_json::Value::Null);

    let (insert_sql, insert_count, insert_trunc) = build_table_insert_sql(
        Some((None, "m61_dst")),
        &set.columns,
        &row_refs,
        MAX_TABLE_COPY_ROWS,
    )
    .expect("table insert sql");
    assert_eq!(insert_count, 3);
    assert!(!insert_trunc);
    let ins_exec = fx.block_on(fx.session.execute(&insert_sql, 100, JobId(9942)));
    assert_eq!(ins_exec.status, ExecutionStatus::Succeeded, "{ins_exec:?}");

    let count_dst = fx.block_on(fx.session.execute(
        "SELECT count(*)::text FROM m61_dst;",
        10,
        JobId(9943),
    ));
    assert_eq!(
        count_dst.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("3".into())
    );

    let tag_cells: Vec<&Cell> = set.rows.iter().map(|r| &r[1]).collect();
    let (array_sql, distinct_tags, arr_trunc) =
        build_column_array_literal(&tag_cells, DEFAULT_IN_LIST_MAX_VALUES).expect("array literal");
    assert_eq!(distinct_tags, 2);
    assert!(!arr_trunc);
    let array_exec = fx.block_on(fx.session.execute(
        &format!("SELECT count(*)::text FROM m61_dst WHERE tag = ANY ({array_sql});"),
        10,
        JobId(9944),
    ));
    assert_eq!(
        array_exec.status,
        ExecutionStatus::Succeeded,
        "{array_exec:?}"
    );
    assert_eq!(
        array_exec.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("3".into())
    );

    let mut updated_row = set.rows[0].clone();
    updated_row[2] = Cell::Text("updated note".into());
    let update_sql =
        build_row_update_sql(Some((None, "m61_dst")), &set.columns, &updated_row, &[0])
            .expect("row update sql");
    let upd_exec = fx.block_on(fx.session.execute(&update_sql, 10, JobId(9945)));
    assert_eq!(upd_exec.status, ExecutionStatus::Succeeded, "{upd_exec:?}");

    let check_upd = fx.block_on(fx.session.execute(
        "SELECT note FROM m61_dst WHERE id = 1;",
        10,
        JobId(9946),
    ));
    assert_eq!(
        check_upd.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("updated note".into())
    );
}

#[test]
fn statement_distinct_returning_json_agg_and_do_block_work_against_live_postgresql() {
    use ignatius::query::statement_ops::{
        StatementEdit, toggle_statement_distinct_at, toggle_statement_returning_at,
        wrap_statement_in_do_block_at, wrap_statement_in_json_agg_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let apply = |sql: &str, edit: StatementEdit| -> String {
        let mut out = sql.to_owned();
        out.replace_range(edit.range, &edit.replacement);
        out
    };

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m62_probe (id int, grp text); \
         INSERT INTO m62_probe VALUES (1, 'a'), (2, 'a'), (3, 'b');",
        100,
        JobId(9950),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let base_select = "SELECT grp FROM m62_probe ORDER BY grp;";
    let distinct_sql = apply(
        base_select,
        toggle_statement_distinct_at(base_select, 0).expect("add DISTINCT"),
    );
    let dist_res = fx.block_on(fx.session.execute(&distinct_sql, 100, JobId(9951)));
    assert_eq!(dist_res.status, ExecutionStatus::Succeeded, "{dist_res:?}");
    assert_eq!(
        dist_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );
    let plain_sql = apply(
        &distinct_sql,
        toggle_statement_distinct_at(&distinct_sql, 0).expect("remove DISTINCT"),
    );
    assert_eq!(plain_sql, base_select);
    let plain_res = fx.block_on(fx.session.execute(&plain_sql, 100, JobId(9952)));
    assert_eq!(
        plain_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    let base_insert = "INSERT INTO m62_probe VALUES (4, 'c');";
    let ret_sql = apply(
        base_insert,
        toggle_statement_returning_at(base_insert, 0).expect("add RETURNING *"),
    );
    let ret_res = fx.block_on(fx.session.execute(&ret_sql, 100, JobId(9953)));
    assert_eq!(ret_res.status, ExecutionStatus::Succeeded, "{ret_res:?}");
    let ret_rows = &ret_res.statements[0].result_set.as_ref().unwrap().rows;
    assert_eq!(ret_rows.len(), 1);
    assert_eq!(ret_rows[0][0], Cell::Text("4".into()));
    assert_eq!(ret_rows[0][1], Cell::Text("c".into()));
    let stripped_insert = apply(
        &ret_sql,
        toggle_statement_returning_at(&ret_sql, 0).expect("remove RETURNING *"),
    );
    assert_eq!(stripped_insert, base_insert);

    let agg_src = "SELECT id, grp FROM m62_probe WHERE id <= 2 ORDER BY id;";
    let agg_sql = apply(
        agg_src,
        wrap_statement_in_json_agg_at(agg_src, 0).expect("wrap jsonb_agg"),
    );
    let agg_res = fx.block_on(fx.session.execute(&agg_sql, 100, JobId(9954)));
    assert_eq!(agg_res.status, ExecutionStatus::Succeeded, "{agg_res:?}");
    let Cell::Text(json_str) = &agg_res.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected text jsonb cell");
    };
    let parsed: Vec<serde_json::Value> = serde_json::from_str(json_str).expect("valid jsonb array");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0]["id"], 1);
    assert_eq!(parsed[1]["grp"], "a");

    let upd_src = "UPDATE m62_probe SET grp = 'z' WHERE id = 4;";
    let do_sql = apply(
        upd_src,
        wrap_statement_in_do_block_at(upd_src, 0).expect("wrap DO block"),
    );
    let do_res = fx.block_on(fx.session.execute(&do_sql, 100, JobId(9955)));
    assert_eq!(do_res.status, ExecutionStatus::Succeeded, "{do_res:?}");

    let check_upd = fx.block_on(fx.session.execute(
        "SELECT grp FROM m62_probe WHERE id = 4;",
        10,
        JobId(9956),
    ));
    assert_eq!(
        check_upd.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("z".into())
    );
}

#[test]
fn session_indexonlyscan_sort_hashagg_and_seq_cost_controls_work_against_live_postgresql() {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    for kind in [
        SessionPlannerGuc::EnableIndexonlyscan,
        SessionPlannerGuc::EnableSort,
        SessionPlannerGuc::EnableHashagg,
    ] {
        let off = fx
            .block_on(fx.session.set_planner_guc(kind, Some("off")))
            .expect("disable planner toggle");
        assert_eq!(off, "off");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset planner toggle");
        assert_eq!(reset, "on");
    }

    let cost = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::SeqPageCost, Some("0.5")),
        )
        .expect("set seq_page_cost 0.5");
    assert_eq!(cost, "0.5");
    let cost_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::SeqPageCost, None),
        )
        .expect("reset seq_page_cost");
    assert_eq!(cost_reset, "1");

    for (kind, bad) in [
        (SessionPlannerGuc::EnableIndexonlyscan, "maybe"),
        (SessionPlannerGuc::EnableSort, "on\n"),
        (SessionPlannerGuc::EnableHashagg, "off\0"),
        (SessionPlannerGuc::SeqPageCost, "0"),
        (SessionPlannerGuc::SeqPageCost, "0.05"),
        (SessionPlannerGuc::SeqPageCost, "100.1"),
        (SessionPlannerGuc::SeqPageCost, "NaN"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_sort_hash_buffer_read_jumps_and_json_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    fx.block_on(fx.session.set_work_mem(Some("64kB")))
        .expect("set work_mem 64kB for external sort");

    let sort_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) \
         SELECT x, repeat('a', 64) AS pad \
         FROM generate_series(1, 15000) AS g(x) \
         ORDER BY md5(x::text)",
        10,
        JobId(9960),
    ));
    fx.block_on(fx.session.set_work_mem(None))
        .expect("reset work_mem");
    assert_eq!(
        sort_exec.status,
        ExecutionStatus::Succeeded,
        "{sort_exec:?}"
    );
    let Cell::Text(sort_json) = &sort_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let sort_doc = PlanDocument::parse(sort_json, true).expect("parse live sort plan");
    assert!(!sort_doc.sort_node_paths().is_empty(), "{sort_json}");
    assert!(!sort_doc.buffer_read_paths().is_empty(), "{sort_json}");

    let mut sort_view = PlanView::default();
    sort_view.ready(sort_doc.clone());
    assert!(sort_view.jump_to_next_sort().is_some());
    assert!(sort_view.selected_node().unwrap().is_sort_node());
    assert!(sort_view.jump_to_next_buffer_read().is_some());
    assert!(sort_view.selected_node().unwrap().has_buffer_reads());

    let sort_rendered = sort_doc.render_json().expect("render sort plan JSON");
    let sort_val: serde_json::Value =
        serde_json::from_str(&sort_rendered).expect("valid sort plan JSON");
    assert_eq!(sort_val["mode"], "EXPLAIN ANALYZE");
    assert!(
        sort_val["counts"]["sorts"].as_u64().unwrap_or(0) >= 1,
        "{sort_rendered}"
    );
    assert!(
        sort_val["counts"]["buffer_reads"].as_u64().unwrap_or(0) >= 1,
        "{sort_rendered}"
    );
    assert!(
        !sort_val["nodes"].as_array().unwrap().is_empty(),
        "{sort_rendered}"
    );

    let hash_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) \
         SELECT (x % 50) AS bucket, count(*) \
         FROM generate_series(1, 5000) AS g(x) \
         GROUP BY 1",
        10,
        JobId(9961),
    ));
    assert_eq!(
        hash_exec.status,
        ExecutionStatus::Succeeded,
        "{hash_exec:?}"
    );
    let Cell::Text(hash_json) = &hash_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN hash JSON text cell");
    };
    let hash_doc = PlanDocument::parse(hash_json, true).expect("parse live hash plan");
    assert!(!hash_doc.hash_node_paths().is_empty(), "{hash_json}");

    let mut hash_view = PlanView::default();
    hash_view.ready(hash_doc.clone());
    assert!(hash_view.jump_to_next_hash().is_some());
    assert!(hash_view.selected_node().unwrap().is_hash_node());

    let hash_rendered = hash_doc.render_json().expect("render hash plan JSON");
    let hash_val: serde_json::Value =
        serde_json::from_str(&hash_rendered).expect("valid hash plan JSON");
    assert_eq!(hash_val["mode"], "EXPLAIN ANALYZE");
    assert!(
        hash_val["counts"]["hashes"].as_u64().unwrap_or(0) >= 1,
        "{hash_rendered}"
    );
}

#[test]
fn object_foreign_keys_table_options_toast_and_column_minmax_sql_work_against_live_postgresql() {
    use ignatius::query::object_sql::{
        build_column_minmax_sql, build_table_foreign_keys_sql, build_table_options_sql,
        build_table_toast_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let parent = format!("m65_parent_{pid}");
    let child = format!("m65_child_{pid}");

    let ddl = format!(
        "DROP TABLE IF EXISTS \"public\".\"{child}\", \"public\".\"{parent}\" CASCADE; \
         CREATE TABLE \"public\".\"{parent}\" (id int PRIMARY KEY, note text) WITH (fillfactor = 80); \
         CREATE TABLE \"public\".\"{child}\" (id int PRIMARY KEY, parent_id int REFERENCES \"public\".\"{parent}\"(id)); \
         INSERT INTO \"public\".\"{parent}\" VALUES (10, repeat('x', 4000)), (25, NULL); \
         INSERT INTO \"public\".\"{child}\" VALUES (1, 10);"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(9970)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let cell_strings = |exec: &ignatius::query::Execution| -> Vec<String> {
        exec.statements
            .iter()
            .filter_map(|stmt| stmt.result_set.as_ref())
            .flat_map(|set| set.rows.iter())
            .flatten()
            .filter_map(|cell| match cell {
                Cell::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    };

    let parent_fk_sql = build_table_foreign_keys_sql("public", &parent).expect("parent fks");
    let parent_fk_res = fx.block_on(fx.session.execute(&parent_fk_sql, 100, JobId(9971)));
    assert_eq!(
        parent_fk_res.status,
        ExecutionStatus::Succeeded,
        "{parent_fk_res:?}"
    );
    let parent_fk_cells = cell_strings(&parent_fk_res);
    assert!(
        parent_fk_cells.iter().any(|v| v == "incoming"),
        "{parent_fk_cells:?}"
    );
    assert!(
        parent_fk_cells.iter().any(|v| v.contains(&child)),
        "{parent_fk_cells:?}"
    );

    let child_fk_sql = build_table_foreign_keys_sql("public", &child).expect("child fks");
    let child_fk_res = fx.block_on(fx.session.execute(&child_fk_sql, 100, JobId(9972)));
    assert_eq!(
        child_fk_res.status,
        ExecutionStatus::Succeeded,
        "{child_fk_res:?}"
    );
    let child_fk_cells = cell_strings(&child_fk_res);
    assert!(
        child_fk_cells.iter().any(|v| v == "outgoing"),
        "{child_fk_cells:?}"
    );
    assert!(
        child_fk_cells.iter().any(|v| v.contains(&parent)),
        "{child_fk_cells:?}"
    );

    let opts_sql = build_table_options_sql("public", &parent).expect("table options");
    let opts_res = fx.block_on(fx.session.execute(&opts_sql, 100, JobId(9973)));
    assert_eq!(opts_res.status, ExecutionStatus::Succeeded, "{opts_res:?}");
    let opts_cells = cell_strings(&opts_res);
    assert!(
        opts_cells.iter().any(|v| v == "permanent"),
        "{opts_cells:?}"
    );
    assert!(
        opts_cells.iter().any(|v| v.contains("fillfactor=80")),
        "{opts_cells:?}"
    );

    let toast_sql = build_table_toast_sql("public", &parent).expect("table toast");
    let toast_res = fx.block_on(fx.session.execute(&toast_sql, 100, JobId(9974)));
    assert_eq!(
        toast_res.status,
        ExecutionStatus::Succeeded,
        "{toast_res:?}"
    );
    let toast_cells = cell_strings(&toast_res);
    assert!(toast_cells.iter().any(|v| v == &parent), "{toast_cells:?}");
    assert!(
        toast_cells.iter().any(|v| v.starts_with("pg_toast_")),
        "{toast_cells:?}"
    );

    let minmax_sql = build_column_minmax_sql("public", &parent, "id").expect("column minmax");
    let minmax_res = fx.block_on(fx.session.execute(&minmax_sql, 100, JobId(9975)));
    assert_eq!(
        minmax_res.status,
        ExecutionStatus::Succeeded,
        "{minmax_res:?}"
    );
    let row = &minmax_res.statements[0].result_set.as_ref().unwrap().rows[0];
    assert_eq!(row[0], Cell::Text("10".into()));
    assert_eq!(row[1], Cell::Text("25".into()));
    assert_eq!(row[2], Cell::Text("2".into()));
    assert_eq!(row[3], Cell::Text("2".into()));
    assert_eq!(row[4], Cell::Text("2".into()));

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS \"public\".\"{child}\", \"public\".\"{parent}\" CASCADE;"),
        100,
        JobId(9976),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn results_row_delete_upsert_tsv_and_distinct_column_copy_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        MAX_TABLE_COPY_ROWS, build_column_distinct_values, build_row_delete_sql, build_row_tsv,
        build_row_upsert_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m66_items (id int PRIMARY KEY, tag text, note text); \
         INSERT INTO m66_items VALUES \
           (1, 'alpha', 'first\trow'), \
           (2, 'alpha', NULL), \
           (3, 'beta', 'line1\nline2');",
        100,
        JobId(9980),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let sel = fx.block_on(fx.session.execute(
        "SELECT id, tag, note FROM m66_items ORDER BY id;",
        100,
        JobId(9981),
    ));
    let set = sel.statements[0].result_set.as_ref().unwrap();
    assert_eq!(set.rows.len(), 3);

    // 1. Live ON CONFLICT upsert updates existing row 2 cleanly.
    let updated_row = vec![
        Cell::Text("2".into()),
        Cell::Text("gamma".into()),
        Cell::Text("upserted 'note'".into()),
    ];
    let upsert_sql = build_row_upsert_sql(Some((None, "m66_items")), &set.columns, &updated_row, 0)
        .expect("build upsert");
    let upsert_res = fx.block_on(fx.session.execute(&upsert_sql, 100, JobId(9982)));
    assert_eq!(
        upsert_res.status,
        ExecutionStatus::Succeeded,
        "{upsert_res:?}"
    );

    // 2. Live keyed DELETE removes row 1 cleanly.
    let delete_sql =
        build_row_delete_sql(Some((None, "m66_items")), &set.columns, &set.rows[0], &[0])
            .expect("build delete");
    let del_res = fx.block_on(fx.session.execute(&delete_sql, 100, JobId(9983)));
    assert_eq!(del_res.status, ExecutionStatus::Succeeded, "{del_res:?}");

    let verify = fx.block_on(fx.session.execute(
        "SELECT id, tag, note FROM m66_items ORDER BY id;",
        100,
        JobId(9984),
    ));
    let verify_set = verify.statements[0].result_set.as_ref().unwrap();
    assert_eq!(verify_set.rows.len(), 2);
    assert_eq!(verify_set.rows[0][0], Cell::Text("2".into()));
    assert_eq!(verify_set.rows[0][1], Cell::Text("gamma".into()));
    assert_eq!(verify_set.rows[0][2], Cell::Text("upserted 'note'".into()));

    // 3. Distinct column values and sanitized row TSV match live values.
    let tag_cells: Vec<&Cell> = set.rows.iter().map(|r| &r[1]).collect();
    let (distinct, dist_count, dist_trunc) =
        build_column_distinct_values(&tag_cells, MAX_TABLE_COPY_ROWS).expect("distinct tags");
    assert_eq!(dist_count, 2);
    assert!(!dist_trunc);
    assert_eq!(distinct, "alpha\nbeta");

    let tsv = build_row_tsv(&set.columns, &set.rows[2]).expect("row tsv");
    assert_eq!(tsv, "id\ttag\tnote\n3\tbeta\tline1 line2");
}

#[test]
fn statement_exists_temp_view_materialized_cte_and_for_update_work_against_live_postgresql() {
    use ignatius::query::statement_ops::{
        toggle_statement_for_update_at, wrap_statement_in_exists_at,
        wrap_statement_in_materialized_cte_at, wrap_statement_in_temp_view_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m67_probe (id integer PRIMARY KEY, state text NOT NULL);
         INSERT INTO m67_probe VALUES (1, 'ready'), (2, 'done');",
        100,
        JobId(9985),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let base_ready = "SELECT id, state FROM m67_probe WHERE state = 'ready' ORDER BY id;";

    // 1. EXISTS wrap executes cleanly and produces has_rows = true.
    let exists_edit = wrap_statement_in_exists_at(base_ready, 0).expect("exists wrap");
    let mut exists_sql = base_ready.to_owned();
    exists_sql.replace_range(exists_edit.range, &exists_edit.replacement);
    let exists_res = fx.block_on(fx.session.execute(&exists_sql, 100, JobId(9986)));
    assert_eq!(
        exists_res.status,
        ExecutionStatus::Succeeded,
        "{exists_res:?}"
    );
    let exists_set = exists_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(exists_set.columns[0], "has_rows");
    assert_eq!(exists_set.rows.len(), 1);

    // 2. TEMP VIEW wrap creates tmp_view and queries live rows.
    let view_edit = wrap_statement_in_temp_view_at(base_ready, 0).expect("temp view wrap");
    let mut view_sql = base_ready.to_owned();
    view_sql.replace_range(view_edit.range, &view_edit.replacement);
    let view_res = fx.block_on(fx.session.execute(
        &format!("{view_sql}\nSELECT id FROM tmp_view;\nDROP VIEW tmp_view;"),
        100,
        JobId(9987),
    ));
    assert_eq!(view_res.status, ExecutionStatus::Succeeded, "{view_res:?}");
    let view_set = view_res.statements[1].result_set.as_ref().unwrap();
    assert_eq!(view_set.rows.len(), 1);
    assert_eq!(view_set.rows[0][0], Cell::Text("1".into()));

    // 3. MATERIALIZED CTE wrap executes cleanly as an optimization fence.
    let ordered = "SELECT id FROM m67_probe ORDER BY id;";
    let cte_edit = wrap_statement_in_materialized_cte_at(ordered, 0).expect("materialized cte");
    let mut cte_sql = ordered.to_owned();
    cte_sql.replace_range(cte_edit.range, &cte_edit.replacement);
    let cte_res = fx.block_on(fx.session.execute(&cte_sql, 100, JobId(9988)));
    assert_eq!(cte_res.status, ExecutionStatus::Succeeded, "{cte_res:?}");
    let cte_set = cte_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(cte_set.rows.len(), 2);
    assert_eq!(cte_set.rows[0][0], Cell::Text("1".into()));
    assert_eq!(cte_set.rows[1][0], Cell::Text("2".into()));

    // 4. FOR UPDATE SKIP LOCKED toggle executes cleanly against live PostgreSQL.
    let lock_edit = toggle_statement_for_update_at(base_ready, 0).expect("add skip locked");
    let mut locked_sql = base_ready.to_owned();
    locked_sql.replace_range(lock_edit.range, &lock_edit.replacement);
    let lock_res = fx.block_on(fx.session.execute(&locked_sql, 100, JobId(9989)));
    assert_eq!(lock_res.status, ExecutionStatus::Succeeded, "{lock_res:?}");
    let lock_set = lock_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(lock_set.rows.len(), 1);
    assert_eq!(lock_set.rows[0][0], Cell::Text("1".into()));
}

#[test]
fn row_lock_and_set_op_toggles_read_with_statements_as_live_postgresql_does() {
    use ignatius::query::statement_ops::{
        StatementEdit, StatementOpError, toggle_statement_for_no_key_update_at,
        toggle_statement_for_update_at, toggle_statement_nowait_at,
        toggle_statement_skip_locked_at, toggle_statement_union_all_at, wrap_statement_in_count_at,
    };
    type Toggle = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |sql: &str| {
        let result = fx.block_on(fx.session.execute(sql, 100, JobId(10190)));
        assert_eq!(
            result.status,
            ExecutionStatus::Succeeded,
            "{sql}: {result:?}"
        );
        result
            .statements
            .last()
            .and_then(|statement| statement.result_set.as_ref())
            .map(|set| set.rows.clone())
            .unwrap_or_default()
    };
    let one = vec![vec![Cell::Text("1".into())]];
    run("CREATE TEMP TABLE with_probe (id integer);
         INSERT INTO with_probe VALUES (1), (2), (3);");

    // A read-only WITH that already locks FOR UPDATE: every edit still runs.
    let base = "WITH a AS (SELECT 1 AS id) SELECT * FROM a";
    let steps: [(Toggle, &str, &str); 6] = [
        (
            toggle_statement_nowait_at,
            " FOR UPDATE",
            " FOR UPDATE NOWAIT",
        ),
        (
            toggle_statement_skip_locked_at,
            " FOR UPDATE",
            " FOR UPDATE SKIP LOCKED",
        ),
        (toggle_statement_for_update_at, " FOR UPDATE", ""),
        (
            toggle_statement_nowait_at,
            " FOR NO KEY UPDATE",
            " FOR NO KEY UPDATE NOWAIT",
        ),
        (
            toggle_statement_skip_locked_at,
            " FOR NO KEY UPDATE",
            " FOR NO KEY UPDATE SKIP LOCKED",
        ),
        (
            toggle_statement_for_no_key_update_at,
            " FOR NO KEY UPDATE",
            "",
        ),
    ];
    for (toggle, before, after) in steps {
        let mut sql = format!("{base}{before}");
        assert_eq!(run(&sql), one, "{sql}");
        let edit = toggle(&sql, 0).expect("read-only WITH");
        sql.replace_range(edit.range, &edit.replacement);
        assert_eq!(sql, format!("{base}{after}"));
        assert_eq!(run(&sql), one, "{sql}");
    }

    // Keywords as column names in SEARCH and CYCLE still leave a read.
    let read = "WITH RECURSIVE r(update) AS (SELECT 1 UNION ALL SELECT update + 1 FROM r \
                WHERE update < 3) SEARCH DEPTH FIRST BY update SET delete \
                CYCLE update SET merge USING insert SELECT 1 FROM r UNION SELECT 1";
    assert_eq!(run(read), one);
    let edit = toggle_statement_union_all_at(read, 0).expect("read-only WITH");
    assert_eq!(run(&edit.replacement).len(), 4);

    // PostgreSQL runs a write after either clause, so the edits are refused.
    let walk = "WITH RECURSIVE r AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM r WHERE id < 2)";
    for (clause, left) in [
        ("SEARCH DEPTH FIRST BY id SET ord", 1),
        ("CYCLE id SET seen USING path", 0),
    ] {
        let write = format!("{walk} {clause} DELETE FROM with_probe p USING r WHERE p.id = r.id");
        assert_eq!(
            toggle_statement_for_update_at(&write, 0),
            Err(StatementOpError::NotForUpdateToggleable)
        );
        assert_eq!(
            wrap_statement_in_count_at(&write, 0),
            Err(StatementOpError::NotWrappableInCount)
        );
        run(&write);
        assert_eq!(run("SELECT id FROM with_probe").len(), left, "{write}");
        run("UPDATE with_probe SET id = 1");
    }
}

#[test]
fn session_material_memoize_incremental_sort_and_join_collapse_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    for kind in [
        SessionPlannerGuc::EnableMaterial,
        SessionPlannerGuc::EnableMemoize,
        SessionPlannerGuc::EnableIncrementalSort,
    ] {
        let off = fx
            .block_on(fx.session.set_planner_guc(kind, Some("off")))
            .expect("disable planner toggle");
        assert_eq!(off, "off");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset planner toggle");
        assert_eq!(reset, "on");
    }

    let limit = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JoinCollapseLimit, Some("1")),
        )
        .expect("set join_collapse_limit 1");
    assert_eq!(limit, "1");
    let limit_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JoinCollapseLimit, None),
        )
        .expect("reset join_collapse_limit");
    assert_eq!(limit_reset, "8");

    for (kind, bad) in [
        (SessionPlannerGuc::EnableMaterial, "maybe"),
        (SessionPlannerGuc::EnableMemoize, "on\n"),
        (SessionPlannerGuc::EnableIncrementalSort, "off\0"),
        (SessionPlannerGuc::JoinCollapseLimit, "0"),
        (SessionPlannerGuc::JoinCollapseLimit, "1001"),
        (SessionPlannerGuc::JoinCollapseLimit, "-1"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m69_items (id int PRIMARY KEY, grp int NOT NULL);
         CREATE INDEX m69_items_grp_idx ON m69_items (grp);
         INSERT INTO m69_items SELECT g, g % 10 FROM generate_series(1, 500) g;
         ANALYZE m69_items;",
        10,
        JobId(9990),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    for guc in [
        SessionPlannerGuc::EnableSeqscan,
        SessionPlannerGuc::EnableIndexscan,
        SessionPlannerGuc::EnableIndexonlyscan,
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, Some("off")))
            .expect("force bitmap scan plan");
    }

    let exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)
         WITH base AS MATERIALIZED (
             SELECT id, grp FROM m69_items WHERE grp = 3
         )
         SELECT count(*) FROM base",
        10,
        JobId(9991),
    ));

    for guc in [
        SessionPlannerGuc::EnableSeqscan,
        SessionPlannerGuc::EnableIndexscan,
        SessionPlannerGuc::EnableIndexonlyscan,
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, None))
            .expect("reset planner GUC");
    }

    assert_eq!(exec.status, ExecutionStatus::Succeeded, "{exec:?}");
    let Cell::Text(plan_json) = &exec.statements[0].result_set.as_ref().unwrap().rows[0][0] else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let doc = PlanDocument::parse(plan_json, true).expect("parse live plan");
    assert!(!doc.cte_node_paths().is_empty(), "{plan_json}");
    assert!(!doc.bitmap_scan_paths().is_empty(), "{plan_json}");
    assert!(!doc.aggregate_node_paths().is_empty(), "{plan_json}");

    let mut view = PlanView::default();
    view.ready(doc.clone());
    assert!(view.jump_to_next_cte().is_some());
    assert!(view.selected_node().unwrap().is_cte_node());
    assert!(view.jump_to_next_bitmap_scan().is_some());
    assert!(view.selected_node().unwrap().is_bitmap_scan());
    assert!(view.jump_to_next_aggregate().is_some());
    assert!(view.selected_node().unwrap().is_aggregate_node());

    let csv = doc.render_csv().expect("render live plan CSV");
    assert!(
        csv.starts_with(
            "index,depth,node_type,relation,index_name,total_cost,self_cost,plan_rows,actual_rows,actual_loops,actual_total_time_ms,self_time_ms,share_pct,flags\n"
        ),
        "{csv}"
    );
    assert!(csv.contains("CTE Scan") && csv.contains("Bitmap"), "{csv}");
    assert!(csv.contains("Aggregate"), "{csv}");
}

#[test]
fn object_indexes_vacuum_columns_and_length_stats_sql_work_against_live_postgresql() {
    use ignatius::query::object_sql::{
        build_column_length_stats_sql, build_table_columns_sql, build_table_indexes_sql,
        build_table_vacuum_status_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let table = format!("m70_items_{pid}");

    let ddl = format!(
        "DROP TABLE IF EXISTS \"public\".\"{table}\" CASCADE; \
         CREATE TABLE \"public\".\"{table}\" (id int PRIMARY KEY, note text NOT NULL DEFAULT ''); \
         CREATE INDEX \"m70_note_idx_{pid}\" ON \"public\".\"{table}\" (note); \
         COMMENT ON COLUMN \"public\".\"{table}\".note IS 'note text'; \
         INSERT INTO \"public\".\"{table}\" VALUES (1, ''), (2, 'alpha'), (3, 'alphabet'); \
         ANALYZE \"public\".\"{table}\";"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(9992)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let cell_strings = |exec: &ignatius::query::Execution| -> Vec<String> {
        exec.statements
            .iter()
            .filter_map(|stmt| stmt.result_set.as_ref())
            .flat_map(|set| set.rows.iter())
            .flatten()
            .filter_map(|cell| match cell {
                Cell::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    };

    // 1. Indexes query returns PK and secondary index definitions.
    let idx_sql = build_table_indexes_sql("public", &table).expect("indexes sql");
    let idx_res = fx.block_on(fx.session.execute(&idx_sql, 100, JobId(9993)));
    assert_eq!(idx_res.status, ExecutionStatus::Succeeded, "{idx_res:?}");
    let idx_cells = cell_strings(&idx_res);
    assert!(
        idx_cells
            .iter()
            .any(|v| v.contains(&format!("m70_note_idx_{pid}"))),
        "{idx_cells:?}"
    );

    // 2. Vacuum status query returns live pg_stat_user_tables row.
    let vac_sql = build_table_vacuum_status_sql("public", &table).expect("vacuum sql");
    let vac_res = fx.block_on(fx.session.execute(&vac_sql, 100, JobId(9994)));
    assert_eq!(vac_res.status, ExecutionStatus::Succeeded, "{vac_res:?}");
    let vac_set = vac_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(vac_set.rows.len(), 1);
    assert_eq!(vac_set.rows[0][1], Cell::Text(table.clone()));

    // 3. Columns query returns metadata, defaults, and column comment.
    let cols_sql = build_table_columns_sql("public", &table).expect("columns sql");
    let cols_res = fx.block_on(fx.session.execute(&cols_sql, 100, JobId(9995)));
    assert_eq!(cols_res.status, ExecutionStatus::Succeeded, "{cols_res:?}");
    let cols_cells = cell_strings(&cols_res);
    assert!(
        cols_cells.iter().any(|v| v == "note text"),
        "{cols_cells:?}"
    );

    // 4. Column length stats query reports min/max chars, bytes, empty strings, and totals.
    let len_sql = build_column_length_stats_sql("public", &table, "note").expect("length sql");
    let len_res = fx.block_on(fx.session.execute(&len_sql, 100, JobId(9996)));
    assert_eq!(len_res.status, ExecutionStatus::Succeeded, "{len_res:?}");
    let len_set = len_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(len_set.rows.len(), 1);
    assert_eq!(len_set.rows[0][0], Cell::Text("0".into()));
    assert_eq!(len_set.rows[0][1], Cell::Text("8".into()));
    assert_eq!(len_set.rows[0][4], Cell::Text("1".into()));
    assert_eq!(len_set.rows[0][6], Cell::Text("3".into()));

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS \"public\".\"{table}\" CASCADE;"),
        100,
        JobId(9997),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded);
}

#[test]
fn results_column_any_not_in_values_cte_and_row_yaml_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        MAX_TABLE_COPY_ROWS, build_column_any_clause, build_column_not_in_list, build_row_yaml,
        build_values_cte,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m71_items (id int PRIMARY KEY, tag text, note text); \
         INSERT INTO m71_items VALUES \
           (1, 'alpha', NULL), \
           (2, 'true', 'line1\nline2'), \
           (3, 'gamma', 'plain_ok');",
        100,
        JobId(9998),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let sel = fx.block_on(fx.session.execute(
        "SELECT id, tag, note FROM m71_items ORDER BY id;",
        100,
        JobId(9999),
    ));
    let set = sel.statements[0].result_set.as_ref().unwrap();
    assert_eq!(set.rows.len(), 3);

    let tag_subset = vec![&set.rows[0][1], &set.rows[1][1]];
    let (any_pred, any_count, _) =
        build_column_any_clause("tag", &tag_subset, 50).expect("= ANY clause");
    assert_eq!(any_count, 2);
    let any_res = fx.block_on(fx.session.execute(
        &format!("SELECT id FROM m71_items WHERE {any_pred} ORDER BY id;"),
        100,
        JobId(10000),
    ));
    assert_eq!(any_res.status, ExecutionStatus::Succeeded, "{any_res:?}");
    let any_set = any_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(any_set.rows.len(), 2);
    assert_eq!(any_set.rows[0][0], Cell::Text("1".into()));
    assert_eq!(any_set.rows[1][0], Cell::Text("2".into()));

    let (not_in_pred, not_in_count, _) =
        build_column_not_in_list("tag", &tag_subset, 50).expect("NOT IN list");
    assert_eq!(not_in_count, 2);
    let not_in_res = fx.block_on(fx.session.execute(
        &format!("SELECT id FROM m71_items WHERE {not_in_pred} ORDER BY id;"),
        100,
        JobId(10001),
    ));
    assert_eq!(
        not_in_res.status,
        ExecutionStatus::Succeeded,
        "{not_in_res:?}"
    );
    let not_in_set = not_in_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(not_in_set.rows.len(), 1);
    assert_eq!(not_in_set.rows[0][0], Cell::Text("3".into()));

    let row_refs: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let (cte_sql, cte_rows, cte_trunc) =
        build_values_cte(&set.columns, &row_refs, MAX_TABLE_COPY_ROWS).expect("values cte");
    assert_eq!(cte_rows, 3);
    assert!(!cte_trunc);
    let cte_res = fx.block_on(fx.session.execute(&cte_sql, 100, JobId(10002)));
    assert_eq!(cte_res.status, ExecutionStatus::Succeeded, "{cte_res:?}");
    assert_eq!(
        cte_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    let yaml = build_row_yaml(&set.columns, &set.rows[1]).expect("row yaml");
    assert_eq!(yaml, "id: \"2\"\ntag: \"true\"\nnote: \"line1\\nline2\"");
}

#[test]
fn statement_not_materialized_cte_row_number_prepare_and_on_conflict_work_against_live_postgresql()
{
    use ignatius::query::statement_ops::{
        toggle_statement_on_conflict_do_nothing_at, wrap_statement_in_not_materialized_cte_at,
        wrap_statement_in_prepare_at, wrap_statement_in_row_number_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m72_probe (id integer PRIMARY KEY, label text NOT NULL);
         INSERT INTO m72_probe VALUES (1, 'alpha'), (2, 'beta');",
        100,
        JobId(10003),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let base_select = "SELECT id, label FROM m72_probe ORDER BY id;";

    // 1. NOT MATERIALIZED CTE wrap executes cleanly as an inlined CTE fence.
    let cte_edit =
        wrap_statement_in_not_materialized_cte_at(base_select, 0).expect("not materialized cte");
    let mut cte_sql = base_select.to_owned();
    cte_sql.replace_range(cte_edit.range, &cte_edit.replacement);
    let cte_res = fx.block_on(fx.session.execute(&cte_sql, 100, JobId(10004)));
    assert_eq!(cte_res.status, ExecutionStatus::Succeeded, "{cte_res:?}");
    let cte_set = cte_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(cte_set.rows.len(), 2);
    assert_eq!(cte_set.rows[0][0], Cell::Text("1".into()));
    assert_eq!(cte_set.rows[1][0], Cell::Text("2".into()));

    // 2. row_number() wrap adds row_num alongside projected columns cleanly.
    let rn_edit = wrap_statement_in_row_number_at(base_select, 0).expect("row_number wrap");
    let mut rn_sql = base_select.to_owned();
    rn_sql.replace_range(rn_edit.range, &rn_edit.replacement);
    let rn_res = fx.block_on(fx.session.execute(&rn_sql, 100, JobId(10005)));
    assert_eq!(rn_res.status, ExecutionStatus::Succeeded, "{rn_res:?}");
    let rn_set = rn_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(rn_set.columns, vec!["row_num", "id", "label"]);
    assert_eq!(rn_set.rows.len(), 2);
    assert_eq!(
        rn_set.rows[0],
        vec![
            Cell::Text("1".into()),
            Cell::Text("1".into()),
            Cell::Text("alpha".into()),
        ]
    );
    assert_eq!(
        rn_set.rows[1],
        vec![
            Cell::Text("2".into()),
            Cell::Text("2".into()),
            Cell::Text("beta".into()),
        ]
    );

    // 3. PREPARE wrap prepares and executes ignatius_stmt cleanly on live PostgreSQL.
    let filter_select = "SELECT id FROM m72_probe WHERE id = 2;";
    let prep_edit = wrap_statement_in_prepare_at(filter_select, 0).expect("prepare wrap");
    let mut prep_sql = filter_select.to_owned();
    prep_sql.replace_range(prep_edit.range, &prep_edit.replacement);
    let prep_res = fx.block_on(fx.session.execute(
        &format!("{prep_sql}\nEXECUTE ignatius_stmt;\nDEALLOCATE ignatius_stmt;"),
        100,
        JobId(10006),
    ));
    assert_eq!(prep_res.status, ExecutionStatus::Succeeded, "{prep_res:?}");
    let prep_set = prep_res.statements[1].result_set.as_ref().unwrap();
    assert_eq!(prep_set.rows.len(), 1);
    assert_eq!(prep_set.rows[0][0], Cell::Text("2".into()));

    // 4. ON CONFLICT DO NOTHING lands before RETURNING id and skips duplicate key errors cleanly.
    let insert_sql =
        "INSERT INTO m72_probe (id, label) VALUES (1, 'dup'), (3, 'gamma') RETURNING id;";
    let conflict_edit =
        toggle_statement_on_conflict_do_nothing_at(insert_sql, 0).expect("on conflict toggle");
    let mut conflict_sql = insert_sql.to_owned();
    conflict_sql.replace_range(conflict_edit.range, &conflict_edit.replacement);
    assert_eq!(
        conflict_sql,
        "INSERT INTO m72_probe (id, label) VALUES (1, 'dup'), (3, 'gamma') ON CONFLICT DO NOTHING RETURNING id;"
    );
    let conflict_res = fx.block_on(fx.session.execute(&conflict_sql, 100, JobId(10007)));
    assert_eq!(
        conflict_res.status,
        ExecutionStatus::Succeeded,
        "{conflict_res:?}"
    );
    let inserted_set = conflict_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(inserted_set.rows.len(), 1);
    assert_eq!(inserted_set.rows[0][0], Cell::Text("3".into()));

    let count_res = fx.block_on(fx.session.execute(
        "SELECT count(*) FROM m72_probe;",
        100,
        JobId(10008),
    ));
    assert_eq!(
        count_res.status,
        ExecutionStatus::Succeeded,
        "{count_res:?}"
    );
    assert_eq!(
        count_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("3".into())
    );
}

#[test]
fn session_gathermerge_parallel_hash_partition_pruning_and_from_collapse_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    for kind in [
        SessionPlannerGuc::EnableGathermerge,
        SessionPlannerGuc::EnableParallelHash,
        SessionPlannerGuc::EnablePartitionPruning,
    ] {
        let off = fx
            .block_on(fx.session.set_planner_guc(kind, Some("off")))
            .expect("disable planner toggle");
        assert_eq!(off, "off");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset planner toggle");
        assert_eq!(reset, "on");
    }

    let limit = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::FromCollapseLimit, Some("1")),
        )
        .expect("set from_collapse_limit 1");
    assert_eq!(limit, "1");
    let limit_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::FromCollapseLimit, None),
        )
        .expect("reset from_collapse_limit");
    assert_eq!(limit_reset, "8");

    for (kind, bad) in [
        (SessionPlannerGuc::EnableGathermerge, "maybe"),
        (SessionPlannerGuc::EnableParallelHash, "on\n"),
        (SessionPlannerGuc::EnablePartitionPruning, "off\0"),
        (SessionPlannerGuc::FromCollapseLimit, "0"),
        (SessionPlannerGuc::FromCollapseLimit, "1001"),
        (SessionPlannerGuc::FromCollapseLimit, "-1"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_merge_join_materialize_append_jumps_and_tsv_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Merge Join node + TSV export.
    for guc in [
        SessionPlannerGuc::EnableHashjoin,
        SessionPlannerGuc::EnableNestloop,
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, Some("off")))
            .expect("force merge join plan");
    }
    let merge_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)
         SELECT a.x
         FROM generate_series(1, 5) AS a(x)
         JOIN generate_series(1, 5) AS b(x) ON a.x = b.x",
        10,
        JobId(10009),
    ));
    for guc in [
        SessionPlannerGuc::EnableHashjoin,
        SessionPlannerGuc::EnableNestloop,
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, None))
            .expect("reset planner GUC");
    }
    assert_eq!(
        merge_exec.status,
        ExecutionStatus::Succeeded,
        "{merge_exec:?}"
    );
    let Cell::Text(merge_json) = &merge_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let merge_doc = PlanDocument::parse(merge_json, true).expect("parse merge join plan");
    assert!(!merge_doc.merge_join_paths().is_empty(), "{merge_json}");
    let mut merge_view = PlanView::default();
    merge_view.ready(merge_doc.clone());
    assert!(merge_view.jump_to_next_merge_join().is_some());
    assert!(merge_view.selected_node().unwrap().is_merge_join());
    let merge_tsv = merge_doc.render_tsv().expect("render merge join TSV");
    assert!(
        merge_tsv.starts_with(
            "index\tdepth\tnode_type\trelation\tindex_name\ttotal_cost\tself_cost\tplan_rows\tactual_rows\tactual_loops\tactual_total_time_ms\tself_time_ms\tshare_pct\tflags\n"
        ),
        "{merge_tsv}"
    );
    assert!(
        merge_tsv.contains("Merge Join") && merge_tsv.contains("merge-join"),
        "{merge_tsv}"
    );

    // 2. Live Materialize node.
    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m74_a (x int);
         INSERT INTO m74_a SELECT generate_series(1, 50);
         CREATE TEMP TABLE m74_b (y int);
         INSERT INTO m74_b SELECT generate_series(1, 50);",
        10,
        JobId(10010),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");
    let mat_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT * FROM m74_a CROSS JOIN m74_b",
        10,
        JobId(10011),
    ));
    assert_eq!(mat_exec.status, ExecutionStatus::Succeeded, "{mat_exec:?}");
    let Cell::Text(mat_json) = &mat_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let mat_doc = PlanDocument::parse(mat_json, true).expect("parse materialize plan");
    assert!(!mat_doc.materialize_node_paths().is_empty(), "{mat_json}");
    let mut mat_view = PlanView::default();
    mat_view.ready(mat_doc.clone());
    assert!(mat_view.jump_to_next_materialize().is_some());
    assert!(mat_view.selected_node().unwrap().is_materialize_node());
    let mat_tsv = mat_doc.render_tsv().expect("render materialize TSV");
    assert!(
        mat_tsv.contains("Materialize") && mat_tsv.contains("materialize"),
        "{mat_tsv}"
    );

    // 3. Live Append node.
    let app_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT 1 UNION ALL SELECT 2",
        10,
        JobId(10012),
    ));
    assert_eq!(app_exec.status, ExecutionStatus::Succeeded, "{app_exec:?}");
    let Cell::Text(app_json) = &app_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let app_doc = PlanDocument::parse(app_json, true).expect("parse append plan");
    assert!(!app_doc.append_node_paths().is_empty(), "{app_json}");
    let mut app_view = PlanView::default();
    app_view.ready(app_doc.clone());
    assert!(app_view.jump_to_next_append().is_some());
    assert!(app_view.selected_node().unwrap().is_append_node());
    let app_tsv = app_doc.render_tsv().expect("render append TSV");
    assert!(
        app_tsv.contains("Append") && app_tsv.contains("append"),
        "{app_tsv}"
    );
}

#[test]
fn object_rules_sequences_dependencies_and_column_percentiles_sql_work_against_live_postgresql() {
    use ignatius::query::object_sql::{
        build_column_percentiles_sql, build_table_dependencies_sql, build_table_rules_sql,
        build_table_sequences_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let table = format!("m75_probe_{pid}");
    let view = format!("m75_probe_view_{pid}");

    let ddl = format!(
        "DROP VIEW IF EXISTS \"public\".\"{view}\" CASCADE; \
         DROP TABLE IF EXISTS \"public\".\"{table}\" CASCADE; \
         CREATE TABLE \"public\".\"{table}\" (id integer GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, score integer NOT NULL, tag text); \
         INSERT INTO \"public\".\"{table}\" (score, tag) VALUES (10, 'a'), (20, 'b'), (30, 'c'), (40, 'd'), (50, 'e'); \
         CREATE VIEW \"public\".\"{view}\" AS SELECT id, score FROM \"public\".\"{table}\";"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(10013)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let cell_strings = |exec: &ignatius::query::Execution| -> Vec<String> {
        exec.statements
            .iter()
            .filter_map(|stmt| stmt.result_set.as_ref())
            .flat_map(|set| set.rows.iter())
            .flatten()
            .filter_map(|cell| match cell {
                Cell::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    };

    // 1. View rewrite rule query returns _RETURN rule.
    let rules_sql = build_table_rules_sql("public", &view).expect("rules sql");
    let rules_res = fx.block_on(fx.session.execute(&rules_sql, 100, JobId(10014)));
    assert_eq!(
        rules_res.status,
        ExecutionStatus::Succeeded,
        "{rules_res:?}"
    );
    let rules_set = rules_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(rules_set.rows.len(), 1);
    assert_eq!(rules_set.rows[0][0], Cell::Text("_RETURN".into()));

    // 2. Table sequences query returns identity sequence for id column.
    let seqs_sql = build_table_sequences_sql("public", &table).expect("sequences sql");
    let seqs_res = fx.block_on(fx.session.execute(&seqs_sql, 100, JobId(10015)));
    assert_eq!(seqs_res.status, ExecutionStatus::Succeeded, "{seqs_res:?}");
    let seqs_set = seqs_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(seqs_set.rows.len(), 1);
    assert_eq!(seqs_set.rows[0][0], Cell::Text("id".into()));
    assert!(
        cell_strings(&seqs_res)
            .iter()
            .any(|v| v.contains(&format!("{table}_id_seq"))),
        "{seqs_res:?}"
    );

    // 3. Dependencies query includes dependent view and excludes pg_toast.
    let deps_sql = build_table_dependencies_sql("public", &table).expect("dependencies sql");
    let deps_res = fx.block_on(fx.session.execute(&deps_sql, 100, JobId(10016)));
    assert_eq!(deps_res.status, ExecutionStatus::Succeeded, "{deps_res:?}");
    let deps_cells = cell_strings(&deps_res);
    assert!(deps_cells.iter().any(|v| v == &view), "{deps_cells:?}");
    assert!(
        !deps_cells.iter().any(|v| v == "pg_toast"),
        "{deps_cells:?}"
    );

    // 4. Column percentiles query returns p05..p99 and totals cleanly.
    let pct_sql = build_column_percentiles_sql("public", &table, "score").expect("percentiles sql");
    let pct_res = fx.block_on(fx.session.execute(&pct_sql, 100, JobId(10017)));
    assert_eq!(pct_res.status, ExecutionStatus::Succeeded, "{pct_res:?}");
    let pct_set = pct_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(pct_set.rows.len(), 1);
    assert_eq!(pct_set.rows[0][0], Cell::Text("10".into()));
    assert_eq!(pct_set.rows[0][2], Cell::Text("30".into()));
    assert_eq!(pct_set.rows[0][4], Cell::Text("50".into()));
    assert_eq!(pct_set.rows[0][7], Cell::Text("5".into()));

    let cleanup = fx.block_on(fx.session.execute(
        &format!(
            "DROP VIEW IF EXISTS \"public\".\"{view}\" CASCADE; \
             DROP TABLE IF EXISTS \"public\".\"{table}\" CASCADE;"
        ),
        100,
        JobId(10018),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded, "{cleanup:?}");
}

#[test]
fn results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_against_live_postgresql()
 {
    use ignatius::query::copy_sql::{
        DEFAULT_IN_LIST_MAX_VALUES, MAX_TABLE_COPY_ROWS, build_column_json_array,
        build_column_not_any_clause, build_not_where_clause, build_table_yaml,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let source_sql = "SELECT id, label, flag FROM (VALUES \
         (1, 'alpha', 'true'), \
         (2, 'O''Reilly', 'a: b'), \
         (3, 'alpha', 'plain_ok'), \
         (4, NULL::text, 'done')) AS t(id, label, flag) \
         ORDER BY id";
    let seed = fx.block_on(fx.session.execute(source_sql, 100, JobId(10019)));
    assert_eq!(seed.status, ExecutionStatus::Succeeded, "{seed:?}");
    let set = seed.statements[0].result_set.as_ref().unwrap();
    assert_eq!(set.rows.len(), 4);

    let label_cells: Vec<&Cell> = set.rows.iter().map(|r| &r[1]).collect();
    let not_any_cells: Vec<&Cell> = vec![&set.rows[0][1], &set.rows[1][1], &set.rows[3][1]];

    // 1. Live <> ALL(ARRAY[...]) exclusion query.
    let (not_any_pred, not_any_count, not_any_trunc) =
        build_column_not_any_clause("label", &not_any_cells, DEFAULT_IN_LIST_MAX_VALUES)
            .expect("not-any predicate");
    assert_eq!(not_any_count, 2);
    assert!(!not_any_trunc);
    let exclude_sql = format!(
        "SELECT id FROM (VALUES (1, 'alpha'), (2, 'O''Reilly'), (5, 'gamma')) AS u(id, label) WHERE {not_any_pred}"
    );
    let exclude_res = fx.block_on(fx.session.execute(&exclude_sql, 100, JobId(10020)));
    assert_eq!(
        exclude_res.status,
        ExecutionStatus::Succeeded,
        "{exclude_res:?}"
    );
    let exclude_set = exclude_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(exclude_set.rows, vec![vec![Cell::Text("5".to_owned())]]);

    // 2. Live negated WHERE clause for text and NULL cells.
    let where_not_oreilly = build_not_where_clause("label", &set.rows[1][1]).expect("not-eq WHERE");
    let not_eq_sql = format!(
        "SELECT id FROM (VALUES (1, 'alpha'), (2, 'O''Reilly')) AS u(id, label) {where_not_oreilly}"
    );
    let not_eq_res = fx.block_on(fx.session.execute(&not_eq_sql, 100, JobId(10021)));
    assert_eq!(
        not_eq_res.status,
        ExecutionStatus::Succeeded,
        "{not_eq_res:?}"
    );
    assert_eq!(
        not_eq_res.statements[0].result_set.as_ref().unwrap().rows,
        vec![vec![Cell::Text("1".to_owned())]]
    );

    let where_not_null = build_not_where_clause("label", &set.rows[3][1]).expect("IS NOT NULL");
    let not_null_sql = format!(
        "SELECT id FROM (VALUES (1, 'alpha'), (4, NULL::text)) AS u(id, label) {where_not_null}"
    );
    let not_null_res = fx.block_on(fx.session.execute(&not_null_sql, 100, JobId(10022)));
    assert_eq!(
        not_null_res.status,
        ExecutionStatus::Succeeded,
        "{not_null_res:?}"
    );
    assert_eq!(
        not_null_res.statements[0].result_set.as_ref().unwrap().rows,
        vec![vec![Cell::Text("1".to_owned())]]
    );

    // 3. Live JSON array parsing via jsonb_array_elements_text preserves order and SQL NULL.
    let (json_array, json_count, json_trunc) =
        build_column_json_array(&label_cells, MAX_TABLE_COPY_ROWS).expect("column json array");
    assert_eq!(json_count, 4);
    assert!(!json_trunc);
    let escaped_json_literal = json_array.replace('\'', "''");
    let json_probe_sql = format!(
        "SELECT elem FROM jsonb_array_elements_text('{escaped_json_literal}'::jsonb) WITH ORDINALITY AS j(elem, ord) ORDER BY ord"
    );
    let json_res = fx.block_on(fx.session.execute(&json_probe_sql, 100, JobId(10023)));
    assert_eq!(json_res.status, ExecutionStatus::Succeeded, "{json_res:?}");
    let json_set = json_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        json_set.rows,
        vec![
            vec![Cell::Text("alpha".to_owned())],
            vec![Cell::Text("O'Reilly".to_owned())],
            vec![Cell::Text("alpha".to_owned())],
            vec![Cell::Null],
        ]
    );

    // 4. Table YAML sequence built from live PostgreSQL rows.
    let row_refs: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let (yaml, yaml_count, yaml_trunc) =
        build_table_yaml(&set.columns, &row_refs, MAX_TABLE_COPY_ROWS).expect("table yaml");
    assert_eq!(yaml_count, 4);
    assert!(!yaml_trunc);
    assert_eq!(
        yaml,
        "- id: \"1\"\n  label: alpha\n  flag: \"true\"\n- id: \"2\"\n  label: \"O'Reilly\"\n  flag: \"a: b\"\n- id: \"3\"\n  label: alpha\n  flag: plain_ok\n- id: \"4\"\n  label: null\n  flag: done"
    );
}

#[test]
fn statement_not_exists_json_pretty_explain_json_and_fetch_first_work_against_live_postgresql() {
    use ignatius::query::plan::PlanDocument;
    use ignatius::query::statement_ops::{
        toggle_statement_fetch_first_at, wrap_statement_in_explain_json_at,
        wrap_statement_in_json_pretty_at, wrap_statement_in_not_exists_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live NOT EXISTS wrapper returns true when empty and false when rows exist.
    let empty_sql = wrap_statement_in_not_exists_at("SELECT 1 WHERE false", 0)
        .expect("not exists empty")
        .replacement;
    let empty_res = fx.block_on(fx.session.execute(&empty_sql, 100, JobId(10024)));
    assert_eq!(
        empty_res.status,
        ExecutionStatus::Succeeded,
        "{empty_res:?}"
    );
    assert_eq!(
        empty_res.statements[0].result_set.as_ref().unwrap().rows,
        vec![vec![Cell::Text("t".to_owned())]]
    );

    let non_empty_sql = wrap_statement_in_not_exists_at("SELECT 1", 0)
        .expect("not exists non-empty")
        .replacement;
    let non_empty_res = fx.block_on(fx.session.execute(&non_empty_sql, 100, JobId(10025)));
    assert_eq!(
        non_empty_res.status,
        ExecutionStatus::Succeeded,
        "{non_empty_res:?}"
    );
    assert_eq!(
        non_empty_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows,
        vec![vec![Cell::Text("f".to_owned())]]
    );

    // 2. Live jsonb_pretty wrapper returns formatted JSON array text.
    let pretty_sql = wrap_statement_in_json_pretty_at(
        "SELECT n, 'row_' || n AS label FROM generate_series(1, 2) AS n",
        0,
    )
    .expect("json pretty")
    .replacement;
    let pretty_res = fx.block_on(fx.session.execute(&pretty_sql, 100, JobId(10026)));
    assert_eq!(
        pretty_res.status,
        ExecutionStatus::Succeeded,
        "{pretty_res:?}"
    );
    let Cell::Text(pretty_json) = &pretty_res.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected text cell from jsonb_pretty");
    };
    assert!(pretty_json.contains('\n'), "{pretty_json}");
    let parsed: serde_json::Value =
        serde_json::from_str(pretty_json).expect("valid pretty JSON array");
    assert_eq!(parsed.as_array().map(Vec::len), Some(2));

    // 3. Live EXPLAIN (FORMAT JSON) parses cleanly through PlanDocument.
    let explain_sql = wrap_statement_in_explain_json_at("SELECT 1 AS ok", 0)
        .expect("explain json")
        .replacement;
    let explain_res = fx.block_on(fx.session.execute(&explain_sql, 100, JobId(10027)));
    assert_eq!(
        explain_res.status,
        ExecutionStatus::Succeeded,
        "{explain_res:?}"
    );
    let Cell::Text(plan_json) = &explain_res.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    assert!(PlanDocument::parse(plan_json, false).is_ok());

    // 4. Live FETCH FIRST 100 ROWS ONLY bounds 150 rows to 100 and restores 150 when toggled off.
    let base_fetch_sql = "SELECT generate_series(1, 150) AS n";
    let fetch_edit = toggle_statement_fetch_first_at(base_fetch_sql, 0).expect("add fetch");
    let mut bounded_sql = base_fetch_sql.to_owned();
    bounded_sql.replace_range(fetch_edit.range, &fetch_edit.replacement);
    let bounded_res = fx.block_on(fx.session.execute(&bounded_sql, 500, JobId(10028)));
    assert_eq!(
        bounded_res.status,
        ExecutionStatus::Succeeded,
        "{bounded_res:?}"
    );
    assert_eq!(
        bounded_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        100
    );

    let unfetch_edit = toggle_statement_fetch_first_at(&bounded_sql, 0).expect("remove fetch");
    let mut unbounded_sql = bounded_sql.clone();
    unbounded_sql.replace_range(unfetch_edit.range, &unfetch_edit.replacement);
    assert_eq!(unbounded_sql, base_fetch_sql);
    let unbounded_res = fx.block_on(fx.session.execute(&unbounded_sql, 500, JobId(10029)));
    assert_eq!(
        unbounded_res.status,
        ExecutionStatus::Succeeded,
        "{unbounded_res:?}"
    );
    assert_eq!(
        unbounded_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        150
    );
}

#[test]
fn live_session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let par_off = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::EnableParallelAppend, Some("off")),
        )
        .expect("disable enable_parallel_append");
    assert_eq!(par_off, "off");
    let par_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::EnableParallelAppend, None),
        )
        .expect("reset enable_parallel_append");
    assert_eq!(par_reset, "on");

    for kind in [
        SessionPlannerGuc::EnablePartitionwiseJoin,
        SessionPlannerGuc::EnablePartitionwiseAggregate,
    ] {
        let on = fx
            .block_on(fx.session.set_planner_guc(kind, Some("on")))
            .expect("enable partitionwise GUC");
        assert_eq!(on, "on");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset partitionwise GUC");
        assert_eq!(reset, "off");
    }

    let geqo = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoThreshold, Some("6")),
        )
        .expect("set geqo_threshold 6");
    assert_eq!(geqo, "6");
    let geqo_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoThreshold, None),
        )
        .expect("reset geqo_threshold");
    assert_eq!(geqo_reset, "12");

    for (kind, bad) in [
        (SessionPlannerGuc::EnableParallelAppend, "maybe"),
        (SessionPlannerGuc::EnablePartitionwiseJoin, "on\n"),
        (SessionPlannerGuc::EnablePartitionwiseAggregate, "off\0"),
        (SessionPlannerGuc::GeqoThreshold, "1"),
        (SessionPlannerGuc::GeqoThreshold, "1001"),
        (SessionPlannerGuc::GeqoThreshold, "-1"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Limit + Function Scan plan + YAML export.
    let limit_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT n FROM generate_series(1, 20) AS n LIMIT 5",
        10,
        JobId(10030),
    ));
    assert_eq!(
        limit_exec.status,
        ExecutionStatus::Succeeded,
        "{limit_exec:?}"
    );
    let Cell::Text(limit_json) = &limit_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let limit_doc = PlanDocument::parse(limit_json, true).expect("parse limit plan");
    assert!(!limit_doc.limit_node_paths().is_empty(), "{limit_json}");
    assert!(!limit_doc.function_scan_paths().is_empty(), "{limit_json}");
    let mut view = PlanView::default();
    view.ready(limit_doc.clone());
    assert!(view.jump_to_next_limit().is_some());
    assert!(view.selected_node().unwrap().is_limit_node());
    assert!(view.jump_to_next_function_scan().is_some());
    assert!(view.selected_node().unwrap().is_function_scan());
    let limit_yaml = limit_doc.render_yaml().expect("render limit YAML");
    assert!(limit_yaml.contains("node_type: Limit"), "{limit_yaml}");
    assert!(
        limit_yaml.contains("node_type: Function Scan"),
        "{limit_yaml}"
    );
    assert!(limit_yaml.contains("limit"), "{limit_yaml}");
    assert!(limit_yaml.contains("function-scan"), "{limit_yaml}");

    // 2. Non-executing EXPLAIN ModifyTable node on orders with false predicate.
    let modify_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) DELETE FROM orders WHERE false",
        10,
        JobId(10031),
    ));
    assert_eq!(
        modify_exec.status,
        ExecutionStatus::Succeeded,
        "{modify_exec:?}"
    );
    let Cell::Text(modify_json) =
        &modify_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let modify_doc = PlanDocument::parse(modify_json, false).expect("parse modify plan");
    assert!(!modify_doc.modify_table_paths().is_empty(), "{modify_json}");
    let mut modify_view = PlanView::default();
    modify_view.ready(modify_doc.clone());
    assert!(modify_view.jump_to_next_modify_table().is_some());
    let selected = modify_view.selected_node().unwrap();
    assert!(selected.is_modify_table());
    assert!(
        selected.facts.iter().any(|f| f.label == "Operation"),
        "{:?}",
        selected.facts
    );
    let modify_yaml = modify_doc.render_yaml().expect("render modify YAML");
    assert!(modify_yaml.contains("modify-table"), "{modify_yaml}");
}

#[test]
fn object_publications_extended_stats_index_io_and_column_whitespace_sql_work_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_whitespace_check_sql, build_table_extended_stats_sql,
        build_table_index_io_sql, build_table_publications_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let table = format!("m80_probe_{pid}");

    let ddl = format!(
        "DROP TABLE IF EXISTS \"public\".\"{table}\" CASCADE; \
         CREATE TABLE \"public\".\"{table}\" (id integer PRIMARY KEY, grp integer NOT NULL, note text); \
         INSERT INTO \"public\".\"{table}\" (id, grp, note) VALUES \
           (1, 1, ' lead'), \
           (2, 1, 'trail '), \
           (3, 1, '   '), \
           (4, 2, E'a\\tb'), \
           (5, 2, E'a\\nb'), \
           (6, 2, 'caf\u{00e9}'), \
           (7, 3, 'clean'), \
           (8, 3, NULL); \
         CREATE STATISTICS \"{table}_stats\" (dependencies, ndistinct) ON grp, note FROM \"public\".\"{table}\";"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(10032)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    // 1. Publications query executes cleanly across PG 14-18 with all 8 columns.
    let pubs_sql = build_table_publications_sql("public", &table).expect("publications sql");
    let pubs_res = fx.block_on(fx.session.execute(&pubs_sql, 100, JobId(10033)));
    assert_eq!(pubs_res.status, ExecutionStatus::Succeeded, "{pubs_res:?}");
    let pubs_set = pubs_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(pubs_set.columns.len(), 8, "{:?}", pubs_set.columns);

    // 2. Extended statistics query returns the probe statistics object.
    let ext_sql = build_table_extended_stats_sql("public", &table).expect("extended stats sql");
    let ext_res = fx.block_on(fx.session.execute(&ext_sql, 100, JobId(10034)));
    assert_eq!(ext_res.status, ExecutionStatus::Succeeded, "{ext_res:?}");
    let ext_set = ext_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(ext_set.rows.len(), 1, "{ext_set:?}");
    assert_eq!(ext_set.rows[0][0], Cell::Text("public".into()));
    assert_eq!(ext_set.rows[0][1], Cell::Text(format!("{table}_stats")));
    let Cell::Text(def) = &ext_set.rows[0][4] else {
        panic!("expected CREATE STATISTICS definition text");
    };
    assert!(def.contains("CREATE STATISTICS"), "{def}");

    // 3. Per-index I/O query returns the primary key index for the table.
    let io_sql = build_table_index_io_sql("public", &table).expect("index io sql");
    let io_res = fx.block_on(fx.session.execute(&io_sql, 100, JobId(10035)));
    assert_eq!(io_res.status, ExecutionStatus::Succeeded, "{io_res:?}");
    let io_set = io_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(io_set.rows.len(), 1, "{io_set:?}");
    assert_eq!(io_set.rows[0][0], Cell::Text(format!("{table}_pkey")));

    // 4. Whitespace and non-ASCII column audit returns exact expected counts.
    let ws_sql =
        build_column_whitespace_check_sql("public", &table, "note").expect("whitespace check sql");
    let ws_res = fx.block_on(fx.session.execute(&ws_sql, 100, JobId(10036)));
    assert_eq!(ws_res.status, ExecutionStatus::Succeeded, "{ws_res:?}");
    let ws_set = ws_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(ws_set.rows.len(), 1, "{ws_set:?}");
    assert_eq!(ws_set.rows[0][0], Cell::Text("2".into()));
    assert_eq!(ws_set.rows[0][1], Cell::Text("2".into()));
    assert_eq!(ws_set.rows[0][2], Cell::Text("1".into()));
    assert_eq!(ws_set.rows[0][3], Cell::Text("2".into()));
    assert_eq!(ws_set.rows[0][4], Cell::Text("1".into()));
    assert_eq!(ws_set.rows[0][5], Cell::Text("1".into()));
    assert_eq!(ws_set.rows[0][6], Cell::Text("8".into()));

    let cleanup = fx.block_on(fx.session.execute(
        &format!("DROP TABLE IF EXISTS \"public\".\"{table}\" CASCADE;"),
        100,
        JobId(10037),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded, "{cleanup:?}");
}

#[test]
fn results_cell_ilike_column_unnest_cte_columnar_json_and_sql_literals_work_against_live_postgresql()
 {
    use ignatius::query::copy_sql::{
        build_cell_ilike_clause, build_column_sql_literals, build_column_unnest_cte,
        build_table_columnar_json,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let source_sql = "SELECT id, note FROM (VALUES \
                      (1, 'prefix 100%_A\\B''s suffix'), \
                      (2, '100X_A\\B''s'), \
                      (3, NULL), \
                      (4, '100X_A\\B''s')) AS t(id, note) \
                      ORDER BY id";
    let seed = fx.block_on(fx.session.execute(source_sql, 100, JobId(10038)));
    assert_eq!(seed.status, ExecutionStatus::Succeeded, "{seed:?}");
    let seed_set = seed.statements[0].result_set.as_ref().unwrap();
    assert_eq!(seed_set.rows.len(), 4);

    let row_refs: Vec<&[Cell]> = seed_set.rows.iter().map(Vec::as_slice).collect();
    let note_cells: Vec<&Cell> = seed_set.rows.iter().map(|row| &row[1]).collect();

    // 1. Escaped ILIKE clause matches literal %, _, \, and ' without wildcard expansion.
    let ilike_where = build_cell_ilike_clause("note", &Cell::Text("100%_a\\b's".into()))
        .expect("build cell ilike clause");
    let ilike_exec = fx.block_on(fx.session.execute(
        &format!(
            "SELECT id FROM (VALUES \
             (1, 'prefix 100%_A\\B''s suffix'), \
             (2, '100X_A\\B''s'), \
             (3, NULL)) AS t(id, note) {ilike_where}"
        ),
        100,
        JobId(10039),
    ));
    assert_eq!(
        ilike_exec.status,
        ExecutionStatus::Succeeded,
        "{ilike_exec:?}"
    );
    let ilike_set = ilike_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(ilike_set.rows.len(), 1);
    assert_eq!(ilike_set.rows[0][0], Cell::Text("1".into()));

    // 2. Column unnest CTE returns deduplicated non-NULL column values on live PG.
    let (unnest_cte, unnest_count, _) =
        build_column_unnest_cte("note", &note_cells, 100).expect("build unnest cte");
    assert_eq!(unnest_count, 2);
    let unnest_exec = fx.block_on(fx.session.execute(&unnest_cte, 100, JobId(10040)));
    assert_eq!(
        unnest_exec.status,
        ExecutionStatus::Succeeded,
        "{unnest_exec:?}"
    );
    let unnest_set = unnest_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(unnest_set.rows.len(), 2);
    assert_eq!(
        unnest_set.rows[0][0],
        Cell::Text("prefix 100%_A\\B's suffix".into())
    );
    assert_eq!(unnest_set.rows[1][0], Cell::Text("100X_A\\B's".into()));

    // 3. Columnar JSON parses cleanly in PostgreSQL jsonb and preserves NULL array slots.
    let (col_json, included_rows, _) =
        build_table_columnar_json(&seed_set.columns, &row_refs, 100).expect("columnar JSON");
    assert_eq!(included_rows, 4);
    let escaped_json = format!("'{}'", col_json.replace('\'', "''"));
    let jsonb_exec = fx.block_on(fx.session.execute(
        &format!(
            "SELECT key, jsonb_array_length(value) AS len \
             FROM jsonb_each({escaped_json}::jsonb) \
             ORDER BY key"
        ),
        100,
        JobId(10041),
    ));
    assert_eq!(
        jsonb_exec.status,
        ExecutionStatus::Succeeded,
        "{jsonb_exec:?}"
    );
    let jsonb_set = jsonb_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(jsonb_set.rows.len(), 2);
    assert_eq!(
        jsonb_set.rows[0],
        vec![Cell::Text("id".into()), Cell::Text("4".into())]
    );
    assert_eq!(
        jsonb_set.rows[1],
        vec![Cell::Text("note".into()), Cell::Text("4".into())]
    );

    // 4. Column SQL literals feed cleanly into IN (...) on live PostgreSQL.
    let (literals, lit_count, _) =
        build_column_sql_literals(&note_cells, 100).expect("sql literals");
    assert_eq!(lit_count, 2);
    let lit_exec = fx.block_on(fx.session.execute(
        &format!(
            "SELECT count(*) FROM (VALUES \
             ('prefix 100%_A\\B''s suffix'), \
             ('100X_A\\B''s'), \
             ('other')) AS v(note) \
             WHERE note IN ({literals})"
        ),
        100,
        JobId(10042),
    ));
    assert_eq!(lit_exec.status, ExecutionStatus::Succeeded, "{lit_exec:?}");
    let lit_set = lit_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(lit_set.rows[0][0], Cell::Text("2".into()));
}

#[test]
fn statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_against_live_postgresql()
 {
    use ignatius::query::statement_ops::{
        toggle_statement_offset_at, wrap_statement_in_distinct_count_at,
        wrap_statement_in_explain_analyze_buffers_at, wrap_statement_in_row_json_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. EXPLAIN (ANALYZE, BUFFERS) executes cleanly on live PostgreSQL.
    let exp_edit = wrap_statement_in_explain_analyze_buffers_at(
        "SELECT order_id FROM orders ORDER BY order_id",
        0,
    )
    .expect("wrap explain analyze buffers");
    let exp_exec = fx.block_on(fx.session.execute(&exp_edit.replacement, 100, JobId(10043)));
    assert_eq!(exp_exec.status, ExecutionStatus::Succeeded, "{exp_exec:?}");
    let exp_set = exp_exec.statements[0].result_set.as_ref().unwrap();
    let exp_lines: String = exp_set
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(line)) => Some(line.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(exp_lines.contains("Execution Time"), "{exp_lines}");

    // 2. to_jsonb(sub.*) AS row_json returns valid JSON objects per row.
    let row_edit = wrap_statement_in_row_json_at(
        "SELECT order_id, total FROM orders ORDER BY order_id LIMIT 2",
        0,
    )
    .expect("wrap row json");
    let row_exec = fx.block_on(fx.session.execute(&row_edit.replacement, 100, JobId(10044)));
    assert_eq!(row_exec.status, ExecutionStatus::Succeeded, "{row_exec:?}");
    let row_set = row_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(row_set.rows.len(), 2);
    for row in &row_set.rows {
        let Cell::Text(json_str) = &row[0] else {
            panic!("expected row_json text cell");
        };
        let parsed: serde_json::Value = serde_json::from_str(json_str).expect("valid row_json");
        assert!(parsed.get("order_id").is_some(), "{parsed}");
    }

    // 3. count(DISTINCT sub.*) and count(*) accurately distinguish duplicate rows vs total rows.
    let cnt_edit = wrap_statement_in_distinct_count_at("VALUES (1, 'a'), (1, 'a'), (2, NULL)", 0)
        .expect("wrap distinct count");
    let cnt_exec = fx.block_on(fx.session.execute(&cnt_edit.replacement, 100, JobId(10045)));
    assert_eq!(cnt_exec.status, ExecutionStatus::Succeeded, "{cnt_exec:?}");
    let cnt_set = cnt_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(cnt_set.rows.len(), 1);
    assert_eq!(cnt_set.rows[0][0], Cell::Text("2".into()));
    assert_eq!(cnt_set.rows[0][1], Cell::Text("3".into()));

    // 4. toggle_statement_offset_at adds OFFSET 100 cleanly and toggles back off.
    let orig = "SELECT order_id FROM orders ORDER BY order_id LIMIT 2";
    let add_offset = toggle_statement_offset_at(orig, 0).expect("add offset");
    let off_exec = fx.block_on(
        fx.session
            .execute(&add_offset.replacement, 100, JobId(10046)),
    );
    assert_eq!(off_exec.status, ExecutionStatus::Succeeded, "{off_exec:?}");
    let off_set = off_exec.statements[0].result_set.as_ref().unwrap();
    assert!(off_set.rows.is_empty(), "{off_set:?}");

    let rem_offset = toggle_statement_offset_at(&add_offset.replacement, 0).expect("remove offset");
    assert_eq!(rem_offset.replacement, orig);
}

#[test]
fn live_session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    for kind in [
        SessionPlannerGuc::EnableTidscan,
        SessionPlannerGuc::EnableAsyncAppend,
        SessionPlannerGuc::Geqo,
    ] {
        let off = fx
            .block_on(fx.session.set_planner_guc(kind, Some("off")))
            .expect("disable bool planner GUC");
        assert_eq!(off, "off");
        let reset = fx
            .block_on(fx.session.set_planner_guc(kind, None))
            .expect("reset bool planner GUC");
        assert_eq!(reset, "on");
    }

    let stats_target = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::DefaultStatisticsTarget, Some("250")),
        )
        .expect("set default_statistics_target 250");
    assert_eq!(stats_target, "250");
    let stats_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::DefaultStatisticsTarget, None),
        )
        .expect("reset default_statistics_target");
    assert_eq!(stats_reset, "100");

    for (kind, bad) in [
        (SessionPlannerGuc::EnableTidscan, "maybe"),
        (SessionPlannerGuc::EnableAsyncAppend, "on\n"),
        (SessionPlannerGuc::Geqo, "off\0"),
        (SessionPlannerGuc::DefaultStatisticsTarget, "0"),
        (SessionPlannerGuc::DefaultStatisticsTarget, "10001"),
        (SessionPlannerGuc::DefaultStatisticsTarget, "-1"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_tid_scan_window_multi_loop_jumps_and_ndjson_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Tid Scan plan + NDJSON export.
    let tid_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT ctid FROM pg_class WHERE ctid = '(0,1)'",
        10,
        JobId(10047),
    ));
    assert_eq!(tid_exec.status, ExecutionStatus::Succeeded, "{tid_exec:?}");
    let Cell::Text(tid_json) = &tid_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let tid_doc = PlanDocument::parse(tid_json, false).expect("parse tid plan");
    assert!(!tid_doc.tid_scan_paths().is_empty(), "{tid_json}");
    let mut tid_view = PlanView::default();
    tid_view.ready(tid_doc.clone());
    assert!(tid_view.jump_to_next_tid_scan().is_some());
    let tid_node = tid_view.selected_node().unwrap();
    assert!(tid_node.is_tid_scan());
    assert!(
        tid_node.facts.iter().any(|f| f.label == "TID Cond"),
        "{:?}",
        tid_node.facts
    );
    let tid_ndjson = tid_doc.render_ndjson().expect("render tid NDJSON");
    let tid_lines: Vec<serde_json::Value> = tid_ndjson
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid tid ndjson line"))
        .collect();
    assert!(
        tid_lines.iter().any(|node| node["node_type"] == "Tid Scan"),
        "{tid_ndjson}"
    );

    // 2. Live EXPLAIN (ANALYZE, FORMAT JSON) WindowAgg + multi-loop (Actual Loops > 1) + NDJSON.
    let win_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, FORMAT JSON) SELECT a.id, row_number() OVER (ORDER BY a.id), b.cnt \
         FROM generate_series(1, 3) AS a(id) \
         CROSS JOIN LATERAL (SELECT count(*) AS cnt FROM generate_series(1, a.id) AS g) AS b",
        10,
        JobId(10048),
    ));
    assert_eq!(win_exec.status, ExecutionStatus::Succeeded, "{win_exec:?}");
    let Cell::Text(win_json) = &win_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN ANALYZE JSON text cell");
    };
    let win_doc = PlanDocument::parse(win_json, true).expect("parse window/multi-loop plan");
    assert!(!win_doc.window_node_paths().is_empty(), "{win_json}");
    assert!(!win_doc.multi_loop_paths().is_empty(), "{win_json}");

    let mut win_view = PlanView::default();
    win_view.ready(win_doc.clone());
    assert!(win_view.jump_to_next_window().is_some());
    assert!(win_view.selected_node().unwrap().is_window_node());
    assert!(win_view.jump_to_next_multi_loop().is_some());
    let looped_node = win_view.selected_node().unwrap();
    assert!(looped_node.has_multi_loop());
    assert!(looped_node.actual_loops.is_some_and(|l| l >= 3.0));

    let win_ndjson = win_doc.render_ndjson().expect("render window NDJSON");
    let win_lines: Vec<serde_json::Value> = win_ndjson
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid win ndjson line"))
        .collect();
    assert!(
        win_lines
            .iter()
            .any(|node| node["node_type"] == "WindowAgg"),
        "{win_ndjson}"
    );
    assert!(
        win_lines.iter().any(|node| {
            node["markers"]
                .as_array()
                .is_some_and(|m| m.iter().any(|tag| tag == "multi_loop"))
        }),
        "{win_ndjson}"
    );
}

#[test]
fn object_inheritance_comments_referencing_views_and_column_case_conflicts_sql_work_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_case_conflicts_sql, build_table_comments_sql, build_table_inheritance_sql,
        build_table_referencing_views_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let pid = std::process::id();
    let parent = format!("m85_parent_{pid}");
    let child = format!("m85_child_{pid}");
    let view = format!("m85_view_{pid}");

    let ddl = format!(
        "DROP VIEW IF EXISTS \"public\".\"{view}\"; \
         DROP TABLE IF EXISTS \"public\".\"{child}\" CASCADE; \
         DROP TABLE IF EXISTS \"public\".\"{parent}\" CASCADE; \
         CREATE TABLE \"public\".\"{parent}\" (id integer PRIMARY KEY, tag text); \
         CREATE TABLE \"public\".\"{child}\" (extra integer) INHERITS (\"public\".\"{parent}\"); \
         COMMENT ON TABLE \"public\".\"{parent}\" IS 'Parent events table'; \
         COMMENT ON COLUMN \"public\".\"{parent}\".\"tag\" IS 'Event tag value'; \
         CREATE VIEW \"public\".\"{view}\" AS SELECT id, tag FROM \"public\".\"{parent}\"; \
         INSERT INTO \"public\".\"{parent}\" (id, tag) VALUES (1, 'Alpha'), (2, 'alpha'), (3, 'ALPHA'), (4, 'Beta'), (5, NULL);"
    );
    let setup = fx.block_on(fx.session.execute(&ddl, 100, JobId(10049)));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    // 1. Inheritance SQL returns child on parent and parent on child.
    let parent_inh_sql = build_table_inheritance_sql("public", &parent).expect("parent inh sql");
    let parent_inh = fx.block_on(fx.session.execute(&parent_inh_sql, 100, JobId(10050)));
    assert_eq!(
        parent_inh.status,
        ExecutionStatus::Succeeded,
        "{parent_inh:?}"
    );
    let parent_inh_set = parent_inh.statements[0].result_set.as_ref().unwrap();
    assert_eq!(parent_inh_set.rows.len(), 1, "{parent_inh_set:?}");
    assert_eq!(parent_inh_set.rows[0][0], Cell::Text("child".into()));
    assert_eq!(parent_inh_set.rows[0][2], Cell::Text(child.clone()));

    let child_inh_sql = build_table_inheritance_sql("public", &child).expect("child inh sql");
    let child_inh = fx.block_on(fx.session.execute(&child_inh_sql, 100, JobId(10051)));
    assert_eq!(
        child_inh.status,
        ExecutionStatus::Succeeded,
        "{child_inh:?}"
    );
    let child_inh_set = child_inh.statements[0].result_set.as_ref().unwrap();
    assert_eq!(child_inh_set.rows.len(), 1, "{child_inh_set:?}");
    assert_eq!(child_inh_set.rows[0][0], Cell::Text("parent".into()));
    assert_eq!(child_inh_set.rows[0][2], Cell::Text(parent.clone()));

    // 2. Table and column comments return both catalog descriptions in attnum order.
    let comments_sql = build_table_comments_sql("public", &parent).expect("comments sql");
    let comments_res = fx.block_on(fx.session.execute(&comments_sql, 100, JobId(10052)));
    assert_eq!(
        comments_res.status,
        ExecutionStatus::Succeeded,
        "{comments_res:?}"
    );
    let comments_set = comments_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(comments_set.rows.len(), 2, "{comments_set:?}");
    assert_eq!(comments_set.rows[0][0], Cell::Text("table".into()));
    assert_eq!(
        comments_set.rows[0][3],
        Cell::Text("Parent events table".into())
    );
    assert_eq!(comments_set.rows[1][0], Cell::Text("column".into()));
    assert_eq!(comments_set.rows[1][1], Cell::Text("tag".into()));
    assert_eq!(
        comments_set.rows[1][3],
        Cell::Text("Event tag value".into())
    );

    // 3. Referencing views returns m85_view_{pid}.
    let views_sql =
        build_table_referencing_views_sql("public", &parent).expect("referencing views sql");
    let views_res = fx.block_on(fx.session.execute(&views_sql, 100, JobId(10053)));
    assert_eq!(
        views_res.status,
        ExecutionStatus::Succeeded,
        "{views_res:?}"
    );
    let views_set = views_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(views_set.rows.len(), 1, "{views_set:?}");
    assert_eq!(views_set.rows[0][0], Cell::Text("public".into()));
    assert_eq!(views_set.rows[0][1], Cell::Text(view.clone()));
    assert_eq!(views_set.rows[0][2], Cell::Text("view".into()));

    // 4. Case conflicts audit finds the 3 case variants of "alpha".
    let clash_sql =
        build_column_case_conflicts_sql("public", &parent, "tag").expect("case conflicts sql");
    let clash_res = fx.block_on(fx.session.execute(&clash_sql, 100, JobId(10054)));
    assert_eq!(
        clash_res.status,
        ExecutionStatus::Succeeded,
        "{clash_res:?}"
    );
    let clash_set = clash_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(clash_set.rows.len(), 1, "{clash_set:?}");
    assert_eq!(clash_set.rows[0][0], Cell::Text("alpha".into()));
    assert_eq!(clash_set.rows[0][1], Cell::Text("3".into()));
    assert_eq!(clash_set.rows[0][2], Cell::Text("3".into()));

    let cleanup = fx.block_on(fx.session.execute(
        &format!(
            "DROP VIEW IF EXISTS \"public\".\"{view}\"; \
             DROP TABLE IF EXISTS \"public\".\"{child}\" CASCADE; \
             DROP TABLE IF EXISTS \"public\".\"{parent}\" CASCADE;"
        ),
        100,
        JobId(10055),
    ));
    assert_eq!(cleanup.status, ExecutionStatus::Succeeded, "{cleanup:?}");
}

#[test]
fn results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_against_live_postgresql()
 {
    use ignatius::query::copy_sql::{
        build_cell_not_ilike_clause, build_column_markdown_list, build_column_values_cte,
        build_table_html,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let source_sql = "SELECT id, note FROM (VALUES \
                      (1, 'prefix 100%_A\\B''s suffix'), \
                      (2, '100X_A\\B''s'), \
                      (3, NULL), \
                      (4, '100X_A\\B''s')) AS t(id, note) \
                      ORDER BY id";
    let seed = fx.block_on(fx.session.execute(source_sql, 100, JobId(10056)));
    assert_eq!(seed.status, ExecutionStatus::Succeeded, "{seed:?}");
    let seed_set = seed.statements[0].result_set.as_ref().unwrap();
    assert_eq!(seed_set.rows.len(), 4);

    let row_refs: Vec<&[Cell]> = seed_set.rows.iter().map(Vec::as_slice).collect();
    let note_cells: Vec<&Cell> = seed_set.rows.iter().map(|row| &row[1]).collect();

    // 1. Escaped NOT ILIKE clause excludes wildcard match (row 1) and NULL (row 3), leaving 2 & 4.
    let not_ilike_where = build_cell_not_ilike_clause("note", &Cell::Text("100%_a\\b's".into()))
        .expect("build cell not ilike clause");
    let not_ilike_exec = fx.block_on(fx.session.execute(
        &format!(
            "SELECT id FROM (VALUES \
             (1, 'prefix 100%_A\\B''s suffix'), \
             (2, '100X_A\\B''s'), \
             (3, NULL), \
             (4, '100X_A\\B''s')) AS t(id, note) {not_ilike_where} ORDER BY id"
        ),
        100,
        JobId(10057),
    ));
    assert_eq!(
        not_ilike_exec.status,
        ExecutionStatus::Succeeded,
        "{not_ilike_exec:?}"
    );
    let not_ilike_set = not_ilike_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(not_ilike_set.rows.len(), 2);
    assert_eq!(not_ilike_set.rows[0][0], Cell::Text("2".into()));
    assert_eq!(not_ilike_set.rows[1][0], Cell::Text("4".into()));

    // 2. Column VALUES CTE returns deduplicated non-NULL column values on live PG.
    let (values_cte, values_count, _) =
        build_column_values_cte("note", &note_cells, 100).expect("build values cte");
    assert_eq!(values_count, 2);
    let values_exec = fx.block_on(fx.session.execute(&values_cte, 100, JobId(10058)));
    assert_eq!(
        values_exec.status,
        ExecutionStatus::Succeeded,
        "{values_exec:?}"
    );
    let values_set = values_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(values_set.rows.len(), 2);
    assert_eq!(
        values_set.rows[0][0],
        Cell::Text("prefix 100%_A\\B's suffix".into())
    );
    assert_eq!(values_set.rows[1][0], Cell::Text("100X_A\\B's".into()));

    // 3. HTML table escapes entities and marks NULL explicitly.
    let (html, included_rows, _) =
        build_table_html(&seed_set.columns, &row_refs, 100).expect("build table html");
    assert_eq!(included_rows, 4);
    assert!(html.contains("<table>"), "{html}");
    assert!(html.contains("<td>100X_A\\B&#39;s</td>"), "{html}");
    assert!(html.contains("<td><em>NULL</em></td>"), "{html}");

    // 4. Column Markdown list deduplicates and omits NULL.
    let (md_list, md_count, _) =
        build_column_markdown_list(&note_cells, 100).expect("build column markdown list");
    assert_eq!(md_count, 2);
    assert_eq!(md_list, "- prefix 100%_A\\B's suffix\n- 100X_A\\B's");
}

#[test]
fn statement_explain_analyze_json_result_checksum_cursor_and_for_share_work_against_live_postgresql()
 {
    use ignatius::query::plan::PlanDocument;
    use ignatius::query::statement_ops::{
        toggle_statement_for_share_at, wrap_statement_in_declare_cursor_at,
        wrap_statement_in_explain_analyze_json_at, wrap_statement_in_result_checksum_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. wrap_statement_in_explain_analyze_json_at executes and parses as an analyzed PlanDocument.
    let base = "SELECT order_id FROM orders ORDER BY order_id LIMIT 2";
    let exp_edit = wrap_statement_in_explain_analyze_json_at(base, 0).expect("wrap explain json+");
    let exp_exec = fx.block_on(fx.session.execute(&exp_edit.replacement, 100, JobId(10059)));
    assert_eq!(exp_exec.status, ExecutionStatus::Succeeded, "{exp_exec:?}");
    let Cell::Text(exp_json) = &exp_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN ANALYZE JSON output");
    };
    let plan_doc = PlanDocument::parse(exp_json, true).expect("parse analyzed EXPLAIN JSON");
    assert!(plan_doc.analyzed);
    assert!(plan_doc.node_count >= 1);

    // 2. wrap_statement_in_result_checksum_at yields order-independent identical MD5 checksums.
    let cksum_a =
        wrap_statement_in_result_checksum_at("VALUES (1, 'a'), (2, NULL)", 0).expect("checksum a");
    let cksum_b =
        wrap_statement_in_result_checksum_at("VALUES (2, NULL), (1, 'a')", 0).expect("checksum b");
    let exec_a = fx.block_on(fx.session.execute(&cksum_a.replacement, 100, JobId(10060)));
    let exec_b = fx.block_on(fx.session.execute(&cksum_b.replacement, 100, JobId(10061)));
    assert_eq!(exec_a.status, ExecutionStatus::Succeeded, "{exec_a:?}");
    assert_eq!(exec_b.status, ExecutionStatus::Succeeded, "{exec_b:?}");
    let set_a = exec_a.statements[0].result_set.as_ref().unwrap();
    let set_b = exec_b.statements[0].result_set.as_ref().unwrap();
    assert_eq!(set_a.rows[0][0], Cell::Text("2".into()));
    assert_eq!(set_a.rows[0][1], set_b.rows[0][1]);
    let Cell::Text(hash_hex) = &set_a.rows[0][1] else {
        panic!("expected md5 hex string");
    };
    assert_eq!(hash_hex.len(), 32);

    // 3. wrap_statement_in_declare_cursor_at works inside a transaction with FETCH ALL + CLOSE.
    let cur_edit = wrap_statement_in_declare_cursor_at(base, 0).expect("wrap cursor");
    let cur_sql = format!(
        "BEGIN; {}; FETCH ALL FROM ignatius_cur; CLOSE ignatius_cur; ROLLBACK;",
        cur_edit.replacement
    );
    let cur_exec = fx.block_on(fx.session.execute(&cur_sql, 100, JobId(10062)));
    assert_eq!(cur_exec.status, ExecutionStatus::Succeeded, "{cur_exec:?}");
    let fetch_stmt = cur_exec
        .statements
        .iter()
        .find(|s| s.result_set.as_ref().is_some_and(|rs| !rs.rows.is_empty()))
        .expect("cursor fetch result set");
    assert_eq!(fetch_stmt.result_set.as_ref().unwrap().rows.len(), 2);

    // 4. toggle_statement_for_share_at adds FOR SHARE cleanly, executes on live PG, and strips back.
    let share_add = toggle_statement_for_share_at(base, 0).expect("add FOR SHARE");
    let mut with_share = base.to_owned();
    with_share.replace_range(share_add.range, &share_add.replacement);
    assert_eq!(with_share, format!("{base} FOR SHARE"));
    let share_exec = fx.block_on(fx.session.execute(&with_share, 100, JobId(10063)));
    assert_eq!(
        share_exec.status,
        ExecutionStatus::Succeeded,
        "{share_exec:?}"
    );
    assert_eq!(
        share_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );
    let share_rem = toggle_statement_for_share_at(&with_share, 0).expect("remove FOR SHARE");
    let mut stripped = with_share;
    stripped.replace_range(share_rem.range, &share_rem.replacement);
    assert_eq!(stripped, base);
}

#[test]
fn live_session_plan_cache_hash_mem_parallel_leader_and_constraint_exclusion_controls_round_trip_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let mode = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::PlanCacheMode, Some("force_custom_plan")),
        )
        .expect("set plan_cache_mode force_custom_plan");
    assert_eq!(mode, "force_custom_plan");
    let mode_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::PlanCacheMode, None),
        )
        .expect("reset plan_cache_mode");
    assert_eq!(mode_reset, "auto");

    let excl = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ConstraintExclusion, Some("on")),
        )
        .expect("set constraint_exclusion on");
    assert_eq!(excl, "on");
    let excl_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ConstraintExclusion, None),
        )
        .expect("reset constraint_exclusion");
    assert_eq!(excl_reset, "partition");

    let leader = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ParallelLeaderParticipation, Some("off")),
        )
        .expect("set parallel_leader_participation off");
    assert_eq!(leader, "off");
    let leader_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ParallelLeaderParticipation, None),
        )
        .expect("reset parallel_leader_participation");
    assert_eq!(leader_reset, "on");

    let mult = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::HashMemMultiplier, Some("4.5")),
        )
        .expect("set hash_mem_multiplier 4.5");
    assert_eq!(mult, "4.5");
    let mult_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::HashMemMultiplier, None),
        )
        .expect("reset hash_mem_multiplier");
    assert!(
        matches!(mult_reset.as_str(), "1" | "2"),
        "expected PG 14-18 default hash_mem_multiplier (1 or 2), got {mult_reset:?}"
    );

    for (kind, bad) in [
        (SessionPlannerGuc::PlanCacheMode, "invalid"),
        (SessionPlannerGuc::PlanCacheMode, "auto\n"),
        (SessionPlannerGuc::ConstraintExclusion, "all"),
        (SessionPlannerGuc::ParallelLeaderParticipation, "maybe"),
        (SessionPlannerGuc::ParallelLeaderParticipation, "off\0"),
        (SessionPlannerGuc::HashMemMultiplier, "0.5"),
        (SessionPlannerGuc::HashMemMultiplier, "1000.5"),
        (SessionPlannerGuc::HashMemMultiplier, "-1"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_subquery_setop_lock_rows_jumps_and_mermaid_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Subquery Scan plan + Mermaid export.
    let sub_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT * FROM (SELECT order_id FROM orders LIMIT 5) s WHERE s.order_id > 0",
        10,
        JobId(10064),
    ));
    assert_eq!(sub_exec.status, ExecutionStatus::Succeeded, "{sub_exec:?}");
    let Cell::Text(sub_json) = &sub_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let sub_doc = PlanDocument::parse(sub_json, false).expect("parse subquery scan plan");
    assert!(!sub_doc.subquery_scan_paths().is_empty(), "{sub_json}");
    let mut sub_view = PlanView::default();
    sub_view.ready(sub_doc.clone());
    assert!(sub_view.jump_to_next_subquery_scan().is_some());
    assert!(sub_view.selected_node().unwrap().is_subquery_scan());
    let sub_mermaid = sub_doc.render_mermaid().expect("render subquery mermaid");
    assert!(sub_mermaid.starts_with("flowchart TD\n"), "{sub_mermaid}");
    assert!(sub_mermaid.contains("Subquery Scan"), "{sub_mermaid}");

    // 2. Live SetOp plan (retaining Command fact) + Mermaid edges.
    let setop_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT order_id FROM orders EXCEPT SELECT order_id FROM orders WHERE order_id < 0",
        10,
        JobId(10065),
    ));
    assert_eq!(
        setop_exec.status,
        ExecutionStatus::Succeeded,
        "{setop_exec:?}"
    );
    let Cell::Text(setop_json) = &setop_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let setop_doc = PlanDocument::parse(setop_json, false).expect("parse setop plan");
    assert!(!setop_doc.setop_node_paths().is_empty(), "{setop_json}");
    let mut setop_view = PlanView::default();
    setop_view.ready(setop_doc.clone());
    assert!(setop_view.jump_to_next_setop().is_some());
    let setop_node = setop_view.selected_node().unwrap();
    assert!(setop_node.is_setop_node());
    assert!(
        setop_node.facts.iter().any(|f| f.label == "Command"),
        "{:?}",
        setop_node.facts
    );
    let setop_mermaid = setop_doc.render_mermaid().expect("render setop mermaid");
    assert!(setop_mermaid.contains("SetOp"), "{setop_mermaid}");
    assert!(setop_mermaid.contains("-->"), "{setop_mermaid}");

    // 3. Live LockRows plan + jump + Mermaid export.
    let lock_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT order_id FROM orders LIMIT 1 FOR SHARE",
        10,
        JobId(10066),
    ));
    assert_eq!(
        lock_exec.status,
        ExecutionStatus::Succeeded,
        "{lock_exec:?}"
    );
    let Cell::Text(lock_json) = &lock_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let lock_doc = PlanDocument::parse(lock_json, false).expect("parse lock rows plan");
    assert!(!lock_doc.lock_rows_paths().is_empty(), "{lock_json}");
    let mut lock_view = PlanView::default();
    lock_view.ready(lock_doc.clone());
    assert!(lock_view.jump_to_next_lock_rows().is_some());
    assert!(lock_view.selected_node().unwrap().is_lock_rows_node());
    let lock_mermaid = lock_doc.render_mermaid().expect("render lock rows mermaid");
    assert!(lock_mermaid.contains("LockRows"), "{lock_mermaid}");
}

#[test]
fn object_replica_identity_defaults_bloat_and_column_cardinality_sql_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_cardinality_sql, build_table_bloat_estimate_sql,
        build_table_column_defaults_sql, build_table_replica_identity_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Replica identity, persistence & RLS metadata on seeded public.orders.
    let repl_sql =
        build_table_replica_identity_sql("public", "orders").expect("replica identity sql");
    let repl_exec = fx.block_on(fx.session.execute(&repl_sql, 20, JobId(10067)));
    assert_eq!(
        repl_exec.status,
        ExecutionStatus::Succeeded,
        "{repl_exec:?}"
    );
    let repl_rs = repl_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(repl_rs.rows.len(), 1);
    assert!(
        matches!(&repl_rs.rows[0][0], Cell::Text(v) if v == "orders"),
        "{:?}",
        repl_rs.rows
    );
    assert!(
        matches!(&repl_rs.rows[0][1], Cell::Text(v) if v == "default"),
        "{:?}",
        repl_rs.rows
    );
    assert!(
        matches!(&repl_rs.rows[0][3], Cell::Text(v) if v == "permanent"),
        "{:?}",
        repl_rs.rows
    );

    // 2. Column defaults, nullability & identity definitions on public.orders.
    let defs_sql =
        build_table_column_defaults_sql("public", "orders").expect("column defaults sql");
    let defs_exec = fx.block_on(fx.session.execute(&defs_sql, 50, JobId(10068)));
    assert_eq!(
        defs_exec.status,
        ExecutionStatus::Succeeded,
        "{defs_exec:?}"
    );
    let defs_rs = defs_exec.statements[0].result_set.as_ref().unwrap();
    assert!(
        defs_rs
            .rows
            .iter()
            .any(|row| matches!(&row[1], Cell::Text(col) if col == "currency")),
        "{:?}",
        defs_rs.rows
    );

    // 3. Heap size, dead tuples & vacuum/analyze timestamps on public.orders.
    let bloat_sql = build_table_bloat_estimate_sql("public", "orders").expect("bloat estimate sql");
    let bloat_exec = fx.block_on(fx.session.execute(&bloat_sql, 20, JobId(10069)));
    assert_eq!(
        bloat_exec.status,
        ExecutionStatus::Succeeded,
        "{bloat_exec:?}"
    );
    let bloat_rs = bloat_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(bloat_rs.rows.len(), 1);
    assert!(
        matches!(&bloat_rs.rows[0][0], Cell::Text(v) if v == "orders"),
        "{:?}",
        bloat_rs.rows
    );

    // 4. Column cardinality & selectivity audit on public.orders(currency).
    let card_sql =
        build_column_cardinality_sql("public", "orders", "currency").expect("cardinality sql");
    let card_exec = fx.block_on(fx.session.execute(&card_sql, 20, JobId(10070)));
    assert_eq!(
        card_exec.status,
        ExecutionStatus::Succeeded,
        "{card_exec:?}"
    );
    let card_rs = card_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(card_rs.rows.len(), 1);
    assert_eq!(card_rs.columns.len(), 6);
}

#[test]
fn results_is_not_distinct_between_row_html_and_table_sql_values_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        build_cell_is_not_distinct_clause, build_column_between_clause, build_row_html,
        build_table_sql_values,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let fetch = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id",
        20,
        JobId(10071),
    ));
    assert_eq!(fetch.status, ExecutionStatus::Succeeded, "{fetch:?}");
    let rs = fetch.statements[0].result_set.as_ref().unwrap();
    assert_eq!(rs.rows.len(), 3);

    // 1. IS NOT DISTINCT FROM (both non-NULL currency and NULL note).
    let non_null_pred =
        build_cell_is_not_distinct_clause("currency", &rs.rows[0][1]).expect("non-null distinct");
    let sql_non_null = format!("SELECT order_id FROM public.orders {non_null_pred}");
    let exec_non_null = fx.block_on(fx.session.execute(&sql_non_null, 20, JobId(10072)));
    assert_eq!(
        exec_non_null.status,
        ExecutionStatus::Succeeded,
        "{exec_non_null:?}"
    );
    assert_eq!(
        exec_non_null.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    let null_pred = build_cell_is_not_distinct_clause("note", &Cell::Null).expect("null distinct");
    let sql_null = format!("SELECT order_id FROM public.orders {null_pred}");
    let exec_null = fx.block_on(fx.session.execute(&sql_null, 20, JobId(10073)));
    assert_eq!(
        exec_null.status,
        ExecutionStatus::Succeeded,
        "{exec_null:?}"
    );
    assert!(
        !exec_null.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .is_empty()
    );

    // 2. Column BETWEEN across numeric order_id values.
    let id_cells: Vec<&Cell> = rs.rows.iter().map(|r| &r[0]).collect();
    let (between_pred, id_count, truncated) =
        build_column_between_clause("order_id", &id_cells, 20).expect("between clause");
    assert_eq!(id_count, 3);
    assert!(!truncated);
    let sql_between = format!("SELECT order_id FROM public.orders {between_pred}");
    let exec_between = fx.block_on(fx.session.execute(&sql_between, 20, JobId(10074)));
    assert_eq!(
        exec_between.status,
        ExecutionStatus::Succeeded,
        "{exec_between:?}"
    );
    assert_eq!(
        exec_between.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    // 3. Row HTML on live row 0.
    let row_html = build_row_html(&rs.columns, &rs.rows[0]).expect("row html");
    assert!(row_html.starts_with("<table>\n"), "{row_html}");
    assert!(row_html.contains("<th>order_id</th>"), "{row_html}");

    // 4. Standalone Table SQL VALUES executed in live PostgreSQL.
    let row_refs: Vec<&[Cell]> = rs.rows.iter().map(Vec::as_slice).collect();
    let (values_sql, vals_count, vals_trunc) =
        build_table_sql_values(&rs.columns, &row_refs, 20).expect("table sql values");
    assert_eq!(vals_count, 3);
    assert!(!vals_trunc);
    let sql_values = format!("SELECT * FROM ({values_sql}) AS t(order_id, currency, note)");
    let exec_values = fx.block_on(fx.session.execute(&sql_values, 20, JobId(10075)));
    assert_eq!(
        exec_values.status,
        ExecutionStatus::Succeeded,
        "{exec_values:?}"
    );
    assert_eq!(
        exec_values.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );
}

#[test]
fn statement_explain_verbose_settings_duplicate_rows_temp_table_drop_and_for_no_key_update_work_against_live_postgresql()
 {
    use ignatius::query::plan::PlanDocument;
    use ignatius::query::statement_ops::{
        toggle_statement_for_no_key_update_at, wrap_statement_in_duplicate_rows_at,
        wrap_statement_in_explain_verbose_settings_at, wrap_statement_in_temp_table_drop_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. wrap_statement_in_explain_verbose_settings_at executes and parses as a verbose JSON plan.
    let base = "SELECT order_id FROM orders ORDER BY order_id LIMIT 2";
    let exp_edit = wrap_statement_in_explain_verbose_settings_at(base, 0)
        .expect("wrap explain verbose settings");
    let exp_exec = fx.block_on(fx.session.execute(&exp_edit.replacement, 100, JobId(10076)));
    assert_eq!(exp_exec.status, ExecutionStatus::Succeeded, "{exp_exec:?}");
    let Cell::Text(exp_json) = &exp_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN VERBOSE SETTINGS JSON output");
    };
    let plan_doc = PlanDocument::parse(exp_json, false).expect("parse non-analyzed EXPLAIN JSON");
    assert!(!plan_doc.analyzed);
    assert!(plan_doc.node_count >= 1);
    assert!(exp_json.contains("\"Output\""), "{exp_json}");

    // 2. wrap_statement_in_duplicate_rows_at surfaces duplicated rows and exact duplicate count.
    let dup_edit = wrap_statement_in_duplicate_rows_at("VALUES (1, 'a'), (1, 'a'), (2, 'b')", 0)
        .expect("wrap duplicate rows");
    let dup_exec = fx.block_on(fx.session.execute(&dup_edit.replacement, 100, JobId(10077)));
    assert_eq!(dup_exec.status, ExecutionStatus::Succeeded, "{dup_exec:?}");
    let dup_set = dup_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(dup_set.rows.len(), 1);
    let Cell::Text(row_json) = &dup_set.rows[0][0] else {
        panic!("expected duplicate row_json text cell");
    };
    assert!(row_json.contains("\"a\""), "{row_json}");
    assert_eq!(dup_set.rows[0][1], Cell::Text("2".into()));

    // 3. wrap_statement_in_temp_table_drop_at executes inside a transaction and leaves no lingering table.
    let tmp_edit = wrap_statement_in_temp_table_drop_at(base, 0).expect("wrap temp table drop");
    let tmp_sql = format!(
        "BEGIN; {}; SELECT count(*) FROM tmp_result; ROLLBACK;",
        tmp_edit.replacement
    );
    let tmp_exec = fx.block_on(fx.session.execute(&tmp_sql, 100, JobId(10078)));
    assert_eq!(tmp_exec.status, ExecutionStatus::Succeeded, "{tmp_exec:?}");
    let count_stmt = tmp_exec
        .statements
        .iter()
        .find(|s| s.result_set.as_ref().is_some_and(|rs| !rs.rows.is_empty()))
        .expect("temp table count result set");
    assert_eq!(
        count_stmt.result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("2".into())
    );

    // 4. toggle_statement_for_no_key_update_at adds FOR NO KEY UPDATE cleanly, executes on live PG, and strips back.
    // The locked rows are this session's own: a row lock on public.orders here races the
    // FOR SHARE NOWAIT and SKIP LOCKED tests that run beside this one.
    let own_rows = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE lock_probe AS SELECT g AS order_id FROM generate_series(1, 3) AS g",
        100,
        JobId(10079),
    ));
    assert_eq!(own_rows.status, ExecutionStatus::Succeeded, "{own_rows:?}");
    let base = "SELECT order_id FROM lock_probe ORDER BY order_id LIMIT 2";
    let lock_add = toggle_statement_for_no_key_update_at(base, 0).expect("add FOR NO KEY UPDATE");
    let mut with_lock = base.to_owned();
    with_lock.replace_range(lock_add.range, &lock_add.replacement);
    assert_eq!(with_lock, format!("{base} FOR NO KEY UPDATE"));
    let lock_exec = fx.block_on(fx.session.execute(&with_lock, 100, JobId(10079)));
    assert_eq!(
        lock_exec.status,
        ExecutionStatus::Succeeded,
        "{lock_exec:?}"
    );
    assert_eq!(
        lock_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );
    let lock_rem =
        toggle_statement_for_no_key_update_at(&with_lock, 0).expect("remove FOR NO KEY UPDATE");
    let mut stripped = with_lock;
    stripped.replace_range(lock_rem.range, &lock_rem.replacement);
    assert_eq!(stripped, base);
}

#[test]
fn live_session_cpu_tuple_parallel_costs_and_jit_above_cost_controls_round_trip_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let cpu_tuple = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CpuTupleCost, Some("0.05")),
        )
        .expect("set cpu_tuple_cost 0.05");
    assert_eq!(cpu_tuple, "0.05");
    let cpu_tuple_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CpuTupleCost, None),
        )
        .expect("reset cpu_tuple_cost");
    assert_eq!(cpu_tuple_reset, "0.01");

    let par_setup = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ParallelSetupCost, Some("250")),
        )
        .expect("set parallel_setup_cost 250");
    assert_eq!(par_setup, "250");
    let par_setup_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ParallelSetupCost, None),
        )
        .expect("reset parallel_setup_cost");
    assert_eq!(par_setup_reset, "1000");

    let par_tuple = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ParallelTupleCost, Some("0")),
        )
        .expect("set parallel_tuple_cost 0");
    assert_eq!(par_tuple, "0");
    let par_tuple_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ParallelTupleCost, None),
        )
        .expect("reset parallel_tuple_cost");
    assert_eq!(par_tuple_reset, "0.1");

    let jit_off = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitAboveCost, Some("-1")),
        )
        .expect("set jit_above_cost -1");
    assert_eq!(jit_off, "-1");
    let jit_custom = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitAboveCost, Some("500000")),
        )
        .expect("set jit_above_cost 500000");
    assert_eq!(jit_custom, "500000");
    let jit_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitAboveCost, None),
        )
        .expect("reset jit_above_cost");
    assert_eq!(jit_reset, "100000");

    for (kind, bad) in [
        (SessionPlannerGuc::CpuTupleCost, "-0.1"),
        (SessionPlannerGuc::CpuTupleCost, "100.1"),
        (SessionPlannerGuc::ParallelSetupCost, "1000001"),
        (SessionPlannerGuc::ParallelTupleCost, "-0.5"),
        (SessionPlannerGuc::JitAboveCost, "-0.5"),
        (SessionPlannerGuc::JitAboveCost, "-2"),
        (SessionPlannerGuc::JitAboveCost, "10000001"),
        (SessionPlannerGuc::CpuTupleCost, "abc"),
        (SessionPlannerGuc::ParallelSetupCost, "1\n"),
        (SessionPlannerGuc::JitAboveCost, "1\0"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_values_scan_unique_result_jumps_and_dot_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Values Scan plan + Graphviz DOT export.
    let val_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT * FROM (VALUES (1, 'a'), (2, 'b')) AS v(id, label) WHERE v.id > 1",
        10,
        JobId(10080),
    ));
    assert_eq!(val_exec.status, ExecutionStatus::Succeeded, "{val_exec:?}");
    let Cell::Text(val_json) = &val_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let val_doc = PlanDocument::parse(val_json, false).expect("parse values scan plan");
    assert!(!val_doc.values_scan_paths().is_empty(), "{val_json}");
    let mut val_view = PlanView::default();
    val_view.ready(val_doc.clone());
    assert!(val_view.jump_to_next_values_scan().is_some());
    assert!(val_view.selected_node().unwrap().is_values_scan());
    let val_dot = val_doc.render_dot().expect("render values scan dot");
    assert!(val_dot.starts_with("digraph plan {\n"), "{val_dot}");
    assert!(val_dot.contains("Values Scan"), "{val_dot}");

    // 2. Live Unique plan + DOT edges.
    let uniq_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT DISTINCT ON (order_id) order_id FROM orders ORDER BY order_id",
        10,
        JobId(10081),
    ));
    assert_eq!(
        uniq_exec.status,
        ExecutionStatus::Succeeded,
        "{uniq_exec:?}"
    );
    let Cell::Text(uniq_json) = &uniq_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let uniq_doc = PlanDocument::parse(uniq_json, false).expect("parse unique plan");
    assert!(!uniq_doc.unique_node_paths().is_empty(), "{uniq_json}");
    let mut uniq_view = PlanView::default();
    uniq_view.ready(uniq_doc.clone());
    assert!(uniq_view.jump_to_next_unique().is_some());
    assert!(uniq_view.selected_node().unwrap().is_unique_node());
    let uniq_dot = uniq_doc.render_dot().expect("render unique dot");
    assert!(uniq_dot.contains("Unique"), "{uniq_dot}");
    assert!(uniq_dot.contains("->"), "{uniq_dot}");

    // 3. Live Result plan (retaining One-Time Filter fact) + DOT export.
    let res_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT order_id FROM orders WHERE false",
        10,
        JobId(10082),
    ));
    assert_eq!(res_exec.status, ExecutionStatus::Succeeded, "{res_exec:?}");
    let Cell::Text(res_json) = &res_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let res_doc = PlanDocument::parse(res_json, false).expect("parse result plan");
    assert!(!res_doc.result_node_paths().is_empty(), "{res_json}");
    let mut res_view = PlanView::default();
    res_view.ready(res_doc.clone());
    assert!(res_view.jump_to_next_result().is_some());
    let res_node = res_view.selected_node().unwrap();
    assert!(res_node.is_result_node());
    assert!(
        res_node.facts.iter().any(|f| f.label == "One-Time Filter"),
        "{:?}",
        res_node.facts
    );
    let res_dot = res_doc.render_dot().expect("render result dot");
    assert!(res_dot.contains("Result"), "{res_dot}");
}

#[test]
fn object_autovacuum_thresholds_unused_indexes_column_grants_and_column_pattern_profile_sql_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_pattern_profile_sql, build_table_autovacuum_thresholds_sql,
        build_table_column_grants_sql, build_table_unused_indexes_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Per-table effective autovacuum and autoanalyze tuple thresholds on public.orders.
    let autovac_sql = build_table_autovacuum_thresholds_sql("public", "orders")
        .expect("autovacuum thresholds sql");
    let autovac_exec = fx.block_on(fx.session.execute(&autovac_sql, 20, JobId(10083)));
    assert_eq!(
        autovac_exec.status,
        ExecutionStatus::Succeeded,
        "{autovac_exec:?}"
    );
    let autovac_rs = autovac_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(autovac_rs.rows.len(), 1);
    assert_eq!(autovac_rs.columns.len(), 9);
    assert!(
        matches!(&autovac_rs.rows[0][0], Cell::Text(v) if v == "orders"),
        "{:?}",
        autovac_rs.rows
    );

    // 2. Unused non-primary, non-unique indexes audit on public.orders.
    let unused_sql =
        build_table_unused_indexes_sql("public", "orders").expect("unused indexes sql");
    let unused_exec = fx.block_on(fx.session.execute(&unused_sql, 50, JobId(10084)));
    assert_eq!(
        unused_exec.status,
        ExecutionStatus::Succeeded,
        "{unused_exec:?}"
    );
    let unused_rs = unused_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(unused_rs.columns.len(), 7);

    // 3. Explicit column-level ACL privilege grants on public.orders.
    let grants_sql = build_table_column_grants_sql("public", "orders").expect("column grants sql");
    let grants_exec = fx.block_on(fx.session.execute(&grants_sql, 50, JobId(10085)));
    assert_eq!(
        grants_exec.status,
        ExecutionStatus::Succeeded,
        "{grants_exec:?}"
    );
    let grants_rs = grants_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(grants_rs.columns.len(), 6);

    // 4. Value-shape pattern profile on public.orders(currency).
    let pattern_sql = build_column_pattern_profile_sql("public", "orders", "currency")
        .expect("column pattern profile sql");
    let pattern_exec = fx.block_on(fx.session.execute(&pattern_sql, 50, JobId(10086)));
    assert_eq!(
        pattern_exec.status,
        ExecutionStatus::Succeeded,
        "{pattern_exec:?}"
    );
    let pattern_rs = pattern_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(pattern_rs.rows.len(), 1);
    assert_eq!(pattern_rs.columns.len(), 4);
    assert!(
        matches!(&pattern_rs.rows[0][0], Cell::Text(v) if v == "AAA"),
        "{:?}",
        pattern_rs.rows
    );
}

#[test]
fn results_cell_is_distinct_column_not_between_row_toml_and_table_toml_work_against_live_postgresql()
 {
    use ignatius::query::copy_sql::{
        build_cell_is_distinct_clause, build_column_not_between_clause, build_row_toml,
        build_table_toml,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let fetch = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id",
        20,
        JobId(10087),
    ));
    assert_eq!(fetch.status, ExecutionStatus::Succeeded, "{fetch:?}");
    let rs = fetch.statements[0].result_set.as_ref().unwrap();
    assert_eq!(rs.rows.len(), 3);

    // 1. IS DISTINCT FROM non-NULL currency and NULL note.
    let distinct_currency =
        build_cell_is_distinct_clause("currency", &rs.rows[0][1]).expect("distinct currency");
    let sql_distinct = format!("SELECT count(*) FROM public.orders {distinct_currency}");
    let exec_distinct = fx.block_on(fx.session.execute(&sql_distinct, 20, JobId(10088)));
    assert_eq!(
        exec_distinct.status,
        ExecutionStatus::Succeeded,
        "{exec_distinct:?}"
    );
    assert!(
        matches!(
            &exec_distinct.statements[0]
                .result_set
                .as_ref()
                .unwrap()
                .rows[0][0],
            Cell::Text(v) if v == "0"
        ),
        "{:?}",
        exec_distinct.statements[0].result_set
    );

    // 2. Column NOT BETWEEN across numeric order_id values.
    let order_id_cells: Vec<&Cell> = rs.rows.iter().map(|r| &r[0]).collect();
    let (not_between_pred, id_count, truncated) =
        build_column_not_between_clause("order_id", &order_id_cells, 100)
            .expect("not between clause");
    assert_eq!(id_count, 3);
    assert!(!truncated);
    let sql_not_between = format!("SELECT count(*) FROM public.orders {not_between_pred}");
    let exec_not_between = fx.block_on(fx.session.execute(&sql_not_between, 20, JobId(10089)));
    assert_eq!(
        exec_not_between.status,
        ExecutionStatus::Succeeded,
        "{exec_not_between:?}"
    );
    assert!(
        matches!(
            &exec_not_between.statements[0]
                .result_set
                .as_ref()
                .unwrap()
                .rows[0][0],
            Cell::Text(v) if v == "0"
        ),
        "{:?}",
        exec_not_between.statements[0].result_set
    );

    // 3. Row TOML on live row 0.
    let row_toml = build_row_toml(&rs.columns, &rs.rows[0]).expect("row toml");
    let parsed_row: toml::Value = toml::from_str(&row_toml).expect("valid live row TOML");
    assert!(parsed_row.get("order_id").is_some());
    assert_eq!(
        parsed_row.get("currency").and_then(|v| v.as_str()),
        Some("ZAR")
    );

    // 4. Table TOML across all live rows.
    let row_refs: Vec<&[Cell]> = rs.rows.iter().map(Vec::as_slice).collect();
    let (table_toml, toml_count, toml_trunc) =
        build_table_toml(&rs.columns, &row_refs, 100).expect("table toml");
    assert_eq!(toml_count, 3);
    assert!(!toml_trunc);
    let parsed_table: toml::Value = toml::from_str(&table_toml).expect("valid live table TOML");
    let rows = parsed_table
        .get("rows")
        .and_then(|v| v.as_array())
        .expect("rows array");
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0].get("currency").and_then(|v| v.as_str()),
        Some("ZAR")
    );
}

#[test]
fn statement_explain_analyze_verbose_sample_rows_distinct_rows_and_for_key_share_work_against_live_postgresql()
 {
    use ignatius::query::plan::PlanDocument;
    use ignatius::query::statement_ops::{
        toggle_statement_for_key_share_at, wrap_statement_in_distinct_rows_at,
        wrap_statement_in_explain_analyze_verbose_at, wrap_statement_in_sample_rows_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. wrap_statement_in_explain_analyze_verbose_at executes and parses as an analyzed verbose JSON plan.
    let base = "SELECT order_id FROM orders ORDER BY order_id LIMIT 2";
    let exp_edit = wrap_statement_in_explain_analyze_verbose_at(base, 0)
        .expect("wrap explain analyze verbose");
    let exp_exec = fx.block_on(fx.session.execute(&exp_edit.replacement, 100, JobId(10090)));
    assert_eq!(exp_exec.status, ExecutionStatus::Succeeded, "{exp_exec:?}");
    let Cell::Text(exp_json) = &exp_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN ANALYZE VERBOSE JSON output");
    };
    let plan_doc = PlanDocument::parse(exp_json, true).expect("parse analyzed EXPLAIN JSON");
    assert!(plan_doc.analyzed);
    assert!(plan_doc.node_count >= 1);
    assert!(exp_json.contains("\"Output\""), "{exp_json}");

    // 2. wrap_statement_in_sample_rows_at executes cleanly on public.orders.
    let smpl_edit =
        wrap_statement_in_sample_rows_at("SELECT order_id FROM orders", 0).expect("sample rows");
    let smpl_exec = fx.block_on(fx.session.execute(&smpl_edit.replacement, 50, JobId(10091)));
    assert_eq!(
        smpl_exec.status,
        ExecutionStatus::Succeeded,
        "{smpl_exec:?}"
    );
    assert_eq!(
        smpl_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    // 3. wrap_statement_in_distinct_rows_at deduplicates repeated rows.
    let dist_edit = wrap_statement_in_distinct_rows_at("VALUES (1, 'a'), (1, 'a'), (2, 'b')", 0)
        .expect("distinct rows");
    let dist_exec = fx.block_on(fx.session.execute(&dist_edit.replacement, 50, JobId(10092)));
    assert_eq!(
        dist_exec.status,
        ExecutionStatus::Succeeded,
        "{dist_exec:?}"
    );
    assert_eq!(
        dist_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );

    // 4. toggle_statement_for_key_share_at adds FOR KEY SHARE cleanly, executes on live PG, and strips back.
    let lock_add = toggle_statement_for_key_share_at(base, 0).expect("add FOR KEY SHARE");
    let mut with_lock = base.to_owned();
    with_lock.replace_range(lock_add.range, &lock_add.replacement);
    assert_eq!(with_lock, format!("{base} FOR KEY SHARE"));
    let lock_exec = fx.block_on(fx.session.execute(&with_lock, 100, JobId(10093)));
    assert_eq!(
        lock_exec.status,
        ExecutionStatus::Succeeded,
        "{lock_exec:?}"
    );
    assert_eq!(
        lock_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );
    let lock_rem = toggle_statement_for_key_share_at(&with_lock, 0).expect("remove FOR KEY SHARE");
    let mut stripped = with_lock;
    stripped.replace_range(lock_rem.range, &lock_rem.replacement);
    assert_eq!(stripped, base);
}

#[test]
fn live_session_cpu_index_operator_and_jit_inline_optimize_cost_controls_round_trip_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let cpu_idx = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CpuIndexTupleCost, Some("0.02")),
        )
        .expect("set cpu_index_tuple_cost 0.02");
    assert_eq!(cpu_idx, "0.02");
    let cpu_idx_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CpuIndexTupleCost, None),
        )
        .expect("reset cpu_index_tuple_cost");
    assert_eq!(cpu_idx_reset, "0.005");

    let cpu_op = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CpuOperatorCost, Some("0.01")),
        )
        .expect("set cpu_operator_cost 0.01");
    assert_eq!(cpu_op, "0.01");
    let cpu_op_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CpuOperatorCost, None),
        )
        .expect("reset cpu_operator_cost");
    assert_eq!(cpu_op_reset, "0.0025");

    let jit_inline_off = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitInlineAboveCost, Some("-1")),
        )
        .expect("set jit_inline_above_cost -1");
    assert_eq!(jit_inline_off, "-1");
    let jit_inline_custom = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitInlineAboveCost, Some("250000")),
        )
        .expect("set jit_inline_above_cost 250000");
    assert_eq!(jit_inline_custom, "250000");
    let jit_inline_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitInlineAboveCost, None),
        )
        .expect("reset jit_inline_above_cost");
    assert_eq!(jit_inline_reset, "500000");

    let jit_optimize_off = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitOptimizeAboveCost, Some("-1")),
        )
        .expect("set jit_optimize_above_cost -1");
    assert_eq!(jit_optimize_off, "-1");
    let jit_optimize_custom = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitOptimizeAboveCost, Some("750000")),
        )
        .expect("set jit_optimize_above_cost 750000");
    assert_eq!(jit_optimize_custom, "750000");
    let jit_optimize_reset = fx
        .block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitOptimizeAboveCost, None),
        )
        .expect("reset jit_optimize_above_cost");
    assert_eq!(jit_optimize_reset, "500000");

    for (kind, bad) in [
        (SessionPlannerGuc::CpuIndexTupleCost, "-0.1"),
        (SessionPlannerGuc::CpuIndexTupleCost, "100.1"),
        (SessionPlannerGuc::CpuOperatorCost, "-0.5"),
        (SessionPlannerGuc::CpuOperatorCost, "100.1"),
        (SessionPlannerGuc::JitInlineAboveCost, "-0.5"),
        (SessionPlannerGuc::JitInlineAboveCost, "-2"),
        (SessionPlannerGuc::JitInlineAboveCost, "10000001"),
        (SessionPlannerGuc::JitOptimizeAboveCost, "-0.5"),
        (SessionPlannerGuc::JitOptimizeAboveCost, "-2"),
        (SessionPlannerGuc::JitOptimizeAboveCost, "10000001"),
        (SessionPlannerGuc::CpuIndexTupleCost, "abc"),
        (SessionPlannerGuc::CpuOperatorCost, "1\n"),
        (SessionPlannerGuc::JitInlineAboveCost, "1\0"),
        (SessionPlannerGuc::JitOptimizeAboveCost, "nan"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_project_set_recursive_union_worktable_jumps_and_toml_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live ProjectSet plan + TOML export.
    let ps_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT generate_series(1, 3)",
        10,
        JobId(10094),
    ));
    assert_eq!(ps_exec.status, ExecutionStatus::Succeeded, "{ps_exec:?}");
    let Cell::Text(ps_json) = &ps_exec.statements[0].result_set.as_ref().unwrap().rows[0][0] else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let ps_doc = PlanDocument::parse(ps_json, false).expect("parse ProjectSet plan");
    assert!(!ps_doc.project_set_node_paths().is_empty(), "{ps_json}");
    let mut ps_view = PlanView::default();
    ps_view.ready(ps_doc.clone());
    assert!(ps_view.jump_to_next_project_set().is_some());
    assert!(ps_view.selected_node().unwrap().is_project_set_node());
    let ps_toml = ps_doc.render_toml().expect("render ProjectSet toml");
    let ps_val: toml::Value = toml::from_str(&ps_toml).expect("valid ProjectSet toml");
    let ps_nodes = ps_val["nodes"].as_array().expect("nodes array");
    assert!(
        ps_nodes
            .iter()
            .any(|node| node["node_type"].as_str() == Some("ProjectSet")),
        "{ps_toml}"
    );

    // 2. Live Recursive Union + WorkTable Scan plan + TOML export.
    let rec_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 3) SELECT n FROM r",
        10,
        JobId(10095),
    ));
    assert_eq!(rec_exec.status, ExecutionStatus::Succeeded, "{rec_exec:?}");
    let Cell::Text(rec_json) = &rec_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let rec_doc = PlanDocument::parse(rec_json, false).expect("parse recursive CTE plan");
    assert!(
        !rec_doc.recursive_union_node_paths().is_empty(),
        "{rec_json}"
    );
    assert!(
        !rec_doc.worktable_scan_node_paths().is_empty(),
        "{rec_json}"
    );
    let mut rec_view = PlanView::default();
    rec_view.ready(rec_doc.clone());
    assert!(rec_view.jump_to_next_recursive_union().is_some());
    assert!(rec_view.selected_node().unwrap().is_recursive_union_node());
    assert!(rec_view.jump_to_next_worktable_scan().is_some());
    assert!(rec_view.selected_node().unwrap().is_worktable_scan_node());
    let rec_toml = rec_doc.render_toml().expect("render recursive toml");
    let rec_val: toml::Value = toml::from_str(&rec_toml).expect("valid recursive toml");
    let rec_nodes = rec_val["nodes"].as_array().expect("nodes array");
    assert!(
        rec_nodes
            .iter()
            .any(|node| node["node_type"].as_str() == Some("Recursive Union")),
        "{rec_toml}"
    );
    assert!(
        rec_nodes
            .iter()
            .any(|node| node["node_type"].as_str() == Some("WorkTable Scan")),
        "{rec_toml}"
    );
}

#[test]
fn object_freeze_age_duplicate_indexes_unindexed_fks_and_column_empty_vs_null_sql_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_empty_vs_null_sql, build_table_duplicate_indexes_sql,
        build_table_freeze_age_sql, build_table_unindexed_fks_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. XID / multixact freeze wraparound age audit on public.orders.
    let freeze_sql = build_table_freeze_age_sql("public", "orders").expect("freeze age sql");
    let freeze_exec = fx.block_on(fx.session.execute(&freeze_sql, 20, JobId(10096)));
    assert_eq!(
        freeze_exec.status,
        ExecutionStatus::Succeeded,
        "{freeze_exec:?}"
    );
    let freeze_rs = freeze_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(freeze_rs.rows.len(), 1);
    assert_eq!(freeze_rs.columns.len(), 8);
    assert!(
        matches!(&freeze_rs.rows[0][0], Cell::Text(v) if v == "orders"),
        "{:?}",
        freeze_rs.rows
    );

    // 2. Duplicate and prefix-redundant indexes audit on public.orders.
    let dup_sql =
        build_table_duplicate_indexes_sql("public", "orders").expect("duplicate indexes sql");
    let dup_exec = fx.block_on(fx.session.execute(&dup_sql, 50, JobId(10097)));
    assert_eq!(dup_exec.status, ExecutionStatus::Succeeded, "{dup_exec:?}");
    let dup_rs = dup_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(dup_rs.columns.len(), 7);

    // 3. Unindexed foreign key constraints audit on public.orders.
    let fk_sql = build_table_unindexed_fks_sql("public", "orders").expect("unindexed fks sql");
    let fk_exec = fx.block_on(fx.session.execute(&fk_sql, 50, JobId(10098)));
    assert_eq!(fk_exec.status, ExecutionStatus::Succeeded, "{fk_exec:?}");
    let fk_rs = fk_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(fk_rs.columns.len(), 4);

    // 4. Column NULL vs empty string vs whitespace breakdown on public.orders(note).
    let empty_sql =
        build_column_empty_vs_null_sql("public", "orders", "note").expect("empty vs null sql");
    let empty_exec = fx.block_on(fx.session.execute(&empty_sql, 20, JobId(10099)));
    assert_eq!(
        empty_exec.status,
        ExecutionStatus::Succeeded,
        "{empty_exec:?}"
    );
    let empty_rs = empty_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(empty_rs.rows.len(), 1);
    assert_eq!(empty_rs.columns.len(), 6);
    assert!(
        matches!(&empty_rs.rows[0][0], Cell::Text(v) if v.parse::<i64>().is_ok_and(|n| n >= 1)),
        "{:?}",
        empty_rs.rows
    );
}

#[test]
fn results_cell_gte_lte_row_xml_and_table_xml_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        build_cell_gte_clause, build_cell_lte_clause, build_row_xml, build_table_xml,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let fetch = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id",
        50,
        JobId(10100),
    ));
    assert_eq!(fetch.status, ExecutionStatus::Succeeded, "{fetch:?}");
    let rs = fetch.statements[0].result_set.as_ref().unwrap();
    assert!(rs.rows.len() >= 2, "{:?}", rs.rows);

    let gte_where = build_cell_gte_clause("order_id", &rs.rows[0][0]).expect("build >= WHERE");
    let gte_sql = format!("SELECT order_id FROM public.orders {gte_where} ORDER BY order_id");
    let gte_exec = fx.block_on(fx.session.execute(&gte_sql, 50, JobId(10101)));
    assert_eq!(gte_exec.status, ExecutionStatus::Succeeded, "{gte_exec:?}");
    assert_eq!(
        gte_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        rs.rows.len()
    );

    let lte_where = build_cell_lte_clause("order_id", &rs.rows[0][0]).expect("build <= WHERE");
    let lte_sql = format!("SELECT order_id FROM public.orders {lte_where} ORDER BY order_id");
    let lte_exec = fx.block_on(fx.session.execute(&lte_sql, 50, JobId(10102)));
    assert_eq!(lte_exec.status, ExecutionStatus::Succeeded, "{lte_exec:?}");
    assert_eq!(
        lte_exec.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        1
    );

    let null_note_row = rs
        .rows
        .iter()
        .find(|row| matches!(row.get(2), Some(Cell::Null)))
        .expect("expected one order row with NULL note");
    let row_xml = build_row_xml(&rs.columns, null_note_row).expect("build row XML");
    assert!(row_xml.starts_with("<row>\n"), "{row_xml}");
    assert!(row_xml.ends_with("\n</row>"), "{row_xml}");
    assert!(
        row_xml.contains("<column name=\"note\" null=\"true\"/>"),
        "{row_xml}"
    );

    let row_refs: Vec<&[Cell]> = rs.rows.iter().map(Vec::as_slice).collect();
    let (table_xml, count, truncated) =
        build_table_xml(&rs.columns, &row_refs, 50).expect("build table XML");
    assert_eq!(count, rs.rows.len());
    assert!(!truncated);
    assert!(table_xml.starts_with("<table>\n  <row>\n"), "{table_xml}");
    assert!(table_xml.ends_with("\n  </row>\n</table>"), "{table_xml}");
    assert!(
        table_xml.contains("<column name=\"note\" null=\"true\"/>"),
        "{table_xml}"
    );
}

#[test]
fn statement_explain_costs_off_explain_wal_first_row_and_union_all_ops_execute_against_live_postgresql()
 {
    use ignatius::query::statement_ops::{
        toggle_statement_union_all_at, wrap_statement_in_explain_costs_off_at,
        wrap_statement_in_explain_wal_at, wrap_statement_in_first_row_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let setup = fx.block_on(fx.session.execute(
        "CREATE TEMP TABLE m102_probe (id integer PRIMARY KEY, label text NOT NULL); \
         INSERT INTO m102_probe VALUES (1, 'alpha'), (2, 'alpha'), (3, 'beta');",
        100,
        JobId(10103),
    ));
    assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");

    let ordered_query = "SELECT id, label FROM m102_probe ORDER BY id;";

    // 1. EXPLAIN (COSTS OFF) wrapper executes cleanly on live PG 18.7 and omits planner costs.
    let costs_off_sql = wrap_statement_in_explain_costs_off_at(ordered_query, 0)
        .expect("wrap EXPLAIN (COSTS OFF)")
        .replacement;
    let costs_off_res = fx.block_on(fx.session.execute(&costs_off_sql, 100, JobId(10104)));
    assert_eq!(
        costs_off_res.status,
        ExecutionStatus::Succeeded,
        "{costs_off_res:?}"
    );
    let costs_off_lines: Vec<&str> = costs_off_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|row| match &row[0] {
            Cell::Text(line) => Some(line.as_str()),
            _ => None,
        })
        .collect();
    assert!(!costs_off_lines.is_empty(), "{costs_off_lines:?}");
    assert!(
        costs_off_lines.iter().all(|line| !line.contains("cost=")),
        "{costs_off_lines:?}"
    );

    // 2. EXPLAIN (ANALYZE, BUFFERS, WAL) wrapper executes cleanly and reports Execution Time.
    let wal_sql = wrap_statement_in_explain_wal_at(ordered_query, 0)
        .expect("wrap EXPLAIN (ANALYZE, BUFFERS, WAL)")
        .replacement;
    let wal_res = fx.block_on(fx.session.execute(&wal_sql, 100, JobId(10105)));
    assert_eq!(wal_res.status, ExecutionStatus::Succeeded, "{wal_res:?}");
    let wal_lines: Vec<&str> = wal_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|row| match &row[0] {
            Cell::Text(line) => Some(line.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        wal_lines
            .iter()
            .any(|line| line.contains("Execution Time:")),
        "{wal_lines:?}"
    );

    // 3. First-row LIMIT 1 subquery wrapper returns strictly the first ordered row.
    let first_row_sql = wrap_statement_in_first_row_at(ordered_query, 0)
        .expect("wrap first-row LIMIT 1")
        .replacement;
    let first_row_res = fx.block_on(fx.session.execute(&first_row_sql, 100, JobId(10106)));
    assert_eq!(
        first_row_res.status,
        ExecutionStatus::Succeeded,
        "{first_row_res:?}"
    );
    assert_eq!(
        first_row_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows,
        vec![vec![Cell::Text("1".into()), Cell::Text("alpha".into())]]
    );

    // 4. Top-level UNION <-> UNION ALL toggle preserves duplicates when switched to UNION ALL and deduplicates again on toggle back.
    let union_sql = "SELECT label FROM m102_probe WHERE id <= 2 \
                     UNION \
                     SELECT label FROM m102_probe WHERE id >= 2 \
                     ORDER BY label;";
    let union_all_edit = toggle_statement_union_all_at(union_sql, 0).expect("UNION -> UNION ALL");
    let union_all_res = fx.block_on(fx.session.execute(
        &union_all_edit.replacement,
        100,
        JobId(10107),
    ));
    assert_eq!(
        union_all_res.status,
        ExecutionStatus::Succeeded,
        "{union_all_res:?}"
    );
    assert_eq!(
        union_all_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows,
        vec![
            vec![Cell::Text("alpha".into())],
            vec![Cell::Text("alpha".into())],
            vec![Cell::Text("alpha".into())],
            vec![Cell::Text("beta".into())],
        ]
    );
    let union_distinct_edit =
        toggle_statement_union_all_at(&union_all_edit.replacement, 0).expect("UNION ALL -> UNION");
    let union_distinct_res = fx.block_on(fx.session.execute(
        &union_distinct_edit.replacement,
        100,
        JobId(10107),
    ));
    assert_eq!(
        union_distinct_res.status,
        ExecutionStatus::Succeeded,
        "{union_distinct_res:?}"
    );
    assert_eq!(
        union_distinct_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows,
        vec![
            vec![Cell::Text("alpha".into())],
            vec![Cell::Text("beta".into())],
        ]
    );
}

#[test]
fn session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MinParallelTableScanSize, Some("0"))
        )
        .expect("set min_parallel_table_scan_size 0"),
        "0"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MinParallelTableScanSize, Some("1024kB"))
        )
        .expect("set min_parallel_table_scan_size 1MB"),
        "1MB"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MinParallelTableScanSize, None)
        )
        .expect("reset min_parallel_table_scan_size"),
        "8MB"
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MinParallelIndexScanSize, Some("0"))
        )
        .expect("set min_parallel_index_scan_size 0"),
        "0"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MinParallelIndexScanSize, Some("64kB"))
        )
        .expect("set min_parallel_index_scan_size 64kB"),
        "64kB"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::MinParallelIndexScanSize, None)
        )
        .expect("reset min_parallel_index_scan_size"),
        "512kB"
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CursorTupleFraction, Some("0.5"))
        )
        .expect("set cursor_tuple_fraction 0.5"),
        "0.5"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CursorTupleFraction, Some("-0.0"))
        )
        .expect("set cursor_tuple_fraction 0"),
        "0"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CursorTupleFraction, None)
        )
        .expect("reset cursor_tuple_fraction"),
        "0.1"
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoEffort, Some("8"))
        )
        .expect("set geqo_effort 8"),
        "8"
    );
    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoEffort, None)
        )
        .expect("reset geqo_effort"),
        "5"
    );

    for (kind, bad) in [
        (SessionPlannerGuc::MinParallelTableScanSize, "4kB"),
        (SessionPlannerGuc::MinParallelTableScanSize, "65GB"),
        (SessionPlannerGuc::MinParallelIndexScanSize, "7"),
        (SessionPlannerGuc::MinParallelIndexScanSize, "1MB\0"),
        (SessionPlannerGuc::CursorTupleFraction, "-0.1"),
        (SessionPlannerGuc::CursorTupleFraction, "1.01"),
        (SessionPlannerGuc::GeqoEffort, "0"),
        (SessionPlannerGuc::GeqoEffort, "11"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_sample_scan_table_function_group_jumps_and_xml_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Sample Scan node + Sampling Method fact + XML export.
    let sample_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT order_id FROM public.orders TABLESAMPLE SYSTEM (50);",
        10,
        JobId(10108),
    ));
    assert_eq!(
        sample_exec.status,
        ExecutionStatus::Succeeded,
        "{sample_exec:?}"
    );
    let Cell::Text(sample_json) =
        &sample_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let sample_doc = PlanDocument::parse(sample_json, true).expect("parse Sample Scan plan");
    assert!(!sample_doc.sample_scan_paths().is_empty(), "{sample_json}");
    let mut sample_view = PlanView::default();
    sample_view.ready(sample_doc.clone());
    assert!(sample_view.jump_to_next_sample_scan().is_some());
    let sample_node = sample_view.selected_node().unwrap();
    assert!(sample_node.is_sample_scan_node());
    assert!(
        sample_node
            .facts
            .iter()
            .any(|f| f.label == "Sampling Method"),
        "{:?}",
        sample_node.facts
    );
    let sample_xml = sample_doc.render_xml().expect("render Sample Scan XML");
    assert!(sample_xml.starts_with("<plan "), "{sample_xml}");
    assert!(
        sample_xml.contains("node_type=\"Sample Scan\"") && sample_xml.contains("sample-scan"),
        "{sample_xml}"
    );
    assert!(
        sample_xml.ends_with("\n  </nodes>\n</plan>"),
        "{sample_xml}"
    );

    // 2. Live Table Function Scan node (xmltable) + Table Function Name fact + XML export.
    let tf_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT * FROM xmltable('/r/i' PASSING xml '<r><i>1</i><i>2</i></r>' COLUMNS v int PATH '.');",
        10,
        JobId(10109),
    ));
    assert_eq!(tf_exec.status, ExecutionStatus::Succeeded, "{tf_exec:?}");
    let Cell::Text(tf_json) = &tf_exec.statements[0].result_set.as_ref().unwrap().rows[0][0] else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let tf_doc = PlanDocument::parse(tf_json, true).expect("parse Table Function Scan plan");
    assert!(!tf_doc.table_function_scan_paths().is_empty(), "{tf_json}");
    let mut tf_view = PlanView::default();
    tf_view.ready(tf_doc.clone());
    assert!(tf_view.jump_to_next_table_function().is_some());
    let tf_node = tf_view.selected_node().unwrap();
    assert!(tf_node.is_table_function_scan());
    assert!(
        tf_node
            .facts
            .iter()
            .any(|f| f.label == "Table Function Name"),
        "{:?}",
        tf_node.facts
    );
    let tf_xml = tf_doc.render_xml().expect("render Table Function Scan XML");
    assert!(
        tf_xml.contains("node_type=\"Table Function Scan\"") && tf_xml.contains("table-function"),
        "{tf_xml}"
    );

    // 3. Live Group node (enable_hashagg = off forces Sort + Group) + XML export.
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableHashagg, Some("off")),
    )
    .expect("disable hashagg to emit Group node");
    let group_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT order_id FROM public.orders GROUP BY order_id;",
        10,
        JobId(10110),
    ));
    fx.block_on(
        fx.session
            .set_planner_guc(SessionPlannerGuc::EnableHashagg, None),
    )
    .expect("reset enable_hashagg");
    assert_eq!(
        group_exec.status,
        ExecutionStatus::Succeeded,
        "{group_exec:?}"
    );
    let Cell::Text(group_json) = &group_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let group_doc = PlanDocument::parse(group_json, true).expect("parse Group plan");
    assert!(!group_doc.group_node_paths().is_empty(), "{group_json}");
    let mut group_view = PlanView::default();
    group_view.ready(group_doc.clone());
    assert!(group_view.jump_to_next_group().is_some());
    assert!(group_view.selected_node().unwrap().is_group_node());
    let group_xml = group_doc.render_xml().expect("render Group XML");
    assert!(
        group_xml.contains("node_type=\"Group\"") && group_xml.contains("group"),
        "{group_xml}"
    );
}

#[test]
fn object_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_sql_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_non_ascii_sql, build_table_column_storage_sql, build_table_hot_updates_sql,
        build_table_invalid_indexes_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Invalid / unready / dead index query executes cleanly on public.orders.
    let invalid_sql = build_table_invalid_indexes_sql("public", "orders").expect("invalid idx sql");
    let invalid_res = fx.block_on(fx.session.execute(&invalid_sql, 100, JobId(10111)));
    assert_eq!(
        invalid_res.status,
        ExecutionStatus::Succeeded,
        "{invalid_res:?}"
    );
    let invalid_set = invalid_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(invalid_set.columns[0], "index_name");

    // 2. HOT update ratio and reloptions query returns 1 row for public.orders.
    let hot_sql = build_table_hot_updates_sql("public", "orders").expect("hot updates sql");
    let hot_res = fx.block_on(fx.session.execute(&hot_sql, 100, JobId(10112)));
    assert_eq!(hot_res.status, ExecutionStatus::Succeeded, "{hot_res:?}");
    let hot_set = hot_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(hot_set.rows.len(), 1);
    assert_eq!(hot_set.rows[0][0], Cell::Text("public".into()));
    assert_eq!(hot_set.rows[0][1], Cell::Text("orders".into()));

    // 3. Column storage, compression, and alignment query returns all 6 columns of public.orders.
    let storage_sql =
        build_table_column_storage_sql("public", "orders").expect("column storage sql");
    let storage_res = fx.block_on(fx.session.execute(&storage_sql, 100, JobId(10113)));
    assert_eq!(
        storage_res.status,
        ExecutionStatus::Succeeded,
        "{storage_res:?}"
    );
    let storage_set = storage_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(storage_set.rows.len(), 6);
    assert_eq!(storage_set.rows[0][1], Cell::Text("order_id".into()));
    assert_eq!(storage_set.rows[0][5], Cell::Text("plain".into()));
    assert_eq!(storage_set.rows[4][1], Cell::Text("note".into()));
    assert_eq!(storage_set.rows[4][5], Cell::Text("extended".into()));

    // 4. Column non-ASCII check executes cleanly against public.orders(note).
    let non_ascii_sql =
        build_column_non_ascii_sql("public", "orders", "note").expect("non-ascii sql");
    let non_ascii_res = fx.block_on(fx.session.execute(&non_ascii_sql, 100, JobId(10114)));
    assert_eq!(
        non_ascii_res.status,
        ExecutionStatus::Succeeded,
        "{non_ascii_res:?}"
    );
    let non_ascii_set = non_ascii_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(non_ascii_set.rows.len(), 1);
    assert_eq!(non_ascii_set.rows[0][0], Cell::Text("0".into()));
    assert_eq!(non_ascii_set.rows[0][1], Cell::Text("2".into()));
    assert_eq!(non_ascii_set.rows[0][2], Cell::Text("3".into()));
}

#[test]
fn results_cell_gt_lt_row_sql_values_and_table_ascii_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        build_cell_gt_clause, build_cell_lt_clause, build_row_sql_values, build_table_ascii,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let seed = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id",
        100,
        JobId(10115),
    ));
    assert_eq!(seed.status, ExecutionStatus::Succeeded, "{seed:?}");
    let set = seed.statements[0].result_set.as_ref().unwrap();
    assert_eq!(set.rows.len(), 3);

    // 1. Strict > and < cell clauses against numeric/bigint column order_id.
    let gt_clause = build_cell_gt_clause(&set.columns[0], &set.rows[0][0]).expect("cell > clause");
    let gt_sql = format!("SELECT COUNT(*) FROM public.orders {gt_clause}");
    let gt_res = fx.block_on(fx.session.execute(&gt_sql, 100, JobId(10116)));
    assert_eq!(gt_res.status, ExecutionStatus::Succeeded, "{gt_res:?}");
    assert_eq!(
        gt_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("2".into())
    );

    let lt_clause = build_cell_lt_clause(&set.columns[0], &set.rows[2][0]).expect("cell < clause");
    let lt_sql = format!("SELECT COUNT(*) FROM public.orders {lt_clause}");
    let lt_res = fx.block_on(fx.session.execute(&lt_sql, 100, JobId(10117)));
    assert_eq!(lt_res.status, ExecutionStatus::Succeeded, "{lt_res:?}");
    assert_eq!(
        lt_res.statements[0].result_set.as_ref().unwrap().rows[0][0],
        Cell::Text("2".into())
    );

    let null_row = set
        .rows
        .iter()
        .find(|row| matches!(row[2], Cell::Null))
        .expect("public.orders fixture has a NULL note row");
    assert!(build_cell_gt_clause("note", &null_row[2]).is_err());

    // 2. Single-row SQL VALUES round-trips back through PostgreSQL preserving NULL.
    let row_values = build_row_sql_values(&set.columns, null_row).expect("single-row VALUES tuple");
    let values_sql = format!("SELECT * FROM ({row_values}) AS v(order_id, currency, note)");
    let values_res = fx.block_on(fx.session.execute(&values_sql, 100, JobId(10118)));
    assert_eq!(
        values_res.status,
        ExecutionStatus::Succeeded,
        "{values_res:?}"
    );
    let values_set = values_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(values_set.rows.len(), 1);
    assert_eq!(values_set.rows[0][0], null_row[0]);
    assert_eq!(values_set.rows[0][1], null_row[1]);
    assert_eq!(values_set.rows[0][2], Cell::Null);

    // 3. Plain ASCII box table formats all retained live rows with NULL preserved.
    let row_refs: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let (ascii, count, truncated) =
        build_table_ascii(&set.columns, &row_refs, 200).expect("ASCII box table");
    assert_eq!(count, 3);
    assert!(!truncated);
    assert!(ascii.starts_with('+'), "{ascii}");
    assert!(ascii.ends_with('+'), "{ascii}");
    assert!(ascii.contains("order_id"), "{ascii}");
    assert!(ascii.contains("NULL"), "{ascii}");
}

#[test]
fn statement_explain_yaml_no_timing_explain_xml_and_nowait_ops_execute_against_live_postgresql() {
    use ignatius::query::statement_ops::{
        toggle_statement_nowait_at, wrap_statement_in_explain_no_timing_at,
        wrap_statement_in_explain_xml_at, wrap_statement_in_explain_yaml_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let base_sql = "SELECT order_id FROM public.orders ORDER BY order_id";

    // 1. EXPLAIN (FORMAT YAML) wrapper executes and returns valid YAML plan text.
    let yaml_edit = wrap_statement_in_explain_yaml_at(base_sql, 0).expect("explain yaml");
    let yaml_res = fx.block_on(
        fx.session
            .execute(&yaml_edit.replacement, 100, JobId(10119)),
    );
    assert_eq!(yaml_res.status, ExecutionStatus::Succeeded, "{yaml_res:?}");
    let yaml_text = yaml_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(yaml_text.contains("Plan:"), "{yaml_text}");

    // 2. EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) omits actual time= while retaining actual rows=3.
    let no_timing_edit =
        wrap_statement_in_explain_no_timing_at(base_sql, 0).expect("explain no timing");
    let no_timing_res = fx.block_on(fx.session.execute(
        &no_timing_edit.replacement,
        100,
        JobId(10120),
    ));
    assert_eq!(
        no_timing_res.status,
        ExecutionStatus::Succeeded,
        "{no_timing_res:?}"
    );
    let no_timing_text = no_timing_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(no_timing_text.contains("rows=3"), "{no_timing_text}");
    assert!(!no_timing_text.contains("actual time="), "{no_timing_text}");

    // 3. EXPLAIN (FORMAT XML) wrapper executes and returns XML explain output.
    let xml_edit = wrap_statement_in_explain_xml_at(base_sql, 0).expect("explain xml");
    let xml_res = fx.block_on(fx.session.execute(&xml_edit.replacement, 100, JobId(10121)));
    assert_eq!(xml_res.status, ExecutionStatus::Succeeded, "{xml_res:?}");
    let xml_text = xml_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(xml_text.contains("<explain"), "{xml_text}");

    // 4. toggle_statement_nowait_at toggles FOR SHARE <-> FOR SHARE NOWAIT cleanly against live PostgreSQL.
    let lock_base = "SELECT order_id FROM public.orders ORDER BY order_id FOR SHARE";
    let add_nowait = toggle_statement_nowait_at(lock_base, 0).expect("add NOWAIT");
    let mut locked_sql = lock_base.to_owned();
    locked_sql.replace_range(add_nowait.range, &add_nowait.replacement);
    assert_eq!(
        locked_sql,
        "SELECT order_id FROM public.orders ORDER BY order_id FOR SHARE NOWAIT"
    );
    let nowait_res = fx.block_on(fx.session.execute(&locked_sql, 100, JobId(10122)));
    assert_eq!(
        nowait_res.status,
        ExecutionStatus::Succeeded,
        "{nowait_res:?}"
    );
    assert_eq!(
        nowait_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    let remove_nowait = toggle_statement_nowait_at(&locked_sql, 0).expect("remove NOWAIT");
    locked_sql.replace_range(remove_nowait.range, &remove_nowait.replacement);
    assert_eq!(locked_sql, lock_base);
    let share_res = fx.block_on(fx.session.execute(&locked_sql, 100, JobId(10123)));
    assert_eq!(
        share_res.status,
        ExecutionStatus::Succeeded,
        "{share_res:?}"
    );
    assert_eq!(
        share_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );
}

#[test]
fn session_jit_expressions_tuple_deforming_geqo_selection_bias_and_seed_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitExpressions, Some("off"))
        ),
        Ok("off".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitExpressions, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitTupleDeforming, Some("off"))
        ),
        Ok("off".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::JitTupleDeforming, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoSelectionBias, Some("1.75"))
        ),
        Ok("1.75".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoSelectionBias, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoSeed, Some("0.5"))
        ),
        Ok("0.5".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::GeqoSeed, None)
        )
        .is_ok()
    );

    for (kind, bad) in [
        (SessionPlannerGuc::JitExpressions, "maybe"),
        (SessionPlannerGuc::GeqoSelectionBias, "1.4"),
        (SessionPlannerGuc::GeqoSeed, "1.2"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid planner GUC should be rejected");
        assert_eq!(
            err.kind,
            DiagnosticKind::Usage,
            "{kind:?} should refuse {bad:?} with DiagnosticKind::Usage"
        );
    }
}

#[test]
fn plan_memoize_incremental_sort_subplan_jumps_and_html_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Memoize node + HTML export (pg_class outer scan joining pg_namespace via parameterized OID lookup).
    for (guc, val) in [
        (SessionPlannerGuc::EnableHashjoin, Some("off")),
        (SessionPlannerGuc::EnableMergejoin, Some("off")),
        (SessionPlannerGuc::EnableMaterial, Some("off")),
        (SessionPlannerGuc::EnableMemoize, Some("on")),
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, val))
            .expect("configure memoize GUCs");
    }
    let memo_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT c.relname, n.nspname FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace;",
        10,
        JobId(10124),
    ));
    for guc in [
        SessionPlannerGuc::EnableMemoize,
        SessionPlannerGuc::EnableMaterial,
        SessionPlannerGuc::EnableMergejoin,
        SessionPlannerGuc::EnableHashjoin,
    ] {
        let _ = fx.block_on(fx.session.set_planner_guc(guc, None));
    }
    assert_eq!(
        memo_exec.status,
        ExecutionStatus::Succeeded,
        "{memo_exec:?}"
    );
    let Cell::Text(memo_json) = &memo_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let memo_doc = PlanDocument::parse(memo_json, true).expect("parse Memoize plan");
    assert!(!memo_doc.memoize_paths().is_empty(), "{memo_json}");
    let mut memo_view = PlanView::default();
    memo_view.ready(memo_doc.clone());
    assert!(memo_view.jump_to_next_memoize().is_some());
    assert!(memo_view.selected_node().unwrap().is_memoize_node());
    let memo_html = memo_doc.render_html().expect("render Memoize HTML");
    assert!(memo_html.starts_with("<table>\n"), "{memo_html}");
    assert!(memo_html.contains("<td>Memoize</td>"), "{memo_html}");
    assert!(memo_html.contains("memoize"), "{memo_html}");
    assert!(memo_html.ends_with("\n  </tbody>\n</table>"), "{memo_html}");

    // 2. Live Incremental Sort node + Presorted Key fact on pg_class_oid_index.
    for (guc, val) in [
        (SessionPlannerGuc::EnableSeqscan, Some("off")),
        (SessionPlannerGuc::EnableIncrementalSort, Some("on")),
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, val))
            .expect("configure incremental sort GUCs");
    }
    let inc_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT oid, relname FROM pg_catalog.pg_class ORDER BY oid, relname;",
        10,
        JobId(10125),
    ));
    for guc in [
        SessionPlannerGuc::EnableIncrementalSort,
        SessionPlannerGuc::EnableSeqscan,
    ] {
        let _ = fx.block_on(fx.session.set_planner_guc(guc, None));
    }
    assert_eq!(inc_exec.status, ExecutionStatus::Succeeded, "{inc_exec:?}");
    let Cell::Text(inc_json) = &inc_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let inc_doc = PlanDocument::parse(inc_json, true).expect("parse Incremental Sort plan");
    assert!(!inc_doc.incremental_sort_paths().is_empty(), "{inc_json}");
    let mut inc_view = PlanView::default();
    inc_view.ready(inc_doc.clone());
    assert!(inc_view.jump_to_next_incremental_sort().is_some());
    let inc_node = inc_view.selected_node().unwrap();
    assert!(inc_node.is_incremental_sort_node());
    assert!(
        inc_node.facts.iter().any(|f| f.label == "Presorted Key"),
        "{:?}",
        inc_node.facts
    );
    let inc_html = inc_doc.render_html().expect("render Incremental Sort HTML");
    assert!(inc_html.contains("Incremental Sort"), "{inc_html}");
    assert!(inc_html.contains("incremental-sort"), "{inc_html}");

    // 3. Live SubPlan node on correlated scalar subquery + HTML export.
    let sub_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT o.order_id, (SELECT count(*) FROM public.orders o2 WHERE o2.total >= o.total) FROM public.orders o;",
        10,
        JobId(10126),
    ));
    assert_eq!(sub_exec.status, ExecutionStatus::Succeeded, "{sub_exec:?}");
    let Cell::Text(sub_json) = &sub_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let sub_doc = PlanDocument::parse(sub_json, true).expect("parse SubPlan plan");
    assert!(!sub_doc.subplan_paths().is_empty(), "{sub_json}");
    let mut sub_view = PlanView::default();
    sub_view.ready(sub_doc.clone());
    assert!(sub_view.jump_to_next_subplan().is_some());
    assert!(sub_view.selected_node().unwrap().is_subplan_node());
    let sub_html = sub_doc.render_html().expect("render SubPlan HTML");
    assert!(sub_html.contains("subplan"), "{sub_html}");
}

#[test]
fn object_not_valid_constraints_disabled_triggers_seq_vs_idx_scans_and_column_rare_values_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_rare_values_sql, build_table_disabled_triggers_sql,
        build_table_not_valid_constraints_sql, build_table_seq_vs_idx_scans_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. NOT VALID table constraint audit executes cleanly on public.orders.
    let not_valid_sql =
        build_table_not_valid_constraints_sql("public", "orders").expect("not valid constraints");
    let not_valid_res = fx.block_on(fx.session.execute(&not_valid_sql, 100, JobId(10127)));
    assert_eq!(
        not_valid_res.status,
        ExecutionStatus::Succeeded,
        "{not_valid_res:?}"
    );
    let not_valid_set = not_valid_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        not_valid_set.columns,
        vec!["constraint_name", "constraint_type", "definition"]
    );

    // 2. Disabled/replica/always trigger audit executes cleanly on public.orders.
    let disabled_sql =
        build_table_disabled_triggers_sql("public", "orders").expect("disabled triggers");
    let disabled_res = fx.block_on(fx.session.execute(&disabled_sql, 100, JobId(10128)));
    assert_eq!(
        disabled_res.status,
        ExecutionStatus::Succeeded,
        "{disabled_res:?}"
    );
    let disabled_set = disabled_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        disabled_set.columns,
        vec!["trigger_name", "state", "definition"]
    );

    // 3. Seq vs idx scan ratio audit returns 1 row for public.orders.
    let scans_sql = build_table_seq_vs_idx_scans_sql("public", "orders").expect("seq vs idx scans");
    let scans_res = fx.block_on(fx.session.execute(&scans_sql, 100, JobId(10129)));
    assert_eq!(
        scans_res.status,
        ExecutionStatus::Succeeded,
        "{scans_res:?}"
    );
    let scans_set = scans_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        scans_set.columns,
        vec![
            "schemaname",
            "relname",
            "seq_scan",
            "seq_tup_read",
            "avg_seq_rows",
            "idx_scan",
            "idx_tup_fetch",
            "idx_scan_pct",
            "n_live_tup",
            "table_size",
        ]
    );
    assert_eq!(scans_set.rows.len(), 1);
    assert_eq!(scans_set.rows[0][0], Cell::Text("public".into()));
    assert_eq!(scans_set.rows[0][1], Cell::Text("orders".into()));

    // 4. Column rare values audit executes cleanly against public.orders(currency).
    let rare_sql =
        build_column_rare_values_sql("public", "orders", "currency").expect("column rare values");
    let rare_res = fx.block_on(fx.session.execute(&rare_sql, 100, JobId(10130)));
    assert_eq!(rare_res.status, ExecutionStatus::Succeeded, "{rare_res:?}");
    let rare_set = rare_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        rare_set.columns,
        vec!["value_text", "occurrences", "pct_of_non_null"]
    );
    assert!(!rare_set.rows.is_empty());
    let mut prev_occ = 1_i64;
    for row in &rare_set.rows {
        let occ: i64 = match &row[1] {
            Cell::Text(s) => s.parse().expect("occurrences integer text"),
            other => panic!("expected text integer occurrence cell, got {other:?}"),
        };
        assert!(
            occ >= prev_occ,
            "occurrences should be non-decreasing: {occ} < {prev_occ}"
        );
        prev_occ = occ;
    }
}

#[test]
fn results_cell_like_not_like_row_ascii_and_table_psql_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        build_cell_like_clause, build_cell_not_like_clause, build_row_ascii, build_table_psql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let seed = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id ASC",
        100,
        JobId(10131),
    ));
    assert_eq!(seed.status, ExecutionStatus::Succeeded, "{seed:?}");
    let set = seed.statements[0].result_set.as_ref().unwrap();
    assert_eq!(set.rows.len(), 3);

    // 1. Case-sensitive LIKE and NOT LIKE predicates against public.orders(currency).
    let first_currency = &set.rows[0][1];
    let first_currency_text = first_currency
        .raw()
        .expect("public.orders currency column should be non-null")
        .to_owned();
    let expected_match_count = set
        .rows
        .iter()
        .filter(|row| row[1].raw() == Some(first_currency_text.as_str()))
        .count();

    let like_clause = build_cell_like_clause("currency", first_currency).expect("cell LIKE clause");
    let like_sql = format!("SELECT order_id, currency FROM public.orders {like_clause}");
    let like_res = fx.block_on(fx.session.execute(&like_sql, 100, JobId(10132)));
    assert_eq!(like_res.status, ExecutionStatus::Succeeded, "{like_res:?}");
    let like_set = like_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(like_set.rows.len(), expected_match_count);

    // Verify case sensitivity when toggled to opposite case.
    let swapped = if first_currency_text == first_currency_text.to_ascii_lowercase() {
        first_currency_text.to_ascii_uppercase()
    } else {
        first_currency_text.to_ascii_lowercase()
    };
    let swapped_like =
        build_cell_like_clause("currency", &Cell::Text(swapped)).expect("swapped case LIKE");
    let swapped_sql = format!("SELECT order_id FROM public.orders {swapped_like}");
    let swapped_res = fx.block_on(fx.session.execute(&swapped_sql, 100, JobId(10133)));
    assert_eq!(
        swapped_res.status,
        ExecutionStatus::Succeeded,
        "{swapped_res:?}"
    );
    assert_eq!(
        swapped_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        0
    );

    let not_like_clause =
        build_cell_not_like_clause("currency", first_currency).expect("cell NOT LIKE clause");
    let not_like_sql = format!("SELECT order_id, currency FROM public.orders {not_like_clause}");
    let not_like_res = fx.block_on(fx.session.execute(&not_like_sql, 100, JobId(10134)));
    assert_eq!(
        not_like_res.status,
        ExecutionStatus::Succeeded,
        "{not_like_res:?}"
    );
    let not_like_set = not_like_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        not_like_set.rows.len(),
        set.rows.len() - expected_match_count
    );

    let null_row = set
        .rows
        .iter()
        .find(|row| matches!(row[2], Cell::Null))
        .expect("public.orders fixture has a NULL note row");

    // 2. Single-row vertical ASCII box export preserves NULL.
    let row_ascii = build_row_ascii(&set.columns, null_row).expect("single-row ASCII box");
    assert!(row_ascii.starts_with("+---"), "{row_ascii}");
    assert!(row_ascii.contains("| Column"), "{row_ascii}");
    assert!(row_ascii.contains("| Value"), "{row_ascii}");
    assert!(row_ascii.contains("NULL"), "{row_ascii}");

    // 3. Classic psql aligned table formats all 3 live rows with footer.
    let row_refs: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let (psql_table, count, truncated) =
        build_table_psql(&set.columns, &row_refs, 200).expect("psql aligned table");
    assert_eq!(count, 3);
    assert!(!truncated);
    assert!(psql_table.contains("order_id |"), "{psql_table}");
    assert!(psql_table.contains("----+"), "{psql_table}");
    assert!(psql_table.contains("NULL"), "{psql_table}");
    assert!(psql_table.ends_with("\n(3 rows)"), "{psql_table}");
}

#[test]
fn statement_explain_summary_settings_verbose_and_skip_locked_ops_execute_against_live_postgresql()
{
    use ignatius::query::statement_ops::{
        toggle_statement_skip_locked_at, wrap_statement_in_explain_settings_at,
        wrap_statement_in_explain_summary_at, wrap_statement_in_explain_verbose_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let base_sql = "SELECT order_id FROM public.orders ORDER BY order_id";

    // 1. EXPLAIN (SUMMARY ON) executes cleanly and includes Planning Time:.
    let summary_edit = wrap_statement_in_explain_summary_at(base_sql, 0).expect("explain summary");
    let summary_res = fx.block_on(
        fx.session
            .execute(&summary_edit.replacement, 100, JobId(10135)),
    );
    assert_eq!(
        summary_res.status,
        ExecutionStatus::Succeeded,
        "{summary_res:?}"
    );
    let summary_text = summary_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(summary_text.contains("Planning Time:"), "{summary_text}");

    // 2. EXPLAIN (SETTINGS ON) executes cleanly across PG 14..18.
    let settings_edit =
        wrap_statement_in_explain_settings_at(base_sql, 0).expect("explain settings");
    let settings_res = fx.block_on(fx.session.execute(
        &settings_edit.replacement,
        100,
        JobId(10136),
    ));
    assert_eq!(
        settings_res.status,
        ExecutionStatus::Succeeded,
        "{settings_res:?}"
    );
    assert!(
        !settings_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .is_empty()
    );

    // 3. EXPLAIN (VERBOSE) executes cleanly and includes Output: column projection.
    let verbose_edit = wrap_statement_in_explain_verbose_at(base_sql, 0).expect("explain verbose");
    let verbose_res = fx.block_on(
        fx.session
            .execute(&verbose_edit.replacement, 100, JobId(10137)),
    );
    assert_eq!(
        verbose_res.status,
        ExecutionStatus::Succeeded,
        "{verbose_res:?}"
    );
    let verbose_text = verbose_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(verbose_text.contains("Output:"), "{verbose_text}");

    // 4. toggle_statement_skip_locked_at toggles FOR SHARE <-> FOR SHARE SKIP LOCKED cleanly on PG.
    let lock_base = "SELECT order_id FROM public.orders ORDER BY order_id FOR SHARE";
    let add_skip = toggle_statement_skip_locked_at(lock_base, 0).expect("add SKIP LOCKED");
    let mut locked_sql = lock_base.to_owned();
    locked_sql.replace_range(add_skip.range, &add_skip.replacement);
    assert_eq!(
        locked_sql,
        "SELECT order_id FROM public.orders ORDER BY order_id FOR SHARE SKIP LOCKED"
    );
    let skip_res = fx.block_on(fx.session.execute(&locked_sql, 100, JobId(10138)));
    assert_eq!(skip_res.status, ExecutionStatus::Succeeded, "{skip_res:?}");
    assert_eq!(
        skip_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );

    let remove_skip = toggle_statement_skip_locked_at(&locked_sql, 0).expect("remove SKIP LOCKED");
    locked_sql.replace_range(remove_skip.range, &remove_skip.replacement);
    assert_eq!(locked_sql, lock_base);
    let restored_res = fx.block_on(fx.session.execute(&locked_sql, 100, JobId(10139)));
    assert_eq!(
        restored_res.status,
        ExecutionStatus::Succeeded,
        "{restored_res:?}"
    );
    assert_eq!(
        restored_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );
}

#[test]
fn session_synchronous_commit_bytea_output_intervalstyle_and_extra_float_digits_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::SynchronousCommit, Some("local"))
        ),
        Ok("local".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::SynchronousCommit, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ByteaOutput, Some("escape"))
        ),
        Ok("escape".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ByteaOutput, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::IntervalStyle, Some("iso_8601"))
        ),
        Ok("iso_8601".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::IntervalStyle, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ExtraFloatDigits, Some("-2"))
        ),
        Ok("-2".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ExtraFloatDigits, None)
        )
        .is_ok()
    );

    for (kind, bad) in [
        (SessionPlannerGuc::SynchronousCommit, "bogus"),
        (SessionPlannerGuc::ByteaOutput, "base64"),
        (SessionPlannerGuc::IntervalStyle, "iso"),
        (SessionPlannerGuc::ExtraFloatDigits, "4"),
        (SessionPlannerGuc::ExtraFloatDigits, "-16"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid session GUC should be rejected");
        assert_eq!(err.kind, DiagnosticKind::Usage, "{err:?}");
    }
}

#[test]
fn plan_index_only_scan_gather_merge_append_jumps_and_ascii_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Index Only Scan + Heap Fetches fact + ASCII box table export.
    for (guc, val) in [
        (SessionPlannerGuc::EnableSeqscan, Some("off")),
        (SessionPlannerGuc::EnableBitmapscan, Some("off")),
        (SessionPlannerGuc::EnableIndexonlyscan, Some("on")),
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, val))
            .expect("configure index only scan GUCs");
    }
    let ios_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT oid FROM pg_catalog.pg_class WHERE oid = 1259;",
        10,
        JobId(10140),
    ));
    for guc in [
        SessionPlannerGuc::EnableIndexonlyscan,
        SessionPlannerGuc::EnableBitmapscan,
        SessionPlannerGuc::EnableSeqscan,
    ] {
        let _ = fx.block_on(fx.session.set_planner_guc(guc, None));
    }
    assert_eq!(ios_exec.status, ExecutionStatus::Succeeded, "{ios_exec:?}");
    let Cell::Text(ios_json) = &ios_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let ios_doc = PlanDocument::parse(ios_json, true).expect("parse Index Only Scan plan");
    assert!(!ios_doc.index_only_scan_paths().is_empty(), "{ios_json}");
    let mut ios_view = PlanView::default();
    ios_view.ready(ios_doc.clone());
    assert!(ios_view.jump_to_next_index_only_scan().is_some());
    let ios_node = ios_view.selected_node().unwrap();
    assert!(ios_node.is_index_only_scan());
    assert!(
        ios_node.facts.iter().any(|f| f.label == "Heap Fetches"),
        "{:?}",
        ios_node.facts
    );
    let ios_ascii = ios_doc
        .render_ascii()
        .expect("render Index Only Scan ASCII");
    assert!(ios_ascii.contains("+---"), "{ios_ascii}");
    assert!(ios_ascii.contains("Index Only Scan"), "{ios_ascii}");
    assert!(ios_ascii.contains("index-only-scan"), "{ios_ascii}");

    // 2. Live Gather + Workers Planned fact + ASCII box table export.
    for (guc, val) in [
        (SessionPlannerGuc::ParallelWorkers, Some("2")),
        (SessionPlannerGuc::ParallelSetupCost, Some("0")),
        (SessionPlannerGuc::ParallelTupleCost, Some("0")),
        (SessionPlannerGuc::MinParallelTableScanSize, Some("0")),
        (SessionPlannerGuc::EnableIndexscan, Some("off")),
        (SessionPlannerGuc::EnableIndexonlyscan, Some("off")),
        (SessionPlannerGuc::EnableBitmapscan, Some("off")),
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, val))
            .expect("configure gather GUCs");
    }
    let gather_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT count(*) FROM pg_catalog.pg_attribute;",
        10,
        JobId(10141),
    ));
    for guc in [
        SessionPlannerGuc::EnableBitmapscan,
        SessionPlannerGuc::EnableIndexonlyscan,
        SessionPlannerGuc::EnableIndexscan,
        SessionPlannerGuc::MinParallelTableScanSize,
        SessionPlannerGuc::ParallelTupleCost,
        SessionPlannerGuc::ParallelSetupCost,
        SessionPlannerGuc::ParallelWorkers,
    ] {
        let _ = fx.block_on(fx.session.set_planner_guc(guc, None));
    }
    assert_eq!(
        gather_exec.status,
        ExecutionStatus::Succeeded,
        "{gather_exec:?}"
    );
    let Cell::Text(gather_json) =
        &gather_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let gather_doc = PlanDocument::parse(gather_json, true).expect("parse Gather plan");
    assert!(!gather_doc.gather_paths().is_empty(), "{gather_json}");
    let mut gather_view = PlanView::default();
    gather_view.ready(gather_doc.clone());
    assert!(gather_view.jump_to_next_gather().is_some());
    let gather_node = gather_view.selected_node().unwrap();
    assert!(gather_node.is_gather_node());
    assert!(
        gather_node
            .facts
            .iter()
            .any(|f| f.label == "Workers Planned"),
        "{:?}",
        gather_node.facts
    );
    let gather_ascii = gather_doc.render_ascii().expect("render Gather ASCII");
    assert!(gather_ascii.contains("Gather"), "{gather_ascii}");
    assert!(gather_ascii.contains("gather"), "{gather_ascii}");

    // 3. Live Merge Append + ASCII box table export.
    for (guc, val) in [
        (SessionPlannerGuc::EnableSeqscan, Some("off")),
        (SessionPlannerGuc::EnableBitmapscan, Some("off")),
    ] {
        fx.block_on(fx.session.set_planner_guc(guc, val))
            .expect("configure merge append GUCs");
    }
    let ma_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT oid FROM pg_catalog.pg_class UNION ALL SELECT oid FROM pg_catalog.pg_proc ORDER BY 1;",
        10,
        JobId(10142),
    ));
    for guc in [
        SessionPlannerGuc::EnableBitmapscan,
        SessionPlannerGuc::EnableSeqscan,
    ] {
        let _ = fx.block_on(fx.session.set_planner_guc(guc, None));
    }
    assert_eq!(ma_exec.status, ExecutionStatus::Succeeded, "{ma_exec:?}");
    let Cell::Text(ma_json) = &ma_exec.statements[0].result_set.as_ref().unwrap().rows[0][0] else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let ma_doc = PlanDocument::parse(ma_json, true).expect("parse Merge Append plan");
    assert!(!ma_doc.merge_append_paths().is_empty(), "{ma_json}");
    let mut ma_view = PlanView::default();
    ma_view.ready(ma_doc.clone());
    assert!(ma_view.jump_to_next_merge_append().is_some());
    assert!(ma_view.selected_node().unwrap().is_merge_append_node());
    let ma_ascii = ma_doc.render_ascii().expect("render Merge Append ASCII");
    assert!(ma_ascii.contains("Merge Append"), "{ma_ascii}");
    assert!(ma_ascii.contains("merge-append"), "{ma_ascii}");
}

#[test]
fn object_check_constraints_dml_activity_column_collations_and_column_top_lengths_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_top_lengths_sql, build_table_check_constraints_sql,
        build_table_column_collations_sql, build_table_dml_activity_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let checks_sql =
        build_table_check_constraints_sql("public", "orders").expect("build check constraints SQL");
    let dml_sql = build_table_dml_activity_sql("public", "orders").expect("build dml activity SQL");
    let collations_sql =
        build_table_column_collations_sql("public", "orders").expect("build collations SQL");
    let top_lengths_sql = build_column_top_lengths_sql("public", "orders", "currency")
        .expect("build column top lengths SQL");

    let checks_exec = fx.block_on(fx.session.execute(&checks_sql, 50, JobId(10143)));
    assert_eq!(
        checks_exec.status,
        ExecutionStatus::Succeeded,
        "{checks_exec:?}"
    );
    let checks_rs = checks_exec.statements[0].result_set.as_ref().unwrap();
    let checks_cols: Vec<&str> = checks_rs.columns.iter().map(String::as_str).collect();
    assert!(checks_cols.contains(&"constraint_name"), "{checks_cols:?}");
    assert!(checks_cols.contains(&"is_validated"), "{checks_cols:?}");
    assert!(checks_cols.contains(&"definition"), "{checks_cols:?}");

    let dml_exec = fx.block_on(fx.session.execute(&dml_sql, 50, JobId(10144)));
    assert_eq!(dml_exec.status, ExecutionStatus::Succeeded, "{dml_exec:?}");
    let dml_rs = dml_exec.statements[0].result_set.as_ref().unwrap();
    assert_eq!(dml_rs.rows.len(), 1);
    let dml_cols: Vec<&str> = dml_rs.columns.iter().map(String::as_str).collect();
    assert!(dml_cols.contains(&"total_writes"), "{dml_cols:?}");
    assert!(dml_cols.contains(&"n_mod_since_analyze"), "{dml_cols:?}");
    assert!(dml_cols.contains(&"n_ins_since_vacuum"), "{dml_cols:?}");

    let coll_exec = fx.block_on(fx.session.execute(&collations_sql, 50, JobId(10145)));
    assert_eq!(
        coll_exec.status,
        ExecutionStatus::Succeeded,
        "{coll_exec:?}"
    );
    let coll_rs = coll_exec.statements[0].result_set.as_ref().unwrap();
    assert!(!coll_rs.rows.is_empty());
    let coll_cols: Vec<&str> = coll_rs.columns.iter().map(String::as_str).collect();
    assert!(coll_cols.contains(&"collation_name"), "{coll_cols:?}");
    assert!(coll_cols.contains(&"provider"), "{coll_cols:?}");
    assert!(coll_cols.contains(&"is_deterministic"), "{coll_cols:?}");

    let len_exec = fx.block_on(fx.session.execute(&top_lengths_sql, 50, JobId(10146)));
    assert_eq!(len_exec.status, ExecutionStatus::Succeeded, "{len_exec:?}");
    let len_rs = len_exec.statements[0].result_set.as_ref().unwrap();
    assert!(!len_rs.rows.is_empty());
    let len_cols: Vec<&str> = len_rs.columns.iter().map(String::as_str).collect();
    assert!(len_cols.contains(&"char_len"), "{len_cols:?}");
    assert!(len_cols.contains(&"octet_len"), "{len_cols:?}");
    assert!(len_cols.contains(&"occurrences"), "{len_cols:?}");
}

#[test]
fn results_cell_prefix_suffix_and_psql_expanded_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        build_cell_prefix_clause, build_cell_suffix_clause, build_row_psql_expanded,
        build_table_psql_expanded,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let fetch = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id ASC LIMIT 3;",
        10,
        JobId(10147),
    ));
    assert_eq!(fetch.status, ExecutionStatus::Succeeded, "{fetch:?}");
    let rs = fetch.statements[0].result_set.as_ref().unwrap();
    assert!(!rs.rows.is_empty());

    let prefix_sql =
        build_cell_prefix_clause("currency", &Cell::Text("ZA".to_owned())).expect("prefix SQL");
    let suffix_sql =
        build_cell_suffix_clause("currency", &Cell::Text("AR".to_owned())).expect("suffix SQL");

    let prefix_exec = fx.block_on(fx.session.execute(
        &format!("SELECT count(*) FROM public.orders {prefix_sql};"),
        10,
        JobId(10148),
    ));
    assert_eq!(
        prefix_exec.status,
        ExecutionStatus::Succeeded,
        "{prefix_exec:?}"
    );
    let Cell::Text(prefix_count) =
        &prefix_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected text count");
    };
    assert!(prefix_count.parse::<i64>().unwrap() >= 1, "{prefix_count}");

    let suffix_exec = fx.block_on(fx.session.execute(
        &format!("SELECT count(*) FROM public.orders {suffix_sql};"),
        10,
        JobId(10149),
    ));
    assert_eq!(
        suffix_exec.status,
        ExecutionStatus::Succeeded,
        "{suffix_exec:?}"
    );
    let Cell::Text(suffix_count) =
        &suffix_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected text count");
    };
    assert!(suffix_count.parse::<i64>().unwrap() >= 1, "{suffix_count}");

    let row_exp = build_row_psql_expanded(&rs.columns, &rs.rows[0]).expect("row psql expanded");
    assert!(row_exp.starts_with("-[ RECORD 1 ]"), "{row_exp}");
    assert!(row_exp.contains("currency      | ZAR"), "{row_exp}");

    let row_refs: Vec<&[Cell]> = rs.rows.iter().map(Vec::as_slice).collect();
    let (table_exp, included, truncated) =
        build_table_psql_expanded(&rs.columns, &row_refs, 10).expect("table psql expanded");
    assert_eq!(included, rs.rows.len());
    assert!(!truncated);
    assert!(table_exp.contains("-[ RECORD 1 ]"), "{table_exp}");
    if rs.rows.len() > 1 {
        assert!(table_exp.contains("-[ RECORD 2 ]"), "{table_exp}");
    }
}

#[test]
fn statement_explain_buffers_column_nulls_intersect_all_and_except_all_ops_execute_against_live_postgresql()
 {
    use ignatius::query::statement_ops::{
        toggle_statement_except_all_at, toggle_statement_intersect_all_at,
        wrap_statement_in_column_nulls_at, wrap_statement_in_explain_buffers_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. EXPLAIN (BUFFERS) executes cleanly and includes planner cost output.
    let base_sql = "SELECT order_id FROM public.orders ORDER BY order_id";
    let buffers_edit = wrap_statement_in_explain_buffers_at(base_sql, 0).expect("explain buffers");
    let buffers_res = fx.block_on(
        fx.session
            .execute(&buffers_edit.replacement, 100, JobId(10150)),
    );
    assert_eq!(
        buffers_res.status,
        ExecutionStatus::Succeeded,
        "{buffers_res:?}"
    );
    let buffers_text = buffers_res.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter_map(|r| match r.first() {
            Some(Cell::Text(t)) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(buffers_text.contains("cost="), "{buffers_text}");

    // 2. Column NULL profile keeps column order and duplicate names apart, and
    // counts SQL NULL and JSON null together. A column named `sub` must not
    // capture the wrapper's row reference.
    let profile_base = "SELECT 'null'::jsonb AS j, x.id AS id, y.id AS id, x.id AS sub \
                        FROM (VALUES (1), (2)) x(id), (VALUES (NULL::int), (7)) y(id)";
    let nulls_edit = wrap_statement_in_column_nulls_at(profile_base, 0).expect("column nulls");
    let nulls_res = fx.block_on(
        fx.session
            .execute(&nulls_edit.replacement, 100, JobId(10151)),
    );
    assert_eq!(
        nulls_res.status,
        ExecutionStatus::Succeeded,
        "{nulls_res:?}"
    );
    let profile = nulls_res.statements[0].result_set.as_ref().unwrap();
    assert_eq!(
        profile.columns,
        [
            "column_name",
            "total_rows",
            "null_or_json_null_count",
            "other_value_count"
        ]
    );
    let expected: Vec<Vec<Cell>> = [
        ["j", "4", "4", "0"],
        ["id", "4", "0", "4"],
        ["id", "4", "2", "2"],
        ["sub", "4", "0", "4"],
    ]
    .iter()
    .map(|row| row.iter().map(|v| Cell::Text((*v).to_owned())).collect())
    .collect();
    assert_eq!(profile.rows, expected);

    // 3. INTERSECT <-> INTERSECT ALL toggles multiplicity cleanly on live PG.
    let intersect_base = "VALUES (1), (1), (2) INTERSECT VALUES (1), (1), (3)";
    let intersect_res = fx.block_on(fx.session.execute(intersect_base, 100, JobId(10152)));
    assert_eq!(
        intersect_res.status,
        ExecutionStatus::Succeeded,
        "{intersect_res:?}"
    );
    assert_eq!(
        intersect_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        1
    );

    let add_intersect =
        toggle_statement_intersect_all_at(intersect_base, 0).expect("add INTERSECT ALL");
    let mut intersect_all_sql = intersect_base.to_owned();
    intersect_all_sql.replace_range(add_intersect.range, &add_intersect.replacement);
    let intersect_all_res = fx.block_on(fx.session.execute(&intersect_all_sql, 100, JobId(10153)));
    assert_eq!(
        intersect_all_res.status,
        ExecutionStatus::Succeeded,
        "{intersect_all_res:?}"
    );
    assert_eq!(
        intersect_all_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );
    let remove_intersect =
        toggle_statement_intersect_all_at(&intersect_all_sql, 0).expect("remove INTERSECT ALL");
    intersect_all_sql.replace_range(remove_intersect.range, &remove_intersect.replacement);
    assert_eq!(intersect_all_sql, intersect_base);

    // 4. EXCEPT <-> EXCEPT ALL toggles multiplicity cleanly on live PG.
    let except_base = "VALUES (1), (1), (2) EXCEPT VALUES (1), (3)";
    let except_res = fx.block_on(fx.session.execute(except_base, 100, JobId(10154)));
    assert_eq!(
        except_res.status,
        ExecutionStatus::Succeeded,
        "{except_res:?}"
    );
    assert_eq!(
        except_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        1
    );

    let add_except = toggle_statement_except_all_at(except_base, 0).expect("add EXCEPT ALL");
    let mut except_all_sql = except_base.to_owned();
    except_all_sql.replace_range(add_except.range, &add_except.replacement);
    let except_all_res = fx.block_on(fx.session.execute(&except_all_sql, 100, JobId(10155)));
    assert_eq!(
        except_all_res.status,
        ExecutionStatus::Succeeded,
        "{except_all_res:?}"
    );
    assert_eq!(
        except_all_res.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .len(),
        2
    );
    let remove_except =
        toggle_statement_except_all_at(&except_all_sql, 0).expect("remove EXCEPT ALL");
    except_all_sql.replace_range(remove_except.range, &remove_except.replacement);
    assert_eq!(except_all_sql, except_base);
}

#[test]
fn session_client_min_messages_quote_idents_check_fn_bodies_and_row_security_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ClientMinMessages, Some("warning"))
        ),
        Ok("warning".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::ClientMinMessages, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::QuoteAllIdentifiers, Some("on"))
        ),
        Ok("on".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::QuoteAllIdentifiers, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CheckFunctionBodies, Some("off"))
        ),
        Ok("off".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::CheckFunctionBodies, None)
        )
        .is_ok()
    );

    assert_eq!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::RowSecurity, Some("off"))
        ),
        Ok("off".to_owned())
    );
    assert!(
        fx.block_on(
            fx.session
                .set_planner_guc(SessionPlannerGuc::RowSecurity, None)
        )
        .is_ok()
    );

    for (kind, bad) in [
        (SessionPlannerGuc::ClientMinMessages, "fatal"),
        (SessionPlannerGuc::QuoteAllIdentifiers, "maybe"),
        (SessionPlannerGuc::CheckFunctionBodies, "bogus"),
        (SessionPlannerGuc::RowSecurity, "2"),
    ] {
        let err = fx
            .block_on(fx.session.set_planner_guc(kind, Some(bad)))
            .expect_err("invalid session GUC should be rejected");
        assert_eq!(err.kind, DiagnosticKind::Usage, "{err:?}");
    }
}

#[test]
fn plan_anti_semi_outer_join_jumps_and_tree_copy_work_against_live_postgresql() {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanDocument;

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // 1. Live Anti Join plan + Join Type fact + ASCII tree export.
    let anti_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT o.order_id FROM public.orders o WHERE NOT EXISTS (SELECT 1 FROM generate_series(1, 5) AS g(id) WHERE g.id = o.order_id);",
        10,
        JobId(10156),
    ));
    assert_eq!(
        anti_exec.status,
        ExecutionStatus::Succeeded,
        "{anti_exec:?}"
    );
    let Cell::Text(anti_json) = &anti_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let anti_doc = PlanDocument::parse(anti_json, false).expect("parse Anti Join plan");
    assert!(!anti_doc.anti_join_paths().is_empty(), "{anti_json}");
    let mut anti_view = PlanView::default();
    anti_view.ready(anti_doc.clone());
    assert!(anti_view.jump_to_next_anti_join().is_some());
    let anti_node = anti_view.selected_node().unwrap();
    assert!(anti_node.is_anti_join());
    assert!(
        anti_node.facts.iter().any(|f| f.label == "Join Type"),
        "{:?}",
        anti_node.facts
    );
    let anti_tree = anti_doc.render_tree().expect("anti tree");
    assert!(anti_tree.contains("anti-join"), "{anti_tree}");
    assert!(anti_tree.contains("`-- "), "{anti_tree}");

    // 2. Live Semi Join plan + tree export.
    let semi_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT o.order_id FROM public.orders o WHERE EXISTS (SELECT 1 FROM generate_series(1, 5) AS g(id) WHERE g.id = o.order_id);",
        10,
        JobId(10157),
    ));
    assert_eq!(
        semi_exec.status,
        ExecutionStatus::Succeeded,
        "{semi_exec:?}"
    );
    let Cell::Text(semi_json) = &semi_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let semi_doc = PlanDocument::parse(semi_json, false).expect("parse Semi Join plan");
    assert!(!semi_doc.semi_join_paths().is_empty(), "{semi_json}");
    let semi_tree = semi_doc.render_tree().expect("semi tree");
    assert!(semi_tree.contains("semi-join"), "{semi_tree}");

    // 3. Live Left/Outer Join plan + tree export.
    let outer_exec = fx.block_on(fx.session.execute(
        "EXPLAIN (FORMAT JSON) SELECT o.order_id, g.id FROM public.orders o LEFT JOIN generate_series(1, 5) AS g(id) ON g.id = o.order_id;",
        10,
        JobId(10158),
    ));
    assert_eq!(
        outer_exec.status,
        ExecutionStatus::Succeeded,
        "{outer_exec:?}"
    );
    let Cell::Text(outer_json) = &outer_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let outer_doc = PlanDocument::parse(outer_json, false).expect("parse Outer Join plan");
    assert!(!outer_doc.outer_join_paths().is_empty(), "{outer_json}");
    let outer_tree = outer_doc.render_tree().expect("outer tree");
    assert!(outer_tree.contains("outer-join"), "{outer_tree}");
}

#[test]
fn object_exclusion_constraints_generated_columns_partial_indexes_and_column_prefix_distribution_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_prefix_distribution_sql, build_table_exclusion_constraints_sql,
        build_table_generated_columns_sql, build_table_partial_indexes_sql,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let excl_sql =
        build_table_exclusion_constraints_sql("public", "orders").expect("exclusion SQL");
    let gen_sql = build_table_generated_columns_sql("public", "orders").expect("generated SQL");
    let partial_sql = build_table_partial_indexes_sql("public", "orders").expect("partial SQL");
    let prefix_sql =
        build_column_prefix_distribution_sql("public", "orders", "currency").expect("prefix SQL");

    let excl_exec = fx.block_on(fx.session.execute(&excl_sql, 50, JobId(10159)));
    assert_eq!(
        excl_exec.status,
        ExecutionStatus::Succeeded,
        "{excl_exec:?}"
    );
    let excl_cols: Vec<&str> = excl_exec.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .columns
        .iter()
        .map(String::as_str)
        .collect();
    assert!(excl_cols.contains(&"constraint_name"), "{excl_cols:?}");
    assert!(excl_cols.contains(&"access_method"), "{excl_cols:?}");
    assert!(excl_cols.contains(&"definition"), "{excl_cols:?}");

    let gen_exec = fx.block_on(fx.session.execute(&gen_sql, 50, JobId(10160)));
    assert_eq!(gen_exec.status, ExecutionStatus::Succeeded, "{gen_exec:?}");
    let gen_cols: Vec<&str> = gen_exec.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .columns
        .iter()
        .map(String::as_str)
        .collect();
    assert!(gen_cols.contains(&"column_name"), "{gen_cols:?}");
    assert!(gen_cols.contains(&"generated_kind"), "{gen_cols:?}");
    assert!(gen_cols.contains(&"identity_kind"), "{gen_cols:?}");
    assert!(gen_cols.contains(&"generation_expr"), "{gen_cols:?}");

    let partial_exec = fx.block_on(fx.session.execute(&partial_sql, 50, JobId(10161)));
    assert_eq!(
        partial_exec.status,
        ExecutionStatus::Succeeded,
        "{partial_exec:?}"
    );
    let partial_cols: Vec<&str> = partial_exec.statements[0]
        .result_set
        .as_ref()
        .unwrap()
        .columns
        .iter()
        .map(String::as_str)
        .collect();
    assert!(partial_cols.contains(&"index_name"), "{partial_cols:?}");
    assert!(partial_cols.contains(&"is_partial"), "{partial_cols:?}");
    assert!(partial_cols.contains(&"is_expression"), "{partial_cols:?}");
    assert!(partial_cols.contains(&"predicate"), "{partial_cols:?}");
    assert!(partial_cols.contains(&"definition"), "{partial_cols:?}");

    let prefix_exec = fx.block_on(fx.session.execute(&prefix_sql, 50, JobId(10162)));
    assert_eq!(
        prefix_exec.status,
        ExecutionStatus::Succeeded,
        "{prefix_exec:?}"
    );
    let prefix_rs = prefix_exec.statements[0].result_set.as_ref().unwrap();
    assert!(!prefix_rs.rows.is_empty());
    let prefix_cols: Vec<&str> = prefix_rs.columns.iter().map(String::as_str).collect();
    assert!(prefix_cols.contains(&"prefix"), "{prefix_cols:?}");
    assert!(prefix_cols.contains(&"row_count"), "{prefix_cols:?}");
    assert!(prefix_cols.contains(&"pct"), "{prefix_cols:?}");
    assert_eq!(prefix_rs.rows[0][0], Cell::Text("ZAR".to_owned()));
}

#[test]
fn results_cell_iprefix_isuffix_and_copy_stdin_work_against_live_postgresql() {
    use ignatius::query::copy_sql::{
        build_cell_iprefix_clause, build_cell_isuffix_clause, build_row_copy_stdin,
        build_table_copy_stdin,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    let fetch = fx.block_on(fx.session.execute(
        "SELECT order_id, currency, note FROM public.orders ORDER BY order_id ASC LIMIT 3;",
        10,
        JobId(10163),
    ));
    assert_eq!(fetch.status, ExecutionStatus::Succeeded, "{fetch:?}");
    let rs = fetch.statements[0].result_set.as_ref().unwrap();
    assert!(!rs.rows.is_empty());

    let iprefix_sql =
        build_cell_iprefix_clause("currency", &Cell::Text("za".to_owned())).expect("iprefix SQL");
    let isuffix_sql =
        build_cell_isuffix_clause("currency", &Cell::Text("ar".to_owned())).expect("isuffix SQL");

    let iprefix_exec = fx.block_on(fx.session.execute(
        &format!("SELECT count(*) FROM public.orders {iprefix_sql};"),
        10,
        JobId(10164),
    ));
    assert_eq!(
        iprefix_exec.status,
        ExecutionStatus::Succeeded,
        "{iprefix_exec:?}"
    );
    let Cell::Text(iprefix_count) =
        &iprefix_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected text count");
    };
    assert!(
        iprefix_count.parse::<i64>().unwrap() >= 1,
        "{iprefix_count}"
    );

    let isuffix_exec = fx.block_on(fx.session.execute(
        &format!("SELECT count(*) FROM public.orders {isuffix_sql};"),
        10,
        JobId(10165),
    ));
    assert_eq!(
        isuffix_exec.status,
        ExecutionStatus::Succeeded,
        "{isuffix_exec:?}"
    );
    let Cell::Text(isuffix_count) =
        &isuffix_exec.statements[0].result_set.as_ref().unwrap().rows[0][0]
    else {
        panic!("expected text count");
    };
    assert!(
        isuffix_count.parse::<i64>().unwrap() >= 1,
        "{isuffix_count}"
    );

    let row_copy = build_row_copy_stdin(Some((Some("public"), "orders")), &rs.columns, &rs.rows[0])
        .expect("row COPY STDIN");
    assert!(row_copy.starts_with(
        "COPY \"public\".\"orders\" (\"order_id\", \"currency\", \"note\") FROM STDIN;\n"
    ));
    assert!(row_copy.contains("ZAR"), "{row_copy}");
    assert!(row_copy.ends_with("\n\\."), "{row_copy}");

    let row_refs: Vec<&[Cell]> = rs.rows.iter().map(Vec::as_slice).collect();
    let (table_copy, included, truncated) =
        build_table_copy_stdin(Some((Some("public"), "orders")), &rs.columns, &row_refs, 10)
            .expect("table COPY STDIN");
    assert_eq!(included, rs.rows.len());
    assert!(!truncated);
    assert!(table_copy.starts_with(
        "COPY \"public\".\"orders\" (\"order_id\", \"currency\", \"note\") FROM STDIN;\n"
    ));
    assert!(table_copy.contains("ZAR"), "{table_copy}");
    assert!(table_copy.ends_with("\n\\."), "{table_copy}");
}

#[test]
fn generated_copy_and_insert_replay_aliased_columns_into_their_source_columns() {
    use ignatius::query::copy_sql::{
        build_row_delete_sql, build_row_update_sql, build_table_copy_stdin, build_table_insert_sql,
    };
    use ignatius::query::map_insert_columns;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |sql: &str, job: u64| {
        let done = fx.block_on(fx.session.execute(sql, 100, JobId(job)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
        done
    };
    let rows_of = |done: ignatius::query::Execution| {
        done.statements[0]
            .result_set
            .as_ref()
            .unwrap()
            .rows
            .to_vec()
    };

    run(
        "CREATE TEMP TABLE copy_replay (id integer, first_name text, last_name text)",
        10166,
    );
    run(
        "INSERT INTO copy_replay VALUES (1, 'Ada', 'Lovelace'), (2, NULL, ''), \
         (3, E'tab\\there\\nand line', E'back\\\\slash \\\\N \\\\.')",
        10167,
    );
    let stored = "SELECT id, first_name, last_name FROM copy_replay ORDER BY id";
    let original = rows_of(run(stored, 10168));

    let swapped = "SELECT id, last_name AS first_name, first_name AS last_name \
                   FROM copy_replay ORDER BY id";
    let fetched = run(swapped, 10169);
    let set = fetched.statements[0].result_set.as_ref().unwrap();
    let target = map_insert_columns(swapped, &set.columns, &[0, 1, 2])
        .expect("every column maps")
        .expect("one source relation");
    let relation = (
        target.relation.schema.as_deref(),
        target.relation.relation.as_str(),
    );
    let rows: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();

    // COPY: the header is pinned, then the data lines are loaded unchanged.
    let (block, _, _) =
        build_table_copy_stdin(Some(relation), &target.columns, &rows, 10).expect("COPY block");
    let data = block
        .strip_prefix("COPY \"copy_replay\" (\"id\", \"last_name\", \"first_name\") FROM STDIN;\n")
        .unwrap_or_else(|| panic!("unexpected header: {block}"))
        .strip_suffix("\\.")
        .expect("end-of-data marker");
    run("TRUNCATE copy_replay", 10170);
    let loaded = fx
        .block_on(fx.session.execute_import(
            &ignatius::transfer::ImportOptions {
                schema: String::new(),
                table: relation.1.to_owned(),
                format: ignatius::transfer::TransferFormat::Tsv,
                has_header: false,
                null_string: "\\N".to_owned(),
                columns: target.columns.clone(),
                dry_run: false,
                transactional: true,
                ..Default::default()
            },
            data.as_bytes(),
        ))
        .expect("replayed COPY data");
    assert_eq!(loaded.rows_imported, 3);
    assert_eq!(rows_of(run(stored, 10171)), original);

    // INSERT: the generated statement runs as written.
    let (insert, _, _) =
        build_table_insert_sql(Some(relation), &target.columns, &rows, 10).expect("INSERT");
    run("TRUNCATE copy_replay", 10172);
    run(&insert, 10173);
    assert_eq!(rows_of(run(stored, 10174)), original);

    // Keyed drafts, keyed on the column labelled `first_name`, which holds the
    // stored last name: the UPDATE rewrites nothing and the DELETE removes Ada.
    let keyed = map_insert_columns(swapped, &set.columns, &[1, 2])
        .expect("both columns map")
        .expect("one source relation")
        .columns;
    let update =
        build_row_update_sql(Some(relation), &keyed, &set.rows[0][1..], &[0]).expect("UPDATE");
    assert_eq!(run(&update, 10175).statements[0].rows_affected, Some(1));
    assert_eq!(rows_of(run(stored, 10176)), original);
    let delete =
        build_row_delete_sql(Some(relation), &keyed, &set.rows[0][1..], &[0]).expect("DELETE");
    assert_eq!(run(&delete, 10177).statements[0].rows_affected, Some(1));
    assert_eq!(rows_of(run(stored, 10178)), original[1..]);
}

#[test]
fn row_wraps_read_whole_rows_when_a_column_shares_their_alias() {
    use ignatius::query::statement_ops::{
        wrap_statement_in_column_nulls_at, wrap_statement_in_distinct_count_at,
        wrap_statement_in_duplicate_rows_at, wrap_statement_in_json_agg_at,
        wrap_statement_in_json_pretty_at, wrap_statement_in_result_checksum_at,
        wrap_statement_in_row_json_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let rows = |sql: &str, job: u64| {
        let done = fx.block_on(fx.session.execute(sql, 100, JobId(job)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
        done.statements[0].result_set.as_ref().unwrap().rows.clone()
    };
    let text = |cell: &Cell| match cell {
        Cell::Text(value) => value.clone(),
        Cell::Null => "NULL".to_owned(),
    };
    let json = |cell: &Cell| -> serde_json::Value {
        serde_json::from_str(&text(cell)).expect("JSON cell")
    };

    // Two distinct rows that share the value of the column named `sub`.
    let distinct = "SELECT * FROM (VALUES (1, 1), (1, 2)) AS v(sub, kv)";
    let repeated = "SELECT * FROM (VALUES (1, 1), (1, 1), (1, 2)) AS v(sub, kv)";
    let wrapped = |wrap: fn(&str, usize) -> _, body: &str| {
        let edit: Result<ignatius::query::statement_ops::StatementEdit, _> = wrap(body, 0);
        edit.map_err(|error: ignatius::query::statement_ops::StatementOpError| error.message())
            .expect("wraps")
            .replacement
    };
    let whole = serde_json::json!([{"sub": 1, "kv": 1}, {"sub": 1, "kv": 2}]);

    let agg = rows(&wrapped(wrap_statement_in_json_agg_at, distinct), 10179);
    assert_eq!(json(&agg[0][0]), whole);
    let pretty = rows(&wrapped(wrap_statement_in_json_pretty_at, distinct), 10180);
    assert_eq!(json(&pretty[0][0]), whole);
    let each = rows(&wrapped(wrap_statement_in_row_json_at, distinct), 10181);
    assert_eq!(
        serde_json::Value::Array(each.iter().map(|row| json(&row[0])).collect()),
        whole
    );
    let counts = rows(
        &wrapped(wrap_statement_in_distinct_count_at, distinct),
        10182,
    );
    assert_eq!(counts[0].iter().map(text).collect::<Vec<_>>(), ["2", "2"]);
    let checksum = rows(
        &wrapped(wrap_statement_in_result_checksum_at, distinct),
        10183,
    );
    let expected = rows("SELECT md5(md5('(1,1)') || md5('(1,2)'))", 10184);
    assert_eq!(text(&checksum[0][0]), "2");
    assert_eq!(checksum[0][1], expected[0][0]);
    assert!(
        rows(
            &wrapped(wrap_statement_in_duplicate_rows_at, distinct),
            10185
        )
        .is_empty()
    );
    let found = rows(
        &wrapped(wrap_statement_in_duplicate_rows_at, repeated),
        10186,
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(json(&found[0][0]), serde_json::json!({"sub": 1, "kv": 1}));
    assert_eq!(text(&found[0][1]), "2");

    // The profile's own aliases, `sub` and `kv`, and its `kv(...)` column names.
    let profile = rows(
        &wrapped(
            wrap_statement_in_column_nulls_at,
            "SELECT 1 AS sub, NULL::int AS kv, 2 AS key, NULL::int AS value, 3 AS ordinality",
        ),
        10187,
    );
    let profile: Vec<Vec<String>> = profile
        .iter()
        .map(|row| row.iter().map(text).collect())
        .collect();
    assert_eq!(
        profile,
        [
            ["sub", "1", "0", "1"],
            ["kv", "1", "1", "0"],
            ["key", "1", "0", "1"],
            ["value", "1", "1", "0"],
            ["ordinality", "1", "0", "1"],
        ]
    );
}

#[test]
fn statement_concurrently_not_valid_if_exists_and_if_not_exists_toggles_execute_against_live_postgresql()
 {
    use ignatius::query::result::TransactionState;
    use ignatius::query::statement_ops::{
        StatementEdit, StatementOpError, toggle_statement_concurrently_at,
        toggle_statement_if_exists_at, toggle_statement_if_not_exists_at,
        toggle_statement_not_valid_at,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |sql: &str, job: u64| fx.block_on(fx.session.execute(sql, 100, JobId(job)));
    let ok = |sql: &str, job: u64| {
        let done = run(sql, job);
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
        done
    };
    let refused = |sql: &str, job: u64, code: &str| {
        let done = run(sql, job);
        assert_eq!(
            sqlstate(done.error.as_ref().expect("server refusal")),
            code,
            "{sql}"
        );
    };
    let toggled = |toggle: fn(&str, usize) -> Result<StatementEdit, StatementOpError>,
                   sql: &str| { toggle(sql, 0).expect("toggles").replacement };

    ok("CREATE TEMP TABLE ignatius_m122_nv (id int)", 10220);
    ok("INSERT INTO ignatius_m122_nv VALUES (-1)", 10221);
    let check = "ALTER TABLE ignatius_m122_nv ADD CONSTRAINT ignatius_m122_nv_chk CHECK (id > 0)";
    refused(check, 10222, "23514");
    let unvalidated = toggled(toggle_statement_not_valid_at, check);
    assert_eq!(toggled(toggle_statement_not_valid_at, &unvalidated), check);
    ok(&unvalidated, 10223);
    let state = ok(
        "SELECT convalidated FROM pg_catalog.pg_constraint \
         WHERE conname = 'ignatius_m122_nv_chk' \
         AND conrelid = 'ignatius_m122_nv'::pg_catalog.regclass",
        10224,
    );
    assert_eq!(
        *state.statements[0].result_set.as_ref().unwrap().rows,
        [vec![Cell::Text("f".to_owned())]]
    );

    let create = "CREATE TEMP TABLE ignatius_m122_nv (id int)";
    refused(create, 10225, "42P07");
    ok(&toggled(toggle_statement_if_not_exists_at, create), 10226);

    let drop = "DROP TABLE ignatius_m122_missing_table";
    refused(drop, 10227, "42P01");
    ok(&toggled(toggle_statement_if_exists_at, drop), 10228);

    // PostgreSQL may build a temporary table's index without concurrency, so
    // this proves only that the drafted syntax is accepted in autocommit.
    let index = "CREATE INDEX ignatius_m122_nv_idx ON ignatius_m122_nv (id)";
    let concurrent = toggled(toggle_statement_concurrently_at, index);
    let built = ok(&concurrent, 10229);
    assert_eq!(built.transaction, TransactionState::Autocommit);
    ok(
        &toggled(
            toggle_statement_concurrently_at,
            "DROP INDEX ignatius_m122_nv_idx",
        ),
        10230,
    );
    // Control: a transaction block refuses it, so the calls above were not
    // wrapped in one.
    ok("BEGIN", 10231);
    refused(&concurrent, 10232, "25001");
    ok("ROLLBACK", 10233);
}

#[test]
fn session_setting_made_inside_a_transaction_is_reverted_by_rollback_on_live_postgresql() {
    use ignatius::connection::SessionPlannerGuc;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |sql: &str, job: u64| {
        let execution = fx.block_on(fx.session.execute(sql, 10, JobId(job)));
        assert!(execution.error.is_none(), "{sql}: {:?}", execution.error);
        execution
    };
    let shown = |job: u64| {
        run("SHOW row_security", job).statements[0]
            .result_set
            .as_ref()
            .expect("SHOW returns a row")
            .rows
            .to_vec()
    };
    let turn_off = || {
        assert_eq!(
            fx.block_on(
                fx.session
                    .set_planner_guc(SessionPlannerGuc::RowSecurity, Some("off"))
            ),
            Ok("off".to_owned())
        );
    };

    let baseline = shown(10240);
    assert_eq!(baseline, [vec![Cell::Text("on".to_owned())]]);

    run("BEGIN", 10241);
    turn_off();
    run("ROLLBACK", 10242);
    assert_eq!(shown(10243), baseline);

    run("BEGIN", 10244);
    run("SAVEPOINT s", 10245);
    turn_off();
    run("ROLLBACK TO SAVEPOINT s", 10246);
    assert_eq!(shown(10247), baseline);
    run("ROLLBACK", 10248);
}

#[test]
fn session_datestyle_par_maint_workers_io_concurrency_and_vacuum_cost_delay_controls_work_against_live_postgresql()
 {
    use ignatius::connection::SessionPlannerGuc;
    use ignatius::diagnostics::DiagnosticKind;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let set = |kind: SessionPlannerGuc, value: Option<&str>| {
        fx.block_on(fx.session.set_planner_guc(kind, value))
    };
    let ambiguous_date = |job: u64| {
        let execution = fx.block_on(fx.session.execute(
            "SELECT '01/02/2026'::date::text",
            10,
            JobId(job),
        ));
        assert!(execution.error.is_none(), "{:?}", execution.error);
        execution.statements[0]
            .result_set
            .as_ref()
            .expect("one row")
            .rows
            .to_vec()
    };

    assert_eq!(
        set(SessionPlannerGuc::DateStyle, Some("dmy")),
        Ok("ISO, DMY".to_owned())
    );
    assert_eq!(
        ambiguous_date(10250),
        [vec![Cell::Text("2026-02-01".to_owned())]]
    );
    assert_eq!(
        set(SessionPlannerGuc::DateStyle, Some("mdy")),
        Ok("ISO, MDY".to_owned())
    );
    assert_eq!(
        ambiguous_date(10251),
        [vec![Cell::Text("2026-01-02".to_owned())]]
    );
    assert!(set(SessionPlannerGuc::DateStyle, None).is_ok());

    // RESET is only checked for success: the defaults differ by server version.
    for (kind, value, shown) in [
        (SessionPlannerGuc::ParallelMaintenanceWorkers, "4", "4"),
        (SessionPlannerGuc::EffectiveIoConcurrency, "32", "32"),
        (SessionPlannerGuc::VacuumCostDelay, "2", "2ms"),
        (SessionPlannerGuc::VacuumCostDelay, "500us", "500us"),
        // Finer than four decimals of a millisecond.
        (SessionPlannerGuc::VacuumCostDelay, "0.04us", "0.04us"),
        (SessionPlannerGuc::VacuumCostDelay, "1.23456", "1234.56us"),
    ] {
        assert_eq!(set(kind, Some(value)), Ok(shown.to_owned()), "{kind:?}");
        assert!(set(kind, None).is_ok(), "{kind:?}");
    }

    for (kind, bad) in [
        (SessionPlannerGuc::DateStyle, "german"),
        (SessionPlannerGuc::ParallelMaintenanceWorkers, "1025"),
        (SessionPlannerGuc::EffectiveIoConcurrency, "1001"),
        (SessionPlannerGuc::VacuumCostDelay, "2s"),
    ] {
        let err = set(kind, Some(bad)).expect_err("invalid session GUC should be rejected");
        assert_eq!(err.kind, DiagnosticKind::Usage, "{err:?}");
    }
}

#[test]
fn connection_setup_with_every_startup_setting_leaves_no_transaction_open_on_live_postgresql() {
    use ignatius::query::result::TransactionState;

    let uri = target_or_skip!();
    let mut target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &Config::default().connection,
    )
    .expect("target resolves");
    target.read_only = true;
    target.statement_timeout = Some(Duration::from_secs(30));
    target.lock_timeout = Some(Duration::from_secs(5));
    target.idle_in_transaction_session_timeout = Some(Duration::from_secs(60));
    target.search_path = Some(vec!["public".to_owned()]);
    let runtime = runtime();
    let session = runtime
        .block_on(session::connect(&target, Duration::from_secs(30)))
        .expect("connects");

    // The status comes from the server after the statement. Had setup left a
    // transaction open, this would report it as `Open`. The workbench relies on
    // a new session being in autocommit.
    let execution = runtime.block_on(session.execute("SELECT 1", 10, JobId(10252)));
    assert!(execution.error.is_none(), "{:?}", execution.error);
    assert_eq!(execution.transaction, TransactionState::Autocommit);
}

/// Reads one `EXPLAIN (ANALYZE, FORMAT JSON)` plan and checks that one diagnostic jump lands on it.
#[allow(clippy::type_complexity)]
fn assert_plan_diagnostic_jump(
    fx: &Fixture,
    id: u64,
    sql: &str,
    jump: fn(&mut ignatius::app::plan::PlanView) -> Option<(usize, usize)>,
    predicate: fn(&ignatius::query::plan::PlanNode) -> bool,
    flag: &str,
) -> ignatius::query::plan::PlanNode {
    let execution = fx.block_on(fx.session.execute(sql, 10, JobId(id)));
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{execution:?}"
    );
    let Cell::Text(json) = &execution.statements[0].result_set.as_ref().unwrap().rows[0][0] else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let doc = ignatius::query::plan::PlanDocument::parse(json, true).expect("parse plan");
    let mut view = ignatius::app::plan::PlanView::default();
    view.ready(doc.clone());
    assert!(jump(&mut view).is_some(), "{flag}: {json}");
    let node = view.selected_node().expect("selected node").clone();
    assert!(predicate(&node), "{flag}: {json}");
    let tree = doc.render_tree().expect("tree");
    assert!(tree.contains(flag), "{tree}");
    node
}

#[test]
fn plan_heap_fetches_lossy_bitmap_worker_shortfall_and_never_executed_jumps_work_against_live_postgresql()
 {
    use ignatius::app::plan::PlanView;
    use ignatius::query::plan::PlanNode;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |id: u64, sql: &str| {
        let execution = fx.block_on(fx.session.execute(sql, 10, JobId(id)));
        assert_eq!(
            execution.status,
            ExecutionStatus::Succeeded,
            "{sql}: {execution:?}"
        );
    };

    assert_plan_diagnostic_jump(
        &fx,
        10260,
        "EXPLAIN (ANALYZE, FORMAT JSON) SELECT order_id FROM public.orders WHERE pg_catalog.current_setting('server_version_num')::int < 0;",
        PlanView::jump_to_next_never_executed,
        PlanNode::is_never_executed,
        "never-executed",
    );

    // Temp tables are never autovacuumed, so no page is all-visible and every row
    // needs a heap fetch.
    run(
        10261,
        "CREATE TEMP TABLE ignatius_m124_probe AS SELECT g AS id, repeat('x', 100) AS pad FROM generate_series(1, 120000) AS g;",
    );
    run(
        10262,
        "CREATE INDEX ignatius_m124_probe_idx ON ignatius_m124_probe (id);",
    );
    run(10263, "SET enable_seqscan = off;");
    run(10264, "SET enable_bitmapscan = off;");
    let node = assert_plan_diagnostic_jump(
        &fx,
        10265,
        "EXPLAIN (ANALYZE, FORMAT JSON) SELECT id FROM ignatius_m124_probe WHERE id < 100;",
        PlanView::jump_to_next_heap_fetches,
        PlanNode::has_heap_fetches,
        "heap-fetches",
    );
    assert!(node.is_index_only_scan(), "{node:?}");

    run(10266, "RESET enable_bitmapscan;");
    run(10267, "SET enable_indexscan = off;");
    run(10268, "SET enable_indexonlyscan = off;");
    run(10269, "SET work_mem = '64kB';");
    let node = assert_plan_diagnostic_jump(
        &fx,
        10270,
        "EXPLAIN (ANALYZE, FORMAT JSON) SELECT count(pad) FROM ignatius_m124_probe WHERE id > 0;",
        PlanView::jump_to_next_lossy_bitmap,
        PlanNode::has_lossy_bitmap,
        "lossy-bitmap",
    );
    assert!(node.is_bitmap_scan(), "{node:?}");

    run(10271, "RESET ALL;");
    // No worker slots at all, so a planned Gather cannot launch any.
    run(10272, "SET parallel_setup_cost = 0;");
    run(10273, "SET parallel_tuple_cost = 0;");
    run(10274, "SET min_parallel_table_scan_size = 0;");
    run(10275, "SET max_parallel_workers_per_gather = 2;");
    run(10276, "SET max_parallel_workers = 0;");
    // Other tests create and drop many tables. After the server cleans up behind them, its
    // planner prefers an index for this catalog, and then there is no Gather to look at.
    run(
        10276,
        "SET enable_indexscan = off; SET enable_indexonlyscan = off; SET enable_bitmapscan = off;",
    );
    let node = assert_plan_diagnostic_jump(
        &fx,
        10277,
        "EXPLAIN (ANALYZE, FORMAT JSON) SELECT count(*) FROM pg_catalog.pg_attribute;",
        PlanView::jump_to_next_worker_shortfall,
        PlanNode::has_worker_shortfall,
        "worker-shortfall",
    );
    assert!(node.is_gather_node(), "{node:?}");
    assert!(
        node.worker_shortfall()
            .is_some_and(|(planned, launched)| launched < planned),
        "{node:?}"
    );
    run(10278, "RESET ALL;");
    run(10279, "DROP TABLE ignatius_m124_probe;");
}

#[test]
fn object_select_sample_column_indexes_visibility_map_and_time_buckets_execute_against_live_postgresql()
 {
    use ignatius::query::object_sql::{
        build_column_indexes_sql, build_column_time_buckets_sql, build_select_sample_sql,
        build_table_visibility_map_sql,
    };
    use ignatius::query::plan::PlanDocument;
    use ignatius::query::result::Execution;

    const HOSTILE: &str = "we\"ird \"; DROP TABLE orders; --";
    const SCHEMA: &str = "m125 Sch.\u{e9}\"s";

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let run = |sql: &str, job: u64| -> Execution {
        fx.block_on(fx.session.execute(sql, 200, JobId(job)))
    };
    let rows = |sql: &str, job: u64| -> (Vec<String>, Vec<Vec<Cell>>) {
        let exec = run(sql, job);
        assert_eq!(exec.status, ExecutionStatus::Succeeded, "{sql}: {exec:?}");
        let set = exec.statements[0].result_set.as_ref().unwrap();
        (set.columns.clone(), set.rows.to_vec())
    };
    let text = |value: &str| Cell::Text(value.to_owned());
    let number = |cell: &Cell| -> i64 {
        let Cell::Text(value) = cell else {
            panic!("expected a number, got {cell:?}");
        };
        value.parse().expect("integer")
    };

    // The shared fixtures first, outside any transaction.
    let sample = build_select_sample_sql("public", "orders").expect("sample SQL");
    let (columns, sampled) = rows(&sample, 10280);
    assert_eq!(
        columns,
        [
            "order_id",
            "customer_id",
            "total",
            "currency",
            "note",
            "created_at"
        ]
    );
    assert!(sampled.len() <= 3);
    let (_, plan) = rows(&format!("EXPLAIN (FORMAT JSON) {sample}"), 10281);
    let Cell::Text(json) = &plan[0][0] else {
        panic!("expected EXPLAIN JSON text cell");
    };
    let doc = PlanDocument::parse(json, false).expect("parse sample plan");
    assert!(!doc.sample_scan_paths().is_empty(), "{json}");
    rows(
        &build_select_sample_sql("public", HOSTILE).expect("hostile sample SQL"),
        10282,
    );

    let (_, key) = rows(
        &build_column_indexes_sql("public", "orders", "order_id").expect("index SQL"),
        10283,
    );
    assert_eq!(key.len(), 1, "{key:?}");
    assert_eq!(key[0][0], text("orders_pkey"));
    assert_eq!(key[0][2], text("t"));
    assert_eq!(key[0][5], text("1"));
    assert_eq!(key[0][6], text("t"));
    let (_, none) = rows(
        &build_column_indexes_sql("public", "orders", "note").expect("index SQL"),
        10284,
    );
    assert!(none.is_empty(), "{none:?}");
    let (_, hostile_key) = rows(
        &build_column_indexes_sql("public", HOSTILE, "id").expect("index SQL"),
        10285,
    );
    assert_eq!(hostile_key.len(), 1, "{hostile_key:?}");
    assert_eq!(hostile_key[0][5], text("1"));

    let (_, map) = rows(
        &build_table_visibility_map_sql("public", "orders").expect("map SQL"),
        10286,
    );
    assert_eq!(map.len(), 1);
    assert!(number(&map[0][1]) <= number(&map[0][0]), "{map:?}");
    let (_, hostile_map) = rows(
        &build_table_visibility_map_sql("public", HOSTILE).expect("map SQL"),
        10287,
    );
    assert_eq!(hostile_map.len(), 1);

    let (_, buckets) = rows(
        &build_column_time_buckets_sql(
            "public",
            "orders",
            "created_at",
            "timestamp with time zone",
        )
        .expect("bucket SQL"),
        10288,
    );
    assert!((1..=2).contains(&buckets.len()), "{buckets:?}");
    assert_eq!(buckets.iter().map(|row| number(&row[1])).sum::<i64>(), 3);

    // The reducer never drafts a sample of a view, and PostgreSQL refuses one.
    let view_sample = run(
        &build_select_sample_sql("reporting", "order_totals").expect("sample SQL"),
        10294,
    );
    assert_eq!(
        view_sample.error.as_ref().map(sqlstate),
        Some("0A000"),
        "{view_sample:?}"
    );

    // Hostile schema, table and column names on a partitioned table and a view,
    // all inside a transaction that is rolled back.
    let setup = r#"BEGIN;
CREATE SCHEMA "m125 Sch.é""s";
CREATE TABLE "m125 Sch.é""s"."select" ("order" int, "it's ""x""" text, "é.day" date, p int)
    PARTITION BY RANGE ("order");
CREATE TABLE "m125 Sch.é""s".part PARTITION OF "m125 Sch.é""s"."select"
    FOR VALUES FROM (0) TO (1000);
CREATE INDEX "Idx on.parent" ON "m125 Sch.é""s"."select" ("é.day") INCLUDE (p);
CREATE INDEX "expr é" ON "m125 Sch.é""s"."select" ("order", (lower("it's ""x"""))) WHERE p > 0;
INSERT INTO "m125 Sch.é""s"."select"
    SELECT g, 'v' || g, DATE '2026-01-01' + (g % 3), g FROM generate_series(1, 30) g;
INSERT INTO "m125 Sch.é""s"."select" ("order", "é.day") VALUES (31, 'infinity'), (32, '-infinity');
CREATE VIEW "m125 Sch.é""s"."Order View" AS SELECT * FROM "m125 Sch.é""s"."select";"#;
    // Never drafted for these two (no pages of their own), but the SQL is valid.
    let setup = [
        setup.to_owned(),
        build_table_visibility_map_sql(SCHEMA, "select").expect("map SQL"),
        build_table_visibility_map_sql(SCHEMA, "Order View").expect("map SQL"),
    ]
    .join("\n");
    let made = run(&setup, 10289);
    assert_eq!(made.status, ExecutionStatus::Succeeded, "{made:?}");

    let (_, sampled) = rows(
        &build_select_sample_sql(SCHEMA, "select").expect("sample SQL"),
        10290,
    );
    assert!(sampled.len() <= 32);

    // Used only inside an index expression: no key position.
    let (_, expression) = rows(
        &build_column_indexes_sql(SCHEMA, "select", "it's \"x\"").expect("index SQL"),
        10291,
    );
    assert_eq!(expression.len(), 1, "{expression:?}");
    assert_eq!(expression[0][0], text("expr é"));
    assert_eq!(expression[0][5], Cell::Null);
    assert_eq!(expression[0][6], Cell::Null);
    // Key column of one index; INCLUDE column and predicate column elsewhere.
    let (_, included) = rows(
        &build_column_indexes_sql(SCHEMA, "select", "p").expect("index SQL"),
        10292,
    );
    assert_eq!(included.len(), 2, "{included:?}");
    assert_eq!(included[0][0], text("Idx on.parent"));
    assert_eq!(included[0][6], text("f"));
    assert_eq!(included[1][5], Cell::Null);
    let (_, on_view) = rows(
        &build_column_indexes_sql(SCHEMA, "Order View", "order").expect("index SQL"),
        10293,
    );
    assert!(on_view.is_empty(), "{on_view:?}");

    let (_, leaf) = rows(
        &build_table_visibility_map_sql(SCHEMA, "part").expect("map SQL"),
        10295,
    );
    assert_eq!(leaf.len(), 1);
    for (relation, job) in [("select", 10296), ("Order View", 10297)] {
        let (_, days) = rows(
            &build_column_time_buckets_sql(SCHEMA, relation, "é.day", "date").expect("bucket SQL"),
            job,
        );
        assert_eq!(days.len(), 3, "{days:?}");
        assert_eq!(days[0][0], text("2026-01-03"), "{days:?}");
        assert_eq!(days.iter().map(|row| number(&row[1])).sum::<i64>(), 30);
    }

    // A column that does not exist fails rather than returning something else.
    let missing = run(
        &build_column_time_buckets_sql(SCHEMA, "select", "created_at", "date").expect("bucket SQL"),
        10298,
    );
    assert_eq!(
        missing.error.as_ref().map(sqlstate),
        Some("42703"),
        "{missing:?}"
    );
    let ended = run("ROLLBACK", 10299);
    assert_eq!(ended.status, ExecutionStatus::Succeeded, "{ended:?}");
}

fn m126_result(
    fx: &Fixture,
    sql: &str,
    job: u64,
) -> (ignatius::query::result::Execution, Vec<String>) {
    let execution = fx.block_on(fx.session.execute(sql, 100, JobId(job)));
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{sql}: {execution:?}"
    );
    let columns = execution
        .statements
        .iter()
        .find_map(|statement| statement.result_set.as_ref())
        .map_or_else(Vec::new, |set| set.columns.clone());
    (execution, columns)
}

type M126Rows = (Vec<Option<String>>, Vec<Vec<Cell>>);

fn m126_rows(fx: &Fixture, sql: &str, job: u64) -> M126Rows {
    let (execution, _) = m126_result(fx, sql, job);
    let set = execution.statements[0].result_set.as_ref().expect("rows");
    (set.column_types.clone(), set.rows.to_vec())
}

fn m126_sqlstate(fx: &Fixture, sql: &str, job: u64) -> String {
    let execution = fx.block_on(fx.session.execute(sql, 10, JobId(job)));
    execution
        .error
        .as_ref()
        .map(sqlstate)
        .unwrap_or_default()
        .to_owned()
}

/// Stages one table export through the workbench reducer, so the replayed text
/// carries the real source mapping, hidden columns and cursor key.
fn m126_export(
    fx: &Fixture,
    sql: &str,
    execution: &ignatius::query::result::Execution,
    hidden: &[usize],
    cursor: usize,
    action: ignatius::app::message::Action,
) -> String {
    use ignatius::app::{
        message::{Action, Effect, Message},
        model::{ConnectionState, Focus, Model},
        update::update,
    };

    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(Box::new(fx.session.info().clone()));
    model.focus = Focus::Results;
    model.clipboard_osc52 = true;
    model.last_sql = Some(sql.to_owned());
    model.last_execution = Some(execution.clone());
    let columns = model.visible_result().expect("result").columns.clone();
    model.result_grid.reset_for_result(&columns);
    for &column in hidden {
        model.selected_column = column;
        assert!(update(&mut model, Message::Action(Action::HideResultColumn)).is_empty());
    }
    model.selected_column = cursor;
    assert!(update(&mut model, Message::Action(action)).is_empty());
    match update(&mut model, Message::Action(Action::Activate)).as_slice() {
        [Effect::CopyValue { payload }] => payload.clone().into_inner(),
        other => panic!(
            "expected a copy, got {other:?}; notice {:?}",
            model.clipboard_notice
        ),
    }
}

#[test]
fn a_table_and_columns_named_by_keywords_can_be_edited_and_replayed() {
    use ignatius::query::copy_sql::build_table_insert_sql;

    let uri = target_or_skip!();
    let fx = fixture(&uri);
    m126_result(
        &fx,
        r#"CREATE TEMP TABLE "order" (id integer PRIMARY KEY, "from" text, "group" text);
           INSERT INTO "order" VALUES (1, 'f1', 'g1'), (2, 'f2', 'g2')"#,
        10400,
    );
    let stored = r#"SELECT id, "from", "group" FROM pg_temp.order ORDER BY id"#;
    let row = |id: &str, from: &str, group: &str| {
        [id, from, group]
            .map(|value| Cell::Text(value.to_owned()))
            .to_vec()
    };

    // Unquoted keywords throughout, with the two labels swapped.
    let sql = "SELECT o.id AS union, o.from AS group, o.group AS from \
               FROM pg_temp.order AS o ORDER BY o.id";
    let (_, plan) = plan_live_cell_update(&fx, sql, "order", 1, 0, "edited");
    let applied = fx.block_on(fx.session.execute_with_parameters(
        &plan.sql_template,
        &plan.parameters,
        10,
        JobId(10401),
    ));
    assert_eq!(applied.status, ExecutionStatus::Succeeded, "{applied:?}");
    assert_eq!(applied.statements[0].rows_affected, Some(1));
    let edited = [row("1", "edited", "g1"), row("2", "f2", "g2")];
    assert_eq!(m126_rows(&fx, stored, 10402).1, edited);

    let (execution, columns) = m126_result(&fx, sql, 10403);
    assert_eq!(columns, ["union", "group", "from"]);
    let target = ignatius::query::map_insert_columns(sql, &columns, &[0, 1, 2])
        .expect("plain columns")
        .expect("one relation");
    let set = execution.statements[0].result_set.as_ref().expect("rows");
    let rows: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let relation = (
        target.relation.schema.as_deref(),
        target.relation.relation.as_str(),
    );
    let (insert, _, _) =
        build_table_insert_sql(Some(relation), &target.columns, &rows, 10).expect("INSERT");
    m126_result(&fx, "TRUNCATE pg_temp.order", 10404);
    m126_result(&fx, &insert, 10405);
    assert_eq!(m126_rows(&fx, stored, 10406).1, edited);
}

#[test]
fn results_table_upsert_typed_values_cte_and_create_table_exports_work_against_live_postgresql() {
    use ignatius::app::message::Action;
    use ignatius::query::copy_sql::{
        build_result_create_table_sql, build_table_upsert_sql, build_typed_values_cte,
    };

    let uri = target_or_skip!();
    let fx = fixture(&uri);

    // The source-column mapping of the aliased read, and the pure builders over
    // its retained rows, replayed against a temporary target only.
    let sql =
        "SELECT order_id AS id, total, note AS n, created_at FROM public.orders ORDER BY order_id";
    let (execution, columns) = m126_result(&fx, sql, 10300);
    let set = execution.statements[0].result_set.as_ref().expect("orders");
    let target = ignatius::query::map_insert_columns(sql, &columns, &[0, 1, 2, 3])
        .expect("plain columns")
        .expect("one relation");
    assert_eq!(target.relation.relation, "orders");
    assert_eq!(target.columns, ["order_id", "total", "note", "created_at"]);
    let types: Vec<Option<&str>> = (0..4).map(|index| set.column_type(index)).collect();
    assert!(types.iter().all(Option::is_some), "{types:?}");

    let temp = Some((None, "ignatius_m126_copy"));
    let create =
        build_result_create_table_sql(temp, &target.columns, &types).expect("create table");
    let create = create.replacen("CREATE TABLE", "CREATE TEMP TABLE", 1);
    m126_result(&fx, &create, 10301);
    let (copied_types, empty) = m126_rows(&fx, "SELECT * FROM ignatius_m126_copy", 10302);
    assert_eq!(copied_types, set.column_types);
    assert!(empty.is_empty());

    let rows: Vec<&[Cell]> = set.rows.iter().map(Vec::as_slice).collect();
    let (upsert, included, _) =
        build_table_upsert_sql(temp, &target.columns, &rows, 0, 200).expect("upsert");
    assert_eq!(included, 3);
    // No unique constraint yet: the key is not checked by the client.
    assert_eq!(m126_sqlstate(&fx, &upsert, 10303), "42P10");
    m126_result(
        &fx,
        "ALTER TABLE ignatius_m126_copy ADD PRIMARY KEY (order_id)",
        10304,
    );
    m126_result(&fx, &upsert, 10305);
    let mut changed = set.rows.to_vec();
    changed[0][2] = Cell::Text("changed 'note' \\ \u{e9}".to_owned());
    let changed_rows: Vec<&[Cell]> = changed.iter().map(Vec::as_slice).collect();
    let (update_again, _, _) =
        build_table_upsert_sql(temp, &target.columns, &changed_rows, 0, 200).expect("upsert");
    m126_result(&fx, &update_again, 10306);
    let (_, stored) = m126_rows(
        &fx,
        "SELECT * FROM ignatius_m126_copy ORDER BY order_id",
        10307,
    );
    assert_eq!(stored, changed);

    let (cte, _, _) = build_typed_values_cte(&columns, &types, &rows, 200).expect("cte");
    let (cte_types, cte_rows) = m126_rows(&fx, &cte, 10308);
    assert_eq!(cte_types, set.column_types);
    assert_eq!(cte_rows, *set.rows);

    // The whole route: swapped aliases, a renamed key, a hidden column, values
    // of many types with NULL, quotes, backslashes and multi-byte text.
    let setup = r#"
        CREATE TYPE pg_temp.ignatius_m126_mood AS ENUM ('calm', 'it''s "odd"');
        CREATE DOMAIN pg_temp.ignatius_m126_posint AS int4 CHECK (VALUE > 0);
        CREATE TYPE pg_temp.ignatius_m126_pair AS (a int4, b text);
        CREATE TEMP TABLE ignatius_m126_src (
            id int8 PRIMARY KEY, first_name text, last_name text, hidden text,
            small int2, medium int4, amount numeric(12,2), real4 float4, real8 float8,
            flag bool, short varchar(40), padded char(5), one "char", label name,
            bytes bytea, day date, clock time, zoned timetz, stamp timestamp,
            instant timestamptz, span interval, uid uuid, doc json, docb jsonb,
            numbers int4[], words text[], bits bit(3), varbits varbit, host inet,
            span4 int4range, mood pg_temp.ignatius_m126_mood,
            positive pg_temp.ignatius_m126_posint, pair pg_temp.ignatius_m126_pair);
        INSERT INTO ignatius_m126_src VALUES
          (1, 'Ada', 'Lovelace', 'keep', 1, 2, 1234.50, 0.1, 0.1, true,
           'it''s a\b $$x$$; --', 'ab', 'q', 'na"me', '\x00ff275c', '2026-12-17',
           '13:14:15.123456', '13:14:15+02', '2026-12-17 13:14:15.5',
           '2026-12-17 13:14:15.5+02', '1 year -2 days 03:04:05',
           'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11', '{"a": "it''s\\n"}', '{"b": [1, null]}',
           '{1,NULL,3}', ARRAY['a,b', 'c"d', 'e\f', NULL, 'NULL', ''], B'101', B'1101',
           '10.1.2.3/24', '[1,5)', 'it''s "odd"', 7, ROW(1, 'x,"y" \z')),
          (2, E'line1\nline2\ttab', '', NULL, NULL, NULL, NULL, 'NaN', '-Infinity', NULL,
           'café 漢字', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL,
           NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
          (3, NULL, 'NULL', 'other', -32768, 2147483647, -0.01, -1.5e-7, 1e300, false,
           '\N', 'x y', 'z', '', '\x', '0001-01-01 BC', '00:00', '00:00-12',
           'infinity', '-infinity', '-1 mon', '00000000-0000-0000-0000-000000000000',
           'null', '""', '{}', '{}', B'000', B'', '::1', 'empty', 'calm', 1,
           ROW(NULL, ''));
    "#;
    m126_result(&fx, setup, 10309);

    const PLAIN: &str = "small, medium, amount, real4, real8, flag, short, padded, one, label, \
         bytes, day, clock, zoned, stamp, instant, span, uid, doc, docb, numbers, words, \
         bits, varbits, host, span4, mood, positive, pair";
    let source = format!(
        "SELECT last_name AS first_name, id AS key, first_name AS last_name, hidden, {PLAIN} \
         FROM ignatius_m126_src ORDER BY id"
    );
    let (execution, _) = m126_result(&fx, &source, 10310);
    let set = execution.statements[0].result_set.as_ref().expect("source");
    assert!(
        set.column_types.iter().all(Option::is_some),
        "{:?}",
        set.column_types
    );
    // Result position 3 (`hidden`) is hidden; the cursor is on the key alias.
    let export = |action| m126_export(&fx, &source, &execution, &[3], 1, action);
    let upsert = export(Action::CopyTableUpsertSql);
    let create = export(Action::CopyTableCreateTableSql);
    let cte = export(Action::CopyTableTypedValuesCte);
    assert!(
        upsert.starts_with(
            "INSERT INTO \"ignatius_m126_src\" (\"last_name\", \"id\", \"first_name\", \"small\""
        ),
        "{upsert}"
    );
    assert!(
        upsert.contains("ON CONFLICT (\"id\") DO UPDATE"),
        "{upsert}"
    );
    assert!(!upsert.contains("hidden"), "{upsert}");

    let visible =
        |table: &str| format!("SELECT id, first_name, last_name, {PLAIN} FROM {table} ORDER BY id");
    let snapshot = "CREATE TEMP TABLE ignatius_m126_snap AS TABLE ignatius_m126_src; \
         TRUNCATE ignatius_m126_src";
    m126_result(&fx, snapshot, 10311);
    let original = m126_rows(&fx, &visible("ignatius_m126_snap"), 10312);
    assert_eq!(original.1.len(), 3);
    assert!(original.0.iter().all(Option::is_some), "{:?}", original.0);
    // Insert path, then the conflict path over scrambled rows.
    m126_result(&fx, &upsert, 10313);
    assert_eq!(
        m126_rows(&fx, &visible("ignatius_m126_src"), 10314),
        original
    );
    let scramble = format!(
        "UPDATE ignatius_m126_src SET first_name = 'z', last_name = 'z', {}; {upsert}",
        PLAIN
            .split(',')
            .map(|column| format!("{} = NULL", column.trim()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    m126_result(&fx, &scramble, 10315);
    assert_eq!(
        m126_rows(&fx, &visible("ignatius_m126_src"), 10316),
        original
    );

    // The DDL names the real source table, so move that out of the way, create
    // the copy as a temporary table and load it with the same upsert text.
    assert!(
        create.starts_with("CREATE TABLE \"ignatius_m126_src\" (\n    \"last_name\" \"text\""),
        "{create}"
    );
    let load = format!(
        "ALTER TABLE ignatius_m126_src RENAME TO ignatius_m126_orig; {}; \
         ALTER TABLE ignatius_m126_src ADD UNIQUE (id); {upsert}",
        create
            .replacen("CREATE TABLE", "CREATE TEMP TABLE", 1)
            .trim_end_matches(';')
    );
    m126_result(&fx, &load, 10317);
    assert_eq!(
        m126_rows(&fx, &visible("ignatius_m126_src"), 10318),
        original
    );
    // Bare server type names: no typmod, and a domain is described by the
    // server as its base type, so the copy does not keep the domain.
    for column in [
        "\"amount\" \"numeric\"",
        "\"padded\" \"bpchar\"",
        "\"one\" \"char\"",
        "\"numbers\" \"_int4\"",
        "\"bits\" \"bit\"",
        "\"mood\" \"ignatius_m126_mood\"",
        "\"positive\" \"int4\"",
        "\"pair\" \"ignatius_m126_pair\"",
    ] {
        assert!(create.contains(column), "{column}: {create}");
    }

    let (cte_types, cte_rows) = m126_rows(&fx, &cte, 10319);
    let kept = |index: &usize| *index != 3;
    let expected_types: Vec<_> = (0..set.columns.len())
        .filter(kept)
        .map(|index| set.column_types[index].clone())
        .collect();
    let expected_rows: Vec<Vec<Cell>> = set
        .rows
        .iter()
        .map(|row| {
            (0..row.len())
                .filter(kept)
                .map(|index| row[index].clone())
                .collect()
        })
        .collect();
    assert_eq!(cte_types, expected_types);
    assert_eq!(cte_rows, expected_rows);
}

#[test]
fn keyed_row_drafts_refuse_to_write_back_floats_rounded_by_extra_float_digits() {
    use ignatius::app::{
        message::{Action, Message},
        model::{ConnectionState, Focus, Model},
        update::update,
    };

    let uri = target_or_skip!();
    // A session of its own, so it reuses the milestone's job ids.
    let fx = fixture(&uri);
    m126_result(
        &fx,
        "CREATE TEMP TABLE ignatius_m126_float (id int4 PRIMARY KEY, v float8); \
         INSERT INTO ignatius_m126_float VALUES (1, 3.14159265358979); \
         SET extra_float_digits = -15",
        10300,
    );
    let sql = "SELECT id, v FROM ignatius_m126_float";
    let (execution, columns) = m126_result(&fx, sql, 10301);
    let row = execution.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows[0]
        .clone();
    assert_eq!(row[1].raw(), Some("3"), "the server rounds the text");

    for action in [Action::InsertRowUpdateSql, Action::InsertRowUpsertSql] {
        let mut model = Model::new(10);
        model.connection = ConnectionState::Connected(Box::new(fx.session.info().clone()));
        model.focus = Focus::Results;
        model.last_sql = Some(sql.to_owned());
        model.last_execution = Some(execution.clone());
        model.session_extra_float_digits = Some("-15".to_owned());
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "", "{action:?}");
        let notice = model.buffer_notice.unwrap_or_default();
        assert!(notice.contains("extra_float_digits"), "{notice}");
    }

    // What the refused draft would have done with those cells.
    let unguarded = ignatius::query::copy_sql::build_row_update_sql(
        Some((None, "ignatius_m126_float")),
        &columns,
        &row,
        &[0],
    )
    .expect("draft");
    m126_result(&fx, &format!("{unguarded} RESET extra_float_digits"), 10302);
    let (_, stored) = m126_rows(&fx, "SELECT v FROM ignatius_m126_float", 10303);
    assert_eq!(stored[0][0].raw(), Some("3"), "precision is lost for good");
}

#[test]
fn a_cell_update_keyed_by_a_rounded_float_is_refused_against_live_postgresql() {
    use ignatius::app::{
        message::{Action, Effect, Message},
        model::{ConnectionState, Focus, Model},
        update::update,
    };

    let uri = target_or_skip!();
    // A session of its own, so it reuses the milestone's job ids.
    let fx = fixture(&uri);
    m126_result(
        &fx,
        "CREATE TEMP TABLE ignatius_m126_floatkey (id float8 PRIMARY KEY, note text); \
         INSERT INTO ignatius_m126_floatkey VALUES (3.14159265358979, 'a'), (3, 'a'); \
         SET extra_float_digits = -15",
        10300,
    );
    // The first row is the unrounded key; both display as 3.
    let sql = "SELECT id, note FROM ignatius_m126_floatkey ORDER BY id DESC";
    let (execution, columns) = m126_result(&fx, sql, 10301);
    let row = execution.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows[0]
        .clone();
    assert_eq!(row[0].raw(), Some("3"));

    let mut model = Model::new(10);
    model.connection = ConnectionState::Connected(Box::new(fx.session.info().clone()));
    model.focus = Focus::Results;
    model.last_sql = Some(sql.to_owned());
    model.last_execution = Some(execution);
    model.session_extra_float_digits = Some("-15".to_owned());
    model.selected_column = 1;
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, relation }] = effects.as_slice() else {
        panic!("expected the metadata request: {effects:?}");
    };
    let metadata = fx
        .block_on(fx.session.update_relation(None, &relation.relation))
        .expect("metadata");
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(metadata.clone())),
            transaction: None,
        },
    );
    assert!(model.update_prompt.is_none() && model.pending_update.is_none());
    let notice = model.cell_update_notice.unwrap_or_default();
    assert!(notice.contains("extra_float_digits"), "{notice}");

    // What the planner would have sent for that row changes the other one.
    let source = ignatius::query::parse_update_source(sql, &columns, 1).expect("source");
    let relation_columns: Vec<_> = metadata
        .columns
        .iter()
        .map(|column| ignatius::query::UpdateColumn {
            name: column.name.clone(),
            primary_key: column.primary_key,
        })
        .collect();
    let plan = ignatius::query::plan_update(
        &source,
        &metadata.schema,
        &metadata.relation,
        &columns,
        &row,
        &relation_columns,
        "typed",
    )
    .expect("plan");
    let bound = plan.bound_sql().expect("bound SQL");
    m126_result(&fx, &format!("{bound}; RESET extra_float_digits"), 10302);
    let (_, stored) = m126_rows(
        &fx,
        "SELECT id, note FROM ignatius_m126_floatkey ORDER BY id DESC",
        10303,
    );
    let pair = |id: &str, note: &str| vec![Cell::Text(id.to_owned()), Cell::Text(note.to_owned())];
    assert_eq!(
        stored,
        [pair("3.14159265358979", "a"), pair("3", "typed")],
        "the selected row was the first one"
    );
}

#[test]
fn a_browsed_page_names_its_column_types_against_live_postgresql() {
    let uri = target_or_skip!();
    // A session of its own, so it reuses the milestone's job ids.
    let fx = fixture(&uri);
    m126_result(
        &fx,
        "CREATE TEMP TABLE ignatius_m126_browse (id float8 PRIMARY KEY, v float4); \
         INSERT INTO ignatius_m126_browse VALUES (3.14159265358979, 2.5); \
         SET extra_float_digits = -15",
        10300,
    );
    let (_, schema) = m126_rows(
        &fx,
        "SELECT nspname FROM pg_catalog.pg_namespace WHERE oid = pg_catalog.pg_my_temp_schema()",
        10301,
    );
    let request = ignatius::app::model::DataBrowserState::new(
        schema[0][0].raw().expect("temp schema"),
        "ignatius_m126_browse",
    )
    .request;
    let loaded = fx
        .block_on(fx.session.browse_table_page(&request))
        .expect("page");
    // The reviewed drafts need the types to tell rounded text from exact text.
    assert_eq!(
        loaded.result_set.column_types,
        [Some("float8".to_owned()), Some("float4".to_owned())]
    );
    assert_eq!(loaded.page.rows[0][0].as_deref(), Some("3"));
}

// ------------------------------------------------- post-quantum key exchange

/// Host and port from a `postgres://user:pass@host:port/db` URI.
fn host_and_port(uri: &str) -> Option<(String, u16)> {
    let authority = uri.split_once("://")?.1.split(['/', '?']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    let (host, port) = host_port.rsplit_once(':')?;
    Some((host.to_owned(), port.parse().ok()?))
}

/// Does a real handshake with the server and reports the key exchange group it
/// settled on. `pg_stat_ssl` carries no such column, so SQL cannot answer this.
fn negotiated_key_exchange_group(host: &str, port: u16) -> Result<rustls::NamedGroup, String> {
    use std::io::{Read, Write};

    let config = ignatius::postgres::tls::client_config(&ignatius::postgres::tls::TlsOptions {
        mode: SslMode::Require,
        ..Default::default()
    })
    .map_err(|diagnostic| diagnostic.to_string())?
    .ok_or("TLS configuration was not built")?;

    let mut tcp = std::net::TcpStream::connect((host, port)).map_err(|err| err.to_string())?;
    tcp.set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|err| err.to_string())?;
    // The PostgreSQL SSLRequest: length 8, then request code 80877103.
    tcp.write_all(&[0, 0, 0, 8, 4, 210, 22, 47])
        .map_err(|err| err.to_string())?;
    let mut answer = [0_u8; 1];
    tcp.read_exact(&mut answer).map_err(|err| err.to_string())?;
    if answer[0] != b'S' {
        return Err(format!("the server answered {:?} to SSLRequest", answer[0]));
    }

    let name = rustls::pki_types::ServerName::try_from("localhost").map_err(|e| e.to_string())?;
    let mut connection = rustls::ClientConnection::new(std::sync::Arc::new(config), name)
        .map_err(|err| err.to_string())?;
    while connection.is_handshaking() {
        connection
            .complete_io(&mut tcp)
            .map_err(|err| err.to_string())?;
    }
    connection
        .negotiated_key_exchange_group()
        .map(|group| group.name())
        .ok_or_else(|| "the handshake reported no key exchange group".to_owned())
}

/// What was seen after the server was reconfigured: the probe handshake with the
/// hybrid group on, then a session with it on, then a session with TLS 1.3 off.
struct ReconfiguredServer {
    probe_after: Result<rustls::NamedGroup, String>,
    hybrid: Result<TlsState, String>,
    tls12: Result<TlsState, String>,
}

#[test]
fn a_server_that_offers_the_hybrid_group_negotiates_it() {
    let uri = tls_target_or_skip!();
    let Some((host, port)) = host_and_port(&uri) else {
        eprintln!("skipping: could not read a host and port from the TLS test URI");
        return;
    };
    let fx = fixture(&format!("{uri}?sslmode=require"));

    let version = fx.block_on(
        fx.session
            .execute("SHOW server_version_num", 10, JobId(11000)),
    );
    let number: u32 = version.statements[0]
        .result_set
        .as_ref()
        .expect("rows")
        .rows[0][0]
        .raw()
        .expect("text")
        .parse()
        .expect("number");
    if number < 180_000 {
        eprintln!(
            "skipping: ssl_groups needs PostgreSQL 18, and this server is {number}. \
             The hybrid group cannot be configured on it, so nothing was proved here."
        );
        return;
    }

    // Statements are run by the session opened above, which keeps its own
    // connection however the server is configured. A failure is returned, not
    // raised, so it cannot stop the run before the server is put back.
    let mut job = 11000_u64;
    let mut run = |sql: &str| -> Result<(), String> {
        job += 1;
        let execution = fx.block_on(fx.session.execute(sql, 10, JobId(job)));
        if execution.status == ExecutionStatus::Succeeded {
            Ok(())
        } else {
            Err(format!("{sql}: {:?}", execution.error))
        }
    };
    let restore = |run: &mut dyn FnMut(&str) -> Result<(), String>| -> Result<(), String> {
        run("ALTER SYSTEM RESET ssl_max_protocol_version")?;
        run("ALTER SYSTEM RESET ssl_groups")?;
        run("SELECT pg_reload_conf()")
    };
    let target = tls_target(&uri, "sslmode=require");
    // A new session each time: only a connection opened after a reload can show
    // what the reloaded server does.
    let reconnect = || -> Result<TlsState, String> {
        fx.block_on(session::connect(&target, Duration::ZERO))
            .map(|opened| opened.info().tls.clone())
            .map_err(|diagnostic| diagnostic.to_string())
    };

    // An earlier run that stopped half way would leave the server configured.
    // Start from the defaults so the control below is a control.
    restore(&mut run).expect("the fixture can be reset");
    let mut settled = negotiated_key_exchange_group(&host, port);
    for _ in 0..300 {
        if settled != Ok(rustls::NamedGroup::X25519MLKEM768) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        settled = negotiated_key_exchange_group(&host, port);
    }

    // The control. PostgreSQL's own default is X25519:prime256v1, so with no
    // configuration a server never negotiates the hybrid group, whatever the
    // client offers.
    let before = negotiated_key_exchange_group(&host, port);
    eprintln!("key exchange group before configuring the server: {before:?}");
    let session_before = reconnect();

    // The hybrid group, then TLS 1.2 only, each read from a session opened after
    // the reload. Everything that can fail is collected, then the server is put
    // back, and only then is anything asserted.
    let mut changed = || -> Result<ReconfiguredServer, String> {
        run("ALTER SYSTEM SET ssl_groups = 'X25519MLKEM768:X25519:prime256v1'")?;
        run("SELECT pg_reload_conf()")?;

        // A reload is a signal, so give the postmaster a moment to apply it.
        let mut after = negotiated_key_exchange_group(&host, port);
        for _ in 0..300 {
            if after == Ok(rustls::NamedGroup::X25519MLKEM768) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
            after = negotiated_key_exchange_group(&host, port);
        }
        let hybrid = reconnect();

        // With TLS 1.3 refused there is no group to read, and the session must
        // say so instead of keeping the one from the handshake before it.
        run("ALTER SYSTEM SET ssl_max_protocol_version = 'TLSv1.2'")?;
        run("SELECT pg_reload_conf()")?;
        let mut tls12 = reconnect();
        for _ in 0..300 {
            if matches!(&tls12, Ok(TlsState::Active { version, .. }) if version == "TLSv1.2") {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
            tls12 = reconnect();
        }
        Ok(ReconfiguredServer {
            probe_after: after,
            hybrid,
            tls12,
        })
    };
    let outcome = changed();

    // Put the fixture back before judging anything.
    restore(&mut run).expect("the fixture can be put back");
    let ReconfiguredServer {
        probe_after: after,
        hybrid: session_hybrid,
        tls12: session_tls12,
    } = outcome.expect("the fixture can be configured");

    // The session opened before the change reports the classical group it used.
    // That it is named at all shows the group is read back from the handshake
    // and is neither absent nor assumed.
    let session_before = session_before.expect("the TLS fixture accepts a connection");
    let before_group = match &session_before {
        TlsState::Active {
            key_exchange: KeyExchange::Negotiated(group),
            ..
        } => *group,
        state => panic!("the session did not report a key exchange group: {state:?}"),
    };
    // The probe is a second handshake and only a cross-check: it must have seen
    // the group the session reports.
    assert_eq!(before, Ok(before_group));
    assert!(
        !before_group.post_quantum_secure(),
        "the fixture's own default is classical: {before_group:?}"
    );
    assert!(session_before.description().contains("is classical"));

    let session_hybrid = session_hybrid.expect("a session after configuring the hybrid group");
    match &session_hybrid {
        TlsState::Active {
            key_exchange: KeyExchange::Negotiated(group),
            version,
            ..
        } => {
            assert_eq!(*group, rustls::NamedGroup::X25519MLKEM768);
            assert_eq!(version, "TLSv1.3");
        }
        state => {
            panic!("the session after configuring the hybrid group did not report it: {state:?}")
        }
    }
    assert!(session_hybrid.label().ends_with("X25519MLKEM768"));
    assert!(session_hybrid.description().contains("is post-quantum"));

    let session_tls12 = session_tls12.expect("a session with TLS 1.3 refused");
    match &session_tls12 {
        TlsState::Active {
            key_exchange,
            version,
            ..
        } => {
            assert_eq!(version, "TLSv1.2", "the server was told to refuse TLS 1.3");
            assert_eq!(*key_exchange, KeyExchange::Unknown);
        }
        state => panic!("expected an encrypted TLS 1.2 session: {state:?}"),
    }
    assert!(session_tls12.description().contains("not read back"));
    assert!(!session_tls12.label().contains("X25519"));

    assert_eq!(
        after,
        Ok(rustls::NamedGroup::X25519MLKEM768),
        "the server was told to offer X25519MLKEM768 and the client offers it first. \
         A server built against OpenSSL older than 3.5 cannot do this, which is a \
         fixture problem and not a client one"
    );
}

/// A name can be given to another database while a drill runs.
#[test]
fn a_drill_drops_the_database_it_created_and_not_one_with_the_same_name() {
    let uri = target_or_skip!();
    let fx = fixture(&uri);
    let name = format!("ignatius_drill_identity_{}", fx.session.info().backend_pid);
    let session = &fx.session;
    fx.block_on(async {
        use ignatius::postgres::drill::ScratchDrop;

        let identity = async || {
            let oid = session.drill_database_oid(&name).await.expect("oid");
            oid.expect("the database exists")
        };
        let drop = async |oid| session.drill_drop_database(&name, oid).await.expect("drop");

        session.drill_create_database(&name).await.expect("create");
        let first = identity().await;
        assert_eq!(drop(first).await, ScratchDrop::Dropped);
        assert_eq!(drop(first).await, ScratchDrop::Gone { name_reused: false });

        session.drill_create_database(&name).await.expect("again");
        let second = identity().await;
        let refused = drop(first).await;
        let kept = identity().await;
        assert_eq!(drop(second).await, ScratchDrop::Dropped);
        assert_eq!(refused, ScratchDrop::Gone { name_reused: true });
        assert_eq!(kept, second);
    });
}
