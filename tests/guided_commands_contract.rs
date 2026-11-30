//! Drive guided psql edits and saved query removal through a real terminal.
#![cfg(unix)]

#[path = "support/pty_screen.rs"]
mod pty_screen;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::{NamedTempFile, TempDir};

const STEP_LIMIT: Duration = Duration::from_secs(8);
const COMMANDS: &str = "Command palette  Type to search";
const REMOVE_PREVIEW: &str = "Choose the edit to apply";
// ASCII editor line number, statement marker, and literal. A palette preview
// or footer notice containing the same command cannot satisfy this marker.
const EDITOR_DT: &str = r" 1 |\dt ";

struct Workbench {
    child: Child,
    display: NamedTempFile,
}

impl Workbench {
    fn start(root: &Path) -> Self {
        let config = root.join("config");
        let data = root.join("data");
        fs::create_dir(&config).unwrap();
        fs::create_dir(&data).unwrap();
        let display = NamedTempFile::new_in(root).unwrap();
        let mut command = Command::new("script");
        // stty runs on the same slave on both sides of the client. The marker
        // also checks the client exit status on BSD script, which can mask it.
        const INNER: &str = r#"stty sane rows 32 cols 120 &&
before=$(stty -g) &&
"$CLIENT" --ascii --color never --no-history connect 'postgres://someone@127.0.0.1:1/nothing?connect_timeout=2' &&
[ "$before" = "$(stty -g)" ] && echo PTY-restored"#;
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", INNER, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "/bin/sh", "-c", INNER]);
        }
        let child = command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("SHELL", "/bin/sh")
            .env("TERM", "xterm-256color")
            .env("HOME", root)
            .env("PGPASSFILE", root.join("absent.pgpass"))
            .env("IGNATIUS_CONFIG_DIR", config)
            .env("IGNATIUS_DATA_DIR", data)
            .env("IGNATIUS_NO_SETUP", "1")
            .env("NO_COLOR", "1")
            .env("CLIENT", env!("CARGO_BIN_EXE_ignatius"))
            .stdin(Stdio::piped())
            .stdout(display.reopen().unwrap())
            .spawn()
            .expect("start the guided-command contract under script(1)");
        Self { child, display }
    }

    fn send(&mut self, input: &[u8]) {
        self.child.stdin.as_mut().unwrap().write_all(input).unwrap();
    }

    fn transcript(&self) -> String {
        String::from_utf8_lossy(&fs::read(self.display.path()).unwrap()).into_owned()
    }

    fn expect_screen(&mut self, present: &[&str], absent: &[&str]) -> String {
        let deadline = Instant::now() + STEP_LIMIT;
        loop {
            let screen = pty_screen::rendered_screen(&self.transcript(), 120, 32).join("\n");
            if present.iter().all(|s| screen.contains(*s))
                && absent.iter().all(|s| !screen.contains(*s))
            {
                return screen;
            }
            assert!(
                Instant::now() < deadline && self.child.try_wait().unwrap().is_none(),
                "expected {present:?}, excluding {absent:?}; last frame:\n{screen}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn choose_action(&mut self, label: &str) {
        self.send(b"\x10"); // Ctrl+P
        self.expect_screen(&[COMMANDS], &[]);
        self.send(label.as_bytes());
        self.send(b"\r");
    }

    fn review_removal(&mut self) {
        self.choose_action("Remove psql command");
        self.expect_screen(&[REMOVE_PREVIEW, r"Remove \dt", "Undo restores"], &[]);
    }

    fn review_saved_report(&mut self) -> String {
        self.choose_action("Remove saved query");
        self.expect_screen(&["Choose a file to review"], &[]);
        self.send(b"report.sql.sql");
        self.expect_screen(&["Query: report.sql.sql", "SELECT 2 AS second_report"], &[]);
        self.send(b"\r");
        self.expect_screen(
            &[
                "Review saved query removal",
                "Keep report.sql.sql",
                "Remove report.sql.sql",
            ],
            &[],
        )
    }

    fn quit(&mut self) {
        self.send(b"\x11"); // Ctrl+Q
        let deadline = Instant::now() + STEP_LIMIT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "script exited with {status}");
                break;
            }
            assert!(Instant::now() < deadline, "Ctrl+Q did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
        let transcript = self.transcript();
        assert!(
            transcript.contains("PTY-restored"),
            "restore PTY attributes"
        );
        for (enter, leave) in [
            ("\x1b[?1049h", "\x1b[?1049l"),
            ("\x1b[?2004h", "\x1b[?2004l"),
            ("\x1b[?25l", "\x1b[?25h"),
            ("\x1b[?1000h", "\x1b[?1000l"),
        ] {
            let enabled = transcript.rfind(enter).expect("terminal mode acquired");
            let restored = transcript.rfind(leave).expect("terminal mode restored");
            assert!(
                restored > enabled,
                "expected terminal restoration {leave:?}"
            );
        }
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        if self.child.try_wait().unwrap_or(None).is_none() {
            drop(self.child.stdin.take());
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn prepare_cancel_remove_and_undo_a_psql_command_in_a_real_pty() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.choose_action("Prepare psql command");
    pty.expect_screen(&["Choose a command to edit", "New scratch tab"], &[]);
    pty.send(b"List user tables");
    pty.expect_screen(&["> List user tables", r"\dt [pattern]"], &[]);
    pty.send(b"\r");
    pty.expect_screen(&["buffer-1.sql", "buffer-2.sql", EDITOR_DT], &[]);

    pty.review_removal();
    pty.send(b"\x1b"); // Esc
    pty.expect_screen(&["buffer-2.sql", EDITOR_DT], &[REMOVE_PREVIEW]);

    pty.review_removal();
    pty.send(b"\r");
    pty.expect_screen(&["psql command removed"], &[REMOVE_PREVIEW, EDITOR_DT]);
    pty.send(b"\x1a"); // Ctrl+Z
    pty.expect_screen(&["buffer-2.sql", EDITOR_DT], &[REMOVE_PREVIEW]);
    pty.quit();
}

#[test]
fn keep_then_remove_the_exact_saved_query_file_in_a_real_pty() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    let queries = root.path().join("config/queries");
    fs::create_dir_all(&queries).unwrap();
    let first = queries.join("report.sql");
    let selected = queries.join("report.sql.sql");
    let removed = queries.join("report.sql.sql.removed");
    let first_bytes = b"SELECT 1 AS first_report;\n";
    let selected_bytes = b"SELECT 2 AS second_report;\r\n";
    fs::write(&first, first_bytes).unwrap();
    fs::write(&selected, selected_bytes).unwrap();

    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.review_saved_report();
    pty.send(b"\r"); // Keep is selected by default.
    pty.expect_screen(
        &["SELECT current_database()"],
        &["Review saved query removal"],
    );
    assert_eq!(fs::read(&first).unwrap(), first_bytes);
    assert_eq!(fs::read(&selected).unwrap(), selected_bytes);
    assert!(!removed.try_exists().unwrap());

    let review = pty.review_saved_report();
    // Locate the unselected action in the visible ASCII list. SGR mouse
    // coordinates are one-based. A single click selects it for review.
    let (column, row) = review
        .lines()
        .enumerate()
        .find_map(|(y, line)| line.find("Remove report.sql.sql").map(|x| (x + 1, y + 1)))
        .expect("Remove action in the review");
    pty.send(format!("\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m").as_bytes());
    pty.expect_screen(&["Review saved query removal", "Move "], &[]);
    assert_eq!(fs::read(&selected).unwrap(), selected_bytes);
    pty.send(b"\r");
    pty.expect_screen(&["Saved query moved to"], &["Review saved query removal"]);
    assert!(!selected.try_exists().unwrap());
    assert_eq!(fs::read(&removed).unwrap(), selected_bytes);
    assert_eq!(fs::read(&first).unwrap(), first_bytes);
    pty.quit();
}
