//! Principal QA contract tests for plain-mode EOF flushing and reader-fault exits.
//!
//! Focuses on failure boundaries beyond the author's tests:
//! - trailing SQL at EOF under `--read-only` and `--environment production` on a real table
//! - invalid UTF-8 at the production confirmation prompt (exit 70, nothing sent)
//! - invalid UTF-8 after a buffered statement (exit 70, buffered SQL not run)
//! - trailing unclosed block comment after `;` (exit 7, earlier statement not run)
//! - multi-line block comment after `;` once closed (completes normally)
//! - unclosed quotes, identifiers, dollar tags, escape strings, and nested comments
//!   returning exit 7 without echoing sensitive input text
//! - trailing `-- comment` without newline skipped cleanly
//! - multiple statements without a final semicolon executing all statements
//! - trailing `:param` refused without a TTY (no hang)
//! - trailing server error matching the plain-mode REPL contract (exit 0, SQLSTATE on stderr)
//! - trailing `\q` after started SQL treated as SQL per the documented rule
//! - broken stdout pipe with a trailing statement at EOF (no panic)
//! - interactive PTY `Ctrl+D` with half-typed destructive SQL leaving without executing it

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn uri() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

fn client(root: &tempfile::TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", root.path())
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .env("TERM", "dumb");
    command
}

fn run_pipe(args: &[&str], input: &[u8]) -> Output {
    let root = tempfile::tempdir().expect("private state");
    let mut child = client(&root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plain client");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input)
        .expect("write stdin");
    child.wait_with_output().expect("wait for plain client")
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn query_csv(uri: &str, sql: &str) -> String {
    let root = tempfile::tempdir().expect("private state");
    let output = client(&root)
        .args(["query", "--format", "csv", "-c", sql, uri])
        .output()
        .expect("run setup query");
    assert!(
        output.status.success(),
        "{sql}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("CSV output is UTF-8")
}

/// Disposable single-row table cleaned up even on assertion failure.
struct Table<'a> {
    uri: &'a str,
    name: String,
}

impl<'a> Table<'a> {
    fn new(uri: &'a str, purpose: &str) -> Self {
        let name = format!("qa_plain_eof_{purpose}_{}", std::process::id());
        query_csv(uri, &format!("DROP TABLE IF EXISTS {name};"));
        query_csv(uri, &format!("CREATE TABLE {name} AS SELECT 1 AS id;"));
        Self { uri, name }
    }

    fn rows(&self) -> usize {
        query_csv(self.uri, &format!("SELECT id FROM {};", self.name))
            .lines()
            .count()
            .saturating_sub(1)
    }
}

impl Drop for Table<'_> {
    fn drop(&mut self) {
        let root = tempfile::tempdir().expect("private state");
        let _ = client(&root)
            .args([
                "query",
                "-c",
                &format!("DROP TABLE IF EXISTS {};", self.name),
                self.uri,
            ])
            .output();
    }
}

#[test]
fn trailing_statement_at_eof_respects_read_only_on_real_table() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "read_only");
    let sql = format!("DELETE FROM {}", table.name);

    let output = run_pipe(&["--plain", "connect", "--read-only", &uri], sql.as_bytes());
    let messages = stderr(&output);
    let data = stdout(&output);
    assert_eq!(code(&output), 0, "{messages}");
    assert!(
        messages.contains("25006") || messages.contains("read-only"),
        "expected read-only refusal on stderr: {messages}"
    );
    assert!(!data.contains("25006"), "error leaked to stdout: {data}");
    assert_eq!(table.rows(), 1, "read-only write must not delete the row");
}

#[test]
fn trailing_statement_at_eof_respects_production_guard_on_real_table() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "prod_guard");

    for (label, args, input) in [
        (
            "no newline, production",
            &["--plain", "connect", "--environment", "production", &uri][..],
            format!("DELETE FROM {}", table.name),
        ),
        (
            "newline without answer, production",
            &["--plain", "connect", "--environment", "production", &uri][..],
            format!("DELETE FROM {}\n", table.name),
        ),
        (
            "no newline, production + read-only",
            &[
                "--plain",
                "connect",
                "--environment",
                "production",
                "--read-only",
                &uri,
            ][..],
            format!("DELETE FROM {}", table.name),
        ),
    ] {
        let output = run_pipe(args, input.as_bytes());
        let messages = stderr(&output);
        assert_eq!(code(&output), 0, "{label}: {messages}");
        assert!(
            messages.contains("destroys data"),
            "{label}: missing warning: {messages}"
        );
        assert!(
            messages.contains("Cancelled. Nothing was sent."),
            "{label}: missing cancellation: {messages}"
        );
        assert_eq!(table.rows(), 1, "{label}: row must survive");
    }
}

#[test]
fn invalid_utf8_at_production_confirmation_prompt_exits_70_and_sends_nothing() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "prod_bad_utf8");
    let mut input = format!("DELETE FROM {};\n", table.name).into_bytes();
    input.extend_from_slice(b"\xff\n");

    let output = run_pipe(
        &["--plain", "connect", "--environment", "production", &uri],
        &input,
    );
    let messages = stderr(&output);
    assert_eq!(code(&output), 70, "{messages}");
    assert!(
        messages.contains("could not read input"),
        "expected clear reader error on stderr: {messages}"
    );
    assert_eq!(table.rows(), 1, "DELETE must not execute on reader error");
}

#[test]
fn invalid_utf8_after_buffered_statement_exits_70_and_runs_nothing() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "buffered_bad_utf8");
    let mut input = format!("INSERT INTO {} VALUES (2)\n", table.name).into_bytes();
    input.extend_from_slice(b"\xff");

    let output = run_pipe(&["--plain", "connect", &uri], &input);
    let messages = stderr(&output);
    assert_eq!(code(&output), 70, "{messages}");
    assert!(
        messages.contains("could not read input"),
        "expected clear reader error on stderr: {messages}"
    );
    assert_eq!(
        table.rows(),
        1,
        "buffered INSERT must not run when the next read fails"
    );
}

#[test]
fn trailing_unclosed_block_comment_after_semicolon_does_not_run_prior_statement() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "semi_unclosed_comment");
    let input = format!("INSERT INTO {} VALUES (2); /* unclosed", table.name);

    let output = run_pipe(&["--plain", "connect", &uri], input.as_bytes());
    let messages = stderr(&output);
    assert_eq!(code(&output), 7, "{messages}");
    assert!(
        messages.contains("unclosed"),
        "expected unclosed diagnostic: {messages}"
    );
    assert_eq!(
        table.rows(),
        1,
        "statement before an unclosed block comment must not run"
    );

    // Once closed on a later line, the statement completes and runs normally.
    let closed_output = run_pipe(
        &["--plain", "connect", &uri],
        b"SELECT 73 AS closed_after_open; /* open\nstill open */",
    );
    assert_eq!(code(&closed_output), 0, "{}", stderr(&closed_output));
    assert!(
        stdout(&closed_output).contains("73"),
        "{}",
        stdout(&closed_output)
    );
}

#[test]
fn unclosed_variants_at_eof_exit_7_without_echoing_sensitive_text() {
    let Some(uri) = uri() else { return };
    let sentinel = "qa_sensitive_marker_not_to_echo";
    let cases = [
        format!("SELECT '{sentinel}"),
        format!("SELECT E'{sentinel}\\"),
        format!("SELECT \"{sentinel}"),
        format!("SELECT $${sentinel}"),
        format!("SELECT $tag${sentinel}"),
        format!("/* outer /* inner */ still open {sentinel}"),
    ];

    for sql in &cases {
        let output = run_pipe(&["--plain", "connect", &uri], sql.as_bytes());
        let messages = stderr(&output);
        let data = stdout(&output);
        assert_eq!(code(&output), 7, "for {sql:?}: {messages}");
        assert!(
            messages.contains("unclosed"),
            "expected unclosed message for {sql:?}: {messages}"
        );
        assert!(
            !messages.contains(sentinel) && !data.contains(sentinel),
            "unclosed diagnostic must not echo buffered SQL for {sql:?}: stderr={messages:?} stdout={data:?}"
        );
    }
}

#[test]
fn trailing_line_comment_without_newline_is_skipped() {
    let Some(uri) = uri() else { return };

    let alone = run_pipe(&["--plain", "connect", &uri], b"-- only a comment");
    assert_eq!(code(&alone), 0, "{}", stderr(&alone));
    assert!(stdout(&alone).trim().is_empty(), "{}", stdout(&alone));

    let after_query = run_pipe(
        &["--plain", "connect", &uri],
        b"SELECT 88 AS kept;\n-- trailing without newline",
    );
    assert_eq!(code(&after_query), 0, "{}", stderr(&after_query));
    let data = stdout(&after_query);
    assert!(data.contains("88"), "{data}");
    assert_eq!(data.matches("(1 row)").count(), 1, "{data}");
}

#[test]
fn trailing_multiple_statements_without_final_semicolon_execute_all() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "multi_no_semi");
    let input = format!(
        "INSERT INTO {} VALUES (2); INSERT INTO {} VALUES (3)",
        table.name, table.name
    );

    let output = run_pipe(&["--plain", "connect", &uri], input.as_bytes());
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(table.rows(), 3, "both trailing inserts should have run");
}

#[test]
fn trailing_named_parameter_at_eof_refuses_without_tty_and_does_not_hang() {
    let Some(uri) = uri() else { return };

    let output = run_pipe(&["--plain", "connect", &uri], b"SELECT :secret_param");
    let messages = stderr(&output);
    let data = stdout(&output);
    assert_eq!(code(&output), 0, "{messages}");
    assert!(
        messages.contains("no interactive terminal"),
        "expected non-TTY parameter refusal: {messages}"
    );
    assert!(data.trim().is_empty(), "unexpected stdout: {data}");
}

#[test]
fn trailing_server_error_at_eof_reports_sqlstate_with_repl_exit_0() {
    let Some(uri) = uri() else { return };

    let output = run_pipe(&["--plain", "connect", &uri], b"SELECT 1 / 0");
    let messages = stderr(&output);
    let data = stdout(&output);
    assert_eq!(code(&output), 0, "{messages}");
    assert!(messages.contains("Query error"), "{messages}");
    assert!(messages.contains("SQLSTATE: 22012"), "{messages}");
    assert!(
        !data.contains("22012") && !data.contains("Query error"),
        "diagnostic leaked to stdout: {data}"
    );
}

#[test]
fn trailing_quit_inside_started_statement_is_sent_as_sql_per_contract() {
    let Some(uri) = uri() else { return };

    let output = run_pipe(&["--plain", "connect", &uri], b"SELECT 1\n\\q");
    let messages = stderr(&output);
    assert_eq!(code(&output), 0, "{messages}");
    assert!(
        messages.contains("42601") || messages.contains("syntax error"),
        "expected PostgreSQL syntax error for \\q inside started SQL: {messages}"
    );
}

#[test]
fn broken_stdout_pipe_with_trailing_statement_does_not_panic() {
    let Some(uri) = uri() else { return };
    let root = tempfile::tempdir().expect("private state");
    let mut child = client(&root)
        .args(["--plain", "connect", &uri])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plain client");

    // Close stdout immediately so writing the large trailing result hits BrokenPipe.
    drop(child.stdout.take());
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"SELECT generate_series(1, 50000)")
        .expect("write stdin");

    let output = child.wait_with_output().expect("wait for plain client");
    let messages = stderr(&output);
    assert_eq!(code(&output), 0, "{messages}");
    assert!(
        !messages.contains("panicked"),
        "plain mode panicked on broken stdout pipe: {messages}"
    );
}

#[cfg(unix)]
#[test]
fn interactive_ctrl_d_with_half_typed_delete_leaves_without_executing() {
    use std::time::{Duration, Instant};

    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "pty_ctrl_d");
    let binary = env!("CARGO_BIN_EXE_ignatius");
    let inner = format!("exec {binary} --plain connect '{uri}'");
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "sh", "-c", &inner]);
    }
    let root = tempfile::tempdir().expect("private state");
    let shown = tempfile::NamedTempFile::new_in(root.path()).expect("private transcript");
    let Ok(mut child) = command
        .env("IGNATIUS_CONFIG_DIR", root.path())
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .env("TERM", "dumb")
        .stdin(Stdio::piped())
        .stdout(shown.reopen().expect("transcript writer"))
        .stderr(Stdio::inherit())
        .spawn()
    else {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    };

    let mut keys = child.stdin.take().expect("stdin");
    let read_transcript = || {
        let bytes = std::fs::read(shown.path()).expect("read transcript");
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let mut read = 0usize;
    let mut wait_for = |target: &str, child: &mut std::process::Child| {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let text = read_transcript();
            if let Some(at) = text[read..].find(target) {
                read += at + target.len();
                return text;
            }
            if let Some(status) = child.try_wait().expect("poll pty") {
                panic!("client exited with {status} before {target:?}: {text}");
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {target:?}: {text}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    wait_for(" => ", &mut child);
    writeln!(keys, "DELETE FROM {}", table.name).expect("type delete start");
    keys.flush().expect("flush delete start");
    wait_for("... > ", &mut child);

    // Partial line handed over with Ctrl+D on a canonical terminal needs a second
    // Ctrl+D for read_line to see an empty read and submit the fragment.
    keys.write_all(b"WHERE id = 1").expect("type partial where");
    keys.flush().expect("flush partial where");
    wait_for("WHERE id = 1", &mut child);
    keys.write_all(b"\x04").expect("first ctrl+d");
    keys.flush().expect("flush first ctrl+d");
    std::thread::sleep(Duration::from_millis(150));
    keys.write_all(b"\x04").expect("second ctrl+d");
    keys.flush().expect("flush second ctrl+d");
    wait_for("... > ", &mut child);

    // Final Ctrl+D at the start of the line triggers Typed::End on Lines::Terminal
    // and must quit cleanly without executing the buffered DELETE.
    keys.write_all(b"\x04").expect("final ctrl+d");
    keys.flush().expect("flush final ctrl+d");

    let status = child.wait().expect("wait for pty exit");
    let transcript = read_transcript();
    assert!(status.success(), "{status}: {transcript}");
    assert!(
        !transcript.contains("affected"),
        "half-typed DELETE must not execute on Ctrl+D: {transcript}"
    );
    assert_eq!(
        table.rows(),
        1,
        "row must survive interactive Ctrl+D: {transcript}"
    );
}

#[test]
fn an_unfinished_end_names_the_line_and_the_statements_that_were_not_sent() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "unsent_end");
    let insert = format!("INSERT INTO {} VALUES (2);", table.name);
    let output = run_pipe(
        &["--plain", "connect", &uri],
        format!("{insert}\n\n{insert} {insert} /* open").as_bytes(),
    );
    let messages = stderr(&output);
    assert_eq!(code(&output), 7, "{messages}");
    assert!(
        messages.contains(
            "Nothing from line 3 on was sent, the 2 complete statements before it included"
        ),
        "{messages}"
    );
    assert_eq!(table.rows(), 2, "the first line ran, the last one did not");
}

#[test]
fn a_pipe_that_loses_its_connection_does_not_end_with_success() {
    let Some(uri) = uri() else { return };
    for input in [
        &b"SELECT pg_terminate_backend(pg_backend_pid());\nSELECT 61 AS later;\n"[..],
        b"SELECT pg_terminate_backend(pg_backend_pid())",
    ] {
        let output = run_pipe(&["--plain", "connect", &uri], input);
        let messages = stderr(&output);
        assert_eq!(code(&output), 4, "{messages}");
        assert!(messages.contains("Nothing more was sent."), "{messages}");
        assert!(!stdout(&output).contains("61"));
    }
}
