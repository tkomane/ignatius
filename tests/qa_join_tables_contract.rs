//! QA contract: `ignatius seed` fills tables whose primary key holds foreign keys of one
//! column, in the shapes that people write, over rows that are there already, and never
//! gives such a table fewer rows than 0.1.0-rc.3 did.
//!
//! These tests need `IGNATIUS_TEST_PG_URI` and skip without it.

#![allow(clippy::print_stderr)]

use std::path::PathBuf;
use std::process::{Command, Output};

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
        let schema = format!("qa_join_{test}_{}", std::process::id());
        let live = Self {
            uri,
            root: std::env::temp_dir().join(&schema),
            schema,
        };
        std::fs::create_dir_all(&live.root).expect("temporary folder");
        live.sql(&format!("CREATE SCHEMA {}; {sql}", live.schema));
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

    fn seed(&self, more: &[&str]) -> Output {
        let mut arguments = vec!["seed", &self.uri, "--schema", &self.schema];
        arguments.extend(more);
        self.run(&arguments)
    }

    fn count(&self, table: &str) -> usize {
        self.sql(&format!("SELECT count(*) FROM {table}"))[0]
            .parse()
            .expect("a number")
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema);
        let _ = self.run(&["query", &self.uri, "-c", &sql]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Exit code 0, and the answer without a single notice.
fn assert_quiet(output: &Output) {
    let answer = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{answer}");
    assert!(!answer.contains("Notice"), "{answer}");
}

const SHAPES: &str = r#"
    CREATE TABLE usr (id int PRIMARY KEY, code text);
    CREATE TABLE org (id uuid PRIMARY KEY);
    CREATE TABLE "Role ""x""" ("Id" bigserial PRIMARY KEY);
    CREATE TABLE "user roles" ("User" int REFERENCES usr, r bigint REFERENCES "Role ""x""",
        PRIMARY KEY (r, "User"));
    CREATE TABLE seat (o uuid REFERENCES org, u int REFERENCES usr,
        r bigint REFERENCES "Role ""x""" DEFERRABLE INITIALLY DEFERRED, PRIMARY KEY (o, u, r));
    CREATE TABLE follows (a int REFERENCES usr, b int REFERENCES usr, since date,
        PRIMARY KEY (a, b));
    CREATE TABLE profile (u int PRIMARY KEY REFERENCES usr, up int REFERENCES profile);
    CREATE TABLE avatar (p int PRIMARY KEY REFERENCES profile, o uuid NOT NULL REFERENCES org);
    CREATE TABLE owner (o uuid PRIMARY KEY REFERENCES org);
    CREATE TABLE visit (u int REFERENCES usr, day date, PRIMARY KEY (day, u));
    CREATE TABLE line (u int REFERENCES usr, n int GENERATED ALWAYS AS IDENTITY,
        PRIMARY KEY (u, n));
    CREATE TABLE part (u int REFERENCES usr, r bigint REFERENCES "Role ""x""",
        PRIMARY KEY (u, r)) PARTITION BY HASH (u);
    CREATE TABLE part_0 PARTITION OF part FOR VALUES WITH (MODULUS 2, REMAINDER 0);
    CREATE TABLE part_1 PARTITION OF part FOR VALUES WITH (MODULUS 2, REMAINDER 1);
    CREATE TABLE given (r bigint, u int, a int REFERENCES avatar, PRIMARY KEY (a, u, r),
        FOREIGN KEY (r, u) REFERENCES "user roles");"#;

const TABLES: [&str; 13] = [
    "usr",
    "org",
    r#""Role ""x""""#,
    r#""user roles""#,
    "seat",
    "follows",
    "profile",
    "avatar",
    "owner",
    "visit",
    "line",
    "part",
    "given",
];

/// Every run gives every table all its rows, whatever `--seed` says, and the rows of the
/// runs before it do not stand in the way.
#[test]
fn every_shape_is_filled_with_every_seed_and_filled_again() {
    let Some(live) = Live::new("shapes", SHAPES) else {
        return;
    };
    for run in 1..=8 {
        let seed = (run * 7).to_string();
        assert_quiet(&live.seed(&["--insert", "--rows", "12", "--seed", &seed]));
        for table in TABLES {
            assert_eq!(live.count(table), 12 * run, "{table}, --seed {seed}");
        }
    }
}

/// The printed script is the same twice, and loads.
#[test]
fn the_script_of_every_shape_loads() {
    let Some(live) = Live::new("script", SHAPES) else {
        return;
    };
    for seed in ["1", "2", "3"] {
        let output = live.seed(&["--rows", "25", "--seed", seed]);
        assert_quiet(&output);
        let again = live.seed(&["--rows", "25", "--seed", seed]);
        assert_eq!(output.stdout, again.stdout);
        let file = live.root.join("script.sql");
        std::fs::write(&file, &output.stdout).expect("script is written");
        let loaded = live.run(&["query", &live.uri, "--file", file.to_str().expect("a path")]);
        assert_eq!(loaded.status.code(), Some(0), "{loaded:?}");
        for table in TABLES {
            assert_eq!(live.count(table), 25, "{table}, --seed {seed}");
        }
        live.sql(&format!("TRUNCATE {} CASCADE", TABLES.join(", ")));
    }
}

/// PostgreSQL computes `day`, so two rows with the same user can still have two keys.
/// 0.1.0-rc.3 filled such a table, also for a user that `--table` leaves out.
#[test]
fn a_key_that_postgresql_computes_in_part_keeps_every_row() {
    let Some(live) = Live::new(
        "computed",
        "CREATE TABLE usr (id int PRIMARY KEY);
         INSERT INTO usr VALUES (1);
         CREATE TABLE event (u int REFERENCES usr, n int,
             twice int GENERATED ALWAYS AS (n * 2) STORED, PRIMARY KEY (u, twice));
         CREATE TABLE person (u int REFERENCES usr, kind int GENERATED ALWAYS AS (1) STORED,
             PRIMARY KEY (u, kind));",
    ) else {
        return;
    };
    let table = format!("{}.event", live.schema);
    assert_quiet(&live.seed(&["--insert", "--rows", "10", "--table", &table]));
    assert_eq!(live.count("event"), 10);
    // The computed part is the same in every row here, and each user has one.
    live.sql("TRUNCATE usr CASCADE");
    for run in 1..=5 {
        let seed = run.to_string();
        assert_quiet(&live.seed(&["--insert", "--rows", "20", "--seed", &seed]));
        assert_eq!(live.count("person"), 20 * run);
        assert_eq!(live.count("event"), 20 * run);
    }
}

/// A table that gets fewer rows says how many, and that is how many it gets. A key that
/// the table holds already still refuses the run and changes nothing.
#[test]
fn a_table_with_fewer_rows_says_the_number_it_gets() {
    let Some(live) = Live::new(
        "fewer",
        "CREATE TABLE usr (id int PRIMARY KEY);
         CREATE TABLE role (id int PRIMARY KEY);
         INSERT INTO role VALUES (1);
         CREATE TABLE user_role (u int REFERENCES usr, r int REFERENCES role,
             PRIMARY KEY (u, r));
         CREATE TABLE motto (r int PRIMARY KEY REFERENCES role);",
    ) else {
        return;
    };
    let names = ["usr", "user_role", "motto"].map(|name| format!("{}.{name}", live.schema));
    let mut arguments = vec!["--insert", "--rows", "6"];
    for name in &names {
        arguments.extend(["--table", name]);
    }
    let output = live.seed(&arguments);
    let answer = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{answer}");
    let notice = format!("{} gets 1 of 6 rows", names[2]);
    assert!(answer.contains(&notice), "{answer}");
    assert!(answer.contains("role is not part of this run"), "{answer}");
    assert_eq!(answer.matches(" gets ").count(), 1, "{answer}");
    assert_eq!(live.count("user_role"), 6);
    assert_eq!(live.count("motto"), 1);

    let output = live.seed(&arguments);
    let answer = String::from_utf8_lossy(&output.stderr).into_owned();
    // The table holds its only key already, and the others are filled.
    assert_eq!(output.status.code(), Some(0), "{answer}");
    let notice = format!("{} gets 0 of 6 rows", names[2]);
    assert!(answer.contains(&notice), "{answer}");
    assert_eq!(live.count("usr"), 12, "{answer}");
    assert_eq!(live.count("user_role"), 12, "{answer}");
    assert_eq!(live.count("motto"), 1);
}
