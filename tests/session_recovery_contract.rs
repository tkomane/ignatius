//! Acceptance contract for Feature 043: session state and crash recovery.
//!
//! The headless routes run through the real binary against isolated data.
//! On Unix, owned PTYs exercise interruption, restart, and the regular
//! workbench restore and quit actions.

#![allow(clippy::print_stderr)]

use ignatius::buffer::{BufferManager, EditorSplitMode};
use ignatius::recovery::{RECOVERY_DIR_NAME, RECOVERY_FILE_NAME, RecoveryJournal};
#[cfg(unix)]
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, Stdio};
use std::process::{Command, Output};
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
#[path = "support/pty_screen.rs"]
mod pty_screen;

fn binary(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command.env("IGNATIUS_CONFIG_DIR", root);
    command.env("IGNATIUS_DATA_DIR", root.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
    ] {
        command.env_remove(key);
    }
    command
}

fn temp_root() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ignatius-recovery-test-{}-{}-{unique}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp root");
    dir
}

fn recovery_dir(root: &Path) -> PathBuf {
    root.join("data").join(RECOVERY_DIR_NAME)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

/// The same shape a crashed interactive session would leave behind.
fn crashed_journal() -> RecoveryJournal {
    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'alpha';");
    manager.active_buffer_mut().editor.insert(' ');
    manager.active_buffer_mut().editor.set_cursor(7);

    manager.new_buffer(
        Some("migration.sql".into()),
        Some("ALTER TABLE users ADD COLUMN age int;".into()),
    );
    manager.active_buffer_mut().editor.insert(' ');
    manager.split_mode = EditorSplitMode::Vertical;

    RecoveryJournal::from_buffers(&manager, "contract-session", false)
}

fn seed_crashed_journal(root: &Path) -> RecoveryJournal {
    let journal = crashed_journal();
    journal
        .save_to_disk(&recovery_dir(root))
        .expect("seed journal");
    journal
}

#[test]
fn status_reports_absent_journal_without_failing() {
    let root = temp_root();
    let output = binary(&root)
        .args(["recovery", "status"])
        .output()
        .expect("run recovery status");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert!(stdout(&output).contains("No session recovery journal."));

    let output = binary(&root)
        .args(["recovery", "status", "--format", "json"])
        .output()
        .expect("run recovery status json");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let value: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("valid json output");
    assert_eq!(value["present"], false);
}

#[test]
fn status_reports_a_crashed_session_in_table_and_json() {
    let root = temp_root();
    seed_crashed_journal(&root);

    let output = binary(&root)
        .args(["recovery", "status"])
        .output()
        .expect("run recovery status");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Unrecovered session"), "{text}");
    assert!(text.contains("2 buffer(s)"), "{text}");
    assert!(text.contains("2 unsaved"), "{text}");
    assert!(text.contains("0 truncated"), "{text}");

    let output = binary(&root)
        .args(["recovery", "status", "--format", "json"])
        .output()
        .expect("run recovery status json");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let value: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("valid json output");
    assert_eq!(value["present"], true);
    assert_eq!(value["clean_exit"], false);
    assert_eq!(value["session_id"], "contract-session");
    assert_eq!(value["recoverable_buffers"], 2);
    assert_eq!(value["unsaved_buffers"], 2);
    assert_eq!(value["truncated_buffers"], 0);
}

#[test]
fn restore_emits_sql_and_json_without_destroying_the_journal() {
    let root = temp_root();
    seed_crashed_journal(&root);
    let journal_path = recovery_dir(&root).join(RECOVERY_FILE_NAME);

    let output = binary(&root)
        .args(["recovery", "restore"])
        .output()
        .expect("run recovery restore");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains("-- ---- buffer 1: buffer-1.sql ----"),
        "{text}"
    );
    assert!(text.contains("SELECT 'alpha';"), "{text}");
    assert!(text.contains("migration.sql"), "{text}");
    assert!(
        text.contains("ALTER TABLE users ADD COLUMN age int;"),
        "{text}"
    );
    assert!(
        stderr(&output).contains("journal is still on disk"),
        "restore must say it did not consume the journal: {}",
        stderr(&output)
    );
    assert!(journal_path.exists(), "restore must not delete the journal");

    let output = binary(&root)
        .args(["recovery", "restore", "--format", "json"])
        .output()
        .expect("run recovery restore json");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let value: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("valid json output");
    assert_eq!(value["session_id"], "contract-session");
    assert_eq!(value["buffers"].as_array().unwrap().len(), 2);
    assert_eq!(value["split_mode"], "vertical");
}

#[test]
fn discard_removes_the_journal_and_a_second_discard_is_harmless() {
    let root = temp_root();
    seed_crashed_journal(&root);

    let output = binary(&root)
        .args(["recovery", "discard"])
        .output()
        .expect("run recovery discard");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert!(stdout(&output).contains("Discarded"));
    assert!(!recovery_dir(&root).join(RECOVERY_FILE_NAME).exists());

    let output = binary(&root)
        .args(["recovery", "discard"])
        .output()
        .expect("run recovery discard again");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert!(stdout(&output).contains("No session recovery journal"));
}

#[test]
fn headless_discard_refuses_an_owned_slot_but_status_and_restore_can_read() {
    let root = tempfile::tempdir().expect("private recovery state");
    let seed = crashed_journal();
    let journal_dir = recovery_dir(root.path());
    std::fs::create_dir_all(&journal_dir).expect("private recovery directory");
    let journal_path = journal_dir.join(RECOVERY_FILE_NAME);
    let lock_path = journal_dir.join("session.lock");
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let lock = options
        .open(&lock_path)
        .expect("create the private lock file");
    lock.try_lock()
        .expect("hold the recovery slot in the parent");
    let checkpoint = serde_json::to_vec_pretty(&seed).expect("serialize the exact checkpoint");
    std::fs::write(&journal_path, &checkpoint).expect("publish the owned test journal");

    let status = binary(root.path())
        .args(["recovery", "status", "--format", "json"])
        .output()
        .expect("read status with the recovery slot held");
    assert_eq!(code(&status), 0, "stderr: {}", stderr(&status));
    let report: serde_json::Value = serde_json::from_slice(&status.stdout).expect("status JSON");
    assert_eq!(report["present"], true);
    assert_eq!(report["clean_exit"], false);
    assert_eq!(report["session_id"], seed.session_id);
    assert_eq!(report["unsaved_buffers"], 2);

    let restore = binary(root.path())
        .args(["recovery", "restore", "--format", "json"])
        .output()
        .expect("export with the recovery slot held");
    assert_eq!(code(&restore), 0, "stderr: {}", stderr(&restore));
    let restored: RecoveryJournal = serde_json::from_slice(&restore.stdout).expect("export JSON");
    assert_eq!(restored, seed);

    let discard = || {
        binary(root.path())
            .args(["recovery", "discard"])
            .output()
            .expect("run recovery discard")
    };
    let blocked = discard();
    assert_eq!(code(&blocked), 3, "stderr: {}", stderr(&blocked));
    assert!(stderr(&blocked).contains("session recovery slot is in use"));
    assert_eq!(
        std::fs::read(&journal_path).expect("read the preserved journal"),
        checkpoint
    );

    lock.unlock().expect("release the recovery slot");
    drop(lock);
    let removed = discard();
    assert_eq!(code(&removed), 0, "stderr: {}", stderr(&removed));
    assert!(stdout(&removed).contains("Discarded"));
    assert!(!journal_path.exists());
    assert!(
        std::fs::read(&lock_path)
            .expect("persistent lock file")
            .is_empty()
    );
}

#[test]
fn restore_refuses_a_clean_or_absent_journal() {
    let root = temp_root();
    let output = binary(&root)
        .args(["recovery", "restore"])
        .output()
        .expect("run recovery restore");
    assert_eq!(code(&output), 2, "stderr: {}", stderr(&output));
    assert!(stderr(&output).contains("no session recovery journal"));

    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'clean';");
    manager.active_buffer_mut().editor.insert(' ');
    let mut journal = RecoveryJournal::from_buffers(&manager, "clean-session", true);
    journal.clean_exit = true;
    journal
        .save_to_disk(&recovery_dir(&root))
        .expect("seed clean journal");

    let output = binary(&root)
        .args(["recovery", "restore"])
        .output()
        .expect("run recovery restore clean");
    assert_eq!(code(&output), 2, "stderr: {}", stderr(&output));
    assert!(stderr(&output).contains("nothing worth restoring"));
}

#[test]
fn a_cleared_file_buffer_is_reported_and_restored_losslessly() {
    let root = tempfile::tempdir().expect("tempdir");
    let file_path = root.path().join("cleared.sql");
    let original = b"SELECT 'kept on disk';\n";
    std::fs::write(&file_path, original).expect("create user file");

    let mut manager = BufferManager::new();
    manager.active_buffer_mut().file_path = Some(file_path.clone());
    manager.active_buffer_mut().editor.set_text(" ");
    manager.active_buffer_mut().editor.backspace();
    let journal = RecoveryJournal::from_buffers(&manager, "cleared-file", false);
    journal
        .save_to_disk(&recovery_dir(root.path()))
        .expect("seed journal");

    let status = binary(root.path())
        .args(["recovery", "status", "--format", "json"])
        .output()
        .expect("run status");
    assert_eq!(code(&status), 0, "stderr: {}", stderr(&status));
    let status_json: serde_json::Value = serde_json::from_slice(&status.stdout).expect("json");
    assert_eq!(status_json["present"], true);
    assert_eq!(status_json["recoverable_buffers"], 1);
    assert_eq!(status_json["unsaved_buffers"], 0);

    let table = binary(root.path())
        .args(["recovery", "status"])
        .output()
        .expect("run table status");
    assert_eq!(code(&table), 0, "stderr: {}", stderr(&table));
    assert!(stdout(&table).contains("0 unsaved scratch"));

    let restored = binary(root.path())
        .args(["recovery", "restore", "--format", "json"])
        .output()
        .expect("run JSON restore");
    assert_eq!(code(&restored), 0, "stderr: {}", stderr(&restored));
    let restore_json: serde_json::Value = serde_json::from_slice(&restored.stdout).expect("json");
    assert_eq!(restore_json["buffers"].as_array().unwrap().len(), 1);
    assert_eq!(restore_json["buffers"][0]["sql"], "");
    assert_eq!(
        restore_json["buffers"][0]["file_path"],
        file_path.to_string_lossy().as_ref()
    );
    assert_eq!(restore_json["buffers"][0]["dirty"], true);
    assert_eq!(
        std::fs::read(&file_path).expect("user file remains"),
        original
    );

    let sql = binary(root.path())
        .args(["recovery", "restore"])
        .output()
        .expect("run SQL restore");
    assert_eq!(code(&sql), 0, "stderr: {}", stderr(&sql));
    assert!(stdout(&sql).is_empty(), "blank SQL is not exported");
    let message = stderr(&sql);
    assert!(message.contains("No SQL buffers were emitted"), "{message}");
    assert!(message.contains("--format json"), "{message}");
    assert!(
        message.contains("The journal is still on disk."),
        "{message}"
    );
    assert!(!message.contains("Recovered SQL was written"), "{message}");
    assert_eq!(
        RecoveryJournal::load_from_disk(&recovery_dir(root.path())).expect("read journal"),
        Some(journal)
    );
    assert_eq!(
        std::fs::read(&file_path).expect("user file remains"),
        original
    );
}

#[test]
fn the_documented_recovery_routes_exist_and_advertise_no_retired_chords() {
    let root = temp_root();
    let output = binary(&root)
        .args(["recovery", "--help"])
        .output()
        .expect("run recovery help");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let help = stdout(&output);
    for route in ["status", "restore", "discard"] {
        assert!(help.contains(route), "recovery help omits {route}: {help}");
    }

    // The README is the front door; the recovery commands live in the privacy
    // page and the chord table in the keys page.
    let readme = [
        include_str!("../README.md"),
        include_str!("../docs/reference/privacy.md"),
        include_str!("../docs/reference/keys.md"),
    ]
    .join("\n");
    assert!(readme.contains("ignatius recovery status"));
    assert!(readme.contains("ignatius recovery restore --format sql"));
    assert!(readme.contains("ignatius recovery discard"));
    assert!(
        !readme.contains("| `!` | Restore crash-recovered"),
        "the retired global `!` chord is still advertised"
    );

    let keymap = include_str!("../docs/design/keymap.md");
    assert!(keymap.contains("`Ctrl+K r` restores the recovered buffers"));
    assert!(
        !keymap.contains("| `~` | Discard crash recovery journal"),
        "the retired global `~` chord is still advertised"
    );
}

#[test]
fn a_damaged_journal_is_reported_and_preserved_for_inspection() {
    let root = temp_root();
    let dir = recovery_dir(&root);
    std::fs::create_dir_all(&dir).expect("create recovery dir");
    std::fs::write(dir.join(RECOVERY_FILE_NAME), "{not json").expect("write damaged journal");

    let output = binary(&root)
        .args(["recovery", "status"])
        .output()
        .expect("run recovery status");
    assert_eq!(code(&output), 2, "stderr: {}", stderr(&output));
    assert!(stderr(&output).contains("failed to parse recovery journal"));
    assert!(
        dir.join(RECOVERY_FILE_NAME).exists(),
        "a damaged journal is evidence, not something to delete silently"
    );

    let output = binary(&root)
        .args(["recovery", "discard"])
        .output()
        .expect("run recovery discard");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert!(!dir.join(RECOVERY_FILE_NAME).exists());
}

/// A target refused immediately, so the client draws its workbench and sits.
#[cfg(unix)]
const UNREACHABLE: &str = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";

#[cfg(unix)]
fn script_available() -> bool {
    Command::new("script").arg("--version").output().is_ok()
        || Command::new("script").arg("-h").output().is_ok()
}

/// Only a step that never comes reaches this. A slow machine can take many seconds.
#[cfg(unix)]
const PTY_STEP_LIMIT: Duration = Duration::from_secs(60);

/// A script process and the real client it launched in a separate PTY group.
#[cfg(unix)]
struct RecoveryPty {
    child: Child,
    stdout: std::fs::File,
    client_pid: PathBuf,
    columns: usize,
}

#[cfg(unix)]
impl RecoveryPty {
    fn start(root: &Path, stage: &str) -> Self {
        Self::with_columns(root, stage, 100)
    }

    fn with_columns(root: &Path, stage: &str, columns: usize) -> Self {
        use std::os::unix::process::CommandExt as _;

        const INNER: &str = r#"stty sane rows 30 cols "$IGNATIUS_TEST_COLUMNS" &&
(set -C; printf '%s\n' "$$" > "$IGNATIUS_TEST_CLIENT_PID") &&
exec "$IGNATIUS_TEST_BINARY" --ascii --color never connect "$IGNATIUS_TEST_TARGET""#;
        let client_pid = root.join(format!("{stage}.pid"));
        let stdout = tempfile::NamedTempFile::new_in(root).expect("private PTY capture");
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
            .env("HOME", root)
            .env("IGNATIUS_CONFIG_DIR", root)
            .env("IGNATIUS_DATA_DIR", root.join("data"))
            .env("IGNATIUS_NO_SETUP", "1")
            .env("IGNATIUS_TEST_BINARY", env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_TEST_CLIENT_PID", &client_pid)
            .env("IGNATIUS_TEST_COLUMNS", columns.to_string())
            .env("IGNATIUS_TEST_TARGET", UNREACHABLE)
            .env("PGPASSFILE", root.join("missing.pgpass"))
            .process_group(0)
            .stdin(Stdio::piped())
            // Reopen so rewinding the transcript cannot move the writer's offset.
            .stdout(stdout.reopen().expect("open PTY capture writer"))
            .spawn()
            .expect("spawn an owned recovery PTY");
        Self {
            child,
            stdout: stdout.into_file(),
            client_pid,
            columns,
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        self.child
            .stdin
            .as_mut()
            .expect("open PTY stdin")
            .write_all(bytes)
            .expect("send to recovery PTY");
    }

    fn transcript(&mut self) -> String {
        self.stdout
            .seek(SeekFrom::Start(0))
            .expect("rewind PTY capture");
        let mut bytes = Vec::new();
        self.stdout
            .read_to_end(&mut bytes)
            .expect("read PTY capture");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn wait_for_frame(&mut self, description: &str, ready: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + PTY_STEP_LIMIT;
        loop {
            let transcript = self.transcript();
            let painted = transcript
                .rsplit_once("\x1b[?25l")
                .map_or("", |(frame, _)| frame);
            let frame = pty_screen::rendered_screen(painted, self.columns, 30, false).join("\n");
            assert!(
                self.child.try_wait().expect("poll recovery PTY").is_none(),
                "PTY exited before {description}: {frame}"
            );
            if ready(&frame) {
                return frame;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {description}: {frame}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_for_initial_editor(&mut self) -> String {
        self.wait_for_frame("the initial editor", |frame| {
            frame.contains("Connection failed")
                && frame.contains("Editor")
                && frame.contains("SELECT current_database()")
        })
    }

    fn replace_draft(&mut self, draft: &str) {
        // Clear the starter buffer and enter the complete draft on the owned PTY.
        let mut replacement = b"\x1b[1;5H".to_vec();
        for _ in 0..160 {
            replacement.extend_from_slice(b"\x1b[3~");
        }
        replacement.extend_from_slice(draft.as_bytes());
        self.send(&replacement);
    }

    fn enter_checkpointed_draft(&mut self, journal_dir: &Path, draft: &str) {
        self.wait_for_initial_editor();
        self.replace_draft(draft);
        self.wait_for_checkpoint(journal_dir, draft);
    }

    fn wait_for_checkpoint(&mut self, journal_dir: &Path, draft: &str) {
        self.wait_for_frame(
            "the painted draft and its dirty active checkpoint",
            |frame| {
                if !frame.contains(draft) {
                    return false;
                }
                let Some(journal) = RecoveryJournal::load_from_disk(journal_dir)
                    .expect("read the active checkpoint")
                else {
                    return false;
                };
                journal.has_recoverable_content()
                    && journal
                        .buffers
                        .get(journal.active_buffer_idx)
                        .is_some_and(|buffer| buffer.dirty && buffer.sql == draft)
            },
        );
    }

    fn exit_within(
        &mut self,
        timeout: Duration,
    ) -> std::io::Result<Option<std::process::ExitStatus>> {
        let deadline = Instant::now() + timeout;
        loop {
            let status = self.child.try_wait()?;
            if status.is_some() || Instant::now() >= deadline {
                return Ok(status);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_for_exit(&mut self, description: &str) -> std::process::ExitStatus {
        self.exit_within(PTY_STEP_LIMIT)
            .expect("poll recovery PTY exit")
            .unwrap_or_else(|| panic!("timed out waiting for {description}"))
    }

    /// The first quit asks about the draft and the second one drops it.
    fn quit_dropping_the_draft(&mut self) -> std::process::ExitStatus {
        self.send(b"\x11");
        self.wait_for_frame("the question about the draft", |frame| {
            frame.contains("1 draft is not saved. Leaving drops it.")
        });
        self.send(b"\x11");
        self.wait_for_exit("the second Ctrl+Q")
    }

    fn owned_client_pid(&self) -> Option<i32> {
        let pid: i32 = std::fs::read_to_string(&self.client_pid)
            .ok()?
            .trim()
            .parse()
            .ok()?;
        if pid <= 1 {
            return None;
        }
        let parent = Command::new("ps")
            .args(["-o", "ppid=", "-p", &pid.to_string()])
            .output()
            .ok()?;
        let parent = std::str::from_utf8(&parent.stdout)
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        (parent == self.child.id()).then_some(pid)
    }

    fn signal_client(&self, signal: &str) -> bool {
        self.owned_client_pid().is_some_and(|pid| {
            Command::new("kill")
                .args([signal, &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        })
    }

    fn terminate(&mut self) {
        self.end_with("-TERM");
    }

    /// Sends one signal and expects an orderly end: success, and the terminal back.
    fn end_with(&mut self, signal: &str) {
        assert!(
            self.signal_client(signal),
            "{signal} must reach the owned client process"
        );
        let status = self.wait_for_exit(&format!("exit after one {signal}"));
        assert!(status.success(), "{signal} exited unsuccessfully: {status}");
        assert!(
            self.transcript().contains("\x1b[?1049l"),
            "{signal} must restore the alternate screen"
        );
    }
}

#[cfg(unix)]
impl Drop for RecoveryPty {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.signal_client("-KILL");
            if !matches!(self.exit_within(Duration::from_millis(500)), Ok(Some(_))) {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }
}

#[test]
#[cfg(unix)]
fn a_killed_interactive_session_is_recoverable_and_a_quit_without_deciding_preserves_it() {
    if !script_available() {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    }
    const DRAFT: &str = "SELECT 'survives a kill';";
    let root = tempfile::TempDir::new().expect("private recovery state");
    let journal_dir = recovery_dir(root.path());
    let journal_path = journal_dir.join(RECOVERY_FILE_NAME);
    let mut pty = RecoveryPty::start(root.path(), "crash");
    pty.enter_checkpointed_draft(&journal_dir, DRAFT);
    let checkpoint = std::fs::read(&journal_path).expect("capture the durable draft");
    assert!(
        pty.signal_client("-KILL"),
        "SIGKILL must reach the owned client process"
    );
    pty.wait_for_exit("script exit after the owned client was killed");

    let status = binary(root.path())
        .args(["recovery", "status"])
        .output()
        .expect("run recovery status after a kill");
    assert_eq!(code(&status), 0, "stderr: {}", stderr(&status));
    assert!(
        stdout(&status).contains("Unrecovered session"),
        "a killed client leaves an unrecovered journal: {}",
        stdout(&status)
    );

    let restored = binary(root.path())
        .args(["recovery", "restore"])
        .output()
        .expect("run recovery restore after a kill");
    assert_eq!(code(&restored), 0, "stderr: {}", stderr(&restored));
    assert!(
        stdout(&restored).contains(DRAFT),
        "the exact draft survived: {}",
        stdout(&restored)
    );

    // Observe the capsule before sending Quit and leave stdin open through exit.
    let mut pty = RecoveryPty::start(root.path(), "restart");
    pty.wait_for_frame("the recovery capsule", |frame| {
        frame.contains("CRASH RECOVERY") && frame.contains("Restore")
    });
    pty.send(b"\x11");
    let status = pty.wait_for_exit("Ctrl+Q after the painted recovery capsule");
    assert!(status.success(), "Ctrl+Q exited unsuccessfully: {status}");
    assert!(
        pty.transcript().contains("\x1b[?1049l"),
        "Ctrl+Q restored the alternate screen"
    );
    assert_eq!(
        std::fs::read(&journal_path).expect("read the undecided journal"),
        checkpoint
    );

    let status = binary(root.path())
        .args(["recovery", "status"])
        .output()
        .expect("run recovery status after quitting without deciding");
    assert_eq!(code(&status), 0, "stderr: {}", stderr(&status));
    assert!(
        stdout(&status).contains("Unrecovered session"),
        "quitting without deciding preserves the crash journal: {}",
        stdout(&status)
    );

    let discard = binary(root.path())
        .args(["recovery", "discard"])
        .output()
        .expect("discard the synthetic checkpoint");
    assert_eq!(code(&discard), 0, "stderr: {}", stderr(&discard));
}

#[test]
#[cfg(unix)]
fn a_live_owner_keeps_its_checkpoint_through_secondary_edits_and_quits() {
    if !script_available() {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    }
    const OWNER_DRAFT: &str = "SELECT 'owner draft';";
    const EARLY_DRAFT: &str = "SELECT 'early secondary draft';";
    const LATE_DRAFT: &str = "SELECT 'late secondary draft';";
    const NEXT_DRAFT: &str = "SELECT 'successor draft';";
    let assert_secondary = |frame: &str| {
        assert!(
            frame.contains("Recovery in use - save drafts")
                || frame.contains("No recovery - save SQL"),
            "secondary must show the recovery warning: {frame}"
        );
        assert!(!frame.contains("CRASH RECOVERY"), "{frame}");
    };
    let root = tempfile::tempdir().expect("private recovery state");
    let journal_dir = recovery_dir(root.path());
    let journal_path = journal_dir.join(RECOVERY_FILE_NAME);
    let mut owner = RecoveryPty::start(root.path(), "owner");
    owner.wait_for_initial_editor();

    // Both editors start before the owner enters a draft.
    let mut early = RecoveryPty::start(root.path(), "early-secondary");
    let early_start = early.wait_for_initial_editor();
    owner.enter_checkpointed_draft(&journal_dir, OWNER_DRAFT);
    let checkpoint = std::fs::read(&journal_path).expect("capture the owner's checkpoint");

    let restored = binary(root.path())
        .args(["recovery", "restore", "--format", "json"])
        .output()
        .expect("export the live owner's checkpoint");
    assert_eq!(code(&restored), 0, "stderr: {}", stderr(&restored));
    let exported: RecoveryJournal =
        serde_json::from_slice(&restored.stdout).expect("live export JSON");
    assert_eq!(
        exported.buffers[exported.active_buffer_idx].sql,
        OWNER_DRAFT
    );

    early.replace_draft(EARLY_DRAFT);
    let early_edited = early.wait_for_frame("the early secondary draft", |frame| {
        frame.contains(EARLY_DRAFT)
    });
    let exit = early.quit_dropping_the_draft();
    assert!(exit.success(), "secondary Ctrl+Q failed: {exit}");
    assert!(
        early.transcript().contains("\x1b[?1049l"),
        "secondary Ctrl+Q must restore the alternate screen"
    );
    assert_eq!(
        std::fs::read(&journal_path).expect("read the checkpoint after secondary quit"),
        checkpoint,
        "the early secondary must never replace the owner's checkpoint"
    );
    assert_secondary(&early_start);
    assert_secondary(&early_edited);

    // Starting once the owner has a dirty checkpoint must not offer to restore it.
    let mut late = RecoveryPty::start(root.path(), "late-secondary");
    let late_start = late.wait_for_initial_editor();
    assert_secondary(&late_start);
    assert!(!late_start.contains(OWNER_DRAFT), "{late_start}");

    assert!(
        owner.signal_client("-KILL"),
        "SIGKILL must reach the owned client"
    );
    owner.wait_for_exit("the interrupted recovery owner");

    // An already open secondary remains editable with recovery off, even after
    // the original owner releases the slot.
    late.replace_draft(LATE_DRAFT);
    let late_edited = late.wait_for_frame("the late secondary draft", |frame| {
        frame.contains(LATE_DRAFT)
    });
    assert_secondary(&late_edited);
    let exit = late.quit_dropping_the_draft();
    assert!(exit.success(), "secondary Ctrl+Q failed: {exit}");
    assert_eq!(
        std::fs::read(&journal_path).expect("read the interrupted owner's journal"),
        checkpoint
    );

    let mut successor = RecoveryPty::start(root.path(), "successor");
    successor.wait_for_frame("the released slot's recovery capsule", |frame| {
        frame.contains("CRASH RECOVERY") && frame.contains("Restore")
    });
    successor.send(b"\x0br");
    let recovered = successor.wait_for_frame("the successor's restored draft", |frame| {
        frame.contains(OWNER_DRAFT) && !frame.contains("CRASH RECOVERY")
    });
    assert!(!recovered.contains(EARLY_DRAFT), "{recovered}");
    assert!(!recovered.contains(LATE_DRAFT), "{recovered}");

    successor.replace_draft(NEXT_DRAFT);
    successor.wait_for_checkpoint(&journal_dir, NEXT_DRAFT);
    successor.terminate();
}

#[test]
#[cfg(unix)]
fn a_failed_interactive_discard_keeps_the_capsule_until_a_retry_succeeds() {
    if !script_available() {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    }
    let root = tempfile::tempdir().expect("private recovery state");
    let previous = seed_crashed_journal(root.path());
    let journal_dir = recovery_dir(root.path());
    let path = journal_dir.join(RECOVERY_FILE_NAME);
    let original = std::fs::read(&path).expect("capture the pending checkpoint");
    let preserved = journal_dir.join("fault-fixture.json");

    let mut owner = RecoveryPty::start(root.path(), "discard-retry");
    owner.wait_for_frame("the editable recovery capsule", |frame| {
        frame.contains("CRASH RECOVERY") && frame.contains("Connection failed")
    });
    std::fs::rename(&path, &preserved).expect("hold the synthetic journal safely");
    std::fs::create_dir(&path).expect("induce a refuse-to-remove error");
    owner.send(b"\x0bd");
    let failed = owner.wait_for_frame("the discard error", |frame| {
        frame.contains("failed to remove recovery journal")
    });
    assert!(failed.contains("CRASH RECOVERY"), "{failed}");
    assert!(path.is_dir(), "the pending session cannot publish a draft");

    std::fs::remove_dir(&path).expect("remove the synthetic obstruction");
    std::fs::rename(preserved, &path).expect("restore the synthetic journal");
    assert_eq!(std::fs::read(&path).expect("read pending bytes"), original);
    owner.send(b"\x0bd");
    owner.wait_for_frame("the acknowledged discard", |frame| {
        frame.contains("Editor")
            && !frame.contains("CRASH RECOVERY")
            && !frame.contains("failed to remove recovery journal")
    });
    owner.send(b"\x11");
    let exit = owner.wait_for_exit("Ctrl+Q after retrying discard");
    assert!(exit.success(), "Ctrl+Q failed: {exit}");
    let current = RecoveryJournal::load_from_disk(&journal_dir)
        .expect("load the clean session")
        .expect("clean session was recorded");
    assert!(current.clean_exit);
    assert_ne!(current.session_id, previous.session_id);
}

#[test]
#[cfg(unix)]
fn sigterm_preserves_the_draft_until_an_explicit_restore_and_quit() {
    if !script_available() {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    }
    const DRAFT: &str = "SELECT 'preserve on termination';";
    let root = tempfile::TempDir::new().expect("private recovery state");
    let journal_dir = recovery_dir(root.path());
    let journal_path = journal_dir.join(RECOVERY_FILE_NAME);
    let mut pty = RecoveryPty::start(root.path(), "signal");
    pty.enter_checkpointed_draft(&journal_dir, DRAFT);
    pty.terminate();

    let restored = binary(root.path())
        .args(["recovery", "restore", "--format", "json"])
        .output()
        .expect("export after SIGTERM");
    assert_eq!(code(&restored), 0, "stderr: {}", stderr(&restored));
    let journal: RecoveryJournal =
        serde_json::from_slice(&restored.stdout).expect("parse the exported journal");
    assert!(!journal.clean_exit);
    let active = &journal.buffers[journal.active_buffer_idx];
    assert!(active.dirty);
    assert_eq!(active.sql, DRAFT);

    let checkpoint = std::fs::read(&journal_path).expect("read the interrupted journal");
    let mut pending = RecoveryPty::start(root.path(), "undecided");
    pending.wait_for_frame("the recovery capsule", |frame| {
        frame.contains("CRASH RECOVERY") && frame.contains("Restore")
    });
    pending.terminate();
    assert_eq!(
        std::fs::read(&journal_path).expect("read the pending journal"),
        checkpoint
    );

    let mut accepted = RecoveryPty::start(root.path(), "accept");
    accepted.wait_for_frame("the recovery capsule", |frame| {
        frame.contains("CRASH RECOVERY") && frame.contains("Restore")
    });
    accepted.send(b"\x0br");
    accepted.wait_for_frame("the restored draft", |frame| {
        frame.contains(DRAFT) && !frame.contains("CRASH RECOVERY")
    });
    let status = accepted.quit_dropping_the_draft();
    assert!(status.success(), "Ctrl+Q exited unsuccessfully: {status}");
    let saved = RecoveryJournal::load_from_disk(&journal_dir)
        .expect("read final journal")
        .expect("journal after explicit quit");
    assert!(saved.clean_exit);
    assert_eq!(saved.buffers[saved.active_buffer_idx].sql, DRAFT);
}

#[test]
#[cfg(unix)]
fn a_restored_truncated_draft_keeps_its_warning_after_a_second_crash() {
    use ignatius::recovery::MAX_RECOVERED_BUFFER_BYTES;

    if !script_available() {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    }
    const FIRST_LINE: &str = "SELECT 'truncated draft';";
    const FILLER: &str = "-- synthetic recovery fixture\n";
    let mut sql = format!(
        "{FIRST_LINE}\n{}",
        FILLER.repeat(MAX_RECOVERED_BUFFER_BYTES / FILLER.len() + 1)
    );
    sql.truncate(MAX_RECOVERED_BUFFER_BYTES);
    sql.push_str("\nSELECT 'omitted tail';");
    let expected = &sql[..MAX_RECOVERED_BUFFER_BYTES];

    let root = tempfile::TempDir::new().expect("private recovery state");
    let journal_dir = recovery_dir(root.path());
    let mut manager = BufferManager::new();
    let editor = &mut manager.active_buffer_mut().editor;
    editor.set_text(&sql);
    editor.insert(' ');
    editor.set_cursor(0);
    let seed = RecoveryJournal::from_buffers(&manager, "first-crash", false);
    assert!(seed.buffers[0].truncated);
    seed.save_to_disk(&journal_dir)
        .expect("seed bounded journal");

    let export_sql = || {
        let output = binary(root.path())
            .args(["recovery", "restore", "--format", "sql"])
            .output()
            .expect("export recovered SQL");
        assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
        String::from_utf8(output.stdout).expect("UTF-8 SQL output")
    };
    let before = export_sql();
    let header = before
        .strip_suffix('\n')
        .and_then(|body| body.strip_suffix(expected))
        .expect("the export must end with the exact bounded prefix");
    assert!(
        header
            .lines()
            .any(|line| line.starts_with("--") && line.contains("tail")),
        "the first export must identify the missing tail"
    );

    let mut pty = RecoveryPty::with_columns(root.path(), "truncated", 200);
    pty.wait_for_frame("the truncated recovery capsule", |frame| {
        frame.contains("CRASH RECOVERY") && frame.contains("TRUNCATED") && frame.contains("Restore")
    });
    pty.send(b"\x0br");
    pty.wait_for_frame("the restored draft and its new checkpoint", |frame| {
        if frame.contains("CRASH RECOVERY") || !frame.contains(FIRST_LINE) {
            return false;
        }
        RecoveryJournal::load_from_disk(&journal_dir)
            .expect("read the new checkpoint")
            .is_some_and(|journal| {
                journal.session_id != seed.session_id
                    && !journal.clean_exit
                    && journal
                        .buffers
                        .get(journal.active_buffer_idx)
                        .is_some_and(|buffer| buffer.dirty && buffer.sql == expected)
            })
    });
    assert!(
        pty.signal_client("-KILL"),
        "SIGKILL must reach the owned client"
    );
    pty.wait_for_exit("second crash after the restored checkpoint");

    let status = binary(root.path())
        .args(["recovery", "status", "--format", "json"])
        .output()
        .expect("inspect recovery after the second crash");
    assert_eq!(code(&status), 0, "stderr: {}", stderr(&status));
    let report: serde_json::Value = serde_json::from_slice(&status.stdout).expect("status JSON");
    assert_eq!(report["clean_exit"], false);
    assert_eq!(report["truncated_buffers"], 1);
    let after = export_sql();
    assert!(
        after == before,
        "the SQL export must retain the warning and the exact prefix"
    );
}

/// SIGINT and SIGHUP from outside end the client as SIGTERM does. A Ctrl+C that is
/// typed is a key, and does not.
#[test]
#[cfg(unix)]
fn sigint_and_sighup_restore_the_terminal_and_keep_the_draft() {
    if !script_available() {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return;
    }
    for signal in ["-INT", "-HUP"] {
        let draft = format!("SELECT 'kept on {signal}';");
        let root = tempfile::TempDir::new().expect("private recovery state");
        let journal_dir = recovery_dir(root.path());
        let mut pty = RecoveryPty::start(root.path(), "signal");
        pty.wait_for_initial_editor();
        pty.send(b"\x03");
        // The draft is typed after the key, so the client outlived it.
        pty.replace_draft(&draft);
        pty.wait_for_checkpoint(&journal_dir, &draft);
        pty.end_with(signal);

        let journal = RecoveryJournal::load_from_disk(&journal_dir)
            .expect("read the journal")
            .expect("the interrupted session left one");
        assert!(!journal.clean_exit, "{signal}");
        assert_eq!(journal.buffers[journal.active_buffer_idx].sql, draft);
    }
}
