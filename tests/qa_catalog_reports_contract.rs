//! QA contract for the catalogue reports, from the user's side: a schema name is
//! exact, a report never passes off a part or nothing as the whole, and keys that
//! share a column are all there.
//!
//! Set `IGNATIUS_TEST_PG_URI` for the tests that ask a server. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::Model;
use ignatius::app::model::{ConnectionPoolState, WalObservabilityState};
use ignatius::cluster::MAX_FOREIGN_SERVERS;
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::pool::{
    ClientWaitMetric, MAX_POOL_ROWS, MAX_WAITING_CLIENTS, PgBouncerPool, PoolReport,
};
use ignatius::postgres::session::{self, Session};
use ignatius::query::completion::MAX_CATALOG_OBJECTS;
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::telemetry::{DatabaseXactStats, MAX_TELEMETRY_DATABASES, TelemetryReport};
use ignatius::ui::Keymap;
use ignatius::ui::layout::render_to_string;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const BIDI: char = '\u{202E}';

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

fn in_database(uri: &str, database: &str) -> String {
    let (server, rest) = uri.rsplit_once('/').expect("a database in the URI");
    let options = rest.find('?').map_or("", |at| &rest[at..]);
    format!("{server}/{database}{options}")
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

    fn run(&self, sql: &str) {
        let execution = self
            .runtime
            .block_on(self.session.execute(sql, 10, JobId(1)));
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
    }
}

/// Dropped with everything in it, also when a test fails.
struct Fixture {
    uri: String,
    drop: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let client = Client::connect(&self.uri);
        let _ = client
            .runtime
            .block_on(client.session.execute(&self.drop, 10, JobId(1)));
    }
}

fn ignatius(arguments: &[&str], typed: &str) -> (Option<i32>, String, String) {
    let root = tempfile::tempdir().expect("a folder");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", root.path())
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .env_remove("IGNATIUS_LOG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in ["PGHOST", "PGPORT", "PGDATABASE", "PGUSER", "PGPASSWORD"] {
        command.env_remove(key);
    }
    let mut child = command.args(arguments).spawn().expect("run ignatius");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(typed.as_bytes())
        .expect("type");
    let output = child.wait_with_output().expect("the end");
    (
        output.status.code(),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn report(arguments: &[&str]) -> String {
    let (code, stdout, stderr) = ignatius(arguments, "");
    assert_eq!(code, Some(0), "{arguments:?}: {stderr}");
    stdout
}

const BY_SCHEMA: [&[&str]; 4] = [
    &["partition", "status"],
    &["growth"],
    &["diagram"],
    &["audit"],
];

/// `Name` and `name` side by side: each report holds its own tables only. The name in
/// a third case is no schema, and no report may look like a clean bill for it.
#[test]
fn a_schema_name_is_exact_and_another_case_of_it_is_not_a_clean_report() {
    let Some(uri) = uri_or_skip() else { return };
    let lower = unique("case");
    let mixed = lower.replacen("qa_case", "Qa_Case", 1);
    let wrong = lower.to_uppercase();
    let client = Client::connect(&uri);
    let _fixture = Fixture {
        uri: uri.clone(),
        drop: format!(
            r#"DROP SCHEMA IF EXISTS "{lower}" CASCADE; DROP SCHEMA IF EXISTS "{mixed}" CASCADE"#
        ),
    };
    for (schema, table) in [(&lower, "in_lower"), (&mixed, "in_mixed")] {
        client.run(&format!(
            r#"CREATE SCHEMA "{schema}"; CREATE TABLE "{schema}".{table} (d date) PARTITION BY RANGE (d)"#
        ));
    }

    // The synthetic login of `docker/init`, which has no right to use these schemas.
    let reader = uri.split_once("://").and_then(|(scheme, rest)| {
        let (_, server) = rest.rsplit_once('@')?;
        Some(format!(
            "{scheme}://restricted_reader:not-a-real-password-restricted@{server}"
        ))
    });
    for command in BY_SCHEMA {
        let run = |uri: &str, schema: &str| {
            let arguments = [command, &[uri, "--schema", schema][..]].concat();
            ignatius(&arguments, "")
        };
        for (schema, own, other) in [
            (&lower, "in_lower", "in_mixed"),
            (&mixed, "in_mixed", "in_lower"),
        ] {
            let (code, text, stderr) = run(&uri, schema);
            assert_eq!(code, Some(0), "{command:?} {schema}: {stderr}");
            assert!(text.contains(own), "{command:?} {schema}: {text}");
            assert!(!text.contains(other), "{command:?} {schema}: {text}");
        }
        let (code, stdout, stderr) = run(&uri, &wrong);
        assert_eq!(code, Some(2), "{command:?} {wrong}: {stdout}{stderr}");
        assert_eq!(stdout, "", "{command:?} {wrong}");
        assert!(stderr.contains(&wrong), "{command:?}: {stderr}");
        // The catalogue names a schema to a role that may not use it. It exists.
        if let Some(reader) = &reader {
            let (code, text, stderr) = run(reader, &lower);
            assert_eq!(code, Some(0), "{command:?} as a reader: {stderr}");
            assert!(text.contains("in_lower"), "{command:?} as a reader: {text}");
        }
    }
}

/// Only a complete and valid unique index makes "at most one". Composite keys, a table
/// that refers to itself, and two keys on one column all stay.
#[test]
fn diagrams_and_docs_show_every_key_with_what_it_allows() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = unique("keys");
    let client = Client::connect(&uri);
    let _fixture = Fixture {
        uri: uri.clone(),
        drop: format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
    };
    client.run(&format!(
        r#"CREATE SCHEMA {schema}; SET search_path = {schema};
        CREATE TABLE parent (id int PRIMARY KEY, a int, b int, UNIQUE (a, b),
            up int CONSTRAINT k_self REFERENCES parent);
        CREATE TABLE "dot.ted" (id int PRIMARY KEY);
        CREATE TABLE child (a int, b int, part int CONSTRAINT k_partial REFERENCES parent,
            whole int CONSTRAINT k_whole REFERENCES parent,
            broken int CONSTRAINT k_broken REFERENCES parent,
            CONSTRAINT k_pair FOREIGN KEY (a, b) REFERENCES parent (a, b),
            CONSTRAINT k_second FOREIGN KEY (whole) REFERENCES "dot.ted");
        CREATE UNIQUE INDEX ON child (part) WHERE a > 0;
        CREATE UNIQUE INDEX ON child (whole);
        CREATE UNIQUE INDEX broken_index ON child (broken);
        UPDATE pg_catalog.pg_index SET indisvalid = false
            WHERE indexrelid = 'broken_index'::regclass;
        COMMENT ON COLUMN child.a IS 'left{BIDI}right';
        RESET search_path"#
    ));

    let diagram = report(&["diagram", &uri, "--schema", &schema, "--format", "mermaid"]);
    for (key, one_to_one) in [
        ("k_whole", true),
        ("k_second", true),
        ("k_partial", false),
        ("k_broken", false),
        ("k_pair", false),
        ("k_self", false),
    ] {
        let line = diagram
            .lines()
            .find(|line| line.ends_with(&format!("\"{key}\"")))
            .unwrap_or_else(|| panic!("{key} is missing: {diagram}"));
        assert_eq!(!line.contains("o{"), one_to_one, "{line}");
    }

    let docs = |format: &str| report(&["docs", &uri, "--schema", &schema, "--format", format]);
    let markdown = docs("markdown");
    assert!(
        markdown.contains(&format!(r#"{schema}."dot.ted".id, {schema}.parent.id"#)),
        "{markdown}"
    );
    assert!(markdown.contains("leftright"), "{markdown}");
    let mermaid = docs("mermaid");
    assert!(!markdown.contains(BIDI) && !mermaid.contains(BIDI));
    for target in ["dot.ted", "parent"] {
        assert!(
            mermaid.contains(&format!(r#""{schema}.{target}" : "whole.id""#)),
            "{mermaid}"
        );
    }
}

/// At the limit a list is whole and says nothing. With one more it says so, in the
/// report and in both clients.
#[test]
fn a_limit_is_named_from_the_first_thing_left_out() {
    let Some(uri) = uri_or_skip() else { return };
    let database = unique("full");
    let fixture = Fixture {
        uri: uri.clone(),
        drop: format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)"),
    };
    Client::connect(&fixture.uri).run(&format!("CREATE DATABASE {database} TEMPLATE template0"));
    let uri = in_database(&uri, &database);
    let client = Client::connect(&uri);
    let functions = |from: usize, to: usize| {
        client.run(&format!(
            "DO $$ BEGIN FOR i IN {from}..{to} LOOP EXECUTE format(\
             'CREATE FUNCTION f%s() RETURNS int LANGUAGE sql AS ''SELECT 1''', i); END LOOP; END $$"
        ));
    };
    client.run(&format!(
        "CREATE TABLE only_table (id int); CREATE FOREIGN DATA WRAPPER w; \
         DO $$ BEGIN FOR i IN 1..{MAX_FOREIGN_SERVERS} LOOP \
         EXECUTE format('CREATE SERVER s%s FOREIGN DATA WRAPPER w', i); END LOOP; END $$"
    ));
    functions(2, MAX_CATALOG_OBJECTS);

    let servers = || report(&["cluster", &uri, "--section", "fdw"]);
    let catalog = || {
        client
            .runtime
            .block_on(client.session.completion_catalog())
            .expect("the catalogue")
    };
    assert!(!servers().contains("truncated"));
    let whole = catalog();
    assert_eq!(whole.objects.len(), MAX_CATALOG_OBJECTS);
    assert!(!whole.truncated);
    const INCOMPLETE: &str = "The snapshot is incomplete";
    let plain = || {
        let typed = "SELECT * FROM only\n\\complete\n\\q\n";
        let (_, stdout, stderr) = ignatius(&["--plain", "connect", &uri], typed);
        stdout + &stderr
    };
    let said = plain();
    assert!(said.contains("one local schema snapshot"), "{said}");
    assert!(!said.contains(INCOMPLETE), "{said}");

    client.run("CREATE SERVER one_more FOREIGN DATA WRAPPER w");
    functions(MAX_CATALOG_OBJECTS + 1, MAX_CATALOG_OBJECTS + 1);
    assert!(servers().contains("truncated"));
    let cut = catalog();
    assert_eq!(cut.objects.len(), MAX_CATALOG_OBJECTS);
    assert!(cut.truncated);

    let said = plain();
    assert!(said.contains("only_table"), "{said}");
    assert!(said.contains(INCOMPLETE), "{said}");
}

/// The screens show the same cut lists as the commands, so they must look different
/// from whole ones.
#[test]
fn the_screens_say_that_a_list_was_cut() {
    let telemetry = |cut: bool| {
        let mut model = Model::default();
        model.wal_observability = Some(WalObservabilityState {
            report: Some(TelemetryReport {
                databases: vec![
                    DatabaseXactStats {
                        xact_commit: 20_000_000_000,
                        ..DatabaseXactStats::default()
                    };
                    MAX_TELEMETRY_DATABASES
                ],
                truncated_databases: cut,
                ..TelemetryReport::default()
            }),
            active_tab: 1,
            loading: false,
            ..WalObservabilityState::default()
        });
        model
    };
    let pools = |cut: bool| {
        let mut model = Model::default();
        model.connection_pool = Some(ConnectionPoolState {
            report: Some(PoolReport {
                pools: vec![PgBouncerPool::default(); MAX_POOL_ROWS],
                waiting_clients: vec![ClientWaitMetric::default(); MAX_WAITING_CLIENTS],
                truncated_pools: cut,
                truncated_waiting_clients: cut,
                ..PoolReport::default()
            }),
            loading: false,
            ..ConnectionPoolState::default()
        });
        model
    };
    for (width, height) in [(80, 24), (140, 40)] {
        let draw = |model: &Model| {
            render_to_string(model, &Keymap::new(), &model.presentation, width, height)
        };
        for (whole, cut, times) in [
            (telemetry(false), telemetry(true), 1),
            (pools(false), pools(true), 4),
        ] {
            let (whole, cut) = (draw(&whole), draw(&cut));
            assert!(!whole.contains("50+"), "{whole}");
            // The tab, and for pools and waiting clients the number above it as well.
            assert_eq!(cut.matches("50+").count(), times, "{cut}");
        }
        let telemetry = draw(&telemetry(true));
        assert!(telemetry.contains("1000000000000+"), "{telemetry}");
    }
}

/// A column that an index only includes is no key, and one of several columns that are
/// unique together can repeat. A foreign key that holds a unique column refers once.
#[test]
fn only_a_column_that_is_unique_by_itself_is_drawn_as_unique() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = unique("unique");
    let client = Client::connect(&uri);
    let _fixture = Fixture {
        uri: uri.clone(),
        drop: format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
    };
    client.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path = {schema};
        CREATE TABLE parent (id int PRIMARY KEY, x int, UNIQUE (id, x));
        CREATE TABLE marks (id int, kept int, alone int UNIQUE, one int, two int, more int,
            PRIMARY KEY (id) INCLUDE (kept), UNIQUE (one, two));
        CREATE UNIQUE INDEX ON marks (alone) INCLUDE (more);
        CREATE TABLE child (a int UNIQUE REFERENCES parent, b int NOT NULL REFERENCES parent,
            c int, d int, e int REFERENCES parent, FOREIGN KEY (c, d) REFERENCES parent (id, x));
        CREATE UNIQUE INDEX ON child (b) INCLUDE (e);
        CREATE UNIQUE INDEX ON child (c);
        RESET search_path"
    ));
    let read = |command: &str| report(&[command, &uri, "--schema", &schema, "--format", "mermaid"]);
    let diagram = read("diagram");
    for line in [
        "integer id PK",
        "integer kept",
        "integer alone UK",
        "integer one",
        "integer two",
        "integer more",
    ] {
        assert!(
            diagram.lines().any(|other| other.trim() == line),
            "{line}: {diagram}"
        );
    }
    let docs = read("docs");
    assert!(docs.lines().any(|line| line.trim() == "integer kept"));
    for (drawn, line) in [
        (&diagram, r#"|o--o| "S.child" : "child_a_fkey""#),
        (&diagram, r#"||--o| "S.child" : "child_b_fkey""#),
        (&diagram, r#"|o--o| "S.child" : "child_c_d_fkey""#),
        (&diagram, r#"|o--o{ "S.child" : "child_e_fkey""#),
        (&docs, r#""S.child" |o--o| "S.parent" : "a.id""#),
        (&docs, r#""S.child" |o--|| "S.parent" : "b.id""#),
        (&docs, r#""S.child" |o--o| "S.parent" : "c.id""#),
        (&docs, r#""S.child" }o--o| "S.parent" : "e.id""#),
    ] {
        let line = line.replace('S', &schema);
        assert!(drawn.contains(&line), "{line}: {drawn}");
    }
}
