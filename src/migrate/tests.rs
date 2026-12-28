//! Sidecar tests for migration discovery, checksums and planning.

use super::*;

fn write(dir: &Path, name: &str, sql: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, sql).expect("write migration");
    path
}

fn record(file: &MigrationFile) -> MigrationRecord {
    MigrationRecord {
        version: file.raw_version.clone(),
        name: file.name.clone(),
        checksum: file.checksum.clone(),
        applied_at: "2026-11-12 10:00:00+00".to_owned(),
        execution_ms: 4,
    }
}

#[test]
fn files_are_discovered_in_numeric_order_and_checksummed() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "010_second.sql", "SELECT 10;");
    write(dir.path(), "002_first.sql", "SELECT 2;");
    write(dir.path(), "README.md", "not a migration");

    let files = discover(dir.path()).expect("discover");
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].version, 2);
    assert_eq!(files[0].raw_version, "002");
    assert_eq!(files[0].name, "first");
    assert_eq!(files[0].checksum.len(), 64);
    assert!(files[0].checksum.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(files[1].version, 10);
}

#[test]
fn a_file_without_a_numeric_prefix_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "create_users.sql", "CREATE TABLE users ();");
    let error = discover(dir.path()).expect_err("must refuse");
    assert!(
        error
            .headline
            .contains("does not start with a numeric version")
    );
}

#[test]
fn duplicate_versions_are_refused_before_any_apply() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "001_one.sql", "SELECT 1;");
    write(dir.path(), "01_other.sql", "SELECT 2;");
    let files = discover(dir.path()).expect("discover");
    let error = MigrationPlan::new(files, Vec::new()).expect_err("must refuse");
    assert!(error.headline.contains("appears more than once"));
}

#[test]
fn checksums_change_when_the_bytes_change() {
    assert_eq!(checksum(b"SELECT 1;"), checksum(b"SELECT 1;"));
    assert_ne!(checksum(b"SELECT 1;"), checksum(b"SELECT 1; "));
}

fn control(sql: &str) -> Option<(&'static str, usize)> {
    transaction_control(sql).map(|found| (found.statement, found.line))
}

#[test]
fn every_statement_that_begins_or_ends_a_transaction_is_found() {
    for (sql, statement) in [
        ("BEGIN; SELECT 1;", "BEGIN"),
        ("begin work;", "BEGIN"),
        ("SELECT 1; START TRANSACTION;", "START TRANSACTION"),
        ("SELECT 1; COMMIT", "COMMIT"),
        ("SELECT 1; end;", "END"),
        ("SELECT 1; ROLLBACK TO x;", "ROLLBACK"),
        ("SELECT 1; /* a */ ABORT;", "ABORT"),
        ("SAVEPOINT x;", "SAVEPOINT"),
        ("RELEASE x;", "RELEASE"),
        ("PREPARE TRANSACTION 'x';", "PREPARE TRANSACTION"),
    ] {
        assert_eq!(control(sql), Some((statement, 1)), "{sql}");
    }
    assert_eq!(
        control("SELECT 1;\n-- COMMIT;\n\nABORT;"),
        Some(("ABORT", 4)),
        "the line of the statement, not of a comment"
    );
}

#[test]
fn words_that_only_look_like_transaction_control_are_accepted() {
    for sql in [
        "SELECT 'BEGIN;';",
        "DO $$ BEGIN PERFORM 1; END $$;",
        "-- COMMIT;\nSELECT 1;",
        "CREATE TEMP TABLE t (i int) ON COMMIT DROP;",
        "CREATE TABLE app (release text, \"commit\" int); SELECT release FROM app;",
        "PREPARE one AS SELECT 1;",
        "CREATE FUNCTION f(n int) RETURNS int LANGUAGE sql \
         BEGIN ATOMIC SELECT CASE WHEN n > 1 THEN 1 ELSE 2 END; SELECT n; END; SELECT 1;",
        "create or replace procedure p() begin atomic select 1 as end; select 2; end;",
    ] {
        assert_eq!(control(sql), None, "{sql}");
    }
}

#[test]
fn a_function_body_does_not_hide_what_follows_it() {
    for sql in [
        "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1; END; ABORT;",
        "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1 AS case; END; ABORT;",
        "CREATE FUNCTION begin(atomic int) RETURNS int LANGUAGE sql AS 'SELECT 1'; ABORT;",
        "SELECT 'BEGIN ATOMIC'; ABORT;",
    ] {
        assert_eq!(control(sql).map(|found| found.0), Some("ABORT"), "{sql}");
    }
}

#[test]
fn the_ledger_is_the_first_on_the_search_path_and_never_a_second_silent_one() {
    let both = vec![("app".to_owned(), true), ("old".to_owned(), false)];
    assert_eq!(
        Ledger::locate(both, Some("public".to_owned())).expect("found"),
        Ledger::Found("app".to_owned())
    );
    assert_eq!(
        Ledger::locate(Vec::new(), Some("public".to_owned())).expect("absent"),
        Ledger::Absent(Some("public".to_owned()))
    );
    let refused = Ledger::locate(vec![("app".to_owned(), false)], Some("public".to_owned()))
        .expect_err("a ledger off the search path is refused");
    assert_eq!(refused.kind, DiagnosticKind::Usage);
    assert!(refused.headline.contains("\"app\""), "{}", refused.headline);
    assert_eq!(
        Ledger::table("a\"b"),
        "\"a\"\"b\".ignatius_schema_migrations"
    );
}

#[test]
fn a_file_that_looks_like_a_migration_and_is_not_read_is_named() {
    let dir = tempfile::tempdir().expect("tempdir");
    for name in [
        "001_a.sql",
        "002_b.SQL",
        "003_c.sql.bak",
        "004_d",
        "README.md",
    ] {
        write(dir.path(), name, "SELECT 1;");
    }
    assert_eq!(
        ignored(dir.path()).expect("ignored"),
        ["002_b.SQL", "003_c.sql.bak", "004_d"]
    );
    assert_eq!(discover(dir.path()).expect("discover").len(), 1);
}

#[test]
fn a_failure_names_the_migrations_already_committed() {
    let failure = || Diagnostic::new(DiagnosticKind::Query, "x", "y").next_action("look");
    let done = |version: &str| AppliedMigration {
        version: version.to_owned(),
        name: "n".to_owned(),
        checksum: String::new(),
        execution_ms: 0,
    };
    assert_eq!(
        with_committed(failure(), &[done("001"), done("002")])
            .next_action
            .as_deref(),
        Some("this run already committed 001, 002, which stay applied; look")
    );
    assert_eq!(
        with_committed(failure(), &[]).next_action.as_deref(),
        Some("this run committed no earlier migration; look")
    );
}

#[test]
fn a_plan_classifies_applied_pending_drifted_and_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "001_one.sql", "SELECT 1;");
    write(dir.path(), "002_two.sql", "SELECT 2;");
    write(dir.path(), "003_three.sql", "SELECT 3;");
    let mut files = discover(dir.path()).expect("discover");

    let applied = record(&files[0]);
    let second = record(&files[1]);
    files[1].checksum = "changed".to_owned();
    let records = vec![
        applied,
        second,
        MigrationRecord {
            version: "004".to_owned(),
            name: "gone".to_owned(),
            checksum: "missing".to_owned(),
            applied_at: "2026-11-12 10:00:00+00".to_owned(),
            execution_ms: 1,
        },
    ];
    let plan = MigrationPlan::new(files, records).expect("plan");

    let states: Vec<(&str, MigrationState)> = plan
        .entries
        .iter()
        .map(|entry| (entry.raw_version(), entry.state))
        .collect();
    assert_eq!(
        states,
        vec![
            ("001", MigrationState::Applied),
            ("002", MigrationState::Drifted),
            ("003", MigrationState::Pending),
            ("004", MigrationState::Missing),
        ]
    );
    assert!(!plan.is_clean());
    assert_eq!(plan.applied(), 1);
    assert_eq!(plan.pending(None).len(), 1);
    assert_eq!(plan.drifted().len(), 1);
    assert_eq!(plan.missing().len(), 1);
}

#[test]
fn up_to_caps_the_pending_plan_inclusively() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "001_one.sql", "SELECT 1;");
    write(dir.path(), "002_two.sql", "SELECT 2;");
    write(dir.path(), "003_three.sql", "SELECT 3;");
    let files = discover(dir.path()).expect("discover");
    let plan = MigrationPlan::new(files, Vec::new()).expect("plan");
    let pending = plan.pending(Some(2));
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[1].raw_version(), "002");
}

#[test]
fn renderers_state_the_plan_and_the_sql() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "001_one.sql", "CREATE TABLE one (id int);");
    write(dir.path(), "002_two.sql", "CREATE TABLE two (id int);");
    let files = discover(dir.path()).expect("discover");
    let plan = MigrationPlan::new(files, Vec::new()).expect("plan");

    let table = render_status_table(&plan);
    assert!(table.contains("VERSION"));
    assert!(table.contains("pending"));
    assert!(render_plan_table(&plan, Some(1)).contains("001"));
    assert!(!render_plan_table(&plan, Some(1)).contains("002"));

    let sql = render_plan_sql(&plan, None);
    assert!(sql.contains("-- ---- 001 one"));
    assert!(sql.contains("CREATE TABLE one"));
    assert!(sql.contains("CREATE TABLE two"));

    let json: serde_json::Value =
        serde_json::from_str(&render_status_json(&plan).expect("json")).expect("parse");
    assert_eq!(json["version"], 1);
    assert_eq!(json["clean"], true);
    assert_eq!(json["pending"], 2);
    assert_eq!(json["entries"][0]["state"], "pending");

    let json: serde_json::Value =
        serde_json::from_str(&render_plan_json(&plan, Some(1)).expect("json")).expect("parse");
    assert_eq!(json["pending"], 1);
    assert_eq!(json["entries"].as_array().expect("entries").len(), 1);
}

#[test]
fn an_empty_directory_is_a_clean_empty_plan() {
    let dir = tempfile::tempdir().expect("tempdir");
    let files = discover(dir.path()).expect("discover");
    assert!(files.is_empty());
    let plan = MigrationPlan::new(files, Vec::new()).expect("plan");
    assert!(plan.is_clean());
    assert_eq!(
        render_status_table(&plan),
        "VERSION  STATE    NAME\nNo pending migrations.\n"
    );
}

#[test]
fn the_status_escapes_names_from_the_ledger() {
    crate::query::value::tests::assert_report_is_safe(|name| {
        render_status_table(&MigrationPlan {
            entries: vec![MigrationEntry {
                version: 1,
                file: None,
                record: Some(MigrationRecord {
                    version: name("1"),
                    name: name("first"),
                    checksum: name("sum"),
                    applied_at: name("2026-12-24"),
                    execution_ms: 1,
                }),
                state: MigrationState::Missing,
            }],
        })
    });
}

#[test]
fn the_plan_escapes_names_from_the_file_system() {
    crate::query::value::tests::assert_report_is_safe(|name| {
        let plan = MigrationPlan {
            entries: vec![MigrationEntry {
                version: 1,
                file: Some(MigrationFile {
                    version: 1,
                    raw_version: "001".to_owned(),
                    name: name("first"),
                    path: PathBuf::from("001_first.sql"),
                    checksum: String::new(),
                    sql: String::new(),
                }),
                record: None,
                state: MigrationState::Pending,
            }],
        };
        render_plan_table(&plan, None)
    });
}
