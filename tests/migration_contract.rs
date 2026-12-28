//! Acceptance contract for Feature 045: migration runner and ledger.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard};

/// The ledger and probe tables are shared by every test in this process; the
/// tests serialize their database work rather than trying to out-parallel each
/// other on one disposable server.
static DB_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    DB_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn binary(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command.env("IGNATIUS_CONFIG_DIR", root);
    command.env("IGNATIUS_DATA_DIR", root.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
        "PGPASSFILE",
    ] {
        command.env_remove(key);
    }
    command
}

fn root() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ignatius-migrate-contract-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create temp root");
    dir
}

fn uri_or_skip() -> String {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => uri,
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            String::new()
        }
    }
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

fn cleanup(uri: &str, migrations: &Path) {
    let sql = "DROP SCHEMA IF EXISTS ignatius_mig_other CASCADE; \
               DROP TABLE IF EXISTS ignatius_schema_migrations; \
               DROP TABLE IF EXISTS ignatius_mig_alpha; \
               DROP TABLE IF EXISTS ignatius_mig_beta; \
               DROP TABLE IF EXISTS ignatius_mig_gamma;";
    let dir = root();
    let output = binary(&dir)
        .args(["query", uri, "-c", sql])
        .output()
        .expect("cleanup query");
    assert_eq!(code(&output), 0, "cleanup: {}", stderr(&output));
    for entry in std::fs::read_dir(migrations)
        .into_iter()
        .flatten()
        .flatten()
    {
        let _ = std::fs::remove_file(entry.path());
    }
}

fn write_migration(dir: &Path, name: &str, sql: &str) {
    std::fs::write(dir.join(name), sql).expect("write migration");
}

#[test]
fn apply_is_ordered_ledgered_and_idempotent() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TABLE ignatius_mig_alpha (id integer PRIMARY KEY);",
    );
    write_migration(
        &dir,
        "9002_beta.sql",
        "CREATE TABLE ignatius_mig_beta (id integer PRIMARY KEY);",
    );

    let status = binary(&state)
        .args(["migrate", "status", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("status");
    assert_eq!(code(&status), 0, "{}", stderr(&status));
    assert!(stdout(&status).contains("pending"), "{}", stdout(&status));

    let status_json = binary(&state)
        .args(["migrate", "status", &uri, "--dir"])
        .arg(&dir)
        .args(["--format", "json"])
        .output()
        .expect("status json");
    assert_eq!(code(&status_json), 0, "{}", stderr(&status_json));
    let value: serde_json::Value =
        serde_json::from_str(&stdout(&status_json)).expect("valid status json");
    assert_eq!(value["pending"], 2);
    assert_eq!(value["clean"], true);

    let apply = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("apply");
    assert_eq!(code(&apply), 0, "{}", stderr(&apply));
    assert!(stdout(&apply).contains("9001"), "{}", stdout(&apply));
    assert!(stdout(&apply).contains("9002"), "{}", stdout(&apply));

    let count = binary(&state)
        .args([
            "query",
            &uri,
            "-c",
            "SELECT count(*) FROM ignatius_schema_migrations",
            "--format",
            "csv",
        ])
        .output()
        .expect("ledger count");
    assert_eq!(code(&count), 0, "{}", stderr(&count));
    assert_eq!(stdout(&count), "count\n2\n");

    let second = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("second apply");
    assert_eq!(code(&second), 0, "{}", stderr(&second));
    assert!(
        stdout(&second).contains("No pending migrations were applied."),
        "{}",
        stdout(&second)
    );

    let verify = binary(&state)
        .args(["migrate", "verify", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("verify");
    assert_eq!(code(&verify), 0, "{}", stderr(&verify));
    assert!(stdout(&verify).contains("matches 2 file(s)"));
    cleanup(&uri, &dir);
}

#[test]
fn an_edited_applied_migration_is_refused_before_any_write() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TABLE ignatius_mig_alpha (id integer PRIMARY KEY);",
    );
    let first = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("apply");
    assert_eq!(code(&first), 0, "{}", stderr(&first));

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TABLE ignatius_mig_alpha (id integer PRIMARY KEY, note text);",
    );
    let verify = binary(&state)
        .args(["migrate", "verify", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("verify");
    assert_eq!(code(&verify), 1, "{}", stderr(&verify));
    assert!(stderr(&verify).contains("drifted: 9001"));

    let dry = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .arg("--dry-run")
        .output()
        .expect("dry run drift");
    assert_eq!(
        code(&dry),
        2,
        "a dry run must not bless a drifted ledger: {}",
        stderr(&dry)
    );
    assert!(stderr(&dry).contains("does not match the files"));

    write_migration(
        &dir,
        "9002_beta.sql",
        "CREATE TABLE ignatius_mig_beta (id integer PRIMARY KEY);",
    );
    let apply = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("apply drift");
    assert_eq!(code(&apply), 2, "{}", stderr(&apply));
    assert!(stderr(&apply).contains("does not match the files"));
    let beta = binary(&state)
        .args([
            "query",
            &uri,
            "-c",
            "SELECT to_regclass('public.ignatius_mig_beta')::text",
            "--format",
            "csv",
        ])
        .output()
        .expect("beta probe");
    assert_eq!(stdout(&beta), "to_regclass\n\n", "no migration ran");
    cleanup(&uri, &dir);
}

#[test]
fn a_failed_migration_rolls_back_and_leaves_no_ledger_row() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_gamma.sql",
        "CREATE TABLE ignatius_mig_gamma (id integer); \
         INSERT INTO no_such_table VALUES (1);",
    );
    let apply = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("apply");
    assert_eq!(code(&apply), 7, "{}", stderr(&apply));
    assert!(stderr(&apply).contains("9001"), "{}", stderr(&apply));

    let gamma = binary(&state)
        .args([
            "query",
            &uri,
            "-c",
            "SELECT to_regclass('public.ignatius_mig_gamma')::text",
            "--format",
            "csv",
        ])
        .output()
        .expect("gamma probe");
    assert_eq!(
        stdout(&gamma),
        "to_regclass\n\n",
        "the prefix was rolled back"
    );

    let ledger = binary(&state)
        .args([
            "query",
            &uri,
            "-c",
            "SELECT count(*) FROM ignatius_schema_migrations",
            "--format",
            "csv",
        ])
        .output()
        .expect("ledger probe");
    assert_eq!(stdout(&ledger), "count\n0\n");
    cleanup(&uri, &dir);
}

#[test]
fn dry_run_and_transaction_control_never_write() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TABLE ignatius_mig_alpha (id integer);",
    );
    let dry = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .arg("--dry-run")
        .output()
        .expect("dry run");
    assert_eq!(code(&dry), 0, "{}", stderr(&dry));
    assert!(stdout(&dry).contains("CREATE TABLE ignatius_mig_alpha"));
    assert!(stderr(&dry).contains("nothing was applied"));
    let alpha = binary(&state)
        .args([
            "query",
            &uri,
            "-c",
            "SELECT to_regclass('public.ignatius_mig_alpha')::text",
            "--format",
            "csv",
        ])
        .output()
        .expect("alpha probe");
    assert_eq!(stdout(&alpha), "to_regclass\n\n");

    write_migration(
        &dir,
        "9001_alpha.sql",
        "BEGIN; CREATE TABLE ignatius_mig_alpha (id integer); COMMIT;",
    );
    let refused = binary(&state)
        .args(["migrate", "apply", &uri, "--dir"])
        .arg(&dir)
        .output()
        .expect("transaction control");
    assert_eq!(code(&refused), 2, "{}", stderr(&refused));
    assert!(stderr(&refused).contains("contains transaction control"));
    let alpha = binary(&state)
        .args([
            "query",
            &uri,
            "-c",
            "SELECT to_regclass('public.ignatius_mig_alpha')::text",
            "--format",
            "csv",
        ])
        .output()
        .expect("alpha probe");
    assert_eq!(stdout(&alpha), "to_regclass\n\n");
    cleanup(&uri, &dir);
}

/// One value from the server, read outside the migration runner.
fn value(uri: &str, sql: &str) -> String {
    let output = binary(&root())
        .args(["query", uri, "-c", sql, "--format", "csv", "--no-header"])
        .output()
        .expect("probe");
    assert_eq!(code(&output), 0, "{sql}: {}", stderr(&output));
    stdout(&output).trim_end().to_owned()
}

fn migrate(state: &Path, action: &str, uri: &str, dir: &Path, options: &[&str]) -> Output {
    binary(state)
        .args(["migrate", action, uri, "--dir"])
        .arg(dir)
        .args(options)
        .output()
        .expect("migrate")
}

#[test]
fn every_file_starts_with_the_settings_and_role_the_run_started_with() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_settings.sql",
        "CREATE SCHEMA ignatius_mig_other; \
         SET search_path TO ignatius_mig_other; \
         SET statement_timeout = '7s'; \
         SET session_replication_role = replica; \
         SET ignatius_test.tenant = 'x'; \
         SET ROLE pg_monitor;",
    );
    write_migration(
        &dir,
        "9002_probe.sql",
        "CREATE TABLE ignatius_mig_alpha AS SELECT concat_ws(',', \
             current_user = session_user, current_setting('statement_timeout'), \
             current_setting('session_replication_role'), \
             coalesce(current_setting('ignatius_test.tenant', true), ''), \
             current_setting('lock_timeout')) AS seen;",
    );
    // What a dump writes.
    write_migration(
        &dir,
        "9003_dump.sql",
        "SELECT pg_catalog.set_config('search_path', '', false); \
         CREATE TABLE public.ignatius_mig_beta (id integer);",
    );
    let apply = migrate(&state, "apply", &uri, &dir, &[]);
    assert_eq!(code(&apply), 0, "{}", stderr(&apply));
    assert_eq!(
        value(&uri, "SELECT seen FROM public.ignatius_mig_alpha"),
        "\"t,0,origin,,5s\""
    );
    assert_eq!(
        value(
            &uri,
            "SELECT count(*) FROM public.ignatius_schema_migrations"
        ),
        "3"
    );
    cleanup(&uri, &dir);
}

#[test]
fn transaction_control_is_refused_before_any_file_runs() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TEMP TABLE x (release integer) ON COMMIT DROP; \
         CREATE TABLE ignatius_mig_alpha (id integer);",
    );
    for word in ["ABORT", "END", "ROLLBACK", "START TRANSACTION"] {
        write_migration(
            &dir,
            "9002_beta.sql",
            &format!("CREATE TABLE ignatius_mig_beta (id integer);\n{word};"),
        );
        for options in [&[][..], &["--dry-run"]] {
            let refused = migrate(&state, "apply", &uri, &dir, options);
            assert_eq!(code(&refused), 2, "{word}: {}", stderr(&refused));
            assert!(
                stderr(&refused).contains(&format!(
                    "migration 9002 contains transaction control: {word} on line 2"
                )),
                "{}",
                stderr(&refused)
            );
        }
    }
    assert_eq!(
        value(
            &uri,
            "SELECT count(*) FROM pg_class WHERE relname IN \
             ('ignatius_mig_alpha', 'ignatius_mig_beta', 'ignatius_schema_migrations')"
        ),
        "0",
        "the legal first file did not run either"
    );

    let first = migrate(&state, "apply", &uri, &dir, &["--to", "9001"]);
    assert_eq!(code(&first), 0, "{}", stderr(&first));
    cleanup(&uri, &dir);
}

/// PostgreSQL accepts a bare `case` as a column label. Taken for an expression, it
/// would hide what follows the function.
#[test]
fn an_end_behind_a_function_is_found_and_a_failed_file_is_never_recorded() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TABLE ignatius_mig_alpha (id integer);",
    );
    write_migration(
        &dir,
        "9002_hidden.sql",
        "CREATE FUNCTION pg_temp.f() RETURNS integer LANGUAGE sql \
             BEGIN ATOMIC SELECT 1 case; END; ABORT;",
    );
    let refused = migrate(&state, "apply", &uri, &dir, &[]);
    assert_eq!(code(&refused), 2, "{}", stderr(&refused));
    assert!(
        stderr(&refused).contains("migration 9002 contains transaction control: ABORT"),
        "{}",
        stderr(&refused)
    );

    write_migration(
        &dir,
        "9002_hidden.sql",
        "CREATE FUNCTION pg_temp.f() RETURNS integer LANGUAGE sql \
             BEGIN ATOMIC SELECT 1 case; END; SELECT 1 / 0;",
    );
    let apply = migrate(&state, "apply", &uri, &dir, &[]);
    assert_eq!(code(&apply), 7, "{}", stderr(&apply));
    let message = stderr(&apply);
    assert!(message.contains("migration 9002 failed"), "{message}");
    assert!(message.contains("already committed 9001"), "{message}");
    assert_eq!(
        value(
            &uri,
            "SELECT string_agg(version, ',') FROM ignatius_schema_migrations"
        ),
        "9001"
    );
    cleanup(&uri, &dir);
}

#[test]
fn a_ledger_off_the_search_path_is_refused_and_not_duplicated() {
    let uri = uri_or_skip();
    if uri.is_empty() {
        return;
    }
    let _guard = lock();
    let state = root();
    let dir = state.join("migrations");
    std::fs::create_dir_all(&dir).expect("mkdir");
    cleanup(&uri, &dir);

    write_migration(
        &dir,
        "9001_alpha.sql",
        "CREATE TABLE ignatius_mig_alpha (id integer);",
    );
    write_migration(&dir, "9002_beta.SQL", "SELECT 1;");
    let apply = migrate(&state, "apply", &uri, &dir, &[]);
    assert_eq!(code(&apply), 0, "{}", stderr(&apply));
    assert!(
        stderr(&apply).contains("Ignored 9002_beta.SQL"),
        "{}",
        stderr(&apply)
    );
    value(
        &uri,
        "CREATE SCHEMA ignatius_mig_other; \
         ALTER TABLE ignatius_schema_migrations SET SCHEMA ignatius_mig_other; SELECT 1",
    );
    for action in ["status", "plan", "verify", "apply"] {
        let refused = migrate(&state, action, &uri, &dir, &[]);
        assert_eq!(code(&refused), 2, "{action}: {}", stderr(&refused));
        assert!(
            stderr(&refused).contains("exists in schema \"ignatius_mig_other\""),
            "{action}: {}",
            stderr(&refused)
        );
    }
    assert_eq!(
        value(
            &uri,
            "SELECT count(*) FROM pg_class WHERE relname = 'ignatius_schema_migrations'"
        ),
        "1"
    );
    cleanup(&uri, &dir);
}
