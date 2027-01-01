//! What a person sees who pages through a table with inheritance children with the
//! cursor that the page printed, or reads the catalogue while objects are dropped.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, parse_connection_string, resolve};
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use serde_json::Value;
use std::path::Path;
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

fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "qa_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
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
            .block_on(session::connect(&target, Duration::from_secs(60)))
            .expect("connect");
        Self { runtime, session }
    }

    /// The first column of the last statement.
    fn run(&self, sql: &str) -> Vec<String> {
        let mut execution = self
            .runtime
            .block_on(self.session.execute(sql, 1_000, JobId(1)));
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
            .iter()
            .map(|row| row[0].raw().unwrap_or_default().to_owned())
            .collect()
    }

    fn is_before_18(&self) -> bool {
        let version = &self.run("SELECT current_setting('server_version_num')")[0];
        version.parse::<u32>().expect("a version") < 180_000
    }

    /// Commits `change` once the reader that `read` runs waits for its lock, so that
    /// the reader lists an object and then does not find it.
    fn change_during<T: Send>(&self, change: &str, read: impl FnOnce() -> T + Send) -> T {
        self.run("BEGIN");
        self.run(change);
        std::thread::scope(|scope| {
            let reader = scope.spawn(read);
            let deadline = Instant::now() + Duration::from_secs(30);
            let blocked = "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted \
                 AND pg_backend_pid() = ANY (pg_blocking_pids(pid)))::text";
            while self.run(blocked) != ["true"] {
                assert!(Instant::now() < deadline, "the reader never waited");
                assert!(!reader.is_finished(), "the reader did not wait");
                std::thread::sleep(Duration::from_millis(20));
            }
            self.run("COMMIT");
            reader.join().expect("the reader ends")
        })
    }
}

/// Runs `body` with a schema of its own, which is dropped afterwards.
fn in_schema(setup: &str, body: impl FnOnce(&str, &Client, &str)) {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("keys");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path = {schema}; {setup}"
    ));
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&uri, &admin, &schema)));
    let cleaner = Client::connect(&uri);
    drop(admin);
    cleaner.run(&format!("DROP SCHEMA {schema} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn ignatius_in(directory: &Path, passfile: Option<&Path>, arguments: &[&str]) -> Ran {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", directory)
        .env("IGNATIUS_DATA_DIR", directory.join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in ["PGHOST", "PGPORT", "PGDATABASE", "PGUSER", "PGPASSWORD"] {
        command.env_remove(key);
    }
    if let Some(passfile) = passfile {
        command.env("PGPASSFILE", passfile);
    }
    let output = command
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius");
    Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn ignatius(arguments: &[&str]) -> Ran {
    let directory = tempfile::tempdir().expect("a directory");
    ignatius_in(directory.path(), None, arguments)
}

fn succeed(arguments: &[&str]) -> Value {
    let ran = ignatius(arguments);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    serde_json::from_str(&ran.stdout).expect("JSON")
}

fn notes(page: &Value) -> Vec<String> {
    let names = page["columns"].as_array().expect("columns");
    let at = names.iter().position(|name| name == "note").expect("note");
    page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row[at].as_str().expect("a note").to_owned())
        .collect()
}

/// Follows `cursor` from page to page as a script does, with one `--after` for each value.
fn follow(uri: &str, more: &[&str], cursor: &str, start: Option<&Value>) -> Vec<Value> {
    let mut pages = Vec::new();
    let mut after = start.cloned();
    loop {
        let mut arguments = vec!["browse".to_owned(), uri.to_owned()];
        arguments.extend(more.iter().map(|&word| word.to_owned()));
        arguments.extend(["--format".to_owned(), "json".to_owned()]);
        for value in after.iter().flat_map(|cursor| {
            let values = cursor["pk_values"].as_array().expect("values").clone();
            values.into_iter()
        }) {
            arguments.push(format!("--after={}", value.as_str().expect("a value")));
        }
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let page = succeed(&arguments);
        let next = page[cursor].clone();
        pages.push(page);
        assert!(pages.len() < 100, "paging does not end");
        if next.is_null() {
            return pages;
        }
        after = Some(next);
    }
}

#[test]
fn a_script_that_follows_the_printed_cursor_reads_every_row_of_a_family_once() {
    let setup = "CREATE TABLE parent (region text, id numeric, amount int, note text, \
             PRIMARY KEY (id, region)); \
         CREATE TABLE child (extra int) INHERITS (parent); \
         CREATE TABLE grandchild () INHERITS (child); \
         INSERT INTO parent SELECT r, g, g % 2, 'p' || r || g \
             FROM generate_series(-2, 2) g, unnest(ARRAY['B', 'it''s']) r; \
         INSERT INTO child SELECT r, g, NULL, 'c' || r || g || n \
             FROM generate_series(-2, 2) g, unnest(ARRAY['B', 'it''s']) r, generate_series(1, 2) n; \
         INSERT INTO grandchild SELECT 'B', g, 1, 'g' || g FROM generate_series(-3, 3) g;";
    in_schema(setup, |uri, admin, schema| {
        let table = format!("{schema}.parent");
        for (sort, filter, order) in [
            (&[][..], "true", "id, region"),
            (
                &["--sort", "amount"][..],
                "amount IS NULL OR id > 0",
                "amount, id, region",
            ),
            (&["--sort", "region"][..], "true", "region, id"),
        ] {
            let expected = admin.run(&format!(
                "SELECT note FROM parent WHERE {filter} ORDER BY {order}, tableoid, ctid"
            ));
            let mut more = vec!["--table", &table, "--page-size", "4", "--filter", filter];
            more.extend(sort);
            let pages = follow(uri, &more, "next_cursor", None);
            let read: Vec<String> = pages.iter().flat_map(notes).collect();
            assert_eq!(read, expected, "{order}");
            assert_eq!(pages[0]["columns"].as_array().map(Vec::len), Some(4));

            // And back again, from the first row of the last page.
            let last = pages.last().expect("a page");
            more.push("--prev");
            let back = follow(uri, &more, "prev_cursor", Some(&last["prev_cursor"]));
            let mut read: Vec<String> = back.iter().rev().flat_map(notes).collect();
            read.extend(notes(last));
            assert_eq!(read, expected, "back: {order}");
        }
    });
}

/// A login that may read only these columns of `parent`, and its URI.
fn limited_role(uri: &str, admin: &Client, schema: &str, columns: &str) -> (String, String) {
    let role = unique("role");
    admin.run(&format!(
        "CREATE ROLE {role} LOGIN PASSWORD '{role}'; GRANT USAGE ON SCHEMA {schema} TO {role}; \
         GRANT SELECT ({columns}) ON parent TO {role}"
    ));
    let (_, address) = uri.rsplit_once('@').expect("a login in the URI");
    let limited = format!("postgresql://{role}:{role}@{address}");
    (role, limited)
}

/// `SELECT` on each column is all that reading those columns needs. The address of a
/// row needs `SELECT` on the table, which this role does not have.
#[test]
fn a_role_with_grants_on_every_column_can_still_browse_an_inheritance_parent() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES (1, 'p1'); INSERT INTO child VALUES (2, 'c2');";
    in_schema(setup, |uri, admin, schema| {
        let (role, limited) = limited_role(uri, admin, schema, "id, note");
        let table = format!("{schema}.parent");
        let ran = ignatius(&["browse", &limited, "--table", &table, "--format", "json"]);
        admin.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        let page: Value = serde_json::from_str(&ran.stdout).expect("JSON");
        assert_eq!(notes(&page), ["p1", "c2"]);
    });
}

/// A child can hold rows without a key before PostgreSQL 18. A page that ends in one
/// may say that it cannot be continued. A cursor that it does print has to work.
#[test]
fn a_printed_cursor_without_a_key_leads_to_the_next_page() {
    let setup = "CREATE TABLE parent (id text PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES ('a', 'p1'), ('z', 'p2');";
    in_schema(setup, |uri, admin, schema| {
        if !admin.is_before_18() {
            eprintln!("skipping: PostgreSQL 18 keeps the key of a child NOT NULL");
            return;
        }
        admin.run(
            "ALTER TABLE child ALTER id DROP NOT NULL; \
             INSERT INTO child VALUES (NULL, 'n1'), (NULL, 'n2'), (NULL, 'n3')",
        );
        let table = format!("{schema}.parent");
        let browse = ["browse", uri, "--table", &table, "--page-size", "3"];
        let first = ignatius(&browse);
        assert_eq!(first.code, Some(0), "{}", first.stderr);
        let cursor = first
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("next_cursor: "))
            .expect("a line about the next page");
        if cursor.starts_with("none") {
            return;
        }
        let address = cursor
            .strip_prefix("--after='[null]' --after=")
            .and_then(|rest| rest.strip_suffix('\'')?.split_once(" --after='"))
            .expect("the key and the address of the last row");
        let after = format!("[null],{},{}", address.0, address.1);
        let mut arguments = browse.to_vec();
        arguments.extend(["--format", "json", "--after", &after]);
        assert_eq!(notes(&succeed(&arguments)), ["n2", "n3"]);
    });
}

/// `1.0` and `1.00` are one key. A role that cannot tell their rows apart reads both on
/// one page, and gets no cursor that would skip the second. One of the two system
/// columns is not enough, and both of them are.
#[test]
fn a_role_without_the_row_address_never_skips_a_row_that_shares_a_key() {
    let setup = "CREATE TABLE parent (id numeric PRIMARY KEY, amount int, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES (1.0, 1, 'p1'), (2, 1, 'p2'), (3, NULL, 'p3'); \
         INSERT INTO child VALUES (1.00, 1, 'c1'), (4, NULL, 'c4');";
    in_schema(setup, |uri, admin, schema| {
        let table = format!("{schema}.parent");
        for (system, addressed) in [
            ("", false),
            (", tableoid", false),
            (", ctid", false),
            (", tableoid, ctid", true),
        ] {
            let columns = format!("id, amount, note{system}");
            let (role, limited) = limited_role(uri, admin, schema, &columns);
            let outcome = std::panic::catch_unwind(|| {
                for sort in [&[][..], &["--sort", "amount"], &["--sort", "id"]] {
                    let mut more = vec!["--table", &table, "--page-size", "3"];
                    more.extend(sort);
                    let pages = follow(&limited, &more, "next_cursor", None);
                    let mut read: Vec<String> = pages.iter().flat_map(notes).collect();
                    // The two rows with one key have no order of their own here.
                    read[..2].sort();
                    assert_eq!(read, ["c1", "p1", "p2", "p3", "c4"], "{system} {sort:?}");
                    let last = pages.last().expect("a page");
                    more.push("--prev");
                    let back = follow(&limited, &more, "prev_cursor", Some(&last["prev_cursor"]));
                    let mut read: Vec<String> = back.iter().rev().flat_map(notes).collect();
                    read[..2].sort();
                    assert_eq!(read, ["c1", "p1", "p2"], "back: {system} {sort:?}");
                }
                let edge = ["browse", &limited, "--table", &table, "--page-size", "1"];
                let ran = ignatius(&edge);
                assert_eq!(ran.code, Some(0), "{}", ran.stderr);
                assert_eq!(
                    ran.stdout
                        .contains("next_cursor: none, because a key here is shared or NULL"),
                    !addressed,
                    "{system}: {}",
                    ran.stdout
                );
            });
            admin.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
            if let Err(panic) = outcome {
                std::panic::resume_unwind(panic);
            }
        }
    });
}

/// The same promise as in `a_printed_cursor_without_a_key_leads_to_the_next_page`, for a
/// role that reads the columns and not the address. A refusal is fine. An empty or
/// repeated page with exit code 0 is not.
#[test]
fn a_cursor_without_a_key_works_or_is_refused_for_a_role_with_column_grants() {
    let setup = "CREATE TABLE parent (id text PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES ('a', 'p1'), ('z', 'p2');";
    in_schema(setup, |uri, admin, schema| {
        if !admin.is_before_18() {
            eprintln!("skipping: PostgreSQL 18 keeps the key of a child NOT NULL");
            return;
        }
        admin.run("ALTER TABLE child ALTER id DROP NOT NULL; INSERT INTO child VALUES (NULL, 'n')");
        let (role, limited) = limited_role(uri, admin, schema, "id, note");
        let table = format!("{schema}.parent");
        let browse = [
            "browse",
            &limited,
            "--table",
            &table,
            "--page-size",
            "1",
            "--desc",
            "--format",
            "json",
        ];
        let first = ignatius(&browse);
        let next: Vec<Ran> = ["[null]", "null", ""]
            .iter()
            .map(|spelling| {
                let after = format!("--after={spelling}");
                let mut arguments = browse.to_vec();
                arguments.push(&after);
                ignatius(&arguments)
            })
            .collect();
        admin.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));

        assert_eq!(first.code, Some(0), "{}", first.stderr);
        let first: Value = serde_json::from_str(&first.stdout).expect("JSON");
        assert_eq!(notes(&first), ["n"]);
        if first["next_cursor"].is_null() {
            return;
        }
        for ran in next {
            if ran.code == Some(0) {
                let page: Value = serde_json::from_str(&ran.stdout).expect("JSON");
                assert_eq!(notes(&page), ["p2"], "{}", ran.stdout);
            } else {
                assert_eq!(ran.code, Some(2), "{}", ran.stderr);
            }
        }
    });
}

/// A page after the last row has no first row to go back from. That has nothing to do
/// with shared keys or with grants, least of all on an ordinary table.
#[test]
fn an_empty_page_does_not_blame_shared_keys_or_missing_grants() {
    let setup = "CREATE TABLE plain (id int PRIMARY KEY); INSERT INTO plain VALUES (1), (2);";
    in_schema(setup, |uri, _, schema| {
        let table = format!("{schema}.plain");
        let ran = ignatius(&["browse", uri, "--table", &table, "--after", "2"]);
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert!(ran.stdout.contains("(0 rows)"), "{}", ran.stdout);
        assert!(!ran.stdout.contains("shared or NULL"), "{}", ran.stdout);
        assert!(!ran.stdout.contains("table SELECT"), "{}", ran.stdout);
        let reason = "prev_cursor: none, because this page has no rows";
        assert!(ran.stdout.contains(reason), "{}", ran.stdout);
    });
}

/// One row without a key and no shared key at all. Texts that look like NULL are keys
/// as good as any other, so only the page that ends in the real NULL has no cursor, and
/// it says why in both directions.
#[test]
fn a_page_that_ends_in_a_row_without_a_key_says_why_it_has_no_cursor() {
    let setup = "CREATE TABLE parent (id text COLLATE \"C\" PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         INSERT INTO parent VALUES ('', 'p1'), ('[null]', 'p2'), ('null', 'p3');";
    in_schema(setup, |uri, admin, schema| {
        if !admin.is_before_18() {
            eprintln!("skipping: PostgreSQL 18 keeps the key of a child NOT NULL");
            return;
        }
        admin.run("ALTER TABLE child ALTER id DROP NOT NULL; INSERT INTO child VALUES (NULL, 'n')");
        let (role, limited) = limited_role(uri, admin, schema, "id, note");
        let table = format!("{schema}.parent");
        let outcome = std::panic::catch_unwind(|| {
            let more = ["--table", &table, "--page-size", "1"];
            let pages = follow(&limited, &more, "next_cursor", None);
            let read: Vec<String> = pages.iter().flat_map(notes).collect();
            assert_eq!(read, ["p1", "p2", "p3", "n"]);

            let why = "none, because a key here is shared or NULL";
            for (extra, side) in [("--desc", "next_cursor"), ("--after=null", "prev_cursor")] {
                let mut arguments = vec!["browse", limited.as_str()];
                arguments.extend(more);
                arguments.push(extra);
                let ran = ignatius(&arguments);
                assert_eq!(ran.code, Some(0), "{}", ran.stderr);
                assert!(ran.stdout.contains("| n "), "{}", ran.stdout);
                let line = format!("{side}: {why}");
                assert!(ran.stdout.contains(&line), "{line}: {}", ran.stdout);
            }
        });
        admin.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
    });
}

const VIEW: &str = "CREATE TABLE kept (a int PRIMARY KEY, note text); \
     CREATE VIEW gone AS SELECT note FROM kept;";

#[test]
fn a_schema_or_view_that_was_dropped_meanwhile_is_named_and_not_numbered() {
    in_schema(VIEW, |uri, admin, schema| {
        let object = ObjectSummary {
            kind: ObjectKind::View,
            schema: schema.to_owned(),
            name: "gone".to_owned(),
            readable: true,
            detail: None,
        };
        let error = admin
            .change_during("DROP VIEW gone", || {
                let reader = Client::connect(uri);
                reader.runtime.block_on(reader.session.definition(&object))
            })
            .expect_err("the view is gone");
        assert!(error.headline.contains("no definition for"), "{error:?}");
        assert!(error.headline.contains("\"gone\""), "{error:?}");
    });
    in_schema("", |uri, admin, _| {
        let other = unique("gone");
        admin.run(&format!(
            "CREATE SCHEMA {other}; CREATE VIEW {other}.v AS SELECT 1 AS a"
        ));
        let ran = admin.change_during(&format!("DROP SCHEMA {other} CASCADE"), || {
            ignatius(&["ddl", uri, "--schema", &other])
        });
        assert_eq!(ran.code, Some(2), "{}", ran.stderr);
        assert!(ran.stderr.contains("does not exist"), "{}", ran.stderr);
        assert!(!ran.stderr.contains("OID"), "{}", ran.stderr);
    });
}

#[test]
fn a_fleet_report_is_complete_when_a_view_is_dropped_during_it() {
    in_schema(VIEW, |uri, admin, schema| {
        let directory = tempfile::tempdir().expect("a directory");
        let parts = parse_connection_string(uri).expect("a target");
        let (host, port) = (&parts["host"], &parts["port"]);
        let (database, user) = (&parts["dbname"], &parts["user"]);
        let profile = |name: &str| {
            format!(
                "[profiles.{name}]\nhost = \"{host}\"\nport = {port}\ndbname = \"{database}\"\n\
                 user = \"{user}\"\nsslmode = \"disable\"\n"
            )
        };
        std::fs::write(
            directory.path().join("config.toml"),
            profile("one") + &profile("two"),
        )
        .expect("write the profiles");
        let passfile = directory.path().join("pgpass");
        let password = &parts["password"];
        std::fs::write(&passfile, format!("*:*:*:*:{password}\n")).expect("write the passfile");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&passfile, std::fs::Permissions::from_mode(0o600))
                .expect("protect the passfile");
        }
        let ran = admin.change_during("DROP VIEW gone", || {
            ignatius_in(
                directory.path(),
                Some(&passfile),
                &[
                    "fleet",
                    "--baseline",
                    "@one",
                    "--candidate",
                    "@two",
                    "--schema",
                    schema,
                    "--format",
                    "json",
                ],
            )
        });
        assert_eq!(ran.code, Some(0), "{}{}", ran.stdout, ran.stderr);
        let report: Value = serde_json::from_str(&ran.stdout).expect("JSON");
        assert_eq!(report["complete"], true, "{report}");
        assert_eq!(report["drift"], false, "{report}");
    });
}
