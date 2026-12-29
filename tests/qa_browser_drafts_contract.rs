//! What a person gets who presses `Enter`, `g` or `d` in the data browser: a statement
//! that changes the selected row and no other, or a reason and no statement.
//!
//! Each page comes from a real server and each draft is run there. Set
//! `IGNATIUS_TEST_PG_URI` to run these. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::message::Effect;
use ignatius::app::model::DataBrowserState;
use ignatius::app::{Action, Message, Model, update};
use ignatius::config::{Config, ThemeChoice};
use ignatius::connection::{ConnectionArgs, EnvSnapshot, Environment, resolve};
use ignatius::postgres::session::{self, Session, SessionInfo};
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::process::Command;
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

fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("qa_{kind}_{}_{next}", std::process::id())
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

/// Runs `body` with a schema of its own, which is dropped afterwards.
fn in_schema(setup: &str, body: impl FnOnce(&str, &Client, &str)) {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("drafts");
    admin.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path = {schema}; {setup}"
    ));
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&uri, &admin, &schema)));
    let cleaner = Client::connect(&uri);
    drop(admin);
    cleaner.run(&format!("DROP SCHEMA {schema} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// The data browser on one table, with an empty editor behind it.
struct Browser<'a> {
    model: Model,
    client: &'a Client,
}

impl<'a> Browser<'a> {
    fn open(client: &'a Client, schema: &str, table: &str) -> Self {
        let mut model = Model::new(100);
        let info = SessionInfo {
            target: "app@localhost:5432/orders".into(),
            database: "orders".into(),
            user: "app".into(),
            server_version: "18.7".into(),
            backend_pid: "42".into(),
            search_path: "public".into(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Local,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        };
        update(&mut model, Message::Connected(Box::new(info)));
        model.data_browser = Some(DataBrowserState::new(schema, table));
        let mut browser = Self { model, client };
        browser.press('r');
        browser
    }

    /// Presses a key, and answers a request for a page from the server.
    fn act(&mut self, action: Action) {
        for effect in update(&mut self.model, Message::Action(action)) {
            if let Effect::LoadBrowsePage { request, browse } = effect {
                let page = self.client.session.browse_table_page(&browse);
                let result = Box::new(self.client.runtime.block_on(page));
                assert!(result.is_ok(), "{result:?}");
                update(
                    &mut self.model,
                    Message::BrowsePageLoaded { request, result },
                );
            }
        }
    }

    fn press(&mut self, key: char) {
        self.act(Action::Insert(key));
    }

    /// The statement that a key put into the editor, or the reason for none.
    fn draft(&mut self, action: Action) -> Result<String, String> {
        self.act(action);
        let text = self.model.editor.text();
        match &self.model.data_browser {
            None => Ok(text.to_owned()),
            Some(browser) => {
                assert_eq!(text, "", "a refusal leaves the editor alone");
                Err(browser.status_message.clone().expect("a reason"))
            }
        }
    }

    fn assert_refused(&mut self, place: &str) {
        for (action, statement) in [
            (Action::Insert('d'), "DELETE"),
            (Action::Insert('g'), "UPDATE"),
            (Action::Activate, "UPDATE"),
        ] {
            let reason = self.draft(action).expect_err(place);
            assert!(
                reason.contains(statement) && reason.contains("child table"),
                "{place}: {reason}"
            );
        }
    }
}

/// `parent` has a child, and that child has one of its own. Every table has a key, and
/// key 1 is in all three.
const FAMILY: &str = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
     CREATE TABLE child (PRIMARY KEY (id)) INHERITS (parent); \
     CREATE TABLE grandchild (PRIMARY KEY (id)) INHERITS (child); \
     INSERT INTO parent VALUES (1, 'p1'), (2, 'p2'), (3, 'p3'); \
     INSERT INTO child VALUES (1, 'c1'), (4, 'c4'); \
     INSERT INTO grandchild VALUES (1, 'g1'), (5, 'g5');";

#[test]
fn no_row_of_a_table_with_children_is_drafted_on_any_page_or_sort() {
    in_schema(FAMILY, |_, admin, schema| {
        for (table, rows) in [("parent", 7), ("child", 4)] {
            for sorted in [false, true] {
                let mut browser = Browser::open(admin, schema, table);
                let state = browser.model.data_browser.as_mut().expect("open");
                state.request.page_size = 2;
                browser.press('r');
                if sorted {
                    browser.press('l');
                    browser.press('s');
                }
                let mut seen = 0;
                loop {
                    let page = |browser: &Browser<'_>| {
                        let state = browser.model.data_browser.as_ref().expect("open");
                        state.page.clone().expect("a page")
                    };
                    let shown = page(&browser);
                    for row in &shown.rows {
                        browser.assert_refused(&format!("{table} {row:?}"));
                        browser.press('j');
                        seen += 1;
                    }
                    if !shown.has_more {
                        // The page before the last is refused as well.
                        browser.press('p');
                        assert_ne!(page(&browser).rows, shown.rows);
                        browser.assert_refused(table);
                        break;
                    }
                    browser.press('n');
                }
                assert_eq!(seen, rows, "{table}, sorted: {sorted}");
            }
        }
    });
}

/// `SELECT` on each column shows the page, but not where a row is stored.
#[test]
fn a_role_that_cannot_read_row_addresses_is_refused_too() {
    in_schema(FAMILY, |uri, admin, schema| {
        let role = unique("role");
        admin.run(&format!(
            "CREATE ROLE {role} LOGIN PASSWORD '{role}'; GRANT USAGE ON SCHEMA {schema} TO {role}; \
             GRANT SELECT (id, note), UPDATE, DELETE ON parent TO {role}"
        ));
        let (_, address) = uri.rsplit_once('@').expect("a login in the URI");
        let outcome = std::panic::catch_unwind(|| {
            let limited = Client::connect(&format!("postgresql://{role}:{role}@{address}"));
            Browser::open(&limited, schema, "parent").assert_refused("limited role");
        });
        admin.run(&format!("DROP OWNED BY {role}; DROP ROLE {role}"));
        outcome.expect("refused for the limited role");
    });
}

/// The other half of the promise: what is still drafted changes the selected row alone.
#[test]
fn a_draft_that_is_given_changes_exactly_the_selected_row() {
    let setup = format!(
        "{FAMILY} CREATE TABLE plain (id int PRIMARY KEY, note text); \
         INSERT INTO plain SELECT * FROM ONLY parent; \
         CREATE TABLE \"Parted\" (id int PRIMARY KEY, note text) PARTITION BY RANGE (id); \
         CREATE TABLE low PARTITION OF \"Parted\" FOR VALUES FROM (0) TO (2); \
         CREATE TABLE high PARTITION OF \"Parted\" FOR VALUES FROM (2) TO (9) \
             PARTITION BY RANGE (id); \
         CREATE TABLE highest PARTITION OF high DEFAULT; \
         INSERT INTO \"Parted\" SELECT * FROM ONLY parent;"
    );
    in_schema(&setup, |_, admin, schema| {
        for table in ["plain", "grandchild", "Parted", "low", "high", "highest"] {
            // Rows are watched through the roots, where a change to a relative would show.
            let rows = "SELECT format('%s %s %s', tableoid::regclass, id, note) FROM (\
                 SELECT tableoid, id, note FROM parent \
                 UNION ALL SELECT tableoid, id, note FROM plain \
                 UNION ALL SELECT tableoid, id, note FROM \"Parted\") every_row ORDER BY 1";
            for action in [Action::Insert('d'), Action::Insert('g'), Action::Activate] {
                let mut browser = Browser::open(admin, schema, table);
                let state = browser.model.data_browser.as_ref().expect("open");
                let page = state.page.as_ref().expect("a page");
                let id = page.rows[0][0].clone().expect("a key");
                browser.press('l');
                let deletes = action == Action::Insert('d');
                let mut sql = browser.draft(action).expect(table);
                if !deletes {
                    let note = page_note(admin, table, &id);
                    let changed = sql.replace(&format!("'{note}'"), "'changed'");
                    assert_ne!(changed, sql, "the draft writes the selected cell");
                    sql = changed;
                }
                let before = admin.run(rows);
                admin.run(&sql.replace("COMMIT;", ""));
                let after = admin.run(rows);
                admin.run("ROLLBACK");
                let gone: Vec<_> = before.iter().filter(|row| !after.contains(row)).collect();
                assert_eq!(gone.len(), 1, "{table}: {sql}");
                assert!(gone[0].contains(&format!(" {id} ")), "{table}: {gone:?}");
                let kept = before.len() - usize::from(deletes);
                assert_eq!(after.len(), kept, "{table}: {sql}");
            }
        }
    });
}

fn page_note(admin: &Client, table: &str, id: &str) -> String {
    admin
        .run(&format!("SELECT note FROM \"{table}\" WHERE id = {id}"))
        .remove(0)
}

#[test]
fn a_refresh_notices_a_child_that_came_or_went() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         INSERT INTO parent VALUES (1, 'p1');";
    in_schema(setup, |_, admin, schema| {
        let mut browser = Browser::open(admin, schema, "parent");
        admin.run("CREATE TABLE child () INHERITS (parent)");
        browser.press('r');
        browser.assert_refused("an empty child counts, because it can be filled");
        admin.run("ALTER TABLE child NO INHERIT parent");
        browser.press('r');
        let state = browser.model.data_browser.as_ref().expect("open");
        assert_eq!(state.status_message, None, "the old reason is gone");
        let sql = browser.draft(Action::Insert('d')).expect("one table again");
        assert!(sql.contains("DELETE FROM"), "{sql}");
    });
}

/// An `INSERT` names no existing row, and a table without a key has a reason of its own.
#[test]
fn an_empty_family_still_offers_an_insert_and_a_keyless_one_says_so() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY, note text); \
         CREATE TABLE child () INHERITS (parent); \
         CREATE TABLE keyless (id int); CREATE TABLE below () INHERITS (keyless); \
         INSERT INTO keyless VALUES (1);";
    in_schema(setup, |_, admin, schema| {
        let mut empty = Browser::open(admin, schema, "parent");
        let sql = empty.draft(Action::Activate).expect("a template");
        assert!(sql.contains("INSERT INTO"), "{sql}");
        let mut keyless = Browser::open(admin, schema, "keyless");
        let reason = keyless.draft(Action::Insert('d')).expect_err("no key");
        assert!(reason.contains("no primary key"), "{reason}");
    });
}

/// The reason fits the smallest terminal that is supported, with what to do instead.
#[test]
fn the_whole_reason_is_readable_at_80_columns() {
    in_schema(FAMILY, |_, admin, schema| {
        for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
            for key in ['d', 'g'] {
                let mut browser = Browser::open(admin, schema, "parent");
                browser.model.presentation = Presentation::new(
                    Theme::new(ThemeChoice::Dark, false),
                    Glyphs::new(tier),
                    true,
                );
                let reason = browser.draft(Action::Insert(key)).expect_err("refused");
                assert!(reason.contains("ONLY"), "{reason}");
                update(&mut browser.model, Message::Resized(80, 24));
                let model = &browser.model;
                let frame = render_to_string(model, &Keymap::new(), &model.presentation, 80, 24);
                assert!(frame.contains(&reason), "{reason}\n{frame}");
            }
        }
    });
}

/// How far a key reaches is for the drafts. The output of `browse` does not change.
#[test]
fn the_json_of_browse_has_the_same_fields_with_and_without_children() {
    in_schema(FAMILY, |uri, _, schema| {
        let fields = |table: &str| {
            let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
                .args(["browse", uri, "--table", &format!("{schema}.{table}")])
                .args(["--format", "json"])
                .output()
                .expect("run ignatius");
            assert!(output.status.success());
            let page: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
            let fields = page.as_object().expect("an object").keys().cloned();
            fields.collect::<Vec<_>>()
        };
        let mut expected = vec![
            "columns",
            "has_more",
            "has_prev",
            "next_cursor",
            "page_size",
            "pk_columns",
            "prev_cursor",
            "rows",
            "schema",
            "table",
        ];
        for table in ["parent", "grandchild"] {
            let mut found = fields(table);
            found.sort_unstable();
            expected.sort_unstable();
            assert_eq!(found, expected, "{table}");
        }
    });
}
