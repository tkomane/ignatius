//! QA contract: `snapshot check --schema` reads out of any file what a capture of that
//! schema holds: the same fingerprint, the same findings, and nothing of the neighbours.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn ignatius(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .args(args)
        .env("IGNATIUS_CONFIG_DIR", root.join("config"))
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .output()
        .expect("run ignatius")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("read a snapshot"))
        .expect("a snapshot is JSON")
}

fn write(path: &Path, value: &Value) {
    std::fs::write(path, value.to_string()).expect("write a snapshot");
}

/// The file alone shows the mistake, so no server is asked and no report is written.
#[test]
fn a_file_of_another_schema_is_refused_before_any_connection() {
    let root = tempfile::tempdir().expect("temp dir");
    let file = root.path().join("held.json");
    let report = root.path().join("report.json");
    write(
        &file,
        &json!({
            "schema_version": 1, "schema_filter": "Sales \"EU\"", "fingerprint_sha256": "",
            "tables": [], "views": [], "sequences": [], "enums": [], "truncated": false
        }),
    );
    let (file, out) = (file.display().to_string(), report.display().to_string());

    // The same name in another case is another schema.
    for schema in ["public", "sales \"eu\"", "\"Sales \"\"EU\"\"\""] {
        let output = ignatius(
            root.path(),
            &[
                "snapshot",
                "check",
                "postgres://nobody@127.0.0.1:1/none",
                "--against",
                &file,
                "-s",
                schema,
                "--fail-on",
                "never",
                "-f",
                "json",
                "-o",
                &out,
            ],
        );
        let err = String::from_utf8_lossy(&output.stderr);

        assert_eq!(code(&output), 2, "{schema}: {err}");
        assert!(err.contains(r#"only the schema "Sales ""EU""""#), "{err}");
        assert!(output.stdout.is_empty() && !report.exists(), "{schema}");
    }
}

#[test]
fn one_schema_out_of_any_file_is_what_a_capture_of_it_holds() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let run = |args: &[&str]| ignatius(root.path(), args);
    let sql = |sql: &str| {
        let output = run(&["query", &uri, "-c", sql]);
        let err = String::from_utf8_lossy(&output.stderr);
        assert_eq!(code(&output), 0, "{sql}: {err}");
    };
    let id = std::process::id();
    let name = format!("QA \"one\" {id}");
    let quoted = format!("\"{}\"", name.replace('"', "\"\""));
    let parent = format!("qa_one_parent_{id}");
    sql(&format!(
        "CREATE SCHEMA {parent}; CREATE SCHEMA {quoted}; \
         CREATE TABLE {parent}.p (id int PRIMARY KEY) PARTITION BY RANGE (id); \
         CREATE TABLE {parent}.p1 PARTITION OF {parent}.p FOR VALUES FROM (0) TO (9); \
         CREATE TYPE {quoted}.\"Mood\" AS ENUM ('up', 'down'); \
         CREATE SEQUENCE {quoted}.s; \
         CREATE TABLE {quoted}.\"T t\" (id int PRIMARY KEY, p_id int, m {quoted}.\"Mood\", \
             CONSTRAINT t_p_id_fkey FOREIGN KEY (p_id) REFERENCES {parent}.p); \
         CREATE VIEW {quoted}.v AS SELECT id FROM {quoted}.\"T t\""
    ));
    let capture = |file: &str, more: &[&str]| -> PathBuf {
        let path = root.path().join(file);
        let out = path.display().to_string();
        let mut args = vec!["snapshot", "capture", &uri, "-f", "json", "-o", &out];
        args.extend(more);
        assert_eq!(code(&run(&args)), 0, "{file}");
        path
    };
    let check = |file: &Path, more: &[&str]| -> (i32, Value, String) {
        let file = file.display().to_string();
        let mut args = vec!["snapshot", "check", &uri, "--against", &file, "-s", &name];
        args.extend(["-f", "json"]);
        args.extend(more);
        let output = run(&args);
        let report = serde_json::from_slice(&output.stdout).expect("the report is JSON");
        let err = String::from_utf8_lossy(&output.stderr).into_owned();
        (code(&output), report, err)
    };
    let whole = capture("whole.json", &[]);
    let alone = capture("alone.json", &["-s", &name]);
    let fingerprint = &read(&alone)["fingerprint_sha256"];

    // As 0.1.0-rc.5 wrote it: the copy of the key for the partition, and no mark.
    let old = root.path().join("old.json");
    let mut value = read(&whole);
    let fields = value.as_object_mut().expect("an object");
    fields.remove("declared_keys_only");
    for table in value["tables"].as_array_mut().expect("tables") {
        if table["schema"] == name.as_str() {
            let keys = table["constraints"].as_array_mut().expect("constraints");
            keys.push(json!({
                "name": "t_p_id_fkey_1", "kind": "FOREIGN KEY",
                "definition": format!("FOREIGN KEY (p_id) REFERENCES {parent}.p1(id)")
            }));
        }
    }
    write(&old, &value);
    // As one that stopped at its limit, somewhere in another schema.
    let limited = root.path().join("limited.json");
    let mut value = read(&whole);
    value["truncated"] = json!(true);
    write(&limited, &value);

    for file in [&whole, &alone, &old] {
        let (status, report, err) = check(file, &["--fail-on", "any"]);
        assert_eq!(status, 0, "{}: {report} {err}", file.display());
        assert_eq!(&report["expected_fingerprint"], fingerprint, "{report}");
        assert_eq!(&report["actual_fingerprint"], fingerprint, "{report}");
        assert_eq!(report["fingerprints_match"], true, "{report}");
        assert_eq!(report["incomplete"], false, "{report}");
        let note = report["note"].as_str().unwrap_or_default();
        assert_eq!(note.contains("t_p_id_fkey_1"), *file == old, "{report}");
    }

    // Nothing differs, but the file does not say where it stopped: no pass, and no drift.
    let (status, report, err) = check(&limited, &[]);
    assert_eq!((status, &report["incomplete"]), (1, &json!(true)), "{err}");
    assert_eq!(report["findings"], json!([]), "{report}");
    assert!(err.contains("is incomplete"), "{err}");
    assert_eq!(check(&limited, &["--fail-on", "never"]).0, 0);
    let file = limited.display().to_string();
    let args = ["snapshot", "check", &uri, "--against", &file, "-s", &name];
    let table = String::from_utf8_lossy(&run(&args).stdout).into_owned();
    assert!(table.contains("INCOMPLETE"), "{table}");
    assert!(!table.contains("DRIFT DETECTED"), "{table}");

    // The neighbour changes too, and only the named schema is reported.
    sql(&format!(
        "DROP VIEW {quoted}.v; ALTER TABLE {quoted}.\"T t\" ADD COLUMN extra int; \
         CREATE TABLE {parent}.more (id int)"
    ));
    let (status, report, err) = check(&whole, &["--fail-on", "any"]);
    let found: Vec<_> = report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .map(|finding| (finding["kind"].clone(), finding["object"].clone()))
        .collect();
    assert_eq!(status, 1, "{err}");
    assert_eq!(
        found,
        [
            (json!("view_dropped"), json!(format!("{name}.v"))),
            (json!("column_added"), json!(format!("{name}.T t.extra"))),
        ],
        "{report}"
    );

    sql(&format!(
        "DROP SCHEMA {quoted} CASCADE; DROP SCHEMA {parent} CASCADE"
    ));
    let (status, report, err) = check(&whole, &[]);
    assert_eq!((status, &report["breaking_count"]), (1, &json!(4)), "{err}");
    for finding in report["findings"].as_array().expect("findings") {
        let object = finding["object"].as_str().expect("an object name");
        assert!(object.starts_with(&name), "{report}");
    }
}
