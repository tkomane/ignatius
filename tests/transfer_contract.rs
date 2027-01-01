//! What a script sees of backup, restore, import and export.
//!
//! The live tests use whatever `pg_dump` and `pg_restore` are on `PATH`, against
//! whatever server `IGNATIUS_TEST_PG_URI` names.

#![allow(clippy::print_stderr)]

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Output, Stdio};

#[path = "support/live_tls.rs"]
mod live_tls;

fn binary(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command.env("IGNATIUS_CONFIG_DIR", root.join("config"));
    command.env("IGNATIUS_DATA_DIR", root.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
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

/// The address in `variable`, or `None` with a word about the skip.
fn live(variable: &str) -> Option<String> {
    let uri = std::env::var(variable).ok().filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: {variable} is not set");
    }
    uri
}

fn with_database(uri: &str, database: &str) -> String {
    let (base, query) = uri
        .split_once('?')
        .map_or((uri, None), |(base, query)| (base, Some(query)));
    let prefix = &base[..base.rfind('/').expect("URI has a database path")];
    match query {
        Some(query) => format!("{prefix}/{database}?{query}"),
        None => format!("{prefix}/{database}"),
    }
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
        let name = format!("ignatius_transfer_{label}_{}", std::process::id());
        succeeds(
            root.path(),
            &["query", admin, "-c", &format!("CREATE DATABASE {name}")],
        );
        Self {
            admin: admin.to_owned(),
            uri: with_database(admin, &name),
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

    fn sql(&self, sql: &str) -> String {
        stdout(&succeeds(
            self.root(),
            &["query", &self.uri, "--format", "csv", "-c", sql],
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        let _ = run(self.root.path(), &["query", &self.admin, "-c", &drop]);
    }
}

#[test]
fn a_dry_run_shows_the_tls_policy_and_no_secret() {
    let root = tempfile::tempdir().expect("temp dir");
    let uri =
        "postgres://app:hunter2@db.example/orders?sslrootcert=/ca.pem&sslcert=/c.pem&sslkey=/k.pem";
    for args in [
        ["backup", uri, "--output", "x.dump", "--dry-run"],
        ["restore", uri, "--input", "x.dump", "--dry-run"],
    ] {
        let shown = succeeds(root.path(), &args);
        let text = stdout(&shown);
        for line in [
            "Env: PGSSLMODE=verify-full",
            "Env: PGSSLROOTCERT=/ca.pem",
            "Env: PGSSLCERT=/c.pem",
            "Env: PGSSLKEY=/k.pem",
            "Env: PGPASSWORD=[redacted]",
        ] {
            assert!(text.lines().any(|shown| shown == line), "{line} in {text}");
        }
        assert!(!text.contains("hunter2") && !stderr(&shown).contains("hunter2"));
    }
}

#[test]
fn a_restore_is_refused_where_an_import_would_be() {
    let root = tempfile::tempdir().expect("temp dir");
    let archive = root.path().join("x.dump");
    std::fs::write(&archive, "never read").expect("write");
    let archive = archive.display().to_string();
    // Nothing listens there, so reaching for the server would exit with 4.
    let base = [
        "restore",
        "postgres://u:p@127.0.0.1:1/orders",
        "-i",
        &archive,
    ];
    for (options, expected) in [
        (&["--environment", "production"][..], "--confirm-production"),
        (&["--read-only"], "read-only"),
        (&["--clean", "--create"], "drop that database yourself"),
        (
            &[
                "--environment",
                "production",
                "--confirm-production",
                "--read-only",
            ],
            "read-only",
        ),
    ] {
        let refused = run(root.path(), &[&base[..], options].concat());
        assert_eq!(code(&refused), 2, "{options:?}: {}", stderr(&refused));
        assert!(stderr(&refused).contains(expected), "{}", stderr(&refused));
    }
}

/// A `pg_dump` that writes down its environment, then does what `body` says.
#[cfg(unix)]
fn stub_pg_dump(root: &Path, body: &str) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt;

    let directory = root.join("bin");
    std::fs::create_dir_all(&directory).expect("bin");
    let tool = directory.join("pg_dump");
    let script = format!(
        "#!/bin/sh\nenv > '{}'\nwhile [ \"$1\" != -f ]; do shift; done\n{body}\n",
        root.join("env").display()
    );
    std::fs::write(&tool, script).expect("write stub");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let mut path = directory.into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    path
}

#[cfg(unix)]
#[test]
fn nothing_in_the_environment_overrides_the_resolved_target() {
    let root = tempfile::tempdir().expect("temp dir");
    let path = stub_pg_dump(root.path(), "echo dump > \"$2\"");
    let services = root.path().join("services");
    std::fs::write(&services, "[other]\nsslmode=disable\n").expect("write");
    let backup = |variable: &str, value: &str| {
        binary(root.path())
            .env("PATH", &path)
            .env("PGSERVICEFILE", &services)
            .env(variable, value)
            .args(["backup", "postgres://u:p@db.example/d?sslmode=verify-full"])
            .arg("--output")
            .arg(root.path().join("x.dump"))
            .env("PGSSLROOTCERT", "/ca.pem")
            .output()
            .expect("run")
    };
    // It names another server, so no command goes on with it.
    let refused = backup("PGHOSTADDR", "192.0.2.1");
    assert_eq!(code(&refused), 3, "{}", stderr(&refused));
    assert!(stderr(&refused).contains("PGHOSTADDR"));
    assert!(!root.path().join("env").exists(), "pg_dump was started");

    let output = backup("PGSERVICE", "other");
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let seen = std::fs::read_to_string(root.path().join("env")).expect("environment");
    let value = |name: &str| {
        seen.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
    };
    assert_eq!(value("PGSSLMODE"), Some("verify-full"));
    assert_eq!(value("PGSSLROOTCERT"), Some("/ca.pem"));
    assert_eq!(value("PGPASSWORD"), Some("p"));
    assert_eq!(value("PGSERVICE"), None);
}

#[cfg(unix)]
#[test]
fn a_failed_backup_leaves_the_last_good_one_and_nothing_else() {
    let root = tempfile::tempdir().expect("temp dir");
    let destination = root.path().join("latest.dump");
    std::fs::write(&destination, "the last good backup").expect("write");
    let path = stub_pg_dump(root.path(), "echo cut > \"$2\"; exit 1");
    let output = binary(root.path())
        .env("PATH", path)
        .args(["backup", "postgres://u:p@127.0.0.1:1/d", "--force"])
        .arg("--output")
        .arg(&destination)
        .output()
        .expect("run");
    assert_eq!(code(&output), 4, "{}", stderr(&output));
    assert!(stderr(&output).contains("is unchanged"));
    assert_eq!(
        std::fs::read_to_string(&destination).expect("backup"),
        "the last good backup"
    );
    assert!(!root.path().join("latest.dump.partial").exists());
}

#[test]
fn a_rejected_password_exits_5_and_leaves_no_file() {
    let Some(uri) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let (scheme, rest) = uri.split_once("://").expect("scheme");
    let (login, server) = rest.split_once('@').expect("login");
    let user = login.split(':').next().expect("user");
    let wrong = format!("{scheme}://{user}:wrong@{server}");
    let destination = root.path().join("x.dump");
    let output = binary(root.path())
        .args(["backup", &wrong, "--output"])
        .arg(&destination)
        .output()
        .expect("run");
    assert_eq!(code(&output), 5, "{}", stderr(&output));
    assert!(!destination.exists());
    assert!(!root.path().join("x.dump.partial").exists());
}

#[test]
fn a_backup_is_private_and_restores_into_a_confirmed_production_target() {
    let Some(admin) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let source = Scratch::new(&admin, "source");
    source.sql(
        "CREATE SCHEMA \"Mixed Case\"; CREATE TABLE \"Mixed Case\".\"Notes\" (note text); \
         INSERT INTO \"Mixed Case\".\"Notes\" VALUES ('kept'); CREATE TABLE left_out (id int)",
    );
    let archive = source.path("schema.dump");
    succeeds(
        source.root(),
        &["backup", &source.uri, "-n", "Mixed Case", "-o", &archive],
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&archive).expect("archive").permissions();
        assert_eq!(mode.mode() & 0o777, 0o600);
    }

    // Also where the tools send a setting that this server does not know.
    let destination = Scratch::new(&admin, "destination");
    let restore = [
        "restore",
        &destination.uri,
        "-i",
        &archive,
        "--environment",
        "production",
        "--confirm-production",
    ];
    succeeds(destination.root(), &restore);
    assert_eq!(
        destination.sql("TABLE \"Mixed Case\".\"Notes\""),
        "note\nkept\n"
    );
    assert_eq!(
        destination.sql("SELECT to_regclass('left_out') IS NULL AS absent"),
        "absent\nt\n"
    );

    // Everything is there already, so the second one has real errors to report.
    let again = run(destination.root(), &restore);
    assert_eq!(code(&again), 7, "{}", stderr(&again));
    assert!(stderr(&again).contains("only a part of the archive"));

    // The archive's database exists, and pg_restore would restore into it anyway.
    let created = run(
        destination.root(),
        &["restore", &destination.uri, "-i", &archive, "--create"],
    );
    assert_eq!(code(&created), 2, "{}", stderr(&created));
    assert!(stderr(&created).contains(&source.name));
}

#[test]
fn a_backup_verifies_the_server_as_it_was_asked_to() {
    let Some(uri) = live("IGNATIUS_TEST_PG_TLS_URI") else {
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let trusted = live_tls::verifying_the_certificate(&uri);
    let archive = root.path().join("x.dump").display().to_string();
    succeeds(
        root.path(),
        &["backup", &trusted, "--schema-only", "-o", &archive],
    );

    // Without the development authority, the system's store decides, and it does
    // not know this server.
    let base = uri.split('?').next().expect("address");
    let untrusted = format!("{base}?sslmode=verify-full");
    let refused = root.path().join("refused.dump");
    let output = binary(root.path())
        .args(["backup", &untrusted, "--output"])
        .arg(&refused)
        .output()
        .expect("run");
    assert_eq!(code(&output), 6, "{}", stderr(&output));
    assert!(!refused.exists());
}

#[test]
fn null_the_empty_string_and_a_backslash_n_survive_every_format() {
    let Some(admin) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let scratch = Scratch::new(&admin, "formats");
    scratch.sql(
        "CREATE TABLE kept (id int, t text); CREATE TABLE loaded (LIKE kept); \
         INSERT INTO kept VALUES (1, NULL), (2, ''), (3, '\\N'), (4, 'NULL'), (5, E'a\\tb\\\\')",
    );
    for format in ["tsv", "csv", "binary"] {
        let file = scratch.path(format);
        // The header, which TSV has only from PostgreSQL 15, is not the point here.
        let shared = ["--format", format, "--no-header"];
        succeeds(
            scratch.root(),
            &[&["export", &scratch.uri, "kept", "-o", &file], &shared[..]].concat(),
        );
        succeeds(
            scratch.root(),
            &[
                &["import", &scratch.uri, "-t", "loaded", "-f", &file],
                &shared[..],
            ]
            .concat(),
        );
        assert_eq!(
            scratch.sql("SELECT count(*) AS n FROM kept JOIN loaded ON kept.id = loaded.id AND kept.t IS NOT DISTINCT FROM loaded.t"),
            "n\n5\n",
            "{format}"
        );
        scratch.sql("TRUNCATE loaded");
    }

    // What `COPY ... TO` writes, and the way back to the old reading.
    let tsv = stdout(&succeeds(
        scratch.root(),
        &[
            "export",
            &scratch.uri,
            "kept",
            "--format",
            "tsv",
            "--no-header",
        ],
    ));
    assert_eq!(tsv, "1\t\\N\n2\t\n3\t\\\\N\n4\tNULL\n5\ta\\tb\\\\\n");
    std::fs::write(scratch.path("blank.tsv"), "6\t\n").expect("write");
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "-t",
            "loaded",
            "-f",
            &scratch.path("blank.tsv"),
            "--format",
            "tsv",
            "--no-header",
            "--null",
            "",
        ],
    );
    assert_eq!(scratch.sql("SELECT t IS NULL AS n FROM loaded"), "n\nt\n");
}

#[test]
fn a_csv_delimiter_comes_from_the_header_or_from_the_flag() {
    let Some(admin) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let scratch = Scratch::new(&admin, "delimiter");
    scratch.sql("CREATE TABLE one (note text); CREATE TABLE two (id int, note text)");
    let import = |table: &str, contents: &str, options: &[&str]| {
        std::fs::write(scratch.path("in.csv"), contents).expect("write");
        let file = scratch.path("in.csv");
        run(
            scratch.root(),
            &[&["import", &scratch.uri, "-t", table, "-f", &file], options].concat(),
        )
    };

    let data = import("one", "note\nhello; world\n", &[]);
    assert_eq!(code(&data), 0, "{}", stderr(&data));
    assert_eq!(scratch.sql("TABLE one"), "note\nhello; world\n");

    let header = import("two", "id;note\n1;a,b\n", &[]);
    assert_eq!(code(&header), 0, "{}", stderr(&header));
    assert!(
        stderr(&header).contains("semicolons"),
        "{}",
        stderr(&header)
    );
    assert_eq!(scratch.sql("SELECT note FROM two"), "note\n\"a,b\"\n");

    for typed in ["||", ""] {
        let refused = import("two", "2||x\n", &["--no-header", "--delimiter", typed]);
        assert_eq!(code(&refused), 2, "{typed:?}: {}", stderr(&refused));
    }
    let tab = stdout(&succeeds(
        scratch.root(),
        &["export", &scratch.uri, "two", "--delimiter", "\\t"],
    ));
    assert_eq!(tab, "id\tnote\n1\ta,b\n");
}

#[test]
fn an_import_reads_a_large_file_as_it_goes() {
    let Some(admin) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let scratch = Scratch::new(&admin, "large");
    scratch.sql("CREATE TABLE large (id int, filler text)");
    let filler = "x".repeat(1_000);
    let mut contents = String::from("id\tfiller\n");
    for id in 0..500 {
        contents.push_str(&format!("{id}\t{filler}\n"));
    }
    std::fs::write(scratch.path("large.tsv"), &contents).expect("write");
    let loaded = succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "-t",
            "large",
            "-f",
            &scratch.path("large.tsv"),
            "--format",
            "tsv",
        ],
    );
    let expected = format!("Rows: 500, Bytes: {},", contents.len());
    assert!(stdout(&loaded).contains(&expected), "{}", stdout(&loaded));
    assert_eq!(
        scratch.sql("SELECT count(DISTINCT id) AS n, min(length(filler)) AS l FROM large"),
        "n,l\n500,1000\n"
    );
}

/// PostgreSQL fails at row 150000, long after the first rows were printed.
#[test]
fn an_export_that_fails_while_it_prints_says_that_the_output_is_a_part() {
    let Some(uri) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let run = |sql: &str| {
        let output = binary(root.path())
            .args(["export", &uri, sql, "--no-header"])
            .output()
            .expect("run export");
        assert_eq!(code(&output), 7, "{}", stderr(&output));
        output
    };
    let late = run("SELECT 1 / (150000 - g) FROM generate_series(1, 200000) AS g");
    assert!(!late.stdout.is_empty());
    assert!(
        stderr(&late).contains("do not use the output: only part of the result"),
        "{}",
        stderr(&late)
    );
    // A small one is printed whole or not at all.
    let early = run("SELECT 1 / (150 - g) FROM generate_series(1, 200) AS g");
    assert_eq!(stdout(&early), "");
    assert!(!stderr(&early).contains("only part"), "{}", stderr(&early));
}

#[test]
fn an_export_ends_quietly_when_its_reader_has_enough() {
    let Some(uri) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let mut child = binary(root.path())
        .args(["export", &uri, "SELECT generate_series(1, 300000) AS n"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut first = String::new();
    BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut first)
        .expect("first line");
    assert_eq!(first, "n\n");
    let mut errors = String::new();
    let mut stream = child.stderr.take().expect("stderr");
    stream.read_to_string(&mut errors).expect("stderr");
    assert_eq!(child.wait().expect("exit").code(), Some(0), "{errors}");
    assert_eq!(errors, "");
}

#[test]
fn an_import_accepts_qualified_and_quoted_table_names() {
    let Some(admin) = live("IGNATIUS_TEST_PG_URI") else {
        return;
    };
    let scratch = Scratch::new(&admin, "qualified");
    scratch.sql(
        r#"
        CREATE SCHEMA sales;
        CREATE TABLE sales.orders (id int, note text);
        CREATE TABLE sales."odd.table" (id int, note text);
        CREATE SCHEMA "my.schema";
        CREATE TABLE "my.schema"."my table" (id int, note text);
        "#,
    );
    let file = scratch.path("rows.csv");
    std::fs::write(&file, "id,note\n1,alpha\n2,beta\n").expect("write");

    let dry_run = succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "sales.orders",
            "--file",
            &file,
            "--dry-run",
        ],
    );
    assert!(
        stdout(&dry_run).contains("Dry-run successful"),
        "{}",
        stdout(&dry_run)
    );
    assert_eq!(
        scratch.sql("SELECT count(*) AS n FROM sales.orders"),
        "n\n0\n"
    );

    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "sales.orders",
            "--file",
            &file,
        ],
    );
    assert_eq!(
        scratch.sql("SELECT count(*) AS n FROM sales.orders"),
        "n\n2\n"
    );

    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--schema",
            "sales",
            "--table",
            "sales.orders",
            "--file",
            &file,
        ],
    );
    assert_eq!(
        scratch.sql("SELECT count(*) AS n FROM sales.orders"),
        "n\n4\n"
    );

    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            r#""my.schema"."my table""#,
            "--file",
            &file,
        ],
    );
    assert_eq!(
        scratch.sql(r#"SELECT count(*) AS n FROM "my.schema"."my table""#),
        "n\n2\n"
    );

    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--schema",
            "sales",
            "--table",
            r#""odd.table""#,
            "--file",
            &file,
        ],
    );
    assert_eq!(
        scratch.sql(r#"SELECT count(*) AS n FROM sales."odd.table""#),
        "n\n2\n"
    );

    let conflict = run(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--schema",
            "public",
            "--table",
            "sales.orders",
            "--file",
            &file,
        ],
    );
    assert_eq!(code(&conflict), 2, "{}", stderr(&conflict));
    assert!(
        stderr(&conflict).contains("conflicts with schema"),
        "{}",
        stderr(&conflict)
    );
    assert_eq!(
        scratch.sql("SELECT count(*) AS n FROM sales.orders"),
        "n\n4\n"
    );
}
