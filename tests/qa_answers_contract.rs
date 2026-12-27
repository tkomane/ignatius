//! Quality checks of the answers that commands give, from the user's side.
//!
//! Each check runs the built client. Set `IGNATIUS_TEST_PG_URI` to run the ones
//! that need a server. Without it they skip.

#![allow(clippy::print_stderr)]

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

/// A name no other test or run uses.
fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "qa_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs the client with this configuration file and nothing from the machine.
fn run_with(config: &str, arguments: &[&str]) -> Ran {
    let state = tempfile::tempdir().expect("private directories");
    if !config.is_empty() {
        std::fs::write(state.path().join("config.toml"), config).expect("a configuration");
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"));
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGOPTIONS",
        "PGSERVICE",
    ] {
        command.env_remove(key);
    }
    let output = command
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius");
    Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn run(arguments: &[&str]) -> Ran {
    run_with("", arguments)
}

fn succeed(arguments: &[&str]) -> String {
    let ran = run(arguments);
    assert_eq!(ran.code, Some(0), "{arguments:?}\n{}", ran.stderr);
    ran.stdout
}

fn sql(uri: &str, statements: &str) -> String {
    succeed(&[
        "query",
        uri,
        "--format",
        "csv",
        "--no-header",
        "-c",
        statements,
    ])
    .trim_end()
    .to_owned()
}

/// The rows of one query, as arrays of texts and nulls.
fn rows(uri: &str, query: &str) -> Vec<Value> {
    let text = succeed(&["query", uri, "--format", "ndjson", "-c", query]);
    text.lines()
        .map(|line| serde_json::from_str(line).expect("a JSON row"))
        .collect()
}

/// A schema that goes away with the test, also when the test fails.
struct Schema {
    uri: String,
    name: String,
}

impl Schema {
    fn new(kind: &str, setup: &str) -> Option<Self> {
        let uri = uri_or_skip()?;
        let schema = Self {
            name: unique(kind),
            uri,
        };
        let name = &schema.name;
        sql(
            &schema.uri,
            &format!("CREATE SCHEMA {name}; SET search_path = {name}, public; {setup}"),
        );
        Some(schema)
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name);
        run(&["query", &self.uri, "-c", &drop]);
    }
}

/// A database that goes away with the test, for a report that reads every index or
/// table: in the shared one another test may drop one at that moment.
struct Database {
    server: String,
    uri: String,
    name: String,
}

impl Database {
    fn new(server: String, setup: &str) -> Self {
        let name = unique("db");
        sql(&server, &format!("CREATE DATABASE {name}"));
        let (address, _) = server.rsplit_once('/').expect("a database in the URI");
        let uri = format!("{address}/{name}");
        let database = Self { server, uri, name };
        sql(&database.uri, setup);
        database
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        run(&["query", &self.server, "-c", &drop]);
    }
}

/// A login role that goes away with the test. Drop it after its schema.
struct Role {
    uri: String,
    name: String,
}

impl Role {
    fn new(uri: &str) -> Self {
        let name = unique("role");
        sql(uri, &format!("CREATE ROLE {name} LOGIN PASSWORD '{name}'"));
        Self {
            uri: uri.to_owned(),
            name,
        }
    }

    fn login(&self) -> String {
        let (scheme, rest) = self.uri.split_once("://").expect("a URI");
        let (_, address) = rest.rsplit_once('@').expect("a login in the URI");
        format!("{scheme}://{0}:{0}@{address}", self.name)
    }
}

impl Drop for Role {
    fn drop(&mut self) {
        let drop = format!("DROP OWNED BY {0}; DROP ROLE {0}", self.name);
        run(&["query", &self.uri, "-c", &drop]);
    }
}

// ---------------------------------------------------------------- browse

const ODD_VALUES: &str = r#"
    CREATE TYPE mood AS ENUM ('sad', 'ok', 'happy');
    CREATE COLLATION folded (provider = icu, locale = 'und-u-ks-level2', deterministic = false);
    CREATE TABLE "Odd T" ("Key C" text PRIMARY KEY, "Mixed Case" text, folded text COLLATE folded,
        ratio float8, single real, amount numeric, at timestamptz, span interval, bytes bytea,
        feeling mood, list text[]);
    INSERT INTO "Odd T" SELECT
        CASE g % 3 WHEN 0 THEN 'k ' || g WHEN 1 THEN 'K"' || g ELSE 'k''\' || g END,
        CASE g % 4 WHEN 0 THEN NULL WHEN 1 THEN '' WHEN 2 THEN 'it''s\' ELSE 'é' END,
        CASE g % 5 WHEN 0 THEN NULL WHEN 1 THEN 'a' WHEN 2 THEN 'A' WHEN 3 THEN 'á' ELSE 'b' END,
        CASE g % 6 WHEN 0 THEN NULL WHEN 1 THEN 'NaN' WHEN 2 THEN 'Infinity' WHEN 3 THEN '-0'
            WHEN 4 THEN 0 ELSE g / 3.0 END,
        CASE g % 4 WHEN 0 THEN NULL WHEN 1 THEN 'NaN' WHEN 2 THEN 0.1 ELSE g / 3.0 END,
        CASE g % 5 WHEN 0 THEN NULL WHEN 1 THEN 'NaN' WHEN 2 THEN 1.10 WHEN 3 THEN 1.1 ELSE g / 7.0 END,
        CASE g % 4 WHEN 0 THEN NULL WHEN 1 THEN 'infinity' WHEN 2 THEN '-infinity'
            ELSE '2026-10-25 01:30:00.000001+00'::timestamptz END,
        CASE g % 4 WHEN 0 THEN NULL WHEN 1 THEN interval '30 days' WHEN 2 THEN interval '1 mon'
            ELSE interval '-1 mon 2 days -03:00' END,
        CASE g % 3 WHEN 0 THEN NULL WHEN 1 THEN '\x5c27'::bytea ELSE ''::bytea END,
        CASE g % 4 WHEN 0 THEN NULL WHEN 1 THEN 'sad'::mood WHEN 2 THEN 'ok' ELSE 'happy' END,
        CASE g % 3 WHEN 0 THEN NULL WHEN 1 THEN ARRAY['a,b', NULL, '"'] ELSE '{}'::text[] END
    FROM generate_series(1, 23) g
"#;

/// Follows the printed key from page to page, as a script does.
#[test]
fn a_script_that_follows_browse_sees_every_row_once_whatever_the_type() {
    let Some(schema) = Schema::new("odd", ODD_VALUES) else {
        return;
    };
    let table = format!("{}.Odd T", schema.name);
    for column in [
        "Key C",
        "Mixed Case",
        "folded",
        "ratio",
        "single",
        "amount",
        "at",
        "span",
        "bytes",
        "feeling",
        "list",
    ] {
        for word in ["ASC", "DESC"] {
            let expected: Vec<String> = rows(
                &schema.uri,
                &format!(
                    "SELECT \"Key C\" AS k FROM {}.\"Odd T\" ORDER BY \"{column}\" {word}, \"Key C\" {word}",
                    schema.name
                ),
            )
            .iter()
            .map(|row| row["k"].as_str().expect("a key").to_owned())
            .collect();
            assert_eq!(expected.len(), 23);
            let mut seen = Vec::new();
            let mut after = None;
            loop {
                let mut arguments = vec![
                    "browse",
                    &schema.uri,
                    "--table",
                    &table,
                    "--sort",
                    column,
                    "--page-size",
                    "7",
                    "--format",
                    "json",
                ];
                if word == "DESC" {
                    arguments.push("--desc");
                }
                let continue_from = after.map(|key: String| format!("--after={key}"));
                arguments.extend(continue_from.as_deref());
                let page: Value =
                    serde_json::from_str(&succeed(&arguments)).expect("a page in JSON");
                let at = page["columns"]
                    .as_array()
                    .and_then(|names| names.iter().position(|name| name == "Key C"))
                    .expect("the key column");
                for row in page["rows"].as_array().expect("rows") {
                    seen.push(row[at].as_str().expect("a key").to_owned());
                }
                assert!(seen.len() <= 23, "{column} {word}: {seen:?}");
                let Some(key) = page["next_cursor"]["pk_values"][0].as_str() else {
                    break;
                };
                after = Some(key.to_owned());
            }
            assert_eq!(seen, expected, "sorted by {column} {word}");
        }
    }
}

/// The server prints 0.333333333333333 for a third when a role asks for fewer
/// digits. Continuing from that text would repeat rows.
#[test]
fn browse_never_continues_from_a_float_that_was_rounded_however_it_is_wrapped() {
    let setup = "CREATE DOMAIN inner_ratio AS float8; CREATE DOMAIN ratio AS inner_ratio; \
         CREATE TYPE share AS (part ratio, label text); \
         CREATE TYPE ratio_range AS RANGE (subtype = float8); \
         CREATE TABLE wrapped (id int PRIMARY KEY, n int, nested ratio, list float8[], \
             shares share[], ranges ratio_range[], span numrange); \
         INSERT INTO wrapped SELECT g, g, g / 3.0, ARRAY[g / 3.0], ARRAY[(g / 3.0, 'x')::share], \
             ARRAY[ratio_range(g / 3.0, 9)], numrange(g, g + 1) \
         FROM generate_series(1, 9) g";
    let Some(schema) = Schema::new("wrapped", setup) else {
        return;
    };
    let role = Role::new(&schema.uri);
    sql(
        &schema.uri,
        &format!(
            "ALTER ROLE {0} SET extra_float_digits = 0; GRANT USAGE ON SCHEMA {1} TO {0}; \
             GRANT SELECT ON ALL TABLES IN SCHEMA {1} TO {0}",
            role.name, schema.name
        ),
    );
    let table = format!("{}.wrapped", schema.name);
    for (column, code) in [
        ("nested", 2),
        ("list", 2),
        ("shares", 2),
        ("ranges", 2),
        ("n", 0),
        ("span", 0),
    ] {
        let page = run(&[
            "browse",
            &role.login(),
            "--table",
            &table,
            "--sort",
            column,
            "--page-size",
            "4",
            "--after",
            "4",
        ]);
        assert_eq!(page.code, Some(code), "{column}: {}", page.stderr);
    }
}

// ---------------------------------------------------------------- mask-rules

/// The value and what may be shown of it. `***` stands for nothing at all.
const ADDRESSES: [(&str, &str); 28] = [
    ("a@b.example", "***@b.example"),
    ("abc@b.example", "***@b.example"),
    ("abcd@b.example", "ab***@b.example"),
    ("alice+tag@example.com", "al***@example.com"),
    ("x!y%z@example.com", "x!***@example.com"),
    ("\"alice smith\"@example.com", "\"a***@example.com"),
    ("\"al@ice\"@example.com", "\"a***@example.com"),
    ("ålïce@exämple.com", "ål***@exämple.com"),
    ("用户@例子.广告", "***@例子.广告"),
    ("alice@localhost", "al***@localhost"),
    ("alice@xn--bcher-kva.example", "al***@xn--bcher-kva.example"),
    ("alice@example.com/0821234567", "***"),
    ("alice@example.com|0821234567", "***"),
    ("alice@example.com:hunter2", "***"),
    ("alice@example.com?subject=Call+Alice", "***"),
    ("alice@example.com#0821234567", "***"),
    ("alice@example.com\\0821234567", "***"),
    ("alice@example.com's phone", "***"),
    ("{alice@example.com}", "***"),
    ("alice@[192.0.2.1]", "***"),
    ("Alice Smith <alice@example.com>", "***"),
    ("alice@example.com ", "***"),
    ("alice@example.com\nbob", "***"),
    ("alice@", "***"),
    ("alice", "***"),
    ("0821234567", "***"),
    ("", "***"),
    ("  ", "***"),
];

#[test]
fn the_generated_view_runs_and_shows_nothing_but_the_domain_of_an_address() {
    let values: Vec<String> = ADDRESSES
        .iter()
        .enumerate()
        .map(|(id, (value, _))| {
            let value = value.replace('\'', "''");
            format!("({id}, '{value}', '{value}', '{value}', '{value}', '{value}', '{value}')")
        })
        .collect();
    let setup = format!(
        "CREATE TABLE \"Cust Omers\" (id int, \"Work E-mail\" text, phone varchar(80), \
             first_name text, card_number text, street text, password text); \
         INSERT INTO \"Cust Omers\" VALUES {}, (99, NULL, NULL, NULL, NULL, NULL, NULL)",
        values.join(", ")
    );
    let Some(schema) = Schema::new("mask", &setup) else {
        return;
    };
    let view = succeed(&[
        "mask-rules",
        &schema.uri,
        "--schema",
        &schema.name,
        "--format",
        "sql",
    ]);
    sql(
        &schema.uri,
        &format!("SET search_path = {}, public; {view}", schema.name),
    );
    let shown = rows(
        &schema.uri,
        &format!(
            "SELECT * FROM {}.\"masked_Cust Omers\" ORDER BY id",
            schema.name
        ),
    );
    assert_eq!(shown.len(), ADDRESSES.len() + 1);
    for (row, (value, expected)) in shown.iter().zip(ADDRESSES) {
        assert_eq!(row["Work E-mail"], expected, "{value:?}");
        for column in ["phone", "first_name", "card_number", "street"] {
            let text = row[column].as_str().expect("a masked value");
            assert!(!text.is_empty() && text != value, "{column}: {value:?}");
            assert!(
                value.trim().len() < 3 || !text.contains(value.trim()),
                "{column} shows {value:?} in {text:?}"
            );
        }
        assert_eq!(row["password"], Value::Null, "{value:?}");
    }
    let empty = shown.last().expect("the row of NULLs");
    for column in ["Work E-mail", "phone", "first_name", "password"] {
        assert_eq!(empty[column], Value::Null, "{column}");
    }
}

// ---------------------------------------------------------------- index-advisor

#[test]
fn the_index_advisor_never_suggests_dropping_what_a_rule_stands_on() {
    let setup = "CREATE TABLE target (k int NOT NULL, z int); \
         CREATE UNIQUE INDEX target_backs_a_key ON target (k); CREATE INDEX target_spare ON target (k); \
         CREATE TABLE source (k int REFERENCES target (k)); \
         CREATE TABLE identity (id int NOT NULL, v int); \
         CREATE UNIQUE INDEX identity_backs ON identity (id); \
         ALTER TABLE identity REPLICA IDENTITY USING INDEX identity_backs; \
         CREATE INDEX identity_wide ON identity (id, v); \
         CREATE TABLE rules (a int, b int, \"C d\" text, r int4range, \
             CONSTRAINT rules_deferred UNIQUE (a) DEFERRABLE, \
             CONSTRAINT rules_excluded EXCLUDE USING gist (r WITH &&)); \
         CREATE INDEX rules_a_wide ON rules (a, b); CREATE INDEX rules_gist_spare ON rules USING gist (r); \
         CREATE UNIQUE INDEX rules_part ON rules (b) WHERE a > 1; CREATE INDEX rules_b_wide ON rules (b, a); \
         CREATE INDEX rules_text ON rules (\"C d\"); CREATE INDEX rules_text_again ON rules (\"C d\"); \
         CREATE INDEX rules_pattern ON rules (\"C d\" text_pattern_ops); \
         CREATE INDEX rules_c ON rules (\"C d\" COLLATE \"C\"); \
         CREATE TABLE parts (id int, d int, v int, PRIMARY KEY (id, d)) PARTITION BY RANGE (d); \
         CREATE TABLE parts_one PARTITION OF parts FOR VALUES FROM (0) TO (9); \
         CREATE INDEX parts_v ON parts (v); CREATE INDEX parts_one_spare ON parts_one (v)";
    let Some(uri) = uri_or_skip() else { return };
    let database = Database::new(uri, setup);
    let report: Value = serde_json::from_str(&succeed(&[
        "index-advisor",
        &database.uri,
        "--format",
        "json",
    ]))
    .expect("a report in JSON");
    let mut redundant = Vec::new();
    let mut listed = Vec::new();
    for index in report["redundant_indexes"].as_array().expect("a list") {
        let name = index["index_name"].as_str().expect("a name").to_owned();
        if let Some(cover) = index["covering_index"].as_str() {
            redundant.push(format!("{name} -> {cover}"));
        }
        listed.push(name);
    }
    for kept in [
        "target_backs_a_key",
        "identity_backs",
        "rules_deferred",
        "rules_excluded",
        "rules_part",
        "parts_one_pkey",
        "parts_one_v_idx",
    ] {
        assert!(
            !listed.iter().any(|name| name == kept),
            "{kept}: {listed:?}"
        );
    }
    redundant.sort();
    assert_eq!(
        redundant,
        [
            "parts_one_spare -> parts_one_v_idx",
            "rules_gist_spare -> rules_excluded",
            "rules_text_again -> rules_text",
            "target_spare -> target_backs_a_key",
        ]
    );
}

// ---------------------------------------------------------------- query

/// Every result is checked before the first byte, and the refusal says that the
/// SQL has run.
#[test]
fn a_refused_json_result_prints_nothing_and_says_that_the_sql_ran() {
    let Some(schema) = Schema::new("dup", "CREATE TABLE t (id int)") else {
        return;
    };
    let name = &schema.name;
    let statement =
        format!("SELECT 1 AS id; INSERT INTO {name}.t VALUES (1) RETURNING id, id * 2 AS id");
    let refused = run(&["query", &schema.uri, "--format", "json", "-c", &statement]);
    assert_eq!(refused.code, Some(2), "{}", refused.stderr);
    assert_eq!(refused.stdout, "");
    let said: Value = serde_json::from_str(&refused.stderr).expect("one JSON object");
    assert!(
        said["likely_cause"]
            .as_str()
            .is_some_and(|text| text.contains("already sent")),
        "{said}"
    );
    assert_eq!(sql(&schema.uri, &format!("TABLE {name}.t")), "1");
    // Names that differ only in case are different names.
    let kept = rows(&schema.uri, "SELECT 1 AS \"Id\", 2 AS id");
    assert_eq!(kept, [serde_json::json!({"Id": "1", "id": "2"})]);
}

#[test]
fn a_message_from_the_server_never_reaches_standard_output() {
    let Some(uri) = uri_or_skip() else { return };
    let quiet = "SELECT 1 AS a";
    let loud = "DO $$ BEGIN RAISE NOTICE E'first\\nsecond \\x1b[31m'; RAISE WARNING 'third'; END $$; \
                SELECT 1 AS a";
    for format in ["csv", "tsv", "json", "ndjson"] {
        let expected = succeed(&["query", &uri, "--format", format, "-c", quiet]);
        let ran = run(&["query", &uri, "--format", format, "-c", loud]);
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert_eq!(ran.stdout, expected, "{format}");
        for word in ["first", "second", "third"] {
            assert!(ran.stderr.contains(word), "{format}: {}", ran.stderr);
        }
        assert!(!ran.stderr.contains('\u{1b}'), "{format}: {:?}", ran.stderr);
        if format == "json" {
            let status: Value = serde_json::from_str(&ran.stderr).expect("one JSON object");
            assert_eq!(status["notices"].as_array().map(Vec::len), Some(2));
        }
    }
}

// ---------------------------------------------------------------- analytics

#[test]
fn a_parquet_file_exists_only_when_the_buffer_held_every_row() {
    let Some(uri) = uri_or_skip() else { return };
    let folder = tempfile::tempdir().expect("a folder");
    let config = "schema_version = 1\n[query]\nmax-buffered-rows = 3\n";
    for (count, code) in [(0, 0), (3, 0), (4, 9)] {
        let file = folder.path().join(format!("{count}.parquet"));
        let ran = run_with(
            config,
            &[
                "analytics",
                &uri,
                "-c",
                &format!("SELECT g AS n FROM generate_series(1, {count}) g"),
                "--format",
                "parquet",
                "--output",
                file.to_str().expect("a UTF-8 path"),
            ],
        );
        assert_eq!(ran.code, Some(code), "{count} rows: {}", ran.stderr);
        let left = names(folder.path(), &format!("{count}."));
        if code == 0 {
            let bytes = std::fs::read(&file).expect("the file");
            assert!(bytes.starts_with(b"PAR1") && bytes.ends_with(b"PAR1"));
            assert_eq!(left.len(), 1, "{left:?}");
        } else {
            assert!(left.is_empty(), "{left:?}");
        }
    }
}

fn names(folder: &Path, start: &str) -> Vec<String> {
    std::fs::read_dir(folder)
        .expect("a folder")
        .map(|entry| {
            let entry = entry.expect("an entry");
            entry.file_name().to_string_lossy().into_owned()
        })
        .filter(|name| name.starts_with(start))
        .collect()
}

// ---------------------------------------------------------------- maintain

#[test]
fn maintenance_fails_when_only_a_part_of_the_named_table_was_done() {
    let setup = "CREATE TABLE whole (a int) PARTITION BY RANGE (a); \
         CREATE TABLE whole_one PARTITION OF whole FOR VALUES FROM (0) TO (9); \
         CREATE TABLE own (a int)";
    let Some(schema) = Schema::new("part", setup) else {
        return;
    };
    let role = Role::new(&schema.uri);
    sql(
        &schema.uri,
        &format!(
            "GRANT USAGE ON SCHEMA {0} TO {1}; ALTER TABLE {0}.whole OWNER TO {1}; \
             ALTER TABLE {0}.own OWNER TO {1}",
            schema.name, role.name
        ),
    );
    let login = role.login();
    for (table, code) in [("whole", 7), ("own", 0)] {
        for action in ["vacuum", "analyze"] {
            let table = format!("{}.{table}", schema.name);
            let ran = run(&["maintain", &login, action, &table]);
            assert_eq!(ran.code, Some(code), "{action} {table}: {}", ran.stderr);
            assert_eq!(
                ran.stdout.contains("completed"),
                code == 0,
                "{}",
                ran.stdout
            );
        }
    }
}

// ---------------------------------------------------------------- signals

/// Nothing listens at this address, so exit `4` means that the check let the
/// statement through and `2` that it did not.
#[test]
fn production_asks_before_any_spelling_of_a_call_that_ends_a_session() {
    let nowhere = "postgres://someone@127.0.0.1:9/none";
    for (statement, code) in [
        ("SELECT pg_terminate_backend(1)", 2),
        ("SELECT PG_CATALOG.\"pg_terminate_backend\" /* x */ (1)", 2),
        ("WITH x AS (SELECT pg_terminate_backend(1)) TABLE x", 2),
        ("VALUES (pg_terminate_backend(1))", 2),
        ("EXPLAIN ANALYZE SELECT pg_terminate_backend(1)", 2),
        ("SELECT 1; SELECT pg_terminate_backend(1)", 2),
        ("EXPLAIN SELECT pg_terminate_backend(1)", 4),
        ("SELECT pg_cancel_backend(1)", 4),
        ("SELECT 1 /* pg_terminate_backend(1) */", 4),
        ("SELECT pid FROM pg_stat_activity", 4),
    ] {
        for read_only in [&[][..], &["--read-only"]] {
            let mut arguments = vec!["query", nowhere, "--environment", "production"];
            arguments.extend(read_only);
            arguments.extend(["-c", statement]);
            let ran = run(&arguments);
            assert_eq!(ran.code, Some(code), "{statement}: {}", ran.stderr);
        }
    }
}
