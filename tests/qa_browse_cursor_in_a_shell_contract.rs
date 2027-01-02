//! QA contract: the flags that `ignatius browse` prints for the next and the previous
//! page name exactly the row they came from, once a real shell has read them.

#![cfg(unix)]
#![allow(clippy::print_stderr)]

use std::process::{Command, Output};

/// Keys that a shell, a flag parser or a terminal could take for something else.
const KEYS: &str = r#"VALUES (''), ('-5'), ('--after'), ('[null]'), ('~'), ('a,b'), (','),
    (' lead'), ('trail '), ('it''s'), ('"'), ('\'), ('\n'), ('\'''), ('!!'), ('$HOME'),
    ('$(echo no)'), ('`echo no`'), ('*'), ('k=v'), ('#'), ('a;b|c&d'), ('(0,1)'),
    (E'two\nlines'), (E'tab\tand\rreturn'), (E'\x1B[31mred\x1B[0m!'), (E'\x01F'),
    (E'\u202Eright to left'), (E'\u200B'), (E'\u0085'), ('é日本')"#;

fn shell(script: &str, uri: &str) -> Option<Output> {
    let root = tempfile::tempdir().expect("temp dir");
    let output = Command::new("bash")
        .args(["--noprofile", "--norc", "-c", script])
        .env("IG", env!("CARGO_BIN_EXE_ignatius"))
        .env("TARGET", uri)
        .env("LC_ALL", "C.UTF-8")
        .env("IGNATIUS_CONFIG_DIR", root.path().join("config"))
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .output();
    match output {
        Ok(output) => Some(output),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipping: bash is not installed");
            None
        }
        Err(error) => panic!("run bash: {error}"),
    }
}

fn text(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).expect("UTF-8")
}

#[test]
fn the_printed_flags_walk_through_every_key_in_both_directions() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let schema = format!("ignatius_qa_cursor_{}", std::process::id());
    let query = |sql: &str| {
        let sql = sql.replace('\'', r"'\''");
        shell(&format!("\"$IG\" query \"$TARGET\" -c '{sql}'"), &uri)
    };
    let Some(made) = query(&format!(
        "DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema}; \
         CREATE TABLE {schema}.one (k text COLLATE \"C\" PRIMARY KEY); \
         INSERT INTO {schema}.one {KEYS}; \
         CREATE TABLE {schema}.two (a text COLLATE \"C\", n int, PRIMARY KEY (a, n)); \
         INSERT INTO {schema}.two SELECT k, n FROM (SELECT k FROM {schema}.one ORDER BY k LIMIT 7) k, \
         generate_series(-1, 0) n"
    )) else {
        return;
    };
    text(&made);

    let walked = std::panic::catch_unwind(|| {
        for (table, format, rows) in [("one", "table", 31), ("two", "plain", 14)] {
            let page = |format: &str, flags: &str| {
                let script = format!(
                    "\"$IG\" browse \"$TARGET\" --table {schema}.{table} --page-size 1 \
                     --format {format} {flags}"
                );
                text(&shell(&script, &uri).expect("bash was there"))
            };
            let row = |flags: &str| {
                let page: serde_json::Value =
                    serde_json::from_str(&page("json", flags)).expect("JSON");
                page["rows"].as_array().expect("rows").first().cloned()
            };
            let cursor = |page: &str, name: &str| {
                page.lines()
                    .find_map(|line| line.strip_prefix(name))
                    .map(|rest| rest[1..].trim_start().to_owned())
            };
            let mut seen = Vec::new();
            let mut flags = String::new();
            loop {
                seen.push(row(&flags).expect("a row on each page"));
                let printed = page(format, &flags);
                if seen.len() > 1 {
                    let back = cursor(&printed, "prev_cursor").expect("a way back");
                    let before = row(&back);
                    assert_eq!(before.as_ref(), seen.get(seen.len() - 2), "{back}");
                }
                let Some(next) = cursor(&printed, "next_cursor") else {
                    break;
                };
                assert!(!next.contains(char::is_control), "{next:?}");
                flags = next;
                assert!(seen.len() <= rows, "{table} goes round: {flags}");
            }
            assert_eq!(seen.len(), rows, "{table}");
            for (place, one) in seen.iter().enumerate() {
                assert!(!seen[..place].contains(one), "{one} twice");
            }
        }
    });
    let _ = query(&format!("DROP SCHEMA {schema} CASCADE"));
    if let Err(panic) = walked {
        std::panic::resume_unwind(panic);
    }
}
