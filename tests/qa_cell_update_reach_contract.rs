//! What a person gets who presses `Ctrl+K u` on a result cell, or `e` on a nested value: an
//! `UPDATE` that changes the selected row and no other, or a reason and no prompt.
//!
//! Each result and each lookup comes from a real server, and each reviewed statement is run
//! there. Set `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::message::{Direction, Effect};
use ignatius::app::model::{ConnectionState, Focus};
use ignatius::app::{Action, Message, Model, update};
use ignatius::config::{Config, ThemeChoice};
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::ui::keymap::chord_action;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const REASON: &str = "Cell update refused (child tables share keys). No UPDATE was sent.";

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
        execution
            .statements
            .pop()
            .and_then(|statement| statement.result_set)
            .map(|set| set.rows.to_vec())
            .unwrap_or_default()
            .iter()
            .map(|row| row[0].raw().unwrap_or_default().to_owned())
            .collect()
    }
}

/// Runs `body` with a schema of its own first in the search path, dropped afterwards.
fn in_schema(setup: &str, body: impl FnOnce(&Client, &str)) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(uri) = uri_or_skip() else { return };
    let client = Client::connect(&uri);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let schema = format!("qa_reach_{}_{next}", std::process::id());
    client.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path = {schema}; {setup}"
    ));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&client, &schema)));
    drop(client);
    Client::connect(&uri).run(&format!("DROP SCHEMA {schema} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// The Results pane with the rows of one query.
struct Results<'a> {
    model: Model,
    client: &'a Client,
}

impl<'a> Results<'a> {
    fn open(client: &'a Client, sql: &str) -> Self {
        let run = client
            .session
            .execute_for_workbench(sql, None, 1_000, JobId(2));
        let execution = client.runtime.block_on(run);
        assert!(
            matches!(execution.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            execution.error
        );
        let mut model = Model::new(1_000);
        let info = client.session.info().clone();
        model.connection = ConnectionState::Connected(Box::new(info));
        model.focus = Focus::Results;
        model.last_sql = Some(sql.to_owned());
        model.last_execution = Some(execution);
        Self { model, client }
    }

    fn act(&mut self, action: Action) -> Vec<Effect> {
        update(&mut self.model, Message::Action(action))
    }

    /// Selects a cell, counted from the first row and column.
    fn at(client: &'a Client, sql: &str, row: usize, column: usize) -> Self {
        let mut results = Self::open(client, sql);
        for _ in 0..row {
            results.act(Action::Move(Direction::Down));
        }
        for _ in 0..column {
            results.act(Action::Move(Direction::Right));
        }
        assert_eq!(results.model.selected_source_row(), Some(row), "{sql}");
        assert_eq!(results.model.selected_column, column, "{sql}");
        results
    }

    /// Lets the server answer the lookup. The reason, if there is no prompt.
    fn look_up(&mut self, asked: &[Effect]) -> Result<(), String> {
        let [Effect::LoadUpdateTarget { request, relation }] = asked else {
            panic!("a lookup and nothing else: {asked:?}");
        };
        let lookup = self
            .client
            .session
            .update_relation(relation.schema.as_deref(), &relation.relation);
        let result = Box::new(self.client.runtime.block_on(lookup));
        let answer = Message::UpdateTargetLoaded {
            request: *request,
            result,
            transaction: None,
        };
        assert!(
            update(&mut self.model, answer).is_empty(),
            "nothing is sent"
        );
        if self.model.update_prompt.is_some() {
            return Ok(());
        }
        assert!(self.model.pending_update.is_none());
        Err(self.model.cell_update_notice.clone().expect("a reason"))
    }

    /// `Ctrl+K u`.
    fn chord(&mut self) -> Result<(), String> {
        let asked = self.act(chord_action('u').expect("a chord"));
        self.look_up(&asked)
    }

    /// `i`, down to the first value inside, `e`.
    fn edit_nested(&mut self) -> Result<(), String> {
        self.act(Action::ToggleInspector);
        self.act(Action::Move(Direction::Down));
        let asked = self.act(Action::Insert('e'));
        self.look_up(&asked)
    }

    /// Types a value, reads the review to its end and confirms. The rows that changed.
    fn send(&mut self, value: &str) -> u64 {
        for character in value.chars() {
            assert!(self.act(Action::Insert(character)).is_empty());
        }
        assert!(self.act(Action::Activate).is_empty(), "a review first");
        assert!(self.model.pending_update.is_some());
        self.act(Action::MoveBufferEnd);
        let sent = self.act(Action::Activate);
        let [
            Effect::ExecuteParameterized {
                sql, parameters, ..
            },
        ] = sent.as_slice()
        else {
            panic!("one statement: {sent:?}");
        };
        let run = self
            .client
            .session
            .execute_with_parameters(sql, parameters, 10, JobId(3));
        let done = self.client.runtime.block_on(run);
        assert!(
            matches!(done.status, ExecutionStatus::Succeeded),
            "{sql}: {:?}",
            done.error
        );
        done.statements[0].rows_affected.expect("a count")
    }
}

/// `parent` has a child, and that child has one of its own. Every table has a key, and the
/// row with key 1 is the same in all three.
const FAMILY: &str = "CREATE TABLE parent (id int PRIMARY KEY, note text, doc jsonb); \
     CREATE TABLE child (PRIMARY KEY (id)) INHERITS (parent); \
     CREATE TABLE grandchild (PRIMARY KEY (id)) INHERITS (child); \
     INSERT INTO parent VALUES (1, 'same', '{\"a\": 1}'), (2, 'same', NULL); \
     INSERT INTO child VALUES (1, 'same', '{\"a\": 1}'), (4, 'same', NULL); \
     INSERT INTO grandchild VALUES (1, 'same', '{\"a\": 1}'), (5, 'same', NULL);";

#[test]
fn no_cell_of_a_table_with_children_opens_a_prompt_however_the_table_is_named() {
    in_schema(FAMILY, |client, schema| {
        // In a transaction, because a refusal must leave it as it was.
        client.run("BEGIN");
        for (table, rows) in [("parent", 6), ("child", 4)] {
            for from in [
                table.to_owned(),
                format!("\"{table}\" AS t"),
                format!("{schema}.{table}"),
            ] {
                let sql = format!("SELECT * FROM {from} ORDER BY id");
                for row in 0..rows {
                    for column in [1, 2] {
                        let mut results = Results::at(client, &sql, row, column);
                        let place = format!("{sql}, row {row}, column {column}");
                        assert_eq!(results.chord(), Err(REASON.to_owned()), "{place}");
                    }
                }
            }
        }
        let mut nested = Results::at(client, "SELECT id, doc FROM parent ORDER BY id", 0, 1);
        assert_eq!(nested.edit_nested(), Err(REASON.to_owned()));
        client.run("COMMIT");
    });
}

/// The other half of the promise: what is still offered changes the selected row alone.
#[test]
fn an_update_that_is_offered_changes_exactly_the_selected_row() {
    let setup = format!(
        "{FAMILY} CREATE TABLE \"Parted\" (id int PRIMARY KEY, note text, doc jsonb) \
             PARTITION BY RANGE (id); \
         CREATE TABLE low PARTITION OF \"Parted\" FOR VALUES FROM (0) TO (2); \
         CREATE TABLE high PARTITION OF \"Parted\" FOR VALUES FROM (2) TO (9) \
             PARTITION BY RANGE (id); \
         CREATE TABLE highest PARTITION OF high DEFAULT; \
         INSERT INTO \"Parted\" SELECT * FROM ONLY parent;"
    );
    in_schema(&setup, |client, _| {
        // Rows are watched through the roots, where a change to a relative would show.
        let watch = "SELECT format('%s %s %s', tableoid::regclass, id, note) FROM (\
             SELECT tableoid, id, note FROM parent \
             UNION ALL SELECT tableoid, id, note FROM \"Parted\") every_row ORDER BY 1";
        for (table, id, stored_in) in [
            ("grandchild", 1, "grandchild"),
            ("\"Parted\"", 1, "low"),
            ("low", 1, "low"),
            ("high", 2, "highest"),
            ("highest", 2, "highest"),
        ] {
            let sql = format!("SELECT id, note FROM {table} ORDER BY id");
            let before = client.run(watch);
            client.run("BEGIN");
            let mut results = Results::at(client, &sql, 0, 1);
            results.chord().expect(table);
            assert_eq!(results.send("changed"), 1, "{table}");
            let mut after = client.run(watch);
            client.run("ROLLBACK");
            let row = |note: &str| format!("{stored_in} {id} {note}");
            let mut expected = before;
            let place = expected.iter().position(|seen| *seen == row("same"));
            expected[place.expect("the row was there")] = row("changed");
            expected.sort_unstable();
            after.sort_unstable();
            assert_eq!(after, expected, "{table}");
        }
    });
}

/// The answer follows the table at the moment of the key press, not the retained result.
#[test]
fn a_child_that_came_or_went_since_the_query_ran_is_noticed() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         INSERT INTO parent VALUES (1, 'same');";
    in_schema(setup, |client, _| {
        let mut results = Results::at(client, "SELECT id, note FROM parent", 0, 1);
        client.run("CREATE TABLE child () INHERITS (parent)");
        let empty = "an empty child counts, because it can be filled";
        assert_eq!(results.chord(), Err(REASON.to_owned()), "{empty}");
        client.run("ALTER TABLE child NO INHERIT parent");
        results.chord().expect("one table again");
        assert_eq!(results.model.cell_update_notice, None, "no old reason");
        assert_eq!(results.send("changed"), 1);
    });
}

/// Two tables can have one name. Only the one that the query read decides.
#[test]
fn a_namesake_in_another_schema_does_not_decide() {
    in_schema(FAMILY, |client, schema| {
        client.run(
            "CREATE TEMP TABLE parent (id int PRIMARY KEY, note text); \
             INSERT INTO pg_temp.parent VALUES (1, 'same')",
        );
        let mut hidden = Results::at(
            client,
            &format!("SELECT id, note FROM {schema}.parent ORDER BY id"),
            0,
            1,
        );
        assert_eq!(hidden.chord(), Err(REASON.to_owned()));
        let mut first = Results::at(client, "SELECT id, note FROM parent", 0, 1);
        first.chord().expect("the temporary table has no children");
        assert_eq!(first.send("changed"), 1);
        let kept = client.run(&format!(
            "SELECT count(*) FROM {schema}.parent WHERE note = 'same'"
        ));
        assert_eq!(kept, ["6"]);
    });
}

/// `Ctrl+K u` also checks inheritance inside its `UPDATE`, so a child attached between the
/// lookup and execution makes the statement affect 0 rows and leaves parent and child untouched.
#[test]
fn a_cell_update_changes_nothing_when_a_child_comes_during_the_review() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         INSERT INTO parent VALUES (1, 'same');";
    in_schema(setup, |client, _| {
        for (attach, changed) in [
            (
                Some(
                    "CREATE TABLE child () INHERITS (parent); INSERT INTO child SELECT * FROM ONLY parent",
                ),
                0,
            ),
            (Some("CREATE TABLE child () INHERITS (parent)"), 0),
            (
                Some(
                    "CREATE TABLE child (id int PRIMARY KEY, note text); INSERT INTO child VALUES (1, 'same'); ALTER TABLE child INHERIT parent",
                ),
                0,
            ),
            (None, 1),
        ] {
            let mut results = Results::at(client, "SELECT id, note FROM parent", 0, 1);
            results.chord().expect("no child yet");
            if let Some(sql) = attach {
                client.run(sql);
            }
            assert_eq!(results.send("changed"), changed, "attach: {attach:?}");
            if attach.is_some() {
                let rows = client.run(
                    "SELECT format('%s %s %s', tableoid::regclass, id, note) FROM parent ORDER BY 1",
                );
                assert!(
                    rows.iter().all(|row| row.ends_with(" 1 same")),
                    "no row may change when a child was attached: {rows:?}"
                );
                client.run("DROP TABLE child");
            }
        }
        assert_eq!(client.run("SELECT note FROM parent"), ["changed"]);
    });

    // A partitioned table and a leaf child keep working when another partition is attached.
    let parted = "CREATE TABLE \"Parted\" (id int PRIMARY KEY, note text) PARTITION BY RANGE (id); \
         CREATE TABLE p1 PARTITION OF \"Parted\" FOR VALUES FROM (0) TO (10); \
         INSERT INTO \"Parted\" VALUES (1, 'same');";
    in_schema(parted, |client, _| {
        let mut results = Results::at(client, "SELECT id, note FROM \"Parted\"", 0, 1);
        results.chord().expect("partitioned table is allowed");
        client.run("CREATE TABLE p2 PARTITION OF \"Parted\" FOR VALUES FROM (10) TO (20)");
        assert_eq!(results.send("changed"), 1);
        assert_eq!(client.run("SELECT note FROM \"Parted\""), ["changed"]);
    });
}

/// `e` on a nested value also looks inside its `UPDATE`, so a child that came after the
/// lookup, with the same row, is not changed either.
#[test]
fn a_nested_edit_changes_nothing_when_a_child_comes_during_the_review() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, doc jsonb); \
         INSERT INTO parent VALUES (1, '{\"a\": 1}');";
    in_schema(setup, |client, _| {
        for (late_child, changed) in [(true, 0), (false, 1)] {
            let mut results = Results::at(client, "SELECT id, doc FROM parent", 0, 1);
            results.edit_nested().expect("no child yet");
            if late_child {
                client.run(
                    "CREATE TABLE child () INHERITS (parent); \
                     INSERT INTO child SELECT * FROM ONLY parent",
                );
            }
            assert_eq!(results.send("2"), changed, "late child: {late_child}");
            client.run("DROP TABLE IF EXISTS child");
        }
        assert_eq!(client.run("SELECT doc->>'a' FROM parent"), ["2"]);
    });
}

/// The smallest supported terminal has room for the reason, a wider one for all of it.
#[test]
fn the_reason_is_on_the_screen() {
    in_schema(FAMILY, |client, _| {
        for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
            let mut results = Results::at(client, "SELECT id, note FROM parent", 0, 1);
            results.chord().expect_err("refused");
            let theme = Theme::new(ThemeChoice::Dark, false);
            results.model.presentation = Presentation::new(theme, Glyphs::new(tier), true);
            for (width, height, said) in [
                (80, 24, "Cell update refused (child tables share"),
                (160, 40, REASON),
            ] {
                update(&mut results.model, Message::Resized(width, height));
                let model = &results.model;
                let screen =
                    render_to_string(model, &Keymap::new(), &model.presentation, width, height);
                assert!(screen.contains(said), "{width}x{height}\n{screen}");
            }
        }
    });
}

/// Late-child detection still resolves the exact target when schema/table names need quoting,
/// when a column is named `__ignatius_relation`, when the observed cell is NULL, or when
/// `search_path` is empty or points to a namesake table in another schema.
#[test]
fn late_child_check_survives_special_names_param_name_column_null_and_search_path() {
    let Some(uri) = uri_or_skip() else { return };
    let pid = std::process::id();
    let schema_a = format!("Qa.A'{pid}");
    let schema_b = format!("Qa.B'{pid}");
    let table = "Order\"Item\\ 1";
    let qa = |s: &str| ignatius::query::identifiers::quote_identifier(s);
    let q_a = format!("{}.{}", qa(&schema_a), qa(table));
    let q_b = format!("{}.{}", qa(&schema_b), qa(table));

    let client = Client::connect(&uri);
    client.run(&format!(
        "CREATE SCHEMA {sa}; CREATE SCHEMA {sb}; \
         CREATE TABLE {q_a} (id int PRIMARY KEY, note text, \"__ignatius_relation\" text); \
         INSERT INTO {q_a} VALUES (1, NULL, 'col-old'); \
         CREATE TABLE {q_b} (id int PRIMARY KEY, note text, \"__ignatius_relation\" text); \
         INSERT INTO {q_b} VALUES (1, 'b-same', 'b-col');",
        sa = qa(&schema_a),
        sb = qa(&schema_b),
    ));

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // 1. Update with search_path = '' and special-char schema/table + __ignatius_relation column.
        client.run(&format!("SET search_path = {}", qa(&schema_a)));
        let sql_select = format!("SELECT id, note, \"__ignatius_relation\" FROM {q_a}");

        // NULL observed cell with late child attached while search_path points to empty schema.
        let mut null_edit = Results::at(&client, &sql_select, 0, 1);
        null_edit.chord().expect("no child yet");
        client.run(&format!(
            "SET search_path = ''; \
             CREATE TABLE {sa}.\"LateChild\" () INHERITS ({q_a}); \
             INSERT INTO {sa}.\"LateChild\" SELECT * FROM ONLY {q_a}",
            sa = qa(&schema_a),
        ));
        assert_eq!(null_edit.send("changed"), 0);
        assert_eq!(
            client.run(&format!(
                "SELECT count(*) FROM {q_a} WHERE note IS NOT NULL"
            )),
            ["0"]
        );

        // Even when search_path points to schema_b (where namesake has NO children),
        // updating schema_a must still see schema_a's late child and affect 0 rows.
        client.run(&format!("SET search_path = {}", qa(&schema_a)));
        let mut param_col_blocked = Results::at(&client, &sql_select, 0, 2);
        // Temporarily detach so lookup passes, then re-attach before send.
        client.run(&format!(
            "ALTER TABLE {sa}.\"LateChild\" NO INHERIT {q_a}",
            sa = qa(&schema_a),
        ));
        param_col_blocked.chord().expect("detached for lookup");
        client.run(&format!(
            "ALTER TABLE {sa}.\"LateChild\" INHERIT {q_a}; \
             SET search_path = {}",
            qa(&schema_b),
            sa = qa(&schema_a),
        ));
        assert_eq!(param_col_blocked.send("col-new"), 0);
        assert_eq!(
            client.run(&format!("SELECT \"__ignatius_relation\" FROM ONLY {q_a}")),
            ["col-old"]
        );

        // Conversely, attaching a child to schema_b's namesake must NOT block updating
        // schema_a once schema_a's child is detached (even while search_path = schema_b).
        client.run(&format!(
            "DROP TABLE {sa}.\"LateChild\"; \
             CREATE TABLE {sb}.\"BChild\" () INHERITS ({q_b}); \
             SET search_path = {}",
            qa(&schema_a),
            sa = qa(&schema_a),
            sb = qa(&schema_b),
        ));
        let mut param_col_allowed = Results::at(&client, &sql_select, 0, 2);
        param_col_allowed.chord().expect("schema_a has no child");
        client.run(&format!("SET search_path = {}", qa(&schema_b)));
        assert_eq!(param_col_allowed.send("col-new"), 1);
        assert_eq!(
            client.run(&format!("SELECT \"__ignatius_relation\" FROM {q_a}")),
            ["col-new"]
        );
        assert_eq!(
            client.run(&format!("SELECT \"__ignatius_relation\" FROM {q_b}")),
            ["b-col"]
        );
    }));

    drop(client);
    Client::connect(&uri).run(&format!(
        "DROP SCHEMA IF EXISTS {sa} CASCADE; DROP SCHEMA IF EXISTS {sb} CASCADE",
        sa = qa(&schema_a),
        sb = qa(&schema_b),
    ));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}
