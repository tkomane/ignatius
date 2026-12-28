//! QA contract for `ignatius sync`: `COMPLETED` means that the destination holds
//! the rows the source had at one moment, and a refusal means that nothing
//! changed.
//!
//! Each test makes two databases of its own on the server that
//! `IGNATIUS_TEST_PG_URI` names.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session;
use ignatius::query::result::{ExecutionStatus, JobId};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn binary(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", root.join("config"))
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .env_remove("IGNATIUS_LOG");
    command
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

/// A source and a destination database, dropped at the end of the test.
struct Pair {
    root: tempfile::TempDir,
    admin: String,
    source: String,
    destination: String,
    names: [String; 2],
}

impl Pair {
    /// `None` with a word about the skip when there is no server.
    fn new(label: &str) -> Option<Self> {
        let Some(admin) = std::env::var("IGNATIUS_TEST_PG_URI")
            .ok()
            .filter(|uri| !uri.is_empty())
        else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        };
        let names = ["from", "to"]
            .map(|side| format!("ignatius_qa_sync_{label}_{side}_{}", std::process::id()));
        let (base, query) = admin.split_once('?').unwrap_or((&admin, ""));
        let server = &base[..base.rfind('/').expect("URI has a database path")];
        let [source, destination] = [0, 1].map(|at| format!("{server}/{}?{query}", names[at]));
        let pair = Self {
            root: tempfile::tempdir().expect("temp dir"),
            source,
            destination,
            names,
            admin,
        };
        for name in &pair.names {
            pair.sql(&pair.admin, &format!("CREATE DATABASE {name}"));
        }
        Some(pair)
    }

    #[track_caller]
    fn sql(&self, uri: &str, sql: &str) {
        let output = binary(self.root.path())
            .args(["query", uri, "-c", sql])
            .output()
            .expect("run ignatius");
        assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
    }

    /// The rows of `sql` as CSV without a header.
    #[track_caller]
    fn rows(&self, uri: &str, sql: &str) -> String {
        let output = binary(self.root.path())
            .args(["query", uri, "--format", "csv", "--no-header", "-c", sql])
            .output()
            .expect("run ignatius");
        assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
        stdout(&output).trim().replace("\r\n", "\n")
    }

    fn sync(&self, options: &[&str]) -> Command {
        let mut command = binary(self.root.path());
        command
            .args(["sync", "--source", &self.source])
            .args(["--target", &self.destination])
            .args(options)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Waits until another session of the destination waits for a lock.
    fn wait_until_blocked(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let waiting = "SELECT count(*) FROM pg_stat_activity \
                       WHERE datname = current_database() AND wait_event_type = 'Lock'";
        while self.rows(&self.destination, waiting) == "0" {
            assert!(Instant::now() < deadline, "the sync never waited");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        for name in &self.names {
            let drop = format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)");
            let _ = binary(self.root.path())
                .args(["query", &self.admin, "-c", &drop])
                .output();
        }
    }
}

/// A session of the destination that keeps a transaction open.
struct Holder {
    runtime: tokio::runtime::Runtime,
    session: session::Session,
}

impl Holder {
    fn new(uri: &str) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime");
        let target = resolve(
            Some(uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &Config::default().connection,
        )
        .expect("resolve");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(60)))
            .expect("connect");
        Self { runtime, session }
    }

    #[track_caller]
    fn run(&self, sql: &str) {
        let done = self
            .runtime
            .block_on(self.session.execute(sql, 10, JobId(1)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{:?}", done.error);
    }
}

/// The copy waits for the destination here, long after it read the source's
/// tables. What the source commits meanwhile belongs to another moment.
#[test]
fn a_busy_source_is_copied_as_it_was_at_one_moment() {
    let Some(pair) = Pair::new("moment") else {
        return;
    };
    for uri in [&pair.source, &pair.destination] {
        pair.sql(
            uri,
            "CREATE TABLE account (id int PRIMARY KEY); \
             CREATE TABLE booking (id int PRIMARY KEY, account int REFERENCES account)",
        );
    }
    pair.sql(
        &pair.source,
        "INSERT INTO account VALUES (1), (2); INSERT INTO booking VALUES (10, 1), (20, 2)",
    );
    let holder = Holder::new(&pair.destination);
    holder.run("BEGIN; LOCK TABLE booking IN ACCESS EXCLUSIVE MODE");
    let sync = pair.sync(&["--truncate"]).spawn().expect("spawn");
    pair.wait_until_blocked();
    pair.sql(
        &pair.source,
        "BEGIN; DELETE FROM booking WHERE id = 20; DELETE FROM account WHERE id = 2; \
         INSERT INTO account VALUES (3); INSERT INTO booking VALUES (30, 3); COMMIT",
    );
    holder.run("COMMIT");

    let done = sync.wait_with_output().expect("wait");
    assert_eq!(code(&done), 0, "{}", stderr(&done));
    assert_eq!(
        pair.rows(&pair.destination, "SELECT * FROM booking ORDER BY id"),
        "10,1\n20,2"
    );
    assert_eq!(
        pair.rows(&pair.destination, "SELECT * FROM account ORDER BY id"),
        "1\n2"
    );
}

/// The first check found nothing wrong. By the time the tables are held, a
/// trigger, a policy or another type is there.
#[test]
fn what_changes_while_the_sync_waits_is_refused_with_nothing_written() {
    let Some(pair) = Pair::new("late") else {
        return;
    };
    pair.sql(
        &pair.source,
        "CREATE TABLE t (v numeric(10, 2)); INSERT INTO t VALUES (1.25)",
    );
    for (change, named) in [
        (
            "CREATE FUNCTION skip() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NULL; END'; \
             CREATE TRIGGER late BEFORE INSERT ON t FOR EACH ROW EXECUTE FUNCTION skip()",
            "late on public.t",
        ),
        ("ALTER TABLE t ALTER v TYPE numeric(10, 1)", "numeric(10,1)"),
        ("ALTER TABLE t ADD extra int", "extra"),
    ] {
        for options in [&["--truncate"][..], &[]] {
            pair.sql(
                &pair.destination,
                "DROP TABLE IF EXISTS t; DROP FUNCTION IF EXISTS skip(); \
                 CREATE TABLE t (v numeric(10, 2)); INSERT INTO t VALUES (9)",
            );
            let holder = Holder::new(&pair.destination);
            holder.run("BEGIN; LOCK TABLE t IN ACCESS EXCLUSIVE MODE");
            let sync = pair.sync(options).spawn().expect("spawn");
            pair.wait_until_blocked();
            holder.run(change);
            holder.run("COMMIT");

            let refused = sync.wait_with_output().expect("wait");
            assert_eq!(code(&refused), 2, "{change}: {}", stderr(&refused));
            assert!(stderr(&refused).contains(named), "{}", stderr(&refused));
            assert!(!stdout(&refused).contains("COMPLETED"));
            assert_eq!(
                pair.rows(&pair.destination, "SELECT v::int FROM t"),
                "9",
                "{change} {options:?}"
            );
        }
    }
}

/// Same names in another order, names that need quotes, a column that was
/// dropped, computed and identity columns, and other partitions.
#[test]
fn tables_that_only_look_different_get_the_same_rows() {
    let Some(pair) = Pair::new("shapes") else {
        return;
    };
    pair.sql(
        &pair.source,
        r#"CREATE SCHEMA "Odd.schema";
           CREATE TABLE "Odd.schema"."T ""a""" (gone int, "A b" text, "select" text,
               id int GENERATED ALWAYS AS IDENTITY, twice int GENERATED ALWAYS AS (length("A b") * 2) STORED);
           ALTER TABLE "Odd.schema"."T ""a""" DROP gone;
           INSERT INTO "Odd.schema"."T ""a""" ("A b", "select") VALUES ('first', 'second'), (NULL, '');
           CREATE TABLE parts (id int, k text) PARTITION BY LIST (k);
           CREATE TABLE parts_a PARTITION OF parts FOR VALUES IN ('a');
           CREATE TABLE parts_rest PARTITION OF parts DEFAULT;
           INSERT INTO parts VALUES (1, 'a'), (2, 'b'), (3, NULL);
           CREATE TABLE parent (id int); CREATE TABLE child () INHERITS (parent);
           INSERT INTO parent VALUES (1); INSERT INTO child VALUES (2)"#,
    );
    pair.sql(
        &pair.destination,
        r#"CREATE SCHEMA "Odd.schema";
           CREATE TABLE "Odd.schema"."T ""a""" (
               id int GENERATED ALWAYS AS IDENTITY, "select" text, "A b" text,
               twice int GENERATED ALWAYS AS (length("A b") * 2) STORED);
           CREATE TABLE parts (k text, id int) PARTITION BY HASH (id);
           CREATE TABLE parts_0 PARTITION OF parts FOR VALUES WITH (MODULUS 2, REMAINDER 0);
           CREATE TABLE parts_1 PARTITION OF parts FOR VALUES WITH (MODULUS 2, REMAINDER 1);
           INSERT INTO parts VALUES ('old', 9);
           CREATE TABLE parent (id int); CREATE TABLE child () INHERITS (parent);
           INSERT INTO parent VALUES (8); INSERT INTO child VALUES (9)"#,
    );
    let done = pair
        .sync(&[
            "--truncate",
            "--table",
            r#""Odd.schema"."T ""a""""#,
            "--table",
            "parts",
            "--table",
            "public.parent",
        ])
        .output()
        .expect("run");
    assert_eq!(code(&done), 0, "{}", stderr(&done));
    for query in [
        r#"SELECT id, "A b", "select", twice FROM "Odd.schema"."T ""a""" ORDER BY id"#,
        "SELECT id, k FROM parts ORDER BY id",
        "SELECT id FROM ONLY parent",
    ] {
        assert_eq!(
            pair.rows(&pair.source, query),
            pair.rows(&pair.destination, query),
            "{query}"
        );
    }
    // It was not selected, so it is neither emptied nor copied.
    assert_eq!(pair.rows(&pair.destination, "SELECT id FROM child"), "9");
}

/// A reader at the other end of a pipe gets the report. Looking whether the pipe
/// can be written must not end that reader, because the command would then wait
/// for another one with its work already committed.
#[cfg(unix)]
#[test]
fn a_report_reaches_the_reader_of_a_named_pipe() {
    let Some(pair) = Pair::new("pipe") else {
        return;
    };
    for uri in [&pair.source, &pair.destination] {
        pair.sql(uri, "CREATE TABLE t (i int)");
    }
    pair.sql(&pair.source, "INSERT INTO t VALUES (1)");
    let pipe = pair.root.path().join("report");
    let made = Command::new("mkfifo").arg(&pipe).status().expect("mkfifo");
    assert!(made.success());
    let mut reader = Command::new("cat")
        .arg(&pipe)
        .stdout(Stdio::piped())
        .spawn()
        .expect("cat");
    let mut sync = pair
        .sync(&["--force", "--output"])
        .arg(&pipe)
        .spawn()
        .expect("spawn");

    let deadline = Instant::now() + Duration::from_secs(30);
    let ended = loop {
        if sync.try_wait().expect("wait").is_some() {
            break true;
        }
        if Instant::now() > deadline {
            let _ = sync.kill();
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let done = sync.wait_with_output().expect("sync");
    // A command that failed before it opened the pipe leaves its reader waiting
    // for a writer for ever.
    if !done.status.success() {
        let _ = reader.kill();
    }
    let report = stdout(&reader.wait_with_output().expect("cat"));
    assert!(
        ended,
        "the sync waits for a reader that it has sent away: {}",
        stderr(&done)
    );
    assert_eq!(done.status.code(), Some(0), "{}", stderr(&done));
    assert!(report.contains("COMPLETED"), "{report:?}");
}

/// A database or a role can make every session read-only. Sync once asked for a
/// transaction that writes, and got it. The refusal says why, and a dry run or a
/// session that may write goes on as before.
#[test]
fn a_destination_that_opens_read_only_is_not_written_to() {
    let Some(pair) = Pair::new("ro") else { return };
    let table = "CREATE TABLE t (id int PRIMARY KEY)";
    pair.sql(&pair.source, &format!("{table}; INSERT INTO t VALUES (1)"));
    pair.sql(
        &pair.destination,
        &format!("{table}; INSERT INTO t VALUES (7)"),
    );
    let name = &pair.names[1];
    let read_only = "SET default_transaction_read_only = on";
    let held = || pair.rows(&pair.destination, "SELECT string_agg(id::text, ' ') FROM t");
    for (on, off) in [
        (
            format!("ALTER DATABASE {name} {read_only}"),
            format!("ALTER DATABASE {name} RESET ALL"),
        ),
        (
            format!("ALTER ROLE CURRENT_USER IN DATABASE {name} {read_only}"),
            format!("ALTER ROLE CURRENT_USER IN DATABASE {name} RESET ALL"),
        ),
    ] {
        pair.sql(&pair.admin, &on);
        for truncate in [&["--table", "t"][..], &["--table", "t", "--truncate"][..]] {
            let refused = pair.sync(truncate).output().expect("run sync");
            let message = stderr(&refused);
            assert_eq!(code(&refused), 2, "{message}");
            assert!(message.contains("read-only destination"), "{message}");
            assert!(message.contains("--dry-run"), "{message}");
            assert!(refused.stdout.is_empty(), "{}", stdout(&refused));
            assert_eq!(held(), "7", "nothing is written: {on}");
        }
        let dry = pair
            .sync(&["--table", "t", "--dry-run"])
            .output()
            .expect("run a dry run");
        assert_eq!(code(&dry), 0, "{}", stderr(&dry));
        assert_eq!(held(), "7", "a dry run writes nothing");
        pair.sql(&pair.admin, &off);
    }
    let written = pair.sync(&["--table", "t"]).output().expect("run sync");
    assert_eq!(code(&written), 0, "{}", stderr(&written));
    assert_eq!(held(), "7 1");
}
