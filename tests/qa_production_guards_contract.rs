//! QA contract for writes on production, maintenance on a read-only
//! connection, and the time limit of a routine call.
//!
//! Each live test works in a schema of its own on the disposable server, and
//! says so aloud when there is no server.

#![allow(clippy::print_stderr)]

use ignatius::app::model::RoutineRunnerState;
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::Session;
use ignatius::postgres::session::{StatementCancellation, connect};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::routine::{RoutineCall, RoutineExecutionResult, RoutineSignature};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

fn server() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

fn run_in(root: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", root.join("config"))
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .env("PGPASSFILE", root.join("absent.pgpass"))
        .env_remove("IGNATIUS_LOG")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius")
}

fn run(args: &[&str]) -> Output {
    let root = tempfile::tempdir().expect("private directories");
    run_in(root.path(), args)
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

/// The rows of `sql` as CSV without a header.
#[track_caller]
fn rows(uri: &str, sql: &str) -> String {
    let output = run(&["query", uri, "--format", "csv", "--no-header", "-c", sql]);
    assert_eq!(code(&output), 0, "{sql}: {}", said(&output));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A schema that is dropped when the test ends, however it ends.
struct Schema {
    uri: String,
    name: String,
}

impl Schema {
    fn new(uri: &str, subject: &str) -> Self {
        let name = format!("qa_prod_{subject}_{}", std::process::id());
        rows(uri, &format!("CREATE SCHEMA {name}"));
        Self {
            uri: uri.to_owned(),
            name,
        }
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA {} CASCADE", self.name);
        let _ = run(&["query", &self.uri, "-c", &drop]);
    }
}

async fn open(uri: &str) -> Session {
    let target = resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("the fixture's address resolves");
    connect(&target, Duration::ZERO)
        .await
        .expect("the fixture connects")
}

/// The first value of the last statement, on a session that must be usable.
async fn value(session: &Session, sql: &str) -> String {
    let execution = session.execute(sql, 10, JobId(1)).await;
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{sql}: {execution:?}"
    );
    execution
        .statements
        .last()
        .and_then(|statement| statement.result_set.as_ref())
        .and_then(|set| set.rows.first()?.first()?.raw().map(str::to_owned))
        .unwrap_or_default()
}

async fn signature(session: &Session, schema: &str, name: &str) -> RoutineSignature {
    session
        .discover_routines(Some(schema), Some(name))
        .await
        .expect("the routine list")
        .pop()
        .expect("the routine exists")
}

/// The call that the workbench makes for `routine` with rollback off.
fn kept(routine: RoutineSignature) -> RoutineCall {
    RoutineRunnerState {
        routines: vec![routine],
        rollback_savepoint: false,
        ..RoutineRunnerState::default()
    }
    .call()
    .expect("a routine is selected")
}

async fn call(session: &Session, call: &RoutineCall) -> Result<RoutineExecutionResult, Diagnostic> {
    session
        .call_routine(call, &StatementCancellation::new())
        .await
}

/// A plain `DELETE`, and two that do not begin with that word.
#[test]
fn a_runbook_deletes_on_production_only_when_production_is_confirmed() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "runbook");
    let table = format!("{}.orders", schema.name);
    let fill = format!("INSERT INTO {table} SELECT generate_series(1, 3)");
    rows(&uri, &format!("CREATE TABLE {table} (id integer)"));
    let count = format!("SELECT count(*) FROM {table}");
    let root = tempfile::tempdir().expect("private directories");
    let file = root.path().join("ops.md");
    let path = file.to_str().expect("UTF-8 path");

    for delete in [
        format!("DELETE FROM {table}"),
        format!("SELECT 1; DELETE FROM {table}"),
        format!("WITH gone AS (DELETE FROM {table} RETURNING id) SELECT count(*) FROM gone"),
        format!("EXPLAIN ANALYZE DELETE FROM {table}"),
    ] {
        rows(&uri, &fill);
        std::fs::write(
            &file,
            format!(
                "```sql\n-- @name: look\n{count};\n```\n\n\
                 ```sql\n-- @name: wipe\n-- @readonly\n{delete};\n```\n"
            ),
        )
        .expect("write the runbook");
        let base = ["runbook", &uri, "-f", path, "--environment", "production"];
        let with = |more: &[&str]| run(&[&base[..], more].concat());

        for more in [
            &["--allow-writes"][..],
            &["--allow-writes", "--cell", "wipe"],
            &["--allow-writes", "--format", "json"],
        ] {
            let refused = with(more);
            assert_eq!(code(&refused), 2, "{delete}: {}", said(&refused));
            assert!(said(&refused).contains("--confirm-production"), "{delete}");
            assert!(refused.stdout.is_empty(), "no cell ran: {}", said(&refused));
        }
        // The confirmation alone does not let a cell write.
        let blocked = with(&["--confirm-production"]);
        assert_eq!(code(&blocked), 1, "{delete}: {}", said(&blocked));
        assert_eq!(rows(&uri, &count), "3", "{delete}");
        // A cell that only reads needs no confirmation.
        let read = with(&["--allow-writes", "--cell", "look"]);
        assert_eq!(code(&read), 0, "{delete}: {}", said(&read));

        let ran = with(&["--allow-writes", "--confirm-production"]);
        assert_eq!(code(&ran), 0, "{delete}: {}", said(&ran));
        assert_eq!(rows(&uri, &count), "0", "{delete}");
    }
}

/// The flag, and a session that is read-only only because the server says so.
#[test]
fn maintenance_leaves_a_read_only_connection_alone() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "maintain");
    let table = format!("{}.orders", schema.name);
    rows(
        &uri,
        &format!("CREATE TABLE {table} (id integer PRIMARY KEY)"),
    );
    let file = format!("SELECT pg_relation_filenode('{table}_pkey')");
    let before = rows(&uri, &file);
    let joiner = if uri.contains('?') { '&' } else { '?' };
    let by_server = format!("{uri}{joiner}options=-c%20default_transaction_read_only%3Don");

    for target in [&["--read-only", &uri][..], &[&by_server]] {
        for action in [
            &["vacuum", &table][..],
            &["vacuum", "--full", &table],
            &["analyze", &table],
            &["reindex", &table],
        ] {
            let refused = run(&[&["maintain"], target, action].concat());
            assert_eq!(code(&refused), 2, "{action:?}: {}", said(&refused));
            assert!(said(&refused).contains("read-only"), "{}", said(&refused));
        }
        let progress = run(&[&["maintain"], target, &["progress"]].concat());
        assert_eq!(code(&progress), 0, "{}", said(&progress));
    }
    assert_eq!(rows(&uri, &file), before, "no index was built again");

    let ran = run(&["maintain", &uri, "reindex", &table]);
    assert_eq!(code(&ran), 0, "{}", said(&ran));
    assert_ne!(rows(&uri, &file), before);
}

fn slow_function(uri: &str, schema: &str) -> String {
    let name = format!("{schema}.slow");
    rows(
        uri,
        &format!(
            "CREATE FUNCTION {name}() RETURNS integer LANGUAGE plpgsql AS \
             $$ BEGIN PERFORM pg_sleep(25); RETURN 1; END $$"
        ),
    );
    name
}

#[test]
fn a_profile_ends_a_slow_sample_call_after_ten_seconds_and_says_so() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "profile");
    let slow = slow_function(&uri, &schema.name);

    let started = Instant::now();
    let profile = run(&["profile-routine", &uri, &slow, "--format", "json"]);
    let took = started.elapsed();
    assert_eq!(code(&profile), 0, "{}", said(&profile));
    let report: serde_json::Value = serde_json::from_slice(&profile.stdout).expect("JSON");
    let error = report["sample_call_error"]["message"]
        .as_str()
        .unwrap_or_default();
    assert!(error.contains("statement timeout"), "{report}");
    assert!(
        (Duration::from_secs(10)..Duration::from_secs(20)).contains(&took),
        "{took:?}"
    );
}

/// The limit of the sample call is a ceiling. It must not lengthen the one that
/// the user asked for.
#[test]
fn a_profile_keeps_a_shorter_limit_that_the_user_gave() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "shorter");
    let slow = slow_function(&uri, &schema.name);

    let started = Instant::now();
    let profile = run(&["profile-routine", &uri, &slow, "--statement-timeout", "1"]);
    let took = started.elapsed();
    assert_eq!(code(&profile), 0, "{}", said(&profile));
    assert!(said(&profile).contains("statement timeout"));
    assert!(took < Duration::from_secs(8), "1 s became {took:?}");
}

/// The same in the workbench, on the user's own session.
#[tokio::test]
async fn a_routine_call_keeps_a_shorter_limit_of_its_session() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "session");
    rows(
        &uri,
        &format!(
            "CREATE FUNCTION {}.lim() RETURNS text LANGUAGE sql AS \
             $$ SELECT current_setting('statement_timeout') $$",
            schema.name
        ),
    );
    let session = open(&uri).await;
    let lim = kept(signature(&session, &schema.name, "lim").await);
    let limit = |result: RoutineExecutionResult| result.rows[0][0].raw().map(str::to_owned);

    value(&session, "SET statement_timeout = '1min'").await;
    let result = call(&session, &lim).await.expect("the call");
    assert_eq!(limit(result).as_deref(), Some("30s"));

    value(&session, "SET statement_timeout = '5s'").await;
    let result = call(&session, &lim).await.expect("the call");
    assert_eq!(limit(result).as_deref(), Some("5s"));
    assert_eq!(value(&session, "SHOW statement_timeout").await, "5s");
}

/// `seed` is documented to hold each statement to 30 seconds, and not to read
/// `[query]`. The rows record the limit that they were written under.
#[test]
fn seed_keeps_its_documented_statement_limit() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "seed");
    let table = format!("{}.t", schema.name);
    rows(
        &uri,
        &format!("CREATE TABLE {table} (id integer, seen text)"),
    );
    rows(
        &uri,
        &format!(
            "CREATE FUNCTION {}.note() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN NEW.seen := current_setting('statement_timeout'); RETURN NEW; END $$",
            schema.name
        ),
    );
    rows(
        &uri,
        &format!(
            "CREATE TRIGGER note BEFORE INSERT ON {table} FOR EACH ROW \
             EXECUTE FUNCTION {}.note()",
            schema.name
        ),
    );
    let root = tempfile::tempdir().expect("private directories");
    let config = root.path().join("config");
    std::fs::create_dir_all(&config).expect("config directory");
    let mut seen = Vec::new();
    for text in ["", "[query]\nstatement-timeout-ms = 61000\n"] {
        std::fs::write(config.join("config.toml"), text).expect("write the configuration");
        let seeded = run_in(
            root.path(),
            &["seed", &uri, "--table", &table, "--rows", "1", "--insert"],
        );
        assert_eq!(code(&seeded), 0, "{}", said(&seeded));
        seen.push(rows(&uri, &format!("SELECT DISTINCT seen FROM {table}")));
        rows(&uri, &format!("DELETE FROM {table}"));
    }
    assert_eq!(seen, ["30s", "30s"]);
}

#[tokio::test]
async fn a_procedure_that_commits_still_runs_with_rollback_off() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "procedure");
    let name = &schema.name;
    rows(&uri, &format!("CREATE TABLE {name}.steps (id integer)"));
    rows(
        &uri,
        &format!(
            "CREATE PROCEDURE {name}.batches() LANGUAGE plpgsql AS $$ BEGIN \
             INSERT INTO {name}.steps VALUES (1); COMMIT; \
             INSERT INTO {name}.steps VALUES (2); ROLLBACK; \
             INSERT INTO {name}.steps VALUES (3); END $$"
        ),
    );
    let session = open(&uri).await;
    let batches = kept(signature(&session, name, "batches").await);
    let result = call(&session, &batches).await.expect("the procedure runs");
    assert!(!result.rolled_back);
    assert_eq!(
        rows(
            &uri,
            &format!("SELECT string_agg(id::text, ',' ORDER BY id) FROM {name}.steps")
        ),
        "\"1,3\""
    );
}

/// The limit undoes the call and leaves the session outside a transaction, and
/// so does a check that fails only at the end.
#[tokio::test]
async fn a_function_that_fails_with_rollback_off_keeps_nothing() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "failed");
    let name = &schema.name;
    rows(
        &uri,
        &format!("CREATE TABLE {name}.t (id integer UNIQUE DEFERRABLE INITIALLY DEFERRED)"),
    );
    for (function, rest) in [
        ("slow", "PERFORM pg_sleep(25);".to_owned()),
        // It cannot lift the limit of the call it is in.
        (
            "stubborn",
            "SET statement_timeout = 0; PERFORM pg_sleep(25);".to_owned(),
        ),
        ("late", format!("INSERT INTO {name}.t VALUES (1);")),
    ] {
        rows(
            &uri,
            &format!(
                "CREATE FUNCTION {name}.{function}() RETURNS void LANGUAGE plpgsql AS \
                 $$ BEGIN INSERT INTO {name}.t VALUES (1); {rest} END $$"
            ),
        );
    }
    let session = open(&uri).await;
    for (function, kind) in [
        ("slow", DiagnosticKind::Cancelled),
        ("stubborn", DiagnosticKind::Cancelled),
        ("late", DiagnosticKind::Query),
    ] {
        let mut failing = kept(signature(&session, name, function).await);
        assert_eq!(failing.options.timeout_ms, Some(30_000));
        failing.options.timeout_ms = Some(400);
        let error = call(&session, &failing).await.expect_err("it fails");
        assert_eq!(error.kind, kind, "{function}: {error:?}");
        // Refused inside a transaction, so this also proves there is none.
        value(&session, &format!("VACUUM {name}.t")).await;
        assert_eq!(value(&session, "SHOW statement_timeout").await, "0");
        let left = rows(&uri, &format!("SELECT count(*) FROM {name}.t"));
        assert_eq!(left, "0", "{function}");
    }
}

/// A deferred trigger speaks at the commit, which belongs to the call.
#[tokio::test]
async fn what_a_deferred_trigger_says_stays_with_the_routine_call() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "deferred");
    let name = &schema.name;
    for sql in [
        format!("CREATE TABLE {name}.t (id integer)"),
        format!(
            "CREATE FUNCTION {name}.say() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN RAISE NOTICE 'checked at commit'; RETURN NULL; END $$"
        ),
        format!(
            "CREATE CONSTRAINT TRIGGER say AFTER INSERT ON {name}.t \
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION {name}.say()"
        ),
        format!(
            "CREATE FUNCTION {name}.add() RETURNS void LANGUAGE sql AS \
             $$ INSERT INTO {name}.t VALUES (1) $$"
        ),
    ] {
        rows(&uri, &sql);
    }
    let session = open(&uri).await;
    let add = kept(signature(&session, name, "add").await);
    let result = call(&session, &add).await.expect("the call");
    let heard: Vec<_> = result.notices.iter().map(|n| n.message.as_str()).collect();
    assert_eq!(heard, ["checked at commit"]);
}

/// Passes bytes on, and holds the message that sets the limit of the call until
/// it is let go. Everything else, a cancel request included, passes at once.
async fn holding_proxy(
    server: String,
    held: Arc<tokio::sync::Notify>,
    go: Arc<tokio::sync::Notify>,
) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let upstream = tokio::net::TcpStream::connect(&server)
                .await
                .expect("the fixture answers");
            let (mut from_client, mut to_client) = client.into_split();
            let (mut from_server, mut to_server) = upstream.into_split();
            let (held, go) = (Arc::clone(&held), Arc::clone(&go));
            tokio::spawn(async move {
                let mut buffer = vec![0; 64 * 1024];
                while let Ok(read @ 1..) = from_client.read(&mut buffer).await {
                    let bytes = &buffer[..read];
                    let sets_limit = b"SET LOCAL statement_timeout";
                    if bytes
                        .windows(sets_limit.len())
                        .any(|part| part == sets_limit)
                    {
                        held.notify_one();
                        go.notified().await;
                    }
                    if to_server.write_all(bytes).await.is_err() {
                        break;
                    }
                }
                let _ = to_server.shutdown().await;
            });
            tokio::spawn(async move {
                let _ = tokio::io::copy(&mut from_server, &mut to_client).await;
            });
        }
    });
    port
}

/// Ctrl+C before the routine was sent must stop it from being sent.
#[tokio::test]
async fn a_call_cancelled_while_its_limit_is_set_is_not_made() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "cancelled");
    let name = &schema.name;
    rows(&uri, &format!("CREATE TABLE {name}.t (id integer)"));
    rows(
        &uri,
        &format!(
            "CREATE FUNCTION {name}.add() RETURNS void LANGUAGE sql AS \
             $$ INSERT INTO {name}.t VALUES (1) $$"
        ),
    );
    let (before, address) = uri.rsplit_once('@').expect("a URI with a user");
    let (address, after) = address.split_once('/').expect("a URI with a database");
    let held = Arc::new(tokio::sync::Notify::new());
    let go = Arc::new(tokio::sync::Notify::new());
    let port = holding_proxy(address.to_owned(), Arc::clone(&held), Arc::clone(&go)).await;
    let session = open(&format!("{before}@127.0.0.1:{port}/{after}")).await;
    let add = kept(signature(&session, name, "add").await);

    let cancellation = StatementCancellation::new();
    let (result, ()) = tokio::join!(session.call_routine(&add, &cancellation), async {
        tokio::time::timeout(Duration::from_secs(20), held.notified())
            .await
            .expect("the limit is set in a message before the call");
        cancellation.request_cancel().await.expect("delivered");
        go.notify_one();
    });
    let left = rows(&uri, &format!("SELECT count(*) FROM {name}.t"));
    assert_eq!(left, "0", "the call was cancelled first: {result:?}");
    assert!(result.is_err());
    value(&session, &format!("VACUUM {name}.t")).await;
}

/// Who stopped a call decides what is said: the limit names itself, with the
/// value that applied, and `Ctrl+C` is not reported as a limit. A cancel that
/// arrives during the commit undoes the call as well.
#[tokio::test]
async fn a_call_that_was_stopped_says_what_stopped_it() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "stopped");
    let name = &schema.name;
    for sql in [
        format!("CREATE TABLE {name}.t (id integer)"),
        format!(
            "CREATE FUNCTION {name}.nap() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN PERFORM pg_sleep(25); RETURN NULL; END $$"
        ),
        format!(
            "CREATE CONSTRAINT TRIGGER nap AFTER INSERT ON {name}.t \
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION {name}.nap()"
        ),
        format!(
            "CREATE FUNCTION {name}.add() RETURNS void LANGUAGE sql AS \
             $$ INSERT INTO {name}.t VALUES (1) $$"
        ),
    ] {
        rows(&uri, &sql);
    }
    slow_function(&uri, name);
    let session = open(&uri).await;
    let slow = kept(signature(&session, name, "slow").await);
    let add = kept(signature(&session, name, "add").await);

    let cancellation = StatementCancellation::new();
    let (stopped, ()) = tokio::join!(session.call_routine(&slow, &cancellation), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancellation.request_cancel().await.expect("delivered");
    });
    let said = stopped.expect_err("it was cancelled").headline;
    assert!(said.contains("user request"), "{said}");
    assert!(!said.contains("The call had"), "{said}");

    value(&session, "SET statement_timeout = '400ms'").await;
    let said = call(&session, &slow).await.expect_err("the limit").headline;
    assert!(said.contains("statement timeout"), "{said}");
    assert!(
        said.ends_with(". The call had 0.4 s, and its changes were not kept"),
        "{said}"
    );

    // PostgreSQL has no statement limit for a commit, so Ctrl+C must reach it.
    let cancellation = StatementCancellation::new();
    let (stopped, ()) = tokio::join!(session.call_routine(&add, &cancellation), async {
        tokio::time::sleep(Duration::from_millis(1000)).await;
        cancellation.request_cancel().await.expect("delivered");
    });
    let error = stopped.expect_err("the commit was cancelled");
    assert_eq!(error.kind, DiagnosticKind::Cancelled, "{error:?}");
    value(&session, &format!("VACUUM {name}.t")).await;
    assert_eq!(rows(&uri, &format!("SELECT count(*) FROM {name}.t")), "0");
}

/// A session that ends during a call takes the call's transaction with it, so
/// nothing is kept with rollback on or off. Only a procedure that can commit by
/// itself leaves that open.
#[tokio::test]
async fn a_call_whose_connection_closed_says_what_became_of_its_changes() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "closed");
    let name = &schema.name;
    for sql in [
        format!("CREATE TABLE {name}.t (id integer)"),
        format!(
            "CREATE FUNCTION {name}.fill() RETURNS void LANGUAGE plpgsql AS \
             $$ BEGIN INSERT INTO {name}.t VALUES (1); PERFORM pg_sleep(25); END $$"
        ),
        format!(
            "CREATE PROCEDURE {name}.fill_twice() LANGUAGE plpgsql AS \
             $$ BEGIN INSERT INTO {name}.t VALUES (2); COMMIT; PERFORM pg_sleep(25); END $$"
        ),
    ] {
        rows(&uri, &sql);
    }
    let count = format!("SELECT count(*) FROM {name}.t");
    for (routine, rollback, words, left) in [
        ("fill", true, "so its changes were not kept", "0"),
        ("fill", false, "so its changes were not kept", "0"),
        (
            "fill_twice",
            false,
            "so whether its changes were kept is unknown",
            "1",
        ),
    ] {
        let session = open(&uri).await;
        let pid = value(&session, "SELECT pg_backend_pid()").await;
        let mut slow = kept(signature(&session, name, routine).await);
        slow.options.rollback_savepoint = rollback;
        let end = uri.clone();
        let (stopped, ()) = tokio::join!(call(&session, &slow), async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            tokio::task::spawn_blocking(move || {
                rows(&end, &format!("SELECT pg_terminate_backend({pid})"));
            })
            .await
            .expect("the session is ended");
        });
        let error = stopped.expect_err("the connection closed");
        assert_eq!(error.kind, DiagnosticKind::Connection, "{error:?}");
        assert_eq!(
            error.headline,
            format!("the connection closed during the routine call, {words}"),
            "{routine}, rollback {rollback}"
        );
        assert_eq!(rows(&uri, &count), left, "{routine}, rollback {rollback}");
    }
}
