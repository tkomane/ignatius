//! Small promises that the release branches left open.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run the ones that need a server. Without it
//! they skip.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

/// A name no other test or run uses.
fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "ig_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn ignatius(arguments: &[&str]) -> Output {
    let state = tempfile::tempdir().expect("private directories");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"));
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGOPTIONS",
        "PGSERVICE",
    ] {
        command.env_remove(key);
    }
    command
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius")
}

/// Runs SQL that must succeed, and gives its last result as CSV without a header.
fn run(uri: &str, sql: &str) -> String {
    let output = ignatius(&["query", uri, "--format", "csv", "--no-header", "-c", sql]);
    assert_eq!(output.status.code(), Some(0), "{sql}\n{}", stderr(&output));
    stdout(&output).trim_end().to_owned()
}

/// A schema that is dropped again when the test ends.
struct Schema {
    uri: String,
    name: String,
}

impl Schema {
    fn new(kind: &str) -> Option<Self> {
        let uri = uri_or_skip()?;
        let name = unique(kind);
        run(&uri, &format!("CREATE SCHEMA {name}"));
        Some(Self { uri, name })
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        ignatius(&[
            "query",
            &self.uri,
            "-c",
            &format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name),
        ]);
    }
}

/// Without the lookup the names of the built-in types are still known.
#[test]
fn a_result_in_a_transaction_names_its_built_in_types() {
    use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};

    let Some(schema) = Schema::new("types") else {
        return;
    };
    let name = &schema.name;
    run(
        &schema.uri,
        &format!("CREATE TYPE {name}.mood AS ENUM ('ok')"),
    );
    let target = resolve(
        Some(&schema.uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &ignatius::config::Config::default().connection,
    )
    .expect("target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        let limit = std::time::Duration::from_secs(30);
        let session = ignatius::postgres::session::connect(&target, limit)
            .await
            .expect("connect");
        let types = async |before: &str| {
            let sql = format!("{before} SELECT 1 AS a, '{{}}'::jsonb AS b, 'ok'::{name}.mood AS c");
            let job = ignatius::query::result::JobId(1);
            let mut execution = session.execute(&sql, 10, job).await;
            let statement = execution.statements.pop().expect("a result");
            statement.result_set.expect("rows").column_types
        };
        let known = |types: &[Option<&str>]| -> Vec<Option<String>> {
            types.iter().map(|name| name.map(str::to_owned)).collect()
        };
        let outside = types("").await;
        assert_eq!(outside, known(&[Some("int4"), Some("jsonb"), Some("mood")]));
        let inside = types("BEGIN;").await;
        assert_eq!(inside, known(&[Some("int4"), Some("jsonb"), None]));
    });
}

/// The client looks up the types of a result with a request of its own. The
/// statement here changes the `search_path`, so that request cannot find the
/// table. Sent inside the transaction, it would end it.
#[test]
fn a_type_lookup_never_ends_the_transaction_of_the_user() {
    let Some(schema) = Schema::new("tx") else {
        return;
    };
    let (uri, name) = (&schema.uri, &schema.name);
    run(uri, &format!("CREATE TABLE {name}.t (id int)"));
    let output = ignatius(&[
        "query",
        uri,
        "-c",
        &format!(
            "SET search_path = {name}; BEGIN; INSERT INTO t VALUES (3); \
             SELECT set_config('search_path', 'pg_catalog', true) FROM t; COMMIT"
        ),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(run(uri, &format!("SELECT id FROM {name}.t")), "3");
}

/// `;` ends the statements inside the body, not the one that creates the
/// routine. `ddl` writes such bodies, so its script must run too.
#[test]
fn a_function_with_an_sql_body_can_be_created_and_copied() {
    let Some(schema) = Schema::new("body") else {
        return;
    };
    let (uri, name) = (&schema.uri, &schema.name);
    let answer = run(
        uri,
        &format!(
            "CREATE FUNCTION {name}.f(a int) RETURNS int BEGIN ATOMIC \
                 SELECT 1; SELECT CASE WHEN a > 0 THEN a * 2 ELSE 0 END; END; \
             SELECT {name}.f(21)"
        ),
    );
    assert_eq!(answer, "42");
    let script = ignatius(&["ddl", uri, "--schema", name]);
    let script = stdout(&script);
    assert!(script.contains("BEGIN ATOMIC"), "{script}");
    run(uri, &format!("DROP FUNCTION {name}.f(int)"));
    // The space keeps a script that opens with a comment from reading as an option.
    run(uri, &format!(" {script}"));
    assert_eq!(run(uri, &format!("SELECT {name}.f(21)")), "42");
}

/// A finished export is moved over its name. Over a pipe or a device that would
/// remove it.
#[cfg(unix)]
#[test]
fn a_forced_export_does_not_replace_a_link() {
    let Some(uri) = uri_or_skip() else { return };
    let directory = tempfile::tempdir().expect("private directory");
    let file = directory.path().join("file.csv");
    std::fs::write(&file, "kept").expect("write");
    let link = directory.path().join("link.csv");
    std::os::unix::fs::symlink(&file, &link).expect("link");
    let path = link.to_str().expect("UTF-8");
    for arguments in [
        vec!["query", &uri, "-c", "SELECT 1", "--format", "csv"],
        vec!["export", &uri, "SELECT 1"],
        vec!["ddl", &uri],
    ] {
        let output = ignatius(&[&arguments[..], &["--output", path, "--force"]].concat());
        assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
        assert!(stderr(&output).contains("is a link"), "{}", stderr(&output));
    }
    assert!(link.symlink_metadata().expect("still there").is_symlink());
    assert_eq!(std::fs::read(&file).expect("read"), b"kept");
}

#[test]
fn a_notification_to_production_needs_the_same_flag_as_a_typed_one() {
    let nowhere = "postgres://app@127.0.0.1:1/orders";
    for arguments in [
        vec!["notify", nowhere, "events", "hello"],
        vec!["query", nowhere, "-c", "NOTIFY events, 'hello'"],
    ] {
        let production = [&arguments[..], &["--environment", "production"]].concat();
        let refused = ignatius(&production);
        assert_eq!(refused.status.code(), Some(2), "{}", stderr(&refused));
        assert!(
            stderr(&refused).contains("--allow-write"),
            "{}",
            stderr(&refused)
        );
        // Both then go on to the server, which is not there.
        for allowed in [
            [&production[..], &["--allow-write"]].concat(),
            arguments.clone(),
        ] {
            let sent = ignatius(&allowed);
            assert_eq!(sent.status.code(), Some(4), "{}", stderr(&sent));
        }
    }
}

#[test]
fn tables_of_one_name_in_two_schemas_each_keep_their_masked_view() {
    let (Some(one), Some(two)) = (Schema::new("mask"), Schema::new("mask")) else {
        return;
    };
    let uri = &one.uri;
    let mut script = String::new();
    for (schema, id) in [(&one, 1), (&two, 2)] {
        let name = &schema.name;
        run(
            uri,
            &format!(
                "CREATE TABLE {name}.people (id int, email text); \
                 INSERT INTO {name}.people VALUES ({id}, 'someone@example.com')"
            ),
        );
        let rules = ignatius(&["mask-rules", uri, "--schema", name, "--format", "sql"]);
        assert_eq!(rules.status.code(), Some(0), "{}", stderr(&rules));
        script.push_str(&stdout(&rules));
    }
    run(uri, &format!(" {script}"));
    for (schema, id) in [(&one, "1"), (&two, "2")] {
        assert_eq!(
            run(
                uri,
                &format!("SELECT id FROM {}.masked_people", schema.name)
            ),
            id
        );
    }
}
