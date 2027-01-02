//! QA contract: a snapshot names a schema that is there, down to its case. One that holds
//! nothing is no mistake, and one that is gone is never called unchanged.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output};

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

#[test]
fn an_empty_schema_has_a_snapshot_and_a_wrong_or_lost_name_has_none() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .args(args)
            .env("IGNATIUS_CONFIG_DIR", root.path().join("config"))
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .output()
            .expect("run ignatius")
    };
    let sql = |sql: &str| {
        let output = run(&["query", &uri, "-c", sql]);
        let err = String::from_utf8_lossy(&output.stderr);
        assert_eq!(code(&output), 0, "{sql}: {err}");
    };
    let name = format!("QA \"snap\" {}", std::process::id());
    let quoted = format!("\"{}\"", name.replace('"', "\"\""));
    sql(&format!("CREATE SCHEMA {quoted}"));

    let file = root.path().join("baseline.json").display().to_string();
    let wrong = root.path().join("wrong.json");
    let capture = |schema: &str, file: &str| {
        code(&run(&[
            "snapshot", "capture", &uri, "-s", schema, "-o", file,
        ]))
    };
    let check = |more: &[&str]| {
        let mut args = vec!["snapshot", "check", uri.as_str(), "--against", &file];
        args.extend(more);
        code(&run(&args))
    };
    let captured = capture(&name, &file);
    let unchanged = check(&[]);
    sql(&format!("CREATE TABLE {quoted}.t (id int)"));
    let changed = check(&["--fail-on", "any"]);
    let other_case = capture(&name.to_lowercase(), &wrong.display().to_string());
    sql(&format!("DROP SCHEMA {quoted} CASCADE"));
    let lost = check(&["--fail-on", "never"]);

    assert_eq!(
        (captured, unchanged, changed, other_case, lost),
        (0, 0, 1, 2, 2)
    );
    assert!(!wrong.exists(), "a refused snapshot leaves no file");
}
