//! QA contract: moving the file work off the screen's thread loses nothing. A recovery
//! copy that could not be written is tried again, what ran just before quitting is in the
//! history, an export that was asked for before quitting is whole, and a new connection
//! closes the screens of the old one and nothing else.
//!
//! Two tests open the real workbench on a server that refuses it. The live
//! tests need `IGNATIUS_TEST_PG_URI`. Without it they skip.

#![cfg(unix)]
#![allow(clippy::print_stderr)]

use ignatius::app::palette::PaletteCommand;
use ignatius::app::{Action, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::history::{Entry, History, Outcome};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::recovery::{RECOVERY_DIR_NAME, RECOVERY_FILE_NAME, RecoveryJournal};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[path = "support/pty_screen.rs"]
mod pty_screen;

/// Only a step that never comes reaches this. A slow machine can take many seconds.
const STEP_LIMIT: Duration = Duration::from_secs(60);
/// Refused at once, so that the workbench opens and stays.
const REFUSED: &str = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";
const ROWS: usize = 30;
const COLUMNS: usize = 100;

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

/// The real workbench in a terminal of its own, with its files in a private folder.
struct Workbench {
    child: Child,
    root: tempfile::TempDir,
}

impl Workbench {
    fn open(target: &str, config: &str) -> Option<Self> {
        Self::open_in(tempfile::tempdir().expect("private state"), target, config)
    }

    fn open_in(root: tempfile::TempDir, target: &str, config: &str) -> Option<Self> {
        Self::open_with(root, target, "", config)
    }

    /// `flags` are split at spaces.
    fn open_with(root: tempfile::TempDir, target: &str, flags: &str, config: &str) -> Option<Self> {
        const INNER: &str = r#"stty sane rows 30 cols 100 && printf '%s' "$$" > "$QA_PID" &&
exec "$QA_BINARY" --ascii --color never connect $QA_FLAGS "$QA_TARGET""#;
        std::fs::write(root.path().join("config.toml"), config).expect("write the config");
        let screen = std::fs::File::create(root.path().join("screen")).expect("screen capture");
        let mut command = Command::new("script");
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", INNER, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "sh", "-c", INNER]);
        }
        let child = command
            .env_clear()
            .env(
                "PATH",
                std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
            )
            .env("SHELL", "/bin/sh")
            .env("TERM", "xterm-256color")
            .env("HOME", root.path())
            .env("IGNATIUS_CONFIG_DIR", root.path())
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .env("IGNATIUS_NO_SETUP", "1")
            .env("PGPASSFILE", root.path().join("no-passfile"))
            .env("QA_BINARY", env!("CARGO_BIN_EXE_ignatius"))
            .env("QA_PID", root.path().join("pid"))
            .env("QA_TARGET", target)
            .env("QA_FLAGS", flags)
            .stdin(Stdio::piped())
            .stdout(screen)
            .spawn();
        match child {
            Ok(child) => Some(Self { child, root }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skipping: `script` is not available to allocate a pty");
                None
            }
            Err(error) => panic!("open the workbench: {error}"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn send(&mut self, bytes: &[u8]) {
        let stdin = self.child.stdin.as_mut().expect("the keyboard");
        stdin.write_all(bytes).expect("press keys");
    }

    fn transcript(&self) -> String {
        let bytes = std::fs::read(self.path("screen")).expect("read the screen");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn signal(&self, signal: &str) {
        let pid = std::fs::read_to_string(self.path("pid")).expect("the client");
        let sent = Command::new("kill").args([signal, pid.trim()]).status();
        assert!(sent.expect("run kill").success(), "{signal}");
    }

    fn screen(&self) -> String {
        let transcript = self.transcript();
        let painted = transcript
            .rsplit_once("\x1b[?25l")
            .map_or("", |(frame, _)| frame);
        pty_screen::rendered_screen(painted, COLUMNS, ROWS, false).join("\n")
    }

    fn wait_for(&mut self, what: &str, ready: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + STEP_LIMIT;
        loop {
            let screen = self.screen();
            if ready(&screen) {
                return screen;
            }
            assert!(
                self.child.try_wait().expect("poll").is_none(),
                "the workbench ended before {what}:\n{screen}"
            );
            assert!(Instant::now() < deadline, "no {what}:\n{screen}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Empties the starter buffer and types this instead.
    fn type_draft(&mut self, sql: &str) {
        let mut keys = b"\x1b[1;5H".to_vec();
        keys.extend(b"\x1b[3~".repeat(160));
        keys.extend_from_slice(sql.as_bytes());
        self.send(&keys);
        self.wait_for("the typed SQL", |screen| screen.contains(sql));
    }

    fn wait_for_end(&mut self) -> std::process::ExitStatus {
        let deadline = Instant::now() + STEP_LIMIT;
        loop {
            if let Some(status) = self.child.try_wait().expect("poll") {
                return status;
            }
            assert!(Instant::now() < deadline, "it never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            if let Ok(pid) = std::fs::read_to_string(self.path("pid")) {
                let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn saved_draft(dir: &Path) -> Option<String> {
    let journal = RecoveryJournal::load_from_disk(dir).ok().flatten()?;
    Some(journal.buffers[journal.active_buffer_idx].sql.clone())
}

/// A full disk or a lost folder can last a moment. The user stops typing and reads; the
/// draft must still reach the disk once writing works again, without another key.
#[test]
fn a_recovery_copy_that_failed_is_written_once_the_disk_takes_it() {
    let Some(mut bench) = Workbench::open(REFUSED, "[ui]\ncompletion = false\n") else {
        return;
    };
    bench.wait_for("the editor", |screen| {
        screen.contains("Connection failed") && screen.contains("SELECT current_database()")
    });
    let dir = bench.path("data").join(RECOVERY_DIR_NAME);
    let journal = dir.join(RECOVERY_FILE_NAME);
    // A folder in the place of the file: every write to it fails.
    if journal.exists() {
        std::fs::remove_file(&journal).expect("clear the way");
    }
    std::fs::create_dir(&journal).expect("block the file");
    bench.type_draft("SELECT 'typed while the disk was full';");
    // Longer than the two seconds between two copies, so that the whole draft was tried.
    std::thread::sleep(Duration::from_secs(3));
    std::fs::remove_dir(&journal).expect("writing works again");

    let deadline = Instant::now() + Duration::from_secs(10);
    while saved_draft(&dir).is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        saved_draft(&dir).as_deref(),
        Some("SELECT 'typed while the disk was full';"),
        "ten seconds after writing works again, a crash would still lose the draft"
    );
}

/// A server that asks for a password has not failed yet, and a profile says what its
/// database is before the server does.
#[test]
fn live_the_header_waits_for_a_password_and_shows_the_known_classification() {
    let Some(uri) = uri_or_skip() else { return };
    let (user, password, address, database) = uri
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('@'))
        .and_then(|(login, place)| {
            let (user, password) = login.split_once(':')?;
            let (address, database) = place.split_once('/')?;
            Some((user, password, address, database.split('?').next()?))
        })
        .expect("a URI with a user, a password and a database");
    let (host, port) = address.rsplit_once(':').expect("a port");
    let config = format!(
        "[ui]\ncompletion = false\n[profiles.p]\nhost = \"{host}\"\nport = {port}\n\
         user = \"{user}\"\ndbname = \"{database}\"\nenvironment = \"production\"\n"
    );
    let header = |screen: &str| screen.lines().next().unwrap_or_default().to_owned();

    let Some(mut bench) = Workbench::open("@p", &config) else {
        return;
    };
    let screen = bench.wait_for("the prompt", |screen| screen.contains("Password:"));
    let line = header(&screen);
    assert!(line.contains("Waiting for password"), "{screen}");
    assert!(line.contains("[PROD]"), "{screen}");
    assert!(!screen.contains("Connection failed"), "{screen}");

    bench.send(format!("{password}\r").as_bytes());
    bench.wait_for("a session", |screen| {
        let line = header(screen);
        line.contains(database) && line.contains("[PROD]")
    });

    // Without an answer the attempt has failed, and the screen says so.
    let mut bench = Workbench::open("@p", &config).expect("a second terminal");
    bench.wait_for("the prompt", |screen| screen.contains("Password:"));
    bench.send(b"\x1b");
    bench.wait_for("the failure", |screen| {
        let line = header(screen);
        line.contains("Connection failed")
            && line.contains("failed during")
            && line.contains("[PROD]")
    });
}

/// The picker leads back to the target that the flags were given for, and they still hold:
/// production asks before a write, and the server refuses it.
#[test]
fn live_the_flags_hold_when_the_same_profile_is_picked_again() {
    let Some(uri) = uri_or_skip() else { return };
    let (login, place) = uri
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('@'))
        .expect("a login");
    let (user, password) = login.split_once(':').expect("a password");
    let (address, database) = place.split_once('/').expect("a database");
    let database = database.split('?').next().expect("a name");
    let (host, port) = address.rsplit_once(':').expect("a port");
    let profile = |name: &str| {
        format!(
            "[profiles.{name}]\nhost = \"{host}\"\nport = {port}\nuser = \"{user}\"\n\
             dbname = \"{database}\"\n"
        )
    };
    let config = format!(
        "[ui]\ncompletion = false\n{}{}environment = \"staging\"\n",
        profile("first"),
        profile("second")
    );
    let root = tempfile::tempdir().expect("private state");
    let Some(mut bench) = Workbench::open_with(
        root,
        "@first",
        "--environment production --read-only",
        &config,
    ) else {
        return;
    };
    let header = |screen: &str| screen.lines().next().unwrap_or_default().to_owned();
    let connect = |bench: &mut Workbench, mark: &str| {
        let screen = bench.wait_for("the prompt", |screen| screen.contains("Password:"));
        assert!(header(&screen).contains(mark), "{mark}:\n{screen}");
        bench.send(format!("{password}\r").as_bytes());
        bench.wait_for("a session", |screen| {
            let line = header(screen);
            line.contains(mark) && screen.contains("Autocommit") && !screen.contains("Password:")
        });
    };
    connect(&mut bench, "[PROD]");
    for (name, mark) in [("second", "[STAGING]"), ("first", "[PROD]")] {
        bench.send(b"\x0bn");
        bench.wait_for("the picker", |screen| {
            screen.contains("Use default connection settings")
        });
        bench.send(name.as_bytes());
        let screen = bench.wait_for("one profile", |screen| {
            !screen.contains("Use default connection settings")
        });
        if name == "first" {
            assert!(screen.contains("production | read-only"), "{screen}");
        }
        bench.send(b"\r");
        connect(&mut bench, mark);
    }
    bench.type_draft("CREATE TABLE qa_never_made (n int);");
    bench.send(b"\x12");
    bench.wait_for("the question", |screen| {
        screen.contains("Confirm") && screen.contains("changes structure")
    });
    bench.send(b"\r");
    bench.wait_for("the refusal", |screen| {
        screen.contains("cannot execute CREATE TABLE in a read-only transaction")
    });
}

/// Quitting as soon as the answer shows keeps the statement in the history.
#[test]
fn live_the_last_statement_before_a_quit_is_in_the_history() {
    let Some(uri) = uri_or_skip() else { return };
    let Some(mut bench) = Workbench::open(&uri, "[ui]\ncompletion = false\n") else {
        return;
    };
    bench.wait_for("a connection", |screen| {
        screen.contains("SELECT current_database()") && !screen.contains("Connecting")
    });
    const SQL: &str = "SELECT 'qa_' || 'answered' AS qa_last_words;";
    bench.type_draft(SQL);
    bench.send(b"\x12");
    bench.wait_for("the answer", |screen| {
        screen.contains("Completed  1 row") && screen.contains("qa_answered")
    });
    bench.send(b"\x11");
    bench.wait_for_end();
    let entries = History::at(&bench.path("data/history.jsonl"), 1_000)
        .entries()
        .expect("read the history");
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].sql, SQL);
    assert_eq!(entries[0].outcome, Outcome::Succeeded);
}

/// A workbench with many rows, a moment after Enter on an HTML export that takes a while.
fn exporting(uri: &str, then: &[u8]) -> Option<(Workbench, PathBuf)> {
    let config = "[ui]\ncompletion = false\n[query]\nmax-buffered-rows = 300000\n\
                  [keys]\nexport-rows = \"ctrl+x\"\n";
    let mut bench = Workbench::open(uri, config)?;
    bench.wait_for("a connection", |screen| {
        screen.contains("SELECT current_database()") && !screen.contains("Connecting")
    });
    bench.type_draft("SELECT g AS qa_row FROM generate_series(1, 200000) g;");
    bench.send(b"\x12");
    bench.wait_for("the rows", |screen| {
        screen.contains("Completed  200000 rows")
    });
    bench.send(b"\x18");
    bench.wait_for("the formats", |screen| screen.contains("HTML"));
    bench.send(b"html");
    bench.wait_for("the HTML format alone", |screen| {
        screen.contains("HTML") && !screen.contains("Parquet")
    });
    bench.send(b"\r");
    bench.wait_for("the file prompt", |screen| screen.contains("Write"));
    let file = bench.path("rows.html");
    let mut keys = file.to_string_lossy().into_owned().into_bytes();
    keys.push(b'\r');
    keys.extend_from_slice(then);
    bench.send(&keys);
    let partial = bench.path("rows.html.partial");
    let deadline = Instant::now() + STEP_LIMIT;
    while !partial.exists() && !file.exists() {
        assert!(Instant::now() < deadline, "{}", bench.screen());
        std::thread::sleep(Duration::from_millis(2));
    }
    Some((bench, file))
}

fn assert_whole(file: &Path) {
    let text = std::fs::read_to_string(file).expect("read the export");
    assert!(
        text.trim_end().ends_with("</html>"),
        "the report is cut off"
    );
}

/// The export and the quit arrive together. The file is whole before the shell is back.
#[test]
fn live_an_export_asked_for_before_a_quit_is_whole() {
    let Some(uri) = uri_or_skip() else { return };
    let Some((mut bench, file)) = exporting(&uri, b"\x11") else {
        return;
    };
    let deadline = Instant::now() + STEP_LIMIT;
    while !bench.transcript().contains("\x1b[?1049l") {
        assert!(Instant::now() < deadline, "{}", bench.screen());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_whole(&file);
    assert!(bench.wait_for_end().success());
}

/// SIGTERM and a closed terminal end the client, not the file.
#[test]
fn live_a_signal_during_an_export_leaves_a_whole_file() {
    let Some(uri) = uri_or_skip() else { return };
    for signal in ["-TERM", "-HUP"] {
        let Some((mut bench, file)) = exporting(&uri, b"") else {
            return;
        };
        bench.signal(signal);
        assert!(bench.wait_for_end().success(), "{signal}");
        assert_whole(&file);
    }
}

/// No screen is left for the reason, so the command ends with it, and not with success.
#[test]
fn live_an_export_that_fails_after_the_quit_says_why() {
    let Some(uri) = uri_or_skip() else { return };
    let Some((mut bench, file)) = exporting(&uri, b"\x11") else {
        return;
    };
    // The name is taken while the file is being written, so it cannot be put in place.
    std::fs::write(&file, "someone else's").expect("take the name");
    let status = bench.wait_for_end();
    let transcript = bench.transcript();
    let (_, after) = transcript
        .rsplit_once("\x1b[?1049l")
        .expect("the screen was given back");
    assert!(after.contains("could not finish writing"), "{after}");
    assert!(!status.success(), "a lost export ended as a success");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "someone else's"
    );
}

/// The changelog promises at most two seconds. A disk that never answers is where it counts.
#[test]
fn a_history_that_never_answers_does_not_hold_the_quit() {
    let root = tempfile::tempdir().expect("private state");
    std::fs::create_dir(root.path().join("data")).expect("the data folder");
    // A pipe that nobody writes to: reading it waits for ever, as a lost share does.
    let made = Command::new("mkfifo")
        .arg(root.path().join("data/history.jsonl"))
        .status();
    assert!(made.expect("run mkfifo").success());
    let Some(mut bench) = Workbench::open_in(root, REFUSED, "[ui]\ncompletion = false\n") else {
        return;
    };
    bench.wait_for("the editor", |screen| {
        screen.contains("SELECT current_database()")
    });
    bench.send(b"\x11");
    let asked = Instant::now();
    while bench.child.try_wait().expect("poll").is_none() {
        assert!(
            asked.elapsed() < Duration::from_secs(15),
            "still not ended 15 seconds after Ctrl+Q"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn entry(sql: &str) -> Entry {
    Entry::now(
        "app@localhost/orders",
        "orders",
        "local",
        sql,
        Outcome::Succeeded,
        Duration::ZERO,
    )
}

/// The limit is exact, kept lines keep their bytes, and a statement of many lines counts once.
#[test]
fn the_history_keeps_exactly_the_newest_lines_byte_for_byte() {
    let dir = tempfile::tempdir().expect("folder");
    let path = dir.path().join("history.jsonl");
    let history = History::at(&path, 3);
    for sql in [
        "SELECT 1",
        "SELECT 'a\r\nb\\n\u{2028}\"';\n-- \u{1F525}",
        "SELECT 3",
    ] {
        history.record(&entry(sql)).expect("record");
    }
    let full = std::fs::read_to_string(&path).expect("read");
    assert_eq!(full.lines().count(), 3, "at the limit nothing goes");
    history.record(&entry("SELECT 4")).expect("record");
    let after = std::fs::read_to_string(&path).expect("read");
    let kept: String = full.split_inclusive('\n').skip(1).collect();
    assert!(after.starts_with(&kept), "{after}");
    let sql: Vec<_> = history
        .entries()
        .expect("entries")
        .into_iter()
        .map(|e| e.sql)
        .collect();
    assert_eq!(
        sql,
        [
            "SELECT 'a\r\nb\\n\u{2028}\"';\n-- \u{1F525}",
            "SELECT 3",
            "SELECT 4"
        ]
    );
}

/// Several clients share one file. Below the limit no statement of any of them is lost.
#[test]
fn clients_that_record_at_once_do_not_join_their_lines() {
    let dir = tempfile::tempdir().expect("folder");
    let path = dir.path().join("history.jsonl");
    std::thread::scope(|scope| {
        for client in 0..4 {
            let path = &path;
            scope.spawn(move || {
                let history = History::at(path, 1_000);
                for run in 0..50 {
                    let sql = format!("SELECT {client}, {run}");
                    history.record(&entry(&sql)).expect("record");
                }
            });
        }
    });
    let kept = History::at(&path, 1_000).entries().expect("entries");
    assert_eq!(kept.len(), 200);
}

fn connected(read_only: bool) -> Model {
    let mut model = Model::new(100);
    model.size = (120, 40);
    connect(&mut model, read_only);
    model
}

fn connect(model: &mut Model, read_only: bool) {
    let info = SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "18.7".into(),
        backend_pid: "42".into(),
        search_path: "public".into(),
        read_only,
        tls: TlsState::Disabled,
        environment: Environment::Local,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };
    update(model, Message::Connected(Box::new(info)));
}

fn press(model: &mut Model, action: Action) -> Vec<ignatius::app::message::Effect> {
    update(model, Message::Action(action))
}

/// Drafts in every tab, the setup of the tabs and the local screens outlive a lost
/// connection and the next one. The maintenance screen of the lost one does not.
#[test]
fn a_new_connection_keeps_every_draft_and_closes_the_old_screens() {
    let mut model = connected(false);
    let config: ignatius::config::Config =
        toml::from_str("[profiles.next]\nhost = \"localhost\"\n").expect("a profile");
    model.connection_profiles =
        ignatius::app::connection_picker::summaries(&config.profiles, &Default::default());
    model.editor.set_text("SELECT 'first tab';");
    model.sync_active_buffer_from_editor();
    press(&mut model, Action::NewEditorBuffer);
    model.editor.set_text("SELECT 'second tab';");
    model.sync_active_buffer_from_editor();
    press(&mut model, Action::MaintenanceOps);
    assert!(model.maintenance_ops.is_some());

    update(&mut model, Message::ConnectionLost);
    press(&mut model, Action::Dismiss);
    press(&mut model, Action::OpenConnectionPicker);
    let palette = model.palette.as_mut().expect("the connections");
    let at = palette
        .entries
        .iter()
        .position(|entry| matches!(entry.command, PaletteCommand::ConnectProfile(_)));
    assert!(at.is_some(), "a way to connect again");
    palette.selected = at.unwrap_or_default();
    let effects = press(&mut model, Action::Activate);
    assert!(
        matches!(
            effects[..],
            [ignatius::app::message::Effect::ConnectProfile { .. }]
        ),
        "{effects:?}"
    );
    connect(&mut model, false);
    assert!(model.maintenance_ops.is_none(), "the old screen is closed");
    assert_eq!(model.editor.text(), "SELECT 'second tab';");
    let tabs: Vec<_> = model
        .buffers
        .buffers
        .iter()
        .map(|tab| tab.editor.text().to_owned())
        .collect();
    assert_eq!(tabs, ["SELECT 'first tab';", "SELECT 'second tab';"]);
}

/// Read-only refuses before anything is sent, and says why.
#[test]
fn maintenance_on_a_read_only_session_says_why_and_sends_nothing() {
    for read_only in [true, false] {
        let mut model = connected(read_only);
        press(&mut model, Action::MaintenanceOps);
        let request = model.maintenance_ops_request;
        update(
            &mut model,
            Message::MaintenanceProgressLoaded {
                request,
                result: Box::new(Ok(Vec::new())),
            },
        );
        press(&mut model, Action::Insert('2'));
        press(&mut model, Action::Insert('d'));
        let effects = press(&mut model, Action::Activate);
        assert_eq!(effects.is_empty(), read_only, "{effects:?}");
        let status = model
            .maintenance_ops
            .as_ref()
            .and_then(|ops| ops.status_message.clone());
        if read_only {
            let status = status.expect("a reason");
            assert!(
                status.contains("read-only") && status.contains("Nothing was sent"),
                "{status}"
            );
        }
    }
}
