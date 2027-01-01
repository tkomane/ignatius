//! QA contract: `audit` shows every grant under the name that `GRANT` takes, to every
//! role alike, and `index-advisor` calls no index unused that a foreign key needs.
//!
//! Set `IGNATIUS_TEST_PG_URI` for these tests. Without it they skip.

#![allow(clippy::print_stderr)]

use serde_json::Value;
use std::process::{Command, Output};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

fn run(args: &[&str]) -> Output {
    let home = tempfile::tempdir().expect("a folder");
    Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .env("IGNATIUS_CONFIG_DIR", home.path().join("config"))
        .env("IGNATIUS_DATA_DIR", home.path().join("data"))
        .args(args)
        .output()
        .expect("run ignatius")
}

fn succeed(args: &[&str]) -> String {
    let ran = run(args);
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{args:?}: {said}");
    String::from_utf8_lossy(&ran.stdout).trim().to_owned()
}

fn value(uri: &str, sql: &str) -> String {
    succeed(&["query", uri, "-c", sql, "--format", "csv", "--no-header"])
}

/// The same server and database for another role.
fn as_role(uri: &str, role: &str, password: &str) -> String {
    let (scheme, rest) = uri.split_once("://").expect("a URI");
    let (_, place) = rest.rsplit_once('@').expect("a user in the URI");
    format!("{scheme}://{role}:{password}@{place}")
}

#[test]
fn the_audit_names_what_grant_gave_and_hides_nothing_from_a_plain_role() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let id = std::process::id();
    let (schema, low) = (format!("ig_qa_audit_{id}"), format!("ig_qa_low_{id}"));
    let maintain = value(
        &uri,
        "SELECT current_setting('server_version_num')::int >= 170000",
    ) == "t";
    value(
        &uri,
        &format!(
            r#"CREATE ROLE {low} LOGIN PASSWORD 'synthetic';
            CREATE SCHEMA {schema};
            CREATE TABLE {schema}."T, (x)" (a int, "B)c, d" int, "e""f" int, gone int);
            GRANT SELECT (gone, "e""f", "B)c, d", a), UPDATE ("e""f")
                ON {schema}."T, (x)" TO PUBLIC;
            ALTER TABLE {schema}."T, (x)" DROP COLUMN gone;
            CREATE MATERIALIZED VIEW {schema}.m AS SELECT 1 AS a, 2 AS b;
            GRANT SELECT ON {schema}.m TO PUBLIC;
            CREATE TABLE {schema}.only_columns (a int, b int);
            REVOKE ALL ON {schema}.only_columns FROM CURRENT_USER;
            GRANT INSERT (b) ON {schema}.only_columns TO {low};
            GRANT INSERT (a) ON {schema}.only_columns TO {low} WITH GRANT OPTION;
            CREATE TABLE {schema}.nobody (a int);
            REVOKE ALL ON {schema}.nobody FROM CURRENT_USER"#
        ),
    );
    if maintain {
        value(
            &uri,
            &format!("GRANT MAINTAIN ON {schema}.m TO {low} WITH GRANT OPTION"),
        );
    }
    let audit = |uri: &str| -> Value {
        let report = succeed(&["audit", uri, "--schema", &schema, "--format", "json"]);
        serde_json::from_str(&report).expect("JSON")
    };
    let (all, seen) = (audit(&uri), audit(&as_role(&uri, &low, "synthetic")));
    let table = succeed(&["audit", &uri, "--schema", &schema]);
    value(
        &uri,
        &format!("DROP SCHEMA {schema} CASCADE; DROP ROLE {low}"),
    );

    assert_eq!(all["grants"], seen["grants"], "a plain role sees the same");
    let held = |relation: &str, grantee: &str| -> Vec<String> {
        let grants = all["grants"].as_array().expect("grants");
        grants
            .iter()
            .filter(|grant| grant["table"] == relation && grant["grantee"] == grantee)
            .flat_map(|grant| {
                let list = |key: &str| grant[key].as_array().expect("a list").clone();
                let may_grant = list("grantable_privileges");
                list("privileges").into_iter().map(move |one| {
                    let star = if may_grant.contains(&one) { "*" } else { "" };
                    format!("{}{star}", one.as_str().expect("a name"))
                })
            })
            .collect()
    };
    let columns = r#"SELECT (a, "B)c, d", "e""f")"#;
    assert_eq!(
        held("T, (x)", "PUBLIC"),
        [columns, r#"UPDATE ("e""f")"#],
        "the dropped column is gone, and the others are quoted"
    );
    assert!(table.contains(columns), "{table}");
    assert_eq!(held("m", "PUBLIC"), ["SELECT"]);
    assert_eq!(held("only_columns", &low), ["INSERT (a)*", "INSERT (b)"]);
    let maintains = if maintain { &["MAINTAIN*"][..] } else { &[] };
    assert_eq!(held("m", &low), maintains);
    let nobody = |grant: &Value| grant["table"] == "nobody";
    assert!(!all["grants"].as_array().expect("grants").iter().any(nobody));
}

#[test]
fn an_unused_index_is_named_only_when_no_foreign_key_would_miss_it() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let schema = format!("ig_qa_advice_{}", std::process::id());
    value(
        &uri,
        &format!(
            "CREATE SCHEMA {schema}; SET search_path = {schema};
            CREATE TABLE parent (a int, b int, c int UNIQUE, PRIMARY KEY (a, b));
            CREATE TABLE child (id int PRIMARY KEY, a int, b int, c int REFERENCES parent (c),
                z int, FOREIGN KEY (a, b) REFERENCES parent (a, b));
            CREATE INDEX needed_other_order ON child (b, a);
            CREATE INDEX needed_hash ON child USING hash (c);
            CREATE INDEX free_no_key ON child (z);
            CREATE INDEX free_partial ON child (a, b) WHERE z > 5;
            CREATE INDEX free_half ON child (a, z);
            CREATE TABLE brin (id int PRIMARY KEY, c int REFERENCES parent (c));
            CREATE INDEX free_brin ON brin USING brin (c);
            CREATE TABLE included (id int PRIMARY KEY, c int REFERENCES parent (c));
            CREATE INDEX free_included ON included (id) INCLUDE (c);
            CREATE TABLE self (id int PRIMARY KEY, up int REFERENCES self (id));
            CREATE INDEX needed_self ON self (up) WHERE up IS NOT NULL;
            CREATE TABLE parts (id int, c int REFERENCES parent (c)) PARTITION BY RANGE (id);
            CREATE TABLE part PARTITION OF parts FOR VALUES FROM (0) TO (10);
            CREATE INDEX needed_part ON part (c)"
        ),
    );
    let report = succeed(&["index-advisor", &uri, "--format", "json", "--min-size", "0"]);
    value(&uri, &format!("DROP SCHEMA {schema} CASCADE"));
    let report: Value = serde_json::from_str(&report).expect("JSON");
    let mut unused: Vec<&str> = report["redundant_indexes"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(|index| index["schema"] == schema.as_str() && index["reason"] == "unused")
        .filter_map(|index| index["index_name"].as_str())
        .collect();
    unused.sort_unstable();
    assert_eq!(
        unused,
        [
            "free_brin",
            "free_half",
            "free_included",
            "free_no_key",
            "free_partial"
        ]
    );
}

/// A name that only looks like one of PostgreSQL's own gets the answer for its own case.
#[test]
fn a_schema_is_refused_for_what_it_is() {
    let Some(uri) = uri_or_skip() else {
        return;
    };
    let schema = format!("pgx_{}", std::process::id());
    value(&uri, &format!("CREATE SCHEMA {schema}"));
    for report in [
        &["audit"][..],
        &["diagram"],
        &["growth"],
        &["partition", "status"],
    ] {
        for (name, code, reason) in [
            ("information_schema", 2, "belongs to PostgreSQL"),
            ("pg_catalog", 2, "belongs to PostgreSQL"),
            ("PG_CATALOG", 2, "does not exist"),
            (schema.as_str(), 0, ""),
        ] {
            let ran = run(&[report, &[&uri, "--schema", name]].concat());
            let said = String::from_utf8_lossy(&ran.stderr);
            assert_eq!(ran.status.code(), Some(code), "{report:?} {name}: {said}");
            assert!(said.contains(reason), "{report:?} {name}: {said}");
        }
    }
    value(&uri, &format!("DROP SCHEMA {schema}"));
}
