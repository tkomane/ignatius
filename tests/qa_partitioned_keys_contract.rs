//! QA contract: every key that somebody declared on a partition or for one is still
//! listed, once, and the copies that PostgreSQL makes for the partitions of the parent
//! are not. Two levels on both sides, a key to a single partition, an attached table
//! that had the key before, and a table that points at itself.
//!
//! These tests need `IGNATIUS_TEST_PG_URI` and skip without it.

#![allow(clippy::print_stderr)]

use std::path::PathBuf;
use std::process::Command;

const TABLES: &str = "
    CREATE TABLE plain (id int PRIMARY KEY);
    CREATE TABLE par (id int, r int, PRIMARY KEY (id, r)) PARTITION BY RANGE (r);
    CREATE TABLE par1 PARTITION OF par FOR VALUES FROM (0) TO (10);
    CREATE TABLE par2 PARTITION OF par FOR VALUES FROM (10) TO (20) PARTITION BY RANGE (r);
    CREATE TABLE par2a PARTITION OF par2 DEFAULT;
    CREATE TABLE ch (id int PRIMARY KEY, a int, b int, c int, d int,
        CONSTRAINT ch_one FOREIGN KEY (a, b) REFERENCES par,
        CONSTRAINT ch_two FOREIGN KEY (c, d) REFERENCES par ON DELETE CASCADE);
    CREATE TABLE pc (id int, a int, b int, x int, PRIMARY KEY (id, x),
        CONSTRAINT pc_par FOREIGN KEY (a, b) REFERENCES par,
        CONSTRAINT pc_plain FOREIGN KEY (a) REFERENCES plain) PARTITION BY LIST (x);
    CREATE TABLE pc1 PARTITION OF pc FOR VALUES IN (1);
    CREATE TABLE pc2 PARTITION OF pc FOR VALUES IN (2) PARTITION BY RANGE (id);
    CREATE TABLE pc2a PARTITION OF pc2 DEFAULT;
    ALTER TABLE pc1 ADD CONSTRAINT own_plain FOREIGN KEY (id) REFERENCES plain;
    ALTER TABLE pc2 ADD CONSTRAINT own_par FOREIGN KEY (id, b) REFERENCES par;
    CREATE TABLE leaf (id int PRIMARY KEY, a int, b int,
        CONSTRAINT leaf_one FOREIGN KEY (a, b) REFERENCES par1,
        CONSTRAINT leaf_two FOREIGN KEY (a, b) REFERENCES par2);
    CREATE TABLE att (id int, a int, b int, x int, PRIMARY KEY (id, x),
        CONSTRAINT att_own FOREIGN KEY (a, b) REFERENCES par,
        CONSTRAINT pc_plain FOREIGN KEY (a) REFERENCES plain);
    ALTER TABLE pc ATTACH PARTITION att FOR VALUES IN (3);
    CREATE TABLE tree (id int, r int, u int, v int, PRIMARY KEY (id, r),
        CONSTRAINT up FOREIGN KEY (u, v) REFERENCES tree) PARTITION BY RANGE (r);
    CREATE TABLE tree1 PARTITION OF tree FOR VALUES FROM (0) TO (10);
    CREATE TABLE tree2 PARTITION OF tree DEFAULT;";

/// What a person who reads the statements above expects, partitions with the keys that
/// they inherit included.
const KEYS: &[(&str, &str, &str)] = &[
    ("att", "att_own", "par"),
    ("att", "pc_plain", "plain"),
    ("ch", "ch_one", "par"),
    ("ch", "ch_two", "par"),
    ("leaf", "leaf_one", "par1"),
    ("leaf", "leaf_two", "par2"),
    ("pc", "pc_par", "par"),
    ("pc", "pc_plain", "plain"),
    ("pc1", "own_plain", "plain"),
    ("pc1", "pc_par", "par"),
    ("pc1", "pc_plain", "plain"),
    ("pc2", "own_par", "par"),
    ("pc2", "pc_par", "par"),
    ("pc2", "pc_plain", "plain"),
    ("pc2a", "own_par", "par"),
    ("pc2a", "pc_par", "par"),
    ("pc2a", "pc_plain", "plain"),
    ("tree", "up", "tree"),
    ("tree1", "up", "tree"),
    ("tree2", "up", "tree"),
];

struct Live {
    uri: String,
    schema: String,
    root: PathBuf,
}

impl Live {
    fn new(test: &str) -> Option<Self> {
        let uri = match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                return None;
            }
        };
        let schema = format!("qa_parted_{test}_{}", std::process::id());
        let root = std::env::temp_dir().join(&schema);
        std::fs::create_dir_all(&root).expect("temporary folder");
        let live = Self { uri, schema, root };
        live.query(&format!("CREATE SCHEMA {}", live.schema));
        live.query(TABLES);
        Some(live)
    }

    fn run(&self, arguments: &[&str]) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &self.root)
            .env("IGNATIUS_DATA_DIR", self.root.join("data"))
            .args(arguments)
            .output()
            .expect("ignatius runs");
        assert_eq!(output.status.code(), Some(0), "{arguments:?}: {output:?}");
        String::from_utf8(output.stdout).expect("UTF-8")
    }

    fn report(&self, command: &[&str]) -> String {
        self.run(&[command, &[&self.uri, "--schema", &self.schema]].concat())
    }

    fn query(&self, sql: &str) -> Vec<String> {
        let sql = format!("SET search_path = {}; {sql}", self.schema);
        let text = self.run(&["query", &self.uri, "--format", "csv", "-c", &sql]);
        text.lines().skip(1).map(str::to_owned).collect()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &self.root)
            .env("IGNATIUS_DATA_DIR", self.root.join("data"))
            .args(["query", &self.uri, "-c"])
            .arg(format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema))
            .output();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_data_dictionary_and_the_diagram_list_the_declared_keys_and_no_others() {
    let Some(live) = Live::new("listed") else {
        return;
    };
    let document: serde_json::Value =
        serde_json::from_str(&live.report(&["docs", "--format", "json"])).expect("JSON");
    let mut found = Vec::new();
    for table in document["relations"].as_array().expect("relations") {
        for key in table["constraints"].as_array().expect("constraints") {
            if key["kind"] == "f" {
                let definition = key["definition"].as_str().expect("a definition");
                let target = definition.split(" REFERENCES ").nth(1).expect("a target");
                let target = target.split('(').next().expect("a name");
                let target = target.trim_start_matches(&format!("{}.", live.schema));
                found.push([
                    table["name"].as_str().expect("a name").to_owned(),
                    key["name"].as_str().expect("a name").to_owned(),
                    target.to_owned(),
                ]);
            }
        }
    }
    found.sort();
    let mut expected: Vec<[String; 3]> = KEYS
        .iter()
        .map(|(table, key, target)| [*table, *key, *target].map(str::to_owned))
        .collect();
    expected.sort();
    assert_eq!(found, expected);

    let diagram = live.report(&["diagram"]);
    assert!(
        diagram.contains(&format!("{} relationships", KEYS.len())),
        "{diagram}"
    );
    for (table, key, target) in KEYS {
        let arrows = diagram.lines().filter(|line| {
            line.trim_start()
                .starts_with(&format!("{}.{table}(", live.schema))
                && line.contains(&format!("--> {}.{target}(", live.schema))
                && line.contains(&format!("{key}]"))
        });
        assert_eq!(arrows.count(), 1, "{table} {key} {target}: {diagram}");
    }
}

/// The script makes each key once, and PostgreSQL makes the copies again.
#[test]
fn the_ddl_script_of_partitioned_keys_can_be_run_again() {
    let Some(live) = Live::new("replayed") else {
        return;
    };
    let keys = "SELECT conrelid::regclass, conname, confrelid::regclass,
                    pg_get_constraintdef(oid)
                FROM pg_constraint
                WHERE contype = 'f' AND conparentid = 0
                  AND connamespace = current_schema()::regnamespace
                ORDER BY conrelid::regclass::text, conname";
    let before = live.query(keys);
    assert_eq!(before.len(), 9, "{before:?}");
    let script = live.report(&["ddl"]);
    let file = live.root.join("again.sql");
    std::fs::write(&file, &script).expect("script is written");
    live.query(&format!("DROP SCHEMA {} CASCADE", live.schema));
    live.run(&["query", &live.uri, "--file", file.to_str().expect("a path")]);
    assert_eq!(live.query(keys), before, "{script}");
}

/// A snapshot holds the declared keys. A new partition of the parent changes no key.
#[test]
fn a_snapshot_lists_the_declared_keys_and_a_new_partition_is_no_new_key() {
    let Some(live) = Live::new("snapshot") else {
        return;
    };
    let file = live.root.join("snapshot.json");
    let file = file.to_str().expect("a path");
    live.report(&["snapshot", "capture", "--format", "json", "-o", file]);
    let text = std::fs::read_to_string(file).expect("the snapshot");
    let snapshot: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let mut found = Vec::new();
    for table in snapshot["tables"].as_array().expect("tables") {
        for key in table["constraints"].as_array().expect("constraints") {
            if key["kind"] == "FOREIGN KEY" {
                found.push((table["name"].clone(), key["name"].clone()));
            }
        }
    }
    let expected = KEYS
        .iter()
        .map(|(table, key, _)| ((*table).into(), (*key).into()));
    assert_eq!(found, expected.collect::<Vec<_>>());

    let check = ["snapshot", "check", "--format", "plain", "--against", file];
    assert!(live.report(&check).contains("status=clean"));
    live.query("CREATE TABLE par3 PARTITION OF par FOR VALUES FROM (20) TO (30)");
    let report = live.report(&check);
    assert!(report.contains("table_added"), "{report}");
    assert!(!report.contains("FOREIGN KEY"), "{report}");
}
