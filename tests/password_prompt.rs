//! The password prompt, driven by hand through a real pseudo-terminal.
//!
//! Everything else about the prompt is proven by tests that never type a
//! password: the reducer's rules, the masking, and the refusal to ask a pipe.
//! None of that proves the one thing that matters most - that typing a password
//! actually opens the connection - and a promise nobody has ever exercised is
//! not evidence.
//!
//! So this runs the real binary under a pty, against the disposable container,
//! with the password removed from the target. The server asks, the test answers,
//! and the session opens. It also reads back everything the terminal received,
//! which is how the "not echoed" claim is checked rather than asserted.
//!
//! Unix only: the Windows equivalent needs ConPTY, and skipping is reported.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]
#![cfg(unix)]

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Splits the test URI into a target with no password, and the password.
///
/// The container's credentials are synthetic and defined in `docker/dev.env`;
/// nothing here ever touches a real database.
fn target_and_password() -> Option<(String, String)> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|u| !u.is_empty())?;
    let (scheme, rest) = uri.split_once("://")?;
    let (userinfo, host_and_db) = rest.split_once('@')?;
    let (user, password) = userinfo.split_once(':')?;
    Some((
        format!("{scheme}://{user}@{host_and_db}"),
        password.to_owned(),
    ))
}

/// Only something that never happens reaches this, however slow the machine is.
const LIMIT: Duration = Duration::from_secs(60);

/// What is typed once the terminal shows `after`.
struct Answer<'a> {
    after: &'a str,
    /// Typed only once the terminal no longer echoes.
    hidden: bool,
    typed: String,
}

/// Whether the terminal at `tty` has stopped echoing what is typed.
fn echo_is_off(tty: &Path) -> bool {
    let Ok(device) = std::fs::read_to_string(tty).and_then(|name| File::open(name.trim())) else {
        return false;
    };
    let flags = Command::new("stty")
        .arg("-a")
        .stdin(device)
        .output()
        .expect("read the flags of the owned terminal");
    String::from_utf8_lossy(&flags.stdout)
        .split(|c: char| c.is_whitespace() || c == ';')
        .any(|flag| flag == "-echo")
}

/// Runs plain mode under a pty, answers what it asks, and returns the transcript.
fn converse(
    target: &str,
    password: Option<&str>,
    answers: &[Answer<'_>],
) -> Option<(String, bool)> {
    if Command::new("script").arg("--version").output().is_err()
        && Command::new("script").arg("-h").output().is_err()
    {
        eprintln!("skipping: `script` is not available to allocate a pty");
        return None;
    }

    let binary = env!("CARGO_BIN_EXE_ignatius");
    let inner = format!("tty > \"$IGNATIUS_TEST_TTY\" && exec {binary} --plain connect '{target}'");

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

    let root = tempfile::tempdir().expect("private state");
    let tty = root.path().join("tty");
    let shown = tempfile::NamedTempFile::new_in(root.path()).expect("private transcript");
    let errors = tempfile::NamedTempFile::new_in(root.path()).expect("private stderr");
    let transcript = || {
        [&shown, &errors]
            .map(|file| std::fs::read(file.path()).expect("read the transcript"))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .concat()
    };
    // The password must come from the prompt and from nowhere else, or the
    // test would pass without ever exercising it.
    command.env_remove("PGPASSWORD").env_remove("PGPASSFILE");
    if let Some(password) = password {
        command.env("PGPASSWORD", password);
    }
    let mut child = command
        .env("IGNATIUS_TEST_TTY", &tty)
        .env("IGNATIUS_CONFIG_DIR", root.path())
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .env("TERM", "dumb")
        .stdin(Stdio::piped())
        .stdout(shown.reopen().expect("transcript writer"))
        .stderr(errors.reopen().expect("stderr writer"))
        .spawn()
        .expect("spawn under a pty");
    // Held open until the end, so only the client's own exit ends the session.
    let mut stdin = child.stdin.take().expect("stdin");

    let mut wait = |ready: &dyn Fn() -> bool| {
        let deadline = Instant::now() + LIMIT;
        loop {
            // Asked first: what an ended client wrote is all there then.
            let ended = child.try_wait().expect("poll the owned pty");
            if ended.is_some() || ready() {
                return ended;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the client neither went on nor left: {}", transcript());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let mut ended = None;
    for answer in answers {
        ended =
            wait(&|| transcript().contains(answer.after) && (!answer.hidden || echo_is_off(&tty)));
        if ended.is_some() {
            break;
        }
        stdin.write_all(answer.typed.as_bytes()).expect("type");
        stdin.flush().expect("type");
    }
    let status = ended
        .or_else(|| wait(&|| false))
        .expect("the client has ended");
    Some((transcript(), status.success()))
}

#[test]
fn typing_the_password_opens_the_session_and_the_password_is_never_echoed() {
    let Some((target, password)) = target_and_password() else {
        eprintln!(
            "skipping: IGNATIUS_TEST_PG_URI is not set, or carries no password to remove. \
             Start the container with `docker compose -f docker/compose.yaml up -d`."
        );
        return;
    };

    // Carriage return, not newline: in raw mode a terminal sends `\r` for Enter,
    // and that is exactly what the prompt is reading.
    let answers = [
        Answer {
            after: "Password for",
            hidden: true,
            typed: format!("{password}\r"),
        },
        Answer {
            after: "Connected to",
            hidden: false,
            typed: "\\q\n".to_owned(),
        },
    ];
    let Some((transcript, succeeded)) = converse(&target, None, &answers) else {
        return;
    };

    assert!(
        transcript.contains("Password for"),
        "the server asked and the client did not: {transcript}"
    );
    assert!(
        transcript.contains("Connected to"),
        "the password was typed and the session did not open: {transcript}"
    );
    assert!(succeeded, "the client did not exit cleanly: {transcript}");

    // The claim that matters, read from what the terminal actually received.
    assert!(
        !transcript.contains(&password),
        "the password was echoed into the transcript"
    );
}

#[test]
fn refusing_to_answer_leaves_the_servers_own_refusal() {
    let Some((target, _)) = target_and_password() else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };

    // Enter on an empty prompt is a decision not to answer. What is left is the
    // server's refusal, not a new error about the prompt.
    let nothing = Answer {
        after: "Password for",
        hidden: true,
        typed: "\r".to_owned(),
    };
    let Some((transcript, succeeded)) = converse(&target, None, &[nothing]) else {
        return;
    };

    assert!(transcript.contains("Password for"), "{transcript}");
    // The transcript is the primary evidence, because it says what the client
    // did rather than what the program that allocated the terminal returned.
    assert!(
        !transcript.contains("Connected to"),
        "answering nothing cannot open a session: {transcript}"
    );
    assert!(!succeeded, "and it is not a success: {transcript}");
    assert!(
        transcript.contains("password") || transcript.contains("Authentication"),
        "the reason is still the server's: {transcript}"
    );
}

#[test]
fn plain_parameter_prompt_hides_the_answer_and_keeps_csv_data_clean() {
    let Some((target, password)) = target_and_password() else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set, or carries no password");
        return;
    };
    let value = "synthetic-parameter-pty-marker";
    let answers = [
        Answer {
            after: "Connected to",
            hidden: false,
            typed: "SELECT :value AS value;\n".to_owned(),
        },
        Answer {
            after: "Value for :value",
            hidden: true,
            typed: format!("{value}\r"),
        },
        // The result shows it, and nothing else may.
        Answer {
            after: value,
            hidden: false,
            typed: "\\q\n".to_owned(),
        },
    ];
    let Some((transcript, succeeded)) = converse(&target, Some(&password), &answers) else {
        return;
    };

    assert!(
        succeeded,
        "the parameterized plain session did not exit cleanly: {transcript}"
    );
    assert!(transcript.contains("Value for :value"), "{transcript}");
    assert!(transcript.contains("value"), "{transcript}");
    assert_eq!(
        transcript.matches(value).count(),
        1,
        "the parameter value was echoed by the prompt: {transcript}"
    );
    assert!(
        !transcript.contains(&password),
        "the password reached the transcript"
    );
}
