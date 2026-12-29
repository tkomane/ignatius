//! QA contract: `ignatius seed` on shapes of keys that nobody had in mind when the
//! joining of parent rows was written: a generated column inside a key, a chain over two
//! schemas with quoted names, keys over partitions, and rows that fail late.
//!
//! These tests need `IGNATIUS_TEST_PG_URI` and skip without it.

#![allow(clippy::print_stderr)]

use std::path::PathBuf;
use std::process::{Command, Output};

/// Two schemas of its own, `{one}` and `{two}` in the SQL, dropped at the end.
struct Live {
    uri: String,
    one: String,
    two: String,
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
        let one = format!("qa_shapes_{test}_{}", std::process::id());
        let live = Self {
            uri,
            two: format!("{one}_2"),
            root: std::env::temp_dir().join(&one),
            one,
        };
        std::fs::create_dir_all(&live.root).expect("temporary folder");
        live.sql("CREATE SCHEMA {one}; CREATE SCHEMA {two}");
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

    /// Runs SQL in the first schema and returns the last answer as CSV without a header.
    fn sql(&self, sql: &str) -> Vec<String> {
        let sql = sql.replace("{one}", &self.one).replace("{two}", &self.two);
        let sql = format!("SET search_path = {}; {sql}", self.one);
        let output = self.run(&["query", &self.uri, "--format", "csv", "-c", &sql]);
        assert_eq!(output.status.code(), Some(0), "{sql}: {output:?}");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        text.lines().skip(1).map(str::to_owned).collect()
    }

    fn seed(&self, more: &[&str]) -> Output {
        let mut arguments = vec!["seed", &self.uri];
        arguments.extend(more);
        self.run(&arguments)
    }

    fn insert(&self, rows: &str, seed: &str) -> Output {
        let schema = &self.one;
        self.seed(&[
            "--schema", schema, "--insert", "--rows", rows, "--seed", seed,
        ])
    }

    fn count(&self, table: &str) -> usize {
        self.sql(&format!("SELECT count(*) FROM {table}"))[0]
            .parse()
            .expect("a number")
    }

    /// Runs a script that `seed` wrote, in one transaction of its own.
    fn load(&self, script: &[u8]) {
        let file = self.root.join("script.sql");
        std::fs::write(&file, script).expect("script is written");
        let output = self.run(&["query", &self.uri, "--file", file.to_str().expect("a path")]);
        let text = String::from_utf8_lossy(script);
        assert_eq!(output.status.code(), Some(0), "{output:?}\n{text}");
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {}, {} CASCADE", self.one, self.two);
        let _ = self.run(&["query", &self.uri, "-c", &sql]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A kind of party that both tables compute is a common way to write subtypes.
/// 0.1.0-rc.3 filled the first two tables, and 0.1.0-rc.4 refused them.
#[test]
fn a_key_with_a_generated_column_takes_the_others_from_one_parent() {
    let Some(live) = Live::new(
        "computed",
        "CREATE TABLE party (id int PRIMARY KEY, kind int GENERATED ALWAYS AS (1) STORED,
             UNIQUE (id, kind));
         CREATE TABLE person (id int PRIMARY KEY, kind int GENERATED ALWAYS AS (1) STORED,
             name text, FOREIGN KEY (id, kind) REFERENCES party (id, kind));
         CREATE TABLE firm (id uuid PRIMARY KEY, kind int GENERATED ALWAYS AS (2) STORED,
             UNIQUE (kind, id));
         CREATE TABLE branch (firm uuid, n int, kind int GENERATED ALWAYS AS (2) STORED,
             PRIMARY KEY (firm, n), FOREIGN KEY (kind, firm) REFERENCES firm (kind, id));
         CREATE TABLE remark (id int PRIMARY KEY, party int, kind int,
             CONSTRAINT about FOREIGN KEY (party, kind) REFERENCES party (id, kind));",
    ) else {
        return;
    };
    let tables = ["party", "person", "firm", "branch", "remark"];
    for (run, seed) in ["1", "2"].into_iter().enumerate() {
        let output = live.insert("30", seed);
        let notices = stderr(&output);
        assert_eq!(output.status.code(), Some(0), "{notices}");
        assert!(
            notices.contains(".person (person_id_kind_fkey): PostgreSQL computes a column"),
            "{notices}"
        );
        assert!(
            notices.contains(".remark (about): the key stays empty, because PostgreSQL computes"),
            "{notices}"
        );
        for table in tables {
            assert_eq!(live.count(table), 30 * (run + 1), "{table}");
        }
    }
    assert_eq!(live.count("remark WHERE kind IS NULL"), 60);
    live.sql(&format!("TRUNCATE {}", tables.join(", ")));
    let output = live.seed(&["--schema", &live.one, "--rows", "30"]);
    assert!(!stderr(&output).contains("cannot satisfy"));
    live.load(&output.stdout);
    for table in tables {
        assert_eq!(live.count(table), 30, "{table}");
    }
}

/// The value that PostgreSQL computes has no parent here. The notice says why, and the
/// parents go too.
#[test]
fn a_generated_column_that_fits_no_parent_leaves_nothing_behind() {
    let Some(live) = Live::new(
        "misfit",
        "CREATE TABLE party (id int PRIMARY KEY, kind int GENERATED ALWAYS AS (1) STORED,
             UNIQUE (id, kind));
         CREATE TABLE person (id int PRIMARY KEY, kind int GENERATED ALWAYS AS (7) STORED,
             FOREIGN KEY (id, kind) REFERENCES party (id, kind));",
    ) else {
        return;
    };
    let output = live.insert("3", "1");
    let answer = stderr(&output);
    assert_eq!(output.status.code(), Some(7), "{answer}");
    let notice = answer.find("rejects the rows if the value has no parent in");
    let error = answer.find(".person failed");
    assert!(notice.is_some() && notice < error, "{answer}");
    assert_eq!(live.count("party"), 0);
}

/// The parents hold rows and the children none, so the children start at a number of the
/// parents. A first row that points at row 1 of its own table then points nowhere.
/// 0.1.0-rc.3 filled these.
#[test]
fn a_reference_to_the_own_table_survives_parents_with_rows() {
    let Some(live) = Live::new(
        "own",
        "CREATE TABLE p (a int, b int, PRIMARY KEY (a, b));
         INSERT INTO p SELECT i, i FROM generate_series(1, 3) i;
         CREATE TABLE maybe (up int, a int UNIQUE, b int, PRIMARY KEY (a, b),
             FOREIGN KEY (a, b) REFERENCES p, CHECK (up <> a));
         ALTER TABLE maybe ADD FOREIGN KEY (up) REFERENCES maybe (a);
         CREATE TABLE always (up int NOT NULL, a int UNIQUE, b int, PRIMARY KEY (a, b),
             FOREIGN KEY (a, b) REFERENCES p);
         ALTER TABLE always ADD FOREIGN KEY (up) REFERENCES always (a);
         CREATE TABLE other (up int, a int UNIQUE, b int, PRIMARY KEY (a, b));
         ALTER TABLE other ADD FOREIGN KEY (up) REFERENCES other (a);
         CREATE TABLE c (a int, b int, PRIMARY KEY (a, b), FOREIGN KEY (a, b) REFERENCES p,
             FOREIGN KEY (a, b) REFERENCES other);",
    ) else {
        return;
    };
    // The check allows no row that is its own parent, so one row is enough here.
    for run in 1..=2 {
        let output = live.insert("1", "1");
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        for table in ["maybe", "always", "other", "c"] {
            assert_eq!(live.count(table), run, "{table}");
        }
    }
    live.sql("ALTER TABLE maybe DROP CONSTRAINT maybe_check");
    let output = live.insert("20", "1");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(live.count("maybe WHERE up IS NULL"), 3);
    assert_eq!(live.count("always"), 22);
}

/// Four levels, three keys that overlap in the third, the same table name in both
/// schemas, names that need quotes, and texts, dates and enums inside the keys.
#[test]
fn a_chain_over_two_schemas_is_filled_and_comes_out_the_same_twice() {
    let Some(live) = Live::new(
        "chain",
        r#"CREATE TYPE {two}.mood AS ENUM ('it''s');
         CREATE DOMAIN {two}.place AS varchar(8);
         CREATE TABLE "a ""t" (m {two}.mood, "Key 1" int, spot {two}.place,
             PRIMARY KEY (m, "Key 1"), UNIQUE ("Key 1", spot, m));
         CREATE TABLE {two}."a ""t" (m {two}.mood, day date, n smallint, PRIMARY KEY (n, m, day));
         CREATE TABLE {two}.b (m {two}.mood, k int, spot {two}.place, day date, n smallint, o int,
             PRIMARY KEY (o, m, k),
             FOREIGN KEY (k, spot, m) REFERENCES {one}."a ""t" ("Key 1", spot, m),
             FOREIGN KEY (day, m, n) REFERENCES {two}."a ""t" (day, m, n) MATCH FULL,
             FOREIGN KEY (k, m) REFERENCES {one}."a ""t" ("Key 1", m));
         CREATE TABLE c (o int, m {two}.mood, k int, z int, PRIMARY KEY (z, o),
             FOREIGN KEY (m, o, k) REFERENCES {two}.b (m, o, k));"#,
    ) else {
        return;
    };
    let all = [r#""a ""t""#, r#"{two}."a ""t""#, "{two}.b", "c"];
    let names = [
        format!(r#"{}."a ""t""#, live.one),
        format!(r#"{}."a ""t""#, live.two),
        format!("{}.b", live.two),
        format!("{}.c", live.one),
    ];
    let mut chosen: Vec<&str> = Vec::new();
    for name in &names {
        chosen.extend(["--table", name]);
    }
    for (rows, total) in [("1", 1), ("2", 3), ("40", 43)] {
        let output = live.seed(&[&chosen[..], &["--insert", "--rows", rows]].concat());
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
        for table in all {
            assert_eq!(live.count(table), total, "{table}");
        }
    }
    let script = |seed: &str| {
        let output = live.seed(&[&chosen[..], &["--rows", "40", "--seed", seed]].concat());
        assert_eq!(stderr(&output), "");
        output.stdout
    };
    assert_eq!(script("5"), script("5"));
    assert_ne!(script("5"), script("6"));
    live.sql(r#"TRUNCATE "a ""t", {two}."a ""t" CASCADE"#);
    live.load(&script("5"));
    for table in all {
        assert_eq!(live.count(table), 40, "{table}");
    }
}

/// Each partition has a copy of the key, and each partition of the parent another one.
#[test]
fn a_partitioned_child_of_a_partitioned_parent_is_filled() {
    let Some(live) = Live::new(
        "parted",
        "CREATE TABLE ev (id int, r int, PRIMARY KEY (id, r)) PARTITION BY HASH (r);
         CREATE TABLE ev_0 PARTITION OF ev FOR VALUES WITH (MODULUS 2, REMAINDER 0);
         CREATE TABLE ev_1 PARTITION OF ev FOR VALUES WITH (MODULUS 2, REMAINDER 1)
             PARTITION BY HASH (id);
         CREATE TABLE ev_1a PARTITION OF ev_1 FOR VALUES WITH (MODULUS 1, REMAINDER 0);
         CREATE TABLE part (id int, r int, up int, up_r int, PRIMARY KEY (id, r),
             FOREIGN KEY (id, r) REFERENCES ev, FOREIGN KEY (up, up_r) REFERENCES part)
             PARTITION BY HASH (id);
         CREATE TABLE part_0 PARTITION OF part FOR VALUES WITH (MODULUS 1, REMAINDER 0);",
    ) else {
        return;
    };
    for run in 1..=2 {
        let output = live.insert("50", "3");
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(!stderr(&output).contains("Notice"), "{}", stderr(&output));
        assert_eq!(live.count("ev"), 50 * run);
        assert_eq!(live.count("part"), 50 * run);
    }
}

/// The notice about fewer rows stays out of what another program reads.
#[test]
fn a_table_with_fewer_rows_leaves_the_output_whole() {
    let Some(live) = Live::new(
        "fewer",
        "CREATE TABLE tenants (tid int PRIMARY KEY);
         CREATE TABLE usr (tid int REFERENCES tenants, uid int, PRIMARY KEY (tid, uid));
         CREATE TABLE grp (tid int REFERENCES tenants, gid int, PRIMARY KEY (tid, gid));
         CREATE TABLE member (tid int, uid int, gid int, PRIMARY KEY (tid, uid, gid),
             FOREIGN KEY (tid, uid) REFERENCES usr, FOREIGN KEY (tid, gid) REFERENCES grp);",
    ) else {
        return;
    };
    let mut seen = 0;
    for seed in 1..=8 {
        let seed = seed.to_string();
        let common = [
            "--schema", &live.one, "--rows", "20", "--seed", &seed, "--format", "jsonl",
        ];
        let output = live.seed(&common);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout.clone()).expect("UTF-8");
        let member = format!("{}.member", live.one);
        let rows = text
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON"))
            .filter(|row| row["_table"] == member.as_str())
            .count();
        let said = stderr(&output).contains(&format!("{member} gets {rows} of 20 rows"));
        assert_eq!(said, rows < 20, "{}", stderr(&output));
        seen += usize::from(said);

        live.sql("TRUNCATE tenants CASCADE");
        let output = live.seed(&[&common[..], &["--insert"]].concat());
        let answer = stderr(&output);
        assert_eq!(output.status.code(), Some(0), "{answer}");
        assert_eq!(live.count("member"), rows, "{answer}");
        if said {
            assert!(answer.find("Notice") < answer.find("Successfully inserted"));
        }
        assert!(answer.contains(&format!("inserted {} synthetic rows", 60 + rows)));
    }
    assert!(seen > 0, "no seed gave a table with fewer rows");
}

/// What the compatibility page says of a table that shares the primary key of its parent
/// and of an ordinary join table: another `--seed` helps the second one, and a failed
/// insert leaves the database as it was.
#[test]
fn a_primary_key_of_single_foreign_keys_fails_whole() {
    let Some(live) = Live::new(
        "single",
        "CREATE TABLE users (id int PRIMARY KEY);
         CREATE TABLE roles (id int PRIMARY KEY);
         CREATE TABLE user_roles (user_id int REFERENCES users, role_id int REFERENCES roles,
             PRIMARY KEY (user_id, role_id));",
    ) else {
        return;
    };
    let (mut filled, mut failed) = (0, 0);
    for seed in 1..=20 {
        let output = live.insert("10", &seed.to_string());
        let answer = stderr(&output);
        let made = [live.count("users"), live.count("user_roles")];
        if output.status.success() {
            filled += 1;
            assert_eq!(made, [10, 10], "{answer}");
        } else {
            failed += 1;
            assert_eq!(output.status.code(), Some(7), "{answer}");
            assert!(answer.contains(".user_roles failed"), "{answer}");
            assert!(answer.contains("rollback"), "{answer}");
            assert_eq!(made, [0, 0], "{answer}");
        }
        live.sql("TRUNCATE users, roles CASCADE");
    }
    assert!(filled > 0 && failed > 0, "{filled} filled, {failed} failed");
}
