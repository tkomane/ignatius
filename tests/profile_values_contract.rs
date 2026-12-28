//! `profile-routine` calls the routine with the values that it was given.
#![allow(clippy::print_stderr)]

use std::process::{Command, Output};

const SCHEMA: &str = "profile_values_contract";

fn ignatius(uri: &str, args: &[&str]) -> Output {
    let state = tempfile::tempdir().expect("isolated state");
    Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path())
        .args([args[0], uri])
        .args(&args[1..])
        .output()
        .expect("runs")
}

#[test]
fn the_sample_call_gets_the_values_and_refuses_one_that_no_parameter_takes() {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    let setup = format!(
        "DROP SCHEMA IF EXISTS {SCHEMA} CASCADE; CREATE SCHEMA {SCHEMA}; \
         CREATE TABLE {SCHEMA}.t (v text); \
         CREATE FUNCTION {SCHEMA}.f(n int, note text DEFAULT 'usual') RETURNS int \
         LANGUAGE plpgsql AS $$ BEGIN \
         IF n IS NULL THEN RAISE EXCEPTION 'n is missing'; END IF; \
         INSERT INTO {SCHEMA}.t VALUES (note); \
         RAISE NOTICE 'got % and %', n, note; RETURN n; END $$;"
    );
    assert!(ignatius(&uri, &["query", "-c", &setup]).status.success());
    let routine = format!("{SCHEMA}.f");
    let profile = |args: &[&str]| {
        let mut all = vec!["profile-routine", &routine, "--format", "json"];
        all.extend(args);
        ignatius(&uri, &all)
    };
    let report = |output: &Output| -> serde_json::Value {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        serde_json::from_slice(&output.stdout).expect("JSON")
    };

    let without = report(&profile(&[]));
    assert_eq!(without["sample_call_error"]["message"], "n is missing");

    let named = report(&profile(&["-a", "n=5"]));
    assert_eq!(named["notices"][0]["message"], "got 5 and usual");
    assert!(named["elapsed_ms"].is_number());
    let placed = report(&profile(&["-a", "7", "-a", "it's"]));
    assert_eq!(placed["notices"][0]["message"], "got 7 and it's");

    // A value of the wrong type is the sample call's failure, not the report's.
    let wrong = report(&profile(&["-a", "n=five"]));
    assert_eq!(wrong["sample_call_error"]["sqlstate"], "22P02");

    for (args, reason) in [
        (&["-a", "m=5"][..], "it has no input parameter m"),
        (&["-a", "n=1", "-a", "n=2"], "n is given twice"),
    ] {
        let refused = profile(args);
        assert_eq!(refused.status.code(), Some(2));
        let said = String::from_utf8_lossy(&refused.stderr).into_owned();
        assert!(said.contains(reason), "{said}");
    }

    // Everything was rolled back.
    let count = format!("SELECT count(*) AS kept FROM {SCHEMA}.t");
    let kept = ignatius(&uri, &["query", "--format", "csv", "-c", &count]);
    assert_eq!(String::from_utf8_lossy(&kept.stdout).trim(), "kept\n0");
    let drop = format!("DROP SCHEMA {SCHEMA} CASCADE");
    assert!(ignatius(&uri, &["query", "-c", &drop]).status.success());
}
