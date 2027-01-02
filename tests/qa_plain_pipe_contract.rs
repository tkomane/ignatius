//! QA contract: a script piped into plain mode is split where a reading of the whole
//! text splits it, and the exit code says whether the connection lasted.

#![allow(clippy::print_stderr)]

#[path = "support/sql_fuzz.rs"]
mod sql_fuzz;

use ignatius::cli::plain::{EofInput, Input, Reader};
use ignatius::query::statements::split;
use sql_fuzz::{Rng, base_seed};
use std::io::Write as _;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Pieces that open, close or hide a quote, comment or function body.
const PIECES: &[&str] = &[
    "SELECT 1",
    ";",
    ";",
    "'",
    "''",
    "E'",
    "\\'",
    "\\",
    "\"",
    "$$",
    "$a$",
    "$a",
    "$1",
    "/*",
    "*/",
    "/* /* */",
    "--",
    "-",
    "/",
    "*",
    "U&'",
    "BEGIN ATOMIC",
    "END",
    "CASE",
    "(",
    ")",
    "a$$",
    "CREATE RULE r AS ON INSERT TO t DO (",
    "CREATE FUNCTION f() RETURNS int",
    "é",
    "\r",
    "x;y",
    "\\g",
    "\\.",
];

/// A statement without the comments before it. One behind a semicolon is sent with the
/// statement that it follows, and in the whole text it stands before the next.
fn bare(statement: &str) -> String {
    let mut rest = statement.trim_start();
    loop {
        if rest.starts_with("--") {
            rest = rest.find(['\n', '\r']).map_or("", |end| &rest[end..]);
        } else if rest.starts_with("/*") {
            let (mut depth, mut at) = (0, 0);
            loop {
                match rest.as_bytes()[at..] {
                    [b'/', b'*', ..] => (depth, at) = (depth + 1, at + 2),
                    [b'*', b'/', ..] => (depth, at) = (depth - 1, at + 2),
                    _ => at += 1,
                }
                if depth == 0 {
                    break;
                }
            }
            rest = &rest[at..];
        } else {
            return rest.to_owned();
        }
        rest = rest.trim_start();
    }
}

fn texts(sql: &str) -> Vec<String> {
    split(sql).iter().map(|one| bare(&one.text)).collect()
}

#[test]
fn lines_fed_one_at_a_time_split_like_the_whole_text() {
    let (mut sent, mut left, mut cut) = (0, 0, 0);
    for case in 0..60_000 {
        let seed = base_seed().wrapping_add(case);
        let mut rng = Rng(seed);
        let mut reader = Reader::default();
        let mut script = String::new();
        let mut found = Vec::new();
        for _ in 0..=rng.below(9) {
            let mut line = String::new();
            for _ in 0..rng.below(5) {
                line.push_str(rng.pick(PIECES));
                line.push_str(rng.pick(&["", " "]));
            }
            // At the start of a statement this is a command for the client, not SQL.
            if line.trim_start().starts_with('\\') && !reader.is_continuing() {
                continue;
            }
            script.push_str(&line);
            script.push('\n');
            match reader.feed(&line) {
                Input::Statement(sql) => {
                    sent += 1;
                    found.extend(texts(&sql));
                }
                // One who reads all of it at once would not have sent it either.
                Input::Incomplete => {
                    let all = reader.buffer().strip_suffix('\n').expect("lines");
                    let again = Reader::default().feed(all);
                    assert_eq!(again, Input::Incomplete, "seed {seed}: {script:?}");
                }
                Input::Blank => {}
                Input::Command(command) => panic!("seed {seed}: {command:?} in {script:?}"),
            }
        }
        match reader.finish() {
            EofInput::Empty => assert_eq!(found, texts(&script), "seed {seed}: {script:?}"),
            EofInput::Statement(sql) => {
                left += 1;
                found.extend(texts(&sql));
                assert_eq!(found, texts(&script), "seed {seed}: {script:?}");
            }
            EofInput::Unterminated { complete, .. } => {
                cut += 1;
                // What was sent and the complete ones held back are all there were.
                let whole = split(&script);
                let ended = whole.iter().filter(|one| one.terminated).count();
                assert_eq!(found.len() + complete, ended, "seed {seed}: {script:?}");
                let first: Vec<String> = whole[..found.len()]
                    .iter()
                    .map(|one| bare(&one.text))
                    .collect();
                assert_eq!(found, first, "seed {seed}: {script:?}");
            }
        }
    }
    assert!(
        sent > 1000 && left > 1000 && cut > 1000,
        "{sent} {left} {cut}"
    );
}

/// A debug build reads this in well under a second. Reading it again for each line took
/// more than a minute.
#[test]
fn a_long_insert_is_not_read_again_for_each_line() {
    let started = Instant::now();
    let mut reader = Reader::default();
    assert_eq!(reader.feed("INSERT INTO t VALUES"), Input::Incomplete);
    for number in 0..20_000 {
        let line = format!("({number}, 'some text that makes the line longer'),");
        assert_eq!(reader.feed(&line), Input::Incomplete);
    }
    assert!(matches!(reader.feed("(0, 'last');"), Input::Statement(_)));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(25), "{took:?}");
}

fn piped(uri: &str, script: &str, more: &[&str]) -> Output {
    let root = tempfile::tempdir().expect("temp dir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .args(["--plain", "connect", uri])
        .args(more)
        .env("IGNATIUS_CONFIG_DIR", root.path().join("config"))
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start ignatius");
    let mut stdin = child.stdin.take().expect("a pipe");
    // The client may leave before it has read everything.
    let _ = stdin.write_all(script.as_bytes());
    drop(stdin);
    child.wait_with_output().expect("wait for ignatius")
}

#[test]
fn only_a_connection_that_is_gone_ends_a_piped_script() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let answer = |script: &str, more: &[&str]| {
        let output = piped(&uri, script, more);
        (
            output.status.code().expect("an exit code"),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    const LOST: &str = "The connection to the server was lost. Nothing more was sent.";

    // A statement can fail with the code of a lost connection while the session lives.
    for state in ["08006", "57P01"] {
        let (code, out, err) = answer(
            &format!("DO $$BEGIN RAISE 'x' USING ERRCODE = '{state}'; END$$;\nSELECT 4200 + 42;\n"),
            &[],
        );
        assert_eq!(code, 0, "{state}: {err}");
        assert!(out.contains("4242"), "{state}: {out}");
        assert!(!err.contains(LOST), "{state}: {err}");
    }

    // After a real end, nothing that follows is sent, whatever it is.
    let end = "SELECT pg_terminate_backend(pg_backend_pid());\n";
    for after in ["SELECT 4200 + 42;\n", "\\q\n", "SELECT 'open", ""] {
        let (code, out, err) = answer(&format!("{end}{after}"), &[]);
        assert_eq!(code, 4, "{after:?}: {err}");
        assert!(!out.contains("4242"), "{after:?}: {out}");
        assert!(err.contains(LOST), "{after:?}: {err}");
    }

    // A refusal of the client on a read-only session is no lost connection, and the
    // complete statement that an open quote holds back is counted.
    let (code, out, err) = answer(
        "CHECKPOINT;\nSELECT 4200 + 42;\nCHECKPOINT;SELECT '\n",
        &["--read-only"],
    );
    assert_eq!(code, 7, "{err}");
    assert!(out.contains("4242"), "{out}");
    assert_eq!(err.matches("refusing CHECKPOINT").count(), 1, "{err}");
    assert!(
        err.contains("Nothing from line 3 on was sent, the complete statement before it included"),
        "{err}"
    );
}
