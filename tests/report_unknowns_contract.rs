//! What the reports say when PostgreSQL has no answer: an object that was dropped
//! while it was read, a session or statement that belongs to another role, a
//! counter that this server version does not have.
//!
//! PostgreSQL answers NULL in these cases, or raises an error about an object that it
//! listed itself. No report may fail on it or show it as zero. Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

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

/// The same server as another role, in the same or another database.
fn uri_as(uri: &str, user: Option<&str>, database: Option<&str>) -> String {
    let (scheme, rest) = uri.split_once("://").expect("a URI");
    let (login, address) = rest.rsplit_once('@').expect("a login in the URI");
    let login = user.map_or_else(|| login.to_owned(), |user| format!("{user}:{user}"));
    let (host, tail) = address.split_once('/').expect("a database in the URI");
    let options = tail.split_once('?').map(|(_, options)| options);
    let name = tail.split('?').next().unwrap_or_default();
    let mut result = format!("{scheme}://{login}@{host}/{}", database.unwrap_or(name));
    if let Some(options) = options {
        result.push('?');
        result.push_str(options);
    }
    result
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
            .map(|set| set.rows.to_vec())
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

/// In a database of its own, because this report reads every index. Another test may
/// drop one, or take the report that waits here for its own.
#[test]
fn index_advisor_leaves_out_an_index_dropped_during_the_report() {
    let Some(uri) = uri_or_skip() else { return };
    in_scratch_database(&uri, |client, scratch| {
        // More than five pages, so that the bloat query reads these as well.
        client.run(
            "CREATE TABLE t (a int, b int); \
             INSERT INTO t SELECT g, g FROM generate_series(1, 5000) g; \
             CREATE INDEX stays ON t (a); CREATE INDEX goes ON t (b); ANALYZE t;",
        );
        let report = json(&report_during(
            client,
            "DROP INDEX goes",
            &["index-advisor", scratch, "--format", "json"],
        ));
        assert_eq!(
            names(&report, "redundant_indexes", "index_name"),
            ["stays"],
            "never scanned, so listed as unused"
        );
    });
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

/// Reads the catalogue as `diff` and `ddl` do, on a transaction that began before
/// `change` was committed. Their own transaction opens and ends inside one call,
/// so the test holds one open itself.
fn read_after<T>(
    setup: &str,
    change: &str,
    read: impl AsyncFnOnce(&tokio_postgres::Client, &str) -> T,
) -> Option<T> {
    let uri = uri_or_skip()?;
    let admin = Client::connect(&uri);
    let schema = unique("s");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; {}",
        setup.replace("SCHEMA", &schema)
    ));
    let answer = admin.runtime.block_on(async {
        let (client, connection) = tokio_postgres::connect(&uri, tokio_postgres::NoTls)
            .await
            .expect("connect");
        tokio::spawn(connection);
        client
            .batch_execute(
                "BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY; SELECT count(*) FROM pg_class",
            )
            .await
            .expect("a snapshot of the catalogue");
        let execution = admin
            .session
            .execute(&change.replace("SCHEMA", &schema), 1, JobId(2))
            .await;
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{change}: {:?}",
            execution.error
        );
        let answer = read(&client, &schema).await;
        client.batch_execute("ROLLBACK").await.expect("rollback");
        answer
    });
    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
    Some(answer)
}

/// One of everything that `ddl` or `diff` writes, called `gone`, next to one that
/// stays and is called `kept`.
const KEPT_AND_GONE: &str = "\
    CREATE TYPE SCHEMA.kept_enum AS ENUM ('a'); CREATE TYPE SCHEMA.gone_enum AS ENUM ('a'); \
    CREATE DOMAIN SCHEMA.gone_domain AS int CONSTRAINT gone_check CHECK (VALUE > 0); \
    COMMENT ON CONSTRAINT gone_check ON DOMAIN SCHEMA.gone_domain IS 'gone'; \
    CREATE SEQUENCE SCHEMA.kept_sequence; CREATE SEQUENCE SCHEMA.gone_sequence; \
    CREATE TABLE SCHEMA.kept (a int CONSTRAINT kept_key PRIMARY KEY, b int DEFAULT 1, \
        CONSTRAINT kept_check CHECK (b > 0), CONSTRAINT gone_check CHECK (a > 0)); \
    CREATE TABLE SCHEMA.gone_table (a serial PRIMARY KEY, b int GENERATED ALWAYS AS (1) STORED, \
        c SCHEMA.gone_domain CHECK (c > 0), r int REFERENCES SCHEMA.kept); \
    CREATE UNLOGGED TABLE SCHEMA.gone_noted (a int); \
    ALTER TABLE SCHEMA.gone_noted REPLICA IDENTITY FULL; \
    COMMENT ON TABLE SCHEMA.gone_noted IS 'gone'; \
    ALTER TABLE SCHEMA.kept ADD CONSTRAINT gone_foreign_key FOREIGN KEY (b) REFERENCES SCHEMA.gone_table; \
    CREATE INDEX kept_index ON SCHEMA.kept (b); CREATE INDEX gone_index ON SCHEMA.kept (b, a); \
    CREATE STATISTICS SCHEMA.gone_statistics ON a, b FROM SCHEMA.kept; \
    CREATE VIEW SCHEMA.kept_view AS SELECT a FROM SCHEMA.kept; \
    CREATE VIEW SCHEMA.gone_view AS SELECT a FROM SCHEMA.gone_table; \
    CREATE MATERIALIZED VIEW SCHEMA.gone_matview AS SELECT 1 AS a; \
    CREATE RULE gone_rule AS ON DELETE TO SCHEMA.kept DO INSTEAD NOTHING; \
    ALTER TABLE SCHEMA.kept DISABLE RULE gone_rule; \
    CREATE FUNCTION SCHEMA.kept_function() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END'; \
    CREATE FUNCTION SCHEMA.gone_function(int) RETURNS int LANGUAGE sql AS 'SELECT 1'; \
    CREATE AGGREGATE SCHEMA.gone_aggregate(int) (SFUNC = int4pl, STYPE = int); \
    CREATE TRIGGER gone_trigger BEFORE INSERT ON SCHEMA.kept FOR EACH ROW EXECUTE FUNCTION SCHEMA.kept_function(); \
    ALTER TABLE SCHEMA.kept DISABLE TRIGGER gone_trigger; \
    CREATE POLICY gone_policy ON SCHEMA.kept USING (a > 0); \
    CREATE TABLE SCHEMA.kept_parent (d int) PARTITION BY RANGE (d); \
    CREATE TABLE SCHEMA.gone_part PARTITION OF SCHEMA.kept_parent FOR VALUES FROM (0) TO (10); \
    CREATE TABLE SCHEMA.gone_parent (d int) PARTITION BY RANGE (d);";

const DROP_GONE: &str = "\
    DROP TABLE SCHEMA.gone_table, SCHEMA.gone_noted, SCHEMA.gone_part, SCHEMA.gone_parent CASCADE; \
    ALTER TABLE SCHEMA.kept DROP CONSTRAINT gone_check; \
    DROP INDEX SCHEMA.gone_index; DROP STATISTICS SCHEMA.gone_statistics; \
    DROP MATERIALIZED VIEW SCHEMA.gone_matview; DROP RULE gone_rule ON SCHEMA.kept; \
    DROP TRIGGER gone_trigger ON SCHEMA.kept; DROP POLICY gone_policy ON SCHEMA.kept; \
    DROP FUNCTION SCHEMA.gone_function(int); DROP AGGREGATE SCHEMA.gone_aggregate(int); \
    DROP SEQUENCE SCHEMA.gone_sequence; DROP TYPE SCHEMA.gone_enum; DROP DOMAIN SCHEMA.gone_domain;";

#[test]
fn the_schema_diff_leaves_out_what_was_dropped_while_it_was_read() {
    let Some(snapshot) = read_after(KEPT_AND_GONE, DROP_GONE, async |client, schema| {
        ignatius::postgres::metadata::schema_snapshot(client, schema, None)
            .await
            .expect("a schema to compare")
    }) else {
        return;
    };
    let text = format!("{snapshot:?}");
    assert!(!text.contains("gone"), "{text}");
    let tables: Vec<_> = snapshot.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tables, ["kept", "kept_parent"]);
    let kept = &snapshot.tables[0];
    let indexes: Vec<_> = kept.indexes.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(indexes, ["kept_index"]);
    let constraints: Vec<_> = kept.constraints.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(constraints, ["kept_check", "kept_key"]);
    assert_eq!(snapshot.sequences.len(), 1);
}

#[test]
fn the_ddl_script_leaves_out_what_was_dropped_while_it_was_read() {
    let Some(bundle) = read_after(KEPT_AND_GONE, DROP_GONE, async |client, schema| {
        ignatius::postgres::metadata::generate_ddl(client, schema, None)
            .await
            .expect("a script")
    }) else {
        return;
    };
    let script = bundle.render_sql(true);
    assert!(!script.contains("gone"), "{script}");
    for kept in [
        "kept_enum",
        "kept_sequence",
        "kept_key",
        "kept_check",
        "kept_index",
        "kept_view",
        "kept_function",
        "kept_parent",
    ] {
        assert!(script.contains(kept), "{kept} is missing:\n{script}");
    }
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
            .block_on(reader.session.partition_snapshot(Some(schema), None))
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
            uri: uri_as(uri, Some(&role), None),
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

#[test]
fn activity_and_pool_stats_count_the_sessions_they_may_not_see() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let outsider = Outsider::create(&admin, &uri);
    let pid: i64 = admin
        .text("SELECT pg_backend_pid()::text")
        .parse()
        .expect("a PID");

    let activity = json(&report(&["activity", &outsider.uri, "--format", "json"]));
    let backend = |wanted: &dyn Fn(&Value) -> bool| {
        activity["backends"]
            .as_array()
            .expect("backends")
            .iter()
            .find(|backend| wanted(backend))
            .expect("a backend")
            .clone()
    };
    let hidden = backend(&|backend| backend["pid"].as_i64() == Some(pid));
    assert_eq!(hidden["query_age_ms"], Value::Null, "{hidden}");
    assert_eq!(hidden["state"], "unknown", "{hidden}");
    assert_eq!(hidden["client_addr"], "unknown", "{hidden}");
    let own = backend(&|backend| backend["username"] == outsider.role.as_str());
    assert!(own["query_age_ms"].is_u64(), "{own}");

    let text = report(&["activity", &outsider.uri]);
    assert!(text.contains("pg_read_all_stats"), "{text}");

    let pool = json(&report(&["pool-stats", &outsider.uri, "--format", "json"]));
    let count = |key: &str| pool["server_stats"][key].as_u64().expect("a count");
    assert!(count("hidden") >= 1, "{pool}");
    assert!(count("total_connections") > count("hidden"), "{pool}");
    let text = report(&["pool-stats", &outsider.uri]);
    assert!(text.contains("Hidden: "), "{text}");

    let text = report(&["activity", &uri]);
    assert!(!text.contains("pg_read_all_stats"), "{text}");
    let text = report(&["pool-stats", &uri]);
    assert!(!text.contains("Hidden: "), "{text}");

    outsider.drop(&admin);
}

#[test]
fn maintenance_progress_of_another_role_has_an_unknown_phase() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let outsider = Outsider::create(&admin, &uri);
    let schema = unique("m");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.t (a int);"
    ));
    // The index build waits for this transaction, so its progress stands still.
    let writer = Client::connect(&uri);
    writer.run("BEGIN");
    writer.run(&format!("INSERT INTO {schema}.t VALUES (1)"));
    let build = start(&[
        "query",
        &uri,
        "-c",
        &format!("CREATE INDEX CONCURRENTLY ON {schema}.t (a)"),
    ]);
    admin.wait_for(&format!(
        "SELECT EXISTS (SELECT FROM pg_stat_progress_create_index \
         WHERE relid = '{schema}.t'::regclass)"
    ));
    let pid: i64 = admin
        .text(&format!(
            "SELECT pid::text FROM pg_stat_progress_create_index \
             WHERE relid = '{schema}.t'::regclass"
        ))
        .parse()
        .expect("a PID");

    let entries = json(&report(&[
        "maintain",
        &outsider.uri,
        "--format",
        "json",
        "progress",
    ]));
    let text = report(&["maintain", &outsider.uri, "progress"]);
    writer.run("COMMIT");
    finish(build);

    let entry = entries
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["pid"].as_i64() == Some(pid))
        .expect("the index build");
    assert_eq!(entry["phase"], Value::Null, "{entry}");
    assert!(text.contains("unknown"), "{text}");
    assert!(text.contains("pg_read_all_stats"), "{text}");

    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
    outsider.drop(&admin);
}

#[test]
fn wal_stats_shows_the_counters_this_version_has_and_no_others() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let version: u32 = admin
        .text("SELECT current_setting('server_version_num')")
        .parse()
        .expect("a version");
    let timed = admin.text("SELECT current_setting('track_wal_io_timing')") == "on";

    let report = json(&report(&["wal-stats", &uri, "--format", "json"]));
    let wal = &report["wal"];
    assert!(wal["wal_records"].as_u64() > Some(0), "{wal}");
    assert!(wal["wal_bytes"].as_u64() > Some(0), "{wal}");
    assert_eq!(wal["wal_write_time_ms"].is_number(), timed, "{wal}");
    assert_eq!(wal["wal_sync_time_ms"].is_number(), timed, "{wal}");
    assert_eq!(
        report["checkpointer"]["buffers_backend"].is_number(),
        version < 170_000,
        "{}",
        report["checkpointer"]
    );
    let database = admin.text("SELECT current_database()::text");
    for metric in report["xid_freeze"].as_array().expect("xid_freeze") {
        if metric["database_name"] != database.as_str() {
            assert_eq!(metric["oldest_table_name"], Value::Null, "{metric}");
            assert_eq!(metric["oldest_table_age"], Value::Null, "{metric}");
        }
    }
}

/// A database of its own, for objects that stand in for an extension.
fn in_scratch_database(uri: &str, test: impl FnOnce(&Client, &str)) {
    let admin = Client::connect(uri);
    let database = unique("db");
    admin.run(&format!("CREATE DATABASE {database}"));
    let scratch = uri_as(uri, None, Some(&database));
    let client = Client::connect(&scratch);
    test(&client, &scratch);
    drop(client);
    admin.run(&format!("DROP DATABASE {database} WITH (FORCE)"));
}

/// The real view needs a preloaded library. This one gives the row that a role
/// gets for a statement of another role.
#[test]
fn profile_queries_reads_a_statement_whose_identifier_is_hidden() {
    let Some(uri) = uri_or_skip() else { return };
    in_scratch_database(&uri, |client, scratch| {
        client.run(
            "CREATE SCHEMA real; CREATE EXTENSION pg_stat_statements SCHEMA real; \
             CREATE VIEW public.pg_stat_statements AS SELECT \
                 (SELECT oid FROM pg_database WHERE datname = current_database()) AS dbid, \
                 NULL::bigint AS queryid, '<insufficient privilege>'::text AS query, \
                 3::bigint AS calls, 2::bigint AS rows, \
                 1.5::float8 AS total_exec_time, 0.5::float8 AS min_exec_time, \
                 0.5::float8 AS max_exec_time, 0.5::float8 AS mean_exec_time, \
                 0::float8 AS stddev_exec_time, 1::bigint AS shared_blks_hit, \
                 0::bigint AS shared_blks_read, 0::bigint AS shared_blks_dirtied, \
                 0::bigint AS shared_blks_written;",
        );
        let report = json(&report(&["profile-queries", scratch, "--format", "json"]));
        let query = &report["queries"][0];
        assert_eq!(query["query_id"], Value::Null, "{query}");
        assert_eq!(query["calls"], 3, "{query}");
    });
}

/// HypoPG is not in the test images. The stand-in builds a real index, which the
/// plan then uses as it would use a hypothetical one.
#[test]
fn a_hypothetical_index_is_measured_by_its_own_name() {
    let Some(uri) = uri_or_skip() else { return };
    in_scratch_database(&uri, |client, _| {
        client.run(
            "INSERT INTO pg_catalog.pg_extension \
                 (oid, extname, extowner, extnamespace, extrelocatable, extversion) \
                 VALUES (99999, 'hypopg', 10, 2200, false, '1.0'); \
             CREATE FUNCTION hypopg_create_index(sql_order text, OUT indexrelid oid, OUT indexname text) \
                 RETURNS SETOF record LANGUAGE plpgsql AS $$ BEGIN \
                 EXECUTE sql_order; RETURN QUERY SELECT 'hypo'::regclass::oid, 'hypo'::text; END $$; \
             CREATE FUNCTION hypopg_reset() RETURNS void LANGUAGE sql AS 'DROP INDEX hypo'; \
             CREATE TABLE t (id int PRIMARY KEY, a int); \
             INSERT INTO t SELECT g, g FROM generate_series(1, 20000) g; ANALYZE t;",
        );
        let test = |query: &str| {
            client
                .runtime
                .block_on(
                    client
                        .session
                        .test_hypothetical_index(query, "CREATE INDEX hypo ON t (a)"),
                )
                .expect("hypothetical index")
        };
        let helped = test("SELECT * FROM t WHERE a = 1");
        assert!(helped.used_in_plan, "{helped:?}");
        assert!(helped.hypo_cost < helped.original_cost, "{helped:?}");
        // This plan reads an index too, but not the proposed one.
        let other = test("SELECT * FROM t WHERE id = 1");
        assert!(!other.used_in_plan, "{other:?}");
    });
}

/// Runs `arguments` on a schema while `gone` is dropped from it, once for each kind
/// of object, and returns the reports. PostgreSQL raises an error for these instead
/// of answering NULL.
fn reports_during_drops(arguments: &[&str], drops: &[&str]) -> Vec<String> {
    let Some(uri) = uri_or_skip() else {
        return Vec::new();
    };
    let admin = Client::connect(&uri);
    drops
        .iter()
        .map(|drop| {
            let schema = unique("r");
            admin.run(&format!(
                "CREATE SCHEMA {schema}; CREATE TABLE {schema}.kept (a int PRIMARY KEY); \
                 CREATE TABLE {schema}.gone (id int PRIMARY KEY, note text CHECK (note <> '')); \
                 CREATE INDEX gone_index ON {schema}.gone (lower(note)) WHERE id > 5; \
                 CREATE POLICY gone_policy ON {schema}.gone USING (id > 0); \
                 CREATE VIEW {schema}.gone_view AS SELECT note FROM {schema}.gone; \
                 CREATE TABLE {schema}.gone_parent (d int) PARTITION BY RANGE (d); \
                 CREATE TABLE {schema}.gone_part PARTITION OF {schema}.gone_parent \
                     FOR VALUES FROM (0) TO (10); \
                 CREATE TABLE {schema}.kept_parent (d int) PARTITION BY RANGE (d);"
            ));
            let mut command = vec![arguments[0]];
            if arguments[0] == "partition" || arguments[0] == "snapshot" {
                command.push(arguments[1]);
            }
            command.push(&uri);
            let rest = &arguments[command.len() - 1..];
            command.extend(rest.iter().map(|word| {
                if *word == "SCHEMA" {
                    schema.as_str()
                } else {
                    *word
                }
            }));
            let report = report_during(&admin, &drop.replace("SCHEMA", &schema), &command);
            admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
            report
        })
        .collect()
}

const DROP_TABLE: &str = "DROP TABLE SCHEMA.gone CASCADE";
const DROP_VIEW: &str = "DROP VIEW SCHEMA.gone_view";
const DROP_PARENT: &str = "DROP TABLE SCHEMA.gone_parent";

#[test]
fn the_ddl_script_survives_a_drop_that_postgresql_raises_an_error_for() {
    let drops = [DROP_TABLE, DROP_VIEW, DROP_PARENT];
    let gone = ["gone_index", "gone_view", "gone_parent"];
    let reports = reports_during_drops(&["ddl", "--schema", "SCHEMA"], &drops);
    for (report, gone) in reports.iter().zip(gone) {
        assert!(report.contains("kept"), "{report}");
        assert!(!report.contains(gone), "{gone}: {report}");
    }
}

#[test]
fn the_other_reports_survive_a_drop_that_postgresql_raises_an_error_for() {
    for (arguments, drop) in [
        (&["docs", "--schema", "SCHEMA"][..], DROP_TABLE),
        (&["snapshot", "capture", "--schema", "SCHEMA"], DROP_TABLE),
        (&["snapshot", "capture", "--schema", "SCHEMA"], DROP_VIEW),
        (&["partition", "status", "--schema", "SCHEMA"], DROP_PARENT),
        (
            &[
                "diff",
                "--source-schema",
                "public",
                "--target-schema",
                "SCHEMA",
            ],
            DROP_TABLE,
        ),
    ] {
        let gone = match drop {
            DROP_TABLE => "gone_index",
            DROP_VIEW => "gone_view",
            _ => "gone_parent",
        };
        for report in reports_during_drops(arguments, &[drop]) {
            assert!(report.contains("kept"), "{arguments:?}: {report}");
            assert!(!report.contains(gone), "{arguments:?}: {report}");
        }
    }
}

#[test]
fn damage_to_the_catalogue_is_reported_and_not_read_past() {
    let Some(uri) = uri_or_skip() else { return };
    in_scratch_database(&uri, |client, scratch| {
        client.run(
            "CREATE TABLE lost (a int); CREATE VIEW broken AS SELECT a FROM lost; \
             SET allow_system_table_mods = on; DELETE FROM pg_class WHERE relname = 'lost'",
        );
        let output = start(&["ddl", scratch, "--schema", "public"])
            .wait_with_output()
            .expect("ignatius ends");
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(7), "{error}");
        assert!(
            error.contains("could not open relation with OID"),
            "{error}"
        );
    });
}

/// A role that owns nothing sees the grants of other roles, `PUBLIC` included.
#[test]
fn the_audit_shows_every_role_the_same_grants() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let outsider = Outsider::create(&admin, &uri);
    let (schema, owner, member, odd) = (
        unique("grants"),
        unique("owner"),
        unique("member"),
        format!("{} Odd", unique("other")),
    );
    admin.run(&format!(
        "CREATE ROLE {owner}; CREATE ROLE {member} NOINHERIT; CREATE ROLE \"{odd}\";
         GRANT {owner} TO {member};
         CREATE SCHEMA {schema};
         CREATE TABLE {schema}.untouched (a int);
         CREATE TABLE {schema}.revoked (a int);
         REVOKE ALL ON {schema}.revoked FROM CURRENT_USER;
         CREATE TABLE {schema}.t (a int, b int);
         ALTER TABLE {schema}.t OWNER TO {owner};
         GRANT SELECT ON {schema}.t TO PUBLIC;
         GRANT INSERT ON {schema}.t TO {member};
         GRANT DELETE, INSERT ON {schema}.t TO \"{odd}\" WITH GRANT OPTION;
         GRANT UPDATE (b) ON {schema}.t TO {owner};
         GRANT SELECT (a), UPDATE (b, a) ON {schema}.t TO {member};
         GRANT SELECT (b) ON {schema}.t TO {member} WITH GRANT OPTION;
         CREATE MATERIALIZED VIEW {schema}.m AS SELECT 1 AS a, 2 AS \"B c\";
         GRANT SELECT ON {schema}.m TO {member};
         GRANT SELECT (\"B c\", a) ON {schema}.m TO PUBLIC;
         DO $$ BEGIN
             IF current_setting('server_version_num')::int >= 170000 THEN
                 GRANT MAINTAIN ON {schema}.m TO {member};
             END IF;
         END $$;
         CREATE VIEW {schema}.v AS SELECT 1 AS a;
         GRANT SELECT ON {schema}.v TO \"{odd}\";
         CREATE TABLE {schema}.p (a int) PARTITION BY RANGE (a);
         GRANT TRUNCATE ON {schema}.p TO PUBLIC;
         CREATE FOREIGN DATA WRAPPER {schema}_w;
         CREATE SERVER {schema}_s FOREIGN DATA WRAPPER {schema}_w;
         CREATE FOREIGN TABLE {schema}.f (a int) SERVER {schema}_s;
         GRANT REFERENCES ON {schema}.f TO {member}"
    ));
    let audit = |uri: &str| {
        let client = Client::connect(uri);
        let read = client.session.security_audit(Some(&schema));
        client.runtime.block_on(read).expect("an audit").grants
    };
    let (all, seen) = (audit(&uri), audit(&outsider.uri));
    let maintains =
        admin.text("SELECT (current_setting('server_version_num')::int >= 170000)::text") == "true";
    // The standard view answers a superuser in full.
    let standard = admin.text(&format!(
        "SELECT string_agg(line, E'\\n' ORDER BY line COLLATE \"C\") FROM (
             SELECT concat_ws('|', table_name, grantee, privilege_type, is_grantable) AS line
             FROM information_schema.role_table_grants WHERE table_schema = '{schema}'
             GROUP BY table_name, grantee, privilege_type, is_grantable) g"
    ));
    admin.run(&format!(
        "DROP SCHEMA {schema} CASCADE; DROP FOREIGN DATA WRAPPER {schema}_w CASCADE;
         DROP ROLE {owner}, {member}, \"{odd}\""
    ));
    outsider.drop(&admin);

    let mut lines: Vec<String> = all
        .iter()
        .flat_map(|grant| {
            grant.privileges.iter().map(move |privilege| {
                let grantable = grant.grantable.contains(privilege);
                format!(
                    "{}|{}|{privilege}|{}",
                    grant.table,
                    grant.grantee,
                    if grantable { "YES" } else { "NO" }
                )
            })
        })
        .collect();
    lines.sort();
    // The standard view leaves these out, and only these.
    let (table_wide, rest): (Vec<String>, Vec<String>) = lines.iter().cloned().partition(|line| {
        !line.starts_with("m|") && !line.contains(" (") && !line.contains("|MAINTAIN|")
    });
    assert_eq!(table_wide.join("\n"), standard);
    let has = |line: &str| rest.iter().any(|known| known == line);
    for line in [
        format!("m|{member}|SELECT|NO"),
        "m|PUBLIC|SELECT (a, \"B c\")|NO".to_owned(),
        format!("t|{member}|SELECT (a)|NO"),
        format!("t|{member}|SELECT (b)|YES"),
        format!("t|{member}|UPDATE (a, b)|NO"),
        format!("t|{owner}|UPDATE (b)|YES"),
    ] {
        assert!(has(&line), "{line} is missing: {rest:?}");
    }
    assert_eq!(
        rest.iter().any(|line| line.contains("|MAINTAIN|")),
        maintains
    );
    assert_eq!(has(&format!("m|{member}|MAINTAIN|NO")), maintains);
    assert!(
        lines.contains(&"t|PUBLIC|SELECT|NO".to_owned()),
        "{lines:?}"
    );
    assert_eq!(seen, all);
}

#[test]
fn the_session_names_the_channels_it_listens_on() {
    let Some(uri) = uri_or_skip() else { return };
    let client = Client::connect(&uri);
    let listed = || client.runtime.block_on(client.session.listening_channels());
    assert_eq!(listed(), Some(Vec::new()));
    let listen = client.session.listen_channel("Orders");
    client.runtime.block_on(listen).expect("LISTEN");
    client.run("LISTEN typed");
    assert_eq!(
        listed(),
        Some(vec!["Orders".to_owned(), "typed".to_owned()])
    );
    let unlisten = client.session.unlisten_channel("Orders");
    client.runtime.block_on(unlisten).expect("UNLISTEN");
    assert_eq!(listed(), Some(vec!["typed".to_owned()]));
}
