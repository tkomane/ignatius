//! Acceptance contract for Feature 053: keyset-paginated data browser & batch CRUD.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn binary(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command.env("IGNATIUS_CONFIG_DIR", root);
    command.env("IGNATIUS_DATA_DIR", root.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
        "PGPASSFILE",
    ] {
        command.env_remove(key);
    }
    command
}

fn root() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ignatius-crud-contract-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create temp root");
    dir
}

fn uri_or_skip() -> String {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => uri,
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            String::new()
        }
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

#[test]
fn browse_command_paginates_by_keyset_and_protects_output_files() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let root = root();

    // 1. Page 1 of seeded orders table limited to 2 rows returns has_more + next_cursor
    let page1 = binary(&root)
        .args([
            "browse",
            &uri,
            "--table",
            "public.orders",
            "--page-size",
            "2",
            "--format",
            "json",
        ])
        .output()
        .expect("run browse page 1");
    assert_eq!(code(&page1), 0, "stderr: {}", stderr(&page1));
    let body1: serde_json::Value =
        serde_json::from_str(&stdout(&page1)).expect("valid browse json");
    assert_eq!(body1["schema"], "public");
    assert_eq!(body1["table"], "orders");
    let rows1 = body1["rows"].as_array().expect("rows array");
    assert!(!rows1.is_empty(), "orders fixture must yield rows");
    assert_eq!(body1["page_size"], 2);

    // 2. The orders fixture has more than one page, so there is a next cursor,
    // and it leads to rows that the first page did not have.
    assert_eq!(rows1.len(), 2, "{body1}");
    assert_eq!(body1["has_more"], true, "{body1}");
    let cursor_arg = body1["next_cursor"]["pk_values"]
        .as_array()
        .expect("the values of the next cursor")
        .iter()
        .map(|value| value.as_str().expect("a cursor value is text"))
        .collect::<Vec<_>>()
        .join(",");
    let page2 = binary(&root)
        .args([
            "browse",
            &uri,
            "--table",
            "orders",
            "--page-size",
            "2",
            "--after",
            &cursor_arg,
            "--format",
            "json",
        ])
        .output()
        .expect("run browse page 2");
    assert_eq!(code(&page2), 0, "stderr: {}", stderr(&page2));
    let body2: serde_json::Value =
        serde_json::from_str(&stdout(&page2)).expect("valid browse json");
    let rows2 = body2["rows"].as_array().expect("rows array");
    assert!(!rows2.is_empty(), "{body2}");
    assert!(rows2.iter().all(|row| !rows1.contains(row)), "{body2}");

    // 3. Atomic file write + overwrite protection
    let out_path = root.join("browse.json");
    let write_ok = binary(&root)
        .args([
            "browse",
            &uri,
            "--table",
            "public.orders",
            "--page-size",
            "3",
            "--format",
            "json",
            "-o",
            out_path.to_str().expect("utf8"),
        ])
        .output()
        .expect("write browse output");
    assert_eq!(code(&write_ok), 0, "stderr: {}", stderr(&write_ok));

    let overwrite = binary(&root)
        .args([
            "browse",
            &uri,
            "--table",
            "public.orders",
            "--format",
            "json",
            "-o",
            out_path.to_str().expect("utf8"),
        ])
        .output()
        .expect("refuse overwrite");
    assert_ne!(code(&overwrite), 0);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn browse_command_paginates_text_keys_containing_commas() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let root = root();
    let schema = format!(
        "browse_comma_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    );
    let setup_sql = format!(
        "CREATE SCHEMA {schema}; \
         CREATE TABLE {schema}.items (id text COLLATE \"C\" PRIMARY KEY, note text); \
         INSERT INTO {schema}.items VALUES \
           (',', 'comma'), \
           ('a,b', 'ab'), \
           ('a,b,16400,(0,1)', 'looks_like_addr'), \
           ('a,c', 'ac'), \
           ('d', 'plain'); \
         CREATE TABLE {schema}.comp (k1 int, k2 text COLLATE \"C\", note text, PRIMARY KEY (k1, k2)); \
         INSERT INTO {schema}.comp VALUES \
           (1, 'x,1', 'cx1'), \
           (1, 'x,2', 'cx2'), \
           (2, 'y', 'cy'); \
         CREATE TABLE {schema}.parent (id text COLLATE \"C\" PRIMARY KEY, note text); \
         CREATE TABLE {schema}.child () INHERITS ({schema}.parent); \
         INSERT INTO {schema}.parent VALUES ('a,b', 'p1'), ('c,d', 'p2'); \
         INSERT INTO {schema}.child VALUES ('a,b', 'c1'), ('e,f', 'c2');"
    );
    let run_sql = |sql: &str| {
        let out = binary(&root)
            .args(["query", &uri, "--allow-write", "-c", sql])
            .output()
            .expect("run sql");
        assert_eq!(code(&out), 0, "stderr: {}", stderr(&out));
    };
    run_sql(&setup_sql);

    let result = std::panic::catch_unwind(|| {
        let read_all = |table: &str, joined: bool, expected_notes: &[&str]| {
            let mut seen = Vec::new();
            let mut after: Option<Vec<String>> = None;
            loop {
                let mut cmd = binary(&root);
                cmd.args([
                    "browse",
                    &uri,
                    "--table",
                    table,
                    "--page-size",
                    "1",
                    "--format",
                    "json",
                ]);
                if let Some(values) = &after {
                    if joined {
                        cmd.args(["--after", &values.join(",")]);
                    } else {
                        for value in values {
                            cmd.args(["--after", value]);
                        }
                    }
                }
                let out = cmd.output().expect("run browse");
                assert_eq!(code(&out), 0, "{table} stderr: {}", stderr(&out));
                let body: serde_json::Value =
                    serde_json::from_str(&stdout(&out)).expect("valid browse json");
                let note_col = body["columns"]
                    .as_array()
                    .and_then(|cols| cols.iter().position(|c| c == "note"))
                    .expect("note column");
                for row in body["rows"].as_array().expect("rows") {
                    seen.push(row[note_col].as_str().expect("note").to_owned());
                }
                assert!(seen.len() <= expected_notes.len() + 1, "{table}: {seen:?}");
                let Some(next) = body["next_cursor"]["pk_values"].as_array() else {
                    break;
                };
                after = Some(
                    next.iter()
                        .map(|v| v.as_str().expect("cursor text").to_owned())
                        .collect(),
                );
            }
            assert_eq!(seen, expected_notes, "{table} joined={joined}");
        };

        // 1. Single-column text PK with commas, including a value shaped like a row address.
        read_all(
            &format!("{schema}.items"),
            true,
            &["comma", "ab", "looks_like_addr", "ac", "plain"],
        );
        // 2. Composite PK where the second column holds commas (repeated --after).
        read_all(&format!("{schema}.comp"), false, &["cx1", "cx2", "cy"]);
        // 3. Single-column text PK with commas on an inheritance parent: joined and repeated.
        read_all(&format!("{schema}.parent"), true, &["p1", "c1", "p2", "c2"]);
        read_all(
            &format!("{schema}.parent"),
            false,
            &["p1", "c1", "p2", "c2"],
        );

        // 4. Composite PK with a comma-bearing value passed unsplit in one --after exits 2.
        let bad = binary(&root)
            .args([
                "browse",
                &uri,
                "--table",
                &format!("{schema}.comp"),
                "--after",
                "1,x,1",
                "--format",
                "json",
            ])
            .output()
            .expect("run malformed composite browse");
        assert_eq!(code(&bad), 2, "stderr: {}", stderr(&bad));
    });

    let _ = binary(&root)
        .args([
            "query",
            &uri,
            "--allow-write",
            "-c",
            &format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
        ])
        .output();
    let _ = std::fs::remove_dir_all(&root);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}
