//! QA contract: a reader that stops early changes nothing about what a command found, did
//! or could not do. Its exit code and its messages are those that a patient reader gets, and
//! an answer that cannot be written for another reason is still a failure.

#![allow(clippy::print_stderr)]

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn ignatius(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", root)
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .env("PGPASSFILE", root.join("absent.pgpass"))
        .env_remove("IGNATIUS_LOG")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped());
    command
}

fn read_whole(root: &Path, args: &[&str]) -> Output {
    ignatius(root, args).output().expect("run with a reader")
}

/// The reader has gone before the first line, as a later command that failed.
fn without_a_reader(root: &Path, args: &[&str]) -> Output {
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let child = ignatius(root, args).stdout(writer).spawn().expect("run");
    child.wait_with_output().expect("wait for it")
}

/// The reader takes one line and leaves, as `head -1` does.
fn first_line_only(root: &Path, args: &[&str]) -> (String, Output) {
    let mut child = ignatius(root, args)
        .stdout(Stdio::piped())
        .spawn()
        .expect("run");
    let mut line = String::new();
    BufReader::with_capacity(1, child.stdout.take().expect("its answer"))
        .read_line(&mut line)
        .expect("read a line");
    (line, child.wait_with_output().expect("wait for it"))
}

fn words(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_failure_is_the_same_failure_without_a_reader() {
    let root = tempfile::tempdir().expect("a folder");
    std::fs::write(root.path().join("config.toml"), "[ui]\nno-such-key = 1\n").expect("write");
    let refused = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";
    for args in [
        &["config", "validate"][..],
        &["snippet", "show", "no-such-snippet"],
        &["recovery", "restore"],
        &["queries", "show", "no-such-query"],
        &["ddl", refused, "public.t"],
    ] {
        let read = read_whole(root.path(), args);
        let left = without_a_reader(root.path(), args);
        assert_ne!(read.status.code(), Some(0), "{args:?}");
        assert_ne!(read.status.code(), Some(70), "{args:?}: {}", words(&read));
        assert_eq!(left.status.code(), read.status.code(), "{args:?}");
        assert_eq!(words(&left), words(&read), "{args:?}");
    }
}

/// The server cannot be reached, and `--check` says so on the output that nobody reads.
#[test]
fn a_check_that_failed_says_so_without_a_reader() {
    let root = tempfile::tempdir().expect("a folder");
    let refused = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";
    let args = ["connect", "--check", refused];
    let read = read_whole(root.path(), &args);
    assert_eq!(read.status.code(), Some(4), "{}", words(&read));
    let left = without_a_reader(root.path(), &args);
    assert_eq!(left.status.code(), Some(4), "{}", words(&left));
}

#[test]
fn a_snippet_is_added_whether_or_not_somebody_reads_the_answer() {
    let root = tempfile::tempdir().expect("a folder");
    let add = ["snippet", "add", "kept", "--sql", "SELECT 41 + 1;"];
    let left = without_a_reader(root.path(), &add);
    assert_eq!(left.status.code(), Some(0), "{}", words(&left));
    let shown = read_whole(root.path(), &["snippet", "show", "kept"]);
    let shown = String::from_utf8_lossy(&shown.stdout).into_owned();
    assert!(shown.contains("SELECT 41 + 1;"), "{shown}");
}

#[test]
fn live_a_report_ends_with_its_own_code_when_its_reader_takes_one_line() {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    let root = tempfile::tempdir().expect("a folder");
    for (args, code) in [
        (&["docs", uri.as_str()][..], 0),
        (&["diagram", &uri], 0),
        (&["audit", &uri, "--format", "json"], 0),
        // Every table is large here, which is a finding.
        (
            &[
                "growth",
                &uri,
                "--large-table-bytes",
                "1",
                "--fail-on",
                "warning",
            ],
            1,
        ),
    ] {
        let read = read_whole(root.path(), args);
        assert_eq!(read.status.code(), Some(code), "{args:?}: {}", words(&read));
        let whole = String::from_utf8_lossy(&read.stdout).into_owned();
        let (line, left) = first_line_only(root.path(), args);
        assert_eq!(whole.lines().next(), Some(line.trim_end()), "{args:?}");
        assert_eq!(left.status.code(), Some(code), "{args:?}: {}", words(&left));
        assert!(!words(&left).contains("Internal"), "{}", words(&left));
        let gone = without_a_reader(root.path(), args);
        assert_eq!(gone.status.code(), Some(code), "{args:?}: {}", words(&gone));
    }
}

/// A full disk has a code of its own, and never that of an answer which nobody can read.
#[cfg(target_os = "linux")]
#[test]
fn an_answer_that_does_not_fit_on_the_disk_is_a_failure() {
    let root = tempfile::tempdir().expect("a folder");
    let sql = root.path().join("unsafe.sql");
    std::fs::write(&sql, "DELETE FROM orders;\n").expect("write the SQL");
    let sql = sql.to_str().expect("a path");
    for args in [
        &["doctor"][..],
        &["config", "show"],
        &["snippet", "list"],
        &["completion", "zsh"],
        &["lint", sql, "--fail-on", "warning"],
    ] {
        let full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("open /dev/full");
        let output = ignatius(root.path(), args).stdout(full).output();
        let output = output.expect("run");
        assert_eq!(
            output.status.code(),
            Some(70),
            "{args:?}: {}",
            words(&output)
        );
        let said = words(&output);
        assert!(said.contains("check the output stream"), "{args:?}: {said}");
    }
}
