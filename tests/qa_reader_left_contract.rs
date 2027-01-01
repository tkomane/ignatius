//! QA contract: a command whose reader stops early ends with the exit code of its
//! work. A reader here takes one line and leaves, as `head -1` does.
//!
//! Set `IGNATIUS_TEST_PG_URI` for these tests. Without it they skip.

#![allow(clippy::print_stderr)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Client {
    uri: String,
    home: tempfile::TempDir,
}

impl Client {
    fn or_skip() -> Option<Self> {
        match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => Some(Self {
                uri,
                home: tempfile::tempdir().expect("a folder"),
            }),
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                None
            }
        }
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

    /// Runs SQL and returns its last value.
    fn sets(&self, uri: &str, sql: &str) -> String {
        let ran = self
            .command(&["query", uri, "-c", sql, "--format", "csv", "--no-header"])
            .output()
            .expect("run SQL");
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success(), "{sql}: {said}");
        String::from_utf8_lossy(&ran.stdout).trim().to_owned()
    }

    /// The exit code when a reader takes one line of standard output and leaves, and
    /// what standard error said. With `both`, one reader has the two, and it has left
    /// before anything was said.
    fn left_early(&self, args: &[&str], both: bool) -> (Option<i32>, String) {
        if both {
            let (reader, writer) = std::io::pipe().expect("a pipe");
            drop(reader);
            let status = self
                .command(args)
                .stdout(writer.try_clone().expect("the same pipe"))
                .stderr(writer)
                .status()
                .expect("run ignatius");
            return (status.code(), String::new());
        }
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run ignatius");
        let mut line = String::new();
        // What it said about an error fits in the pipe, so nothing waits for a reader.
        BufReader::with_capacity(16, child.stdout.take().expect("its output"))
            .read_line(&mut line)
            .expect("one line");
        let ended = child.wait_with_output().expect("it ends");
        let said = String::from_utf8_lossy(&ended.stderr).into_owned();
        (ended.status.code(), said)
    }

    fn path(&self, name: &str) -> String {
        let path = self.home.path().join(name);
        path.to_str().expect("a path").to_owned()
    }
}

fn in_database(uri: &str, database: &str) -> String {
    let (server, rest) = uri.rsplit_once('/').expect("a database in the URI");
    let options = rest.find('?').map_or("", |at| &rest[at..]);
    format!("{server}/{database}{options}")
}

/// More rows than a pipe holds, so the reader is gone while the client writes.
const MANY: &str = "SELECT g, repeat('x', 100) FROM generate_series(1, 9000) AS g";

#[test]
fn an_answer_keeps_the_exit_code_of_every_statement() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    let failing = format!("{MANY}; SELECT 1 / 0");
    let cut = format!("{MANY}; SELECT pg_terminate_backend(pg_backend_pid())");
    for format in ["table", "csv", "json"] {
        for (sql, expected) in [(MANY, 0), (&failing, 7), (&cut, 4)] {
            let args = ["query", &client.uri, "--format", format, "-c", sql];
            for both in [false, true] {
                let (code, said) = client.left_early(&args, both);
                assert_eq!(code, Some(expected), "{format}, both {both}: {said}");
                assert!(!said.contains("Broken pipe"), "{said}");
                assert_eq!(said.is_empty(), expected == 0 || both, "{format}: {said}");
            }
        }
    }
}

/// Two databases and a file show what was done, whatever was read of it.
#[test]
fn a_copy_and_a_migration_are_done_whether_or_not_anybody_reads() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    let name = format!("ig_qa_left_{}", std::process::id());
    client.sets(&client.uri, &format!("DROP DATABASE IF EXISTS {name}"));
    client.sets(&client.uri, &format!("CREATE DATABASE {name}"));
    let other = in_database(&client.uri, &name);
    let table = format!("CREATE SCHEMA {name}; CREATE TABLE {name}.t (id int PRIMARY KEY)");
    client.sets(&client.uri, &table);
    client.sets(&other, &table);
    client.sets(
        &client.uri,
        &format!("INSERT INTO {name}.t SELECT generate_series(1, 500)"),
    );
    let rows = || client.sets(&other, &format!("SELECT count(*) FROM {name}.t"));
    let sync = [
        "sync",
        "--source",
        &client.uri,
        "--target",
        &other,
        "--schema",
        &name,
    ];
    for both in [false, true] {
        let (code, said) = client.left_early(&sync, both);
        assert_eq!(code, Some(0), "both {both}: {said}");
        assert_eq!(rows(), "500");
        // The rows are there already, so this one fails, and says so.
        let (code, said) = client.left_early(&sync, both);
        assert_eq!(code, Some(7), "both {both}: {said}");
        assert_eq!(said.is_empty(), both, "{said}");
        assert_eq!(rows(), "500");
        client.sets(&other, &format!("TRUNCATE {name}.t"));
    }

    let migrations = client.path("migrations");
    std::fs::create_dir(&migrations).expect("a folder");
    for (file, sql) in [
        ("0001_kept.sql", "CREATE TABLE public.kept (a int);"),
        ("0002_fails.sql", "SELECT 1 / 0;"),
    ] {
        std::fs::write(client.home.path().join("migrations").join(file), sql).expect("a file");
    }
    let apply = ["migrate", "apply", &other, "--dir", &migrations];
    let (code, said) = client.left_early(&[&apply[..], &["--to", "0001"]].concat(), true);
    assert_eq!(code, Some(0), "{said}");
    let kept = client.sets(&other, "SELECT to_regclass('public.kept') IS NOT NULL");
    assert_eq!(kept, "t");
    for both in [false, true] {
        let (code, said) = client.left_early(&apply, both);
        assert_eq!(code, Some(7), "both {both}: {said}");
    }

    // Work that was refused keeps its own code too.
    let notes = client.path("notes.md");
    let docs = ["docs", &other, "--output", &notes];
    for (force, expected) in [(false, 0), (false, 2), (true, 0)] {
        let args = [&docs[..], if force { &["--force"] } else { &[] }].concat();
        let (code, said) = client.left_early(&args, true);
        assert_eq!(code, Some(expected), "force {force}: {said}");
        let written = std::fs::read_to_string(&notes).expect("the file");
        assert!(written.contains("kept"), "{written}");
    }

    client.sets(&client.uri, &format!("DROP SCHEMA {name} CASCADE"));
    client.sets(&client.uri, &format!("DROP DATABASE {name} WITH (FORCE)"));
}

/// A disk that is full is no reader that left.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_still_makes_a_change_say_that_its_answer_was_not_written() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    for args in [
        &["notify", &client.uri, "ig_qa_left", "x"][..],
        &["maintain", &client.uri, "analyze", "pg_catalog.pg_am"],
        &["query", &client.uri, "-c", "SELECT 1"],
    ] {
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .expect("a full disk");
        let ran = client
            .command(args)
            .stdout(full)
            .output()
            .expect("run ignatius");
        let said = String::from_utf8_lossy(&ran.stderr);
        assert_eq!(ran.status.code(), Some(70), "{args:?}: {said}");
        assert!(said.contains("No space left"), "{args:?}: {said}");
    }
}

/// Only `listen` has nothing to do once nobody reads it. An export reads its query to
/// the end, and says when that fails.
#[test]
fn listen_stops_with_its_reader_and_an_export_does_not() {
    let Some(client) = Client::or_skip() else {
        return;
    };
    let channel = format!("ig_qa_left_{}", std::process::id());
    let started = Instant::now();
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let mut child = client
        .command(&["listen", &client.uri, &channel, "--timeout", "120"])
        .stdout(writer)
        .stderr(Stdio::null())
        .spawn()
        .expect("listen");
    let ended = loop {
        if let Some(ended) = child.try_wait().expect("its state") {
            break ended;
        }
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("still listening, though nobody reads it");
        }
        client.sets(&client.uri, &format!("NOTIFY {channel}, 'anyone'"));
    };
    assert_eq!(ended.code(), Some(0));

    for (divisor, expected) in [("1", 0), ("(20000 - g)", 7)] {
        let rows = format!(
            "SELECT g, repeat('x', 200), 1 / {divisor} FROM generate_series(1, 20000) AS g"
        );
        let export = ["export", &client.uri, &rows, "--format", "csv"];
        let (code, said) = client.left_early(&export, false);
        assert_eq!(code, Some(expected), "{said}");
        assert_eq!(said.is_empty(), expected == 0, "{said}");
    }
}
