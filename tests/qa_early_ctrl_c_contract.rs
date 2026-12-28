//! Ctrl+C at the moment a command has just made its `.partial` file, from the side of
//! the person who pressed it: the command stops, says so, and leaves nothing unnamed.
//!
//! A shell without a pause watches for the file and presses at once, so it meets the
//! first microseconds of it in some rounds and a little later in others. Every moment
//! must end the same way. Where the outcome depends on which of two connections the
//! server hears first, a relay in between decides that.
//!
//! No step waits for a time: each one waits for what the client, the relay or the
//! server says, and the limit only ends a run that hangs.
//!
//! Unix only: the Windows equivalent needs ConPTY.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Only something that never happens reaches this, however slow the machine is.
const LIMIT: Duration = Duration::from_secs(120);

/// How often the race between the file and the key is run.
const ROUNDS: usize = 15;

fn uri() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !ready() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The client, ready to be started.
fn client(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", root.join("config"))
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Presses Ctrl+C for `child`. A terminal also tells what the client started. That is
/// left out, so that no tool can end first and be taken for one that failed by itself.
fn press(child: u32) {
    let _ = Command::new("sh")
        .args(["-c", "kill -s INT \"$1\"", "sh", &child.to_string()])
        .stderr(Stdio::null())
        .status()
        .expect("press Ctrl+C");
}

/// Presses Ctrl+C for `child` as soon as `file` is there.
fn press_once_it_exists(child: &Child, file: &Path) -> Child {
    Command::new("sh")
        .arg("-c")
        .arg(
            "while ! [ -e \"$2\" ]; do kill -0 \"$1\" 2>/dev/null || exit 1; done\n\
             kill -s INT \"$1\"",
        )
        .arg("sh")
        .arg(child.id().to_string())
        .arg(file)
        .stderr(Stdio::null())
        .spawn()
        .expect("watch for the file")
}

/// The end of `child`, which is killed when it never comes.
fn end_of(mut child: Child, mut meanwhile: impl FnMut(u32)) -> Output {
    let deadline = Instant::now() + LIMIT;
    while child.try_wait().expect("look at the client").is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let output = child.wait_with_output().expect("the client");
            panic!("the client never ended: {}", stderr(&output));
        }
        meanwhile(child.id());
        std::thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output().expect("the client")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[track_caller]
fn assert_code(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "signal {:?}: {}",
        output.status.signal(),
        stderr(output)
    );
}

/// One rows-as-CSV answer from the server, in a session of its own.
fn ask(uri: &str, sql: &str) -> String {
    let root = tempfile::tempdir().expect("private state");
    let output = client(root.path())
        .args(["query", uri, "--format", "csv", "--no-header", "-c", sql])
        .output()
        .expect("ask the server");
    assert_code(&output, 0);
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Waits until the server runs the statement that holds `tag`.
fn wait_until_it_runs(uri: &str, tag: &str) {
    let (start, end) = tag.split_at(4);
    // Split, so that it does not find itself.
    let sql = format!(
        "SELECT count(*) FROM pg_stat_activity WHERE state = 'active' \
         AND query LIKE '%' || '{start}' || '{end}' || '%'"
    );
    wait_for("the statement runs", || ask(uri, &sql) != "0");
}

type Hook = Box<dyn Fn() + Send + Sync>;

/// A relay to the real server that can act between two messages.
struct Relay {
    upstream: SocketAddr,
    /// Runs before a cancel request goes on to the server.
    before_cancel: Hook,
    /// Whether the answer to the check that comes before a statement with values is kept
    /// from the client until the server has taken a cancel request.
    holds_check: bool,
    /// Cancel requests that still get lost on the way, as if they had stopped nothing.
    losing: Mutex<usize>,
    /// Cancel requests that the server has taken.
    cancelled: Mutex<usize>,
    changed: Condvar,
}

const CHECK: &[u8] = b"SHOW standard_conforming_strings";

impl Relay {
    /// Starts it in front of the server of `uri` and returns the URI that leads there.
    fn start(uri: &str, make: impl FnOnce(SocketAddr) -> Self) -> (Arc<Self>, String) {
        let (login, rest) = uri.rsplit_once('@').expect("a user in the URI");
        let (server, database) = rest.split_once('/').expect("a database in the URI");
        let upstream = std::net::ToSocketAddrs::to_socket_addrs(server)
            .expect("host and port")
            .next()
            .expect("an address");
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("the port").port();
        let relay = Arc::new(make(upstream));
        let serving = Arc::clone(&relay);
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let relay = Arc::clone(&serving);
                std::thread::spawn(move || relay.serve(client));
            }
        });
        (relay, format!("{login}@127.0.0.1:{port}/{database}"))
    }

    fn new(upstream: SocketAddr, before_cancel: Hook, holds_check: bool) -> Self {
        Self {
            upstream,
            before_cancel,
            holds_check,
            losing: Mutex::new(0),
            cancelled: Mutex::new(0),
            changed: Condvar::new(),
        }
    }

    /// Loses the first cancel request.
    fn losing_one(mut self) -> Self {
        self.losing = Mutex::new(1);
        self
    }

    /// Waits until the server took a cancel request, but not for ever: a client that
    /// knows it runs nothing yet may well send none.
    fn wait_for_cancel(&self) {
        let limit = Duration::from_secs(5);
        let taken = self.cancelled.lock().expect("the count");
        let _ = self
            .changed
            .wait_timeout_while(taken, limit, |taken| *taken == 0)
            .expect("the count");
    }

    fn serve(&self, mut client: TcpStream) -> Option<()> {
        let first = loop {
            let mut length = [0; 4];
            client.read_exact(&mut length).ok()?;
            let mut packet = vec![0; u32::from_be_bytes(length) as usize - 4];
            client.read_exact(&mut packet).ok()?;
            match u32::from_be_bytes(packet[..4].try_into().ok()?) {
                // TLS or GSS: not here.
                80_877_103 | 80_877_104 => client.write_all(b"N").ok()?,
                code => break (code, [&length[..], &packet].concat()),
            }
        };
        let (code, packet) = first;
        let mut server = TcpStream::connect(self.upstream).ok()?;
        if code == 80_877_102 {
            let lost = {
                let mut losing = self.losing.lock().expect("the count");
                let lost = *losing > 0;
                *losing = losing.saturating_sub(1);
                lost
            };
            if lost {
                return Some(());
            }
            (self.before_cancel)();
            server.write_all(&packet).ok()?;
            // The server closes it when the request has been passed on.
            let _ = server.read_to_end(&mut Vec::new());
            *self.cancelled.lock().expect("the count") += 1;
            self.changed.notify_all();
            return Some(());
        }
        server.write_all(&packet).ok()?;

        let checking = Mutex::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let (mut from, mut to) = (&client, &server);
                let mut bytes = [0; 16 * 1024];
                while let Ok(read @ 1..) = from.read(&mut bytes) {
                    if bytes[..read].windows(CHECK.len()).any(|part| part == CHECK) {
                        *checking.lock().expect("the flag") = true;
                    }
                    if to.write_all(&bytes[..read]).is_err() {
                        break;
                    }
                }
                let _ = server.shutdown(Shutdown::Both);
            });
            let (mut from, mut to) = (&server, &client);
            let mut bytes = [0; 16 * 1024];
            while let Ok(read @ 1..) = from.read(&mut bytes) {
                if self.holds_check && std::mem::take(&mut *checking.lock().expect("the flag")) {
                    self.wait_for_cancel();
                }
                if to.write_all(&bytes[..read]).is_err() {
                    break;
                }
            }
            let _ = client.shutdown(Shutdown::Both);
        });
        Some(())
    }
}

/// The file is there, so Ctrl+C is an interrupted export: exit 9, the file by name,
/// and no destination. The relay holds the request back until the statement runs.
#[test]
fn ctrl_c_as_the_partial_file_appears_is_an_interrupted_export() {
    let Some(uri) = uri() else { return };
    let tag = format!("qa_early_ctrl_c_{}", std::process::id());
    let running = {
        let (uri, tag) = (uri.clone(), tag.clone());
        move || wait_until_it_runs(&uri, &tag)
    };
    let (_relay, through) = Relay::start(&uri, |upstream| {
        Relay::new(upstream, Box::new(running), false)
    });

    for round in 0..ROUNDS {
        let root = tempfile::tempdir().expect("a directory");
        let destination = root.path().join("rows.csv");
        let partial = root.path().join("rows.csv.partial");
        let export = client(root.path())
            .args(["query", &through, "--format", "csv", "-c"])
            .arg(format!("SELECT pg_sleep(600) /* {tag} */"))
            .arg("--output")
            .arg(&destination)
            .spawn()
            .expect("start the export");
        let mut watch = press_once_it_exists(&export, &partial);
        let output = end_of(export, |_| {});
        assert!(watch.wait().expect("the watch").success());

        let said = stderr(&output);
        assert_eq!(output.status.signal(), None, "round {round}: {said}");
        assert_code(&output, 9);
        assert!(said.contains(&partial.display().to_string()), "{said}");
        assert!(partial.exists(), "it was named and is not there");
        assert!(!destination.exists(), "a cut export took the final name");
    }
}

/// A statement with values is sent after a check of its own. When the server hears of
/// the Ctrl+C between the two, it runs nothing that it could cancel. The export must
/// still stop: it must not run to its end and report success.
#[test]
fn ctrl_c_that_the_server_hears_before_a_statement_with_values_stops_the_export() {
    let Some(uri) = uri() else { return };
    let (_relay, through) =
        Relay::start(&uri, |upstream| Relay::new(upstream, Box::new(|| {}), true));

    let root = tempfile::tempdir().expect("a directory");
    let destination = root.path().join("rows.csv");
    let partial = root.path().join("rows.csv.partial");
    let export = client(root.path())
        .env("QA_SECONDS", "10")
        .args(["query", &through, "--format", "csv"])
        .args(["-c", "SELECT pg_sleep(:seconds::int)"])
        .args(["--param-env", "seconds=QA_SECONDS", "--output"])
        .arg(&destination)
        .spawn()
        .expect("start the export");
    let mut watch = press_once_it_exists(&export, &partial);
    let output = end_of(export, |_| {});
    assert!(watch.wait().expect("the watch").success());

    assert_code(&output, 9);
    assert!(stderr(&output).contains(&partial.display().to_string()));
    assert!(!destination.exists(), "the export ran on after Ctrl+C");
}

/// One press is enough when the first request stopped nothing: `query` asks again.
#[test]
fn one_ctrl_c_stops_a_query_whose_first_request_was_lost() {
    let Some(uri) = uri() else { return };
    let tag = format!("qa_lost_query_{}", std::process::id());
    let (relay, through) = Relay::start(&uri, |upstream| {
        Relay::new(upstream, Box::new(|| {}), false).losing_one()
    });
    let root = tempfile::tempdir().expect("private state");
    let query = client(root.path())
        .args(["query", &through, "-c"])
        .arg(format!("SELECT pg_sleep(600) /* {tag} */"))
        .spawn()
        .expect("start the query");
    wait_until_it_runs(&uri, &tag);
    press(query.id());

    let output = end_of(query, |_| {});
    assert_code(&output, 8);
    assert_eq!(*relay.losing.lock().expect("the count"), 0);
}

/// The same in plain mode, where the session goes on: what stops one statement must not
/// stop the next, which runs for longer than the client waits before it asks again.
#[test]
fn asking_again_in_plain_mode_stops_that_statement_and_not_the_next() {
    let Some(uri) = uri() else { return };
    let tag = format!("qa_lost_plain_{}", std::process::id());
    let (relay, through) = Relay::start(&uri, |upstream| {
        Relay::new(upstream, Box::new(|| {}), false).losing_one()
    });
    let root = tempfile::tempdir().expect("private state");
    let mut plain = client(root.path())
        .args(["--plain", "connect", &through])
        .stdin(Stdio::piped())
        .spawn()
        .expect("start plain mode");
    let mut typed = plain.stdin.take().expect("stdin");
    write!(
        typed,
        "SELECT pg_sleep(600) /* {tag} */;\n\
         SELECT 'went' || '_on' FROM pg_sleep(3);\n"
    )
    .expect("type two statements");
    drop(typed);
    wait_until_it_runs(&uri, &tag);
    press(plain.id());

    let output = end_of(plain, |_| {});
    let (rows, said) = (String::from_utf8_lossy(&output.stdout), stderr(&output));
    assert_eq!(output.status.signal(), None, "{said}");
    assert!(rows.contains("went_on"), "{rows}{said}");
    assert_eq!(said.matches("canceling statement").count(), 1, "{said}");
    assert_eq!(*relay.losing.lock().expect("the count"), 0);
}

/// A folder with a `pg_dump` that knows its version and then does `body`, where `$out`
/// is the file to write. Returns the `PATH` that finds it first.
fn pg_dump_stub(root: &Path, body: &str) -> std::ffi::OsString {
    let bin = root.join("bin");
    std::fs::create_dir(&bin).expect("bin");
    let stub = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = --version ]; then echo 'pg_dump (PostgreSQL) 18.1'; exit 0; fi\n\
         while [ $# -gt 0 ]; do if [ \"$1\" = -f ]; then out=$2; fi; shift; done\n\
         {body}"
    );
    let tool = bin.join("pg_dump");
    std::fs::write(&tool, stub).expect("write the stub");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let mut path = bin.into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    path
}

/// A cancelled backup removes its file, leaves an earlier backup as it was, and does
/// not stand in the way of the next one.
#[test]
fn ctrl_c_as_the_partial_file_appears_leaves_no_file_of_the_backup() {
    let Some(uri) = uri() else { return };
    let root = tempfile::tempdir().expect("a directory");
    let started = root.path().join("started");
    let quick = root.path().join("quick");
    let path = pg_dump_stub(
        root.path(),
        &format!(
            "echo new > \"$out\"\n\
             if [ -e '{quick}' ]; then exit 0; fi\n\
             : > '{started}'\n\
             exec sleep 600\n",
            quick = quick.display(),
            started = started.display(),
        ),
    );

    let destination = root.path().join("all.dump");
    let partial = root.path().join("all.dump.partial");
    std::fs::write(&destination, "earlier").expect("an earlier backup");
    let backup = || {
        client(root.path())
            .env("PATH", &path)
            .args(["backup", &uri, "--force", "--output"])
            .arg(&destination)
            .spawn()
            .expect("start the backup")
    };

    for round in 0..ROUNDS {
        let _ = std::fs::remove_file(&started);
        let running = backup();
        let mut watch = press_once_it_exists(&running, &partial);
        // Once `pg_dump` runs, the client waits for it and says to press again.
        let output = end_of(running, |client| {
            if started.exists() {
                press(client);
            }
        });
        let _ = watch.wait();

        let said = stderr(&output);
        assert_eq!(output.status.signal(), None, "round {round}: {said}");
        assert_code(&output, 8);
        assert!(!partial.exists(), "round {round} left a file: {said}");
        let kept = std::fs::read_to_string(&destination).expect("the earlier backup");
        assert_eq!(kept, "earlier", "round {round}: {said}");
    }

    std::fs::write(&quick, "").expect("a tool that ends by itself");
    assert_code(&end_of(backup(), |_| {}), 0);
    let new = std::fs::read_to_string(&destination).expect("the backup");
    assert_eq!(new, "new\n");
}

/// Presses Ctrl+C as a terminal does: for the client and for what it started.
fn press_for_all(leader: u32) {
    let sent = Command::new("sh")
        .args(["-c", "kill -s INT -- \"-$1\"", "sh", &leader.to_string()])
        .status()
        .expect("press Ctrl+C");
    assert!(sent.success());
}

/// How often a tool that dies of Ctrl+C at once races with the client that also heard
/// it. The client lost about one round in seven when it did not look again.
const GROUP_ROUNDS: usize = 60;

/// The terminal tells the client and `pg_dump` together, and `pg_dump` can be gone
/// first. That is still a cancelled backup, and not an error of `pg_dump`.
#[test]
fn a_ctrl_c_that_ends_pg_dump_at_once_is_a_cancelled_backup() {
    use std::os::unix::process::CommandExt as _;

    let Some(uri) = uri() else { return };
    let root = tempfile::tempdir().expect("a directory");
    let started = root.path().join("started");
    let release = root.path().join("release");
    let deaf = root.path().join("deaf");
    let fails = root.path().join("fails");
    let path = pg_dump_stub(
        root.path(),
        &format!(
            "if [ -e '{fails}' ]; then exit 1; fi\n\
             if [ -e '{deaf}' ]; then trap '' INT; fi\n\
             echo new > \"$out\"\n\
             : > '{started}'\n\
             if ! [ -e '{deaf}' ]; then exec sleep 600; fi\n\
             while ! [ -e '{release}' ]; do sleep 0.01; done\n",
            fails = fails.display(),
            deaf = deaf.display(),
            started = started.display(),
            release = release.display(),
        ),
    );
    let destination = root.path().join("all.dump");
    let partial = root.path().join("all.dump.partial");
    let backup = || {
        let _ = std::fs::remove_file(&started);
        client(root.path())
            .env("PATH", &path)
            .args(["backup", &uri, "--output"])
            .arg(&destination)
            .process_group(0)
            .spawn()
            .expect("start the backup")
    };

    for round in 0..GROUP_ROUNDS {
        let running = backup();
        wait_for("pg_dump runs", || started.exists());
        press_for_all(running.id());
        let output = end_of(running, |_| {});
        let said = stderr(&output);
        assert_eq!(output.status.code(), Some(8), "round {round}: {said}");
        assert!(said.contains("the backup was cancelled"), "{said}");
        assert!(!partial.exists() && !destination.exists(), "{said}");
    }

    // Without Ctrl+C an error stays an error of the tool.
    std::fs::write(&fails, "").expect("a tool that fails");
    let output = end_of(backup(), |_| {});
    assert_code(&output, 7);
    assert!(!stderr(&output).contains("cancelled"));
    std::fs::remove_file(&fails).expect("a tool that works again");

    // A tool that finishes in spite of it has made a backup, and that is kept.
    std::fs::write(&deaf, "").expect("a tool that ignores Ctrl+C");
    let running = backup();
    wait_for("pg_dump runs", || started.exists());
    press_for_all(running.id());
    std::fs::write(&release, "").expect("let it finish");
    assert_code(&end_of(running, |_| {}), 0);
    let kept = std::fs::read_to_string(&destination).expect("the backup");
    assert_eq!(kept, "new\n");
}
