//! QA contract: the warning that typed SQL reaches other clients of a proxy.
//!
//! It has to appear in every command that promises it, be true when it does, hold
//! no value, and change nothing else. Most of these run the real client. Set
//! `IGNATIUS_TEST_PG_URI` to run them. Without it they skip.

#![allow(clippy::print_stderr)]

#[path = "support/pooler.rs"]
mod pooler;

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::{Session, session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::tx::TxOperation;
use pooler::Lends;
use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const SET: &str = "SET work_mem = '7MB'";
const SAID: &str = "work_mem can reach other clients of the proxy and be missing here. \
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
    ] {
        let sql = format!("BEGIN; {inside}; COMMIT");
        let said = query(&shared, &sql).1;
        if !said.is_empty() {
            wrong.push(format!("{sql}: {said}"));
        }
    }
    assert!(wrong.is_empty(), "nothing is left:\n{}", wrong.join(""));
}
