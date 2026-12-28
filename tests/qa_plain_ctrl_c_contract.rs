//! Ctrl+C in plain mode, from the side of a person who does not wait for the prompt.
//!
//! `tests/plain_ctrl_c_contract.rs` presses one key at a time. Here the keys come
//! together, the terminal is shared with a hidden question, and the client is ended
//! while its reading thread waits. A pipe has no such key and must see no change.
//!
//! No step waits for a time: each one waits for what the client, the terminal or the
//! server says, and the limit only ends a run that hangs.
//!
//! Unix only: the Windows equivalent needs ConPTY.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]
#![cfg(unix)]

use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::process::ExitStatusExt as _;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Only something that never happens reaches this, however slow the machine is.
const LIMIT: Duration = Duration::from_secs(120);

const CTRL_C: &str = "\x03";
const CTRL_D: &str = "\x04";

const FIRST_PROMPT: &str = " => ";
const NEXT_PROMPT: &str = "... > ";
const DROPPED: &str = "Dropped the unfinished statement. It was not sent.";
const NOTHING_TYPED: &str = "Nothing is waiting to run.";
const NOT_SENT: &str = "Cancelled. Nothing was sent.";

fn uri() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

/// The same server, another database.
fn uri_of(uri: &str, database: &str) -> String {
    let (server, rest) = uri.rsplit_once('/').expect("a database in the URI");
    let options = rest.find('?').map_or("", |at| &rest[at..]);
    format!("{server}/{database}{options}")
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !ready() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs one statement in a session of its own and returns its rows as CSV.
fn query(uri: &str, sql: &str) -> String {
    let root = tempfile::tempdir().expect("private state");
    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", root.path())
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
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

/// Something on the server that goes away with the test.
struct Fixture<'a> {
    uri: &'a str,
    kind: &'static str,
    name: String,
}

impl<'a> Fixture<'a> {
    fn new(uri: &'a str, kind: &'static str, purpose: &str, tail: &str) -> Self {
        let name = format!("qa_plain_ctrl_c_{purpose}_{}", std::process::id());
        query(uri, &format!("CREATE {kind} {name} {tail};"));
        Self { uri, kind, name }
    }

    /// A table with one row, which every dropped `DELETE` would have removed.
    fn table(uri: &'a str, purpose: &str) -> Self {
        Self::new(uri, "TABLE", purpose, "AS SELECT 1 AS id")
    }

    fn rows(&self) -> usize {
        let rows = query(self.uri, &format!("SELECT id FROM {};", self.name));
        rows.lines().count() - 1
    }
}

impl Drop for Fixture<'_> {
    fn drop(&mut self) {
        query(self.uri, &format!("DROP {} {};", self.kind, self.name));
    }
}

/// Plain mode on a pseudo-terminal of its own.
struct Terminal {
    script: Child,
    keys: ChildStdin,
    read: usize,
    root: tempfile::TempDir,
}

impl Terminal {
    /// Opens a session and waits for its first prompt.
    fn open(uri: &str, options: &str) -> Option<Self> {
        let binary = env!("CARGO_BIN_EXE_ignatius");
        // `exec` makes the shell's own number the number of the client.
        let inner = format!(
            "tty > \"$QA_ROOT/tty\" && echo $$ > \"$QA_ROOT/pid\" && \
             exec {binary} --plain connect {options} '{uri}'"
        );
        let mut command = Command::new("script");
        // BSD and util-linux disagree about where the command goes. `-e` makes
        // util-linux return the exit code of the client; BSD does already.
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "sh", "-c", &inner]);
        }
        let root = tempfile::tempdir().expect("private state");
        let shown = File::create(root.path().join("shown")).expect("private transcript");
        let script = command
            .env("SHELL", "/bin/sh")
            .env("QA_ROOT", root.path())
            .env("IGNATIUS_CONFIG_DIR", root.path())
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(shown)
            .stderr(Stdio::inherit())
            .spawn();
        let Ok(mut script) = script else {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return None;
        };
        let keys = script.stdin.take().expect("stdin");
        let mut terminal = Self {
            script,
            keys,
            read: 0,
            root,
        };
        terminal.sees(FIRST_PROMPT);
        Some(terminal)
    }

    fn transcript(&self) -> String {
        let bytes = std::fs::read(self.root.path().join("shown")).expect("read the transcript");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Waits until the terminal shows `text`, and returns what came before it since
    /// the last call.
    fn sees(&mut self, text: &str) -> String {
        let deadline = Instant::now() + LIMIT;
        loop {
            let ended = self.script.try_wait().expect("poll the owned pty");
            let transcript = self.transcript();
            if let Some(at) = transcript[self.read..].find(text) {
                let before = transcript[self.read..self.read + at].to_owned();
                self.read += at + text.len();
                return before;
            }
            assert!(
                ended.is_none() && Instant::now() < deadline,
                "the terminal never showed {text:?} ({ended:?}): {transcript}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Hands all of `keys` to the terminal in one piece.
    fn types(&mut self, keys: &str) {
        self.keys.write_all(keys.as_bytes()).expect("type");
        self.keys.flush().expect("type");
    }

    /// Whether the terminal shows what is typed, asked of the terminal itself.
    fn echoes(&self) -> bool {
        let name = std::fs::read_to_string(self.root.path().join("tty")).expect("the terminal");
        let flags = Command::new("stty")
            .arg("-a")
            .stdin(File::open(name.trim()).expect("open the owned terminal"))
            .output()
            .expect("read the flags of the owned terminal");
        !String::from_utf8_lossy(&flags.stdout)
            .split(|c: char| c.is_whitespace() || c == ';')
            .any(|flag| flag == "-echo")
    }

    /// Waits for the hidden question for `name`, and for the echo to be off.
    fn is_asked_for(&mut self, name: &str) {
        self.sees(&format!("Value for :{name} "));
        self.sees("empty is valid): ");
        wait_for("the echo goes off", || !self.echoes());
    }

    fn client(&self) -> String {
        let pid = std::fs::read_to_string(self.root.path().join("pid")).expect("the client");
        pid.trim().to_owned()
    }

    fn ends(&mut self) -> ExitStatus {
        let mut status = None;
        wait_for("the client leaves", || {
            status = self.script.try_wait().expect("poll the owned pty");
            status.is_some()
        });
        status.expect("it left")
    }

    /// Asks until the session answers. How many of many Ctrl+C are heard one by one
    /// is not a promise, and a late one drops a question that came with it.
    fn settles(&mut self) {
        let mut asked = 0;
        wait_for("the session answers", || {
            self.types(&format!("SELECT 'settled ' || 'at {asked}';\n"));
            asked += 1;
            let patience = Instant::now() + Duration::from_secs(1);
            while Instant::now() < patience {
                if self.transcript()[self.read..].contains("settled at") {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        });
        self.answers("settled");
    }

    /// Proves that the session still answers.
    fn answers(&mut self, marker: &str) {
        self.types(&format!("SELECT 'still ' || '{marker}';\n"));
        self.sees(&format!("still {marker}"));
        self.sees(FIRST_PROMPT);
    }
}

impl Drop for Terminal {
    /// Closing the terminal ends the client too, also when a test failed.
    fn drop(&mut self) {
        let _ = self.script.kill();
        let _ = self.script.wait();
    }
}

fn send_signal(signal: &str, pid: &str) {
    let sent = Command::new("kill").args([signal, pid]).status();
    assert!(sent.expect("run kill").success(), "{signal} {pid}");
}

/// Whether the process still runs. One that nobody has collected yet does not.
fn runs(pid: &str) -> bool {
    let state = Command::new("ps").args(["-o", "stat=", "-p", pid]).output();
    let state = state.expect("run ps").stdout;
    let state = String::from_utf8_lossy(&state).trim().to_owned();
    !state.is_empty() && !state.starts_with('Z')
}

/// A connection that stalls hands over Ctrl+C, the semicolon and Enter at once.
/// The signal and the line then race to the client. Before the wait that this
/// tests, the dropped `DELETE` ran in about one round out of five.
#[test]
fn keys_that_come_together_with_ctrl_c_never_run_the_dropped_statement() {
    let Some(uri) = uri() else { return };
    let table = Fixture::table(&uri, "together");
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    for round in 0..60 {
        terminal.types(&format!("DELETE FROM {}\n", table.name));
        terminal.sees(NEXT_PROMPT);
        terminal.types(&format!("{CTRL_C};\n"));
        let said = terminal.sees(FIRST_PROMPT);
        assert!(
            said.contains(DROPPED) != said.contains(NOT_SENT) && !said.contains("affected"),
            "round {round}: {said}"
        );
        // The semicolon may still be on its way as a statement of its own.
        terminal.answers(&format!("here {round}."));
    }
    assert_eq!(table.rows(), 1);
}

/// The same race at the question, where the line that follows is the right answer.
#[test]
fn an_answer_that_comes_together_with_ctrl_c_approves_nothing() {
    let Some(uri) = uri() else { return };
    let table = Fixture::table(&uri, "approval");
    let Some(mut terminal) = Terminal::open(&uri, "--environment production") else {
        return;
    };

    for round in 0..40 {
        terminal.types(&format!("DELETE FROM {} WHERE id = 1;\n", table.name));
        terminal.sees("Type the database name (");
        let name = terminal.sees(")");
        terminal.sees("or press enter to cancel: ");
        terminal.types(&format!("{CTRL_C}{name}\n"));
        let said = terminal.sees("[PROD] => ");
        assert!(
            said.contains(NOT_SENT) && !said.contains("affected"),
            "round {round}: {said}"
        );
        // When Ctrl+C was heard first, the answer may still be on its way as SQL.
        terminal.types(CTRL_C);
        terminal.sees("Type \\q to leave.");
        terminal.sees("[PROD] => ");
    }
    assert_eq!(table.rows(), 1);
}

/// The reading thread and the hidden question read the same terminal. A thread that
/// still waited after Ctrl+C would take the answer, or show it.
#[test]
fn a_hidden_answer_after_ctrl_c_arrives_whole_and_is_never_shown() {
    let Some(uri) = uri() else { return };
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    for round in 0..8 {
        // At a first prompt, at a next one, and in the question itself.
        terminal.types(CTRL_C);
        terminal.sees(NOTHING_TYPED);
        terminal.sees(FIRST_PROMPT);
        terminal.types("SELECT\n");
        terminal.sees(NEXT_PROMPT);
        terminal.types(CTRL_C);
        terminal.sees(DROPPED);
        terminal.sees(FIRST_PROMPT);
        terminal.types("SELECT :first, :second;\n");
        terminal.is_asked_for("first");
        terminal.types("dropped-one\r");
        terminal.is_asked_for("second");
        terminal.types("dropped-two");
        terminal.types(CTRL_C);
        terminal.sees(NOT_SENT);
        terminal.sees(FIRST_PROMPT);
        assert!(terminal.echoes(), "the echo stayed off");

        // The server returns the digest, so the answer itself can stay hidden.
        let answer = format!("hidden-answer-{round}");
        terminal.types("SELECT 'digest ' || md5(:value);\n");
        terminal.is_asked_for("value");
        terminal.types(&format!("{answer}\r"));
        let digest = query(&uri, &format!("SELECT md5('{answer}');"));
        let digest = digest.lines().nth(1).expect("a digest");
        terminal.sees(&format!("digest {digest}"));
        terminal.sees(FIRST_PROMPT);
        assert!(terminal.echoes(), "the echo stayed off");
    }
    let transcript = terminal.transcript();
    assert!(!transcript.contains("hidden-answer"), "{transcript}");
    assert!(!transcript.contains("dropped-"), "{transcript}");
}

#[test]
fn ctrl_c_pressed_again_and_again_leaves_nothing_behind_for_the_next_statement() {
    let Some(uri) = uri() else { return };
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    for round in 0..5 {
        let marker = format!("qa_plain_ctrl_c_{round}_{}", std::process::id());
        terminal.types(&format!("SELECT pg_sleep(600) AS {marker};\n"));
        let running = format!(
            "SELECT pid FROM pg_stat_activity WHERE state = 'active' \
             AND pid <> pg_backend_pid() AND query LIKE '%{marker}%';"
        );
        wait_for("the statement runs", || {
            query(&uri, &running).lines().count() == 2
        });
        terminal.types(CTRL_C);
        terminal.types(CTRL_C);
        terminal.sees("Query cancelled by server");
        terminal.sees(FIRST_PROMPT);
        for _ in 0..20 {
            terminal.types(CTRL_C);
        }
        terminal.sees(NOTHING_TYPED);
        terminal.settles();
        terminal.types("SELECT\n");
        terminal.sees(NEXT_PROMPT);
        terminal.types(CTRL_C);
        terminal.sees(DROPPED);
        terminal.sees(FIRST_PROMPT);
        terminal.answers(&marker);
    }
}

/// `\complete` waits for the catalogue, which another session has locked. The lock is
/// in a database of its own, so that it holds up nobody else.
#[test]
fn ctrl_c_ends_a_schema_read_that_waits_and_the_list_works_afterwards() {
    let Some(uri) = uri() else { return };
    let database = Fixture::new(&uri, "DATABASE", "locked", "");
    let locked = uri_of(&uri, &database.name);
    let Some(mut holder) = Terminal::open(&locked, "") else {
        return;
    };
    let mut terminal = Terminal::open(&locked, "").expect("a second terminal");

    holder.types("BEGIN;\n");
    holder.sees("[in transaction] => ");
    holder.types("LOCK TABLE pg_catalog.pg_class IN ACCESS EXCLUSIVE MODE;\n");
    holder.sees("[in transaction] => ");

    terminal.types("SELECT * FROM pg_cl\n");
    terminal.sees(NEXT_PROMPT);
    terminal.types("\\complete\n");
    terminal.sees("Loading schema snapshot");
    let waiting = format!(
        "SELECT pid FROM pg_stat_activity WHERE datname = '{}' AND wait_event_type = 'Lock';",
        database.name
    );
    wait_for("the schema read waits", || {
        query(&uri, &waiting).lines().count() == 2
    });
    terminal.types(CTRL_C);
    terminal.sees(DROPPED);
    terminal.sees(FIRST_PROMPT);
    // The connection is free again while the lock is still there.
    terminal.answers("free");

    holder.types("ROLLBACK;\n");
    holder.sees("Completed.");
    // The interrupted read was not kept as an answer.
    terminal.types("SELECT * FROM pg_cl\n");
    terminal.sees(NEXT_PROMPT);
    terminal.types("\\complete\n");
    terminal.sees("Candidates come from one local schema snapshot.");
    terminal.sees(NEXT_PROMPT);
    // Dropping the statement closes its list too.
    terminal.types(CTRL_C);
    terminal.sees(DROPPED);
    terminal.sees(FIRST_PROMPT);
    terminal.types("\\use 1\n");
    terminal.sees("No completion list is open.");

    for mut session in [holder, terminal] {
        session.types("\\q\n");
        assert!(session.ends().success());
    }
}

#[test]
fn a_failed_transaction_survives_ctrl_c_and_ctrl_d_then_leaves_with_success() {
    let Some(uri) = uri() else { return };
    let Some(mut terminal) = Terminal::open(&uri, "") else {
        return;
    };

    terminal.types("BEGIN;\n");
    terminal.sees("[in transaction] => ");
    terminal.types("SELECT 1 / 0;\n");
    terminal.sees("[transaction failed] => ");
    // An open quote would keep every later line, so it has to go as well.
    terminal.types("SELECT '\n");
    terminal.sees(NEXT_PROMPT);
    terminal.types(CTRL_C);
    terminal.sees(DROPPED);
    terminal.sees("[transaction failed] => ");
    terminal.types("ROLLBACK;\n");
    terminal.sees("Completed.");
    terminal.sees(FIRST_PROMPT);
    terminal.types(CTRL_C);
    terminal.sees(NOTHING_TYPED);
    terminal.sees(FIRST_PROMPT);
    terminal.types(CTRL_D);
    let status = terminal.ends();
    assert!(status.success(), "{status}: {}", terminal.transcript());
}

/// The thread that waits for a line must not keep the client alive.
#[test]
fn a_waiting_read_does_not_outlive_sigterm_or_the_terminal() {
    let Some(uri) = uri() else { return };
    for closes in [false, true] {
        let Some(mut terminal) = Terminal::open(&uri, "") else {
            return;
        };
        terminal.types(CTRL_C);
        terminal.sees(NOTHING_TYPED);
        terminal.sees(FIRST_PROMPT);
        let client = terminal.client();
        assert!(runs(&client), "{client}");
        if closes {
            drop(terminal);
        } else {
            send_signal("-TERM", &client);
            assert!(!terminal.ends().success(), "ended by a signal");
        }
        wait_for("the client is gone", || !runs(&client));
    }
}

/// Reads what the client says until it shows `text`.
fn reads_until(said: &mut impl Read, text: &str) {
    let mut seen = Vec::new();
    let mut byte = [0];
    while !seen.ends_with(text.as_bytes()) {
        let read = said.read(&mut byte).expect("read the messages");
        assert_eq!(read, 1, "{text:?}: {}", String::from_utf8_lossy(&seen));
        seen.push(byte[0]);
    }
}

/// A pipe has no Ctrl+C key. A signal ends the client before the first statement,
/// and after it drops nothing that a script has already written.
#[test]
fn a_signal_does_to_a_pipe_what_it_did_before() {
    let Some(uri) = uri() else { return };
    let table = Fixture::table(&uri, "pipe");
    for after_a_statement in [false, true] {
        let root = tempfile::tempdir().expect("private state");
        let mut client = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .args(["--plain", "connect", &uri])
            .env("IGNATIUS_CONFIG_DIR", root.path())
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the client");
        let pid = client.id().to_string();
        let mut input = client.stdin.take().expect("stdin");
        let mut said = client.stderr.take().expect("stderr");
        reads_until(&mut said, FIRST_PROMPT);
        if !after_a_statement {
            send_signal("-INT", &pid);
            let status = client.wait().expect("the client");
            assert_eq!(status.signal(), Some(2), "{status}");
            continue;
        }
        input.write_all(b"SELECT 1;\n").expect("write");
        reads_until(&mut said, FIRST_PROMPT);
        writeln!(input, "DELETE FROM {}", table.name).expect("write");
        reads_until(&mut said, NEXT_PROMPT);
        send_signal("-INT", &pid);
        input.write_all(b"WHERE id = 1\n").expect("write");
        reads_until(&mut said, NEXT_PROMPT);
        input.write_all(b";\n").expect("write");
        reads_until(&mut said, "1 row affected");
        drop(input);
        assert!(client.wait().expect("the client").success());
        assert_eq!(table.rows(), 0);
    }
}
