//! A foreign key to a partitioned table is listed once, as it was declared.
//!
//! PostgreSQL keeps a copy of such a key for each partition of the table it points at.
//! These tests need `IGNATIUS_TEST_PG_URI` and skip without it.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::ObjectKind;
use ignatius::postgres::metadata::ObjectSummary;
use ignatius::postgres::session::{self, Session};
use ignatius::query::object_sql;
use ignatius::query::result::{ExecutionStatus, JobId};
use std::process::Command;
use std::time::Duration;

struct Live {
    runtime: tokio::runtime::Runtime,
    session: Session,
    uri: String,
    schema: String,
}

impl Live {
    /// `ev` has four partitions, one of them partitioned again. `plain` and `parted`
    /// point at it, and `parted` has two partitions of its own.
    fn new(test: &str) -> Option<Self> {
        let uri = match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => uri,
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                return None;
            }
        };
        let target = resolve(
            Some(&uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::from_process(),
            &Config::default().connection,
        )
        .expect("target resolves");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(60)))
            .expect("connect");
        let live = Self {
            runtime,
            session,
            uri,
            schema: format!("parted_{test}_{}", std::process::id()),
        };
        let schema = &live.schema;
        live.rows(&format!(
            "CREATE SCHEMA {schema}; SET search_path = {schema};
             CREATE TABLE ev (id int, at date, PRIMARY KEY (id, at)) PARTITION BY RANGE (at);
             CREATE TABLE ev_1 PARTITION OF ev FOR VALUES FROM ('2024-01-01') TO ('2024-02-01');
             CREATE TABLE ev_2 PARTITION OF ev FOR VALUES FROM ('2024-02-01') TO ('2024-03-01');
             CREATE TABLE ev_3 PARTITION OF ev FOR VALUES FROM ('2024-03-01') TO ('2024-04-01')
                 PARTITION BY RANGE (id);
             CREATE TABLE ev_3a PARTITION OF ev_3 DEFAULT;
             CREATE TABLE plain (n int PRIMARY KEY, id int, at date);
             ALTER TABLE plain ADD CONSTRAINT plain_key FOREIGN KEY (id, at) REFERENCES ev;
             CREATE TABLE parted (n int PRIMARY KEY, id int, at date,
                 CONSTRAINT parted_key FOREIGN KEY (id, at) REFERENCES ev) PARTITION BY RANGE (n);
             CREATE TABLE parted_1 PARTITION OF parted FOR VALUES FROM (0) TO (100);
             CREATE TABLE parted_2 PARTITION OF parted DEFAULT;"
        ));
        Some(live)
    }

    fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        let mut done = self
            .runtime
            .block_on(self.session.execute(sql, 1_000, JobId(1)));
        assert!(
            matches!(done.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            done.error
        );
        let result = done.statements.pop().and_then(|last| last.result_set);
        let rows = result.map(|set| set.rows).unwrap_or_default();
        rows.iter()
            .map(|row| {
                let cells = row.iter();
                cells
                    .map(|cell| cell.raw().unwrap_or_default().to_owned())
                    .collect()
            })
            .collect()
    }

    fn cli(&self, arguments: &[&str]) -> String {
        let root = std::env::temp_dir().join(&self.schema);
        std::fs::create_dir_all(&root).expect("temporary folder");
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", &root)
            .env("IGNATIUS_DATA_DIR", root.join("data"))
            .args(arguments)
            .args([&self.uri, "--schema", &self.schema])
            .output()
            .expect("ignatius runs");
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).expect("UTF-8")
    }

    fn related(&self, name: &str) -> (Vec<String>, Vec<String>) {
        let object = ObjectSummary {
            kind: ObjectKind::Table,
            schema: self.schema.clone(),
            name: name.into(),
            readable: true,
            detail: None,
        };
        let found = self
            .runtime
            .block_on(self.session.dependencies(&object))
            .expect("dependencies");
        let names = |list: Vec<ObjectSummary>| list.into_iter().map(|object| object.name).collect();
        (names(found.used_by), names(found.depends_on))
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA {} CASCADE", self.schema);
        let _ = self
            .runtime
            .block_on(self.session.execute(&sql, 1, JobId(2)));
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(&self.schema));
    }
}

#[test]
fn a_key_to_a_partitioned_table_is_listed_as_it_was_declared() {
    let Some(live) = Live::new("listed") else {
        return;
    };
    let schema = &live.schema;

    // Each table and partition that has the key points at `ev`, and at nothing else.
    let mermaid = live.cli(&["docs", "--format", "mermaid"]);
    let arrows: Vec<&str> = mermaid
        .lines()
        .filter(|line| line.contains("--o"))
        .collect();
    let arrows_to_partitions = arrows.iter().filter(|line| line.contains("ev_"));
    assert_eq!(arrows_to_partitions.count(), 0, "{mermaid}");
    assert_eq!(arrows.len(), 4 * 2, "one for each column: {mermaid}");
    for format in ["markdown", "json"] {
        let text = live.cli(&["docs", "--format", format]);
        assert!(text.contains(&format!("{schema}.ev.id")), "{text}");
        assert!(
            !text.contains(&format!("REFERENCES {schema}.ev_")),
            "{text}"
        );
        for partition in ["ev_1", "ev_2", "ev_3", "ev_3a"] {
            assert!(!text.contains(&format!("{partition}.id")), "{text}");
        }
        assert_eq!(text.matches("plain_key").count(), 1, "{text}");
        assert_eq!(text.matches("parted_key").count(), 3, "{text}");
    }

    let graph = live
        .runtime
        .block_on(live.session.schema_graph(Some(schema)))
        .expect("graph");
    let edges: Vec<(&str, &str)> = graph
        .edges
        .iter()
        .map(|edge| (edge.source_table.as_str(), edge.target_table.as_str()))
        .collect();
    let declared = [
        ("parted", "ev"),
        ("parted_1", "ev"),
        ("parted_2", "ev"),
        ("plain", "ev"),
    ];
    assert_eq!(edges, declared);

    // A partition is used through the table that it belongs to.
    for used in ["ev", "ev_1", "ev_3a"] {
        assert_eq!(live.related(used).0, ["parted", "plain"], "{used}");
    }
    for user in ["plain", "parted", "parted_1"] {
        assert_eq!(live.related(user).1, ["ev"], "{user}");
    }

    let names = |sql: String, column: usize| -> Vec<String> {
        let rows = live.rows(&sql).into_iter();
        rows.map(|mut row| row.swap_remove(column)).collect()
    };
    for (table, constraints) in [
        ("plain", ["plain_key", "plain_pkey"]),
        ("parted_1", ["parted_key", "parted_1_pkey"]),
    ] {
        let sql = object_sql::build_table_constraints_sql(schema, table).unwrap();
        assert_eq!(live.keys_only(names(sql, 0)), constraints);
        let sql = object_sql::build_table_foreign_keys_sql(schema, table).unwrap();
        assert_eq!(names(sql, 1), constraints[..1]);
        let sql = object_sql::build_table_unindexed_fks_sql(schema, table).unwrap();
        assert_eq!(names(sql, 0), constraints[..1]);
    }
    for referenced in ["ev", "ev_1", "ev_3a"] {
        let sql = object_sql::build_table_foreign_keys_sql(schema, referenced).unwrap();
        assert_eq!(names(sql, 1), ["parted_key", "plain_key"], "{referenced}");
    }
}

impl Live {
    /// PostgreSQL 18 also lists the `NOT NULL` constraints.
    fn keys_only(&self, names: Vec<String>) -> Vec<String> {
        let keys = names.into_iter();
        keys.filter(|name| !name.ends_with("_not_null")).collect()
    }
}

#[test]
fn a_key_that_is_not_validated_is_listed_once() {
    let Some(live) = Live::new("not_valid") else {
        return;
    };
    let schema = &live.schema;
    live.rows(&format!(
        "ALTER TABLE {schema}.plain DROP CONSTRAINT plain_key;
         ALTER TABLE {schema}.plain ADD CONSTRAINT plain_key FOREIGN KEY (id, at)
             REFERENCES {schema}.ev NOT VALID"
    ));
    let sql = object_sql::build_table_not_valid_constraints_sql(schema, "plain").unwrap();
    assert_eq!(live.rows(&sql).len(), 1);
}
