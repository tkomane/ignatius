//! Drive guided psql edits, snippets and local SQL files through a real terminal.
#![cfg(unix)]

#[path = "support/compact_connection_loss.rs"]
mod compact_connection_loss;
#[path = "support/pty_screen.rs"]
mod pty_screen;
#[path = "support/tty_attributes.rs"]
mod tty_attributes;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::{NamedTempFile, TempDir};

/// Only a step that never comes reaches this. A slow machine can take many seconds.
const STEP_LIMIT: Duration = Duration::from_secs(60);
const COMMANDS: &str = "Command palette  Type to search";
const REMOVE_PREVIEW: &str = "Remove psql command";
const DEFAULT_CONFIG: &str = "[ui]\ncompletion = false\n";
// ASCII editor line number, statement marker, and literal. A palette preview
// or footer notice containing the same command cannot satisfy this marker.
const EDITOR_DT: &str = r" 1 |\dt ";

struct Workbench {
    child: Child,
    display: NamedTempFile,
    tty: PathBuf,
}

impl Workbench {
    fn start(root: &Path) -> Self {
        Self::start_with_file(root, None, DEFAULT_CONFIG)
    }

    fn with_sql(root: &Path, sql: &str) -> Self {
        Self::with_sql_and_config(root, sql, DEFAULT_CONFIG)
    }

    fn with_sql_and_config(root: &Path, sql: &str, config_text: &str) -> Self {
        let path = root.join("fixture.sql");
        fs::write(&path, sql).unwrap();
        Self::start_with_file(root, Some(&path), config_text)
    }

    fn start_with_file(root: &Path, preload: Option<&Path>, config_text: &str) -> Self {
        Self::start_with_environment(root, preload, config_text, |_| {})
    }

    fn start_with_environment(
        root: &Path,
        preload: Option<&Path>,
        config_text: &str,
        configure: impl FnOnce(&mut Command),
    ) -> Self {
        let config = root.join("config");
        let data = root.join("data");
        fs::create_dir(&config).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(config.join("config.toml"), config_text).unwrap();
        let display = NamedTempFile::new_in(root).unwrap();
        let tty = root.join("tty-path");
        let mut command = Command::new("script");
        // stty runs on the same slave on both sides of the client.
        let inner = tty_attributes::script(
            r#"stty sane rows 32 cols 120 && tty > "$TTY_RECORD""#,
            r#"{
    if [ -n "$PRELOAD_SQL" ]; then
        set -- --file "$PRELOAD_SQL"
    else
        set --
    fi
    sh -c 'echo "$$" > "$CLIENT_PID" && exec "$CLIENT" "$@"' client \
        --ascii --color never --no-history connect "$CONNECTION_TARGET" "$@"
}"#,
        );
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "/bin/sh", "-c", &inner]);
        }
        command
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
            .env("TTY_RECORD", &tty)
            .env("CLIENT_PID", root.join("client-pid"))
            .env(
                "CONNECTION_TARGET",
                "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2",
            )
            .env("PRELOAD_SQL", preload.unwrap_or_else(|| Path::new("")));
        configure(&mut command);
        let child = command
            .stdin(Stdio::piped())
            .stdout(display.reopen().unwrap())
            .spawn()
            .expect("start the guided-command contract under script(1)");
        Self {
            child,
            display,
            tty,
        }
    }

    fn send(&mut self, input: &[u8]) {
        self.child.stdin.as_mut().unwrap().write_all(input).unwrap();
    }

    fn transcript(&self) -> String {
        String::from_utf8_lossy(&fs::read(self.display.path()).unwrap()).into_owned()
    }

    fn expect_screen(&mut self, present: &[&str], absent: &[&str]) -> String {
        self.expect_screen_at((120, 32), present, absent)
    }

    fn expect_screen_at(
        &mut self,
        size: (usize, usize),
        present: &[&str],
        absent: &[&str],
    ) -> String {
        let expectation = format!("expected {present:?}, excluding {absent:?}");
        self.expect_screen_matching_at(size, &expectation, |screen| {
            present.iter().all(|s| screen.contains(*s))
                && absent.iter().all(|s| !screen.contains(*s))
        })
    }

    fn expect_screen_matching_at(
        &mut self,
        size: (usize, usize),
        expectation: &str,
        matches: impl Fn(&str) -> bool,
    ) -> String {
        self.wait_for_screen_at(size, matches)
            .unwrap_or_else(|screen| panic!("{expectation}; last frame:\n{screen}"))
    }

    fn wait_for_screen_at(
        &mut self,
        (columns, rows): (usize, usize),
        matches: impl Fn(&str) -> bool,
    ) -> Result<String, String> {
        let deadline = Instant::now() + STEP_LIMIT;
        loop {
            // The workbench hides the hardware cursor after Ratatui writes
            // each frame. Later bytes may have only updated part of a list.
            let transcript = self.transcript();
            let painted = transcript
                .rsplit_once("\x1b[?25l")
                .map_or("", |(frame, _)| frame);
            let screen = pty_screen::rendered_screen(painted, columns, rows, false).join("\n");
            if matches(&screen) {
                return Ok(screen);
            }
            if Instant::now() >= deadline || self.child.try_wait().unwrap().is_some() {
                return Err(screen);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn choose_action(&mut self, label: &str) {
        self.choose_action_at((120, 32), label);
    }

    fn choose_action_at(&mut self, size: (usize, usize), label: &str) {
        self.send(b"\x10"); // Ctrl+P
        self.expect_screen_at(size, &["Command palette"], &[]);
        self.send(label.as_bytes());
        self.send(b"\r");
    }

    fn resize(&mut self, columns: &str, rows: &str) {
        let terminal = fs::read_to_string(&self.tty).unwrap();
        let device = fs::File::open(terminal.trim()).unwrap();
        let status = Command::new("stty")
            .args(["rows", rows, "cols", columns])
            .stdin(Stdio::from(device))
            .status()
            .unwrap();
        assert!(status.success(), "resize PTY to {columns}x{rows}");
    }

    /// Sends one key while resize signals keep arriving, then nothing more.
    fn send_amid_resize_signals(&mut self, key: &[u8]) {
        let pid = fs::read_to_string(self.tty.with_file_name("client-pid")).unwrap();
        let mut signals = Command::new("/bin/sh")
            .args(["-c", r#"while kill -WINCH "$1"; do :; done"#, "signals"])
            .arg(pid.trim())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // Every signal costs a redraw, so a longer burst would test the
        // renderer's backlog against STEP_LIMIT instead of the key.
        std::thread::sleep(Duration::from_millis(10));
        self.send(key);
        std::thread::sleep(Duration::from_millis(5));
        signals.kill().unwrap();
        signals.wait().unwrap();
    }

    fn review_removal(&mut self) {
        self.review_removal_for(r"\dt");
    }

    fn review_removal_for(&mut self, target: &str) {
        self.choose_action("Remove psql command");
        self.expect_screen(
            &[
                REMOVE_PREVIEW,
                &format!("Command  {target}"),
                "Remove command",
                "Undo restores",
            ],
            &[],
        );
    }

    fn find_saved_query(&mut self, name: &str, preview: &str) {
        self.choose_action("Remove saved query");
        self.expect_screen(&["Choose a file to review"], &[]);
        self.send(name.as_bytes());
        self.expect_screen(&[&format!("Query: {name}"), preview], &[]);
    }

    fn review_saved_query(&mut self, name: &str) -> String {
        self.send(b"\r");
        self.expect_screen(
            &[
                "Review saved query removal",
                &format!("Keep {name}"),
                &format!("Remove {name}"),
            ],
            &[],
        )
    }

    fn quit(&mut self) {
        self.quit_with_mouse(true);
    }

    fn quit_with_mouse(&mut self, mouse: bool) {
        self.send(b"\x11"); // Ctrl+Q
        let deadline = Instant::now() + STEP_LIMIT;
        let mut answered = false;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            // Many journeys leave SQL that they never ran.
            if !answered && pty_screen::asks_about_a_draft(&self.transcript()) {
                self.send(b"\x11");
                answered = true;
            }
            if Instant::now() >= deadline {
                let transcript = self.transcript();
                panic!(
                    "Ctrl+Q did not exit. Alternate screen restored: {}. TTY attributes: {:?}.",
                    transcript.contains("\x1b[?1049l"),
                    tty_attributes::check(&transcript)
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let transcript = self.transcript();
        let attributes = tty_attributes::check(&transcript);
        assert!(
            status.success() && attributes.is_ok(),
            "script exited with {status}; {}\ntranscript: {transcript:?}",
            attributes.err().unwrap_or_default()
        );
        for (enter, leave, expected) in [
            ("\x1b[?1049h", "\x1b[?1049l", true),
            ("\x1b[?2004h", "\x1b[?2004l", true),
            ("\x1b[?25l", "\x1b[?25h", true),
            ("\x1b[?1000h", "\x1b[?1000l", mouse),
            ("\x1b[?1006h", "\x1b[?1006l", mouse),
        ] {
            if !expected {
                assert!(!transcript.contains(enter), "unexpected mode {enter:?}");
                continue;
            }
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

fn cell_for(screen: &str, text: &str) -> (usize, usize) {
    screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| line.find(text).map(|column| (column + 1, row + 1)))
        .unwrap_or_else(|| panic!("screen did not contain {text:?}: {screen}"))
}

fn sgr_click(column: usize, row: usize) -> String {
    format!("\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m")
}

fn mouse_click(pty: &mut Workbench, screen: &str, label: &str) {
    let (column, row) = cell_for(screen, label);
    pty.send(sgr_click(column, row).as_bytes());
}

fn mouse_accept(pty: &mut Workbench, screen: &str, label: &str) {
    let (column, row) = cell_for(screen, label);
    pty.send(sgr_click(column, row).repeat(2).as_bytes());
}

fn selected_command_preview(screen: &str) -> Option<&str> {
    screen.lines().find_map(|line| {
        let (_, title) = line
            .split_once("Command: ")
            .or_else(|| line.split_once("Theme: "))?;
        let title = title.split('|').next()?.trim_end();
        (!title.is_empty()).then_some(title)
    })
}

fn mouse_choose_command(pty: &mut Workbench, label: &str) {
    const SIZE: (usize, usize) = (120, 32);
    let workbench = pty.expect_screen(&["[Palette]"], &[]);
    mouse_click(pty, &workbench, "[Palette]");
    let mut frame = pty.expect_screen_matching_at(SIZE, "expected a selected command", |screen| {
        screen.contains(COMMANDS) && selected_command_preview(screen).is_some()
    });
    // This cell stays in the match list as a full page scrolls underneath it.
    let (column, row) = cell_for(&frame, "Connection and auth details");
    let wheel = format!("\x1b[<65;{column};{row}M");
    for _ in 0..40 {
        if frame.contains(label) {
            mouse_accept(pty, &frame, label);
            return;
        }
        let previous = selected_command_preview(&frame).expect("painted command preview");
        let expectation = format!("expected the wheel to select a new preview after {previous}");
        pty.send(wheel.as_bytes());
        frame = pty.expect_screen_matching_at(SIZE, &expectation, |screen| {
            screen.contains(COMMANDS)
                && selected_command_preview(screen).is_some_and(|current| current != previous)
        });
    }
    panic!("could not reach {label} with the mouse wheel");
}

#[test]
fn prepare_cancel_remove_and_undo_a_psql_command_in_a_real_pty() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.choose_action("Prepare psql command");
    pty.expect_screen(
        &["Choose a command to edit", r"Append \watch to current tab"],
        &[],
    );
    pty.send(b"List user tables");
    pty.expect_screen(
        &[
            "> List user tables",
            r"New scratch tab: \dt",
            r"\dt [pattern]",
        ],
        &[],
    );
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
fn prepare_palette_scroll_and_double_click_keep_the_same_command_target() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.choose_action("Prepare psql command");
    pty.expect_screen(&["Choose a command to edit"], &[]);
    pty.resize("36", "7");
    pty.expect_screen_at(
        (36, 7),
        &["Terminal too small", "Now 36x7, need 40x8"],
        &["Prepare psql command"],
    );
    pty.resize("40", "8");
    let one_row = pty.expect_screen_at((40, 8), &[r"\watch  Append"], &[r"\d  List"]);
    let (column, row) = cell_for(&one_row, r"psql    \watch");
    pty.send(format!("\x1b[<65;{column};{row}M").as_bytes());
    pty.expect_screen_at((40, 8), &[r"\d  List"], &[r"\watch  Append"]);
    pty.send(format!("\x1b[<64;{column};{row}M").as_bytes());
    pty.expect_screen_at((40, 8), &[r"\watch  Append"], &[r"\d  List"]);
    pty.resize("70", "14");
    let initial = pty.expect_screen_at(
        (70, 14),
        &["Choose a command to edit", r"\dt"],
        &[r"\ds  List sequences"],
    );
    let (scroll_column, scroll_row) = initial
        .lines()
        .enumerate()
        .find_map(|(row, line)| line.find(r"\dt").map(|column| (column + 1, row + 1)))
        .expect("the first visible palette page contains the table command");
    let scroll = format!("\x1b[<65;{scroll_column};{scroll_row}M");
    pty.send(scroll.repeat(4).as_bytes());
    let scrolled = pty.expect_screen_at((70, 14), &[r"\ds  List sequences", r"\ds+"], &[]);
    let (column, row) = scrolled
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            line.find(r"\ds  List sequences")
                .map(|column| (column + 1, row + 1))
        })
        .expect("the scrolled palette contains the sequence command");
    assert!(
        scrolled
            .lines()
            .skip(row)
            .any(|line| line.contains(r"\ds+")),
        "the clicked command must not be the last visible row: {scrolled}"
    );

    let click = format!("\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m");
    pty.send(click.repeat(2).as_bytes());
    pty.expect_screen_at(
        (70, 14),
        &[r"Prepared \ds.", r" 1 |\ds "],
        &["Choose a command to edit"],
    );
    pty.send(b"\x1a"); // Ctrl+Z
    pty.expect_screen_at(
        (70, 14),
        &["line 1, column 1", "BUFFERS: 2/16"],
        &[r" 1 |\ds "],
    );
    pty.quit();
}

#[test]
fn mouse_palette_can_cancel_prepare_stage_remove_and_undo() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    let wide = pty.expect_screen(
        &[
            "Connection failed",
            "SELECT current_database()",
            "[Palette]",
        ],
        &[],
    );
    // Confirm the input loop is active before sending the first resize.
    mouse_click(&mut pty, &wide, "[Palette]");
    let menu = pty.expect_screen(&[COMMANDS, "[Close]"], &[]);
    mouse_click(&mut pty, &menu, "[Close]");
    pty.expect_screen(&["[Palette]"], &[COMMANDS]);

    // The smallest workbench still has a mouse entry and dismissal route.
    pty.resize("40", "8");
    let compact = pty.expect_screen_at((40, 8), &["[Menu]"], &[]);
    mouse_click(&mut pty, &compact, "[Menu]");
    let compact = pty.expect_screen_at((40, 8), &["Command palette", "[Close]"], &[]);
    mouse_click(&mut pty, &compact, "[Close]");
    pty.expect_screen_at((40, 8), &["[Menu]"], &["Command palette"]);
    pty.resize("120", "32");
    pty.expect_screen(&["SELECT current_database()", "Connection failed"], &[]);

    mouse_choose_command(&mut pty, "Editor  Prepare psql command");
    let prepare = pty.expect_screen(&["Choose a command to edit", "[Close]"], &[]);
    mouse_click(&mut pty, &prepare, "[Close]");
    pty.expect_screen(
        &["SELECT current_database()"],
        &[EDITOR_DT, "Choose a command to edit"],
    );
    mouse_choose_command(&mut pty, "Editor  Prepare psql command");
    let directive = r"psql    \dt  List user tables";
    let prepare = pty.expect_screen(&["Choose a command to edit", directive], &[]);
    mouse_accept(&mut pty, &prepare, directive);
    pty.expect_screen(&[r"Prepared \dt.", EDITOR_DT], &[]);

    mouse_choose_command(&mut pty, "Editor  Remove psql command");
    let review = pty.expect_screen(&[REMOVE_PREVIEW, "[Keep]", "Remove command"], &[]);
    mouse_click(&mut pty, &review, "[Keep]");
    pty.expect_screen(&[EDITOR_DT], &[REMOVE_PREVIEW]);
    mouse_choose_command(&mut pty, "Editor  Remove psql command");
    let review = pty.expect_screen(&[REMOVE_PREVIEW, "Remove command"], &[]);
    mouse_click(&mut pty, &review, "Remove command");
    pty.expect_screen(&["psql command removed"], &[REMOVE_PREVIEW, EDITOR_DT]);

    mouse_choose_command(&mut pty, "Editor  Undo");
    pty.expect_screen(&[EDITOR_DT], &[COMMANDS]);
    pty.quit();
}

#[test]
fn compact_plain_language_discovery_stages_and_removes_by_pointer() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT 19;";
    const STAGED: &str = r" 1 |\dv ";
    const STAGED_CARET: &str = "+=> Editor  line 1, column 4";
    const EMPTY_CARET: &str = "+=> Editor  line 1, column 1";
    const REMOVED: &str = "psql command remove";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), SQL);
    pty.expect_screen(&["Connection failed", SQL], &[]);
    pty.resize("40", "8");
    let editor = pty.expect_screen_at(SIZE, &["[Menu]", SQL], &[]);
    mouse_click(&mut pty, &editor, "[Menu]");
    pty.expect_screen_at(SIZE, &["Command palette"], &[]);
    pty.send(b"list views");
    pty.expect_screen_at(SIZE, &["> list views|", "Prepare psql"], &[STAGED]);
    pty.send(b"\r");
    pty.expect_screen_at(
        SIZE,
        &["> list views|", r"New scratch tab: \dv ", "Stage"],
        &[STAGED],
    );
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &[STAGED, STAGED_CARET], &["Stage"]);

    for (double_click, gesture) in [(false, "single click"), (true, "double click")] {
        pty.choose_action_at(SIZE, "Remove psql command");
        let review = pty.expect_screen_at(
            SIZE,
            &[REMOVE_PREVIEW, r"Command  \dv ", "[Enter] Remove command"],
            &[REMOVED],
        );
        if double_click {
            mouse_accept(&mut pty, &review, "[Enter] Remove command");
        } else {
            mouse_click(&mut pty, &review, "[Enter] Remove command");
        }
        pty.expect_screen_matching_at(
            SIZE,
            &format!("{gesture} removes the reviewed command and leaves Editor focused"),
            |screen| {
                screen.contains(EMPTY_CARET)
                    && screen
                        .lines()
                        .last()
                        .is_some_and(|footer| footer.contains(REMOVED))
                    && !screen.contains(REMOVE_PREVIEW)
                    && !screen.contains(r"\dv")
            },
        );
        // Undo is queued after both clicks. A transient successful frame cannot
        // pass this check if the second click reached the underlying pane.
        pty.send(b"\x1a");
        pty.expect_screen_matching_at(
            SIZE,
            &format!("one Undo after {gesture} restores the exact command and its caret"),
            |screen| {
                screen.contains(STAGED_CARET)
                    && screen.lines().any(|line| line.starts_with("| 1 |\\dv "))
                    && !screen.contains(REMOVE_PREVIEW)
                    && !screen.contains(REMOVED)
            },
        );
    }
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn compact_rejected_watch_paste_requires_a_corrected_value_before_staging() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT 19;";
    const STAGED: &str = r" 2 |\watch 17 ";
    const ORIGINAL_CARET: &str = "line 1, column 11";
    const ERROR: &str = "Use one line without controls";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        SQL,
        "[ui]\ncompletion = false\nmouse = false\nreduced-motion = true\n",
    );
    pty.expect_screen(&["Connection failed", SQL, ORIGINAL_CARET], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["Ctrl+P Palette", SQL], &[]);
    pty.choose_action_at(SIZE, "Prepare psql command");
    pty.expect_screen_at(SIZE, &[r"Append \watch to current tab", "Arguments"], &[]);
    pty.send(b"\t");
    pty.expect_screen_at(
        SIZE,
        &["Prepare arguments", "Value: |", "[Enter] Stage"],
        &[],
    );
    pty.send(b"\x1b[200~15\n\x1b[201~");
    pty.expect_screen_at(SIZE, &[ERROR, "[Esc] Cancel"], &["[Enter] Stage"]);
    // The distinct correction frame proves Enter left this prompt open.
    pty.send(b"\x1b[3~\r1");
    pty.expect_screen_at(
        SIZE,
        &["Prepare arguments", "Value: 1|", "[Enter] Stage"],
        &[ERROR, STAGED],
    );
    pty.send(b"7");
    pty.expect_screen_at(SIZE, &["Value: 17|"], &[]);
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &[STAGED], &["Prepare arguments"]);
    pty.resize("120", "32");
    pty.expect_screen(&[SQL, STAGED, "column 10"], &[]);
    pty.send(b"\x1a");
    pty.expect_screen(&[SQL, ORIGINAL_CARET], &[r" 2 |\watch", "2 lines"]);
    pty.quit_with_mouse(false);
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn keyboard_only_offline_help_runs_from_the_palette_or_its_configured_key() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\nreduced-motion = true\n[keys]\nrun-buffer = \"f2\"\n";
    const COMPACT: (usize, usize) = (40, 8);
    const STAGED: &str = r" 1 |\? ";
    const HELP_ROW: &str = r"\d [pattern]";

    // A fresh client for each route proves that its own explicit Run made the
    // help grid. No retained result from the other route can satisfy the wait.
    for via_palette in [true, false] {
        let root = TempDir::new().unwrap();
        let mut pty = Workbench::with_sql_and_config(root.path(), r"\d", CONFIG);
        pty.expect_screen(&["Connection failed", r" 1 |\d "], &[]);
        pty.send(b"\x1b[1;5F+"); // Ctrl+End, then edit the original file-backed draft.
        pty.expect_screen(&[r" 1 |\d+ ", "column 4", "[modified]"], &[]);

        pty.choose_action("Prepare psql command");
        pty.expect_screen(&["Choose a command to edit"], &[]);
        pty.send(br"\?");
        pty.expect_screen(&[r"New scratch tab: \?"], &[]);
        pty.resize("40", "8");
        pty.expect_screen_at(COMPACT, &[r"New scratch tab: \?", "[Enter] Stage"], &[]);
        pty.send(b"\r");
        pty.expect_screen_at(
            COMPACT,
            &[STAGED, "Connection failed", "column 3"],
            &["Prepare psql command", HELP_ROW],
        );

        if via_palette {
            pty.send(b"\x10");
            pty.expect_screen_at(COMPACT, &["Command palette"], &[]);
            pty.send(b"Run the whole buffer");
            pty.expect_screen_matching_at(
                COMPACT,
                "a single Run match in the Editor group",
                |screen| {
                    screen.contains("1 match")
                        && screen
                            .lines()
                            .any(|line| line.contains("Editor") && line.contains("Run the whole"))
                },
            );
            pty.send(b"\r");
        } else {
            pty.send(b"\x1bOQ"); // F2
        }
        pty.expect_screen_at(
            COMPACT,
            &["Results  Completed", "Command", HELP_ROW],
            &[STAGED],
        );
        pty.resize("120", "32");
        pty.expect_screen(&["buffer-2.sql", STAGED, HELP_ROW], &[]);
        pty.send(b"\x0b{"); // Ctrl+K, then { switches back to the original draft.
        pty.expect_screen(&[r" 1 |\d+ ", "column 4", "[modified]"], &[STAGED]);
        pty.quit_with_mouse(false);
        assert_eq!(fs::read(root.path().join("fixture.sql")).unwrap(), br"\d");
    }
}

#[test]
fn preparing_psql_stages_the_exact_watch_directive_in_a_compact_pty() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), r"\d");
    pty.expect_screen(&["Connection failed", r" 1 |\d "], &[]);
    pty.send(b"\x1b[1;5F+"); // Ctrl+End, then edit the directive in the original tab.
    pty.expect_screen(&[r" 1 |\d+ ", "line 1, column 4", "[modified]"], &[]);

    pty.choose_action("Prepare psql command");
    pty.expect_screen(&["Choose a command to edit"], &[]);
    pty.resize("80", "8");
    pty.expect_screen_at((80, 8), &["[Editor]", "Prepare psql command"], &[]);
    pty.send(br"\watch");
    pty.expect_screen_at(
        (80, 8),
        &[r"> \watch|", r"New scratch tab: \watch  ", "[Enter] Stage"],
        &[r"New scratch tab: \watch stop"],
    );
    pty.send(b"\r");
    pty.expect_screen_at(
        (80, 8),
        &[r"Prepared \watch.", r" 1 |\watch  "],
        &["Prepare psql command", r"\watch stop"],
    );

    pty.resize("120", "32");
    pty.expect_screen(
        &["buffer-2.sql", r" 1 |\watch  ", "Connection failed"],
        &[r"\watch stop", "buffer-3.sql"],
    );
    pty.send(b"\x0b{"); // Ctrl+K, then { to return to the original draft.
    pty.expect_screen(
        &[r" 1 |\d+ ", "line 1, column 4", "[modified]"],
        &[r" 1 |\watch "],
    );
    assert_eq!(fs::read(root.path().join("fixture.sql")).unwrap(), br"\d");
    pty.quit();
}

#[test]
fn a_nonterminal_watch_offers_only_standalone_watch_in_prepare() {
    const SQL: &str = "SELECT 1\n\\watch 3\n-- note";
    const ORIGINAL: &[&str] = &[r" 2 |\watch 3", " 3 |-- note", "line 3, column 8"];
    const STAGED: &[&str] = &["buffer-2.sql", r" 1 |\watch  ", "line 1, column 7"];
    let root = TempDir::new().unwrap();
    let snippets = root.path().join("config/snippets");
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        SQL,
        "[ui]\ncompletion = false\nreduced-motion = true\n",
    );
    pty.expect_screen(ORIGINAL, &[]);

    pty.choose_action("Prepare psql command");
    pty.expect_screen(&["Choose a command to edit"], &[]);
    pty.send(br"\watch");
    let selected = pty.expect_screen(&[r"> \watch|", "[Enter] Stage"], &[]);
    assert!(
        selected.contains(r"New scratch tab: \watch  ")
            && !selected.contains(r"Append \watch to current tab"),
        "{selected}"
    );
    pty.send(b"\r");
    pty.expect_screen(STAGED, &["Choose a command to edit", "-- note"]);
    assert_eq!(
        capture_sql_in_snippet(&mut pty, &snippets, 1, STAGED),
        r"\watch"
    );

    pty.send(b"\x0b{"); // Ctrl+K, then { returns to the original tab.
    pty.expect_screen(ORIGINAL, &[r" 1 |\watch "]);
    assert_eq!(
        capture_sql_in_snippet(&mut pty, &snippets, 2, ORIGINAL),
        SQL
    );
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn a_named_parameter_draft_offers_only_standalone_watch_in_prepare() {
    const SQL: &str = "SELECT :probe::text;";
    const COMPACT: (usize, usize) = (40, 8);
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), SQL);
    pty.expect_screen(&["Connection failed", SQL], &[]);

    pty.choose_action("Prepare psql command");
    pty.expect_screen(&["Choose a command to edit"], &[]);
    pty.send(br"\watch");
    pty.expect_screen(
        &[
            r"New scratch tab: \watch",
            "Last query, re-run every N seconds",
        ],
        &[r"Append \watch to current tab"],
    );

    pty.resize("40", "8");
    pty.expect_screen_at(
        COMPACT,
        &[r"New scratch tab: \watch", r"\watch  Last query"],
        &[r"Append \watch to current tab"],
    );
    pty.send(b"\x1b"); // Esc closes Prepare without staging a directive.
    pty.expect_screen_at(
        COMPACT,
        &["| 1 |SELECT :probe::text;"],
        &["Prepare psql command"],
    );
    pty.resize("120", "32");
    pty.expect_screen(&["Connection failed", SQL], &[r" 2 |\watch"]);
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

fn disposable_socket_target() -> Option<ignatius::connection::ConnectionTarget> {
    use ignatius::config::Config;
    use ignatius::connection::{ConnectionArgs, EnvSnapshot, Host, resolve};

    let uri = std::env::var("IGNATIUS_TEST_PG_SOCKET_URI")
        .ok()
        .filter(|uri| !uri.is_empty())?;
    let target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .unwrap_or_else(|_| panic!("disposable socket fixture did not resolve"));
    assert!(
        matches!(&target.host, Host::Socket(path) if path.is_absolute())
            && target.endpoints.len() == 1,
        "fixture must name exactly one absolute Unix socket"
    );
    Some(target)
}

fn open_workbench_on_socket(root: &Path, draft: &Path, application: &str) -> Option<Workbench> {
    let target = disposable_socket_target()?;
    Some(workbench_on_socket(root, draft, application, &target))
}

fn workbench_on_socket(
    root: &Path,
    draft: &Path,
    application: &str,
    target: &ignatius::connection::ConnectionTarget,
) -> Workbench {
    workbench_on_socket_with_config(
        root,
        draft,
        application,
        target,
        "[ui]\ncompletion = false\nreduced-motion = true\n",
    )
}

fn workbench_on_socket_with_config(
    root: &Path,
    draft: &Path,
    application: &str,
    target: &ignatius::connection::ConnectionTarget,
    config: &str,
) -> Workbench {
    use ignatius::connection::Host;
    use secrecy::ExposeSecret;

    let Host::Socket(socket) = &target.host else {
        unreachable!()
    };
    Workbench::start_with_environment(root, Some(draft), config, |command| {
        // Resolve the configured disposable URI once, then pass the
        // resulting socket fields through the same environment route as
        // the existing live socket PTY checks. The URI never enters argv.
        command
            .current_dir(root)
            .env(
                "CONNECTION_TARGET",
                format!("application_name={application}"),
            )
            .env("PGHOST", socket)
            .env("PGPORT", target.port.to_string())
            .env("PGDATABASE", &target.database)
            .env("PGUSER", &target.user)
            .env("PGSSLMODE", target.sslmode.as_str());
        if let Some(password) = &target.password {
            command.env("PGPASSWORD", password.expose_secret());
        }
    })
}

#[test]
#[allow(clippy::print_stderr)]
fn a_live_named_parameter_companion_watch_is_refused_before_prompt_or_result() {
    const SQL: &str = "SELECT length(:probe) AS watch_regression_receipt;\n\\watch 2";
    let root = TempDir::new().unwrap();
    let draft = root.path().join("fixture.sql");
    fs::write(&draft, SQL).unwrap();
    let Some(mut pty) = open_workbench_on_socket(root.path(), &draft, "ignatius_watch_contract")
    else {
        eprintln!(
            "skipping guided watch refusal PTY: set IGNATIUS_TEST_PG_SOCKET_URI to a disposable PostgreSQL Unix-socket fixture"
        );
        return;
    };
    pty.expect_screen(
        &[
            "Ctrl+R Run the buffer.",
            "watch_regression_receipt",
            r"\watch 2",
        ],
        &["Connection failed"],
    );
    // The footer can be Ready while the connection is opening. The Run hint
    // in the results pane appears only once this connection can take SQL.
    pty.send(b"\x12");
    pty.expect_screen(
        &["Watch requires SQL without named parameters"],
        &["Parameter 1 of 1", "[WATCH:", "Results  Completed"],
    );

    pty.review_removal_for(r"\watch 2");
    pty.send(b"\r");
    pty.expect_screen(&["psql command removed"], &[r" 2 |\watch"]);
    pty.send(b"\x12");
    pty.expect_screen(&["Parameter 1 of 1: :probe"], &["[WATCH:"]);
    pty.send(b"synthetic-check\r");
    pty.expect_screen(&["1 row"], &["Parameter 1 of 1", "[WATCH:"]);

    pty.quit();
    assert_eq!(fs::read(&draft).unwrap(), SQL.as_bytes());
}

#[test]
#[allow(clippy::print_stderr)]
fn a_live_statement_watch_polls_the_sql_before_its_directive() {
    const INITIAL: &str = "SELECT 731 AS prior_poll_target;";
    const WATCHED: &str =
        "SELECT missing_watch_prefix;\nSELECT 8642 AS intended_poll_target;\n\\watch 1";
    const WIDE: (usize, usize) = (140, 32);
    let root = TempDir::new().unwrap();
    let draft = root.path().join("fixture.sql");
    fs::write(&draft, INITIAL).unwrap();
    let Some(mut pty) = open_workbench_on_socket(root.path(), &draft, "ignatius_statement_watch")
    else {
        eprintln!(
            "skipping statement watch PTY: set IGNATIUS_TEST_PG_SOCKET_URI to a disposable PostgreSQL Unix-socket fixture"
        );
        return;
    };

    pty.expect_screen(&["Ctrl+R Run the buffer.", INITIAL], &[]);
    pty.send(b"\x12");
    pty.expect_screen(&["1 row", "prior_poll_target"], &["[WATCH:"]);
    pty.resize("140", "32");
    pty.expect_screen_matching_at(WIDE, "the wide editor and retained result", |screen| {
        screen.contains("1 row")
            && screen
                .lines()
                .nth(1)
                .is_some_and(|line| line.ends_with('+'))
    });

    pty.send(b"\x1b[1;5H"); // Ctrl+Home
    pty.send(&b"\x1b[3~".repeat(INITIAL.len()));
    pty.send(b"\x1b[200~");
    pty.send(WATCHED.as_bytes());
    pty.send(b"\x1b[201~");
    pty.expect_screen_at(WIDE, &[r"\watch 1", "line 3, column 9"], &[]);
    pty.send(b"\x14"); // Ctrl+T on the directive
    pty.expect_screen_matching_at(
        WIDE,
        "the selected query's second watch iteration",
        |screen| {
            screen.contains("[WATCH: 1s #2]")
                && screen.contains("1 row")
                && !screen.contains("prior_poll_target")
                && screen
                    .lines()
                    .any(|line| line.contains("8642") && !line.contains("SELECT"))
        },
    );
    pty.quit();
    assert_eq!(fs::read(&draft).unwrap(), INITIAL.as_bytes());
}

#[test]
fn compact_prepare_arguments_cancel_and_stage_a_quoted_pattern_by_keyboard() {
    const SIZE: (usize, usize) = (40, 8);
    const FILTER: &str = "> List user tables|";
    const DESTINATION: &str = r"New scratch tab: \dt";
    const STAGED: &str = r#"| 1 |\dt "qa"."new item""#;
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        r"\d",
        "[ui]\ncompletion = false\nmouse = false\nreduced-motion = true\n",
    );
    pty.expect_screen(&["Connection failed", r" 1 |\d "], &[]);
    pty.send(b"\x1b[1;5F+"); // Ctrl+End and edit the original file-backed draft.
    pty.expect_screen(&[r" 1 |\d+ ", "line 1, column 4", "[modified]"], &[]);

    pty.resize("40", "8");
    pty.expect_screen_matching_at(SIZE, "the compact original draft", |screen| {
        screen.lines().any(|line| line.starts_with(r"| 1 |\d+"))
    });
    pty.choose_action_at(SIZE, "Prepare psql command");
    pty.expect_screen_at(SIZE, &["Prepare psql command"], &[]);
    pty.send(b"List user tables");
    pty.expect_screen_at(
        SIZE,
        &[FILTER, DESTINATION, "[Enter] Stage", "[Tab] Arguments"],
        &["Prepare arguments"],
    );

    pty.send(b"\t");
    pty.expect_screen_at(
        SIZE,
        &[
            "Prepare arguments",
            "New scratch tab",
            r"\dt",
            "Value: |",
            "[Enter] Stage",
            "[Esc] Cancel",
        ],
        &[FILTER, STAGED],
    );
    pty.send(b"cancelled");
    pty.expect_screen_at(SIZE, &["Prepare arguments", "Value: cancelled|"], &[STAGED]);
    assert_eq!(fs::read(root.path().join("fixture.sql")).unwrap(), br"\d");
    pty.send(b"\x1b"); // Esc returns to the selected catalogue command.
    pty.expect_screen_at(
        SIZE,
        &[FILTER, DESTINATION, "[Tab] Arguments"],
        &["Prepare arguments", "cancelled", STAGED],
    );

    pty.send(b"\t");
    pty.expect_screen_at(SIZE, &["Prepare arguments", "Value: |"], &["cancelled"]);
    pty.send(b"\x1b[200~\"qa\".\"new item\"\x1b[201~");
    pty.expect_screen_at(
        SIZE,
        &[r#"Value: "qa"."new item"|"#, "[Enter] Stage"],
        &[STAGED],
    );
    pty.send(b"\r");
    pty.expect_screen_at(
        SIZE,
        &[STAGED, "Connection failed"],
        &["Prepare arguments", "Prepare psql command"],
    );
    pty.send(b"\x1a"); // One Undo removes the whole prepared command.
    pty.expect_screen_at(SIZE, &["line 1, column 1"], &[r"| 1 |\dt"]);
    pty.resize("120", "32");
    pty.expect_screen(
        &["buffer-2.sql", "line 1, column 1"],
        &[r" 1 |\dt", "buffer-3.sql"],
    );

    pty.send(b"\x0b{"); // Ctrl+K then { returns to the original draft.
    pty.expect_screen(&[r" 1 |\d+ ", "line 1, column 4", "[modified]"], &[STAGED]);
    pty.quit_with_mouse(false);
    assert_eq!(fs::read(root.path().join("fixture.sql")).unwrap(), br"\d");
}

#[test]
fn compact_prepare_arguments_right_edge_click_stages_a_watch() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT 19;";
    const STAGED: &str = r"| 2 |\watch 17";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), SQL);
    pty.expect_screen(&["Connection failed", SQL, "[Palette]"], &[]);

    pty.resize("40", "8");
    let workbench = pty.expect_screen_at(SIZE, &["[Menu]", "| 1 |SELECT 19;"], &[]);
    mouse_click(&mut pty, &workbench, "[Menu]");
    pty.expect_screen_at(SIZE, &["Command palette", "[Close]"], &[]);
    pty.send(b"Prepare psql command");
    pty.expect_screen_at(SIZE, &["> Prepare psql command|"], &[]);
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &["Prepare psql command", "Append"], &[]);
    pty.send(br"\watch");
    let prepare = pty.expect_screen_at(
        SIZE,
        &[r"> \watch|", r"Append \watch to current tab", "[Arguments]"],
        &["Prepare arguments"],
    );
    let (left, row) = cell_for(&prepare, "[Arguments]");
    let right = left + "[Arguments]".len() - 1;
    assert!(right > SIZE.0 / 2, "{prepare}");
    pty.send(sgr_click(right, row).as_bytes());

    pty.expect_screen_at(
        SIZE,
        &[
            "Prepare arguments",
            r"Append \watch",
            "Value: |",
            "[Stage]",
            "[Cancel]",
        ],
        &[STAGED],
    );
    pty.send(b"17");
    let arguments = pty.expect_screen_at(
        SIZE,
        &["Prepare arguments", "Value: 17|", "[Stage]"],
        &[STAGED],
    );
    mouse_click(&mut pty, &arguments, "[Stage]");
    pty.expect_screen_at(
        SIZE,
        &[STAGED, "Watch added"],
        &["Prepare arguments", "Prepare psql command"],
    );

    pty.resize("120", "32");
    pty.expect_screen(&[SQL, STAGED, "Connection failed"], &["buffer-2.sql"]);
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn prepare_preview_shows_destination_and_stages_at_short_supported_sizes() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), "SELECT 1;");
    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    mouse_choose_command(&mut pty, "Editor  Prepare psql command");
    pty.expect_screen(&[r"Append \watch to current tab"], &[]);
    pty.resize("40", "8");
    let prepare = pty.expect_screen_at(
        (40, 8),
        &[r"Append \watch to current tab", r"psql    \watch"],
        &[],
    );
    mouse_accept(&mut pty, &prepare, r"psql    \watch");
    pty.expect_screen_at((40, 8), &["Watch added"], &["Prepare psql command"]);
    pty.resize("120", "32");
    pty.expect_screen(&["SELECT 1;", r" 2 |\watch "], &["buffer-2.sql"]);

    pty.send(b"\x0b="); // Ctrl+K then =, new scratch tab
    pty.expect_screen(&["buffer-2.sql"], &[r" 2 |\watch "]);
    pty.choose_action("Prepare psql command");
    pty.expect_screen(&[r"Current scratch tab: \d"], &[]);
    pty.resize("80", "8");
    // The compact header confirms the resize has painted before activation.
    pty.expect_screen_at(
        (80, 8),
        &["[Editor]", r"Current scratch tab: \d", r"psql    \d"],
        &[],
    );
    pty.send(b"\r");
    pty.expect_screen_at((80, 8), &[r"Prepared \d."], &["Prepare psql command"]);
    pty.resize("120", "32");
    pty.expect_screen(&["buffer-2.sql", r" 1 |\d "], &["buffer-3.sql"]);

    pty.choose_action("Prepare psql command");
    pty.expect_screen(&[r"New scratch tab: \d"], &[]);
    pty.resize("80", "8");
    pty.expect_screen_at((80, 8), &["[Editor]", r"New scratch tab: \d"], &[]);
    pty.send(br"\watch stop");
    pty.expect_screen_at((80, 8), &[r"New scratch tab: \watch stop"], &[]);
    pty.send(b"\r");
    pty.expect_screen_at(
        (80, 8),
        &[r"Prepared \watch stop."],
        &["Prepare psql command"],
    );
    pty.resize("120", "32");
    pty.expect_screen(&["buffer-3.sql", r" 1 |\watch stop "], &[]);
    pty.quit();
}

#[test]
fn compact_watch_interval_survives_validation_and_resizes() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT 19 + 23 AS total;\r\n\\watch   3;\r\n";
    const ORIGINAL: &str = r" 2 |\watch   3;";
    const CHANGED: &str = r" 2 |\watch   17;";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        SQL,
        "[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = \"ctrl+e\"\n",
    );
    pty.expect_screen(
        &["Connection failed", "SELECT 19 + 23 AS total;", ORIGINAL],
        &[],
    );
    pty.choose_action("Edit psql arguments");
    pty.expect_screen(&["Edit arguments", r"\watch interval", "Replace: 3|"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(
        SIZE,
        &["Replace: 3|", "[Enter] Apply", "[Ctrl+E] Cancel"],
        &[],
    );
    pty.send(b"\x1b[200~bad\nline\x1b[201~");
    pty.expect_screen_at(
        SIZE,
        &["Replace: 3|", "Use one line without controls"],
        &["bad", "Value: "],
    );
    pty.send(b"0\r");
    pty.expect_screen_at(
        SIZE,
        &[
            "Edit arguments",
            "Value: 0|",
            "Enter 1-3600 seconds or clear",
        ],
        &[],
    );
    pty.send(b"\x7f17");
    pty.expect_screen_at(SIZE, &["Value: 17|"], &["Enter 1-3600 seconds or clear"]);

    pty.resize("36", "7");
    pty.expect_screen_at((36, 7), &["Now 36x7, need 40x8"], &["Edit arguments"]);
    // Resize frames acknowledge geometry. The runtime test checks input
    // separately while the backend stays at the unsupported size.
    pty.resize("37", "7");
    pty.expect_screen_at((37, 7), &["Now 37x7, need 40x8"], &["Edit arguments"]);
    pty.resize("40", "8");
    pty.expect_screen_at(
        SIZE,
        &["Edit arguments", "Value: 17|", "[Enter] Apply"],
        &["Value: 179"],
    );
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &["Argument updated"], &["Edit arguments"]);
    pty.resize("120", "32");
    pty.expect_screen(
        &[
            "SELECT 19 + 23 AS total;",
            CHANGED,
            "could not reach 127.0.0.1",
        ],
        &[ORIGINAL],
    );
    pty.send(b"\x1a");
    pty.expect_screen(&[ORIGINAL, "SELECT 19 + 23 AS total;"], &[CHANGED]);
    pty.send(b"\x19");
    pty.expect_screen(&[CHANGED, "SELECT 19 + 23 AS total;"], &[ORIGINAL]);
    pty.quit_with_mouse(false);
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn compact_repair_of_invalid_watch_preserves_exact_draft() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT 19 + 23 AS total;\r\n\\watch   3601  ;\r\n";
    const ORIGINAL: &str = r" 2 |\watch   3601  ;";
    const REPAIRED: &str = r" 2 |\watch   17  ;";
    const CORRECTION: &str = "Enter 1-3600 seconds or clear";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        SQL,
        "[ui]\ncompletion = false\nmouse = false\n",
    );
    pty.expect_screen(
        &["Connection failed", "SELECT 19 + 23 AS total;", ORIGINAL],
        &[],
    );
    pty.resize("40", "8");
    pty.expect_screen_at(
        SIZE,
        &["[UNCLASSIFIED] Connection failed", "Ctrl+P Palette"],
        &[],
    );
    pty.choose_action_at(SIZE, "Edit psql arguments");
    pty.expect_screen_at(
        SIZE,
        &[
            "Edit arguments",
            "Replace: 3601|",
            CORRECTION,
            "[Esc] Cancel",
        ],
        &["[Enter] Apply"],
    );
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &["Replace: 3601|", CORRECTION], &[]);
    pty.send(b"stop\r");
    pty.expect_screen_at(SIZE, &["Value: stop|", CORRECTION], &[]);
    pty.send(b"\x7f\x7f\x7f\x7f17");
    pty.expect_screen_at(SIZE, &["Value: 17|"], &[CORRECTION]);
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &["Argument updated"], &["Edit arguments"]);

    pty.resize("120", "32");
    pty.expect_screen(
        &[
            "SELECT 19 + 23 AS total;",
            REPAIRED,
            "could not reach 127.0.0.1",
        ],
        &[ORIGINAL],
    );
    pty.send(b"\x1a");
    pty.expect_screen(&["SELECT 19 + 23 AS total;", ORIGINAL], &[REPAIRED]);
    pty.quit_with_mouse(false);
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn compact_mouse_can_cancel_and_apply_an_in_place_catalogue_pattern_edit() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = r#"\dt   "qa"."old itme";"#;
    const ORIGINAL: &str = r#" 1 |\dt   "qa"."old itme";"#;
    const CHANGED: &str = r#" 1 |\dt   "qa"."old item";"#;
    const ORIGINAL_CARET: &str = "line 1, column 11";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), SQL);
    pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
    pty.send(b"\x1b[1;5H");
    pty.send(&b"\x1b[C".repeat(10));
    pty.expect_screen(&[ORIGINAL, ORIGINAL_CARET], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["[Menu]", &format!("|{ORIGINAL}")], &[]);
    pty.choose_action_at(SIZE, "Edit psql arguments");
    pty.expect_screen_at(
        SIZE,
        &[
            r"\dt pattern",
            r#"Replace: "qa"."old itme"|"#,
            "[Apply]",
            "[Cancel]",
        ],
        &[],
    );
    pty.send(b"\x1b[200~\xe2\x80\x8b\x1b[201~");
    let frame = pty.expect_screen_at(SIZE, &[r"Value: \u{200b}|", "[Cancel]", "[Apply]"], &[]);
    assert_eq!(
        cell_for(&frame, "[Apply]").1,
        cell_for(&frame, "[Cancel]").1
    );
    mouse_click(&mut pty, &frame, "[Cancel]");
    pty.expect_screen_at(
        SIZE,
        &[ORIGINAL],
        &["Edit arguments", r"\u{200b}", "[modified]"],
    );

    pty.choose_action_at(SIZE, "Edit psql arguments");
    pty.expect_screen_at(SIZE, &[r#"Replace: "qa"."old itme"|"#, r"\dt pattern"], &[]);
    pty.send(b"\x1b[H"); // Home collapses the initial selection to the start.
    pty.expect_screen_at(SIZE, &[r#"Value: |"qa"."old itme""#], &["Replace:"]);
    pty.send(b"\x1b[F"); // End reaches the far side of the closing quote.
    pty.expect_screen_at(SIZE, &[r#"Value: "qa"."old itme"|"#], &[]);
    pty.send(b"\x1b[D\x7f\x1b[De"); // Move inside the quotes and transpose the last two letters.
    let frame = pty.expect_screen_at(
        SIZE,
        &[r#"Value: "qa"."old ite|m""#, "[Apply]"],
        &[CHANGED, "Argument updated"],
    );
    mouse_click(&mut pty, &frame, "[Apply]");
    pty.expect_screen_at(
        SIZE,
        &[CHANGED, "Argument updated"],
        &["Edit arguments", ORIGINAL],
    );
    pty.resize("120", "32");
    pty.expect_screen(
        &[
            "[Palette]",
            CHANGED,
            "[modified]",
            "line 1, column 22",
            "could not reach 127.0.0.1",
        ],
        &[ORIGINAL],
    );
    pty.send(b"\x1a");
    pty.expect_screen(&[ORIGINAL, ORIGINAL_CARET], &[CHANGED]);
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn applying_a_local_display_argument_changes_the_grid_only_after_run() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), r"\?");
    pty.expect_screen(&[r" 1 |\? ", "Connection failed"], &[]);
    pty.send(b"\x12"); // Use local help as the retained grid on this offline connection.
    pty.expect_screen(
        &["Results  Completed", "types: available", r"\d [pattern]"],
        &["Row 1 of "],
    );
    pty.send(b"\x0b="); // New scratch tab; the retained result stays on screen.
    pty.expect_screen(&["buffer-2.sql", "types: available"], &[r" 1 |\? "]);
    pty.send(br"\x off");
    pty.expect_screen(&[r" 1 |\x off "], &[]);
    pty.choose_action("Edit psql arguments");
    pty.expect_screen(&[r"\x setting", "Replace: off|"], &[]);
    pty.send(b"on\r");
    pty.expect_screen(
        &[r" 1 |\x on ", "types: available", r"\d [pattern]"],
        &["Edit arguments", "Row 1 of "],
    );
    pty.send(b"\x12"); // Only explicit Run changes the presentation of the same result.
    pty.expect_screen_matching_at((120, 32), "the expanded help record after Run", |frame| {
        frame.contains("Row 1 of ")
            && frame.contains(r"\d [pattern]")
            && frame
                .lines()
                .any(|line| line.contains("Command") && line.contains(r"> \d"))
            && !frame.contains("types: available")
    });
    pty.quit();
    assert_eq!(fs::read(root.path().join("fixture.sql")).unwrap(), br"\?");
}

#[test]
fn remove_watch_keeps_caret_and_undoes_the_splice_before_typing() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), "SELECT (1 + 2) AS total;\n\\watch 3");
    pty.expect_screen(&[r" 1 |SELECT (1 + 2)", r"\watch 3"], &[]);
    pty.send(b"\x1b[1;5H");
    pty.send(&b"\x1b[C".repeat(7));
    pty.expect_screen(&["line 1, column 8"], &[]);
    pty.review_removal_for(r"\watch 3");
    pty.send(b"\r");
    pty.expect_screen(
        &["psql command removed", r" 1 |SELECT (1 + 2)"],
        &[r"\watch 3"],
    );

    // The caret remains before the opening parenthesis, so the marker is
    // inserted at the reviewed splice rather than at the end of the buffer.
    pty.send(b"X");
    pty.expect_screen(&[r" 1 |SELECT X(1 + 2)"], &[]);
    pty.send(b"\x1a");
    pty.expect_screen(&[r" 1 |SELECT (1 + 2)"], &[r"\watch 3"]);
    pty.send(b"\x1a");
    pty.expect_screen(
        &[r" 1 |SELECT (1 + 2)", r"\watch 3", "line 1, column 8"],
        &[],
    );
    pty.quit();
}

#[test]
fn narrow_wrapped_psql_review_blocks_enter_until_the_suffix_is_visible() {
    let root = TempDir::new().unwrap();
    let command = format!(r#"\dt "{}final-suffix""#, "quarterly_reporting_".repeat(12));
    let mut pty = Workbench::with_sql(root.path(), &command);
    pty.expect_screen(&["final-suffix\""], &[]);
    pty.choose_action("Remove psql command");
    pty.expect_screen(&[REMOVE_PREVIEW, r"Command  \dt ", "Remove command"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(
        (40, 8),
        &["Scroll to end to remove", "[Esc] Keep"],
        &["[Enter] Remove command"],
    );
    pty.send(b"\r");
    pty.expect_screen_at(
        (40, 8),
        &["Scroll to end to remove"],
        &["[Enter] Remove command"],
    );

    // End moves the review to its final wrapped line. The suffix and action
    // row then become visible and Enter is allowed to remove the directive.
    pty.send(b"\x1b[1;5F");
    pty.expect_screen_at(
        (40, 8),
        &["suffix\"", "[Enter] Remove command"],
        &["Scroll to end to remove"],
    );
    pty.send(b"\r");
    pty.expect_screen_at((40, 8), &["psql command remove"], &["Remove command"]);
    pty.resize("120", "32");
    pty.expect_screen(&["psql command removed"], &["final-suffix\""]);
    assert_eq!(
        fs::read_to_string(root.path().join("fixture.sql")).unwrap(),
        command
    );
    pty.send(b"\x1a");
    pty.expect_screen(&["final-suffix\""], &[]);
    pty.send(b"\x1b[1;5H");
    pty.expect_screen(&[r" 1 |\dt "], &[]);
    pty.quit();
}

#[test]
fn keyboard_only_compact_guided_edit_shows_the_stage_remove_and_keep_keys() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = \"ctrl+e\"\n";
    const SIZE: (usize, usize) = (40, 8);
    const EDITOR_WATCH: &str = r" 2 |\watch ";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    pty.resize("40", "8");
    // The workbench is ready for the first compact key after the editor has
    // been repainted at the left edge of the narrow frame.
    pty.expect_screen_matching_at(SIZE, "the compact editor at the left edge", |screen| {
        screen.contains("Connection failed")
            && screen.lines().any(|row| row.starts_with("| 1 |SELECT 1;"))
    });
    pty.choose_action_at(SIZE, "Prepare psql command");
    pty.expect_screen_at(
        SIZE,
        &[
            r"Append \watch to current tab",
            "[Enter] Stage",
            "Ctrl+E Close",
        ],
        &[],
    );
    pty.send(b"definitely-no-psql-command");
    pty.expect_screen_at(
        SIZE,
        &["No psql command matches that.", "Ctrl+E Close"],
        &["[Enter] Stage"],
    );
    pty.send(b"\x05");
    pty.expect_screen_at(
        SIZE,
        &["SELECT 1;"],
        &["Prepare psql command", EDITOR_WATCH],
    );

    pty.choose_action_at(SIZE, "Prepare psql command");
    pty.expect_screen_at(
        SIZE,
        &[r"Append \watch to current tab", "[Enter] Stage"],
        &[],
    );
    pty.send(b"\r");
    pty.expect_screen_at(
        SIZE,
        &["Watch added", EDITOR_WATCH],
        &["Prepare psql command"],
    );

    pty.choose_action_at(SIZE, "Remove psql command");
    pty.expect_screen_at(
        SIZE,
        &[
            "[Enter] Remove command",
            "[Ctrl+E] Keep",
            r"Command  \watch",
        ],
        &[],
    );
    pty.send(b"\x05");
    pty.expect_screen_at(SIZE, &[EDITOR_WATCH], &[REMOVE_PREVIEW]);

    pty.choose_action_at(SIZE, "Remove psql command");
    pty.expect_screen_at(SIZE, &["[Enter] Remove command"], &[]);
    pty.send(b"\r");
    pty.expect_screen_at(
        SIZE,
        &["psql command remove"],
        &[EDITOR_WATCH, REMOVE_PREVIEW],
    );

    // The short editor can show only the caret line. Verify the surrounding
    // SQL and undo once the editor has room for both lines.
    pty.resize("120", "32");
    pty.expect_screen(
        &["psql command removed", "Object tree unavailable until"],
        &[EDITOR_WATCH],
    );
    pty.send(b"\x1b[1;5H");
    pty.expect_screen(&[r" 1 |SELECT 1; "], &[EDITOR_WATCH]);
    pty.send(b"\x1a");
    pty.expect_screen(&["SELECT 1;", EDITOR_WATCH], &[REMOVE_PREVIEW]);
    pty.resize("40", "8");
    // The restored command is already visible in the wide frame. Wait for
    // it at the compact editor's left border before sending Ctrl+Q.
    pty.expect_screen_matching_at(SIZE, "the restored watch in the compact editor", |screen| {
        screen.lines().any(|row| row.starts_with(r"| 2 |\watch "))
            && !screen.contains(REMOVE_PREVIEW)
    });
    pty.quit_with_mouse(false);
}

#[test]
fn compact_remove_explains_a_plain_draft_and_reviews_a_real_watch() {
    const CONFIG: &str =
        "[ui]\ncompletion = false\nreduced-motion = true\n[keys]\ndismiss = \"ctrl+e\"\n";
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = r"SELECT '\watch' AS label;";
    const BLOCKED: &str = "No psql command to remove";
    const SEARCH: &str = "delete a command";
    const SEARCH_ROW: &str = "> delete a command|";
    const SHORTENED: &str = "> delete a comman|";
    const WATCH_ROW: &str = r" 2 |\watch ";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), SQL, CONFIG);
    pty.expect_screen(&["Connection failed", SQL], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["Connection failed", "| 1 |SELECT"], &[]);
    pty.send(b"\x10");
    pty.expect_screen_at(SIZE, &["Command palette"], &[]);
    pty.send(SEARCH.as_bytes());
    pty.expect_screen_at(SIZE, &[SEARCH_ROW, BLOCKED, REMOVE_PREVIEW], &["Choose"]);

    // A following edit to the filter proves Enter was handled inside the
    // palette. An unchanged screen alone could be from before the key reached it.
    pty.send(b"\r\x7f");
    pty.expect_screen_at(SIZE, &[SHORTENED, BLOCKED, REMOVE_PREVIEW], &["Choose"]);
    pty.send(b"d");
    let selected = pty.expect_screen_at(SIZE, &[SEARCH_ROW, BLOCKED, REMOVE_PREVIEW], &["Choose"]);
    assert!(
        selected.contains("Ctrl+E Close") || selected.contains("[Ctrl+E] Close"),
        "{selected}"
    );
    mouse_accept(&mut pty, &selected, REMOVE_PREVIEW);
    pty.send(b"\x7f");
    pty.expect_screen_at(SIZE, &[SHORTENED, BLOCKED, REMOVE_PREVIEW], &["Choose"]);
    pty.send(b"\x05");
    pty.expect_screen_at(SIZE, &[SQL], &["Command palette", BLOCKED]);

    pty.choose_action_at(SIZE, "Prepare psql command");
    pty.expect_screen_at(
        SIZE,
        &[r"Append \watch to current tab", "[Enter] Stage"],
        &[],
    );
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &["Watch added", WATCH_ROW], &[BLOCKED]);

    pty.send(b"\x10");
    pty.expect_screen_at(SIZE, &["Command palette"], &[]);
    pty.send(SEARCH.as_bytes());
    let ready = pty.expect_screen_at(SIZE, &[SEARCH_ROW, REMOVE_PREVIEW, "Choose"], &[BLOCKED]);
    mouse_accept(&mut pty, &ready, REMOVE_PREVIEW);
    pty.expect_screen_at(
        SIZE,
        &[
            r"Command  \watch",
            "[Enter] Remove command",
            "[Ctrl+E] Keep",
        ],
        &[],
    );
    pty.send(b"\x05");
    pty.expect_screen_at(SIZE, &[WATCH_ROW], &[REMOVE_PREVIEW]);
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn compact_remove_refuses_two_live_watches_on_the_same_line() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT 1;\n\\watch \\watch 5;";
    const ORIGINAL: &[&str] = &[" 1 |SELECT 1;", r" 2 |\watch \watch 5;", "line 1, column 8"];
    const BLOCKED: &str = r"Repeated \watch. Edit the line.";
    const FILTERED: &str = "> delete a command|";
    const SHORTENED: &str = "> delete a comman|";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        SQL,
        "[ui]\ncompletion = false\nreduced-motion = true\n",
    );
    pty.expect_screen(&["Connection failed", r" 2 |\watch \watch 5;"], &[]);
    pty.send(b"\x1b[1;5H"); // Ctrl+Home, then place the caret in the companion SQL.
    pty.send(&b"\x1b[C".repeat(7));
    pty.expect_screen(ORIGINAL, &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["[Menu]", "| 1 |SELECT 1;"], &[]);

    pty.send(b"\x10");
    pty.expect_screen_at(SIZE, &["Command palette"], &[]);
    pty.send(b"delete a command");
    let selected = pty.expect_screen_at(SIZE, &[FILTERED, REMOVE_PREVIEW], &[]);
    assert!(
        selected.contains(BLOCKED) && selected.contains("[Close]") && !selected.contains("Choose"),
        "{selected}"
    );

    // The changed filter proves each activation was handled without opening a review.
    pty.send(b"\r\x7f");
    pty.expect_screen_at(SIZE, &[SHORTENED, BLOCKED, REMOVE_PREVIEW], &["Choose"]);
    pty.send(b"d");
    let selected = pty.expect_screen_at(SIZE, &[FILTERED, BLOCKED, REMOVE_PREVIEW], &["Choose"]);
    mouse_accept(&mut pty, &selected, REMOVE_PREVIEW);
    pty.send(b"\x7f");
    let selected = pty.expect_screen_at(
        SIZE,
        &[SHORTENED, BLOCKED, REMOVE_PREVIEW, "[Close]"],
        &["Choose"],
    );
    mouse_click(&mut pty, &selected, "[Close]");
    pty.expect_screen_at(SIZE, &["[Menu]", "| 1 |SELECT 1;"], &["Command palette"]);

    pty.send(b"\x10");
    pty.expect_screen_at(SIZE, &["Command palette"], &[]);
    pty.send(b"Edit psql arguments");
    pty.expect_screen_at(
        SIZE,
        &["> Edit psql arguments|", BLOCKED, "[Close]"],
        &["Choose"],
    );
    pty.send(b"\r\x7f");
    let selected = pty.expect_screen_at(
        SIZE,
        &["> Edit psql argument|", BLOCKED, "[Close]"],
        &["Choose"],
    );
    mouse_click(&mut pty, &selected, "[Close]");
    pty.expect_screen_at(SIZE, &["[Menu]", "| 1 |SELECT 1;"], &["Command palette"]);

    pty.resize("120", "32");
    pty.expect_screen(ORIGINAL, &["Command palette", "[modified]"]);
    let snippets = root.path().join("config/snippets");
    assert_eq!(
        capture_sql_in_snippet(&mut pty, &snippets, 1, ORIGINAL),
        SQL
    );
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn compact_remove_reviews_and_undoes_an_invalid_watch() {
    const SIZE: (usize, usize) = (40, 8);
    const SQL: &str = "SELECT '\\watch' AS label;\r\n\\watch   3601;\r\n";
    const COMPANION: &str = r"SELECT '\watch' AS label;";
    const DIRECTIVE: &str = r"\watch   3601;";
    const REVIEW: &[&str] = &[
        r"Command  \watch   3601;",
        "[Enter] Remove command",
        "[Esc] Keep",
    ];
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        SQL,
        "[ui]\ncompletion = false\nmouse = false\nreduced-motion = true\n",
    );
    pty.expect_screen(&["Connection failed", COMPANION, DIRECTIVE], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["Ctrl+P Palette", "Editor  line 3"], &[]);

    pty.choose_action_at(SIZE, "Remove psql command");
    pty.expect_screen_at(SIZE, REVIEW, &["No psql command to remove"]);
    pty.send(b"\x1b");
    pty.expect_screen_at(SIZE, &["Ctrl+P Palette", "Editor  line 3"], &REVIEW[..1]);
    pty.choose_action_at(SIZE, "Remove psql command");
    pty.expect_screen_at(SIZE, REVIEW, &[]);
    pty.send(b"\r");
    pty.expect_screen_at(SIZE, &["psql command remove"], &[DIRECTIVE]);

    pty.resize("120", "32");
    pty.expect_screen(&[COMPANION, "could not reach 127.0.0.1"], &[DIRECTIVE]);
    pty.send(b"\x1a");
    pty.expect_screen(&[COMPANION, DIRECTIVE], &[]);
    pty.quit_with_mouse(false);
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        SQL.as_bytes()
    );
}

#[test]
fn keyboard_only_compact_prepare_keeps_its_configured_close_available() {
    const SIZE: (usize, usize) = (40, 8);
    const ORIGINAL: &str = "SELECT 1;";
    const DRAFT: &str = "/* draft */ SELECT 1;";
    const DRAFT_ROW: &str = "| 1 |/* draft */ SELECT 1;";

    for (dismiss, close, close_input) in [
        (
            r#"["ctrl+alt+shift+backspace", "ctrl+e"]"#,
            "Ctrl+E Close",
            b"\x05".as_slice(),
        ),
        (
            r#""ctrl+alt+shift+page-down""#,
            "[Ctrl+Alt+Shift+PageDown] Close",
            b"\x1b[6;8~".as_slice(),
        ),
    ] {
        let config =
            format!("[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = {dismiss}\n");
        let root = TempDir::new().unwrap();
        let mut pty = Workbench::with_sql_and_config(root.path(), ORIGINAL, &config);
        pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
        pty.send(b"\x1b[1;5H"); // Ctrl+Home
        pty.send(b"/* draft */ ");
        pty.expect_screen(&[DRAFT, "line 1, column 13"], &[]);
        pty.resize("40", "8");
        pty.expect_screen_at(SIZE, &[DRAFT_ROW], &[]);

        pty.choose_action_at(SIZE, "Prepare psql command");
        pty.expect_screen_at(SIZE, &["Prepare psql command", "[Enter] Stage", close], &[]);
        pty.send(b"definitely-no-psql-command");
        pty.expect_screen_at(
            SIZE,
            &["No psql command matches that.", close],
            &["[Enter] Stage"],
        );
        pty.send(close_input);
        pty.expect_screen_at(
            SIZE,
            &[DRAFT_ROW, "line 1, column 13"],
            &["Prepare psql command", "[Enter] Stage", close],
        );
        pty.quit_with_mouse(false);
    }
}

#[test]
fn compact_empty_pickers_keep_typing_in_the_filter_until_a_match_returns() {
    const SIZE: (usize, usize) = (40, 8);
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n";
    const DRAFT: &str = "/* draft */ SELECT 1;";
    const DRAFT_ROW: &str = "| 1 |/* draft */ SELECT 1;";
    const CARET: &str = "line 1, column 13";
    const SAVED: &str = "SELECT 42 AS report_data;";

    for (title, filter, matched, empty, unavailable) in [
        (
            "Prepare psql command",
            "timing",
            r"New scratch tab: \timing",
            "No psql command matches that.",
            "[Enter] Stage",
        ),
        (
            "Saved queries",
            "report",
            "ops/report",
            "No saved query matches that.",
            "Enter opens it",
        ),
        (
            "Remove saved query",
            "report",
            "ops/report",
            "No saved query matches that.",
            "Choose a file to review",
        ),
    ] {
        let root = TempDir::new().unwrap();
        let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
        let collection = root.path().join("config/queries/ops");
        fs::create_dir_all(&collection).unwrap();
        let saved = collection.join("report.sql");
        fs::write(&saved, SAVED).unwrap();
        pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
        pty.send(b"\x1b[1;5H/* draft */ "); // Ctrl+Home, then insert the draft prefix
        pty.expect_screen(&[DRAFT, CARET], &[]);
        pty.resize("40", "8");
        pty.expect_screen_at(SIZE, &[DRAFT_ROW, CARET], &[]);

        if title == "Saved queries" {
            pty.send(b"\x0bo"); // Ctrl+K then o opens the saved-query picker
        } else {
            pty.choose_action_at(SIZE, title);
        }
        pty.expect_screen_at(SIZE, &[title], &[]);
        pty.send(filter.as_bytes());
        pty.expect_screen_at(SIZE, &[title, filter, matched], &[]);
        pty.send(b"zz");
        let typo = format!("{filter}zz");
        pty.expect_screen_at(SIZE, &[title, &typo, "0 matches", empty], &[unavailable]);
        // The recovered match acknowledges all three keys in input order.
        pty.send(b"\r\x7f\x7f");
        pty.expect_screen_at(SIZE, &[title, filter, matched], &[empty, &typo]);
        pty.send(b"\r");

        if title == "Remove saved query" {
            pty.expect_screen_at(
                SIZE,
                &["Selected file  ops/report.sql", "[Enter] Keep"],
                &[],
            );
            pty.send(b"\r");
        } else {
            let opened = if title == "Saved queries" {
                SAVED
            } else {
                r"\timing"
            };
            pty.expect_screen_at(SIZE, &[&format!("| 1 |{opened}")], &[title, DRAFT_ROW]);
            pty.resize("120", "32");
            pty.expect_screen(&["buffer-2.sql", opened], &[DRAFT]);
            pty.send(b"\x0b{"); // Ctrl+K then { returns to the draft
            pty.expect_screen(&[DRAFT, CARET], &[opened]);
            pty.resize("40", "8");
        }
        pty.expect_screen_at(
            SIZE,
            &[DRAFT_ROW, CARET],
            &[title, "Review saved query removal"],
        );
        assert_eq!(fs::read(&saved).unwrap(), SAVED.as_bytes());
        assert!(!collection.join("report.sql.removed").try_exists().unwrap());
        pty.quit_with_mouse(false);
    }
}

#[test]
fn keyboard_only_compact_palette_entry_uses_the_configured_binding() {
    const CONFIG: &str =
        "[ui]\ncompletion = false\nmouse = false\n[keys]\nopen-palette = \"ctrl+e\"\n";
    const SIZE: (usize, usize) = (40, 8);
    const EDITOR: &str = "| 1 |SELECT 1;";
    const HINT: &str = "Ctrl+E Palette";
    const HEADER_CONTROLS: &[&str] = &["[Menu]", "[Palette]", "Ctrl+P"];

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["Connection failed", EDITOR, HINT], HEADER_CONTROLS);
    pty.send(b"\x05");
    pty.expect_screen_at(SIZE, &["Command palette"], &[HINT]);
    pty.send(b"\x1b");
    pty.expect_screen_at(SIZE, &[EDITOR, HINT], &["Command palette"]);
    pty.quit_with_mouse(false);
}

#[test]
fn keyboard_only_compact_commands_preserve_the_rails_and_remapped_close() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = \"ctrl+e\"\n";
    const SIZE: (usize, usize) = (40, 8);
    const EDITOR: &str = "| 1 |SELECT 1;";
    const IDLE: &str = "Ctrl+P Palette";
    const CLOSE: &str = "Ctrl+E Close";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(SIZE, &["Connection failed", EDITOR, IDLE], &["[Menu]"]);

    pty.send(b"\x10");
    let opened = pty.expect_screen_at(
        SIZE,
        &["Command palette", "Type to filter", "[Enter] Choose", CLOSE],
        &[
            IDLE,
            "[Close]",
            "[Ctrl+E] Close",
            "Esc closes",
            "Esc to cancel",
        ],
    );
    assert!(
        opened.lines().next().unwrap().contains("Connection failed"),
        "{opened}"
    );
    let footer = opened.lines().last().unwrap();
    assert!(
        footer.contains("Connection failed")
            && !footer.contains("Ready")
            && !footer.contains("Autocommit")
            && footer.contains(CLOSE),
        "{opened}"
    );

    pty.send(b"prepare");
    let filtered = pty.expect_screen_at(
        SIZE,
        &["prepare", "Prepare psql command", "[Enter] Choose", CLOSE],
        &[EDITOR],
    );
    assert!(
        filtered.lines().last().unwrap().contains(CLOSE),
        "{filtered}"
    );
    pty.send(b"\x05");
    pty.expect_screen_at(SIZE, &[EDITOR, IDLE], &["Command palette", CLOSE]);
    pty.quit_with_mouse(false);
}

#[test]
fn explicit_completion_replaces_only_the_psql_head_and_undo_restores_it() {
    const ORIGINAL: &str = r"\dta public.*;";
    const EDITOR_ORIGINAL: &str = r" 1 |\dta public.*;";
    const EDITOR_COMPLETED: &str = r" 1 |\dt public.*;";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), ORIGINAL);
    pty.expect_screen(&["Connection failed", EDITOR_ORIGINAL], &[]);

    // Place the caret after the command prefix, then use the documented
    // Ctrl+K release and Space chord. The explicit request works while the
    // automatic schema completion preference remains disabled.
    pty.send(b"\x1b[1;5H\x1b[C\x1b[C\x1b[C");
    pty.expect_screen(&[EDITOR_ORIGINAL, "line 1, column 4"], &[]);
    pty.send(b"\x0b");
    pty.expect_screen(&["Ctrl+K then"], &[]);
    pty.send(b" ");
    let popup = pty.expect_screen(&["Complete", "psql commands", r"\dt", "Accept"], &["ADD"]);
    assert!(
        popup.contains(r"\dta"),
        "original command remains visible: {popup}"
    );

    // The command candidate replaces the whole head, preserving its pattern
    // and semicolon. A single editor Undo restores the complete draft.
    pty.send(b"\r");
    pty.expect_screen(&[EDITOR_COMPLETED, "line 1, column 4"], &[]);
    pty.send(b"\x1a");
    pty.expect_screen(&[EDITOR_ORIGINAL, "line 1, column 4"], &[]);
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );

    // At a compact terminal, a lone backslash still opens the psql command
    // list through the same explicit editor chord. The gutter and pane cue
    // prove the 40x8 frame has painted before the keyboard input.
    let root = TempDir::new().unwrap();
    let config = "[ui]\ncompletion = false\nmouse = false\n";
    let mut pty = Workbench::with_sql_and_config(root.path(), "\\", config);
    pty.expect_screen(&["Connection failed", r" 1 |\"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at((40, 8), &[r"| 1 |\", "Ctrl+P Palette"], &[]);
    pty.send(b"\x0b");
    pty.expect_screen_at((40, 8), &["Ctrl+K then"], &[]);
    pty.send(b" ");
    pty.expect_screen_at(
        (40, 8),
        &["Complete", "psql commands", r"\d", "Accept"],
        &["ADD"],
    );
    pty.send(b"\r");
    pty.expect_screen_at((40, 8), &[r"| 1 |\d"], &["Complete", r"\ADD"]);
    pty.send(b"\x1a");
    pty.expect_screen_at((40, 8), &[r"| 1 |\"], &[r"\d"]);
    pty.resize("120", "32");
    pty.expect_screen(
        &[
            r" 1 |\",
            "Object tree unavailable until",
            "line 1, column 2",
        ],
        &["Complete", r"\d"],
    );
    pty.quit_with_mouse(false);
    assert_eq!(fs::read(root.path().join("fixture.sql")).unwrap(), b"\\");
}

#[test]
fn redacted_saved_query_and_snippet_reviews_cannot_move_files() {
    const NAME: &str = "password=redaction-fixture";
    const HIDDEN_FILENAME: &str = "Filename hidden by redaction.";
    const HIDDEN_DETAILS: &[&str] = &[NAME, "Move ", "[Enter] Move", ".removed", "Rename it back"];
    const STORED: &[u8] = b"SELECT 7 AS private_fixture;\r\n";
    const SIZE: (usize, usize) = (40, 8);
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    let queries = root.path().join("config/queries");
    let snippets = root.path().join("config/snippets");
    fs::create_dir_all(&queries).unwrap();
    fs::create_dir_all(&snippets).unwrap();
    let saved = queries.join(format!("{NAME}.sql"));
    let saved_recovery = queries.join(format!("{NAME}.sql.removed"));
    let snippet = snippets.join(format!("{NAME}.sql"));
    let snippet_recovery = snippets.join(format!("{NAME}.sql.removed"));
    fs::write(&saved, STORED).unwrap();
    fs::write(&snippet, STORED).unwrap();

    pty.expect_screen(&["Connection failed", "| 1 |SELECT 1;"], &[]);
    pty.choose_action("Remove saved query");
    pty.expect_screen(
        &["Choose a file to review", "SELECT 7 AS private_fixture"],
        &[NAME],
    );
    pty.send(b"\r");
    // Observe the review before asking the terminal to resize. Enter and a
    // resize can otherwise arrive in either order.
    pty.expect_screen(
        &["Review saved query removal", HIDDEN_FILENAME, "Enter Keep"],
        HIDDEN_DETAILS,
    );
    pty.resize("40", "8");
    pty.expect_screen_at(
        SIZE,
        &[
            "Review saved query removal",
            HIDDEN_FILENAME,
            "[Enter] Keep",
            "[Esc] Close",
        ],
        HIDDEN_DETAILS,
    );
    pty.send(b"\x1b[B\r");
    pty.expect_screen_at(
        SIZE,
        &["SELECT 1;"],
        &[
            HIDDEN_FILENAME,
            "Review saved query removal",
            "Choose a file to review",
            NAME,
            "Move ",
            ".removed",
        ],
    );
    assert_eq!(fs::read(&saved).unwrap(), STORED);
    assert!(!saved_recovery.exists());

    pty.resize("120", "32");
    pty.expect_screen(
        &["SELECT 1;", "Object tree unavailable until"],
        &["Review saved query removal"],
    );
    pty.choose_action("Snippet library");
    pty.expect_screen(&["SQL SNIPPET & SCRATCHPAD LIBRARY"], &[]);
    pty.send(b"\t\t\t\t");
    pty.expect_screen(&["private_fixture"], &[NAME]);
    let expect_wide_snippet_review = |pty: &mut Workbench| {
        pty.expect_screen(
            &["Review snippet removal", HIDDEN_FILENAME, "[Esc] Keep"],
            HIDDEN_DETAILS,
        );
    };
    pty.send(b"d");
    expect_wide_snippet_review(&mut pty);
    pty.resize("40", "8");
    pty.expect_screen_at(
        SIZE,
        &[
            "+ Review snippet removal ==============+",
            HIDDEN_FILENAME,
            "[Esc] Keep",
        ],
        HIDDEN_DETAILS,
    );
    // Attempt Move and then Keep at the painted compact size.
    pty.send(b"\r\x1b");
    pty.expect_screen_at(
        SIZE,
        &["Snippet kept", "SQL SNIPPET"],
        &[
            "Review snippet removal",
            HIDDEN_FILENAME,
            NAME,
            "Move ",
            ".removed",
            "Rename it back",
        ],
    );
    assert_eq!(fs::read(&saved).unwrap(), STORED);
    assert_eq!(fs::read(&snippet).unwrap(), STORED);
    assert!(!saved_recovery.exists());
    assert!(!snippet_recovery.exists());

    let expect_wide_library_after_keep = |pty: &mut Workbench| {
        pty.expect_screen_matching_at(
            (120, 32),
            "the painted wide snippet library after Keep",
            |screen| {
                screen.lines().any(|row| {
                    row.contains("SQL SNIPPET & SCRATCHPAD LIBRARY")
                        && row.matches('=').count() > 24
                }) && screen.contains("Snippet kept")
                    && !screen.contains("Review snippet removal")
            },
        );
    };
    pty.resize("120", "32");
    expect_wide_library_after_keep(&mut pty);

    pty.send(b"d");
    expect_wide_snippet_review(&mut pty);
    pty.send(b"\x1b");
    expect_wide_library_after_keep(&mut pty);
    assert_eq!(fs::read(&saved).unwrap(), STORED);
    assert_eq!(fs::read(&snippet).unwrap(), STORED);
    assert!(!saved_recovery.exists());
    assert!(!snippet_recovery.exists());

    pty.send(b"n");
    pty.expect_screen(
        &[
            "SELECT 7 AS private_fixture",
            "password=[redacted]",
            "Object tree unavailable until",
        ],
        &["SQL SNIPPET & SCRATCHPAD LIBRARY", NAME],
    );
    pty.quit_with_mouse(false);
    assert_eq!(fs::read(&saved).unwrap(), STORED);
    assert_eq!(fs::read(&snippet).unwrap(), STORED);
}

#[test]
fn compact_saved_query_review_shows_its_remapped_dismissal_and_actions() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = \"ctrl+e\"\n";
    const COMPACT: (usize, usize) = (40, 8);
    const WIDE_SHORT: (usize, usize) = (80, 8);
    const CLOSE: &str = "[Ctrl+E] Close";
    const TARGET: &str = "Selected file  report.sql.sql";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    let queries = root.path().join("config/queries");
    fs::create_dir_all(&queries).unwrap();
    let selected = queries.join("report.sql.sql");
    let recovery = queries.join("report.sql.sql.removed");
    let selected_bytes = b"SELECT 2 AS second_report;\r\n";
    fs::write(&selected, selected_bytes).unwrap();

    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    pty.find_saved_query("report.sql.sql", "SELECT 2 AS second_report");
    pty.review_saved_query("report.sql.sql");
    pty.resize("40", "8");
    pty.expect_screen_at(COMPACT, &[TARGET, "[Enter] Keep", CLOSE], &["[Enter] Move"]);

    pty.send(b"\x1b[B");
    pty.expect_screen_at(COMPACT, &[TARGET, "[Enter] Move", CLOSE], &["[Enter] Keep"]);
    pty.resize("80", "8");
    // The right-hand preview is unique to the new 80-column frame.
    pty.expect_screen_at(
        WIDE_SHORT,
        &[TARGET, "Remove report.sql.sql", "[Enter] Move", CLOSE],
        &["[Enter] Keep"],
    );
    pty.send(b"\x05");
    pty.expect_screen_at(WIDE_SHORT, &["SELECT 1;"], &["Review saved query removal"]);
    assert_eq!(fs::read(&selected).unwrap(), selected_bytes);
    assert!(!recovery.try_exists().unwrap());
    pty.quit_with_mouse(false);
}

#[test]
fn wrapped_saved_query_review_waits_for_the_exact_target_and_move_key() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = \"ctrl+e\"\n";
    const COMPACT: (usize, usize) = (40, 8);
    const WIDE_SHORT: (usize, usize) = (80, 8);
    const CLOSE: &str = "[Ctrl+E] Close";
    const HIDDEN_TARGET: &str = "Resize to see the full filename";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    let queries = root.path().join("config/queries");
    fs::create_dir_all(&queries).unwrap();
    let filename = format!(
        "annual_register_{}closing_balance.SQL",
        "accounting_".repeat(10)
    );
    let selected = queries.join(&filename);
    let recovery = queries.join(format!("{filename}.removed"));
    let selected_bytes = b"SELECT 2 AS reviewed_report;\r\n";
    fs::write(&selected, selected_bytes).unwrap();

    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    pty.choose_action("Remove saved query");
    pty.expect_screen(&["Choose a file to review"], &[]);
    pty.send(b"annual_register_");
    pty.expect_screen(
        &[
            "Query:",
            "closing_balance.SQL",
            "SELECT 2 AS reviewed_report",
        ],
        &[],
    );
    pty.send(b"\r");
    pty.expect_screen(
        &[
            "Review saved query removal",
            "Selected file  annual_register_",
        ],
        &[],
    );

    pty.resize("40", "8");
    pty.expect_screen_at(COMPACT, &[HIDDEN_TARGET, CLOSE, "[Enter] Keep"], &[]);
    pty.send(b"\x1b[B");
    pty.expect_screen_at(
        COMPACT,
        &[HIDDEN_TARGET, CLOSE],
        &["[Enter] Keep", "[Enter] Move"],
    );
    // The following Up must restore Keep in this same compact review.
    // That acknowledges the preceding refused Enter before the resize.
    pty.send(b"\r\x1b[A");
    pty.expect_screen_at(COMPACT, &[HIDDEN_TARGET, CLOSE, "[Enter] Keep"], &[]);
    assert_eq!(fs::read(&selected).unwrap(), selected_bytes);
    assert!(!recovery.try_exists().unwrap());
    pty.send(b"\x1b[B");
    pty.expect_screen_at(
        COMPACT,
        &[HIDDEN_TARGET, CLOSE],
        &["[Enter] Keep", "[Enter] Move"],
    );

    pty.resize("80", "8");
    let visible = pty.expect_screen_at(
        WIDE_SHORT,
        &[
            "Selected file  annual_register_",
            "[Enter] Move to .removed",
            CLOSE,
        ],
        &[HIDDEN_TARGET],
    );
    // Rejoin the three exact path rows in the painted ASCII review.
    let border = visible.lines().next().unwrap();
    let left = border.find("+ Review saved query removal").unwrap();
    let right = border.rfind('+').unwrap();
    let reviewed: String = visible
        .lines()
        .skip_while(|line| !line.contains("Selected file  annual_register_"))
        .take(3)
        .map(|line| line[left + 1..right].trim())
        .collect();
    assert_eq!(reviewed, format!("Selected file  {filename}"));
    pty.send(b"\r");
    pty.expect_screen_at(
        WIDE_SHORT,
        &["Saved query moved"],
        &["Review saved query removal"],
    );
    assert!(!selected.try_exists().unwrap());
    assert_eq!(fs::read(&recovery).unwrap(), selected_bytes);
    pty.quit_with_mouse(false);
}

#[test]
fn halfwidth_saved_query_removal_requires_the_full_filename() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n";
    const COMPACT: (usize, usize) = (40, 8);
    const REVIEW: &str = "Review saved query removal";
    const HIDDEN: &str = "Resize to see the full filename";
    const CLOSE: &str = "[Esc] Close";
    const MOVE: &str = "[Enter] Move";
    const SUFFIX: &str = "_west.sql";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), "SELECT 1;", CONFIG);
    let stem = "\u{ff76}\u{ff9e}".repeat(18);
    let collection = root.path().join("config/queries").join(&stem);
    fs::create_dir_all(&collection).unwrap();
    let filename = format!("{stem}{SUFFIX}");
    let source = collection.join(&filename);
    let recovery = collection.join(format!("{filename}.removed"));
    let original = b"SELECT 2 AS halfwidth_review;\r\n";
    fs::write(&source, original).unwrap();

    pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
    pty.choose_action("Remove saved query");
    pty.expect_screen(
        &[
            "Choose a file to review",
            "1 match",
            "Query:",
            "SELECT 2 AS halfwidth_review",
        ],
        &[],
    );
    pty.send(b"\r");
    pty.expect_screen(&[REVIEW, "Selected file  "], &[]);

    pty.resize("40", "8");
    pty.expect_screen_at(COMPACT, &[REVIEW, HIDDEN, CLOSE, "[Enter] Keep"], &[MOVE]);
    pty.send(b"\x1b[B");
    pty.expect_screen_at(COMPACT, &[REVIEW, HIDDEN, CLOSE], &["[Enter] Keep", MOVE]);
    // A subsequent Up repaint confirms that the refused Enter was handled.
    pty.send(b"\r\x1b[A");
    pty.expect_screen_at(COMPACT, &[REVIEW, HIDDEN, CLOSE, "[Enter] Keep"], &[MOVE]);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!recovery.try_exists().unwrap());
    pty.send(b"\x1b[B");
    pty.expect_screen_at(COMPACT, &[REVIEW, HIDDEN, CLOSE], &["[Enter] Keep", MOVE]);

    pty.resize("120", "32");
    let visible = pty.expect_screen(&[REVIEW, "Selected file  ", "Move "], &[HIDDEN]);
    let title = visible.lines().find(|line| line.contains(REVIEW)).unwrap();
    let left = title.find("+ Review saved query removal").unwrap();
    let right = left + 1 + title[left + 1..].find('+').unwrap();
    // The suffix can straddle two review rows. Check the ASCII characters in
    // the target area, independent of how the screen replay represents katakana.
    let target: String = visible
        .lines()
        .skip_while(|line| !line.contains("Selected file  "))
        .take_while(|line| !line.contains("Keep "))
        .flat_map(|line| line.chars().skip(left + 1).take(right - left - 1))
        .filter(char::is_ascii_graphic)
        .collect();
    assert!(
        target.ends_with(SUFFIX),
        "reviewed suffix is missing: {visible}"
    );

    pty.send(b"\r");
    pty.expect_screen(&["Saved query moved to"], &[REVIEW]);
    assert!(!source.try_exists().unwrap());
    assert_eq!(fs::read(&recovery).unwrap(), original);
    pty.quit_with_mouse(false);
}

#[test]
fn compact_saved_query_review_responds_to_clicking_close() {
    const COMPACT: (usize, usize) = (40, 8);
    const CLOSE: &str = "[Esc] Close";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        "SELECT 1;",
        "[ui]\ncompletion = false\nmouse = true\n",
    );
    let queries = root.path().join("config/queries");
    fs::create_dir_all(&queries).unwrap();
    let selected = queries.join("report.sql.sql");
    let recovery = queries.join("report.sql.sql.removed");
    let selected_bytes = b"SELECT 2 AS second_report;\r\n";
    fs::write(&selected, selected_bytes).unwrap();

    pty.expect_screen(&["SELECT 1;"], &[]);
    pty.find_saved_query("report.sql.sql", "SELECT 2 AS second_report");
    pty.review_saved_query("report.sql.sql");
    pty.resize("40", "8");
    let review = pty.expect_screen_at(
        COMPACT,
        &[
            "Review saved query removal",
            "Selected file  report.sql.sql",
            CLOSE,
        ],
        &[],
    );
    mouse_click(&mut pty, &review, CLOSE);
    pty.expect_screen_at(COMPACT, &["SELECT 1;"], &["Review saved query removal"]);
    assert_eq!(fs::read(&selected).unwrap(), selected_bytes);
    assert!(!recovery.try_exists().unwrap());
    pty.quit();
}

#[test]
fn compact_saved_query_picker_distinguishes_names_before_opening() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n";
    const COMPACT: (usize, usize) = (40, 8);
    const ORIGINAL: &str = "SELECT 1 AS draft;";
    const DRAFT: &str = "/* draft */ SELECT 1 AS draft;";
    const EAST: &str = "ops/monthly_reconciliation_east";
    const WEST: &str = "ops/monthly_reconciliation_west";
    const EAST_SQL: &str = "SELECT 2 AS east_query;";
    const WEST_SQL: &str = "SELECT 3 AS west_query;";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), ORIGINAL, CONFIG);
    let queries = root.path().join("config/queries");
    fs::create_dir_all(queries.join("ops")).unwrap();
    fs::write(queries.join(format!("{WEST}.sql")), WEST_SQL).unwrap();
    fs::write(queries.join(format!("{EAST}.sql")), EAST_SQL).unwrap();

    pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
    pty.send(b"\x1b[1;5H"); // Ctrl+Home
    pty.send(b"/* draft */ ");
    pty.expect_screen(&[DRAFT, "line 1, column 13"], &[]);
    pty.resize("40", "8");
    // The compact editor's left edge confirms that resize has been painted.
    pty.expect_screen_at(COMPACT, &["| 1 |/* draft */ SELECT 1 AS draft;"], &[]);

    pty.send(b"\x0bo"); // Ctrl+K then o, open a saved query
    pty.expect_screen_at(COMPACT, &["Saved queries", "2 matches"], &[]);
    let picker = pty.expect_screen_at(
        COMPACT,
        &["Saved queries  Enter opens it", EAST, WEST, "Esc Close"],
        &["Enter opens it,"],
    );
    let (_, east_row) = cell_for(&picker, EAST);
    let (_, west_row) = cell_for(&picker, WEST);
    assert_eq!(west_row, east_row + 1, "{picker}");

    // The unfiltered list starts on its first row. Send Down and Enter in
    // input order since the selection style need not change the ASCII text.
    pty.send(b"\x1b[B\r");
    pty.expect_screen_at(
        COMPACT,
        &["| 1 |SELECT 3 AS west_query;"],
        &["Saved queries", EAST_SQL, DRAFT],
    );
    pty.resize("120", "32");
    pty.expect_screen(&["buffer-2.sql", WEST_SQL], &[EAST_SQL]);
    pty.send(b"\x0b{"); // Ctrl+K then {, previous buffer
    pty.expect_screen(&[DRAFT, "line 1, column 13"], &[WEST_SQL, EAST_SQL]);
    pty.quit_with_mouse(false);
}

#[test]
fn saved_query_open_refuses_changed_preview_and_loads_a_fresh_listing() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\nreduced-motion = true\n";
    const COMPACT: (usize, usize) = (40, 8);
    const ORIGINAL: &str = "SELECT 1 AS draft;";
    const DRAFT: &str = "/* draft */ SELECT 1 AS draft;";
    const DRAFT_ROW: &str = "| 1 |/* draft */ SELECT 1 AS draft;";
    const CARET: &str = "line 1, column 13";
    const OLD_SQL: &str = "SELECT 7 AS old_review;";
    const NEW_SQL: &str = "SELECT 8 AS new_review;";
    const NAME: &str = "ops/reviewed";
    const PREVIEW: &str = "Query: ops/reviewed";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), ORIGINAL, CONFIG);
    let collection = root.path().join("config/queries/ops");
    fs::create_dir_all(&collection).unwrap();
    let saved = collection.join("reviewed.sql");
    fs::write(&saved, format!("{OLD_SQL}\r\n")).unwrap();

    pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
    pty.send(b"\x1b[1;5H/* draft */ "); // Ctrl+Home, then edit the original file-backed draft.
    pty.expect_screen(&[DRAFT, CARET, "[modified]"], &[]);
    pty.send(b"\x0bo"); // Ctrl+K then o, open the saved-query list.
    pty.expect_screen(&["Saved queries", NAME], &[]);
    pty.send(NAME.as_bytes());
    pty.expect_screen(
        &["Saved queries", "> ops/reviewed|", PREVIEW, OLD_SQL],
        &[NEW_SQL],
    );

    let replacement = format!("{NEW_SQL}\r\n");
    replace_fixture_preserving_metadata(&saved, replacement.as_bytes());
    pty.resize("40", "8");
    // The complete compact frame still offers the same name, now without SQL
    // preview. A previous wide frame cannot satisfy the compact title and row.
    pty.expect_screen_at(
        COMPACT,
        &[
            "Saved queries  Enter opens it",
            "> ops/reviewed|",
            "1 match",
            "Esc Close",
        ],
        &[PREVIEW, NEW_SQL],
    );
    pty.send(b"\r");
    pty.expect_screen_at(
        COMPACT,
        &["File changed. Reopen.", DRAFT_ROW, CARET],
        &["Saved queries", OLD_SQL, NEW_SQL],
    );
    assert_eq!(fs::read(&saved).unwrap(), replacement.as_bytes());
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );

    pty.resize("120", "32");
    pty.expect_screen(
        &["could not reach 127.0.0.1", DRAFT, CARET, "[modified]"],
        &["buffer-2.sql"],
    );
    pty.send(b"\x0bo");
    pty.expect_screen(&["Saved queries", NAME], &[]);
    pty.send(NAME.as_bytes());
    pty.expect_screen(
        &["Saved queries", "> ops/reviewed|", PREVIEW, NEW_SQL],
        &[OLD_SQL],
    );
    pty.send(b"\r");
    pty.expect_screen(
        &["buffer-2.sql", &format!(" 1 |{NEW_SQL}")],
        &["Saved queries", "File changed.", OLD_SQL, DRAFT],
    );
    pty.send(b"\x0b{"); // Ctrl+K then { returns to the original file-backed draft.
    pty.expect_screen(&["fixture.sql", DRAFT, CARET, "[modified]"], &[NEW_SQL]);
    pty.quit_with_mouse(false);
    assert_eq!(fs::read(&saved).unwrap(), replacement.as_bytes());
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );
}

#[test]
fn compact_save_can_edit_a_colliding_name_then_explicitly_replace() {
    const COMPACT: (usize, usize) = (40, 8);
    const ORIGINAL: &str = "SELECT 1 AS draft;";
    const DRAFT: &str = "/* draft */ SELECT 1 AS draft;";
    const DRAFT_ROW: &str = "| 1 |/* draft */ SELECT 1 AS draft;";
    const CARET: &str = "line 1, column 13";
    const PREVIOUS: &[u8] = b"SELECT 2 AS existing_monthly;\r\n";
    const CHANGED: &[u8] = b"SELECT 3 AS external_monthly;\r\n";
    const SAVE: &str = "Save the buffer as";
    const REVIEW: &str = "Replace saved query";
    const FILE: &str = "Selected file  ops/monthly.sql";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        ORIGINAL,
        "[ui]\ncompletion = false\nreduced-motion = true\n",
    );
    let collection = root.path().join("config/queries/ops");
    fs::create_dir_all(&collection).unwrap();
    let saved = collection.join("monthly.sql");
    let alternate = collection.join("monthly2.sql");
    let written = format!("{DRAFT}\n");
    fs::write(&saved, PREVIOUS).unwrap();

    pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
    pty.send(b"\x1b[1;5H/* draft */ "); // Ctrl+Home, then edit the original file-backed draft.
    pty.expect_screen(&[DRAFT, CARET, "[modified]"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(COMPACT, &["[Menu]", DRAFT_ROW, CARET], &[]);

    pty.send(b"\x0bw"); // Ctrl+K then w, Save the active buffer.
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: |", "[Save]"], &[]);
    pty.send(b"ops/monthly");
    let prompt = pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/monthly|", "[Save]"], &[]);
    assert_eq!(fs::read(&saved).unwrap(), PREVIOUS);
    mouse_click(&mut pty, &prompt, "[Save]");
    pty.expect_screen_at(
        COMPACT,
        &[
            REVIEW,
            "This file already exists.",
            FILE,
            "[Enter] Edit name",
        ],
        &[SAVE, "[Enter] Replace"],
    );
    assert_eq!(fs::read(&saved).unwrap(), PREVIOUS);
    assert!(!alternate.exists());

    pty.send(b"\r"); // The default choice returns to the occupied name unchanged.
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/monthly|", "[Save]"], &[REVIEW]);
    assert_eq!(fs::read(&saved).unwrap(), PREVIOUS);
    pty.send(b"2");
    let prompt = pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/monthly2|", "[Save]"], &[REVIEW]);
    mouse_click(&mut pty, &prompt, "[Save]");
    pty.expect_screen_matching_at(COMPACT, "the alternate save and original draft", |frame| {
        frame.contains(DRAFT_ROW)
            && frame.contains(CARET)
            && !frame.contains(SAVE)
            && !frame.contains(REVIEW)
            && fs::read(&alternate).is_ok_and(|bytes| bytes == written.as_bytes())
    });
    assert_eq!(fs::read(&saved).unwrap(), PREVIOUS);

    pty.send(b"\x0bw");
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/monthly2|"], &[]);
    pty.send(b"\x7f");
    let prompt = pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/monthly|", "[Save]"], &[]);
    mouse_click(&mut pty, &prompt, "[Save]");
    pty.expect_screen_at(COMPACT, &[REVIEW, FILE, "[Enter] Edit name"], &[SAVE]);
    pty.send(b"\x1b[B"); // Down selects Replace without confirming it.
    pty.expect_screen_at(COMPACT, &[REVIEW, FILE, "[Enter] Replace"], &[]);
    assert_eq!(fs::read(&saved).unwrap(), PREVIOUS);
    assert_eq!(PREVIOUS.len(), CHANGED.len());
    let mtime = fs::metadata(&saved).unwrap().modified().unwrap();
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&saved)
        .unwrap();
    writer.write_all(CHANGED).unwrap();
    writer.set_modified(mtime).unwrap();
    drop(writer);
    assert_eq!(fs::metadata(&saved).unwrap().modified().unwrap(), mtime);

    pty.send(b"\r");
    let retry = pty.expect_screen_at(
        COMPACT,
        &[
            SAVE,
            "Name: ops/monthly|",
            "File changed. Review save again.",
            "[Save]",
        ],
        &[REVIEW],
    );
    assert_eq!(fs::read(&saved).unwrap(), CHANGED);
    mouse_click(&mut pty, &retry, "[Save]");
    pty.expect_screen_at(COMPACT, &[REVIEW, FILE, "[Enter] Edit name"], &[SAVE]);
    pty.send(b"\x1b[B");
    let replace = pty.expect_screen_at(COMPACT, &[REVIEW, FILE, "[Enter] Replace"], &[]);
    assert_eq!(fs::read(&saved).unwrap(), CHANGED);
    mouse_accept(&mut pty, &replace, "[Enter] Replace");
    pty.expect_screen_matching_at(
        COMPACT,
        "the confirmed replacement and original draft",
        |frame| {
            frame.contains(DRAFT_ROW)
                && frame.contains(CARET)
                && !frame.contains(SAVE)
                && !frame.contains(REVIEW)
                && fs::read(&saved).is_ok_and(|bytes| bytes == written.as_bytes())
        },
    );

    pty.resize("120", "32");
    pty.expect_screen_matching_at(
        (120, 32),
        "the repainted wide header, saved default, draft and caret before Ctrl+Q",
        |frame| {
            // The editor and its Save default also fit the old compact frame.
            frame
                .lines()
                .next()
                .is_some_and(|header| header.ends_with("[Palette]"))
                && frame.contains("Save default ops/monthly")
                && frame.contains(DRAFT)
                && frame.contains(CARET)
                && !frame.contains("buffer-2.sql")
                && !frame.contains("[modified]")
        },
    );
    pty.quit();
    assert_eq!(fs::read(&saved).unwrap(), written.as_bytes());
    assert_eq!(fs::read(&alternate).unwrap(), written.as_bytes());
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );
}

#[test]
fn compact_save_keeps_an_invalid_name_editable_at_the_caret() {
    const COMPACT: (usize, usize) = (40, 8);
    const ORIGINAL: &str = "SELECT 1 AS draft;";
    const DRAFT: &str = "/* draft */ SELECT 1 AS draft;";
    const DRAFT_ROW: &str = "| 1 |/* draft */ SELECT 1 AS draft;";
    const CARET: &str = "line 1, column 13";
    const SAVE: &str = "Save the buffer as";
    const ERROR: &str = "Remove the final /";
    const WRITTEN: &[u8] = b"/* draft */ SELECT 1 AS draft;\n";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(
        root.path(),
        ORIGINAL,
        "[ui]\ncompletion = false\nmouse = true\n",
    );
    let source = root.path().join("fixture.sql");
    let invalid_parent = root.path().join("config/queries/ops");
    let saved = invalid_parent.join("audit.sql");

    pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
    pty.send(b"\x1b[1;5H/* draft */ "); // Ctrl+Home, then edit the file-backed draft.
    pty.expect_screen(&[DRAFT, CARET, "[modified]"], &[]);
    pty.resize("40", "8");
    pty.expect_screen_at(COMPACT, &["[Menu]", DRAFT_ROW, CARET], &[]);

    pty.send(b"\x0bw"); // Ctrl+K then w, Save the active buffer.
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: |", "[Save]"], &[]);
    pty.send(b"ops/audti/");
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/audti/|"], &[ERROR]);
    pty.send(b"\r");
    let invalid = pty.expect_screen_at(
        COMPACT,
        &[SAVE, "Name: ops/audti/|", ERROR, "[Save]", "[Cancel]"],
        &["Usage", "Diagnostic"],
    );
    assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes());
    assert!(
        !invalid_parent.exists(),
        "invalid Save must not create {invalid_parent:?}"
    );

    // Exercise the still-available Save button while invalid. It must retain
    // the entered name and the inline correction instead of replacing the
    // prompt with a Usage diagnostic.
    mouse_click(&mut pty, &invalid, "[Save]");
    pty.expect_screen_at(
        COMPACT,
        &[SAVE, "Name: ops/audti/|", ERROR, "[Save]", "[Cancel]"],
        &["Usage", "Diagnostic"],
    );
    assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes());
    assert!(!invalid_parent.exists());

    pty.send(b"\x7f");
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/audti|", "[Save]"], &[ERROR]);
    pty.send(b"\x7f");
    let mistyped = pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/audt|"], &[ERROR]);
    let (column, row) = cell_for(&mistyped, "Name: ops/audt|");
    pty.send(sgr_click(column + "Name: ops/aud".len(), row).as_bytes());
    pty.expect_screen_at(COMPACT, &[SAVE, "Name: ops/aud|t"], &[ERROR]);
    assert!(!invalid_parent.exists());

    pty.send(b"i");
    let corrected = pty.expect_screen_at(
        COMPACT,
        &[SAVE, "Name: ops/audi|t", "[Save]"],
        &[ERROR, "Usage", "Diagnostic"],
    );
    assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes());
    assert!(!invalid_parent.exists());
    mouse_click(&mut pty, &corrected, "[Save]");
    pty.expect_screen_matching_at(
        COMPACT,
        "the corrected save, original draft and caret",
        |frame| {
            frame.contains(DRAFT_ROW)
                && frame.contains(CARET)
                && !frame.contains(SAVE)
                && !frame.contains(ERROR)
                && !frame.contains("Usage")
                && !frame.contains("Diagnostic")
                && fs::read(&saved).is_ok_and(|bytes| bytes == WRITTEN)
        },
    );
    assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes());
    assert_eq!(fs::read(&saved).unwrap(), WRITTEN);

    pty.resize("120", "32");
    pty.expect_screen_matching_at(
        (120, 32),
        "the repainted wide header, saved default, draft and caret before Ctrl+Q",
        |frame| {
            frame
                .lines()
                .next()
                .is_some_and(|header| header.ends_with("[Palette]"))
                && frame.contains("Save default ops/audit")
                && frame.contains(DRAFT)
                && frame.contains(CARET)
                && !frame.contains(SAVE)
                && !frame.contains("[modified]")
        },
    );
    pty.quit();
    assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes());
    assert_eq!(fs::read(&saved).unwrap(), WRITTEN);
}

#[test]
fn saved_query_default_follows_the_editor_tab_in_a_real_pty() {
    const CONFIG: &str = "[ui]\ncompletion = false\nmouse = false\n[keys]\ndismiss = \"ctrl+e\"\n";
    const COMPACT: (usize, usize) = (40, 8);
    const ORIGINAL: &str = "SELECT 1 AS draft;";
    const DRAFT: &str = "/* draft */ SELECT 1 AS draft;";
    const SAVED: &str = "SELECT 2 AS saved_monthly;";
    const NAME: &str = "ops/monthly";
    const CUE: &str = "Save default ops/monthly";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql_and_config(root.path(), ORIGINAL, CONFIG);
    let collection = root.path().join("config/queries/ops");
    fs::create_dir_all(&collection).unwrap();
    let source = collection.join("monthly.sql");
    let recovery = collection.join("monthly.sql.removed");
    let stored = format!("{SAVED}\n");
    fs::write(&source, &stored).unwrap();

    pty.expect_screen(&["Connection failed", ORIGINAL], &[]);
    pty.send(b"\x1b[1;5H"); // Ctrl+Home
    pty.send(b"/* draft */ ");
    pty.expect_screen(&[DRAFT, "line 1, column 13"], &[CUE]);
    pty.send(b"\x0bo"); // Ctrl+K then o, open a saved query
    pty.expect_screen(&["Saved queries"], &[]);
    pty.send(NAME.as_bytes());
    pty.expect_screen(&["Query: ops/monthly", SAVED], &[]);
    pty.send(b"\r");
    pty.expect_screen(
        &["buffer-2.sql", CUE, SAVED],
        &["Saved queries", "Save default ops/monthly.sql"],
    );
    // Loading a file with a final newline leaves the caret on its empty last line.
    pty.send(b"\x1b[1;5H");
    pty.expect_screen(&[CUE, SAVED, "line 1, column 1"], &[]);

    pty.resize("40", "8");
    let compact = pty.expect_screen_at(COMPACT, &[CUE, SAVED], &[]);
    assert!(compact.lines().nth(6).unwrap().contains(CUE), "{compact}");
    pty.send(b"\x0b{"); // Ctrl+K then {, previous buffer
    pty.expect_screen_at(COMPACT, &[DRAFT, "line 1, column 13"], &[CUE, SAVED]);
    pty.send(b"\x0b}"); // Ctrl+K then }, next buffer
    pty.expect_screen_at(COMPACT, &[CUE, SAVED], &[DRAFT]);

    pty.send(b"\x0bw"); // Ctrl+K then w, save the active buffer
    pty.expect_screen_at(
        COMPACT,
        &[
            "Save the buffer as",
            "Name: ops/monthly",
            "[Enter] Save",
            "[Ctrl+E] Cancel",
        ],
        &["Name: ops/monthly.sql", "Esc to cancel"],
    );
    pty.send(b"\x05"); // Ctrl+E, the configured dismissal
    pty.expect_screen_at(COMPACT, &[CUE, SAVED], &["Save the buffer as"]);
    assert_eq!(fs::read_to_string(&source).unwrap(), stored);

    pty.resize("120", "32");
    pty.expect_screen(&["buffer-2.sql", CUE, SAVED], &[]);
    pty.find_saved_query(NAME, SAVED);
    pty.review_saved_query(NAME);
    pty.send(b"\x1b[B");
    pty.expect_screen(&["Review saved query removal", "Move ops/monthly.sql"], &[]);
    pty.send(b"\r");
    pty.expect_screen(
        &["Saved query moved to", CUE, SAVED],
        &["Review saved query removal"],
    );
    assert!(!source.try_exists().unwrap());
    assert_eq!(fs::read_to_string(&recovery).unwrap(), stored);
    assert_eq!(
        fs::read_to_string(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL
    );
    pty.quit_with_mouse(false);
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
    pty.find_saved_query("report.sql.sql", "SELECT 2 AS second_report");
    pty.review_saved_query("report.sql.sql");
    pty.send(b"\r"); // Keep is selected by default.
    pty.expect_screen(
        &["SELECT current_database()"],
        &["Review saved query removal"],
    );
    assert_eq!(fs::read(&first).unwrap(), first_bytes);
    assert_eq!(fs::read(&selected).unwrap(), selected_bytes);
    assert!(!removed.try_exists().unwrap());

    pty.find_saved_query("report.sql.sql", "SELECT 2 AS second_report");
    let review = pty.review_saved_query("report.sql.sql");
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

fn replace_fixture_preserving_metadata(path: &Path, replacement: &[u8]) {
    let before = fs::metadata(path).unwrap();
    let staged = path.with_extension("staged");
    fs::write(&staged, replacement).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&staged)
        .unwrap()
        .set_modified(before.modified().unwrap())
        .unwrap();
    fs::rename(staged, path).unwrap();
    let after = fs::metadata(path).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
}

#[test]
fn saved_query_removal_uses_the_version_from_the_listing() {
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    let queries = root.path().join("config/queries");
    fs::create_dir_all(&queries).unwrap();
    let source = queries.join("report.SQL");
    let recovery = queries.join("report.SQL.removed");
    let replacement = b"SELECT 2 AS report_version;\r\n";
    fs::write(&source, b"SELECT 1 AS report_version;\r\n").unwrap();

    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.find_saved_query("report.SQL", "SELECT 1 AS report_version");
    // The replacement arrives after preview and before the review opens.
    replace_fixture_preserving_metadata(&source, replacement);
    pty.review_saved_query("report.SQL");
    pty.resize("40", "8");
    pty.expect_screen_at((40, 8), &["Review saved query removal", "report.SQL"], &[]);
    pty.send(b"\x1b[B\r");
    pty.expect_screen_at(
        (40, 8),
        &["File changed. Reopen."],
        &["Review saved query removal"],
    );
    assert_eq!(fs::read(&source).unwrap(), replacement);
    assert!(!recovery.exists());

    pty.resize("120", "32");
    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.find_saved_query("report.SQL", "SELECT 2 AS report_version");
    pty.review_saved_query("report.SQL");
    pty.send(b"\x1b[B\r");
    pty.expect_screen(
        &["Saved query moved to"],
        &["Review saved query removal", "File changed."],
    );
    assert!(!source.exists());
    assert_eq!(fs::read(recovery).unwrap(), replacement);
    pty.quit();
}

#[test]
fn snippet_removal_uses_the_version_selected_in_the_review() {
    const COMPACT: (usize, usize) = (40, 8);
    const COMPACT_REVIEW: &str = "+ Review snippet removal ==============+";

    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    let snippets = root.path().join("config/snippets");
    fs::create_dir_all(&snippets).unwrap();
    let source = snippets.join("review.sql");
    let recovery = snippets.join("review.sql.removed");
    let replacement = b"-- Title: Reviewed snippet\r\n\r\nSELECT 2 AS report_version;\r\n";
    fs::write(
        &source,
        b"-- Title: Reviewed snippet\r\n\r\nSELECT 1 AS report_version;\r\n",
    )
    .unwrap();

    pty.expect_screen(&["SELECT current_database()"], &[]);
    pty.choose_action("Snippet library");
    pty.expect_screen(&["SQL SNIPPET & SCRATCHPAD LIBRARY"], &[]);
    pty.send(b"\t\t\t\t");
    pty.expect_screen(&["Reviewed snippet", "SELECT 1 AS report_version"], &[]);
    pty.send(b"d");
    pty.expect_screen(&["Review snippet removal", "review.sql"], &[]);
    pty.resize("40", "8");
    // The title and filename alone can match the previous wide frame. Wait
    // for the full-width compact border and its Move key before confirming.
    pty.expect_screen_at(
        COMPACT,
        &[COMPACT_REVIEW, "File  review.sql", "[Enter] Move"],
        &[],
    );
    replace_fixture_preserving_metadata(&source, replacement);
    pty.send(b"\r");
    pty.expect_screen_at(
        COMPACT,
        &["File changed. Reopen."],
        &["Review snippet removal"],
    );
    assert_eq!(fs::read(&source).unwrap(), replacement);
    assert!(!recovery.exists());

    pty.send(b"\x1b");
    pty.resize("120", "32");
    pty.expect_screen(
        &["SELECT current_database()"],
        &["SQL SNIPPET & SCRATCHPAD LIBRARY"],
    );
    pty.choose_action("Snippet library");
    pty.expect_screen(&["SQL SNIPPET & SCRATCHPAD LIBRARY"], &[]);
    pty.send(b"\t\t\t\t");
    pty.expect_screen(&["Reviewed snippet", "SELECT 2 AS report_version"], &[]);
    pty.send(b"d");
    pty.expect_screen(&["Review snippet removal", "review.sql"], &[]);
    pty.send(b"\r");
    pty.expect_screen(&["Moved 'review' to recovery"], &["Review snippet removal"]);
    assert!(!source.exists());
    assert_eq!(fs::read(recovery).unwrap(), replacement);
    pty.send(b"\x1b");
    pty.expect_screen(
        &["SELECT current_database()"],
        &["SQL SNIPPET & SCRATCHPAD LIBRARY", "File changed."],
    );
    pty.quit();
}

fn capture_sql_in_snippet(
    pty: &mut Workbench,
    snippets: &Path,
    ordinal: usize,
    editor_frame: &[&str],
) -> String {
    const LIBRARY: &str = "SQL SNIPPET & SCRATCHPAD LIBRARY";
    let name = format!("user-snippet-{ordinal}");
    pty.choose_action("Snippet library");
    pty.expect_screen(&[LIBRARY, " a Add Buffer"], &[]);
    pty.send(b"a");
    pty.expect_screen(
        &[LIBRARY, &format!("Saved buffer as snippet '{name}'")],
        &[],
    );
    let captured = fs::read_to_string(snippets.join(format!("{name}.sql"))).unwrap();
    pty.send(b"\x1b");
    pty.expect_screen(editor_frame, &[LIBRARY, COMMANDS]);
    captured
        .split_once("\n\n")
        .expect("snippet header")
        .1
        .to_owned()
}

async fn execute_catalogue_fixture(session: &ignatius::postgres::session::Session, sql: &str) {
    use ignatius::query::result::{ExecutionStatus, JobId};

    let execution = tokio::time::timeout(STEP_LIMIT, session.execute(sql, 1, JobId(1)))
        .await
        .expect("catalogue fixture SQL timed out");
    assert_eq!(
        execution.status,
        ExecutionStatus::Succeeded,
        "catalogue fixture SQL failed: {:?}",
        execution.error
    );
}

async fn with_catalogue_table(
    mut target: ignatius::connection::ConnectionTarget,
    relation: &str,
    prepare: impl FnOnce(&str) -> String,
    check: impl FnOnce(&Path, &str, &str, &ignatius::connection::ConnectionTarget)
    + std::panic::UnwindSafe,
) {
    use ignatius::postgres::session;
    use ignatius::query::quote_identifier;

    let root = tempfile::Builder::new()
        .prefix("qa_catalogue_")
        .rand_bytes(12)
        .tempdir()
        .unwrap();
    let schema = root.path().file_name().unwrap().to_str().unwrap();
    let quoted_schema = quote_identifier(schema);
    let qualified = format!("{quoted_schema}.{}", quote_identifier(relation));
    target.statement_timeout = Some(Duration::from_secs(30));
    let fixture = tokio::time::timeout(STEP_LIMIT, session::connect(&target, Duration::ZERO))
        .await
        .expect("catalogue fixture connection timed out")
        .unwrap_or_else(|_| panic!("catalogue fixture could not connect to the disposable socket"));
    // Commit the regular table before loading it from the Object Tree's separate connection.
    let setup = prepare(&qualified);
    execute_catalogue_fixture(
        &fixture,
        &format!("BEGIN; CREATE SCHEMA {quoted_schema}; {setup} COMMIT;"),
    )
    .await;

    // Drop the committed fixture even when a PTY assertion panics.
    let result = std::panic::catch_unwind(|| check(root.path(), schema, &qualified, &target));
    execute_catalogue_fixture(
        &fixture,
        &format!("BEGIN; DROP TABLE {qualified}; DROP SCHEMA {quoted_schema}; COMMIT;"),
    )
    .await;
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

fn expand_catalogue_table(pty: &mut Workbench, schema: &str, relation_label: &str) {
    let frame = pty.expect_screen(&[schema], &[]);
    mouse_accept(pty, &frame, schema);
    let frame = pty.expect_screen(&[schema, "tables (1)"], &[]);
    mouse_accept(pty, &frame, "tables (1)");
    let frame = pty.expect_screen(&[relation_label], &[]);
    mouse_click(pty, &frame, relation_label);
    pty.send(b"\x1b[C"); // Right arrow expands the selected table.
}

fn choose_catalogue_command(pty: &mut Workbench, action: &str, row: &str) {
    pty.send(b"\x10"); // Ctrl+P
    pty.expect_screen(&[COMMANDS], &[]);
    pty.send(action.as_bytes());
    pty.expect_screen(&[COMMANDS, "1 match", row], &[]);
    pty.send(b"\r");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::print_stderr)]
async fn a_live_catalogue_quick_select_preserves_identifier_bytes_and_undo() {
    const SQL: &str = "-- quick_sql_fixture\n";
    const RELATION: &str = "orders\r2026";
    const COLUMN: &str = "\"line\r\nqty\"";
    const VALUE: &str = "731204";
    const ACTION: &str = "Insert SELECT ... LIMIT 100";
    const ACTION_ROW: &str =
        "Objects Insert SELECT ... LIMIT 100 preview SQL for the selected object";
    const NO_QUERY: &str = "No query has run yet.";
    const ORIGINAL_FRAME: [&str; 2] = [" 1 |-- quick_sql_fixture", "line 2, column 1,"];
    const INSERTED_FRAME: [&str; 3] = ["LIMIT 100;", "[modified]", NO_QUERY];
    let Some(target) = disposable_socket_target() else {
        eprintln!(
            "skipping catalogue quick SELECT PTY: set IGNATIUS_TEST_PG_SOCKET_URI to a disposable PostgreSQL Unix-socket fixture"
        );
        return;
    };

    with_catalogue_table(
        target,
        RELATION,
        |qualified| {
            format!("CREATE TABLE {qualified} ({COLUMN} integer); INSERT INTO {qualified} VALUES ({VALUE});")
        },
        |root, schema, qualified, target| {
            let draft = root.join("fixture.sql");
            let snippets = root.join("config/snippets");
            fs::write(&draft, SQL).unwrap();
            let mut pty = workbench_on_socket(root, &draft, "ignatius_catalogue_bytes", target);
            pty.expect_screen(&["Ctrl+R Run the buffer.", NO_QUERY], &["Connection failed"]);
            let original = capture_sql_in_snippet(&mut pty, &snippets, 1, &ORIGINAL_FRAME);
            assert_eq!(original.as_bytes(), SQL.as_bytes());

            expand_catalogue_table(&mut pty, schema, r"orders\r2026");
            let frame = pty.expect_screen(&[r"line\r\nqty"], &[]);
            mouse_click(&mut pty, &frame, r"line\r\nqty");
            choose_catalogue_command(&mut pty, ACTION, ACTION_ROW);
            pty.expect_screen(&INSERTED_FRAME, &[COMMANDS, VALUE]);
            let inserted = capture_sql_in_snippet(&mut pty, &snippets, 2, &INSERTED_FRAME);
            let expected = format!("{SQL}SELECT {COLUMN}\nFROM {qualified}\nLIMIT 100;");
            assert_eq!(inserted.as_bytes(), expected.as_bytes());
            pty.expect_screen(&["line 5, column 11,", NO_QUERY], &[VALUE]);

            pty.send(b"\x12"); // Ctrl+R explicitly executes the generated SELECT.
            pty.expect_screen(&["1 row", VALUE], &[NO_QUERY]);

            pty.send(b"\x1a"); // Ctrl+Z restores the original buffer and caret in one edit.
            pty.expect_screen(&ORIGINAL_FRAME, &["LIMIT 100;"]);
            let undone = capture_sql_in_snippet(&mut pty, &snippets, 3, &ORIGINAL_FRAME);
            pty.quit();
            assert_eq!(undone.as_bytes(), SQL.as_bytes());
            assert_eq!(fs::read(&draft).unwrap(), SQL.as_bytes());
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::print_stderr)]
async fn a_live_object_insert_prompts_only_for_writable_columns() {
    const SQL: &str = "-- quick_insert_fixture\n";
    const RELATION: &str = "automatic_cols";
    const ACTION_ROW: &str =
        "Objects Insert INSERT INTO ... VALUES template for the selected table";
    const NO_QUERY: &str = "No query has run yet.";
    const ORIGINAL_FRAME: [&str; 2] = [" 1 |-- quick_insert_fixture", "line 2, column 1,"];
    const INSERTED_FRAME: [&str; 3] = ["VALUES (:", "[modified]", NO_QUERY];
    let Some(target) = disposable_socket_target() else {
        eprintln!(
            "skipping object INSERT template PTY: set IGNATIUS_TEST_PG_SOCKET_URI to a disposable PostgreSQL Unix-socket fixture"
        );
        return;
    };

    with_catalogue_table(
        target,
        RELATION,
        |qualified| {
            format!(
                "CREATE TABLE {qualified} (id bigint GENERATED ALWAYS AS IDENTITY, \
                 units integer NOT NULL, units_twice integer GENERATED ALWAYS AS (units * 2) STORED);"
            )
        },
        |root, schema, qualified, target| {
            let draft = root.join("fixture.sql");
            let snippets = root.join("config/snippets");
            fs::write(&draft, SQL).unwrap();
            let mut pty = workbench_on_socket(root, &draft, "ignatius_catalogue_insert", target);
            pty.expect_screen(&["Ctrl+R Run the buffer.", NO_QUERY], &["Connection failed"]);
            pty.expect_screen(&ORIGINAL_FRAME, &["[modified]"]);
            expand_catalogue_table(&mut pty, schema, RELATION);
            pty.expect_screen(&["units_twice"], &[]);
            choose_catalogue_command(&mut pty, "Insert INSERT INTO", ACTION_ROW);
            pty.expect_screen(&INSERTED_FRAME, &[COMMANDS, "Parameter 1 of"]);
            let inserted = capture_sql_in_snippet(&mut pty, &snippets, 1, &INSERTED_FRAME);
            let expected = format!("{SQL}INSERT INTO {qualified} (\"units\")\nVALUES (:units);");
            assert_eq!(inserted.as_bytes(), expected.as_bytes());

            pty.send(b"\x12"); // Ctrl+R explicitly runs the staged INSERT.
            pty.expect_screen(&["Parameter 1 of 1: :units"], &["Results  Completed"]);
            pty.send(b"3\r");
            pty.expect_screen(
                &["Results  Completed", "1 row affected"],
                &["Parameter 1 of", NO_QUERY, "Query error"],
            );

            pty.send(b"\x1a"); // One Ctrl+Z restores the draft and caret.
            pty.expect_screen(&ORIGINAL_FRAME, &["VALUES (:"]);
            let undone = capture_sql_in_snippet(&mut pty, &snippets, 2, &ORIGINAL_FRAME);
            pty.quit();
            assert_eq!(undone.as_bytes(), SQL.as_bytes());
            assert_eq!(fs::read(&draft).unwrap(), SQL.as_bytes());
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::print_stderr)]
async fn a_live_wide_insert_template_explains_limit_before_staging() {
    const CONFIG: &str = concat!(
        "[ui]\ncompletion = false\nreduced-motion = true\n",
        "[query]\nmax-buffered-rows = 1\n",
        "[keys]\nobject-insert-template = \"f2\"\n"
    );
    const SQL: &str = "-- wide_insert_fixture\nSELECT generate_series(1, 2) AS prior_row;\n";
    const RELATION: &str = "wide_65";
    const COMPACT: (usize, usize) = (40, 8);
    const PALETTE: &str = "Command palette";
    const LIMIT: &str = "65 values, max 64";
    const GUIDANCE: &str = "65 values, max 64. Column list.";
    const ACTION_ROW: &str = "Objects Insert INSERT INTO";
    const NO_QUERY: &str = "No query has run yet.";
    const RETAINED: &str = "Limited sets: 1";
    const ORIGINAL_FRAME: [&str; 2] = [" 1 |-- wide_insert_fixture", "line 3, column 1,"];
    const REFUSAL_FRAME: [&str; 6] = [
        PALETTE,
        "1 match",
        ACTION_ROW,
        GUIDANCE,
        "[Close]",
        "Esc Close",
    ];
    let Some(target) = disposable_socket_target() else {
        eprintln!(
            "skipping wide INSERT template PTY: set IGNATIUS_TEST_PG_SOCKET_URI to a disposable PostgreSQL Unix-socket fixture"
        );
        return;
    };

    with_catalogue_table(
        target,
        RELATION,
        |qualified| {
            let columns = (1..=65)
                .map(|index| format!("v{index:02} integer"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("CREATE TABLE {qualified} ({columns});")
        },
        |root, schema, _, target| {
            let draft = root.join("fixture.sql");
            let snippets = root.join("config/snippets");
            fs::write(&draft, SQL).unwrap();
            let mut pty = workbench_on_socket_with_config(
                root,
                &draft,
                "ignatius_wide_insert",
                target,
                CONFIG,
            );
            pty.expect_screen(
                &["Ctrl+R Run the buffer.", NO_QUERY],
                &["Connection failed"],
            );
            pty.expect_screen(&ORIGINAL_FRAME, &["[modified]"]);
            pty.send(b"\x12"); // Retain a limited SELECT result before using Objects.
            pty.expect_screen(&[RETAINED], &[NO_QUERY, "[modified]"]);
            expand_catalogue_table(&mut pty, schema, RELATION);
            pty.expect_screen(&["v01"], &[]);
            pty.resize("40", "8");
            // A replay of the wide tree can already contain the relation.
            // Wait for its expanded row in the full-width compact Objects pane.
            let expanded_relation = format!("v {RELATION}");
            pty.expect_screen_matching_at(COMPACT, "compact Objects before F2", |screen| {
                let mut rows = screen.lines();
                let header = rows.next().unwrap_or_default();
                let title = rows.next().unwrap_or_default();
                let footer = rows.next_back().unwrap_or_default();
                header.contains("[Menu]")
                    && title.starts_with('+')
                    && title.ends_with('+')
                    && title.contains("[focused]")
                    && rows.any(|row| row.starts_with('|') && row.contains(&expanded_relation))
                    && footer.contains(RETAINED)
                    && !screen.contains("Ctrl+R Run the buffer.")
                    && !screen.contains(LIMIT)
            });

            pty.send(b"\x1bOQ"); // F2, the configured Object INSERT shortcut.
            pty.expect_screen_at(
                COMPACT,
                &[RELATION, LIMIT, RETAINED],
                &[PALETTE, "[modified]"],
            );

            pty.send(b"\x10"); // Ctrl+P
            pty.expect_screen_at(COMPACT, &[PALETTE], &[]);
            pty.send(b"Insert INSERT INTO");
            pty.expect_screen_at(COMPACT, &REFUSAL_FRAME, &["matches", "[Enter] Choose"]);

            // An observed filter change acknowledges each attempted activation,
            // so a stale frame cannot satisfy the no-action assertion.
            pty.send(b"\rzz");
            pty.expect_screen_at(COMPACT, &[PALETTE, "0 matches", "Esc Close"], &[]);
            pty.send(b"\x7f\x7f");
            let filtered =
                pty.expect_screen_at(COMPACT, &REFUSAL_FRAME, &["matches", "[Enter] Choose"]);
            mouse_accept(&mut pty, &filtered, ACTION_ROW);
            pty.send(b"zz");
            pty.expect_screen_at(COMPACT, &[PALETTE, "0 matches", "Esc Close"], &[]);
            pty.send(b"\x7f\x7f");
            let filtered =
                pty.expect_screen_at(COMPACT, &REFUSAL_FRAME, &["matches", "[Enter] Choose"]);
            mouse_click(&mut pty, &filtered, "[Close]");
            pty.expect_screen_at(COMPACT, &[RELATION, RETAINED], &[PALETTE]);

            pty.resize("120", "32");
            pty.expect_screen(&ORIGINAL_FRAME, &[COMMANDS, "[modified]", "VALUES (:"]);
            pty.expect_screen(&[RETAINED], &[NO_QUERY]);
            let captured = capture_sql_in_snippet(&mut pty, &snippets, 1, &ORIGINAL_FRAME);
            pty.quit();
            assert_eq!(captured.as_bytes(), SQL.as_bytes());
            assert_eq!(fs::read(&draft).unwrap(), SQL.as_bytes());
        },
    )
    .await;
}

#[test]
fn moving_sql_lines_preserves_crlf_and_one_undo_restores_the_draft_and_caret() {
    const ORIGINAL: &str = "SELECT 1;\r\nSELECT 2;";
    const MOVED: &[u8] = b"SELECT 2;\r\nSELECT 1;";
    const LIBRARY: &str = "SQL SNIPPET & SCRATCHPAD LIBRARY";

    for (action, place_caret, original_caret, moved_caret) in [
        (
            "Move line up",
            b"\x1b[1;5F", // Ctrl+End
            "line 2, column 10",
            "line 1, column 10",
        ),
        (
            "Move line down",
            b"\x1b[1;5H", // Ctrl+Home
            "line 1, column 1",
            "line 2, column 1",
        ),
    ] {
        let root = TempDir::new().unwrap();
        let mut pty = Workbench::with_sql(root.path(), ORIGINAL);
        let source = root.path().join("fixture.sql");
        let snippets = root.path().join("config/snippets");
        let original_frame = [" 1 |SELECT 1;", " 2 |SELECT 2;", original_caret];
        let moved_frame = [" 1 |SELECT 2;", " 2 |SELECT 1;", moved_caret, "[modified]"];
        pty.expect_screen(
            &["Connection failed", " 1 |SELECT 1;", " 2 |SELECT 2;"],
            &[],
        );
        pty.send(place_caret);
        pty.expect_screen(&original_frame, &["[modified]"]);
        pty.choose_action(action);
        pty.expect_screen(&moved_frame, &[COMMANDS]);
        let moved = capture_sql_in_snippet(&mut pty, &snippets, 1, &moved_frame);

        pty.send(b"\x1a"); // One Ctrl+Z restores the original ordering and caret.
        pty.expect_screen(&original_frame, &[LIBRARY, COMMANDS]);
        let undone = capture_sql_in_snippet(&mut pty, &snippets, 2, &original_frame);
        pty.quit();

        assert_eq!(moved.as_bytes(), MOVED, "{action} captured the wrong bytes");
        assert_eq!(
            undone.as_bytes(),
            ORIGINAL.as_bytes(),
            "Undo after {action}"
        );
        assert_eq!(fs::read(source).unwrap(), ORIGINAL.as_bytes());
    }
}

#[test]
fn editing_across_crlf_preserves_exact_sql_and_one_undo_restores_the_caret() {
    const CONFIG: &str = "[ui]\ncompletion = false\n[keys]\ntoggle-comment = \"f2\"\n";
    const ORIGINAL: &str = "SELECT 1;\r\n  \r\nSELECT 2;\n";
    const JOINED: &str = "SELECT 1;  \r\nSELECT 2;\n";
    const COMPACT: (usize, usize) = (40, 8);
    const FIRST_LINE_END: &str = "line 1, column 10";
    const SECOND_LINE_START: &str = "line 2, column 1";
    const END: &[u8] = b"\x1b[F";
    const DOWN: &[u8] = b"\x1b[B";

    for (label, position, before, key, row, after, edited) in [
        (
            "type at End",
            END,
            FIRST_LINE_END,
            &b"X"[..],
            " 1 |SELECT 1;X",
            "line 1, column 11",
            "SELECT 1;X\r\n  \r\nSELECT 2;\n",
        ),
        (
            "Backspace from the second line",
            DOWN,
            SECOND_LINE_START,
            &b"\x7f"[..],
            " 2 |SELECT 2;",
            FIRST_LINE_END,
            JOINED,
        ),
        (
            "Delete from the first line",
            END,
            FIRST_LINE_END,
            &b"\x1b[3~"[..],
            " 2 |SELECT 2;",
            FIRST_LINE_END,
            JOINED,
        ),
        (
            "comment the indented blank line",
            DOWN,
            SECOND_LINE_START,
            &b"\x1bOQ"[..], // F2, the configured Toggle line comment key.
            " 2 |  --",
            SECOND_LINE_START,
            "SELECT 1;\r\n  -- \r\nSELECT 2;\n",
        ),
    ] {
        let root = TempDir::new().unwrap();
        let mut pty = Workbench::with_sql_and_config(root.path(), ORIGINAL, CONFIG);
        let source = root.path().join("fixture.sql");
        let snippets = root.path().join("config/snippets");
        assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes());
        pty.expect_screen(&["Connection failed", "SELECT 1;"], &[]);
        pty.send(b"\x1b[1;5H"); // Ctrl+Home, so End and Down begin on line 1.
        pty.send(position);
        // The wide ASCII title follows the column with a comma and line count.
        let original_caret = format!("{before},");
        let original_frame = [" 1 |SELECT 1;", " 3 |SELECT 2;", &original_caret];
        pty.expect_screen(&original_frame, &["[modified]"]);

        let edited_caret = format!("{after},");
        let edited_frame = [row, &edited_caret, "[modified]"];
        if key == b"X" {
            pty.resize("40", "8");
            pty.expect_screen_matching_at(COMPACT, "the compact editor at End", |frame| {
                frame.lines().any(|line| line.starts_with("| 1 |SELECT 1;"))
                    && frame.contains(before)
            });
            pty.send(key);
            pty.expect_screen_at(COMPACT, &["| 1 |SELECT 1;X", after], &[]);
            pty.resize("120", "32");
            pty.expect_screen_matching_at(
                (120, 32),
                "the repainted wide editor with the same edit and caret",
                |frame| {
                    frame
                        .lines()
                        .next()
                        .is_some_and(|header| header.ends_with("[Palette]"))
                        && edited_frame.iter().all(|part| frame.contains(*part))
                },
            );
        } else {
            pty.send(key);
            pty.expect_screen(&edited_frame, &[]);
        }
        let captured = capture_sql_in_snippet(&mut pty, &snippets, 1, &edited_frame);
        assert_eq!(captured.as_bytes(), edited.as_bytes(), "{label}");

        pty.send(b"\x1a"); // Ctrl+Z
        pty.expect_screen(&original_frame, &[row]);
        let restored = capture_sql_in_snippet(&mut pty, &snippets, 2, &original_frame);
        assert_eq!(
            restored.as_bytes(),
            ORIGINAL.as_bytes(),
            "Undo after {label}"
        );
        pty.quit();
        assert_eq!(fs::read(&source).unwrap(), ORIGINAL.as_bytes(), "{label}");
    }
}

#[test]
fn compact_move_shows_a_crlf_conflict_and_keeps_a_literal_cr() {
    const ORIGINAL: &str = "SELECT 1;\nSELECT 2;\r";
    const COMPACT: (usize, usize) = (40, 8);
    const LAST_ROW: &str = r" 2 |SELECT 2;\r";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), ORIGINAL);
    let caret = "line 2, column 11";
    pty.expect_screen(&["Connection failed", LAST_ROW, caret], &["[modified]"]);

    pty.resize("40", "8");
    pty.expect_screen_at(COMPACT, &["[Menu]", LAST_ROW], &["[modified]"]);
    pty.choose_action_at(COMPACT, "Move line up");
    pty.expect_screen_at(
        COMPACT,
        &[LAST_ROW, caret, "CR would join LF."],
        &[COMMANDS, "[modified]"],
    );

    pty.resize("120", "32");
    let original_frame = [" 1 |SELECT 1;", LAST_ROW, caret];
    pty.expect_screen(&original_frame, &[COMMANDS, "[modified]"]);
    let snippets = root.path().join("config/snippets");
    let captured = capture_sql_in_snippet(&mut pty, &snippets, 1, &original_frame);
    assert_eq!(captured.as_bytes(), ORIGINAL.as_bytes());
    pty.quit();
    assert_eq!(
        fs::read(root.path().join("fixture.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );
}

#[test]
fn snippet_insertion_saves_exact_bytes_and_one_undo_restores_the_draft_and_caret() {
    const ORIGINAL: &str = "SELECT 1;  SELECT 2;\n";
    const INSERTED: &[u8] = b"SELECT 1; SELECT 73 AS snippet_fixture;\r\n SELECT 2;\n";
    const SNIPPET: &[u8] = b"-- Title: Insert fixture\r\n-- Description: Owned SQL\r\n-- Category: User\r\n\r\nSELECT 73 AS snippet_fixture;\r\n";
    const LIBRARY: &str = "SQL SNIPPET & SCRATCHPAD LIBRARY";
    const ACTIVE_TAB: &str = "[1: fixture.sql]";
    const MODIFIED_TAB: &str = "[1: fixture.sql *]";
    const ORIGINAL_CARET: &str = "line 1, column 11";
    const INSERTED_CARET: &str = "line 2, column 1";
    const SAVE: &str = "Save the buffer as";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), ORIGINAL);
    let source = root.path().join("fixture.sql");
    let snippets = root.path().join("config/snippets");
    let queries = root.path().join("config/queries");
    fs::create_dir(&snippets).unwrap();
    let snippet = snippets.join("insert.sql");
    fs::write(&snippet, SNIPPET).unwrap();

    pty.expect_screen(&["Connection failed", ORIGINAL.trim_end()], &[]);
    pty.send(b"\x0b="); // Ctrl+K then =, create a second tab.
    pty.expect_screen(&["[2: buffer-2.sql]"], &[]);
    pty.send(b"\x0b{"); // Ctrl+K then {, return to the file-backed tab.
    pty.expect_screen(&[ACTIVE_TAB, ORIGINAL.trim_end()], &["[modified]"]);
    pty.send(b"\x1b[1;5H"); // Ctrl+Home
    pty.send(&b"\x1b[C".repeat(10));
    pty.expect_screen(&[ACTIVE_TAB, ORIGINAL_CARET], &["[modified]"]);

    pty.choose_action("Snippet library");
    pty.expect_screen(&[LIBRARY, " Enter Insert at Cursor"], &[]);
    pty.send(b"\t\t\t\t");
    pty.expect_screen(
        &[LIBRARY, "> [USR] insert", "SELECT 73 AS snippet_fixture"],
        &[],
    );
    pty.send(b"\r");
    pty.expect_screen(
        &[
            MODIFIED_TAB,
            "buffer-2.sql",
            INSERTED_CARET,
            "[modified]",
            "SELECT 1; SELECT 73 AS snippet_fixture;",
            "2 | SELECT 2;",
        ],
        &[LIBRARY, "buffer-3.sql"],
    );

    pty.send(b"\x0bw"); // Ctrl+K then w, Save the active buffer.
    pty.expect_screen(&[SAVE, "Name: |"], &[]);
    pty.send(b"inserted\r");
    pty.expect_screen(
        &[ACTIVE_TAB, INSERTED_CARET, "Save default inserted"],
        &[SAVE, "[modified]"],
    );
    let inserted = queries.join("inserted.sql");
    assert_eq!(fs::read(&inserted).unwrap(), INSERTED);

    pty.send(b"\x1a"); // One Ctrl+Z undoes the entire insertion.
    pty.expect_screen(
        &[
            MODIFIED_TAB,
            ORIGINAL_CARET,
            ORIGINAL.trim_end(),
            "[modified]",
        ],
        &["snippet_fixture", LIBRARY],
    );
    pty.send(b"\x0bw");
    pty.expect_screen(&[SAVE, "Name: inserted|"], &[]);
    pty.send(b"\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7frestored\r");
    pty.expect_screen(
        &[ACTIVE_TAB, ORIGINAL_CARET, "Save default restored"],
        &[SAVE, "[modified]"],
    );
    pty.quit();
    assert_eq!(
        fs::read(queries.join("restored.sql")).unwrap(),
        ORIGINAL.as_bytes()
    );
    assert_eq!(fs::read(inserted).unwrap(), INSERTED);
    assert_eq!(fs::read(source).unwrap(), ORIGINAL.as_bytes());
    assert_eq!(fs::read(snippet).unwrap(), SNIPPET);
}

#[test]
fn compact_snippet_library_keeps_its_selection_on_empty_insert_and_at_tab_capacity() {
    const COMPACT: (usize, usize) = (40, 8);
    const LIBRARY: &str = "SQL SNIPPET & SCRATCHPAD LIBRARY";
    const ACTIVE_TAB: &str = "[16: buffer-16.sql]";
    const EMPTY: &str = "> [USR] empty";
    const TABLES: &str = "> [PRF] tab...";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::start(root.path());
    let snippets = root.path().join("config/snippets");
    fs::create_dir(&snippets).unwrap();
    let snippet = snippets.join("empty.sql");
    fs::write(&snippet, b"").unwrap();

    pty.expect_screen(&["Connection failed", "SELECT current_database()"], &[]);
    for tab in 2..=16 {
        pty.send(b"\x0b=");
        pty.expect_screen(&[&format!("[{tab}: buffer-{tab}.sql]")], &[]);
    }
    pty.choose_action("Snippet library");
    pty.expect_screen(&[LIBRARY, " Enter Insert at Cursor"], &[]);
    pty.send(b"\t\t\t\t");
    pty.expect_screen(&[LIBRARY, EMPTY], &[]);

    // The wide library starts below the first row. Require the painted
    // full-width compact library before each subsequent input.
    let expect_compact = |pty: &mut Workbench, selection: &str, content: &str| {
        pty.expect_screen_matching_at(COMPACT, content, |screen| {
            screen.lines().next().is_some_and(|header| {
                header.starts_with("+ ") && header.contains(LIBRARY) && header.ends_with('+')
            }) && screen.contains(selection)
                && screen.contains(content)
        })
    };
    pty.resize("40", "8");
    expect_compact(&mut pty, EMPTY, "TITLE: empty");
    pty.send(b"\r");
    expect_compact(&mut pty, EMPTY, "Snippet has no text");

    // Cycle back to All and select a nonempty snippet beyond the first row.
    pty.send(b"\t\x1b[B");
    let nonempty = expect_compact(&mut pty, TABLES, "TITLE: Top 20");
    assert!(!nonempty.contains("Snippet has no text"), "{nonempty}");
    pty.send(b"n");
    expect_compact(&mut pty, TABLES, "Close a tab to open a snippet");

    pty.send(b"\x1b");
    pty.expect_screen_at(COMPACT, &["[Menu]", "Editor  line 1, column 1"], &[LIBRARY]);
    pty.resize("120", "32");
    pty.expect_screen(
        &["[Palette]", ACTIVE_TAB, "[BUFFERS: 16/16]"],
        &[LIBRARY, "[modified]", "buffer-17.sql"],
    );
    pty.quit();
    assert!(fs::read(snippet).unwrap().is_empty());
}

#[test]
fn a_key_that_arrives_with_a_resize_takes_effect_without_another_key() {
    const SQL: &str = "SELECT 1;";
    let root = TempDir::new().unwrap();
    let mut pty = Workbench::with_sql(root.path(), SQL);
    pty.expect_screen(&["Connection failed", SQL], &[]);

    // The key and the signal must be ready in the same poll, which no single
    // attempt guarantees. A key left unread stays unread until the next one,
    // so each step waits for its own effect before sending anything else.
    for _ in 0..5 {
        pty.send_amid_resize_signals(b"\x10"); // Ctrl+P
        pty.expect_screen(&[COMMANDS], &[]);
        pty.send_amid_resize_signals(b"\x1b"); // Esc
        pty.expect_screen(&[SQL], &[COMMANDS]);
    }
    pty.quit();
}
