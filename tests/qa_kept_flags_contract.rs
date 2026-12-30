//! QA contract: `--environment` and `--read-only` hold on the server and database that they
//! were given for, through failed attempts, a lost connection and other profiles, and never
//! on another one.
//!
//! These tests open the real workbench. They need `IGNATIUS_TEST_PG_URI` and skip without it.

#![cfg(unix)]
#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[path = "support/pty_screen.rs"]
mod pty_screen;

/// Only a step that never comes reaches this. A slow machine can take many seconds.
const STEP_LIMIT: Duration = Duration::from_secs(60);
const ROWS: usize = 30;
const COLUMNS: usize = 140;

/// The parts of the test server's address.
struct Server {
    host: String,
    port: String,
    user: String,
    password: String,
    database: String,
}

fn server_or_skip() -> Option<Server> {
    let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    };
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    }
    let (_, rest) = uri.split_once("://").expect("a URI");
    let (login, place) = rest.split_once('@').expect("a login");
    let (user, password) = login.split_once(':').expect("a password");
    let (address, database) = place.split_once('/').expect("a database");
    let (host, port) = address.rsplit_once(':').expect("a port");
    Some(Server {
        host: host.into(),
        port: port.into(),
        user: user.into(),
        password: password.into(),
        database: database.split('?').next().expect("a name").into(),
    })
}

impl Server {
    fn profile(&self, name: &str, port: &str, more: &str) -> String {
        format!(
            "[profiles.{name}]\nhost = \"{}\"\nport = {port}\nuser = \"{}\"\ndbname = \"{}\"\n{more}\n",
            self.host, self.user, self.database
        )
    }

    /// What the header says of a session in `database` with these marks.
    fn header(&self, database: &str, marks: &str) -> String {
        let place = format!("{}@{}:{}", self.user, self.host, self.port);
        let header = format!("{place}/{database} {marks}");
        header.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// The real workbench in a terminal of its own, with its files in a private folder.
struct Workbench {
    child: Child,
    root: tempfile::TempDir,
}

impl Workbench {
    fn open(
        server: &Server,
        arguments: &str,
        config: &str,
        service: Option<&Path>,
    ) -> Option<Self> {
        const INNER: &str = r#"stty sane rows 30 cols 140 && printf '%s' "$$" > "$QA_PID" &&
exec "$QA_BINARY" --ascii --color never connect $QA_ARGUMENTS"#;
        let root = tempfile::tempdir().expect("private state");
        std::fs::write(
            root.path().join("config.toml"),
            format!("[ui]\ncompletion = false\n{config}"),
        )
        .expect("write the config");
        let screen = std::fs::File::create(root.path().join("screen")).expect("screen capture");
        let mut command = Command::new("script");
        if cfg!(target_os = "linux") {
            command.args(["-e", "-q", "-c", INNER, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "sh", "-c", INNER]);
        }
        command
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
            .env("PGPASSWORD", &server.password)
            .env("QA_BINARY", env!("CARGO_BIN_EXE_ignatius"))
            .env("QA_PID", root.path().join("pid"))
            .env("QA_ARGUMENTS", arguments);
        if let Some(file) = service {
            command.env("PGSERVICE", "qa").env("PGSERVICEFILE", file);
        }
        let child = command.stdin(Stdio::piped()).stdout(screen).spawn();
        match child {
            Ok(child) => Some(Self { child, root }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skipping: `script` is not available to allocate a pty");
                None
            }
            Err(error) => panic!("open the workbench: {error}"),
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        use std::io::Write as _;
        let stdin = self.child.stdin.as_mut().expect("the keyboard");
        stdin.write_all(bytes).expect("press keys");
    }

    fn screen(&self) -> String {
        let bytes = std::fs::read(self.root.path().join("screen")).expect("read the screen");
        let transcript = String::from_utf8_lossy(&bytes);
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

    /// Waits for a header that holds exactly this between its name and its button.
    fn wait_for_header(&mut self, wanted: &str) {
        self.wait_for(wanted, |screen| {
            let line = screen.lines().next().unwrap_or_default();
            let words: Vec<&str> = line.split_whitespace().collect();
            let line = words.join(" ");
            let line = line.trim_start_matches("Ignatius: ");
            line.trim_end_matches(" [Palette]") == wanted && screen.contains("Autocommit")
        });
    }

    /// Chooses a profile, or the default settings.
    fn pick(&mut self, profile: Option<&str>) {
        const DEFAULT: &str = "Use default connection";
        self.send(b"\x0bn");
        self.wait_for("the picker", |screen| screen.contains(DEFAULT));
        let (typed, chosen) = profile.map_or(("Use default", "Profile: Use default"), |name| {
            (name, "Profile: ")
        });
        self.send(typed.as_bytes());
        let chosen = profile.map_or_else(|| chosen.to_owned(), |name| format!("{chosen}{name} "));
        self.wait_for("the choice", |screen| {
            screen.contains(&format!("> {typed}")) && screen.contains(&chosen)
        });
        self.send(b"\r");
        self.wait_for("a closed picker", |screen| {
            !screen.contains("Connection picker")
        });
    }

    /// Empties the starter buffer and runs this instead.
    fn run(&mut self, sql: &str) {
        let mut keys = b"\x1b[1;5H".to_vec();
        keys.extend(b"\x1b[3~".repeat(160));
        keys.extend_from_slice(sql.as_bytes());
        self.send(&keys);
        self.wait_for("the typed SQL", |screen| screen.contains(sql));
        self.send(b"\x12");
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            if let Ok(pid) = std::fs::read_to_string(self.root.path().join("pid")) {
                let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

const FLAGS: &str = "--environment production --read-only";

/// A profile that fails, a second profile for the same database and a lost connection lie
/// between the start and the way back. Each of them speaks for itself.
#[test]
fn live_the_flags_hold_after_a_failure_and_a_lost_connection() {
    let Some(server) = server_or_skip() else {
        return;
    };
    let config = [
        server.profile("first", &server.port, ""),
        server.profile("twin", &server.port, "environment = \"test\""),
        server.profile("dead", "1", ""),
    ]
    .concat();
    let arguments = format!("@first {FLAGS}");
    let Some(mut bench) = Workbench::open(&server, &arguments, &config, None) else {
        return;
    };
    let kept = server.header(&server.database, "[PROD] [READ ONLY]");
    bench.wait_for_header(&kept);
    bench.pick(Some("dead"));
    bench.wait_for("the failure", |screen| {
        let header = screen.lines().next().unwrap_or_default();
        header.contains("Connection failed") && !header.contains("[PROD]")
    });
    bench.pick(Some("first"));
    bench.wait_for_header(&kept);
    bench.pick(Some("twin"));
    bench.wait_for_header(&server.header(&server.database, "[TEST]"));
    bench.run("SELECT pg_terminate_backend(pg_backend_pid());");
    bench.wait_for("the loss", |screen| screen.contains("connection lost"));
    bench.pick(Some("first"));
    bench.wait_for_header(&kept);
    bench.run("SHOW transaction_read_only;");
    bench.wait_for("the answer of the server", |screen| {
        screen.contains("Completed") && screen.lines().any(|line| line.contains(" 1 on "))
    });
}

/// Started without a profile, the default settings lead back. When the service file says
/// another database in the meantime, the flags were not given for that one.
#[test]
fn live_the_flags_do_not_move_to_another_database() {
    let Some(server) = server_or_skip() else {
        return;
    };
    let folder = tempfile::tempdir().expect("a folder");
    let file: PathBuf = folder.path().join("services.conf");
    let write = |database: &str| {
        let Server {
            host, port, user, ..
        } = &server;
        let text = format!("[qa]\nhost={host}\nport={port}\nuser={user}\ndbname={database}\n");
        std::fs::write(&file, text).expect("write the service file");
    };
    write(&server.database);
    let config = server.profile("other", &server.port, "environment = \"staging\"");
    let Some(mut bench) = Workbench::open(&server, FLAGS, &config, Some(&file)) else {
        return;
    };
    let kept = server.header(&server.database, "[PROD] [READ ONLY]");
    bench.wait_for_header(&kept);
    bench.pick(Some("other"));
    bench.wait_for_header(&server.header(&server.database, "[STAGING]"));
    bench.pick(None);
    bench.wait_for_header(&kept);
    write("postgres");
    bench.pick(None);
    bench.wait_for_header(&server.header("postgres", "[UNCLASSIFIED]"));
    write(&server.database);
    bench.pick(None);
    bench.wait_for_header(&kept);
}
