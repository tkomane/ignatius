//! QA contract: `ignatius seed` fills a large table whose text key has fewer different values
//! to draw than rows, with every row, and without a search for each row.
//!
//! It needs the server that `IGNATIUS_TEST_PG_URI` names. Without it the test skips.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output};
use std::time::{Duration, Instant};

fn ignatius(args: &[&str]) -> Output {
    let state = tempfile::tempdir().expect("private state");
    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .args(args)
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path())
        .env("IGNATIUS_NO_SETUP", "1")
        .output()
        .expect("run the client");
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

struct Schema<'a>(&'a str, String);

impl Drop for Schema<'_> {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.1);
        ignatius(&["query", self.0, "-c", &drop]);
    }
}

/// The time is measured against the same table without the key, so that a slow machine
/// changes nothing. Drawing again for each row took over twenty times as long.
#[test]
fn live_a_large_table_with_a_partial_text_key_is_filled_in_full_and_soon() {
    const ROWS: &str = "100000";
    let uri = match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => uri,
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return;
        }
    };
    let schema = Schema(&uri, format!("qa_used_up_{}", std::process::id()));
    let name = &schema.1;
    ignatius(&[
        "query",
        &uri,
        "-c",
        &format!(
            "CREATE SCHEMA {name};
             CREATE TABLE {name}.plain (id int PRIMARY KEY, email text, gone timestamptz);
             CREATE TABLE {name}.keyed (LIKE {name}.plain INCLUDING ALL);
             CREATE UNIQUE INDEX ON {name}.keyed (email) WHERE gone IS NULL;"
        ),
    ]);
    let keyed = format!("{name}.keyed");
    let script = |table: &str| {
        let time = |_| {
            let start = Instant::now();
            ignatius(&["seed", &uri, "-t", table, "-n", ROWS]);
            start.elapsed()
        };
        (0..2).map(time).min().expect("two runs")
    };
    let without = script(&format!("{name}.plain"));
    let with = script(&keyed);
    let limit = without.max(Duration::from_millis(100)) * 20;
    assert!(with < limit, "{with:?} with the key, {without:?} without");

    ignatius(&["seed", &uri, "-t", &keyed, "-n", ROWS, "--insert"]);
    let count = format!("SELECT count(*) AS n FROM {keyed}");
    let counted = ignatius(&["query", &uri, "-c", &count, "--format", "csv"]);
    let counted = String::from_utf8_lossy(&counted.stdout).into_owned();
    assert_eq!(counted.trim().lines().last(), Some(ROWS), "{counted}");
}
