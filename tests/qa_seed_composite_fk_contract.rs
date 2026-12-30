//! Live PostgreSQL contract tests for composite foreign-key seeding.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run these against a disposable database.
//! Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::seed;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

struct Client {
    runtime: tokio::runtime::Runtime,
    session: Session,
}

impl Client {
    fn connect(uri: &str) -> Self {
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
        Self { runtime, session }
    }

    fn run(&self, sql: &str) -> Vec<String> {
        let mut execution = self
            .runtime
            .block_on(self.session.execute(sql, 1_000, JobId(1)));
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
        execution
            .statements
            .pop()
            .and_then(|statement| statement.result_set)
            .map(|set| set.rows)
            .unwrap_or_default()
            .iter()
            .map(|row| row[0].raw().unwrap_or_default().to_owned())
            .collect()
    }
}

fn in_schema(setup: &str, body: impl FnOnce(&mut Client, &str)) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(uri) = uri_or_skip() else { return };
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let schema = format!("qa_seed_fk_{}_{next}", std::process::id());
    let qs = ignatius::query::identifiers::quote_identifier(&schema);
    let mut client = Client::connect(&uri);
    client.run(&format!(
        "CREATE SCHEMA {qs}; SET search_path = {qs}; {setup}"
    ));
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&mut client, &schema)));
    drop(client);
    Client::connect(&uri).run(&format!("DROP SCHEMA IF EXISTS {qs} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn live_seed_handles_2col_3col_reversed_mixed_case_nullable_and_partitioned_composite_fks() {
    let setup = r#"
        CREATE TABLE "MixedParent" (
            "Tenant Id" int NOT NULL,
            "Code" text NOT NULL,
            "Seq" int NOT NULL,
            PRIMARY KEY ("Tenant Id", "Code", "Seq")
        ) PARTITION BY RANGE ("Tenant Id");
        CREATE TABLE "MixedParent_p1" PARTITION OF "MixedParent"
            FOR VALUES FROM (MINVALUE) TO (1000000);
        CREATE TABLE "MixedParent_p2" PARTITION OF "MixedParent"
            FOR VALUES FROM (1000000) TO (MAXVALUE);

        CREATE TABLE "ChildReversed" (
            id int PRIMARY KEY,
            "My Seq" int NOT NULL,
            "My Code" text NOT NULL,
            "My Tenant" int NOT NULL,
            FOREIGN KEY ("My Seq", "My Code", "My Tenant")
                REFERENCES "MixedParent" ("Seq", "Code", "Tenant Id")
        );

        CREATE TABLE pair_parent (
            a int NOT NULL,
            b text NOT NULL,
            PRIMARY KEY (a, b)
        );
        CREATE TABLE pair_child (
            id int PRIMARY KEY,
            pa int,
            pb text,
            FOREIGN KEY (pa, pb) REFERENCES pair_parent (a, b)
        );
    "#;
    in_schema(setup, |client, schema| {
        let mut plan = client
            .runtime
            .block_on(client.session.analyze_seed_plan(Some(schema)))
            .expect("analyze_seed_plan");

        let child_rev = plan
            .iter()
            .find(|t| t.key.table == "ChildReversed")
            .expect("ChildReversed in plan");
        assert_eq!(
            child_rev.composite_foreign_keys.len(),
            1,
            "partitioned parent FK must not be duplicated per partition: {:?}",
            child_rev.composite_foreign_keys
        );
        assert_eq!(
            child_rev.composite_foreign_keys[0].columns,
            vec!["My Seq", "My Code", "My Tenant"]
        );
        assert_eq!(
            child_rev.composite_foreign_keys[0].parent_columns,
            vec!["Seq", "Code", "Tenant Id"]
        );

        client
            .runtime
            .block_on(client.session.prepare_seed_insert(&mut plan))
            .expect("prepare_seed_insert");
        let report = seed::generate_fixtures(&plan, 8, 42);
        let inserted = client
            .runtime
            .block_on(client.session.execute_synthetic_seed(&report))
            .expect("execute_synthetic_seed");
        assert_eq!(inserted, 32);

        let qs = ignatius::query::identifiers::quote_identifier(schema);
        assert_eq!(
            client.run(&format!("SELECT count(*) FROM {qs}.\"ChildReversed\"")),
            ["8"]
        );
        assert_eq!(
            client.run(&format!(
                "SELECT count(*) FROM {qs}.\"ChildReversed\" c \
                 WHERE NOT EXISTS (SELECT 1 FROM {qs}.\"MixedParent\" p \
                   WHERE p.\"Tenant Id\" = c.\"My Tenant\" \
                     AND p.\"Code\" = c.\"My Code\" \
                     AND p.\"Seq\" = c.\"My Seq\")"
            )),
            ["0"]
        );
        assert_eq!(
            client.run(&format!(
                "SELECT count(*) FROM {qs}.pair_child c \
                 WHERE NOT EXISTS (SELECT 1 FROM {qs}.pair_parent p \
                   WHERE p.a = c.pa AND p.b = c.pb)"
            )),
            ["0"]
        );
    });
}

#[test]
fn live_seed_fills_self_referential_composite_fk_on_insert() {
    let setup = r#"
        CREATE TABLE self_comp (
            tenant_id int NOT NULL,
            item_id int NOT NULL,
            parent_tenant int NOT NULL,
            parent_item int NOT NULL,
            PRIMARY KEY (tenant_id, item_id),
            FOREIGN KEY (parent_tenant, parent_item) REFERENCES self_comp (tenant_id, item_id)
        );
    "#;
    in_schema(setup, |client, schema| {
        let mut plan = client
            .runtime
            .block_on(client.session.analyze_seed_plan(Some(schema)))
            .expect("analyze_seed_plan");
        client
            .runtime
            .block_on(client.session.prepare_seed_insert(&mut plan))
            .expect("prepare_seed_insert");
        let (report, findings) = seed::generate_checked_fixtures(&plan, 8, 42);
        assert_eq!(findings, seed::SeedFindings::default());
        let inserted = client
            .runtime
            .block_on(client.session.execute_synthetic_seed(&report))
            .expect("execute_synthetic_seed");
        assert_eq!(inserted, 8);
    });
}

#[test]
fn live_seed_dry_run_never_emits_empty_sql_literal_for_self_referential_composite_fk() {
    let setup = r#"
        CREATE TABLE self_comp (
            tenant_id int NOT NULL,
            item_id int NOT NULL,
            parent_tenant int NOT NULL,
            parent_item int NOT NULL,
            PRIMARY KEY (tenant_id, item_id),
            FOREIGN KEY (parent_tenant, parent_item) REFERENCES self_comp (tenant_id, item_id)
        );
    "#;
    in_schema(setup, |client, schema| {
        let plan = client
            .runtime
            .block_on(client.session.analyze_seed_plan(Some(schema)))
            .expect("analyze_seed_plan");
        let report = seed::generate_fixtures(&plan, 2, 7);
        for table in &report.tables {
            for (row_idx, row) in table.rows.iter().enumerate() {
                for (col_idx, value) in row.iter().enumerate() {
                    assert!(
                        !value.is_empty(),
                        "table {} row {row_idx} col {col_idx} ({}) emitted empty SQL literal: {row:?}",
                        table.key.display(),
                        table.columns[col_idx]
                    );
                }
            }
        }
        let sql = report.render_sql();
        assert!(
            !sql.contains(", ,") && !sql.contains(", )") && !sql.contains("(, "),
            "emitted syntactically invalid SQL with empty literal:\n{sql}"
        );
    });
}
