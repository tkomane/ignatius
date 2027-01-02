//! QA contract: whoever starts `ignatius connect` without an address and without a
//! configuration, and has no server on this computer, reads how to name one.

#![cfg(unix)]
#![allow(clippy::print_stderr)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "support/pty_screen.rs"]
mod pty_screen;

/// Only a screen that never comes reaches this. A slow machine can take many seconds.
const STEP_LIMIT: Duration = Duration::from_secs(60);

#[test]
fn a_bare_start_without_a_server_says_how_to_name_one() {
    const INNER: &str = r#"stty sane rows 40 cols 160 && printf '%s' "$$" > "$QA_PID" &&
exec "$QA_BINARY" --ascii --color never connect"#;
    let root = tempfile::tempdir().expect("private state");
    let transcript = root.path().join("screen");
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", INNER, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "sh", "-c", INNER]);
    }
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
    let child = command
        .env_clear()
        .env("PATH", path)
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm-256color")
        .env("LANG", "en_US.UTF-8")
        .env("HOME", root.path())
        .env("IGNATIUS_CONFIG_DIR", root.path())
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .env("IGNATIUS_NO_SETUP", "1")
        // Nothing listens on this port, whatever runs on the machine.
        .env("PGPORT", "1")
        .env("QA_BINARY", env!("CARGO_BIN_EXE_ignatius"))
        .env("QA_PID", root.path().join("pid"))
        .stdin(Stdio::piped())
        .stdout(std::fs::File::create(&transcript).expect("the screen"))
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipping: `script` is not available to allocate a pty");
            return;
        }
        Err(error) => panic!("open the workbench: {error}"),
    };
    let deadline = Instant::now() + STEP_LIMIT;
    let screen = loop {
        let bytes = std::fs::read(&transcript).expect("read the screen");
        let text = String::from_utf8_lossy(&bytes);
        let painted = text.rsplit_once("\x1b[?25l").map_or("", |(frame, _)| frame);
        let screen = pty_screen::rendered_screen(painted, 160, 40, false).join("\n");
        let ended = child.try_wait().expect("poll").is_some();
        if screen.contains("Connection failed") || ended || Instant::now() > deadline {
            break screen;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Ok(pid) = std::fs::read_to_string(root.path().join("pid")) {
        let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(screen.contains("Connection failed"), "{screen}");
    assert!(screen.contains("Add a profile in config.toml"), "{screen}");
}
