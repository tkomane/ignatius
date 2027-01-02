//! `snapshot check --schema` compares one schema, also with a file of the whole database.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output};

#[test]
fn one_schema_is_checked_against_a_file_of_the_whole_database() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let run = |args: &[&str]| -> Output {
        Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .args(args)
            .env("IGNATIUS_CONFIG_DIR", root.path().join("config"))
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .output()
            .expect("run ignatius")
    };
    let code = |args: &[&str]| run(args).status.code().expect("exited normally");
    let sql = |sql: &str| assert_eq!(code(&["query", &uri, "-c", sql]), 0, "{sql}");
    let (one, two) = (
        format!("one_schema_{}", std::process::id()),
        format!("two_schema_{}", std::process::id()),
    );
    sql(&format!(
        "CREATE SCHEMA {one} CREATE TABLE t (id int); CREATE SCHEMA {two} CREATE TABLE t (id int)"
    ));
    let whole = root.path().join("whole.json").display().to_string();
    let other = root.path().join("other.json").display().to_string();
    let captured = code(&["snapshot", "capture", &uri, "-f", "json", "-o", &whole]);
    let captured_other = code(&[
        "snapshot", "capture", &uri, "-s", &two, "-f", "json", "-o", &other,
    ]);
    let check = |file: &str| {
        code(&[
            "snapshot",
            "check",
            &uri,
            "--against",
            file,
            "-s",
            &one,
            "--fail-on",
            "any",
        ])
    };

    let unchanged = check(&whole);
    sql(&format!("DROP SCHEMA {two} CASCADE"));
    let changed_elsewhere = check(&whole);
    let another_schema = check(&other);
    sql(&format!("ALTER TABLE {one}.t ADD COLUMN extra int"));
    let changed = check(&whole);
    sql(&format!("DROP SCHEMA {one} CASCADE"));
    let gone = check(&whole);

    assert_eq!((captured, captured_other), (0, 0));
    assert_eq!(
        (unchanged, changed_elsewhere, another_schema, changed, gone),
        (0, 0, 2, 1, 1)
    );
}
