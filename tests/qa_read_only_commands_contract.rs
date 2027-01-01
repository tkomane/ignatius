//! QA contract: what a read-only session refuses itself, because PostgreSQL would
//! carry it out, and what it must not refuse.
//!
//! Set `IGNATIUS_TEST_PG_URI` for these tests. Without it they skip.

#![allow(clippy::print_stderr)]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

struct Answer {
    code: Option<i32>,
    out: String,
    err: String,
}

impl From<Output> for Answer {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code(),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

/// The client with a configuration, a history and an environment of its own.
struct Client {
    uri: String,
    home: tempfile::TempDir,
}

impl Client {
    fn or_skip() -> Option<Self> {
        Some(Self {
            uri: uri_or_skip()?,
            home: tempfile::tempdir().expect("a folder"),
        })
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
        command
            .env("IGNATIUS_CONFIG_DIR", self.home.path().join("config"))
            .env("IGNATIUS_DATA_DIR", self.home.path().join("data"))
            .args(args)
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Answer {
        self.command(args).output().expect("run ignatius").into()
    }

    fn read_only(&self, sql: &str) -> Answer {
        self.run(&["query", &self.uri, "--read-only", "-c", sql])
    }

    /// Runs `sql` without read-only and returns its last value.
    fn sets(&self, sql: &str) -> String {
        let ran = self.run(&[
            "query",
            &self.uri,
            "-c",
            sql,
            "--format",
            "csv",
            "--no-header",
        ]);
        assert_eq!(ran.code, Some(0), "{sql}: {}", ran.err);
        ran.out.trim().to_owned()
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.home.path().join(name);
        std::fs::write(&path, text).expect("write a file");
        path.to_str().expect("a path").to_owned()
    }
}

/// A prepared transaction that another session left is data. Ending it writes.
#[test]
fn ending_a_prepared_transaction_is_refused_too() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    for (sql, command) in [
        ("COMMIT PREPARED 'ig_qa_none'", "COMMIT PREPARED"),
        (
            "rollback /* it */ prepared 'ig_qa_none'",
            "ROLLBACK PREPARED",
        ),
    ] {
        let refused = client.read_only(sql);
        assert_eq!(refused.code, Some(2), "{sql}: {}", refused.err);
        let expected = format!("refusing {command} on a read-only session; it was not sent");
        assert!(refused.err.contains(&expected), "{}", refused.err);
        // The server has its own answer once the session may write.
        let sent = client.run(&["query", &client.uri, "-c", sql]);
        assert_eq!(sent.code, Some(7), "{sql}: {}", sent.err);
    }
    // These end the session's own transaction.
    let ran = client.read_only("BEGIN; SELECT 1; ROLLBACK; BEGIN; COMMIT");
    assert_eq!(ran.code, Some(0), "{}", ran.err);
}

/// Words that stand in a string, a name or an option are no command.
#[test]
fn a_read_is_never_refused() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    for sql in [
        r"SELECT 'C:\' AS folder, '; ANALYZE later; --' AS note",
        r"SELECT * FROM (VALUES ('C:\'), ('x; VACUUM y; --')) AS v",
        r"SELECT E'\'; VACUUM; --'",
        "SELECT $$; VACUUM; $$",
        "SELECT 'vacuum' AS vacuum",
        "SELECT 1 AS \"x; CHECKPOINT; \"",
        "SELECT 1 /* ; REINDEX TABLE t; */ -- ; CLUSTER",
        "EXPLAIN ANALYZE SELECT 1",
        "EXPLAIN (ANALYZE, COSTS off) SELECT 1",
        "PREPARE reindex AS SELECT 1; EXECUTE reindex; DEALLOCATE reindex",
        "BEGIN; DECLARE cluster CURSOR FOR SELECT 1; FETCH 1 FROM cluster; COMMIT",
        "SHOW ALL",
        "TABLE pg_catalog.pg_am",
    ] {
        let ran = client.read_only(sql);
        assert_eq!(ran.code, Some(0), "{sql}: {}", ran.err);
    }
    let bench = ["bench", &client.uri, "--read-only", "--runs", "1", "-c"];
    let ran = client.run(&[&bench[..], &["EXPLAIN ANALYZE SELECT 1"]].concat());
    assert_eq!(ran.code, Some(0), "{}", ran.err);
}

/// With the other setting, the same text is a command. The server's setting decides.
#[test]
fn a_command_that_only_this_server_sees_is_refused() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    let sql = r"SET standard_conforming_strings = off; SELECT '\''; REINDEX TABLE pg_am; --'";
    let refused = client.read_only(sql);
    assert_eq!(refused.code, Some(2), "{}", refused.err);
    assert!(refused.err.contains("refusing REINDEX"), "{}", refused.err);
}

/// The state of the session at that statement counts, not how the client was started.
#[test]
fn the_refusal_follows_the_session_and_names_the_statement() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    let table = format!("public.ig_qa_ro_{}", std::process::id());
    client.sets(&format!(
        "DROP TABLE IF EXISTS {table}; CREATE TABLE {table} (a int); INSERT INTO {table} VALUES (1)"
    ));
    // Another file shows that the table was rewritten.
    let file = || client.sets(&format!("SELECT pg_relation_filenode('{table}')"));
    let rewrite = format!("VACUUM FULL {table}");
    for (before, statement) in [
        ("", 1),
        ("SELECT 1; ", 2),
        ("BEGIN READ WRITE; SELECT 1; COMMIT; ", 4),
        (
            "SET default_transaction_read_only = off; SELECT 1; \
             SET default_transaction_read_only = on; ",
            4,
        ),
    ] {
        let was = file();
        let refused = client.read_only(&format!("{before}{rewrite}"));
        assert_eq!(refused.code, Some(2), "{before}: {}", refused.err);
        let expected = format!("Statement: {statement}\n");
        assert!(refused.err.contains(&expected), "{before}: {}", refused.err);
        assert_eq!(file(), was, "{before}: nothing was rewritten");
    }
    for before in [
        "SET default_transaction_read_only = off; ",
        "SET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE; ",
    ] {
        let was = file();
        let ran = client.read_only(&format!("{before}{rewrite}"));
        assert_eq!(ran.code, Some(0), "{before}: {}", ran.err);
        assert_ne!(file(), was, "{before}");
    }
    let was = file();
    let ran = client.read_only(&format!("BEGIN READ WRITE; REINDEX TABLE {table}; COMMIT"));
    assert_eq!(ran.code, Some(0), "{}", ran.err);

    // Every other way in to the same session.
    let book = client.file("book.md", &format!("```sql\nSELECT 1;\n{rewrite};\n```\n"));
    let output = client.home.path().join("rows.csv");
    let output = output.to_str().expect("a path").to_owned();
    let uri = client.uri.as_str();
    for (args, code) in [
        (
            vec![
                "runbook",
                "--file",
                &book,
                uri,
                "--allow-writes",
                "--read-only",
            ],
            1,
        ),
        (vec!["analytics", uri, "--read-only", "-c", &rewrite], 2),
        (
            vec![
                "bench",
                uri,
                "--read-only",
                "--no-rollback",
                "--runs",
                "1",
                "-c",
                "SELECT 1",
                "--candidate",
                &rewrite,
            ],
            2,
        ),
        (
            vec![
                "query",
                uri,
                "--read-only",
                "--format",
                "json",
                "-c",
                &rewrite,
            ],
            2,
        ),
        (
            vec![
                "query",
                uri,
                "--read-only",
                "--format",
                "csv",
                "--output",
                &output,
                "-c",
                &rewrite,
            ],
            9,
        ),
    ] {
        let refused = client.run(&args);
        assert_eq!(refused.code, Some(code), "{args:?}: {}", refused.err);
        let said = format!("{}{}", refused.out, refused.err);
        assert!(said.contains("refusing VACUUM"), "{args:?}: {said}");
    }

    // Plain mode goes on afterwards, in the same session.
    let mut plain = client
        .command(&["--plain", "connect", uri, "--read-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start plain mode");
    let typed = format!("{rewrite};\nSELECT 6 * 7;\n\\q\n");
    plain
        .stdin
        .take()
        .expect("its input")
        .write_all(typed.as_bytes())
        .expect("type");
    let ran = Answer::from(plain.wait_with_output().expect("plain mode ends"));
    let said = format!("{}{}", ran.out, ran.err);
    assert!(said.contains("refusing VACUUM"), "{said}");
    assert!(said.contains(" 42 "), "{said}");

    assert_eq!(file(), was, "none of them rewrote the table");
    client.sets(&format!("DROP TABLE {table}"));
}
