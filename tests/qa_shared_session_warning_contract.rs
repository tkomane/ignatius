//! QA contract: the warning that typed SQL reaches other clients of a proxy.
//!
//! It has to appear in every command that promises it, be true when it does, hold
//! no value, and change nothing else. Most of these run the real client. Set
//! `IGNATIUS_TEST_PG_URI` to run them. Without it they skip.

#![allow(clippy::print_stderr)]

#[path = "support/pooler.rs"]
mod pooler;

use ignatius::app::{Focus, Message, Model, update};
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::{Session, session};
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::tx::TxOperation;
use ignatius::query::value::Cell;
use ignatius::ui::Keymap;
use ignatius::ui::widgets::{Region, region_at};
use pooler::Lends;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SET: &str = "SET work_mem = '7MB'";
const SAID: &str = "work_mem can reach other clients of the proxy or be missing here. \
     Use SET LOCAL in a transaction.";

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
        "qa_shared_{kind}_{}_{}",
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
fn pooled(uri: &str, sessions: usize, lends: Lends) -> String {
    let (login, address, name) = parts(uri);
    let address = pooler::start(address, 1, sessions, lends);
    format!("{login}@{address}/{name}?sslmode=disable")
}

/// The client with private state. What it is given on standard input is typed.
fn ignatius(arguments: &[&str], typed: &str, environment: &[(&str, &str)]) -> Output {
    let state = tempfile::tempdir().expect("a private directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"))
        .env("IGNATIUS_NO_SETUP", "1")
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
    let mut child = command
        .envs(environment.iter().copied())
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start ignatius");
    let mut input = child.stdin.take().expect("standard input");
    input.write_all(typed.as_bytes()).expect("type");
    drop(input);
    child.wait_with_output().expect("run ignatius")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs `sql` with `query`, which has to succeed, and returns what it wrote.
fn query(uri: &str, sql: &str) -> (String, String) {
    let ran = ignatius(&["query", uri, "--format", "csv", "-c", sql], "", &[]);
    let (out, err) = (text(&ran.stdout), text(&ran.stderr));
    assert_eq!(ran.status.code(), Some(0), "{sql}: {err}");
    (out, err)
}

async fn open(uri: &str) -> Session {
    let target = resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("the target resolves");
    session::connect(&target, Duration::ZERO)
        .await
        .expect("connect")
}

/// Runs SQL that has to succeed, and returns the warning about it.
async fn warning(session: &Session, sql: &str) -> Option<String> {
    let execution = session.execute(sql, 10, JobId(497)).await;
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "{sql}: {execution:?}"
    );
    execution.notice_report.left_behind
}

fn block_on<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(work)
}

/// The warning comes true, and it is all that differs from a direct connection.
#[test]
fn query_warns_on_stderr_and_changes_nothing_else() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let (out, err) = query(&shared, &format!("{SET}; SELECT 42 AS answer"));
    assert_eq!(err, format!("Warning: {SAID}\n"));
    assert_eq!(
        (out, String::new()),
        query(&uri, &format!("{SET}; SELECT 42 AS answer"))
    );
    // The next client is another process, and it has the setting.
    assert_eq!(
        query(&shared, "SHOW work_mem"),
        ("work_mem\n7MB\n".into(), String::new())
    );
    // One data statement runs in a transaction that the client ends.
    let (_, err) = query(&shared, "SELECT set_config('work_mem', '9MB', false)");
    assert_eq!(err, format!("Warning: {SAID}\n"));
    assert_eq!(query(&shared, "SHOW work_mem").0, "work_mem\n9MB\n");
}

/// The way round that the warning names has to work where it is given.
#[test]
fn the_advice_in_the_warning_works_and_ends_the_warning() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    for (sql, advice, instead) in [
        (
            SET.to_owned(),
            "SET LOCAL",
            "BEGIN; SET LOCAL work_mem = '7MB'; COMMIT".to_owned(),
        ),
        (
            "SELECT pg_advisory_lock(49700001)".to_owned(),
            "pg_advisory_xact_lock",
            "BEGIN; SELECT pg_advisory_xact_lock(49700002); COMMIT".to_owned(),
        ),
        (
            format!("CREATE TEMP TABLE {} (a int)", unique("temp")),
            "ON COMMIT DROP",
            format!(
                "BEGIN; CREATE TEMP TABLE {} (a int) ON COMMIT DROP; COMMIT",
                unique("temp")
            ),
        ),
    ] {
        let said = query(&shared, &sql).1;
        assert!(said.contains(advice), "{sql}: {said}");
        assert_eq!(query(&shared, &instead).1, "", "{instead}");
    }
}

#[test]
fn json_keeps_one_object_on_stderr_and_the_exit_code() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let run = |sql: &str| {
        let ran = ignatius(&["query", &shared, "--format", "json", "-c", sql], "", &[]);
        let err = text(&ran.stderr);
        let value: serde_json::Value = serde_json::from_str(&err)
            .unwrap_or_else(|error| panic!("{sql}: not one object: {error}: {err}"));
        (ran, value)
    };

    let (ran, status) = run(&format!("{SET}; SELECT 1 AS a"));
    assert_eq!(ran.status.code(), Some(0));
    assert_eq!(status["shared_session_warning"], SAID);
    let rows: serde_json::Value = serde_json::from_slice(&ran.stdout).expect("JSON on stdout");
    assert!(rows.is_array(), "{rows}");

    // With a notice in it too, still one object that holds both.
    let (ran, status) = run(&format!("DO $$ BEGIN RAISE NOTICE 'hello'; END $$; {SET}"));
    assert_eq!(ran.status.code(), Some(0));
    assert_eq!(status["shared_session_warning"], SAID);
    assert!(status.to_string().contains("hello"), "{status}");

    // What was left before the failure is left all the same.
    let failing = format!("{SET}; SELECT 1 / 0");
    let (ran, status) = run(&failing);
    let direct = ignatius(
        &["query", &uri, "--format", "json", "-c", &failing],
        "",
        &[],
    );
    assert_eq!(ran.status.code(), direct.status.code());
    assert_eq!(status["shared_session_warning"], SAID);
    assert!(!text(&direct.stderr).contains("shared_session_warning"));
}

/// The name of a setting can be the value of a parameter, and values stay private.
#[test]
fn a_parameter_value_is_never_in_the_warning() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    for format in ["table", "json"] {
        let ran = ignatius(
            &[
                "query",
                &shared,
                "--format",
                format,
                "--param-env",
                "name=QA_SETTING",
                "-c",
                "SELECT set_config(:name, 'x', false)",
            ],
            "",
            &[("QA_SETTING", "qa.private_name")],
        );
        let err = text(&ran.stderr);
        assert_eq!(ran.status.code(), Some(0), "{err}");
        assert!(
            err.contains("a setting can reach other clients"),
            "{format}: {err}"
        );
        assert!(!err.contains("private_name"), "{format}: {err}");
    }
}

/// A person who types a transaction is told at its commit, and only then.
#[test]
fn plain_mode_warns_once_when_the_transaction_commits() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 2, Lends::Transaction);
    let typed = |sql: &str| {
        let ran = ignatius(&["--plain", "connect", &shared], sql, &[]);
        assert_eq!(ran.status.code(), Some(0), "{}", text(&ran.stderr));
        text(&ran.stderr).matches(SAID).count()
    };
    let session =
        |end: &str| format!("BEGIN;\n{SET};\nSELECT 1;\n{end};\nSELECT 2;\nSELECT 3;\n\\q\n");
    assert_eq!(typed(&session("COMMIT")), 1);
    assert_eq!(typed(&session("ROLLBACK")), 0);
}

#[test]
fn analytics_and_a_runbook_warn_as_well() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let sql = "SELECT set_config('work_mem', '7MB', false) AS value";
    let ran = ignatius(
        &["analytics", &shared, "--format", "json", "-c", sql],
        "",
        &[],
    );
    let err = text(&ran.stderr);
    assert_eq!(ran.status.code(), Some(0), "{err}");
    assert!(err.contains(&format!("Warning: {SAID}")), "{err}");
    serde_json::from_slice::<serde_json::Value>(&ran.stdout).expect("the report stays JSON");

    let runbook = format!("# Steps\n\n## First\n\n```sql\n{SET};\n```\n");
    let arguments = |uri| ["runbook", uri, "--file", "-", "--format", "json"].map(str::to_owned);
    for (uri, warns) in [(&*shared, true), (&*uri, false)] {
        let arguments = arguments(uri);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let ran = ignatius(&arguments, &runbook, &[]);
        assert_eq!(ran.status.code(), Some(0), "{}", text(&ran.stderr));
        let report: serde_json::Value = serde_json::from_slice(&ran.stdout).expect("JSON");
        assert_eq!(report["cells"][0]["status"], "passed");
        let said = report["cells"][0]["message"].as_str().unwrap_or_default();
        assert_eq!(said.contains(SAID), warns, "{said}");
    }
}

/// A session of one's own: no warning, and no second connection to find that out.
/// The server allows this role a single one.
#[test]
fn a_session_of_ones_own_is_neither_warned_about_nor_asked_about() {
    let Some(uri) = uri_or_skip() else { return };
    let role = unique("single");
    let (_, address, name) = parts(&uri);
    let single = format!("postgres://{role}:{role}@{address}/{name}?sslmode=disable");
    block_on(async {
        let admin = open(&uri).await;
        let create = format!("CREATE ROLE {role} LOGIN PASSWORD '{role}' CONNECTION LIMIT 1");
        warning(&admin, &create).await;
        let ours = open(&single).await;
        for sql in [
            SET,
            "SET TimeZone = 'GMT'",
            "SELECT pg_advisory_lock(49700003)",
            "PREPARE qa_own AS SELECT 1",
            "BEGIN; LISTEN qa_own; COMMIT",
            "DISCARD ALL",
        ] {
            assert_eq!(warning(&ours, sql).await, None, "{sql}");
        }
        drop(ours);
        let sessions =
            format!("SELECT 1 / count(*) FROM pg_stat_activity WHERE usename = '{role}'");
        let deadline = Instant::now() + Duration::from_secs(20);
        // The division fails once the session is gone.
        while admin.execute(&sessions, 1, JobId(1)).await.status == ExecutionStatus::Succeeded {
            assert!(Instant::now() < deadline, "the session stays open");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        warning(&admin, &format!("DROP ROLE {role}")).await;
    });
    let own = pooled(&uri, 4, Lends::Connection);
    assert_eq!(query(&own, SET).1, "");
}

/// The commands of the workbench that control a transaction follow it too.
#[test]
fn the_transaction_controls_of_the_workbench_decide_as_typed_ones_do() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 2, Lends::Transaction);
    let savepoint = || "Before \"it\"".to_owned();
    block_on(async {
        let ours = open(&shared).await;
        for (undo, end, warns) in [
            (false, TxOperation::Commit, true),
            (false, TxOperation::Rollback, false),
            (true, TxOperation::Commit, false),
        ] {
            let steps = [
                TxOperation::Begin,
                TxOperation::CreateSavepoint(savepoint()),
            ];
            for step in steps {
                let done = ours.execute_transaction_control(&step).await;
                assert!(done.error.is_none(), "{:?}", done.error);
                assert_eq!(done.left_behind, None);
            }
            assert_eq!(warning(&ours, SET).await, None, "still open");
            if undo {
                let back = TxOperation::RollbackToSavepoint(savepoint());
                let done = ours.execute_transaction_control(&back).await;
                assert!(done.error.is_none(), "{:?}", done.error);
            }
            let done = ours.execute_transaction_control(&end).await;
            let expected = warns.then(|| SAID.to_owned());
            assert_eq!(done.left_behind, expected, "undo: {undo}, {end:?}");
        }

        // PostgreSQL answers this commit with a rollback, and no error.
        ours.execute_transaction_control(&TxOperation::Begin).await;
        let failing = format!("{SET}; SELECT 1 / 0");
        let failed = ours.execute(&failing, 1, JobId(2)).await;
        assert_eq!(failed.status, ExecutionStatus::Failed);
        let done = ours.execute_transaction_control(&TxOperation::Commit).await;
        assert_eq!(done.left_behind, None);
        assert_eq!(warning(&ours, "SELECT 1").await, None);
    });
}

/// `query` with `--output` runs the same SQL, and leaves the same behind.
#[test]
fn query_that_writes_to_a_file_warns_as_well() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let directory = tempfile::tempdir().expect("a directory");
    let mut silent = Vec::new();
    for (number, (sql, value)) in [
        ("SET work_mem = '7MB'; SELECT 1 AS a", "7MB"),
        ("SELECT set_config('work_mem', '9MB', false) AS a", "9MB"),
    ]
    .into_iter()
    .enumerate()
    {
        let file = directory.path().join(format!("{number}.csv"));
        let file = file.to_str().expect("a printable path");
        let ran = ignatius(
            &[
                "query", &shared, "--format", "csv", "--output", file, "-c", sql,
            ],
            "",
            &[],
        );
        let err = text(&ran.stderr);
        assert_eq!(ran.status.code(), Some(0), "{err}");
        // It did reach the next client.
        let next = query(&shared, "SHOW work_mem").0;
        assert_eq!(next, format!("work_mem\n{value}\n"), "{sql}");
        if !err.contains(SAID) {
            silent.push(format!("{sql}: {err}"));
        }
    }
    assert!(silent.is_empty(), "no warning:\n{}", silent.join("\n"));
}

/// A deferred constraint fails at the commit. That undoes the `SET`, so there is
/// nothing to warn about, also not with the next statement.
#[test]
fn a_commit_that_fails_leaves_nothing_to_warn_about() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let table = unique("deferred");
    block_on(async {
        let ours = open(&shared).await;
        let create = format!("CREATE TABLE {table} (a int UNIQUE DEFERRABLE INITIALLY DEFERRED)");
        warning(&ours, &create).await;
        let before = query(&shared, "SHOW work_mem").0;
        let inside = format!("BEGIN; {SET}; INSERT INTO {table} VALUES (1), (1)");
        let mut false_warnings = Vec::new();
        for typed in [true, false] {
            assert_eq!(warning(&ours, &inside).await, None);
            let (failed, said) = if typed {
                let end = ours.execute("COMMIT", 1, JobId(3)).await;
                (end.error.is_some(), end.notice_report.left_behind)
            } else {
                let end = ours.execute_transaction_control(&TxOperation::Commit).await;
                (end.error.is_some(), end.left_behind)
            };
            assert!(failed, "the constraint has to fail the commit");
            false_warnings.extend(said);
            false_warnings.extend(warning(&ours, "SELECT 1").await);
        }
        assert_eq!(query(&shared, "SHOW work_mem").0, before);
        warning(&ours, &format!("DROP TABLE {table}")).await;
        assert!(false_warnings.is_empty(), "{false_warnings:?}");
    });
}

/// What a transaction makes and removes again is not there after it.
#[test]
fn what_a_transaction_removes_again_is_not_warned_about() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let temporary = unique("gone");
    let mut wrong = Vec::new();
    for inside in [
        "SELECT pg_advisory_lock(49700004); SELECT pg_advisory_unlock(49700004)".to_owned(),
        "PREPARE qa_gone AS SELECT 1; DEALLOCATE qa_gone".to_owned(),
        format!("CREATE TEMP TABLE {temporary} (a int); DROP TABLE {temporary}"),
        "DECLARE qa_gone CURSOR WITH HOLD FOR SELECT 1; CLOSE qa_gone".to_owned(),
        // The other way to write RESET.
        format!("{SET}; SET work_mem TO DEFAULT"),
        "SET ROLE pg_monitor; SET ROLE NONE".to_owned(),
    ] {
        let sql = format!("BEGIN; {inside}; COMMIT");
        let said = query(&shared, &sql).1;
        if !said.is_empty() {
            wrong.push(format!("{sql}: {said}"));
        }
    }
    assert!(wrong.is_empty(), "nothing is left:\n{}", wrong.join(""));
}

/// An export can fail after a part of its SQL is certain to stay. The next client has
/// it, so the user has to hear of it, as without `--output`.
#[test]
fn an_export_that_fails_still_says_what_it_left() {
    let Some(uri) = uri_or_skip() else { return };
    let directory = tempfile::tempdir().expect("a directory");
    let mut silent = Vec::new();
    for (number, sql) in [
        format!("{SET}; SELECT 1 AS a; SELECT 2 AS b"),
        format!("{SET}; COMMIT; SELECT 1 / 0 AS a"),
    ]
    .iter()
    .enumerate()
    {
        let shared = pooled(&uri, 1, Lends::Transaction);
        let file = directory.path().join(format!("{number}.csv"));
        let file = file.to_str().expect("a printable path");
        let ran = ignatius(
            &[
                "query", &shared, "--format", "csv", "--output", file, "-c", sql,
            ],
            "",
            &[],
        );
        let err = text(&ran.stderr);
        assert_ne!(ran.status.code(), Some(0), "{sql}: {err}");
        let stays = query(&shared, "SHOW work_mem").0 == "work_mem\n7MB\n";
        // The words can say that it is not certain.
        if stays && !err.contains("other clients") {
            silent.push(format!("{sql}: {err}"));
        }
    }
    assert!(silent.is_empty(), "no warning:\n{}", silent.join("\n"));
}

/// An export cannot hold a COPY, and it says so. Behind a proxy it has to come to that
/// end too, and to say what the SQL before the COPY left.
#[test]
fn an_export_that_meets_a_copy_ends_and_says_what_it_left() {
    let Some(uri) = uri_or_skip() else { return };
    let directory = tempfile::tempdir().expect("a directory");
    let mut wrong = Vec::new();
    // A few bytes, and more than the driver takes in at once.
    for rows in [1, 20_000] {
        let shared = pooled(&uri, 1, Lends::Transaction);
        let sql = format!("{SET}; COPY (SELECT generate_series(1, {rows})) TO STDOUT");
        let file = directory.path().join(format!("{rows}.csv"));
        let mut child = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", directory.path())
            .env("IGNATIUS_DATA_DIR", directory.path().join("data"))
            .env("IGNATIUS_NO_SETUP", "1")
            .args(["query", &shared, "--format", "csv", "-c", &sql, "--output"])
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start ignatius");
        let deadline = Instant::now() + Duration::from_secs(20);
        while child.try_wait().expect("the client").is_none() {
            if Instant::now() > deadline {
                wrong.push(format!("{rows} rows: still running after 20 seconds"));
                child.kill().expect("stop the client");
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let ended = child.wait_with_output().expect("the client");
        let stays = query(&shared, "SHOW work_mem").0 == "work_mem\n7MB\n";
        let err = text(&ended.stderr);
        if stays && !err.contains("other clients") {
            wrong.push(format!("{rows} rows: no warning: {err}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The server also carries out what follows a COPY that the export refused, and that
/// decides what stays. A COPY that waits for rows never ends, and the export does.
#[test]
fn what_follows_a_refused_copy_decides_what_stays() {
    let Some(uri) = uri_or_skip() else { return };
    let copy = "COPY (SELECT 1) TO STDOUT";
    let mut wrong = Vec::new();
    for (sql, expected) in [
        // The end of the request undoes it.
        (format!("{SET}; {copy}; SELECT 1 / 0"), None),
        (format!("BEGIN; {SET}; {copy}; ROLLBACK"), None),
        // The client leaves with the transaction open.
        (format!("BEGIN; {SET}; {copy}"), None),
        (
            format!("BEGIN; {SET}; {copy}; COMMIT; SELECT 1 / 0"),
            Some("can reach other clients"),
        ),
        (
            format!("BEGIN; {SET}; COMMIT; COPY rendering_cases FROM STDIN"),
            Some("may reach other clients"),
        ),
    ] {
        let shared = pooled(&uri, 1, Lends::Transaction);
        for (uri, expected, limit) in [(&shared, expected, 20), (&uri, None, 5)] {
            let directory = tempfile::tempdir().expect("a directory");
            let file = directory.path().join("rows.csv");
            let file = file.to_str().expect("a printable path");
            let started = Instant::now();
            let ran = ignatius(
                &[
                    "query", uri, "--format", "csv", "--output", file, "-c", &sql,
                ],
                "",
                &[],
            );
            let took = started.elapsed();
            let err = text(&ran.stderr);
            assert_ne!(ran.status.code(), Some(0), "{sql}: {err}");
            let said = err.lines().find(|line| line.contains("other clients"));
            let right = match expected {
                Some(words) => said.is_some_and(|line| line.contains(words)),
                None => said.is_none(),
            };
            if !right || took > Duration::from_secs(limit) {
                wrong.push(format!(
                    "{sql}: after {took:?}, expected {expected:?}: {err}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// To name a temporary object is not to make one, and `ON COMMIT DROP` is what the
/// warning itself advises.
#[test]
fn a_statement_that_only_names_pg_temp_is_not_warned_about() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let (staging, kept) = (unique("staging"), unique("kept"));
    let mut wrong = Vec::new();
    for inside in [
        format!("CREATE INDEX ON pg_temp.{staging} (a)"),
        format!("CREATE TABLE {kept} AS TABLE pg_temp.{staging}"),
        format!("CREATE TABLE {kept} (LIKE pg_temp.{staging})"),
        "CREATE FUNCTION pg_temp.qa_f() RETURNS int LANGUAGE sql AS 'SELECT 1'; \
         DROP FUNCTION pg_temp.qa_f()"
            .to_owned(),
    ] {
        let sql =
            format!("BEGIN; CREATE TEMP TABLE {staging} (a int) ON COMMIT DROP; {inside}; COMMIT");
        let said = query(&shared, &sql).1;
        // Nothing temporary is there after it.
        let left = "SELECT count(*) FROM pg_class WHERE relnamespace = pg_my_temp_schema()";
        assert_eq!(query(&shared, left).0, "count\n0\n", "{sql}");
        query(&shared, &format!("DROP TABLE IF EXISTS {kept}"));
        if !said.is_empty() {
            wrong.push(format!("{sql}: {said}"));
        }
    }
    assert!(wrong.is_empty(), "nothing is left:\n{}", wrong.join(""));
}

/// A full disk stops the file and not the server, which carries out the rest. What
/// that decides is said, and a session of one's own is told nothing.
#[test]
fn a_destination_that_refuses_rows_does_not_hide_what_stays() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let rows = "SELECT generate_series(1, 5000) AS a";
    block_on(async {
        for (uri, sql, expected) in [
            (&shared, format!("{SET}; {rows}"), Some(SAID)),
            // The end of the request undoes it.
            (&shared, format!("{SET}; {rows}; SELECT 1 / 0"), None),
            (
                &shared,
                format!("{SET}; COMMIT; {rows}; SELECT 1 / 0"),
                Some(SAID),
            ),
            (&uri, format!("{SET}; {rows}"), None),
        ] {
            let ours = open(uri).await;
            let mut full = |_| Err(std::io::Error::other("no space"));
            assert!(ours.stream(&sql, &mut full).await.is_err(), "{sql}");
            let said = warning(&ours, "SELECT 1").await;
            assert_eq!(said.as_deref(), expected, "{sql}");
        }
        // In a transaction that is still open, its end decides.
        let ours = open(&shared).await;
        for (end, expected) in [("ROLLBACK", None), ("COMMIT", Some(SAID))] {
            assert_eq!(warning(&ours, "BEGIN").await, None);
            let mut full = |_| Err(std::io::Error::other("no space"));
            let sql = format!("{SET}; {rows}");
            assert!(ours.stream(&sql, &mut full).await.is_err());
            assert_eq!(warning(&ours, end).await.as_deref(), expected, "{end}");
        }
    });
}

/// The server can go on for long after the export has failed. The client does not wait
/// for that, and says only what may be.
#[test]
fn an_export_that_failed_does_not_wait_for_a_long_rest() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 2, Lends::Transaction);
    let rows = "SELECT generate_series(1, 5000) AS a";
    let sql = format!("{SET}; {rows}; {rows}; SELECT pg_sleep(25)");
    let directory = tempfile::tempdir().expect("a directory");
    for (uri, limit, warns) in [(&shared, 20, true), (&uri, 5, false)] {
        let file = directory.path().join(format!("{warns}.csv"));
        let file = file.to_str().expect("a printable path");
        let started = Instant::now();
        let ran = ignatius(
            &[
                "query", uri, "--format", "csv", "--output", file, "-c", &sql,
            ],
            "",
            &[],
        );
        let took = started.elapsed();
        let err = text(&ran.stderr);
        assert!(err.contains("a single result set"), "{err}");
        assert!(took < Duration::from_secs(limit), "{took:?}");
        assert_eq!(
            err.contains("work_mem may reach other clients"),
            warns,
            "{err}"
        );
    }
}

/// Statements that run a query of their own can call what leaves something.
#[test]
fn a_query_inside_another_statement_is_seen() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    let table = unique("filled");
    let calls = |local: &str| {
        let call = format!("SELECT set_config('work_mem', '7MB', {local}) AS a");
        [
            format!("EXPLAIN ANALYZE {call}"),
            format!("EXPLAIN (COSTS off, ANALYZE) {call}"),
            format!("CREATE TABLE {table} AS {call}"),
            format!("COPY ({call}) TO '/dev/null'"),
        ]
    };
    for (local, warns) in [("false", true), ("true::boolean", false)] {
        for sql in calls(local) {
            query(&shared, "RESET work_mem");
            let before = query(&shared, "SHOW work_mem").0;
            let said = query(&shared, &sql).1;
            assert_eq!(said.contains(SAID), warns, "{sql}: {said}");
            // And it is true.
            let after = query(&shared, "SHOW work_mem").0;
            assert_eq!(after != before, warns, "{sql}: {after}");
            query(&shared, &format!("DROP TABLE IF EXISTS {table}"));
        }
    }
    // Without ANALYZE nothing runs.
    let planned = "EXPLAIN SELECT set_config('work_mem', '7MB', false)";
    assert_eq!(query(&shared, planned).1, "");
}

/// A rollback to a savepoint brings back what was reset after it, and only that.
#[test]
fn a_savepoint_decides_what_the_commit_leaves() {
    let Some(uri) = uri_or_skip() else { return };
    let shared = pooled(&uri, 1, Lends::Transaction);
    for (inside, value) in [
        (
            format!("{SET}; SAVEPOINT a; RESET work_mem; ROLLBACK TO a"),
            Some("7MB"),
        ),
        (format!("SAVEPOINT a; {SET}; ROLLBACK TO a"), None),
        (
            format!("SAVEPOINT a; {SET}; RELEASE a; ROLLBACK AND CHAIN; SELECT 1"),
            None,
        ),
        (
            format!("{SET}; COMMIT AND CHAIN; SET work_mem = '9MB'; ROLLBACK; BEGIN"),
            Some("7MB"),
        ),
    ] {
        query(&shared, "RESET work_mem");
        let before = query(&shared, "SHOW work_mem").0;
        let said = query(&shared, &format!("BEGIN; {inside}; COMMIT")).1;
        assert_eq!(said.contains(SAID), value.is_some(), "{inside}: {said}");
        let expected = value.map_or(before, |value| format!("work_mem\n{value}\n"));
        assert_eq!(query(&shared, "SHOW work_mem").0, expected, "{inside}");
    }
}

/// Passes one direction on, message by message, and tells `seen` the type of each.
fn pass_on(mut from: TcpStream, mut to: TcpStream, seen: impl Fn(u8)) {
    loop {
        let mut head = [0; 5];
        if from.read_exact(&mut head).is_err() {
            break;
        }
        let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        let mut body = vec![0; length - 4];
        if from.read_exact(&mut body).is_err() {
            break;
        }
        seen(head[0]);
        if to.write_all(&[&head[..], &body].concat()).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Both);
}

/// Stands before `address` and notes, for each client that leaves, how many of its
/// requests were not answered. `PgBouncer` closes the server session after such a one.
fn watch_farewells(address: &str) -> (String, Arc<Mutex<Vec<usize>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
    let here = listener.local_addr().expect("an address").to_string();
    let farewells = Arc::new(Mutex::new(Vec::new()));
    let (address, noted) = (address.to_owned(), Arc::clone(&farewells));
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.expect("a client");
            let mut server = TcpStream::connect(&address).expect("the pooler");
            // The first message has no type.
            let mut length = [0; 4];
            client.read_exact(&mut length).expect("a startup message");
            let mut startup = vec![0; u32::from_be_bytes(length) as usize - 4];
            client.read_exact(&mut startup).expect("a startup message");
            server
                .write_all(&[&length[..], &startup].concat())
                .expect("start");
            let unanswered = Arc::new(AtomicUsize::new(0));
            let answers = (server.try_clone(), client.try_clone());
            let (from, to) = (answers.0.expect("clone"), answers.1.expect("clone"));
            let counted = Arc::clone(&unanswered);
            std::thread::spawn(move || {
                // The first ReadyForQuery ends the login, which a proxy can also refuse.
                let logged_in = std::cell::Cell::new(false);
                pass_on(from, to, |kind| {
                    if kind == b'Z' && logged_in.replace(true) {
                        // Time for a client that does not wait to leave.
                        std::thread::sleep(Duration::from_millis(30));
                        counted.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            });
            let noted = Arc::clone(&noted);
            std::thread::spawn(move || {
                pass_on(client, server, |kind| {
                    // Query and Sync.
                    if matches!(kind, b'Q' | b'S') {
                        unanswered.fetch_add(1, Ordering::SeqCst);
                    }
                });
                // It left, with a goodbye or without one.
                let open = unanswered.load(Ordering::SeqCst);
                noted.lock().expect("the notes").push(open);
            });
        }
    });
    (here, farewells)
}

/// Asking the proxy must not cost it a server session.
#[test]
fn nobody_leaves_the_proxy_before_it_answered() {
    let Some(uri) = uri_or_skip() else { return };
    let (login, address, name) = parts(&uri);
    let proxy = pooler::start(address, 1, 1, Lends::Transaction);
    let (address, farewells) = watch_farewells(&proxy.to_string());
    let watched = format!("{login}@{address}/{name}?sslmode=disable");
    for sql in [SET, "SET TimeZone = 'GMT'"] {
        let said = query(&watched, sql).1;
        assert!(said.contains("can reach other clients"), "{sql}: {said}");
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while farewells.lock().expect("the notes").len() < 2 {
        assert!(Instant::now() < deadline, "no client left");
        std::thread::sleep(Duration::from_millis(20));
    }
    let left = farewells.lock().expect("the notes").clone();
    assert!(left.iter().all(|open| *open == 0), "unanswered: {left:?}");
}

const ROWS: usize = 40;

/// The workbench after a statement that left something and returned rows.
fn workbench(size: (u16, u16)) -> Model {
    let mut set = ResultSet::new(vec!["name".to_owned()], ROWS);
    for row in 0..ROWS {
        assert!(set.push(vec![Cell::Text(format!("value{row:02}"))]));
    }
    let mut model = Model::new(100);
    update(&mut model, Message::Resized(size.0, size.1));
    model.last_execution = Some(Execution {
        notice_report: NoticeReport {
            left_behind: Some(SAID.to_owned()),
            ..NoticeReport::default()
        },
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(ROWS as u64),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    });
    model.focus = Focus::Results;
    model
}

/// The lines of the screen inside the Results pane, without its frame, each with the
/// place where it starts. The pane is found by its title, as a person finds it.
fn results_pane(model: &Model) -> Vec<(u16, u16, String)> {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let mut buf = Buffer::empty(area);
    ignatius::ui::layout::render(model, &Keymap::new(), area, &mut buf);
    let across = |from: u16, y: u16| (from..area.width).map(move |x| (x, y));
    let is = |place: (u16, u16), signs: &[&str]| signs.contains(&buf[place].symbol());
    let line = |from: u16, to: u16, y: u16| -> String {
        (from..to).map(|x| buf[(x, y)].symbol()).collect()
    };
    let (left, top) = (0..area.height)
        .flat_map(|y| across(0, y))
        .find(|(x, y)| {
            let title = || line(*x + 1, area.width, *y);
            is((*x, *y), &["╭", "┏"])
                && title()
                    .split(['╭', '┏'])
                    .next()
                    .is_some_and(|title| title.contains("Results") || title.contains("error"))
        })
        .expect("the Results pane");
    let (right, _) = across(left, top)
        .find(|place| is(*place, &["╮", "┓"]))
        .expect("its right side");
    (top + 1..area.height)
        .take_while(|y| !is((left, *y), &["╰", "┗"]))
        .map(|y| (left + 1, y, line(left + 1, right, y)))
        .collect()
}

fn joined(pane: &[(u16, u16, String)]) -> String {
    let words: Vec<_> = pane
        .iter()
        .flat_map(|(_, _, line)| line.split_whitespace())
        .collect();
    words.join(" ")
}

/// The advice at the end of the warning is what helps, so it has to be readable in the
/// narrowest supported terminal, above rows and below an error.
#[test]
fn the_results_pane_shows_the_whole_warning_beside_rows_and_errors() {
    let model = workbench((80, 24));
    assert!(joined(&results_pane(&model)).contains(SAID));

    let mut expanded = workbench((80, 24));
    expanded.expanded_row = true;
    let shown = joined(&results_pane(&expanded));
    assert!(shown.contains(SAID), "{shown}");
    assert!(shown.contains("value00"), "{shown}");

    let mut failed = workbench((80, 24));
    let error = Diagnostic::new(
        DiagnosticKind::Query,
        "division by zero",
        "running statement 2",
    );
    let execution = failed.last_execution.as_mut().expect("an execution");
    execution.status = ExecutionStatus::Failed;
    execution.error = Some(error.clone());
    failed.error = Some(error);
    let shown = joined(&results_pane(&failed));
    assert!(shown.contains("division by zero"), "{shown}");
    assert!(shown.contains(SAID), "{shown}");
}

/// Whatever the size, the warning takes no row from a pane that shows none otherwise,
/// a click takes the row that is drawn there, and every row can be reached.
#[test]
fn the_warning_hides_no_rows_and_moves_no_click() {
    for width in [60, 80, 100, 140] {
        for height in 16..=40 {
            let size = (width, height);
            let mut without = workbench(size);
            without
                .last_execution
                .as_mut()
                .expect("an execution")
                .notice_report
                .left_behind = None;
            let had_rows = joined(&results_pane(&without)).contains("value");

            let mut model = workbench(size);
            let area = Rect::new(0, 0, width, height);
            for selected in [0, ROWS / 2, ROWS - 1] {
                model.selected_row = selected;
                let pane = results_pane(&model);
                let mut drawn = Vec::new();
                for (left, y, line) in &pane {
                    let Some(at) = line.find("value") else {
                        continue;
                    };
                    let row: usize = line[at + 5..at + 7].parse().expect("a row number");
                    let x = left + u16::try_from(line[..at].chars().count()).expect("a column");
                    assert_eq!(
                        region_at(&model, area, x, *y),
                        Some(Region::ResultsCell { row, column: 0 }),
                        "{size:?}: {line}"
                    );
                    drawn.push(row);
                }
                assert_eq!(!drawn.is_empty(), had_rows, "{size:?}: {pane:?}");
                assert!(
                    drawn.is_empty() || drawn.contains(&selected),
                    "{size:?}: row {selected} is not among {drawn:?}"
                );
            }
        }
    }
}
