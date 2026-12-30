//! QA contract: what the header and the footer say of a connection is true. One that ended
//! is shown as lost while nothing runs and behind an open screen, a server that is only slow
//! is not, a question on screen keeps its keys, and after a reconnect SQL runs again.
//!
//! The real workbench reaches the server that `IGNATIUS_TEST_PG_URI` names through a relay
//! in this test, which can hold the traffic back or close it. Without a server it skips.

#![cfg(unix)]
#![allow(clippy::print_stderr)]

use std::io::{Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "support/pty_screen.rs"]
mod pty_screen;

/// Only a step that never comes reaches this. A slow machine can take many seconds.
const STEP_LIMIT: Duration = Duration::from_secs(60);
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

/// Stands between the client and the server.
struct Relay {
    port: u16,
    held: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
}

impl Relay {
    fn to(server: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("its number").port();
        let held = Arc::new(AtomicBool::new(false));
        let open = Arc::new(Mutex::new(Vec::new()));
        let server = server.to_owned();
        let relay = Self {
            port,
            held: Arc::clone(&held),
            open: Arc::clone(&open),
        };
        // The thread ends with the test process.
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let Ok(upstream) = TcpStream::connect(&server) else {
                    continue;
                };
                for (from, to) in [(&client, &upstream), (&upstream, &client)] {
                    let (from, to) = (clone(from), clone(to));
                    let held = Arc::clone(&held);
                    std::thread::spawn(move || pass_on(from, to, &held));
                }
                open.lock().expect("the list").extend([client, upstream]);
            }
        });
        relay
    }

    fn hold(&self, held: bool) {
        self.held.store(held, Ordering::SeqCst);
    }

    /// Closes every connection. New ones are taken as before.
    fn cut(&self) {
        for stream in self.open.lock().expect("the list").drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn clone(stream: &TcpStream) -> TcpStream {
    stream.try_clone().expect("a second handle")
}

fn pass_on(mut from: TcpStream, mut to: TcpStream, held: &AtomicBool) {
    let mut bytes = [0; 8192];
    while let Ok(read @ 1..) = from.read(&mut bytes) {
        while held.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        if to.write_all(&bytes[..read]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Both);
}

/// The real workbench in a terminal of its own, with its files in a private folder.
struct Workbench {
    child: Child,
    root: tempfile::TempDir,
}

impl Workbench {
    fn open(target: &str, password: &str, config: &str) -> Option<Self> {
        let root = tempfile::tempdir().expect("private state");
        const INNER: &str = r#"stty sane rows 30 cols 100 && printf '%s' "$$" > "$QA_PID" &&
exec "$QA_BINARY" --ascii --color never connect "$QA_TARGET""#;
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
            .env("PGPASSWORD", password)
            .env("QA_BINARY", env!("CARGO_BIN_EXE_ignatius"))
            .env("QA_PID", root.path().join("pid"))
            .env("QA_TARGET", target)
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

fn header(screen: &str) -> &str {
    screen.lines().next().unwrap_or_default()
}

fn footer(screen: &str) -> &str {
    let last = screen.lines().rfind(|line| !line.trim().is_empty());
    last.unwrap_or_default()
}

fn says_lost(screen: &str) -> bool {
    header(screen).contains("connection lost") && !footer(screen).contains("Ready")
}

fn says_ready(screen: &str) -> bool {
    !header(screen).contains("connection lost") && footer(screen).contains("Ready")
}

const RUN: &[u8] = b"\x12";
const ESCAPE: &[u8] = b"\x1b";
const CONNECTIONS: &[u8] = b"\x0bn";
const ACTIVITY: &[u8] = b"\x0bj";

#[test]
fn live_the_header_and_the_footer_tell_a_lost_connection_from_a_slow_one() {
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
    let relay = Relay::to(address);
    let config = format!(
        "[ui]\ncompletion = false\n[profiles.relay]\nhost = \"127.0.0.1\"\nport = {}\n\
         user = \"{user}\"\ndbname = \"{database}\"\nsslmode = \"disable\"\n",
        relay.port
    );
    let Some(mut bench) = Workbench::open("@relay", password, &config) else {
        return;
    };
    bench.wait_for("a session", says_ready);
    bench.type_draft("SELECT 'an' || 'swer';");

    // The server says nothing for a while. That is no lost connection.
    relay.hold(true);
    bench.send(RUN);
    bench.wait_for("the statement", |screen| footer(screen).contains("Running"));
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        let screen = bench.screen();
        assert!(!screen.contains("onnection lost"), "{screen}");
        std::thread::sleep(Duration::from_millis(50));
    }
    relay.hold(false);
    bench.wait_for("the late answer", |screen| {
        screen.contains("answer") && says_ready(screen)
    });

    // Nothing runs, and nobody asks the server for anything.
    relay.cut();
    bench.wait_for("the loss while idle", says_lost);

    // The draft is still there, and runs on the next connection.
    let reconnect = |bench: &mut Workbench| {
        bench.send(CONNECTIONS);
        bench.wait_for("the picker", |screen| screen.contains("relay"));
        bench.send(b"relay");
        bench.wait_for("the profile", |screen| screen.contains("> relay"));
        bench.send(b"\r");
        bench.wait_for("the next session", says_ready);
    };
    reconnect(&mut bench);
    bench.wait_for("the draft", |screen| {
        screen.contains("SELECT 'an' || 'swer';")
    });
    bench.type_draft("SELECT 'once' || 'more';");
    bench.send(RUN);
    bench.wait_for("an answer again", |screen| screen.contains("oncemore"));

    // Behind a screen that reads for itself.
    bench.send(ACTIVITY);
    bench.wait_for("the activity screen", |screen| screen.contains("Esc Close"));
    relay.cut();
    bench.wait_for("the loss behind a screen", |screen| {
        says_lost(screen) && screen.contains("Esc Close")
    });
    bench.send(ESCAPE);
    bench.wait_for("the workbench", |screen| !screen.contains("Esc Close"));
    reconnect(&mut bench);

    // A question keeps its keys until it is answered. Then the loss shows.
    bench.type_draft("SELECT :size;");
    bench.send(RUN);
    let asks = |screen: &str| screen.contains("Esc Cancel");
    bench.wait_for("the question", asks);
    relay.cut();
    bench.send(b"42");
    // It shows a mark for each letter.
    bench.wait_for("the typed value", |screen| {
        asks(screen) && screen.contains("**")
    });
    bench.send(ESCAPE);
    let screen = bench.wait_for("the loss after it", says_lost);
    assert!(
        screen.contains("SELECT :size;"),
        "typed into the SQL: {screen}"
    );
}
