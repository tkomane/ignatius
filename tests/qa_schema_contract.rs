//! QA contract for `diff`, `ddl` and `migrate`: what they do to a database that
//! holds rows, and what they say about it.
//!
//! Every test makes databases of its own on the server that
//! `IGNATIUS_TEST_PG_URI` names.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

fn ignatius(args: &[&str]) -> Command {
    let state = std::env::temp_dir().join(format!("ignatius-qa-schema-{}", std::process::id()));
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", &state)
        .env("IGNATIUS_DATA_DIR", state.join("data"))
        .env_remove("IGNATIUS_LOG")
        .stdin(Stdio::null())
        .args(args);
    command
}

fn run(args: &[&str]) -> Output {
    ignatius(args).output().expect("run ignatius")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n")
}

/// The words of `text` with one space between them, so that no line break counts.
fn words(text: &str) -> String {
    text.replace("\n--", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A database that is dropped when the test ends.
struct Database {
    server: String,
    name: String,
    uri: String,
}

impl Database {
    /// `None` with a word about the skip when there is no server.
    fn new(sql: &str) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let Some(server) = std::env::var("IGNATIUS_TEST_PG_URI")
            .ok()
            .filter(|uri| !uri.is_empty())
        else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        };
        let name = format!(
            "ignatius_qa_schema_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let (address, query) = server.split_once('?').unwrap_or((&server, ""));
        let (address, _) = address.rsplit_once('/').expect("a URI with a database");
        let uri = format!("{address}/{name}?{query}");
        let created = run(&["query", &server, "-c", &format!("CREATE DATABASE {name}")]);
        assert_eq!(created.status.code(), Some(0), "{}", stderr(&created));
        let database = Self { server, name, uri };
        if !sql.is_empty() {
            database.sql(sql);
        }
        Some(database)
    }

    fn try_sql(&self, sql: &str) -> Output {
        // The space keeps a script that opens with a comment from reading as an option.
        let text = format!(" {sql}");
        run(&[
            "query",
            &self.uri,
            "--format",
            "csv",
            "--no-header",
            "-c",
            &text,
        ])
    }

    #[track_caller]
    fn sql(&self, sql: &str) -> String {
        let output = self.try_sql(sql);
        assert_eq!(output.status.code(), Some(0), "{sql}\n{}", stderr(&output));
        stdout(&output).trim().to_owned()
    }

    #[track_caller]
    fn diff(&self, target: &Self, format: &str) -> String {
        let output = run(&[
            "diff",
            &self.uri,
            "--target2",
            &target.uri,
            "--format",
            format,
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        stdout(&output)
    }

    /// Runs `migrate apply` on files that are numbered in the order given.
    fn migrate(&self, files: &[&str]) -> Output {
        let directory = tempfile::tempdir().expect("temp dir");
        for (index, sql) in files.iter().enumerate() {
            let path = directory.path().join(format!("{:03}_file.sql", index + 1));
            std::fs::write(path, sql).expect("write migration");
        }
        ignatius(&["migrate", "apply", &self.uri, "--dir"])
            .arg(directory.path())
            .output()
            .expect("run ignatius")
    }

    fn applied(&self) -> String {
        self.sql(
            "SELECT coalesce(string_agg(version, ' ' ORDER BY version), '') \
             FROM ignatius_schema_migrations",
        )
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        run(&[
            "query",
            &self.server,
            "-c",
            &format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name),
        ]);
    }
}

/// `USING a::varchar(3)` cuts a value off without a word. The same change without
/// a cast is an error.
#[test]
fn a_shorter_type_does_not_cut_values_off() {
    let Some(source) = Database::new(
        "CREATE TABLE t (a varchar(10), b text, c varchar(9)[], d bit(4), n int); \
         INSERT INTO t VALUES ('abcdefgh', 'abcdefgh', '{abcdefgh}', '1010', 7)",
    ) else {
        return;
    };
    for (column, shorter) in [
        ("a", "varchar(3)"),
        ("b", "char(3)"),
        ("c", "varchar(3)[]"),
        ("d", "bit(2)"),
    ] {
        let target = Database::new(
            "CREATE TABLE t (a varchar(10), b text, c varchar(9)[], d bit(4), n int)",
        )
        .expect("server");
        target.sql(&format!("ALTER TABLE t ALTER {column} TYPE {shorter}"));
        let before = source.sql("SELECT * FROM t");
        let done = source.try_sql(&source.diff(&target, "sql"));
        assert_eq!(done.status.code(), Some(7), "{column}: {}", stdout(&done));
        assert_eq!(source.sql("SELECT * FROM t"), before, "{column}");
    }

    // Where PostgreSQL needs the cast, the script says what it can do.
    let target = Database::new(
        "CREATE TABLE t (a int, b varchar(20), c varchar(9)[], d bit(4), n varchar(2))",
    )
    .expect("server");
    source.sql("UPDATE t SET a = '12'");
    let script = source.diff(&target, "sql");
    assert!(
        words(&script).contains(
            "The values of t.a are cast from character varying(10) to integer, \
             which can shorten or round them"
        ),
        "{script}"
    );
    source.sql(&script);
    assert_eq!(source.sql("SELECT a, b, n FROM t"), "12,abcdefgh,7");
    assert!(source.diff(&target, "sql").contains("No differences in"));
}

/// A number or a time loses digits without a word when its type keeps fewer of
/// them. The script names each such column, and only those.
#[test]
fn a_type_that_rounds_values_is_announced() {
    // The column's type, a value, the new type, and whether the value changes.
    let changes = [
        ("numeric(10,2)", "1.55", "numeric(5,0)", true),
        ("numeric", "1.55", "numeric(5,1)", true),
        ("numeric(10,2)[]", "{1.55,NULL}", "numeric(5,1)[]", true),
        ("numeric(5,1)", "1.5", "numeric(10,1)", false),
        ("numeric(10,2)", "1.55", "numeric(5,2)", false),
        ("timestamp", "2026-12-24 10:00:00.75", "timestamp(0)", true),
        (
            "timestamptz(3)",
            "2026-12-24 10:00:00.75+00",
            "timestamptz(0)",
            true,
        ),
        (
            "timestamptz(3)",
            "2026-12-24 10:00:00.75+00",
            "timestamp(3)",
            true,
        ),
        ("timestamp(0)", "2026-12-24 10:00:00", "timestamp(3)", false),
        ("time(3)[]", "{10:00:00.75}", "time(0)[]", true),
        (
            "time(3) with time zone",
            "10:00:00.75+02",
            "time(0) with time zone",
            true,
        ),
        ("interval", "1 day 00:00:01.75", "interval(0)", true),
        ("interval second(3)", "1.755", "interval second(2)", true),
        (
            "interval second(3)[]",
            "{1.755}",
            "interval second(0)[]",
            true,
        ),
        ("interval", "1 day 02:00", "interval day", true),
        ("interval second(0)", "2", "interval second(3)", false),
        ("varchar(5)", "abc", "varchar(9)", false),
    ];
    let columns = |types: Vec<&str>| {
        let columns: Vec<String> = types
            .iter()
            .enumerate()
            .map(|(at, data_type)| format!("c{at} {data_type}"))
            .collect();
        format!("CREATE TABLE t ({})", columns.join(", "))
    };
    let Some(source) = Database::new(&columns(changes.map(|c| c.0).to_vec())) else {
        return;
    };
    let target = Database::new(&columns(changes.map(|c| c.2).to_vec())).expect("server");
    let values = changes.map(|c| format!("'{}'", c.1)).join(", ");
    source.sql(&format!("INSERT INTO t VALUES ({values})"));
    let read = |at: usize| source.sql(&format!("SELECT c{at}::text FROM t"));
    let before: Vec<String> = (0..changes.len()).map(read).collect();

    let script = source.diff(&target, "sql");
    source.sql(&script);
    assert!(source.diff(&target, "sql").contains("No differences in"));
    let said = words(&script);
    for (at, (old, _, new, changed)) in changes.into_iter().enumerate() {
        assert_eq!(read(at) != before[at], changed, "c{at}: {old} to {new}");
        let announced = said.contains(&format!("The values of t.c{at} "));
        assert_eq!(announced, changed, "c{at}: {old} to {new}\n{script}");
    }
}

/// Dropping a partitioned table drops its partitions, also those in another schema,
/// and no `CASCADE` is needed for it.
#[test]
fn partitions_that_go_with_a_dropped_table_are_named() {
    let Some(source) = Database::new(
        "CREATE SCHEMA archive; CREATE TABLE log (day date) PARTITION BY RANGE (day); \
         CREATE TABLE archive.\"Old Log\" PARTITION OF log FOR VALUES FROM (MINVALUE) TO ('2026-01-01') \
             PARTITION BY RANGE (day); \
         CREATE TABLE archive.deep PARTITION OF archive.\"Old Log\" DEFAULT; \
         CREATE TABLE log_rest PARTITION OF log DEFAULT; \
         CREATE TABLE kept (day date) PARTITION BY RANGE (day); \
         CREATE TABLE kept_rest PARTITION OF kept DEFAULT",
    ) else {
        return;
    };
    let target = Database::new(
        "CREATE TABLE kept (day date) PARTITION BY RANGE (day); \
         CREATE TABLE kept_rest PARTITION OF kept DEFAULT",
    )
    .expect("server");
    let named = "Partitions that are dropped with their table, rows included: \
                 archive.\"Old Log\", archive.deep, log_rest.";
    for format in ["sql", "tree"] {
        let text = source.diff(&target, format);
        assert!(words(&text).contains(named), "{text}");
    }
    let json: serde_json::Value =
        serde_json::from_str(&source.diff(&target, "json")).expect("JSON");
    assert_eq!(
        json["dropped_partitions"],
        serde_json::json!(["archive.\"Old Log\"", "archive.deep", "log_rest"])
    );
    source.sql(&source.diff(&target, "sql"));
    assert!(source.diff(&target, "sql").contains("No differences in"));
}

/// Changes that PostgreSQL only makes in one order.
#[test]
fn a_script_runs_where_one_change_has_to_wait_for_another() {
    let cases = [
        (
            "a generated column goes with the column it uses",
            "CREATE TABLE t (k int, a int, g int GENERATED ALWAYS AS (a * 2) STORED)",
            "INSERT INTO t VALUES (1, 2)",
            "CREATE TABLE t (k int)",
        ),
        (
            "a column stops being generated and the one it used goes",
            "CREATE TABLE t (a int, k int GENERATED ALWAYS AS (a * 2) STORED)",
            "INSERT INTO t VALUES (2)",
            "CREATE TABLE t (k int)",
        ),
        (
            "both ends of a foreign key change their type",
            "CREATE TABLE p (k int PRIMARY KEY); CREATE TABLE t (k int REFERENCES p)",
            "INSERT INTO p VALUES (4); INSERT INTO t VALUES (4)",
            "CREATE TABLE p (k text PRIMARY KEY); CREATE TABLE t (k text REFERENCES p)",
        ),
        (
            "a new generated column uses a column whose type changes",
            "CREATE TABLE t (k int, a int)",
            "INSERT INTO t VALUES (4, 5)",
            "CREATE TABLE t (k int, a bigint, g bigint GENERATED ALWAYS AS (a * 2) STORED)",
        ),
        (
            "a column becomes generated and one that used it goes",
            "CREATE TABLE t (k int, a int, g int GENERATED ALWAYS AS (a * 2) STORED)",
            "INSERT INTO t VALUES (4, 5)",
            "CREATE TABLE t (k int, a int GENERATED ALWAYS AS (k * 2) STORED)",
        ),
        (
            "a generated column and the one it used change places",
            "CREATE TABLE t (k int, a int, g int GENERATED ALWAYS AS (a * 2) STORED)",
            "INSERT INTO t VALUES (4, 5)",
            "CREATE TABLE t (k int, a int GENERATED ALWAYS AS (g * 2) STORED, g int)",
        ),
        (
            "a table goes with its foreign key, and so does the key it needs",
            "CREATE TABLE t (k int PRIMARY KEY); CREATE TABLE u (k int REFERENCES t)",
            "INSERT INTO t VALUES (4); INSERT INTO u VALUES (4)",
            "CREATE TABLE t (k int NOT NULL)",
        ),
    ];
    for (label, old, rows, new) in cases {
        let Some(source) = Database::new(old) else {
            return;
        };
        source.sql(rows);
        let kept = source.sql("SELECT k FROM t");
        let target = Database::new(new).expect("server");
        let script = source.diff(&target, "sql");
        let done = source.try_sql(&script);
        assert_eq!(
            done.status.code(),
            Some(0),
            "{label}: {}\n{script}",
            stderr(&done)
        );
        let again = source.diff(&target, "sql");
        assert!(again.contains("No differences in"), "{label}: {again}");
        assert_eq!(source.sql("SELECT k FROM t"), kept, "{label}");
    }
}

/// "No differences" may only be said beside the name of whatever does differ.
#[test]
fn a_difference_that_is_not_compared_is_on_the_list() {
    let Some(source) = Database::new("CREATE TABLE t (a int); CREATE INDEX i ON t (a)") else {
        return;
    };
    for (change, listed) in [
        ("ALTER TABLE t SET UNLOGGED", "UNLOGGED"),
        ("ALTER TABLE t CLUSTER ON i", "CLUSTER"),
        ("ALTER TABLE t REPLICA IDENTITY FULL", "replica identity"),
        ("CREATE COLLATION c FROM \"C\"", "collations"),
        (
            "CREATE OPERATOR === (LEFTARG = int, RIGHTARG = int, FUNCTION = int4eq)",
            "operators",
        ),
        (
            "CREATE TEXT SEARCH CONFIGURATION ts (COPY = simple)",
            "text search objects",
        ),
    ] {
        let target =
            Database::new("CREATE TABLE t (a int); CREATE INDEX i ON t (a)").expect("server");
        target.sql(change);
        let text = words(&source.diff(&target, "sql"));
        assert!(text.contains("No differences in"), "{change}: {text}");
        let (_, not_compared) = text.split_once("Not compared:").expect("the list");
        assert!(not_compared.contains(listed), "{change}: {not_compared}");
    }
}

#[test]
fn ddl_names_the_index_that_cluster_uses_and_own_names_of_not_null() {
    let Some(source) = Database::new(
        "CREATE TABLE t (a int CONSTRAINT my_name NOT NULL, b int NOT NULL); \
         CREATE INDEX i ON t (a); ALTER TABLE t CLUSTER ON i; CREATE TABLE plain (id int PRIMARY KEY)",
    ) else {
        return;
    };
    let output = run(&["ddl", &source.uri, "--schema", "public"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let notes = stderr(&output);
    assert!(
        notes.contains("the index that CLUSTER uses of table public.t"),
        "{notes}"
    );
    // Such a constraint has a name of its own from PostgreSQL 18 on.
    let has_names = source.sql("SELECT current_setting('server_version_num')::int >= 180000");
    assert_eq!(
        notes.contains("names of NOT NULL constraints of table public.t"),
        has_names.starts_with('t'),
        "{notes}"
    );
    assert!(!notes.contains("public.plain"), "{notes}");
}

/// The files are read for `COMMIT` before the run, and here that reading is wrong:
/// `case` is a column label, so the function ends earlier than it seems to. The
/// question to the server after each file is what is left.
#[test]
fn a_transaction_end_that_the_reading_misses_is_found_on_the_server() {
    let hidden = "CREATE FUNCTION f() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1 case; END; \n";
    for (end, kept) in [
        ("ABORT;", "f"),
        ("ROLLBACK; BEGIN;", "f"),
        ("COMMIT; BEGIN;", "t"),
        ("COMMIT AND CHAIN;", "t"),
    ] {
        let Some(database) = Database::new("") else {
            return;
        };
        let file = format!("{hidden}CREATE TABLE half (i int); {end}");
        let done = database.migrate(&["CREATE TABLE one (i int)", &file, "CREATE TABLE three ()"]);
        assert_eq!(done.status.code(), Some(7), "{end}: {}", stdout(&done));
        let message = words(&stderr(&done));
        assert!(
            message.contains("migration 002 ended the transaction it ran in and was not recorded"),
            "{end}: {message}"
        );
        assert!(message.contains("already committed 001"), "{message}");
        assert_eq!(database.applied(), "001", "{end}");
        assert_eq!(
            database.sql("SELECT to_regclass('half') IS NOT NULL")[..1],
            *kept,
            "{end}"
        );
        assert!(
            database
                .sql("SELECT to_regclass('three') IS NULL")
                .starts_with('t'),
            "{end}"
        );
    }
}

/// None of these can work inside the transaction of the runner. Each has to end the
/// run, and none may hang, leave a part behind or be recorded.
#[test]
fn a_file_that_cannot_run_in_a_transaction_leaves_nothing() {
    for file in [
        "CREATE TABLE half (i int); COPY half FROM stdin;",
        "CREATE TABLE half (i int); COPY half FROM stdin;\n1\n\\.\n",
        "CREATE TABLE half (i int); COPY half TO stdout;",
        "CREATE TABLE half (i int); CREATE INDEX CONCURRENTLY x ON half (i);",
        "CREATE TABLE half (i int); DO $$ BEGIN COMMIT; END $$;",
        "CREATE PROCEDURE p() LANGUAGE plpgsql AS $$ BEGIN CREATE TABLE half (i int); COMMIT; END $$; CALL p();",
        "CREATE TABLE half (i int); SET TRANSACTION READ ONLY;",
        "CREATE TABLE half (i int); DROP TABLE ignatius_schema_migrations;",
    ] {
        let Some(database) = Database::new("") else {
            return;
        };
        let done = database.migrate(&["CREATE TABLE one (i int)", file, "CREATE TABLE three ()"]);
        assert_eq!(done.status.code(), Some(7), "{file}: {}", stdout(&done));
        assert!(
            words(&stderr(&done)).contains("already committed 001"),
            "{file}: {}",
            stderr(&done)
        );
        assert_eq!(database.applied(), "001", "{file}");
        assert_eq!(
            database.sql("SELECT coalesce(to_regclass('half'), to_regclass('three')) IS NULL")[..1],
            *"t",
            "{file}"
        );
    }
}

/// The plan is SQL to read and to run, also after a file that ends in a comment.
#[test]
fn a_dry_run_ends_every_statement_outside_a_comment() {
    let Some(database) = Database::new("") else {
        return;
    };
    let directory = tempfile::tempdir().expect("temp dir");
    for (name, sql) in [
        ("001_a.sql", "CREATE TABLE one (i int) -- the first"),
        ("002_b.sql", "CREATE TABLE two (i int)"),
    ] {
        std::fs::write(directory.path().join(name), sql).expect("write migration");
    }
    let plan = ignatius(&["migrate", "apply", &database.uri, "--dry-run", "--dir"])
        .arg(directory.path())
        .output()
        .expect("run ignatius");
    assert_eq!(plan.status.code(), Some(0), "{}", stderr(&plan));
    database.sql(&stdout(&plan));
    assert_eq!(
        database.sql("SELECT count(*) FROM pg_class WHERE relname IN ('one', 'two')"),
        "2"
    );
}
