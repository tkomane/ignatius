//! Principal QA contract tests for `ignatius browse --after` with commas in keys.
//!
//! Exercises the compiled `ignatius` CLI against live PostgreSQL for boundaries
//! not covered by `src/cli/tests.rs` or `tests/crud_contract.rs`:
//! - single-column text PKs with empty, leading/trailing/repeated commas,
//!   unicode, newlines, quotes/backslashes, leading hyphens, and address-shaped
//!   keys across forward, `--desc`, `--prev`, and `--sort` pagination;
//! - composite PKs with joined vs repeated `--after`, commas in both columns,
//!   trailing empty value, and mismatched-count exit-`2` boundaries;
//! - addressed inheritance parents: keys literally ending in
//!   `,<real_oid>,(<block>,<item>)` (repeated and joined), literal rows with
//!   malformed non-numeric oid/ctid suffixes, duplicate comma-key refusal, and
//!   composite addressed pagination;
//! - unaddressed inheritance parents (column-level `SELECT` only): keeping
//!   address-shaped keys verbatim and refusing row-address args;
//! - keyless tables and views refusing `--after` with exit `2`.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ignatius-qa-browse-comma-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create temp root");
    dir
}

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

fn unique(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    format!(
        "{prefix}_{}_{}_{nanos}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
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

fn run_sql(root: &Path, uri: &str, sql: &str) {
    let out = binary(root)
        .args(["query", uri, "--allow-write", "-c", sql])
        .output()
        .expect("run sql");
    assert_eq!(code(&out), 0, "sql failed: {sql}\nstderr: {}", stderr(&out));
}

fn query_json(root: &Path, uri: &str, sql: &str) -> Value {
    let out = binary(root)
        .args(["query", uri, "-c", sql, "--format", "json"])
        .output()
        .expect("run query json");
    assert_eq!(code(&out), 0, "sql failed: {sql}\nstderr: {}", stderr(&out));
    serde_json::from_str(&stdout(&out)).expect("valid query json")
}

fn browse(root: &Path, uri: &str, table: &str, extra: &[&str]) -> Output {
    let mut cmd = binary(root);
    cmd.args(["browse", uri, "--table", table, "--format", "json"]);
    cmd.args(extra);
    cmd.output().expect("run browse")
}

fn browse_notes(body: &Value) -> Vec<String> {
    let note_col = body["columns"]
        .as_array()
        .and_then(|cols| cols.iter().position(|c| c == "note"))
        .expect("note column");
    body["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row[note_col].as_str().expect("note text").to_owned())
        .collect()
}

fn cursor_values(body: &Value) -> Option<Vec<String>> {
    body["next_cursor"]["pk_values"].as_array().map(|values| {
        values
            .iter()
            .map(|v| v.as_str().expect("cursor value text").to_owned())
            .collect()
    })
}

fn prev_cursor_values(body: &Value) -> Option<Vec<String>> {
    body["prev_cursor"]["pk_values"].as_array().map(|values| {
        values
            .iter()
            .map(|v| v.as_str().expect("prev cursor value text").to_owned())
            .collect()
    })
}

fn uri_with_user(uri: &str, user: &str, password: &str) -> String {
    let (scheme, rest) = uri.split_once("://").expect("uri scheme");
    let (_, host_and_db) = rest.split_once('@').expect("uri userinfo");
    format!("{scheme}://{user}:{password}@{host_and_db}")
}

fn drain_notes(
    root: &Path,
    uri: &str,
    table: &str,
    base_args: &[&str],
    joined: bool,
    limit: usize,
) -> Vec<String> {
    let mut seen = Vec::new();
    let mut after: Option<Vec<String>> = None;
    loop {
        let mut cmd = binary(root);
        cmd.args(["browse", uri, "--table", table, "--format", "json"]);
        cmd.args(base_args);
        if let Some(values) = &after {
            if joined {
                cmd.arg(format!("--after={}", values.join(",")));
            } else {
                for value in values {
                    cmd.arg(format!("--after={value}"));
                }
            }
        }
        let out = cmd.output().expect("run browse page");
        assert_eq!(
            code(&out),
            0,
            "{table} after={after:?} joined={joined}\nstderr: {}",
            stderr(&out)
        );
        let body: Value = serde_json::from_str(&stdout(&out)).expect("valid browse json");
        seen.extend(browse_notes(&body));
        assert!(
            seen.len() <= limit,
            "{table} looped or duplicated: {seen:?}"
        );
        after = cursor_values(&body);
        if after.is_none() {
            break;
        }
    }
    seen
}

#[test]
fn single_column_text_keys_edge_values_and_directions() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let root = root();
    let schema = unique("qa_bcomma_single");
    let table = format!("{schema}.items");
    let view = format!("{schema}.items_v");
    let keyless = format!("{schema}.keyless");

    let setup = format!(
        "CREATE SCHEMA {schema}; \
         CREATE TABLE {table} (id text COLLATE \"C\" PRIMARY KEY, rank int NOT NULL, note text NOT NULL); \
         INSERT INTO {table} (id, rank, note) VALUES \
           ('', 4, 'empty'), \
           (',,,', 2, 'tri_comma'), \
           (',16400,(0,1)', 5, 'leading_comma_addr'), \
           (',a', 1, 'leading_comma'), \
           ('-a,b', 7, 'leading_hyphen'), \
           ('O''Brien, \"Jr\"\\\\', 6, 'quotes_bslash'), \
           ('a,', 3, 'trailing_comma'), \
           ('line1,' || E'\\n' || 'line2', 8, 'newline'), \
           ('α,β', 9, 'unicode_greek'), \
           ('日本語,テスト', 10, 'unicode_cjk'); \
         CREATE VIEW {view} AS SELECT id, note FROM {table}; \
         CREATE TABLE {keyless} (id text, note text); \
         INSERT INTO {keyless} VALUES ('a,b', 'one'), ('c,d', 'two');"
    );
    run_sql(&root, &uri, &setup);

    let result = std::panic::catch_unwind(|| {
        // Ascending COLLATE "C" order across every tricky text value.
        let asc = vec![
            "empty",
            "tri_comma",
            "leading_comma_addr",
            "leading_comma",
            "leading_hyphen",
            "quotes_bslash",
            "trailing_comma",
            "newline",
            "unicode_greek",
            "unicode_cjk",
        ];
        assert_eq!(
            drain_notes(&root, &uri, &table, &["--page-size", "1"], true, asc.len()),
            asc
        );

        // Descending round-trip.
        let mut desc = asc.clone();
        desc.reverse();
        assert_eq!(
            drain_notes(
                &root,
                &uri,
                &table,
                &["--page-size", "1", "--desc"],
                true,
                desc.len(),
            ),
            desc
        );

        // Secondary --sort over comma/unicode/newline/empty keys.
        let by_rank = vec![
            "leading_comma",
            "tri_comma",
            "trailing_comma",
            "empty",
            "leading_comma_addr",
            "quotes_bslash",
            "leading_hyphen",
            "newline",
            "unicode_greek",
            "unicode_cjk",
        ];
        assert_eq!(
            drain_notes(
                &root,
                &uri,
                &table,
                &["--page-size", "1", "--sort", "rank"],
                true,
                by_rank.len(),
            ),
            by_rank
        );

        // --prev from the last row walks backwards through newline, empty, quotes, and hyphen.
        let last = browse(&root, &uri, &table, &["--page-size", "1", "--desc"]);
        assert_eq!(code(&last), 0, "stderr: {}", stderr(&last));
        let last_body: Value = serde_json::from_str(&stdout(&last)).expect("json");
        let mut back = browse_notes(&last_body);
        let mut prev_cursor = cursor_values(&last_body);
        while let Some(values) = prev_cursor {
            let out = browse(
                &root,
                &uri,
                &table,
                &[
                    "--page-size",
                    "1",
                    "--prev",
                    &format!("--after={}", values[0]),
                ],
            );
            assert_eq!(code(&out), 0, "after={values:?}\nstderr: {}", stderr(&out));
            let body: Value = serde_json::from_str(&stdout(&out)).expect("json");
            let page_notes = browse_notes(&body);
            if page_notes.is_empty() {
                break;
            }
            back.extend(page_notes);
            assert!(back.len() <= asc.len(), "{back:?}");
            prev_cursor = prev_cursor_values(&body);
        }
        assert_eq!(back, desc);

        // Explicit empty string via `--after ""` (not only `--after=`) advances past ''.
        let after_empty = browse(&root, &uri, &table, &["--page-size", "1", "--after", ""]);
        assert_eq!(code(&after_empty), 0, "stderr: {}", stderr(&after_empty));
        let after_empty_body: Value = serde_json::from_str(&stdout(&after_empty)).expect("json");
        assert_eq!(browse_notes(&after_empty_body), vec!["tri_comma"]);

        // Single-column non-addressed table rejects repeated --after with exit 2.
        for bad_args in [
            &["--after", "a", "--after", "b"][..],
            &["--after", "a,b", "--after", "16400", "--after", "(0,1)"][..],
        ] {
            let bad = browse(&root, &uri, &table, bad_args);
            assert_eq!(code(&bad), 2, "{bad_args:?} stderr: {}", stderr(&bad));
        }

        // Keyless table and view reject --after with a comma with exit 2.
        for relation in [&keyless, &view] {
            let bad = browse(&root, &uri, relation, &["--after", "a,b"]);
            assert_eq!(code(&bad), 2, "{relation} stderr: {}", stderr(&bad));
        }
    });

    run_sql(
        &root,
        &uri,
        &format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
    );
    let _ = std::fs::remove_dir_all(&root);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn composite_key_joined_repeated_and_mismatch_boundaries() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let root = root();
    let schema = unique("qa_bcomma_comp");
    let plain = format!("{schema}.plain");
    let commas = format!("{schema}.commas");

    let setup = format!(
        "CREATE SCHEMA {schema}; \
         CREATE TABLE {plain} (k1 int, k2 text COLLATE \"C\", note text NOT NULL, PRIMARY KEY (k1, k2)); \
         INSERT INTO {plain} VALUES (1, '', 'one_empty'), (1, 'a', 'one_a'), (2, 'b', 'two_b'); \
         CREATE TABLE {commas} (k1 text COLLATE \"C\", k2 text COLLATE \"C\", note text NOT NULL, PRIMARY KEY (k1, k2)); \
         INSERT INTO {commas} VALUES ('a,1', 'x,1', 'c1'), ('a,1', 'x,2', 'c2'), ('b,2', 'y,3', 'c3');"
    );
    run_sql(&root, &uri, &setup);

    let result = std::panic::catch_unwind(|| {
        // Joined composite key without internal commas works, including trailing empty value `1,`.
        assert_eq!(
            drain_notes(&root, &uri, &plain, &["--page-size", "1"], true, 3),
            vec!["one_empty", "one_a", "two_b"]
        );

        // Repeated --after handles commas inside BOTH columns of a composite key.
        assert_eq!(
            drain_notes(&root, &uri, &commas, &["--page-size", "1"], false, 3),
            vec!["c1", "c2", "c3"]
        );

        // Mismatched value counts exit 2 for both joined and repeated forms.
        for (tbl, bad_args) in [
            (&plain, &["--after", "onlyone"][..]),
            (&plain, &["--after="][..]),
            (&plain, &["--after", "1"][..]),
            (
                &plain,
                &["--after", "1", "--after", "a", "--after", "extra"][..],
            ),
            (
                &plain,
                &[
                    "--after", "1", "--after", "a", "--after", "16400", "--after", "(0,1)",
                ][..],
            ),
            (&commas, &["--after", "a,1,x,1"][..]),
        ] {
            let bad = browse(&root, &uri, tbl, bad_args);
            assert_eq!(code(&bad), 2, "{tbl} {bad_args:?} stderr: {}", stderr(&bad));
        }
    });

    run_sql(
        &root,
        &uri,
        &format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
    );
    let _ = std::fs::remove_dir_all(&root);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn inheritance_parent_disambiguates_address_shaped_keys_and_rejects_bad_suffixes() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let root = root();
    let schema = unique("qa_bcomma_inh");
    let parent = format!("{schema}.parent");
    let child = format!("{schema}.child");
    let comp_parent = format!("{schema}.comp_parent");
    let comp_child = format!("{schema}.comp_child");

    let setup = format!(
        "CREATE SCHEMA {schema}; \
         CREATE TABLE {parent} (id text COLLATE \"C\" PRIMARY KEY, note text NOT NULL); \
         CREATE TABLE {child} () INHERITS ({parent}); \
         INSERT INTO {parent} VALUES ('seed', 'seed_p'); \
         INSERT INTO {parent} VALUES \
           ('16400,(0,1)', 'no_leading_comma'), \
           ('a,16400,()', 'empty_ctid'), \
           ('a,16400,(0, 1)', 'space_ctid'), \
           ('a,16400,(0,)', 'missing_item'), \
           ('a,16400,(,1)', 'missing_block'), \
           ('a,16400,(0,1,2)', 'triple_ctid'), \
           ('a,16400,(x,1)', 'alpha_block'), \
           ('a,notanoid,(0,1)', 'alpha_oid'); \
         CREATE TABLE {comp_parent} (k1 text COLLATE \"C\", k2 text COLLATE \"C\", note text NOT NULL, PRIMARY KEY (k1, k2)); \
         CREATE TABLE {comp_child} () INHERITS ({comp_parent}); \
         INSERT INTO {comp_parent} VALUES ('a,1', 'x,1', 'cp1'), ('b', 'y', 'cp2'); \
         INSERT INTO {comp_child} VALUES ('a,1', 'x,1', 'cc1');"
    );
    run_sql(&root, &uri, &setup);

    // Grab the real (tableoid, ctid) of seed_p and insert parent + child rows whose PK
    // literally ends with `,<real_tableoid>,<real_ctid>`.
    let addr_json = query_json(
        &root,
        &uri,
        &format!("SELECT tableoid::text AS oid, ctid::text AS tid FROM {parent} WHERE id = 'seed'"),
    );
    let real_oid = addr_json[0]["rows"][0]["oid"]
        .as_str()
        .expect("tableoid")
        .to_owned();
    let real_ctid = addr_json[0]["rows"][0]["tid"]
        .as_str()
        .expect("ctid")
        .to_owned();
    let lookalike_key = format!("z,{real_oid},{real_ctid}");
    run_sql(
        &root,
        &uri,
        &format!(
            "INSERT INTO {parent} VALUES ('{lookalike_key}', 'lookalike_p'); \
             INSERT INTO {child} VALUES ('{lookalike_key}', 'lookalike_c');"
        ),
    );

    let result = std::panic::catch_unwind(|| {
        // Expected COLLATE "C" order for parent + child rows.
        let expected = vec![
            "no_leading_comma",
            "empty_ctid",
            "missing_block",
            "space_ctid",
            "missing_item",
            "triple_ctid",
            "alpha_block",
            "alpha_oid",
            "seed_p",
            "lookalike_p",
            "lookalike_c",
        ];

        // Repeated --after unambiguously passes lookalike keys and addresses.
        assert_eq!(
            drain_notes(
                &root,
                &uri,
                &parent,
                &["--page-size", "1"],
                false,
                expected.len(),
            ),
            expected
        );

        // Joined --after peels only the outer ,<real_oid>,<real_ctid> suffix.
        assert_eq!(
            drain_notes(
                &root,
                &uri,
                &parent,
                &["--page-size", "1"],
                true,
                expected.len(),
            ),
            expected
        );

        // Every malformed non-numeric oid / bad ctid row key passed as a single --after
        // is NOT split into a row address: it matches the literal row and advances.
        let malformed_order = [
            ("16400,(0,1)", "empty_ctid"),
            ("a,16400,()", "missing_block"),
            ("a,16400,(,1)", "space_ctid"),
            ("a,16400,(0, 1)", "missing_item"),
            ("a,16400,(0,)", "triple_ctid"),
            ("a,16400,(0,1,2)", "alpha_block"),
            ("a,16400,(x,1)", "alpha_oid"),
            ("a,notanoid,(0,1)", "seed_p"),
        ];
        for (key, next_note) in malformed_order {
            let out = browse(
                &root,
                &uri,
                &parent,
                &["--page-size", "1", &format!("--after={key}")],
            );
            assert_eq!(code(&out), 0, "key={key:?}\nstderr: {}", stderr(&out));
            let body: Value = serde_json::from_str(&stdout(&out)).expect("json");
            assert_eq!(browse_notes(&body), vec![next_note], "key={key:?}");
        }

        // Plain duplicate comma-bearing key alone (without an address suffix) fails with exit 2.
        let dup_plain_key = "d,up";
        run_sql(
            &root,
            &uri,
            &format!(
                "INSERT INTO {parent} VALUES ('{dup_plain_key}', 'dup_p'); \
                 INSERT INTO {child} VALUES ('{dup_plain_key}', 'dup_c');"
            ),
        );
        let dup_plain = browse(
            &root,
            &uri,
            &parent,
            &["--page-size", "1", &format!("--after={dup_plain_key}")],
        );
        assert_eq!(code(&dup_plain), 2, "stderr: {}", stderr(&dup_plain));

        // Documented disambiguation: when a key literally ends in ,<oid>,(<block>,<item>),
        // a single --after splits the trailing address suffix; repeating --after with the
        // row's own (tableoid, ctid) unambiguously advances past the parent copy to the child.
        let lookalike_addrs = query_json(
            &root,
            &uri,
            &format!(
                "SELECT tableoid::text AS oid, ctid::text AS tid FROM {parent} \
                 WHERE id = '{lookalike_key}' ORDER BY tableoid, ctid"
            ),
        );
        let p_oid = lookalike_addrs[0]["rows"][0]["oid"]
            .as_str()
            .expect("parent oid");
        let p_tid = lookalike_addrs[0]["rows"][0]["tid"]
            .as_str()
            .expect("parent tid");
        let exact_rep = browse(
            &root,
            &uri,
            &parent,
            &[
                "--page-size",
                "1",
                &format!("--after={lookalike_key}"),
                &format!("--after={p_oid}"),
                &format!("--after={p_tid}"),
            ],
        );
        assert_eq!(code(&exact_rep), 0, "stderr: {}", stderr(&exact_rep));
        let exact_rep_body: Value = serde_json::from_str(&stdout(&exact_rep)).expect("json");
        assert_eq!(browse_notes(&exact_rep_body), vec!["lookalike_c"]);

        // Passing only lookalike_key as a single --after splits off ,<real_oid>,<real_ctid>
        // (matching `id > 'z'`), so it lands on lookalike_p rather than lookalike_c.
        let single_lookalike = browse(
            &root,
            &uri,
            &parent,
            &["--page-size", "1", &format!("--after={lookalike_key}")],
        );
        assert_eq!(
            code(&single_lookalike),
            0,
            "stderr: {}",
            stderr(&single_lookalike)
        );
        let single_lookalike_body: Value =
            serde_json::from_str(&stdout(&single_lookalike)).expect("json");
        assert_eq!(browse_notes(&single_lookalike_body), vec!["lookalike_p"]);

        run_sql(
            &root,
            &uri,
            &format!("DELETE FROM {parent} WHERE id = '{dup_plain_key}'"),
        );

        // Composite addressed parent: repeated --after handles commas in both PK columns.
        assert_eq!(
            drain_notes(&root, &uri, &comp_parent, &["--page-size", "1"], false, 3),
            vec!["cp1", "cc1", "cp2"]
        );

        // Composite addressed parent: joined cursor with internal commas exits 2.
        let first_comp = browse(&root, &uri, &comp_parent, &["--page-size", "1"]);
        assert_eq!(code(&first_comp), 0, "stderr: {}", stderr(&first_comp));
        let first_comp_body: Value = serde_json::from_str(&stdout(&first_comp)).expect("json");
        let comp_cursor = cursor_values(&first_comp_body).expect("cursor");
        let bad_joined_comp = browse(
            &root,
            &uri,
            &comp_parent,
            &["--after", &comp_cursor.join(",")],
        );
        assert_eq!(
            code(&bad_joined_comp),
            2,
            "stderr: {}",
            stderr(&bad_joined_comp)
        );

        // Composite addressed parent: duplicate key alone exits 2.
        let dup_comp = browse(
            &root,
            &uri,
            &comp_parent,
            &["--after", "a,1", "--after", "x,1"],
        );
        assert_eq!(code(&dup_comp), 2, "stderr: {}", stderr(&dup_comp));

        // Out-of-range numeric oid, block, and item suffixes stay part of the single key
        // instead of reaching PostgreSQL as invalid row addresses.
        let overflow_cases = [
            ("m,16400,(0,65536)", "overflow_item", "overflow_block"),
            ("m,16400,(4294967296,1)", "overflow_block", "overflow_oid"),
            ("m,99999999999,(0,1)", "overflow_oid", "seed_p"),
        ];
        for (key, note, _) in overflow_cases {
            run_sql(
                &root,
                &uri,
                &format!("INSERT INTO {parent} VALUES ('{key}', '{note}');"),
            );
        }
        for (key, _, next_note) in overflow_cases {
            let overflow_out = browse(
                &root,
                &uri,
                &parent,
                &["--page-size", "1", &format!("--after={key}")],
            );
            assert_eq!(
                code(&overflow_out),
                0,
                "overflow key={key:?} stderr: {}",
                stderr(&overflow_out)
            );
            let overflow_body: Value = serde_json::from_str(&stdout(&overflow_out)).expect("json");
            assert_eq!(browse_notes(&overflow_body), vec![next_note], "key={key:?}");
        }
    });

    run_sql(
        &root,
        &uri,
        &format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
    );
    let _ = std::fs::remove_dir_all(&root);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn unaddressed_inheritance_parent_keeps_address_shaped_keys_verbatim() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let root = root();
    let schema = unique("qa_bcomma_unaddr");
    let role = unique("qa_bcomma_role");
    let password = "qa_synthetic_password_do_not_use";
    let parent = format!("{schema}.parent");
    let child = format!("{schema}.child");

    let setup = format!(
        "CREATE ROLE {role} LOGIN PASSWORD '{password}'; \
         CREATE SCHEMA {schema}; \
         CREATE TABLE {parent} (id text COLLATE \"C\" PRIMARY KEY, note text NOT NULL); \
         CREATE TABLE {child} () INHERITS ({parent}); \
         INSERT INTO {parent} VALUES \
           ('a,b', 'dup_p'), \
           ('a,b,16400,(0,1)', 'addr_shaped'), \
           ('c,d', 'last'); \
         INSERT INTO {child} VALUES ('a,b', 'dup_c'); \
         GRANT USAGE ON SCHEMA {schema} TO {role}; \
         GRANT SELECT (id, note) ON {parent} TO {role};"
    );
    run_sql(&root, &uri, &setup);

    let limited = uri_with_user(&uri, &role, password);
    let result = std::panic::catch_unwind(|| {
        // Unique address-shaped key is NOT split as row address on an unaddressed parent.
        let out = browse(
            &root,
            &limited,
            &parent,
            &["--page-size", "1", "--after", "a,b,16400,(0,1)"],
        );
        assert_eq!(code(&out), 0, "stderr: {}", stderr(&out));
        let body: Value = serde_json::from_str(&stdout(&out)).expect("json");
        assert_eq!(browse_notes(&body), vec!["last"]);

        // Duplicate comma-bearing key is refused with exit 2.
        let dup = browse(
            &root,
            &limited,
            &parent,
            &["--page-size", "1", "--after", "a,b"],
        );
        assert_eq!(code(&dup), 2, "stderr: {}", stderr(&dup));

        // Passing row-address values explicitly is refused with exit 2.
        let addr_args = browse(
            &root,
            &limited,
            &parent,
            &[
                "--page-size",
                "1",
                "--after",
                "a,b",
                "--after",
                "16400",
                "--after",
                "(0,1)",
            ],
        );
        assert_eq!(code(&addr_args), 2, "stderr: {}", stderr(&addr_args));
    });

    run_sql(
        &root,
        &uri,
        &format!("DROP SCHEMA IF EXISTS {schema} CASCADE; DROP ROLE IF EXISTS {role};"),
    );
    let _ = std::fs::remove_dir_all(&root);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

/// The flags in the cursor lines, pasted into a shell, reach every row once, and lead
/// back again. A key that looks like a label is the one that a label would have spoiled.
#[cfg(unix)]
#[test]
fn a_printed_cursor_pasted_into_a_shell_continues_the_walk() {
    let Some(uri) = uri_or_skip() else { return };
    let root = tempfile::tempdir().expect("temp dir");
    let table = unique("browse_paste");
    run_sql(
        root.path(),
        &uri,
        &format!(
            "CREATE TABLE {table} (k text, n int, note text, PRIMARY KEY (k, n)); \
             INSERT INTO {table} SELECT k, 1, 'n' || row_number() OVER (ORDER BY k, 1) FROM (VALUES \
             (''), ('!hist'), ('k=!hist'), ('a,b'), ('it''s \"$HOME\" `x`'), ('-v'), ('null'), \
             (E'two\\nlines'), (E'back\\\\n'), (E'\\x1b[31mred'), (E'\\u202ebidi'), ('caf\u{e9}')) v(k)"
        ),
    );
    let page = |format: &str, flags: &str| {
        let script = format!(
            "exec \"$0\" browse \"$1\" --table {table} --page-size 1 --format {format} {flags}"
        );
        let mut command = Command::new("bash");
        for (name, value) in binary(root.path()).get_envs() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let output = command
            .args(["-c", &script, env!("CARGO_BIN_EXE_ignatius"), &uri])
            .output()
            .expect("run bash");
        assert_eq!(code(&output), 0, "{flags}: {}", stderr(&output));
        stdout(&output)
    };
    let line = |page: &str, name: &str| {
        page.lines()
            .find_map(|line| line.strip_prefix(name).map(str::to_owned))
    };
    let note = |page: &str| {
        let at = page.rfind("note=").expect("a row");
        page[at + 5..].trim_end().to_owned()
    };

    let mut shown = page("plain", "");
    let mut notes = vec![note(&shown)];
    while let Some(flags) = line(&shown, "next_cursor=") {
        shown = page("plain", &flags);
        let table = page("table", &flags);
        for (plain, name) in [
            ("next_cursor=", "next_cursor: "),
            ("prev_cursor=", "prev_cursor: "),
        ] {
            assert_eq!(line(&shown, plain), line(&table, name));
        }
        notes.push(note(&shown));
        assert!(notes.len() <= 12, "{notes:?}");
    }
    notes.sort_unstable();
    notes.dedup();
    assert_eq!(notes.len(), 12, "{notes:?}");

    let last = note(&shown);
    let back = page("plain", &line(&shown, "prev_cursor=").expect("a way back"));
    assert_ne!(note(&back), last);
    let again = page("plain", &line(&back, "next_cursor=").expect("a way on"));
    assert_eq!(note(&again), last);
    run_sql(root.path(), &uri, &format!("DROP TABLE {table}"));
}
