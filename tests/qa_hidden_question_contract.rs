//! A question for a secret shows only once the terminal no longer echoes.
//!
//! Between the question and the switch there is no time to measure from outside, so
//! nothing here waits for it. The prompt writes to a [`Witness`], which looks at the
//! terminal at the moment the question reaches it. In the wrong order that is always
//! too early.
//!
//! Each case runs this test program again on a terminal of its own: a pseudo-terminal
//! from script(1) on Unix, a console without a window on Windows. On Windows nothing
//! can type into that console, so there only the way out by a panic is taken.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

#[cfg(unix)]
#[path = "support/tty_attributes.rs"]
mod tty_attributes;

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::process::Command;

use ignatius::cli::prompt::{read_hidden, read_password};

/// Names the case for the program on the inner terminal.
const CASE: &str = "IGNATIUS_QA_HIDDEN_QUESTION_CASE";
/// The file that says the question has been shown.
const ASKED: &str = "IGNATIUS_QA_HIDDEN_QUESTION_ASKED";
/// The test that plays the case when it runs again inside.
const INSIDE: &str = "inside_the_question_shows_after_the_echo_is_off";

const QUESTION: &str = "Password for someone@127.0.0.1:5432/nothing: ";
/// What the panic case throws, so that no other panic passes for it.
const THROWN: &str = "the message stream broke";

/// The message stream of the prompt. It looks at the terminal on every write.
#[derive(Default)]
struct Witness {
    shown: String,
    break_down: bool,
    use_up_files: bool,
    held: Vec<std::fs::File>,
}

impl Write for Witness {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.shown.is_empty() {
            assert!(!echoes(), "the question shows while the terminal echoes");
        } else {
            assert!(echoes(), "the line is closed before the echo is back");
        }
        self.shown.push_str(std::str::from_utf8(bytes).unwrap());
        if self.shown == QUESTION {
            std::fs::write(asked(), "").unwrap();
            if self.break_down {
                resume_unwind(Box::new(THROWN));
            }
            while self.use_up_files {
                match std::fs::File::open("/dev/null") {
                    Ok(file) => self.held.push(file),
                    Err(_) => break,
                }
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn asked() -> PathBuf {
    std::env::var_os(ASKED).expect("the outer test").into()
}

/// Whether the terminal shows what is typed, asked of the terminal itself.
#[cfg(unix)]
fn echoes() -> bool {
    let flags = Command::new("stty")
        .arg("-a")
        .stdin(std::process::Stdio::inherit())
        .output()
        .expect("read the flags of the terminal");
    let text = String::from_utf8_lossy(&flags.stdout);
    let mut flags = text.split(|c: char| c.is_whitespace() || c == ';');
    let echo = flags.find(|flag| ["echo", "-echo"].contains(flag));
    echo.unwrap_or_else(|| panic!("no echo flag: {text}")) == "echo"
}

/// On Windows this reads the mode of the console.
#[cfg(windows)]
fn echoes() -> bool {
    !crossterm::terminal::is_raw_mode_enabled().expect("read the mode of the console")
}

/// The part on the inner terminal. Run without a case, it has nothing to do.
#[test]
fn inside_the_question_shows_after_the_echo_is_off() {
    let Ok(case) = std::env::var(CASE) else {
        return;
    };
    if case == "no terminal" {
        let mut shown = Vec::new();
        let refused = read_password(QUESTION, &mut shown).expect_err("no terminal");
        assert_eq!(refused.headline, "could not turn off terminal echo");
        assert_eq!(shown, b"", "a question that nobody can answer");
        return;
    }

    let mut witness = Witness::default();
    assert!(echoes(), "the terminal echoes before the prompt");
    witness.break_down = case == "panic";
    witness.use_up_files = case == "read error";
    let mut ask = |hidden: bool| {
        witness.shown.clear();
        let answer = catch_unwind(AssertUnwindSafe(|| {
            if hidden {
                read_hidden(QUESTION, &mut witness)
            } else {
                read_password(QUESTION, &mut witness)
            }
        }));
        witness.held.clear();
        assert!(echoes(), "{case}: the echo stayed off");
        (answer, witness.shown.clone())
    };

    let closed = format!("{QUESTION}\n");
    match case.as_str() {
        "panic" => {
            for hidden in [false, true] {
                let (answer, shown) = ask(hidden);
                let thrown = answer.expect_err("the panic goes on");
                assert_eq!(thrown.downcast_ref(), Some(&THROWN), "{thrown:?}");
                assert_eq!(shown, QUESTION);
            }
        }
        "read error" => {
            let (answer, shown) = ask(false);
            let failed = answer.expect("no panic").expect_err("nothing can be read");
            assert_eq!(failed.headline, "could not read hidden terminal input");
            assert_eq!(shown, QUESTION);
        }
        _ => {
            let (hidden, expected) = match case.as_str() {
                "password" => (false, Some("s3cret-ü")),
                "hidden value" => (true, Some("s3cret-ü")),
                "empty password" => (false, None),
                "empty hidden value" => (true, Some("")),
                "escape" | "interrupt" => (false, None),
                other => panic!("unknown case {other}"),
            };
            let (answer, shown) = ask(hidden);
            let answer = answer
                .unwrap_or_else(|panic| resume_unwind(panic))
                .expect("asked");
            assert_eq!(answer.as_deref(), expected);
            assert_eq!(shown, closed, "the question looks as before");
        }
    }
}

/// The arguments that run the inner test, and nothing else, in this program.
const AGAIN: [&str; 3] = ["--exact", INSIDE, "--nocapture"];

#[cfg(unix)]
mod on_a_pseudo_terminal {
    use super::*;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    /// Only something that never happens reaches this, however slow the machine is.
    const LIMIT: Duration = Duration::from_secs(60);

    /// Plays one case, types `keys` once the question shows, and checks that every
    /// terminal attribute is back after it.
    fn play(case: &str, keys: &str) {
        let has_script = ["--version", "-h"]
            .iter()
            .any(|flag| Command::new("script").arg(flag).output().is_ok());
        if !has_script {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return;
        }
        let root = tempfile::tempdir().expect("private state");
        let asked = root.path().join("asked");
        let shown = root.path().join("shown");
        // The case that runs out of files should not need many.
        let client = format!("(ulimit -n 64; exec \"$QA_PROGRAM\" {})", AGAIN.join(" "));
        let inner = tty_attributes::script("stty sane", &client);
        let mut command = Command::new("script");
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "/bin/sh", "-c", &inner]);
        }
        let mut child = command
            .env("SHELL", "/bin/sh")
            .env("QA_PROGRAM", std::env::current_exe().expect("this program"))
            .env(CASE, case)
            .env(ASKED, &asked)
            .stdin(Stdio::piped())
            .stdout(std::fs::File::create(&shown).expect("transcript"))
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start script(1)");
        // Kept open until the end: script(1) types Ctrl+D when it closes.
        let mut keyboard = child.stdin.take().expect("stdin");
        let transcript = || String::from_utf8_lossy(&std::fs::read(&shown).unwrap()).into_owned();

        let deadline = Instant::now() + LIMIT;
        let mut typed = keys.is_empty();
        while child.try_wait().expect("poll the owned pty").is_none() {
            if !typed && asked.exists() {
                keyboard.write_all(keys.as_bytes()).expect("type");
                typed = true;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{case}: no end\n{}", transcript());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let transcript = transcript();
        tty_attributes::check(&transcript).unwrap_or_else(|e| panic!("{case}: {e}\n{transcript}"));
        assert!(asked.exists(), "{case}: nothing was asked\n{transcript}");
        assert!(transcript.contains("1 passed"), "{case}: {transcript}");
        assert!(!transcript.contains("s3cret"), "{case}: {transcript}");
    }

    #[test]
    fn a_password_question_shows_after_the_echo_is_off() {
        play("password", "s3cret-ü\r");
        play("empty password", "\r");
    }

    #[test]
    fn a_hidden_value_question_shows_after_the_echo_is_off() {
        play("hidden value", "s3cret-ü\r");
        play("empty hidden value", "\r");
    }

    #[test]
    fn escape_and_ctrl_c_leave_the_terminal_as_it_was() {
        play("escape", "\x1b");
        play("interrupt", "\x03");
    }

    #[test]
    fn an_error_and_a_panic_leave_the_terminal_as_it_was() {
        play("read error", "");
        play("panic", "");
    }
}

/// `setsid` takes the terminal away, and it comes with the same package as script(1).
#[cfg(target_os = "linux")]
#[test]
fn no_question_shows_when_the_echo_cannot_go_off() {
    if Command::new("setsid").arg("--version").output().is_err() {
        eprintln!("skipping: `setsid` is not available to leave the terminal");
        return;
    }
    let output = Command::new("setsid")
        .arg("--wait")
        .arg(std::env::current_exe().expect("this program"))
        .args(AGAIN)
        .env(CASE, "no terminal")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run without a terminal");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains("1 passed"), "{text}");
}

#[cfg(windows)]
#[test]
fn on_a_windows_console_the_question_shows_after_the_echo_is_off() {
    use std::os::windows::process::CommandExt;

    /// The child gets a console of its own, and no window opens.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let root = tempfile::tempdir().expect("private state");
    let asked = root.path().join("asked");
    let output = Command::new(std::env::current_exe().expect("this program"))
        .args(AGAIN)
        .env(CASE, "panic")
        .env(ASKED, &asked)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("run on a console of its own");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains("1 passed"), "{text}");
    assert!(asked.exists(), "nothing was asked: {text}");
}
