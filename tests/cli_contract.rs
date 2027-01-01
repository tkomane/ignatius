//! The non-interactive command-line contract.
//!
//! These run the real binary as a subprocess, because that is the only way to
//! prove what a script will actually observe: exit codes, which stream carries
//! what, and whether anything decorative leaks into piped output.
//!
//! Everything here works without a database except where noted.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

use std::env;
use std::process::{Command, Output};

#[path = "support/live_tls.rs"]
mod live_tls;
#[path = "support/own_repository.rs"]
mod own_repository;
#[path = "support/pooler.rs"]
mod pooler;

fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    // Never touch the developer's real configuration or local state while
    // testing. The history is a file of SQL, so the data directory matters as
    // much as the configuration one.
    command.env("IGNATIUS_CONFIG_DIR", temp_config_dir());
    command.env("IGNATIUS_DATA_DIR", temp_config_dir().join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
    ] {
        command.env_remove(key);
    }
    command
}

/// A per-process temporary configuration directory.
fn temp_config_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ignatius-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp config dir");
    dir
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

fn command_stdout(command: &str, args: &[&str]) -> String {
    let output = Command::new(command)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run {command}: {error}"));
    assert!(
        output.status.success(),
        "{command} {args:?} failed: {}",
        stderr(&output)
    );
    stdout(&output)
}

fn identity_field<'a>(text: &'a str, label: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(label))
        .map(str::trim)
        .unwrap_or_else(|| panic!("missing {label} in {text}"))
}

#[test]
fn help_and_version_succeed_and_go_to_stdout() {
    let output = binary().arg("--help").output().expect("run");
    assert_eq!(code(&output), 0);
    assert!(
        stdout(&output).contains("PostgreSQL"),
        "{}",
        stdout(&output)
    );

    let output = binary().arg("--version").output().expect("run");
    assert_eq!(code(&output), 0);
    assert!(stdout(&output).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn an_unknown_flag_is_a_usage_error() {
    let output = binary()
        .arg("--definitely-not-a-flag")
        .output()
        .expect("run");
    assert_eq!(code(&output), 2, "usage errors exit 2");
    assert!(
        stdout(&output).is_empty(),
        "usage errors do not pollute stdout"
    );
    assert!(!stderr(&output).is_empty());
}

#[test]
fn import_rejects_dry_run_without_transaction_before_reading_input() {
    let output = binary()
        .args([
            "import",
            "postgres://127.0.0.1/unused",
            "--table",
            "items",
            "--file",
            "/definitely/not/a/readable/import.csv",
            "--dry-run",
            "--no-transaction",
        ])
        .output()
        .expect("run conflicting import");
    assert_eq!(code(&output), 2, "Clap usage conflict: {}", stderr(&output));
    assert!(!stderr(&output).contains("could not read import file"));
    assert!(
        stderr(&output).contains("cannot be used with"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn import_validates_schema_and_table_before_reading_or_connecting() {
    // Nothing listens on port 1 and the file does not exist, so exit 4 or a file
    // read error would mean validation ran too late.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    let missing_file = "/definitely/not/a/readable/import.csv";

    for name in [
        "",
        "   ",
        ".t",
        "s.",
        r#""open.t"#,
        r#""s"."t"x"#,
        r#""a"."b"."c""#,
    ] {
        let output = binary()
            .args(["import", uri, "--table", name, "--file", missing_file])
            .output()
            .expect("run import with malformed table");
        assert_eq!(code(&output), 2, "{name:?}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{name:?}");
        assert!(
            stderr(&output).contains("cannot read the name"),
            "{name:?}: {}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("could not read import file"),
            "{name:?}: {}",
            stderr(&output)
        );
    }

    for (schema, table) in [
        ("public", "analytics.orders"),
        ("other", "analytics.orders"),
        ("Analytics", "analytics.orders"),
    ] {
        let output = binary()
            .args([
                "import",
                uri,
                "--schema",
                schema,
                "--table",
                table,
                "--file",
                missing_file,
            ])
            .output()
            .expect("run import with conflicting schema");
        assert_eq!(code(&output), 2, "{schema}/{table}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{schema}/{table}");
        assert!(
            stderr(&output).contains("conflicts with schema"),
            "{schema}/{table}: {}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("could not read import file"),
            "{schema}/{table}: {}",
            stderr(&output)
        );
    }

    for empty in ["", "   "] {
        let output = binary()
            .args([
                "import",
                uri,
                "--schema",
                empty,
                "--table",
                "orders",
                "--file",
                missing_file,
            ])
            .output()
            .expect("run import with empty schema");
        assert_eq!(code(&output), 2, "{empty:?}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{empty:?}");
        assert!(
            stderr(&output).contains("empty schema"),
            "{empty:?}: {}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("could not read import file"),
            "{empty:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn an_invalid_sslmode_is_a_usage_error_and_names_the_alternatives() {
    let output = binary()
        .args(["query", "-c", "SELECT 1", "--sslmode", "sort-of"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 2);
    let message = stderr(&output);
    assert!(message.contains("sslmode"), "{message}");
    assert!(
        message.contains("verify-full"),
        "the safe option is named: {message}"
    );
}

#[test]
fn result_diff_offline_cli_contract() {
    let help = binary()
        .args(["result-diff", "--help"])
        .output()
        .expect("run ignatius result-diff --help");
    assert_eq!(code(&help), 0);
    let help_text = stdout(&help);
    assert!(help_text.contains("--key"), "{help_text}");
    assert!(help_text.contains("--format"), "{help_text}");
    assert!(help_text.contains("--output"), "{help_text}");
    assert!(help_text.contains("--force"), "{help_text}");

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ignatius-result-diff-contract-{unique}"));
    std::fs::create_dir_all(&dir).unwrap();

    let baseline = dir.join("base.json");
    let current = dir.join("curr.json");
    std::fs::write(
        &baseline,
        r#"[{"id":1,"name":"alice"},{"id":2,"name":"bob"}]"#,
    )
    .unwrap();
    std::fs::write(
        &current,
        r#"[{"id":1,"name":"alice-v2"},{"id":3,"name":"carol"}]"#,
    )
    .unwrap();

    // Text output
    let text_out = binary()
        .args([
            "result-diff",
            baseline.to_str().unwrap(),
            current.to_str().unwrap(),
            "--key",
            "id",
        ])
        .output()
        .expect("run result-diff text");
    assert_eq!(code(&text_out), 0, "stderr: {}", stderr(&text_out));
    let text_stdout = stdout(&text_out);
    assert!(text_stdout.contains("[~]"), "{text_stdout}");
    assert!(text_stdout.contains("[-]"), "{text_stdout}");
    assert!(text_stdout.contains("[+]"), "{text_stdout}");
    assert!(text_stdout.contains("keyed (id)"), "{text_stdout}");

    // Markdown + atomic output protection (--force required when occupied)
    let report = dir.join("diff.md");
    std::fs::write(&report, "keep existing").unwrap();
    let occupied = binary()
        .args([
            "result-diff",
            baseline.to_str().unwrap(),
            current.to_str().unwrap(),
            "--format",
            "markdown",
            "--output",
            report.to_str().unwrap(),
        ])
        .output()
        .expect("run occupied output");
    assert_ne!(code(&occupied), 0);
    assert_eq!(std::fs::read_to_string(&report).unwrap(), "keep existing");

    let forced = binary()
        .args([
            "result-diff",
            baseline.to_str().unwrap(),
            current.to_str().unwrap(),
            "--format",
            "markdown",
            "--output",
            report.to_str().unwrap(),
            "--force",
        ])
        .output()
        .expect("run forced output");
    assert_eq!(code(&forced), 0, "stderr: {}", stderr(&forced));
    let md = std::fs::read_to_string(&report).unwrap();
    assert!(md.contains("| `[~]` |"), "{md}");

    // Malformed JSON -> exit 2 (Usage)
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{not-json").unwrap();
    let bad_out = binary()
        .args([
            "result-diff",
            bad.to_str().unwrap(),
            current.to_str().unwrap(),
        ])
        .output()
        .expect("run malformed json");
    assert_eq!(code(&bad_out), 2, "stderr: {}", stderr(&bad_out));

    // Symlink input rejected -> exit 2 (Usage)
    #[cfg(unix)]
    {
        let link = dir.join("link.json");
        std::os::unix::fs::symlink(&baseline, &link).unwrap();
        let link_out = binary()
            .args([
                "result-diff",
                link.to_str().unwrap(),
                current.to_str().unwrap(),
            ])
            .output()
            .expect("run symlink input");
        assert_eq!(code(&link_out), 2, "stderr: {}", stderr(&link_out));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn queries_list_and_show_offline_cli_contract() {
    let help = binary()
        .args(["queries", "--help"])
        .output()
        .expect("run ignatius queries --help");
    assert_eq!(code(&help), 0);
    let help_text = stdout(&help);
    assert!(help_text.contains("list"), "{help_text}");
    assert!(help_text.contains("show"), "{help_text}");

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let cfg_dir = std::env::temp_dir().join(format!("ignatius-queries-contract-{unique}"));
    let queries_dir = cfg_dir.join("queries");
    let library = ignatius::queries::Library::new(&queries_dir);
    library
        .save(
            "billing/monthly-revenue",
            "-- @tags: finance, monthly\n-- @description: Monthly revenue rollup\nSELECT sum(total) FROM orders;",
        )
        .expect("save collection query");
    library
        .save("health", "SELECT 1;")
        .expect("save root query");

    let text_list = binary()
        .args(["--config-dir", cfg_dir.to_str().unwrap(), "queries", "list"])
        .output()
        .expect("run queries list text");
    assert_eq!(code(&text_list), 0, "stderr: {}", stderr(&text_list));
    let text_out = stdout(&text_list);
    assert!(text_out.contains("billing/monthly-revenue"), "{text_out}");
    assert!(text_out.contains("#finance,#monthly"), "{text_out}");
    assert!(text_out.contains("health"), "{text_out}");

    let json_list = binary()
        .args([
            "--config-dir",
            cfg_dir.to_str().unwrap(),
            "queries",
            "list",
            "--collection",
            "billing",
            "--tag",
            "finance",
            "--format",
            "json",
        ])
        .output()
        .expect("run queries list json");
    assert_eq!(code(&json_list), 0, "stderr: {}", stderr(&json_list));
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout(&json_list)).expect("valid json output");
    let items = parsed.as_array().expect("json array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "billing/monthly-revenue");

    let show_ok = binary()
        .args([
            "--config-dir",
            cfg_dir.to_str().unwrap(),
            "queries",
            "show",
            "billing/monthly-revenue",
        ])
        .output()
        .expect("run queries show");
    assert_eq!(code(&show_ok), 0, "stderr: {}", stderr(&show_ok));
    assert!(stdout(&show_ok).contains("SELECT sum(total) FROM orders;"));

    for bad_name in ["../escape", "a/b/c", "CON", "billing/CON", "missing-query"] {
        let bad_show = binary()
            .args([
                "--config-dir",
                cfg_dir.to_str().unwrap(),
                "queries",
                "show",
                bad_name,
            ])
            .output()
            .expect("run invalid queries show");
        assert_eq!(code(&bad_show), 2, "{bad_name}: {}", stderr(&bad_show));
        assert!(stdout(&bad_show).is_empty(), "{bad_name}");
        assert!(!stderr(&bad_show).is_empty(), "{bad_name}");
    }

    #[cfg(unix)]
    {
        let outside = cfg_dir.join("outside.sql");
        std::fs::write(&outside, "SELECT 'outside';\n").unwrap();
        std::os::unix::fs::symlink(&outside, queries_dir.join("linked.sql")).unwrap();
        let sym_show = binary()
            .args([
                "--config-dir",
                cfg_dir.to_str().unwrap(),
                "queries",
                "show",
                "linked",
            ])
            .output()
            .expect("run symlinked queries show");
        assert_eq!(code(&sym_show), 2, "stderr: {}", stderr(&sym_show));
        assert!(stdout(&sym_show).is_empty());
    }

    let _ = std::fs::remove_dir_all(&cfg_dir);
}

#[test]
fn insert_output_requires_an_explicit_table_before_connection_work() {
    for args in [
        vec!["query", "-c", "SELECT 1", "--format", "insert"],
        vec![
            "query",
            "-c",
            "SELECT 1",
            "--format",
            "insert",
            "--insert-table",
            "",
        ],
        vec![
            "query",
            "-c",
            "SELECT 1",
            "--format",
            "insert",
            "--insert-table",
            "orders",
            "--no-header",
        ],
    ] {
        let output = binary().args(args).output().expect("run");
        assert_eq!(code(&output), 2, "{}", stderr(&output));
        assert!(stdout(&output).is_empty(), "usage errors stay off stdout");
        assert!(
            stderr(&output).contains("INSERT output") || stderr(&output).contains("insert-table"),
            "{}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("Connection failed"),
            "validation must happen before a target is contacted: {}",
            stderr(&output)
        );
    }
}

#[test]
fn named_parameter_mappings_fail_before_connection_or_prompting() {
    let cases: &[(&[&str], &str)] = &[
        (
            &[
                "query",
                "postgres://app@127.0.0.1:1/does-not-connect",
                "-c",
                "SELECT :customer_id",
            ],
            "no --param-env mappings",
        ),
        (
            &[
                "query",
                "postgres://app@127.0.0.1:1/does-not-connect",
                "-c",
                "SELECT :customer_id",
                "--param-env",
                "other=PATH",
            ],
            "unknown parameter",
        ),
        (
            &[
                "query",
                "postgres://app@127.0.0.1:1/does-not-connect",
                "-c",
                "SELECT :customer_id",
                "--param-env",
                "customer_id=PATH",
                "--param-env",
                "customer_id=PATH",
            ],
            "mapped more than once",
        ),
        (
            &[
                "query",
                "postgres://app@127.0.0.1:1/does-not-connect",
                "-c",
                "SELECT :customer_id",
                "--param-env",
                "customer_id=PATH=OTHER",
            ],
            "NAME=VARIABLE",
        ),
        (
            &[
                "query",
                "postgres://app@127.0.0.1:1/does-not-connect",
                "-c",
                "SELECT :customer_id",
                "--param-env",
                "customer_id=IGNATIUS_FEATURE_022_MISSING",
            ],
            "is not set",
        ),
    ];

    for (args, expected) in cases {
        let mut command = binary();
        command.env_remove("IGNATIUS_FEATURE_022_MISSING");
        let output = command.args(*args).output().expect("run");
        assert_eq!(code(&output), 2, "{}", stderr(&output));
        assert!(stdout(&output).is_empty(), "usage errors stay off stdout");
        let message = stderr(&output);
        assert!(
            message.contains(expected),
            "expected {expected:?}: {message}"
        );
        assert!(
            !message.contains("could not reach") && !message.contains("Connection failed"),
            "mapping validation must precede connection work: {message}"
        );
    }
}

#[test]
fn an_unreachable_server_exits_with_the_connection_code() {
    let output = binary()
        .args([
            "query",
            // Port 1 on loopback is not a PostgreSQL server.
            "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2",
            "-c",
            "SELECT 1",
        ])
        .output()
        .expect("run");
    assert_eq!(
        code(&output),
        4,
        "connection failures exit 4: {}",
        stderr(&output)
    );
    assert!(stdout(&output).is_empty(), "no data on a failed connection");
    let message = stderr(&output);
    assert!(message.contains("Connection failed"), "{message}");
    assert!(
        message.contains("Next:"),
        "a failure must state a next action: {message}"
    );
}

#[test]
fn a_failed_query_output_keeps_connection_exit_and_creates_no_file() {
    let dir = tempfile::tempdir().expect("output temp dir");
    let destination = dir.path().join("failed.csv");
    let output = binary()
        .args([
            "query",
            "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2",
            "-c",
            "SELECT 1",
            "--format",
            "csv",
            "--output",
            &destination.display().to_string(),
        ])
        .output()
        .expect("run failed query export");

    assert_eq!(code(&output), 4, "connection failure: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "failed export emitted stdout");
    assert!(
        !destination.exists(),
        "failed connection created a final file"
    );
    assert!(
        !destination.with_extension("csv.partial").exists(),
        "failed connection created a partial file"
    );
}

#[test]
fn query_and_export_refuse_preexisting_partials_before_connection_and_preserve_them() {
    let dir = tempfile::tempdir().expect("output temp dir");
    let partial_bytes = b"old partial bytes\n";
    let uri = "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2";
    let cases = ["query", "export"];

    for command in cases {
        let stem = dir.path().join(format!("{command}.csv"));
        let partial = stem.with_extension("csv.partial");
        std::fs::write(&partial, partial_bytes).expect("write existing partial");
        let output = if command == "query" {
            binary()
                .args([
                    "query",
                    uri,
                    "-c",
                    "SELECT 1",
                    "--format",
                    "csv",
                    "--output",
                    &stem.display().to_string(),
                ])
                .output()
                .expect("run query partial refusal")
        } else {
            binary()
                .args([
                    "export",
                    uri,
                    "SELECT 1",
                    "--format",
                    "csv",
                    "--output",
                    &stem.display().to_string(),
                ])
                .output()
                .expect("run export partial refusal")
        };

        assert_eq!(
            code(&output),
            2,
            "{command} partial refusal: {}",
            stderr(&output)
        );
        assert!(
            stdout(&output).is_empty(),
            "{command} partial refusal emitted stdout"
        );
        let message = stderr(&output);
        assert!(
            message.contains(&partial.display().to_string()),
            "{command} recovery message omitted the exact partial path: {message}"
        );
        assert!(!stem.exists(), "{command} created a final artifact");
        assert_eq!(
            std::fs::read(&partial).expect("read preserved partial"),
            partial_bytes,
            "{command} changed the existing partial"
        );
    }
}

#[test]
fn retained_result_refresh_stays_out_of_noninteractive_machine_output() {
    let marker = "synthetic-refresh-value";
    let output = binary()
        .env("IGNATIUS_REFRESH_TEST_VALUE", marker)
        .args([
            "query",
            "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2",
            "-c",
            "SELECT :value AS value",
            "--param-env",
            "value=IGNATIUS_REFRESH_TEST_VALUE",
            "--format",
            "csv",
        ])
        .output()
        .expect("run");
    assert_eq!(code(&output), 4, "{}", stderr(&output));
    assert!(stdout(&output).is_empty(), "failed query emitted data");
    let combined = format!("{}{}", stdout(&output), stderr(&output));
    assert!(
        !combined.contains(marker),
        "parameter value leaked: {combined}"
    );
    assert!(
        !combined.contains("Refreshing retained result"),
        "an interactive-only state reached machine output: {combined}"
    );
}

#[test]
fn the_history_can_be_found_read_and_cleared_without_a_database() {
    // A history is a file of SQL on a disk. Every command that exists is about
    // seeing it or removing it.
    let dir = std::env::temp_dir().join(format!("ignatius-history-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let run = |args: &[&str]| {
        binary()
            .env("IGNATIUS_DATA_DIR", &dir)
            .args(args)
            .output()
            .expect("run")
    };

    let output = run(&["history", "path"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let path = stdout(&output).trim().to_owned();
    assert!(path.ends_with("history.jsonl"), "{path}");
    assert!(path.starts_with(&dir.display().to_string()), "{path}");

    // Nothing recorded yet is a fact, not an error, and it goes to the message
    // stream so a pipe of the listing stays empty.
    let output = run(&["history", "list"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    assert!(
        stderr(&output).contains("No statements"),
        "{}",
        stderr(&output)
    );

    // Clearing is irreversible, so it is refused without saying so explicitly.
    let output = run(&["history", "clear"]);
    assert_eq!(code(&output), 2, "a usage error: {}", stderr(&output));
    assert!(stderr(&output).contains("--yes"), "{}", stderr(&output));

    let output = run(&["history", "clear", "--yes"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

#[test]
fn a_broken_configuration_file_exits_with_the_config_code() {
    let dir = std::env::temp_dir().join(format!("ignatius-badconfig-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create dir");
    std::fs::write(dir.join("config.toml"), "this is not = = toml\n").expect("write");

    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", &dir)
        .args(["config", "validate"])
        .output()
        .expect("run");

    assert_eq!(code(&output), 3, "configuration errors exit 3");
    assert!(
        stderr(&output).contains("Configuration error"),
        "{}",
        stderr(&output)
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn density_configuration_is_strict_and_refused_before_terminal_acquisition() {
    let state = tempfile::tempdir().expect("isolated density configuration");
    let dir = state.path();
    for value in ["comfortable", "compact"] {
        std::fs::write(
            dir.join("config.toml"),
            format!("schema_version = 1\n[ui]\ndensity = \"{value}\"\n"),
        )
        .unwrap();
        let output = binary()
            .env("IGNATIUS_CONFIG_DIR", dir)
            .args(["config", "validate"])
            .output()
            .unwrap();
        assert_eq!(code(&output), 0, "{}", stderr(&output));
    }
    std::fs::write(
        dir.join("config.toml"),
        "schema_version = 1\n[ui]\ndensity = \"dense\"\n",
    )
    .unwrap();
    for args in [vec!["config", "validate"], vec!["connect"]] {
        let output = binary()
            .env("IGNATIUS_CONFIG_DIR", dir)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(code(&output), 3, "{}", stderr(&output));
        let text = format!("{}{}", stdout(&output), stderr(&output));
        assert!(
            text.contains("comfortable") && text.contains("compact"),
            "{text}"
        );
        assert!(
            !text.contains("\u{1b}[?1049h"),
            "configuration refusal entered alternate screen"
        );
    }
}

#[test]
fn config_init_writes_a_file_this_build_accepts_and_refuses_to_overwrite() {
    let dir = std::env::temp_dir().join(format!("ignatius-init-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create dir");

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", dir.join("data"))
            .args(args)
            .output()
            .expect("run")
    };

    let output = run(&["config", "init"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("Wrote"), "{}", stdout(&output));

    let written = std::fs::read_to_string(dir.join("config.toml")).expect("read");
    assert!(
        written.contains("No password belongs in this file"),
        "the one rule that matters is in the file itself"
    );
    assert!(
        written.contains("[clipboard]") && written.contains("osc52 = false"),
        "the starter file exposes the safe clipboard default"
    );

    let output = run(&["config", "show"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("[clipboard]") && stdout(&output).contains("osc52 = false"),
        "config show exposes the clipboard preference: {}",
        stdout(&output)
    );

    // What it wrote, it accepts.
    let output = run(&["config", "validate"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));

    // And it will not quietly replace what someone has written since.
    std::fs::write(dir.join("config.toml"), "[ui]\ntheme = \"light\"\n").expect("write");
    let output = run(&["config", "init"]);
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(stderr(&output).contains("--force"), "{}", stderr(&output));
    assert!(
        std::fs::read_to_string(dir.join("config.toml"))
            .expect("read")
            .contains("light"),
        "the existing file is untouched"
    );

    let output = run(&["config", "init", "--force"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_profile_names_a_connection_and_never_holds_a_password() {
    let dir = std::env::temp_dir().join(format!("ignatius-profiles-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create dir");

    let run = |toml: &str, args: &[&str]| {
        std::fs::write(dir.join("config.toml"), toml).expect("write");
        let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
        command
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", dir.join("data"))
            .env_remove("PGHOST")
            .env_remove("PGPASSWORD");
        command.args(args).output().expect("run")
    };

    const PROFILES: &str = "[profiles.orders-prod]\n\
         host = \"127.0.0.1\"\n\
         port = 1\n\
         dbname = \"orders\"\n\
         environment = \"production\"\n\
         \n\
         [profiles.orders-dev]\n\
         host = \"127.0.0.1\"\n\
         port = 1\n";

    // The profile decides where to connect: this fails on the connection, not
    // on the name, and the failure names the host the profile gave.
    let output = run(PROFILES, &["connect", "--check", "@orders-prod"]);
    assert_ne!(code(&output), 3, "{}", stderr(&output));
    let report = format!("{}{}", stdout(&output), stderr(&output));
    assert!(report.contains("127.0.0.1"), "{report}");

    // An unknown one lists the ones that exist.
    let output = run(PROFILES, &["connect", "--check", "@orders-stage"]);
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("orders-prod"),
        "{}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("orders-dev"),
        "{}",
        stderr(&output)
    );

    // A profile and a target together are a usage error, not a guess.
    let output = run(
        PROFILES,
        &[
            "connect",
            "--check",
            "@orders-prod",
            "--profile",
            "orders-dev",
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));

    // A password in a profile is refused by name, with the routes that exist.
    let output = run(
        "[profiles.p]\nhost = \"127.0.0.1\"\npassword = \"hunter2\"\n",
        &["connect", "--check", "@p"],
    );
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    let message = stderr(&output);
    assert!(message.contains(".pgpass"), "{message}");
    assert!(
        !message.contains("hunter2"),
        "the value is never repeated back: {message}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn named_profiles_remain_explicit_in_noninteractive_routes() {
    let dir = std::env::temp_dir().join(format!(
        "ignatius-picker-cli-contract-{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).expect("create directory");
    std::fs::write(
        dir.join("config.toml"),
        "[profiles.orders-dev]\nhost = \"127.0.0.1\"\nport = 1\ndbname = \"orders\"\n",
    )
    .expect("write profile");

    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", &dir)
        .env("IGNATIUS_DATA_DIR", dir.join("data"))
        .args(["query", "@orders-dev", "-c", "SELECT 1", "--format", "json"])
        .output()
        .expect("run named route");
    assert_eq!(
        code(&output),
        4,
        "the named route reaches connection: {}",
        stderr(&output)
    );
    assert!(stdout(&output).is_empty(), "failed query data on stdout");
    let combined = format!("{}{}", stdout(&output), stderr(&output));
    assert!(!combined.contains("Connection picker"), "{combined}");
    assert!(
        combined.contains("127.0.0.1"),
        "the profile route was used: {combined}"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", &dir)
        .env("IGNATIUS_DATA_DIR", dir.join("data"))
        .args(["query", "--profile", "orders-dev", "-c", "SELECT 1"])
        .output()
        .expect("run profile flag");
    assert_eq!(
        code(&output),
        4,
        "the profile flag remains a route: {}",
        stderr(&output)
    );
    assert!(!format!("{}{}", stdout(&output), stderr(&output)).contains("Connection picker"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_key_binding_that_would_quietly_do_nothing_stops_the_client() {
    // A file whose whole purpose is to say what the keyboard does must not
    // contain a line that does nothing. Each of these is refused before the
    // terminal is touched, so the message lands on an ordinary terminal.
    let dir = std::env::temp_dir().join(format!("ignatius-badkeys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create dir");

    let run = |toml: &str| {
        std::fs::write(dir.join("config.toml"), toml).expect("write");
        Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", dir.join("data"))
            .args(["connect", "postgres://user@127.0.0.1:1/db"])
            .output()
            .expect("run")
    };

    let output = run("[keys]\nrun-everythng = \"f2\"\n");
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("run-buffer"),
        "the real names are listed: {}",
        stderr(&output)
    );

    let output = run("[keys]\nquit = \"hyper+q\"\n");
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(stderr(&output).contains("ctrl+r"), "{}", stderr(&output));

    let output = run("[keys]\ntoggle-help = \"ctrl+q\"\n");
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(stderr(&output).contains("same key"), "{}", stderr(&output));

    // A file that is right is not refused: this one fails later, on the
    // connection, which is a different exit code entirely.
    let output = run("[keys]\nrun-buffer = [\"f2\", \"ctrl+r\"]\n");
    assert_ne!(code(&output), 3, "{}", stderr(&output));

    // And `config validate` answers the same way the client would, rather than
    // blessing a file the client then refuses to start with.
    let validate = |toml: &str| {
        std::fs::write(dir.join("config.toml"), toml).expect("write");
        Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .args(["config", "validate"])
            .output()
            .expect("run")
    };
    let output = validate("[keys]\nquit = \"hyper+q\"\n");
    assert_eq!(
        code(&output),
        3,
        "validate must refuse what connect refuses: {}",
        stdout(&output)
    );
    let output = validate("[keys]\nquit = \"ctrl+x\"\n");
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("valid"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn secrets_never_appear_in_output_even_when_the_connection_fails() {
    const FAKE: &str = "hunter2-not-a-real-password";
    let output = binary()
        .args([
            "query",
            &format!("postgres://someone:{FAKE}@127.0.0.1:1/nothing?connect_timeout=2"),
            "-c",
            "SELECT 1",
            "--verbose",
        ])
        .output()
        .expect("run");

    let combined = format!("{}{}", stdout(&output), stderr(&output));
    assert!(
        !combined.contains(FAKE),
        "the password was echoed: {combined}"
    );
    assert!(
        combined.contains("[redacted]") || !combined.contains("someone:"),
        "{combined}"
    );
}

#[test]
fn query_without_sql_refuses_rather_than_reading_from_a_terminal() {
    use std::process::Stdio;
    // stdin is closed, which is the same shape as a non-interactive invocation
    // with nothing piped in.
    let output = binary()
        .args(["query", "postgres://x@127.0.0.1:1/y?connect_timeout=2"])
        .stdin(Stdio::null())
        .output()
        .expect("run");
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(stderr(&output).contains("no SQL"), "{}", stderr(&output));
}

#[test]
fn completions_are_generated_for_every_documented_shell() {
    for shell in ["zsh", "bash", "fish", "powershell"] {
        let output = binary().args(["completion", shell]).output().expect("run");
        assert_eq!(code(&output), 0, "{shell} failed: {}", stderr(&output));
        let script = stdout(&output);
        assert!(
            script.contains("ignatius"),
            "{shell} produced no useful script"
        );
        assert!(stderr(&output).is_empty(), "{shell} wrote to stderr");
    }
}

#[test]
fn config_paths_and_doctor_work_on_a_machine_with_no_configuration() {
    let output = binary().args(["config", "paths"]).output().expect("run");
    assert_eq!(code(&output), 0);
    assert!(stdout(&output).contains("Configuration file:"));

    let output = binary().arg("doctor").output().expect("run");
    assert_eq!(
        code(&output),
        0,
        "a fresh machine is healthy: {}",
        stdout(&output)
    );
    assert!(stdout(&output).contains("Summary:"));
}

#[test]
fn doctor_json_is_valid_json_and_carries_the_same_checks() {
    let output = binary().args(["doctor", "--json"]).output().expect("run");
    assert_eq!(code(&output), 0);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("doctor --json emits valid JSON");
    assert!(parsed["checks"].as_array().expect("checks").len() >= 6);
    assert_eq!(parsed["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn version_verbose_separates_product_source_and_build_identity() {
    let output = binary()
        .args(["version", "--verbose"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 0);
    let text = stdout(&output);
    assert!(
        text.starts_with(&format!("Ignatius {}\n", env!("CARGO_PKG_VERSION"))),
        "product version is not the Cargo version: {text}"
    );

    let source = identity_field(&text, "  source revision:");
    let (revision, state) = source
        .split_once(" (")
        .unwrap_or_else(|| panic!("source identity lacks state: {source}"));
    assert_eq!(
        revision,
        command_stdout("git", &["rev-parse", "HEAD"]).trim(),
        "source revision is not the checked-out revision"
    );
    let porcelain = command_stdout("git", &["--no-optional-locks", "status", "--porcelain"]);
    let expected_state = if porcelain.trim().is_empty() {
        "clean"
    } else {
        "modified"
    };
    assert_eq!(state.strip_suffix(')'), Some(expected_state));

    assert_eq!(
        identity_field(&text, "  build identity:"),
        env!("IGNATIUS_BUILD_IDENTITY")
    );

    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
    let rustc_verbose = command_stdout(&rustc, &["-vV"]);
    assert_eq!(
        identity_field(&text, "  target:"),
        identity_field(&rustc_verbose, "host:")
    );
    assert_eq!(
        identity_field(&text, "  compiler:"),
        command_stdout(&rustc, &["--version"]).trim()
    );
}

/// Cargo runs `build.rs` again when the Git index is newer than its last run, and
/// then compiles all of Ignatius again. `git status` writes the index when a file's
/// time has changed, so the script has to ask for the state without that.
#[test]
fn the_build_script_reads_the_source_state_without_writing_the_git_index() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let script = dir
        .path()
        .join(format!("build-script{}", env::consts::EXE_SUFFIX));
    let compiled = Command::new(env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned()))
        .args(["--edition", "2024", "-o"])
        .arg(&script)
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/build.rs"))
        .output()
        .expect("compile build.rs");
    assert!(compiled.status.success(), "{}", stderr(&compiled));

    let repository = dir.path().join("repository");
    std::fs::create_dir(&repository).expect("a repository directory");
    let run = |program: &str, args: &[&str]| {
        // Below a git hook, git would otherwise act on the repository being pushed.
        let output = own_repository::command(program)
            .args(args)
            .current_dir(&repository)
            .output()
            .expect("run in the repository");
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        stdout(&output)
    };
    let script = script.to_str().expect("a UTF-8 path");
    let git = "git";
    let tracked = repository.join("tracked");
    std::fs::write(&tracked, "unchanged").expect("a tracked file");
    run(git, &["init", "--quiet"]);
    run(git, &["add", "tracked"]);
    run(
        git,
        &[
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--message=fixture",
        ],
    );
    // The content stays the same, so only the recorded time is out of date.
    std::fs::File::options()
        .write(true)
        .open(&tracked)
        .and_then(|file| {
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
        })
        .expect("change the file time");

    let index = || std::fs::read(repository.join(".git/index")).expect("the index");
    let before = index();
    let identity = run(script, &[]);
    assert!(
        identity.contains("IGNATIUS_SOURCE_CLEAN=clean"),
        "{identity}"
    );
    assert!(
        index() == before,
        "build.rs wrote the index that it asks cargo to watch"
    );
    // An ordinary status does write it here, so the check above can fail.
    run(git, &["status", "--porcelain"]);
    assert!(index() != before, "this repository cannot show the defect");
}

#[test]
fn piped_output_carries_no_colour_and_no_control_sequences() {
    let output = binary().args(["config", "paths"]).output().expect("run");
    assert!(
        !stdout(&output).contains('\u{1b}'),
        "piped output must be plain: {:?}",
        stdout(&output)
    );

    // NO_COLOR is honoured even when colour is asked for explicitly.
    let output = binary()
        .env("NO_COLOR", "1")
        .args(["--color", "always", "doctor"])
        .output()
        .expect("run");
    assert!(!stdout(&output).contains('\u{1b}'), "NO_COLOR was ignored");
}

#[test]
fn the_interactive_client_refuses_to_start_without_a_terminal() {
    let output = binary()
        .args(["connect", "postgres://x@127.0.0.1:1/y?connect_timeout=2"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    let message = stderr(&output);
    assert!(message.contains("needs a terminal"), "{message}");
    assert!(
        message.contains("query"),
        "it points at the non-interactive route: {message}"
    );
}

#[test]
fn guided_discovery_stays_outside_plain_machine_and_history_routes() {
    // Feature 015 belongs to the full-screen presentation. A piped invocation
    // must keep the existing line-oriented and machine-readable boundaries.
    let uri = "postgres://x@127.0.0.1:1/y?connect_timeout=2";

    let output = binary()
        .env("TERM", "dumb")
        .args(["--plain", "connect", uri])
        .output()
        .expect("run");
    assert_eq!(code(&output), 4, "{}", stderr(&output));
    let plain = format!("{}{}", stdout(&output), stderr(&output));
    assert!(!plain.contains("Command palette"), "{plain}");
    assert!(!plain.contains('\u{1b}'), "{plain:?}");

    let output = binary()
        .args(["query", uri, "-c", "SELECT 1", "--format", "json"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 4, "{}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let machine = format!("{}{}", stdout(&output), stderr(&output));
    assert!(!machine.contains("Command palette"), "{machine}");
    assert!(
        !machine.contains("EXPLAIN"),
        "plan output must stay interactive: {machine}"
    );
    assert!(!machine.contains('\u{1b}'), "{machine:?}");

    let output = binary()
        .args(["query", uri, "-c", "SELECT 1", "--format", "ndjson"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 4, "{}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let machine = format!("{}{}", stdout(&output), stderr(&output));
    assert!(
        !machine.contains("EXPLAIN"),
        "plan output must stay interactive: {machine}"
    );
    assert!(!machine.contains('\u{1b}'), "{machine:?}");

    let output = binary().args(["history", "list"]).output().expect("run");
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    assert!(
        !stderr(&output).contains("Command palette"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn clipboard_transport_stays_outside_plain_and_machine_routes() {
    let dir = std::env::temp_dir().join(format!("ignatius-clipboard-cli-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).expect("create config dir");
    std::fs::write(dir.join("config.toml"), "[clipboard]\nosc52 = true\n")
        .expect("write opt-in config");
    let uri = "postgres://x@127.0.0.1:1/y?connect_timeout=2";

    for args in [
        vec!["--plain", "connect", uri],
        vec!["query", uri, "-c", "SELECT 1", "--format", "json"],
        vec!["query", uri, "-c", "SELECT 1", "--format", "ndjson"],
        vec!["query", uri, "-c", "SELECT 1", "--output", "rows.csv"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", dir.join("data"))
            .env("TERM", "dumb")
            .args(&args)
            .output()
            .expect("run");
        let combined = format!("{}{}", stdout(&output), stderr(&output));
        assert!(
            !combined.contains("\u{1b}]52;"),
            "machine/plain route emitted OSC 52 for {args:?}: {combined:?}"
        );
    }

    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", &dir)
        .env("IGNATIUS_DATA_DIR", dir.join("data"))
        .args(["history", "list"])
        .output()
        .expect("run history");
    let combined = format!("{}{}", stdout(&output), stderr(&output));
    assert!(
        !combined.contains("\u{1b}]52;"),
        "history emitted OSC 52: {combined:?}"
    );

    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_security_relevant_parameter_is_refused_rather_than_ignored() {
    // gssencmode is genuinely unimplemented. Ignoring it would give weaker
    // protection than was asked for, so the connection is refused instead.
    let output = binary()
        .args([
            "query",
            "postgres://x@db.example.net/y?gssencmode=require",
            "-c",
            "SELECT 1",
        ])
        .output()
        .expect("run");
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("gssencmode"),
        "{}",
        stderr(&output)
    );
}

/// The live TLS tests must check the certificate on whatever port the server has.
#[test]
fn a_live_tls_address_always_verifies_the_certificate() {
    let ca = format!("{}/docker/tls/generated/ca.crt", env!("CARGO_MANIFEST_DIR"));
    for port in [55433, 55443, 5432] {
        let base = format!("postgres://someone@localhost:{port}/demo");
        for (address, expected) in [
            (
                base.clone(),
                format!("{base}?sslmode=verify-full&sslrootcert={ca}"),
            ),
            (
                format!("{base}?sslmode=disable"),
                format!("{base}?sslmode=disable&sslmode=verify-full&sslrootcert={ca}"),
            ),
            (
                format!("{base}?sslrootcert=/&connect_timeout=2"),
                format!("{base}?sslrootcert=/&connect_timeout=2&sslmode=verify-full"),
            ),
        ] {
            let address = live_tls::verifying_the_certificate(&address);
            assert_eq!(address, expected);
            // The mode the client resolves, not just the text it is given.
            let target = ignatius::connection::resolve(
                Some(&address),
                &Default::default(),
                &Default::default(),
                &ignatius::config::Config::default().connection,
            )
            .expect("the address resolves");
            assert_eq!(target.sslmode.as_str(), "verify-full", "{address}");
        }
    }
}

/// The refusal suggests `--read-only`, so it must work where it is suggested and
/// must not be a way past the check where the server would not hold the write.
#[test]
fn read_only_answers_the_production_check_only_where_the_server_enforces_it() {
    // Nothing listens on port 1: exit 2 is the refusal, and exit 4 means the
    // guard let the statement through to a connection attempt.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic?connect_timeout=2";
    let run = |command: &str, sql: &str, extra: &[&str]| {
        let mut run = binary();
        run.args([command, uri]);
        if command == "query" {
            run.arg("-c");
        }
        run.arg(sql)
            .args(["--environment", "production"])
            .args(extra)
            .output()
            .expect("run")
    };

    let held = "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d";
    for command in ["query", "export"] {
        let refused = run(command, held, &[]);
        let message = stderr(&refused);
        assert_eq!(code(&refused), 2, "{command}: {message}");
        assert!(message.contains("or --read-only to have"), "{message}");
        let read_only = run(command, held, &["--read-only"]);
        assert_eq!(code(&read_only), 4, "{command}: {}", stderr(&read_only));
    }

    for sql in [
        "BEGIN READ WRITE; DELETE FROM t; COMMIT",
        "SET default_transaction_read_only = off; DELETE FROM t",
        "DO $$ BEGIN COMMIT; SET TRANSACTION READ WRITE; DELETE FROM t; END $$",
        "VACUUM FULL t",
    ] {
        let refused = run("query", sql, &["--read-only"]);
        let message = stderr(&refused);
        assert_eq!(code(&refused), 2, "{sql}: {message}");
        assert!(message.contains("--read-only is not enough"), "{message}");
        let allowed = run("query", sql, &["--read-only", "--allow-write"]);
        assert_eq!(code(&allowed), 4, "{sql}: {}", stderr(&allowed));
    }

    // Runs share a session, so the first could switch it off for the next.
    let bench = binary()
        .args(["bench", uri, "--baseline", held, "--read-only"])
        .args(["--environment", "production"])
        .output()
        .expect("run");
    assert_eq!(code(&bench), 2, "{}", stderr(&bench));
    assert!(
        !stderr(&bench).contains("--read-only"),
        "{}",
        stderr(&bench)
    );
}

// The remaining tests need the disposable PostgreSQL container.
mod with_server {
    use super::*;

    macro_rules! uri_or_skip {
        () => {
            match std::env::var("IGNATIUS_TEST_PG_URI") {
                Ok(uri) if !uri.is_empty() => {
                    let mut uri = uri;
                    if uri.contains(":ignatius_test_password_do_not_use@") {
                        uri = uri.replace(
                            ":ignatius_test_password_do_not_use@",
                            ":not-a-real-password-disposable-container@",
                        );
                    }
                    if let Some(pos) = uri.find("?sslmode=disable") {
                        uri.truncate(pos);
                    }
                    uri
                }
                _ => {
                    eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                    return;
                }
            }
        };
    }

    struct SqlFixture {
        uri: String,
        cleanup: String,
    }

    impl SqlFixture {
        fn seed(uri: &str, setup: &str, cleanup: String) -> Self {
            let setup = format!("BEGIN; {setup} COMMIT;");
            let output = binary()
                .args(["query", uri, "-c", &setup])
                .output()
                .expect("seed committed synthetic fixture");
            assert_eq!(code(&output), 0, "{}", stderr(&output));
            Self {
                uri: uri.to_owned(),
                cleanup,
            }
        }
    }

    impl Drop for SqlFixture {
        fn drop(&mut self) {
            match binary()
                .args(["query", &self.uri, "-c", &self.cleanup])
                .output()
            {
                Ok(output) if !std::thread::panicking() => {
                    assert_eq!(code(&output), 0, "{}", stderr(&output));
                }
                Ok(_) => {}
                Err(error) if !std::thread::panicking() => {
                    panic!("teardown committed synthetic fixture: {error}");
                }
                Err(_) => {}
            }
        }
    }

    /// Runs the client with a terminal for its output, and returns what the
    /// terminal got with the exit code.
    #[cfg(target_os = "linux")]
    fn on_a_terminal(args: &[&str]) -> (String, i32) {
        let quoted: Vec<String> = std::iter::once(env!("CARGO_BIN_EXE_ignatius"))
            .chain(args.iter().copied())
            .map(|arg| format!("'{}'", arg.replace('\'', "'\\''")))
            .collect();
        let output = Command::new("script")
            .args(["-e", "-q", "-c", &quoted.join(" "), "/dev/null"])
            .env("SHELL", "/bin/sh")
            .stdin(std::process::Stdio::null())
            .output()
            .expect("`script` allocates a terminal");
        (stdout(&output), code(&output))
    }

    /// Generated SQL has to be exact, so it cannot be escaped. A terminal gets
    /// none of it when a name in it would control the terminal.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_terminal_is_not_given_sql_that_would_control_it() {
        let uri = uri_or_skip!();
        let schema = format!("exact_sql_{}", std::process::id());
        let empty = format!("{schema}_empty");
        let email = "email\u{1b}[31m";
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema}; CREATE SCHEMA {empty}; \
                 CREATE TABLE {schema}.plain (id int); \
                 CREATE TABLE {schema}.people (id int, email text, \"{email}\" text); \
                 CREATE TABLE {schema}.days (d date) PARTITION BY RANGE (d); \
                 CREATE TABLE {schema}.\"old\u{1b}[2J\" PARTITION OF {schema}.days \
                   FOR VALUES FROM ('2020-01-01') TO ('2020-01-02');"
            ),
            format!("DROP SCHEMA {schema}, {empty} CASCADE"),
        );
        let days = format!("{schema}.days");
        let plain = format!("{schema}.plain");
        let commands: [Vec<&str>; 6] = [
            vec!["ddl", &uri, "--schema", &schema],
            vec![
                "diff",
                &uri,
                "--source-schema",
                &empty,
                "--target-schema",
                &schema,
            ],
            vec!["mask-rules", &uri, "--schema", &schema, "--format", "sql"],
            vec![
                "seed", &uri, "--schema", &schema, "--table", "people", "--insert",
            ],
            vec![
                "seed", &uri, "--schema", &schema, "--table", "people", "--format", "csv",
            ],
            vec![
                "partition",
                "plan",
                &uri,
                "--table",
                &days,
                "--period",
                "daily",
                "--start",
                "2026-12-24",
                "--expire-before",
                "2021-01-01",
            ],
        ];
        for args in &commands {
            let (shown, exit) = on_a_terminal(args);
            assert_eq!(exit, 2, "{args:?}: {shown:?}");
            assert!(!shown.contains('\u{1b}'), "{args:?}: {shown:?}");
            assert!(shown.contains("hidden control characters"), "{shown}");
            assert!(shown.contains("\\x1B["), "{shown}");
        }

        // The refused seed inserted nothing.
        let rows = binary()
            .args(["query", &uri, "--format", "csv", "--no-header", "-c"])
            .arg(format!("SELECT count(*) FROM {schema}.people"))
            .output()
            .expect("run");
        assert_eq!(stdout(&rows).trim(), "0");

        // A pipe gets the exact SQL, and so does a file.
        for args in commands.iter().filter(|args| !args.contains(&"--insert")) {
            let piped = binary().args(args).output().expect("run");
            assert_eq!(code(&piped), 0, "{args:?}: {}", stderr(&piped));
            assert!(stdout(&piped).contains('\u{1b}'), "{args:?}");
        }
        let file = std::env::temp_dir().join(format!("{schema}.sql"));
        let path = file.to_str().expect("a UTF-8 path");
        let mut to_file = commands[0].clone();
        to_file.extend(["--output", path, "--force"]);
        let (shown, exit) = on_a_terminal(&to_file);
        assert_eq!(exit, 0, "{shown}");
        let written = std::fs::read_to_string(&file).expect("the file");
        assert!(written.contains(email), "{written:?}");
        let _ = std::fs::remove_file(&file);

        // Ordinary SQL still prints.
        let (shown, exit) = on_a_terminal(&["ddl", &uri, "--object", &plain]);
        assert_eq!(exit, 0, "{shown}");
        assert!(shown.contains("CREATE TABLE"), "{shown}");
    }

    /// Error text and maintenance reports are the server's words, so whoever can
    /// name a table or raise an exception chooses part of them.
    #[test]
    fn errors_and_maintenance_reports_cannot_control_the_terminal() {
        let uri = uri_or_skip!();
        let schema = format!("hostile_text_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema}; \
                 CREATE TABLE {schema}.U&\"t\\001b[2J\\000aforged\" (id int); \
                 CREATE FUNCTION {schema}.fails() RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
                   RAISE EXCEPTION USING \
                     MESSAGE = 'head' || chr(27) || '[2J' || chr(10) || '  Next: forged', \
                     DETAIL = 'more' || chr(155) || '2J' || chr(8238); \
                 END $$;"
            ),
            format!("DROP SCHEMA {schema} CASCADE"),
        );
        let safe = |text: &str| {
            assert!(
                !text
                    .chars()
                    .any(|c| (c.is_control() && c != '\n') || c == '\u{202e}'),
                "{text:?}"
            );
        };

        let call = format!("SELECT {schema}.fails()");
        let failed = binary()
            .args(["--verbose", "query", &uri, "-c", &call])
            .output()
            .expect("run query");
        assert_eq!(code(&failed), 7, "{}", stderr(&failed));
        let text = stderr(&failed);
        safe(&text);
        assert!(
            text.contains("head\\x1B[2J\n  |   Next: forged\n"),
            "{text}"
        );
        assert!(
            text.contains("Detail: more\\u{009B}2J\\u{202E}\n"),
            "{text}"
        );

        let table = format!("{schema}.\"t\u{1b}[2J\nforged\"");
        let vacuumed = binary()
            .args(["--verbose", "maintain", &uri, "vacuum", "--verbose"])
            .arg(&table)
            .output()
            .expect("run maintain");
        assert_eq!(code(&vacuumed), 0, "{}", stderr(&vacuumed));
        let text = stderr(&vacuumed);
        safe(&text);
        safe(&stdout(&vacuumed));
        assert!(text.contains("t\\x1B[2J\n  | forged"), "{text}");
        assert!(text.contains("t\\x1B[2J\\nforged"), "{text}");
    }

    /// The offline test proves the guard; this proves what reaches the server.
    #[test]
    fn an_export_that_writes_to_production_changes_data_only_when_asked() {
        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private subprocess state");
        let suffix: String = state
            .path()
            .file_name()
            .expect("tempdir basename")
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let schema = format!("export_allow_write_{suffix}");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema}; \
                 CREATE TABLE {schema}.t AS SELECT g AS id FROM generate_series(1, 5) g;"
            ),
            format!("DROP SCHEMA {schema} CASCADE"),
        );
        let destination = state.path().join("deleted.csv");
        let export = |flags: &[&str]| {
            binary()
                .args(["--verbose", "export", &uri])
                .arg(format!(
                    "WITH d AS (DELETE FROM {schema}.t WHERE id <= 2 RETURNING id) \
                     SELECT id FROM d ORDER BY id"
                ))
                .args(["--environment", "production", "--output"])
                .arg(&destination)
                .args(flags)
                .output()
                .expect("run export")
        };
        let remaining = || {
            let rows = binary()
                .args(["query", &uri, "--format", "csv", "-c"])
                .arg(format!("SELECT id FROM {schema}.t ORDER BY id"))
                .output()
                .expect("read the table");
            assert_eq!(code(&rows), 0, "{}", stderr(&rows));
            stdout(&rows)
        };

        let refused = export(&[]);
        assert_eq!(code(&refused), 2, "{}", stderr(&refused));
        assert!(!destination.exists(), "a refused export left a file");
        assert_eq!(remaining(), "id\n1\n2\n3\n4\n5\n");

        // Either way through, the server still refuses a read-only write.
        for flags in [&["--read-only"][..], &["--allow-write", "--read-only"][..]] {
            let read_only = export(flags);
            let message = stderr(&read_only);
            assert_eq!(code(&read_only), 7, "{flags:?}: {message}");
            assert!(message.contains("25006"), "SQLSTATE missing: {message}");
            assert!(!destination.exists(), "a failed export published a file");
            assert_eq!(remaining(), "id\n1\n2\n3\n4\n5\n");
        }

        let allowed = export(&["--allow-write"]);
        assert_eq!(code(&allowed), 0, "{}", stderr(&allowed));
        let exported = std::fs::read_to_string(&destination).expect("read the export");
        assert_eq!(exported, "id\n1\n2\n");
        assert_eq!(remaining(), "id\n3\n4\n5\n");
    }

    /// The address of `uri` behind a pooler of its own.
    fn pooled(uri: &str, sessions: usize, lends: pooler::Lends) -> String {
        pooled_by(uri, 1, sessions, lends)
    }

    /// The same for several pooler processes on one address.
    fn pooled_by(uri: &str, processes: usize, sessions: usize, lends: pooler::Lends) -> String {
        let (scheme_and_user, server_and_name) = uri.split_once('@').expect("userinfo");
        let (server, name) = server_and_name.split_once('/').expect("a database");
        let address = pooler::start(server, processes, sessions, lends);
        format!("{scheme_and_user}@{address}/{name}?sslmode=disable")
    }

    /// The session's own read-only setting does not survive such a proxy, so
    /// `--read-only` must not answer the production check on the strength of it.
    #[test]
    fn a_read_only_production_write_is_refused_behind_a_transaction_pooler() {
        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private subprocess state");
        let schema = format!("read_only_pooler_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema}; \
                 CREATE TABLE {schema}.t AS SELECT g AS id FROM generate_series(1, 3) g;"
            ),
            format!("DROP SCHEMA {schema} CASCADE"),
        );
        // Two sessions in turn: a setting and the request after it never meet.
        let pooled = pooled(&uri, 2, pooler::Lends::Transaction);
        let run = |command: &str, sql: &str, output: Option<&std::path::Path>| {
            let mut run = binary();
            run.args(["--verbose", command, &pooled]);
            if command == "query" {
                run.arg("-c");
            }
            run.arg(sql)
                .args(["--read-only", "--environment", "production"])
                .args(["--format", "csv"]);
            if let Some(file) = output {
                run.arg("--output").arg(file);
            }
            run.output().expect("run through the relay")
        };

        let delete = format!("DELETE FROM {schema}.t WHERE id = 1 RETURNING id");
        let insert = format!("INSERT INTO {schema}.t VALUES (9) RETURNING id");
        let with = |write: &str| format!("WITH w AS ({write}) SELECT id FROM w");
        for (number, (command, sql)) in [
            ("query", delete.clone()),
            ("query", with(&delete)),
            ("query", insert.clone()),
            ("export", with(&delete)),
            ("export", with(&insert)),
        ]
        .into_iter()
        .enumerate()
        {
            let file = state.path().join(format!("refused-{number}.csv"));
            for output in [None, Some(file.as_path())] {
                let refused = run(command, &sql, output);
                let said = stderr(&refused);
                assert_ne!(code(&refused), 0, "{command} {output:?} {sql}: {said}");
                assert!(
                    said.contains("25006") || said.contains("read-only transaction"),
                    "{command} {output:?} {sql}: {said}"
                );
                assert!(!file.exists(), "{command} {sql} published a file");
                let rows = binary()
                    .args(["query", &uri, "--format", "csv", "-c"])
                    .arg(format!("SELECT id FROM {schema}.t ORDER BY id"))
                    .output()
                    .expect("read the table");
                assert_eq!(stdout(&rows), "id\n1\n2\n3\n", "{command} {sql}");
            }
        }

        // A read the keyword check takes for a write is what the option is for.
        let read = format!(
            "WITH r AS (SELECT id, 'update' AS word FROM {schema}.t) SELECT id FROM r ORDER BY id"
        );
        for command in ["query", "export"] {
            let printed = run(command, &read, None);
            assert_eq!(code(&printed), 0, "{command}: {}", stderr(&printed));
            assert_eq!(stdout(&printed), "id\n1\n2\n3\n", "{command}");
            let file = state.path().join(format!("{command}.csv"));
            let written = run(command, &read, Some(&file));
            assert_eq!(code(&written), 0, "{command}: {}", stderr(&written));
            let rows = std::fs::read_to_string(&file).expect("the output file");
            assert_eq!(rows, "id\n1\n2\n3\n", "{command}");
        }
    }

    /// What a session was left with that is not its default. The application name
    /// and the like are the proxy's to keep in step.
    const LEFT_BEHIND: &str = "SELECT coalesce(string_agg(name || '=' || setting, ' ' \
         ORDER BY name), 'nothing') AS left_behind, pg_backend_pid() AS pid \
         FROM pg_settings WHERE source = 'session' AND name NOT IN ('application_name', \
         'client_encoding', 'DateStyle', 'TimeZone', 'standard_conforming_strings')";

    /// Read-only left on a shared session made another client's `INSERT` fail.
    #[test]
    fn a_shared_server_session_is_left_as_it_was_found() {
        let uri = uri_or_skip!();
        let schema = format!("left_behind_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!("CREATE SCHEMA {schema}; CREATE TABLE {schema}.t (id int);"),
            format!("DROP SCHEMA {schema} CASCADE"),
        );
        // One session, so the next client is sure to get the one just used.
        let pooled = pooled(&uri, 1, pooler::Lends::Transaction);
        let run = |arguments: &[&str]| {
            let output = binary()
                .args(arguments)
                .output()
                .expect("run through the pooler");
            assert_eq!(code(&output), 0, "{arguments:?}: {}", stderr(&output));
            stdout(&output)
        };
        let found = || run(&["query", &pooled, "--format", "csv", "-c", LEFT_BEHIND]);
        let before = found();
        assert!(before.contains("\nnothing,"), "{before}");

        let asked = [
            "--read-only",
            "--statement-timeout",
            "50s",
            "--lock-timeout",
            "40s",
            "--idle-in-transaction-session-timeout",
            "30s",
            "--search-path",
            "pg_catalog",
        ];
        let settings = "SELECT current_setting('transaction_read_only') || ' ' || \
             current_setting('statement_timeout') || ' ' || current_setting('lock_timeout') \
             || ' ' || current_setting('idle_in_transaction_session_timeout') || ' ' || \
             current_setting('search_path') AS s";
        let state = tempfile::tempdir().expect("private subprocess state");
        for (number, arguments) in [
            &["query", &pooled, "--format", "csv", "-c", settings][..],
            &["export", &pooled, "--format", "csv", settings][..],
        ]
        .into_iter()
        .enumerate()
        {
            let answer = run(&[arguments, &asked].concat());
            assert_eq!(answer, "s\non 50s 40s 30s pg_catalog\n", "{arguments:?}");
            assert_eq!(found(), before, "{arguments:?}");

            let file = state.path().join(format!("{number}.csv"));
            let file = file.to_str().expect("a UTF-8 path");
            run(&[arguments, &asked, &["--output", file]].concat());
            let written = std::fs::read_to_string(file).expect("the output file");
            assert_eq!(written, "s\non 50s 40s 30s pg_catalog\n", "{arguments:?}");
            assert_eq!(found(), before, "{arguments:?} --output");
        }

        // A limit that nobody asked for is not worth another client's session.
        run(&["pool-stats", &pooled]);
        assert_eq!(found(), before, "pool-stats");

        // A write keeps its limits and is committed.
        let insert = format!("INSERT INTO {schema}.t VALUES (1)");
        run(&["query", &pooled, "-c", &insert, "--lock-timeout", "40s"]);
        run(&["query", &pooled, "-c", &insert]);
        let count = format!("SELECT count(*) FROM {schema}.t");
        let count = run(&["query", &uri, "--format", "csv", "-c", &count]);
        assert_eq!(count, "count\n2\n");
        assert_eq!(found(), before, "a write");
    }

    /// A pool in session mode resets a session before the next client gets it, so
    /// everything works there as it does without a pool.
    #[test]
    fn a_pool_that_keeps_a_session_for_each_client_gets_the_settings() {
        let uri = uri_or_skip!();
        let pooled = pooled(&uri, 2, pooler::Lends::Connection);
        let run = |arguments: &[&str]| {
            let output = binary()
                .args(["query", &pooled, "--format", "csv"])
                .args(arguments)
                .output()
                .expect("run through the pooler");
            assert_eq!(code(&output), 0, "{arguments:?}: {}", stderr(&output));
            stdout(&output)
        };
        let show = ["-c", "SHOW default_transaction_read_only"];
        assert_eq!(
            run(&[&show[..], &["--read-only"]].concat()),
            "default_transaction_read_only\non\n"
        );
        assert_eq!(run(&show), "default_transaction_read_only\noff\n");
        assert!(run(&["-c", LEFT_BEHIND]).contains("\nnothing,"));
    }

    /// A report never writes, so a read-only profile is no reason to refuse one.
    #[test]
    fn a_catalogue_report_goes_on_without_read_only_on_a_shared_session() {
        let uri = uri_or_skip!();
        // Some of these reports read every index of a database, and another test may
        // drop one at that moment, so this has a database of its own.
        let name = format!("cli_reports_{}", std::process::id());
        let create = format!("CREATE DATABASE {name}");
        succeeds_with_config("", "", &["query", &uri, "-c", &create]);
        let _database = SqlFixture {
            uri: uri.clone(),
            cleanup: format!("DROP DATABASE {name} WITH (FORCE)"),
        };
        let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
        let own = format!("{server}/{name}");
        let pooled = pooled(&own, 1, pooler::Lends::Transaction);
        let run = |arguments: &[&str]| binary().args(arguments).output().expect("run");
        let look = ["query", &pooled, "--format", "csv", "-c", LEFT_BEHIND];
        let before = stdout(&run(&look));
        assert!(before.contains("\nnothing,"), "{before}");
        let state = tempfile::tempdir().expect("private subprocess state");
        let state = state.path().to_str().expect("a printable path");
        // Turns read-only on by itself, and runs SQL of the user's in a read-only
        // transaction of its own.
        let capture = [
            "plan-history",
            "capture",
            "--config-dir",
            state,
            "--series",
            "pooled",
            "--schema",
            "public",
            "-c",
            "SELECT 1",
        ];
        for report in [
            &["activity"][..],
            &["audit"],
            &["pool-stats"],
            &["index-advisor"],
            &["replication"],
            &["cluster"],
            &["snapshot", "capture", "--schema", "public"],
            &["migrate", "status", "--dir", state],
            &capture,
        ] {
            let read = run(&[report, &[&pooled]].concat());
            assert_eq!(code(&read), 0, "{report:?}: {}", stderr(&read));
            let read = run(&[report, &[&pooled, "--read-only"]].concat());
            assert_eq!(code(&read), 0, "{report:?}: {}", stderr(&read));
            let limited =
                run(&[report, &[&pooled, "--read-only", "--lock-timeout", "9s"]].concat());
            let said = stderr(&limited);
            assert_eq!(code(&limited), 4, "{report:?}: {said}");
            assert!(said.contains(": lock_timeout cannot be kept"), "{said}");
            assert_eq!(stdout(&run(&look)), before, "{report:?}");
        }
    }

    /// `[query]` is no reason to refuse a connection, but nobody should believe in a
    /// limit that is not there.
    #[test]
    fn a_configured_limit_is_set_where_it_lasts_and_named_where_it_does_not() {
        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private subprocess state");
        std::fs::write(
            state.path().join("config.toml"),
            "[query]\nstatement-timeout-ms = 50000\n",
        )
        .expect("write the configuration");
        for (lends, value, note) in [
            (pooler::Lends::Connection, "50s", ""),
            (
                pooler::Lends::Transaction,
                "0",
                "Note: statement_timeout not set: a proxy may share this server session with \
                 other clients.\n",
            ),
        ] {
            let shown = binary()
                .arg("--config-dir")
                .arg(state.path())
                .args(["query", &pooled(&uri, 2, lends), "--format", "csv"])
                .args(["-c", "SHOW statement_timeout"])
                .output()
                .expect("run through the pooler");
            assert_eq!(code(&shown), 0, "{lends:?}: {}", stderr(&shown));
            assert_eq!(stdout(&shown), format!("statement_timeout\n{value}\n"));
            assert_eq!(stderr(&shown), note, "{lends:?}");
        }
    }

    /// PgBouncer keeps read-only for each client from version 1.26, so it need not be
    /// refused there. It keeps no time limit, on any version.
    #[test]
    fn read_only_is_accepted_where_the_pooler_keeps_it_for_each_client() {
        let uri = uri_or_skip!();
        let lends = pooler::Lends::TransactionKeeping(&["default_transaction_read_only"]);
        for sessions in [1, 2] {
            let pooled = pooled(&uri, sessions, lends);
            let run = |arguments: &[&str]| {
                binary()
                    .args(["query", &pooled, "--format", "csv", "-c"])
                    .args(arguments)
                    .output()
                    .expect("run through the pooler")
            };
            let show = "SHOW default_transaction_read_only";
            for (asked, value) in [(&["--read-only"][..], "on"), (&[], "off")] {
                let shown = run(&[&[show], asked].concat());
                assert_eq!(code(&shown), 0, "{sessions}: {}", stderr(&shown));
                assert_eq!(
                    stdout(&shown),
                    format!("default_transaction_read_only\n{value}\n"),
                    "{sessions} {asked:?}"
                );
            }
            let refused = run(&[show, "--read-only", "--statement-timeout", "9s"]);
            let said = stderr(&refused);
            assert_eq!(code(&refused), 4, "{sessions}: {said}");
            assert!(
                said.contains("read-only, statement_timeout cannot be kept"),
                "{sessions}: {said}"
            );
        }
    }

    /// One transaction cannot carry the settings of a script, and the session is
    /// not Ignatius's to change.
    #[test]
    fn settings_that_a_shared_session_cannot_keep_are_refused() {
        let uri = uri_or_skip!();
        // With one session both connections of the check meet on it. With two, each
        // is moved about. With two processes each has a session that never changes,
        // and only the name of a prepared statement gives the pooler away.
        for (processes, sessions) in [(1, 1), (1, 2), (2, 1)] {
            let pooled = pooled_by(&uri, processes, sessions, pooler::Lends::Transaction);
            let run = |arguments: &[&str]| {
                binary()
                    .args(["query", &pooled, "--format", "csv", "-c"])
                    .args(arguments)
                    .output()
                    .expect("run through the pooler")
            };
            for (asked, named) in [
                (&["--read-only"][..], "read-only cannot be kept"),
                (
                    &["--lock-timeout", "1s", "--search-path", "public"][..],
                    "lock_timeout, search_path cannot be kept",
                ),
            ] {
                let refused = run(&[&["SELECT 1; SELECT 2"], asked].concat());
                let said = stderr(&refused);
                assert_eq!(
                    code(&refused),
                    4,
                    "{processes} {sessions} {asked:?}: {said}"
                );
                assert!(
                    said.contains(named),
                    "{processes} {sessions} {asked:?}: {said}"
                );
                assert_eq!(stdout(&refused), "", "{processes} {sessions} {asked:?}");
            }
            let found = run(&[LEFT_BEHIND]);
            assert_eq!(code(&found), 0, "{}", stderr(&found));
            assert!(stdout(&found).contains("\nnothing,"), "{}", stdout(&found));
        }
    }

    /// `migrate apply` takes a lock and `listen` a subscription, and both belong to
    /// the server session. On a shared one the lock can be released on another
    /// session than it was taken on, and the notifications reach somebody else.
    #[test]
    fn a_command_whose_session_has_to_last_is_refused_on_a_shared_one() {
        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private subprocess state");
        std::fs::write(state.path().join("0001_nothing.sql"), "SELECT 1;\n").expect("a migration");
        let directory = state.path().to_str().expect("a printable path");
        let pooled = pooled(&uri, 2, pooler::Lends::Transaction);
        for (arguments, undone) in [
            (
                &["migrate", "apply", &pooled, "--dir", directory][..],
                "no migration was applied",
            ),
            (
                &["listen", &pooled, "pooled_channel", "--timeout", "1"][..],
                "the subscription to the channel was not changed",
            ),
        ] {
            let refused = binary().args(arguments).output().expect("run");
            let said = stderr(&refused);
            assert_eq!(code(&refused), 4, "{undone}: {said}");
            let because = "because other clients share this connection's server session";
            assert!(said.contains(&format!("{undone}, {because}")), "{said}");
            assert_eq!(stdout(&refused), "", "{undone}");
        }
        let locks = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND \
                     database = (SELECT oid FROM pg_database \
                                 WHERE datname = current_database()) AND \
                     (classid::bigint << 32 | objid::bigint) = $KEY";
        let locks = locks.replace("$KEY", &ignatius::migrate::ADVISORY_LOCK_KEY.to_string());
        let held = binary()
            .args(["query", &uri, "--format", "csv", "-c", &locks])
            .output()
            .expect("read the locks");
        assert_eq!(stdout(&held), "count\n0\n", "{}", stderr(&held));
    }

    #[test]
    fn streamed_export_publishes_only_after_copy_completion_and_keeps_prior_final() {
        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private subprocess state");
        let suffix: String = state
            .path()
            .file_name()
            .expect("tempdir basename")
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let schema = format!("w114_export_{suffix}");
        let duplicate = "synthetic-export-cli-duplicate";
        let payload = "synthetic-export-cli-payload";
        let command = || {
            let mut command = binary();
            command.env("IGNATIUS_CONFIG_DIR", state.path().join("config"));
            command.env("IGNATIUS_DATA_DIR", state.path().join("data"));
            command
        };
        let sql = |statement: &str| {
            command()
                .args(["query", &uri, "-c", statement])
                .output()
                .expect("run fixture SQL")
        };
        let export = |query: &str, destination: &std::path::Path, flags: &[&str]| {
            command()
                .args([
                    "--verbose",
                    "export",
                    &uri,
                    query,
                    "--format",
                    "csv",
                    "--output",
                ])
                .arg(destination)
                .args(flags)
                .output()
        };

        let destination = state.path().join("late.csv");
        let prior_final = b"prior final bytes\n";
        std::fs::write(&destination, prior_final).expect("write prior final");
        let partial = destination.with_extension("csv.partial");
        let setup = sql(&format!(
            "BEGIN; CREATE SCHEMA {schema}; \
             CREATE TABLE {schema}.guard (id text UNIQUE DEFERRABLE INITIALLY DEFERRED); \
             INSERT INTO {schema}.guard VALUES ('{duplicate}'); \
             CREATE FUNCTION {schema}.copy_value() RETURNS text LANGUAGE plpgsql VOLATILE AS $$ \
             BEGIN \
                 INSERT INTO {schema}.guard VALUES ('{duplicate}'); \
                 RETURN '{payload}'; \
             END; $$; COMMIT"
        ));
        assert_eq!(code(&setup), 0, "{}", stderr(&setup));

        let output = export(
            &format!("SELECT {schema}.copy_value() AS value"),
            &destination,
            &["--force"],
        );
        let final_bytes = std::fs::read(&destination);
        let partial_bytes = std::fs::read(&partial);

        let missing_destination = state.path().join("missing.csv");
        let missing_partial = missing_destination.with_extension("csv.partial");
        let missing = export(
            "SELECT synthetic_cli_missing_export_column",
            &missing_destination,
            &[],
        );

        let cleanup = sql(&format!("DROP SCHEMA {schema} CASCADE"));
        assert_eq!(code(&cleanup), 0, "{}", stderr(&cleanup));

        let output = output.expect("run late-failing export");
        assert_eq!(code(&output), 7, "{}", stderr(&output));
        assert!(stdout(&output).is_empty(), "file export emitted stdout");
        let message = stderr(&output);
        assert!(message.contains("23505"), "SQLSTATE missing: {message}");
        assert!(
            message.contains(&partial.display().to_string()),
            "partial path missing: {message}"
        );
        assert!(
            !message.contains(duplicate),
            "duplicate key leaked: {message}"
        );
        assert!(
            !message.contains(payload),
            "export payload leaked: {message}"
        );
        assert_eq!(final_bytes.expect("read prior final"), prior_final);
        assert_eq!(
            partial_bytes.expect("read server-emitted partial"),
            b"value\nsynthetic-export-cli-payload\n"
        );

        let missing = missing.expect("run early missing-column export");
        assert_eq!(code(&missing), 7, "{}", stderr(&missing));
        assert!(
            stdout(&missing).is_empty(),
            "missing-column export emitted stdout"
        );
        let missing_message = stderr(&missing);
        assert!(
            missing_message.contains("42703"),
            "SQLSTATE missing: {missing_message}"
        );
        assert!(
            !missing_destination.exists(),
            "early failure created final file"
        );
        assert!(
            !missing_partial.exists(),
            "early failure created partial file"
        );
    }

    #[test]
    fn streamed_export_publishes_a_confirmed_zero_byte_result() {
        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private export destination");
        let destination = state.path().join("empty.csv");
        std::fs::write(&destination, b"prior final bytes\n").expect("write prior final");
        let output = binary()
            .args([
                "export",
                &uri,
                "SELECT 42 AS value WHERE false",
                "--format",
                "csv",
                "--no-header",
                "--force",
                "--output",
            ])
            .arg(&destination)
            .output()
            .expect("run empty export");

        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(stdout(&output).is_empty());
        assert!(stderr(&output).contains("Exported 0 bytes"));
        assert!(std::fs::read(&destination).expect("read export").is_empty());
        assert!(!destination.with_extension("csv.partial").exists());
    }

    mod buffered_retention {
        use super::*;

        const SQL: &str = "SELECT 'w10-retention-row'::text AS value FROM generate_series(1, 2)";
        const FORMATS: &[&str] = &["csv", "tsv", "ndjson", "markdown", "insert"];
        const INSERT_ROW: &str =
            "INSERT INTO \"retained_snapshot\" (\"value\") VALUES (E'w10-retention-row');\n";

        fn status(ordinal: usize, retained: usize, received: u64) -> String {
            format!(
                "Result set {ordinal} truncated: retained {retained} of {received} received rows. For a future complete streaming export, choose --output before execution.\n"
            )
        }

        fn command(uri: &str, state: &tempfile::TempDir) -> Command {
            let fields = ignatius::connection::parse_connection_string(uri)
                .expect("synthetic fixture connection is valid");
            let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
            command.env("IGNATIUS_CONFIG_DIR", state.path().join("config"));
            command.env("IGNATIUS_DATA_DIR", state.path().join("data"));
            command.env_remove("IGNATIUS_LOG");
            command.env_remove("IGNATIUS_TEST_PG_URI");
            for name in [
                "PGHOST",
                "PGPORT",
                "PGDATABASE",
                "PGUSER",
                "PGPASSWORD",
                "PGAPPNAME",
                "PGSSLMODE",
                "PGCONNECT_TIMEOUT",
                "PGSERVICE",
                "PGSERVICEFILE",
                "PGSYSCONFDIR",
                "PGPASSFILE",
                "PGSSLROOTCERT",
                "PGSSLCERT",
                "PGSSLKEY",
                "PGREQUIRESSL",
                "PGCHANNELBINDING",
                "PGGSSENCMODE",
            ] {
                command.env_remove(name);
            }
            command.env("PGPASSFILE", state.path().join("absent.pgpass"));
            for (field, variable) in [
                ("host", "PGHOST"),
                ("port", "PGPORT"),
                ("dbname", "PGDATABASE"),
                ("user", "PGUSER"),
                ("password", "PGPASSWORD"),
                ("sslmode", "PGSSLMODE"),
                ("sslrootcert", "PGSSLROOTCERT"),
                ("sslcert", "PGSSLCERT"),
                ("sslkey", "PGSSLKEY"),
                ("connect_timeout", "PGCONNECT_TIMEOUT"),
                ("channel_binding", "PGCHANNELBINDING"),
                ("gssencmode", "PGGSSENCMODE"),
            ] {
                if let Some(value) = fields.get(field) {
                    command.env(variable, value);
                }
            }
            command.args(["query", "--read-only"]);
            command
        }

        fn options(command: &mut Command, format: &str, cap: usize) {
            command.args(["--format", format, "--max-rows", &cap.to_string()]);
            if format == "insert" {
                command.args(["--insert-table", "retained_snapshot"]);
            }
        }

        fn expected(format: &str, rows: usize) -> String {
            match format {
                "csv" | "tsv" => format!("value\n{}", "w10-retention-row\n".repeat(rows)),
                "ndjson" => "{\"value\":\"w10-retention-row\"}\n".repeat(rows),
                "markdown" => format!(
                    "| value |\n| --- |\n{}",
                    "| w10-retention-row |\n".repeat(rows)
                ),
                "insert" => vec![INSERT_ROW; rows].join("\n"),
                _ => unreachable!(),
            }
        }

        fn reports_truncation(format: &str) {
            let uri = uri_or_skip!();
            let state = tempfile::tempdir().expect("private child state");
            let mut child = command(&uri, &state);
            options(&mut child, format, 1);
            let output = child.args(["-c", SQL]).output().expect("run isolated CLI");
            assert_eq!(code(&output), 0, "{}", stderr(&output));
            assert_eq!(
                stdout(&output),
                expected(format, 1),
                "compatible result bytes"
            );
            assert_eq!(stderr(&output), status(1, 1, 2));
            assert!(!stderr(&output).contains("w10-retention-row"));
        }

        #[test]
        fn csv_reports_retained_and_received_rows() {
            reports_truncation("csv");
        }
        #[test]
        fn tsv_reports_retained_and_received_rows() {
            reports_truncation("tsv");
        }
        #[test]
        fn ndjson_reports_retained_and_received_rows() {
            reports_truncation("ndjson");
        }
        #[test]
        fn markdown_reports_retained_and_received_rows() {
            reports_truncation("markdown");
        }
        #[test]
        fn insert_reports_retained_and_received_rows() {
            reports_truncation("insert");
        }

        #[test]
        fn nontruncated_results_have_no_new_status() {
            let uri = uri_or_skip!();
            for format in FORMATS {
                let state = tempfile::tempdir().expect("private child state");
                let mut child = command(&uri, &state);
                options(&mut child, format, 2);
                let output = child.args(["-c", SQL]).output().expect("run isolated CLI");
                assert_eq!(code(&output), 0, "{}", stderr(&output));
                assert_eq!(stdout(&output), expected(format, 2));
                assert!(stderr(&output).is_empty());
            }
        }

        #[test]
        fn zero_cap_reports_received_rows_without_inventing_data() {
            let uri = uri_or_skip!();
            for format in FORMATS {
                let state = tempfile::tempdir().expect("private child state");
                let mut child = command(&uri, &state);
                options(&mut child, format, 0);
                let output = child.args(["-c", SQL]).output().expect("run isolated CLI");
                assert_eq!(code(&output), 0, "{}", stderr(&output));
                assert_eq!(stdout(&output), expected(format, 0));
                assert_eq!(stderr(&output), status(1, 0, 2));
            }
        }

        #[test]
        fn no_header_does_not_silence_the_separate_status() {
            let uri = uri_or_skip!();
            let state = tempfile::tempdir().expect("private child state");
            let mut child = command(&uri, &state);
            options(&mut child, "csv", 1);
            let output = child
                .args(["-c", SQL, "--no-header"])
                .output()
                .expect("run isolated CLI");
            assert_eq!(code(&output), 0, "{}", stderr(&output));
            assert_eq!(stdout(&output), "w10-retention-row\n");
            assert_eq!(stderr(&output), status(1, 1, 2));
        }

        #[test]
        fn successful_prefix_status_survives_a_later_error_in_every_format() {
            let uri = uri_or_skip!();
            for format in FORMATS {
                let state = tempfile::tempdir().expect("private child state");
                let mut child = command(&uri, &state);
                options(&mut child, format, 1);
                child.arg("--verbose");
                let output = child
                    .args(["-c", &format!("{SQL}; SELECT 1 / 0")])
                    .output()
                    .expect("run isolated CLI");
                assert_eq!(code(&output), 7);
                assert_eq!(stdout(&output), expected(format, 1));
                let error = stderr(&output);
                assert!(error.starts_with(&status(1, 1, 2)), "{error}");
                assert!(
                    error.contains("division by zero") && error.contains("22012"),
                    "{error}"
                );
                assert!(!error.contains("w10-retention-row"));
            }
        }

        #[test]
        fn result_ordinals_ignore_command_only_statements_before_a_later_error() {
            let uri = uri_or_skip!();
            let state = tempfile::tempdir().expect("private child state");
            let mut child = command(&uri, &state);
            options(&mut child, "csv", 1);
            child.arg("--verbose");
            let output = child.args(["-c", "SET application_name = 'w10-status'; SELECT generate_series(1, 2) AS n; SET application_name = 'w10-status'; SELECT generate_series(3, 5) AS n; SELECT 1 / 0"]).output().expect("run isolated CLI");
            assert_eq!(code(&output), 7);
            assert_eq!(stdout(&output), "n\n1\n\nn\n3\n");
            let error = stderr(&output);
            assert!(
                error.starts_with(&format!("{}{}", status(1, 1, 2), status(2, 1, 3))),
                "{error}"
            );
            assert!(
                error.contains("division by zero") && error.contains("22012"),
                "{error}"
            );
            assert!(!error.contains("Result set 3 truncated"));
        }

        #[test]
        fn file_streaming_remains_complete_with_a_zero_buffer_cap() {
            let uri = uri_or_skip!();
            for format in ["csv", "tsv", "ndjson", "insert"] {
                let state = tempfile::tempdir().expect("private child state");
                let destination = state.path().join(format!("complete.{format}"));
                let mut child = command(&uri, &state);
                options(&mut child, format, 0);
                let output = child
                    .args(["-c", SQL, "--output"])
                    .arg(&destination)
                    .output()
                    .expect("stream isolated file");
                assert_eq!(code(&output), 0, "{}", stderr(&output));
                assert!(stdout(&output).is_empty());
                let file_data = expected(format, 2);
                assert_eq!(
                    std::fs::read_to_string(&destination).expect("completed file"),
                    file_data
                );
                assert_eq!(
                    stderr(&output),
                    format!("Exported 2 row(s) to {}\n", destination.display())
                );
                assert!(
                    !destination
                        .with_extension(format!("{format}.partial"))
                        .exists()
                );
            }
        }

        #[test]
        fn unsupported_markdown_streaming_keeps_its_existing_refusal() {
            let uri = uri_or_skip!();
            let state = tempfile::tempdir().expect("private child state");
            let destination = state.path().join("unsupported.md");
            let mut child = command(&uri, &state);
            options(&mut child, "markdown", 0);
            let output = child
                .args(["-c", SQL, "--output"])
                .arg(&destination)
                .output()
                .expect("run isolated CLI");
            assert_eq!(code(&output), 2);
            assert!(stdout(&output).is_empty());
            assert!(stderr(&output).contains("markdown cannot be written as a stream"));
            assert!(!stderr(&output).contains("truncated:"));
            assert!(!destination.exists());
        }

        #[test]
        fn json_and_table_keep_only_their_existing_inband_counts() {
            let uri = uri_or_skip!();
            for format in ["json", "table"] {
                let state = tempfile::tempdir().expect("private child state");
                let mut child = command(&uri, &state);
                options(&mut child, format, 1);
                let output = child.args(["-c", SQL]).output().expect("run isolated CLI");
                assert_eq!(code(&output), 0, "{}", stderr(&output));
                assert!(stderr(&output).is_empty());
                if format == "json" {
                    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                    assert_eq!(data[0]["rows_seen"], 2);
                    assert_eq!(data[0]["truncated"], true);
                    assert_eq!(data[0]["rows"].as_array().unwrap().len(), 1);
                } else {
                    assert!(stdout(&output).contains("showing 1 of 2 rows"));
                }
            }
        }

        #[test]
        fn refused_multi_result_ndjson_has_no_success_status() {
            let uri = uri_or_skip!();
            let state = tempfile::tempdir().expect("private child state");
            let mut child = command(&uri, &state);
            options(&mut child, "ndjson", 1);
            let output = child
                .args(["-c", &format!("{SQL}; {SQL}")])
                .output()
                .expect("run isolated CLI");
            assert_eq!(code(&output), 2);
            assert!(stdout(&output).is_empty());
            assert!(stderr(&output).contains("ndjson cannot represent"));
            assert!(!stderr(&output).contains("truncated:"));
        }
    }

    #[test]
    fn a_successful_query_exits_zero_and_writes_only_data_to_stdout() {
        let uri = uri_or_skip!();
        let output = binary()
            .args(["query", &uri, "-c", "SELECT 1 AS one", "--format", "csv"])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_eq!(stdout(&output), "one\n1\n");
        assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    }

    #[test]
    fn debug_logging_never_captures_driver_sql_or_result_values() {
        const MARKER: &str = "release-log-sql-and-row-marker";
        let uri = uri_or_skip!();
        let dir =
            std::env::temp_dir().join(format!("ignatius-log-contract-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let data_dir = dir.join("data");
        let sql = format!("SELECT '{MARKER}' AS result_value");
        let output = binary()
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", &data_dir)
            .env("IGNATIUS_LOG", "debug")
            .args(["query", &uri, "-c", &sql])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let log_path = data_dir.join("logs/ignatius.log");
        let log = std::fs::read_to_string(&log_path).expect("read isolated log");
        assert!(log.contains("job=1 statement_chars="), "{log}");
        assert!(!log.contains(MARKER), "SQL or result value reached {log}");
        assert!(
            !log.contains("tokio_postgres"),
            "dependency trace reached {log}"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&log_path)
                .expect("log metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "{}", log_path.display());
        }

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn debug_logging_never_captures_expanded_parameter_values() {
        const SENTINEL: &str = "w04-sentinel-4f2a";
        const VARIABLE: &str = "W04_EXPANSION_SENTINEL";
        let uri = uri_or_skip!();
        let dir = std::env::temp_dir().join(format!(
            "ignatius-param-log-contract-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        let data_dir = dir.join("data");
        let mapping = format!("sentinel={VARIABLE}");
        let sql = "SELECT :sentinel AS value";
        let output = binary()
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", &data_dir)
            .env("IGNATIUS_LOG", "debug")
            .env(VARIABLE, SENTINEL)
            .args([
                "query",
                &uri,
                "-c",
                sql,
                "--param-env",
                &mapping,
                "--format",
                "csv",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_eq!(
            stdout(&output),
            format!("value\n{SENTINEL}\n"),
            "the supplied value must appear as ordinary result data"
        );

        assert!(
            !stderr(&output).contains(SENTINEL),
            "expanded parameter value reached stderr: {}",
            stderr(&output)
        );

        let log_path = data_dir.join("logs/ignatius.log");
        let log = std::fs::read_to_string(&log_path).expect("read isolated log");
        assert!(
            log.contains("job=1 statement_chars="),
            "the process wrote no value-free statement descriptor to {}: {log}",
            log_path.display()
        );
        assert!(
            !log.contains(SENTINEL),
            "expanded parameter value reached the log: {log}"
        );
        assert!(
            !log.contains("E'"),
            "an escaped expanded literal reached the log: {log}"
        );
        assert!(
            !log.contains("tokio_postgres"),
            "dependency trace reached the log: {log}"
        );

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_server_error_exits_with_the_query_code_and_keeps_stdout_clean() {
        let uri = uri_or_skip!();
        let output = binary()
            .args(["query", &uri, "-c", "SELECT * FROM no_such_table"])
            .output()
            .expect("run");
        assert_eq!(code(&output), 7, "query failures exit 7");
        assert!(
            stdout(&output).is_empty(),
            "stdout carried: {:?}",
            stdout(&output)
        );
        let message = stderr(&output);
        assert!(message.contains("Query error"), "{message}");
        assert!(message.contains("re-run with --verbose"), "{message}");
    }

    #[test]
    fn a_failed_json_query_keeps_stdout_empty_and_emits_one_diagnostic_object() {
        let uri = uri_or_skip!();
        let dir = std::env::temp_dir().join(format!(
            "ignatius-json-error-contract-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        let data_dir = dir.join("data");
        let output = binary()
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", &data_dir)
            .env("IGNATIUS_LOG", "debug")
            .args([
                "query",
                &uri,
                "-c",
                "SELECT * FROM no_such_table",
                "--format",
                "json",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&output), 7, "query failures exit 7");
        assert!(
            stdout(&output).is_empty(),
            "stdout carried: {:?}",
            stdout(&output)
        );

        let diagnostic: serde_json::Value =
            serde_json::from_str(stderr(&output).trim()).expect("one JSON diagnostic on stderr");
        assert_eq!(diagnostic["kind"], "query");
        assert_eq!(diagnostic["statement_number"], 1);
        assert!(diagnostic["position"].is_number());
        assert!(diagnostic["technical"].as_array().is_some_and(|fields| {
            fields
                .iter()
                .any(|field| field["label"] == "SQLSTATE" && field["value"] == "42P01")
        }));
        let log = std::fs::read_to_string(data_dir.join("logs/ignatius.log"))
            .expect("isolated diagnostic log");
        assert_eq!(
            log.matches("job=1 statement_chars=").count(),
            1,
            "a failed query is not retried automatically: {log}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn failed_json_constraint_diagnostics_keep_server_object_fields() {
        let uri = uri_or_skip!();
        let output = binary()
            .args([
                "query",
                &uri,
                "-c",
                "INSERT INTO orders (order_id, customer_id, total) VALUES (1, 99999, 1.00)",
                "--format",
                "json",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&output), 7, "constraint failures exit 7");
        assert!(
            stdout(&output).is_empty(),
            "stdout carried: {:?}",
            stdout(&output)
        );

        let diagnostic: serde_json::Value =
            serde_json::from_str(stderr(&output).trim()).expect("one JSON diagnostic on stderr");
        assert_eq!(diagnostic["object"]["schema"], "public");
        assert_eq!(diagnostic["object"]["table"], "orders");
        assert_eq!(diagnostic["object"]["constraint"], "orders_pkey");
    }

    #[test]
    fn verbose_reveals_sqlstate_on_stderr() {
        let uri = uri_or_skip!();
        let output = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT * FROM no_such_table",
                "--verbose",
            ])
            .output()
            .expect("run");
        assert!(stderr(&output).contains("42P01"), "{}", stderr(&output));
    }

    #[test]
    fn machine_formats_round_trip_through_a_parser() {
        let uri = uri_or_skip!();
        let output = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT order_id, note FROM orders ORDER BY order_id",
                "--format",
                "json",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let parsed: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("valid json");
        let rows = parsed[0]["rows"].as_array().expect("rows");
        assert_eq!(rows.len(), 3);
        assert!(rows[1]["note"].is_null(), "SQL NULL survives as JSON null");
    }

    #[test]
    fn insert_output_is_explicit_quoted_and_streamable() {
        let uri = uri_or_skip!();
        let output = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT order_id, note FROM orders ORDER BY order_id",
                "--format",
                "insert",
                "--insert-table",
                "orders",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(
            stdout(&output).starts_with("INSERT INTO \"orders\""),
            "{}",
            stdout(&output)
        );
        assert!(
            stdout(&output).contains("\"order_id\""),
            "{}",
            stdout(&output)
        );
        assert!(stdout(&output).contains("NULL"), "{}", stdout(&output));
        assert!(
            !stdout(&output).contains('\x1b'),
            "machine output is undecorated"
        );
        assert!(stderr(&output).is_empty(), "{}", stderr(&output));

        let dir =
            std::env::temp_dir().join(format!("ignatius-insert-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let destination = dir.join("orders.sql");
        let streamed = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT order_id, note FROM orders ORDER BY order_id",
                "--format",
                "insert",
                "--insert-table",
                "orders",
                "--output",
                &destination.display().to_string(),
            ])
            .output()
            .expect("stream");
        assert_eq!(code(&streamed), 0, "{}", stderr(&streamed));
        assert!(stdout(&streamed).is_empty(), "{}", stdout(&streamed));
        assert!(
            stderr(&streamed).contains("Exported 3 row(s)"),
            "{}",
            stderr(&streamed)
        );
        assert_eq!(
            std::fs::read_to_string(&destination).expect("read"),
            stdout(&output)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stdin_is_accepted_as_a_source_of_sql() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["query", &uri, "--format", "csv"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"SELECT 2 AS two;")
            .expect("write");
        let output = child.wait_with_output().expect("wait");

        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_eq!(stdout(&output), "two\n2\n");
    }

    #[test]
    fn plain_mode_never_asks_a_pipe_for_a_password() {
        // The rule that keeps a script from hanging: the question is asked of a
        // person or not at all. This test would not finish if that were wrong.
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let Some((prefix, rest)) = uri.split_once("://") else {
            panic!("expected a URI");
        };
        let Some((_, host_and_db)) = rest.split_once('@') else {
            eprintln!("skipping: the test URI has no userinfo to replace");
            return;
        };
        let wrong = format!("{prefix}://ignatius_test:definitely-the-wrong-password@{host_and_db}");

        let child = binary()
            .args(["--plain", "connect", &wrong])
            .env("TERM", "dumb")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        let output = child.wait_with_output().expect("wait");

        assert_eq!(
            code(&output),
            5,
            "it fails as an authentication problem rather than waiting: {}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("Password for"),
            "nothing was asked of a pipe: {}",
            stderr(&output)
        );
    }

    #[test]
    fn a_wrong_password_exits_with_the_authentication_code() {
        let uri = uri_or_skip!();
        let Some((prefix, rest)) = uri.split_once("://") else {
            panic!("expected a URI");
        };
        let Some((_, host_and_db)) = rest.split_once('@') else {
            eprintln!("skipping: the test URI has no userinfo to replace");
            return;
        };
        let wrong = format!("{prefix}://ignatius_test:definitely-the-wrong-password@{host_and_db}");

        let output = binary()
            .args(["query", &wrong, "-c", "SELECT 1"])
            .output()
            .expect("run");
        assert_eq!(
            code(&output),
            5,
            "authentication failures exit 5, distinctly from connection failures: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains("Authentication failed"),
            "{}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("definitely-the-wrong-password"),
            "the password was echoed"
        );
    }

    #[test]
    fn requiring_tls_from_a_server_without_it_exits_with_the_tls_code() {
        let uri = uri_or_skip!();
        let output = binary()
            .args(["query", &format!("{uri}?sslmode=require"), "-c", "SELECT 1"])
            .output()
            .expect("run");
        assert_eq!(
            code(&output),
            6,
            "a refusal to encrypt exits 6, not 4: {}",
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains("TLS failed"), "{message}");
        assert!(
            message.contains("not retried without"),
            "it must say it did not fall back: {message}"
        );
    }

    #[test]
    fn interrupting_a_long_query_exits_with_the_cancellation_code() {
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let marker = format!("ignatius-cli-cancel-{}", std::process::id());
        let sql = format!("SELECT pg_sleep(120) /* {marker} */");
        let mut child = binary()
            .args(["query", &uri, "-c", &sql])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        wait_for_server_activity(&mut child, &uri, &marker);
        unsafe_free_interrupt(child.id());

        let output = child.wait_with_output().expect("wait");
        assert_eq!(
            output.status.code(),
            Some(8),
            "an interrupted statement exits 8 rather than dying on a signal: {}",
            stderr(&output)
        );
        assert!(stderr(&output).contains("Cancelled"), "{}", stderr(&output));
    }

    /// Sends SIGINT without linking libc, by asking the system `kill` to do it.
    ///
    /// The crate denies `unsafe`, and this is a test helper, so shelling out is
    /// both simpler and honest about what it does.
    fn unsafe_free_interrupt(pid: u32) {
        let status = Command::new("kill")
            .args(["-INT", &pid.to_string()])
            .status()
            .expect("send SIGINT");
        assert!(status.success(), "could not interrupt the child");
    }

    /// Waits until the unique sleep statement is visible in PostgreSQL before
    /// sending SIGINT. A fixed delay can interrupt connection setup instead of
    /// the statement, especially on TLS or a busy hosted runner.
    fn wait_for_server_activity(child: &mut std::process::Child, uri: &str, marker: &str) {
        use std::time::Duration;

        use ignatius::config::Config;
        use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
        use ignatius::postgres::session;
        use ignatius::query::result::{ExecutionStatus, JobId};

        let ready = (|| {
            let target = resolve(
                Some(uri),
                &ConnectionArgs::default(),
                &EnvSnapshot::default(),
                &Config::default().connection,
            )
            .map_err(|_| "could not resolve the readiness fixture")?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "could not start the readiness monitor")?;
            let probe = format!(
                "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_stat_activity \
                 WHERE pid <> pg_catalog.pg_backend_pid() AND state = 'active' \
                 AND wait_event = 'PgSleep' AND query LIKE '%{marker}%')"
            );
            runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(60), async {
                    let observer = session::connect(&target, Duration::ZERO)
                        .await
                        .map_err(|_| "could not connect the readiness monitor")?;
                    loop {
                        if child
                            .try_wait()
                            .map_err(|_| "could not poll the query child")?
                            .is_some()
                        {
                            return Err("query child exited before PostgreSQL reported the sleep");
                        }
                        let execution = observer.execute(&probe, 1, JobId(90_001)).await;
                        if execution.status != ExecutionStatus::Succeeded {
                            return Err("the readiness monitor could not read PostgreSQL activity");
                        }
                        let active = execution
                            .statements
                            .first()
                            .and_then(|statement| statement.result_set.as_ref())
                            .and_then(|result| result.rows.first())
                            .and_then(|row| row.first())
                            .and_then(|cell| cell.raw())
                            == Some("t");
                        if active {
                            return Ok(());
                        }
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                })
                .await
                .map_err(|_| "query did not become active within the readiness deadline")?
            })
        })();
        if let Err(reason) = ready {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{reason}");
        }
    }

    #[test]
    fn an_export_writes_the_file_and_reports_the_count_on_stderr() {
        let uri = uri_or_skip!();
        let dir = std::env::temp_dir().join(format!("ignatius-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let destination = dir.join("orders.csv");
        let _ = std::fs::remove_file(&destination);

        let output = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT order_id, total FROM orders ORDER BY order_id",
                "--format",
                "csv",
                "-o",
                &destination.display().to_string(),
            ])
            .output()
            .expect("run");

        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(
            stdout(&output).is_empty(),
            "an export writes no data to stdout"
        );
        assert!(
            stderr(&output).contains("Exported 3 row(s)"),
            "{}",
            stderr(&output)
        );

        let written = std::fs::read_to_string(&destination).expect("read");
        assert!(
            written.starts_with("order_id,total\n1,1245.00\n"),
            "{written}"
        );
        assert!(
            !destination.with_extension("csv.partial").exists(),
            "the partial file is gone once the export is complete"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn generated_insert_output_is_accepted_when_applied_explicitly() {
        let uri = uri_or_skip!();
        let setup = binary()
            .args([
                "query",
                &uri,
                "-c",
                "CREATE TABLE IF NOT EXISTS insert_contract_probe (order_id integer, note text); TRUNCATE insert_contract_probe",
            ])
            .output()
            .expect("setup");
        assert_eq!(code(&setup), 0, "{}", stderr(&setup));

        let dir =
            std::env::temp_dir().join(format!("ignatius-insert-apply-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let destination = dir.join("probe.sql");
        let generated = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT order_id, note FROM orders ORDER BY order_id",
                "--format",
                "insert",
                "--insert-table",
                "insert_contract_probe",
                "--output",
                &destination.display().to_string(),
            ])
            .output()
            .expect("generate");
        assert_eq!(code(&generated), 0, "{}", stderr(&generated));

        // Applying the file is a separate, explicit user action. The client
        // generated it as data and did not execute it as part of the export.
        let applied = binary()
            .args(["query", &uri, "--file", &destination.display().to_string()])
            .output()
            .expect("apply");
        assert_eq!(code(&applied), 0, "{}", stderr(&applied));

        let count = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT count(*) AS inserted FROM insert_contract_probe",
                "--format",
                "csv",
            ])
            .output()
            .expect("count");
        assert_eq!(code(&count), 0, "{}", stderr(&count));
        assert_eq!(stdout(&count), "inserted\n3\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_interrupted_export_keeps_its_rows_and_exits_with_the_export_code() {
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let dir = tempfile::tempdir().expect("isolated partial export");
        let destination = dir.path().join("stream.csv");
        let partial = std::path::PathBuf::from(format!("{}.partial", destination.display()));

        // Emit a bounded prefix that exceeds both protocol and file buffers,
        // then hold the tail on the server. Large row counts plus a fixed delay
        // race fast servers and can interrupt an already completed export.
        let mut child = binary()
            .args([
                "query",
                &uri,
                "-c",
                "SELECT n, repeat('x', 200) AS pad FROM generate_series(1, 1000) AS n \
                 UNION ALL SELECT 1001, repeat('x', 200) FROM pg_sleep(120)",
                "--format",
                "csv",
                "-o",
                &destination.display().to_string(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            if std::fs::metadata(&partial).is_ok_and(|metadata| metadata.len() > 8192) {
                break;
            }
            if child.try_wait().expect("poll export child").is_some() {
                let output = child.wait_with_output().expect("read early exit");
                panic!(
                    "export ended before its written-row barrier: {}",
                    stderr(&output)
                );
            }
            if std::time::Instant::now() >= deadline {
                child.kill().expect("stop only the owned export child");
                let output = child.wait_with_output().expect("read bounded failure");
                panic!(
                    "export did not write its bounded prefix: {}",
                    stderr(&output)
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe_free_interrupt(child.id());

        let output = child.wait_with_output().expect("wait");
        assert_eq!(
            code(&output),
            9,
            "an interrupted export exits 9: {}",
            stderr(&output)
        );

        let message = stderr(&output);
        assert!(message.contains("Export incomplete"), "{message}");
        assert!(
            message.contains(".partial"),
            "it names the partial file: {message}"
        );

        assert!(partial.exists(), "the rows already written are kept");
        assert!(
            !destination.exists(),
            "an incomplete export never occupies the destination, where it would look finished"
        );
        let written = std::fs::read_to_string(&partial).expect("retained partial data");
        let mut lines = written.lines();
        assert_eq!(lines.next(), Some("n,pad"));
        let rows = lines.count();
        assert!(
            (1..=1000).contains(&rows),
            "the emitted prefix is retained: {rows}"
        );
    }

    #[test]
    fn a_profile_that_says_production_guards_the_database_without_being_asked_twice() {
        // This is what profiles are for. The classification is written down
        // once and cannot be forgotten on the day it matters.
        let uri = uri_or_skip!();
        let dir =
            std::env::temp_dir().join(format!("ignatius-profile-prod-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let (_, rest) = uri.split_once("://").expect("a URI");
        let (userinfo, host_and_db) = rest.split_once('@').expect("userinfo");
        let (user, password) = userinfo.split_once(':').expect("a password");
        let (host_port, database) = host_and_db.split_once('/').expect("a database");
        let (host, port) = host_port.split_once(':').expect("a port");
        std::fs::write(
            dir.join("config.toml"),
            format!(
                "[profiles.demo-prod]\nhost = \"{host}\"\nport = {port}\n\
                 dbname = \"{database}\"\nuser = \"{user}\"\nenvironment = \"production\"\n"
            ),
        )
        .expect("write");

        let run = |args: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_ignatius"))
                .env("IGNATIUS_CONFIG_DIR", &dir)
                .env("IGNATIUS_DATA_DIR", dir.join("data"))
                // The password comes from the environment, never from the
                // profile: that is the whole point of the refusal above.
                .env("PGPASSWORD", password)
                .args(args)
                .output()
                .expect("run")
        };

        let refused = run(&[
            "query",
            "@demo-prod",
            "-c",
            "UPDATE orders SET total = total",
        ]);
        assert_eq!(code(&refused), 2, "{}", stderr(&refused));
        assert!(
            stderr(&refused).contains("classified as production"),
            "{}",
            stderr(&refused)
        );

        // A read is never in the way, and the profile still decided where.
        let read = run(&["query", "@demo-prod", "-c", "SELECT 1 AS ok"]);
        assert_eq!(code(&read), 0, "{}", stderr(&read));
        assert!(stdout(&read).contains("ok"), "{}", stdout(&read));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_write_to_a_production_target_is_refused_until_it_is_asked_for() {
        let uri = uri_or_skip!();

        let refused = binary()
            .args([
                "query",
                &uri,
                "--environment",
                "production",
                "-c",
                "UPDATE orders SET total = total",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&refused), 2, "{}", stderr(&refused));
        let message = stderr(&refused);
        assert!(message.contains("classified as production"), "{message}");
        assert!(
            message.contains("--allow-write"),
            "it names the way through: {message}"
        );
        assert!(
            message.contains("not a security boundary"),
            "it must not overstate itself: {message}"
        );

        // Reads are never in the way.
        let read = binary()
            .args([
                "query",
                &uri,
                "--environment",
                "production",
                "-c",
                "SELECT 1",
                "--format",
                "csv",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&read), 0, "{}", stderr(&read));

        // And a deliberate write goes through.
        let allowed = binary()
            .args([
                "query",
                &uri,
                "--environment",
                "production",
                "--allow-write",
                "-c",
                "UPDATE orders SET total = total",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&allowed), 0, "{}", stderr(&allowed));
    }

    #[test]
    fn a_read_only_session_is_refused_by_the_server_not_by_a_guess() {
        let uri = uri_or_skip!();
        let output = binary()
            .args([
                "query",
                &uri,
                "--read-only",
                "-c",
                "INSERT INTO orders (customer_id, total) VALUES (1, 1)",
                "--verbose",
            ])
            .output()
            .expect("run");

        assert_eq!(
            code(&output),
            7,
            "the server rejected it: {}",
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains("read-only transaction"), "{message}");
        assert!(
            message.contains("25006"),
            "PostgreSQL's own error, not ours: {message}"
        );
    }

    #[test]
    fn plain_mode_is_a_line_oriented_client_that_a_screen_reader_can_follow() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            // The mode exists for terminals that can do nothing else.
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"SELECT order_id\nFROM orders\nORDER BY order_id;\nBEGIN;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let data = stdout(&output);
        let messages = stderr(&output);

        // Results are data; prompts and status are messages.
        assert!(data.contains("order_id"), "{data}");
        assert!(data.contains("(3 rows)"), "{data}");
        assert!(
            !data.contains('\u{1b}'),
            "plain mode must emit no control sequences at all"
        );
        assert!(
            !messages.contains('\u{1b}'),
            "not on the message stream either"
        );
        assert!(
            data.is_ascii(),
            "and nothing outside ASCII: {:?}",
            data.chars().filter(|c| !c.is_ascii()).collect::<String>()
        );

        // A multi-line statement is accumulated and shown as a continuation.
        assert!(messages.contains("... >"), "{messages}");
        // The transaction state reaches the prompt, in words.
        assert!(messages.contains("[in transaction]"), "{messages}");
        assert!(messages.contains("Connected to"), "{messages}");
    }

    #[test]
    fn plain_mode_accepts_serializable_transaction_setup_and_recovers_after_rollback() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(
                b"BEGIN;\nSET TRANSACTION ISOLATION LEVEL SERIALIZABLE;\nSHOW transaction_isolation;\nROLLBACK;\nSELECT 907 AS rollback_witness;\n\\q\n",
            )
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        let data = stdout(&output);
        let messages = stderr(&output);
        assert_eq!(code(&output), 0, "{messages}");
        assert!(
            !messages.contains("25001"),
            "transaction setup failed: {messages}"
        );
        assert!(
            !messages.contains("25P02"),
            "session remained failed: {messages}"
        );
        assert!(messages.contains("[in transaction]"), "{messages}");
        assert!(
            data.lines().any(|line| line.trim() == "serializable"),
            "{data}"
        );
        assert!(data.contains("rollback_witness"), "{data}");
        assert!(data.lines().any(|line| line.trim() == "907"), "{data}");
    }

    #[test]
    fn plain_mode_defers_cold_completion_inside_a_transaction_and_retries_after_rollback() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let fixture = tempfile::tempdir().expect("private completion fixture state");
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .env(
                "IGNATIUS_CONFIG_DIR",
                fixture.path().join("config").as_path(),
            )
            .env("IGNATIUS_DATA_DIR", fixture.path().join("data").as_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(
                b"BEGIN;\n\\complete sel\nSET TRANSACTION ISOLATION LEVEL SERIALIZABLE;\nSHOW transaction_isolation;\nSELECT order_id FROM orders ORDER BY order_id;\nROLLBACK;\nSELECT * FROM ord\n\\complete\n\\use orders\n;\n\\q\n",
            )
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        let data = stdout(&output);
        let deferred = messages
            .find("Catalogue deferred until the shared session is idle. Run \\complete again when idle.")
            .expect("deferred first completion");
        assert!(
            !messages.contains(
                "Only SQL keywords are available because the schema snapshot is unavailable."
            ),
            "a transaction deferral must not look like a failed acquisition: {messages}"
        );
        let select = messages.find("SELECT").expect("printed SELECT candidate");
        let loaded = messages
            .find("Candidates come from one local schema snapshot.")
            .expect("loaded retry completion");
        assert!(
            deferred < select && select < loaded,
            "completion phases were reversed: {messages}"
        );
        assert_eq!(
            messages
                .matches("Loading schema snapshot for completion...")
                .count(),
            1,
            "only the post-rollback completion may load the catalogue: {messages}"
        );
        assert!(
            messages.contains("Candidates come from one local schema snapshot."),
            "the retry must eventually publish a named-object snapshot: {messages}"
        );
        assert!(messages.contains("orders"), "{messages}");
        assert!(messages.contains("Completion inserted"), "{messages}");
        assert!(
            data.lines().any(|line| line.trim() == "serializable"),
            "{data}"
        );
        assert!(data.contains("(3 rows)"), "{data}");
        assert!(!messages.contains("25001"), "SET was rejected: {messages}");
        assert!(
            !messages.contains("25P02"),
            "transaction remained failed: {messages}"
        );
        assert!(!messages.contains("Query error"), "{messages}");
        assert!(messages.is_ascii(), "{messages:?}");
        assert!(data.is_ascii(), "{data}");
    }

    #[test]
    fn plain_mode_completion_is_explicit_numbered_and_does_not_run_until_sql_is_finished() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"SELECT * FROM ord\n\\complete\n\\use orders\n;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        assert!(messages.contains("Completion for"), "{messages}");
        assert!(messages.contains("orders"), "{messages}");
        assert!(messages.contains("Completion inserted"), "{messages}");
        assert!(stdout(&output).contains("(3 rows)"), "{}", stdout(&output));
        assert!(!messages.contains('\u{1b}'), "{messages:?}");
        assert!(
            messages.is_ascii(),
            "plain completion must be ASCII: {messages:?}"
        );
    }

    #[test]
    fn plain_mode_keeps_ambiguous_same_named_relations_pending_for_number_choice() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let fixture = tempfile::tempdir().expect("private fixture state");
        let suffix: String = fixture
            .path()
            .file_name()
            .expect("fixture directory name")
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|character| character.to_ascii_lowercase())
            .collect();
        let first_schema = format!("a_choice_{suffix}");
        let second_schema = format!("b_choice_{suffix}");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {first_schema}; CREATE SCHEMA {second_schema}; \
                 CREATE TABLE {first_schema}.ignatius_choice (value text); \
                 CREATE TABLE {second_schema}.ignatius_choice (value text); \
                 INSERT INTO {first_schema}.ignatius_choice VALUES ('first'); \
                 INSERT INTO {second_schema}.ignatius_choice VALUES ('second');"
            ),
            format!("DROP SCHEMA {first_schema} CASCADE; DROP SCHEMA {second_schema} CASCADE;"),
        );
        let input = r"
SELECT value FROM ignatius_cho
\complete
\use ignatius_choice
\use 2
;
\q
";
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        assert!(
            messages.contains("More than one completion candidate has that name"),
            "{messages}"
        );
        assert!(
            messages.contains(&format!("1  ignatius_choice  table, schema {first_schema}")),
            "{messages}"
        );
        assert!(
            messages.contains(&format!(
                "2  ignatius_choice  table, schema {second_schema}"
            )),
            "{messages}"
        );
        assert_eq!(
            messages.matches("Completion inserted").count(),
            1,
            "{messages}"
        );
        assert!(!messages.contains("Query error"), "{messages}");
        assert!(
            stdout(&output).contains("second"),
            "number 2 must select the second printed relation: {}",
            stdout(&output)
        );
        assert!(messages.is_ascii(), "{messages:?}");
        assert!(stdout(&output).is_ascii(), "{}", stdout(&output));
    }

    #[test]
    fn plain_mode_qualified_case_columns_execute_for_both_folded_schema_table_pairs() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let fixture = tempfile::tempdir().expect("private fixture state");
        let suffix: String = fixture
            .path()
            .file_name()
            .expect("fixture directory name")
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|character| character.to_ascii_lowercase())
            .collect();
        let lower_schema = format!("t041_case_{suffix}");
        let upper_schema = format!("T041_CASE_{suffix}");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                r##"CREATE SCHEMA "{lower_schema}";
CREATE SCHEMA "{upper_schema}";
CREATE TABLE "{lower_schema}"."ChoiceTable" (marker text, lower_pred text);
CREATE TABLE "{upper_schema}".choicetable (marker text, upper_pred text);
INSERT INTO "{lower_schema}"."ChoiceTable" VALUES ('lower-marker', 'lower-filter');
INSERT INTO "{upper_schema}".choicetable VALUES ('upper-marker', 'upper-filter');"##
            ),
            format!(
                "DROP SCHEMA \"{lower_schema}\" CASCADE; DROP SCHEMA \"{upper_schema}\" CASCADE;"
            ),
        );
        let input = format!(
            r#"
SELECT marker FROM "{lower_schema}"."ChoiceTable" AS chosen WHERE chosen.lower_pre
\complete
\use lower_pred
 = 'lower-filter';
SELECT marker FROM "{upper_schema}".choicetable AS chosen WHERE chosen.upper_pre
\complete
\use upper_pred
 = 'upper-filter';
\q
"#
        );
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .env(
                "IGNATIUS_CONFIG_DIR",
                fixture.path().join("config").as_path(),
            )
            .env("IGNATIUS_DATA_DIR", fixture.path().join("data").as_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        assert_eq!(
            messages.matches("Completion inserted").count(),
            2,
            "{messages}"
        );
        assert!(
            messages.contains(&format!("schema {lower_schema}"))
                && messages.contains(&format!("schema {upper_schema}")),
            "the printed choices must retain both quoted schema identities: {messages}"
        );
        assert!(!messages.contains("Query error"), "{messages}");
        let data = stdout(&output);
        assert!(data.contains("lower-marker"), "{data}");
        assert!(data.contains("upper-marker"), "{data}");
        assert!(messages.is_ascii(), "{messages:?}");
        assert!(data.is_ascii(), "{data}");
    }

    #[test]
    fn plain_mode_ambiguous_relation_omits_wrong_column_and_requests_schema() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let fixture = tempfile::tempdir().expect("private fixture state");
        let suffix: String = fixture
            .path()
            .file_name()
            .expect("fixture directory name")
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|character| character.to_ascii_lowercase())
            .collect();
        let first_schema = format!("a_t042_{suffix}");
        let second_schema = format!("b_t042_{suffix}");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {first_schema}; CREATE SCHEMA {second_schema}; \
                 CREATE TABLE {first_schema}.duplicate_relation (marker text, id text, wrong_prefix text); \
                 CREATE TABLE {second_schema}.duplicate_relation (marker text, id text, right_prefix text); \
                 INSERT INTO {first_schema}.duplicate_relation VALUES ('wrong-marker', 'a-id', 'wrong-filter'); \
                 INSERT INTO {second_schema}.duplicate_relation VALUES ('right-marker', 'b-id', 'right-filter');"
            ),
            format!("DROP SCHEMA {first_schema} CASCADE; DROP SCHEMA {second_schema} CASCADE;"),
        );
        let input = format!(
            r#"
\complete sel
BEGIN;
SET LOCAL search_path = {second_schema}, {first_schema}, public;
SELECT marker FROM duplicate_relation AS d WHERE d.
\complete wrong
id IS NOT NULL;
SELECT marker FROM {second_schema}.duplicate_relation AS d WHERE d.right_pre
\complete
\use right_prefix
 = 'right-filter';
ROLLBACK;
\q
"#
        );
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .env(
                "IGNATIUS_CONFIG_DIR",
                fixture.path().join("config").as_path(),
            )
            .env("IGNATIUS_DATA_DIR", fixture.path().join("data").as_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        assert!(
            messages.contains("qualify duplicate_relation with its schema"),
            "{messages}"
        );
        assert!(!messages.contains("wrong_prefix"), "{messages}");
        assert!(!messages.contains("Query error"), "{messages}");
        assert!(messages.contains("Completion inserted"), "{messages}");
        let data = stdout(&output);
        assert_eq!(data.matches("right-marker").count(), 2, "{data}");
        assert!(messages.is_ascii(), "{messages:?}");
        assert!(data.is_ascii(), "{data}");
    }

    #[test]
    fn plain_mode_completion_tracks_idle_search_path_and_temporary_shadowing() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let state = tempfile::tempdir().expect("private completion fixture state");
        let suffix = state
            .path()
            .file_name()
            .expect("private fixture name")
            .to_string_lossy();
        let suffix: String = suffix
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|character| character.to_ascii_lowercase())
            .collect();
        let alpha = format!("scope_a_{suffix}");
        let zulu = format!("scope_z_{suffix}");
        let relation = format!("scope_choice_{suffix}");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {alpha}; CREATE SCHEMA {zulu}; \
                 CREATE TABLE {alpha}.{relation} (marker text, alpha_pick integer); \
                 CREATE TABLE {zulu}.{relation} (marker text, zulu_pick integer); \
                 INSERT INTO {alpha}.{relation} VALUES ('alpha-row', 10); \
                 INSERT INTO {zulu}.{relation} VALUES ('zulu-row', 20);"
            ),
            format!("DROP SCHEMA {alpha} CASCADE; DROP SCHEMA {zulu} CASCADE;"),
        );
        let sql = format!(
            r"SET search_path TO {zulu}, {alpha}, public;
SELECT marker FROM {relation} AS src WHERE src.zulu_
\complete
\use zulu_pick
 = 20;
SET search_path TO {alpha}, {zulu}, public;
SELECT marker FROM {relation} AS src WHERE src.alpha_
\complete
\use alpha_pick
 = 10;
BEGIN;
SET LOCAL search_path TO {zulu}, {alpha}, public;
SELECT marker FROM {relation} AS src WHERE src.
\complete
zulu_pick = 20;
ROLLBACK;
SELECT marker FROM {relation} AS src WHERE src.alpha_
\complete
\use alpha_pick
 = 10;
CREATE TEMP TABLE {relation} (marker text, temp_pick integer);
INSERT INTO {relation} VALUES ('temp-row', 30);
SELECT marker FROM {relation} AS src WHERE src.temp_
\complete
\use temp_pick
 = 30;
\q
"
        );
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .env("IGNATIUS_CONFIG_DIR", state.path().join("config"))
            .env("IGNATIUS_DATA_DIR", state.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn plain client");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(sql.as_bytes())
            .expect("write SQL");
        let output = child.wait_with_output().expect("plain completion output");
        let messages = stderr(&output);
        let data = stdout(&output);
        assert_eq!(code(&output), 0, "{messages}");
        assert!(!messages.contains("Query error"), "{messages}");
        assert!(
            messages.contains(&format!("qualify {relation} with its schema")),
            "{messages}"
        );
        assert_eq!(
            messages.matches("Completion inserted").count(),
            4,
            "{messages}"
        );
        assert_eq!(
            data.lines()
                .map(str::trim)
                .filter(|line| line.ends_with("-row"))
                .collect::<Vec<_>>(),
            ["zulu-row", "alpha-row", "zulu-row", "alpha-row", "temp-row"],
            "{data}"
        );
    }

    #[test]
    fn plain_mode_join_columns_qualify_on_and_merge_using_columns() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let fixture = tempfile::tempdir().expect("private join fixture state");
        let suffix: String = fixture
            .path()
            .file_name()
            .expect("fixture directory name")
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|character| character.to_ascii_lowercase())
            .collect();
        let schema = format!("t045_join_{suffix}");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema}; \
                 CREATE TABLE {schema}.left_item (shared_id integer, left_marker text); \
                 CREATE TABLE {schema}.right_item (shared_id integer, right_marker text); \
                 CREATE TABLE {schema}.using_left (shared_id integer, left_marker text); \
                 CREATE TABLE {schema}.using_right (shared_id integer, right_marker text); \
                 INSERT INTO {schema}.left_item VALUES (1, 'left-on-marker'); \
                 INSERT INTO {schema}.right_item VALUES (2, 'right-on-marker'); \
                 INSERT INTO {schema}.using_left VALUES (1, 'left-using-marker'); \
                 INSERT INTO {schema}.using_right VALUES (2, 'right-using-marker');"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let input = format!(
            r#"
SELECT l.left_marker FROM {schema}.left_item AS l JOIN {schema}.right_item AS r
  ON l.shared_id < r.shared_id WHERE sha
\complete
\use shared_id
\use 1
 = 1;
SELECT r.right_marker FROM {schema}.left_item AS l JOIN {schema}.right_item AS r
  ON l.shared_id < r.shared_id WHERE sha
\complete
\use 2
 = 2;
SELECT shared_id, right_marker FROM {schema}.using_left
  FULL JOIN {schema}.using_right USING (sh
\complete
\use shared_id
);
SELECT shared_id, right_marker FROM {schema}.using_left
  NATURAL FULL JOIN {schema}.using_right WHERE sha
\complete
\use shared_id
 = 2;
\q
"#
        );
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .env(
                "IGNATIUS_CONFIG_DIR",
                fixture.path().join("config").as_path(),
            )
            .env("IGNATIUS_DATA_DIR", fixture.path().join("data").as_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        let data = stdout(&output);
        assert!(
            messages.contains("Completion inserted: \"l\".\"shared_id\"")
                && messages.contains("Completion inserted: \"r\".\"shared_id\""),
            "JOIN ON choices must be explicitly qualified: {messages}"
        );
        assert!(
            messages.contains("More than one completion candidate has that name"),
            "bare shared_id must remain a numbered choice: {messages}"
        );
        assert!(
            messages.contains(
                "Completion for shared columns for USING. Showing 1 of 1 matching candidates (1 available)."
            ),
            "incomplete USING should expose only legal merged columns: {messages}"
        );
        assert_eq!(
            messages.matches("Completion inserted: shared_id").count(),
            2,
            "USING and NATURAL must both insert the bare merged name: {messages}"
        );
        assert!(!messages.contains("42702"), "{messages}");
        assert!(!messages.contains("Query error"), "{messages}");
        assert!(data.contains("left-on-marker"), "{data}");
        assert!(data.contains("right-on-marker"), "{data}");
        assert_eq!(
            data.lines()
                .filter(|line| line.contains('2') && line.contains("right-using-marker"))
                .count(),
            2,
            "both outer joins must return the unmatched right key and marker: {data}"
        );
        assert!(messages.is_ascii(), "{messages:?}");
        assert!(data.is_ascii(), "{data}");
    }

    #[test]
    fn plain_mode_formats_pending_sql_on_the_message_stream_without_running_until_finished() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"SELECT 1 AS one WHERE 1=1\n\\format\n;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let data = stdout(&output);
        let messages = stderr(&output);
        assert!(messages.contains("Formatted SQL buffer:"), "{messages}");
        assert!(messages.contains("WHERE 1 = 1"), "{messages}");
        assert!(data.contains("one"), "{data}");
        assert!(data.contains("(1 row)"), "{data}");
        assert!(!data.contains("Formatted SQL"), "{data}");
        assert!(!data.contains('\u{1b}'), "{data:?}");
        assert!(!messages.contains('\u{1b}'), "{messages:?}");
        assert!(messages.is_ascii(), "{messages:?}");
    }

    #[test]
    fn plain_mode_asks_before_writing_to_a_production_target() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", "--environment", "production", &uri])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        // An empty answer cancels, so nothing reaches the database.
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"DELETE FROM orders;\n\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        assert!(messages.contains("destroys data"), "{messages}");
        assert!(messages.contains("classified as production"), "{messages}");
        assert!(
            messages.contains("Cancelled. Nothing was sent."),
            "an empty answer must cancel: {messages}"
        );
    }

    #[test]
    fn plain_mode_cancels_a_running_statement_and_keeps_the_transcript_safe() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let marker = format!("ignatius-plain-cancel-{}", std::process::id());
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(format!("SELECT pg_sleep(120) /* {marker} */;\n\\q\n").as_bytes())
            .expect("write");

        wait_for_server_activity(&mut child, &uri, &marker);
        unsafe_free_interrupt(child.id());

        let output = child.wait_with_output().expect("wait");
        assert_eq!(
            output.status.code(),
            Some(0),
            "plain mode leaves after \\q: {}",
            stderr(&output)
        );

        let data = stdout(&output);
        let messages = stderr(&output);
        assert!(data.is_empty(), "a cancelled statement wrote data: {data}");
        assert!(messages.contains("Query cancelled by server"), "{messages}");
        assert!(messages.contains("SQLSTATE: 57014"), "{messages}");
        assert!(messages.contains("nothing was retried"), "{messages}");
        assert!(!data.contains('\u{1b}'), "data contains a control sequence");
        assert!(
            !messages.contains('\u{1b}'),
            "messages contain a control sequence"
        );
    }

    #[test]
    fn a_session_records_what_ran_and_never_records_a_credential() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let dir =
            std::env::temp_dir().join(format!("ignatius-history-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let session = |input: &str, extra: &[&str]| {
            let mut args = vec!["--plain"];
            args.extend_from_slice(extra);
            args.extend_from_slice(&["connect", &uri]);
            let mut child = binary()
                .env("IGNATIUS_DATA_DIR", &dir)
                .args(&args)
                .env("TERM", "dumb")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn");
            child
                .stdin
                .as_mut()
                .expect("stdin")
                .write_all(input.as_bytes())
                .expect("write");
            child.wait_with_output().expect("wait")
        };

        let output = session("SELECT 1 AS recorded;\n\\q\n", &[]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        // A statement that mentions a credential is refused, and the session is
        // told why rather than left to wonder where it went.
        let output = session("SELECT 'nothing' AS password_probe;\n\\q\n", &[]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(
            stderr(&output).contains("mentions a credential"),
            "{}",
            stderr(&output)
        );

        // And a session told not to record does not.
        let output = session("SELECT 2 AS not_recorded;\n\\q\n", &["--no-history"]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(
            stderr(&output).contains("not being recorded"),
            "a session that keeps no record says so: {}",
            stderr(&output)
        );

        let listing = binary()
            .env("IGNATIUS_DATA_DIR", &dir)
            .args(["history", "list"])
            .output()
            .expect("run");
        let text = stdout(&listing);
        assert!(text.contains("SELECT 1 AS recorded"), "{text}");
        assert!(
            !text.contains("AS password"),
            "a statement mentioning a credential reached the file: {text}"
        );
        assert!(
            !text.contains("not_recorded"),
            "a paused session wrote to the file: {text}"
        );

        // The file itself is the owner's alone.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.join("history.jsonl");
            let mode = std::fs::metadata(&file)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "{}", file.display());
        }
    }

    #[test]
    fn plain_mode_preserves_failed_transaction_recovery_in_the_transcript() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"BEGIN;\nSELECT * FROM definitely_not_a_table;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(
            code(&output),
            0,
            "plain mode leaves after \\q: {}",
            stderr(&output)
        );

        let data = stdout(&output);
        let messages = stderr(&output);
        // Table formatting may report a no-row statement summary on stdout;
        // the diagnostic itself must remain on the message stream.
        assert!(
            !data.contains("Query error"),
            "diagnostic leaked to stdout: {data}"
        );
        assert!(!data.contains("42P01"), "SQLSTATE leaked to stdout: {data}");
        for expected in [
            "[in transaction]",
            "Query error",
            "SQLSTATE: 42P01",
            "Likely cause:",
            "Next:",
            "[transaction failed]",
            "ROLLBACK ends it",
        ] {
            assert!(
                messages.contains(expected),
                "{expected} missing from {messages}"
            );
        }
        assert!(!data.contains('\u{1b}'), "data contains a control sequence");
        assert!(
            !messages.contains('\u{1b}'),
            "messages contain a control sequence"
        );
    }

    #[test]
    fn connect_check_reports_stages_and_succeeds_against_a_live_server() {
        let uri = uri_or_skip!();
        let output = binary()
            .args(["connect", "--check", &uri])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stdout(&output));
        let report = stdout(&output);
        for stage in ["target", "address resolution", "tcp", "postgres", "session"] {
            assert!(report.contains(stage), "{stage} missing from {report}");
        }
        assert!(report.contains("Summary:"));
    }

    fn sanitize_live_uri(uri: &str) -> String {
        if uri.contains(":ignatius_test_password_do_not_use@") {
            uri.replace(
                ":ignatius_test_password_do_not_use@",
                ":not-a-real-password-disposable-container@",
            )
        } else {
            uri.to_owned()
        }
    }

    #[test]
    fn plain_mode_live_tls_verify_full_reports_cipher_and_runs_query() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = match std::env::var("IGNATIUS_TEST_PG_TLS_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_TLS_URI is not set");
                return;
            }
        };
        let tls_uri = live_tls::verifying_the_certificate(&sanitize_live_uri(&uri));

        let mut child = binary()
            .args(["--plain", "connect", &tls_uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn plain tls client");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"SELECT current_database(), current_user;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let data = stdout(&output);
        let messages = stderr(&output);

        assert!(data.contains("ignatius_demo"), "database in data: {data}");
        assert!(data.contains("ignatius_test"), "user in data: {data}");
        assert!(
            messages.contains("sslmode=verify-full"),
            "verify-full in messages: {messages}"
        );
        assert!(
            messages.contains("TLS")
                && (messages.contains("TLS_AES")
                    || messages.contains("using")
                    || messages.contains("cipher")),
            "cipher or protocol in messages: {messages}"
        );
        assert!(
            !data.contains('\u{1b}'),
            "data contains control sequence: {data}"
        );
        assert!(
            !messages.contains('\u{1b}'),
            "messages contain control sequence: {messages}"
        );
    }

    #[test]
    fn plain_mode_live_production_write_guard_refuses_unconfirmed_delete() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let uri = sanitize_live_uri(&uri);
        let dir = std::env::temp_dir().join(format!("ignatius-prod-guard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create dir");

        let (_, rest) = uri.split_once("://").expect("a URI");
        let (userinfo, host_and_db) = rest.split_once('@').expect("userinfo");
        let (user, password) = userinfo.split_once(':').expect("a password");
        let (host_port, database) = host_and_db.split_once('/').expect("a database");
        let (host, port) = host_port.split_once(':').expect("a port");
        let database = database.split_once('?').map_or(database, |(db, _)| db);

        std::fs::write(
            dir.join("config.toml"),
            format!(
                "[profiles.prod_sim]\nhost = \"{host}\"\nport = {port}\n\
                 dbname = \"{database}\"\nuser = \"{user}\"\nenvironment = \"production\"\n"
            ),
        )
        .expect("write config");

        let mut child = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &dir)
            .env("IGNATIUS_DATA_DIR", dir.join("data"))
            .env("PGPASSWORD", password)
            .env("TERM", "dumb")
            .args(["--plain", "connect", "--profile", "prod_sim"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn plain production client");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"DELETE FROM orders;\nno\nSELECT count(*) FROM orders;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let data = stdout(&output);
        let messages = stderr(&output);

        assert!(
            messages.contains("Connected to") && messages.contains("PROD"),
            "connected to PROD banner: {messages}"
        );
        assert!(
            messages.contains("Cancelled. Nothing was sent."),
            "cancelled message: {messages}"
        );
        assert!(
            data.contains("3") || data.contains("5"),
            "orders count unchanged in stdout: {data}"
        );
        assert!(
            !data.contains('\u{1b}'),
            "data contains control sequence: {data}"
        );
        assert!(
            !messages.contains('\u{1b}'),
            "messages contain control sequence: {messages}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn plain_mode_live_syntax_error_recovers_and_runs_next_statement() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let uri = sanitize_live_uri(&uri);

        let mut child = binary()
            .args(["--plain", "connect", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn plain syntax recovery client");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"SELEC broken;\nSELECT 42 AS answer;\n\\q\n")
            .expect("write");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(
            code(&output),
            0,
            "plain REPL exits 0 after syntax error recovery and \\q: {}",
            stderr(&output)
        );

        let data = stdout(&output);
        let messages = stderr(&output);

        assert!(messages.contains("42601"), "SQLSTATE 42601 in {messages}");
        assert!(
            messages.contains("line 1, column 1"),
            "line 1, column 1 in {messages}"
        );
        assert!(data.contains("42"), "42 answer in stdout: {data}");
        assert!(
            !data.contains('\u{1b}'),
            "data contains control sequence: {data}"
        );
        assert!(
            !messages.contains('\u{1b}'),
            "messages contain control sequence: {messages}"
        );
    }

    #[test]
    fn plain_mode_runs_trailing_unterminated_statement_at_eof_and_skips_comments() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();

        let run_pipe = |input: &[u8]| {
            let mut child = binary()
                .args(["--plain", "connect", &uri])
                .env("TERM", "dumb")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn plain client");
            child
                .stdin
                .as_mut()
                .expect("stdin")
                .write_all(input)
                .expect("write stdin");
            child.wait_with_output().expect("wait")
        };

        // No trailing semicolon and no trailing newline.
        let output = run_pipe(b"SELECT 77 AS trailing_answer");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(stdout(&output).contains("77"), "{}", stdout(&output));

        // First statement terminated, second without semicolon.
        let output = run_pipe(b"SELECT 11 AS first_row;\nSELECT 22 AS second_row\n");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let data = stdout(&output);
        assert!(data.contains("11") && data.contains("22"), "{data}");

        // Trailing whitespace and closed comments are skipped.
        let output = run_pipe(b"SELECT 33 AS only_row;\n-- trailing note\n/* block */\n");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let data = stdout(&output);
        assert!(data.contains("33"), "{data}");
        assert_eq!(data.matches("(1 row)").count(), 1, "{data}");

        // A statement after \q is never run.
        let output = run_pipe(b"SELECT 44 AS before_quit;\n\\q\nSELECT 55 AS after_quit");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let data = stdout(&output);
        assert!(data.contains("44") && !data.contains("55"), "{data}");

        // Unclosed quote/dollar-quote/comment at EOF fails with Query exit code (7).
        for bad in [
            &b"SELECT 'unclosed"[..],
            &b"SELECT $$unclosed"[..],
            &b"/* unclosed"[..],
        ] {
            let output = run_pipe(bad);
            assert_eq!(
                code(&output),
                7,
                "expected exit 7 for {bad:?}: {}",
                stderr(&output)
            );
            assert!(
                stderr(&output).contains("unclosed"),
                "expected clear message for {bad:?}: {}",
                stderr(&output)
            );
        }

        // Invalid UTF-8 on stdin fails with Internal exit code (70).
        let output = run_pipe(b"\xff\n");
        assert_eq!(code(&output), 70, "{}", stderr(&output));
        assert!(
            stderr(&output).contains("could not read input"),
            "{}",
            stderr(&output)
        );
    }

    #[test]
    fn plain_mode_guards_trailing_production_write_at_eof() {
        use std::io::Write;
        use std::process::Stdio;

        let uri = uri_or_skip!();
        let mut child = binary()
            .args(["--plain", "connect", "--environment", "production", &uri])
            .env("TERM", "dumb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn plain production client");

        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"DELETE FROM orders")
            .expect("write stdin");

        let output = child.wait_with_output().expect("wait");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let messages = stderr(&output);
        assert!(messages.contains("destroys data"), "{messages}");
        assert!(
            messages.contains("Cancelled. Nothing was sent."),
            "{messages}"
        );
    }

    #[test]
    fn diagram_subcommand_exports_mermaid_dot_svg_and_ascii_against_live_postgres() {
        let uri = uri_or_skip!();

        // 1. Export mermaid diagram to stdout
        let output = binary()
            .arg("diagram")
            .arg(&uri)
            .arg("--schema")
            .arg("public")
            .arg("--format")
            .arg("mermaid")
            .output()
            .expect("run ignatius diagram mermaid");

        assert_eq!(
            code(&output),
            0,
            "diagram mermaid exits zero: {}",
            stderr(&output)
        );
        let mermaid_out = stdout(&output);
        assert!(
            mermaid_out.starts_with("erDiagram\n"),
            "stdout starts with erDiagram\\n: {mermaid_out}"
        );
        assert!(
            mermaid_out.contains("public.orders"),
            "stdout contains public.orders: {mermaid_out}"
        );

        // 2. Export svg diagram to a temporary file
        let temp_svg = temp_config_dir().join(format!("test_diagram_{}.svg", std::process::id()));
        let _ = std::fs::remove_file(&temp_svg);

        let output_svg = binary()
            .arg("diagram")
            .arg(&uri)
            .arg("--schema")
            .arg("public")
            .arg("--format")
            .arg("svg")
            .arg("--output")
            .arg(&temp_svg)
            .output()
            .expect("run ignatius diagram svg");

        assert_eq!(
            code(&output_svg),
            0,
            "diagram svg exits zero: {}",
            stderr(&output_svg)
        );
        assert!(temp_svg.exists(), "SVG output file was created");
        let svg_content = std::fs::read_to_string(&temp_svg).expect("read svg content");
        assert!(
            svg_content.starts_with("<svg"),
            "SVG file starts with <svg: {svg_content}"
        );
        let svg_err = stderr(&output_svg);
        assert!(
            svg_err.contains("Wrote SVG diagram"),
            "stderr reports wrote svg diagram: {svg_err}"
        );

        let _ = std::fs::remove_file(&temp_svg);
    }

    #[test]
    fn diagram_subcommand_refuses_existing_output_file_without_force() {
        let uri = uri_or_skip!();

        let temp_file = temp_config_dir().join(format!(
            "test_diagram_refuse_{}.mermaid",
            std::process::id()
        ));
        std::fs::write(&temp_file, "preserved original content").expect("write original file");

        let output = binary()
            .arg("diagram")
            .arg(&uri)
            .arg("--schema")
            .arg("public")
            .arg("--format")
            .arg("mermaid")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius diagram refuse without force");

        assert_ne!(
            code(&output),
            0,
            "diagram without --force must exit non-zero when output file exists"
        );
        let content = std::fs::read_to_string(&temp_file).expect("read preserved file");
        assert_eq!(
            content, "preserved original content",
            "existing file content must be left untouched"
        );

        let _ = std::fs::remove_file(&temp_file);
    }

    #[test]
    fn ddl_subcommand_exports_object_and_schema_ddl_with_optional_drop_headers() {
        let uri = uri_or_skip!();

        // 1. Export single table DDL with drop header to stdout
        let output = binary()
            .arg("ddl")
            .arg(&uri)
            .arg("public.orders")
            .arg("--drop")
            .output()
            .expect("run ignatius ddl public.orders --drop");

        assert_eq!(
            code(&output),
            0,
            "ddl public.orders exits zero: {}",
            stderr(&output)
        );
        let sql_out = stdout(&output);
        assert!(
            sql_out.contains("DROP TABLE IF EXISTS \"public\".\"orders\" CASCADE;"),
            "stdout contains drop table statement: {sql_out}"
        );
        assert!(
            sql_out.contains("CREATE TABLE \"public\".\"orders\""),
            "stdout contains create table statement: {sql_out}"
        );

        // 2. Export entire public schema DDL to a file
        let temp_ddl = temp_config_dir().join(format!("test_ddl_{}.sql", std::process::id()));
        let _ = std::fs::remove_file(&temp_ddl);

        let output_file = binary()
            .arg("ddl")
            .arg(&uri)
            .arg("--schema")
            .arg("public")
            .arg("--output")
            .arg(&temp_ddl)
            .output()
            .expect("run ignatius ddl schema output");

        assert_eq!(
            code(&output_file),
            0,
            "ddl schema output exits zero: {}",
            stderr(&output_file)
        );
        assert!(temp_ddl.exists(), "DDL output file was created");
        let ddl_content = std::fs::read_to_string(&temp_ddl).expect("read ddl content");
        assert!(
            ddl_content.contains("CREATE TABLE \"public\".\"orders\""),
            "DDL contains create table orders: {ddl_content}"
        );
        assert!(
            ddl_content.contains("CREATE OR REPLACE VIEW \"public\".\"recent_orders\""),
            "DDL contains create or replace view recent_orders: {ddl_content}"
        );
        let ddl_err = stderr(&output_file);
        assert!(
            ddl_err.contains("Wrote DDL"),
            "stderr reports wrote DDL: {ddl_err}"
        );

        let _ = std::fs::remove_file(&temp_ddl);
    }

    #[test]
    fn ddl_subcommand_refuses_existing_output_file_without_force() {
        let uri = uri_or_skip!();

        let temp_file =
            temp_config_dir().join(format!("test_ddl_refuse_{}.sql", std::process::id()));
        std::fs::write(&temp_file, "preserved ddl content").expect("write original file");

        let output = binary()
            .arg("ddl")
            .arg(&uri)
            .arg("orders")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius ddl refuse without force");

        assert_ne!(
            code(&output),
            0,
            "ddl without --force must exit non-zero when output file exists"
        );
        let content = std::fs::read_to_string(&temp_file).expect("read preserved file");
        assert_eq!(
            content, "preserved ddl content",
            "existing file content must be left untouched"
        );

        let _ = std::fs::remove_file(&temp_file);
    }

    #[test]
    fn activity_subcommand_renders_backends_locks_and_json_and_protects_existing_files() {
        let uri = uri_or_skip!();

        // 1. Run ignatius activity <uri> (default table format)
        let output = binary()
            .arg("activity")
            .arg(&uri)
            .output()
            .expect("run ignatius activity");

        assert_eq!(code(&output), 0, "activity exits zero: {}", stderr(&output));
        let out = stdout(&output);
        assert!(
            out.contains("Database:"),
            "stdout contains Database header: {out}"
        );
        assert!(
            out.contains("Cache Hit:"),
            "stdout contains Cache Hit: {out}"
        );
        assert!(out.contains("PID"), "stdout contains PID column: {out}");
        assert!(out.contains("STATE"), "stdout contains STATE column: {out}");

        // 2. Run ignatius activity <uri> --locks
        let locks_output = binary()
            .arg("activity")
            .arg(&uri)
            .arg("--locks")
            .output()
            .expect("run ignatius activity --locks");

        assert_eq!(
            code(&locks_output),
            0,
            "activity --locks exits zero: {}",
            stderr(&locks_output)
        );

        // 3. Run ignatius activity <uri> --format json --output <path>
        let temp_file =
            temp_config_dir().join(format!("test_activity_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&temp_file);

        let json_output = binary()
            .arg("activity")
            .arg(&uri)
            .arg("--format")
            .arg("json")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius activity --format json --output");

        assert_eq!(
            code(&json_output),
            0,
            "activity json output exits zero: {}",
            stderr(&json_output)
        );
        assert!(temp_file.exists(), "activity JSON output file created");
        let json_content = std::fs::read_to_string(&temp_file).expect("read activity JSON file");
        assert!(
            json_content.contains("\"active_connections\""),
            "JSON contains active_connections: {json_content}"
        );
        assert!(
            json_content.contains("\"backends\""),
            "JSON contains backends: {json_content}"
        );

        // 4. Verify running ignatius activity <uri> --output <same_path> without --force exits non-zero and preserves file
        let conflict_output = binary()
            .arg("activity")
            .arg(&uri)
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius activity conflict");

        assert_ne!(
            code(&conflict_output),
            0,
            "activity without --force must exit non-zero when output file exists"
        );
        let preserved_content = std::fs::read_to_string(&temp_file).expect("read preserved file");
        assert_eq!(
            preserved_content, json_content,
            "existing file content must be preserved untouched"
        );

        let _ = std::fs::remove_file(&temp_file);
    }

    #[test]
    fn audit_subcommand_exports_roles_rls_and_grants_and_protects_existing_files() {
        let uri = uri_or_skip!();

        // 1. Run ignatius audit <uri> (default all-sections table format)
        let output = binary()
            .arg("audit")
            .arg(&uri)
            .output()
            .expect("run ignatius audit");

        assert_eq!(code(&output), 0, "audit exits zero: {}", stderr(&output));
        let out = stdout(&output);
        assert!(out.contains("Roles:"), "stdout contains Roles: {out}");
        assert!(
            out.contains("RLS POSTURE"),
            "stdout contains RLS POSTURE: {out}"
        );
        assert!(
            out.contains("PRIVILEGES"),
            "stdout contains PRIVILEGES: {out}"
        );

        // 2. Run ignatius audit <uri> --section rls --schema public
        let rls_output = binary()
            .arg("audit")
            .arg(&uri)
            .arg("--section")
            .arg("rls")
            .arg("--schema")
            .arg("public")
            .output()
            .expect("run ignatius audit --section rls --schema public");

        assert_eq!(
            code(&rls_output),
            0,
            "audit --section rls exits zero: {}",
            stderr(&rls_output)
        );

        // 3. Run ignatius audit <uri> --format json --output <path>
        let temp_file = temp_config_dir().join(format!("test_audit_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&temp_file);

        let json_output = binary()
            .arg("audit")
            .arg(&uri)
            .arg("--format")
            .arg("json")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius audit --format json --output");

        assert_eq!(
            code(&json_output),
            0,
            "audit json output exits zero: {}",
            stderr(&json_output)
        );
        assert!(temp_file.exists(), "audit JSON output file created");
        let json_content = std::fs::read_to_string(&temp_file).expect("read audit JSON file");
        assert!(
            json_content.contains("\"roles\""),
            "JSON contains roles: {json_content}"
        );
        assert!(
            json_content.contains("\"tables\""),
            "JSON contains tables: {json_content}"
        );
        assert!(
            json_content.contains("\"grants\""),
            "JSON contains grants: {json_content}"
        );

        // 4. Verify running ignatius audit <uri> --output <same_path> without --force exits non-zero and preserves file
        let conflict_output = binary()
            .arg("audit")
            .arg(&uri)
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius audit conflict");

        assert_ne!(
            code(&conflict_output),
            0,
            "audit without --force must exit non-zero when output file exists"
        );
        let preserved_content = std::fs::read_to_string(&temp_file).expect("read preserved file");
        assert_eq!(
            preserved_content, json_content,
            "existing file content must be preserved untouched"
        );

        let _ = std::fs::remove_file(&temp_file);
    }

    #[test]
    fn diff_subcommand_compares_schemas_generates_sql_and_protects_existing_files() {
        let uri = uri_or_skip!();

        // The identical-schema check needs a schema nothing else mutates. Using
        // `public` made this test race the INSERT contract probe, which lives in
        // the same disposable database and runs in parallel.
        let setup = binary()
            .args([
                "query",
                &uri,
                "-c",
                "CREATE SCHEMA IF NOT EXISTS diff_identical",
            ])
            .output()
            .expect("create identical-diff schema");
        assert_eq!(code(&setup), 0, "{}", stderr(&setup));

        // 1. Run ignatius diff <uri> --source-schema diff_identical --target-schema diff_identical
        let output = binary()
            .arg("diff")
            .arg(&uri)
            .arg("--source-schema")
            .arg("diff_identical")
            .arg("--target-schema")
            .arg("diff_identical")
            .output()
            .expect("run ignatius diff identical");

        assert_eq!(code(&output), 0, "diff exits zero: {}", stderr(&output));
        let out = stdout(&output);
        assert!(
            out.contains("No differences in tables, columns, constraints, indexes and sequences.")
                && out.contains("Not compared: "),
            "no difference is claimed only for what was compared: {out}"
        );

        // 2. Run ignatius diff <uri> --source-schema public --target-schema reporting --format tree
        let tree_output = binary()
            .arg("diff")
            .arg(&uri)
            .arg("--source-schema")
            .arg("public")
            .arg("--target-schema")
            .arg("reporting")
            .arg("--format")
            .arg("tree")
            .output()
            .expect("run ignatius diff --format tree");

        assert_eq!(
            code(&tree_output),
            0,
            "diff --format tree exits zero: {}",
            stderr(&tree_output)
        );
        let tree_out = stdout(&tree_output);
        assert!(
            tree_out.contains("Schema Diff: public -> reporting"),
            "stdout contains tree header: {tree_out}"
        );

        // 3. Run ignatius diff <uri> --source-schema public --target-schema reporting --format json --output <path>
        let temp_file = temp_config_dir().join(format!("test_diff_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&temp_file);

        let json_output = binary()
            .arg("diff")
            .arg(&uri)
            .arg("--source-schema")
            .arg("public")
            .arg("--target-schema")
            .arg("reporting")
            .arg("--format")
            .arg("json")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius diff --format json --output");

        assert_eq!(
            code(&json_output),
            0,
            "diff json output exits zero: {}",
            stderr(&json_output)
        );
        assert!(temp_file.exists(), "diff JSON output file created");
        let json_content = std::fs::read_to_string(&temp_file).expect("read diff JSON file");
        assert!(
            json_content.contains("\"schema_version\": 1"),
            "JSON contains schema_version: {json_content}"
        );
        assert!(
            json_content.contains("\"source_schema\": \"public\""),
            "JSON contains source_schema: {json_content}"
        );

        // 4. Verify running ignatius diff <uri> without --force exits non-zero and preserves file
        let conflict_output = binary()
            .arg("diff")
            .arg(&uri)
            .arg("--source-schema")
            .arg("public")
            .arg("--target-schema")
            .arg("reporting")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius diff conflict");

        assert_ne!(
            code(&conflict_output),
            0,
            "diff without --force must exit non-zero when output file exists"
        );
        let preserved_content = std::fs::read_to_string(&temp_file).expect("read preserved file");
        assert_eq!(
            preserved_content, json_content,
            "existing file content must be preserved untouched"
        );

        let _ = std::fs::remove_file(&temp_file);

        // 5. Verify error when neither target2 nor target_schema is provided
        let missing_args_output = binary()
            .arg("diff")
            .arg(&uri)
            .output()
            .expect("run ignatius diff without target2 or target_schema");

        assert_ne!(
            code(&missing_args_output),
            0,
            "diff without target schema or target2 must fail"
        );
        assert!(
            stderr(&missing_args_output).contains("missing target schema"),
            "stderr explains missing target schema: {}",
            stderr(&missing_args_output)
        );
    }

    #[test]
    fn a_tsv_import_says_when_it_skips_the_first_line() {
        let uri = uri_or_skip!();
        let directory = tempfile::tempdir().expect("temp dir");
        let file = directory.path().join("orders.tsv");
        let row = "990001\t1\t1.00\tZAR\tsynthetic\t2026-01-01 00:00:00+00\n";
        let header = "order_id\tcustomer_id\ttotal\tcurrency\tnote\tcreated_at\n";
        let import = |contents: &str, no_header: bool| {
            std::fs::write(&file, contents).expect("source");
            let mut command = binary();
            command
                .args(["import", &uri, "--table", "orders", "--format", "tsv"])
                .arg("--file")
                .arg(&file)
                .arg("--dry-run");
            if no_header {
                command.arg("--no-header");
            }
            command.output().expect("run")
        };

        let skipped = import(&format!("{header}{row}"), false);
        assert_eq!(code(&skipped), 0, "{}", stderr(&skipped));
        assert!(stdout(&skipped).contains("verified 1 rows"));
        assert!(stderr(&skipped).contains("skipped as a header"));

        let kept = import(row, true);
        assert_eq!(code(&kept), 0, "{}", stderr(&kept));
        assert!(stdout(&kept).contains("verified 1 rows"));
        assert!(!stderr(&kept).contains("header"));
    }

    #[test]
    fn import_export_backup_restore_subcommands_contract() {
        let uri = uri_or_skip!();

        // 1. Export query to CSV on stdout
        let export_output = binary()
            .arg("export")
            .arg(&uri)
            .arg("SELECT 1 AS num, 'hello' AS greeting")
            .arg("--format")
            .arg("csv")
            .output()
            .expect("run ignatius export");

        assert_eq!(
            code(&export_output),
            0,
            "export exits zero: {}",
            stderr(&export_output)
        );
        let export_out = stdout(&export_output);
        assert!(
            export_out.contains("num,greeting"),
            "export stdout contains CSV header: {export_out}"
        );
        assert!(
            export_out.contains("1,hello"),
            "export stdout contains CSV row: {export_out}"
        );

        // 2. Export query to file with output overwrite protection
        let temp_file = temp_config_dir().join(format!("test_export_{}.csv", std::process::id()));
        let _ = std::fs::remove_file(&temp_file);

        let export_file_output = binary()
            .arg("export")
            .arg(&uri)
            .arg("SELECT 42 AS answer")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius export --output");

        assert_eq!(
            code(&export_file_output),
            0,
            "export to file exits zero: {}",
            stderr(&export_file_output)
        );
        assert!(temp_file.exists(), "export file created");
        let content = std::fs::read_to_string(&temp_file).expect("read exported file");
        assert!(
            content.contains("answer"),
            "file content contains answer: {content}"
        );
        assert!(
            content.contains("42"),
            "file content contains 42: {content}"
        );

        // Export without --force refuses to overwrite
        let conflict_output = binary()
            .arg("export")
            .arg(&uri)
            .arg("SELECT 99 AS answer")
            .arg("--output")
            .arg(&temp_file)
            .output()
            .expect("run ignatius export conflict");

        assert_ne!(
            code(&conflict_output),
            0,
            "export without --force must fail on existing file"
        );
        let preserved = std::fs::read_to_string(&temp_file).expect("read preserved file");
        assert_eq!(preserved, content, "file preserved untouched");
        let _ = std::fs::remove_file(&temp_file);

        // 3. Backup with --dry-run prints command and redacted env
        let dump_file = temp_config_dir().join(format!("test_backup_{}.dump", std::process::id()));
        let backup_output = binary()
            .arg("backup")
            .arg(&uri)
            .arg("--output")
            .arg(&dump_file)
            .arg("--dry-run")
            .output()
            .expect("run ignatius backup --dry-run");

        assert_eq!(
            code(&backup_output),
            0,
            "backup --dry-run exits zero: {}",
            stderr(&backup_output)
        );
        let backup_out = stdout(&backup_output);
        assert!(
            backup_out.contains("Command: pg_dump"),
            "stdout contains pg_dump: {backup_out}"
        );
        assert!(
            backup_out.contains("-F c"),
            "stdout contains format custom: {backup_out}"
        );

        // 4. Restore with --dry-run prints command and redacted env
        let restore_output = binary()
            .arg("restore")
            .arg(&uri)
            .arg("--input")
            .arg(&dump_file)
            .arg("--dry-run")
            .output()
            .expect("run ignatius restore --dry-run");

        assert_eq!(
            code(&restore_output),
            0,
            "restore --dry-run exits zero: {}",
            stderr(&restore_output)
        );
        let restore_out = stdout(&restore_output);
        assert!(
            restore_out.contains("Command: pg_restore"),
            "stdout contains pg_restore: {restore_out}"
        );
    }

    #[test]
    fn routine_runner_and_profiler_cli_subcommands() {
        // 1. Validate help outputs without requiring live database
        let run_help = binary()
            .args(["run-routine", "--help"])
            .output()
            .expect("run ignatius run-routine --help");
        assert_eq!(code(&run_help), 0);
        let run_help_str = stdout(&run_help);
        assert!(run_help_str.contains("--param"));
        assert!(run_help_str.contains("--rollback"));
        assert!(run_help_str.contains("--confirm-production"));
        assert!(run_help_str.contains("--format"));

        let profile_help = binary()
            .args(["profile-routine", "--help"])
            .output()
            .expect("run ignatius profile-routine --help");
        assert_eq!(code(&profile_help), 0);
        let profile_help_str = stdout(&profile_help);
        assert!(profile_help_str.contains("--format"));
        assert!(profile_help_str.contains("--output"));
        assert!(profile_help_str.contains("--force"));

        // 2. Test live routine execution and profiling against PostgreSQL container
        let uri = uri_or_skip!();

        // Setup test function
        let setup = binary()
            .args([
                "query",
                &uri,
                "-c",
                "CREATE OR REPLACE FUNCTION public.ignatius_test_add(a integer, b integer) \
                 RETURNS integer AS $$ BEGIN RETURN a + b; END; $$ LANGUAGE plpgsql;",
            ])
            .output()
            .expect("create test function");
        assert_eq!(
            code(&setup),
            0,
            "create function failed: {}",
            stderr(&setup)
        );

        // Execute via run-routine with JSON format
        let run_json = binary()
            .args([
                "run-routine",
                &uri,
                "public.ignatius_test_add",
                "-a",
                "a=17",
                "-a",
                "b=25",
                "--format",
                "json",
            ])
            .output()
            .expect("run-routine json");
        assert_eq!(
            code(&run_json),
            0,
            "run-routine json failed: {}",
            stderr(&run_json)
        );
        let run_json_str = stdout(&run_json);
        assert!(run_json_str.contains("\"success\": true"));
        assert!(run_json_str.contains("\"42\""));

        // Execute via run-routine with tabular format
        let run_table = binary()
            .args([
                "run-routine",
                &uri,
                "public.ignatius_test_add",
                "-a",
                "a=5",
                "-a",
                "b=7",
                "--format",
                "table",
            ])
            .output()
            .expect("run-routine table");
        assert_eq!(
            code(&run_table),
            0,
            "run-routine table failed: {}",
            stderr(&run_table)
        );
        let run_table_str = stdout(&run_table);
        assert!(run_table_str.contains("ignatius_test_add"));
        assert!(run_table_str.contains("12"));

        // Profile routine
        let profile_table = binary()
            .args([
                "profile-routine",
                &uri,
                "public.ignatius_test_add",
                "--format",
                "table",
            ])
            .output()
            .expect("profile-routine table");
        assert_eq!(
            code(&profile_table),
            0,
            "profile-routine table failed: {}",
            stderr(&profile_table)
        );
        let profile_table_str = stdout(&profile_table);
        assert!(profile_table_str.contains("ignatius_test_add"));

        // Cleanup test function
        let cleanup = binary()
            .args([
                "query",
                &uri,
                "-c",
                "DROP FUNCTION public.ignatius_test_add(integer, integer);",
            ])
            .output()
            .expect("drop test function");
        assert_eq!(
            code(&cleanup),
            0,
            "drop function failed: {}",
            stderr(&cleanup)
        );
    }

    #[test]
    fn run_routine_tells_null_an_empty_text_and_the_text_null_apart() {
        struct DropSchema<'a>(&'a str, String);
        impl Drop for DropSchema<'_> {
            fn drop(&mut self) {
                let drop_schema = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.1);
                let _ = binary()
                    .args(["query", self.0, "-c", &drop_schema])
                    .output();
            }
        }

        let uri = uri_or_skip!();
        let schema = format!("routine_null_{}", std::process::id());
        let _cleanup = DropSchema(&uri, schema.clone());
        let setup = binary()
            .args([
                "query",
                &uri,
                "-c",
                &format!(
                    "CREATE SCHEMA {schema};
                     CREATE FUNCTION {schema}.three() RETURNS TABLE (a text, b text, c text)
                         LANGUAGE sql AS $$ VALUES (NULL, '', 'NULL'), ('NULL', NULL, '') $$;"
                ),
            ])
            .output()
            .expect("create the function");
        assert_eq!(code(&setup), 0, "{}", stderr(&setup));

        let run = |format: &str| {
            let output = binary()
                .args([
                    "run-routine",
                    &uri,
                    &format!("{schema}.three"),
                    "--format",
                    format,
                ])
                .output()
                .expect("run-routine");
            assert_eq!(code(&output), 0, "{format}: {}", stderr(&output));
            stdout(&output)
        };
        let table = run("table");
        assert!(
            table.contains("\n[null] |  | NULL\nNULL | [null] | \n(2 rows)\n"),
            "{table}"
        );
        let json: serde_json::Value = serde_json::from_str(&run("json")).expect("valid JSON");
        assert_eq!(
            json["rows"],
            serde_json::json!([[null, "", "NULL"], ["NULL", null, ""]])
        );
    }

    #[test]
    fn routine_tables_escape_what_the_server_sends_and_the_json_keeps_it() {
        struct DropSchema<'a>(&'a str, String);
        impl Drop for DropSchema<'_> {
            fn drop(&mut self) {
                let drop_schema = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.1);
                let _ = binary()
                    .args(["query", self.0, "-c", &drop_schema])
                    .output();
            }
        }

        let uri = uri_or_skip!();
        let schema = format!("routine_escape_{}", std::process::id());
        let _cleanup = DropSchema(&uri, schema.clone());
        // The body holds a real ESC in a comment, which the profile quotes as a
        // finding. The other control characters are made by the server.
        let setup = binary()
            .args([
                "query",
                &uri,
                "-c",
                &format!(
                    "CREATE SCHEMA {schema};
                     CREATE FUNCTION {schema}.hostile() RETURNS TABLE (\"col\u{1b}[7m\" text)
                         LANGUAGE plpgsql AS $$
                     BEGIN
                         RAISE NOTICE '%', chr(27) || '[31mred' || chr(10) || '[ERROR] forged';
                         UPDATE pg_temp.missing SET a = 1; -- \u{1b}[2Jwipe
                     EXCEPTION WHEN undefined_table THEN
                         \"col\u{1b}[7m\" := 'v' || chr(27) || '[2J' || chr(10) || '(9 rows)';
                         RETURN NEXT;
                     END $$;
                     CREATE FUNCTION {schema}.nothing() RETURNS TABLE (id int, label text)
                         LANGUAGE sql AS 'SELECT 1, NULL::text WHERE false';
                     CREATE FUNCTION {schema}.fails() RETURNS text LANGUAGE plpgsql AS $$
                     BEGIN
                         RAISE EXCEPTION '%', 'no' || chr(27) || '[2J' || chr(10) || 'Rollback: NO';
                     END $$;"
                ),
            ])
            .output()
            .expect("create the function");
        assert_eq!(code(&setup), 0, "{}", stderr(&setup));

        let run_routine = |command: &str, name: &str, extra: &[&str]| {
            let output = binary()
                .args([command, &uri, &format!("{schema}.{name}")])
                .args(extra)
                .output()
                .expect(command);
            assert_eq!(code(&output), 0, "{command}: {}", stderr(&output));
            assert!(!stderr(&output).contains('\u{1b}'), "{command} stderr");
            stdout(&output)
        };
        let run = |command: &str, extra: &[&str]| run_routine(command, "hostile", extra);

        let table = run("run-routine", &["--format", "table"]);
        assert!(!table.contains('\u{1b}'), "{table:?}");
        for shown in [
            "\n[NOTICE] \\x1B[31mred\\n[ERROR] forged\n",
            "\ncol\\x1B[7m\n",
            "\nv\\x1B[2J\\n(9 rows)\n(1 rows)\n",
        ] {
            assert!(table.contains(shown), "{shown:?} is not in {table:?}");
        }

        let profile = run("profile-routine", &["--format", "table"]);
        assert!(!profile.contains('\u{1b}'), "{profile:?}");
        for shown in [
            "\n[NOTICE] \\x1B[31mred\\n[ERROR] forged\n",
            "\n  BEGIN;\n  SET LOCAL statement_timeout = '10000ms';\n  SAVEPOINT ignatius_routine_test;\n",
            "-- \\x1B[2Jwipe\n",
            "col\\x1B[7m",
        ] {
            assert!(profile.contains(shown), "{shown:?} is not in {profile:?}");
        }

        let json: serde_json::Value =
            serde_json::from_str(&run("run-routine", &["--format", "json"])).expect("valid JSON");
        assert_eq!(json["rows"], serde_json::json!([["v\u{1b}[2J\n(9 rows)"]]));
        assert_eq!(json["columns"], serde_json::json!(["col\u{1b}[7m"]));

        // No row came back, and the result still has its columns.
        let empty: serde_json::Value = serde_json::from_str(&run_routine(
            "run-routine",
            "nothing",
            &["--format", "json"],
        ))
        .expect("valid JSON");
        assert_eq!(empty["columns"], serde_json::json!(["id", "label"]));
        assert_eq!(empty["rows"], serde_json::json!([]));
        let message = "\u{1b}[31mred\n[ERROR] forged";
        assert_eq!(json["notices"][0]["message"], message);
        let json: serde_json::Value =
            serde_json::from_str(&run("profile-routine", &["--format", "json"]))
                .expect("valid JSON");
        assert_eq!(json["notices"][0]["message"], message);

        // A profile still succeeds when its sample call fails, and says why.
        let profile = run_routine("profile-routine", "fails", &["--format", "table"]);
        assert!(!profile.contains('\u{1b}'), "{profile:?}");
        let shown = "\nSample call failed: no\\x1B[2J\\nRollback: NO (SQLSTATE P0001)\n";
        assert!(profile.contains(shown), "{shown:?} is not in {profile:?}");
        let json: serde_json::Value = serde_json::from_str(&run_routine(
            "profile-routine",
            "fails",
            &["--format", "json"],
        ))
        .expect("valid JSON");
        assert_eq!(
            json["sample_call_error"]["message"],
            "no\u{1b}[2J\nRollback: NO"
        );

        // A table file is read in a terminal too, so it holds the same text.
        let dir = tempfile::tempdir().expect("temporary directory");
        for command in ["run-routine", "profile-routine"] {
            let path = dir.path().join(command);
            let path_arg = path.to_str().expect("UTF-8 path");
            assert_eq!(run(command, &["--output", path_arg]), "");
            let file = std::fs::read_to_string(&path).expect("the table file");
            assert!(!file.contains('\u{1b}'), "{file:?}");
            assert!(file.contains("\n[NOTICE] \\x1B[31mred\\n"), "{file:?}");
        }
    }

    #[test]
    fn listen_notify_and_maintain_cli_subcommands() {
        // 1. Validate help outputs without requiring live database
        let listen_help = binary()
            .args(["listen", "--help"])
            .output()
            .expect("run ignatius listen --help");
        assert_eq!(code(&listen_help), 0);
        let listen_help_str = stdout(&listen_help);
        assert!(listen_help_str.contains("--timeout"));
        assert!(listen_help_str.contains("--format"));
        assert!(listen_help_str.contains("--output"));
        assert!(listen_help_str.contains("--force"));

        let notify_help = binary()
            .args(["notify", "--help"])
            .output()
            .expect("run ignatius notify --help");
        assert_eq!(code(&notify_help), 0);
        let notify_help_str = stdout(&notify_help);
        assert!(notify_help_str.contains("[CHANNEL]"));

        let maintain_help = binary()
            .args(["maintain", "--help"])
            .output()
            .expect("run ignatius maintain --help");
        assert_eq!(code(&maintain_help), 0);
        let maintain_help_str = stdout(&maintain_help);
        assert!(maintain_help_str.contains("vacuum"));
        assert!(maintain_help_str.contains("analyze"));
        assert!(maintain_help_str.contains("reindex"));
        assert!(maintain_help_str.contains("progress"));

        let vacuum_help = binary()
            .args(["maintain", "vacuum", "--help"])
            .output()
            .expect("run ignatius maintain vacuum --help");
        assert_eq!(code(&vacuum_help), 0);
        let vacuum_help_str = stdout(&vacuum_help);
        assert!(vacuum_help_str.contains("--full"));
        assert!(vacuum_help_str.contains("--freeze"));
        assert!(vacuum_help_str.contains("--verbose"));
        assert!(vacuum_help_str.contains("--analyze"));

        // 2. Test live maintenance and notify against PostgreSQL container
        let uri = uri_or_skip!();

        // Dispatch a pub/sub notification
        let notify_out = binary()
            .args([
                "notify",
                &uri,
                "ignatius_alerts",
                "{\"alert\": \"test_event\"}",
            ])
            .output()
            .expect("run ignatius notify");
        assert_eq!(
            code(&notify_out),
            0,
            "notify failed: {}",
            stderr(&notify_out)
        );
        let notify_str = stdout(&notify_out);
        assert!(notify_str.contains("Dispatched notification to channel \"ignatius_alerts\""));

        // Run vacuum analyze
        let maintain_vacuum = binary()
            .args(["maintain", &uri, "vacuum", "--analyze", "--verbose"])
            .output()
            .expect("run ignatius maintain vacuum");
        assert_eq!(
            code(&maintain_vacuum),
            0,
            "maintain vacuum failed: {}",
            stderr(&maintain_vacuum)
        );
        let vacuum_str = stdout(&maintain_vacuum);
        assert!(vacuum_str.contains("Maintenance completed successfully"));

        // On production, what locks readers out needs --confirm-production.
        // The table does not exist, so nothing could run even if it were sent.
        for (operation, refusal) in [
            (
                vec!["vacuum", "no_such_table", "--full"],
                "refusing VACUUM FULL against production",
            ),
            (
                vec!["reindex", "no_such_table"],
                "refusing non-concurrent REINDEX against production",
            ),
        ] {
            let refused = binary()
                .args(["maintain", &uri, "--environment", "production"])
                .args(&operation)
                .output()
                .expect("run ignatius maintain on production");
            assert_eq!(code(&refused), 2, "{operation:?}: {}", stderr(&refused));
            assert!(
                stderr(&refused).contains(refusal),
                "{operation:?}: {}",
                stderr(&refused)
            );
        }

        // Run analyze
        let maintain_analyze = binary()
            .args(["maintain", &uri, "analyze", "--verbose"])
            .output()
            .expect("run ignatius maintain analyze");
        assert_eq!(
            code(&maintain_analyze),
            0,
            "maintain analyze failed: {}",
            stderr(&maintain_analyze)
        );
        let analyze_str = stdout(&maintain_analyze);
        assert!(analyze_str.contains("Maintenance completed successfully"));

        // Query maintenance progress report in JSON
        let progress_out = binary()
            .args(["maintain", &uri, "--format", "json", "progress"])
            .output()
            .expect("run ignatius maintain progress");
        assert_eq!(
            code(&progress_out),
            0,
            "maintain progress failed: {}",
            stderr(&progress_out)
        );
        let progress_str = stdout(&progress_out);
        assert!(progress_str.starts_with('[') || progress_str.contains("[]"));

        // The other actions have no report, so an option for one is refused.
        let directory = tempfile::tempdir().expect("temp dir");
        let report = directory.path().join("report");
        let path = report.to_str().expect("UTF-8 path");
        for option in [["--output", path], ["--format", "json"]] {
            let refused = binary()
                .args(["maintain", &uri])
                .args(option)
                .arg("analyze")
                .output()
                .expect("run ignatius maintain analyze");
            assert_eq!(code(&refused), 2, "{option:?}: {}", stderr(&refused));
            assert!(stderr(&refused).contains("nothing was run"));
            assert!(!report.exists());
        }
    }

    /// An `ignatius listen` that is running in the background.
    struct Listener {
        child: std::process::Child,
        said: std::io::BufReader<std::process::ChildStderr>,
        first_line: String,
    }

    impl Listener {
        fn start(uri: &str, channel: &str, options: &[&str]) -> Self {
            use std::process::Stdio;

            let mut child = binary()
                .args(["listen", uri, channel])
                .args(options)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("run ignatius listen");
            let said = std::io::BufReader::new(child.stderr.take().expect("stderr"));
            Self {
                child,
                said,
                first_line: String::new(),
            }
        }

        /// Returns once PostgreSQL has accepted the subscription.
        fn wait_until_subscribed(&mut self) {
            use std::io::BufRead as _;

            self.said
                .read_line(&mut self.first_line)
                .expect("the first line");
            assert!(
                self.first_line.contains("Listening on channel"),
                "{}",
                self.first_line
            );
        }

        /// The exit code, stdout and stderr, once it has ended by itself.
        fn finish(mut self) -> (Option<i32>, String, String) {
            use std::io::Read as _;

            let mut said = self.first_line;
            self.said.read_to_string(&mut said).expect("stderr");
            let output = self.child.wait_with_output().expect("wait");
            (output.status.code(), stdout(&output), said)
        }
    }

    /// Nothing listens on that port, so only a check before connecting exits `2`.
    #[test]
    fn a_report_path_that_cannot_be_written_is_refused_before_connecting() {
        let directory = tempfile::tempdir().expect("temp dir");
        let missing = directory.path().join("missing/report");
        let missing = missing.to_str().expect("UTF-8 path");
        // These two make missing folders, so a file stands in the way.
        std::fs::write(directory.path().join("file"), "").expect("a file");
        let blocked = directory.path().join("file/report");
        let blocked = blocked.to_str().expect("UTF-8 path");
        let uri = "postgres://nobody@127.0.0.1:1/none";
        for args in [
            vec!["listen", uri, "channel", "--output", missing],
            vec!["profile-routine", uri, "public.f", "--output", missing],
            vec!["profile-queries", uri, "--output", missing],
            vec!["index-advisor", uri, "--output", missing],
            vec!["wal-stats", uri, "--output", missing],
            vec!["pool-stats", uri, "--output", missing],
            vec!["mask-rules", uri, "--output", missing],
            vec!["docs", uri, "--schema", "public", "--output", missing],
            vec!["bench", uri, "-c", "SELECT 1", "--output", blocked],
            vec!["activity", uri, "--output", blocked],
            vec!["audit", uri, "--output", blocked],
            vec!["diagram", uri, "--output", blocked],
            vec!["ddl", uri, "--output", blocked],
            vec!["diff", uri, "--output", blocked],
            vec!["export", uri, "SELECT 1", "--output", blocked],
        ] {
            let output = binary().args(&args).output().expect("run");
            assert_eq!(code(&output), 2, "{args:?}: {}", stderr(&output));
            assert!(stderr(&output).contains("report") || stderr(&output).contains("file"));
        }
        assert_eq!(
            std::fs::read_dir(directory.path()).expect("list").count(),
            1,
            "a check left something behind"
        );
    }

    fn notify(uri: &str, channel: &str, payload: &str) {
        let sent = binary()
            .args(["notify", uri, channel, payload])
            .output()
            .expect("run ignatius notify");
        assert_eq!(code(&sent), 0, "{}", stderr(&sent));
    }

    #[test]
    fn listen_reports_what_another_command_sends_in_every_format() {
        let uri = uri_or_skip!();
        let channel = format!("cli_listen_{}", std::process::id());
        let payload = r#"{"order": 1042, "note": "it's placed"}"#;
        let directory = tempfile::tempdir().expect("temp dir");

        let mut listeners = Vec::new();
        for format in ["table", "jsonl", "plain"] {
            for to_file in [false, true] {
                let file = directory.path().join(format);
                let mut options = vec!["--timeout", "15", "--format", format];
                if to_file {
                    options.extend(["--output", file.to_str().expect("UTF-8 path")]);
                }
                let listener = Listener::start(&uri, &channel, &options);
                listeners.push((format, to_file.then_some(file), listener));
            }
        }
        for (_, _, listener) in &mut listeners {
            listener.wait_until_subscribed();
        }
        notify(&uri, &channel, payload);

        for (format, file, listener) in listeners {
            let (status, printed, said) = listener.finish();
            assert_eq!(status, Some(0), "{format} {file:?}: {said}");
            let captured = match file {
                Some(file) => {
                    assert_eq!(printed, "", "{format}: stdout is empty with --output");
                    assert!(said.contains("Captured 1 notifications to"), "{said}");
                    std::fs::read_to_string(file).expect("the output file")
                }
                None => printed,
            };
            let lines: Vec<&str> = captured.lines().collect();
            match format {
                "table" => {
                    assert_eq!(lines.len(), 3, "{captured}");
                    assert!(lines[0].contains("PAYLOAD"), "{captured}");
                    assert!(lines[2].contains(&channel), "{captured}");
                    assert!(lines[2].ends_with(payload), "{captured}");
                }
                "jsonl" => {
                    assert_eq!(lines.len(), 1, "{captured}");
                    let event: serde_json::Value =
                        serde_json::from_str(lines[0]).expect("a JSON line");
                    assert_eq!(event["channel"], channel.as_str(), "{captured}");
                    assert_eq!(event["payload"], payload, "{captured}");
                }
                _ => assert_eq!(captured, format!("{payload}\n")),
            }
        }
    }

    #[test]
    fn listen_shows_each_notification_when_it_arrives() {
        use std::io::BufRead as _;

        let uri = uri_or_skip!();
        let channel = format!("cli_listen_live_{}", std::process::id());
        let directory = tempfile::tempdir().expect("temp dir");
        let file = directory.path().join("live");
        let path = file.to_str().expect("UTF-8 path");
        let wait = ["--timeout", "600", "--format", "plain"];

        let mut printing = Listener::start(&uri, &channel, &wait);
        let mut writing =
            Listener::start(&uri, &channel, &[&wait[..], &["--output", path]].concat());
        printing.wait_until_subscribed();
        writing.wait_until_subscribed();
        let stdout = printing.child.stdout.take().expect("stdout");
        let mut lines = std::io::BufReader::new(stdout).lines();
        for payload in ["first", "second"] {
            notify(&uri, &channel, payload);
            assert_eq!(lines.next().expect("a line").expect("text"), payload);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::fs::read_to_string(&file).expect("the file") != "first\nsecond\n" {
            assert!(
                std::time::Instant::now() < deadline,
                "the file stays behind"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for mut listener in [printing, writing] {
            assert!(listener.child.try_wait().expect("status").is_none());
            listener.child.kill().expect("stop");
            listener.child.wait().expect("wait");
        }
    }

    #[test]
    fn listen_keeps_every_notification_of_a_large_burst() {
        let uri = uri_or_skip!();
        let channel = format!("cli_listen_burst_{}", std::process::id());
        let options = ["--timeout", "5", "--format", "plain"];
        let mut listener = Listener::start(&uri, &channel, &options);
        listener.wait_until_subscribed();
        let sql = format!(
            "SELECT count(pg_notify('{channel}', g::text)) FROM generate_series(1, 3000) g"
        );
        let sent = binary()
            .args(["query", &uri, "-c", &sql])
            .output()
            .expect("run ignatius query");
        assert_eq!(code(&sent), 0, "{}", stderr(&sent));
        let (status, printed, said) = listener.finish();
        assert_eq!(status, Some(0), "{said}");
        let expected: String = (1..=3000).map(|n| format!("{n}\n")).collect();
        assert!(
            printed == expected,
            "{} lines arrived",
            printed.lines().count()
        );
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_ends_listen_and_keeps_what_arrived() {
        let uri = uri_or_skip!();
        let channel = format!("cli_listen_stop_{}", std::process::id());
        let directory = tempfile::tempdir().expect("temp dir");
        let file = directory.path().join("captured");
        let to_file = ["--output", file.to_str().expect("UTF-8 path")];

        for destination in [&[][..], &to_file[..]] {
            // The longest timeout there is, so only Ctrl+C can end it.
            let longest = u64::MAX.to_string();
            let mut options = vec!["--timeout", &longest, "--format", "plain"];
            options.extend(destination);
            let mut listener = Listener::start(&uri, &channel, &options);
            listener.wait_until_subscribed();
            notify(&uri, &channel, "kept");
            unsafe_free_interrupt(listener.child.id());

            let (status, printed, said) = listener.finish();
            assert_eq!(status, Some(8), "{said}");
            assert!(said.contains("Stopped by Ctrl+C"), "{said}");
            let captured = if destination.is_empty() {
                printed
            } else {
                std::fs::read_to_string(&file).expect("the output file")
            };
            assert_eq!(captured, "kept\n");
        }
    }

    /// Relays one connection to `server` until the server has sent `last`. Then it
    /// closes it, or passes on no more answers without telling either side.
    fn relay_until(server: String, last: &'static str, close: bool) -> std::net::SocketAddr {
        use std::io::{Read as _, Write as _};
        use std::net::{Shutdown, TcpListener, TcpStream};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the relay");
        let address = listener.local_addr().expect("relay address");
        std::thread::spawn(move || {
            let (mut client, _) = listener.accept().expect("the command connects");
            let mut upstream = TcpStream::connect(server).expect("reach the fixture");
            let mut requests = client.try_clone().expect("relay socket");
            let mut to_server = upstream.try_clone().expect("relay socket");
            std::thread::spawn(move || std::io::copy(&mut requests, &mut to_server));
            let mut buffer = [0; 8192];
            loop {
                let length = upstream.read(&mut buffer).expect("read an answer");
                let answer = &buffer[..length];
                client.write_all(answer).expect("pass on an answer");
                if length == 0
                    || answer
                        .windows(last.len())
                        .any(|part| part == last.as_bytes())
                {
                    break;
                }
            }
            if close {
                client.shutdown(Shutdown::Both).expect("close");
            }
            // Dropping the sockets would close them.
            std::thread::park();
        });
        address
    }

    #[test]
    fn listen_says_when_the_connection_was_lost_and_keeps_what_arrived() {
        let uri = uri_or_skip!();
        let (scheme_and_user, server_and_name) = uri.split_once('@').expect("userinfo");
        let (server, name) = server_and_name.split_once('/').expect("a database");
        let payload = "sent before the loss";

        // Closed, it has to end by itself long before the timeout. Silent, only
        // the question at the end can show it.
        for (close, timeout) in [(true, "600"), (false, "10")] {
            let channel = format!("cli_listen_lost_{close}_{}", std::process::id());
            let relay = relay_until(server.to_owned(), payload, close);
            let relayed =
                format!("{scheme_and_user}@{relay}/{name}?sslmode=disable&connect_timeout=5");
            let options = ["--timeout", timeout, "--format", "plain"];
            let mut listener = Listener::start(&relayed, &channel, &options);
            listener.wait_until_subscribed();
            notify(&uri, &channel, payload);

            let (status, printed, said) = listener.finish();
            assert_eq!(status, Some(4), "closed: {close}: {said}");
            assert_eq!(printed, format!("{payload}\n"), "closed: {close}");
            assert!(said.contains("may be missing"), "{said}");
        }
    }

    #[test]
    fn a_quoted_name_holding_a_dot_reaches_its_own_object() {
        let uri = uri_or_skip!();
        let schema = format!("Dot.{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                r#"CREATE SCHEMA "{schema}";
CREATE TABLE "{schema}"."odd.name" (id int PRIMARY KEY);
INSERT INTO "{schema}"."odd.name" VALUES (1), (2), (3);
CREATE FUNCTION "{schema}"."add.one"(a int) RETURNS int LANGUAGE plpgsql AS 'BEGIN RETURN a + 41; END';"#
            ),
            format!(r#"DROP SCHEMA "{schema}" CASCADE;"#),
        );
        let table = format!(r#""{schema}"."odd.name""#);
        let routine = format!(r#""{schema}"."add.one""#);
        let succeeds = |args: &[&str]| {
            let output = binary().args(args).output().expect("run");
            assert_eq!(code(&output), 0, "{args:?}: {}", stderr(&output));
            stdout(&output)
        };

        succeeds(&["maintain", &uri, "analyze", &table]);
        // -1 until this exact table is analyzed.
        let analyzed = succeeds(&[
            "query",
            &uri,
            "--format",
            "csv",
            "-c",
            &format!("SELECT reltuples::int AS n FROM pg_class WHERE oid = '{table}'::regclass"),
        ]);
        assert_eq!(analyzed.lines().last(), Some("3"), "{analyzed}");
        succeeds(&["maintain", &uri, "vacuum", &table]);
        succeeds(&["maintain", &uri, "reindex", &table]);

        let qualified = succeeds(&["ddl", &uri, "--object", &table]);
        assert!(qualified.contains("CREATE TABLE"), "{qualified}");
        assert!(qualified.contains(&table), "{qualified}");
        let by_flag = succeeds(&[
            "ddl",
            &uri,
            "--schema",
            &schema,
            "--object",
            r#""odd.name""#,
        ]);
        assert_eq!(by_flag, qualified);

        let run = succeeds(&["run-routine", &uri, &routine, "-a", "1"]);
        assert!(run.contains("42"), "{run}");
        succeeds(&["profile-routine", &uri, &routine]);
    }

    #[test]
    fn a_stored_procedure_can_be_run_and_profiled() {
        let uri = uri_or_skip!();
        let schema = format!("cli_proc_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};
CREATE TABLE {schema}.log (n int);
CREATE PROCEDURE {schema}.record_write() LANGUAGE sql AS 'INSERT INTO {schema}.log VALUES (1)';"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let routine = format!("{schema}.record_write");
        let succeeds = |args: &[&str]| {
            let output = binary().args(args).output().expect("run");
            assert_eq!(code(&output), 0, "{args:?}: {}", stderr(&output));
            stdout(&output)
        };
        let written = || {
            let sql = format!("SELECT count(*) AS n FROM {schema}.log");
            let output = succeeds(&["query", &uri, "--format", "csv", "-c", &sql]);
            output.lines().last().unwrap_or_default().to_owned()
        };

        succeeds(&["run-routine", &uri, &routine]);
        assert_eq!(written(), "0", "rollback is on by default");
        let profile = succeeds(&["profile-routine", &uri, &routine, "--format", "json"]);
        assert!(profile.contains(r#""return_type": null"#), "{profile}");
        assert_eq!(written(), "0", "profiling rolls its call back");
        succeeds(&["run-routine", &uri, &routine, "--rollback", "false"]);
        assert_eq!(written(), "1");
    }

    #[test]
    fn run_routine_refuses_an_argument_that_no_parameter_takes() {
        let uri = uri_or_skip!();
        let schema = format!("cli_args_{}", std::process::id());
        let record = format!("PERFORM nextval('{schema}.calls'); INSERT INTO {schema}.log");
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                r#"CREATE SCHEMA {schema};
CREATE SEQUENCE {schema}.calls;
CREATE TABLE {schema}.log (n int, note text);
CREATE FUNCTION {schema}.keep("MyArg" int, note text DEFAULT 'none', OUT total int)
    LANGUAGE plpgsql AS $$ BEGIN {record} VALUES ("MyArg", note); total := "MyArg"; END $$;
CREATE FUNCTION {schema}.lines(n int) RETURNS TABLE (line text)
    LANGUAGE plpgsql AS $$ BEGIN {record} VALUES (n, 'lines'); RETURN NEXT; END $$;
CREATE PROCEDURE {schema}.store(n int, INOUT note text)
    LANGUAGE plpgsql AS $$ BEGIN {record} VALUES (n, note); END $$;
CREATE FUNCTION {schema}.hostile(U&"x\001b[31m" int) RETURNS int
    LANGUAGE plpgsql AS $$ BEGIN {record} VALUES ($1, 'hostile'); RETURN 1; END $$;"#
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let run = |routine: &str, rollback: &str, given: &[&str]| {
            let routine = format!("{schema}.{routine}");
            let mut command = binary();
            command.args(["run-routine", &uri, &routine, "--rollback", rollback]);
            for argument in given {
                command.args(["-a", argument]);
            }
            command.output().expect("run ignatius run-routine")
        };
        // PostgreSQL never rolls a sequence back, so it counts a call that was
        // undone as well.
        let state = || {
            let sql = format!(
                "SELECT CASE WHEN is_called THEN last_value ELSE 0 END AS calls, \
                 (SELECT string_agg(n || ':' || note, ';' ORDER BY n) FROM {schema}.log) AS kept \
                 FROM {schema}.calls"
            );
            let output = binary()
                .args(["query", &uri, "--format", "csv", "-c", &sql])
                .output()
                .expect("read what was called");
            assert_eq!(code(&output), 0, "{}", stderr(&output));
            stdout(&output)
                .lines()
                .last()
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(state(), "0,");

        let keep = r#"keep takes: "MyArg", note"#;
        for (routine, given, reason, takes) in [
            (
                "keep",
                &["typo=5"][..],
                "it has no input parameter typo",
                keep,
            ),
            (
                "keep",
                &["MyArg=5", "typo=5"],
                "it has no input parameter typo",
                keep,
            ),
            (
                "keep",
                &["myarg=5"],
                r#""MyArg" differs only in upper and lower case"#,
                keep,
            ),
            (
                "keep",
                &["5", "a", "b"],
                "it has no input parameter at position 3",
                keep,
            ),
            // A position counts every argument, so this 5 is not for "MyArg".
            (
                "keep",
                &["note=a", "5"],
                "parameter note is given twice, as note and as position 2",
                keep,
            ),
            ("keep", &["5", "total=1"], "total is an output", keep),
            ("keep", &["note=a", "note=b"], "note is given twice", ""),
            ("lines", &["5", "line=x"], "line is an output", "takes: n"),
            ("store", &["5", "nots=x"], "nots", "takes: n, note"),
            ("hostile", &["x=5"], "parameter x", r#"takes: "x\x1B[31m""#),
        ] {
            for rollback in ["false", "true"] {
                let output = run(routine, rollback, given);
                let shown = stderr(&output);
                assert_eq!(code(&output), 2, "{routine} {given:?}: {shown}");
                assert!(stdout(&output).is_empty(), "{routine} {given:?}");
                assert!(
                    shown.contains("the routine was not called: ")
                        && shown.contains(reason)
                        && shown.contains(takes)
                        && !shown.contains('\u{1b}'),
                    "{routine} {given:?}: {shown}"
                );
            }
            assert_eq!(state(), "0,", "{routine} {given:?} was called");
        }

        // The same routines run when every argument has a parameter.
        for (routine, given) in [
            ("keep", &["MyArg=5"][..]),
            ("keep", &["6", "b"]),
            ("lines", &["n=7"]),
            ("store", &["8", "note=c"]),
            ("hostile", &["9"]),
        ] {
            let output = run(routine, "false", given);
            assert_eq!(code(&output), 0, "{routine}: {}", stderr(&output));
        }
        assert_eq!(state(), "5,5:none;6:b;7:lines;8:c;9:hostile");
    }

    #[test]
    fn an_overloaded_routine_is_called_only_by_the_signature_that_was_chosen() {
        let uri = uri_or_skip!();
        let schema = format!("cli_overload_{}", std::process::id());
        // Each routine records which one ran.
        let function = |name: &str, params: &str, label: &str| {
            format!(
                "CREATE FUNCTION {schema}.{name}({params}) RETURNS text LANGUAGE sql AS \
                 'INSERT INTO {schema}.log VALUES (''{label}'') RETURNING ran';\n"
            )
        };
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};\nCREATE TABLE {schema}.log (ran text);\n{}{}{}{}{}{}{}{}{}{}",
                function("pick", "v integer", "integer"),
                function("pick", "v text", "text"),
                function("pick", "timestamp with time zone, double precision", "two"),
                function(r#""Pick""#, "v integer", "mixed case"),
                function("many", "v anyarray", "anyarray"),
                function("many", "VARIADIC v integer[]", "variadic"),
                function("odd", "v integer", "signature"),
                function("open", "v anycompatible", "polymorphic"),
                function("open", "v text", "exact"),
                function(r#""odd(integer)""#, "", "whole name"),
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let run = |command: &str, routine: &str, extra: &[&str]| {
            binary()
                .args([command, &uri, &format!("{schema}.{routine}")])
                .args(extra)
                .output()
                .expect("run")
        };
        // What ran since the last look, which must be kept to be seen.
        let ran = || {
            let sql = format!("DELETE FROM {schema}.log RETURNING ran");
            let output = binary()
                .args(["query", &uri, "--format", "csv", "-c", &sql])
                .output()
                .expect("run");
            assert_eq!(code(&output), 0, "{}", stderr(&output));
            let rows = stdout(&output);
            rows.lines().skip(1).map(str::to_owned).collect::<Vec<_>>()
        };
        let refused = |command: &str, routine: &str, extra: &[&str], expected: &[&str]| {
            let output = run(command, routine, extra);
            let message = stderr(&output);
            assert_eq!(code(&output), 2, "{command} {routine}: {message}");
            assert!(stdout(&output).is_empty(), "{command} {routine}");
            for part in expected {
                assert!(message.contains(part), "{command} {routine}: {message}");
            }
        };

        // A name alone does not say which one, so nothing is called.
        let candidates = [
            format!("{schema}.pick(integer)"),
            format!("{schema}.pick(text)"),
            format!("{schema}.pick(timestamp with time zone, double precision)"),
        ];
        let candidates = candidates.each_ref().map(String::as_str);
        refused("run-routine", "pick", &["--rollback", "false"], &candidates);
        refused("profile-routine", "pick", &[], &candidates);
        assert!(ran().is_empty(), "a refused name called a routine");

        // Types are read by PostgreSQL. The name keeps its case, as it does alone.
        for (routine, extra, expected) in [
            ("pick(integer)", &[][..], "integer"),
            ("pick( int4 )", &[], "integer"),
            ("pick(TEXT)", &[], "text"),
            ("pick(timestamptz, float8)", &[], "two"),
            (r#""pick"(pg_catalog.text)"#, &[], "text"),
            ("Pick(integer)", &[], "mixed case"),
            ("Pick", &[], "mixed case"),
            ("many(integer[])", &["-a", "{1,2}"], "variadic"),
            (r#""odd(integer)""#, &[], "whole name"),
            (r#""odd"(integer)"#, &[], "signature"),
            ("open(text)", &["-a", "x"], "exact"),
        ] {
            let mut extra = extra.to_vec();
            extra.extend(["--rollback", "false"]);
            let output = run("run-routine", routine, &extra);
            assert_eq!(code(&output), 0, "{routine}: {}", stderr(&output));
            assert_eq!(ran(), [expected], "{routine}");
        }
        let output = run("profile-routine", "pick(text)", &["--format", "json"]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let report: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
        assert_eq!(report["routine"]["identity"], candidates[1]);
        assert_eq!(report["routine"]["params"][0]["data_type"], "text");

        // Text that is both one routine's whole name and another's signature.
        refused(
            "run-routine",
            "odd(integer)",
            &["--rollback", "false"],
            &[
                &format!("{schema}.odd(integer)"),
                &format!(r#"{schema}."odd(integer)"()"#),
                // Both ways out are ones that worked above.
                &format!(r#""{schema}"."odd"(integer) is the signature"#),
                &format!(r#""{schema}"."odd(integer)" is the whole name"#),
            ],
        );
        // PostgreSQL would run the exact overload for the one that was chosen.
        let instead = format!("would run {schema}.open(text) instead of {schema}.open(any");
        refused(
            "run-routine",
            "open(anycompatible)",
            &["-a", "x", "--rollback", "false"],
            &[&instead, "as in 5::integer"],
        );
        let output = run("profile-routine", "open(anycompatible)", &[]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(stdout(&output).contains(&instead), "{}", stdout(&output));
        assert!(ran().is_empty(), "a refused call ran a routine");

        // No such overload, and no such type.
        refused("run-routine", "pick(bigint)", &[], &candidates);
        refused(
            "run-routine",
            "pick(no_such_type)",
            &[],
            &[
                "type \"no_such_type\" does not exist",
                "check the argument types",
            ],
        );
        refused("run-routine", "absent(integer)", &[], &["not found"]);
        refused("run-routine", "absent", &[], &["not found"]);
        assert!(ran().is_empty(), "a refused signature called a routine");
    }

    #[test]
    fn a_profile_says_that_its_sample_call_failed_and_why() {
        let uri = uri_or_skip!();
        let schema = format!("cli_sample_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};
CREATE FUNCTION {schema}.fails() RETURNS int LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''on purpose''; END';
CREATE FUNCTION {schema}.works() RETURNS int LANGUAGE plpgsql AS 'BEGIN RETURN 1; END';"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let profile = |name: &str, format: &str| {
            let routine = format!("{schema}.{name}");
            let output = binary()
                .args(["profile-routine", &uri, &routine, "--format", format])
                .output()
                .expect("run");
            // The report itself was made, so a failed sample is not a failed command.
            assert_eq!(code(&output), 0, "{name}: {}", stderr(&output));
            stdout(&output)
        };
        let json = |name: &str| -> serde_json::Value {
            serde_json::from_str(&profile(name, "json")).expect("json")
        };

        let failed = profile("fails", "table");
        assert!(failed.contains("Sample call: FAILED"), "{failed}");
        assert!(
            failed.contains("Sample call failed: on purpose (SQLSTATE P0001)"),
            "{failed}"
        );
        assert!(!failed.contains("0.00ms"), "nothing was timed: {failed}");
        let failed = json("fails");
        assert_eq!(failed["sample_call_error"]["message"], "on purpose");
        assert_eq!(failed["sample_call_error"]["sqlstate"], "P0001");
        assert!(failed["elapsed_ms"].is_null(), "{failed}");

        let worked = profile("works", "table");
        assert!(worked.contains("Execution Elapsed: "), "{worked}");
        assert!(!worked.contains("Sample call"), "{worked}");
        let worked = json("works");
        assert!(worked["sample_call_error"].is_null(), "{worked}");
        assert!(worked["elapsed_ms"].as_f64().is_some_and(|ms| ms > 0.0));
    }

    #[test]
    fn a_profile_does_not_call_a_function_that_only_a_trigger_can_run() {
        let uri = uri_or_skip!();
        let schema = format!("cli_trigger_sample_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};
CREATE FUNCTION {schema}.dml() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END';
CREATE FUNCTION {schema}.ddl() RETURNS event_trigger LANGUAGE plpgsql AS 'BEGIN END';
CREATE TABLE {schema}.trigger (a int);
CREATE FUNCTION {schema}.a_row() RETURNS {schema}.trigger LANGUAGE sql AS 'SELECT 1';
CREATE FUNCTION {schema}.fails() RETURNS int LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''on purpose''; END';"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        // The report, and the line that --verbose adds.
        let profile = |name: &str, format: &str| {
            let routine = format!("{schema}.{name}");
            let output = binary()
                .args(["--verbose", "profile-routine", &uri, &routine])
                .args(["--format", format])
                .output()
                .expect("run");
            assert_eq!(code(&output), 0, "{name}: {}", stderr(&output));
            (stdout(&output), stderr(&output))
        };
        let json = |name: &str| -> serde_json::Value {
            serde_json::from_str(&profile(name, "json").0).expect("json")
        };

        for (name, reason) in [
            ("dml", "only a trigger can run this function"),
            ("ddl", "only an event trigger can run this function"),
        ] {
            let (table, verbose) = profile(name, "table");
            assert!(
                table.contains(&format!(
                    " | Sample call: NOT MADE\nSample call not made: {reason}\n\n"
                )),
                "{table}"
            );
            // No failure, no time, no rollback and no call to copy.
            for absent in ["FAILED", "failed", "Elapsed", "Rollback", "Invocation"] {
                assert!(!table.contains(absent), "{absent}: {table}");
            }
            assert!(
                verbose.contains(&format!("the sample call was not made: {reason}\n")),
                "{verbose}"
            );

            let report = json(name);
            assert_eq!(report["sample_call_skipped"], reason, "{report}");
            assert_eq!(report["rolled_back"], false, "{report}");
            for absent in ["elapsed_ms", "sample_call_error", "invocation_sql"] {
                assert_eq!(report.get(absent), Some(&serde_json::Value::Null));
            }
        }

        // A row of a table that is called `trigger` is an ordinary result.
        let report = json("a_row");
        assert!(report["elapsed_ms"].is_f64(), "{report}");
        // A call that was made says so, whether it worked or failed.
        for report in [report, json("fails")] {
            assert_eq!(
                report.get("sample_call_skipped"),
                Some(&serde_json::Value::Null),
                "{report}"
            );
            assert!(report["invocation_sql"].is_string(), "{report}");
            assert_eq!(report["rolled_back"], true, "{report}");
        }
    }

    /// Profiles one routine for each thing `plpgsql_check` can answer, in a
    /// database of its own that `extension` prepares, with the extension outside
    /// the search path in a schema whose name needs quotes.
    fn profiles_say_which_analyzer_answered(uri: &str, name: &str, extension: &str) {
        let name = format!("{name}_{}", std::process::id());
        let output = binary()
            .args(["query", uri, "-c", &format!("CREATE DATABASE {name}")])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let _database = SqlFixture {
            uri: uri.to_owned(),
            cleanup: format!("DROP DATABASE {name} WITH (FORCE)"),
        };
        let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
        let uri = format!("{server}/{name}");
        let routines = r#"CREATE TABLE t (a int);
CREATE TABLE "U" (b int);
CREATE TABLE parted (a int) PARTITION BY RANGE (a);
CREATE TABLE part PARTITION OF parted FOR VALUES FROM (0) TO (10);
CREATE FUNCTION wrong() RETURNS int LANGUAGE plpgsql AS 'DECLARE n int;
BEGIN
  SELECT missing INTO STRICT n FROM t;
  RETURN n;
END';
CREATE FUNCTION unused() RETURNS int LANGUAGE plpgsql AS 'DECLARE n int;
BEGIN
  RETURN 1;
END';
CREATE FUNCTION param(p int) RETURNS int LANGUAGE plpgsql AS 'BEGIN RETURN 1; END';
CREATE FUNCTION loose() RETURNS int LANGUAGE plpgsql AS 'DECLARE n int;
BEGIN
  SELECT a INTO n FROM t;
  RETURN n;
END';
CREATE FUNCTION clean() RETURNS int LANGUAGE plpgsql AS 'BEGIN RETURN 1; END';
CREATE FUNCTION advised() RETURNS int LANGUAGE plpgsql AS 'DECLARE n int;
BEGIN
  SELECT 1, 2 INTO n;
  RETURN n;
END';
CREATE FUNCTION trg() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END';
CREATE FUNCTION plain() RETURNS int LANGUAGE sql AS 'SELECT 1';
CREATE FUNCTION shared() RETURNS trigger LANGUAGE plpgsql AS 'DECLARE n int;
BEGIN
  NEW.a := 1;
  RETURN NEW;
END';
CREATE TRIGGER ins BEFORE INSERT ON t FOR EACH ROW EXECUTE FUNCTION shared();
CREATE TRIGGER upd BEFORE UPDATE ON t FOR EACH ROW EXECUTE FUNCTION shared();
CREATE TRIGGER ins BEFORE INSERT ON "U" FOR EACH ROW EXECUTE FUNCTION shared();
CREATE TRIGGER ins BEFORE INSERT ON parted FOR EACH ROW EXECUTE FUNCTION shared();
CREATE FUNCTION audit() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN
  IF TG_OP = ''INSERT'' THEN
    PERFORM a FROM added;
  ELSE
    PERFORM a FROM gone;
  END IF;
  RETURN NULL;
END';
CREATE TRIGGER audit_ins AFTER INSERT ON t REFERENCING NEW TABLE AS added
  FOR EACH STATEMENT EXECUTE FUNCTION audit();
CREATE TRIGGER audit_upd AFTER UPDATE ON t REFERENCING OLD TABLE AS gone NEW TABLE AS added
  FOR EACH STATEMENT EXECUTE FUNCTION audit();
CREATE FUNCTION commented() RETURNS trigger LANGUAGE plpgsql AS '-- @plpgsql_check_options: relid = "U"
BEGIN
  NEW.a := 1;
  RETURN NEW;
END';
CREATE TRIGGER com BEFORE INSERT ON t FOR EACH ROW EXECUTE FUNCTION commented();
CREATE FUNCTION stamped() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN NEW.a := 1; RETURN NEW; END';
CREATE TRIGGER stamp BEFORE INSERT ON t FOR EACH ROW EXECUTE FUNCTION stamped();
CREATE FUNCTION evt() RETURNS event_trigger LANGUAGE plpgsql AS 'BEGIN
  PERFORM missing;
END';
CREATE EVENT TRIGGER evt ON ddl_command_end WHEN TAG IN ('CREATE CAST') EXECUTE FUNCTION evt();"#;
        let setup = format!("{routines} {extension}");
        let output = binary()
            .args(["query", &uri, "-c", &setup])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));

        let profile = |routine: &str, format: &str| {
            let output = binary()
                .args(["profile-routine", &uri, routine, "--format", format])
                .output()
                .expect("run");
            assert_eq!(code(&output), 0, "{routine}: {}", stderr(&output));
            stdout(&output)
        };
        let json = |routine: &str| -> serde_json::Value {
            serde_json::from_str(&profile(routine, "json")).expect("json")
        };

        // Its own findings, with what it said about each. A trigger function is
        // checked once for each table and set of transition tables, and the
        // finding names them. A partition repeats its parent's trigger, so it
        // is not one of them.
        let finding =
            |severity: &str, line: Option<u32>, message: &str, statement: Option<&str>| {
                serde_json::json!({
                    "code": "plpgsql_check", "severity": severity, "line": line,
                    "message": message, "statement": statement,
                    "detail": null, "hint": null, "tables": [],
                })
            };
        let on = |mut finding: serde_json::Value, tables: serde_json::Value| {
            finding["tables"] = tables;
            finding
        };
        let no_field = || {
            let message = "record \"new\" has no field \"a\"";
            finding("error", Some(3), message, Some("assignment"))
        };
        let mut advice = finding(
            "warning",
            Some(3),
            "too many attributes for target variables",
            Some("SQL statement"),
        );
        advice["detail"] = "There are less target variables than output columns in query.".into();
        advice["hint"] = "Check target variables in SELECT INTO statement".into();
        for (routine, table, findings) in [
            (
                "wrong",
                "[ERROR] plpgsql_check [line 3]: column \"missing\" does not exist\n  \
                 Statement: SQL statement\n",
                vec![finding(
                    "error",
                    Some(3),
                    "column \"missing\" does not exist",
                    Some("SQL statement"),
                )],
            ),
            (
                "unused",
                "[WARNING] plpgsql_check [line 1]: unused variable \"n\"\n  Statement: DECLARE\n",
                vec![finding(
                    "warning",
                    Some(1),
                    "unused variable \"n\"",
                    Some("DECLARE"),
                )],
            ),
            (
                "param",
                "[WARNING] plpgsql_check: unused parameter \"p\"\n",
                vec![finding("warning", None, "unused parameter \"p\"", None)],
            ),
            (
                "advised",
                "[WARNING] plpgsql_check [line 3]: too many attributes for target variables\n  \
                 Statement: SQL statement\n  \
                 Detail: There are less target variables than output columns in query.\n  \
                 Hint: Check target variables in SELECT INTO statement\n",
                vec![advice],
            ),
            (
                "shared",
                "[ERROR] plpgsql_check [line 3]: record \"new\" has no field \"a\"\n  \
                 Statement: assignment\n  \
                 Table: public.\"U\" (trigger ins)\n\
                 [WARNING] plpgsql_check [line 1]: unused variable \"n\"\n  \
                 Statement: DECLARE\n  \
                 Tables: public.parted (trigger ins), public.t (triggers ins, upd)\n",
                vec![
                    on(
                        no_field(),
                        serde_json::json!([{"name": "public.\"U\"", "triggers": ["ins"]}]),
                    ),
                    on(
                        finding("warning", Some(1), "unused variable \"n\"", Some("DECLARE")),
                        serde_json::json!([
                            {"name": "public.parted", "triggers": ["ins"]},
                            {"name": "public.t", "triggers": ["ins", "upd"]},
                        ]),
                    ),
                ],
            ),
            (
                // Only the insert trigger has no old rows to read.
                "audit",
                "[ERROR] plpgsql_check [line 5]: relation \"gone\" does not exist\n  \
                 Statement: PERFORM\n  \
                 Table: public.t (trigger audit_ins)\n",
                vec![on(
                    finding(
                        "error",
                        Some(5),
                        "relation \"gone\" does not exist",
                        Some("PERFORM"),
                    ),
                    serde_json::json!([{"name": "public.t", "triggers": ["audit_ins"]}]),
                )],
            ),
            (
                // Its comment names the table, so its trigger's is not the one checked.
                "commented",
                "[ERROR] plpgsql_check [line 3]: record \"new\" has no field \"a\"\n  \
                 Statement: assignment\n",
                vec![no_field()],
            ),
            (
                "evt",
                "[ERROR] plpgsql_check [line 2]: column \"missing\" does not exist\n  \
                 Statement: PERFORM\n",
                vec![finding(
                    "error",
                    Some(2),
                    "column \"missing\" does not exist",
                    Some("PERFORM"),
                )],
            ),
        ] {
            let report = json(routine);
            assert!(report["plpgsql_check_error"].is_null(), "{report}");
            assert_eq!(report["analyzer"], "plpgsql_check", "{report}");
            assert_eq!(report["findings"], serde_json::json!(findings));
            let report = profile(routine, "table");
            assert!(report.contains("Profiler: plpgsql_check | "), "{report}");
            let count = findings.len();
            assert!(
                report.ends_with(&format!("--- Findings ({count} issues) ---\n{table}")),
                "{report}"
            );
        }

        // It found nothing, so what is shown is not its work.
        for (routine, code) in [
            ("loose", Some("select_into_missing_strict")),
            ("clean", None),
            ("stamped", None),
        ] {
            let report = json(routine);
            assert_eq!(report["analyzer"], "builtin", "{report}");
            assert_eq!(report["has_plpgsql_check"], true, "{report}");
            assert!(report["plpgsql_check_error"].is_null(), "{report}");
            assert_eq!(report["findings"][0]["code"].as_str(), code, "{report}");
            let report = profile(routine, "table");
            assert!(
                report.contains("Profiler: builtin static analyzer | ")
                    && report.contains("\nplpgsql_check ran and found nothing.\n"),
                "{report}"
            );
        }

        // It refused the routine.
        for (routine, reason) in [
            (
                "trg",
                "missing trigger relation. No trigger uses this function, so there is no table \
                 to check it against",
            ),
            ("plain", "plain() is not a plpgsql function"),
        ] {
            let report = json(routine);
            assert_eq!(report["analyzer"], "builtin", "{report}");
            assert_eq!(report["has_plpgsql_check"], true, "{report}");
            assert_eq!(report["plpgsql_check_error"]["message"], reason);
            assert_eq!(report["plpgsql_check_error"]["sqlstate"], "22023");
            let report = profile(routine, "table");
            assert!(
                report.contains("Profiler: builtin static analyzer | ")
                    && report.contains(&format!(
                        "\nplpgsql_check failed: {reason} (SQLSTATE 22023)\n"
                    )),
                "{report}"
            );
        }
    }

    /// The fixture servers do not have the extension, so this answers with the
    /// rows and refusals that version 2.12.1 gave for the same routines. The
    /// test below holds the real one to the same assertions.
    #[test]
    fn a_profile_says_which_analyzer_answered_with_a_stand_in_for_plpgsql_check() {
        let uri = uri_or_skip!();
        profiles_say_which_analyzer_answered(
            &uri,
            "ign_check_stand_in",
            r#"CREATE SCHEMA "Check Tools";
UPDATE pg_catalog.pg_extension
SET extname = 'plpgsql_check', extnamespace = '"Check Tools"'::regnamespace WHERE extname = 'plpgsql';
CREATE FUNCTION "Check Tools".plpgsql_check_function_tb(funcoid regprocedure,
  relid regclass DEFAULT 0, oldtable name DEFAULT NULL, newtable name DEFAULT NULL)
RETURNS TABLE(functionid regproc, lineno int, statement text, sqlstate text, message text,
              detail text, hint text, level text, "position" int, query text, context text)
LANGUAGE plpgsql AS $$
DECLARE
  is_trigger boolean := (SELECT prorettype = 'trigger'::regtype FROM pg_proc WHERE oid = funcoid);
BEGIN
  IF funcoid::text = 'plain()' THEN
    RAISE 'plain() is not a plpgsql function' USING ERRCODE = '22023';
  ELSIF funcoid::text = 'commented()' THEN
    relid := '"U"';
  END IF;
  IF is_trigger AND relid = 0::oid THEN
    RAISE 'missing trigger relation'
      USING ERRCODE = '22023', HINT = 'Trigger relation oid must be valid';
  ELSIF NOT is_trigger AND relid <> 0::oid THEN
    RAISE 'function is not trigger' USING ERRCODE = '22023',
      HINT = 'Trigger relation oid must not be valid for non dml trigger function.';
  END IF;
  RETURN QUERY SELECT funcoid::regproc, r.lineno, r.statement, r.sqlstate, r.message, r.detail,
    r.hint, r.level, NULL::int, NULL, NULL
  FROM (VALUES
    ('wrong()', 3, 'SQL statement', '42703', 'column "missing" does not exist', NULL, NULL, 'error'),
    ('unused()', 1, 'DECLARE', '00000', 'unused variable "n"', NULL, NULL, 'warning'),
    ('param(integer)', NULL, NULL, '00000', 'unused parameter "p"', NULL, NULL, 'warning extra'),
    ('advised()', 3, 'SQL statement', '00000', 'too many attributes for target variables',
     'There are less target variables than output columns in query.',
     'Check target variables in SELECT INTO statement', 'warning'),
    ('shared() on t', 1, 'DECLARE', '00000', 'unused variable "n"', NULL, NULL, 'warning'),
    ('shared() on parted', 1, 'DECLARE', '00000', 'unused variable "n"', NULL, NULL, 'warning'),
    ('shared() on part', 1, 'DECLARE', '00000', 'unused variable "n"', NULL, NULL, 'warning'),
    ('shared() on "U"', 3, 'assignment', '42703', 'record "new" has no field "a"', NULL, NULL, 'error'),
    ('commented() on "U"', 3, 'assignment', '42703', 'record "new" has no field "a"', NULL, NULL, 'error'),
    ('audit() on t new added', 5, 'PERFORM', '42P01', 'relation "gone" does not exist', NULL, NULL, 'error'),
    ('audit() on t', 3, 'PERFORM', '42P01', 'relation "added" does not exist', NULL, NULL, 'error'),
    ('evt()', 2, 'PERFORM', '42703', 'column "missing" does not exist', NULL, NULL, 'error')
  ) r (checked, lineno, statement, sqlstate, message, detail, hint, level)
  WHERE r.checked = concat(funcoid::text, ' on ' || nullif(relid, 0::oid)::regclass::text,
                           ' old ' || oldtable, ' new ' || newtable);
END $$;"#,
        );
    }

    #[test]
    fn a_profile_table_escapes_what_plpgsql_check_says() {
        let uri = uri_or_skip!();
        let run = |args: &[&str]| {
            let output = binary().args(args).output().expect("run");
            assert_eq!(code(&output), 0, "{args:?}: {}", stderr(&output));
            stdout(&output)
        };
        // Its own database, because the stand-in changes the catalog.
        let name = format!("ign_check_hostile_{}", std::process::id());
        run(&["query", &uri, "-c", &format!("CREATE DATABASE {name}")]);
        let _fixture = SqlFixture {
            uri: uri.clone(),
            cleanup: format!("DROP DATABASE {name} WITH (FORCE)"),
        };
        let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
        let scratch = format!("{server}/{name}");
        run(&[
            "query",
            &scratch,
            "-c",
            "UPDATE pg_catalog.pg_extension SET extname = 'plpgsql_check',
  extnamespace = 'public'::regnamespace WHERE extname = 'plpgsql';
CREATE FUNCTION found() RETURNS int LANGUAGE sql AS 'SELECT 1';
CREATE FUNCTION failed() RETURNS int LANGUAGE sql AS 'SELECT 1';
CREATE FUNCTION used() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END';
CREATE TABLE \"t\u{1b}[7m\" (a int);
CREATE TRIGGER \"g\u{1b}[7m\" BEFORE INSERT ON \"t\u{1b}[7m\" FOR EACH ROW EXECUTE FUNCTION used();
CREATE FUNCTION plpgsql_check_function_tb(funcoid regprocedure, relid regclass DEFAULT 0,
  oldtable name DEFAULT NULL, newtable name DEFAULT NULL)
RETURNS TABLE(lineno int, statement text, level text, message text, detail text, hint text)
LANGUAGE plpgsql AS $$
BEGIN
  IF funcoid::text = 'failed()' THEN
    RAISE EXCEPTION '%', 'no' || chr(27) || '[2J' || chr(10) || 'forged';
  END IF;
  RETURN QUERY SELECT 1, 'SQL' || chr(27) || '[1m', 'error', 'bad' || chr(27) || '[2J' || chr(10) || 'forged',
    'more' || chr(27) || '[1m', 'try' || chr(27) || '[1m';
END $$;",
        ]);

        for (routine, shown) in [
            (
                "found",
                "\n[ERROR] plpgsql_check [line 1]: bad\\x1B[2J\\nforged\n  Statement: SQL\\x1B[1m\n  \
                 Detail: more\\x1B[1m\n  Hint: try\\x1B[1m\n",
            ),
            (
                "used",
                "\n  Table: public.\"t\\x1B[7m\" (trigger g\\x1B[7m)\n",
            ),
            (
                "failed",
                "\nplpgsql_check failed: no\\x1B[2J\\nforged (SQLSTATE P0001)\n",
            ),
        ] {
            let table = run(&["profile-routine", &scratch, routine]);
            assert!(!table.contains('\u{1b}'), "{table:?}");
            assert!(table.contains(shown), "{shown:?} is not in {table:?}");
        }
    }

    #[test]
    fn a_profile_says_which_analyzer_answered_with_the_real_plpgsql_check() {
        let uri = match std::env::var("IGNATIUS_TEST_PG_PLPGSQL_CHECK_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_PLPGSQL_CHECK_URI is not set");
                return;
            }
        };
        profiles_say_which_analyzer_answered(
            &uri,
            "ign_check_real",
            r#"CREATE SCHEMA "Check Tools"; CREATE EXTENSION plpgsql_check SCHEMA "Check Tools";"#,
        );
    }

    #[test]
    fn reindex_database_names_the_connected_database() {
        let uri = uri_or_skip!();
        let run = |uri: &str, sql: &str| {
            let output = binary()
                .args(["query", uri, "--format", "csv", "-c", sql])
                .output()
                .expect("run");
            assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
            stdout(&output)
        };
        // Its own database, so no other test waits on these locks. The mixed
        // case and hyphens need quoting.
        let name = format!("Ign-Reindex-{}", std::process::id());
        run(&uri, &format!(r#"CREATE DATABASE "{name}""#));
        let _fixture = SqlFixture {
            uri: uri.clone(),
            cleanup: format!(r#"DROP DATABASE "{name}" WITH (FORCE)"#),
        };
        let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
        let scratch = format!("{server}/{name}");
        run(&scratch, "CREATE TABLE t (id int PRIMARY KEY)");
        let filenode = || {
            run(
                &scratch,
                "SELECT pg_relation_filenode('t_pkey'::regclass) AS n",
            )
        };
        let before = filenode();

        // CONCURRENTLY leaves the system catalogs alone on every major version.
        let output = binary()
            .args([
                "maintain",
                &scratch,
                "reindex",
                "--database",
                "--concurrently",
            ])
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_ne!(filenode(), before, "the index was not rebuilt");
    }

    /// Settings that end with a statement limit of one minute, for a live test
    /// that reads the limit from inside the command it runs.
    const ONE_MINUTE_FROM_QUERY: &str = "[query]\nstatement-timeout-ms = 60000\n";

    /// Runs a command that has to succeed, with `config` as its configuration.
    fn succeeds_with_config(config: &str, password: &str, args: &[&str]) -> Output {
        let root = tempfile::tempdir().expect("private configuration");
        std::fs::write(root.path().join("config.toml"), config).expect("write configuration");
        let output = binary()
            .env("IGNATIUS_CONFIG_DIR", root.path())
            .env("PGPASSWORD", password)
            .args(args)
            .output()
            .expect("run");
        assert_eq!(code(&output), 0, "{args:?}: {}", stderr(&output));
        output
    }

    #[test]
    fn maintain_has_no_statement_timeout_unless_one_is_configured() {
        let uri = uri_or_skip!();
        let schema = format!("cli_maintain_limit_{}", std::process::id());
        // Rebuilding or analyzing the index calls the function, which says what
        // the limit is there. Nothing has to run for as long as a limit.
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};
CREATE TABLE {schema}.t (id int);
INSERT INTO {schema}.t VALUES (1);
CREATE FUNCTION {schema}.say_limit(id int) RETURNS int LANGUAGE plpgsql IMMUTABLE AS
$$ BEGIN RAISE NOTICE 'limit=%', current_setting('statement_timeout'); RETURN id; END $$;
CREATE INDEX ON {schema}.t ({schema}.say_limit(id));"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let table = format!("{schema}.t");
        let (_, rest) = uri.split_once("://").expect("a URI");
        let (userinfo, server) = rest.split_once('@').expect("userinfo");
        let (user, password) = userinfo.split_once(':').expect("a password");
        let (host_port, database) = server.split_once('/').expect("a database");
        let (host, port) = host_port.split_once(':').expect("a port");

        let limit = |config: &str, options: &[&str], action: &[&str]| {
            let mut args = vec!["maintain"];
            args.extend(options);
            args.extend(action);
            let output = succeeds_with_config(config, password, &args);
            let said = stderr(&output);
            let mut limits: Vec<_> = said
                .lines()
                .filter_map(|line| Some(line.split_once("limit=")?.1.to_owned()))
                .collect();
            limits.dedup();
            assert_eq!(limits.len(), 1, "{args:?} says one limit: {said}");
            limits.remove(0)
        };

        for action in [
            &["vacuum", "--full", &table][..],
            &["reindex", &table],
            &["analyze", &table],
        ] {
            assert_eq!(limit("", &[&uri], action), "0", "{action:?}");
        }

        // Each layer is added to the ones before it and wins over them.
        let vacuum = ["vacuum", "--full", &table];
        let mut config = ONE_MINUTE_FROM_QUERY.to_owned();
        assert_eq!(limit(&config, &[&uri], &vacuum), "1min", "[query]");
        config.push_str("[connection]\nstatement-timeout-seconds = 120\n");
        assert_eq!(limit(&config, &[&uri], &vacuum), "2min", "[connection]");
        config.push_str(&format!(
            "[profiles.limited]\nhost = \"{host}\"\nport = {port}\ndbname = \"{database}\"\n\
             user = \"{user}\"\nstatement-timeout = \"3m\"\n"
        ));
        assert_eq!(limit(&config, &["@limited"], &vacuum), "3min", "profile");
        for (flag, expected) in [("4m", "4min"), ("0", "0")] {
            let options = ["@limited", "--statement-timeout", flag];
            assert_eq!(limit(&config, &options, &vacuum), expected, "flag {flag}");
        }
    }

    #[test]
    fn run_routine_has_no_statement_timeout_unless_one_is_configured() {
        let uri = uri_or_skip!();
        let schema = format!("cli_routine_limit_{}", std::process::id());
        let _fixture = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};
CREATE FUNCTION {schema}.say_limit() RETURNS void LANGUAGE plpgsql AS
$$ BEGIN RAISE NOTICE 'limit=%', current_setting('statement_timeout'); END $$;"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let routine = format!("{schema}.say_limit");
        let notice = |config: &str, command: &str| {
            let args = [command, &uri, &routine, "--format", "json"];
            let output = succeeds_with_config(config, "", &args);
            let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
            report["notices"][0]["message"].clone()
        };

        assert_eq!(notice("", "run-routine"), "limit=0");
        assert_eq!(notice(ONE_MINUTE_FROM_QUERY, "run-routine"), "limit=1min");
        // Nobody chose the arguments of a profile's sample call, so it stays
        // bounded by profile_routine's 10s sample timeout, and the report says
        // when it was cut off.
        assert_eq!(notice("", "profile-routine"), "limit=10s");
    }

    #[test]
    fn sync_has_no_statement_timeout_unless_one_is_configured() {
        let uri = uri_or_skip!();
        let schema = format!("cli_sync_limit_{}", std::process::id());
        let table = format!("{schema}.t");
        let _source = SqlFixture::seed(
            &uri,
            &format!(
                "CREATE SCHEMA {schema};
CREATE TABLE {table} (id int, written_under text);
INSERT INTO {table} VALUES (1, 'source');"
            ),
            format!("DROP SCHEMA {schema} CASCADE;"),
        );
        let run = |uri: &str, sql: &str| {
            stdout(&succeeds_with_config(
                "",
                "",
                &["query", uri, "--format", "csv", "-c", sql],
            ))
        };
        run(&uri, &format!("CREATE DATABASE {schema}"));
        let _destination = SqlFixture {
            uri: uri.clone(),
            cleanup: format!("DROP DATABASE {schema} WITH (FORCE)"),
        };
        let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
        let destination = format!("{server}/{schema}");
        // The trigger runs inside the destination COPY and keeps what it reads.
        run(
            &destination,
            &format!(
                "CREATE SCHEMA {schema};
CREATE TABLE {table} (id int, written_under text);
CREATE FUNCTION {schema}.keep_limit() RETURNS trigger LANGUAGE plpgsql AS
$$ BEGIN NEW.written_under := current_setting('statement_timeout'); RETURN NEW; END $$;
CREATE TRIGGER keep_limit BEFORE INSERT ON {table}
FOR EACH ROW EXECUTE FUNCTION {schema}.keep_limit();"
            ),
        );

        for (config, expected) in [("", "0"), (ONE_MINUTE_FROM_QUERY, "1min")] {
            succeeds_with_config(
                config,
                "",
                &[
                    "sync",
                    "--source",
                    &uri,
                    "--target",
                    &destination,
                    "--schema",
                    &schema,
                    "--truncate",
                    "--allow-triggers",
                ],
            );
            let copied = run(&destination, &format!("SELECT written_under FROM {table}"));
            assert_eq!(copied.lines().last(), Some(expected), "{copied}");
        }
    }

    /// A database of its own, holding a table whose rebuild sleeps for a minute
    /// and a routine that locks the table and then sleeps as long.
    ///
    /// In the shared database, an `ANALYZE` of everything by another test would
    /// sleep there too. Dropping it with `FORCE` ends whatever still runs in it.
    #[cfg(unix)]
    fn slow_work(uri: &str, name: &str) -> (SqlFixture, String) {
        let created = succeeds_with_config(
            "",
            "",
            &["query", uri, "-c", &format!("CREATE DATABASE {name}")],
        );
        assert_eq!(code(&created), 0);
        let fixture = SqlFixture {
            uri: uri.to_owned(),
            cleanup: format!("DROP DATABASE {name} WITH (FORCE)"),
        };
        let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
        let database = format!("{server}/{name}");
        let key = |body: &str| {
            format!(
                "CREATE OR REPLACE FUNCTION public.key(id int) RETURNS int
LANGUAGE plpgsql IMMUTABLE AS $$ BEGIN {body} RETURN id; END $$;"
            )
        };
        let setup = format!(
            "CREATE TABLE public.{name} (id int);
INSERT INTO public.{name} VALUES (1);
{quick}
CREATE INDEX ON public.{name} (public.key(id));
{slow}
CREATE FUNCTION public.{name}() RETURNS void LANGUAGE plpgsql AS
$$ BEGIN LOCK TABLE public.{name}; PERFORM pg_sleep(60); END $$;",
            quick = key(""),
            slow = key("PERFORM pg_sleep(60);"),
        );
        succeeds_with_config("", "", &["query", &database, "-c", &setup]);
        (fixture, database)
    }

    /// Starts a command and returns once PostgreSQL reports it asleep.
    #[cfg(unix)]
    fn start_slow_work(uri: &str, name: &str, args: &[&str]) -> std::process::Child {
        use std::process::Stdio;

        let mut child = binary()
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        wait_for_server_activity(&mut child, uri, name);
        child
    }

    #[cfg(unix)]
    fn count(uri: &str, sql: &str) -> String {
        let output = succeeds_with_config("", "", &["query", uri, "--format", "csv", "-c", sql]);
        stdout(&output)
            .lines()
            .last()
            .unwrap_or_default()
            .to_owned()
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_stops_maintain_and_run_routine_on_the_server() {
        use std::time::{Duration, Instant};

        let uri = uri_or_skip!();
        let name = format!("cli_cancel_{}", std::process::id());
        let (_fixture, database) = slow_work(&uri, &name);
        let locks = |mode: &str| {
            count(
                &database,
                &format!(
                    "SELECT count(*) AS n FROM pg_locks WHERE granted AND mode = '{mode}' \
                     AND relation = 'public.{name}'::regclass"
                ),
            )
        };
        let running = || {
            count(
                &uri,
                &format!(
                    "SELECT count(*) AS n FROM pg_stat_activity WHERE state <> 'idle' \
                     AND query LIKE '%{name}%' AND pid <> pg_backend_pid()"
                ),
            )
        };

        let table = format!("public.{name}");
        for (args, mode) in [
            (
                vec!["maintain", &database, "vacuum", "--full", &table],
                "AccessExclusiveLock",
            ),
            (vec!["maintain", &database, "reindex", &table], "ShareLock"),
            (
                vec!["run-routine", &database, &table],
                "AccessExclusiveLock",
            ),
        ] {
            let child = start_slow_work(&uri, &name, &args);
            assert_eq!(locks(mode), "1", "{args:?} holds its lock while it runs");
            unsafe_free_interrupt(child.id());
            let output = child.wait_with_output().expect("wait");
            let said = stderr(&output);
            assert_eq!(output.status.code(), Some(8), "{args:?}: {said}");
            assert!(said.contains("Cancellation requested"), "{args:?}: {said}");
            assert!(
                said.contains("canceling statement due to user request"),
                "{args:?} repeats the server's confirmation: {said}"
            );
            // PostgreSQL sends its error just before it lets go. A minute of
            // sleep was left, so nothing but the cancellation explains this.
            let deadline = Instant::now() + Duration::from_secs(30);
            while (running(), locks(mode)) != ("0".to_owned(), "0".to_owned()) {
                assert!(Instant::now() < deadline, "{args:?} is still running");
            }
        }
    }

    /// Relays one connection to the server at `server`, and loses the request to
    /// cancel, which arrives on a second one. It is refused, or it is accepted
    /// and dropped, as by a proxy that does not know what to do with it.
    #[cfg(unix)]
    fn relay_without_cancel(server: String, refuse: bool) -> std::net::SocketAddr {
        use std::io::Read as _;
        use std::net::{TcpListener, TcpStream};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the relay");
        let address = listener.local_addr().expect("relay address");
        std::thread::spawn(move || {
            let (client, _) = listener.accept().expect("the command connects");
            let upstream = TcpStream::connect(server).expect("reach the fixture");
            for (from, to) in [(&client, &upstream), (&upstream, &client)] {
                let (mut from, mut to) = (
                    from.try_clone().expect("relay socket"),
                    to.try_clone().expect("relay socket"),
                );
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(std::net::Shutdown::Write);
                });
            }
            if refuse {
                return;
            }
            while let Ok((mut request, _)) = listener.accept() {
                let _ = request.read(&mut [0; 16]);
            }
        });
        address
    }

    /// A source and a destination database of their own, both holding the table
    /// `public.{name}`. The source has `rows` rows of 1 MB to send, numbered from
    /// 1 and small on disk, and the destination has row 0, which only a committed
    /// sync may touch.
    #[cfg(unix)]
    struct SyncPair {
        name: String,
        source: String,
        destination: String,
        _databases: [SqlFixture; 2],
    }

    #[cfg(unix)]
    impl SyncPair {
        fn new(uri: &str, name: &str, rows: u32, destination_setup: &str) -> Self {
            let (server, _) = uri.rsplit_once('/').expect("fixture URI names a database");
            let create = |role: &str, setup: &str| {
                let database = format!("{name}_{role}");
                let created = format!("CREATE DATABASE {database}");
                succeeds_with_config("", "", &["query", uri, "-c", &created]);
                let fixture = SqlFixture {
                    uri: uri.to_owned(),
                    cleanup: format!("DROP DATABASE {database} WITH (FORCE)"),
                };
                let database = format!("{server}/{database}");
                let setup = format!("CREATE TABLE public.{name} (id int, filler text);\n{setup}");
                succeeds_with_config("", "", &["query", &database, "-c", &setup]);
                (fixture, database)
            };
            let (source_fixture, source) = create(
                "source",
                &format!(
                    "INSERT INTO public.{name}
SELECT id, repeat('x', 1000000) FROM generate_series(1, {rows}) AS id;"
                ),
            );
            let (destination_fixture, destination) = create(
                "destination",
                &format!("INSERT INTO public.{name} VALUES (0, 'kept');\n{destination_setup}"),
            );
            Self {
                name: name.to_owned(),
                source,
                destination,
                _databases: [source_fixture, destination_fixture],
            }
        }

        fn start(&self, destination: &str, extra: &[&str]) -> std::process::Child {
            use std::process::Stdio;

            binary()
                .args(["sync", "--source", &self.source, "--target", destination])
                // Most of these tests hold the copy up with a trigger.
                .arg("--allow-triggers")
                .args(extra)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn")
        }

        /// The rows of the destination table, as a list of their numbers.
        fn kept(&self) -> String {
            count(
                &self.destination,
                &format!(
                    "SELECT string_agg(id::text, ' ' ORDER BY id) AS ids FROM public.{}",
                    self.name
                ),
            )
        }

        /// Sessions in either database that are doing anything, or have a
        /// transaction open, apart from [`Self::hold`]. The server's own workers, such
        /// as autovacuum, are not counted.
        fn working(&self) -> String {
            format!(
                "SELECT count(*) AS n FROM pg_stat_activity WHERE datname LIKE '{}\\_%' \
                 AND state <> 'idle' AND pid <> pg_backend_pid() \
                 AND backend_type = 'client backend' \
                 AND query NOT LIKE 'SELECT /* holder%'",
                self.name
            )
        }

        /// Locks on the table in the database this is asked in.
        fn locks(&self, condition: &str) -> String {
            format!(
                "SELECT count(*) AS n FROM pg_locks WHERE relation = 'public.{}'::regclass \
                 AND database = (SELECT oid FROM pg_database WHERE datname = current_database()) \
                 AND {condition}",
                self.name
            )
        }

        /// Runs `sql` in `database` and keeps its session, and so its locks, for a
        /// minute or until [`Self::release`].
        fn hold(&self, uri: &str, database: &str, sql: &str) -> std::process::Child {
            let sql = format!(
                "BEGIN; {sql}; SELECT /* holder {} */ pg_sleep(60)",
                self.name
            );
            start_slow_work(uri, &self.name, &["query", database, "-c", &sql])
        }

        fn release(&self, uri: &str, mut holder: std::process::Child) {
            let stop = format!(
                "SELECT count(pg_terminate_backend(pid)) AS n FROM pg_stat_activity \
                 WHERE datname LIKE '{}\\_%' AND wait_event = 'PgSleep'",
                self.name
            );
            assert_eq!(count(uri, &stop), "1", "the holder kept its lock until now");
            holder.wait().expect("wait for the holder");
        }
    }

    /// Asks until the count is `expected`. PostgreSQL reports a stop just before
    /// it lets go, so even a confirmed one can take a moment to show.
    #[cfg(unix)]
    fn wait_for_count(uri: &str, sql: &str, expected: &str, what: &str) {
        use std::time::{Duration, Instant};

        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let found = count(uri, sql);
            if found == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{what}: {found}, not {expected}, after half a minute"
            );
        }
    }

    /// A trigger that sleeps for a minute on every row the destination receives.
    #[cfg(unix)]
    fn slow_rows(name: &str) -> String {
        format!(
            "CREATE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql AS
$$ BEGIN PERFORM pg_sleep(60); RETURN NEW; END $$;
CREATE TRIGGER slow BEFORE INSERT ON public.{name}
FOR EACH ROW EXECUTE FUNCTION public.slow();"
        )
    }

    /// Rows for a source `COPY` that cannot end while nobody reads it. With 20 MB
    /// it ended on a hosted Linux runner, and the buffers on the way were seen to
    /// take up to 14 MB here.
    #[cfg(unix)]
    const STUCK_ROWS: u32 = 400;

    /// Both `COPY` statements of a sync into [`slow_rows`], each stuck: one in the
    /// trigger, the other with most of its [`STUCK_ROWS`] unsent.
    #[cfg(unix)]
    fn stuck_copies(name: &str) -> String {
        format!(
            "SELECT count(*) AS n FROM pg_stat_activity WHERE state = 'active' AND \
             (datname, wait_event) IN (('{name}_source', 'ClientWrite'), \
             ('{name}_destination', 'PgSleep')) AND query LIKE 'COPY %{name}%'"
        )
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_stops_both_copies_of_a_sync() {
        let uri = uri_or_skip!();
        let name = format!("cli_sync_copy_{}", std::process::id());
        let pair = SyncPair::new(&uri, &name, STUCK_ROWS, &slow_rows(&name));

        let child = pair.start(&pair.destination, &["--truncate"]);
        wait_for_count(&uri, &stuck_copies(&name), "2", "both copies run");
        assert_eq!(count(&uri, &pair.working()), "2", "and neither has ended");
        let truncated = pair.locks("granted AND mode = 'AccessExclusiveLock'");
        assert_eq!(count(&pair.destination, &truncated), "1");

        unsafe_free_interrupt(child.id());
        let output = child.wait_with_output().expect("wait");
        let said = stderr(&output);
        assert_eq!(output.status.code(), Some(8), "{said}");
        assert!(said.contains("Cancellation requested"), "{said}");
        assert!(said.contains("nothing was committed"), "{said}");
        assert_eq!(stdout(&output), "", "no report of a copy that was undone");

        // Most of a minute of sleep was left, and a sleeping backend does not
        // notice that its client is gone, so only the cancellation explains this.
        wait_for_count(&uri, &pair.working(), "0", "statements still running");
        for database in [&pair.source, &pair.destination] {
            wait_for_count(database, &pair.locks("true"), "0", "locks left behind");
        }
        assert_eq!(pair.kept(), "0", "the truncation and the copy were undone");
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_takes_a_waiting_sync_out_of_the_lock_queue() {
        let uri = uri_or_skip!();
        let name = format!("cli_sync_lock_{}", std::process::id());
        let pair = SyncPair::new(&uri, &name, 1, "");
        let (source, destination) = (&pair.source, &pair.destination);

        for (extra, blocked, held, waiting) in [
            (
                &["--truncate"][..],
                destination,
                "ACCESS SHARE",
                "AccessExclusiveLock",
            ),
            (&[], destination, "ACCESS EXCLUSIVE", "RowExclusiveLock"),
            (&[], source, "ACCESS EXCLUSIVE", "AccessShareLock"),
            (
                &["--dry-run"],
                source,
                "ACCESS EXCLUSIVE",
                "AccessShareLock",
            ),
        ] {
            let holder = pair.hold(
                &uri,
                blocked,
                &format!("LOCK TABLE public.{name} IN {held} MODE"),
            );
            let child = pair.start(destination, extra);
            let queued = pair.locks(&format!("NOT granted AND mode = '{waiting}'"));
            wait_for_count(blocked, &queued, "1", waiting);

            unsafe_free_interrupt(child.id());
            let output = child.wait_with_output().expect("wait");
            let said = stderr(&output);
            assert_eq!(output.status.code(), Some(8), "{waiting}: {said}");
            assert!(said.contains("nothing was committed"), "{waiting}: {said}");

            let queue = pair.locks("NOT granted");
            wait_for_count(blocked, &queue, "0", "requests left in the queue");
            wait_for_count(&uri, &pair.working(), "0", "statements still running");
            if held == "ACCESS SHARE" {
                // The harm of a queued truncation: new readers waited behind it.
                assert_eq!(pair.kept(), "0", "a new reader is served at once");
            }
            // Releasing asserts that the lock was held all along, so the sync
            // did not simply get its turn.
            pair.release(&uri, holder);
            assert_eq!(pair.kept(), "0", "{waiting}: nothing was kept");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_sync_whose_commit_was_sent_is_never_reported_as_cancelled() {
        use std::io::{BufRead as _, BufReader, Read as _};

        let uri = uri_or_skip!();
        let name = format!("cli_sync_commit_{}", std::process::id());
        // The deferred trigger runs inside COMMIT, which then waits for the test.
        let pair = SyncPair::new(
            &uri,
            &name,
            1,
            &format!(
                "CREATE FUNCTION public.wait() RETURNS trigger LANGUAGE plpgsql AS
$$ BEGIN PERFORM pg_advisory_xact_lock(1); RETURN NULL; END $$;
CREATE CONSTRAINT TRIGGER wait AFTER INSERT ON public.{name} DEFERRABLE INITIALLY DEFERRED
FOR EACH ROW EXECUTE FUNCTION public.wait();"
            ),
        );
        let committing = format!(
            "SELECT count(*) AS n FROM pg_stat_activity WHERE datname = '{name}_destination' \
             AND query = 'COMMIT' AND wait_event_type = 'Lock'"
        );

        for (presses, status, kept) in [(1, 0, "0 1"), (2, 4, "0 1 1")] {
            let holder = pair.hold(&uri, &pair.destination, "SELECT pg_advisory_xact_lock(1)");
            let mut child = pair.start(&pair.destination, &[]);
            wait_for_count(&uri, &committing, "1", "the commit waits");

            unsafe_free_interrupt(child.id());
            let mut reader = BufReader::new(child.stderr.take().expect("stderr"));
            let mut said = String::new();
            reader.read_line(&mut said).expect("the first line");
            assert!(said.contains("commit was already sent"), "{said}");
            assert_eq!(count(&uri, &committing), "1", "the commit goes on");

            let mut holder = Some(holder);
            if presses == 1 {
                pair.release(&uri, holder.take().expect("held"));
            } else {
                unsafe_free_interrupt(child.id());
            }
            reader.read_to_string(&mut said).expect("the rest");
            let output = child.wait_with_output().expect("wait");
            assert_eq!(output.status.code(), Some(status), "{said}");
            assert!(!said.contains("Cancel"), "{said}");
            assert!(!said.contains("nothing was committed"), "{said}");
            if presses == 1 {
                assert!(stdout(&output).contains(&name), "it reports the copy");
            } else {
                assert!(said.contains("whether it took effect is unknown"), "{said}");
                pair.release(&uri, holder.take().expect("held"));
            }
            // It took effect both times, so "cancelled" would have been untrue.
            wait_for_count(&uri, &pair.working(), "0", "the commit ends");
            assert_eq!(pair.kept(), kept);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_sync_whose_cancellation_is_lost_is_not_reported_as_cancelled() {
        use std::io::{BufRead as _, BufReader, Read as _};

        let uri = uri_or_skip!();
        let name = format!("cli_sync_lost_{}", std::process::id());
        let pair = SyncPair::new(&uri, &name, STUCK_ROWS, &slow_rows(&name));
        let (scheme_and_user, rest) = pair.destination.split_once('@').expect("userinfo");
        let (server, _) = rest.split_once('/').expect("a database");

        for (refuse, reason) in [
            (true, "could not be delivered"),
            (false, "did not confirm the cancellation"),
        ] {
            let relay = relay_without_cancel(server.to_owned(), refuse);
            let relayed = format!("{scheme_and_user}@{relay}/{name}_destination?sslmode=disable");
            let mut child = pair.start(&relayed, &[]);
            wait_for_count(&uri, &stuck_copies(&name), "2", "both copies run");

            unsafe_free_interrupt(child.id());
            let mut reader = BufReader::new(child.stderr.take().expect("stderr"));
            let mut said = String::new();
            if !refuse {
                // Only a second Ctrl+C ends the wait for an answer.
                reader.read_line(&mut said).expect("the first line");
                assert!(said.contains("Cancellation requested"), "{said}");
                unsafe_free_interrupt(child.id());
            }
            reader.read_to_string(&mut said).expect("the rest");
            let status = child.wait().expect("wait");

            assert_eq!(status.code(), Some(4), "{said}");
            assert!(said.contains(reason), "{said}");
            assert!(said.contains("may still be running"), "{said}");
            assert!(said.contains("destination"), "it says where: {said}");
            assert!(!said.contains("Cancelled"), "{said}");
            // The destination never heard of it. The source did, or lost its reader.
            let stop = format!(
                "SELECT count(pg_terminate_backend(pid)) AS n FROM pg_stat_activity \
                 WHERE datname = '{name}_destination' AND wait_event = 'PgSleep'"
            );
            assert_eq!(count(&uri, &stop), "1", "{said}");
            wait_for_count(&uri, &pair.working(), "0", "statements still running");
            assert_eq!(pair.kept(), "0", "nothing was committed");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_cancellation_postgresql_never_confirms_is_not_reported_as_one() {
        use std::io::{BufRead as _, BufReader, Read as _};

        let uri = uri_or_skip!();
        let name = format!("cli_cancel_lost_{}", std::process::id());
        let (_fixture, database) = slow_work(&uri, &name);
        let (scheme_and_user, server_and_name) = database.split_once('@').expect("userinfo");
        let (server, _) = server_and_name.split_once('/').expect("a database");
        let table = format!("public.{name}");

        for (command, refuse, reason) in [
            ("maintain", true, "could not be delivered"),
            ("maintain", false, "did not confirm the cancellation"),
            ("run-routine", false, "did not confirm the cancellation"),
        ] {
            let relay = relay_without_cancel(server.to_owned(), refuse);
            let relayed = format!("{scheme_and_user}@{relay}/{name}?sslmode=disable");
            let args = match command {
                "maintain" => vec!["maintain", &relayed, "vacuum", "--full", &table],
                _ => vec![command, &relayed, &table],
            };
            let mut child = start_slow_work(&uri, &name, &args);
            unsafe_free_interrupt(child.id());
            let mut reader = BufReader::new(child.stderr.take().expect("stderr"));
            let mut said = String::new();
            if !refuse {
                // Only a second Ctrl+C ends the wait for an answer.
                reader.read_line(&mut said).expect("the first line");
                assert!(said.contains("Cancellation requested"), "{said}");
                unsafe_free_interrupt(child.id());
            }
            reader.read_to_string(&mut said).expect("the rest");
            let status = child.wait().expect("wait");

            assert_eq!(status.code(), Some(4), "{command}: {said}");
            assert!(said.contains(reason), "{command}: {said}");
            assert!(said.contains("may still be running"), "{command}: {said}");
            assert!(!said.contains("Cancelled"), "{command}: {said}");
            // And it is, which is why the client must not say otherwise.
            let stop = format!(
                "SELECT count(pg_terminate_backend(pid)) AS n FROM pg_stat_activity \
                 WHERE state = 'active' AND query LIKE '%{name}%' AND pid <> pg_backend_pid()"
            );
            assert_eq!(count(&uri, &stop), "1", "{command}");
            // The signal is not the end of it, and the next round counts again.
            let left = stop.replace("count(pg_terminate_backend(pid))", "count(*)");
            wait_for_count(&uri, &left, "0", "the statement ends");
        }
    }
}

#[test]
fn history_search_stats_and_export_work_offline_and_enforce_safety_guards() {
    let temp = tempfile::tempdir().expect("tempdir");
    let data_dir = temp.path().join("data");
    std::fs::create_dir_all(&data_dir).expect("create data dir");
    let history_file = data_dir.join("history.jsonl");
    let seed = [
        serde_json::json!({
            "at": "2026-10-01T10:00:00Z",
            "target": "postgres://app:topsecret123@localhost:5432/orders",
            "database": "orders",
            "environment": "local",
            "sql": "SELECT count(*) FROM orders;",
            "outcome": "succeeded",
            "elapsed_ms": 12
        })
        .to_string(),
        serde_json::json!({
            "at": "2026-10-02T12:00:00Z",
            "target": "app@localhost:5432/billing",
            "database": "billing",
            "environment": "staging",
            "sql": "SELECT * FROM invoices WHERE status = 'late';",
            "outcome": "failed",
            "elapsed_ms": 88
        })
        .to_string(),
        serde_json::json!({
            "at": "2026-10-03T12:00:00Z",
            "target": "app@localhost:5432/billing",
            "database": "billing",
            "environment": "staging",
            "sql": "ALTER ROLE app PASSWORD 'never-export-this';",
            "outcome": "succeeded",
            "elapsed_ms": 4
        })
        .to_string(),
    ]
    .join("\n")
        + "\n";
    std::fs::write(&history_file, seed).expect("write seed history");

    let run = |args: &[&str]| {
        binary()
            .env("IGNATIUS_CONFIG_DIR", temp.path().join("config"))
            .env("IGNATIUS_DATA_DIR", &data_dir)
            .args(args)
            .output()
            .expect("run history subcommand")
    };

    // Offline search with database/status/since/json filters
    let search_out = run(&[
        "history",
        "search",
        "invoices",
        "--database",
        "billing",
        "--status",
        "failed",
        "--since",
        "2026-10-02",
        "--json",
    ]);
    assert_eq!(code(&search_out), 0, "{}", stderr(&search_out));
    let search_str = stdout(&search_out);
    assert_eq!(search_str.lines().count(), 1, "{search_str}");
    assert!(search_str.contains("invoices"), "{search_str}");
    assert!(
        !search_str.contains("never-export-this"),
        "credential line must be omitted: {search_str}"
    );

    // Stats JSON summarizes sanitized entries only
    let stats_out = run(&["history", "stats", "--json"]);
    assert_eq!(code(&stats_out), 0, "{}", stderr(&stats_out));
    let stats_json: serde_json::Value =
        serde_json::from_str(&stdout(&stats_out)).expect("valid stats json");
    assert_eq!(stats_json["total"], 2);
    assert_eq!(stats_json["succeeded"], 1);
    assert_eq!(stats_json["failed"], 1);
    assert_eq!(stats_json["max_elapsed_ms"], 88);

    // Export CSV to stdout redacts target passwords and skips credential entries
    let export_csv = run(&["history", "export", "--format", "csv"]);
    assert_eq!(code(&export_csv), 0, "{}", stderr(&export_csv));
    let csv_str = stdout(&export_csv);
    assert!(csv_str.starts_with("at,target,database,environment,outcome,elapsed_ms,sql"));
    assert!(!csv_str.contains("topsecret123"), "{csv_str}");
    assert!(!csv_str.contains("never-export-this"), "{csv_str}");

    // Export --output refuses overwrite without --force and succeeds with --force
    let out_path = temp.path().join("exported.sql");
    let first_write = run(&[
        "history",
        "export",
        "--format",
        "sql",
        "--output",
        out_path.to_str().unwrap(),
    ]);
    assert_eq!(code(&first_write), 0, "{}", stderr(&first_write));
    let exported = std::fs::read_to_string(&out_path).expect("read exported sql");
    assert!(exported.contains("SELECT count(*) FROM orders;"));

    let overwrite_refused = run(&[
        "history",
        "export",
        "--format",
        "sql",
        "--output",
        out_path.to_str().unwrap(),
    ]);
    assert_eq!(code(&overwrite_refused), 2);

    let overwrite_forced = run(&[
        "history",
        "export",
        "--format",
        "jsonl",
        "--output",
        out_path.to_str().unwrap(),
        "--force",
    ]);
    assert_eq!(code(&overwrite_forced), 0, "{}", stderr(&overwrite_forced));

    // Refuses symlink destinations even when --force is passed
    #[cfg(unix)]
    {
        let target_real = temp.path().join("real.txt");
        std::fs::write(&target_real, "keep me").expect("write real");
        let link_path = temp.path().join("link.sql");
        std::os::unix::fs::symlink(&target_real, &link_path).expect("create symlink");
        let symlink_refused = run(&[
            "history",
            "export",
            "--format",
            "sql",
            "--output",
            link_path.to_str().unwrap(),
            "--force",
        ]);
        assert_eq!(code(&symlink_refused), 2);
        assert_eq!(std::fs::read_to_string(&target_real).unwrap(), "keep me");
    }

    // Invalid status/since fail with usage exit code 2
    assert_eq!(code(&run(&["history", "search", "--status", "nope"])), 2);
    assert_eq!(
        code(&run(&["history", "stats", "--since", "bad-timestamp"])),
        2
    );
}

#[test]
fn setup_subcommand_and_no_setup_flag_appear_in_help_surface() {
    let help = binary()
        .args(["setup", "--help"])
        .output()
        .expect("setup help");
    assert_eq!(code(&help), 0);
    let text = stdout(&help);
    assert!(text.contains("--install-font"));
    assert!(text.contains("The MIT License (MIT)"));
    assert!(text.contains("Copyright (c) 2014 Ryan L McIntyre"));

    let top_help = binary().args(["--help"]).output().expect("top help");
    assert_eq!(code(&top_help), 0);
    let top_text = stdout(&top_help);
    assert!(top_text.contains("--no-setup"));
    assert!(top_text.contains("setup"));
}

#[test]
fn a_production_write_hidden_behind_the_string_setting_is_refused_before_connecting() {
    let output = binary()
        .args([
            "query",
            "postgres://synthetic@127.0.0.1:1/synthetic",
            "--environment",
            "production",
            "-c",
            r"SELECT '\''; DELETE FROM t; --'",
        ])
        .output()
        .expect("run");
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    let message = stderr(&output);
    assert!(message.contains("classified as production"), "{message}");
    assert!(
        message.contains("only if standard_conforming_strings is off"),
        "{message}"
    );
}

#[test]
fn import_and_export_refuse_formats_copy_cannot_carry() {
    // Nothing listens on port 1, so exit 4 would mean a connection was tried.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    let directory = tempfile::tempdir().expect("temp dir");
    let source = directory.path().join("rows.txt");
    std::fs::write(&source, "{\"note\":\"x\"}\n").expect("source");
    let source = source.to_str().expect("utf-8 path");
    let existing = directory.path().join("kept.txt");
    std::fs::write(&existing, "kept").expect("existing");
    let existing_path = existing.to_str().expect("utf-8 path");
    let absent = directory.path().join("absent.txt");
    let absent_path = absent.to_str().expect("utf-8 path");

    for (format, import_route, export_route) in [
        ("jsonl", "convert the file to CSV", "--format ndjson"),
        ("sql", "ignatius query --file", "--format insert"),
    ] {
        for (args, route) in [
            (
                vec![
                    "import", uri, "--table", "t", "--file", source, "--format", format,
                ],
                import_route,
            ),
            (
                vec!["export", uri, "SELECT 1", "--format", format],
                export_route,
            ),
            (
                vec![
                    "export",
                    uri,
                    "SELECT 1",
                    "--format",
                    format,
                    "--output",
                    absent_path,
                ],
                export_route,
            ),
            (
                vec![
                    "export",
                    uri,
                    "SELECT 1",
                    "--format",
                    format,
                    "--output",
                    existing_path,
                    "--force",
                ],
                export_route,
            ),
        ] {
            let output = binary().args(&args).output().expect("run");
            let message = stderr(&output);
            assert_eq!(code(&output), 2, "{args:?}: {message}");
            assert!(stdout(&output).is_empty(), "{args:?}");
            assert!(
                message.contains(&format!("does not support --format {format}")),
                "{args:?}: {message}"
            );
            assert!(message.contains(route), "{args:?}: {message}");
        }
    }
    assert!(!absent.exists(), "a refused export must not create a file");
    assert_eq!(std::fs::read_to_string(&existing).expect("read"), "kept");

    for command in ["import", "export"] {
        let help = stdout(&binary().args([command, "--help"]).output().expect("run"));
        assert!(
            help.contains("- csv:") && help.contains("- binary:"),
            "{help}"
        );
        assert!(
            !help.contains("- jsonl") && !help.contains("- sql"),
            "{help}"
        );
    }
}

#[test]
fn an_unreadable_export_argument_is_refused_before_connecting() {
    // Nothing listens on port 1, so exit 4 would mean a connection was tried.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    let directory = tempfile::tempdir().expect("temp dir");
    let kept = directory.path().join("kept.csv");
    std::fs::write(&kept, "kept").expect("existing");
    let path = kept.to_str().expect("utf-8 path");
    for argument in ["\"open", "SELECT 'open", "SELECT 1; SELECT 2"] {
        let output = binary()
            .args(["export", uri, argument, "--output", path, "--force"])
            .output()
            .expect("run");
        assert_eq!(code(&output), 2, "{argument}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{argument}");
        assert!(
            stderr(&output).contains("nothing was sent"),
            "{argument}: {}",
            stderr(&output)
        );
    }
    assert_eq!(std::fs::read_to_string(&kept).expect("read"), "kept");
}

#[test]
fn a_routine_argument_given_twice_is_refused_before_connecting() {
    // Nothing listens on port 1, so exit 4 would mean a connection was tried.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    let output = binary()
        .args(["run-routine", uri, "f", "-a", "n=1", "-a", "n=2"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(stdout(&output).is_empty());
    assert!(
        stderr(&output).contains("n is given twice"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_export_that_writes_to_production_is_refused_until_it_is_asked_for() {
    // Nothing listens on port 1: exit 2 is the refusal, and exit 4 means the
    // guard let the export through to a connection attempt.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic?connect_timeout=2";
    let directory = tempfile::tempdir().expect("temp dir");
    let kept = directory.path().join("kept.csv");
    std::fs::write(&kept, "kept").expect("existing");
    let path = kept.to_str().expect("utf-8 path");
    let export = |argument: &str, extra: &[&str]| {
        binary()
            .args(["export", uri, argument, "--output", path, "--force"])
            .args(extra)
            .output()
            .expect("run")
    };
    let production = ["--environment", "production"];

    let writes = [
        "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
        "/* note */ (with d as (update t set a = 1 returning *) table d)",
        "WITH d AS (INSERT INTO t VALUES (1) RETURNING *) SELECT * FROM d",
    ];
    for argument in writes {
        let refused = export(argument, &production);
        let message = stderr(&refused);
        assert_eq!(code(&refused), 2, "{argument}: {message}");
        assert!(stdout(&refused).is_empty(), "{argument}");
        assert!(message.contains("classified as production"), "{message}");
        assert!(message.contains("--allow-write"), "{message}");

        let allowed = export(argument, &["--environment", "production", "--allow-write"]);
        assert_eq!(code(&allowed), 4, "{argument}: {}", stderr(&allowed));
        let elsewhere = export(argument, &["--environment", "staging"]);
        assert_eq!(code(&elsewhere), 4, "{argument}: {}", stderr(&elsewhere));
    }

    // Reads and tables are never in the way, whatever they are called.
    for argument in [
        "SELECT 1",
        "((SELECT 1))",
        "/* note */ (VALUES (1))",
        "TABLE orders",
        "WITH d AS (SELECT 1) SELECT * FROM d",
        "orders",
        "delete",
        "public.updates",
        "\"drop\"",
    ] {
        let read = export(argument, &production);
        assert_eq!(code(&read), 4, "{argument}: {}", stderr(&read));
    }
    assert_eq!(std::fs::read_to_string(&kept).expect("read"), "kept");
}

#[test]
fn a_malformed_object_name_is_refused_before_connecting() {
    // Nothing listens on port 1, so exit 4 would mean a connection was tried.
    let uri = "postgres://synthetic@127.0.0.1:1/synthetic";
    for name in [r#""open.t"#, r#""s"."t"x"#, r#""a"."b"."c""#, "s."] {
        for args in [
            vec!["ddl", uri, "--object", name],
            vec!["maintain", uri, "vacuum", name],
            vec!["maintain", uri, "analyze", name],
            vec!["maintain", uri, "reindex", name],
            vec!["run-routine", uri, name],
            vec!["profile-routine", uri, name],
        ] {
            let output = binary().args(&args).output().expect("run");
            assert_eq!(code(&output), 2, "{args:?}: {}", stderr(&output));
            assert!(stdout(&output).is_empty(), "{args:?}");
            assert!(
                stderr(&output).contains("cannot read the name"),
                "{args:?}: {}",
                stderr(&output)
            );
        }
    }
}

#[test]
fn a_log_that_cannot_start_says_so_and_changes_nothing_else() {
    for (level, warns) in [("verbose", true), ("debug", false)] {
        let output = binary()
            .env("IGNATIUS_LOG", level)
            .args(["config", "paths"])
            .output()
            .expect("run ignatius config paths");
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_eq!(
            stderr(&output).contains("no log is written: IGNATIUS_LOG must be one of"),
            warns,
            "{level}: {}",
            stderr(&output)
        );
    }
}

/// Runs a command whose reader has gone before it prints, as `| head -1` can do.
fn without_a_reader(args: &[&str]) -> Output {
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    binary()
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(writer)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run without a reader")
        .wait_with_output()
        .expect("wait for it")
}

#[test]
fn a_reader_that_leaves_early_does_not_make_a_printed_answer_fail() {
    for args in [
        &["completion", "bash"][..],
        &["completion", "elvish"],
        &["completion", "fish"],
        &["completion", "powershell"],
        &["completion", "zsh"],
        &["--help"],
        &["query", "--help"],
        &["--version"],
        &["version"],
        &["version", "--verbose"],
        &["config", "paths"],
        &["config", "show"],
        &["config", "validate"],
        &["queries", "list", "--format", "json"],
        &["snippet", "list"],
        &["doctor"],
        &["doctor", "--json"],
    ] {
        let read = binary().args(args).output().expect("run with a reader");
        let left = without_a_reader(args);
        assert_eq!(code(&read), 0, "{args:?}: {}", stderr(&read));
        assert_eq!(code(&left), 0, "{args:?}: {}", stderr(&left));
        assert_eq!(stderr(&left), stderr(&read), "{args:?}");
    }
}

/// The exit code is an answer too, and `set -o pipefail` reads it.
#[test]
fn a_reader_that_leaves_early_does_not_hide_a_finding() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("unsafe.sql");
    std::fs::write(&file, "DELETE FROM orders;\n").expect("write the SQL");
    let args = [
        "lint",
        file.to_str().expect("a path"),
        "--fail-on",
        "warning",
    ];
    let read = binary().args(args).output().expect("run with a reader");
    assert_ne!(code(&read), 0, "{}", stdout(&read));
    let left = without_a_reader(&args);
    assert_eq!(code(&left), code(&read), "{}", stderr(&left));
}

#[test]
fn live_reports_end_quietly_when_their_reader_leaves_early() {
    let uri = env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    let dir = tempfile::tempdir().expect("a folder");
    std::fs::write(dir.path().join("0001_a.sql"), "SELECT 1;\n").expect("a migration");
    let migrations = dir.path().to_str().expect("a path");
    let dump = dir.path().join("never-written.dump");
    let dump = dump.to_str().expect("a path");
    for args in [
        &["ddl", uri.as_str(), "public.orders"][..],
        &["seed", &uri, "--table", "public.orders"],
        &["migrate", "status", &uri, "--dir", migrations],
        &["migrate", "plan", &uri, "--dir", migrations],
        &["backup", &uri, "-o", dump, "--dry-run"],
        &["diagram", &uri],
        &["docs", &uri],
        &["activity", &uri],
        &["audit", &uri],
        &["growth", &uri],
        &["partition", "status", &uri],
        &["profile-queries", &uri],
        &["index-advisor", &uri],
        &["wal-stats", &uri],
        &["pool-stats", &uri],
        &["mask-rules", &uri],
        &["connect", "--check", &uri],
    ] {
        let read = binary().args(args).output().expect("run with a reader");
        let left = without_a_reader(args);
        assert_eq!(code(&read), 0, "{args:?}: {}", stderr(&read));
        assert_eq!(code(&left), 0, "{args:?}: {}", stderr(&left));
        assert!(
            !stderr(&left).contains("Internal error"),
            "{args:?}: {}",
            stderr(&left)
        );
    }
}

/// Work that is done has the exit code of that work, also when nobody reads what the
/// command says about it, on stdout or on stderr. Work that failed keeps its own.
#[test]
fn live_changes_end_with_the_code_of_their_work_when_their_reader_leaves_early() {
    let uri = env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    let schema = format!("ig_reader_{}", std::process::id());
    let run = |sql: &str| {
        let ran = binary()
            .args(["query", &uri, "-c", sql, "--format", "csv", "--no-header"])
            .output()
            .expect("run SQL");
        assert_eq!(code(&ran), 0, "{sql}: {}", stderr(&ran));
        stdout(&ran).trim().to_owned()
    };
    run(&format!(
        "DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema}; \
         CREATE TABLE {schema}.seeded (id int PRIMARY KEY, note text); \
         CREATE TABLE {schema}.imported (id int); \
         CREATE FUNCTION {schema}.f() RETURNS int LANGUAGE sql AS 'SELECT 1'"
    ));
    let dir = tempfile::tempdir().expect("a folder");
    let path = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).expect("write the file");
        path.to_str().expect("a path").to_owned()
    };
    let csv = path("rows.csv", "id\n41\n");
    let runbook = path(
        "book.md",
        &format!(
            "```sql\nINSERT INTO {schema}.imported VALUES (7);\n```\n```sql\nSELECT 1 / 0;\n```\n"
        ),
    );
    let function = format!("{schema}.f");
    let seeded = format!("{schema}.seeded");
    let insert = format!("INSERT INTO {schema}.imported VALUES (8); SELECT 1 / 0");
    let cases: [(&[&str], i32); 12] = [
        (
            &[
                "import", &uri, "--schema", &schema, "--table", "imported", "--file", &csv,
            ],
            0,
        ),
        (
            &["seed", &uri, "--insert", "--table", &seeded, "--rows", "3"],
            0,
        ),
        (&["maintain", &uri, "vacuum", &seeded], 0),
        (&["maintain", &uri, "analyze", &seeded], 0),
        (&["maintain", &uri, "reindex", &seeded], 0),
        (&["maintain", &uri, "progress"], 0),
        (&["notify", &uri, "ig_reader", "gone"], 0),
        (&["run-routine", &uri, &function], 0),
        (&["profile-routine", &uri, &function], 0),
        (
            &["sync", "--source", &uri, "--schema", &schema, "--dry-run"],
            0,
        ),
        (&["runbook", "--file", &runbook, &uri, "--allow-writes"], 1),
        (&["query", &uri, "-c", &insert], 7),
    ];
    for (args, expected) in cases {
        let (reader, writer) = std::io::pipe().expect("a pipe");
        drop(reader);
        // As `2>&1 | head -1`.
        let both = binary()
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(writer.try_clone().expect("the same pipe"))
            .stderr(writer)
            .status()
            .expect("run without a reader");
        assert_eq!(both.code(), Some(expected), "{args:?}, both gone");
        if args[0] == "seed" {
            run(&format!("TRUNCATE {schema}.seeded"));
        }
        let left = without_a_reader(args);
        assert_eq!(code(&left), expected, "{args:?}: {}", stderr(&left));
        assert!(!stderr(&left).contains("Broken pipe"), "{}", stderr(&left));
    }
    let count = |what: &str| run(&format!("SELECT count(*) FROM {schema}.{what}"));
    assert_eq!(count("imported WHERE id = 41"), "2");
    assert_eq!(count("imported WHERE id = 7"), "2");
    assert_eq!(count("seeded"), "3");

    let migrations = dir.path().join("migrations");
    std::fs::create_dir(&migrations).expect("a folder");
    std::fs::write(
        migrations.join("0001_reader.sql"),
        "CREATE TABLE public.reader_applied (id int);\n",
    )
    .expect("a migration");
    // The ledger is one for each database, so this needs its own.
    run(&format!("DROP SCHEMA {schema} CASCADE"));
    run(&format!("CREATE DATABASE {schema}"));
    let (server, tail) = uri.rsplit_once('/').expect("a database in the URI");
    let options = tail
        .split_once('?')
        .map_or_else(String::new, |(_, o)| format!("?{o}"));
    let own = format!("{server}/{schema}{options}");
    let migrations = migrations.to_str().expect("a path");
    for dry_run in [true, false] {
        let mut args = vec!["migrate", "apply", &own, "--dir", migrations];
        args.extend(dry_run.then_some("--dry-run"));
        let left = without_a_reader(&args);
        assert_eq!(code(&left), 0, "{args:?}: {}", stderr(&left));
        let applied = binary()
            .args(["query", &own, "--format", "csv", "--no-header", "-c"])
            .arg("SELECT to_regclass('public.reader_applied') IS NULL")
            .output()
            .expect("look for the table");
        let missing = if dry_run { "t" } else { "f" };
        assert_eq!(stdout(&applied).trim(), missing, "{}", stderr(&applied));
    }
    run(&format!("DROP DATABASE {schema} WITH (FORCE)"));
}

/// PostgreSQL itself carries these out in a read-only session.
#[test]
fn live_read_only_refuses_the_commands_that_postgresql_runs_all_the_same() {
    let uri = env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    let dir = tempfile::tempdir().expect("a folder");
    let query = |sql: &str, options: &[&str]| {
        binary()
            .args(["query", &uri, "-c", sql])
            .args(options)
            .output()
            .expect("run a query")
    };
    // A catalogue table, so that nothing has to be made for it.
    for (sql, command) in [
        ("VACUUM pg_catalog.pg_am", "VACUUM"),
        ("ANALYSE pg_catalog.pg_am", "ANALYZE"),
        ("/* now */ REINDEX TABLE pg_catalog.pg_am", "REINDEX"),
        ("CLUSTER", "CLUSTER"),
        ("CHECKPOINT", "CHECKPOINT"),
        ("ALTER SYSTEM RESET work_mem", "ALTER SYSTEM"),
        ("SELECT 1; VACUUM pg_catalog.pg_am", "VACUUM"),
    ] {
        let refused = query(sql, &["--read-only"]);
        assert_eq!(code(&refused), 2, "{sql}: {}", stderr(&refused));
        let expected = format!("refusing {command} on a read-only session; it was not sent");
        assert!(stderr(&refused).contains(&expected), "{}", stderr(&refused));
    }
    // The session decides, not the option alone.
    let on = "SET default_transaction_read_only = on; REINDEX TABLE pg_catalog.pg_am";
    assert_eq!(code(&query(on, &[])), 2);
    for allowed in [
        "EXPLAIN ANALYZE SELECT 1",
        "SHOW work_mem",
        "SET default_transaction_read_only = off; ANALYZE pg_catalog.pg_am",
    ] {
        let ran = query(allowed, &["--read-only"]);
        assert_eq!(code(&ran), 0, "{allowed}: {}", stderr(&ran));
    }
    let ran = query("ANALYZE pg_catalog.pg_am", &[]);
    assert_eq!(code(&ran), 0, "{}", stderr(&ran));

    let output = dir.path().join("rows.csv");
    let streamed = query(
        "ANALYZE pg_catalog.pg_am",
        &[
            "--read-only",
            "--format",
            "csv",
            "--output",
            output.to_str().expect("a path"),
        ],
    );
    assert_eq!(code(&streamed), 9, "{}", stderr(&streamed));
    assert!(stderr(&streamed).contains("refusing ANALYZE"));

    let book = dir.path().join("book.md");
    std::fs::write(&book, "```sql\nCHECKPOINT;\n```\n```sql\nSELECT 1;\n```\n").expect("write");
    let book = book.to_str().expect("a path");
    let runbook = ["runbook", "--file", book, &uri, "--allow-writes"];
    let ran = binary()
        .args(runbook)
        .arg("--read-only")
        .output()
        .expect("run a runbook");
    assert_eq!(code(&ran), 1, "{}", stdout(&ran));
    assert!(
        stdout(&ran).contains("refusing CHECKPOINT"),
        "{}",
        stdout(&ran)
    );
    assert!(
        stdout(&ran).contains("passed=1 failed=1"),
        "{}",
        stdout(&ran)
    );

    let bench = binary()
        .args(["bench", &uri, "--read-only", "--no-rollback", "--runs", "1"])
        .args(["-c", "ANALYZE pg_catalog.pg_am"])
        .output()
        .expect("run a benchmark");
    assert_eq!(code(&bench), 2, "{}", stderr(&bench));
    assert!(
        stderr(&bench).contains("refusing ANALYZE"),
        "{}",
        stderr(&bench)
    );
}

/// An empty report would say that PostgreSQL's own schemas were looked at.
#[test]
fn live_reports_refuse_the_schemas_that_they_leave_out() {
    let uri = env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    for report in [
        &["audit"][..],
        &["diagram"],
        &["growth"],
        &["partition", "status"],
    ] {
        for schema in ["information_schema", "pg_catalog", "pg_toast"] {
            let refused = binary()
                .args(report)
                .args([&uri, "--schema", schema])
                .output()
                .expect("run a report");
            assert_eq!(
                code(&refused),
                2,
                "{report:?} {schema}: {}",
                stdout(&refused)
            );
            assert_eq!(stdout(&refused), "", "{report:?} {schema}");
            assert!(
                stderr(&refused).contains("this report does not cover it"),
                "{report:?} {schema}: {}",
                stderr(&refused)
            );
        }
    }
}

/// `psql` refuses it, and a limit that nobody chose is no better for a script.
#[test]
fn an_empty_connect_timeout_in_the_environment_is_refused() {
    let output = binary()
        .env("PGCONNECT_TIMEOUT", "")
        .args([
            "query",
            "postgres://someone@127.0.0.1:1/nothing",
            "-c",
            "SELECT 1",
        ])
        .output()
        .expect("run a query");
    assert_eq!(code(&output), 3, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("invalid connect_timeout \"\""),
        "{}",
        stderr(&output)
    );
}

/// Every other error is still an error, and never a panic.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_still_fails_a_completion_script() {
    for args in [&["completion", "bash"][..], &["version"]] {
        let full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("open /dev/full");
        let output = binary().args(args).stdout(full).output().expect("run");
        assert_eq!(code(&output), 70, "{args:?}: {}", stderr(&output));
        assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
    }
}
