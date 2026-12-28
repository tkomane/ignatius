//! Live contract: how long the server may spend on one statement of a command,
//! and what Ctrl+C does to that statement.
//!
//! No test here waits for a limit. The limit is read from inside the statement
//! a command runs, or from what the command sends when it connects.

#![allow(clippy::print_stderr)]

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, PoisonError};

/// A connect timeout that no command may take for its statement limit.
const NOTHING_CONFIGURED: &str = "[connection]\nconnect-timeout-seconds = 7\n";
const ONE_MINUTE_FROM_QUERY: &str =
    "[query]\nstatement-timeout-ms = 60000\n[connection]\nconnect-timeout-seconds = 7\n";

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A database of its own, with files and settings for the commands under test.
struct Scratch {
    /// The shared fixture, from which the database is dropped.
    fixture: String,
    name: String,
    uri: String,
    root: tempfile::TempDir,
}

impl Scratch {
    /// `None`, with a message, when no server was given.
    fn new(label: &str) -> Option<Self> {
        let Some(fixture) = std::env::var("IGNATIUS_TEST_PG_URI")
            .ok()
            .filter(|uri| !uri.is_empty())
        else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        };
        let name = format!("limit_{label}_{}", std::process::id());
        let (server, _) = fixture
            .rsplit_once('/')
            .expect("fixture URI names a database");
        let scratch = Self {
            uri: format!("{server}/{name}"),
            name,
            root: tempfile::tempdir().expect("private files"),
            fixture,
        };
        scratch.configure(NOTHING_CONFIGURED);
        scratch.succeeds(&[
            "query",
            &scratch.fixture,
            "-c",
            &format!("CREATE DATABASE {}", scratch.name),
        ]);
        // A sequence keeps its value through a rollback, so a statement that a
        // command undoes can still say which limit it ran under. The label
        // IMMUTABLE makes a bare EXPLAIN evaluate the function too.
        scratch.query(
            "CREATE SEQUENCE public.seen MINVALUE -1 START -1;
CREATE FUNCTION public.note_limit() RETURNS int LANGUAGE plpgsql IMMUTABLE AS
$$ BEGIN PERFORM setval('public.seen', setting::bigint) FROM pg_settings
WHERE name = 'statement_timeout'; RETURN 1; END $$;
CREATE FUNCTION public.slow() RETURNS int LANGUAGE plpgsql AS
$$ BEGIN PERFORM pg_sleep(60); RETURN 1; END $$;
CREATE FUNCTION public.note_limit_row() RETURNS trigger LANGUAGE plpgsql AS
$$ BEGIN PERFORM public.note_limit(); RETURN NEW; END $$;
CREATE FUNCTION public.slow_row() RETURNS trigger LANGUAGE plpgsql AS
$$ BEGIN PERFORM public.slow(); RETURN NEW; END $$;
CREATE TABLE public.kept (id int PRIMARY KEY);
INSERT INTO public.kept VALUES (1);
CREATE TABLE public.noted (id int);
CREATE TRIGGER noted BEFORE INSERT ON public.noted
FOR EACH ROW EXECUTE FUNCTION public.note_limit_row();
CREATE TABLE public.slowed (id int);
CREATE TRIGGER slowed BEFORE INSERT ON public.slowed
FOR EACH ROW EXECUTE FUNCTION public.slow_row();
CREATE TABLE public.parts (at date NOT NULL) PARTITION BY RANGE (at);",
        );
        Some(scratch)
    }

    fn configure(&self, config: &str) {
        std::fs::write(self.root.path().join("config.toml"), config).expect("write configuration");
    }

    /// Writes one file for a command to read, and returns its path.
    fn file(&self, name: &str, contents: &str) -> String {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("create directory");
        std::fs::write(&path, contents).expect("write file");
        path.to_str().expect("UTF-8 path").to_owned()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
        command
            .env("IGNATIUS_CONFIG_DIR", self.root.path())
            .env("IGNATIUS_DATA_DIR", self.root.path().join("data"))
            .env_remove("IGNATIUS_LOG");
        for key in [
            "PGHOST",
            "PGPORT",
            "PGDATABASE",
            "PGUSER",
            "PGPASSWORD",
            "PGSERVICE",
            "PGSSLMODE",
            "PGPASSFILE",
        ] {
            command.env_remove(key);
        }
        command.args(args);
        command
    }

    fn succeeds(&self, args: &[&str]) -> Output {
        let output = self.command(args).output().expect("run");
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
        output
    }

    /// Runs SQL in the scratch database and returns the last line of its CSV.
    fn query(&self, sql: &str) -> String {
        let output = self.succeeds(&["query", &self.uri, "--format", "csv", "-c", sql]);
        stdout(&output)
            .lines()
            .last()
            .unwrap_or_default()
            .to_owned()
    }

    /// The scratch database through a relay, and what each connection sent.
    fn recorded(&self) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
        self.relayed("")
    }

    /// The same, but the relay closes the connection in place of passing on a
    /// request that holds `lost`, unless that is empty.
    fn relayed(&self, lost: &'static str) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
        let (user, server) = self.uri.split_once('@').expect("userinfo");
        let (server, name) = server.split_once('/').expect("a database");
        let (relay, sent) = recording_relay(server.to_owned(), lost);
        (format!("{user}@{relay}/{name}?sslmode=disable"), sent)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        let output = self
            .command(&["query", &self.fixture, "-c", &drop])
            .output();
        if !std::thread::panicking() {
            let output = output.expect("drop the scratch database");
            assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        }
    }
}

/// Relays connections to `server` and keeps every byte the client sends.
fn recording_relay(server: String, lost: &'static str) -> (SocketAddr, Arc<Mutex<Vec<Vec<u8>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the relay");
    let address = listener.local_addr().expect("relay address");
    let sent = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&sent);
    std::thread::spawn(move || {
        while let Ok((client, _)) = listener.accept() {
            let upstream = TcpStream::connect(&server).expect("reach the fixture");
            let connection = {
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                kept.push(Vec::new());
                kept.len() - 1
            };
            let (mut answers, mut to_client) = (
                upstream.try_clone().expect("relay socket"),
                client.try_clone().expect("relay socket"),
            );
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut answers, &mut to_client);
                let _ = to_client.shutdown(std::net::Shutdown::Both);
            });
            let kept = Arc::clone(&kept);
            let (mut client, mut upstream) = (client, upstream);
            std::thread::spawn(move || {
                let mut buffer = [0; 8192];
                while let Ok(read @ 1..) = client.read(&mut buffer) {
                    // Kept before it is passed on, so an answer the client has
                    // seen always belongs to something recorded here.
                    kept.lock().unwrap_or_else(PoisonError::into_inner)[connection]
                        .extend_from_slice(&buffer[..read]);
                    let losing = !lost.is_empty()
                        && buffer[..read]
                            .windows(lost.len())
                            .any(|part| part == lost.as_bytes());
                    if losing || upstream.write_all(&buffer[..read]).is_err() {
                        break;
                    }
                }
                let _ = upstream.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    (address, sent)
}

/// The statement limits each connection of Ignatius itself asked for.
fn limits_sent(sent: &Mutex<Vec<Vec<u8>>>) -> Vec<Vec<String>> {
    let sent = sent.lock().unwrap_or_else(PoisonError::into_inner);
    sent.iter()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        // A restore drill also starts pg_restore, which sets its own.
        .filter(|text| !text.contains("pg_restore"))
        .map(|text| {
            text.split("SET statement_timeout = ")
                .skip(1)
                .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect())
                .collect()
        })
        .collect()
}

#[test]
fn work_the_user_asked_for_has_no_limit_unless_one_is_configured() {
    let Some(scratch) = Scratch::new("work") else {
        return;
    };
    let uri = scratch.uri.as_str();
    let sql = "SELECT public.note_limit()";
    let rows = scratch.file("rows.csv", "id\n1\n");
    let runbook = scratch.file("book.md", &format!("# Limit\n\n```sql\n{sql};\n```\n"));
    scratch.file("migrations/1_limit.sql", &format!("{sql};"));
    let migrations = scratch.path("migrations");
    let migrations = migrations.to_str().expect("UTF-8 path");
    let exported = scratch.path("out.csv");
    let exported = exported.to_str().expect("UTF-8 path");

    let commands = [
        vec!["import", uri, "--table", "noted", "--file", &rows],
        vec!["export", uri, sql],
        vec!["export", uri, sql, "--output", exported, "--force"],
        vec!["migrate", "apply", uri, "--dir", migrations],
        vec!["bench", uri, "-c", sql, "--warmup", "0", "--runs", "1"],
        vec!["analytics", uri, "-c", sql],
        vec!["runbook", uri, "--file", &runbook],
        vec![
            "browse",
            uri,
            "--table",
            "kept",
            "--filter",
            "public.note_limit() = 1",
        ],
        vec!["plan-diff", uri, "--baseline", sql],
        vec!["plan-diff", uri, "--baseline", sql, "--analyze"],
    ];
    let mut wrong = Vec::new();
    for (config, expected) in [(NOTHING_CONFIGURED, "0"), (ONE_MINUTE_FROM_QUERY, "60000")] {
        scratch.configure(config);
        for args in &commands {
            scratch.query(
                "SELECT setval('public.seen', -1); DROP TABLE IF EXISTS ignatius_schema_migrations",
            );
            scratch.succeeds(args);
            let seen = scratch.query("SELECT last_value FROM public.seen");
            if seen != expected {
                wrong.push(format!("{args:?} ran under {seen} ms, not {expected}"));
            }
        }
    }
    // Read-only refuses the sequence, so there the statement says it itself.
    let limit = "SELECT current_setting('statement_timeout')";
    for (config, expected) in [(NOTHING_CONFIGURED, "0"), (ONE_MINUTE_FROM_QUERY, "1min")] {
        scratch.configure(config);
        let output = scratch.succeeds(&["export", uri, limit, "--no-header", "--read-only"]);
        assert_eq!(stdout(&output).trim_end(), expected);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `--read-only` puts the export in a transaction of its own. When its end is
/// not confirmed, neither is the export, whether it is printed or written.
#[test]
fn a_read_only_export_whose_commit_is_lost_is_not_reported_as_finished() {
    let Some(scratch) = Scratch::new("commit") else {
        return;
    };
    let file = scratch.path("out.csv");
    let file = file.to_str().expect("UTF-8 path");
    let sql = "SELECT id FROM public.kept";
    for lost in ["BEGIN READ ONLY", "COMMIT"] {
        for output in [&[][..], &["--output", file]] {
            let (relayed, sent) = scratch.relayed(lost);
            let args = [&["export", &relayed, sql, "--read-only"][..], output].concat();
            let ended = scratch.command(&args).output().expect("run");
            let said = stderr(&ended);
            assert_eq!(ended.status.code(), Some(4), "{lost} {output:?}: {said}");
            assert!(!said.contains("Exported"), "{lost}: {said}");
            assert!(stdout(&ended).is_empty(), "{lost} {output:?} printed rows");
            assert!(!scratch.path("out.csv").exists(), "{lost} published a file");

            let sent = sent.lock().unwrap_or_else(PoisonError::into_inner);
            let sent = String::from_utf8_lossy(&sent[0]).into_owned();
            assert_eq!(
                sent.contains("COPY ("),
                lost == "COMMIT",
                "nothing is sent before the transaction is open, {lost}"
            );
        }
    }
    // What had arrived is kept beside it, as after any export that broke off.
    let partial = std::fs::read_to_string(scratch.path("out.csv.partial")).expect("partial file");
    assert_eq!(partial, "id\n1\n");
}

#[test]
fn a_restore_drill_has_no_limit_unless_one_is_configured() {
    let Some(scratch) = Scratch::new("drill") else {
        return;
    };
    let archive = scratch.path("source.dump");
    let archive = archive.to_str().expect("UTF-8 path");
    scratch.succeeds(&["backup", &scratch.uri, "--output", archive]);
    for (config, expected) in [
        (NOTHING_CONFIGURED, None),
        (ONE_MINUTE_FROM_QUERY, Some("60000")),
    ] {
        scratch.configure(config);
        let (relayed, sent) = scratch.recorded();
        scratch.succeeds(&["restore-drill", &relayed, "--backup", archive]);
        // It creates the database, checks what was restored, and drops it.
        let limits = limits_sent(&sent);
        assert_eq!(limits.len(), 3, "{limits:?}");
        for limit in limits {
            assert_eq!(limit, Vec::from_iter(expected.map(str::to_owned)));
        }
    }
}

#[test]
fn a_command_that_reads_the_catalogue_has_a_fixed_limit() {
    let Some(scratch) = Scratch::new("catalogue") else {
        return;
    };
    let snapshot = scratch.path("snapshot.json");
    let snapshot = snapshot.to_str().expect("UTF-8 path");
    scratch.succeeds(&["snapshot", "capture", &scratch.uri, "--output", snapshot]);
    scratch.file("migrations/1_never_applied.sql", "SELECT 1;");
    let migrations = scratch.path("migrations");
    let migrations = migrations.to_str().expect("UTF-8 path");
    // The same command with `[query]` set: that one is for the user's own SQL.
    scratch.configure(ONE_MINUTE_FROM_QUERY);

    let (relayed, sent) = scratch.recorded();
    let uri = relayed.as_str();
    let mut wrong = Vec::new();
    for args in [
        vec!["activity", uri],
        vec!["audit", uri],
        vec!["cluster", uri],
        vec!["ddl", uri, "--object", "public.kept"],
        vec!["diagram", uri],
        vec![
            "diff",
            uri,
            "--source-schema",
            "public",
            "--target-schema",
            "public",
        ],
        vec!["diff", uri, "--source-schema", "public", "--target2", uri],
        vec!["docs", uri],
        // Without a schema it fails on a table that has no TOAST relation.
        vec!["growth", uri, "--schema", "none"],
        vec!["migrate", "status", uri, "--dir", migrations],
        vec!["migrate", "plan", uri, "--dir", migrations],
        vec!["migrate", "verify", uri, "--dir", migrations],
        vec!["migrate", "apply", uri, "--dir", migrations, "--dry-run"],
        vec!["partition", "status", uri],
        vec![
            "partition",
            "plan",
            uri,
            "--table",
            "public.parts",
            "--period",
            "monthly",
            "--start",
            "2026-01-01",
        ],
        vec![
            "plan-history",
            "capture",
            uri,
            "--series",
            "limit",
            "--schema",
            "public",
            "-c",
            "SELECT 1",
        ],
        vec!["replication", uri],
        vec!["snapshot", "capture", uri],
        vec!["snapshot", "check", uri, "--against", snapshot],
    ] {
        sent.lock().unwrap_or_else(PoisonError::into_inner).clear();
        scratch.succeeds(&args);
        let limits = limits_sent(&sent);
        assert!(!limits.is_empty(), "{args:?} connected through the relay");
        if limits.iter().any(|limit| limit != &["30000"]) {
            wrong.push(format!("{args:?} asked for {limits:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // One of them can show the limit the server holds it to, and a flag wins.
    for (options, expected) in [
        (&[][..], "30000"),
        (&["--statement-timeout", "4m"], "240000"),
        (&["--statement-timeout", "0"], "0"),
    ] {
        let mut args = vec!["cluster", &scratch.uri, "--section", "settings"];
        args.extend(["--filter", "statement_timeout", "--format", "json"]);
        args.extend(options);
        let report: serde_json::Value =
            serde_json::from_slice(&scratch.succeeds(&args).stdout).expect("json");
        let held = report["settings"]
            .as_array()
            .expect("settings")
            .iter()
            .find(|setting| setting["name"] == "statement_timeout")
            .expect("the setting is listed");
        assert_eq!(held["setting"], expected, "{options:?}: {held}");
    }
}

#[test]
fn a_migration_run_cancelled_between_two_statements_starts_no_migration() {
    use ignatius::config::Config;
    use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
    use ignatius::diagnostics::DiagnosticKind;
    use ignatius::postgres::session::{StatementCancellation, connect};

    let Some(scratch) = Scratch::new("between") else {
        return;
    };
    scratch.file("migrations/1_limit.sql", "SELECT public.note_limit();");
    let files = ignatius::migrate::discover(&scratch.path("migrations")).expect("migrations");
    let target = resolve(
        Some(scratch.uri.as_str()),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("a target");
    let refused = tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(async {
            let session = connect(&target, std::time::Duration::ZERO)
                .await
                .expect("connect");
            // PostgreSQL ignores a request that finds no statement running.
            let cancellation = StatementCancellation::new();
            cancellation.request_cancel().await.expect("recorded");
            session
                .apply_migrations(files, None, false, &cancellation)
                .await
        })
        .expect_err("the run was cancelled");
    assert_eq!(refused.kind, DiagnosticKind::Cancelled);
    assert!(
        refused.headline.contains("before migration 1 was sent"),
        "{}",
        refused.headline
    );
    assert_eq!(scratch.query("SELECT last_value FROM public.seen"), "-1");
}

#[cfg(unix)]
mod ctrl_c {
    use std::process::{Child, Stdio};
    use std::time::{Duration, Instant};

    use super::{Scratch, stderr, stdout};

    impl Scratch {
        /// Waits until `sql` returns `expected`, while `child` keeps running.
        fn wait_until(&self, child: &mut Child, sql: &str, expected: &str) {
            let deadline = Instant::now() + Duration::from_secs(40);
            while self.query(sql) != expected {
                let ended = child.try_wait().expect("poll the command").is_some();
                if ended || Instant::now() > deadline {
                    let _ = child.kill();
                    panic!("the command did not reach {expected} for {sql}; ended: {ended}");
                }
            }
        }

        fn start(&self, args: &[&str]) -> Child {
            self.command(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn")
        }
    }

    const ASLEEP: &str = "SELECT count(*) FROM pg_stat_activity \
        WHERE datname = current_database() AND state = 'active' AND wait_event = 'PgSleep'";

    /// The crate denies `unsafe`, so the system's `kill` sends the signal.
    fn interrupt(child: &Child) {
        let status = std::process::Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .status()
            .expect("send SIGINT");
        assert!(status.success(), "could not interrupt the command");
    }

    #[test]
    fn it_stops_the_statement_on_the_server_and_nothing_after_it_runs() {
        let Some(scratch) = Scratch::new("cancel") else {
            return;
        };
        let uri = scratch.uri.as_str();
        let slow = "SELECT public.slow()";
        let rows = scratch.file("rows.csv", "id\n1\n");
        let runbook = scratch.file(
            "book.md",
            &format!(
                "# Slow\n\n```sql\n{slow};\n```\n\n```sql\nSELECT public.note_limit();\n```\n"
            ),
        );
        scratch.file(
            "migrations/1_first.sql",
            "CREATE TABLE public.first (id int);",
        );
        scratch.file(
            "migrations/2_slow.sql",
            "LOCK TABLE public.kept; SELECT public.slow();",
        );
        scratch.file("migrations/3_last.sql", "SELECT public.note_limit();");
        let migrations = scratch.path("migrations");
        let migrations = migrations.to_str().expect("UTF-8 path");
        let exported = scratch.path("out.csv");
        let exported = exported.to_str().expect("UTF-8 path");
        let read_only = scratch.path("read-only.csv");
        let read_only = read_only.to_str().expect("UTF-8 path");
        // Enough rows for the server to send some before it reaches the sleep.
        let late = "SELECT g, CASE WHEN g = 50000 THEN public.slow() END \
                    FROM generate_series(1, 50000) AS g";

        let next = "SELECT public.note_limit()";
        for args in [
            vec!["import", uri, "--table", "slowed", "--file", &rows],
            vec!["export", uri, slow],
            vec!["export", uri, late, "--output", exported],
            vec!["export", uri, slow, "--read-only"],
            vec!["export", uri, late, "--read-only", "--output", read_only],
            vec!["migrate", "apply", uri, "--dir", migrations],
            vec!["bench", uri, "-c", slow, "--candidate", next],
            vec!["analytics", uri, "-c", slow],
            vec!["runbook", uri, "--file", &runbook],
            vec![
                "browse",
                uri,
                "--table",
                "kept",
                "--filter",
                "public.slow() = 1",
            ],
            vec!["plan-diff", uri, "--analyze", "-a", slow, "-b", next],
        ] {
            let mut child = scratch.start(&args);
            scratch.wait_until(&mut child, ASLEEP, "1");
            interrupt(&child);
            let output = child.wait_with_output().expect("wait");
            let said = stderr(&output);
            assert_eq!(output.status.code(), Some(8), "{args:?}: {said}");
            assert!(said.contains("Cancellation requested"), "{args:?}: {said}");
            // A minute of sleep was left, so only the cancellation explains this.
            let deadline = Instant::now() + Duration::from_secs(30);
            while scratch.query(ASLEEP) != "0" {
                assert!(Instant::now() < deadline, "{args:?} is still running");
            }
            assert_eq!(
                scratch.query("SELECT last_value FROM public.seen"),
                "-1",
                "{args:?} went on to its next statement"
            );
            match args[0] {
                "runbook" => {
                    let report = stdout(&output);
                    assert!(report.contains("skipped (cancelled)"), "{report}");
                }
                "export" if args.contains(&"--output") => {
                    assert!(said.contains(".partial"), "{said}");
                    let file = std::path::Path::new(args.last().expect("a path"));
                    assert!(!file.exists(), "{args:?} published a file");
                }
                _ => {}
            }
        }

        // The migration before the slow one stays, as it does when one fails.
        assert_eq!(
            scratch.query("SELECT string_agg(version, ',') FROM ignatius_schema_migrations"),
            "1"
        );
        assert_eq!(scratch.query("SELECT count(*) FROM public.slowed"), "0");
    }

    #[test]
    fn it_ends_the_printing_of_an_export_that_the_server_has_finished() {
        use std::io::Read as _;

        let Some(scratch) = Scratch::new("print") else {
            return;
        };
        let sql = "SELECT repeat('x', 1000) FROM generate_series(1, 30000)";
        let mut child = scratch.start(&["export", &scratch.uri, sql, "--no-header"]);
        let mut printed = child.stdout.take().expect("stdout");
        // The first byte is printed once the server is done, and the pipe then
        // holds the command back until the rest is read.
        printed.read_exact(&mut [0]).expect("the first byte");
        interrupt(&child);
        let mut rest = Vec::new();
        printed.read_to_end(&mut rest).expect("the rest");
        let output = child.wait_with_output().expect("wait");
        let said = stderr(&output);
        assert_eq!(output.status.code(), Some(8), "{said}");
        assert!(said.contains("only part of the result"), "{said}");
        assert!(rest.len() < 30_000 * 1001 - 1, "all of it was printed");
    }

    #[test]
    fn a_second_migration_run_waits_for_the_first_and_can_be_stopped() {
        let Some(scratch) = Scratch::new("queue") else {
            return;
        };
        scratch.file("migrations/1_slow.sql", "SELECT public.slow();");
        let migrations = scratch.path("migrations");
        let migrations = migrations.to_str().expect("UTF-8 path");
        let args = ["migrate", "apply", &scratch.uri, "--dir", migrations];
        let waiting = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' \
                       AND NOT granted AND database = \
                       (SELECT oid FROM pg_database WHERE datname = current_database())";

        let mut first = scratch.start(&args);
        scratch.wait_until(&mut first, ASLEEP, "1");

        // The one limit on that wait is a lock timeout, when one is given.
        let bounded = [&args[..], &["--lock-timeout", "200ms"]].concat();
        let output = scratch.command(&bounded).output().expect("run");
        assert_eq!(output.status.code(), Some(7), "{}", stderr(&output));
        assert!(
            stderr(&output).contains("lock timeout"),
            "{}",
            stderr(&output)
        );

        let mut second = scratch.start(&args);
        scratch.wait_until(&mut second, waiting, "1");
        interrupt(&second);
        let output = second.wait_with_output().expect("wait");
        assert_eq!(output.status.code(), Some(8), "{}", stderr(&output));
        assert_eq!(scratch.query(ASLEEP), "1", "the first run goes on");

        interrupt(&first);
        let output = first.wait_with_output().expect("wait");
        assert_eq!(output.status.code(), Some(8), "{}", stderr(&output));
    }
}
