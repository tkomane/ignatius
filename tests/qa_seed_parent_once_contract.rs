//! `ignatius seed` takes each parent row once inside a primary key, and leaves the
//! rows of every other table as they were in 0.1.0-rc.4.
//!
//! The live test needs `IGNATIUS_TEST_PG_URI` and skips without it.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::seed::{ColumnGenerator, CompositeForeignKey, TableGenerator, generate_fixtures};
use ignatius::sync::TableKey;
use std::collections::HashSet;
use std::time::Duration;

/// A table of integer columns: `!` marks the primary key and `?` a nullable column.
fn table(name: &str, columns: &[&str], keys: &[(&[&str], &str, &[&str])]) -> TableGenerator {
    let names = |list: &[&str]| list.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
    TableGenerator {
        key: TableKey::new("public", name),
        columns: columns
            .iter()
            .map(|column| {
                let name = column.trim_end_matches(['!', '?']);
                let (key, nullable) = (column.ends_with('!'), column.ends_with('?'));
                ColumnGenerator::infer(name, "integer", key, nullable, None, None)
            })
            .collect(),
        has_identity: false,
        computes_key: false,
        unique_keys: Vec::new(),
        composite_foreign_keys: keys
            .iter()
            .map(|(columns, parent, parent_columns)| CompositeForeignKey {
                name: format!("{name}_{parent}_fkey"),
                columns: names(columns),
                parent_table: TableKey::new("public", *parent),
                parent_columns: names(parent_columns),
            })
            .collect(),
    }
}

/// The rows of the last table, written on one line.
fn last(tables: &[TableGenerator], rows: usize) -> String {
    let report = generate_fixtures(tables, rows, 7);
    let rows = &report.tables.last().expect("a table").rows;
    let rows: Vec<String> = rows.iter().map(|row| row.join(",")).collect();
    rows.join(" ")
}

#[test]
fn a_key_outside_the_primary_key_draws_the_parents_that_rc4_drew() {
    let parent = table("p", &["a!", "b!"], &[]);
    let child = |columns: &[&str], key: &[&str], to: &[&str]| {
        last(&[parent.clone(), table("k", columns, &[(key, "p", to)])], 6)
    };
    // Written by the build of 7f807263, before the change.
    assert_eq!(
        child(&["id!", "a?", "b?"], &["a", "b"], &["a", "b"]),
        "1,1,1 2,1,1 3,1,1 4,2,2 5,3,3 6,5,5"
    );
    assert_eq!(
        child(&["id!", "b", "a"], &["b", "a"], &["b", "a"]),
        "1,1,1 2,1,1 3,1,1 4,2,2 5,3,3 6,5,5"
    );
}

/// PostgreSQL accepted this script in 0.1.0-rc.4, and it held a real tree.
#[test]
fn a_key_to_its_own_table_still_gives_a_tree_in_the_script() {
    let tree = table(
        "o",
        &["a!", "b!", "up_a?", "up_b?"],
        &[(&["up_a", "up_b"], "o", &["a", "b"])],
    );
    let report = generate_fixtures(std::slice::from_ref(&tree), 25, 7);
    let mut earlier: HashSet<&[String]> = HashSet::new();
    for (index, row) in report.tables[0].rows.iter().enumerate() {
        if index > 0 {
            assert!(
                earlier.contains(&row[2..]),
                "row {index} has no parent: {row:?}"
            );
        }
        earlier.insert(&row[..2]);
    }
}

/// The status entry of 29 December 2026 says that the other tables keep their rows.
#[test]
fn a_table_after_one_with_a_key_to_itself_keeps_its_rows() {
    let tree = table(
        "o",
        &["a!", "b!", "up_a?", "up_b?"],
        &[(&["up_a", "up_b"], "o", &["a", "b"])],
    );
    // Written by the build of 7f807263, before the change.
    assert_eq!(
        last(&[tree, table("z", &["id!", "n"], &[])], 6),
        "1,2355 2,4849 3,9208 4,7253 5,9717 6,2804"
    );
}

#[test]
fn no_rows_and_one_row_are_both_fine() {
    let plan = [
        table("p", &["a!", "b!"], &[]),
        table("k", &["a!", "b!"], &[(&["a", "b"], "p", &["a", "b"])]),
    ];
    assert_eq!(last(&plan, 0), "");
    assert_eq!(last(&plan, 1), "1,1");
}

fn connect(uri: &str) -> (tokio::runtime::Runtime, Session) {
    let target = resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &Config::default().connection,
    )
    .expect("target resolves");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let session = runtime
        .block_on(session::connect(&target, Duration::from_secs(60)))
        .expect("connect");
    (runtime, session)
}

/// Every shape that failed in 0.1.0-rc.4, twice, so that the second run meets rows.
#[test]
fn live_every_key_made_of_parents_is_filled_twice() {
    let uri = match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => uri,
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return;
        }
    };
    let schema = format!("qa_seed_once_{}", std::process::id());
    let (runtime, mut session) = connect(&uri);
    let run = |session: &Session, sql: &str| {
        let done = runtime.block_on(session.execute(sql, 100, JobId(1)));
        assert!(
            matches!(done.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            done.error
        );
    };
    run(
        &session,
        &format!(
            "CREATE SCHEMA {schema}; SET search_path = {schema};
             CREATE TABLE p (a int, b int, PRIMARY KEY (a, b));
             CREATE TABLE r (c int, d int, PRIMARY KEY (c, d));
             CREATE TABLE g (id int PRIMARY KEY);
             CREATE TABLE same (a int, b int, PRIMARY KEY (a, b), FOREIGN KEY (a, b) REFERENCES p);
             CREATE TABLE turned (b int, a int, PRIMARY KEY (b, a), FOREIGN KEY (a, b) REFERENCES p);
             CREATE TABLE third (a int, b int, PRIMARY KEY (a, b), FOREIGN KEY (a, b) REFERENCES same);
             CREATE TABLE part (a int PRIMARY KEY, b int NOT NULL, FOREIGN KEY (a, b) REFERENCES p);
             CREATE TABLE two (a int, b int, c int, d int, PRIMARY KEY (a, b, c, d),
                 FOREIGN KEY (a, b) REFERENCES p, FOREIGN KEY (c, d) REFERENCES r);
             CREATE TABLE mixed (a int, b int, g int REFERENCES g, PRIMARY KEY (a, b, g),
                 FOREIGN KEY (a, b) REFERENCES p);"
        ),
    );
    let mut results = Vec::new();
    for _ in 0..2 {
        let result = runtime.block_on(async {
            let mut plan = session.analyze_seed_plan(Some(&schema)).await?;
            session.prepare_seed_insert(&mut plan).await?;
            let report = generate_fixtures(&plan, 150, 7);
            session.execute_synthetic_seed(&report).await
        });
        results.push(result.map_err(|error| format!("{error:?}")));
    }
    run(&session, &format!("DROP SCHEMA {schema} CASCADE"));
    assert_eq!(results, [Ok(9 * 150), Ok(9 * 150)]);
}
