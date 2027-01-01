//! Commands that must not claim success for a wrong or incomplete answer.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::activity::{BackendProcess, ServerActivitySnapshot};
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::crud::{BrowseRequest, KeysetCursor, PageDirection, SortOrder};
use ignatius::diagnostics::Diagnostic;
use ignatius::postgres::crud::BrowsePageResult;
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{Execution, ExecutionStatus, JobId};
use ignatius::query::value::Cell;
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri.replace(
            ":ignatius_test_password_do_not_use@",
            ":not-a-real-password-disposable-container@",
        )),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

/// A name no other test or run uses.
fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "ig_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// The same server as another role, in the same or another database.
fn uri_as(uri: &str, user: Option<&str>, database: Option<&str>) -> String {
    let (scheme, rest) = uri.split_once("://").expect("a URI");
    let (login, address) = rest.rsplit_once('@').expect("a login in the URI");
    let login = user.map_or_else(|| login.to_owned(), |user| format!("{user}:{user}"));
    let (host, tail) = address.split_once('/').expect("a database in the URI");
    let name = tail.split('?').next().unwrap_or_default();
    format!("{scheme}://{login}@{host}/{}", database.unwrap_or(name))
}

/// One connection. The runtime drives it, so the two live together.
struct Client {
    runtime: tokio::runtime::Runtime,
    session: Session,
}

impl Client {
    fn connect(uri: &str) -> Self {
        let target = resolve(
            Some(uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::from_process(),
            &Config::default().connection,
        )
        .expect("target resolves");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(90)))
            .expect("connect");
        Self { runtime, session }
    }

    fn execute(&self, sql: &str) -> Execution {
        self.runtime
            .block_on(self.session.execute(sql, 1_000, JobId(1)))
    }

    fn run(&self, sql: &str) -> Vec<Vec<Cell>> {
        let mut execution = self.execute(sql);
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
        execution
            .statements
            .pop()
            .and_then(|statement| statement.result_set)
            .map(|set| set.rows.to_vec())
            .unwrap_or_default()
    }

    /// The first row, with NULL as `None`.
    fn row(&self, sql: &str) -> Vec<Option<String>> {
        self.run(sql)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no row: {sql}"))
            .iter()
            .map(|cell| cell.raw().map(str::to_owned))
            .collect()
    }

    fn text(&self, sql: &str) -> String {
        self.row(sql)[0].clone().expect("a value")
    }

    fn wait_for(&self, condition: &str) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.text(&format!("SELECT ({condition})::text")) != "true" {
            assert!(Instant::now() < deadline, "never true: {condition}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn browse(&self, request: &BrowseRequest) -> Result<BrowsePageResult, Diagnostic> {
        self.runtime
            .block_on(self.session.browse_table_page(request))
    }

    fn backend(&self, pid: &str) -> BackendProcess {
        self.runtime
            .block_on(self.session.server_activity())
            .expect("activity")
            .backends
            .into_iter()
            .find(|backend| backend.pid.to_string() == pid)
            .expect("the session is listed")
    }
}

struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn ignatius(arguments: &[&str]) -> Ran {
    let directory = std::env::temp_dir().join(unique("answers"));
    std::fs::create_dir_all(&directory).expect("create the configuration directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", &directory)
        .env("IGNATIUS_DATA_DIR", directory.join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in ["PGHOST", "PGPORT", "PGDATABASE", "PGUSER", "PGPASSWORD"] {
        command.env_remove(key);
    }
    let output = command
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius");
    std::fs::remove_dir_all(&directory).ok();
    Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Standard output of a run that has to succeed.
fn succeed(arguments: &[&str]) -> String {
    let ran = ignatius(arguments);
    assert_eq!(ran.code, Some(0), "stderr: {}", ran.stderr);
    ran.stdout
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

/// A path for an output file, and the partial file beside it. Neither exists.
fn output_file(name: &str) -> (PathBuf, PathBuf) {
    let path = std::env::temp_dir().join(unique(name));
    let mut partial = path.clone().into_os_string();
    partial.push(".partial");
    (path, partial.into())
}

/// Runs a test in a schema of its own.
fn in_schema(uri: &str, setup: &str, test: impl FnOnce(&Client, &str)) {
    let admin = Client::connect(uri);
    let schema = unique("s");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path = {schema}; {setup}"
    ));
    test(&admin, &schema);
    admin.run(&format!("DROP SCHEMA {schema} CASCADE"));
}

/// Runs a test in a database of its own, for changes to its catalog.
fn in_scratch_database(uri: &str, setup: &str, test: impl FnOnce(&Client, &str)) {
    let admin = Client::connect(uri);
    let database = unique("db");
    admin.run(&format!("CREATE DATABASE {database}"));
    let scratch = uri_as(uri, None, Some(&database));
    let client = Client::connect(&scratch);
    client.run(setup);
    test(&client, &scratch);
    drop(client);
    admin.run(&format!("DROP DATABASE {database} WITH (FORCE)"));
}

/// Runs a test with a login role that has no rights of its own.
fn with_role(admin: &Client, uri: &str, test: impl FnOnce(&str, &str)) {
    let role = unique("r");
    admin.run(&format!("CREATE ROLE {role} LOGIN PASSWORD '{role}'"));
    test(&role, &uri_as(uri, Some(&role), None));
    admin.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
}

// ---------------------------------------------------------------- output

#[test]
fn json_output_refuses_two_columns_of_one_name_and_leaves_no_file() {
    let Some(uri) = uri_or_skip() else { return };
    let twice = "SELECT 1 AS id, 2 AS id, 3 AS \"X\"";
    for format in ["json", "ndjson"] {
        let ran = ignatius(&["query", &uri, "-c", twice, "--format", format]);
        assert_eq!(ran.code, Some(2), "{format}: {}", ran.stderr);
        assert_eq!(ran.stdout, "", "{format}");
        assert!(ran.stderr.contains("id"), "{format}: {}", ran.stderr);
        assert!(ran.stderr.contains(" AS "), "{format}: {}", ran.stderr);
    }

    let (path, partial) = output_file("ndjson");
    let destination = path.to_str().expect("UTF-8");
    let export = |sql: &str| {
        ignatius(&[
            "query",
            &uri,
            "-c",
            sql,
            "--format",
            "ndjson",
            "-o",
            destination,
        ])
    };
    let ran = export(twice);
    assert_eq!(ran.code, Some(2), "{}", ran.stderr);
    assert!(!path.exists() && !partial.exists(), "no file is left");
    // So the corrected statement can go to the same place at once.
    let ran = export("SELECT 1 AS id, 2 AS other");
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert_eq!(
        std::fs::read_to_string(&path).expect("the export"),
        "{\"id\":\"1\",\"other\":\"2\"}\n"
    );
    std::fs::remove_file(&path).ok();

    let csv = succeed(&["query", &uri, "-c", twice, "--format", "csv"]);
    assert_eq!(csv, "id,id,X\n1,2,3\n");
}

#[test]
fn a_parquet_file_holds_every_row_or_is_not_written() {
    let Some(uri) = uri_or_skip() else { return };
    let (path, partial) = output_file("parquet");
    let destination = path.to_str().expect("UTF-8");
    let export = |rows: u32| {
        ignatius(&[
            "analytics",
            &uri,
            "-c",
            &format!("SELECT generate_series(1, {rows}) AS n"),
            "--format",
            "parquet",
            "-o",
            destination,
        ])
    };
    let ran = export(10_001);
    assert_eq!(ran.code, Some(9), "{}", ran.stderr);
    assert!(
        ran.stderr.contains("max-buffered-rows"),
        "it names the setting: {}",
        ran.stderr
    );
    assert!(!path.exists() && !partial.exists(), "no file is left");

    let ran = export(10_000);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    let bytes = std::fs::read(&path).expect("the file");
    assert!(bytes.starts_with(b"PAR1") && bytes.ends_with(b"PAR1"));
    std::fs::remove_file(&path).ok();

    let ran = ignatius(&["analytics", &uri, "-c", "SELECT 1; SELECT 2"]);
    assert_eq!(ran.code, Some(2), "{}{}", ran.stdout, ran.stderr);
}

#[test]
fn query_shows_what_the_server_says_on_stderr_only() {
    let Some(uri) = uri_or_skip() else { return };
    let sql = "DO $$ BEGIN RAISE NOTICE E'first\\nsecond'; RAISE WARNING 'careful'; END $$; \
               SELECT 1 AS a";
    let ran = ignatius(&["query", &uri, "-c", sql, "--format", "csv"]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert_eq!(ran.stdout, "a\n1\n");
    assert_eq!(ran.stderr, "NOTICE: first\n  | second\nWARNING: careful\n");

    let ran = ignatius(&["query", &uri, "-c", sql, "--format", "json"]);
    assert_eq!(json(&ran.stdout)[0]["rows"][0]["a"], "1");
    let notices = &json(&ran.stderr)["notices"];
    assert_eq!(notices[0]["message"], "first\nsecond", "{notices}");
    assert_eq!(notices[1]["severity"], "WARNING", "{notices}");

    // Describing this query and running it both raise the same message.
    let long = format!("SELECT 1 AS \"{}\"", "n".repeat(80));
    let ran = ignatius(&["query", &uri, "-c", &long, "--format", "csv"]);
    assert_eq!(ran.stderr.lines().count(), 1, "{}", ran.stderr);

    // What was said before a failure often explains it.
    let failing = "DO $$ BEGIN RAISE NOTICE 'step 1'; RAISE EXCEPTION 'boom'; END $$";
    let ran = ignatius(&["query", &uri, "-c", failing]);
    assert_eq!(ran.code, Some(7));
    assert!(ran.stderr.starts_with("NOTICE: step 1\n"), "{}", ran.stderr);
    let ran = ignatius(&["query", &uri, "-c", failing, "--format", "json"]);
    assert_eq!(json(&ran.stderr)["notices"][0]["message"], "step 1");
}

// ---------------------------------------------------------------- browse

/// Every page from the first to the last, then back to the first.
fn walk(client: &Client, request: &BrowseRequest, look_up: bool) -> (Vec<String>, Vec<String>) {
    // `browse --after` knows only the key. The workbench keeps the whole cursor.
    let cursor = |cursor: Option<KeysetCursor>| {
        cursor.map(|mut cursor| {
            if look_up {
                cursor.sort = None;
            }
            cursor
        })
    };
    let keys = |result: &BrowsePageResult| -> Vec<String> {
        let page = &result.page;
        let at: Vec<usize> = page
            .pk_columns
            .iter()
            .map(|key| page.columns.iter().position(|name| name == key).unwrap())
            .collect();
        page.rows
            .iter()
            .map(|row| {
                at.iter()
                    .map(|&index| row[index].clone().unwrap())
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    };
    let mut request = request.clone();
    let mut page = client.browse(&request).expect("first page");
    let mut forward = keys(&page);
    while page.has_more {
        assert!(forward.len() < 1_000, "paging does not end");
        request.cursor = cursor(page.next_cursor);
        page = client.browse(&request).expect("next page");
        forward.extend(keys(&page));
    }
    let mut back = keys(&page);
    request.direction = PageDirection::Prev;
    while let Some(previous) = cursor(page.prev_cursor) {
        assert!(back.len() < 1_000, "paging back does not end");
        request.cursor = Some(previous);
        page = client.browse(&request).expect("previous page");
        back.splice(0..0, keys(&page));
    }
    (forward, back)
}

#[test]
fn paging_a_sorted_table_visits_every_row_once() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE one (id int PRIMARY KEY, amount numeric, ratio float8, note text); \
         INSERT INTO one SELECT g, \
             CASE WHEN g % 4 <> 0 THEN g * 7 % 5 END, CASE WHEN g % 5 <> 0 THEN (g % 7) / 3.0 END, \
             CASE g % 6 WHEN 0 THEN NULL WHEN 1 THEN '' ELSE 'it''s\\' || g % 3 END \
         FROM generate_series(1, 41) g; \
         CREATE TABLE two (a int, b text, c int, v int, PRIMARY KEY (a, b, c)); \
         INSERT INTO two SELECT g % 3, 'k' || g % 4, g, CASE WHEN g % 3 <> 0 THEN g % 5 END \
         FROM generate_series(1, 37) g";
    in_schema(&uri, setup, |client, schema| {
        for (table, key, sorts) in [
            ("one", "id", vec!["id", "amount", "ratio", "note"]),
            ("two", "a,b,c", vec!["a", "b", "c", "v"]),
        ] {
            for sort in sorts {
                for (order, word) in [(SortOrder::Asc, "ASC"), (SortOrder::Desc, "DESC")] {
                    let mut terms = vec![format!("{sort} {word}")];
                    terms.extend(
                        key.split(',')
                            .filter(|column| *column != sort)
                            .map(|column| format!("{column} {word}")),
                    );
                    let expected: Vec<String> = client
                        .run(&format!(
                            "SELECT concat_ws('|', {key}) FROM {table} ORDER BY {}",
                            terms.join(", ")
                        ))
                        .iter()
                        .map(|row| row[0].raw().expect("a key").to_owned())
                        .collect();
                    let mut request = BrowseRequest::new(schema, table);
                    request.sort_column = Some(sort.to_owned());
                    request.sort_order = order;
                    request.page_size = 4;
                    for look_up in [false, true] {
                        let (forward, back) = walk(client, &request, look_up);
                        assert_eq!(forward, expected, "{table} by {sort} {word}, {look_up}");
                        assert_eq!(back, expected, "back: {table} by {sort} {word}, {look_up}");
                    }
                }
            }
        }

        // The command takes the key alone.
        let table = format!("{schema}.one");
        let page = |after: &[&str]| {
            let mut arguments = vec![
                "browse",
                &uri,
                "--table",
                &table,
                "--sort",
                "amount",
                "--page-size",
                "4",
                "--format",
                "json",
            ];
            arguments.extend(after);
            json(&succeed(&arguments))
        };
        let first = page(&[]);
        let key = first["next_cursor"]["pk_values"][0]
            .as_str()
            .expect("a key");
        let second = page(&["--after", key]);
        assert_eq!(second["rows"].as_array().expect("rows").len(), 4);
        assert_ne!(first["rows"], second["rows"]);

        let ran = ignatius(&[
            "browse", &uri, "--table", &table, "--sort", "amount", "--after", "999",
        ]);
        assert_eq!(ran.code, Some(2), "{}{}", ran.stdout, ran.stderr);
    });
}

/// Every row's `note` from the first page to the last, then back to the first.
fn walk_notes(client: &Client, request: &BrowseRequest) -> (Vec<String>, Vec<String>) {
    let notes = |page: &BrowsePageResult| -> Vec<String> {
        let at = page.page.columns.iter().position(|name| name == "note");
        let at = at.expect("note");
        page.page
            .rows
            .iter()
            .map(|row| {
                assert_eq!(
                    row.len(),
                    page.page.columns.len(),
                    "the address is not shown"
                );
                row[at].clone().expect("a note")
            })
            .collect()
    };
    let mut request = request.clone();
    let mut page = client.browse(&request).expect("first page");
    let mut forward = notes(&page);
    while page.has_more {
        assert!(forward.len() < 1_000, "paging does not end");
        request.cursor = Some(page.next_cursor.expect("a cursor to the next page"));
        page = client.browse(&request).expect("next page");
        forward.extend(notes(&page));
    }
    let mut back = notes(&page);
    request.direction = PageDirection::Prev;
    while page.page.has_prev {
        assert!(back.len() < 1_000, "paging back does not end");
        request.cursor = Some(page.prev_cursor.expect("a cursor to the previous page"));
        page = client.browse(&request).expect("previous page");
        back.splice(0..0, notes(&page));
    }
    (forward, back)
}

/// A parent, a child with its own repeats of each key, and a grandchild.
const FAMILY: &str = "CREATE TABLE parent (id int PRIMARY KEY, amount int, note text); \
     CREATE TABLE child () INHERITS (parent); CREATE TABLE grandchild () INHERITS (child); \
     INSERT INTO parent SELECT g, g % 3, 'p' || g FROM generate_series(1, 6) g; \
     INSERT INTO child SELECT g % 4, nullif(g % 3, 0), 'c' || g FROM generate_series(1, 12) g; \
     INSERT INTO grandchild SELECT g, g % 2, 'g' || g FROM generate_series(2, 9) g";

fn visits_every_note_once(client: &Client, schema: &str) {
    for sort in [None, Some("id"), Some("amount"), Some("note")] {
        for (order, word) in [(SortOrder::Asc, "ASC"), (SortOrder::Desc, "DESC")] {
            let expected: Vec<String> = client
                .run(&format!(
                    "SELECT note FROM parent ORDER BY {}id {word}, tableoid {word}, ctid {word}",
                    sort.map_or_else(String::new, |sort| format!("{sort} {word}, "))
                ))
                .iter()
                .map(|row| row[0].raw().expect("a note").to_owned())
                .collect();
            let mut request = BrowseRequest::new(schema, "parent");
            request.sort_column = sort.map(str::to_owned);
            request.sort_order = order;
            for page_size in [1, 2, 5] {
                request.page_size = page_size;
                let (forward, back) = walk_notes(client, &request);
                assert_eq!(forward, expected, "{sort:?} {word}, {page_size} rows");
                assert_eq!(back, expected, "back: {sort:?} {word}, {page_size} rows");
            }
        }
    }
}

#[test]
fn paging_an_inheritance_parent_visits_rows_that_share_a_key_once() {
    let Some(uri) = uri_or_skip() else { return };
    in_schema(&uri, FAMILY, |client, schema| {
        visits_every_note_once(client, schema);
    });
}

#[test]
fn paging_an_inheritance_parent_visits_a_child_row_without_a_key() {
    let Some(uri) = uri_or_skip() else { return };
    in_schema(&uri, FAMILY, |client, schema| {
        // Since PostgreSQL 18 a child cannot drop the NOT NULL of the parent's key.
        if client
            .text("SELECT current_setting('server_version_num')")
            .as_str()
            >= "180000"
        {
            eprintln!("skipping: PostgreSQL 18 keeps the key of a child NOT NULL");
            return;
        }
        client.run(
            "ALTER TABLE child ALTER id DROP NOT NULL; \
             INSERT INTO child VALUES (NULL, 1, 'n1'), (NULL, NULL, 'n2'), (NULL, 1, 'n3')",
        );
        visits_every_note_once(client, schema);
    });
}

#[test]
fn browse_after_a_shared_key_needs_the_address_of_the_row() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES (1, 'p1'), (2, 'p2'), (4, 'p4'); \
         INSERT INTO child VALUES (2, 'c2'), (3, 'c3'); \
         CREATE TABLE parted (id int PRIMARY KEY, note text) PARTITION BY RANGE (id); \
         CREATE TABLE part PARTITION OF parted FOR VALUES FROM (0) TO (9); \
         INSERT INTO parted VALUES (1, 'a'), (2, 'b'), (3, 'c')";
    in_schema(&uri, setup, |_, schema| {
        let run = |table: &str, more: &[&str]| {
            let table = format!("{schema}.{table}");
            let mut arguments = vec!["browse", &uri, "--table", &table, "--page-size", "2"];
            arguments.extend(["--format", "json"]);
            arguments.extend(more);
            ignatius(&arguments)
        };
        let notes = |text: &str| -> Vec<String> {
            json(text)["rows"]
                .as_array()
                .expect("rows")
                .iter()
                .map(|row| row[1].as_str().expect("a note").to_owned())
                .collect()
        };
        let first = run("parent", &[]).stdout;
        assert_eq!(notes(&first), ["p1", "p2"]);
        let cursor: Vec<String> = json(&first)["next_cursor"]["pk_values"]
            .as_array()
            .expect("values")
            .iter()
            .map(|value| value.as_str().expect("text").to_owned())
            .collect();
        // In one argument, and in one for each value.
        let joined = cursor.join(",");
        let mut apart = Vec::new();
        for value in &cursor {
            apart.extend(["--after", value]);
        }
        for after in [vec!["--after", &joined], apart] {
            assert_eq!(notes(&run("parent", &after).stdout), ["c2", "c3"]);
        }

        let ambiguous = run("parent", &["--after", "2"]);
        assert_eq!(ambiguous.code, Some(2), "{}", ambiguous.stdout);
        assert!(
            ambiguous.stderr.contains("several rows"),
            "{}",
            ambiguous.stderr
        );
        // One row has key 1, and none has key 0.
        assert_eq!(
            notes(&run("parent", &["--after", "1"]).stdout),
            ["p2", "c2"]
        );
        assert_eq!(
            notes(&run("parent", &["--after", "0"]).stdout),
            ["p1", "p2"]
        );

        // The key of a partitioned table spans its partitions.
        let parted = json(&run("parted", &[]).stdout);
        assert_eq!(
            parted["next_cursor"]["pk_columns"],
            serde_json::json!(["id"])
        );
    });
}

/// Such a role may read each column, but not `tableoid` and `ctid`.
#[test]
fn a_role_with_column_grants_pages_until_rows_that_it_cannot_tell_apart() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent SELECT g, 'p' || g FROM generate_series(1, 6) g; \
         INSERT INTO child VALUES (4, 'c4')";
    in_schema(&uri, setup, |client, schema| {
        let role = unique("role");
        client.run(&format!(
            "CREATE ROLE {role} LOGIN PASSWORD '{role}'; GRANT USAGE ON SCHEMA {schema} TO {role}; \
             GRANT SELECT (id, note) ON parent TO {role}"
        ));
        let limited = uri_as(&uri, Some(&role), None);
        let table = format!("{schema}.parent");
        let browse = |more: &[&str]| {
            let mut arguments = vec!["browse", &limited, "--table", &table, "--page-size", "2"];
            arguments.extend(more);
            ignatius(&arguments)
        };
        let second = browse(&["--after", "1"]);
        let third = browse(&["--after", "4"]);
        let last = browse(&["--after", "5"]);
        client.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));

        assert!(
            second.stdout.contains("next_cursor: --after=3\n"),
            "{}",
            second.stdout
        );
        assert_eq!(third.code, Some(2), "{}", third.stdout);
        assert!(
            third.stderr.contains("SELECT on the whole table"),
            "{}",
            third.stderr
        );
        assert!(last.stdout.contains("| p6 "), "{}", last.stdout);
    });
    in_schema(&uri, setup, |client, schema| {
        let role = unique("role");
        client.run(&format!(
            "CREATE ROLE {role} LOGIN PASSWORD '{role}'; GRANT USAGE ON SCHEMA {schema} TO {role}; \
             GRANT SELECT (id, note) ON parent TO {role}"
        ));
        let limited = uri_as(&uri, Some(&role), None);
        let table = format!("{schema}.parent");
        let page = ignatius(&["browse", &limited, "--table", &table, "--page-size", "4"]);
        client.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
        assert!(
            page.stdout
                .contains("next_cursor: none, because a key here is shared or NULL"),
            "{}{}",
            page.stdout,
            page.stderr
        );
    });
}

/// `--after` can only spell a NULL key: as the table prints it, or as `jq` does.
#[test]
fn browse_continues_after_a_child_row_without_a_key() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE parent (id text PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES ('[null]', 'p1'), ('null', 'p2'), ('', 'p3')";
    in_schema(&uri, setup, |client, schema| {
        if client
            .text("SELECT current_setting('server_version_num')")
            .as_str()
            >= "180000"
        {
            eprintln!("skipping: PostgreSQL 18 keeps the key of a child NOT NULL");
            return;
        }
        client.run(
            "ALTER TABLE child ALTER id DROP NOT NULL; \
             INSERT INTO child VALUES (NULL, 'n1'), (NULL, 'n2'), (NULL, 'n3')",
        );
        let table = format!("{schema}.parent");
        for spelling in ["[null]", "null", ""] {
            let mut read = Vec::new();
            let mut after: Option<String> = None;
            loop {
                let mut arguments = vec!["browse", &uri, "--table", &table, "--page-size", "1"];
                arguments.extend(["--format", "json"]);
                if let Some(after) = &after {
                    arguments.extend(["--after", after]);
                }
                let page = json(&succeed(&arguments));
                read.push(page["rows"][0][1].as_str().expect("a note").to_owned());
                assert!(read.len() < 10, "paging does not end: {read:?}");
                let Some(values) = page["next_cursor"]["pk_values"].as_array() else {
                    break;
                };
                let values: Vec<&str> = values
                    .iter()
                    .map(|value| value.as_str().unwrap_or(spelling))
                    .collect();
                after = Some(values.join(","));
            }
            assert_eq!(read[3..], ["n1", "n2", "n3"], "{spelling:?}: {read:?}");
            read.sort();
            assert_eq!(read, ["n1", "n2", "n3", "p1", "p2", "p3"], "{spelling:?}");
        }
    });
}

#[test]
fn paging_is_refused_when_the_session_rounds_the_sort_value() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE t (id int PRIMARY KEY, ratio float8, n int); \
                 INSERT INTO t SELECT g, g / 3.0, g FROM generate_series(1, 9) g";
    in_schema(&uri, setup, |client, schema| {
        client.run("SET extra_float_digits = 0");
        let mut request = BrowseRequest::new(schema, "t");
        request.page_size = 3;
        for (sort, allowed) in [("ratio", false), ("n", true)] {
            request.sort_column = Some(sort.to_owned());
            request.cursor = None;
            request.cursor = client.browse(&request).expect("first page").next_cursor;
            assert_eq!(client.browse(&request).is_ok(), allowed, "{sort}");
        }
    });
}

#[test]
fn browse_reads_a_view_and_says_that_it_cannot_be_paged() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE VIEW v AS SELECT g AS n FROM generate_series(1, 9) g";
    in_schema(&uri, setup, |_, schema| {
        let view = format!("{schema}.v");
        let text = succeed(&["browse", &uri, "--table", &view, "--page-size", "3"]);
        assert!(text.contains("| 3 "), "{text}");
        assert!(text.contains("paging needs a primary key"), "{text}");
        succeed(&["browse", &uri, "--table", &view, "--sort", "n", "--desc"]);
    });
}

// ---------------------------------------------------------------- reports

#[test]
fn the_index_advisor_keeps_what_enforces_and_what_differs() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE t (id int PRIMARY KEY, a int, b int, c text, r int4range, \
             EXCLUDE USING gist (r WITH &&)); \
         INSERT INTO t SELECT g, g % 9, g, 'n' || g, int4range(g, g + 1) \
             FROM generate_series(1, 5000) g; \
         CREATE UNIQUE INDEX id_a ON t (id, a); CREATE UNIQUE INDEX id_a_b ON t (id, a, b); \
         CREATE INDEX a ON t (a); CREATE INDEX a_b ON t (a, b); \
         CREATE INDEX a_partial ON t (a) WHERE b > 5; \
         CREATE INDEX c ON t (c); CREATE INDEX c_again ON t (c); \
         CREATE INDEX c_pattern ON t (c text_pattern_ops); \
         CREATE INDEX c_collate ON t (c COLLATE \"C\"); CREATE INDEX c_desc ON t (c DESC); \
         CREATE INDEX b_inc ON t (b) INCLUDE (c); CREATE INDEX b_id ON t (b, id); \
         CREATE TABLE identity (k int NOT NULL); CREATE UNIQUE INDEX ri ON identity (k); \
         ALTER TABLE identity REPLICA IDENTITY USING INDEX ri; \
         CREATE TABLE \"Child\" (\"Parent Id\" int REFERENCES t (id)); \
         CREATE INDEX child ON \"Child\" (\"Parent Id\"); \
         CREATE TABLE partly (p int REFERENCES t (id), q int); \
         CREATE INDEX partly_p ON partly (p) WHERE q > 1; \
         CREATE TABLE not_null (p int REFERENCES t (id)); \
         CREATE INDEX not_null_p ON not_null (p) WHERE p IS NOT NULL; ANALYZE t";
    // A database of its own, because the report reads every index: see the next test.
    in_scratch_database(&uri, setup, |client, scratch| {
        let report = json(&succeed(&["index-advisor", scratch, "--format", "json"]));
        let mine = |list: &str| -> Vec<Value> { report[list].as_array().expect(list).clone() };
        let covered: Vec<(String, String)> = mine("redundant_indexes")
            .iter()
            .filter_map(|index| {
                let cover = index["covering_index"].as_str()?;
                Some((index["index_name"].as_str()?.to_owned(), cover.to_owned()))
            })
            .collect();
        // Read by table and size, so the order does not matter here.
        let mut covered = covered;
        covered.sort();
        assert_eq!(
            covered,
            [
                ("a".to_owned(), "a_b".to_owned()),
                ("c_again".to_owned(), "c".to_owned())
            ]
        );
        let enforcing = client.run(
            "SELECT indexrelid::regclass::text FROM pg_index JOIN pg_class ON oid = indexrelid \
             WHERE relnamespace = 'public'::regnamespace \
               AND (indisunique OR indisexclusion OR indisreplident)",
        );
        assert_eq!(enforcing.len(), 5);
        for index in mine("redundant_indexes") {
            let name = index["index_name"].as_str().expect("a name");
            assert!(
                !enforcing.iter().any(|row| row[0].raw() == Some(name)),
                "{name} enforces something: {index}"
            );
        }

        // Nothing was deleted from the parent yet, so these have no scan. The foreign
        // key of each needs it all the same.
        let report = json(&succeed(&[
            "index-advisor",
            scratch,
            "--format",
            "json",
            "--min-size",
            "0",
        ]));
        let unused: Vec<&str> = report["redundant_indexes"]
            .as_array()
            .expect("a list")
            .iter()
            .filter(|index| index["reason"] == "unused")
            .filter_map(|index| index["index_name"].as_str())
            .collect();
        for needed in ["child", "not_null_p"] {
            assert!(!unused.contains(&needed), "{needed}: {unused:?}");
        }
        for (other, why) in [("partly_p", "another condition"), ("b_id", "no key")] {
            assert!(unused.contains(&other), "{other}, {why}: {unused:?}");
        }

        let keys: Vec<Value> = mine("unindexed_foreign_keys")
            .iter()
            .map(|key| key["child_table"].clone())
            .collect();
        assert_eq!(keys, ["partly"], "{report}");
    });
}

#[test]
fn a_fresh_index_is_not_bloated_and_an_emptied_one_is() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE wide (note text, id uuid, n numeric, k bigint); \
         INSERT INTO wide SELECT repeat(md5(g::text), 2), md5(g::text)::uuid, g * 1.5, g \
             FROM generate_series(1, 20000) g; \
         CREATE INDEX w_note ON wide (note); CREATE INDEX w_id ON wide (id); \
         CREATE INDEX w_all ON wide (note, n, k); CREATE INDEX w_half ON wide (k) WITH (fillfactor = 50); \
         CREATE INDEX w_expression ON wide (lower(note)); \
         CREATE TABLE emptied (k int); INSERT INTO emptied SELECT generate_series(1, 50000); \
         CREATE INDEX e_k ON emptied (k); DELETE FROM emptied WHERE k % 10 <> 0; \
         CREATE TABLE unknown (note text) WITH (autovacuum_enabled = false); INSERT INTO unknown SELECT note FROM wide; \
         CREATE INDEX u_note ON unknown (note); ANALYZE wide";
    // A database of its own: the report reads every index, and another test may drop
    // one of those at that moment.
    in_scratch_database(&uri, setup, |client, scratch| {
        client.run("VACUUM ANALYZE emptied");
        let report = json(&succeed(&["index-advisor", scratch, "--format", "json"]));
        let bloated: Vec<&str> = report["bloated_indexes"]
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|index| index["index_name"].as_str())
            .collect();
        assert_eq!(bloated, ["e_k"], "{report}");
        // `unknown` was never analyzed, so its index has no estimate.
        assert!(report["bloat_not_estimated"].as_u64() >= Some(1));
        let text = succeed(&["index-advisor", scratch]);
        assert!(text.contains("could not be estimated"), "{text}");
    });
}

/// The real view needs a preloaded library, so a view stands in for it.
#[test]
fn profile_queries_lets_the_server_choose_the_top_statements() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE SCHEMA real; CREATE EXTENSION pg_stat_statements SCHEMA real; \
         CREATE VIEW public.pg_stat_statements AS SELECT \
             (SELECT oid FROM pg_database WHERE datname = current_database()) AS dbid, \
             g::bigint AS queryid, 'q' || g AS query, (301 - g)::bigint AS calls, \
             (g % 50)::bigint AS rows, g::float8 AS total_exec_time, 0::float8 AS min_exec_time, \
             0::float8 AS max_exec_time, (g % 100)::float8 AS mean_exec_time, \
             0::float8 AS stddev_exec_time, (g % 97)::bigint AS shared_blks_hit, \
             (g % 89)::bigint AS shared_blks_read, 0::bigint AS shared_blks_dirtied, \
             0::bigint AS shared_blks_written FROM generate_series(1, 300) g";
    in_scratch_database(&uri, setup, |client, scratch| {
        let top = |sort: &str, more: &[&str]| -> Vec<String> {
            let mut arguments = vec!["profile-queries", scratch, "--format", "json"];
            arguments.extend(["--limit", "3", "--sort", sort]);
            arguments.extend(more);
            json(&succeed(&arguments))["queries"]
                .as_array()
                .expect("queries")
                .iter()
                .map(|query| query["query"].as_str().expect("a query").to_owned())
                .collect()
        };
        assert_eq!(top("total", &[]), ["q300", "q299", "q298"]);
        assert_eq!(top("calls", &[]), ["q1", "q2", "q3"]);
        // The filter comes before the limit.
        assert_eq!(
            top("total", &["--min-calls", "200"]),
            ["q101", "q100", "q99"]
        );
        for (sort, order) in [
            ("mean", "mean_exec_time DESC"),
            ("io", "shared_blks_read DESC"),
            ("rows", "rows DESC"),
            (
                "hit-ratio",
                "shared_blks_hit::float8 / nullif(shared_blks_hit + shared_blks_read, 0) ASC",
            ),
        ] {
            let expected: Vec<String> = client
                .run(&format!(
                    "SELECT query FROM pg_stat_statements ORDER BY {order}, total_exec_time DESC LIMIT 3"
                ))
                .iter()
                .map(|row| row[0].raw().expect("a query").to_owned())
                .collect();
            assert_eq!(top(sort, &[]), expected, "{sort}");
        }
    });
}

#[test]
fn a_part_of_a_report_that_failed_is_not_shown_as_empty() {
    let Some(uri) = uri_or_skip() else { return };
    // A role without rights on a view or function gets the error that any other
    // failure of these queries would give.
    let setup = "REVOKE SELECT ON pg_catalog.pg_stat_archiver, pg_catalog.pg_stat_replication, \
             pg_catalog.pg_stats FROM PUBLIC; \
         REVOKE EXECUTE ON FUNCTION pg_catalog.unnest(anyarray), pg_catalog.host(inet) \
             FROM PUBLIC";
    in_scratch_database(&uri, setup, |client, scratch| {
        with_role(client, scratch, |_, outsider| {
            let wal = json(&succeed(&["wal-stats", outsider, "--format", "json"]));
            assert_eq!(wal["standbys"], Value::Null, "{wal}");
            assert_eq!(wal["wal"]["archived_count"], Value::Null, "{wal}");
            assert_eq!(wal["wal"]["failed_count"], Value::Null, "{wal}");
            assert!(wal["wal"]["wal_records"].is_u64(), "{wal}");
            let text = succeed(&["wal-stats", outsider]);
            assert!(text.contains("Standbys: unknown"), "{text}");
            assert!(text.contains("Not available: permission denied"), "{text}");

            let advice = json(&succeed(&["index-advisor", outsider, "--format", "json"]));
            assert_eq!(advice["bloated_indexes"], Value::Null, "{advice}");
            assert_eq!(advice["unindexed_foreign_keys"], Value::Null, "{advice}");
            assert!(advice["redundant_indexes"].is_array(), "{advice}");
            let text = succeed(&["index-advisor", outsider]);
            assert!(text.contains("Health Score: unknown"), "{text}");

            let pool = json(&succeed(&["pool-stats", outsider, "--format", "json"]));
            assert_eq!(pool["waiting_clients"], Value::Null, "{pool}");
            assert!(pool["server_stats"]["max_connections"].is_u64(), "{pool}");
        });
        let wal = json(&succeed(&["wal-stats", scratch, "--format", "json"]));
        assert!(wal["standbys"].is_array(), "{wal}");
        assert_eq!(wal.get("not_available"), None, "{wal}");
    });
}

#[test]
fn a_masked_view_shows_no_address_and_a_role_without_rights_finds_the_columns() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE people (id int, email text); INSERT INTO people VALUES \
         (1, 'x@y.com'), (2, 'ab@y.com'), (3, 'bob@y.com'), (4, 'john@y.com'), \
         (5, '\"a@b\"@y.com'), (6, E'x@y.com\\n'), (7, 'no address'), (8, 'x@y.com Ann Lee'), \
         (9, 'Ann Lee <ann@y.com>'), (10, E'a\\nb@y.com'), (11, NULL)";
    in_schema(&uri, setup, |client, schema| {
        let sql = succeed(&["mask-rules", &uri, "--schema", schema, "--format", "sql"]);
        client.run(&sql);
        let masked: Vec<Option<String>> = client
            .run("SELECT email FROM masked_people ORDER BY id")
            .iter()
            .map(|row| row[0].raw().map(str::to_owned))
            .collect();
        let shown = |text: &str| Some(text.to_owned());
        assert_eq!(
            masked,
            [
                shown("***@y.com"),
                shown("***@y.com"),
                shown("***@y.com"),
                shown("jo***@y.com"),
                shown("\"a***@y.com"),
                shown("***"),
                shown("***"),
                shown("***"),
                shown("***"),
                shown("***@y.com"),
                None,
            ]
        );

        with_role(client, &uri, |_, outsider| {
            let text = succeed(&["mask-rules", outsider, "--schema", schema]);
            assert!(text.contains("EMAIL_MASK"), "{text}");
        });
        let ran = ignatius(&["mask-rules", &uri, "--schema", "no such schema"]);
        assert_eq!(ran.code, Some(7), "{}{}", ran.stdout, ran.stderr);
    });
}

#[test]
fn maintenance_that_postgresql_skipped_is_not_reported_as_done() {
    let Some(uri) = uri_or_skip() else { return };
    let setup = "CREATE TABLE t (a int); CREATE VIEW v AS SELECT 1 AS a";
    in_schema(&uri, setup, |client, schema| {
        let (table, view) = (format!("{schema}.t"), format!("{schema}.v"));
        let skipped = |arguments: &[&str]| {
            let ran = ignatius(arguments);
            assert_eq!(ran.code, Some(7), "{}{}", ran.stdout, ran.stderr);
            assert!(ran.stderr.contains("skip"), "{}", ran.stderr);
            assert_eq!(ran.stdout, "");
        };
        skipped(&["maintain", &uri, "vacuum", &view]);
        skipped(&["maintain", &uri, "analyze", &view]);
        with_role(client, &uri, |role, outsider| {
            client.run(&format!("GRANT USAGE ON SCHEMA {schema} TO {role}"));
            skipped(&["maintain", outsider, "vacuum", &table]);
            skipped(&["maintain", outsider, "analyze", &table]);
        });
        let done = succeed(&["maintain", &uri, "vacuum", &table]);
        assert!(done.contains("completed successfully"), "{done}");
    });
}

// ---------------------------------------------------------------- signals

#[test]
fn a_drafted_signal_reaches_only_the_session_and_statement_it_was_drafted_for() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let victim = Client::connect(&uri);
    let pid = victim.text("SELECT pg_backend_pid()::text");
    let sleeps = format!(
        "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE pid = {pid} AND wait_event = 'PgSleep')"
    );
    let signalled = |sql: &str| admin.run(sql).len();
    // In a zone and a date style that would read a local time wrongly.
    admin.run("SET TimeZone = 'Asia/Kolkata'; SET DateStyle = 'SQL, DMY'");

    let lock = format!("(75700, {pid})");
    let waits = format!("SELECT pg_advisory_lock{lock}");

    std::thread::scope(|scope| {
        let first = scope.spawn(|| victim.execute("SELECT pg_sleep(120)"));
        admin.wait_for(&sleeps);
        let stale =
            ServerActivitySnapshot::reviewed_backend_signal_sql(&admin.backend(&pid), false);
        assert_eq!(signalled(&stale), 1, "{stale}");
        let ended = first.join().expect("the first statement");
        assert_eq!(ended.error.expect("cancelled").exit_code().code(), 8);

        // The same session runs something else now, which the old draft leaves alone.
        // It waits until the lock is let go, however long the next steps take.
        admin.run(&waits);
        let second = scope.spawn(|| victim.execute(&waits));
        admin.wait_for(&format!(
            "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE pid = {pid} AND wait_event = 'advisory')"
        ));
        assert_eq!(signalled(&stale), 0, "{stale}");
        admin.run(&format!("SELECT pg_advisory_unlock{lock}"));
        let ended = second.join().expect("the second statement");
        assert!(ended.error.is_none(), "{:?}", ended.error);
    });

    // Another session with a reused PID differs in its start time.
    let mut reused = admin.backend(&pid);
    reused.backend_start = Some("2001-01-01T00:00:00.000000Z".to_owned());
    let sql = ServerActivitySnapshot::reviewed_backend_signal_sql(&reused, true);
    assert_eq!(signalled(&sql), 0, "{sql}");
    victim.run("SELECT 1");

    let sql = ServerActivitySnapshot::reviewed_backend_signal_sql(&admin.backend(&pid), true);
    let command = format!("--command={sql}");
    let ran = ignatius(&["query", &uri, "--environment", "production", &command]);
    assert_eq!(ran.code, Some(2), "production asks: {}", ran.stderr);
    assert!(ran.stderr.contains("ends a session"), "{}", ran.stderr);
    // Read-only does not hold it back, so it does not stand in for the answer.
    let ran = ignatius(&[
        "query",
        &uri,
        "--environment",
        "production",
        "--read-only",
        &command,
    ]);
    assert_eq!(ran.code, Some(2), "read-only is no answer: {}", ran.stderr);
    victim.run("SELECT 1");

    assert_eq!(signalled(&sql), 1, "{sql}");
    admin.wait_for(&format!(
        "SELECT NOT EXISTS (SELECT FROM pg_stat_activity WHERE pid = {pid})"
    ));
}
