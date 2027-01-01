//! What a person relies on in expiry plans, seeded rows, table order, copies and
//! comparisons, definitions, array slices, keys with Shift and long lists.
//!
//! PostgreSQL is the judge where the claim is about PostgreSQL. Set
//! `IGNATIUS_TEST_PG_URI` to run those tests. Without it they skip.

#![allow(clippy::print_stderr)]

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ignatius::app::message::Direction;
use ignatius::app::model::{
    ConnectionPoolState, DataMaskingState, DataSyncState, ImportWizardState, ImportWizardStep,
    SyntheticSeedState,
};
use ignatius::app::{Action, Message, Model, update};
use ignatius::config::schema::KeySpec;
use ignatius::config::{Config, ThemeChoice};
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary};
use ignatius::postgres::session::{self, Session};
use ignatius::query::copy_sql::{build_row_xml, build_table_html, build_table_xml};
use ignatius::query::result::{ExecutionStatus, JobId, ResultSet};
use ignatius::query::value::Cell;
use ignatius::result_diff::{MAX_DIFF_CELL_BYTES, PinnedResult, diff_results};
use ignatius::sync::{DependencyGraph, ForeignKeyEdge, TableKey};
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use ignatius::{mask, pool, seed, sync, transfer};
use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};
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

/// One connection. The runtime drives it, so the two live together.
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

    /// The first column of the last statement.
    fn run(&self, sql: &str) -> Vec<String> {
        let mut execution = self
            .runtime
            .block_on(self.session.execute(sql, 1_000, JobId(1)));
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
        let last = execution.statements.pop().and_then(|last| last.result_set);
        let rows = last.map(|set| set.rows).unwrap_or_default();
        rows.iter()
            .map(|row| row[0].raw().unwrap_or_default().to_owned())
            .collect()
    }
}

/// Runs `body` with a schema of its own, which is dropped afterwards.
fn in_schema(body: impl FnOnce(&str, &Client, &str)) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(uri) = uri_or_skip() else { return };
    let schema = format!(
        "qa_tb_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let client = Client::connect(&uri);
    client.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path = {schema}"
    ));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        body(&uri, &client, &schema)
    }));
    drop(client);
    Client::connect(&uri).run(&format!("DROP SCHEMA {schema} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn ignatius(environment: &[(&str, &str)], arguments: &[&str]) -> Ran {
    let directory = tempfile::tempdir().expect("a directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", directory.path())
        .env("IGNATIUS_DATA_DIR", directory.path().join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in ["PGHOST", "PGPORT", "PGDATABASE", "PGUSER", "PGPASSWORD"] {
        command.env_remove(key);
    }
    let output = command
        .envs(environment.iter().copied())
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius");
    Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// The partitions that a plan would drop.
fn dropped(uri: &str, table: &str, cutoff: &str) -> BTreeSet<String> {
    let options = "partition plan --period monthly --start 2031-01-01 --count 1";
    let mut arguments: Vec<&str> = options.split(' ').collect();
    arguments.extend(["--table", table, "--expire-before", cutoff, uri]);
    let ran = ignatius(&[], &arguments);
    assert_eq!(ran.code, Some(0), "{table} {cutoff}: {}", ran.stderr);
    ran.stdout
        .lines()
        .filter_map(|line| line.strip_prefix("DROP TABLE "))
        .map(|name| name.trim_end_matches(';').replace('"', ""))
        .collect()
}

/// Every partition holds a row at the last moment it can. A plan may drop exactly
/// those without a row at or after the cutoff, in whatever zone the bounds are shown.
#[test]
fn an_expiry_plan_never_drops_a_row_from_after_the_cutoff_in_any_time_zone() {
    in_schema(|uri, client, schema| {
        let role = format!("{schema}_role");
        client.run(&format!("CREATE ROLE {role} LOGIN PASSWORD 'qa'"));
        let (front, host) = uri.rsplit_once('@').expect("a user in the URI");
        let scheme = front.split_once("://").expect("a scheme").0;
        let theirs = format!("{scheme}://{role}:qa@{host}");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for (round, zone) in [
                "UTC",
                "Africa/Johannesburg",
                "America/New_York",
                "Asia/Kolkata",
                "Australia/Lord_Howe",
                "Pacific/Apia",
            ]
            .into_iter()
            .enumerate()
            {
                let table = format!("ev{round}");
                client.run(&format!(
                    "ALTER ROLE {role} SET timezone = '{zone}';
                     SET timezone = '{zone}';
                     CREATE TABLE {table} (at timestamptz NOT NULL) PARTITION BY RANGE (at);
                     CREATE TABLE {table}_rest PARTITION OF {table} DEFAULT;
                     CREATE TABLE {table}_first PARTITION OF {table}
                         FOR VALUES FROM (MINVALUE) TO ('2026-02-01');
                     CREATE TABLE {table}_last PARTITION OF {table}
                         FOR VALUES FROM ('2035-01-01') TO (MAXVALUE);
                     DO $$ BEGIN FOR m IN 2..12 LOOP
                         -- Two partitions meet in the hour that New York has twice.
                         EXECUTE format('CREATE TABLE {table}_%s PARTITION OF {table}
                             FOR VALUES FROM (%L) TO (%L)', m,
                             CASE m WHEN 11 THEN '2026-11-01 05:30+00' ELSE
                                 make_timestamptz(2026, m, 1, 0, 0, 0)::text END,
                             CASE m WHEN 10 THEN '2026-11-01 05:30+00' ELSE
                                 (make_timestamptz(2026, m, 1, 0, 0, 0)
                                  + interval '1 month')::text END);
                     END LOOP; END $$;
                     INSERT INTO {table} SELECT (substring(
                         pg_get_expr(relpartbound, oid) FROM 'TO \\(''([^'']+)'''))::timestamptz
                         - interval '1 microsecond'
                         FROM pg_class WHERE relispartition AND relname LIKE '{table}\\_%'
                         AND pg_get_expr(relpartbound, oid) LIKE '%TO (''%';
                     INSERT INTO {table} VALUES ('2035-06-01')"
                ));
                for cutoff in ["2026-02-01", "2026-04-01", "2026-11-01", "2026-12-01"] {
                    let safe: BTreeSet<String> = client
                        .run(&format!(
                            "SELECT '{schema}.' || relname FROM pg_class c JOIN {table} t
                                 ON t.tableoid = c.oid
                             GROUP BY relname
                             HAVING max(at) < timestamptz '{cutoff} 00:00+00'"
                        ))
                        .into_iter()
                        .collect();
                    let plan = dropped(&theirs, &format!("{schema}.{table}"), cutoff);
                    assert_eq!(plan, safe, "{zone}, before {cutoff}");
                }
            }
        }));
        client.run(&format!("DROP ROLE {role}"));
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
    });
}

/// Only the partitions attached to the table itself count, whatever lies below.
#[test]
fn an_expiry_plan_runs_and_leaves_detached_and_deeper_partitions_alone() {
    in_schema(|uri, client, schema| {
        client.run(
            "CREATE TABLE ev (d date, loaded date, kind text) PARTITION BY RANGE (d);
             CREATE TABLE ev_old PARTITION OF ev
                 FOR VALUES FROM ('2024-01-01') TO ('2025-01-01') PARTITION BY LIST (kind);
             CREATE TABLE ev_old_a PARTITION OF ev_old FOR VALUES IN ('a');
             CREATE TABLE ev_live PARTITION OF ev
                 FOR VALUES FROM ('2026-01-01') TO ('2027-01-01') PARTITION BY RANGE (loaded);
             CREATE TABLE ev_live_deep PARTITION OF ev_live
                 FOR VALUES FROM ('2020-01-01') TO ('2021-01-01') PARTITION BY HASH (kind);
             CREATE TABLE ev_live_deep_0 PARTITION OF ev_live_deep
                 FOR VALUES WITH (MODULUS 1, REMAINDER 0);
             CREATE TABLE ev_live_rest PARTITION OF ev_live DEFAULT;
             CREATE TABLE ev_gone PARTITION OF ev FOR VALUES FROM ('2023-01-01') TO ('2024-01-01');
             INSERT INTO ev VALUES ('2024-05-05', '2024-05-05', 'a'),
                 ('2026-05-05', '2020-05-05', 'b'), ('2023-05-05', '2020-05-05', 'c');
             ALTER TABLE ev DETACH PARTITION ev_gone",
        );
        let table = format!("{schema}.ev");
        let options = "partition plan --period monthly --start 2027-01-01 --count 2 \
                       --expire-before 2026-01-01";
        let mut arguments: Vec<&str> = options.split_whitespace().collect();
        arguments.extend(["--table", &table, uri]);
        let plan = ignatius(&[], &arguments);
        assert_eq!(plan.code, Some(0), "{}", plan.stderr);
        client.run(&plan.stdout);
        let kept = client.run("SELECT kind FROM ev UNION ALL SELECT kind FROM ev_gone ORDER BY 1");
        assert_eq!(kept, ["b", "c"], "{}", plan.stdout);
        let made =
            client.run("SELECT count(*)::text FROM pg_inherits WHERE inhparent = 'ev'::regclass");
        assert_eq!(made, ["3"]);

        let arguments = [
            "partition",
            "status",
            uri,
            "--schema",
            schema,
            "--format",
            "json",
        ];
        let status = ignatius(&[], &arguments);
        let status: serde_json::Value = serde_json::from_str(&status.stdout).expect("JSON");
        let parents = status["parents"].as_array().expect("parents");
        let top = parents.iter().find(|parent| parent["table"] == "ev");
        let levels: BTreeMap<&str, u64> = top.expect("ev")["partitions"]
            .as_array()
            .expect("partitions")
            .iter()
            .map(|entry| {
                (
                    entry["name"].as_str().unwrap(),
                    entry["level"].as_u64().unwrap(),
                )
            })
            .collect();
        for (name, level) in [("ev_live", 1), ("ev_live_deep", 2), ("ev_live_deep_0", 3)] {
            assert_eq!(levels.get(name), Some(&level), "{levels:?}");
        }
    });
}

/// PostgreSQL checks every key of the script. `a_leaf` sorts before the cycle of
/// three that it hangs from.
#[test]
fn a_seed_script_runs_with_keys_to_unique_columns_and_below_a_cycle() {
    in_schema(|uri, client, schema| {
        client.run(
            "CREATE TABLE land (id int PRIMARY KEY, code uuid NOT NULL UNIQUE,
                 \"Big No\" bigint NOT NULL UNIQUE);
             CREATE TABLE city (code uuid NOT NULL REFERENCES land (code),
                 id int PRIMARY KEY, big bigint NOT NULL REFERENCES land (\"Big No\"),
                 land int NOT NULL REFERENCES land, again uuid REFERENCES land (code),
                 up int REFERENCES city);
             CREATE TABLE x (id int PRIMARY KEY, z int);
             CREATE TABLE y (id int PRIMARY KEY, x int NOT NULL REFERENCES x);
             CREATE TABLE z (id int PRIMARY KEY, y int NOT NULL REFERENCES y);
             ALTER TABLE x ADD FOREIGN KEY (z) REFERENCES z DEFERRABLE INITIALLY DEFERRED;
             CREATE TABLE a_leaf (id int PRIMARY KEY, z int NOT NULL REFERENCES z)",
        );
        let arguments = [
            "seed", uri, "--schema", schema, "--rows", "7", "--format", "sql",
        ];
        let script = ignatius(&[], &arguments);
        assert_eq!(script.code, Some(0), "{}", script.stderr);
        client.run(&script.stdout);
        let rows = "SELECT concat_ws(' ', (SELECT count(*) FROM land), (SELECT count(*) FROM city),
            (SELECT count(*) FROM x), (SELECT count(*) FROM y), (SELECT count(*) FROM z),
            (SELECT count(*) FROM a_leaf))";
        assert_eq!(client.run(rows), ["7 7 7 7 7 7"], "{}", script.stdout);
        // `--insert` goes another way: one connection, with keys after the highest.
        client.run("TRUNCATE land, city, x, y, z, a_leaf");
        let inserted = ignatius(
            &[],
            &["seed", uri, "--schema", schema, "--rows", "7", "--insert"],
        );
        assert_eq!(inserted.code, Some(0), "{}", inserted.stderr);
        assert_eq!(client.run(rows), ["7 7 7 7 7 7"]);
    });
}

fn table(index: usize) -> TableKey {
    TableKey::new("public", format!("t{index}"))
}

/// Compared with a search of every path: a table waits for each parent that does
/// not also wait for it, and only tables that reach themselves are called cyclic.
#[test]
fn every_small_graph_is_ordered_with_parents_first() {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut below = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize % limit
    };
    for round in 0..4_000 {
        let count = 1 + below(7);
        let edges: Vec<(usize, usize)> = (0..below(2 * count + 1))
            .map(|_| (below(count), below(count)))
            .collect();
        let mut reaches = vec![vec![false; count]; count];
        for &(from, to) in edges.iter().filter(|(from, to)| from != to) {
            reaches[from][to] = true;
        }
        for over in 0..count {
            for from in 0..count {
                for to in 0..count {
                    reaches[from][to] |= reaches[from][over] && reaches[over][to];
                }
            }
        }
        let keys: Vec<ForeignKeyEdge> = edges
            .iter()
            .enumerate()
            .map(|(n, &(from, to))| ForeignKeyEdge {
                from: table(from),
                to: table(to),
                constraint_name: format!("fk{n}"),
            })
            .collect();
        let tables: Vec<TableKey> = (0..count).map(table).collect();
        let plan = DependencyGraph::build(&tables, &keys).compute_sync_plan();
        let place = |index: usize| {
            let mut found = plan.insert_order.iter().enumerate();
            found
                .find(|(_, key)| **key == table(index))
                .expect("placed")
                .0
        };
        assert_eq!(plan.insert_order.len(), count, "round {round}: {edges:?}");
        for &(child, parent) in &edges {
            assert!(
                reaches[parent][child] || child == parent || place(parent) < place(child),
                "round {round}: t{child} before t{parent} in {:?} for {edges:?}",
                plan.insert_order
            );
        }
        let cyclic: Vec<TableKey> = (0..count).filter(|n| reaches[*n][*n]).map(table).collect();
        assert_eq!(plan.cyclic_tables, cyclic, "round {round}: {edges:?}");
        assert_eq!(plan.has_cycles, !cyclic.is_empty());
        let mut back = plan.truncate_order.clone();
        back.reverse();
        assert_eq!(back, plan.insert_order);
        // The order does not depend on the order in which the catalogue lists them.
        let turned: Vec<TableKey> = tables.into_iter().rev().collect();
        let again = DependencyGraph::build(&turned, &keys).compute_sync_plan();
        assert_eq!(again, plan, "round {round}: {edges:?}");
    }
}

/// The text of a definition is SQL that gives the same routines again.
#[test]
fn the_definition_of_an_overloaded_name_recreates_every_routine() {
    in_schema(|_uri, client, schema| {
        client.run(
            r#"CREATE DOMAIN "od
d;" AS int;
             CREATE FUNCTION "F;x"(a int) RETURNS int LANGUAGE sql AS 'SELECT 1; SELECT 2;';
             CREATE FUNCTION "F;x"(a text) RETURNS text LANGUAGE plpgsql
                 AS $f$ BEGIN RETURN $q$;$q$; END $f$;
             CREATE FUNCTION "F;x"(a int, b int) RETURNS int LANGUAGE sql
                 BEGIN ATOMIC SELECT 3; SELECT 4; END;
             CREATE PROCEDURE "F;x"(a int, b text) LANGUAGE sql AS 'SELECT 5';
             CREATE AGGREGATE "F;x"("od
d;") (SFUNC = int4pl, STYPE = int);
             CREATE FUNCTION solo() RETURNS int LANGUAGE sql AS 'SELECT 6'"#,
        );
        let sources = r#"SELECT string_agg(md5(prokind::text || prosrc || coalesce(prosqlbody::text,'')
                 || pg_get_function_identity_arguments(oid)), ' ' ORDER BY oid)
             FROM pg_proc WHERE pronamespace = current_schema()::regnamespace"#;
        let definition = |name: &str| {
            let object = ObjectSummary {
                kind: ObjectKind::Function,
                schema: schema.to_owned(),
                name: name.to_owned(),
                readable: true,
                detail: None,
            };
            let read = client.session.definition(&object);
            client
                .runtime
                .block_on(read)
                .map(|definition| definition.text)
        };
        let text = definition("F;x").expect("definition");
        assert!(
            text.starts_with("-- 5 routines have this name.\n"),
            "{text}"
        );
        assert_eq!(text.matches("CREATE OR REPLACE ").count(), 4, "{text}");
        // The parse trees of BEGIN ATOMIC hold positions, so compare without them.
        let sources = sources.replace(
            "coalesce(prosqlbody::text,'')",
            "(prosqlbody IS NULL)::text",
        );
        let before = client.run(&sources);
        client.run(&text);
        assert_eq!(client.run(&sources), before);
        assert!(
            definition("solo")
                .expect("definition")
                .starts_with("CREATE OR REPLACE")
        );
        assert!(definition("nobody").is_err());
    });
}

/// PostgreSQL gives the slice, and a value is still asked for where one can stand.
#[test]
fn a_slice_and_a_parameter_can_stand_side_by_side() {
    in_schema(|uri, client, schema| {
        client.run("CREATE TABLE arr AS SELECT ARRAY[1,2,3,4] AS a, 2 AS lo, 3 AS n");
        let query = |expression: &str, values: &[&str]| {
            let sql = format!("SELECT ({expression})::text FROM {schema}.arr");
            let mut arguments = vec!["query", uri, "-c", &sql, "--format", "csv"];
            for value in values {
                arguments.extend(["--param-env", value]);
            }
            ignatius(&[("QA_TWO", "2"), ("QA_FOUR", "4")], &arguments)
        };
        for (expression, values, expected) in [
            ("a[1:n]", &[][..], "{1,2,3}"),
            ("a[(lo):n]", &[], "{2,3}"),
            ("a[a[2] :n]", &[], "{2,3}"),
            ("a[lo : n]", &[], "{2,3}"),
            ("a[1:n][lo : n]", &[], "{}"),
            (
                "a[:low : :high]",
                &["low=QA_TWO", "high=QA_FOUR"],
                "{2,3,4}",
            ),
            ("a[1:n] || :more::int", &["more=QA_FOUR"], "{1,2,3,4}"),
            ("(a[1:lo])[:n]", &["n=QA_TWO"], "2"),
            ("ARRAY[(1), :more::int]", &["more=QA_FOUR"], "{1,4}"),
        ] {
            let ran = query(expression, values);
            assert_eq!(ran.code, Some(0), "{expression}: {}", ran.stderr);
            let shown = ran
                .stdout
                .lines()
                .nth(1)
                .unwrap_or_default()
                .trim_matches('"');
            assert_eq!(shown, expected, "{expression}: {}", ran.stdout);
        }
        let refused = query("a[1:n]", &["n=QA_TWO"]);
        assert_ne!(
            refused.code,
            Some(0),
            "a value that nothing uses is not dropped silently"
        );
    });
}

/// A refused runbook has changed nothing, and naming one cell does not get round it.
#[test]
fn a_runbook_over_the_limit_runs_none_of_its_cells() {
    in_schema(|uri, client, schema| {
        let directory = tempfile::tempdir().expect("a directory");
        let file = directory.path().join("long.md");
        let path = file.to_str().expect("utf8");
        let first = format!("```sql --name first\nCREATE TABLE {schema}.made ()\n```\n");
        std::fs::write(
            &file,
            first.clone() + &"```sql\nSELECT 1\n```\n".repeat(200),
        )
        .unwrap();
        for extra in [&[][..], &["--cell", "first"]] {
            let mut arguments = vec!["runbook", uri, "-f", path, "--allow-writes"];
            arguments.extend(extra);
            let ran = ignatius(&[], &arguments);
            assert_eq!(ran.code, Some(2), "{}", ran.stderr);
            assert!(
                ran.stderr.contains("more than 200 SQL cells"),
                "{}",
                ran.stderr
            );
        }
        let made = "SELECT (to_regclass('made') IS NOT NULL)::text";
        assert_eq!(client.run(made), ["false"]);
        std::fs::write(&file, first + &"```sql\nSELECT 1\n```\n".repeat(199)).unwrap();
        let ran = ignatius(&[], &["runbook", uri, "-f", path, "--allow-writes"]);
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert_eq!(client.run(made), ["true"]);
    });
}

/// What an XML reader makes of character data: references resolved.
fn read_xml(text: &str) -> String {
    [
        "&#10;\n", "&#13;\r", "&#9;\t", "&lt;<", "&gt;>", "&quot;\"", "&apos;'", "&amp;&",
    ]
    .iter()
    .fold(text.to_owned(), |text, pair| {
        let (reference, character) = pair.split_at(pair.len() - 1);
        text.replace(reference, character)
    })
}

#[test]
fn an_xml_reader_gets_the_text_that_was_copied() {
    for value in [
        "a\nb",
        "a\r\nb\tc",
        "\n",
        "\\n",
        "&#10;",
        "<br>\n&amp;",
        "'\"\t",
        "é\n漢",
    ] {
        let columns = [value.to_owned()];
        let row = [Cell::Text(value.to_owned())];
        let table = build_table_xml(&columns, &[&row], 1).expect("XML").0;
        for xml in [build_row_xml(&columns, &row).expect("XML"), table] {
            let (_, cell) = xml.split_once("<column name=\"").expect("a cell");
            let (name, rest) = cell.split_once("\">").expect("a name");
            let (text, _) = rest.split_once("</column>").expect("an end");
            assert_eq!(
                (read_xml(name).as_str(), read_xml(text).as_str()),
                (value, value),
                "{xml}"
            );
            // A reader folds a bare line break or tab in an attribute.
            assert!(!name.contains(['\n', '\r', '\t']), "{xml}");
        }
        let html = build_table_html(&columns, &[&row], 1).expect("HTML").0;
        assert_eq!(
            html.matches("<br>\n").count(),
            2 * value.matches('\n').count(),
            "{html}"
        );
    }
}

/// Around the size limit of a cell, with characters that lie across it.
#[test]
fn a_comparison_finds_one_changed_letter_at_every_length() {
    let set = |text: &str| {
        let mut set = ResultSet::with_column_types(vec!["id".into(), "v".into()], vec![], 10);
        set.rows
            .push(vec![Cell::Text("1".into()), Cell::Text(text.into())]);
        set.rows_seen = 1;
        set
    };
    for letter in ["x", "é", "漢", "𝄞"] {
        for extra in [-200_isize, -1, 0, 1, 2, 3, 200, 70_000] {
            let count = MAX_DIFF_CELL_BYTES.checked_add_signed(extra).unwrap() / letter.len();
            let text = letter.repeat(count);
            let pinned = PinnedResult::capture(&set(&text), None, None, None).expect("pinned");
            let same = diff_results(&pinned, &set(&text), None);
            assert_eq!(
                (same.changed_count, same.unchanged_count),
                (0, 1),
                "{letter} {extra}"
            );
            let changed = format!("{}z", letter.repeat(count - 1));
            let differs = diff_results(&pinned, &set(&changed), None);
            assert_eq!(
                (differs.changed_count, differs.unchanged_count),
                (1, 0),
                "{letter} {extra}"
            );
        }
    }
}

fn bound_to(spec: &str) -> Result<Keymap, String> {
    let keys = BTreeMap::from([("run-buffer".to_owned(), KeySpec::One(spec.to_owned()))]);
    Keymap::from_config(&keys).map_err(|refused| format!("{refused:?}"))
}

/// Every key that the configuration accepts with Shift alone has an event of a
/// terminal that fires it, and that event only.
#[test]
fn an_accepted_key_with_shift_fires_and_leaves_the_plain_key_alone() {
    let (shift, none) = (KeyModifiers::SHIFT, KeyModifiers::NONE);
    for letter in ('a'..='z').chain(['é', 'ø', 'ж', 'ω', 'ß', 'ı', '1', '!', '漢', '/']) {
        let capital: String = letter.to_uppercase().collect();
        let mut typed = capital.chars();
        let sent = typed
            .next()
            .filter(|&c| typed.next().is_none() && c != letter);
        let Ok(keymap) = bound_to(&format!("shift+{letter}")) else {
            assert!(
                !letter.is_ascii_lowercase() && !"éøжω".contains(letter),
                "{letter}"
            );
            continue;
        };
        let capital = sent.unwrap_or_else(|| panic!("shift+{letter} never fires"));
        let press =
            |code, modifiers| keymap.resolve(&KeyEvent::new(KeyCode::Char(code), modifiers));
        assert_eq!(press(capital, shift), Some(Action::RunBuffer), "{letter}");
        // Caps Lock types a capital without Shift.
        assert_eq!(press(capital, none), Some(Action::Insert(capital)));
        assert_eq!(press(letter, none), Some(Action::Insert(letter)));
    }
    let keymap = bound_to("shift+tab").expect("accepted");
    let press = |code, modifiers| keymap.resolve(&KeyEvent::new(code, modifiers));
    assert_eq!(press(KeyCode::BackTab, shift), Some(Action::RunBuffer));
    assert_ne!(press(KeyCode::Tab, none), Some(Action::RunBuffer));
    // Two actions on one key are still an error.
    let keys = [("quit", "shift+q"), ("run-buffer", "shift+Q")]
        .map(|(name, key)| (name.to_owned(), KeySpec::One(key.to_owned())));
    assert!(Keymap::from_config(&BTreeMap::from(keys)).is_err());
    // Nothing that a person types is lost to the defaults.
    for character in ' '..='~' {
        for modifiers in [none, shift] {
            let event = KeyEvent::new(KeyCode::Char(character), modifiers);
            assert_eq!(
                Keymap::new().resolve(&event),
                Some(Action::Insert(character))
            );
        }
    }
}

fn name(index: usize) -> String {
    format!("row_{index:03}")
}

/// Opens one screen with `count` rows. Every change to it goes through a key.
fn screen_with(which: &str, count: usize) -> Model {
    let names = || (0..count).map(name);
    let keys: Vec<TableKey> = names().map(|name| TableKey::new("public", name)).collect();
    let mut model = Model::new(100);
    model.size = (80, 24);
    model.presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        true,
    );
    match which {
        "import" => {
            let mappings = names().map(|name| transfer::ImportColumnMapping {
                source_column: name,
                target_column: "target".into(),
                target_type: "text".into(),
                is_nullable: true,
                skip: false,
            });
            model.import_wizard = Some(ImportWizardState {
                step: ImportWizardStep::ColumnMapping,
                preview: Some(transfer::ImportPreview {
                    headers: names().collect(),
                    sample_rows: Vec::new(),
                    column_mappings: mappings.collect(),
                    estimated_rows: 1,
                    delimiter: b',',
                }),
                ..ImportWizardState::new("public".into(), "orders".into())
            });
        }
        "pools" => {
            let pools = names().map(|database| pool::PgBouncerPool {
                database,
                ..Default::default()
            });
            model.connection_pool = Some(ConnectionPoolState {
                report: Some(pool::PoolReport {
                    pools: pools.collect(),
                    ..Default::default()
                }),
                loading: false,
                ..Default::default()
            });
        }
        "masking" => {
            let candidates = names().map(|column| mask::PiiCandidate {
                schema: "public".into(),
                table: "customers".into(),
                column,
                data_type: "text".into(),
                pii_type: mask::PiiType::Email,
                rule: mask::MaskRule::Email,
                confidence: 90,
            });
            model.data_masking = Some(DataMaskingState {
                report: Some(mask::MaskReport {
                    candidates: candidates.collect(),
                    ..Default::default()
                }),
                loading: false,
                ..Default::default()
            });
        }
        "sync" => {
            let graph = DependencyGraph::build(&keys, &[]);
            model.data_sync = Some(DataSyncState {
                plan: Some(graph.compute_sync_plan()),
                graph: Some(graph),
                sync_report: Some(sync::SyncReport::default()),
                loading: false,
                ..Default::default()
            });
        }
        _ => {
            let tables = keys.iter().map(|key| seed::TableGenerator {
                key: key.clone(),
                columns: Vec::new(),
                has_identity: false,
                computes_key: false,
                composite_foreign_keys: Vec::new(),
                unique_keys: Vec::new(),
            });
            model.synthetic_seed = Some(SyntheticSeedState {
                tables: tables.collect(),
                loading: false,
                ..Default::default()
            });
        }
    }
    model
}

fn press(model: &mut Model, action: Action) {
    update(model, Message::Action(action));
}

fn draw(model: &Model, size: (u16, u16)) -> String {
    render_to_string(model, &Keymap::new(), &model.presentation, size.0, size.1)
}

#[test]
fn lists_of_0_1_and_500_rows_show_the_row_that_the_next_key_changes() {
    for which in ["import", "pools", "masking", "sync", "seed"] {
        for count in [0, 1, 500] {
            for size in [(80, 24), (120, 40)] {
                let mut model = screen_with(which, count);
                model.size = size;
                let row = |index: usize| name(index);
                draw(&model, size);
                for step in 0..count.min(60) {
                    let shown = draw(&model, size);
                    assert!(
                        shown.contains(&row(step)),
                        "{which} {size:?} row {step}:\n{shown}"
                    );
                    press(&mut model, Action::Move(Direction::Down));
                }
                for _ in 0..count {
                    press(&mut model, Action::Move(Direction::Down));
                }
                let shown = draw(&model, size);
                // The end of the list, with no empty rows below hidden ones above.
                let last = count.saturating_sub(1);
                assert!(
                    count == 0 || shown.contains(&row(last)),
                    "{which} {size:?}:\n{shown}"
                );
                assert!(
                    count < 500 || shown.contains(&row(last - 3)),
                    "{which}:\n{shown}"
                );
                for step in (last.saturating_sub(60)..=last).rev().take(count) {
                    let shown = draw(&model, size);
                    assert!(
                        shown.contains(&row(step)),
                        "{which} {size:?} up {step}:\n{shown}"
                    );
                    press(&mut model, Action::Move(Direction::Up));
                }
            }
        }
    }
}

/// The SQL tab lists no columns, so Space there may not change the rule of one.
#[test]
fn a_masking_rule_changes_only_where_its_column_is_shown() {
    let mut model = screen_with("masking", 40);
    let rules = |model: &Model| {
        let report = model
            .data_masking
            .as_ref()
            .unwrap()
            .report
            .as_ref()
            .unwrap();
        report
            .candidates
            .iter()
            .map(|c| c.rule.clone())
            .collect::<Vec<_>>()
    };
    let before = rules(&model);
    press(&mut model, Action::Insert('2'));
    press(&mut model, Action::Insert(' '));
    assert_eq!(rules(&model), before);
    assert!(draw(&model, (80, 24)).contains("Press 1 to choose the column"));
    press(&mut model, Action::Insert('1'));
    for _ in 0..30 {
        press(&mut model, Action::Move(Direction::Down));
    }
    let shown = draw(&model, (80, 24));
    assert!(shown.contains(&name(30)), "{shown}");
    press(&mut model, Action::Insert(' '));
    let after = rules(&model);
    let changed: Vec<usize> = (0..40).filter(|&n| after[n] != before[n]).collect();
    assert_eq!(changed, [30]);
}

/// Whatever the size, the keys reach every fact, and a larger window afterwards
/// leaves no gap at the end.
#[test]
fn connection_details_can_be_read_to_the_end_at_every_size() {
    let all = |model: &Model| {
        let mut words = BTreeSet::new();
        let mut model = model.clone();
        press(&mut model, Action::MoveBufferStart);
        for _ in 0..400 {
            let shown = draw(&model, model.size);
            let words_only = shown.replace(|c: char| !c.is_ascii(), " ");
            words.extend(words_only.split_whitespace().map(str::to_owned));
            let before = model.connection_details_scroll;
            press(&mut model, Action::Move(Direction::Down));
            if model.connection_details_scroll == before {
                break;
            }
        }
        words
    };
    for size in [(200, 100), (80, 24), (60, 16), (40, 12)] {
        let mut model = Model::new(100);
        model.connection_details = true;
        model.size = size;
        let words = all(&model);
        for word in ["Target", "TLS", "closes."] {
            assert!(words.contains(word), "{word} at {size:?}: {words:?}");
        }
        press(&mut model, Action::MoveBufferEnd);
        assert!(
            draw(&model, size).contains("closes."),
            "{}",
            draw(&model, size)
        );
        model.size = (200, 100);
        let whole = draw(&model, model.size);
        assert!(
            whole.contains("Target") && whole.contains("closes."),
            "{whole}"
        );
        // A key that types changes neither the panel nor the editor under it.
        press(&mut model, Action::Insert('x'));
        assert!(model.connection_details && model.editor.text().is_empty());
    }
}
