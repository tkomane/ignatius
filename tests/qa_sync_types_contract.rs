//! QA contract for `ignatius sync`: a type that is made of something else on the
//! other side is not the same type.
//!
//! The test makes two databases of its own on the server that
//! `IGNATIUS_TEST_PG_URI` names.

#![allow(clippy::print_stderr)]

use std::path::Path;
use std::process::{Command, Output, Stdio};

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

/// What a type is made of can differ on the two sides although its name does not,
/// and binary COPY then stores other values.
#[test]
fn a_type_that_is_made_of_something_else_is_refused() {
    let Some(pair) = Pair::new("types") else {
        return;
    };
    let cases = [
        (
            "a domain over a domain",
            "CREATE DOMAIN inner_d AS int4; CREATE DOMAIN outer_d AS inner_d; \
             CREATE TABLE t (v outer_d); INSERT INTO t VALUES (1)",
            "CREATE DOMAIN inner_d AS float4; CREATE DOMAIN outer_d AS inner_d; \
             CREATE TABLE t (v outer_d)",
        ),
        (
            "an array of a domain",
            "CREATE DOMAIN d AS int4; CREATE TABLE t (v d[]); INSERT INTO t VALUES ('{7}')",
            "CREATE DOMAIN d AS float4; CREATE TABLE t (v d[])",
        ),
        (
            "a composite type with its fields swapped",
            "CREATE TYPE p AS (x int, y int); CREATE TABLE t (v p); INSERT INTO t VALUES ('(1,2)')",
            "CREATE TYPE p AS (y int, x int); CREATE TABLE t (v p)",
        ),
        (
            "a range over another type",
            "CREATE TYPE r AS RANGE (SUBTYPE = int4); CREATE TABLE t (v r); INSERT INTO t VALUES ('[1,5)')",
            "CREATE TYPE r AS RANGE (SUBTYPE = float4); CREATE TABLE t (v r)",
        ),
        (
            "an object id inside a composite type",
            "CREATE TABLE named (); CREATE TYPE c AS (r regclass); CREATE TABLE t (v c); \
             INSERT INTO t VALUES (ROW('named'::regclass))",
            "CREATE TYPE c AS (r regclass); CREATE TABLE t (v c)",
        ),
    ];
    let mut wrong = Vec::new();
    for (label, source, destination) in cases {
        for (uri, create) in [(&pair.source, source), (&pair.destination, destination)] {
            pair.sql(
                uri,
                &format!("DROP SCHEMA public CASCADE; CREATE SCHEMA public; {create}"),
            );
        }
        let done = pair.sync(&["--table", "t"]).output().expect("run");
        if code(&done) != 2 {
            wrong.push(format!(
                "{label}: exit {}, {} became {}",
                code(&done),
                pair.rows(&pair.source, "SELECT v FROM t"),
                pair.rows(&pair.destination, "SELECT v FROM t")
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two servers describe the same type in different words: an identifier needs quotes
/// on one version and not on the other, and an array belongs to its extension on
/// PostgreSQL 18 and not on 14. One server can be made to answer in both ways.
#[test]
fn the_same_type_described_in_other_words_is_copied() {
    let Some(pair) = Pair::new("words") else {
        return;
    };
    let types = "CREATE TYPE p AS (a int, gone text, \"B b\" numeric(6,2)); \
         ALTER TYPE p DROP ATTRIBUTE gone; \
         CREATE DOMAIN d AS p; CREATE TYPE r AS RANGE (SUBTYPE = p); \
         CREATE TABLE t (v p, w p[], x d[], y r, z citext[])";
    for (uri, schema) in [(&pair.source, "public"), (&pair.destination, "elsewhere")] {
        pair.sql(uri, "CREATE SCHEMA elsewhere");
        pair.sql(uri, &format!("CREATE EXTENSION citext SCHEMA {schema}"));
        pair.sql(
            uri,
            &format!("SET search_path = public, elsewhere; {types}"),
        );
    }
    let [_, destination] = &pair.names;
    pair.sql(
        &pair.admin,
        &format!("ALTER DATABASE {destination} SET quote_all_identifiers = on"),
    );
    pair.sql(
        &pair.destination,
        "DELETE FROM pg_depend WHERE classid = 'pg_type'::regclass AND deptype = 'e' \
         AND objid = 'elsewhere.citext[]'::regtype",
    );
    pair.sql(
        &pair.source,
        "INSERT INTO t VALUES (ROW(1, 2.5), ARRAY[ROW(3, 4.25)::p], ARRAY[ROW(5, 6)::d], \
         r(ROW(1, 1)::p, ROW(2, 2)::p), '{A,b}')",
    );
    let done = pair.sync(&["--table", "t"]).output().expect("run");
    assert_eq!(code(&done), 0, "{}", stderr(&done));
    let rows = pair.rows(&pair.source, "SELECT t::text FROM t");
    assert!(rows.contains("4.25"), "{rows}");
    assert_eq!(rows, pair.rows(&pair.destination, "SELECT t::text FROM t"));
}

/// `int2vector` has elements and is no array of them: it counts from zero.
#[test]
fn a_type_that_only_looks_like_an_array_is_not_one() {
    let Some(pair) = Pair::new("vector") else {
        return;
    };
    pair.sql(&pair.source, "CREATE TABLE t (v int2vector)");
    pair.sql(&pair.destination, "CREATE TABLE t (v int2[])");
    let done = pair.sync(&["--table", "t"]).output().expect("run");
    assert_eq!(code(&done), 2, "{}", stderr(&done));
}

/// The time to describe the columns must not grow with their square. The limit is
/// some fifty times what the check needs.
#[test]
fn a_schema_with_many_columns_is_described_in_time() {
    let Some(pair) = Pair::new("many") else {
        return;
    };
    for (uri, name) in [&pair.source, &pair.destination]
        .into_iter()
        .zip(&pair.names)
    {
        pair.sql(
            uri,
            "DO $$ BEGIN FOR n IN 1..700 LOOP EXECUTE format('CREATE TABLE t%s (%s)', n, \
             (SELECT string_agg('c' || c || ' int', ',') FROM generate_series(1, 30) c)); \
             END LOOP; END $$",
        );
        pair.sql(
            &pair.admin,
            &format!("ALTER DATABASE {name} SET statement_timeout = '15s'"),
        );
    }
    let done = pair
        .sync(&["--schema", "public", "--dry-run"])
        .output()
        .expect("run");
    assert_eq!(code(&done), 0, "{}", stderr(&done));
}
