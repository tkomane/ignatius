use super::*;
use crate::connection::{ConnectionArgs, EnvSnapshot, resolve};

fn target(uri: &str) -> ConnectionTarget {
    resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &crate::config::ConnectionConfig::default(),
    )
    .expect("resolve")
}

#[tokio::test]
async fn user_sql_activity_notifies_after_passive_and_foreground_gate_releases() {
    let gate = UserSqlGate::default();
    let mut activity = gate.activity.subscribe();
    let read = gate.try_lock().expect("idle gate");
    assert!(!activity.has_changed().expect("activity channel"));
    drop(read);
    assert!(
        activity
            .has_changed()
            .expect("catalogue release wakes other readers")
    );
    assert_eq!(*activity.borrow_and_update(), UserSqlActivity::default());

    let user = gate.lock().await;
    assert_eq!(
        *activity.borrow_and_update(),
        UserSqlActivity {
            epoch: 1,
            active: true
        }
    );
    drop(user);
    assert!(activity.has_changed().expect("user release wakes readers"));
    assert_eq!(
        *activity.borrow_and_update(),
        UserSqlActivity {
            epoch: 1,
            active: false
        }
    );
}

fn retain_notice(
    notices: &Notices,
    privacy: &AtomicBool,
    severity: &str,
    message: &str,
    code: &str,
) {
    let raised = crate::postgres::notices::Raised {
        severity,
        message,
        code,
        ..Default::default()
    };
    notices.retain(privacy, raised);
}

#[test]
fn the_driver_configuration_mirrors_the_resolved_target() {
    let target = target("postgres://app@db.example.net:6432/orders?sslmode=require");
    let config = build_config(&target);
    assert_eq!(config.get_ports(), [6432]);
    assert_eq!(config.get_user(), Some("app"));
    assert_eq!(config.get_dbname(), Some("orders"));
    assert_eq!(config.get_ssl_mode(), PgSslMode::Require);
    assert_eq!(
        config.get_application_name(),
        Some(crate::branding::DEFAULT_APPLICATION_NAME)
    );
}

#[test]
fn verifying_modes_still_require_tls_at_the_protocol_level() {
    for uri in [
        "postgres://app@db.example.net/orders?sslmode=verify-full",
        "postgres://app@db.example.net/orders?sslmode=require",
    ] {
        assert_eq!(
            build_config(&target(uri)).get_ssl_mode(),
            PgSslMode::Require
        );
    }
    assert_eq!(
        build_config(&target("postgres://app@localhost/orders?sslmode=disable")).get_ssl_mode(),
        PgSslMode::Disable
    );
    assert_eq!(
        build_config(&target("postgres://app@localhost/orders")).get_ssl_mode(),
        PgSslMode::Prefer
    );
}

#[test]
fn posture_is_stated_in_words() {
    let mut info = SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "18.6".into(),
        backend_pid: "123".into(),
        search_path: "\"$user\", public".into(),
        read_only: false,
        tls: TlsState::Disabled,
        environment: crate::connection::Environment::Local,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };
    assert_eq!(info.posture(), "read-write");
    info.read_only = true;
    assert_eq!(info.posture(), "read-only");
}

#[test]
fn notice_privacy_scrubs_the_backlog_and_stays_active_for_later_notices() {
    let notices = Notices::default();
    let privacy = AtomicBool::new(false);
    retain_notice(
        &notices,
        &privacy,
        "NOTICE",
        "ordinary visible notice",
        "00000",
    );
    assert_eq!(
        notices.state_for_tests()[0].message,
        "ordinary visible notice"
    );

    activate_notice_privacy(&notices, &privacy);
    assert!(privacy.load(Ordering::SeqCst));
    retain_notice(
        &notices,
        &privacy,
        "secret severity",
        "secret-derived notice",
        "bad-code",
    );
    let held = notices.state_for_tests();
    assert_eq!(held.len(), 2);
    for notice in held.iter() {
        assert_eq!(notice.severity, "NOTICE");
        assert!(notice.message.contains("omitted"));
        assert!(!notice.message.contains("secret"));
    }
    assert_eq!(held[0].code.as_deref(), Some("00000"));
    assert!(held[1].code.is_none());
}

#[test]
fn parameter_semantics_refuses_unknown_or_non_exact_settings_without_echoing_them() {
    assert!(validate_parameter_semantics(Some("on"), 3).is_ok());
    for setting in [
        None,
        Some("off"),
        Some("ON"),
        Some(" on"),
        Some("on\n"),
        Some("private-setting-value"),
    ] {
        let diagnostic = validate_parameter_semantics(setting, 3).expect_err("exact on required");
        assert_eq!(diagnostic.kind, DiagnosticKind::Query);
        assert_eq!(diagnostic.statement_number, Some(3));
        assert!(
            diagnostic
                .next_action
                .as_deref()
                .is_some_and(|action| action.contains("separately"))
        );
        assert!(!format!("{diagnostic:?}").contains("private-setting-value"));
    }
}

#[allow(clippy::print_stderr)]
async fn live_session(startup_setting: Option<&str>) -> Option<Session> {
    let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    };
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is empty");
        return None;
    }
    let target = target(&uri);
    let mut config = build_config(&target);
    if let Some(setting) = startup_setting {
        // The public connection contract deliberately has no PGOPTIONS route.
        // Exercise the production driver/notice/bootstrap path with a startup
        // setting instead of changing a shared role or database's defaults.
        config.options(format!("-c standard_conforming_strings={setting}"));
    }
    let tls = crate::postgres::tls::TlsOptions {
        mode: target.sslmode,
        root_cert: target.root_cert.clone(),
        client_cert: target.client_cert.clone(),
        client_key: target.client_key.clone(),
    };
    let notice_privacy = Arc::new(AtomicBool::new(false));
    let (client, notices, notifications, connection_lost, driver) =
        match client_config(&tls).expect("fixture TLS") {
            None => {
                establish(
                    &config,
                    tokio_postgres::NoTls,
                    &target,
                    Arc::clone(&notice_privacy),
                )
                .await
            }
            Some(tls_config) => {
                establish(
                    &config,
                    tokio_postgres_rustls::MakeRustlsConnect::new(tls_config),
                    &target,
                    Arc::clone(&notice_privacy),
                )
                .await
            }
        }
        .expect("synthetic fixture connection");
    let (info, _) = bootstrap(
        &client,
        &target,
        &SessionSettings::default(),
        KeyExchange::Unknown,
    )
    .await
    .expect("session facts");
    Some(Session {
        client,
        user_sql_gate: UserSqlGate::default(),
        info,
        connected_endpoint: Endpoint {
            host: target.host.clone(),
            port: target.port,
        },
        tls,
        notices,
        notifications,
        notice_privacy,
        connection_lost,
        driver,
        held_back: SessionSettings::default(),
        lent_by: None,
        trace: std::sync::Mutex::default(),
    })
}

fn semantics_bindings(value: &str) -> crate::query::ParameterBindings {
    crate::query::ParameterBindings::from_secrets(
        vec!["value".to_owned()],
        vec![secrecy::SecretString::from(value.to_owned())],
    )
    .expect("synthetic binding")
}

#[tokio::test]
async fn cell_update_metadata_errors_report_the_query_transaction_state() {
    use crate::query::result::TransactionState;

    let Some(session) = live_session(None).await else {
        return;
    };
    session.client.simple_query("BEGIN").await.unwrap();
    let (result, transaction) = session
        .update_relation_for_workbench(Some("pg_temp"), "cell_update_absent_probe")
        .await;
    assert!(result.is_err(), "the temporary relation does not exist");
    assert_eq!(transaction, Some(TransactionState::Open));

    session
        .client
        .simple_query("SELECT 1 / 0")
        .await
        .unwrap_err();
    let (result, transaction) = session
        .update_relation_for_workbench(Some("pg_temp"), "cell_update_absent_probe")
        .await;
    assert!(
        result.is_err(),
        "the failed transaction cannot read metadata"
    );
    assert_eq!(transaction, Some(TransactionState::Failed));
    session.client.simple_query("ROLLBACK").await.unwrap();
    assert_eq!(
        session.transaction_state().await,
        TransactionState::Autocommit
    );
}

#[test]
fn an_idle_connection_is_asked_within_minutes_whether_the_server_is_there() {
    let config = build_config(&target("postgres://ada@db.example.net/shop"));
    assert!(config.get_keepalives());
    let interval = config.get_keepalives_interval().expect("an interval");
    let tries = config.get_keepalives_retries().expect("a limit");
    let noticed = config.get_keepalives_idle() + interval * tries;
    // An idle connection is often dropped on the way after four minutes, and a short
    // interruption must not end a session that is in a transaction.
    assert!(config.get_keepalives_idle() < Duration::from_secs(240));
    assert!(interval * tries >= Duration::from_secs(120));
    assert!(noticed <= Duration::from_secs(300), "{noticed:?}");
}

#[tokio::test]
async fn a_row_draft_gets_the_whole_primary_key_also_on_a_read_only_session() {
    use crate::app::model::{ConnectionState, Focus};
    use crate::app::{Action, Effect, Message, Model, update};
    use crate::query::result::TransactionState;

    let Some(session) = live_session(None).await else {
        return;
    };
    session
        .client
        .batch_execute(
            "CREATE TEMP TABLE row_draft_probe (area text, no integer, state text, \
             PRIMARY KEY (area, no)); \
             INSERT INTO row_draft_probe VALUES ('a', 1, 'open'), ('a', 2, 'open'); \
             SET default_transaction_read_only = on",
        )
        .await
        .unwrap();
    for (source, expected) in [
        (
            "SELECT state, no, area FROM row_draft_probe ORDER BY no",
            "DELETE FROM \"row_draft_probe\"\nWHERE \"area\" = 'a'\n  AND \"no\" = '1';",
        ),
        (
            "SELECT state, no FROM row_draft_probe ORDER BY no",
            "-- May match several rows, because the primary key is not in the\n\
             -- result or not known. Check the WHERE before you run this.\n\
             DELETE FROM \"row_draft_probe\"\nWHERE \"state\" = 'open';",
        ),
    ] {
        let execution = session
            .execute_for_workbench(source, None, 10, JobId(824))
            .await;
        let mut model = Model::new(10);
        model.connection = ConnectionState::Connected(Box::new(session.info().clone()));
        model.focus = Focus::Results;
        model.last_sql = Some(source.to_owned());
        model.last_execution = Some(execution);
        let effects = update(&mut model, Message::Action(Action::InsertRowDeleteSql));
        let [Effect::LoadRowKey { request, relation }] = effects.as_slice() else {
            panic!("the key is asked for: {effects:?}");
        };
        let (result, transaction) = session
            .relation_for_draft(relation.schema.as_deref(), &relation.relation)
            .await;
        assert_eq!(transaction, None);
        update(
            &mut model,
            Message::UpdateTargetLoaded {
                request: *request,
                result: Box::new(result),
                transaction,
            },
        );
        assert_eq!(model.editor.text(), expected);
    }
    let (missing, transaction) = session.relation_for_draft(None, "row_draft_absent").await;
    assert!(missing.is_err());
    assert_eq!(transaction, Some(TransactionState::Autocommit));
}

#[tokio::test]
async fn set_search_path_readback_preserves_transaction_setup_boundary() {
    use crate::query::result::TransactionState;

    let Some(session) = live_session(None).await else {
        return;
    };
    let initial = single_row(&session.client, "SHOW search_path")
        .await
        .expect("read initial search_path")
        .expect("initial search_path row")
        .get(0)
        .expect("initial search_path value")
        .to_owned();

    session
        .client
        .simple_query("BEGIN")
        .await
        .expect("begin synthetic transaction");
    let path = ["ignatius readback fixture", "public"].map(str::to_owned);
    let updated = session
        .set_search_path(&path)
        .await
        .expect("set search_path through the public session API");
    assert_ne!(updated, initial);
    assert_eq!(
        crate::connection::parse_search_path(&updated).expect("reported path"),
        path
    );
    assert_eq!(session.transaction_state().await, TransactionState::Open);

    session
        .client
        .simple_query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .await
        .expect("transaction setup remains first-query safe");
    let isolation = single_row(&session.client, "SHOW transaction_isolation")
        .await
        .expect("read isolation")
        .expect("isolation row");
    assert_eq!(isolation.get("transaction_isolation"), Some("serializable"));

    session
        .client
        .simple_query("ROLLBACK")
        .await
        .expect("rollback synthetic transaction");
    let restored = single_row(&session.client, "SHOW search_path")
        .await
        .expect("read restored search_path")
        .expect("restored search_path row");
    assert_eq!(restored.get("search_path"), Some(initial.as_str()));
}

#[tokio::test]
async fn cell_update_checks_effective_read_only_before_replacement_input() {
    use crate::app::model::{ConnectionState, Focus};
    use crate::app::{Action, Effect, Message, Model, update};
    use crate::query::result::TransactionState;

    let Some(session) = live_session(None).await else {
        return;
    };
    assert!(!session.info().read_only, "fixture bootstraps writable");
    session
        .client
        .batch_execute(
            "CREATE TEMP TABLE cell_update_posture_probe (id integer PRIMARY KEY, note text); \
             INSERT INTO cell_update_posture_probe VALUES (1, 'before')",
        )
        .await
        .unwrap();

    let source = "SELECT id, note FROM pg_temp.cell_update_posture_probe";
    for (setup, state, read_only, recover) in [
        ("BEGIN READ ONLY", TransactionState::Open, true, "ROLLBACK"),
        (
            "SET default_transaction_read_only = on",
            TransactionState::Autocommit,
            true,
            "RESET default_transaction_read_only",
        ),
        (
            "SET default_transaction_read_only = on; BEGIN READ WRITE",
            TransactionState::Open,
            false,
            "ROLLBACK; RESET default_transaction_read_only",
        ),
    ] {
        session.client.batch_execute(setup).await.unwrap();
        let execution = session
            .execute_for_workbench(source, None, 10, JobId(823))
            .await;
        assert_eq!(execution.status, ExecutionStatus::Succeeded, "{setup}");
        assert_eq!(execution.transaction, state, "{setup}");
        let mut model = Model::new(10);
        model.connection = ConnectionState::Connected(Box::new(session.info().clone()));
        model.focus = Focus::Results;
        model.selected_column = 1;
        model.last_sql = Some(source.to_owned());
        model.transaction = execution.transaction;
        model.last_execution = Some(execution);

        let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
        let [Effect::LoadUpdateTarget { request, relation }] = effects.as_slice() else {
            panic!("expected a metadata lookup for {setup}, got {effects:?}");
        };
        let schema = relation.schema.as_deref();
        let (result, transaction) = session
            .update_relation_for_workbench(schema, &relation.relation)
            .await;
        assert_eq!(transaction, None, "{setup}");
        let effects = update(
            &mut model,
            Message::UpdateTargetLoaded {
                request: *request,
                result: Box::new(result),
                transaction,
            },
        );
        assert!(effects.is_empty(), "{setup}: {effects:?}");
        assert!(model.pending_update.is_none(), "{setup}");
        assert!(!model.running_cell_update, "{setup}");
        assert_eq!(model.update_prompt.is_none(), read_only, "{setup}");
        if read_only {
            let notice = model
                .cell_update_notice
                .as_deref()
                .expect("read-only refusal");
            assert!(notice.contains("read-only"), "{setup}: {notice}");
            assert!(notice.contains("No UPDATE was sent"), "{setup}: {notice}");
        }
        assert_eq!(model.transaction, state, "{setup}");
        assert_eq!(session.transaction_state().await, state, "{setup}");

        // Posture is a workbench write guard. The catalog still reports the
        // role's privileges in a read-only transaction.
        let metadata = session
            .update_relation(schema, &relation.relation)
            .await
            .unwrap();
        assert!(metadata.readable && metadata.writable, "{setup}");
        session.client.batch_execute(recover).await.unwrap();
    }

    assert_eq!(
        session.transaction_state().await,
        TransactionState::Autocommit
    );
    let row = single_row(
        &session.client,
        "SELECT note FROM pg_temp.cell_update_posture_probe",
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(row.get(0), Some("before"));
}

#[tokio::test]
async fn parameter_semantics_off_at_start_is_refused_before_the_first_parameterized_send() {
    let Some(session) = live_session(Some("off")).await else {
        return;
    };
    let supplied = semantics_bindings("synthetic-startup-value");
    let execution = session
        .execute_with_parameters("SELECT :value", &supplied, 10, JobId(820))
        .await;
    assert_eq!(execution.status, ExecutionStatus::Failed);
    assert!(execution.statements.is_empty());
    assert!(
        execution
            .error
            .expect("setting refusal")
            .headline
            .contains("standard_conforming_strings")
    );
    let mut events = Vec::new();
    assert!(matches!(
        session
            .stream_with_parameters("SELECT :value", &supplied, &mut |event| {
                events.push(event);
                Ok(())
            })
            .await,
        Err(StreamStop::Server(_))
    ));
    assert!(events.is_empty());
}

#[tokio::test]
async fn shared_catalogue_defers_open_and_failed_transactions() {
    use crate::query::result::TransactionState;

    let Some(session) = live_session(None).await else {
        return;
    };
    session.client.batch_execute("BEGIN").await.expect("begin");
    let deferred = session
        .read_shared_catalogue::<()>(async {
            panic!("catalogue read started inside the transaction")
        })
        .await;
    assert_eq!(deferred, Err(CatalogueDeferral::Transaction));

    session
        .client
        .batch_execute("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .await
        .expect("the transaction's first statement can still set isolation");
    let isolation = session
        .client
        .query_one("SHOW transaction_isolation", &[])
        .await
        .expect("isolation level");
    assert_eq!(isolation.get::<_, &str>(0), "serializable");

    session
        .client
        .batch_execute("SELECT 1 / 0")
        .await
        .expect_err("synthetic transaction failure");
    assert_eq!(session.transaction_state().await, TransactionState::Failed);
    let deferred = session
        .read_shared_catalogue::<()>(async {
            panic!("catalogue read started in the failed transaction")
        })
        .await;
    assert_eq!(deferred, Err(CatalogueDeferral::Transaction));
    session
        .client
        .batch_execute("ROLLBACK")
        .await
        .expect("rollback");

    let schemas = session
        .read_shared_catalogue(session.schemas())
        .await
        .expect("idle catalogue is admitted")
        .expect("catalogue query succeeds");
    assert!(schemas.iter().any(|schema| schema.name == "public"));
}

#[tokio::test]
async fn namespace_observation_uses_the_query_backends_temp_schema_and_defers_transactions() {
    let Some(session) = live_session(None).await else {
        return;
    };
    let names = vec!["orders".to_owned(), "pg_class".to_owned()];
    let run = |sql, job| session.execute(sql, 10, JobId(job));
    assert_eq!(
        run("SET search_path TO public", 870).await.status,
        ExecutionStatus::Succeeded
    );
    let (before_epoch, original) = session
        .read_effective_namespace(&names)
        .await
        .expect("idle probe");
    let original = original.expect("read namespace");
    assert_eq!(original.declared_path, "public");
    assert_eq!(
        original.relations["orders"]
            .as_ref()
            .expect("durable orders")
            .relation
            .schema,
        "public"
    );
    assert_eq!(
        original.relations["pg_class"]
            .as_ref()
            .expect("system relation")
            .relation
            .schema,
        "pg_catalog"
    );

    assert_eq!(
        run("CREATE TEMP TABLE orders (temp_marker integer)", 871)
            .await
            .status,
        ExecutionStatus::Succeeded
    );
    let (temp_epoch, observed) = session
        .read_effective_namespace(&names)
        .await
        .expect("idle probe");
    let observed = observed.expect("read namespace with local temp table");
    let temp = observed.relations["orders"].as_ref().expect("temp orders");
    assert_ne!(temp_epoch, before_epoch);
    assert_eq!(temp_epoch, session.user_sql_epoch());
    assert!(temp.relation.schema.starts_with("pg_temp_"), "{temp:?}");
    assert!(temp.selectable_columns.contains("temp_marker"));
    assert!(!temp.selectable_columns.contains("order_id"));

    assert_eq!(run("BEGIN", 872).await.status, ExecutionStatus::Succeeded);
    assert_eq!(
        run("SET LOCAL search_path TO pg_catalog, public", 873)
            .await
            .status,
        ExecutionStatus::Succeeded
    );
    assert_eq!(
        session.read_effective_namespace(&names).await,
        Err(CatalogueDeferral::Transaction)
    );
    assert_eq!(
        run("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE", 874)
            .await
            .status,
        ExecutionStatus::Succeeded
    );
    assert_eq!(
        run("ROLLBACK", 875).await.status,
        ExecutionStatus::Succeeded
    );
    let (_, restored) = session
        .read_effective_namespace(&names)
        .await
        .expect("after rollback");
    assert_eq!(
        restored.expect("read restored setting").declared_path,
        original.declared_path
    );
}

#[tokio::test]
async fn browsing_a_view_invalidates_the_observed_query_namespace() {
    let Some(session) = live_session(None).await else {
        return;
    };
    session
        .client
        .batch_execute(
            "SET search_path TO public; \
             CREATE TEMP VIEW namespace_browse_probe AS SELECT \
             pg_catalog.set_config('search_path', 'pg_catalog, public', false) AS declared_path",
        )
        .await
        .expect("create a session-local view that updates the declared path");
    let schema: String = session
        .client
        .query_one(
            "SELECT nspname::text FROM pg_catalog.pg_namespace \
             WHERE oid = pg_catalog.pg_my_temp_schema()",
            &[],
        )
        .await
        .expect("read the actual temporary schema name")
        .get(0);
    let names = vec!["pg_class".to_owned()];
    let (before_epoch, before) = session
        .read_effective_namespace(&names)
        .await
        .expect("observe the initial namespace");
    assert_eq!(before.expect("initial namespace").declared_path, "public");

    let mut request = crate::crud::BrowseRequest::new(schema, "namespace_browse_probe");
    request.pk_columns.push("declared_path".to_owned());
    session
        .browse_table_page(&request)
        .await
        .expect("evaluate the synthetic view through the data browser");

    let (after_epoch, after) = session
        .read_effective_namespace(&names)
        .await
        .expect("observe the changed namespace");
    assert_ne!(before_epoch, after_epoch);
    assert_eq!(after_epoch, session.user_sql_epoch());
    assert_eq!(
        after.expect("changed namespace").declared_path,
        "pg_catalog, public"
    );
}

#[tokio::test]
async fn cancelling_workbench_sql_waiting_behind_catalogue_withdraws_the_job() {
    use crate::query::result::TransactionState;

    let Some(session) = live_session(None).await else {
        return;
    };
    let (entered, catalogue_started) = tokio::sync::oneshot::channel();
    let (release, wait_for_release) = tokio::sync::oneshot::channel();
    let read = session.read_shared_catalogue(async {
        entered.send(()).expect("signal catalogue admission");
        wait_for_release.await.expect("release catalogue gate");
        session.schemas().await.expect("catalogue query succeeds")
    });
    let competing_operations = async {
        catalogue_started.await.expect("catalogue holds the gate");
        let deferred = session
            .read_shared_catalogue::<()>(async {
                panic!("a busy connection admitted another read")
            })
            .await;
        assert_eq!(deferred, Err(CatalogueDeferral::Busy));

        let cancellation = StatementCancellation::new();
        let mut query = Box::pin(session.execute_cancellable_for_workbench(
            "BEGIN",
            None,
            10,
            JobId(821),
            &cancellation,
        ));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(query.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        cancellation.request_cancel().await.expect("withdraw job");
        assert!(query.await.is_none(), "the queued SQL must not be sent");
        release.send(()).expect("release catalogue");
    };
    let (catalogue, ()) = tokio::time::timeout(Duration::from_secs(60), async {
        tokio::join!(read, competing_operations)
    })
    .await
    .expect("withdrawal must complete before the catalogue releases the gate");
    assert!(catalogue.is_ok());
    assert_eq!(
        session.transaction_state().await,
        TransactionState::Autocommit
    );
}

#[tokio::test]
async fn a_cancellation_and_a_commit_exclude_each_other() {
    let first = StatementCancellation::new();
    first.request_cancel().await.expect("nothing to deliver");
    assert!(!first.admit_commit(), "a cancelled operation never commits");
    assert!(!first.is_commit_sent());
    assert_eq!(first.until_requested(async {}).await, None);

    let second = StatementCancellation::new();
    assert_eq!(second.until_requested(async { 1 }).await, Some(1));
    assert!(second.admit_commit());
    second.request_cancel().await.expect("nothing to deliver");
    assert!(second.is_commit_sent(), "a later request cannot undo it");
}

#[test]
fn a_cancelled_sync_claims_only_what_each_server_confirmed() {
    for (source, destination, kind, silent) in [
        (true, None, DiagnosticKind::Cancelled, None),
        (true, Some(true), DiagnosticKind::Cancelled, None),
        (
            false,
            None,
            DiagnosticKind::Connection,
            Some("the source did not"),
        ),
        (
            false,
            Some(true),
            DiagnosticKind::Connection,
            Some("the source did not"),
        ),
        (
            true,
            Some(false),
            DiagnosticKind::Connection,
            Some("the destination did not"),
        ),
        (
            false,
            Some(false),
            DiagnosticKind::Connection,
            Some("the source and the destination did not"),
        ),
    ] {
        let said = sync_cancelled(source, destination);
        assert_eq!(said.kind, kind, "{said:?}");
        if let Some(silent) = silent {
            assert!(said.headline.starts_with(silent), "{said:?}");
            assert!(said.headline.contains("may still be running"), "{said:?}");
        }
    }
}

#[tokio::test]
async fn parameter_semantics_gate_covers_every_user_sql_entry_point() {
    let Some(session) = live_session(None).await else {
        return;
    };
    session
        .client
        .batch_execute("CREATE TEMP TABLE semantics_gate_marker (n integer)")
        .await
        .expect("synthetic gate marker");

    macro_rules! prove_gate {
        ($operation:expr, $check:expr) => {{
            let held = session.user_sql_gate.lock().await;
            let mut operation = Box::pin($operation);
            for _ in 0..4 {
                std::future::poll_fn(|cx| {
                    assert!(
                        std::future::Future::poll(operation.as_mut(), cx).is_pending(),
                        "the user operation completed while another operation held the gate"
                    );
                    std::task::Poll::Ready(())
                })
                .await;
                // This private, fixed SQL is a protocol barrier, not a sleep.
                // Any request sent by the polled operation has completed by
                // this response, including a fresh setting probe.
                let row = session
                    .client
                    .query_one("SELECT count(*) FROM semantics_gate_marker", &[])
                    .await
                    .expect("protocol barrier");
                assert_eq!(
                    row.get::<_, i64>(0),
                    0,
                    "user SQL bypassed the held session gate"
                );
            }
            drop(held);
            let result = tokio::time::timeout(Duration::from_secs(60), operation)
                .await
                .expect("the released operation must complete");
            ($check)(result);
            let row = session
                .client
                .query_one("SELECT count(*) FROM semantics_gate_marker", &[])
                .await
                .expect("post-operation barrier");
            assert_eq!(
                row.get::<_, i64>(0),
                1,
                "the operation executes once after gate release"
            );
            session
                .client
                .batch_execute("TRUNCATE semantics_gate_marker")
                .await
                .expect("clear marker");
        }};
    }

    prove_gate!(
        session.execute(
            "INSERT INTO semantics_gate_marker VALUES (1)",
            10,
            JobId(821)
        ),
        |execution: Execution| assert_eq!(execution.status, ExecutionStatus::Succeeded)
    );
    let supplied = semantics_bindings("2");
    prove_gate!(
        session.execute_with_parameters(
            "INSERT INTO semantics_gate_marker VALUES (:value::integer)",
            &supplied,
            10,
            JobId(822)
        ),
        |execution: Execution| assert_eq!(execution.status, ExecutionStatus::Succeeded)
    );
    let mut sink = |_| Ok(());
    prove_gate!(
        session.stream("INSERT INTO semantics_gate_marker VALUES (3)", &mut sink),
        |result: Result<u64, StreamStop>| assert_eq!(result.expect("ordinary stream"), 0)
    );
    prove_gate!(
        session.stream_with_parameters(
            "INSERT INTO semantics_gate_marker VALUES (:value::integer)",
            &supplied,
            &mut sink
        ),
        |result: Result<u64, StreamStop>| assert_eq!(result.expect("parameterized stream"), 0)
    );
    prove_gate!(
        session.explain("INSERT INTO semantics_gate_marker VALUES (5)", true),
        |result: Result<String, Diagnostic>| assert!(
            result.expect("analyzed statement").contains("Plan")
        )
    );
}

#[test]
fn notice_retention_count_boundary_is_an_ordered_prefix() {
    let notices = Notices::default();
    let privacy = AtomicBool::new(false);
    for index in 0..257 {
        retain_notice(
            &notices,
            &privacy,
            "NOTICE",
            &format!("synthetic-{index}"),
            "00000",
        );
    }
    let held = notices.state_for_tests();
    assert_eq!(
        held.len(),
        256,
        "whole inbox must retain at most 256 entries"
    );
    assert_eq!(held.last().unwrap().message, "synthetic-255");
}

#[test]
fn notice_retention_aggregate_fields_boundary_precedes_cloning() {
    let notices = Notices::default();
    let privacy = AtomicBool::new(false);
    let message = "x".repeat(crate::query::result::MAX_NOTICE_MESSAGE_BYTES);
    for _ in 0..17 {
        retain_notice(&notices, &privacy, "NOTICE", &message, "00000");
    }
    let held = notices.state_for_tests();
    let retained_bytes: usize = held
        .iter()
        .map(|notice| {
            notice.severity.len()
                + notice.message.len()
                + notice.code.as_deref().map_or(0, str::len)
        })
        .sum();
    assert!(
        retained_bytes <= 1024 * 1024,
        "all retained fields must fit 1 MiB, got {retained_bytes}"
    );
    assert_eq!(held.len(), 15);
}

#[test]
fn retained_data_ingestion_header_refusal_keeps_no_partial_description_and_closes() {
    let mut budget = RetentionBudget::for_tests(1);
    let set = retain_description(["one", "two"].into_iter(), 2, 10, &mut budget);
    assert!(
        !set.is_available(),
        "essential description exceeded the complete occupied-data allowance"
    );
    assert!(set.columns.is_empty() && set.column_types.is_empty() && set.rows.is_empty());
    assert_eq!(set.source_column_count(), 2);
    assert_eq!(budget.charged_bytes(), 0);
    assert!(budget.data_is_closed());
}

#[test]
fn retained_data_ingestion_row_refusal_counts_without_owned_placeholder() {
    let mut budget = RetentionBudget::for_tests(1);
    let mut set = ResultSet::new(vec!["n".into()], 10);
    retain_buffered_row(
        &mut set,
        [Some("too much for the remaining budget")].into_iter(),
        &mut budget,
    )
    .unwrap();
    assert_eq!(set.rows_seen, 1);
    assert!(
        set.rows.is_empty(),
        "aggregate refusal must not retain a complete or empty invented row"
    );
    assert_eq!(
        set.retention_reason(),
        Some(crate::query::result::RetentionReason::RetainedResultLimit)
    );
}

#[test]
fn retained_data_ingestion_existing_percell_failure_precedes_aggregate_limit() {
    let mut budget = RetentionBudget::for_tests(0);
    let mut set = ResultSet::new(vec!["n".into()], 10);
    let oversized = "x".repeat(crate::query::value::MAX_RETAINED_VALUE_BYTES + 1);
    let error = retain_buffered_row(
        &mut set,
        [Some(oversized.as_str())].into_iter(),
        &mut budget,
    )
    .unwrap_err();
    assert_eq!(error, oversized.len());
    assert_eq!(set.rows_seen, 0);
    assert!(set.rows.is_empty());
}

#[test]
fn retained_data_ingestion_existing_rowcap_zero_does_not_read_discarded_values() {
    let mut budget = RetentionBudget::for_tests(0);
    let mut set = ResultSet::new(vec!["n".into()], 0);
    let cells = std::iter::once_with(|| -> Option<&str> {
        panic!("row-cap-only discarded value was inspected")
    });
    retain_buffered_row(&mut set, cells, &mut budget).unwrap();
    assert_eq!(set.rows_seen, 1);
    assert!(set.rows.is_empty());
    assert!(!budget.data_is_closed());
}

#[test]
fn retained_data_ingestion_cumulative_closure_keeps_later_received_counts() {
    let mut budget = RetentionBudget::for_tests(0);
    let mut first = retain_description(["first"].into_iter(), 1, 100, &mut budget);
    retain_buffered_row(
        &mut first,
        std::iter::once_with(|| -> Option<&str> { panic!("unavailable row inspected") }),
        &mut budget,
    )
    .unwrap();
    let mut later = retain_description(["small"].into_iter(), 1, 100, &mut budget);
    retain_buffered_row(&mut later, [Some("42")].into_iter(), &mut budget).unwrap();
    assert!(!first.is_available() && !later.is_available());
    assert_eq!(first.rows_seen, 1);
    assert_eq!(later.rows_seen, 1);
    assert_eq!(budget.charged_bytes(), 0);
}

#[test]
fn retained_data_ingestion_rowcap_only_leaves_later_set_budget_open() {
    let mut budget = RetentionBudget::for_tests(1024);
    let mut capped = retain_description(["capped"].into_iter(), 1, 0, &mut budget);
    retain_buffered_row(
        &mut capped,
        std::iter::once_with(|| -> Option<&str> { panic!("capped value inspected") }),
        &mut budget,
    )
    .unwrap();
    let mut later = retain_description(["later"].into_iter(), 1, 1, &mut budget);
    retain_buffered_row(&mut later, [Some("42")].into_iter(), &mut budget).unwrap();
    assert_eq!(capped.retention_reason(), Some(RetentionReason::RowCap));
    assert!(later.is_available());
    assert_eq!(later.rows, vec![vec![Cell::Text("42".into())]]);
    assert!(!budget.data_is_closed());
}

/// The original iterator is the owned-copy pass; only its clone may be visited
/// for preflight when admission fails. This proves actual ingestion ordering.
struct PreflightOnly<T: Copy + 'static> {
    values: &'static [T],
    index: usize,
    preflight: bool,
}
impl<T: Copy> Clone for PreflightOnly<T> {
    fn clone(&self) -> Self {
        Self {
            values: self.values,
            index: self.index,
            preflight: true,
        }
    }
}
impl<T: Copy> Iterator for PreflightOnly<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        assert!(
            self.preflight,
            "owned-copy pass started after complete admission refusal"
        );
        let value = self.values.get(self.index).copied();
        self.index += usize::from(value.is_some());
        value
    }
}

#[test]
fn retained_data_ingestion_refusal_never_starts_owned_header_or_cell_pass() {
    let mut budget = RetentionBudget::for_tests(0);
    let names = PreflightOnly {
        values: &["one", "two"],
        index: 0,
        preflight: false,
    };
    let set = retain_description(names, 2, 100, &mut budget);
    assert!(!set.is_available());
    let mut budget = RetentionBudget::for_tests(0);
    let mut set = ResultSet::new(vec!["value".into()], 100);
    let cells = PreflightOnly {
        values: &[Some("one"), Some("two")],
        index: 0,
        preflight: false,
    };
    retain_buffered_row(&mut set, cells, &mut budget).unwrap();
    assert_eq!(set.rows_seen, 1);
    assert!(set.rows.is_empty());
}

#[tokio::test]
async fn cancel_delivery_times_out_with_an_honest_connection_diagnostic() {
    let err = run_cancel_with_timeout(Duration::from_millis(20), std::future::pending())
        .await
        .expect_err("hung cancel connection must time out");
    assert_eq!(err.kind, DiagnosticKind::Connection);
    assert!(err.headline.contains("timed out"), "{}", err.headline);
    assert!(
        err.next_action
            .as_deref()
            .is_some_and(|next| next.contains("retry") && next.contains("pg_cancel_backend")),
        "{:?}",
        err.next_action
    );
}

#[tokio::test]
async fn cancel_delivery_succeeds_before_timeout() {
    run_cancel_with_timeout(Duration::from_secs(60), async { Ok(()) })
        .await
        .expect("completed cancel returns Ok");
}

#[tokio::test]
async fn queued_import_rechecks_approval_after_obtaining_the_user_sql_gate() {
    use crate::query::result::TransactionState;
    use crate::transfer::{ImportOptions, TransferFormat};
    use futures_util::FutureExt;

    let Some(session) = live_session(None).await else {
        return;
    };
    session
        .client
        .batch_execute("CREATE TEMP TABLE import_approval_queue (id integer PRIMARY KEY)")
        .await
        .unwrap();
    let options = ImportOptions {
        schema: "pg_temp".into(),
        table: "import_approval_queue".into(),
        file_path: "synthetic.csv".into(),
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: String::new(),
        quote: b'"',
        escape: b'"',
        columns: Vec::new(),
        dry_run: false,
        transactional: true,
    };
    let held = session.user_sql_gate.lock().await;
    let approved = AtomicBool::new(true);
    let mut queued = Box::pin(session.execute_import_while_current(
        &options,
        b"id\n1\n".as_slice(),
        || approved.load(Ordering::SeqCst),
    ));
    assert!(
        queued.as_mut().now_or_never().is_none(),
        "blocked behind user SQL"
    );
    approved.store(false, Ordering::SeqCst);
    drop(held);
    let refused = queued
        .await
        .expect_err("retired approval must not admit an import");
    assert_eq!(refused.kind, DiagnosticKind::Connection);
    assert!(refused.headline.contains("before COPY started"));
    assert!(
        session.user_sql_gate.try_lock().is_ok(),
        "refusal released the queue"
    );

    let checks = std::cell::Cell::new(0);
    let refused_after_begin = session
        .execute_import_while_current(&options, b"id\n2\n".as_slice(), || {
            let check = checks.get();
            checks.set(check + 1);
            // Allow the two checks before BEGIN and retire at COPY admission.
            check < 2
        })
        .await
        .expect_err("retirement before COPY must end the empty wrapper");
    assert_eq!(checks.get(), 3);
    assert!(refused_after_begin.headline.contains("before COPY started"));
    assert_eq!(
        session.transaction_state().await,
        TransactionState::Autocommit
    );

    let rows = single_row(
        &session.client,
        "SELECT count(*) FROM pg_temp.import_approval_queue",
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rows.get(0), Some("0"));
}

#[test]
fn verify_target_session_attrs_enforces_each_policy_without_downgrade() {
    use crate::connection::TargetSessionAttrs;

    let mut base = target("postgres://app:hunter2-secret@db.example.net:5432/orders");

    let cases = [
        // (policy, read_only, in_recovery, expected_err: Option<(requested, observed)>)
        (TargetSessionAttrs::Any, false, false, None),
        (TargetSessionAttrs::Any, true, true, None),
        (TargetSessionAttrs::ReadWrite, false, false, None),
        (
            TargetSessionAttrs::ReadWrite,
            true,
            false,
            Some(("read-write", "read-only")),
        ),
        (TargetSessionAttrs::ReadOnly, true, false, None),
        (
            TargetSessionAttrs::ReadOnly,
            false,
            false,
            Some(("read-only", "read-write")),
        ),
        (TargetSessionAttrs::Primary, false, false, None),
        (
            TargetSessionAttrs::Primary,
            true,
            true,
            Some(("primary", "standby")),
        ),
        (TargetSessionAttrs::Standby, true, true, None),
        (
            TargetSessionAttrs::Standby,
            false,
            false,
            Some(("standby", "primary")),
        ),
    ];

    for (policy, read_only, in_recovery, expected) in cases {
        base.target_session_attrs = policy;
        let result = verify_target_session_attrs(&base, read_only, in_recovery);
        match expected {
            None => assert!(
                result.is_ok(),
                "{policy:?} ro={read_only} rec={in_recovery}: {result:?}"
            ),
            Some((requested, observed)) => {
                let err = result.expect_err("mismatch must be refused");
                assert_eq!(err.kind, DiagnosticKind::Connection);
                assert!(err.headline.contains(requested), "{}", err.headline);
                assert!(err.headline.contains(observed), "{}", err.headline);
                assert!(err.next_action.is_some());
                assert!(
                    !format!("{err:?}").contains("hunter2-secret"),
                    "diagnostic must never leak password"
                );
            }
        }
    }
}

#[test]
fn multi_host_failure_diagnostic_names_every_endpoint_and_redacts_secrets() {
    let resolved = target("postgres://app:hunter2-secret@h1:5432,h2:5433/orders");
    let first = Diagnostic::new(
        DiagnosticKind::Connection,
        "could not reach h1",
        "connecting to h1",
    )
    .likely_cause("postgres://app:hunter2-secret@h1:5432/orders connection refused");
    let second = Diagnostic::new(
        DiagnosticKind::Connection,
        "server is primary, refusing connection because target_session_attrs=standby was requested",
        "verifying session attributes",
    )
    .likely_cause("password=hunter2-secret observed primary");

    let attempts = vec![
        ("h1:5432".to_owned(), summarize_attempt_error(&first)),
        ("h2:5433".to_owned(), summarize_attempt_error(&second)),
    ];
    let combined = multi_host_failure_diagnostic(&resolved, &attempts);
    assert_eq!(combined.kind, DiagnosticKind::Connection);
    assert!(
        combined.headline.contains("h1:5432"),
        "{}",
        combined.headline
    );
    assert!(
        combined.headline.contains("h2:5433"),
        "{}",
        combined.headline
    );
    let cause = combined.likely_cause.as_deref().unwrap_or_default();
    assert!(cause.contains("h1:5432"), "{cause}");
    assert!(cause.contains("h2:5433"), "{cause}");
    assert!(
        !format!("{combined:?}").contains("hunter2-secret"),
        "combined diagnostic must never leak password: {combined:?}"
    );
}

#[tokio::test]
async fn connect_reported_sequential_failover_reports_all_closed_local_candidates() {
    // Bind two ephemeral ports on localhost and drop the listeners immediately
    // so both endpoints deterministically refuse TCP connections.
    let listener1 = std::net::TcpListener::bind("127.0.0.1:0").expect("bind 1");
    let port1 = listener1.local_addr().expect("addr 1").port();
    let listener2 = std::net::TcpListener::bind("127.0.0.1:0").expect("bind 2");
    let port2 = listener2.local_addr().expect("addr 2").port();
    drop(listener1);
    drop(listener2);

    let uri = format!(
        "postgres://app:hunter2-secret@127.0.0.1:{port1},127.0.0.1:{port2}/orders?sslmode=verify-full"
    );
    let resolved = target(&uri);
    assert_eq!(resolved.sslmode, SslMode::VerifyFull);
    let reported = connect_reported(&resolved, Duration::ZERO).await;
    let err = reported.value.expect_err("both closed ports must fail");
    assert_eq!(err.kind, DiagnosticKind::Connection);
    let rendered = format!("{err:?}");
    assert!(
        rendered.contains(&format!("127.0.0.1:{port1}")),
        "{rendered}"
    );
    assert!(
        rendered.contains(&format!("127.0.0.1:{port2}")),
        "{rendered}"
    );
    assert!(!rendered.contains("hunter2-secret"), "{rendered}");
    assert_eq!(resolved.sslmode, SslMode::VerifyFull);
}

#[test]
fn select_preferred_connect_diagnostic_keeps_tls_and_auth_over_trailing_connection_refused() {
    let conn1 = Diagnostic::new(
        DiagnosticKind::Connection,
        "connection refused (1)",
        "connecting",
    );
    let conn2 = Diagnostic::new(
        DiagnosticKind::Connection,
        "connection refused (2)",
        "connecting",
    );
    let tls = Diagnostic::new(DiagnosticKind::Tls, "untrusted issuer", "connecting");
    let auth = Diagnostic::new(
        DiagnosticKind::Authentication,
        "password authentication failed",
        "connecting",
    );

    let chosen_tls_first = select_preferred_connect_diagnostic(Some(tls.clone()), conn2.clone());
    assert_eq!(chosen_tls_first.kind, DiagnosticKind::Tls);
    assert_eq!(chosen_tls_first.headline, "untrusted issuer");

    let chosen_tls_second = select_preferred_connect_diagnostic(Some(conn1.clone()), tls);
    assert_eq!(chosen_tls_second.kind, DiagnosticKind::Tls);

    let chosen_auth_first = select_preferred_connect_diagnostic(Some(auth.clone()), conn2.clone());
    assert_eq!(chosen_auth_first.kind, DiagnosticKind::Authentication);

    let chosen_conn_chain = select_preferred_connect_diagnostic(Some(conn1), conn2);
    assert_eq!(chosen_conn_chain.kind, DiagnosticKind::Connection);
    assert_eq!(chosen_conn_chain.headline, "connection refused (2)");
}

#[test]
fn maintenance_session_guards_refuse_read_only_and_unconfirmed_production() {
    use crate::connection::Environment;
    use crate::ops::{MaintenanceKind, MaintenanceOptions, ReindexScope};

    let info = |environment: Environment, read_only: bool| SessionInfo {
        target: "postgres://reader@127.0.0.1:5432/app".into(),
        database: "app".into(),
        user: "reader".into(),
        server_version: "18.7".into(),
        backend_pid: "42".into(),
        search_path: "\"$user\", public".into(),
        read_only,
        tls: TlsState::Disabled,
        environment,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };

    let kinds = [
        MaintenanceKind::Vacuum {
            full: false,
            freeze: false,
            verbose: false,
            analyze: false,
        },
        MaintenanceKind::Vacuum {
            full: true,
            freeze: false,
            verbose: false,
            analyze: false,
        },
        MaintenanceKind::Analyze { verbose: false },
        MaintenanceKind::Reindex {
            concurrently: false,
            scope: ReindexScope::Table,
        },
        MaintenanceKind::Reindex {
            concurrently: true,
            scope: ReindexScope::Table,
        },
        MaintenanceKind::Cluster { verbose: false },
    ];

    let ro = info(Environment::Local, true);
    for kind in &kinds {
        let err = check_maintenance_session_guards(
            &ro,
            &MaintenanceOptions {
                kind: kind.clone(),
                target: Some("orders".into()),
                confirm_production: true,
            },
        )
        .expect_err("read-only session must refuse every maintenance kind");
        assert_eq!(err.kind, DiagnosticKind::Usage);
        assert!(err.headline.contains("read-only"), "{}", err.headline);
        assert!(
            err.likely_cause
                .as_deref()
                .unwrap_or_default()
                .contains("default_transaction_read_only"),
            "{:?}",
            err.likely_cause
        );
    }

    let prod_rw = info(Environment::Production, false);
    for kind in &kinds {
        let res = check_maintenance_session_guards(
            &prod_rw,
            &MaintenanceOptions {
                kind: kind.clone(),
                target: Some("orders".into()),
                confirm_production: false,
            },
        );
        if kind.needs_production_confirmation() {
            let err = res.expect_err("locking maintenance must require production confirmation");
            assert_eq!(err.kind, DiagnosticKind::Usage);
            assert!(err.headline.starts_with("refusing "), "{}", err.headline);
        } else {
            assert!(res.is_ok(), "{kind:?} should not require confirmation");
        }
        assert!(
            check_maintenance_session_guards(
                &prod_rw,
                &MaintenanceOptions {
                    kind: kind.clone(),
                    target: Some("orders".into()),
                    confirm_production: true,
                },
            )
            .is_ok()
        );
    }
}

#[test]
fn call_routine_timeout_semantics_refuses_non_rollback_timed_procedures() {
    use crate::routine::{RoutineExecutionOptions, RoutineKind, RoutineSignature};
    use std::collections::BTreeMap;

    let signature = |kind: RoutineKind| RoutineSignature {
        oid: 1,
        schema: "public".into(),
        name: "do_work".into(),
        identity: "public.do_work()".into(),
        kind,
        language: "plpgsql".into(),
        return_type: (kind != RoutineKind::Procedure).then(|| "void".into()),
        is_set_returning: false,
        params: Vec::new(),
        source: "BEGIN COMMIT; END;".into(),
        volatility: "volatile".into(),
        security_definer: false,
    };
    let opts = |rollback_savepoint: bool, timeout_ms: Option<u64>| RoutineExecutionOptions {
        args: BTreeMap::new(),
        rollback_savepoint,
        timeout_ms,
    };

    let proc = signature(RoutineKind::Procedure);
    let func = signature(RoutineKind::Function);

    let err = check_routine_timeout_semantics(&proc, &opts(false, Some(5_000)))
        .expect_err("non-rollback timed procedure must be refused");
    assert_eq!(err.kind, DiagnosticKind::Usage);
    assert!(err.headline.contains("procedure"), "{}", err.headline);

    assert!(check_routine_timeout_semantics(&proc, &opts(true, Some(5_000))).is_ok());
    assert!(check_routine_timeout_semantics(&proc, &opts(false, None)).is_ok());
    assert!(check_routine_timeout_semantics(&func, &opts(false, Some(5_000))).is_ok());
}

/// The workbench gives up a session when a background task stopped. The server has
/// to roll back what was open on it, or its locks stay.
#[tokio::test]
async fn a_disconnected_session_leaves_no_transaction_on_the_server() {
    let Some(given_up) = live_session(None).await else {
        return;
    };
    let watcher = live_session(None).await.expect("a second session");
    given_up
        .client
        .batch_execute("BEGIN; LOCK TABLE pg_catalog.pg_largeobject IN ACCESS SHARE MODE")
        .await
        .expect("open a transaction");
    given_up.disconnect();
    assert!(given_up.is_closed());
    assert!(
        given_up.client.batch_execute("SELECT 1").await.is_err(),
        "nothing more is sent on it"
    );
    let pid = &given_up.info.backend_pid;
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let left: i64 = watcher
            .client
            .query_one(
                "SELECT count(*) FROM pg_stat_activity WHERE pid::text = $1",
                &[pid],
            )
            .await
            .expect("read the backends")
            .get(0);
        if left == 0 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the server still has it"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
