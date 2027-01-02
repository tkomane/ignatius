//! `ignatius seed` fills every shape of composite foreign key that 0.1.0-rc.3 filled, both
//! with `--insert` and through `psql`, and more of those whose keys share a column.
//!
//! These tests need `IGNATIUS_TEST_PG_URI` and skip without it.

#![allow(clippy::print_stderr)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

/// A schema of its own, dropped at the end.
struct Schema {
    uri: String,
    name: String,
    root: PathBuf,
}

impl Schema {
    fn new(tables: &str) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let uri = match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                return None;
            }
        };
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("seed_shared_{}_{next}", std::process::id());
        let root = std::env::temp_dir().join(&name);
        std::fs::create_dir_all(&root).expect("temporary folder");
        let schema = Self { uri, name, root };
        schema.sql(&format!("CREATE SCHEMA {}", schema.name));
        schema.sql(tables);
        Some(schema)
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
        command
            .env("IGNATIUS_CONFIG_DIR", &self.root)
            .env("IGNATIUS_DATA_DIR", self.root.join("data"))
            .args(arguments);
        command.output().expect("ignatius runs")
    }

    /// Runs SQL in the schema and returns the rows as CSV without the header.
    fn sql(&self, sql: &str) -> Vec<String> {
        let sql = format!("SET search_path = {}; {sql}", self.name);
        let output = self.run(&["query", &self.uri, "--format", "csv", "-c", &sql]);
        assert_eq!(output.status.code(), Some(0), "{sql}: {output:?}");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        text.lines().skip(1).map(str::to_owned).collect()
    }

    fn seed(&self, rows: usize, more: &[&str]) -> Output {
        let rows = rows.to_string();
        let mut arguments = vec!["seed", &self.uri, "--schema", &self.name, "--rows", &rows];
        arguments.extend(more);
        self.run(&arguments)
    }

    /// Loads a script with `psql`, or with this program where `psql` is not installed.
    fn load(&self, script: &str) {
        let psql = Command::new("psql")
            .args(["-X", "-q", "-v", "ON_ERROR_STOP=1", "-d", &self.uri])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let output = match psql {
            Ok(mut psql) => {
                let mut input = psql.stdin.take().expect("standard input");
                input.write_all(script.as_bytes()).expect("script is read");
                drop(input);
                psql.wait_with_output().expect("psql ends")
            }
            Err(_) => {
                let file = self.root.join("script.sql");
                std::fs::write(&file, script).expect("script is written");
                self.run(&["query", &self.uri, "--file", file.to_str().expect("a path")])
            }
        };
        assert!(output.status.success(), "{output:?}\n{script}");
    }

    fn count(&self, table: &str) -> usize {
        self.sql(&format!("SELECT count(*) FROM {table}"))[0]
            .parse()
            .expect("a number")
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name);
        let _ = self.run(&["query", &self.uri, "-c", &drop]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Inserts twice, so that the second run meets the rows of the first, and then loads the
/// script into the empty tables. Every table gets every row each time.
fn is_filled(tables: &str, names: &[&str]) {
    let Some(schema) = Schema::new(tables) else {
        return;
    };
    for rows in [1, 3, 150] {
        for (run, seed) in ["42", "7"].into_iter().enumerate() {
            let output = schema.seed(rows, &["--insert", "--seed", seed]);
            assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
            assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
            for table in names {
                assert_eq!(schema.count(table), rows * (run + 1), "{table}");
            }
        }
        let truncate = format!("TRUNCATE {} CASCADE", names.join(", "));
        schema.sql(&truncate);
        let output = schema.seed(rows, &["--seed", "7"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
        schema.load(&String::from_utf8(output.stdout).expect("UTF-8"));
        for table in names {
            assert_eq!(schema.count(table), rows, "{table}");
        }
        schema.sql(&truncate);
    }
    let output = schema.seed(0, &["--insert"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
}

#[test]
fn two_keys_that_share_a_column_are_filled() {
    is_filled(
        "CREATE TABLE usr (tid int, uid int, PRIMARY KEY (tid, uid));
         CREATE TABLE grp (tid int, gid int, PRIMARY KEY (tid, gid));
         CREATE TABLE member (tid int, uid int, gid int, PRIMARY KEY (tid, uid, gid),
             FOREIGN KEY (tid, uid) REFERENCES usr, FOREIGN KEY (tid, gid) REFERENCES grp);
         CREATE TABLE seen (tid int, uid int, gid int, n int, PRIMARY KEY (tid, uid, gid, n),
             FOREIGN KEY (tid, uid, gid) REFERENCES member);",
        &["usr", "grp", "member", "seen"],
    );
}

#[test]
fn a_join_table_and_a_table_that_shares_its_key_are_filled() {
    is_filled(
        "CREATE TABLE usr (id int PRIMARY KEY);
         CREATE TABLE role (id serial PRIMARY KEY);
         CREATE TABLE org (id uuid PRIMARY KEY);
         CREATE TABLE user_role (uid int REFERENCES usr, rid int REFERENCES role,
             n int GENERATED ALWAYS AS IDENTITY, PRIMARY KEY (uid, rid));
         CREATE TABLE seat (oid uuid REFERENCES org, uid int REFERENCES usr,
             rid int REFERENCES role, PRIMARY KEY (oid, uid, rid));
         CREATE TABLE profile (uid int PRIMARY KEY REFERENCES usr, bio text);
         CREATE TABLE badge (pid int PRIMARY KEY REFERENCES profile, friend int REFERENCES badge);
         CREATE TABLE given (uid int, rid int, bid int REFERENCES badge,
             PRIMARY KEY (uid, rid, bid), FOREIGN KEY (uid, rid) REFERENCES user_role);",
        &[
            "usr",
            "role",
            "org",
            "user_role",
            "seat",
            "profile",
            "badge",
            "given",
        ],
    );
}

#[test]
fn a_parent_beside_other_columns_in_the_primary_key_is_filled() {
    is_filled(
        "CREATE TABLE usr (id int PRIMARY KEY);
         CREATE TABLE day (uid int REFERENCES usr, d date, PRIMARY KEY (uid, d));
         CREATE TABLE flag (yes boolean, uid int REFERENCES usr, PRIMARY KEY (yes, uid));
         CREATE TABLE word (uid int REFERENCES usr, lang text, PRIMARY KEY (uid, lang));
         CREATE TABLE score (uid int REFERENCES usr, n numeric(2,0), PRIMARY KEY (uid, n));
         CREATE TABLE line (uid int REFERENCES usr, n int GENERATED ALWAYS AS IDENTITY,
             PRIMARY KEY (uid, n));
         CREATE TABLE staff (tid int REFERENCES usr, name text, boss text,
             PRIMARY KEY (tid, name), FOREIGN KEY (tid, boss) REFERENCES staff);",
        &["usr", "day", "flag", "word", "score", "line", "staff"],
    );
}

#[test]
fn two_keys_on_the_same_columns_are_filled() {
    is_filled(
        "CREATE TABLE p1 (a int, b int, PRIMARY KEY (a, b));
         CREATE TABLE p2 (a int, b int, PRIMARY KEY (a, b));
         CREATE TABLE one (a int, b int, PRIMARY KEY (a, b),
             CONSTRAINT first FOREIGN KEY (a, b) REFERENCES p1,
             CONSTRAINT second FOREIGN KEY (a, b) REFERENCES p1 ON DELETE CASCADE);
         CREATE TABLE two (a int, b int, PRIMARY KEY (a, b),
             FOREIGN KEY (a, b) REFERENCES p1, FOREIGN KEY (a, b) REFERENCES p2);",
        &["p1", "p2", "one", "two"],
    );
}

#[test]
fn a_deferred_cycle_is_filled() {
    is_filled(
        "CREATE TABLE x (a int, b int, PRIMARY KEY (a, b));
         CREATE TABLE y (a int, b int, PRIMARY KEY (a, b),
             FOREIGN KEY (a, b) REFERENCES x DEFERRABLE INITIALLY DEFERRED);
         ALTER TABLE x ADD FOREIGN KEY (a, b) REFERENCES y DEFERRABLE INITIALLY DEFERRED;",
        &["x", "y"],
    );
}

#[test]
fn a_key_to_the_same_row_or_table_is_filled() {
    is_filled(
        "CREATE TABLE same (t int, id int, PRIMARY KEY (t, id),
             FOREIGN KEY (t, id) REFERENCES same (t, id));
         CREATE TABLE tree (t int, id int, up_t int, up_id int, PRIMARY KEY (t, id),
             FOREIGN KEY (up_t, up_id) REFERENCES tree (t, id));
         CREATE TABLE inside (t int, id int, up int, PRIMARY KEY (t, id),
             FOREIGN KEY (t, up) REFERENCES inside (t, id));
         CREATE TABLE never_empty (t int, id int, up int NOT NULL, PRIMARY KEY (t, id),
             FOREIGN KEY (t, up) REFERENCES never_empty (t, id) MATCH FULL);
         CREATE TABLE whole (t int, id int, up int, PRIMARY KEY (t, id),
             FOREIGN KEY (t, up) REFERENCES whole (t, id) MATCH FULL);",
        &["same", "tree", "inside", "never_empty", "whole"],
    );
}

/// 0.1.0-rc.3 failed here from three rows on. Rows with a number of their own are all
/// made. A membership needs a user and a group of one tenant, and there may be fewer.
#[test]
fn a_table_of_tenants_decides_which_rows_belong_together() {
    let Some(schema) = Schema::new(
        "CREATE TABLE tenants (tid int PRIMARY KEY);
         CREATE TABLE usr (tid int REFERENCES tenants, uid int, PRIMARY KEY (tid, uid));
         CREATE TABLE grp (tid int REFERENCES tenants, gid int, PRIMARY KEY (tid, gid));
         CREATE TABLE ticket (id int PRIMARY KEY, tid int NOT NULL, uid int NOT NULL,
             gid int NOT NULL, FOREIGN KEY (tid, uid) REFERENCES usr,
             FOREIGN KEY (tid, gid) REFERENCES grp);
         CREATE TABLE member (tid int, uid int, gid int, PRIMARY KEY (tid, uid, gid),
             FOREIGN KEY (tid, uid) REFERENCES usr, FOREIGN KEY (tid, gid) REFERENCES grp);
         CREATE TABLE note (tid int, uid int, gid int, PRIMARY KEY (tid, uid, gid),
             FOREIGN KEY (tid, uid, gid) REFERENCES member);",
    ) else {
        return;
    };
    let pairs = "SELECT least(200, count(*)) FROM usr JOIN grp USING (tid)";
    for seed in ["1", "2", "3", "4"] {
        for insert in [true, false] {
            schema.sql("TRUNCATE tenants CASCADE");
            let output = if insert {
                schema.seed(200, &["--insert", "--seed", seed])
            } else {
                let output = schema.seed(200, &["--seed", seed]);
                schema.load(&String::from_utf8_lossy(&output.stdout));
                output
            };
            let notices = stderr(&output);
            assert_eq!(output.status.code(), Some(0), "{notices}");
            assert_eq!(schema.count("ticket"), 200);
            let made = schema.count("member");
            assert_eq!(schema.sql(pairs), [made.to_string()]);
            assert_eq!(schema.count("note"), made);
            let said = notices.contains(&format!(".member gets {made} of 200 rows"));
            assert_eq!(said, made < 200, "{notices}");
        }
    }
}

/// The two parents hold different numbers of rows before the run, as real tables do.
#[test]
fn parents_of_different_length_still_agree() {
    let Some(schema) = Schema::new(
        "CREATE TABLE usr (tid int, uid int, PRIMARY KEY (tid, uid));
         CREATE TABLE grp (tid int, gid int, PRIMARY KEY (tid, gid));
         CREATE TABLE member (tid int, uid int, gid int, PRIMARY KEY (tid, uid, gid),
             FOREIGN KEY (tid, uid) REFERENCES usr, FOREIGN KEY (tid, gid) REFERENCES grp);
         INSERT INTO usr SELECT i, i FROM generate_series(1, 12) i;
         INSERT INTO grp SELECT i, i FROM generate_series(1, 3) i;
         INSERT INTO member VALUES (1, 1, 1);",
    ) else {
        return;
    };
    let output = schema.seed(10, &["--insert"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
    assert_eq!(schema.count("member"), 11);
}

/// A child alone meets the parents that are in the database, where those count from 1.
#[test]
fn a_child_can_be_filled_without_its_parent() {
    let Some(schema) = Schema::new(
        "CREATE TABLE p (a int, b int, PRIMARY KEY (a, b));
         INSERT INTO p SELECT i, i FROM generate_series(1, 20) i;
         CREATE TABLE c (a int, b int, PRIMARY KEY (a, b), FOREIGN KEY (a, b) REFERENCES p);",
    ) else {
        return;
    };
    for total in [10, 20] {
        let output = schema.seed(10, &["--insert", "--table", "c"]);
        let notices = stderr(&output);
        assert_eq!(output.status.code(), Some(0), "{notices}");
        assert!(notices.contains(".p is not part of this run"), "{notices}");
        assert_eq!(schema.count("c"), total);
    }
    // There are no more parents, and PostgreSQL says so.
    let output = schema.seed(10, &["--insert", "--table", "c"]);
    assert_ne!(output.status.code(), Some(0));
    assert_eq!(schema.count("c"), 20);
}

#[test]
fn rows_without_parents_are_refused_before_an_insert() {
    let Some(schema) = Schema::new(
        "CREATE TABLE p1 (a uuid, b uuid, PRIMARY KEY (a, b));
         CREATE TABLE p2 (a uuid, b uuid, PRIMARY KEY (a, b));
         CREATE TABLE c (a uuid, b uuid, PRIMARY KEY (a, b),
             CONSTRAINT to_p1 FOREIGN KEY (a, b) REFERENCES p1,
             CONSTRAINT to_p2 FOREIGN KEY (a, b) REFERENCES p2);",
    ) else {
        return;
    };
    let output = schema.seed(5, &["--insert"]);
    let refusal = stderr(&output);
    assert_eq!(output.status.code(), Some(2), "{refusal}");
    assert!(
        refusal.contains(".c (to_p1, to_p2): the new rows in")
            && refusal.contains("do not agree on a, b"),
        "{refusal}"
    );
    assert_eq!(schema.count("p1"), 0);
    let output = schema.seed(5, &[]);
    assert!(stderr(&output).contains("Notice: seed cannot satisfy"));
    let output = schema.seed(0, &["--insert"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

/// Unique values of every kind, filled again and again with the same seed.
#[test]
fn unique_keys_that_are_no_numbers_are_filled_again_and_again() {
    let tables = "CREATE TABLE currency (code char(3) PRIMARY KEY, name text NOT NULL UNIQUE);
         CREATE TABLE person (boss uuid REFERENCES person, id uuid PRIMARY KEY,
             email varchar(20) NOT NULL UNIQUE, badge int NOT NULL UNIQUE,
             price numeric(6,2) UNIQUE, pays char(3) NOT NULL REFERENCES currency);
         CREATE UNIQUE INDEX ON person (lower(email));
         CREATE TABLE page (slug varchar(12) PRIMARY KEY, up varchar(12) REFERENCES page);
         CREATE TABLE team (id int PRIMARY KEY, name text);
         CREATE UNIQUE INDEX ON team (name) INCLUDE (id);
         CREATE TABLE member (id serial PRIMARY KEY, person uuid NOT NULL REFERENCES person,
             team int NOT NULL REFERENCES team, page varchar(12) NOT NULL REFERENCES page,
             UNIQUE (person, team), UNIQUE (team, page));
         CREATE TABLE profile (id serial PRIMARY KEY, nick text,
             person uuid NOT NULL UNIQUE REFERENCES person);
         CREATE TABLE made (a text, b text GENERATED ALWAYS AS (upper(a)) STORED, UNIQUE (a, b));";
    let names = [
        "currency", "person", "page", "team", "member", "profile", "made",
    ];
    is_filled(tables, &names);
    let Some(schema) = Schema::new(tables) else {
        return;
    };
    let mut total = 0;
    for rows in [10, 10, 10, 120, 120] {
        let output = schema.seed(rows, &["--insert"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
        total += rows;
        for table in names {
            assert_eq!(schema.count(table), total, "{table}");
        }
    }
}

/// The values of an enum run out, and the notice says what that changes.
#[test]
fn a_unique_key_with_few_values_says_what_is_missing() {
    let Some(schema) = Schema::new(
        "CREATE TYPE kind AS ENUM ('a', 'b', 'c');
         CREATE TABLE must (id serial PRIMARY KEY, k kind NOT NULL UNIQUE);
         CREATE TABLE can (id serial PRIMARY KEY, k kind UNIQUE);",
    ) else {
        return;
    };
    for (made, missing, total) in [(3, 7, 10), (0, 10, 20)] {
        let output = schema.seed(10, &["--insert"]);
        let notices = stderr(&output);
        assert_eq!(output.status.code(), Some(0), "{notices}");
        let must = format!(".must gets {made} of 10 rows, because seed finds no other value");
        assert!(notices.contains(&must), "{notices}");
        let can = format!(".can leaves its unique key (k) empty in {missing} rows");
        assert!(notices.contains(&can), "{notices}");
        assert_eq!((schema.count("must"), schema.count("can")), (3, total));
    }
}
