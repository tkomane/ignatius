//! QA contract: SQL that does not close is answered by the server, a slice bound
//! is never taken for a `:name`, a `browse` filter may hold any text but never a
//! second statement, and `--insert-table` names a table that exists.
//!
//! The live tests use the server that `IGNATIUS_TEST_PG_URI` names.

#![allow(clippy::print_stderr)]

use std::path::Path;
use std::process::{Command, Output, Stdio};

#[cfg(unix)]
#[path = "support/pty_screen.rs"]
mod pty_screen;

/// Nothing listens here: a refusal must come before the client connects.
const UNREACHABLE: &str = "postgres://nobody@127.0.0.1:1/none?connect_timeout=2";
const USAGE: i32 = 2;

fn isolated(command: &mut Command, root: &Path) {
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", root.join("config"))
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .env("IGNATIUS_NO_SETUP", "1")
        .env("PGPASSFILE", root.join("absent.pgpass"))
        .env_remove("IGNATIUS_LOG");
}

fn run(args: &[&str]) -> Output {
    let root = tempfile::tempdir().expect("private state");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    isolated(&mut command, root.path());
    command
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[track_caller]
fn succeeds(args: &[&str]) -> String {
    let output = run(args);
    assert!(
        output.status.success(),
        "{:?}: {}",
        &args[2..],
        text(&output.stderr)
    );
    text(&output.stdout)
}

/// The values `sql` returns, without a header.
#[track_caller]
fn rows(uri: &str, sql: &str) -> String {
    succeeds(&["query", uri, "--format", "csv", "--no-header", "-c", sql])
        .trim()
        .to_owned()
}

#[track_caller]
fn refuses(args: &[&str], reason: &str) {
    let output = run(args);
    let said = text(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(USAGE),
        "{:?}: {said}",
        &args[2..]
    );
    assert!(said.contains(reason), "{:?}: {said}", &args[2..]);
    assert!(output.stdout.is_empty(), "{:?}", &args[2..]);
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

/// A schema of its own, dropped at the end of the test.
struct Schema<'a> {
    uri: &'a str,
    name: String,
}

impl<'a> Schema<'a> {
    fn new(uri: &'a str, label: &str) -> Self {
        let name = format!("qa_query_safety_{label}_{}", std::process::id());
        rows(uri, &format!("CREATE SCHEMA {name}"));
        Self { uri, name }
    }
}

impl Drop for Schema<'_> {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA {} CASCADE", self.name);
        let _ = run(&["query", self.uri, "-c", &drop]);
    }
}

/// A database whose sessions start with `standard_conforming_strings` off.
struct LegacyDatabase<'a> {
    admin: &'a str,
    name: String,
    uri: String,
}

impl<'a> LegacyDatabase<'a> {
    fn new(admin: &'a str) -> Self {
        let name = format!("qa_query_safety_{}", std::process::id());
        rows(admin, &format!("CREATE DATABASE {name}"));
        let (base, options) = admin.split_once('?').unwrap_or((admin, ""));
        let server = &base[..base.rfind('/').expect("the URI names a database")];
        let database = Self {
            admin,
            uri: format!("{server}/{name}?{options}"),
            name,
        };
        let set = format!(
            "ALTER DATABASE {} SET standard_conforming_strings = off",
            database.name
        );
        rows(admin, &set);
        database
    }
}

impl Drop for LegacyDatabase<'_> {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        let _ = run(&["query", self.admin, "-c", &drop]);
    }
}

#[test]
fn insert_output_loads_into_the_table_that_was_named() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "insert");
    let own = &schema.name;
    rows(
        &uri,
        &format!(
            r#"CREATE TABLE {own}.orders(id int, note text);
               CREATE TABLE {own}."a.b"(id int, note text);
               CREATE TABLE {own}."Odd ""one""; --"(id int, note text);"#
        ),
    );

    for (typed, table) in [
        (format!("{own}.orders"), "orders"),
        (format!(r#"{own}."a.b""#), r#""a.b""#),
        (
            format!(r#"{own}."Odd ""one""; --""#),
            r#""Odd ""one""; --""#,
        ),
    ] {
        let written = succeeds(&[
            "query",
            &uri,
            "--format",
            "insert",
            "--insert-table",
            &typed,
            "-c",
            r"SELECT 7 AS id, 'it''s; a \ -- note' AS note UNION ALL SELECT 8, NULL ORDER BY id",
        ]);
        rows(&uri, &written);
        assert_eq!(
            rows(
                &uri,
                &format!("SELECT id, coalesce(note, 'none') FROM {own}.{table} ORDER BY id")
            ),
            "7,it's; a \\ -- note\n8,none",
            "{typed}: {written}"
        );
    }
}

#[test]
fn a_destination_that_names_no_table_is_refused_before_connecting() {
    for bad in [".orders", "public.", r#""open"#, r#""a" b"#, r#"public."""#] {
        refuses(
            &[
                "query",
                UNREACHABLE,
                "--format",
                "insert",
                "--insert-table",
                bad,
                "-c",
                "SELECT 1 AS id",
            ],
            "destination table is invalid",
        );
    }
}

#[test]
fn a_browse_filter_finds_text_that_looks_like_sql() {
    let Some(uri) = server() else { return };
    let schema = Schema::new(&uri, "filter");
    let table = format!("{}.notes", schema.name);
    rows(
        &uri,
        &format!(
            r#"CREATE TABLE {table}(id int PRIMARY KEY, note text, "x;y" int);
               INSERT INTO {table} VALUES (1, 'a;b', 10), (2, 'c--d', 20), (3, '/*(', 30);"#
        ),
    );
    for (filter, id) in [
        ("note = 'a;b'", "1"),
        ("note = 'c--d'", "2"),
        (r#""x;y" = 20"#, "2"),
        ("note = $$/*($$", "3"),
        ("note = $q$/*($q$ AND (id > 0)", "3"),
        (r"note = U&'a\003bb'", "1"),
    ] {
        let page = succeeds(&[
            "browse", &uri, "--table", &table, "--filter", filter, "--format", "json",
        ]);
        let page: serde_json::Value = serde_json::from_str(&page).expect("JSON");
        let found = page["rows"].as_array().expect("rows");
        assert_eq!(found.len(), 1, "{filter}: {page}");
        assert_eq!(found[0][0], id, "{filter}: {page}");
    }
}

/// Each of these would end the filter and go on with SQL of its own, under one
/// string setting of the server or the other. The server here has the old one.
#[test]
fn a_browse_filter_cannot_bring_a_second_statement() {
    let Some(uri) = server() else { return };
    let database = LegacyDatabase::new(&uri);
    let uri = &database.uri;
    assert_eq!(rows(uri, "SHOW standard_conforming_strings"), "off");
    rows(
        uri,
        "CREATE TABLE notes(id int PRIMARY KEY, note text); INSERT INTO notes VALUES (1, 'a')",
    );

    let ending = "; DROP TABLE notes; --";
    for filter in [
        format!("id = 1){ending}"),
        format!(r"note = 'a\' OR note = '){ending}'"),
        format!(r"note = E'a\\'){ending}'"),
        format!("note = $a$ $a$){ending}$a$"),
        format!("note = $$ ( $$ OR id = 1){ending}"),
        "id = 1) OR (id = 2".to_owned(),
        "id = 1 /* ( */".to_owned(),
        "id = 1 --".to_owned(),
    ] {
        refuses(
            &["browse", uri, "--table", "notes", "--filter", &filter],
            "Usage error",
        );
    }
    assert_eq!(rows(uri, "SELECT count(*) FROM notes"), "1");
}

#[test]
fn a_slice_bound_is_not_a_parameter() {
    let Some(uri) = server() else { return };
    for (bounds, columns) in [
        ("1:E'2'::int", "1 AS x"),
        ("x:E'2'::int", "1 AS x"),
        ("x:né", "1 AS x, 2 AS né"),
        (":né", "2 AS né"),
        ("(x):n", "1 AS x, 2 AS n"),
        ("1 :n", "2 AS n"),
    ] {
        let sql = format!("SELECT (ARRAY[10,20,30])[{bounds}]::text FROM (SELECT {columns}) AS q");
        assert_eq!(rows(&uri, &sql), r#""{10,20}""#, "{bounds}");
    }
}

/// `$1` is a value like a number, so the colon after it belongs to the slice.
#[test]
fn a_slice_that_starts_at_a_positional_parameter_still_runs() {
    let Some(uri) = server() else { return };
    for bounds in ["$1:n", "$1 :n", "($1):n"] {
        let sql = format!(
            "PREPARE qa_slice(int) AS SELECT (ARRAY[10,20,30])[{bounds}]::text \
             FROM (SELECT 2 AS n) AS q; EXECUTE qa_slice(1);"
        );
        let output = run(&["query", &uri, "--format", "csv", "--no-header", "-c", &sql]);
        assert!(
            output.status.success(),
            "{bounds}: {}",
            text(&output.stderr)
        );
        assert!(
            text(&output.stdout).contains("{10,20}"),
            "{bounds}: {}",
            text(&output.stdout)
        );
    }
}

/// Only `$1` is a value there. `:low` is one too, and yet both of these are asked for.
#[test]
fn both_bounds_of_a_slice_may_be_named_parameters() {
    refuses(
        &[
            "query",
            UNREACHABLE,
            "-c",
            "SELECT (ARRAY[10,20,30])[:low:high], $1:other",
        ],
        "each of: :low, :high, :other",
    );
}

#[test]
fn plan_history_refuses_a_hidden_second_statement_before_connecting() {
    refuses(
        &[
            "plan-history",
            "capture",
            UNREACHABLE,
            "--schema",
            "public",
            "--series",
            "qa",
            "-c",
            r"SELECT '\''; SELECT 1; --'",
        ],
        "standard_conforming_strings is off",
    );
}

/// The real workbench: before the fix it stayed at "Running" for good.
#[cfg(unix)]
mod workbench {
    use super::{isolated, pty_screen::rendered_screen, server};
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::time::{Duration, Instant};

    const STEP_LIMIT: Duration = Duration::from_secs(60);
    const RUN: &[u8] = b"\x12"; // Ctrl+R
    const QUIT: &[u8] = b"\x11"; // Ctrl+Q

    struct Workbench {
        script: Child,
        keys: ChildStdin,
        root: tempfile::TempDir,
    }

    impl Workbench {
        fn open(uri: &str, sql: &str) -> Option<Self> {
            let root = tempfile::tempdir().expect("private state");
            std::fs::write(root.path().join("typed.sql"), sql).expect("write the SQL");
            let inner = "stty rows 30 cols 100; exec \"$QA_BINARY\" --ascii --no-history \
                         connect \"$QA_URI\" -f \"$QA_ROOT/typed.sql\"";
            let mut command = Command::new("script");
            // BSD and util-linux disagree about where the command goes.
            if cfg!(target_os = "linux") {
                command.args(["-e", "-q", "-c", inner, "/dev/null"]);
            } else {
                command.args(["-q", "/dev/null", "sh", "-c", inner]);
            }
            isolated(&mut command, root.path());
            let script = command
                .env("SHELL", "/bin/sh")
                .env("TERM", "xterm-256color")
                .env("QA_ROOT", root.path())
                .env("QA_URI", uri)
                .env("QA_BINARY", env!("CARGO_BIN_EXE_ignatius"))
                .stdin(Stdio::piped())
                .stdout(File::create(root.path().join("shown")).expect("private transcript"))
                .stderr(Stdio::inherit())
                .spawn();
            let Ok(mut script) = script else {
                eprintln!("skipping: `script` is not available to allocate a pty");
                return None;
            };
            let keys = script.stdin.take().expect("stdin");
            Some(Self { script, keys, root })
        }

        fn screen(root: &Path) -> String {
            let shown = std::fs::read(root.join("shown")).expect("read the transcript");
            rendered_screen(&String::from_utf8_lossy(&shown), 100, 30, false).join("\n")
        }

        #[track_caller]
        fn sees(&mut self, markers: &[&str]) -> String {
            let deadline = Instant::now() + STEP_LIMIT;
            loop {
                let screen = Self::screen(self.root.path());
                if markers.iter().all(|&marker| screen.contains(marker)) {
                    return screen;
                }
                let ended = self.script.try_wait().expect("poll the owned pty");
                assert!(
                    ended.is_none() && Instant::now() < deadline,
                    "the workbench never showed {markers:?} ({ended:?}):\n{screen}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn press(&mut self, keys: &[u8]) {
            self.keys.write_all(keys).expect("press a key");
            self.keys.flush().expect("press a key");
        }
    }

    impl Drop for Workbench {
        fn drop(&mut self) {
            let _ = self.script.kill();
            let _ = self.script.wait();
        }
    }

    #[test]
    fn running_sql_that_never_closes_shows_the_servers_error() {
        let Some(uri) = server() else { return };
        for (sql, error) in [
            ("SELECT \"", "unterminated quoted identifier"),
            ("SELECT \"\u{e9}", "unterminated quoted identifier"),
            ("SELECT id FROM t WHERE n = '", "unterminated quoted string"),
            ("SELECT $$open", "unterminated dollar-quoted string"),
            ("SELECT 1 /* open", "unterminated /* comment"),
        ] {
            let Some(mut workbench) = Workbench::open(&uri, sql) else {
                return;
            };
            workbench.sees(&["No query has run yet", "public"]);
            workbench.press(RUN);
            let screen = workbench.sees(&[error]);
            assert!(!screen.contains("Running"), "{sql}:\n{screen}");
            if let Some(directory) = std::env::var_os("QA_SCREENS") {
                let name = format!("{}.txt", error.replace(['/', ' ', '*'], "-"));
                std::fs::write(Path::new(&directory).join(name), &screen).expect("save");
            }
            // The session is not stuck: it still leaves by its own key.
            workbench.press(QUIT);
            let deadline = Instant::now() + STEP_LIMIT;
            while workbench.script.try_wait().expect("poll").is_none() {
                assert!(
                    Instant::now() < deadline,
                    "{sql}: the workbench did not quit"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}
