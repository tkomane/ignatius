//! QA contract: `ignatius import` never puts a value into a column that the header
//! gives to another one.
//!
//! A generated part compares the decision with the rule itself, and a live part reads
//! back what PostgreSQL stored for the headers that the other import tests leave out.

#![allow(clippy::print_stderr)]

#[path = "support/sql_fuzz.rs"]
mod sql_fuzz;

use ignatius::transfer::header::{FieldOrder, TargetColumn, field_order};
use sql_fuzz::{Rng, base_seed};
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
        .env("PGPASSFILE", root.join("absent.pgpass"))
        .env_remove("IGNATIUS_LOG");
    command
}

fn run(root: &Path, args: &[&str]) -> Output {
    binary(root).args(args).output().expect("run ignatius")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn server() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

/// A schema of its own, dropped when the test finishes.
struct Scratch {
    uri: String,
    schema: String,
    root: tempfile::TempDir,
}

impl Scratch {
    fn new(uri: &str, tables: &str) -> Self {
        let scratch = Self {
            uri: uri.to_owned(),
            schema: format!("ignatius_qa_header_{}", std::process::id()),
            root: tempfile::tempdir().expect("temp dir"),
        };
        let schema = &scratch.schema;
        scratch.sql(&format!(
            "DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema}; \
             SET search_path = {schema}; {tables}"
        ));
        scratch
    }

    fn sql(&self, sql: &str) -> String {
        let args = ["query", &self.uri, "--format", "csv", "-c", sql];
        let output = run(self.root.path(), &args);
        assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// The exit code, the rows that are there after it, and stderr.
    fn import(&self, table: &str, content: &str, more: &[&str]) -> (i32, String, String) {
        let path = self.root.path().join("file.txt");
        std::fs::write(&path, content).expect("write the file");
        let path = path.display().to_string();
        let quoted = format!("\"{}\"", table.replace('"', "\"\""));
        let mut args = vec!["import", &self.uri, "-s", &self.schema, "-t", &quoted];
        args.extend(["-f", &path]);
        args.extend(more);
        let output = run(self.root.path(), &args);
        let table = format!("{}.{quoted}", self.schema);
        let rows = self.sql(&format!("SELECT * FROM {table}"));
        self.sql(&format!("TRUNCATE {table}"));
        let rows = rows
            .split_once('\n')
            .map_or("", |(_, rows)| rows)
            .trim_end()
            .replace('\r', "");
        (code(&output), rows, stderr(&output))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema);
        let _ = run(self.root.path(), &["query", &self.uri, "-c", &sql]);
    }
}

/// Every table and header made of a few names that differ in case, in punctuation, or
/// not at all. Whatever is accepted, a field that carries the exact name of a column is
/// loaded into that column, and no column gets two fields.
#[test]
fn an_accepted_header_never_loads_a_named_field_into_another_column() {
    const NAMES: [&str; 8] = [
        "id",
        "ID",
        "Id",
        "first_name",
        "First Name",
        "b",
        "",
        "4711",
    ];
    let mut by_order = 0;
    for case in 0..20_000 {
        let seed = base_seed().wrapping_add(case);
        let mut rng = Rng(seed);
        let mut columns: Vec<TargetColumn> = Vec::new();
        for _ in 0..=rng.below(4) {
            let name = rng.pick(&NAMES);
            if !name.is_empty() && columns.iter().all(|column| column.name != name) {
                columns.push(TargetColumn {
                    name: name.to_owned(),
                    generated: rng.below(6) == 0,
                });
            }
        }
        let names: Vec<String> = (0..=rng.below(4))
            .map(|_| rng.pick(&NAMES).to_owned())
            .collect();
        let Ok(order) = field_order(&names, &columns, "s.t") else {
            continue;
        };
        let label = format!("seed {seed}: {names:?} into {columns:?}");
        let exact = |name: &String| columns.iter().any(|column| column.name == *name);
        match order {
            FieldOrder::Names { .. } => {
                assert!(names.iter().all(exact), "{label}");
                for (place, name) in names.iter().enumerate() {
                    assert!(!names[..place].contains(name), "{label}");
                }
            }
            FieldOrder::Table { unknown } => {
                by_order += 1;
                let loaded: Vec<&TargetColumn> =
                    columns.iter().filter(|column| !column.generated).collect();
                assert_eq!(names.len(), loaded.len(), "{label}");
                for (name, column) in names.iter().zip(loaded) {
                    assert!(!exact(name) || *name == column.name, "{label}");
                }
                let missing = names.iter().filter(|name| !exact(name)).count();
                assert!(missing > 0, "{label}");
                let expected = if missing == names.len() { 0 } else { missing };
                assert_eq!(unknown.len(), expected, "{label}");
            }
        }
    }
    assert!(by_order > 100, "the cases reach the order of the table");
}

#[test]
fn what_the_server_stored_is_what_the_header_says() {
    let Some(uri) = server() else { return };
    let scratch = Scratch::new(
        &uri,
        "CREATE TABLE same (id text, \"ID\" text); \
         CREATE TABLE odd (\"Order \"\"ID\" text, \"x,y\" text, \"t\tb\" text, \"back\\s\" text); \
         CREATE TABLE made (id int GENERATED ALWAYS AS IDENTITY, n int NOT NULL, \
            d int GENERATED ALWAYS AS (n * 2) STORED); \
         CREATE TABLE gone (a text, x int, b text); ALTER TABLE gone DROP COLUMN x; \
         CREATE TABLE parts (k int, v text) PARTITION BY LIST (k); \
         CREATE TABLE part (v text, k int); \
         ALTER TABLE parts ATTACH PARTITION part FOR VALUES IN (1); \
         CREATE TABLE one (v text)",
    );

    for (table, content, more, rows) in [
        ("same", "ID,id\nUP,low\n", &[][..], "low,UP"),
        ("same", "ID\nUP\n", &[], ",UP"),
        ("same", "Key,Value\n1,2\n", &[], "1,2"),
        ("same", "\"ID\";\"id\"\nUP;low\n", &[], "low,UP"),
        (
            "odd",
            "\"x,y\",\"t\tb\",back\\s,\"Order \"\"ID\"\n1,2,3,4\n",
            &[],
            "4,1,2,3",
        ),
        (
            "odd",
            "x,y\tt\\tb\tback\\\\s\tOrder \"ID\n1\t2\t3\t4\n",
            &["--format", "tsv"],
            "4,1,2,3",
        ),
        ("made", "n,id\n5,77\n", &[], "77,5,10"),
        ("made", "id,n\n", &[], ""),
        ("gone", "b,a\r\nB,A\r\n", &[], "A,B"),
        ("parts", "v,k\nV,1\n", &[], "1,V"),
        ("one", "\nA\n", &[], "A"),
        ("one", "", &[], ""),
    ] {
        let (code, stored, err) = scratch.import(table, content, more);
        assert_eq!((code, stored.as_str()), (0, rows), "{content:?}: {err}");
    }

    // The first two load under rules that are right for other tables: the name fits its
    // place but for the case, and the number of names is the number of columns.
    for (table, content) in [
        ("same", "ID,Id\nUP,low\n"),
        ("same", "Id,id\nUP,low\n"),
        ("same", "id,id\n1,2\n"),
        ("same", "\nid,ID\n1,2\n"),
        ("gone", "x,a\n1,2\n"),
        ("made", "d,n\n1,2\n"),
        ("one", "v,w\n"),
    ] {
        let (code, stored, err) = scratch.import(table, content, &[]);
        let wanted = if table == "made" { 7 } else { 2 };
        assert_eq!((code, stored.as_str()), (wanted, ""), "{content:?}: {err}");
    }
    let (code, stored, err) = scratch.import("made", "id,n,d\n1,5,10\n", &[]);
    assert_eq!((code, stored.as_str()), (7, ""), "{err}");
    assert!(err.contains("column \"d\" is a generated column"), "{err}");

    // The notice on the header may find nobody who reads it. The rows are in all the same.
    let path = scratch.root.path().join("file.txt");
    std::fs::write(&path, "ID,id\nUP,low\n").expect("write the file");
    let mut child = binary(scratch.root.path())
        .args(["import", &scratch.uri, "-s", &scratch.schema, "-t", "same"])
        .arg("-f")
        .arg(&path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start ignatius");
    drop((child.stdout.take(), child.stderr.take()));
    assert_eq!(child.wait().expect("wait").code(), Some(0));
    let stored = scratch.sql(&format!("SELECT * FROM {}.same", scratch.schema));
    assert!(stored.contains("low,UP"), "{stored}");

    // A first line that is data is not repeated when none of it is a column.
    let (code, _, err) = scratch.import("same", "4711,private\n1,2\n", &[]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("none of them is a column"), "{err}");
    assert!(!err.contains("private"), "{err}");
}
