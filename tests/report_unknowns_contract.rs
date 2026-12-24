//! What the reports say when PostgreSQL has no answer, because an object was
//! dropped while it was read or never had the part that is measured.
//!
//! PostgreSQL answers NULL in these cases. No report may fail on it or show it as
//! zero. Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::value::Cell;
use serde_json::Value;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri.replace(
            ":ignatius_test_password_do_not_use@",
            ":not-a-real-password-disposable-container@",
        )),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

/// A name no other test or run uses, short enough for the report columns.
fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "ig_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// The same server as another role, whose password is its name.
fn uri_as(uri: &str, user: &str) -> String {
    let (scheme, rest) = uri.split_once("://").expect("a URI");
    let (_, address) = rest.rsplit_once('@').expect("a login in the URI");
    format!("{scheme}://{user}:{user}@{address}")
}

/// One connection. The runtime drives it, so the two live together.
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

    fn run(&self, sql: &str) -> Vec<Vec<Cell>> {
        let mut execution = self
            .runtime
            .block_on(self.session.execute(sql, 100, JobId(1)));
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
        execution
            .statements
            .pop()
            .and_then(|statement| statement.result_set)
            .map(|set| set.rows)
            .unwrap_or_default()
    }

    fn text(&self, sql: &str) -> String {
        match self.run(sql).first().and_then(|row| row.first()) {
            Some(Cell::Text(text)) => text.to_string(),
            other => panic!("{sql}: {other:?}"),
        }
    }

    fn wait_for(&self, condition: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.text(&format!("SELECT ({condition})::text")) != "true" {
            assert!(Instant::now() < deadline, "never true: {condition}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn start(arguments: &[&str]) -> Child {
    let directory = std::env::temp_dir().join(unique("unknowns"));
    std::fs::create_dir_all(&directory).expect("create the configuration directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", &directory)
        .env("IGNATIUS_DATA_DIR", directory.join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in ["PGHOST", "PGPORT", "PGDATABASE", "PGUSER", "PGPASSWORD"] {
        command.env_remove(key);
    }
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start ignatius")
}

fn finish(child: Child) -> String {
    let Output {
        status,
        stdout,
        stderr,
    } = child.wait_with_output().expect("ignatius ends");
    assert_eq!(
        status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&stderr)
    );
    String::from_utf8(stdout).expect("UTF-8")
}

fn report(arguments: &[&str]) -> String {
    finish(start(arguments))
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

/// Runs a report while `change` is not committed yet, and commits it once the report
/// waits for its lock. So the report lists the object as it was before and measures
/// it as it is after.
fn report_during(admin: &Client, change: &str, arguments: &[&str]) -> String {
    admin.run("BEGIN");
    admin.run(change);
    let child = start(arguments);
    admin.wait_for(
        "SELECT EXISTS (SELECT FROM pg_locks \
         WHERE NOT granted AND pg_backend_pid() = ANY (pg_blocking_pids(pid)))",
    );
    admin.run("COMMIT");
    finish(child)
}

fn names<'a>(report: &'a Value, list: &str, key: &str) -> Vec<&'a str> {
    report[list]
        .as_array()
        .expect(list)
        .iter()
        .filter_map(|entry| entry[key].as_str())
        .collect()
}

#[test]
fn growth_reads_a_table_without_a_toast_table() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("g");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.numbers (a int); \
         INSERT INTO {schema}.numbers SELECT generate_series(1, 1000);"
    ));

    let report = json(&report(&[
        "growth", &uri, "--schema", &schema, "--format", "json",
    ]));
    let numbers = &report["relations"][0];
    assert_eq!(numbers["table"], "numbers");
    assert_eq!(numbers["toast_bytes"], 0);
    assert!(numbers["heap_bytes"].as_u64() > Some(0), "{numbers}");

    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
}

#[test]
fn growth_leaves_out_a_table_dropped_during_the_audit() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("g");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.stays (a int); \
         CREATE TABLE {schema}.goes (a text);"
    ));

    let report = json(&report_during(
        &admin,
        &format!("DROP TABLE {schema}.goes"),
        &["growth", &uri, "--schema", &schema, "--format", "json"],
    ));
    assert_eq!(names(&report, "relations", "table"), ["stays"]);

    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
}

/// Rewriting a table gives it a new TOAST table, so the one that was listed is
/// gone while the table is not.
#[test]
fn growth_says_when_the_toast_size_is_unknown() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("g");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.notes (a int, b text); \
         INSERT INTO {schema}.notes VALUES (1, 'x');"
    ));
    let rewrite = |to: &str| format!("ALTER TABLE {schema}.notes ALTER a TYPE {to}");
    let table = format!("{schema}.notes");

    let document = json(&report_during(
        &admin,
        &rewrite("bigint"),
        &["growth", &uri, "--schema", &schema, "--format", "json"],
    ));
    let notes = &document["relations"][0];
    assert_eq!(notes["toast_bytes"], Value::Null, "{notes}");
    assert!(notes["total_bytes"].as_u64() > Some(0), "{notes}");

    let text = report_during(
        &admin,
        &rewrite("int"),
        &["growth", &uri, "--schema", &schema],
    );
    let line = text
        .lines()
        .find(|line| line.starts_with(&table))
        .expect("the table's line");
    // HEAP and INDEX are sizes with a unit, so TOAST is the column after them.
    assert!(line.contains(" B         ?  "), "{line}");

    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
}

#[test]
fn index_advisor_leaves_out_an_index_dropped_during_the_report() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("i");
    // More than five pages, so that the bloat query reads these as well.
    admin.run(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.t (a int, b int); \
         INSERT INTO {schema}.t SELECT g, g FROM generate_series(1, 5000) g; \
         CREATE INDEX stays ON {schema}.t (a); CREATE INDEX goes ON {schema}.t (b); \
         ANALYZE {schema}.t;"
    ));

    let report = json(&report_during(
        &admin,
        &format!("DROP INDEX {schema}.goes"),
        &["index-advisor", &uri, "--format", "json"],
    ));
    let here: Vec<_> = report["redundant_indexes"]
        .as_array()
        .expect("redundant_indexes")
        .iter()
        .filter(|index| index["schema"] == schema.as_str())
        .filter_map(|index| index["index_name"].as_str())
        .collect();
    assert_eq!(here, ["stays"], "never scanned, so listed as unused");

    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
}

/// Runs `test` on a session that lists the catalogue as it was before the objects
/// called `gone` were dropped and `late` was attached.
///
/// In a repeatable read transaction every statement sees the catalogue as it was
/// at the first one, and functions such as `pg_get_indexdef` still look at the
/// present. That holds the gap open that otherwise lasts for one statement.
fn after_a_drop(test: impl FnOnce(&Client, &str)) {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("c");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; \
         CREATE TABLE {schema}.t (a int PRIMARY KEY, b int); \
         CREATE INDEX kept ON {schema}.t (b); CREATE INDEX gone ON {schema}.t (b, a); \
         CREATE FUNCTION {schema}.fire() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END'; \
         CREATE TRIGGER gone BEFORE INSERT ON {schema}.t FOR EACH ROW EXECUTE FUNCTION {schema}.fire(); \
         CREATE FUNCTION {schema}.gone_function(int) RETURNS int LANGUAGE sql AS 'SELECT 1'; \
         CREATE TABLE {schema}.gone_parent (d date) PARTITION BY RANGE (d); \
         CREATE TABLE {schema}.parent (d int) PARTITION BY RANGE (d); \
         CREATE TABLE {schema}.part PARTITION OF {schema}.parent FOR VALUES FROM (0) TO (10); \
         CREATE TABLE {schema}.late (d int);"
    ));
    let reader = Client::connect(&uri);
    reader.run("BEGIN ISOLATION LEVEL REPEATABLE READ");
    reader.run("SELECT count(*) FROM pg_class");
    admin.run(&format!(
        "DROP INDEX {schema}.gone; DROP TRIGGER gone ON {schema}.t; \
         DROP FUNCTION {schema}.gone_function(int); DROP TABLE {schema}.gone_parent; \
         ALTER TABLE {schema}.parent ATTACH PARTITION {schema}.late FOR VALUES FROM (10) TO (20);"
    ));
    test(&reader, &schema);
    reader.run("ROLLBACK");
    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
}

#[test]
fn the_schema_diff_leaves_out_a_dropped_index() {
    after_a_drop(|reader, schema| {
        let snapshot = reader
            .runtime
            .block_on(reader.session.schema_snapshot(schema))
            .expect("a schema to compare");
        let table = snapshot.tables.iter().find(|table| table.name == "t");
        let indexes: Vec<_> = table
            .expect("t")
            .indexes
            .iter()
            .map(|index| index.name.as_str())
            .collect();
        assert_eq!(indexes, ["kept"]);
    });
}

#[test]
fn a_snapshot_does_not_record_a_dropped_index_without_a_definition() {
    after_a_drop(|reader, schema| {
        let snapshot = reader
            .runtime
            .block_on(reader.session.capture_schema_snapshot(Some(schema)))
            .expect("a snapshot");
        let table = snapshot.tables.iter().find(|table| table.name == "t");
        let indexes: Vec<_> = table
            .expect("t")
            .indexes
            .iter()
            .map(|index| (index.name.as_str(), index.definition.is_empty()))
            .collect();
        assert_eq!(indexes, [("kept", false), ("t_pkey", false)]);
    });
}

#[test]
fn the_documentation_leaves_out_a_dropped_index() {
    after_a_drop(|reader, schema| {
        let document = reader
            .runtime
            .block_on(reader.session.schema_documentation(schema))
            .expect("the documentation");
        let table = document.relations.iter().find(|table| table.name == "t");
        let indexes: Vec<_> = table
            .expect("t")
            .indexes
            .iter()
            .map(|index| index.name.as_str())
            .collect();
        assert_eq!(indexes, ["kept", "t_pkey"]);
    });
}

#[test]
fn a_table_definition_leaves_out_a_dropped_index_and_trigger() {
    after_a_drop(|reader, schema| {
        let definition = reader
            .runtime
            .block_on(reader.session.definition(&ObjectSummary {
                kind: ObjectKind::Table,
                schema: schema.to_owned(),
                name: "t".to_owned(),
                readable: true,
                detail: None,
            }))
            .expect("a definition");
        assert!(definition.text.contains("kept"), "{}", definition.text);
        assert!(!definition.text.contains("gone"), "{}", definition.text);
    });
}

#[test]
fn partition_status_leaves_out_a_dropped_parent_and_a_partition_attached_since() {
    after_a_drop(|reader, schema| {
        let snapshot = reader
            .runtime
            .block_on(reader.session.partition_snapshot(Some(schema)))
            .expect("the partitions");
        let parents: Vec<_> = snapshot
            .parents
            .iter()
            .map(|parent| (parent.table.as_str(), parent.partitions.len()))
            .collect();
        assert_eq!(parents, [("parent", 1)]);
    });
}

/// A role that is no superuser, and what it may not see.
struct Outsider {
    role: String,
    uri: String,
}

impl Outsider {
    fn create(admin: &Client, uri: &str) -> Self {
        let role = unique("role");
        admin.run(&format!("CREATE ROLE {role} LOGIN PASSWORD '{role}'"));
        Self {
            uri: uri_as(uri, &role),
            role,
        }
    }

    fn drop(self, admin: &Client) {
        admin.wait_for(&format!(
            "SELECT NOT EXISTS (SELECT FROM pg_stat_activity WHERE usename = '{}')",
            self.role
        ));
        admin.run(&format!("DROP ROLE {}", self.role));
    }
}

#[test]
fn the_object_tree_leaves_out_a_schema_dropped_since_the_snapshot() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let outsider = Outsider::create(&admin, &uri);
    let (kept, gone) = (unique("kept"), unique("gone"));
    admin.run(&format!("CREATE SCHEMA {kept}; CREATE SCHEMA {gone}"));

    let reader = Client::connect(&outsider.uri);
    reader.run("BEGIN ISOLATION LEVEL REPEATABLE READ");
    reader.run("SELECT count(*) FROM pg_namespace");
    admin.run(&format!("DROP SCHEMA {gone}"));
    let schemas = reader
        .runtime
        .block_on(reader.session.schemas())
        .expect("schemas");
    assert!(schemas.iter().any(|schema| schema.name == kept));
    assert!(schemas.iter().all(|schema| schema.name != gone));

    drop(reader);
    admin.run(&format!("DROP SCHEMA {kept}"));
    outsider.drop(&admin);
}
