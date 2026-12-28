//! QA contract for the live tests that want a parallel plan over `pg_attribute`: they get
//! it also after the server cleaned up behind tests that made and dropped many tables.
//!
//! The settings are read from the tests themselves. One test only reads them. The other
//! brings a database of its own into that state and asks the server for the plan.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output, Stdio};

const TESTS: &str = include_str!("postgres_integration.rs");
const QUERY: &str = "SELECT count(*) FROM pg_catalog.pg_attribute";
const INDEX_PLANS: [&str; 3] = [
    "enable_indexscan",
    "enable_indexonlyscan",
    "enable_bitmapscan",
];

/// `EnableIndexscan` as PostgreSQL names it.
fn setting_name(variant: &str) -> String {
    if variant == "ParallelWorkers" {
        return "max_parallel_workers_per_gather".to_owned();
    }
    let mut name = String::new();
    for letter in variant.chars() {
        if letter.is_ascii_uppercase() && !name.is_empty() {
            name.push('_');
        }
        name.push(letter.to_ascii_lowercase());
    }
    name
}

fn word(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    &text[..end]
}

/// The planner settings in force at the end of `source`, the start of a test.
fn settings(source: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (at, _) in source.char_indices() {
        let rest = &source[at..];
        let (name, value) = if let Some(rest) = rest.strip_prefix("SessionPlannerGuc::") {
            let variant = word(rest);
            let value = rest[variant.len()..]
                .strip_prefix(", Some(\"")
                .and_then(|value| value.split('"').next());
            (setting_name(variant), value)
        } else if let Some(rest) = rest.strip_prefix("RESET ") {
            (word(rest).to_owned(), None)
        } else if let Some(rest) = rest.strip_prefix("SET ")
            && !source[..at].ends_with("RE")
            && let Some((name, value)) = rest.split_once(" = ")
            && word(name) == name
        {
            (name.to_owned(), value.split(';').next())
        } else {
            continue;
        };
        if name == "ALL" {
            found.clear();
        }
        found.retain(|(known, _)| *known != name);
        if let Some(value) = value {
            found.push((name, value.to_owned()));
        }
    }
    found
}

/// The name of each test that asks for the plan, with its settings at that moment.
fn plan_tests() -> Vec<(&'static str, Vec<(String, String)>)> {
    let tests: Vec<_> = TESTS
        .match_indices(QUERY)
        .map(|(at, _)| {
            let before = &TESTS[..at];
            let start = before.rfind("\nfn ").expect("a test around the query") + 4;
            (word(&TESTS[start..]), settings(&before[start..]))
        })
        .collect();
    // A new spelling of the query must not empty this contract.
    assert!(tests.len() >= 3, "{tests:?}");
    tests
}

#[test]
fn every_test_that_wants_a_parallel_catalog_plan_switches_the_index_plans_off() {
    for (test, settings) in plan_tests() {
        for name in INDEX_PLANS {
            assert!(
                settings.contains(&(name.to_owned(), "off".to_owned())),
                "{test} asks for its plan without {name} = off: {settings:?}"
            );
        }
    }
}

fn run(uri: &str, sql: &str) -> Output {
    let state = std::env::temp_dir().join(format!("ignatius-qa-plan-{}", std::process::id()));
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", &state)
        .env("IGNATIUS_DATA_DIR", state.join("data"))
        .env_remove("IGNATIUS_LOG")
        .stdin(Stdio::null())
        .args(["query", uri, "-c", sql])
        .output()
        .expect("run ignatius")
}

#[track_caller]
fn sql(uri: &str, sql: &str) -> String {
    let output = run(uri, sql);
    let error = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{sql}\n{error}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A database that goes away with the test.
struct Database {
    server: String,
    uri: String,
    name: String,
}

impl Drop for Database {
    fn drop(&mut self) {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        run(&self.server, &drop);
    }
}

#[test]
fn those_tests_get_their_plan_in_a_catalog_that_was_just_cleaned() {
    let Some(server) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let name = format!("ignatius_qa_plan_{}", std::process::id());
    sql(&server, &format!("CREATE DATABASE {name}"));
    let (address, query) = server.split_once('?').unwrap_or((&server, ""));
    let (address, _) = address.rsplit_once('/').expect("a URI with a database");
    let uri = format!("{address}/{name}?{query}");
    let database = Database { server, uri, name };

    // The last table keeps the pages of the dropped ones in the catalog's file.
    for step in [
        "DO $$ BEGIN FOR i IN 1..400 LOOP EXECUTE format('CREATE TABLE b%s \
         (a int, b int, c int, d int, e int, f int, g int, h int, i int, j int)', i); \
         END LOOP; END $$",
        "CREATE TABLE keep_last (a int)",
        "DO $$ BEGIN FOR i IN 1..400 LOOP EXECUTE format('DROP TABLE b%s', i); \
         END LOOP; END $$",
        "VACUUM ANALYZE pg_catalog.pg_attribute",
    ] {
        sql(&database.uri, step);
    }

    let plan = |settings: &[(String, String)]| {
        let mut script = String::new();
        for (name, value) in settings {
            script.push_str(&format!("SET {name} = {value}; "));
        }
        sql(
            &database.uri,
            &format!("{script}EXPLAIN (COSTS OFF) {QUERY}"),
        )
    };
    for (test, settings) in plan_tests() {
        let shown = plan(&settings);
        assert!(shown.contains("Gather"), "{test} {settings:?}\n{shown}");

        // An old snapshot elsewhere can keep the server from cleaning up. Then this run
        // proves less, but nothing is wrong.
        let mut careless = settings;
        careless.retain(|(name, _)| !INDEX_PLANS.contains(&name.as_str()));
        if plan(&careless).contains("Gather") {
            eprintln!("{test}: this server kept the parallel plan by itself");
        }
    }
}
