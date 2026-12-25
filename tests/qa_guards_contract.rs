//! QA contract for the production guards, the connection strings people are
//! given, what is said of a password, and what a transaction came to.

#![allow(clippy::print_stderr)]

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Nothing listens here, so a command that gets past its checks exits with 4.
const NOWHERE: &str = "postgres://app@127.0.0.1:1/orders";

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

fn run(args: &[&str]) -> Output {
    let root = tempfile::tempdir().expect("private directories");
    command(root.path())
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius")
}

/// Types `script` into plain mode, in directories that outlive it.
fn plain(root: &Path, args: &[&str], script: &str) -> String {
    let mut child = command(root)
        .arg("connect")
        .args(args)
        .arg("--plain")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(script.as_bytes())
        .expect("type");
    let output = child.wait_with_output().expect("wait");
    stdout(&output) + &stderr(&output)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

fn server() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

/// The rows of `sql` as CSV without a header.
#[track_caller]
fn rows(uri: &str, sql: &str) -> String {
    let output = run(&["query", uri, "--format", "csv", "--no-header", "-c", sql]);
    assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
    stdout(&output).trim().to_owned()
}

/// `SELECT ... INTO` creates a table, whatever its first word says.
#[test]
fn a_query_that_creates_a_table_is_held_on_production() {
    let create = "SELECT 1 AS id INTO copied";
    let analyzed = "EXPLAIN ANALYZE WITH x AS (SELECT 1 AS id) SELECT * INTO copied FROM x";
    for args in [
        ["query", NOWHERE, "-c", create],
        ["query", NOWHERE, "-c", analyzed],
        ["analytics", NOWHERE, "-c", create],
        ["bench", NOWHERE, "-c", create],
    ] {
        let mut args = args.to_vec();
        args.extend(["--environment", "production"]);
        let refused = run(&args);
        assert_eq!(code(&refused), 2, "{args:?}: {}", stderr(&refused));
        assert!(stderr(&refused).contains("--allow-write"), "{args:?}");
        args.push("--allow-write");
        assert_eq!(code(&run(&args)), 4, "{args:?}");
    }
    // The word on its own must not hold a read.
    for read in [
        "SELECT 'moved into place'",
        "SELECT \"into\" FROM orders -- into",
    ] {
        let past = run(&["query", NOWHERE, "--environment", "production", "-c", read]);
        assert_eq!(code(&past), 4, "{read}: {}", stderr(&past));
    }
}

#[test]
fn plain_mode_asks_before_a_query_creates_a_table_on_production() {
    let Some(uri) = server() else {
        return;
    };
    let name = format!("qa_guards_copy_{}", std::process::id());
    let root = tempfile::tempdir().expect("private directories");
    let said = plain(
        root.path(),
        &[&uri, "--environment", "production"],
        &format!("SELECT 1 AS id INTO {name};\nno\n"),
    );
    let created = rows(&uri, &format!("SELECT to_regclass('{name}') IS NOT NULL"));
    if created == "t" {
        let _ = run(&["query", &uri, "-c", &format!("DROP TABLE {name}")]);
    }
    assert_eq!(created, "f", "{said}");
    assert!(said.contains("Nothing was sent"), "{said}");
}

/// Every way to get a connection string slightly wrong, with a password in it.
/// Neither what is printed nor what is kept on disk may hold a piece of it.
#[test]
fn a_mistyped_connection_string_never_shows_a_piece_of_its_password() {
    let root = tempfile::tempdir().expect("private directories");
    let mut strings = vec![
        "host=127.0.0.1 port=1 password='Alpha1 Bravo2".to_owned(),
        "host=127.0.0.1 port=none password=Alpha1".to_owned(),
        "jdbc:postgresql://127.0.0.1:1/d?user=u&password=Alpha1".to_owned(),
    ];
    for password in [
        "Alpha1",
        "Alpha1/Bravo2",
        "Alpha1?Bravo2",
        "Alpha1#Bravo2",
        "Alpha1@Bravo2",
        "Alpha1%Bravo2",
        "77/Bravo2?Alpha1",
    ] {
        for scheme in [
            "",
            "//",
            "postgres:/",
            "postgres//",
            "POSTGRES://",
            "postgresql+asyncpg://",
            "postgres://",
        ] {
            strings.push(format!("{scheme}u:{password}@127.0.0.1:1/d"));
        }
    }
    for string in &strings {
        for args in [
            vec!["query", string, "-c", "SELECT 1", "--verbose"],
            vec!["connect", string, "--check"],
            vec!["backup", string, "-o", "never.dump", "--dry-run"],
            vec![
                "query",
                "-d",
                string,
                "-H",
                "127.0.0.1",
                "-p",
                "1",
                "-c",
                "SELECT 1",
            ],
        ] {
            let output = command(root.path())
                .env("IGNATIUS_LOG", "trace")
                .stdin(Stdio::null())
                .args(&args)
                .output()
                .expect("run");
            let said = stdout(&output) + &stderr(&output);
            for piece in ["Alpha1", "Bravo2"] {
                assert!(!said.contains(piece), "{args:?} shows {piece}: {said}");
            }
        }
    }
    let mut folders = vec![root.path().to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let kept = String::from_utf8_lossy(&std::fs::read(&path).expect("file")).into_owned();
            assert!(
                !kept.contains("Alpha1") && !kept.contains("Bravo2"),
                "{} keeps a piece",
                path.display()
            );
        }
    }
}

/// The parameters that hosting providers and their guides put behind an address.
#[test]
fn the_parameters_of_ordinary_providers_connect_or_say_what_to_do() {
    let Some(uri) = server() else {
        return;
    };
    let base = uri.split('?').next().expect("address");
    for parameters in [
        // A pooler, with the parameters that an ORM reads.
        "pgbouncer=true&connection_limit=1&sslmode=prefer",
        "sslmode=prefer&connect_timeout=10&application_name=app&target_session_attrs=read-write",
        "sslmode=prefer&keepalives=1&keepalives_idle=30&tcp_user_timeout=10000",
        "options=-c%20search_path%3Dpublic%20-c%20statement_timeout%3D0",
        "gssencmode=disable&sslsni=1&sslnegotiation=postgres&sslcertmode=allow",
        "ssl_min_protocol_version=TLSv1.2",
    ] {
        let done = run(&[
            "query",
            &format!("{base}?{parameters}"),
            "-c",
            "SELECT 41 + 1",
        ]);
        assert_eq!(code(&done), 0, "{parameters}: {}", stderr(&done));
        assert!(stdout(&done).contains("42"), "{parameters}");
    }
    for (parameters, named, advice) in [
        (
            "sslmode=require&channel_binding=require",
            "channel_binding",
            "remove",
        ),
        (
            "options=endpoint%3Dep-calm-1234",
            "endpoint",
            "remove `options`",
        ),
        (
            "options=project%3Dep-calm-1234",
            "project",
            "remove `options`",
        ),
        (
            "hostaddr=127.0.0.1",
            "hostaddr",
            "give the address as the host",
        ),
    ] {
        let refused = run(&["query", &format!("{base}?{parameters}"), "-c", "SELECT 1"]);
        let said = stderr(&refused);
        assert_eq!(code(&refused), 3, "{parameters}: {said}");
        assert!(said.contains(named) && said.contains(advice), "{said}");
    }
}

/// The tools would otherwise find a certificate in the home directory and send it.
#[test]
fn a_withheld_client_certificate_is_withheld_from_the_tools_too() {
    let given = "postgres://u:p@db.example/d?sslmode=require&sslcert=/c.pem&sslkey=/k.pem";
    for (mode, withheld) in [("disable", true), ("allow", false)] {
        let uri = format!("{given}&sslcertmode={mode}");
        for args in [
            ["backup", &uri, "-o", "x.dump", "--dry-run"],
            ["restore", &uri, "-i", "x.dump", "--dry-run"],
        ] {
            let shown = stdout(&run(&args));
            let has = |line: &str| shown.lines().any(|shown| shown == line);
            assert_eq!(has("Env: PGSSLCERTMODE=disable"), withheld, "{shown}");
            assert_eq!(has("Env: PGSSLCERT=/c.pem"), !withheld, "{shown}");
        }
    }
}

/// Which answers to `COMMIT` are a loss, and which are what was asked for.
#[test]
fn a_rollback_is_an_error_only_where_a_commit_was_asked_for() {
    let Some(uri) = server() else {
        return;
    };
    let lost = "the transaction was rolled back, not committed";
    let fail = "BEGIN;\nSELECT 1/0;\n";
    for (ending, is_lost) in [
        ("COMMIT;", true),
        ("commit work;", true),
        ("/* done */ END TRANSACTION;", true),
        ("COMMIT AND CHAIN;\nROLLBACK;", true),
        ("PREPARE TRANSACTION 'qa_guards_never';", true),
        ("ROLLBACK;", false),
        ("-- undo\nABORT;", false),
        ("/* undo */ ROLLBACK AND CHAIN;\nROLLBACK;", false),
    ] {
        let root = tempfile::tempdir().expect("private directories");
        let said = plain(
            root.path(),
            &[&uri],
            &format!("{fail}{ending}\nSELECT 'still ' || 'here';\n"),
        );
        assert_eq!(said.contains(lost), is_lost, "{ending}: {said}");
        assert!(said.contains("still here"), "{ending}: {said}");
        let history = command(root.path())
            .args(["history", "list"])
            .output()
            .expect("history");
        assert_eq!(
            stdout(&history).contains("rolled"),
            is_lost,
            "{ending}: {}{}",
            stdout(&history),
            stderr(&history)
        );
    }

    // A failure undone to a savepoint is no loss: the rest is committed.
    let name = format!("qa_guards_kept_{}", std::process::id());
    let root = tempfile::tempdir().expect("private directories");
    let said = plain(
        root.path(),
        &[&uri],
        &format!(
            "BEGIN;\nCREATE TABLE {name} AS SELECT 1 AS id;\nSAVEPOINT s;\nSELECT 1/0;\n\
             ROLLBACK TO SAVEPOINT s;\nCOMMIT;\n"
        ),
    );
    let kept = rows(&uri, &format!("SELECT to_regclass('{name}') IS NOT NULL"));
    let _ = run(&["query", &uri, "-c", &format!("DROP TABLE IF EXISTS {name}")]);
    assert_eq!(kept, "t", "{said}");
    assert!(!said.contains(lost), "{said}");
}
