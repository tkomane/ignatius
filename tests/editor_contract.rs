//! Acceptance contract for the editor and completion.
//!
//! This deliberately drives the editor through `Message::Action` and the
//! reducer rather than calling `Editor` methods directly. The Unix case also
//! proves the same eight-line journey and completion through a real keymap
//! and PTY.

#![allow(clippy::print_stderr)]

use ignatius::app::{Action, Direction, Effect, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::postgres::{SessionInfo, TlsState};

#[cfg(unix)]
use std::{
    io::{self, Write as _},
    path::Path,
    process::{Child, ExitStatus},
    time::{Duration, Instant},
};

#[cfg(unix)]
#[path = "support/pty_screen.rs"]
mod pty_screen;

const CORRECTED_SQL: &str = r#"SELECT
    o.id,
    o.customer_id,
    o.total,
    o.created_at,
    o.status
FROM orders AS o
ORDER BY o.created_at DESC;"#;

fn connected_model() -> Model {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "local@localhost:5432/orders".to_owned(),
            database: "orders".to_owned(),
            user: "app".to_owned(),
            server_version: "18.4".to_owned(),
            backend_pid: "t016".to_owned(),
            search_path: "public".to_owned(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Local,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );
    model
}

fn action(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn type_text(model: &mut Model, text: &str) {
    for ch in text.chars() {
        assert!(action(model, Action::Insert(ch)).is_empty());
    }
}

fn type_line(model: &mut Model, text: &str) {
    type_text(model, text);
    assert!(action(model, Action::Activate).is_empty());
}

#[test]
fn an_eight_line_statement_can_be_typed_corrected_navigated_and_run() {
    let mut model = connected_model();

    // Enter after an indented line should carry only that line's leading
    // indentation to the next line. The final line is intentionally left open
    // so the journey can navigate back before running the whole buffer.
    type_line(&mut model, "SELECT");
    type_line(&mut model, "    o.id,");
    type_line(&mut model, "o.custmoer_id,");
    type_line(&mut model, "o.total,");
    type_line(&mut model, "o.created_at,");
    type_line(&mut model, "o.status");

    // The inherited four spaces are removed before the top-level FROM clause.
    // Backspace, not DeleteForward: an indenting Enter leaves the cursor after
    // the spaces it copied, so forward-delete at the end of the buffer removes
    // nothing. This step was written while Enter still inserted a bare newline,
    // when the cursor did sit at the start of an empty line and both keys were
    // no-ops that happened to leave the right text behind.
    for _ in 0..4 {
        action(&mut model, Action::Backspace);
    }
    type_line(&mut model, "FROM orders AS o");
    type_text(&mut model, "ORDER BY o.created_at DESC;");

    assert_eq!(model.editor.line_count(), 8);
    assert_eq!(
        model.editor.text(),
        r#"SELECT
    o.id,
    o.custmoer_id,
    o.total,
    o.created_at,
    o.status
FROM orders AS o
ORDER BY o.created_at DESC;"#,
        "the reducer path must preserve indentation while typing the eight lines"
    );

    // Go to line three, delete the transposed character, and insert it after
    // the following character. Four inherited spaces plus `o.cust` put the
    // cursor immediately before the transposed `m`. No line is retyped.
    action(&mut model, Action::MoveBufferStart);
    action(&mut model, Action::Move(Direction::Down));
    action(&mut model, Action::Move(Direction::Down));
    for _ in 0..10 {
        action(&mut model, Action::Move(Direction::Right));
    }
    action(&mut model, Action::DeleteForward);
    action(&mut model, Action::Move(Direction::Right));
    action(&mut model, Action::Insert('m'));
    assert_eq!(model.editor.text(), CORRECTED_SQL);

    action(&mut model, Action::MoveBufferEnd);
    assert_eq!(model.editor.cursor(), CORRECTED_SQL.len());
    assert_eq!(model.editor.position().0, 8);

    let effects = action(&mut model, Action::RunBuffer);
    let [Effect::Execute { job, sql }] = effects.as_slice() else {
        panic!("running the corrected buffer must emit one Execute effect: {effects:?}");
    };
    assert_eq!(sql, CORRECTED_SQL);
    assert_eq!(model.phase.job(), Some(*job));
}

#[test]
fn moving_between_edits_starts_a_new_undo_group() {
    let mut model = connected_model();

    type_text(&mut model, "abc");
    action(&mut model, Action::MoveBufferStart);
    type_text(&mut model, "X");

    action(&mut model, Action::Undo);
    assert_eq!(model.editor.text(), "abc");

    action(&mut model, Action::Redo);
    assert_eq!(model.editor.text(), "Xabc");
}

#[cfg(unix)]
fn clear_starter_sql() -> Vec<u8> {
    let mut input = b"\x1b[1;5H".to_vec();
    // The interactive runtime opens with its documented starter query. Clear
    // it through the same key path a user has: Ctrl+Home, then Delete.
    for _ in 0..160 {
        input.extend_from_slice(b"\x1b[3~");
    }
    input
}

#[cfg(unix)]
fn drive_eight_lines(child: &mut Child, _: &Path, _: &Path) -> io::Result<()> {
    let mut input = clear_starter_sql();
    // After five Up keys and Home, four inherited spaces plus `o.cust` put the
    // cursor immediately before the transposed `m` on line three.
    input.extend_from_slice(
        b"SELECT\r\
\x20\x20\x20\x20o.id,\r\
o.custmoer_id,\r\
o.total,\r\
o.created_at,\r\
o.status\r\
\x7f\x7f\x7f\x7f\
FROM orders AS o\r\
ORDER BY o.created_at DESC;\
\x1b[A\x1b[A\x1b[A\x1b[A\x1b[A\x1b[H\
\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[3~\x1b[Cm",
    );
    send_editor_keys(child, &input)
}

#[cfg(unix)]
fn send_editor_keys(child: &mut Child, input: &[u8]) -> io::Result<()> {
    // Keep stdin open until script exits so EOF cannot race the input.
    let stdin = child
        .stdin
        .as_mut()
        .ok_or_else(|| io::Error::other("editor PTY stdin is unavailable"))?;
    stdin.write_all(input)?;
    stdin.flush()
}

#[cfg(unix)]
fn wait_for_editor_frame(
    child: &mut Child,
    display: &Path,
    expected: &str,
    ready: impl FnMut(&str) -> bool,
) -> io::Result<()> {
    wait_for_editor_frame_at_size(child, display, (100, 30), None, expected, ready)
}

#[cfg(unix)]
fn wait_for_editor_frame_at_size(
    child: &mut Child,
    display: &Path,
    (columns, rows): (usize, usize),
    draw_after: Option<usize>,
    expected: &str,
    mut ready: impl FnMut(&str) -> bool,
) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "editor PTY exited before painting {expected}: {status}"
            )));
        }
        let display = std::fs::read(display)?;
        // The warning hides the cursor on every draw, including when its text
        // is unchanged. Wait for the post-input draw before resizing again.
        const CURSOR_HIDDEN: &[u8] = b"\x1b[?25l";
        let drew_frame = draw_after.is_none_or(|offset| {
            display.get(offset..).is_some_and(|bytes| {
                bytes
                    .windows(CURSOR_HIDDEN.len())
                    .any(|window| window == CURSOR_HIDDEN)
            })
        });
        let screen =
            pty_screen::rendered_screen(&String::from_utf8_lossy(&display), columns, rows, false);
        let rendered = screen.join("\n");
        if drew_frame && ready(&rendered) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("editor PTY did not paint {expected}:\n{rendered}"),
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn quit_editor_in_pty(child: &mut Child, display: &Path) -> io::Result<ExitStatus> {
    send_editor_keys(child, b"\x11")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut answered = false;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        // SQL that was typed and never run is asked about once.
        if !answered {
            let transcript = std::fs::read(display)?;
            if pty_screen::asks_about_a_draft(&String::from_utf8_lossy(&transcript)) {
                send_editor_keys(child, b"\x11")?;
                answered = true;
            }
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the editor did not exit after Ctrl+Q",
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn run_editor_in_pty(
    config: Option<&str>,
    drive: impl FnOnce(&mut Child, &Path, &Path) -> io::Result<()>,
) -> Option<String> {
    use std::process::{Command, Stdio};

    const UNREACHABLE: &str = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";
    const INNER: &str = r#"stty sane rows 30 cols 100 && tty > "$IGNATIUS_EDITOR_PTY_DEVICE" && exec "$IGNATIUS_EDITOR_PTY_BINARY" --ascii --color never --no-history connect "$IGNATIUS_EDITOR_PTY_TARGET""#;
    let state = tempfile::tempdir().expect("isolated editor PTY state");
    let config_dir = state.path().join("config");
    let data_dir = state.path().join("data");
    std::fs::create_dir(&config_dir).expect("isolated editor config directory");
    std::fs::create_dir(&data_dir).expect("isolated editor data directory");
    if let Some(config) = config {
        std::fs::write(config_dir.join("config.toml"), config).expect("private editor config");
    }
    let stdout = tempfile::NamedTempFile::new_in(state.path()).expect("private PTY display");
    let stderr = tempfile::NamedTempFile::new_in(state.path()).expect("private PTY stderr");
    let tty_record = state.path().join("tty-path");

    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", INNER, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "/bin/sh", "-c", INNER]);
    }
    for key in [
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
        "PGSSLROOTCERT",
        "PGSSLCERT",
        "PGSSLKEY",
        "PGREQUIRESSL",
        "PGCHANNELBINDING",
        "PGGSSENCMODE",
    ] {
        command.env_remove(key);
    }
    let spawned = command
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm-256color")
        .env("IGNATIUS_EDITOR_PTY_BINARY", env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_EDITOR_PTY_TARGET", UNREACHABLE)
        .env("IGNATIUS_EDITOR_PTY_DEVICE", &tty_record)
        .env("IGNATIUS_CONFIG_DIR", &config_dir)
        .env("IGNATIUS_DATA_DIR", &data_dir)
        .env("IGNATIUS_NO_SETUP", "1")
        .env_remove("IGNATIUS_LOG")
        .env_remove("RUST_LOG")
        // An explicit absent path prevents fallback to the user's .pgpass.
        .env("PGPASSFILE", state.path().join("missing.pgpass"))
        .stdin(Stdio::piped())
        .stdout(stdout.reopen().expect("open private PTY display writer"))
        .stderr(stderr.reopen().expect("open private PTY stderr writer"))
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return None;
        }
        Err(error) => panic!("spawn editor under a PTY: {error}"),
    };

    // The quit hint comes from the painted workbench, after raw mode and the
    // input thread are ready.
    let result = wait_for_editor_frame(&mut child, stdout.path(), "the workbench", |screen| {
        screen.contains("Ctrl+Q")
    })
    .and_then(|()| drive(&mut child, stdout.path(), &tty_record))
    .and_then(|()| quit_editor_in_pty(&mut child, stdout.path()));
    if result.is_err() && !matches!(child.try_wait(), Ok(Some(_))) {
        // End the still-owned PTY supervisor before leaving its private state.
        // Closing the master hangs up the foreground client exec'd above.
        let _ = child.kill();
        child.wait().expect("reap the failed editor PTY child");
    }
    let errors = std::fs::read(stderr.path()).expect("read private PTY stderr");
    let errors = String::from_utf8_lossy(&errors);
    let status = result.unwrap_or_else(|error| panic!("editor PTY failed: {error}; {errors}"));
    assert!(
        status.success(),
        "the PTY editor run did not exit cleanly: {status}; {errors}"
    );
    let display = std::fs::read(stdout.path()).expect("read private PTY display");
    Some(String::from_utf8_lossy(&display).into_owned())
}

#[cfg(unix)]
#[test]
fn a_real_pty_can_type_correct_and_render_the_eight_line_statement() {
    let Some(transcript) = run_editor_in_pty(None, drive_eight_lines) else {
        return;
    };

    let screen = pty_screen::rendered_screen(&transcript, 100, 30, false);
    let rendered = screen.join("\n");
    assert!(rendered.contains("SELECT"), "editor did not render SELECT");
    assert!(
        rendered.contains("    o.id,"),
        "editor did not render the explicitly indented second line: {rendered}"
    );
    assert!(
        rendered.contains("    o.customer_id,"),
        "the reducer path did not render inherited indentation after correction: {rendered}"
    );
    assert!(
        rendered.contains("FROM orders AS o"),
        "editor did not render the top-level FROM line"
    );
    // A substring match alone would pass on `    FROM orders AS o`, which is
    // what an unremoved inherited indent looks like. The clause is top level,
    // so say that rather than merely that the words are on the screen.
    assert!(
        !rendered.contains("    FROM orders AS o"),
        "the inherited indentation was not removed before the top-level FROM: {rendered}"
    );
    assert!(
        rendered.contains("ORDER BY o.created_at DESC;"),
        "editor did not render the final line"
    );
}

#[cfg(unix)]
fn drive_completion(child: &mut Child, display: &Path, _: &Path) -> io::Result<()> {
    const SQL: &str = "SELECT 'audit value';";
    const GUIDE: &str = "Ctrl+K then";
    const COMPLETION: &str = "No candidates for this position.";
    let intact_editor = |screen: &str| {
        screen.contains(SQL)
            && screen.contains("line 1, column 20")
            && !screen.contains(COMPLETION)
            && !screen.contains(GUIDE)
    };

    let mut input = clear_starter_sql();
    input.extend_from_slice(SQL.as_bytes());
    // Move twice left to put the cursor inside the literal. The explicit
    // popup then has a deterministic empty state without a PostgreSQL server.
    input.extend_from_slice(b"\x1b[D\x1b[D");
    send_editor_keys(child, &input)?;
    wait_for_editor_frame(child, display, "the SQL and its cursor", intact_editor)?;

    send_editor_keys(child, b"\x0b")?;
    wait_for_editor_frame(child, display, "the Space chord guide entry", |screen| {
        screen.contains(GUIDE)
            && screen.lines().any(|line| {
                line.split_once("Show schema completion")
                    .is_some_and(|(key, _)| key.trim_end().ends_with("Space"))
            })
    })?;

    for (key, expected) in [
        (b" ".as_slice(), "completion opened with the chord"),
        (b"\0".as_slice(), "completion opened with Ctrl+Space"),
    ] {
        send_editor_keys(child, key)?;
        wait_for_editor_frame(child, display, expected, |screen| {
            screen.contains(COMPLETION) && !screen.contains(GUIDE)
        })?;
        send_editor_keys(child, b"\x1b")?;
        wait_for_editor_frame(
            child,
            display,
            "the unchanged editor after Escape",
            intact_editor,
        )?;
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_real_pty_can_open_completion_with_the_space_chord_and_ctrl_space() {
    let Some(transcript) = run_editor_in_pty(Some("[ui]\ncompletion = false\n"), drive_completion)
    else {
        return;
    };

    for (on, off, mode) in [
        ("\x1b[?1049h", "\x1b[?1049l", "alternate screen"),
        ("\x1b[?2004h", "\x1b[?2004l", "bracketed paste"),
        ("\x1b[?25l", "\x1b[?25h", "cursor visibility"),
        ("\x1b[?1000h", "\x1b[?1000l", "mouse capture"),
    ] {
        assert!(
            transcript
                .find(on)
                .zip(transcript.rfind(off))
                .is_some_and(|(enable, disable)| enable < disable),
            "{mode} must be enabled and then restored"
        );
    }
}

#[cfg(unix)]
fn resize_editor_pty(tty_record: &Path, columns: &str, rows: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};

    let terminal = std::fs::read_to_string(tty_record)?;
    let device = std::fs::File::open(terminal.trim())?;
    let output = Command::new("stty")
        .args(["rows", rows, "cols", columns])
        .stdin(Stdio::from(device))
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "resize the owned editor PTY: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn drive_hidden_completion(child: &mut Child, display: &Path, tty_record: &Path) -> io::Result<()> {
    const TOO_SMALL: (usize, usize) = (30, 6);
    const SMALL_FRAME: &str = "Terminal too small";
    let warning = |screen: &str| {
        screen.contains(SMALL_FRAME)
            && screen.contains("Now 30x6, need 40x8")
            && screen.contains("Run: ignatius query")
            && !screen.contains("Ctrl+K then")
            && !screen.contains("> SELECT ")
    };
    let selected = |screen: &str| {
        screen.contains(" 1 |SEL ")
            && screen.contains("line 1, column 4")
            && screen.contains("> SELECT ")
    };

    let mut input = clear_starter_sql();
    input.extend_from_slice(b"SEL\x0b ");
    send_editor_keys(child, &input)?;
    wait_for_editor_frame(child, display, "the selected SELECT candidate", selected)?;

    resize_editor_pty(tty_record, "30", "6")?;
    wait_for_editor_frame_at_size(
        child,
        display,
        TOO_SMALL,
        None,
        "the small viewport",
        warning,
    )?;
    for (key, expected) in [
        (b"\r", "the warning after Enter"),
        (b"\x0b", "the warning after Ctrl+K"),
    ] {
        let draw_after = std::fs::read(display)?.len();
        send_editor_keys(child, key)?;
        wait_for_editor_frame_at_size(
            child,
            display,
            TOO_SMALL,
            Some(draw_after),
            expected,
            warning,
        )?;
    }

    resize_editor_pty(tty_record, "100", "30")?;
    wait_for_editor_frame(
        child,
        display,
        "the unchanged prefix and visible selection",
        selected,
    )?;
    send_editor_keys(child, b"\r")?;
    wait_for_editor_frame(
        child,
        display,
        "the accepted visible completion",
        |screen| {
            screen.contains(" 1 |SELECT ")
                && screen.contains("line 1, column 7")
                && !screen.contains("> SELECT ")
        },
    )?;
    send_editor_keys(child, b"\x1a")?;
    wait_for_editor_frame(
        child,
        display,
        "the prefix restored by one undo",
        |screen| screen.contains(" 1 |SEL ") && screen.contains("line 1, column 4"),
    )
}

#[cfg(unix)]
fn send_sgr_clicks(
    child: &mut Child,
    (column, row): (usize, usize),
    count: usize,
) -> io::Result<()> {
    let click = format!("\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m");
    send_editor_keys(child, click.repeat(count).as_bytes())
}

#[cfg(unix)]
fn wait_for_set_cell(child: &mut Child, display: &Path) -> io::Result<(usize, usize)> {
    let mut target = None;
    wait_for_editor_frame(child, display, "the painted SET completion row", |screen| {
        if !screen.contains("Connection failed")
            || !screen.contains(" 1 |SE ")
            || !screen.contains("line 1, column 3")
            || !screen.contains("> SELECT ")
        {
            return false;
        }
        target = screen.lines().enumerate().find_map(|(row, line)| {
            if !line.contains("keyword") {
                return None;
            }
            let column = line.find(" SET ")?;
            // SGR uses one-based coordinates. Target the first letter.
            Some((column + 2, row + 1))
        });
        target.is_some()
    })?;
    target.ok_or_else(|| io::Error::other("the rendered completion popup did not contain SET"))
}

#[cfg(unix)]
fn drive_mouse_completion(child: &mut Child, display: &Path, _: &Path) -> io::Result<()> {
    let mut input = clear_starter_sql();
    input.extend_from_slice(b"SE");
    input.extend_from_slice(b"\x0b ");
    send_editor_keys(child, &input)?;

    // SELECT can paint before the following SET row reaches the output file.
    let target = wait_for_set_cell(child, display)?;
    send_sgr_clicks(child, target, 1)?;
    wait_for_editor_frame(
        child,
        display,
        "the mouse-selected SET candidate",
        |screen| {
            screen.contains(" 1 |SE ")
                && screen.contains("line 1, column 3")
                && screen.lines().any(|line| line.contains("> SET "))
        },
    )?;

    // Reopen so proving the first click was nonmutating does not consume the
    // double-click interval on a busy runner.
    send_editor_keys(child, b"\x1b")?;
    wait_for_editor_frame(child, display, "the dismissed popup", |screen| {
        screen.contains(" 1 |SE ") && !screen.contains("> SET ")
    })?;
    send_editor_keys(child, b"\x0b ")?;
    let target = wait_for_set_cell(child, display)?;
    send_sgr_clicks(child, target, 2)?;
    wait_for_editor_frame(
        child,
        display,
        "the keyword inserted by double-click",
        |screen| {
            screen.contains(" 1 |SET ")
                && screen.contains("line 1, column 4")
                && !screen.contains("> SET ")
        },
    )?;

    send_editor_keys(child, b"\x1a")?;
    wait_for_editor_frame(child, display, "the prefix restored by undo", |screen| {
        screen.contains(" 1 |SE ") && screen.contains("line 1, column 3")
    })
}

#[cfg(unix)]
#[test]
fn a_real_pty_can_accept_completion_only_while_the_candidate_is_visible() {
    let _ = run_editor_in_pty(
        Some("[ui]\ncompletion = false\nreduced-motion = true\n"),
        drive_hidden_completion,
    );
}

#[cfg(unix)]
#[test]
fn a_real_pty_can_select_and_accept_completion_with_the_mouse() {
    let Some(transcript) = run_editor_in_pty(
        Some("[ui]\ncompletion = false\nreduced-motion = true\nmouse = true\n"),
        drive_mouse_completion,
    ) else {
        return;
    };
    let acquired = transcript.rfind("\x1b[?1006h").expect("SGR mouse enabled");
    let released = transcript.rfind("\x1b[?1006l").expect("SGR mouse disabled");
    assert!(released > acquired);
}
