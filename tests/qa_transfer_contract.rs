//! QA contract for backup, restore, import and export: what must hold for
//! somebody who trusts the exit code and the file that is left behind.
//!
//! The live tests use whatever `pg_dump` and `pg_restore` are on `PATH`, against
//! whatever server `IGNATIUS_TEST_PG_URI` names. The others need no server.

#![allow(clippy::print_stderr)]

use std::path::Path;
use std::process::{Command, Output};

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
fn succeeds(root: &Path, args: &[&str]) -> Output {
    let output = run(root, args);
    assert_eq!(code(&output), 0, "{:?}: {}", &args[..1], stderr(&output));
    output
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

/// A database of its own, dropped at the end of the test.
struct Scratch {
    admin: String,
    name: String,
    uri: String,
    root: tempfile::TempDir,
}

impl Scratch {
    fn new(admin: &str, label: &str) -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let name = format!("ignatius_qa_transfer_{label}_{}", std::process::id());
        succeeds(
            root.path(),
            &["query", admin, "-c", &format!("CREATE DATABASE {name}")],
        );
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

    /// The rows of `sql` as CSV without a header.
    fn rows(&self, sql: &str) -> String {
        let args = [
            "query",
            &self.uri,
            "--format",
            "csv",
            "--no-header",
            "-c",
            sql,
        ];
        stdout(&succeeds(self.root(), &args)).trim().to_owned()
    }

    fn sql(&self, sql: &str) {
        succeeds(self.root(), &["query", &self.uri, "-c", sql]);
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        let _ = run(self.root.path(), &["query", &self.admin, "-c", &drop]);
    }
}

/// `pg_dump` and `pg_restore` that write down how they were started, then do
/// what `body` says with the output file in `$out`. Returns the `PATH` to use.
#[cfg(unix)]
fn stub_tools(root: &Path, body: &str) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt;

    let directory = root.join("bin");
    std::fs::create_dir_all(&directory).expect("bin");
    for tool in ["pg_dump", "pg_restore"] {
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = --version ]; then echo '{tool} (PostgreSQL) 18.1'; exit 0; fi\n\
             root='{root}'\n\
             env > \"$root/env\"\n\
             printf '%s\\n' \"$@\" > \"$root/args\"\n\
             out=/dev/null\n\
             while [ $# -gt 0 ]; do if [ \"$1\" = -f ]; then out=$2; fi; shift; done\n\
             {body}\n",
            root = root.display()
        );
        let path = directory.join(tool);
        std::fs::write(&path, script).expect("write stub");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    }
    let mut path = directory.into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    path
}

/// One real error beside the expected one must count, on a server that does not
/// know the setting `pg_restore` 17 sends, and also on one that does.
#[test]
fn a_single_lost_table_fails_the_restore_and_the_drill() {
    let Some(admin) = server() else {
        return;
    };
    let source = Scratch::new(&admin, "lossy");
    // The check of `aa` reads `zz`, which a restore fills later, so the rows of
    // `aa` are refused. Nothing else in the archive fails.
    source.sql(
        "CREATE TABLE zz (v int); INSERT INTO zz VALUES (1); \
         CREATE FUNCTION filled() RETURNS boolean LANGUAGE plpgsql AS \
         'BEGIN RETURN EXISTS (SELECT FROM public.zz); END'; \
         CREATE TABLE aa (i int CHECK (filled())); INSERT INTO aa VALUES (1)",
    );
    let archive = source.path("lossy.dump");
    succeeds(source.root(), &["backup", &source.uri, "-o", &archive]);

    let destination = Scratch::new(&admin, "lost");
    let restored = run(
        destination.root(),
        &["restore", &destination.uri, "-i", &archive],
    );
    let said = stderr(&restored);
    assert_eq!(code(&restored), 7, "{said}");
    assert!(said.contains("only a part of the archive"), "{said}");
    assert!(!said.contains("harmless") && !said.contains("completed successfully"));
    assert_eq!(
        destination.rows("SELECT (SELECT count(*) FROM aa), (SELECT count(*) FROM zz)"),
        "0,1"
    );

    let drill = run(
        source.root(),
        &[
            "restore-drill",
            &source.uri,
            "-b",
            &archive,
            "--drop-on-failure",
        ],
    );
    assert_ne!(code(&drill), 0);
    assert!(stdout(&drill).contains("FAILED"), "{}", stdout(&drill));
    assert!(
        stdout(&drill).contains("aa_check"),
        "the drill must name the error that counts: {}",
        stdout(&drill)
    );
}

/// `--create` with a database that exists must leave that database alone.
#[test]
fn a_refused_create_changes_nothing_in_the_archive_database() {
    let Some(admin) = server() else {
        return;
    };
    let source = Scratch::new(&admin, "alone");
    source.sql("CREATE TABLE kept (i int); INSERT INTO kept VALUES (1)");
    let archive = source.path("kept.dump");
    succeeds(source.root(), &["backup", &source.uri, "-o", &archive]);
    source.sql("DROP TABLE kept; CREATE TABLE newer (i int)");

    for options in [&["--create"][..], &["--create", "--clean"]] {
        let refused = run(
            source.root(),
            &[&["restore", &admin, "-i", &archive], options].concat(),
        );
        assert_eq!(code(&refused), 2, "{options:?}: {}", stderr(&refused));
        assert_eq!(
            source.rows("SELECT to_regclass('kept') IS NULL, to_regclass('newer') IS NOT NULL"),
            "t,t"
        );
    }
}

/// The tools must get every host and the protection, and nobody who can list the
/// processes of the machine, or reads a dry run, may see the password.
#[cfg(unix)]
#[test]
fn the_tools_get_the_whole_connection_and_no_argument_holds_the_password() {
    let root = tempfile::tempdir().expect("temp dir");
    let path = stub_tools(root.path(), "echo archive > \"$out\"");
    let archive = root.path().join("given.dump");
    std::fs::write(&archive, "archive").expect("write");
    let archive = archive.display().to_string();
    let output = root.path().join("new.dump").display().to_string();
    let uri = "postgres://app:s3cr3t-word@one.example:5444,two.example/host%3Devil%20sslmode%3Ddisable\
               ?sslmode=verify-full&target_session_attrs=read-write";

    for args in [
        ["backup", uri, "-o", &output],
        ["restore", uri, "-i", &archive],
    ] {
        let done = binary(root.path())
            .env("PATH", &path)
            .args(args)
            .output()
            .expect("run");
        assert_eq!(code(&done), 0, "{}", stderr(&done));
        let arguments = std::fs::read_to_string(root.path().join("args")).expect("arguments");
        let given: Vec<&str> = arguments.lines().collect();
        let after = |flag: &str| {
            let at = given.iter().position(|argument| *argument == flag);
            at.and_then(|at| given.get(at + 1)).copied()
        };
        assert_eq!(after("-h"), Some("one.example,two.example"));
        assert_eq!(after("-p"), Some("5444,5432"));
        // As it stands, the name would be read as a connection string that leaves
        // for another host without TLS.
        assert_eq!(after("-d"), Some("dbname='host=evil sslmode=disable'"));
        let variables = std::fs::read_to_string(root.path().join("env")).expect("environment");
        for line in [
            "PGSSLMODE=verify-full",
            "PGSSLROOTCERT=system",
            "PGTARGETSESSIONATTRS=read-write",
            "PGPASSWORD=s3cr3t-word",
        ] {
            assert!(variables.lines().any(|seen| seen == line), "{line}");
        }

        let mut dry = args.to_vec();
        dry.push("--dry-run");
        let dry = binary(root.path())
            .env("PATH", &path)
            .args(dry)
            .output()
            .expect("run");
        for text in [
            arguments,
            stdout(&done),
            stderr(&done),
            stdout(&dry),
            stderr(&dry),
        ] {
            assert!(!text.contains("s3cr3t-word"), "{text}");
        }
    }
}

/// `Ctrl+C` in the middle of a backup that replaces a good one.
#[cfg(unix)]
#[test]
fn an_interrupted_backup_keeps_the_good_one_and_leaves_no_partial_file() {
    use std::time::{Duration, Instant};

    let root = tempfile::tempdir().expect("temp dir");
    // It writes a part, says so, and ends when it is interrupted, as pg_dump does.
    let path = stub_tools(
        root.path(),
        "trap 'exit 1' INT\necho part > \"$out\"\necho $$ > \"$root/started\"\n\
         i=0; while [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done",
    );
    let destination = root.path().join("nightly.dump");
    std::fs::write(&destination, "last night").expect("write");
    let child = binary(root.path())
        .env("PATH", path)
        .args(["backup", "postgres://u:p@127.0.0.1:1/d", "--force", "-o"])
        .arg(&destination)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");

    let started = root.path().join("started");
    let deadline = Instant::now() + Duration::from_secs(30);
    let tool = loop {
        let pid = std::fs::read_to_string(&started).unwrap_or_default();
        if pid.ends_with('\n') {
            break pid.trim().to_owned();
        }
        assert!(Instant::now() < deadline, "the tool never started");
        std::thread::sleep(Duration::from_millis(20));
    };
    // A terminal sends the interrupt to both.
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string(), &tool])
        .status()
        .expect("kill");
    assert!(status.success());

    let output = child.wait_with_output().expect("wait");
    assert_eq!(code(&output), 8, "{}", stderr(&output));
    assert!(stderr(&output).contains("cancelled"), "{}", stderr(&output));
    assert_eq!(
        std::fs::read_to_string(&destination).expect("backup"),
        "last night"
    );
    assert!(!root.path().join("nightly.dump.partial").exists());
}

/// What `psql` and `COPY` write, with the line ends of any platform and a header
/// longer than one read, must arrive value for value.
#[test]
fn a_tsv_file_from_elsewhere_arrives_value_for_value() {
    let Some(admin) = server() else {
        return;
    };
    let scratch = Scratch::new(&admin, "tsv");
    scratch.sql("CREATE TABLE got (id int, t text)");
    // An escaped line end belongs to the header's name, wherever a read ends.
    let long_header = format!("id\t{}\\\n still the header", "\\\\".repeat(70_000));
    for (label, end, header) in [
        ("unix", "\n", "id\tt"),
        ("windows", "\r\n", "id\tt"),
        ("old mac", "\r", "id\tt"),
        ("long header", "\n", &long_header),
    ] {
        let lines = [
            header,
            "1\t\\N",
            "2\t",
            "3\t\\\\N",
            "4\ta\\tb\\\\c",
            "5\tone\\r\\ntwo",
            "6\tNULL",
        ];
        let file = scratch.path("in.tsv");
        std::fs::write(&file, lines.join(end)).expect("write");
        scratch.sql("TRUNCATE got");
        succeeds(
            scratch.root(),
            &[
                "import",
                &scratch.uri,
                "-t",
                "got",
                "-f",
                &file,
                "--format",
                "tsv",
            ],
        );
        assert_eq!(
            scratch.rows(
                "SELECT count(*) FROM got JOIN (VALUES (1, NULL), (2, ''), (3, '\\N'), \
                 (4, E'a\\tb\\\\c'), (5, E'one\\r\\ntwo'), (6, 'NULL')) AS want(id, t) \
                 ON got.id = want.id AND got.t IS NOT DISTINCT FROM want.t"
            ),
            "6",
            "{label}"
        );
    }
}

/// A file that is wrong in its last line, or ends in the middle of a value.
#[test]
fn an_import_that_fails_late_leaves_no_row() {
    let Some(admin) = server() else {
        return;
    };
    let scratch = Scratch::new(&admin, "late");
    scratch.sql("CREATE TABLE got (id int, t text)");
    let mut contents = String::from("id,t\n");
    for id in 0..30_000 {
        contents.push_str(&format!("{id},some text\n"));
    }
    for ending in ["not a number,x\n", "30000,\"never closed"] {
        let file = scratch.path("in.csv");
        std::fs::write(&file, format!("{contents}{ending}")).expect("write");
        let failed = run(
            scratch.root(),
            &["import", &scratch.uri, "-t", "got", "-f", &file],
        );
        assert_eq!(code(&failed), 7, "{ending:?}: {}", stderr(&failed));
        assert_eq!(scratch.rows("SELECT count(*) FROM got"), "0", "{ending:?}");
    }
}
