//! Ctrl+C in plain mode, pressed on a real pseudo-terminal.
//!
//! The byte 0x03 is written to the terminal, so the terminal driver makes the
//! `SIGINT` and throws away the half-typed line, as it does for a person. A
//! statement that Ctrl+C dropped must never reach the server, and the row it
//! would have deleted is what proves that.
//!
//! No step waits for a time: each one waits for what the client or the server
//! says, and the limit only ends a run that hangs.
//!
//! Unix only: the Windows equivalent needs ConPTY.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]
#![cfg(unix)]

use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// Only something that never happens reaches this, however slow the machine is.
const LIMIT: Duration = Duration::from_secs(120);

const CTRL_C: &str = "\x03";
const CTRL_D: &str = "\x04";

const DROPPED: &str = "Dropped the unfinished statement. It was not sent. Type \\q to leave.\r\n";
const NOTHING_TYPED: &str = "Nothing is waiting to run. Type \\q to leave.\r\n";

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
        .env("IGNATIUS_DATA_DIR", root.path().join("data"));
    command
}

/// Runs one statement in a session of its own and returns its rows as CSV.
fn query(uri: &str, sql: &str) -> String {
    let root = tempfile::tempdir().expect("private state");
    let output = client(&root)
        .args(["query", "--format", "csv", "-c", sql, uri])
        .output()
        .expect("run the statement");
    assert!(
        output.status.success(),
        "{sql}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("CSV is text")
}

/// A table with one row, which every dropped `DELETE` would have removed.
struct Table<'a> {
    uri: &'a str,
    name: String,
}

impl<'a> Table<'a> {
    fn new(uri: &'a str, purpose: &str) -> Self {
        let name = format!("plain_ctrl_c_{purpose}_{}", std::process::id());
        query(uri, &format!("CREATE TABLE {name} AS SELECT 1 AS id;"));
        Self { uri, name }
    }

    fn rows(&self) -> usize {
        query(self.uri, &format!("SELECT id FROM {};", self.name))
            .lines()
            .count()
            - 1
    }
}

impl Drop for Table<'_> {
    fn drop(&mut self) {
        query(self.uri, &format!("DROP TABLE {};", self.name));
    }
}

/// Plain mode on a pseudo-terminal of its own.
struct Terminal {
    child: Child,
    keys: ChildStdin,
    shown: tempfile::NamedTempFile,
    read: usize,
    _root: tempfile::TempDir,
}

impl Terminal {
    /// Opens a session and waits for its first prompt.
    fn open(uri: &str, options: &str) -> Option<Self> {
        let binary = env!("CARGO_BIN_EXE_ignatius");
        let inner = format!("exec {binary} --plain connect {options} '{uri}'");
        let mut command = Command::new("script");
        // BSD and util-linux disagree about where the command goes. `-e` makes
        // util-linux return the exit code of the client; BSD does already.
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "sh", "-c", &inner]);
        }
        let root = tempfile::tempdir().expect("private state");
        let shown = tempfile::NamedTempFile::new_in(root.path()).expect("private transcript");
        let child = command
            .env("IGNATIUS_CONFIG_DIR", root.path())
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(shown.reopen().expect("transcript writer"))
            .stderr(Stdio::inherit())
            .spawn();
        let Ok(mut child) = child else {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return None;
        };
        let keys = child.stdin.take().expect("stdin");
        let mut terminal = Self {
            child,
            keys,
            shown,
            read: 0,
            _root: root,
        };
        terminal.sees(" => ");
        Some(terminal)
    }

    fn transcript(&self) -> String {
        let bytes = std::fs::read(self.shown.path()).expect("read the transcript");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn give_up(&self, why: &str) -> ! {
        panic!("{why}: {}", self.transcript());
    }

    /// Waits until the terminal shows `text` after what was already read.
    fn sees(&mut self, text: &str) {
        let deadline = Instant::now() + LIMIT;
        loop {
            let ended = self.child.try_wait().expect("poll the owned pty");
            let transcript = self.transcript();
            if let Some(at) = transcript[self.read..].find(text) {
                self.read += at + text.len();
                return;
            }
            if let Some(status) = ended {
                self.give_up(&format!("the client left with {status} before {text:?}"));
            }
            if Instant::now() >= deadline {
                self.give_up(&format!("the terminal never showed {text:?}"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn types(&mut self, keys: &str) {
        self.keys.write_all(keys.as_bytes()).expect("type");
        self.keys.flush().expect("type");
    }

    /// Leaves with `\q` and returns the whole transcript.
    fn leaves(mut self) -> String {
        self.types("\\q\n");
        let deadline = Instant::now() + LIMIT;
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().expect("poll the owned pty") {
                let transcript = self.transcript();
                assert!(status.success(), "{status}: {transcript}");
                return transcript;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.give_up("the client did not leave");
    }
}

impl Drop for Terminal {
    /// Closing the terminal ends the client too, also when a test failed.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Types a `DELETE` over two lines, presses Ctrl+C and then ends whatever
/// statement is left with a semicolon.
fn drop_a_delete(terminal: &mut Terminal, table: &Table<'_>) {
    terminal.types(&format!("DELETE\nFROM {}\n", table.name));
    terminal.sees("... > ");
    terminal.sees("... > ");
    // The start of a third line, which the terminal driver throws away.
    terminal.types("WHERE true");
    terminal.sees("WHERE true");
    terminal.types(CTRL_C);
    terminal.sees(DROPPED);
    terminal.sees(" => ");
    terminal.types("\n;\n");
    terminal.types("SELECT 'still ' || 'here';\n");
    terminal.sees("still here");
    terminal.sees(" => ");
}

/// Waits until the server runs the statement that carries `marker`.
fn wait_until_running(uri: &str, marker: &str) {
    let sql = format!(
        "SELECT pid FROM pg_stat_activity WHERE state = 'active' \
         AND pid <> pg_backend_pid() AND query LIKE '%{marker}%';"
    );
    let deadline = Instant::now() + LIMIT;
    while query(uri, &sql).lines().count() < 2 {
        assert!(Instant::now() < deadline, "{marker} never ran");
    }
}

#[test]
fn ctrl_c_before_the_first_statement_drops_what_was_typed_and_stays() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "before");
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    drop_a_delete(&mut terminal, &table);

    let transcript = terminal.leaves();
    assert!(!transcript.contains("affected"), "{transcript}");
    assert_eq!(table.rows(), 1, "{transcript}");
}

#[test]
fn ctrl_c_after_a_statement_ran_drops_what_was_typed() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "after");
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    terminal.types("SELECT 'first ' || 'ran';\n");
    terminal.sees("first ran");
    terminal.sees(" => ");
    drop_a_delete(&mut terminal, &table);

    let transcript = terminal.leaves();
    assert!(!transcript.contains("affected"), "{transcript}");
    assert_eq!(table.rows(), 1, "{transcript}");
}

#[test]
fn ctrl_c_drops_the_part_of_a_line_that_ctrl_d_had_handed_over() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "handed");
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    // Ctrl+D in the middle of a line gives the client what stands before it.
    terminal.types(&format!("DELETE FROM {}", table.name));
    terminal.sees(&table.name);
    terminal.types(CTRL_D);
    // Nothing shows that the client has it. Too short a pause proves less and
    // fails nothing; `typed::tests` has the same case without a terminal.
    std::thread::sleep(Duration::from_millis(300));
    terminal.types(CTRL_C);
    terminal.sees(NOTHING_TYPED);
    terminal.sees(" => ");
    terminal.types(";\n");
    terminal.types("SELECT 'still ' || 'here';\n");
    terminal.sees("still here");

    let transcript = terminal.leaves();
    assert!(!transcript.contains("affected"), "{transcript}");
    assert_eq!(table.rows(), 1, "{transcript}");
}

#[test]
fn ctrl_c_keeps_an_open_transaction_and_an_empty_prompt_stays() {
    let Some(uri) = uri() else { return };
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    terminal.types(CTRL_C);
    terminal.sees(NOTHING_TYPED);
    terminal.sees(" => ");
    terminal.types(CTRL_C);
    terminal.sees(NOTHING_TYPED);
    terminal.sees(" => ");

    terminal.types("BEGIN;\n");
    terminal.sees("[in transaction] => ");
    terminal.types("SELECT txid_current() AS same_one \\gset\n");
    terminal.sees("... > ");
    terminal.types(CTRL_C);
    terminal.sees(DROPPED);
    terminal.sees("[in transaction] => ");
    // The server agrees with the prompt: outside a transaction this is refused.
    terminal.types("SAVEPOINT still_open;\n");
    terminal.sees("Completed.");
    terminal.sees("[in transaction] => ");
    terminal.types("ROLLBACK;\n");
    terminal.sees("Completed.");
    terminal.leaves();
}

#[test]
fn ctrl_c_still_cancels_a_running_statement_and_the_session_goes_on() {
    let Some(uri) = uri() else { return };
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    for round in ["first", "second"] {
        let marker = format!("plain_ctrl_c_{round}_{}", std::process::id());
        terminal.types(&format!("SELECT pg_sleep(600) AS {marker};\n"));
        wait_until_running(&uri, &marker);
        terminal.types(CTRL_C);
        terminal.sees("57014");
        terminal.sees("Query cancelled by server");
        terminal.sees(" => ");
        // What was cancelled is not left at the prompt.
        terminal.types("SELECT 'goes ' || 'on';\n");
        terminal.sees("goes on");
        terminal.sees(" => ");
    }
    terminal.leaves();
}

#[test]
fn ctrl_c_at_a_production_confirmation_sends_nothing() {
    let Some(uri) = uri() else { return };
    let table = Table::new(&uri, "production");
    let Some(mut terminal) = Terminal::open(&uri, "--environment production") else {
        return;
    };

    for _ in 0..2 {
        terminal.types(&format!("DELETE FROM {};\n", table.name));
        terminal.sees("or press enter to cancel: ");
        // Half an answer, thrown away with the rest.
        terminal.types("ignatius");
        terminal.sees("ignatius");
        terminal.types(CTRL_C);
        terminal.sees("Cancelled. Nothing was sent.");
        terminal.sees("[PROD] => ");
        terminal.types("SELECT 'goes ' || 'on';\n");
        terminal.sees("goes on");
        terminal.sees("[PROD] => ");
    }

    let transcript = terminal.leaves();
    assert_eq!(table.rows(), 1, "{transcript}");
}

#[test]
fn ctrl_c_at_a_hidden_value_sends_nothing() {
    let Some(uri) = uri() else { return };
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    terminal.types("SELECT :value;\n");
    terminal.sees("Value for :value");
    terminal.sees("empty is valid): ");
    terminal.types(CTRL_C);
    terminal.sees("Cancelled. Nothing was sent.");
    terminal.sees(" => ");
    terminal.types("SELECT 'goes ' || 'on';\n");
    terminal.sees("goes on");
    terminal.leaves();
}
