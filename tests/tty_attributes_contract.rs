//! The terminal attribute check, against stand-in clients in a real PTY.
#![cfg(unix)]

#[path = "support/tty_attributes.rs"]
mod tty_attributes;

use std::io::Write;
use std::process::{Command, Stdio};

/// Runs a shell fragment as the client and returns what the terminal showed.
fn transcript_of(client: &str) -> String {
    let inner = tty_attributes::script("stty sane", client);
    let mut command = Command::new("script");
    if cfg!(target_os = "linux") {
        command.args(["-e", "-q", "-c", &inner, "/dev/null"]);
    } else {
        command.args(["-q", "/dev/null", "/bin/sh", "-c", &inner]);
    }
    let mut child = command
        .env("SHELL", "/bin/sh")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start a stand-in client under script(1)");
    // Kept open until the child ends: script(1) types Ctrl+D when it closes.
    let mut keyboard = child.stdin.take().unwrap();
    keyboard.write_all(b"owned cooked line\n").unwrap();
    let output = child.wait_with_output().unwrap();
    drop(keyboard);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn a_switch_back_to_canonical_mode_counts_as_restored() {
    let transcript = transcript_of("stty -icanon; stty icanon");
    tty_attributes::check(&transcript).unwrap_or_else(|error| panic!("{error}\n{transcript:?}"));
    if cfg!(target_os = "macos") {
        let (_, before, after) = tty_attributes::reported(&transcript).unwrap();
        assert_ne!(before, after, "macOS should have set PENDIN");
    }
}

#[test]
fn one_line_read_brings_back_the_exact_attributes() {
    let transcript =
        transcript_of(r#"stty -icanon; stty icanon; IFS= read -r line; echo "read [$line]""#);
    assert!(
        transcript.contains("read [owned cooked line]"),
        "{transcript:?}"
    );
    let (_, before, after) = tty_attributes::reported(&transcript).unwrap();
    assert_eq!(before, after, "{transcript:?}");
}

#[test]
fn a_changed_attribute_or_a_failed_client_is_still_reported() {
    for (client, expected) in [
        ("stty -echo", "client exit status 0"),
        ("stty -icanon", "client exit status 0"),
        ("stty intr ^X", "client exit status 0"),
        ("(exit 3)", "client exit status 3"),
    ] {
        let transcript = transcript_of(client);
        let error = tty_attributes::check(&transcript).expect_err(client);
        assert!(error.contains(expected), "{client}: {error}");
    }
}
