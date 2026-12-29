//! QA contract: what a person with an ordinary role sees in the reports.
//!
//! These run the command as a user does and compare what it prints with what the
//! server says to a superuser. Set `IGNATIUS_TEST_PG_URI` to run them. Without it
//! they skip.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::value::Cell;
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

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
        "qa_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

struct Client {
    runtime: tokio::runtime::Runtime,
    session: Session,
}

impl Client {
    fn connect(uri: &str) -> Self {
        let target = resolve(
            Some(uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::from_process(),
            &Config::default().connection,
        )
        .expect("target resolves");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(30)))
            .expect("connect");
        Self { runtime, session }
    }

    fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        let mut execution = self
            .runtime
            .block_on(self.session.execute(sql, 10_000, JobId(1)));
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
        execution
            .statements
            .pop()
            .and_then(|statement| statement.result_set)
            .map(|set| set.rows.to_vec())
            .unwrap_or_default()
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|cell| match cell {
                        Cell::Text(text) => text.to_string(),
                        other => panic!("cast the column to text: {other:?}"),
                    })
                    .collect()
            })
            .collect()
    }

    fn text(&self, sql: &str) -> String {
        self.rows(sql)[0][0].clone()
    }
}

/// A login role with no privilege beyond those of PUBLIC, dropped at the end.
struct Role<'a> {
    admin: &'a Client,
    name: String,
    uri: String,
}

impl<'a> Role<'a> {
    fn create(admin: &'a Client, uri: &str) -> Self {
        let name = unique("role");
        admin.rows(&format!("CREATE ROLE {name} LOGIN PASSWORD '{name}'"));
        let (scheme, rest) = uri.split_once("://").expect("a URI");
        let (_, address) = rest.rsplit_once('@').expect("a login in the URI");
        Self {
            admin,
            uri: format!("{scheme}://{name}:{name}@{address}"),
            name,
        }
    }

    fn drop_role(self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.admin.text(&format!(
            "SELECT count(*)::text FROM pg_stat_activity WHERE usename = '{}'",
            self.name
        )) != "0"
        {
            assert!(Instant::now() < deadline, "sessions of the role stay open");
            std::thread::sleep(Duration::from_millis(20));
        }
        self.admin.rows(&format!("DROP ROLE {}", self.name));
    }
}

/// Runs one report and expects success with nothing on standard error.
fn report(arguments: &[&str]) -> String {
    let root: PathBuf = std::env::temp_dir().join(unique("reports"));
    std::fs::create_dir_all(&root).expect("create the configuration directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", &root)
        .env("IGNATIUS_DATA_DIR", root.join("data"))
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
    let output = command.args(arguments).output().expect("run ignatius");
    let _ = std::fs::remove_dir_all(&root);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{arguments:?}: {stderr}");
    assert_eq!(stderr, "", "{arguments:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn json(arguments: &[&str]) -> Value {
    serde_json::from_str(&report(arguments)).expect("valid JSON")
}

/// Every kind of table that has no TOAST table, with names that need quotes, read by
/// a role that may not even use the schema.
#[test]
fn growth_reports_every_kind_of_table_without_a_toast_table_to_an_ordinary_role() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let role = Role::create(&admin, &uri);
    let schema = unique("Grow Th");
    admin.rows(&format!(
        "CREATE SCHEMA \"{schema}\"; \
         CREATE TABLE \"{schema}\".\"No Toast\" (a int, b bigint); \
         INSERT INTO \"{schema}\".\"No Toast\" SELECT g, g FROM generate_series(1, 500) g; \
         CREATE TABLE \"{schema}\".\"nothing\" (); \
         CREATE UNLOGGED TABLE \"{schema}\".\"Unlogged\" (d date); \
         CREATE TABLE \"{schema}\".\"Parent\" (d int, note text) PARTITION BY RANGE (d); \
         CREATE TABLE \"{schema}\".\"Has \"\"Toast\"\"\" (t text); \
         INSERT INTO \"{schema}\".\"Has \"\"Toast\"\"\" VALUES ('x');"
    ));

    let document = json(&["growth", &role.uri, "--schema", &schema, "--format", "json"]);
    let mut toast: Vec<(&str, Option<bool>)> = document["relations"]
        .as_array()
        .expect("relations")
        .iter()
        .map(|relation| {
            (
                relation["table"].as_str().expect("a name"),
                relation["toast_bytes"].as_u64().map(|bytes| bytes > 0),
            )
        })
        .collect();
    toast.sort_unstable();
    assert_eq!(
        toast,
        [
            ("Has \"Toast\"", Some(true)),
            ("No Toast", Some(false)),
            ("Parent", Some(false)),
            ("Unlogged", Some(false)),
            ("nothing", Some(false)),
        ],
        "zero is known here, so it is not null"
    );
    let text = report(&["growth", &role.uri, "--schema", &schema]);
    let line = text
        .lines()
        .find(|line| line.contains("No Toast"))
        .expect("the table's line");
    // TOTAL, HEAP, INDEX and TOAST are a number and a unit each.
    let sizes: Vec<&str> = line
        .split("No Toast")
        .nth(1)
        .expect("the sizes")
        .split_whitespace()
        .collect();
    assert_eq!(sizes[6..8], ["0", "B"], "{line}");

    admin.rows(&format!("DROP SCHEMA \"{schema}\" CASCADE"));
    role.drop_role();
}

/// An ordinary role must not be told that the server is emptier than it is, and the
/// server's own processes are not sessions of other roles.
#[test]
fn an_ordinary_role_sees_how_full_the_server_is() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let role = Role::create(&admin, &uri);
    let others: Vec<Client> = (0..4).map(|_| Client::connect(&uri)).collect();

    let pool = json(&["pool-stats", &role.uri, "--format", "json"]);
    let stats = &pool["server_stats"];
    let count = |key: &str| {
        stats[key]
            .as_u64()
            .unwrap_or_else(|| panic!("{key}: {stats}"))
    };
    // This session, the four others, and the one of the report.
    assert!(count("hidden") >= 5, "{stats}");
    assert!(count("total_connections") > count("hidden"), "{stats}");
    let activity = json(&["activity", &role.uri, "--format", "json"]);
    let backends = activity["backends"].as_array().expect("backends");
    let processes: Vec<i64> = admin
        .rows(
            "SELECT pid::text FROM pg_stat_activity WHERE backend_type IN \
             ('checkpointer', 'background writer', 'walwriter', 'autovacuum launcher', \
              'logical replication launcher', 'io worker')",
        )
        .iter()
        .map(|row| row[0].parse().expect("a PID"))
        .collect();
    assert!(!processes.is_empty());
    for backend in backends {
        let pid = backend["pid"].as_i64().expect("a PID");
        assert!(!processes.contains(&pid), "{backend}");
        assert_ne!(backend["username"], "system", "{backend}");
        // Hidden is all or nothing: no state means no age either.
        assert_eq!(
            backend["query_age_ms"].is_null(),
            backend["state"] == "unknown",
            "{backend}"
        );
    }
    for other in &others {
        let pid: i64 = other
            .text("SELECT pg_backend_pid()::text")
            .parse()
            .expect("a PID");
        assert!(
            backends.iter().any(|backend| backend["pid"] == pid),
            "{pid} is missing"
        );
    }

    drop(others);
    role.drop_role();
}

/// The line that says sessions are hidden must agree with the table under it.
#[test]
fn the_hidden_line_of_pool_stats_does_not_contradict_the_headroom() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let role = Role::create(&admin, &uri);
    let text = report(&["pool-stats", &role.uri]);
    let hidden = text
        .lines()
        .find(|line| line.starts_with("Hidden: "))
        .expect("the hidden line");
    assert!(hidden.contains("no state below counts them"), "{hidden}");
    assert!(hidden.contains("pg_read_all_stats"), "{hidden}");

    // Connections: 7/100 (7.0%) | Headroom: 90 | ...
    let number = |after: &str| -> u64 {
        let (_, rest) = text.split_once(after).expect(after);
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().expect(after)
    };
    let total = number("Connections: ");
    let headroom = number("Headroom: ");
    assert!(total > number("Hidden: "), "{text}");
    let reserved: u64 = admin
        .text("SELECT current_setting('superuser_reserved_connections')")
        .parse()
        .expect("a number");
    let maximum = number(&format!("Connections: {total}/"));
    assert_eq!(headroom, maximum - reserved - total, "{text}");
    role.drop_role();
}

/// Membership shows everything, and the hint is gone. That is what the hint promises.
#[test]
fn the_membership_the_reports_suggest_is_enough() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let role = Role::create(&admin, &uri);
    admin.rows(&format!("GRANT pg_read_all_stats TO {}", role.name));

    let pool = json(&["pool-stats", &role.uri, "--format", "json"]);
    assert_eq!(pool["server_stats"]["hidden"], 0, "{pool}");
    assert!(!report(&["pool-stats", &role.uri]).contains("Hidden: "));
    let activity = report(&["activity", &role.uri]);
    assert!(!activity.contains("pg_read_all_stats"), "{activity}");
    assert!(!activity.contains("<insufficient privilege>"), "{activity}");

    role.drop_role();
}

/// A lock chain names the session that blocks although its state is hidden.
#[test]
fn a_hidden_session_that_blocks_is_named_in_the_lock_chain() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let role = Role::create(&admin, &uri);
    let table = unique("Locked");
    admin.rows(&format!(
        "CREATE TABLE public.\"{table}\" (a int); GRANT SELECT ON public.\"{table}\" TO {}",
        role.name
    ));
    let blocker = admin.text("SELECT pg_backend_pid()::text");
    let waiter = Client::connect(&role.uri);
    let waiting = waiter.text("SELECT pg_backend_pid()::text");
    let watcher = Client::connect(&uri);

    admin.rows("BEGIN");
    admin.rows(&format!(
        "LOCK TABLE public.\"{table}\" IN ACCESS EXCLUSIVE MODE"
    ));
    let query = format!("SELECT a::text FROM public.\"{table}\"");
    let waiting_query = std::thread::spawn(move || {
        waiter.rows(&query);
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while watcher.text(&format!("SELECT pg_blocking_pids({waiting})::text")) == "{}" {
        assert!(Instant::now() < deadline, "the query never waited");
        std::thread::sleep(Duration::from_millis(20));
    }

    let document = json(&["activity", &role.uri, "--locks", "--format", "json"]);
    admin.rows("COMMIT");
    waiting_query.join().expect("the query ends");

    let blocker: i64 = blocker.parse().expect("a PID");
    let waiting: i64 = waiting.parse().expect("a PID");
    let chain = document["lock_blocker_tree"].as_array().expect("a chain");
    let root = chain
        .iter()
        .find(|node| node["pid"] == blocker)
        .expect("the blocker");
    assert_eq!(root["state"], "unknown", "{root}");
    assert!(
        root["blocking_pids"]
            .as_array()
            .expect("blocking_pids")
            .contains(&Value::from(waiting)),
        "{root}"
    );

    admin.rows(&format!("DROP TABLE public.\"{table}\""));
    role.drop_role();
}

/// With timing on, the times are numbers on every version, PostgreSQL 18 included,
/// which keeps them in another view.
#[test]
fn wal_times_are_numbers_when_the_server_measures_them() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let (timed, untimed) = (Role::create(&admin, &uri), Role::create(&admin, &uri));
    for (role, value) in [(&timed, "on"), (&untimed, "off")] {
        admin.rows(&format!(
            "ALTER ROLE {} SET track_wal_io_timing = {value}",
            role.name
        ));
    }
    let (measured, ignored) = (timed.uri.clone(), untimed.uri.clone());

    let on = json(&["wal-stats", &measured, "--format", "json"]);
    let off = json(&["wal-stats", &ignored, "--format", "json"]);
    for key in ["wal_write_time_ms", "wal_sync_time_ms"] {
        assert!(on["wal"][key].is_number(), "{key}: {}", on["wal"]);
        assert!(off["wal"][key].is_null(), "{key}: {}", off["wal"]);
    }
    // The text says the same as the JSON.
    let line = |uri: &str| {
        report(&["wal-stats", uri])
            .lines()
            .find(|line| line.starts_with("WAL Write/Sync:"))
            .expect("the line")
            .to_owned()
    };
    assert!(!line(&measured).contains("unknown"));
    assert!(line(&ignored).contains("unknown write / unknown sync"));
    timed.drop_role();
    untimed.drop_role();
}

/// The counters agree with the server, which rules out a plausible wrong column.
#[test]
fn wal_counters_match_the_server() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let read = || -> Vec<u64> {
        admin.rows(
            "SELECT wal_records::text, wal_fpi::text, wal_bytes::text, wal_buffers_full::text \
             FROM pg_stat_wal",
        )[0]
        .iter()
        .map(|value| value.parse().expect("a count"))
        .collect()
    };
    let before = read();
    let document = json(&["wal-stats", &uri, "--format", "json"]);
    let after = read();
    for (index, key) in ["wal_records", "wal_fpi", "wal_bytes", "wal_buffers_full"]
        .iter()
        .enumerate()
    {
        let shown = document["wal"][key].as_u64();
        let shown = shown.unwrap_or_else(|| panic!("{key}: {}", document["wal"]));
        assert!(
            (before[index]..=after[index]).contains(&shown),
            "{key}: {shown} is not between {} and {}",
            before[index],
            after[index]
        );
    }
}
