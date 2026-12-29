//! Terminal restoration, checked against a real pseudo-terminal.
//!
//! The unit tests in `ui::terminal` prove that the escape sequences balance.
//! They cannot prove that the binary actually emits them, in order, when a
//! person quits it. This runs the real client under a pty and reads the bytes.
//!
//! These tests use Unix PTYs. The Windows ConPTY and Terminal renderer harness
//! lives under `tests/support/windows_conpty/`. See `docs/operations/verification.md`
//! for native Windows and Linux renderer evidence.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]
#![cfg(unix)]

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[path = "support/live_tls.rs"]
mod live_tls;
#[path = "support/pooler.rs"]
mod pooler;
#[path = "support/pty_screen.rs"]
mod pty_screen;
#[path = "support/tty_attributes.rs"]
mod tty_attributes;

/// Holds the address of the server that speaks TLS.
const TLS_URI: &str = "IGNATIUS_TEST_PG_TLS_URI";

/// A target that is refused immediately, so the client draws and then sits.
const UNREACHABLE: &str = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";

/// Ctrl+Q, the quit binding.
const QUIT: &[u8] = b"\x11";

/// Routes read by connection resolution, password files and service files.
const PG_CONNECTION_ENV: &[&str] = &[
    "PGHOST",
    "PGPORT",
    "PGDATABASE",
    "PGUSER",
    "PGPASSWORD",
    "PGAPPNAME",
    "PGSSLMODE",
    "PGTARGETSESSIONATTRS",
    "PGCONNECT_TIMEOUT",
    "PGSERVICE",
    "PGSERVICEFILE",
    "PGSYSCONFDIR",
    "PGPASSFILE",
    "PGSSLROOTCERT",
    "PGSSLCERT",
    "PGSSLKEY",
    "PGREQUIRESSL",
    "PGCHANNELBINDING",
    "PGGSSENCMODE",
];

/// The returned directory must outlive the child, including its final output.
fn isolate_terminal_command(command: &mut Command) -> tempfile::TempDir {
    let state = tempfile::tempdir().expect("isolated terminal state");
    configure_terminal_command(command, state.path());
    state
}

fn configure_terminal_command(command: &mut Command, root: &Path) {
    let config = root.join("config");
    let data = root.join("data");
    std::fs::create_dir_all(&config).expect("isolated terminal configuration");
    std::fs::create_dir_all(&data).expect("isolated terminal data");
    command
        .env("IGNATIUS_CONFIG_DIR", config)
        .env("IGNATIUS_DATA_DIR", data)
        .env("IGNATIUS_NO_SETUP", "1")
        .env_remove("IGNATIUS_LOG");
    for key in PG_CONNECTION_ENV {
        command.env_remove(key);
    }
    // Clearing the inherited setting alone would fall back to ~/.pgpass.
    command.env("PGPASSFILE", root.join("missing.pgpass"));
}

#[test]
fn terminal_children_receive_unique_isolated_state_without_inherited_connections() {
    let hostile = tempfile::tempdir().expect("synthetic inherited state");
    let hostile_config = hostile.path().join("config");
    let hostile_data = hostile.path().join("data");
    std::fs::create_dir_all(&hostile_config).expect("synthetic config directory");
    std::fs::create_dir_all(&hostile_data).expect("synthetic data directory");
    let mut states = Vec::new();
    let mut child_paths = Vec::new();

    for _ in 0..2 {
        // Every hostile value belongs to this command and this temporary tree.
        // No process-global environment or developer profile is read or changed.
        let mut command = Command::new("sh");
        command
            .env("IGNATIUS_CONFIG_DIR", &hostile_config)
            .env("IGNATIUS_DATA_DIR", &hostile_data)
            .env("IGNATIUS_LOG", "debug");
        for key in PG_CONNECTION_ENV {
            command.env(key, "synthetic-inherited-setting");
        }
        let state = isolate_terminal_command(&mut command);
        let output = command
            .args([
                "-c",
                r#"set -eu
for key do
  if printenv "$key" >/dev/null; then
    printf 'present:%s\n' "$key"
  fi
done
printf 'config:%s\ndata:%s\npassfile:%s\n' "$IGNATIUS_CONFIG_DIR" "$IGNATIUS_DATA_DIR" "${PGPASSFILE-}"
if [ -d "$IGNATIUS_CONFIG_DIR" ] && [ -d "$IGNATIUS_DATA_DIR" ]; then
  printf 'state-directories-alive\n'
fi
if [ -n "${PGPASSFILE-}" ] && [ ! -e "$PGPASSFILE" ]; then
  printf 'personal-password-fallback-blocked\n'
fi
"#,
                "terminal-environment-probe",
                "IGNATIUS_LOG",
            ])
            .args(PG_CONNECTION_ENV)
            .output()
            .expect("run real child environment probe");
        assert!(
            output.status.success(),
            "child probe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let transcript = String::from_utf8(output.stdout).expect("probe UTF-8");
        let present: Vec<_> = transcript
            .lines()
            .filter_map(|line| line.strip_prefix("present:"))
            .collect();
        assert_eq!(
            present,
            ["PGPASSFILE"],
            "only the harness-owned absent password file may reach the child"
        );
        for (label, expected) in [
            ("config:", state.path().join("config")),
            ("data:", state.path().join("data")),
            ("passfile:", state.path().join("missing.pgpass")),
        ] {
            let actual = transcript
                .lines()
                .find_map(|line| line.strip_prefix(label))
                .expect("child reported its actual state path");
            assert_eq!(std::path::Path::new(actual), expected);
            child_paths.push(expected);
        }
        assert!(transcript.contains("state-directories-alive"));
        assert!(transcript.contains("personal-password-fallback-blocked"));
        states.push(state);
    }

    assert_ne!(states[0].path(), states[1].path());
    assert_ne!(child_paths[0], child_paths[3]);
    assert_ne!(child_paths[1], child_paths[4]);
    assert!(states.iter().all(|state| state.path().is_dir()));
}

/// Waits only while this still-unreaped child is owned by the test.
///
/// There is no detached watchdog holding a numeric PID after normal completion.
/// At the deadline the child is terminated and reaped before this returns.
fn wait_for_owned_child(child: &mut Child, timeout: Duration) -> (ExitStatus, bool) {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().expect("poll owned terminal child") {
            return (status, false);
        }
        if Instant::now() >= deadline {
            // An exit racing this kill is harmless: the child remains unreaped,
            // so its PID cannot have been assigned to an unrelated process.
            let _ = child.kill();
            return (child.wait().expect("reap timed-out terminal child"), true);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn captured_bytes(file: &mut std::fs::File) -> Vec<u8> {
    file.seek(SeekFrom::Start(0))
        .expect("rewind private capture");
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).expect("read private capture");
    bytes
}

#[test]
fn the_owned_deadline_reaps_a_hung_child_without_a_detached_pid_watchdog() {
    let mut child = Command::new("sleep")
        .arg("30")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn owned sleeping probe");
    let (status, timed_out) = wait_for_owned_child(&mut child, Duration::from_millis(50));
    assert!(
        timed_out,
        "the owned sleeping child must reach the deadline"
    );
    assert!(!status.success());
    assert_eq!(
        child.try_wait().expect("child has already been reaped"),
        Some(status)
    );
}

#[test]
fn a_completed_child_and_large_capture_finish_without_pipe_backpressure() {
    let mut stdout = tempfile::tempfile().expect("private stdout capture");
    let mut stderr = tempfile::tempfile().expect("private stderr capture");
    let mut child = Command::new("sh")
        .args([
            "-c",
            "i=0; while [ \"$i\" -lt 10000 ]; do printf 'owned-output-'; i=$((i + 1)); done; printf 'owned-stderr' >&2",
        ])
        .stdin(Stdio::null())
        .stdout(stdout.try_clone().expect("child stdout capture"))
        .stderr(stderr.try_clone().expect("child stderr capture"))
        .spawn()
        .expect("spawn owned output probe");
    let (status, timed_out) = wait_for_owned_child(&mut child, PTY_STEP_LIMIT);
    assert!(!timed_out, "large output must not block child completion");
    assert!(status.success());
    assert_eq!(captured_bytes(&mut stdout), b"owned-output-".repeat(10000));
    assert_eq!(captured_bytes(&mut stderr), b"owned-stderr");
    assert_eq!(
        child.try_wait().expect("completed owned child"),
        Some(status)
    );
}

/// A client that never got its keys has nothing left to wait for.
fn limit_after(drive: &io::Result<()>) -> Duration {
    if drive.is_ok() {
        PTY_STEP_LIMIT
    } else {
        Duration::ZERO
    }
}

/// Runs the client under a pty and returns everything it wrote.
fn run_in_pty(extra_args: &[&str], input: &'static [u8]) -> Option<String> {
    if Command::new("script").arg("--version").output().is_err()
        && Command::new("script").arg("-h").output().is_err()
    {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return None;
    }

    let binary = env!("CARGO_BIN_EXE_ignatius");
    let inner = format!(
        "stty rows 30 cols 100; exec {binary} {} connect '{UNREACHABLE}'",
        extra_args.join(" ")
    );

    // BSD and util-linux disagree about where the command goes.
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        // `-e` makes util-linux `script` return the command's exit code.
        // Without it, it returns zero whatever happened, and any assertion
        // about the exit status would be checking `script` rather than the
        // client. BSD `script` returns the child's status already.
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "sh", "-c", &inner]);
    }

    let _state = isolate_terminal_command(&mut command);
    // Private regular files cannot fill a pipe while the parent polls exit.
    // They also avoid output-reader threads that could outlive a failed test.
    let stdout = tempfile::NamedTempFile::new().expect("private PTY stdout capture");
    let mut stderr = tempfile::tempfile().expect("private PTY stderr capture");
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(stdout.reopen().expect("PTY stdout capture"))
        .stderr(stderr.try_clone().expect("PTY stderr capture"))
        .spawn()
        .expect("spawn under a pty");

    // Let the client take the terminal and draw its frame first. A key typed
    // before that belongs to the shell's terminal and never reaches it.
    let drive = wait_for_pty_screen(&mut child, stdout.path(), &["Ctrl+Q"])
        .and_then(|_| send_pty_input(&mut child, input));
    let (status, timed_out) = wait_for_owned_child(&mut child, limit_after(&drive));
    let stdout = std::fs::read(stdout.path()).expect("read owned PTY display");
    let stderr = captured_bytes(&mut stderr);

    drive.expect("the client drew its frame and took the key");

    assert!(
        !timed_out,
        "the owned PTY child exceeded its deadline: {:?}",
        String::from_utf8_lossy(&stderr)
    );
    assert!(
        status.success(),
        "the client did not exit cleanly: {:?}",
        String::from_utf8_lossy(&stderr)
    );
    Some(String::from_utf8_lossy(&stdout).into_owned())
}

#[test]
fn quitting_restores_every_mode_it_took() {
    let Some(session) = run_in_pty(&[], QUIT) else {
        return;
    };

    for (on, off, what) in [
        ("\x1b[?1049h", "\x1b[?1049l", "alternate screen"),
        ("\x1b[?2004h", "\x1b[?2004l", "bracketed paste"),
        ("\x1b[?25l", "\x1b[?25h", "cursor visibility"),
        ("\x1b[?1000h", "\x1b[?1000l", "mouse capture"),
    ] {
        assert!(session.contains(on), "{what} was never enabled");
        assert!(session.contains(off), "{what} was left enabled");
    }
}

#[test]
fn the_alternate_screen_is_left_last_so_the_restored_state_is_the_users() {
    let Some(session) = run_in_pty(&[], QUIT) else {
        return;
    };

    let show_cursor = session.rfind("\x1b[?25h").expect("cursor restored");
    let leave_screen = session.rfind("\x1b[?1049l").expect("screen left");
    assert!(
        show_cursor < leave_screen,
        "the cursor must be restored before the screen is handed back, \
         or the restore applies to a screen the user never sees"
    );
}

#[test]
fn the_client_draws_something_before_it_is_asked_to_leave() {
    // A restoration test that passes because nothing was ever drawn would be
    // worthless, so this asserts the client really took the terminal and used it.
    let Some(session) = run_in_pty(&[], QUIT) else {
        return;
    };
    assert!(
        session.contains("Ignatius"),
        "the interface never rendered, so restoration proves nothing"
    );
    assert!(
        session.contains("Ctrl+Q"),
        "the quit hint should be on screen: the user has to know how to leave"
    );
}

fn assert_clean_terminal_restoration(session: &str) {
    for (on, off, what) in [
        ("\x1b[?1049h", "\x1b[?1049l", "alternate screen"),
        ("\x1b[?2004h", "\x1b[?2004l", "bracketed paste"),
        ("\x1b[?25l", "\x1b[?25h", "cursor visibility"),
        ("\x1b[?1000h", "\x1b[?1000l", "mouse capture"),
    ] {
        assert!(session.contains(on), "{what} was never enabled");
        assert!(session.contains(off), "{what} was left enabled");
    }

    let show_cursor = session.rfind("\x1b[?25h").expect("cursor restored");
    let leave_screen = session.rfind("\x1b[?1049l").expect("screen left");
    assert!(
        show_cursor < leave_screen,
        "the cursor must be restored before the screen is handed back, \
         or the restore applies to a screen the user never sees"
    );
}

const SIGTERM_PROBE_ROOT: &str = "IGNATIUS_TEST_SIGTERM_PTY_ROOT";
const SIGTERM_PROBE_TEST: &str = "sigterm_restores_after_the_client_draws";
const COOKED_READY: &str = "SIGTERM_COOKED_INPUT_READY";
/// Only a step that never comes reaches this. A slow machine can take many seconds.
const PTY_STEP_LIMIT: Duration = Duration::from_secs(60);

fn workbench_pty_mode_check() -> String {
    tty_attributes::script(
        "stty sane rows 30 cols 100",
        r#""$IGNATIUS_TEST_PTY_BINARY" --ascii --color never --no-history connect "$IGNATIUS_TEST_PTY_TARGET""#,
    )
}

fn wait_for_pty_probe(
    child: &mut Child,
    timeout: Duration,
    mut ready: impl FnMut() -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if ready() {
            return true;
        }
        if child.try_wait().expect("poll owned PTY child").is_some() || Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn tty_flags() -> String {
    let output = Command::new("stty")
        .arg("-a")
        .stdin(Stdio::inherit())
        .output()
        .expect("read flags on the owned PTY");
    assert!(output.status.success(), "stty must read the owned PTY");
    String::from_utf8(output.stdout).expect("stty flags are UTF-8")
}

fn assert_tty_input(flags: &str, raw: bool) {
    for (cooked, raw_flag) in [("icanon", "-icanon"), ("echo", "-echo"), ("isig", "-isig")] {
        let expected = if raw { raw_flag } else { cooked };
        assert!(
            flags
                .split(|ch: char| ch.is_whitespace() || ch == ';')
                .any(|word| word == expected),
            "{expected} is required in {flags}"
        );
    }
}

fn own_signalled_client(root: &Path) {
    assert_tty_input(&tty_flags(), false);
    let mut client = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .args(["--ascii", "--color", "never", "--no-history", "connect"])
        .spawn()
        .expect("spawn the client with the controller's PTY");
    // Only the outer test can see the displayed chord. It confirms the frame
    // before this controller signals its own still-unreaped client.
    let painted = wait_for_pty_probe(
        &mut client,
        2 * PTY_STEP_LIMIT + Duration::from_secs(2),
        || root.join("chord-painted").is_file(),
    );
    if !painted
        || client
            .try_wait()
            .expect("poll client before signalling")
            .is_some()
    {
        let _ = wait_for_owned_child(&mut client, Duration::ZERO);
        panic!("the owned client did not remain alive through the displayed chord");
    }

    let raw_flags = tty_flags();
    let sent = Command::new("kill")
        .args(["-TERM", &client.id().to_string()])
        .output();
    let (status, timed_out) = wait_for_owned_child(&mut client, PTY_STEP_LIMIT);
    assert_tty_input(&raw_flags, true);
    assert!(
        sent.is_ok_and(|output| output.status.success()),
        "send one SIGTERM to the owned client"
    );
    assert!(
        !timed_out,
        "the owned client did not exit after one SIGTERM"
    );
    assert!(
        status.success(),
        "the signalled client exited with {status}"
    );
    assert_tty_input(&tty_flags(), false);

    let mut shell = Command::new("sh")
        .args([
            "-c",
            r#"IFS= read -r line && [ "$line" = "owned cooked input" ]"#,
        ])
        .spawn()
        .expect("start a cooked reader on the same PTY");
    writeln!(io::stdout(), "{COOKED_READY}").expect("publish cooked-input checkpoint");
    let (status, timed_out) = wait_for_owned_child(&mut shell, PTY_STEP_LIMIT);
    assert!(
        !timed_out && status.success(),
        "the restored PTY must read a cooked line"
    );
}

fn drive_sigterm_pty(
    root: &Path,
    output: &Path,
    controller: &mut Child,
    input: &mut std::process::ChildStdin,
) -> io::Result<()> {
    let saw = |text: &str| {
        std::fs::read(output).is_ok_and(|bytes| {
            bytes
                .windows(text.len())
                .any(|window| window == text.as_bytes())
        })
    };
    wait_for_pty_screen(controller, output, &["Connection picker"])?;
    // This fixture binds Ctrl+E to Dismiss. Unlike Escape, it cannot be
    // combined with the following Ctrl+K byte as an Alt modifier.
    input.write_all(b"\x05\x0b")?;
    wait_for_pty_screen(
        controller,
        output,
        &["Ctrl+K then", "Shrink the sidebar or editor share"],
    )?;
    std::fs::write(root.join("chord-painted"), b"")?;
    if !wait_for_pty_probe(controller, PTY_STEP_LIMIT + Duration::from_secs(2), || {
        saw(COOKED_READY)
    }) {
        return Err(io::Error::other(
            "the signalled client did not return a cooked PTY",
        ));
    }
    input.write_all(b"owned cooked input\n")
}

#[test]
fn sigterm_restores_after_the_client_draws() {
    if let Some(root) = std::env::var_os(SIGTERM_PROBE_ROOT) {
        own_signalled_client(Path::new(&root));
        return;
    }

    let executable = std::env::current_exe().expect("current terminal test executable");
    let executable = executable.to_str().expect("UTF-8 executable path");
    let inner = format!(
        "stty sane rows 30 cols 100 && exec '{}' --exact {SIGTERM_PROBE_TEST} --nocapture",
        executable.replace('\'', "'\\''")
    );
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "sh", "-c", &inner]);
    }
    let state = isolate_terminal_command(&mut command);
    let root = state.path();
    std::fs::write(
        root.join("config/config.toml"),
        "[ui]\nmouse = true\n[profiles.qa]\nhost = \"127.0.0.1\"\nport = 1\n[keys]\ndismiss = \"ctrl+e\"\n",
    )
    .expect("write an isolated profile whose picker needs no database");
    let stdout = tempfile::NamedTempFile::new_in(root).expect("private display capture");
    let mut stderr = tempfile::tempfile().expect("private script stderr capture");
    let controller = command
        .env(SIGTERM_PROBE_ROOT, root)
        .env("TERM", "xterm-256color")
        .stdin(Stdio::piped())
        .stdout(stdout.reopen().expect("open private display capture"))
        .stderr(stderr.try_clone().expect("open script stderr capture"))
        .spawn();
    let mut controller = match controller {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return;
        }
        Err(error) => panic!("start the controller inside a Unix PTY: {error}"),
    };
    let mut input = controller.stdin.take().expect("PTY input");
    let drive = drive_sigterm_pty(root, stdout.path(), &mut controller, &mut input);
    let (status, timed_out) =
        wait_for_owned_child(&mut controller, 2 * PTY_STEP_LIMIT + Duration::from_secs(5));
    let session = std::fs::read_to_string(stdout.path()).expect("read owned PTY transcript");
    let stderr = captured_bytes(&mut stderr);
    assert!(
        drive.is_ok() && !timed_out && status.success(),
        "drive={drive:?}, status={status}, timeout={timed_out}; stderr={:?}; PTY={session:?}",
        String::from_utf8_lossy(&stderr)
    );
    assert_clean_terminal_restoration(&session);

    let teardown = ["\x1b[?25h", "\x1b[?1000l", "\x1b[?2004l", "\x1b[?1049l"]
        .map(|sequence| session.rfind(sequence).expect("restore sequence"));
    assert!(teardown.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(session.contains("owned cooked input"));
}

fn resolve_live_uri(env_var: &str) -> Option<String> {
    let uri = std::env::var(env_var).ok()?;
    if uri.is_empty() {
        return None;
    }
    let uri = if uri.contains(":ignatius_test_password_do_not_use@") {
        uri.replace(
            ":ignatius_test_password_do_not_use@",
            ":not-a-real-password-disposable-container@",
        )
    } else {
        uri
    };
    // Only the TLS server has a certificate to check. The variable says which
    // server this is; its port does not.
    Some(if env_var == TLS_URI {
        live_tls::verifying_the_certificate(&uri)
    } else {
        live_tls::with_absolute_root_certificate(&uri)
    })
}

/// Runs the client against a server, drives it, and quits.
fn run_live_pty(
    (cols, rows): (u16, u16),
    uri: &str,
    drive: impl FnOnce(&mut Child, &Path) -> io::Result<()>,
) -> Option<String> {
    if Command::new("script").arg("--version").output().is_err()
        && Command::new("script").arg("-h").output().is_err()
    {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return None;
    }

    let binary = env!("CARGO_BIN_EXE_ignatius");
    let inner = format!("stty rows {rows} cols {cols}; exec {binary} connect '{uri}'");

    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "sh", "-c", &inner]);
    }
    command.current_dir(env!("CARGO_MANIFEST_DIR"));

    let _state = isolate_terminal_command(&mut command);
    let stdout = tempfile::NamedTempFile::new().expect("private PTY stdout capture");
    let mut stderr = tempfile::tempfile().expect("private PTY stderr capture");
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(stdout.reopen().expect("PTY stdout capture"))
        .stderr(stderr.try_clone().expect("PTY stderr capture"))
        .spawn()
        .expect("spawn live client under a pty");

    let drive =
        drive(&mut child, stdout.path()).and_then(|()| quit_client(&mut child, stdout.path()));
    let (status, timed_out) = wait_for_owned_child(&mut child, limit_after(&drive));
    let stdout = std::fs::read(stdout.path()).expect("read owned PTY display");
    let stderr = captured_bytes(&mut stderr);

    drive.expect("drive the live client");

    assert!(
        !timed_out,
        "the owned live PTY child exceeded its deadline: {:?}",
        String::from_utf8_lossy(&stderr)
    );
    assert!(
        status.success(),
        "the live client did not exit cleanly: {:?}",
        String::from_utf8_lossy(&stderr)
    );
    Some(String::from_utf8_lossy(&stdout).into_owned())
}

#[test]
fn live_postgres_pty_workbench_connects_queries_and_restores_across_viewport_matrix() {
    let Some(uri) = resolve_live_uri("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };

    // 1. Full layout (100x30): connects, runs query buffer with Ctrl+R, verifies output, restores
    let full = run_live_pty((100, 30), &uri, |child, display| {
        wait_for_pty_screen(child, display, &["current_database()", "public", "Ready"])?;
        send_pty_input(child, b"\x12")?; // Ctrl+R: run buffer
        wait_for_pty_screen(child, display, &["1 row"]).map(drop)
    });
    if let Some(session) = full {
        assert!(session.contains("Ignatius"), "interface rendered in 100x30");
        assert!(
            session.contains("1 row"),
            "the query ran and showed its row: {session}"
        );
        assert_clean_terminal_restoration(&session);
    }

    // 2. Standard VT100 viewport (80x24): connects, renders workbench, restores cleanly
    let vt100 = run_live_pty((80, 24), &uri, |child, display| {
        wait_for_pty_screen_at(child, display, (80, 24), &["Ignatius", "Ready"]).map(drop)
    });
    if let Some(session) = vt100 {
        assert!(session.contains("Ignatius"), "interface rendered in 80x24");
        assert_clean_terminal_restoration(&session);
    }

    // 3. Compact viewport (60x20): connects, renders compact layout, restores cleanly
    let compact = run_live_pty((60, 20), &uri, |child, display| {
        wait_for_pty_screen_at(child, display, (60, 20), &["ignatius_demo"]).map(drop)
    });
    if let Some(session) = compact {
        assert!(
            session.contains("ignatius_demo") || session.contains("Editor"),
            "compact interface rendered in 60x20: {session}"
        );
        assert_clean_terminal_restoration(&session);
    }

    // 4. Sub-minimum viewport (30x6): renders too-small notification, restores cleanly
    let too_small = run_live_pty((30, 6), &uri, |child, display| {
        wait_for_pty_screen_at(child, display, (30, 6), &["30x6"]).map(drop)
    });
    if let Some(session) = too_small {
        assert!(
            session.contains("30x6") || (session.contains("Terminal") && session.contains("small")),
            "too small notification rendered in 30x6: {session}"
        );
        assert_clean_terminal_restoration(&session);
    }
}

#[test]
fn live_postgres_tls_verify_full_pty_renders_trust_badge_and_restores_cleanly() {
    let Some(tls_uri) = resolve_live_uri(TLS_URI) else {
        eprintln!("skipping: IGNATIUS_TEST_PG_TLS_URI is not set");
        return;
    };

    let session = run_live_pty((100, 30), &tls_uri, |child, display| {
        wait_for_pty_screen(child, display, &["public", "Ready"])?;
        send_pty_input(child, b"\x10")?; // Ctrl+P: the command palette
        wait_for_pty_screen(child, display, &["Connection and auth details"])?;
        send_pty_input(child, b"\r")?; // The first entry opens the trust surface.
        wait_for_pty_screen(child, display, &["verify-full"]).map(drop)
    });

    if let Some(transcript) = session {
        assert!(transcript.contains("Ignatius"), "interface rendered");
        assert!(
            transcript.contains("TLS") && transcript.contains("verify-full"),
            "trust surface details rendered in transcript: {transcript}"
        );
        assert_clean_terminal_restoration(&transcript);
    }
}

fn wait_for_pty_screen(child: &mut Child, display: &Path, markers: &[&str]) -> io::Result<String> {
    wait_for_pty_screen_at(child, display, (100, 30), markers)
}

fn wait_for_pty_screen_at(
    child: &mut Child,
    display: &Path,
    (columns, rows): (u16, u16),
    markers: &[&str],
) -> io::Result<String> {
    let mut screen = String::new();
    if wait_for_pty_probe(child, PTY_STEP_LIMIT, || {
        let Ok(bytes) = std::fs::read(display) else {
            return false;
        };
        screen = pty_screen::rendered_screen(
            &String::from_utf8_lossy(&bytes),
            usize::from(columns),
            usize::from(rows),
            false,
        )
        .join("\n");
        markers.iter().all(|&marker| screen.contains(marker))
    }) {
        return Ok(screen);
    }
    Err(io::Error::other(format!(
        "PTY did not paint {markers:?}; last screen:\n{screen}"
    )))
}

fn send_pty_input(child: &mut Child, keys: &[u8]) -> io::Result<()> {
    child
        .stdin
        .as_mut()
        .ok_or_else(|| io::Error::other("PTY input is unavailable"))?
        .write_all(keys)
}

/// Quits, and answers the question about SQL that was typed and never run.
fn quit_client(child: &mut Child, display: &Path) -> io::Result<()> {
    send_pty_input(child, QUIT)?;
    let mut asked = false;
    wait_for_pty_probe(child, PTY_STEP_LIMIT, || {
        asked = std::fs::read(display)
            .is_ok_and(|bytes| pty_screen::asks_about_a_draft(&String::from_utf8_lossy(&bytes)));
        asked
    });
    if asked {
        send_pty_input(child, QUIT)?;
    }
    Ok(())
}

fn run_screen_pty(
    root: &Path,
    ready: &str,
    after_ready: impl FnOnce(&mut Child, &Path, &str) -> io::Result<()>,
) -> Option<()> {
    let inner = workbench_pty_mode_check();
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "/bin/sh", "-c", &inner]);
    }
    configure_terminal_command(&mut command, root);
    let stdout = tempfile::NamedTempFile::new_in(root).expect("private PTY display");
    let mut stderr = tempfile::tempfile_in(root).expect("private PTY stderr");
    let spawned = command
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm-256color")
        .env("IGNATIUS_TEST_PTY_BINARY", env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_TEST_PTY_TARGET", UNREACHABLE)
        .env_remove("IGNATIUS_NO_SETUP")
        .stdin(Stdio::piped())
        .stdout(stdout.reopen().expect("open private display writer"))
        .stderr(stderr.try_clone().expect("open private stderr writer"))
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return None;
        }
        Err(error) => panic!("spawn client under a PTY: {error}"),
    };

    let drive = wait_for_pty_screen(&mut child, stdout.path(), &[ready])
        .and_then(|screen| after_ready(&mut child, stdout.path(), &screen))
        .and_then(|()| quit_client(&mut child, stdout.path()));
    let (status, timed_out) = wait_for_owned_child(&mut child, limit_after(&drive));
    let out = std::fs::read(stdout.path()).expect("read owned PTY display");
    let transcript = String::from_utf8_lossy(&out).into_owned();
    let errors = captured_bytes(&mut stderr);
    assert!(
        drive.is_ok() && !timed_out && status.success(),
        "PTY drive failed: drive={drive:?}; timeout={timed_out}; status={status}; stderr={:?}; PTY={transcript:?}",
        String::from_utf8_lossy(&errors)
    );
    tty_attributes::check(&transcript).unwrap_or_else(|error| panic!("{error}\n{transcript}"));
    assert_clean_terminal_restoration(&transcript);
    Some(())
}

#[test]
fn ctrl_q_quits_from_the_painted_chord_guide_and_restores_the_terminal() {
    let state = tempfile::tempdir().expect("isolated chord guide state");
    let config = state.path().join("config");
    std::fs::create_dir(&config).expect("isolated chord guide config directory");
    std::fs::write(
        config.join("config.toml"),
        "[ui]\nmouse = true\nreduced-motion = true\n",
    )
    .expect("bypass first-run setup with a private configuration");

    let _ = run_screen_pty(state.path(), "Ctrl+Q", |child, display, _| {
        send_pty_input(child, b"\x0b")?; // Ctrl+K opens the guide.
        wait_for_pty_screen(
            child,
            display,
            &["Ctrl+K then", "Shrink the sidebar or editor share"],
        )?;
        // The harness sends a single Ctrl+Q once this painted frame is confirmed.
        Ok(())
    });
}

#[test]
fn first_run_studio_tuner_opens_writes_defaults_on_skip_and_does_not_reopen() {
    let state = tempfile::tempdir().expect("isolated first-run state");
    if run_screen_pty(state.path(), "Tune Ignatius", |child, display, _| {
        send_pty_input(child, b"\x1b")?;
        wait_for_pty_screen(
            child,
            display,
            &["Defaults saved", "Ctrl+P", "ignatius setup"],
        )?;
        Ok(())
    })
    .is_none()
    {
        return;
    }
    let config_file = state.path().join("config/config.toml");
    let written = std::fs::read_to_string(&config_file).expect("read written config.toml");
    assert!(written.contains("theme = \"atelier\""));

    run_screen_pty(state.path(), "Ctrl+Q", |_, _, screen| {
        if screen.contains("Tune Ignatius") {
            return Err(io::Error::other(format!(
                "Studio Tuner must not auto-open once config.toml exists:\n{screen}"
            )));
        }
        Ok(())
    })
    .expect("script remained available for the second launch");
}

#[test]
fn first_run_studio_tuner_reports_a_failed_default_write_and_restores() {
    let state = tempfile::tempdir().expect("isolated first-run failure state");
    let config_file = state.path().join("config/config.toml");
    let Some(()) = run_screen_pty(state.path(), "Tune Ignatius", |child, display, _| {
        // Keep startup clean, then force a deterministic write failure before Esc.
        std::fs::create_dir(&config_file)?;
        send_pty_input(child, b"\x1b")?;
        let screen = wait_for_pty_screen(
            child,
            display,
            &[
                "Could not save defaults",
                "Built-in defaults apply for this session.",
            ],
        )?;
        if screen.contains("Defaults saved") || screen.contains("DEFAULT PROFILE READY") {
            return Err(io::Error::other(format!(
                "the tuner reported success after a failed write:\n{screen}"
            )));
        }
        Ok(())
    }) else {
        return;
    };
    assert!(
        config_file.is_dir(),
        "the failed write must preserve the directory"
    );
}

/// Wait for an actual Run to finish even when both consecutive commands show
/// the same result summary, as BEGIN and SET TRANSACTION do.
fn run_transaction_editor_sql(
    child: &mut Child,
    display: &Path,
    erase: usize,
    sql: &str,
    expected: &[&str],
) -> io::Result<()> {
    let mut edit = b"\x1b[1;5H".to_vec(); // Ctrl+Home
    edit.extend(b"\x1b[3~".repeat(erase)); // Delete
    edit.extend_from_slice(sql.as_bytes());
    send_pty_input(child, &edit)?;
    wait_for_pty_screen(child, display, &[&format!(" 1 |{sql}")])?;

    let start = std::fs::read(display)?.len();
    send_pty_input(child, b"\x12")?; // Ctrl+R runs just this editor buffer.
    let mut screen = String::new();
    let completed = wait_for_pty_probe(child, PTY_STEP_LIMIT, || {
        let Ok(bytes) = std::fs::read(display) else {
            return false;
        };
        let transcript = String::from_utf8_lossy(&bytes);
        screen = pty_screen::rendered_screen(&transcript, 100, 30, false).join("\n");
        // The first R can be shared with the previous Ready footer. The
        // transcript keeps the busy redraw even if polling missed that frame.
        bytes
            .get(start..)
            .is_some_and(|new| new.windows(6).any(|word| word == b"unning"))
            && screen
                .lines()
                .last()
                .is_some_and(|line| line.contains("Ready"))
            && screen.contains("Completed")
            && !screen.contains("[TX FAILED]")
            && expected.iter().all(|marker| screen.contains(marker))
            && (!expected.contains(&"Autocommit") || !screen.contains("[TX ACTIVE]"))
    });
    if completed {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "expected {sql:?} to complete with {expected:?}; last screen:\n{screen}"
    )))
}

fn drive_transaction_setup(child: &mut Child, display: &Path) -> io::Result<()> {
    wait_for_pty_screen(
        child,
        display,
        &["SELECT current_database()", "public", "Ready"],
    )?;
    // Checking completion is local. Wait for the startup object tree and the
    // completion snapshot to finish before opening the transaction.
    send_pty_input(child, b"\x0b ")?; // Ctrl+K, then Space
    let loaded = wait_for_pty_probe(child, PTY_STEP_LIMIT, || {
        // `loading snapshot` ends the same way, so the time has to follow the word.
        let bytes = std::fs::read(display).unwrap_or_default();
        pty_screen::rendered_screen(&String::from_utf8_lossy(&bytes), 100, 30, false)
            .iter()
            .filter_map(|line| line.split_once("snapshot "))
            .any(|(_, time)| time.starts_with(|first: char| first.is_ascii_digit()))
    });
    if !loaded {
        return Err(io::Error::other("the completion snapshot did not load"));
    }
    send_pty_input(child, b"\x05")?; // Isolated Ctrl+E dismiss binding.

    const SHOW: &str = "SHOW transaction_isolation;";
    let mut erase = 160; // The documented two-line starter buffer.
    for (sql, expected) in [
        (
            "SET default_transaction_isolation TO 'read committed';",
            &["Autocommit"][..],
        ),
        (SHOW, &["read committed", "Autocommit"][..]),
        ("BEGIN;", &["[TX ACTIVE]", "In transaction"][..]),
        (
            "SET TRANSACTION ISOLATION LEVEL SERIALIZABLE;",
            &["[TX ACTIVE]", "In transaction"][..],
        ),
        (
            SHOW,
            &["transaction_isolation", "serializable", "[TX ACTIVE]"][..],
        ),
        ("ROLLBACK;", &["Autocommit"][..]),
        (
            SHOW,
            &["transaction_isolation", "read committed", "Autocommit"][..],
        ),
    ] {
        run_transaction_editor_sql(child, display, erase, sql, expected)?;
        erase = sql.len();
    }
    Ok(())
}

#[test]
fn live_postgres_pty_can_set_isolation_after_a_separate_begin() {
    let Some(uri) = resolve_live_uri("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    run_live_workbench(&uri, drive_transaction_setup);
}

/// Runs the workbench under a PTY, drives it, quits, and checks the teardown.
fn run_live_workbench(uri: &str, drive: impl FnOnce(&mut Child, &Path) -> io::Result<()>) {
    let inner = workbench_pty_mode_check();
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "sh", "-c", &inner]);
    }
    let state = isolate_terminal_command(&mut command);
    std::fs::write(
        state.path().join("config/config.toml"),
        "[ui]\ncompletion = false\nreduced-motion = true\nmouse = true\n[keys]\ndismiss = \"ctrl+e\"\n",
    )
    .expect("write isolated live workbench config");
    let display = tempfile::NamedTempFile::new_in(state.path()).expect("private live display");
    let spawned = command
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm-256color")
        .env("IGNATIUS_TEST_PTY_BINARY", env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_TEST_PTY_TARGET", uri)
        .stdin(Stdio::piped())
        .stdout(display.reopen().expect("open private display writer"))
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return;
        }
        Err(error) => panic!("spawn live workbench under a PTY: {error}"),
    };

    let drive = drive(&mut child, display.path());
    // Try the ordinary exit even when a SQL or screen assertion failed. This
    // also closes the session and rolls back any unfinished transaction.
    let quit = quit_client(&mut child, display.path());
    let (status, timed_out) = wait_for_owned_child(&mut child, PTY_STEP_LIMIT);
    let bytes = std::fs::read(display.path()).expect("read owned live display");
    let transcript = String::from_utf8_lossy(&bytes);
    let attributes = tty_attributes::check(&transcript);
    assert!(
        quit.is_ok() && !timed_out && status.success() && attributes.is_ok(),
        "live workbench teardown: quit={quit:?}, timeout={timed_out}, status={status}, attributes={attributes:?}; drive={drive:?}"
    );
    assert_clean_terminal_restoration(&transcript);
    drive.expect("drive the live workbench");
}

/// The fixture behind a proxy that pools by transaction.
fn pooled_with_one_session(uri: &str) -> String {
    let (scheme_and_user, server_and_name) = uri.split_once('@').expect("userinfo");
    let (server, name) = server_and_name.split_once('/').expect("a database");
    let name = name.split('?').next().expect("a database");
    let address = pooler::start(server, 1, 1, pooler::Lends::Transaction);
    format!("{scheme_and_user}@{address}/{name}?sslmode=disable")
}

/// Says why, sends nothing, and does not take the connection for a lost one.
#[test]
fn live_postgres_pty_refuses_a_setting_that_a_proxy_would_share() {
    let Some(uri) = resolve_live_uri("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    run_live_workbench(&pooled_with_one_session(&uri), |child, display| {
        wait_for_pty_screen(child, display, &["extensions", "Ready"])?;
        send_pty_input(child, b"\x10")?; // Ctrl+P
        wait_for_pty_screen(child, display, &["Command palette"])?;
        send_pty_input(child, b"session read-only")?;
        wait_for_pty_screen(child, display, &["Toggle PostgreSQL session read-only"])?;
        send_pty_input(child, b"\r")?;
        let screen = wait_for_pty_screen(child, display, &["read-only was not changed"])?;
        if screen.contains("onnection lost") {
            return Err(io::Error::other(screen));
        }
        run_transaction_editor_sql(
            child,
            display,
            0,
            "SHOW default_transaction_read_only;",
            &["default_transaction_read_only", "off", "Autocommit"],
        )
    });
}

/// The object tree's connection asks for read-only and two time limits without
/// being told to. Behind a proxy that pools by transaction, the next client got
/// them, and its writes failed.
#[test]
fn live_postgres_pty_object_tree_leaves_a_shared_server_session_alone() {
    let Some(uri) = resolve_live_uri("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let pooled = pooled_with_one_session(&uri);
    let found = || {
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .args(["query", &pooled, "--format", "csv", "-c"])
            .arg(
                "SELECT current_setting('default_transaction_read_only') AS read_only, \
                 current_setting('statement_timeout') AS statement, \
                 current_setting('lock_timeout') AS lock, pg_backend_pid() AS pid",
            )
            .output()
            .expect("run through the pooler");
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    let before = found();
    assert!(before.contains("\noff,0,0,"), "{before}");
    run_live_workbench(&pooled, |child, display| {
        // Only the tree shows this, once its own connection has read the catalogue.
        // "public" is in the status bar before that.
        wait_for_pty_screen(child, display, &["extensions", "Ready"])?;
        // Asked while the client is open. If it quits during a query, the pooler
        // closes the session, and there is nothing left to look at.
        let after = found();
        if after == before {
            Ok(())
        } else {
            Err(io::Error::other(format!("before: {before}after: {after}")))
        }
    });
}

#[test]
fn live_postgres_pty_routine_runner_keeps_a_write_only_with_rollback_off() {
    use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
    use ignatius::query::result::{ExecutionStatus, JobId};

    let Some(uri) = resolve_live_uri("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &ignatius::config::Config::default().connection,
    )
    .expect("synthetic target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let session = runtime
        .block_on(ignatius::postgres::session::connect(
            &target,
            Duration::from_secs(60),
        ))
        .expect("fixture connects");
    let sql = |sql: &str| {
        let done = runtime.block_on(session.execute(sql, 10, JobId(9_960)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
        done
    };
    // The list is sorted by schema, so this procedure is the selected row.
    let schema = format!("a0_routine_pty_{}", std::process::id());
    sql(&format!(
        "CREATE SCHEMA {schema};
         CREATE TABLE {schema}.log (note text);
         CREATE PROCEDURE {schema}.record_write(note text) LANGUAGE sql
             AS 'INSERT INTO {schema}.log VALUES (note)';
         CREATE FUNCTION {schema}.stamp() RETURNS trigger LANGUAGE plpgsql
             AS 'BEGIN RETURN NEW; END';
         CREATE FUNCTION {schema}.three() RETURNS TABLE (a text, b text, c text)
             LANGUAGE sql AS $$ VALUES (NULL, '', 'NULL') $$;"
    ));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_live_workbench(&uri, |child, display| {
            // The tree lists schemas only once both connections are up.
            wait_for_pty_screen(child, display, &["a0_routine_pty", "> public", "Ready"])?;
            send_pty_input(child, b"\x0b(")?; // Ctrl+K, then (
            wait_for_pty_screen(child, display, &["> a0_rout", "record_write", "PROCEDURE"])?;
            send_pty_input(child, b"2s")?;
            wait_for_pty_screen(child, display, &["Live Commit", "not set, sends NULL"])?;
            // The value holds the screen's own keys, and Enter only keeps it.
            send_pty_input(child, b"vr s'1")?;
            wait_for_pty_screen(child, display, &["= r s'1", "Keep value"])?;
            send_pty_input(child, b"\r")?;
            wait_for_pty_screen(
                child,
                display,
                &["= 'r s'1'", "Live Commit", "[v] Type value"],
            )?;
            send_pty_input(child, b"r")?;
            wait_for_pty_screen(child, display, &["Execution Succeeded", "[Committed]"])?;
            send_pty_input(child, b"s")?;
            wait_for_pty_screen(child, display, &["Safe Rollback"])?;
            send_pty_input(child, b"r")?;
            wait_for_pty_screen(
                child,
                display,
                &["Status: Routine call failed", "read-only transaction"],
            )?;
            // A profile samples the routine on that connection too.
            send_pty_input(child, b"p")?;
            wait_for_pty_screen(
                child,
                display,
                &[
                    ".record_write(text)",
                    "Sample call failed: cannot execute INSERT in a read-only transaction",
                    "ignatius profile-routine",
                ],
            )?;
            // The next routine is a trigger function, which is not sampled at all.
            send_pty_input(child, b"1j")?;
            wait_for_pty_screen(child, display, &["> a0_rout", "Routines (2 of "])?;
            send_pty_input(child, b"p")?;
            wait_for_pty_screen(
                child,
                display,
                &[
                    ".stamp()",
                    "Sample call not made: only a trigger can run this function",
                    "The code checks found no issues.",
                ],
            )?;
            // The next routine, whose three values must not look the same.
            send_pty_input(child, b"1j")?;
            wait_for_pty_screen(child, display, &["> a0_rout", "Routines (3 of "])?;
            send_pty_input(child, b"2r")?;
            wait_for_pty_screen(child, display, &["ROW: NULL ", " '' ", " 'NULL'"])?;
            send_pty_input(child, b"\x05") // The isolated dismiss binding.
        });
    }));
    let written = sql(&format!("SELECT string_agg(note, '|') FROM {schema}.log"));
    sql(&format!("DROP SCHEMA {schema} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
    assert_eq!(
        written.statements[0].result_set.as_ref().unwrap().rows[0][0],
        ignatius::query::Cell::Text("r s'1".into()),
        "the call with rollback off is kept with its value, and the other one is not"
    );
}

/// Drops a table made in the shared fixture, even when a test panics.
struct SharedTable<'a> {
    runtime: &'a tokio::runtime::Runtime,
    owner: &'a ignatius::postgres::Session,
    name: &'a str,
}

impl Drop for SharedTable<'_> {
    fn drop(&mut self) {
        let job = ignatius::query::result::JobId(9901);
        self.runtime.block_on(async {
            self.owner.execute("ROLLBACK", 10, job).await;
            let drop = format!("DROP TABLE IF EXISTS public.{}", self.name);
            self.owner.execute(&drop, 10, job).await;
        });
    }
}

/// The object tree's session stops waiting for a lock after five seconds, and
/// maintenance used to run there. It now waits as long as the query connection
/// allows, and the tree's session stays free to answer the progress tab.
#[test]
fn live_postgres_pty_maintenance_outlasts_the_object_tree_limits() {
    use ignatius::connection::target::DEFAULT_OBJECT_TREE_LOCK_TIMEOUT;
    use ignatius::query::result::{ExecutionStatus, JobId};

    let Some(uri) = resolve_live_uri("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let target = ignatius::connection::resolve(
        Some(&uri),
        &ignatius::connection::ConnectionArgs::default(),
        &ignatius::connection::EnvSnapshot::default(),
        &ignatius::config::Config::default().connection,
    )
    .expect("synthetic fixture target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let open = || {
        runtime
            .block_on(ignatius::postgres::connect(&target, Duration::ZERO))
            .expect("disposable fixture connects")
    };
    let (holder, watcher) = (open(), open());
    let run = |session: &ignatius::postgres::Session, sql: &str| {
        let execution = runtime.block_on(session.execute(sql, 10, JobId(9900)));
        assert_eq!(
            execution.status,
            ExecutionStatus::Succeeded,
            "{execution:?}"
        );
        let rows = &execution.statements.last()?.result_set.as_ref()?.rows;
        rows.first()?.first()?.raw().map(str::to_owned)
    };

    let table = format!("maintenance_pty_{}", std::process::id());
    let _cleanup = SharedTable {
        runtime: &runtime,
        owner: &holder,
        name: &table,
    };
    run(
        &holder,
        &format!(
            "CREATE TABLE public.{table} (id integer); \
             INSERT INTO public.{table} SELECT generate_series(1, 10)"
        ),
    );
    let file = format!("SELECT pg_relation_filenode('public.{table}')");
    let before = run(&watcher, &file);
    run(
        &holder,
        &format!("BEGIN; LOCK TABLE public.{table} IN ACCESS SHARE MODE"),
    );

    run_live_workbench(&uri, |child, display| {
        wait_for_pty_screen(
            child,
            display,
            &["SELECT current_database()", "public", "Ready"],
        )?;
        send_pty_input(child, b"\x0b>")?; // Ctrl+K, then >
        wait_for_pty_screen(child, display, &["[1] Pub/Sub Monitor"])?;
        send_pty_input(child, b"2")?;
        wait_for_pty_screen(
            child,
            display,
            &[
                "Target: Not chosen",
                "Time Limits: statement_timeout none, lock_timeout none",
            ],
        )?;
        send_pty_input(child, b"v")?;
        wait_for_pty_screen(child, display, &["Operation: VACUUM (FULL"])?;
        send_pty_input(child, b"t")?;
        wait_for_pty_screen(child, display, &["Maintenance target"])?;
        send_pty_input(child, format!("public.{table}\r").as_bytes())?;
        wait_for_pty_screen(child, display, &[&format!(r#""public"."{table}";"#)])?;
        send_pty_input(child, b"\r")?;
        wait_for_pty_screen(child, display, &["Running: VACUUM (FULL"])?;
        let sent = Instant::now();

        // The server's own view of which connection is waiting for the lock.
        let waiting = format!(
            "SELECT application_name || ' ' || coalesce(wait_event_type, '-') \
             FROM pg_catalog.pg_stat_activity \
             WHERE query LIKE 'VACUUM%{table}%' AND pid <> pg_backend_pid()"
        );
        let mut seen = None;
        while seen.as_deref() != Some("ignatius Lock") && sent.elapsed() < PTY_STEP_LIMIT {
            std::thread::sleep(Duration::from_millis(100));
            seen = run(&watcher, &waiting);
        }
        if seen.as_deref() != Some("ignatius Lock") {
            return Err(io::Error::other(format!("waiting backend: {seen:?}")));
        }

        send_pty_input(child, b"3r")?;
        wait_for_pty_screen(child, display, &["Status: Progress updated"])?;
        send_pty_input(child, b"2")?;
        std::thread::sleep(
            (DEFAULT_OBJECT_TREE_LOCK_TIMEOUT + Duration::from_secs(1))
                .saturating_sub(sent.elapsed()),
        );
        wait_for_pty_screen(child, display, &["Running: VACUUM (FULL"])?;
        run(&holder, "ROLLBACK");
        wait_for_pty_screen(child, display, &["Maintenance completed successfully"])?;
        if run(&watcher, &file) == before {
            return Err(io::Error::other("VACUUM FULL did not rewrite the table"));
        }
        Ok(())
    });
}
