//! QA contract for `ignatius import` schema and table target resolution.
//!
//! Covers failure boundaries beyond the author's tests: case-sensitive schema
//! conflicts (including `PUBLIC` vs `public`), empty/quoted/malformed edge
//! forms, short flags (`-s`/`-t`), validation ordering ahead of production
//! guards, file reads, and connections, and live PostgreSQL routing across
//! colliding, quoted, dotted, spaced, case-sensitive, embedded-quote, and
//! Unicode schema/table names.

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

/// A database of its own, dropped when the test finishes.
struct Scratch {
    admin: String,
    name: String,
    uri: String,
    root: tempfile::TempDir,
}

impl Scratch {
    fn new(admin: &str, label: &str) -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let name = format!("ignatius_qa_import_{label}_{}", std::process::id());
        let _ = run(
            root.path(),
            &[
                "query",
                admin,
                "-c",
                &format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
            ],
        );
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
fn import_refuses_edge_malformed_and_empty_targets_before_reading_or_guarding() {
    let root = tempfile::tempdir().expect("temp dir");
    // Unreachable port, absent file, and production environment flag so any
    // out-of-order check shows up as a different error or exit code.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    let missing = "/definitely/not/a/readable/qa-import.csv";

    for malformed in [
        ".",
        "..",
        r#""""#,
        r#"""."b""#,
        r#""a".""""#,
        r#""a"b.c"#,
        r#"a."b"#,
        r#""a" ."#,
    ] {
        let output = run(
            root.path(),
            &[
                "import",
                uri,
                "--environment",
                "production",
                "-t",
                malformed,
                "-f",
                missing,
            ],
        );
        assert_eq!(code(&output), 2, "{malformed:?}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{malformed:?}");
        let err = stderr(&output);
        assert!(err.contains("cannot read the name"), "{malformed:?}: {err}");
        assert!(!err.contains("production"), "{malformed:?}: {err}");
        assert!(
            !err.contains("could not read import file"),
            "{malformed:?}: {err}"
        );
    }

    // Empty or whitespace-only --schema is refused even when --table is qualified.
    for empty in ["", "   ", "\t"] {
        let output = run(
            root.path(),
            &[
                "import",
                uri,
                "--environment",
                "production",
                "-s",
                empty,
                "-t",
                "sales.orders",
                "-f",
                missing,
            ],
        );
        assert_eq!(code(&output), 2, "{empty:?}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{empty:?}");
        let err = stderr(&output);
        assert!(err.contains("empty schema"), "{empty:?}: {err}");
        assert!(!err.contains("production"), "{empty:?}: {err}");
        assert!(
            !err.contains("could not read import file"),
            "{empty:?}: {err}"
        );
    }
}

#[test]
fn import_refuses_case_whitespace_and_literal_schema_conflicts_before_reading() {
    let root = tempfile::tempdir().expect("temp dir");
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    let missing = "/definitely/not/a/readable/qa-import.csv";

    // None of these may fold case, trim --schema, unquote --schema, or guess
    // how to split an unquoted multi-dot name.
    for (schema, table) in [
        ("PUBLIC", "public.orders"),
        ("public", "PUBLIC.orders"),
        ("public", "other.orders"),
        ("  sales", "sales.orders"),
        ("sales  ", "sales.orders"),
        (r#""sales""#, r#""sales".orders"#),
        ("a.b", "a.b.c"),
    ] {
        let output = run(
            root.path(),
            &[
                "import",
                uri,
                "--environment",
                "production",
                "--schema",
                schema,
                "--table",
                table,
                "--file",
                missing,
                "--no-header",
                "--dry-run",
            ],
        );
        assert_eq!(
            code(&output),
            2,
            "schema={schema:?} table={table:?}: {}",
            stderr(&output)
        );
        assert!(stdout(&output).is_empty(), "{schema:?}/{table:?}");
        let err = stderr(&output);
        assert!(
            err.contains("conflicts with schema"),
            "schema={schema:?} table={table:?}: {err}"
        );
        assert!(!err.contains("production"), "{schema:?}/{table:?}: {err}");
        assert!(
            !err.contains("could not read import file"),
            "{schema:?}/{table:?}: {err}"
        );
    }

    // Short flags `-s` and `-t` enforce the same conflict rule without
    // `--dry-run`, including with `--no-transaction` and `--format tsv`.
    let output = run(
        root.path(),
        &[
            "import",
            uri,
            "-s",
            "public",
            "-t",
            "other.orders",
            "-f",
            missing,
            "--no-header",
            "--no-transaction",
            "--format",
            "tsv",
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(stdout(&output).is_empty());
    let err = stderr(&output);
    assert!(err.contains("conflicts with schema"), "{err}");
    assert!(!err.contains("could not read import file"), "{err}");
}

#[test]
fn import_routes_live_qualified_quoted_and_colliding_names_to_the_exact_table() {
    let Some(admin) = server() else {
        return;
    };
    let scratch = Scratch::new(&admin, "routing");
    scratch.sql(
        r#"
        CREATE TABLE public.items (id int, note text);
        CREATE SCHEMA alt;
        CREATE TABLE alt.items (id int, note text);
        CREATE SCHEMA "ALT";
        CREATE TABLE "ALT".items (id int, note text);
        CREATE SCHEMA a;
        CREATE TABLE a."b.c" (id int, note text);
        CREATE SCHEMA "a.b";
        CREATE TABLE "a.b".c (id int, note text);
        CREATE SCHEMA "s""q";
        CREATE TABLE "s""q"."t. ""q""" (id int, note text);
        CREATE SCHEMA "données";
        CREATE TABLE "données"."café" (id int, note text);
        "#,
    );

    let csv_with_header = scratch.path("rows.csv");
    std::fs::write(&csv_with_header, "id,note\n1,alpha\n2,beta\n").expect("write csv");
    let csv_no_header = scratch.path("raw.csv");
    std::fs::write(&csv_no_header, "3,gamma\n").expect("write raw csv");
    let tsv_with_header = scratch.path("rows.tsv");
    std::fs::write(&tsv_with_header, "id\tnote\n4\tdelta\n").expect("write tsv");

    let count = |relation: &str| scratch.sql(&format!("SELECT count(*) AS n FROM {relation}"));

    // Unqualified table still defaults to public.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "-t",
            "items",
            "-f",
            &csv_with_header,
        ],
    );
    assert_eq!(count("public.items"), "n\n2\n");
    assert_eq!(count("alt.items"), "n\n0\n");
    assert_eq!(count(r#""ALT".items"#), "n\n0\n");

    // Matching explicit --schema public with qualified public.items lands in public only.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--schema",
            "public",
            "--table",
            "public.items",
            "--file",
            &csv_no_header,
            "--no-header",
        ],
    );
    assert_eq!(count("public.items"), "n\n3\n");
    assert_eq!(count("alt.items"), "n\n0\n");

    // Dry-run with --no-header on a qualified table rolls back cleanly.
    let dry = succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "alt.items",
            "--file",
            &csv_no_header,
            "--no-header",
            "--dry-run",
        ],
    );
    assert!(
        stdout(&dry).contains("Dry-run successful"),
        "{}",
        stdout(&dry)
    );
    assert_eq!(count("alt.items"), "n\n0\n");

    // Spaces around the dot still resolve cleanly.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "  alt . items  ",
            "--file",
            &csv_with_header,
        ],
    );
    assert_eq!(count("alt.items"), "n\n2\n");
    assert_eq!(count("public.items"), "n\n3\n");

    // --no-transaction and --no-header with --table alt.items commits into alt, not public.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "alt.items",
            "--file",
            &csv_no_header,
            "--no-header",
            "--no-transaction",
        ],
    );
    assert_eq!(count("alt.items"), "n\n3\n");
    assert_eq!(count("public.items"), "n\n3\n");

    // TSV import into a qualified table via short flags.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "-t",
            "alt.items",
            "-f",
            &tsv_with_header,
            "--format",
            "tsv",
        ],
    );
    assert_eq!(count("alt.items"), "n\n4\n");

    // Case-sensitive schema "ALT" is distinct from alt.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            r#""ALT".items"#,
            "--file",
            &csv_no_header,
            "--no-header",
        ],
    );
    assert_eq!(count(r#""ALT".items"#), "n\n1\n");
    assert_eq!(count("alt.items"), "n\n4\n");

    // Conflicts with explicit --schema never write to any table.
    for (schema, table) in [
        ("public", "alt.items"),
        ("PUBLIC", "public.items"),
        ("ALT", "alt.items"),
    ] {
        let refused = run(
            scratch.root(),
            &[
                "import",
                &scratch.uri,
                "--schema",
                schema,
                "--table",
                table,
                "--file",
                &csv_with_header,
            ],
        );
        assert_eq!(code(&refused), 2, "{schema}/{table}: {}", stderr(&refused));
        assert!(
            stderr(&refused).contains("conflicts with schema"),
            "{schema}/{table}: {}",
            stderr(&refused)
        );
    }
    assert_eq!(count("public.items"), "n\n3\n");
    assert_eq!(count("alt.items"), "n\n4\n");
    assert_eq!(count(r#""ALT".items"#), "n\n1\n");

    // Unquoted a.b.c follows parse_object_name (schema a, table "b.c") while
    // quoted "a.b".c targets schema "a.b", table c.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "a.b.c",
            "--file",
            &csv_no_header,
            "--no-header",
        ],
    );
    assert_eq!(count(r#"a."b.c""#), "n\n1\n");
    assert_eq!(count(r#""a.b".c"#), "n\n0\n");

    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            r#""a.b".c"#,
            "--file",
            &csv_with_header,
        ],
    );
    assert_eq!(count(r#""a.b".c"#), "n\n2\n");
    assert_eq!(count(r#"a."b.c""#), "n\n1\n");

    // Embedded double quotes, dot, and space round-trip intact.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            r#""s""q"."t. ""q""""#,
            "--file",
            &csv_no_header,
            "--no-header",
        ],
    );
    assert_eq!(count(r#""s""q"."t. ""q""""#), "n\n1\n");

    // Multi-byte UTF-8 quoted schema and table names import cleanly.
    succeeds(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            r#""données"."café""#,
            "--file",
            &csv_no_header,
            "--no-header",
        ],
    );
    assert_eq!(count(r#""données"."café""#), "n\n1\n");

    // Missing qualified table fails without leaking input row values, and
    // --verbose still exposes SQLSTATE 42P01 while omitting input row values.
    let secret_marker = "QA_IMPORT_SYNTHETIC_MARKER_VALUE";
    let marked_csv = scratch.path("marked.csv");
    std::fs::write(&marked_csv, format!("id,note\n9,{secret_marker}\n")).expect("write marked");
    let missing = run(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--table",
            "alt.does_not_exist",
            "--file",
            &marked_csv,
        ],
    );
    assert_ne!(code(&missing), 0, "expected missing table to fail");
    let err = stderr(&missing);
    assert!(
        err.contains(r#"COPY import failed: relation "alt.does_not_exist" does not exist"#),
        "{err}"
    );
    assert!(!err.contains(secret_marker), "{err}");
    assert!(
        !stdout(&missing).contains(secret_marker),
        "{}",
        stdout(&missing)
    );

    let missing_verbose = run(
        scratch.root(),
        &[
            "import",
            &scratch.uri,
            "--verbose",
            "--table",
            "alt.does_not_exist",
            "--file",
            &marked_csv,
        ],
    );
    assert_ne!(code(&missing_verbose), 0, "expected missing table to fail");
    let verbose_err = stderr(&missing_verbose);
    assert!(verbose_err.contains("42P01"), "{verbose_err}");
    assert!(!verbose_err.contains(secret_marker), "{verbose_err}");
    assert!(
        !stdout(&missing_verbose).contains(secret_marker),
        "{}",
        stdout(&missing_verbose)
    );
}

#[test]
fn the_names_in_the_header_decide_where_each_field_goes() {
    let Some(uri) = server() else { return };
    let scratch = Scratch::new(&uri, "header");
    scratch.sql("CREATE TABLE t (a text, b text DEFAULT 'kept')");
    let load = |content: &str, more: &[&str]| {
        let path = scratch.path("header.txt");
        std::fs::write(&path, content).expect("write the file");
        scratch.sql("TRUNCATE t");
        let mut args = vec!["import", scratch.uri.as_str(), "-t", "t", "-f", &path];
        args.extend(more);
        let output = run(scratch.root(), &args);
        (code(&output), scratch.sql("TABLE t"), stderr(&output))
    };

    for (content, more) in [
        ("b,a\nB,A\n", &[][..]),
        ("\u{feff}\"b\",\"a\"\r\nB,A\r\n", &[]),
        ("b\ta\nB\tA\n", &["--format", "tsv"]),
        ("a,b\nA,B\n", &[]),
    ] {
        let (code, rows, err) = load(content, more);
        assert_eq!(
            (code, rows.as_str()),
            (0, "a,b\nA,B\n"),
            "{content:?}: {err}"
        );
    }
    let (code, rows, err) = load("a\nA\n", &[]);
    assert_eq!((code, rows.as_str()), (0, "a,b\nA,kept\n"), "{err}");
    assert!(err.contains("left to the default: \"b\""), "{err}");

    let (code, rows, err) = load("a,other\n1,2\n", &[]);
    assert_eq!((code, rows.as_str()), (0, "a,b\n1,2\n"), "{err}");
    assert!(err.contains("has no column \"other\""), "{err}");

    for content in ["B,A\nB,A\n", "b,other\n1,2\n", "a,b,c\n1,2,3\n"] {
        let (code, rows, err) = load(content, &[]);
        assert_eq!((code, rows.as_str()), (2, "a,b\n"), "{content:?}: {err}");
        assert!(err.contains("nothing was imported"), "{err}");
    }
    let (code, rows, err) = load("b,a\n", &["--no-header"]);
    assert_eq!((code, rows.as_str()), (0, "a,b\nb,a\n"), "{err}");

    let (code, _, err) = load("a\nA\n", &["--schema", "nowhere"]);
    assert_eq!(code, 7, "{err}");
    assert!(err.contains("schema \"nowhere\" does not exist"), "{err}");
}
