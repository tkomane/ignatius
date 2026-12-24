//! Contract: which commands ask before they change production, what happens to a
//! connection parameter that cannot be applied, and what is said when PostgreSQL
//! rolls a transaction back or ends the session.

#![allow(clippy::print_stderr)]

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Nothing listens here, so a command that gets past its checks exits with 4.
const NOWHERE: &str = "postgres://app@127.0.0.1:1/orders";

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

fn command(root: &Path) -> Command {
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
        .env_remove("IGNATIUS_LOG");
    command
}

/// Runs a command with `variables` set, in directories of its own.
fn run(args: &[&str], variables: &[(&str, &str)]) -> Output {
    let root = tempfile::tempdir().expect("private directories");
    command(root.path())
        .args(args)
        .envs(variables.iter().copied())
        .output()
        .expect("run ignatius")
}

/// The shared server, or `None` with a message.
fn server() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

/// One value from the server.
fn value(uri: &str, sql: &str) -> String {
    let output = run(
        &["query", uri, "--format", "csv", "--no-header", "-c", sql],
        &[],
    );
    assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
    stdout(&output).trim().to_owned()
}

fn with_parameter(uri: &str, parameter: &str) -> String {
    let separator = if uri.contains('?') { '&' } else { '?' };
    format!("{uri}{separator}{parameter}")
}

/// A table that is dropped when the test ends.
struct Table<'a> {
    uri: &'a str,
    name: String,
}

impl<'a> Table<'a> {
    fn new(uri: &'a str, label: &str) -> Self {
        let name = format!("guards_{label}_{}", std::process::id());
        let sql = format!(
            "DROP TABLE IF EXISTS {name}; CREATE TABLE {name} (id int PRIMARY KEY); \
             INSERT INTO {name} SELECT generate_series(1, 5)"
        );
        let output = run(&["query", uri, "-c", &sql], &[]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        Self { uri, name }
    }

    fn rows(&self) -> String {
        value(self.uri, &format!("SELECT count(*) FROM {}", self.name))
    }
}

impl Drop for Table<'_> {
    fn drop(&mut self) {
        let sql = format!("DROP TABLE IF EXISTS {}", self.name);
        let _ = run(&["query", self.uri, "-c", &sql], &[]);
    }
}

#[test]
fn commands_that_can_change_production_refuse_before_connecting() {
    let write = "WITH gone AS (DELETE FROM orders RETURNING *) SELECT * FROM gone";
    for args in [
        vec!["analytics", NOWHERE, "-c", write],
        vec!["analytics", NOWHERE, "-c", "SELECT 1; DROP TABLE orders"],
        vec!["plan-diff", NOWHERE, "--analyze", "-a", write],
        vec![
            "plan-diff",
            NOWHERE,
            "--analyze",
            "-a",
            "SELECT 1",
            "-b",
            write,
        ],
        vec!["profile-queries", NOWHERE, "--reset"],
    ] {
        let mut args = args.clone();
        args.extend(["--environment", "production"]);
        let refused = run(&args, &[]);
        assert_eq!(code(&refused), 2, "{args:?}: {}", stderr(&refused));
        assert!(stderr(&refused).contains("production"), "{args:?}");
        assert!(stderr(&refused).contains("--allow-write"), "{args:?}");

        // Past the check, the next thing is a server that is not there.
        args.push("--allow-write");
        assert_eq!(code(&run(&args, &[])), 4, "{args:?}");
    }
    for args in [
        vec!["analytics", NOWHERE, "-c", "SELECT 1"],
        // Without ANALYZE the statement is planned and never run.
        vec!["plan-diff", NOWHERE, "-a", write],
        vec!["profile-queries", NOWHERE],
    ] {
        let mut args = args.clone();
        args.extend(["--environment", "production"]);
        assert_eq!(code(&run(&args, &[])), 4, "{args:?}");
    }
    // PostgreSQL would reset the statistics in a read-only session.
    let args = [
        "profile-queries",
        NOWHERE,
        "--reset",
        "--read-only",
        "--allow-write",
    ];
    let refused = run(&args, &[]);
    assert_eq!(code(&refused), 2, "{}", stderr(&refused));
}

#[test]
fn a_read_only_session_has_the_server_refuse_the_write_instead() {
    let Some(uri) = server() else { return };
    let table = Table::new(&uri, "held");
    let delete = format!("DELETE FROM {} RETURNING *", table.name);
    for args in [
        vec!["analytics", &uri, "-c", &delete],
        vec!["plan-diff", &uri, "--analyze", "-a", &delete],
    ] {
        let mut args = args.clone();
        args.extend(["--environment", "production", "--read-only"]);
        let output = run(&args, &[]);
        assert_eq!(code(&output), 7, "{args:?}: {}", stderr(&output));
        assert!(
            stderr(&output).contains("read-only transaction"),
            "{args:?}"
        );
    }
    assert_eq!(table.rows(), "5");
    let args = [
        "analytics",
        &uri,
        "--environment",
        "production",
        "--allow-write",
        "-c",
        &delete,
    ];
    assert_eq!(code(&run(&args, &[])), 0);
    assert_eq!(table.rows(), "0");
}

#[test]
fn a_parameter_that_cannot_be_applied_stops_the_command_and_names_its_source() {
    for (variable, value, named) in [
        ("PGHOSTADDR", "10.0.0.5", "hostaddr (from PGHOSTADDR)"),
        (
            "PGREQUIREAUTH",
            "scram-sha-256",
            "require_auth (from PGREQUIREAUTH)",
        ),
        (
            "PGSSLNEGOTIATION",
            "direct",
            "sslnegotiation (from PGSSLNEGOTIATION)",
        ),
        ("PGOPTIONS", "-c role=owner", "PGOPTIONS holds \"role\""),
    ] {
        for args in [
            vec!["query", NOWHERE, "-c", "SELECT 1"],
            vec!["ddl", NOWHERE],
            vec!["migrate", "status", NOWHERE],
        ] {
            let output = run(&args, &[(variable, value)]);
            assert_eq!(code(&output), 3, "{variable} {args:?}: {}", stderr(&output));
            assert!(stderr(&output).contains(named), "{}", stderr(&output));
        }
    }
    let root = tempfile::tempdir().expect("private directories");
    std::fs::create_dir(root.path().join("config")).expect("config directory");
    let profile =
        |name| format!("[profiles.{name}]\nhost='127.0.0.1'\nport=1\ndbname='d'\nuser='u'\n");
    std::fs::write(
        root.path().join("config/config.toml"),
        format!("schema_version = 1\n{}{}", profile("a"), profile("b")),
    )
    .expect("config file");
    let output = command(root.path())
        .args(["fleet", "--baseline", "@a", "--candidate", "@b"])
        .env("PGHOSTADDR", "10.0.0.5")
        .output()
        .expect("run fleet");
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("PGHOSTADDR"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_parameter_without_effect_is_said_once_on_standard_error() {
    let target = format!("{NOWHERE}?keepalives_idle=60&schema=public");
    for args in [
        vec!["query", &target, "-c", "SELECT 1"],
        vec!["diff", &target, "--target2", &target],
        vec!["doctor", "--target", &target],
        vec!["connect", "--check", &target],
        vec!["--plain", "connect", &target],
    ] {
        let output = run(&args, &[]);
        for name in ["keepalives_idle", "schema"] {
            let note = format!("Note: {name}: parameter is not applied by this release");
            assert_eq!(
                stderr(&output).matches(&note).count(),
                1,
                "{args:?}: {}",
                stderr(&output)
            );
            assert!(!stdout(&output).contains(&note), "{args:?}");
        }
    }
}

#[test]
fn server_options_reach_the_session() {
    let Some(uri) = server() else { return };
    let sql = "SELECT concat_ws('|', current_setting('search_path'), \
               current_setting('statement_timeout'), current_setting('transaction_read_only'))";
    let given = with_parameter(
        &uri,
        "options=-csearch_path%3Dtenant_a%20-cstatement_timeout%3D45000%20-cdefault_transaction_read_only%3Don",
    );
    assert_eq!(value(&given, sql), "tenant_a|45s|on");

    let output = run(
        &["query", &uri, "--format", "csv", "--no-header", "-c", sql],
        &[("PGOPTIONS", "-c search_path=Tenant_B")],
    );
    // PostgreSQL folds a name that is not quoted.
    assert!(
        stdout(&output).starts_with("tenant_b|"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_password_in_a_malformed_target_is_never_repeated() {
    for target in [
        "postgres://app:kiwi/plum@127.0.0.1:1/orders",
        "postgres://app:kiwi%plum@127.0.0.1:1/orders",
        "postgres://app:12?x=plum@127.0.0.1:1/orders",
        "postgresql+psycopg://app:kiwiplum@127.0.0.1:1/orders",
        "host=127.0.0.1 password=kiwi plum",
    ] {
        for verbose in [&[][..], &["--verbose"][..]] {
            let mut args = verbose.to_vec();
            args.extend(["query", target, "-c", "SELECT 1"]);
            let output = run(&args, &[]);
            assert_eq!(code(&output), 3, "{target}: {}", stderr(&output));
            let said = stderr(&output) + &stdout(&output);
            assert!(!said.contains("kiwi") && !said.contains("plum"), "{said}");
        }
    }
}

#[test]
fn a_commit_that_rolled_back_is_reported_as_one() {
    let Some(uri) = server() else { return };
    let table = Table::new(&uri, "commit");
    let root = tempfile::tempdir().expect("private directories");
    let mut child = command(root.path())
        .args(["--plain", "connect", &uri])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("plain client");
    let name = &table.name;
    let mut input = format!("BEGIN;\nINSERT INTO {name} VALUES (6);\nCOMMIT;\n");
    for end in [
        "COMMIT;",
        "END;",
        "/* c */ commit work;",
        "COMMIT AND CHAIN;",
        "PREPARE TRANSACTION 'g';",
    ] {
        input.push_str(&format!(
            "BEGIN;\nINSERT INTO {name} VALUES (7);\nSELECT 1/0;\n{end}\nROLLBACK;\n"
        ));
    }
    input.push_str("BEGIN;\nSELECT 1/0;\nABORT;\n\\q\n");
    child
        .stdin
        .take()
        .expect("input")
        .write_all(input.as_bytes())
        .expect("type the statements");
    let output = child.wait_with_output().expect("wait");
    let said = stderr(&output);
    assert_eq!(
        said.matches("the transaction was rolled back, not committed")
            .count(),
        5,
        "{said}"
    );
    assert_eq!(
        table.rows(),
        "6",
        "only the first transaction was committed"
    );

    let history = command(root.path())
        .args(["history", "export", "--format", "jsonl"])
        .output()
        .expect("export the history");
    let entries: Vec<serde_json::Value> = stdout(&history)
        .lines()
        .map(|line| serde_json::from_str(line).expect("entry"))
        .collect();
    let outcomes = |sql: &str| -> Vec<&str> {
        entries
            .iter()
            .filter(|entry| entry["sql"] == sql)
            .map(|entry| entry["outcome"].as_str().expect("outcome"))
            .collect()
    };
    // Newest first.
    assert_eq!(outcomes("COMMIT;"), ["rolled-back", "succeeded"]);
    assert_eq!(outcomes("END;"), ["rolled-back"]);
    assert_eq!(outcomes("COMMIT AND CHAIN;"), ["rolled-back"]);
    assert_eq!(outcomes("PREPARE TRANSACTION 'g';"), ["rolled-back"]);
    assert_eq!(outcomes("ABORT;"), ["succeeded"]);

    let filtered = command(root.path())
        .args(["history", "search", "--status", "rolled-back"])
        .output()
        .expect("search the history");
    assert_eq!(
        stdout(&filtered).matches("rolled back").count(),
        5,
        "{}",
        stdout(&filtered)
    );
}

#[test]
fn a_backend_that_is_terminated_exits_with_the_connection_code() {
    let Some(uri) = server() else { return };
    let marker = format!("guards-{}", std::process::id());
    let own = with_parameter(&uri, &format!("application_name={marker}"));
    let routine = format!("guards_sleep_{}", std::process::id());
    let create = format!(
        "CREATE OR REPLACE FUNCTION {routine}() RETURNS void LANGUAGE sql AS 'SELECT pg_sleep(60)'"
    );
    assert_eq!(code(&run(&["query", &uri, "-c", &create], &[])), 0);
    let files = tempfile::tempdir().expect("migrations");
    std::fs::write(files.path().join("1_slow.sql"), "SELECT pg_sleep(60);").expect("migration");
    let files = files.path().to_str().expect("UTF-8 path");

    // The ledger lives in a schema of its own, away from other tests.
    let schema = format!("guards_ledger_{}", std::process::id());
    assert_eq!(
        code(&run(
            &["query", &uri, "-c", &format!("CREATE SCHEMA {schema}")],
            &[]
        )),
        0
    );
    let mut codes = Vec::new();
    for args in [
        vec![
            "migrate",
            "apply",
            &own,
            "--dir",
            files,
            "--search-path",
            &schema,
        ],
        vec!["run-routine", &own, &routine, "--rollback", "false"],
    ] {
        let root = tempfile::tempdir().expect("private directories");
        let mut child = command(root.path())
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the command");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let end = format!(
            "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity \
             WHERE application_name = '{marker}' AND wait_event = 'PgSleep'"
        );
        while value(&uri, &end) == "0" {
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                break;
            }
        }
        let output = child.wait_with_output().expect("wait");
        codes.push((output.status.code(), stderr(&output)));
    }
    let clean = format!("DROP FUNCTION {routine}(); DROP SCHEMA {schema} CASCADE");
    assert_eq!(code(&run(&["query", &uri, "-c", &clean], &[])), 0);
    for (exit, said) in codes {
        assert_eq!(exit, Some(4), "{said}");
    }
}

#[test]
fn config_validate_refuses_the_profiles_that_commands_refuse() {
    for (field, named) in [
        ("read_only = true", "read_only"),
        ("enviroment = 'production'", "enviroment"),
        ("password = 'p'", "password"),
        ("sslmode = 'verified'", "sslmode"),
        ("statement-timeout = 'soon'", "statement-timeout"),
        ("auth = 'nobody'", "nobody"),
    ] {
        let root = tempfile::tempdir().expect("private directories");
        std::fs::create_dir(root.path().join("config")).expect("config directory");
        std::fs::write(
            root.path().join("config/config.toml"),
            format!("schema_version = 1\n[profiles.p]\nhost = 'db.example.net'\n{field}\n"),
        )
        .expect("config file");
        for args in [
            vec!["config", "validate"],
            vec!["query", "@p", "-c", "SELECT 1"],
        ] {
            let output = command(root.path()).args(&args).output().expect("run");
            assert_eq!(code(&output), 3, "{field} {args:?}: {}", stderr(&output));
            assert!(stderr(&output).contains(named), "{}", stderr(&output));
        }
    }
}
