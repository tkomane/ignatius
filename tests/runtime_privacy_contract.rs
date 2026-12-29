//! W04 privacy evidence through the production planner and PostgreSQL adapter.
//!
//! Each scenario runs in a separate copy of this test process so the production
//! global tracing subscriber writes only to an isolated profile. These checks
//! exercise the adapter, generated templates, history and diagnostic formats;
//! they do not drive the full-screen review or a packaged release candidate.

#![allow(clippy::print_stderr)]

use ignatius::app::Effect;
use ignatius::config::{Config, Paths};
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::diagnostics::logging::{self, LoggingState};
use ignatius::history::{Entry, History, Outcome, Recorded};
use ignatius::postgres::session::{self, Session};
use ignatius::query::{Cell, ExecutionStatus, JobId, ParameterBindings, UpdateColumn, UpdatePlan};
use secrecy::SecretString;
use std::process::Command;
use std::time::Duration;

const CHILD_SCENARIO: &str = "IGNATIUS_RUNTIME_PRIVACY_CHILD";
const KEY: &str = "w04-update-key-2a9e";
const REPLACEMENT: &str = "w04-update-replacement-7f1c ' \\ unicode ✓";
const TABLE: &str = "runtime_privacy_probe";

fn is_child(scenario: &str) -> bool {
    std::env::var(CHILD_SCENARIO).as_deref() == Ok(scenario)
}

fn isolated_child(test_name: &str, scenario: &str) -> Option<tempfile::TempDir> {
    let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    };
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is empty");
        return None;
    }

    let evidence = tempfile::tempdir().expect("isolated privacy profile");
    let output = Command::new(std::env::current_exe().expect("current test executable"))
        .args(["--exact", test_name, "--nocapture"])
        .env(CHILD_SCENARIO, scenario)
        .env("IGNATIUS_TEST_PG_URI", uri)
        .env("IGNATIUS_CONFIG_DIR", evidence.path())
        .env("IGNATIUS_DATA_DIR", evidence.path().join("data"))
        .env("IGNATIUS_LOG", "debug")
        .output()
        .expect("run isolated production-adapter privacy scenario");
    assert!(
        output.status.success(),
        "the isolated {scenario} scenario failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for stream in [&output.stdout, &output.stderr] {
        assert_no_values(&String::from_utf8_lossy(stream), "child process output");
    }
    Some(evidence)
}

struct Fixture {
    paths: Paths,
    runtime: tokio::runtime::Runtime,
    session: Session,
}

impl Fixture {
    fn open() -> Self {
        let paths = Paths::resolve();
        assert!(matches!(
            logging::init(&paths.log_dir),
            LoggingState::Enabled { .. }
        ));
        let uri = std::env::var("IGNATIUS_TEST_PG_URI").expect("injected fixture URI");
        let target = resolve(
            Some(&uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &Config::default().connection,
        )
        .expect("synthetic target resolves without reading the owner's environment or files");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(90)))
            .expect("disposable PostgreSQL session");
        Self {
            paths,
            runtime,
            session,
        }
    }

    fn plan(&self, replacement: &str, column_definition: &str, initial: &str) -> UpdatePlan {
        let setup = format!(
            "CREATE TEMP TABLE {TABLE} (id text PRIMARY KEY, note {column_definition}); \
             INSERT INTO {TABLE} VALUES ('{KEY}', '{initial}'); \
             SET search_path TO pg_temp"
        );
        let created = self
            .runtime
            .block_on(self.session.execute(&setup, 10, JobId(701)));
        assert_eq!(created.status, ExecutionStatus::Succeeded);

        let source_sql = format!("SELECT id, note FROM {TABLE}");
        let selected = self
            .runtime
            .block_on(self.session.execute(&source_sql, 10, JobId(702)));
        assert_eq!(selected.status, ExecutionStatus::Succeeded);
        let set = selected.statements[0]
            .result_set
            .as_ref()
            .expect("selected retained row");
        assert_eq!(set.rows.len(), 1);
        let source = ignatius::query::parse_update_source(&source_sql, &set.columns, 1)
            .expect("supported direct source");
        let relation = self
            .runtime
            .block_on(self.session.update_relation(None, TABLE))
            .expect("live relation metadata");
        assert!(relation.readable && relation.writable);
        let columns = relation
            .columns
            .iter()
            .map(|column| UpdateColumn {
                name: column.name.clone(),
                primary_key: column.primary_key,
            })
            .collect::<Vec<_>>();
        ignatius::query::plan_update(
            &source,
            &relation.schema,
            &relation.relation,
            &set.columns,
            &set.rows[0],
            &columns,
            replacement,
        )
        .expect("generated update plan")
    }
}

fn assert_no_values(text: &str, surface: &str) {
    for value in [
        KEY.to_owned(),
        "w04-update-replacement-7f1c".to_owned(),
        KEY.to_uppercase(),
        "w04-update-replacement-7f1c".to_uppercase(),
        KEY.chars().rev().collect(),
        REPLACEMENT.chars().rev().collect(),
        REPLACEMENT.chars().take(12).collect(),
        REPLACEMENT
            .chars()
            .take(12)
            .collect::<String>()
            .to_uppercase(),
    ] {
        assert!(
            !text.contains(&value),
            "a bound generated-update value reached {surface}"
        );
    }
}

fn capture_diagnostic(paths: &Paths, diagnostic: &ignatius::diagnostics::Diagnostic, state: &str) {
    assert!(
        diagnostic
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == state),
        "the scenario did not produce its expected server SQLSTATE"
    );
    std::fs::write(
        paths.data_dir.join("diagnostic.txt"),
        format!(
            "{}\n{}\n{diagnostic:?}",
            diagnostic.render_plain(true),
            diagnostic.to_json()
        ),
    )
    .expect("capture actual diagnostic surfaces");
}

fn value_bindings() -> ParameterBindings {
    ParameterBindings::from_secrets(
        vec!["value".into()],
        vec![SecretString::from(REPLACEMENT.to_owned())],
    )
    .expect("synthetic value binding")
}

fn assert_update_log(paths: &Paths) {
    let log = std::fs::read_to_string(paths.log_dir.join("ignatius.log"))
        .expect("production debug log exists");
    assert!(
        log.contains("job=703 statement_chars="),
        "the generated update produced no statement descriptor"
    );
    assert_no_values(&log, "debug log");
    assert!(!log.contains(TABLE), "SQL text reached the debug log");
    assert!(
        !log.contains("tokio_postgres"),
        "dependency tracing reached the debug log"
    );
}

#[test]
fn a_successful_generated_update_keeps_bound_values_out_of_runtime_storage() {
    if is_child("success") {
        let fixture = Fixture::open();
        let plan = fixture.plan(REPLACEMENT, "text", "before");
        let reviewed = plan.bound_sql().expect("bound review statement");
        assert!(reviewed.contains(KEY));
        assert!(reviewed.contains("w04-update-replacement-7f1c"));
        let applied = fixture
            .runtime
            .block_on(fixture.session.execute_with_parameters(
                &plan.sql_template,
                &plan.parameters,
                10,
                JobId(703),
            ));
        assert_eq!(applied.status, ExecutionStatus::Succeeded);
        assert_eq!(applied.statements[0].rows_affected, Some(1));
        assert!(applied.error.is_none());
        let after = fixture.runtime.block_on(fixture.session.execute(
            &format!("SELECT note FROM {TABLE}"),
            10,
            JobId(704),
        ));
        assert_eq!(after.status, ExecutionStatus::Succeeded);
        let rows = &after.statements[0]
            .result_set
            .as_ref()
            .expect("after row")
            .rows;
        assert_eq!(**rows, [vec![Cell::Text(REPLACEMENT.into())]]);

        let entry = Entry::now(
            &fixture.session.info().target,
            &fixture.session.info().database,
            "test",
            &plan.sql_template,
            Outcome::from_status(&applied.status),
            applied.elapsed,
        );
        let history = History::open(&fixture.paths, &Config::default().history, false);
        assert_eq!(
            history.record(&entry).expect("record template"),
            Recorded::Written
        );
        assert_eq!(history.entries().expect("read history"), vec![entry]);
        let effect = Effect::ExecuteParameterized {
            job: JobId(703),
            sql: plan.sql_template,
            parameters: plan.parameters,
        };
        std::fs::write(
            fixture.paths.data_dir.join("effect-debug.txt"),
            format!("{effect:?}"),
        )
        .expect("capture effect Debug surface");
        return;
    }

    let Some(evidence) = isolated_child(
        "a_successful_generated_update_keeps_bound_values_out_of_runtime_storage",
        "success",
    ) else {
        return;
    };
    let paths = Paths::rooted_at(evidence.path());
    assert_update_log(&paths);
    let history = std::fs::read_to_string(&paths.history_file).expect("recorded history file");
    assert!(history.contains(":__ignatius_new_value"));
    assert!(history.contains(":__ignatius_key_0"));
    assert_no_values(&history, "history file");
    let debug = std::fs::read_to_string(paths.data_dir.join("effect-debug.txt"))
        .expect("captured effect Debug surface");
    assert!(debug.contains("ExecuteParameterized"));
    assert_no_values(&debug, "effect Debug output");
}

#[test]
fn a_rejected_generated_update_keeps_bound_values_out_of_server_diagnostics() {
    if is_child("constraint-failure") {
        let fixture = Fixture::open();
        let plan = fixture.plan(REPLACEMENT, "text CHECK (note = 'before')", "before");
        let rejected = fixture
            .runtime
            .block_on(fixture.session.execute_with_parameters(
                &plan.sql_template,
                &plan.parameters,
                10,
                JobId(703),
            ));
        assert_eq!(rejected.status, ExecutionStatus::Failed);
        let diagnostic = rejected.error.expect("server constraint diagnostic");
        capture_diagnostic(&fixture.paths, &diagnostic, "23514");
        return;
    }

    let Some(evidence) = isolated_child(
        "a_rejected_generated_update_keeps_bound_values_out_of_server_diagnostics",
        "constraint-failure",
    ) else {
        return;
    };
    let paths = Paths::rooted_at(evidence.path());
    assert_update_log(&paths);
    let diagnostic = std::fs::read_to_string(paths.data_dir.join("diagnostic.txt"))
        .expect("actual server diagnostic evidence");
    assert!(
        diagnostic.contains("23514"),
        "no server constraint failure was exercised"
    );
    assert_no_values(&diagnostic, "plain/JSON/Debug server diagnostics");
}

#[test]
fn a_parameterized_type_error_keeps_its_successful_prefix_without_replay_or_value_disclosure() {
    if is_child("type-error") {
        let fixture = Fixture::open();
        let setup = fixture.runtime.block_on(fixture.session.execute(
            "CREATE TEMP TABLE runtime_privacy_count (n integer)",
            10,
            JobId(700),
        ));
        assert_eq!(setup.status, ExecutionStatus::Succeeded);
        let failed = fixture
            .runtime
            .block_on(fixture.session.execute_with_parameters(
                "INSERT INTO runtime_privacy_count VALUES (1); \
             SELECT :value::integer; \
             INSERT INTO runtime_privacy_count VALUES (2)",
                &value_bindings(),
                10,
                JobId(703),
            ));
        assert_eq!(failed.status, ExecutionStatus::Failed);
        assert_eq!(
            failed.statements.len(),
            1,
            "only the successful prefix is retained"
        );
        assert_eq!(failed.statements[0].rows_affected, Some(1));
        assert_eq!(
            failed.transaction,
            ignatius::query::result::TransactionState::Autocommit
        );
        let diagnostic = failed.error.expect("server invalid-input diagnostic");
        assert_eq!(diagnostic.statement_number, Some(2));
        capture_diagnostic(&fixture.paths, &diagnostic, "22P02");
        let count = fixture.runtime.block_on(fixture.session.execute(
            "SELECT count(*) FROM runtime_privacy_count",
            10,
            JobId(704),
        ));
        assert_eq!(count.status, ExecutionStatus::Succeeded);
        assert_eq!(
            count.statements[0]
                .result_set
                .as_ref()
                .expect("prefix count")
                .rows,
            vec![vec![Cell::Text("1".into())]],
            "the prefix must execute once and the suffix must never run"
        );
        return;
    }
    let Some(evidence) = isolated_child(
        "a_parameterized_type_error_keeps_its_successful_prefix_without_replay_or_value_disclosure",
        "type-error",
    ) else {
        return;
    };
    let paths = Paths::rooted_at(evidence.path());
    assert_update_log(&paths);
    let diagnostic = std::fs::read_to_string(paths.data_dir.join("diagnostic.txt"))
        .expect("actual invalid-input diagnostic");
    assert!(diagnostic.contains("22P02"));
    assert_no_values(&diagnostic, "invalid-input diagnostic formats");
}

#[test]
fn a_parameterized_stream_omits_transformed_values_from_server_errors() {
    if is_child("stream-error") {
        let fixture = Fixture::open();
        let result = fixture
            .runtime
            .block_on(fixture.session.stream_with_parameters(
                "SELECT upper(left(:value, 12))::integer",
                &value_bindings(),
                &mut |_| Ok(()),
            ));
        let Err(ignatius::postgres::session::StreamStop::Server(diagnostic)) = result else {
            panic!("the export must fail with a server invalid-input diagnostic");
        };
        assert_eq!(diagnostic.statement_number, Some(1));
        capture_diagnostic(&fixture.paths, &diagnostic, "22P02");
        return;
    }
    let Some(evidence) = isolated_child(
        "a_parameterized_stream_omits_transformed_values_from_server_errors",
        "stream-error",
    ) else {
        return;
    };
    let paths = Paths::rooted_at(evidence.path());
    let diagnostic = std::fs::read_to_string(paths.data_dir.join("diagnostic.txt"))
        .expect("actual stream diagnostic");
    assert!(diagnostic.contains("22P02"));
    assert_no_values(&diagnostic, "parameterized stream diagnostic formats");
}

#[test]
fn parameterized_notice_privacy_covers_the_backlog_and_late_messages_after_stream_failure() {
    if is_child("late-notices") {
        let fixture = Fixture::open();
        let ordinary = fixture.runtime.block_on(fixture.session.execute(
            "DO $$ BEGIN RAISE NOTICE 'ordinary visible notice'; END $$",
            10,
            JobId(700),
        ));
        assert_eq!(ordinary.status, ExecutionStatus::Succeeded);
        assert!(
            ordinary.statements[0]
                .notices
                .iter()
                .any(|notice| { notice.message == "ordinary visible notice" })
        );

        let setup = fixture.runtime.block_on(fixture.session.execute(
            "CREATE FUNCTION pg_temp.runtime_privacy_emit(value text) RETURNS integer \
             LANGUAGE plpgsql AS $$ BEGIN \
             PERFORM pg_sleep(0.05); \
             RAISE NOTICE 'upper:% reverse:% truncated:%', upper(value), reverse(value), left(value, 12); \
             RETURN 1; END $$",
            10,
            JobId(701),
        ));
        assert_eq!(setup.status, ExecutionStatus::Succeeded);
        // A controlled dropped ordinary stream leaves its received notice in
        // the bounded idle inbox. A positive owned-backend PgSleep barrier
        // avoids depending only on a scheduling delay for that pending state.
        fixture.runtime.block_on(async {
            let uri=std::env::var("IGNATIUS_TEST_PG_URI").expect("synthetic URI");
            let target=resolve(Some(&uri),&ConnectionArgs::default(),&EnvSnapshot::default(),&Config::default().connection).unwrap().for_object_tree();
            let monitor=session::connect_reported(&target,Duration::from_secs(60)).await.value.unwrap();
            let pid=fixture.session.info().backend_pid.parse::<u32>().unwrap();
            let cancel=fixture.session.cancel_handle();
            let mut sink=|_| Ok(());
            let mut pending=Box::pin(fixture.session.stream_reported(
                "DO $$ BEGIN RAISE NOTICE 'backlog notice'; END $$; SELECT pg_sleep(120)",
                &mut sink,
            ));
            let reached=tokio::time::timeout(Duration::from_secs(60),async {
                loop {
                    tokio::select! { _=&mut pending=>panic!("ordinary backlog stream completed before owned barrier"), _=tokio::time::sleep(Duration::from_millis(10))=>{} }
                    let observed=monitor.execute(&format!("SELECT wait_event FROM pg_stat_activity WHERE pid={pid}"),1,JobId(702)).await;
                    assert_eq!(observed.status,ExecutionStatus::Succeeded);
                    if observed.statements[0].result_set.as_ref().is_some_and(|set|set.rows.iter().any(|row|row==&vec![Cell::Text("PgSleep".into())])) {break;}
                }
            }).await;
            drop(pending);
            let delivered=tokio::time::timeout(Duration::from_secs(30),cancel.cancel()).await;
            assert!(delivered.is_ok_and(|result|result.is_ok()));
            assert!(reached.is_ok(),"positive ordinary stream backlog barrier");
            fixture.session.schemas().await.expect("owned cancellation protocol barrier");
        });

        let stopped = fixture
            .runtime
            .block_on(fixture.session.stream_with_parameters_reported(
                "SELECT :value AS intentional_result; SELECT pg_temp.runtime_privacy_emit(:value)",
                &value_bindings(),
                &mut |_| Err(std::io::Error::other("synthetic export sink stopped")),
            ));
        assert!(matches!(
            stopped.value,
            Err(ignatius::postgres::session::StreamStop::Sink(_))
        ));
        let mut notices = stopped.notice_report.unattributed;
        // This round trip is a test protocol barrier: all later statements in
        // the prior Query message precede it. Report ownership may span the
        // stopped operation, the barrier operation, and a final typed idle drain.
        let barrier = fixture
            .runtime
            .block_on(fixture.session.stream_reported("SELECT 1", &mut |_| Ok(())));
        assert_eq!(
            barrier.value.expect("complete the notice protocol barrier"),
            1
        );
        notices.extend(barrier.notice_report.unattributed);
        if let Some(report) = fixture.session.take_connection_notice_report() {
            notices.extend(report.unattributed);
        }
        assert_eq!(
            notices.len(),
            2,
            "both queued and late notices must be observed"
        );
        for notice in &notices {
            assert!(notice.message.contains("omitted"));
            assert_eq!(notice.severity, "NOTICE");
            assert_eq!(notice.code.as_deref(), Some("00000"));
        }

        let later = fixture.runtime.block_on(fixture.session.execute(
            "DO $$ BEGIN RAISE NOTICE 'later ordinary notice'; END $$",
            10,
            JobId(704),
        ));
        assert_eq!(later.status, ExecutionStatus::Succeeded);
        assert_eq!(later.statements[0].notices.len(), 1);
        assert!(later.statements[0].notices[0].message.contains("omitted"));
        std::fs::write(
            fixture.paths.data_dir.join("notices.txt"),
            format!("{notices:?}\n{:?}", later.statements[0].notices),
        )
        .expect("capture queued, late and subsequent notice surfaces");
        return;
    }

    let Some(evidence) = isolated_child(
        "parameterized_notice_privacy_covers_the_backlog_and_late_messages_after_stream_failure",
        "late-notices",
    ) else {
        return;
    };
    let paths = Paths::rooted_at(evidence.path());
    let notices = std::fs::read_to_string(paths.data_dir.join("notices.txt"))
        .expect("actual notice evidence");
    assert_eq!(notices.matches("omitted").count(), 3);
    assert_no_values(&notices, "queued and late notice representations");
    assert!(!notices.contains("backlog notice"));
    assert!(!notices.contains("later ordinary notice"));
    let log =
        std::fs::read_to_string(paths.log_dir.join("ignatius.log")).expect("production debug log");
    assert_no_values(&log, "notice scenario debug log");
}

#[test]
fn w04_exotic_authorization_header_and_json_shapes_are_redacted() {
    let sentinels = [
        (
            "Authorization: Bearer secret_tok_alpha_999",
            "secret_tok_alpha_999",
        ),
        (
            "authorization: bearer secret_tok_beta_888",
            "secret_tok_beta_888",
        ),
        (
            "Proxy-Authorization: Basic dXNlcjpzZWNyZXQ=",
            "dXNlcjpzZWNyZXQ=",
        ),
        (
            "postgres://admin:top_secret_pw@db.internal:5432/prod",
            "top_secret_pw",
        ),
    ];

    for (input, sentinel) in sentinels {
        let redacted = ignatius::diagnostics::redaction::redact_text(input);
        assert!(
            !redacted.contains(sentinel),
            "sentinel {sentinel} leaked in redacted output: {redacted}"
        );
    }

    // JSON-wrapped structure testing multiple secret shapes in one document
    let json_corpus = serde_json::json!({
        "auth_title": "Authorization: Bearer secret_tok_alpha_999",
        "auth_lower": "authorization: bearer secret_tok_beta_888",
        "proxy_auth": "Proxy-Authorization: Basic dXNlcjpzZWNyZXQ=",
        "database_uri": "postgres://admin:top_secret_pw@db.internal:5432/prod",
    })
    .to_string();

    let redacted_json = ignatius::diagnostics::redaction::redact_text(&json_corpus);
    for sentinel in [
        "secret_tok_alpha_999",
        "secret_tok_beta_888",
        "dXNlcjpzZWNyZXQ=",
        "top_secret_pw",
    ] {
        assert!(
            !redacted_json.contains(sentinel),
            "sentinel {sentinel} leaked in redacted JSON corpus: {redacted_json}"
        );
    }
}

#[test]
fn w04_secret_string_and_parameter_bindings_never_leak_in_debug_or_panic_payloads() {
    let sentinel = "w04_ultra_secret_param_value";
    let secret = SecretString::from(sentinel.to_owned());
    let debug_secret = format!("{secret:?}");
    assert!(
        !debug_secret.contains(sentinel),
        "SecretString leaked secret sentinel in Debug representation: {debug_secret}"
    );

    let bindings = ParameterBindings::from_secrets(
        vec!["sensitive_param".into()],
        vec![SecretString::from(sentinel.to_owned())],
    )
    .expect("parameter bindings");

    let debug_bindings = format!("{bindings:?}");
    assert!(
        !debug_bindings.contains(sentinel),
        "ParameterBindings leaked secret sentinel in Debug representation: {debug_bindings}"
    );

    let effect = Effect::ExecuteParameterized {
        job: JobId(999),
        sql: "SELECT :sensitive_param AS revealed".to_owned(),
        parameters: bindings,
    };

    let debug_effect = format!("{effect:?}");
    assert!(
        !debug_effect.contains(sentinel),
        "Effect::ExecuteParameterized leaked secret sentinel in Debug representation: {debug_effect}"
    );

    // Verify panic payload formatting when wrapping secret values
    let panic_result = std::panic::catch_unwind(|| {
        let panic_secret = SecretString::from("w04_ultra_secret_param_value".to_owned());
        panic!("controlled panic with secret: {panic_secret:?}");
    });
    assert!(panic_result.is_err());
    let panic_err = panic_result.unwrap_err();
    let panic_msg = panic_err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic_err.downcast_ref::<&str>().copied())
        .unwrap_or_default();
    assert!(
        !panic_msg.contains(sentinel),
        "panic payload leaked secret sentinel: {panic_msg}"
    );
}

#[test]
fn w04_history_secret_filter_rejects_case_and_identifier_variations() {
    let temp_dir = tempfile::tempdir().expect("isolated temporary history directory");
    let history_file = temp_dir.path().join("history.jsonl");
    let history = History::at(&history_file, 100);

    let test_statements = [
        "ALTER USER app WITH PASSWORD 'secret_pass_123'",
        "CREATE USER reporter WITH PassWord 'secret_pass_456'",
        "SELECT * FROM credentials WHERE api_key = 'live_key_789'",
        "UPDATE auth_cache SET secret_token = 'tok_abc'",
        "SELECT token FROM sessions WHERE header = 'Bearer xyz'",
        "SELECT 'Bearer xyz' AS token",
    ];

    for sql in test_statements {
        let entry = Entry::now(
            "postgres://localhost:5432/app",
            "app",
            "test",
            sql,
            Outcome::Succeeded,
            Duration::from_millis(5),
        );

        let record_outcome = history.record(&entry).expect("record history entry");
        assert_eq!(
            record_outcome,
            Recorded::LooksLikeACredential,
            "statement containing credential variation must be rejected: {sql}"
        );
    }

    let entries = history.entries().expect("read history entries");
    assert!(
        entries.is_empty(),
        "history file must not persist any credential-bearing statements: {entries:?}"
    );
    assert!(
        !history_file.exists(),
        "history file must not be created on disk when every entry is rejected"
    );
}
