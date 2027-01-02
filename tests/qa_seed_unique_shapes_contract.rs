//! QA contract: `ignatius seed` gives every table below its rows, twice, and as a script.
//! 0.1.0-rc.5 filled those marked so, and a later version must not fill them with fewer.
//!
//! These tests need `IGNATIUS_TEST_PG_URI` and skip without it.

#![allow(clippy::print_stderr)]

use std::path::PathBuf;
use std::process::{Command, Output};

const ROWS: usize = 40;

/// A schema of its own, dropped at the end.
struct Live {
    uri: String,
    schema: String,
    root: PathBuf,
}

impl Live {
    fn new(test: &str, sql: &str) -> Option<Self> {
        let uri = match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                return None;
            }
        };
        let schema = format!("qa_unique_{test}_{}", std::process::id());
        let root = std::env::temp_dir().join(&schema);
        std::fs::create_dir_all(&root).expect("temporary folder");
        let live = Self { uri, schema, root };
        live.sql(&format!("CREATE SCHEMA {}", live.schema));
        live.sql(sql);
        Some(live)
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
        command
            .env("IGNATIUS_CONFIG_DIR", &self.root)
            .env("IGNATIUS_DATA_DIR", self.root.join("data"))
            .args(arguments);
        command.output().expect("ignatius runs")
    }

    /// Runs SQL in the schema and returns the last answer as CSV without a header.
    fn sql(&self, sql: &str) -> Vec<String> {
        let sql = format!("SET search_path = {}; {sql}", self.schema);
        let output = self.run(&["query", &self.uri, "--format", "csv", "-c", &sql]);
        assert_eq!(output.status.code(), Some(0), "{sql}: {output:?}");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        text.lines().skip(1).map(str::to_owned).collect()
    }

    fn seed(&self, seed: &str, more: &[&str]) -> Output {
        let rows = ROWS.to_string();
        let mut arguments = vec![
            "seed",
            &self.uri,
            "--schema",
            &self.schema,
            "--rows",
            &rows,
            "--seed",
            seed,
        ];
        arguments.extend(more);
        let output = self.run(&arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        output
    }

    /// Runs a script that `seed` wrote, in one transaction of its own.
    fn load(&self, script: &[u8]) {
        let file = self.root.join("script.sql");
        std::fs::write(&file, script).expect("script is written");
        let output = self.run(&["query", &self.uri, "--file", file.to_str().expect("a path")]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }

    fn counts(&self, tables: &[&str]) -> Vec<(String, usize)> {
        let count = |table: &&str| {
            let rows = self.sql(&format!("SELECT count(*) FROM {table}"));
            ((*table).to_owned(), rows[0].parse().expect("a number"))
        };
        tables.iter().map(count).collect()
    }

    /// Loads the script into empty tables, and then inserts twice. PostgreSQL checks every
    /// key. `rows` says what each run adds.
    fn fills(&self, tables: &[&str], rows: &[[usize; 2]]) {
        for seed in ["42", "7"] {
            let expected = |runs: usize| -> Vec<(String, usize)> {
                let rows = rows.iter().map(|rows| rows[..runs].iter().sum());
                tables
                    .iter()
                    .map(|&table| table.to_owned())
                    .zip(rows)
                    .collect()
            };
            let truncate = format!("TRUNCATE {} CASCADE", tables.join(", "));
            self.sql(&truncate);
            self.load(&self.seed(seed, &[]).stdout);
            assert_eq!(self.counts(tables), expected(1), "script, --seed {seed}");
            self.sql(&truncate);
            for run in 1..=2 {
                self.seed(seed, &["--insert"]);
                assert_eq!(self.counts(tables), expected(run), "--seed {seed}");
            }
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema);
        let _ = self.run(&["query", &self.uri, "-c", &sql]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// An index with a `WHERE` leaves rows out, so its key may repeat in them. 0.1.0-rc.5 filled
/// every one of these tables.
#[test]
fn a_partial_unique_index_on_few_values_costs_no_rows() {
    let Some(live) = Live::new(
        "partial",
        "CREATE TYPE kind AS ENUM ('a', 'b', 'c');
         CREATE TABLE soft (id int PRIMARY KEY, kind kind NOT NULL, gone_at timestamptz);
         CREATE UNIQUE INDEX ON soft (kind) WHERE gone_at IS NULL;
         CREATE TABLE state (id int PRIMARY KEY, kind kind NOT NULL, state text NOT NULL);
         CREATE UNIQUE INDEX ON state (kind) WHERE state = 'live';
         CREATE TABLE status (id int PRIMARY KEY, status varchar(1) NOT NULL);
         CREATE UNIQUE INDEX ON status (status) WHERE status = 'r';
         CREATE TABLE covers (id int PRIMARY KEY, kind kind NOT NULL, note text NOT NULL);
         CREATE UNIQUE INDEX ON covers (kind) INCLUDE (note) WHERE note = 'none';
         CREATE TABLE computed (id int PRIMARY KEY, kind kind NOT NULL, n int NOT NULL,
             below boolean GENERATED ALWAYS AS (n < 0) STORED);
         CREATE UNIQUE INDEX ON computed (kind) WHERE below;",
    ) else {
        return;
    };
    let tables = ["soft", "state", "status", "covers", "computed"];
    live.fills(&tables, &[[ROWS, ROWS]; 5]);
}

/// Where a choice of two decides whether the index takes a row in, a repeated key would
/// stop the whole insert. So the table gets fewer rows, and the notice says so.
#[test]
fn a_partial_unique_index_on_a_flag_keeps_the_insert_whole() {
    let Some(live) = Live::new(
        "flag",
        "CREATE TABLE flag (id int PRIMARY KEY, is_default boolean NOT NULL);
         CREATE UNIQUE INDEX ON flag (is_default) WHERE is_default;
         CREATE TABLE home (id int PRIMARY KEY, owner int NOT NULL, is_default boolean NOT NULL);
         CREATE UNIQUE INDEX ON home (owner) WHERE is_default;",
    ) else {
        return;
    };
    live.fills(&["flag", "home"], &[[2, 0], [ROWS, ROWS]]);
    let notices = stderr(&live.seed("42", &[]));
    assert!(
        notices.contains(".flag gets 2 of 40 rows, because seed finds no other value"),
        "{notices}"
    );
}

/// The strictest of several indexes on one column decides, whatever their names are.
#[test]
fn a_partial_index_does_not_hide_a_full_one_on_the_same_column() {
    let Some(live) = Live::new(
        "twice",
        "CREATE TYPE kind AS ENUM ('a', 'b', 'c');
         CREATE TABLE twice (id int PRIMARY KEY, kind kind NOT NULL, code text NOT NULL);
         CREATE UNIQUE INDEX a_part ON twice (kind) WHERE code = 'none';
         CREATE UNIQUE INDEX b_full ON twice (kind);",
    ) else {
        return;
    };
    live.fills(&["twice"], &[[3, 0]]);
}

/// PostgreSQL has no operator between a domain over an enum and the enum. 0.1.0-rc.5 did
/// not look the keys up, and filled such a table.
#[test]
fn keys_over_domains_are_looked_up() {
    let Some(live) = Live::new(
        "domains",
        "CREATE TYPE \"Kind\" AS ENUM ('a', 'b''b', 'C c');
         CREATE DOMAIN kind_d AS \"Kind\";
         CREATE DOMAIN code_d AS varchar(5) NOT NULL;
         CREATE DOMAIN id_d AS uuid;
         CREATE DOMAIN price_d AS numeric(6,1) CHECK (VALUE > 0);
         CREATE TABLE \"Sort\" (id id_d PRIMARY KEY, \"Kind\" kind_d NOT NULL, n int NOT NULL,
             price price_d NOT NULL UNIQUE, UNIQUE (\"Kind\", n));
         CREATE TABLE label (code code_d PRIMARY KEY, sort id_d NOT NULL UNIQUE
             REFERENCES \"Sort\" (id));",
    ) else {
        return;
    };
    live.fills(&["\"Sort\"", "label"], &[[ROWS, ROWS]; 2]);
}

/// A unique generated column repeats when the columns repeat that it is made of.
#[test]
fn a_unique_generated_column_gets_another_source() {
    let Some(live) = Live::new(
        "generated",
        "CREATE TABLE usr (id uuid PRIMARY KEY, email varchar(30) NOT NULL,
             email_key text GENERATED ALWAYS AS (lower(email)) STORED UNIQUE);
         CREATE TABLE tag (id int PRIMARY KEY, word text NOT NULL,
             slug text GENERATED ALWAYS AS (word || '-x') STORED);
         CREATE UNIQUE INDEX ON tag (upper(slug));
         CREATE TABLE pair (id int PRIMARY KEY, yes boolean NOT NULL,
             twice int GENERATED ALWAYS AS (id * 2) STORED, UNIQUE (yes, twice));",
    ) else {
        return;
    };
    live.fills(&["usr", "tag", "pair"], &[[ROWS, ROWS]; 3]);
}

/// Shapes of ordinary schemas, all in one run: short and blank-padded text, numbers that
/// round, dates, shared and quoted columns, partitions, identity and parents by other keys.
#[test]
fn ordinary_keys_of_every_type_are_filled() {
    let Some(live) = Live::new(
        "ordinary",
        "CREATE TYPE kind AS ENUM ('a', 'b', 'c');
         CREATE TABLE code2 (code varchar(2) PRIMARY KEY, note char(3) NOT NULL UNIQUE);
         CREATE TABLE measure (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
             whole numeric(4,0) NOT NULL UNIQUE, fine numeric(6,3) NOT NULL UNIQUE,
             rough real NOT NULL UNIQUE, cash money NOT NULL UNIQUE, small smallint UNIQUE);
         CREATE TABLE day (day date PRIMARY KEY, at timestamp(0) NOT NULL UNIQUE);
         CREATE TABLE shared (a int NOT NULL, b varchar(3) NOT NULL, c date NOT NULL,
             d boolean NOT NULL, PRIMARY KEY (a, b), UNIQUE (b, c), UNIQUE (c, d, a), UNIQUE (a));
         CREATE TABLE \"My \"\"T\"\" é\" (\"Id É\" uuid PRIMARY KEY, \"select\" boolean NOT NULL,
             \"E Mail\" varchar(30) NOT NULL UNIQUE, UNIQUE (\"select\", \"E Mail\"));
         CREATE TABLE mail (id int PRIMARY KEY REFERENCES measure (id),
             mail text NOT NULL REFERENCES \"My \"\"T\"\" é\" (\"E Mail\"), UNIQUE (mail));
         CREATE TABLE part (id uuid, at date, name text NOT NULL, PRIMARY KEY (id, at),
             UNIQUE (name, at)) PARTITION BY RANGE (at);
         CREATE TABLE part_1 PARTITION OF part FOR VALUES FROM ('2024-01-01') TO ('2025-06-01');
         CREATE TABLE part_2 PARTITION OF part DEFAULT;
         CREATE TABLE tree (id text PRIMARY KEY, up text REFERENCES tree, name text UNIQUE);
         CREATE TABLE late (id int PRIMARY KEY, n int UNIQUE DEFERRABLE INITIALLY DEFERRED,
             kind kind NOT NULL, word text NOT NULL, UNIQUE (kind, word));
         CREATE UNIQUE INDEX ON late (lower(word), kind) INCLUDE (n);",
    ) else {
        return;
    };
    let tables = [
        "code2",
        "measure",
        "day",
        "shared",
        "\"My \"\"T\"\" é\"",
        "mail",
        "part",
        "tree",
        "late",
    ];
    live.fills(&tables, &[[ROWS, ROWS]; 9]);
}

/// The second run finds no new parent, so the child cannot be filled. The notice that says
/// why comes before the error, and no row stays.
#[test]
fn a_parent_without_new_rows_is_named_before_the_insert_fails() {
    let Some(live) = Live::new(
        "used_up",
        "CREATE TYPE kind AS ENUM ('a', 'b', 'c');
         CREATE TABLE sort (kind kind PRIMARY KEY);
         CREATE TABLE item (id uuid PRIMARY KEY, kind kind NOT NULL UNIQUE REFERENCES sort);",
    ) else {
        return;
    };
    live.seed("42", &["--insert"]);
    let again = live.run(&["seed", &live.uri, "--schema", &live.schema, "--insert"]);
    let notices = stderr(&again);
    assert_eq!(again.status.code(), Some(7), "{notices}");
    assert!(notices.contains(".sort gets 0 of 10 rows"), "{notices}");
    let rows = [("sort".to_owned(), 3), ("item".to_owned(), 3)];
    assert_eq!(live.counts(&["sort", "item"]), rows);
}

/// 0.1.0-rc.5 needed no SELECT for keys that are no numbers.
#[test]
fn a_role_that_may_only_insert_fills_a_table_and_learns_what_was_not_checked() {
    let Some(live) = Live::new(
        "insert_only",
        "CREATE TABLE item (id uuid PRIMARY KEY, code text NOT NULL UNIQUE);",
    ) else {
        return;
    };
    let (schema, role) = (&live.schema, format!("{}_r", live.schema));
    live.sql(&format!(
        "CREATE ROLE {role} LOGIN PASSWORD '{role}'; GRANT USAGE ON SCHEMA {schema} TO {role};
         GRANT INSERT ON item TO {role}"
    ));
    let (_, address) = live.uri.rsplit_once('@').expect("a user in the address");
    let limited = format!("postgres://{role}:{role}@{address}");
    let insert = || live.run(&["seed", &limited, "--schema", schema, "--insert"]);
    let (first, second) = (insert(), insert());
    let left = live.counts(&["item"]);
    live.sql(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
    for output in [&first, &second] {
        assert!(
            stderr(output).contains(".item cannot be read by this role"),
            "{output:?}"
        );
    }
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    // The same rows again: PostgreSQL refuses them, and nothing of them stays.
    assert_eq!(second.status.code(), Some(7), "{second:?}");
    assert_eq!(left, [("item".to_owned(), 10)]);
}
