//! Quality checks of the last gaps before the release, from the user's side:
//! an open transaction, SQL bodies, report files, notifications and masked views.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run the ones
//! that need a server. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::postgres::session::Session;
use ignatius::query::result::{ExecutionStatus, JobId, TransactionState};
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

/// A name no other test or run uses.
fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "qa_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs the client with this input and nothing from the machine.
fn run_with(input: &str, arguments: &[&str]) -> Ran {
    let state = tempfile::tempdir().expect("private directories");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"));
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGOPTIONS",
        "PGSERVICE",
    ] {
        command.env_remove(key);
    }
    let mut child = command
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run ignatius");
    let mut stdin = child.stdin.take().expect("its input");
    // A command that refuses its arguments may be gone before it reads this.
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    let output = child.wait_with_output().expect("its output");
    Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn run(arguments: &[&str]) -> Ran {
    run_with("", arguments)
}

fn succeed(arguments: &[&str]) -> String {
    let ran = run(arguments);
    assert_eq!(ran.code, Some(0), "{arguments:?}\n{}", ran.stderr);
    ran.stdout
}

fn sql(uri: &str, statements: &str) -> String {
    succeed(&[
        "query",
        uri,
        "--format",
        "csv",
        "--no-header",
        "-c",
        statements,
    ])
    .trim_end()
    .to_owned()
}

/// A schema that goes away with the test, also when the test fails.
struct Schema {
    uri: String,
    name: String,
}

impl Schema {
    fn new(kind: &str, setup: &str) -> Option<Self> {
        let uri = uri_or_skip()?;
        let schema = Self {
            name: unique(kind),
            uri,
        };
        let name = &schema.name;
        sql(
            &schema.uri,
            &format!("CREATE SCHEMA {name}; SET search_path = {name}, public; {setup}"),
        );
        Some(schema)
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name);
        run(&["query", &self.uri, "-c", &drop]);
    }
}

/// A database that goes away with the test, for a report that reads every index or
/// table: in the shared one another test may drop one at that moment.
#[cfg(unix)]
struct Database {
    server: String,
    uri: String,
    name: String,
}

#[cfg(unix)]
impl Database {
    fn new(server: String) -> Self {
        let name = unique("db");
        sql(&server, &format!("CREATE DATABASE {name}"));
        let (address, _) = server.rsplit_once('/').expect("a database in the URI");
        let uri = format!("{address}/{name}");
        Self { server, uri, name }
    }
}

#[cfg(unix)]
impl Drop for Database {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        run(&["query", &self.server, "-c", &drop]);
    }
}

// ---------------------------------------------------------------- transactions

/// Statements that each made a later question about types fail or lie.
const TROUBLED: &str = "BEGIN;\nINSERT INTO t VALUES (1, 'ok') RETURNING feeling;\n\
     SELECT set_config('search_path', 'pg_catalog', true) FROM t;\n\
     SAVEPOINT here;\nSELECT set_config('role', 'pg_monitor', true);\nRESET ROLE;\n\
     SELECT 1 AS dropped_name;\nCOMMIT;\n";

#[test]
fn a_transaction_that_moves_its_search_path_commits_in_a_script_and_in_plain_mode() {
    let Some(schema) = Schema::new(
        "tx",
        "CREATE TYPE mood AS ENUM ('ok'); CREATE TABLE t (id int, feeling mood)",
    ) else {
        return;
    };
    let (uri, name) = (&schema.uri, &schema.name);
    let script = format!("SET search_path = {name};\n{TROUBLED}");
    let ran = run(&["query", uri, "-c", &script]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    let typed = run_with(&format!("{script}\\q\n"), &["connect", uri, "--plain"]);
    assert_eq!(typed.code, Some(0), "{}{}", typed.stdout, typed.stderr);
    assert_eq!(
        sql(uri, &format!("SELECT count(*) FROM {name}.t")),
        "2",
        "{}{}",
        typed.stdout,
        typed.stderr
    );
}

fn connect(uri: &str) -> (tokio::runtime::Runtime, Session) {
    use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
    let target = resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &ignatius::config::Config::default().connection,
    )
    .expect("target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let limit = std::time::Duration::from_secs(30);
    let session = runtime
        .block_on(ignatius::postgres::session::connect(&target, limit))
        .expect("connect");
    (runtime, session)
}

/// When the server allows no second connection, the screens read on the one the
/// user works on. `SHOW POOLS`, for one, always fails on PostgreSQL itself.
#[test]
fn no_screen_touches_the_open_transaction_of_the_user() {
    let Some(schema) = Schema::new("one", "CREATE TABLE t (id int PRIMARY KEY)") else {
        return;
    };
    let name = schema.name.as_str();
    let (runtime, session) = connect(&schema.uri);
    runtime.block_on(async {
        let run = async |sql: &str| session.execute(sql, 10, JobId(1)).await;
        let missing = ignatius::crud::BrowseRequest::new(name, "not_there");
        run("BEGIN").await;
        run(&format!("INSERT INTO {name}.t VALUES (1)")).await;
        macro_rules! refused {
            ($($call:expr),+ $(,)?) => {$(
                let said = $call.await.map(|_| ()).expect_err(stringify!($call));
                assert!(
                    said.headline.contains("not outside a transaction"),
                    "{}: {said:?}",
                    stringify!($call)
                );
                let state = run("SELECT 1").await;
                assert_eq!(state.transaction, TransactionState::Open, "{}", stringify!($call));
            )+};
        }
        refused!(
            session.browse_table_page(&missing),
            session.connection_pool_telemetry(),
            session.wal_and_transaction_telemetry(),
            session.analyze_indexes(0),
            session.analyze_data_masking(Some("not_there")),
            session.query_performance(ignatius::perf::PerformanceSortOrder::Calls, 5),
            session.reset_performance_stats(),
            session.security_audit(None),
            session.schema_graph(None),
            session.schema_diff(name, "not_there"),
            session.cluster_overview(),
            session.replication_overview(),
            session.discover_routines(None, None),
            session.discover_table_dependencies(None),
            session.analyze_seed_plan(None),
            session.query_maintenance_progress(),
            session.listen_channel("events"),
            session.notify_channel("events", None),
        );
        // These two read the catalogue there on purpose, and leave it open.
        session.server_activity().await.expect("the sessions");
        let snapshot = session.capture_schema_snapshot(Some(name)).await;
        snapshot.expect("a snapshot");
        assert_eq!(run("SELECT 1").await.transaction, TransactionState::Open);
        let end = run("COMMIT").await;
        assert!(matches!(end.status, ExecutionStatus::Succeeded), "{end:?}");
        // Outside a transaction they answer again.
        let page = ignatius::crud::BrowseRequest::new(name, "t");
        let page = session.browse_table_page(&page).await.expect("a page");
        assert_eq!(page.page.rows.len(), 1);
        session.connection_pool_telemetry().await.expect("a report");
    });
}

/// The screens share one session, and the schema comparison reads in a transaction
/// of its own there. That is no transaction of the user, so a screen opened
/// meanwhile waits for it and then answers.
#[test]
fn a_screen_waits_for_a_transaction_that_ignatius_opened_itself() {
    let Some(schema) = Schema::new("own", "CREATE TABLE t (id int PRIMARY KEY)") else {
        return;
    };
    let name = schema.name.as_str();
    let (runtime, session) = connect(&schema.uri);
    let limit = std::time::Duration::from_secs(30);
    let both = async {
        let compared = std::cell::Cell::new(false);
        let compare = async {
            let diff = session.schema_diff(name, name).await;
            compared.set(true);
            diff
        };
        let screens = async {
            while !compared.get() {
                session.query_maintenance_progress().await?;
            }
            Ok::<_, ignatius::diagnostics::Diagnostic>(())
        };
        tokio::join!(compare, screens)
    };
    let (diff, screens) = runtime
        .block_on(async { tokio::time::timeout(limit, both).await })
        .expect("no request waits for itself");
    diff.expect("the comparison");
    screens.expect("every screen answers");
}

// ---------------------------------------------------------------- SQL bodies

/// Each creates `SCHEMA.f` or fails on the server. A statement follows each.
const BODIES: [&str; 14] = [
    "CREATE FUNCTION f() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1; SELECT 2; END",
    "create or replace function f(a int default (case when true then 1 else 2 end)) returns int \
         begin atomic select case when a = 1 then case a when 1 then 2 end else 3 end; end",
    "CREATE /* x; */ OR -- y;\n REPLACE FUNCTION f() RETURNS text BEGIN /*;*/ -- end;\n ATOMIC \
         -- end;\n SELECT 1; /* end; */ SELECT 'end;'::text; SELECT $q$ end; $q$ ; END",
    "CREATE PROCEDURE f(INOUT x int) BEGIN ATOMIC INSERT INTO t VALUES (1); SELECT 7; END",
    "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1 AS \"end\"; SELECT 1 end; END",
    "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1 case; SELECT 1 begin; END",
    "CREATE FUNCTION f(\"begin\" int, atomic int) RETURNS int BEGIN ATOMIC SELECT \"begin\"; \
         SELECT atomic; END",
    "CREATE FUNCTION f() RETURNS TABLE (\"begin\" int, atomic int) BEGIN ATOMIC; SELECT 1, 2; END",
    "CREATE FUNCTION f() RETURNS void BEGIN ATOMIC END",
    "CREATE FUNCTION f() RETURNS void BEGIN ATOMIC ;;; END",
    "CREATE FUNCTION f() RETURNS text BEGIN ATOMIC SELECT E'a\\'; end;'::text; END",
    "CREATE FUNCTION f() RETURNS int LANGUAGE sql SET search_path TO begin, atomic \
         BEGIN ATOMIC SELECT 1; END",
    "CREATE FUNCTION f() RETURNS int LANGUAGE sql RETURN CASE WHEN true THEN 1 END",
    "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $$ begin return 1; end; $$",
];

#[test]
fn a_statement_behind_any_sql_body_is_a_statement_of_its_own() {
    let Some(schema) = Schema::new("body", "CREATE TABLE t (x int)") else {
        return;
    };
    let name = &schema.name;
    for body in BODIES {
        // Two statements behind it, so that neither is taken into the body.
        let answer = run(&[
            "query",
            &schema.uri,
            "--format",
            "csv",
            "--no-header",
            "-c",
            &format!(
                "SET search_path = {name}; BEGIN; {body}; \
                 SELECT count(*) FROM pg_proc WHERE pronamespace = '{name}'::regnamespace; \
                 ROLLBACK; SELECT 42"
            ),
        ]);
        assert_eq!(answer.code, Some(0), "{body}\n{}", answer.stderr);
        let numbers: Vec<&str> = answer.stdout.split_whitespace().collect();
        assert_eq!(numbers, ["1", "42"], "{body}");
    }
    // Nothing here has a body, whatever the words.
    let plain = sql(
        &schema.uri,
        "BEGIN; CREATE TEMP TABLE begin (atomic int, \"end\" int); INSERT INTO begin VALUES (1, 2); \
         SELECT atomic FROM begin; END; SELECT 3",
    );
    assert_eq!(
        plain.split_whitespace().collect::<Vec<_>>(),
        ["1", "3"],
        "{plain}"
    );
}

/// A body without its `END` is sent as it is, and the server refuses it. What
/// follows never runs on its own.
#[test]
fn an_unfinished_body_runs_nothing_that_follows() {
    let Some(schema) = Schema::new("open", "CREATE TABLE t (x int)") else {
        return;
    };
    let name = &schema.name;
    let ran = run(&[
        "query",
        &schema.uri,
        "-c",
        &format!(
            "CREATE FUNCTION {name}.f() RETURNS int BEGIN ATOMIC SELECT 1; INSERT INTO {name}.t VALUES (1)"
        ),
    ]);
    assert_eq!(ran.code, Some(7), "{}", ran.stderr);
    assert_eq!(
        sql(&schema.uri, &format!("SELECT count(*) FROM {name}.t")),
        "0"
    );
}

// ---------------------------------------------------------------- report files

/// What a forced report found at its path must still be there, unless it was a
/// file. A socket stands for every device here, because anyone can make one.
#[cfg(unix)]
#[test]
fn a_forced_report_never_takes_the_place_of_a_link_or_a_device() {
    use std::os::unix::fs::FileTypeExt as _;
    use std::path::Path;

    let folder = tempfile::tempdir().expect("private directory");
    let at = |name: &str| folder.path().join(name);
    std::fs::write(at("kept.txt"), "kept").expect("a file");
    std::fs::write(at("q.sql"), "SELECT 1;\n").expect("a script");
    std::os::unix::fs::symlink(at("kept.txt"), at("link")).expect("a link");
    std::os::unix::fs::symlink(at("nowhere"), at("dangling")).expect("a dangling link");
    let _listener = std::os::unix::net::UnixListener::bind(at("socket")).expect("a socket");
    std::fs::create_dir(at("folder")).expect("a folder");

    let database = uri_or_skip().map(Database::new);
    let script = at("q.sql");
    let mut commands = vec![vec!["lint", script.to_str().expect("UTF-8")]];
    if let Some(uri) = database.as_ref().map(|database| database.uri.as_str()) {
        commands.extend([
            vec!["docs", uri],
            vec!["query", uri, "--format", "csv", "-c", "SELECT 1"],
            vec!["export", uri, "SELECT 1"],
            vec!["analytics", uri, "-c", "SELECT 1"],
            vec!["activity", uri],
            vec!["audit", uri],
            vec!["diagram", uri],
            vec!["cluster", uri],
            vec!["snapshot", "capture", uri],
        ]);
    }
    let is_link = |path: &Path| {
        path.symlink_metadata()
            .is_ok_and(|found| found.is_symlink())
    };
    for command in &commands {
        for name in ["link", "dangling", "socket", "folder"] {
            let path = at(name);
            let mut arguments = command.clone();
            arguments.extend(["--output", path.to_str().expect("UTF-8"), "--force"]);
            let ran = run(&arguments);
            assert_eq!(ran.code, Some(2), "{arguments:?}: {}", ran.stderr);
            assert!(
                is_link(&at("link")) && is_link(&at("dangling")),
                "{arguments:?}"
            );
            assert!(!at("nowhere").exists(), "{arguments:?}");
            let socket = at("socket").symlink_metadata().expect("the socket");
            assert!(socket.file_type().is_socket(), "{arguments:?}");
            assert!(at("folder").is_dir(), "{arguments:?}");
            let kept = std::fs::read_to_string(at("kept.txt")).expect("the file");
            assert_eq!(kept, "kept", "{arguments:?}");
        }
        // A plain file is replaced, only when asked, and nothing else is left.
        let path = at("report");
        std::fs::write(&path, "old").expect("an old report");
        let mut arguments = command.clone();
        arguments.extend(["--output", path.to_str().expect("UTF-8")]);
        assert_eq!(run(&arguments).code, Some(2), "{arguments:?}");
        assert_eq!(std::fs::read_to_string(&path).expect("the report"), "old");
        arguments.push("--force");
        let ran = run(&arguments);
        assert_eq!(ran.code, Some(0), "{arguments:?}: {}", ran.stderr);
        assert_ne!(std::fs::read_to_string(&path).expect("the report"), "old");
        assert_eq!(
            std::fs::read_dir(folder.path())
                .expect("the folder")
                .count(),
            7,
            "{arguments:?}"
        );
    }
}

/// The same for a folder, which every platform has.
#[test]
fn a_forced_report_never_takes_the_place_of_a_folder() {
    let folder = tempfile::tempdir().expect("private directory");
    let script = folder.path().join("q.sql");
    std::fs::write(&script, "SELECT 1;\n").expect("a script");
    let target = folder.path().join("empty");
    std::fs::create_dir(&target).expect("a folder");
    let ran = run(&[
        "lint",
        script.to_str().expect("UTF-8"),
        "--output",
        target.to_str().expect("UTF-8"),
        "--force",
    ]);
    assert_eq!(ran.code, Some(2), "{}", ran.stderr);
    assert!(target.is_dir());
}

// ---------------------------------------------------------------- masked views

#[test]
fn the_masked_views_of_two_schemas_stand_side_by_side_and_can_be_made_again() {
    let (Some(one), Some(two)) = (
        Schema::new("mask", "CREATE TABLE \"Cust Omers\" (id int, email text)"),
        Schema::new(
            "mask",
            "CREATE TABLE \"Cust Omers\" (phone text, email text)",
        ),
    ) else {
        return;
    };
    let uri = &one.uri;
    for schema in [&one, &two] {
        let name = &schema.name;
        sql(
            uri,
            &format!("INSERT INTO {name}.\"Cust Omers\" (email) VALUES ('{name}@example.com')"),
        );
        let made = ["mask-rules", uri, "--schema", name, "--format", "sql"];
        let script = succeed(&made);
        // Another search_path must not move the view, and a second run is fine.
        for _ in 0..2 {
            sql(uri, &format!("SET search_path = public; {script}"));
        }
    }
    let views = format!(
        "SELECT string_agg(schemaname, ',' ORDER BY schemaname) FROM pg_views \
         WHERE viewname = 'masked_Cust Omers' AND schemaname IN ('{}', '{}')",
        one.name, two.name
    );
    let mut names = [one.name.as_str(), two.name.as_str()];
    names.sort_unstable();
    assert_eq!(sql(uri, &views).trim_matches('"'), names.join(","));
    let shown = sql(
        uri,
        &format!("SELECT email FROM {}.\"masked_Cust Omers\"", two.name),
    );
    assert_eq!(shown, "qa***@example.com");
}
