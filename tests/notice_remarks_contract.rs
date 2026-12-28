//! The detail and hint of a notice reach whoever ran the statement, in every
//! command that shows notices.
#![allow(clippy::print_stderr)]

use std::io::Write;
use std::process::{Command, Stdio};

/// Raises one notice. Its detail has two lines, the first with an escape sequence.
const RAISE: &str = r"RAISE NOTICE 'the message' USING DETAIL = E'first \x1b[31mline\nsecond line', HINT = 'the hint';";

struct Said {
    success: bool,
    out: String,
    err: String,
}

/// Like [`run`], for a command that has to succeed.
fn ignatius(args: &[&str], input: &str) -> Option<Said> {
    let said = run(args, input)?;
    assert!(said.success, "{}{}", said.out, said.err);
    Some(said)
}

/// Runs the client against the test server, or returns `None` without one.
fn run(args: &[&str], input: &str) -> Option<Said> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    }
    let state = tempfile::tempdir().expect("isolated state");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    let args = args
        .iter()
        .map(|arg| if *arg == "URI" { &uri } else { *arg });
    let mut child = command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts");
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(input.as_bytes()).expect("takes the input");
    drop(stdin);
    let output = child.wait_with_output().expect("ends");
    Some(Said {
        success: output.status.success(),
        out: String::from_utf8(output.stdout).expect("UTF-8"),
        err: String::from_utf8(output.stderr).expect("UTF-8"),
    })
}

fn sql(sql: &str) -> Option<Said> {
    ignatius(&["query", "URI", "-c", sql], "")
}

#[test]
fn a_routine_result_has_the_detail_hint_and_context_of_its_notice() {
    let made = sql(&format!(
        "DROP SCHEMA IF EXISTS notice_remarks_routine CASCADE; \
         CREATE SCHEMA notice_remarks_routine; \
         CREATE FUNCTION notice_remarks_routine.f() RETURNS int LANGUAGE plpgsql \
         AS $$ BEGIN {RAISE} RETURN 1; END $$;"
    ));
    if made.is_none() {
        return;
    }
    let name = "notice_remarks_routine.f";
    let shown =
        "[NOTICE] the message\n  Detail: first \\x1B[31mline\\nsecond line\n  Hint: the hint\n";
    for command in ["run-routine", "profile-routine"] {
        let table = ignatius(&[command, "URI", name], "").expect("a server");
        assert!(table.out.contains(shown), "{command}\n{}", table.out);

        let json = ignatius(&[command, "URI", name, "--format", "json"], "").expect("a server");
        let report: serde_json::Value = serde_json::from_str(&json.out).expect("JSON");
        let notice = &report["notices"][0];
        assert_eq!(notice["detail"], "first \u{1b}[31mline\nsecond line");
        assert_eq!(notice["hint"], "the hint");
        let context = notice["context"].as_str().expect("a context");
        assert!(context.contains("notice_remarks_routine.f()"), "{context}");
    }
    sql("DROP SCHEMA notice_remarks_routine CASCADE");
}

#[test]
fn a_query_and_plain_mode_show_the_detail_and_hint() {
    let raise = format!("DO $$ BEGIN {RAISE} END $$;");
    let Some(said) = sql(&raise) else { return };
    let shown =
        "NOTICE: the message\n  Detail: first \\x1B[31mline\n    | second line\n  Hint: the hint\n";
    assert!(said.err.contains(shown), "{}", said.err);

    let json = ignatius(&["query", "URI", "--format", "json", "-c", &raise], "").unwrap();
    let status: serde_json::Value = serde_json::from_str(json.err.trim()).expect("one object");
    let notice = &status["notices"][0];
    assert_eq!(notice["detail"], "first \u{1b}[31mline\nsecond line");
    assert_eq!(notice["hint"], "the hint");

    let plain = ignatius(&["--plain", "connect", "URI"], &format!("{raise}\n\\q\n")).unwrap();
    assert!(plain.err.contains(shown), "{}{}", plain.out, plain.err);
}

#[test]
fn maintenance_shows_the_detail_and_hint() {
    let made = sql(&format!(
        "DROP SCHEMA IF EXISTS notice_remarks_maintain CASCADE; \
         CREATE SCHEMA notice_remarks_maintain; \
         CREATE FUNCTION notice_remarks_maintain.f(a int) RETURNS int IMMUTABLE LANGUAGE plpgsql \
         AS $$ BEGIN {RAISE} RETURN a; END $$; \
         CREATE TABLE notice_remarks_maintain.t AS SELECT 1 AS a; \
         CREATE INDEX ON notice_remarks_maintain.t (notice_remarks_maintain.f(a));"
    ));
    if made.is_none() {
        return;
    }
    let args = ["maintain", "URI", "reindex", "notice_remarks_maintain.t"];
    let said = ignatius(&args, "").expect("a server");
    let shown =
        "the message\n  | Detail: first \\x1B[31mline\n  | second line\n  | Hint: the hint\n";
    assert!(said.err.contains(shown), "{}", said.err);
    sql("DROP SCHEMA notice_remarks_maintain CASCADE");
}

#[test]
fn a_deep_call_stack_loses_no_notice_and_a_flood_is_counted() {
    let made = sql("DROP SCHEMA IF EXISTS notice_remarks_deep CASCADE; \
         CREATE SCHEMA notice_remarks_deep; \
         CREATE FUNCTION notice_remarks_deep.f(n int) RETURNS void LANGUAGE plpgsql AS $$ BEGIN \
         RAISE NOTICE 'level %', n; \
         IF n > 1 THEN PERFORM notice_remarks_deep.f(n - 1); END IF; END $$; \
         CREATE FUNCTION notice_remarks_deep.g() RETURNS void LANGUAGE plpgsql AS $$ BEGIN \
         FOR i IN 1..300 LOOP RAISE NOTICE 'number %', i; END LOOP; END $$;");
    if made.is_none() {
        return;
    }
    let deep = ["run-routine", "URI", "notice_remarks_deep.f", "-a", "n=200"];
    let said = ignatius(&deep, "").expect("a server");
    assert_eq!(said.out.matches("[NOTICE] level ").count(), 200);
    assert!(!said.err.contains("Client"), "{}", said.err);

    for command in ["run-routine", "profile-routine"] {
        let said = ignatius(&[command, "URI", "notice_remarks_deep.g"], "").expect("a server");
        assert_eq!(said.out.matches("[NOTICE] number ").count(), 256);
        let counted = "Client omitted 44 observed server notices";
        assert!(said.err.contains(counted), "{command}: {}", said.err);
    }
    sql("DROP SCHEMA notice_remarks_deep CASCADE");
}

#[test]
fn a_failed_call_shows_the_notices_that_came_before_the_error() {
    let made = sql("DROP SCHEMA IF EXISTS notice_remarks_failed CASCADE; \
         CREATE SCHEMA notice_remarks_failed; \
         CREATE FUNCTION notice_remarks_failed.f(n int DEFAULT 300) RETURNS void \
         LANGUAGE plpgsql AS $$ BEGIN FOR i IN 1..n LOOP RAISE NOTICE 'number %', i; END LOOP; \
         RAISE EXCEPTION 'failed'; END $$;");
    if made.is_none() {
        return;
    }
    for command in ["run-routine", "profile-routine"] {
        let said = run(&[command, "URI", "notice_remarks_failed.f"], "").expect("a server");
        assert_eq!(said.err.matches("NOTICE: number ").count(), 256);
        let counted = "Client omitted 44 observed server notices";
        assert!(said.err.contains(counted), "{command}: {}", said.err);
        assert!((said.out + &said.err).contains("failed"), "{command}");
    }
    sql("DROP SCHEMA notice_remarks_failed CASCADE");
}
