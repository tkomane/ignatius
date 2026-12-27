//! Drive a live compact workbench through a verified backend loss.
#![allow(clippy::print_stderr)]

use super::Workbench;
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, Host, resolve};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId, ResultSet};
use secrecy::ExposeSecret;
use std::fs;
use std::time::Duration;
use tempfile::TempDir;

const LIMIT: Duration = Duration::from_secs(60);
const COMPACT: (usize, usize) = (40, 8);
const WIDE: (usize, usize) = (120, 56);

// A failed screen can contain fixture identity. Report only the missing view.
fn expect_view(
    terminal: &mut Workbench,
    size: (usize, usize),
    step: &str,
    matches: impl Fn(&str) -> bool,
) {
    assert!(
        terminal.wait_for_screen_at(size, matches).is_ok(),
        "compact connection-loss PTY did not reach {step}"
    );
}

async fn query(observer: &Session, sql: &str) -> ResultSet {
    let mut result = tokio::time::timeout(LIMIT, observer.execute(sql, 2, JobId(34)))
        .await
        .expect("observer query timed out");
    assert_eq!(
        result.status,
        ExecutionStatus::Succeeded,
        "observer query failed"
    );
    result
        .statements
        .pop()
        .and_then(|s| s.result_set)
        .expect("observer returned a result set")
}

async fn wait_for_one(observer: &Session, sql: &str, step: &str) -> ResultSet {
    tokio::time::timeout(LIMIT, async {
        loop {
            let result = query(observer, sql).await;
            assert!(
                result.rows.len() < 2,
                "ambiguous fixture backend during {step}"
            );
            if result.rows.len() == 1 {
                return result;
            }
            tokio::time::sleep(Duration::from_millis(35)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("observer did not reach {step}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_workbench_preserves_prefix_and_reports_a_verified_backend_loss() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_SOCKET_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!(
            "skipping compact connection-loss PTY: set IGNATIUS_TEST_PG_SOCKET_URI to a disposable Unix socket fixture"
        );
        return;
    };
    let target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .unwrap_or_else(|_| panic!("disposable socket fixture did not resolve"));
    assert!(
        matches!(&target.host, Host::Socket(path) if path.is_absolute())
            && target.endpoints.len() == 1,
        "fixture must name exactly one absolute Unix socket"
    );
    let observer = tokio::time::timeout(LIMIT, session::connect(&target, Duration::ZERO))
        .await
        .expect("observer connection timed out")
        .unwrap_or_else(|_| panic!("observer could not connect to disposable socket"));
    let fixture = query(
        &observer,
        "SELECT replace(pg_catalog.gen_random_uuid()::text, '-', ''), \
         current_setting('server_version_num') WHERE pg_catalog.inet_client_addr() IS NULL",
    )
    .await;
    let marker = fixture
        .rows
        .first()
        .expect("observer is on the Unix socket");
    let nonce = marker[0].display();
    let server_version: u32 = marker[1].display().parse().expect("server version number");
    assert!(nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit()));
    let name = format!("ignatius_034_{nonce}");
    let sleep = format!("SELECT pg_catalog.pg_sleep(120) /* {name} */");
    let sql = format!("SELECT 270000 + 1828 AS batch_prefix;\n{sleep};\nSELECT 3;");
    let root = TempDir::new().unwrap();
    let draft = root.path().join("draft.sql");
    fs::write(&draft, &sql).unwrap();
    let Host::Socket(socket) = &target.host else {
        unreachable!()
    };
    let mut terminal = Workbench::start_with_environment(
        root.path(),
        Some(&draft),
        "[ui]\ncompletion = false\nreduced-motion = true\nmouse = true\n",
        |command| {
            // Only a generated application name enters argv; the fixture URI never does.
            command
                .current_dir(root.path())
                .env("CONNECTION_TARGET", format!("application_name={name}"))
                .env("PGHOST", socket)
                .env("PGPORT", target.port.to_string())
                .env("PGDATABASE", &target.database)
                .env("PGUSER", &target.user)
                .env("PGSSLMODE", target.sslmode.as_str());
            if let Some(password) = &target.password {
                command.env("PGPASSWORD", password.expose_secret());
            }
        },
    );
    expect_view(&mut terminal, (120, 32), "full editor", |screen| {
        screen.contains("SELECT 270000") && screen.contains("Results")
    });
    terminal.resize("40", "8");
    // The connected header starts with the database after the environment badge.
    // Its longer target is truncated at this width. Ready alone also appears
    // before the connection has finished, so it cannot gate the Run key.
    let database_prefix: String = target.database.chars().take(4).collect();
    expect_view(&mut terminal, COMPACT, "connected 40x8 editor", |frame| {
        frame
            .lines()
            .next()
            .unwrap()
            .contains(&format!("] {database_prefix}"))
            && frame.contains("| 1 |SELECT 270000")
            && frame.lines().last().unwrap().contains("Ready")
    });

    // Capture the primary backend before Run. Object catalogue connections have
    // a separate application name, even though they share the database and role.
    let owner = format!(
        "datname = current_database() AND usename = current_user AND client_addr IS NULL \
        AND backend_type = 'client backend' AND pid <> pg_catalog.pg_backend_pid() AND application_name = '{name}'"
    );
    let start = "(extract(epoch FROM backend_start) * 1000000)::bigint";
    let identity = wait_for_one(
        &observer,
        &format!("SELECT pid, {start} FROM pg_catalog.pg_stat_activity WHERE {owner}"),
        "unique primary backend before Run",
    )
    .await;
    let pid: i32 = identity.rows[0][0]
        .display()
        .parse()
        .expect("numeric backend PID");
    let since: i64 = identity.rows[0][1]
        .display()
        .parse()
        .expect("numeric backend start");
    assert!(pid > 0 && since > 0);
    terminal.send(b"\x12"); // Ctrl+R, Run the entire buffer exactly once.
    let owned_sleep = format!(
        "{owner} AND pid = {pid} AND {start} = {since} AND state = 'active' \
        AND wait_event_type = 'Timeout' AND wait_event = 'PgSleep' AND query = '{sleep}'"
    );
    // Observation and termination are separate commands. Recheck the full proof
    // at termination time in case the statement finishes or the session changes.
    wait_for_one(
        &observer,
        &format!("SELECT 1 FROM pg_catalog.pg_stat_activity WHERE {owned_sleep}"),
        "exact tagged statement in PgSleep",
    )
    .await;
    let ended = query(&observer, &format!(
        "SELECT pg_catalog.pg_terminate_backend(pid) FROM pg_catalog.pg_stat_activity WHERE {owned_sleep}"
    )).await;
    assert_eq!(ended.rows.len(), 1, "owned sleeping backend still present");
    assert_eq!(ended.rows[0][0].display(), "t", "owned backend terminated");

    expect_view(&mut terminal, COMPACT, "compact loss diagnostic", |frame| {
        [
            "Connection lost",
            "Statement outcome unknown",
            "Transaction state unknown",
        ]
        .iter()
        .all(|expected| frame.contains(expected))
    });
    terminal.resize("120", "56");
    expect_view(&mut terminal, WIDE, "collapsed technical fields", |frame| {
        frame.contains("technical field(s) hidden")
    });
    terminal.send(b"\x04"); // Ctrl+D, expand the delivered server diagnostic.
    expect_view(&mut terminal, WIDE, "expanded server SQLSTATE", |frame| {
        frame
            .lines()
            .any(|l| l.contains("SQLSTATE") && l.contains("57P01"))
    });
    terminal.send(b"\x1b"); // Dismiss the error to read the completed prefix.
    expect_view(&mut terminal, WIDE, "retained result grid", |frame| {
        frame.contains("batch_prefix") && frame.contains("271828")
    });
    terminal.resize("40", "8");
    expect_view(
        &mut terminal,
        COMPACT,
        "compact editor after dismissal",
        |frame| frame.contains("| 1 |SELECT 270000"),
    );
    terminal.send(b"\t"); // Editor -> Results
    expect_view(
        &mut terminal,
        COMPACT,
        "compact results and three distinct safety messages",
        |frame| {
            [
                "Connection lost",
                "Query outcome unknown",
                "Transaction state unknown",
                "batch_prefix",
                "271828",
            ]
            .iter()
            .all(|expected| frame.contains(expected))
        },
    );
    terminal.resize("120", "32");
    expect_view(
        &mut terminal,
        (120, 32),
        "wide retained result before Quit",
        |frame| {
            frame.contains("batch_prefix")
                && frame.contains("271828")
                && frame.contains("types: available")
        },
    );
    terminal.quit();
    assert!(fs::read(&draft).unwrap() == sql.as_bytes(), "draft changed");
    let alive = query(&observer, "SELECT 1").await;
    assert_eq!(
        alive.rows[0][0].display(),
        "1",
        "fixture observer is still usable"
    );
    eprintln!(
        "Verified 40x8 recovery, retained prefix, SQLSTATE 57P01 and terminal restoration on {} {} over a PostgreSQL Unix socket (server_version_num {server_version}).",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
}
