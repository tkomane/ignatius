//! QA contract for `listen`, `export` to standard output and a stopped
//! `restore-drill`: what somebody may rely on who reads a pipe, trusts an exit
//! code, or shares the server with others.
//!
//! The live tests need `IGNATIUS_TEST_PG_URI`. Those of the drill also need
//! `pg_dump` and `pg_restore` of the server's version on `PATH`.

#![allow(clippy::print_stderr)]

use std::io::{BufRead as _, BufReader, Read as _};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

/// Nothing listens there, so exit `2` means a refusal before connecting.
const NOWHERE: &str = "postgres://nobody@127.0.0.1:1/none";

fn binary(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", root.join("config"))
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .env("PGPASSFILE", root.join("absent.pgpass"))
        .env_remove("IGNATIUS_LOG");
    command
}

fn run(root: &Path, args: &[&str]) -> Output {
    binary(root).args(args).output().expect("run ignatius")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

#[track_caller]
fn sql(root: &Path, uri: &str, text: &str) -> String {
    let args = ["query", uri, "--format", "csv", "--no-header", "-c", text];
    let output = run(root, &args);
    assert_eq!(code(&output), 0, "{text}: {}", stderr(&output));
    stdout(&output).trim().to_owned()
}

fn server() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

/// A database of its own. Every database whose name starts with its name goes
/// at the end, so a failed test leaves nothing on the server.
struct Scratch {
    admin: String,
    name: String,
    uri: String,
    root: tempfile::TempDir,
}

impl Scratch {
    fn new(admin: &str, label: &str) -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let name = format!("ignatius_qa_stops_{label}_{}", std::process::id());
        sql(root.path(), admin, &format!("CREATE DATABASE {name}"));
        let (base, query) = admin.split_once('?').unwrap_or((admin, ""));
        let server = &base[..base.rfind('/').expect("URI has a database path")];
        Self {
            admin: admin.to_owned(),
            uri: format!("{server}/{name}?{query}"),
            name,
            root,
        }
    }

    fn root(&self) -> &Path {
        self.root.path()
    }

    fn path(&self, name: &str) -> String {
        self.root().join(name).display().to_string()
    }

    fn sql(&self, text: &str) -> String {
        sql(self.root(), &self.uri, text)
    }

    fn admin(&self, text: &str) -> String {
        sql(self.root(), &self.admin, text)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for suffix in ["_scratch", "_moved", ""] {
            let name = &self.name;
            let drop = format!("DROP DATABASE IF EXISTS {name}{suffix} WITH (FORCE)");
            let _ = run(self.root.path(), &["query", &self.admin, "-c", &drop]);
        }
    }
}

// Paths ---------------------------------------------------------------------

/// Each of these replaces a regular file and nothing else. It must say so before
/// the work, and must not touch what is there.
#[cfg(unix)]
#[test]
fn a_link_is_refused_before_connecting_by_every_command_that_never_replaces_one() {
    let root = tempfile::tempdir().expect("temp dir");
    let target = root.path().join("target");
    std::fs::write(&target, "precious").expect("a file");
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&target, &link).expect("a link");
    let link = link.to_str().expect("UTF-8 path");
    for args in [
        vec!["activity", NOWHERE],
        vec!["audit", NOWHERE],
        vec!["diagram", NOWHERE],
        vec!["ddl", NOWHERE],
        vec!["bench", NOWHERE, "-c", "SELECT 1"],
        vec!["export", NOWHERE, "SELECT 1"],
        vec!["docs", NOWHERE, "--schema", "public"],
    ] {
        let args = [&args[..], &["--output", link, "--force"]].concat();
        let output = run(root.path(), &args);
        assert_eq!(code(&output), 2, "{args:?}: {}", stderr(&output));
        assert!(stderr(&output).contains("a link"), "{}", stderr(&output));
    }
    assert_eq!(std::fs::read_to_string(&target).expect("read"), "precious");
}

#[test]
fn a_run_that_never_connects_leaves_the_file_that_it_was_to_replace() {
    let root = tempfile::tempdir().expect("temp dir");
    let file = root.path().join("report");
    std::fs::write(&file, "precious").expect("a file");
    let path = file.to_str().expect("UTF-8 path");
    for args in [
        vec!["listen", NOWHERE, "channel"],
        vec!["export", NOWHERE, "SELECT 1"],
        vec!["activity", NOWHERE],
        vec!["wal-stats", NOWHERE],
        vec!["docs", NOWHERE, "--schema", "public"],
    ] {
        for (options, expected) in [(vec!["--force"], 4), (vec![], 2)] {
            let args = [&args[..], &["--output", path], &options[..]].concat();
            let output = run(root.path(), &args);
            assert_eq!(code(&output), expected, "{args:?}: {}", stderr(&output));
            assert_eq!(std::fs::read_to_string(&file).expect("read"), "precious");
        }
    }
    let partial = root.path().join("report.partial");
    assert!(!partial.exists(), "a check left its partial file behind");
}

/// A run that never wrote anything leaves no folder that it would have needed, and
/// keeps those that were there, however the path spells its way to them.
#[test]
fn a_refused_connection_leaves_the_folders_as_they_were() {
    for command in [
        vec!["activity", NOWHERE],
        vec!["export", NOWHERE, "SELECT 1"],
        vec!["bench", NOWHERE, "-c", "SELECT 1"],
    ] {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir(root.path().join("empty")).expect("a folder");
        for output in ["new/deep/report", "empty/report", "typo/../empty/report"] {
            let output = root.path().join(output);
            let path = output.to_str().expect("UTF-8 path");
            let args = [&command[..], &["--output", path]].concat();
            let output = run(root.path(), &args);
            assert_eq!(code(&output), 4, "{args:?}: {}", stderr(&output));
            assert!(!root.path().join("new").exists(), "{args:?} left a folder");
            assert!(
                root.path().join("empty").is_dir(),
                "{args:?} deleted a folder that was there before"
            );
        }
    }
}

/// A path that can never hold the report is refused before the work. Noticed only
/// at the end, it loses the report of a run that may have changed data.
#[test]
fn a_path_that_cannot_hold_a_report_is_refused_before_connecting() {
    let root = tempfile::tempdir().expect("temp dir");
    let cells = root.path().join("cells.md");
    std::fs::write(&cells, "```sql\nSELECT 1;\n```\n").expect("a runbook");
    let cells = cells.to_str().expect("UTF-8 path");
    std::fs::write(root.path().join("file"), "").expect("a file");
    let mut paths = vec![
        // A folder that is not there, where a file name was expected.
        "absent/".to_owned(),
        "file/report".to_owned(),
        "file/deep/report".to_owned(),
        format!("absent/{}", "n".repeat(300)),
    ];
    #[cfg(unix)]
    {
        // Such as a link to a disk that is not mounted.
        let link = root.path().join("unmounted");
        std::os::unix::fs::symlink(root.path().join("nowhere"), link).expect("a link");
        paths.push("unmounted/report".to_owned());
        paths.push("unmounted/deep/report".to_owned());
    }
    let mut late = Vec::new();
    for command in [
        vec!["bench", NOWHERE, "-c", "SELECT 1"],
        vec!["runbook", NOWHERE, "--allow-writes", "--file", cells],
        vec!["activity", NOWHERE],
        vec!["docs", NOWHERE, "--schema", "public"],
    ] {
        for path in &paths {
            let output = format!("{}/{path}", root.path().display());
            let output = run(
                root.path(),
                &[&command[..], &["--output", &output]].concat(),
            );
            if code(&output) != 2 {
                let start: String = path.chars().take(24).collect();
                late.push(format!("{} {start}: exit {}", command[0], code(&output)));
            }
        }
    }
    assert!(late.is_empty(), "not refused before connecting: {late:#?}");
}

/// Nothing that one run does to try its path may take the folder from another.
#[test]
fn runs_side_by_side_into_one_missing_folder_all_keep_their_file() {
    let Some(uri) = server() else { return };
    let root = tempfile::tempdir().expect("temp dir");
    for round in 0..10 {
        let folder = root.path().join(format!("{round}/deep"));
        let runs: Vec<_> = (0..8)
            .map(|run| {
                let file = folder.join(run.to_string());
                let child = binary(root.path())
                    .args(["export", &uri, "SELECT 1 AS one", "--output"])
                    .arg(&file)
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("start an export");
                (file, child)
            })
            .collect();
        for (file, child) in runs {
            let output = child.wait_with_output().expect("wait");
            assert_eq!(code(&output), 0, "round {round}: {}", stderr(&output));
            assert_eq!(std::fs::read_to_string(file).expect("read"), "one\n1\n");
        }
        let left = std::fs::read_dir(&folder).expect("list").count();
        assert_eq!(left, 8, "something else was left in the folder");
    }
}

// Export --------------------------------------------------------------------

#[test]
fn an_export_that_also_writes_keeps_all_or_nothing_of_it() {
    let Some(admin) = server() else { return };
    let db = Scratch::new(&admin, "export");
    db.sql("CREATE TABLE kept (i int)");
    let inserting = |rows: &str, column: &str| {
        format!(
            "WITH i AS (INSERT INTO kept SELECT g FROM generate_series(1, {rows}) g RETURNING i) \
             SELECT {column} FROM i"
        )
    };
    let take = || {
        let count = db.sql("SELECT count(*) FROM kept");
        db.sql("TRUNCATE kept");
        count
    };

    // The reader leaves after one line, long before the last row.
    let mut child = binary(db.root())
        .args(["export", &db.uri, &inserting("100000", "i")])
        .args(["--no-header"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the export");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("the first line");
    assert_eq!(line, "1\n");
    let output = child.wait_with_output().expect("wait");
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(take(), "100000", "the reader's exit undid the write");

    // PostgreSQL fails after rows were printed, so none of them exists.
    let failing = inserting("100000", "1 / (90000 - i)");
    let output = run(db.root(), &["export", &db.uri, &failing]);
    assert_eq!(code(&output), 7, "{}", stderr(&output));
    assert!(!output.stdout.is_empty());
    assert!(stderr(&output).contains("do not use the output"));
    assert_eq!(take(), "0");

    // A read-only one is refused by PostgreSQL before anything is printed.
    let writing = inserting("100000", "i");
    let output = run(db.root(), &["export", &db.uri, &writing, "--read-only"]);
    assert_eq!(code(&output), 7, "{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(take(), "0");
}

/// The held back part, the chunks and the file must be the same bytes.
#[test]
fn a_printed_export_is_byte_for_byte_the_exported_file() {
    let Some(uri) = server() else { return };
    let root = tempfile::tempdir().expect("temp dir");
    // Below, around and far above the 64 KiB that are held back.
    for rows in [0, 1, 3000, 60000] {
        let query = format!(
            "SELECT g, NULL::int AS n, repeat('\u{e9}', 8) || E'\\n' AS t \
             FROM generate_series(1, {rows}) AS g"
        );
        for format in ["csv", "binary"] {
            let file = root.path().join(format!("{rows}.{format}"));
            let path = file.to_str().expect("UTF-8 path");
            let args = ["export", &uri, &query, "--format", format];
            let printed = run(root.path(), &args);
            assert_eq!(code(&printed), 0, "{}", stderr(&printed));
            let saved = run(root.path(), &[&args[..], &["--output", path]].concat());
            assert_eq!(code(&saved), 0, "{}", stderr(&saved));
            let saved = std::fs::read(&file).expect("the file");
            assert!(printed.stdout == saved, "{rows} rows of {format} differ");
        }
    }
}

// Listen --------------------------------------------------------------------

#[cfg(unix)]
fn interrupt(child: &Child) {
    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("send SIGINT");
    assert!(sent.success());
}

struct Listener {
    child: Child,
    said: BufReader<std::process::ChildStderr>,
}

impl Listener {
    /// Returns once PostgreSQL has accepted the subscription.
    fn start(root: &Path, uri: &str, channel: &str, options: &[&str]) -> Self {
        let mut child = binary(root)
            .args(["listen", uri, channel])
            .args(options)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start listen");
        let mut said = BufReader::new(child.stderr.take().expect("stderr"));
        let mut line = String::new();
        said.read_line(&mut line).expect("the first line");
        assert!(line.contains("Listening on channel"), "{line}");
        Self { child, said }
    }

    fn finish(mut self) -> (Output, String) {
        let mut said = String::new();
        self.said.read_to_string(&mut said).expect("stderr");
        (self.child.wait_with_output().expect("wait"), said)
    }
}

/// How many are dropped depends on the machine. That each one was either printed,
/// in order, or counted as missing does not.
#[cfg(unix)]
#[test]
fn a_slow_reader_gets_every_notification_or_a_count_of_the_missing_ones() {
    const SENT: usize = 30_000;
    let Some(uri) = server() else { return };
    let root = tempfile::tempdir().expect("temp dir");
    let channel = format!("qa_stops_slow_{}", std::process::id());
    let options = ["--timeout", "120", "--format", "plain"];
    let mut listener = Listener::start(root.path(), &uri, &channel, &options);
    let pad = "p".repeat(200);
    sql(
        root.path(),
        &uri,
        &format!(
            "SELECT count(pg_notify('{channel}', g || '{pad}')) FROM generate_series(1, {SENT}) g"
        ),
    );
    // Nobody reads while they arrive.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let mut numbers: Vec<usize> = Vec::new();
    let mut lines = BufReader::new(listener.child.stdout.take().expect("stdout")).lines();
    // The newest is never the one that is dropped, so it always comes.
    while numbers.last() != Some(&SENT) {
        let line = lines.next().expect("the newest is kept").expect("a line");
        let number = line.strip_suffix(&pad).expect("a whole payload");
        numbers.push(number.parse().expect("a number"));
    }
    interrupt(&listener.child);
    assert!(lines.next().is_none(), "something came after the newest");
    let (output, said) = listener.finish();

    assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]));
    let missing: usize = said
        .lines()
        .find_map(|line| line.split_once(" notification(s) are missing"))
        .map_or(0, |(before, _)| {
            let count = before.rsplit(' ').next().expect("a count");
            count.parse().expect("a number")
        });
    assert_eq!(numbers.len() + missing, SENT, "{said}");
    assert_eq!(code(&output), if missing == 0 { 8 } else { 9 }, "{said}");
}

/// A named pipe that nobody reads holds the client before it says that it
/// listens. Ctrl+C must still end it.
#[cfg(unix)]
#[test]
fn ctrl_c_ends_a_listen_whose_pipe_has_no_reader() {
    let Some(uri) = server() else { return };
    let root = tempfile::tempdir().expect("temp dir");
    let pipe = root.path().join("pipe");
    let made = Command::new("mkfifo").arg(&pipe).status().expect("mkfifo");
    assert!(made.success());
    let channel = format!("qa_stops_pipe_{}", std::process::id());
    let mut child = binary(root.path())
        .args(["listen", &uri, &channel, "--timeout", "120", "--force"])
        .arg("--output")
        .arg(&pipe)
        .stderr(Stdio::null())
        .spawn()
        .expect("start listen");
    let subscribed = format!(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE state = 'idle' AND query ILIKE 'LISTEN%{channel}%'"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while sql(root.path(), &uri, &subscribed) != "1" {
        assert!(std::time::Instant::now() < deadline, "it never subscribed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    interrupt(&child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let ended = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break Some(status);
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let ended = ended.expect("Ctrl+C did not end it");
    assert!(!ended.success());
}

#[test]
fn a_captured_table_has_one_heading_and_a_late_loss_keeps_what_came() {
    let Some(uri) = server() else { return };
    let root = tempfile::tempdir().expect("temp dir");
    let file = root.path().join("table");
    std::fs::write(&file, "an earlier capture").expect("a file");
    let path = file.to_str().expect("UTF-8 path");
    let channel = format!("qa_stops_table_{}", std::process::id());
    let options = ["--timeout", "60", "--force", "--output", path];
    let listener = Listener::start(root.path(), &uri, &channel, &options);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    for payload in ["first", "second"] {
        sql(root.path(), &uri, &format!("NOTIFY {channel}, '{payload}'"));
        while !std::fs::read_to_string(&file)
            .expect("the file")
            .contains(payload)
        {
            assert!(std::time::Instant::now() < deadline, "{payload} is missing");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    let ended = sql(
        root.path(),
        &uri,
        &format!(
            "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity \
             WHERE query ILIKE 'LISTEN%{channel}%'"
        ),
    );
    assert_eq!(ended, "1");
    let (output, said) = listener.finish();
    assert_eq!(code(&output), 4, "{said}");
    assert!(said.contains("Captured 2 notifications"), "{said}");
    let table = std::fs::read_to_string(&file).expect("the file");
    assert_eq!(table.matches("PAYLOAD").count(), 1, "{table}");
    assert_eq!(table.lines().count(), 4, "{table}");
}

// Restore drill -------------------------------------------------------------

/// A `pg_restore` that lists for real, and in place of restoring does `body`.
/// That gives a test the moment between the creation and the cleanup.
#[cfg(unix)]
struct Drill {
    db: Scratch,
    scratch: String,
    path: std::ffi::OsString,
}

#[cfg(unix)]
impl Drill {
    fn new(admin: &str, label: &str, body: &str) -> Self {
        use std::os::unix::fs::PermissionsExt as _;

        let db = Scratch::new(admin, label);
        db.sql("CREATE TABLE only_one (i int)");
        let archive = db.path("a.dump");
        let output = run(db.root(), &["backup", &db.uri, "--output", &archive]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let bin = db.root().join("bin");
        std::fs::create_dir(&bin).expect("bin");
        let real = std::env::var("PATH").expect("PATH");
        let script = format!(
            "#!/bin/sh\n\
             for a in \"$@\"; do case \"$a\" in --version|--list|-l)\n\
             PATH='{real}'; export PATH; exec pg_restore \"$@\";; esac; done\n\
             cd '{root}'\n: > began\n{body}\n",
            root = db.root().display()
        );
        let stub = bin.join("pg_restore");
        std::fs::write(&stub, script).expect("stub");
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let mut path = bin.into_os_string();
        path.push(":");
        path.push(real);
        Self {
            scratch: format!("{}_scratch", db.name),
            db,
            path,
        }
    }

    /// Starts the drill, and returns when its scratch database exists.
    fn start(&self, options: &[&str]) -> Child {
        let child = binary(self.db.root())
            .env("PATH", &self.path)
            .args(["restore-drill", &self.db.uri, "--backup"])
            .arg(self.db.path("a.dump"))
            .args(["--scratch-database", &self.scratch])
            .args(options)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the drill");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !self.db.root().join("began").exists() {
            assert!(std::time::Instant::now() < deadline, "no restore began");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        child
    }

    fn stop(child: Child) -> Output {
        interrupt(&child);
        child.wait_with_output().expect("wait")
    }

    /// Somebody else's database now has the name of the scratch database.
    fn give_the_name_away(&self) {
        self.db.admin(&format!("DROP DATABASE {}", self.scratch));
        self.db.admin(&format!("CREATE DATABASE {}", self.scratch));
    }

    /// The scratch database has another name now, which this returns.
    fn rename(&self) -> String {
        let moved = format!("{}_moved", self.db.name);
        let rename = format!("ALTER DATABASE {} RENAME TO {moved}", self.scratch);
        self.db.admin(&rename);
        moved
    }

    fn exists(&self, name: &str) -> bool {
        let count = format!("SELECT count(*) FROM pg_database WHERE datname = '{name}'");
        self.db.admin(&count) == "1"
    }
}

/// The drill knows that the database is not its own, so it may neither drop it
/// nor tell the reader to.
#[cfg(unix)]
#[test]
fn a_stopped_drill_neither_drops_nor_offers_to_drop_what_somebody_else_made() {
    let Some(admin) = server() else { return };
    let drill = Drill::new(&admin, "reused", "exec sleep 60");
    let child = drill.start(&[]);
    drill.give_the_name_away();
    let output = Drill::stop(child);
    let said = stderr(&output);
    assert_eq!(code(&output), 8, "{said}");
    assert!(drill.exists(&drill.scratch), "it dropped another's: {said}");
    assert!(said.contains("another database has the name"), "{said}");
    assert!(
        !said.contains("DROP DATABASE"),
        "it advises to drop a database that it knows is not its own: {said}"
    );
}

/// A name that is gone does not prove that the database is. The reader needs the
/// new name to find it.
#[cfg(unix)]
#[test]
fn a_stopped_drill_names_the_new_name_of_a_renamed_database() {
    let Some(admin) = server() else { return };
    let drill = Drill::new(&admin, "renamed", "exec sleep 60");
    let child = drill.start(&[]);
    let moved = drill.rename();
    let output = Drill::stop(child);
    let said = stderr(&output);
    assert_eq!(code(&output), 8, "{said}");
    assert!(drill.exists(&moved), "{said}");
    assert!(!said.contains("was dropped"), "{said}");
    assert!(said.contains("is still there"), "{said}");
    assert!(
        said.contains(&format!("DROP DATABASE \"{moved}\"")),
        "{said}"
    );
}

/// `--keep` wins over the cleanup, and the message says what was kept.
#[cfg(unix)]
#[test]
fn a_stopped_drill_with_keep_leaves_its_database_and_says_so() {
    let Some(admin) = server() else { return };
    let drill = Drill::new(&admin, "keep", "exec sleep 60");
    let child = drill.start(&["--keep"]);
    let output = Drill::stop(child);
    let said = stderr(&output);
    assert_eq!(code(&output), 8, "{said}");
    assert!(drill.exists(&drill.scratch), "{said}");
    assert!(said.contains("did not drop"), "{said}");
    assert!(said.contains(&drill.scratch), "{said}");
    assert!(!said.contains("Dropping"), "{said}");
}

/// The same when the restore failed by itself and the drill cleans up.
#[cfg(unix)]
#[test]
fn a_failed_drill_does_not_call_somebody_elses_database_its_own() {
    let Some(admin) = server() else { return };
    let body = "while [ ! -e go ]; do sleep 0.05; done; exit 1";
    let drill = Drill::new(&admin, "failed", body);
    let child = drill.start(&["--drop-on-failure"]);
    drill.give_the_name_away();
    std::fs::write(drill.db.root().join("go"), "").expect("go");
    let output = child.wait_with_output().expect("wait");
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(drill.exists(&drill.scratch), "it dropped another's");
    let report = stdout(&output);
    assert!(report.contains("another database has the name"), "{report}");
    assert!(
        !report.contains("scratch database was left in place")
            && !report.contains("kept for inspection"),
        "it says that its scratch database is still there: {report}"
    );
}

/// A report that says "dropped" would send nobody to look for the new name.
#[cfg(unix)]
#[test]
fn a_failed_drill_reports_the_new_name_of_a_renamed_database() {
    let Some(admin) = server() else { return };
    let body = "while [ ! -e go ]; do sleep 0.05; done; exit 1";
    let drill = Drill::new(&admin, "failed_renamed", body);
    let child = drill.start(&["--drop-on-failure"]);
    let moved = drill.rename();
    std::fs::write(drill.db.root().join("go"), "").expect("go");
    let output = child.wait_with_output().expect("wait");
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(drill.exists(&moved));
    let report = stdout(&output);
    assert!(
        report.contains(&format!("renamed the scratch database to {moved}")),
        "{report}"
    );
    assert!(!stderr(&output).contains("scratch database dropped"));
}

/// The report of the last good drill survives one that was stopped.
#[cfg(unix)]
#[test]
fn a_stopped_drill_leaves_the_earlier_report_and_no_partial_file() {
    let Some(admin) = server() else { return };
    let drill = Drill::new(&admin, "report", "exec sleep 60");
    let report = drill.db.path("report");
    std::fs::write(&report, "the last good drill").expect("a file");
    let child = drill.start(&["--output", &report, "--force"]);
    let output = Drill::stop(child);
    assert_eq!(code(&output), 8, "{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert!(!drill.exists(&drill.scratch));
    let kept = std::fs::read_to_string(&report).expect("the file");
    assert_eq!(kept, "the last good drill");
    assert!(!Path::new(&format!("{report}.partial")).exists());
}
