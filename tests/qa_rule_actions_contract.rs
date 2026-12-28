//! QA: the actions of a `CREATE RULE` are never statements of their own, and what
//! stands before or after the rule still is.
//!
//! `tests/rule_actions_contract.rs` sends one plain rule through `query` and plain
//! mode. Here the rule is spelled in every way that PostgreSQL takes, comes from
//! `ignatius ddl`, is cut off, rewritten, run from the workbench and sent to
//! a production database. PostgreSQL itself is asked what it made of it.
//!
//! Set `IGNATIUS_TEST_PG_URI` for the tests that need a server. Without it they skip.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

use ignatius::app::message::Effect;
use ignatius::app::{Action, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::statement_ops::{self, StatementEdit, StatementOpError};
use ignatius::query::{Impact, split};
use ignatius::runbook::parse_buffer_runbook;
use std::io::Write as _;
use std::process::{Command, Output, Stdio};

/// A rule whose second action empties a table, on lines of their own.
const RULE: &str = "CREATE RULE wipe AS ON DELETE TO watched DO ALSO (\n  \
    INSERT INTO kept VALUES (2);\n  \
    DELETE FROM kept;\n  \
    INSERT INTO kept VALUES (3)\n)";

// 1. Against a server.

/// A schema of its own, first in the search path, and private folders.
struct Fixture {
    uri: String,
    schema: String,
    root: tempfile::TempDir,
}

impl Fixture {
    /// `watched` is empty, and `kept` has one row that nothing here may touch.
    fn or_skip(purpose: &str) -> Option<Self> {
        let server = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
        if server.is_empty() {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        }
        let schema = format!("qa_rule_{purpose}_{}", std::process::id());
        let sign = if server.contains('?') { '&' } else { '?' };
        let fixture = Self {
            uri: format!("{server}{sign}options=-csearch_path%3D{schema}"),
            schema,
            root: tempfile::tempdir().expect("private state"),
        };
        fixture.value(&format!("CREATE SCHEMA {}", fixture.schema));
        fixture.value("CREATE TABLE watched (id int)");
        fixture.value("CREATE TABLE kept AS SELECT 1 AS id");
        Some(fixture)
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", self.root.path())
            .env("IGNATIUS_DATA_DIR", self.root.path().join("data"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the client");
        let mut stdin = child.stdin.take().expect("a pipe");
        // A client that refuses its arguments does not read.
        let _ = stdin.write_all(input.as_bytes());
        drop(stdin);
        child.wait_with_output().expect("wait for the client")
    }

    fn script(&self, sql: &str) -> Output {
        self.run(&["query", "--format", "csv", "-f", "-", &self.uri], sql)
    }

    fn plain(&self, options: &[&str], input: &str) -> Output {
        let mut args = vec!["connect", "--plain"];
        args.extend(options);
        args.push(&self.uri);
        self.run(&args, input)
    }

    /// The rows of one statement, without the header.
    fn value(&self, sql: &str) -> String {
        let output = self.run(&["query", "--format", "csv", "-c", sql, &self.uri], "");
        assert!(output.status.success(), "{sql}: {output:?}");
        let text = String::from_utf8(output.stdout).expect("CSV is text");
        text.lines().skip(1).collect::<Vec<_>>().join("\n")
    }

    fn kept(&self) -> String {
        self.value("SELECT id FROM kept ORDER BY id")
    }

    /// The names of the rules that PostgreSQL holds here.
    fn rules(&self) -> String {
        self.value(
            "SELECT coalesce(string_agg(rulename, ' ' ORDER BY rulename), '') \
             FROM pg_rules WHERE schemaname = current_schema()",
        )
    }

    fn definition(&self) -> String {
        self.value(
            "SELECT md5(string_agg(definition, '' ORDER BY rulename)) \
             FROM pg_rules WHERE schemaname = current_schema()",
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA {} CASCADE", self.schema);
        self.run(&["query", "-c", &drop, &self.uri], "");
    }
}

/// Each spelling is taken by PostgreSQL 18.7 and holds a semicolon between actions,
/// next to something that looks like a parenthesis or a semicolon and is not.
#[test]
fn every_spelling_that_postgresql_takes_is_one_statement() {
    let Some(fixture) = Fixture::or_skip("spelling") else {
        return;
    };
    for (body, what) in [
        ("DO (SELECT 1; DELETE FROM kept)", "no ALSO"),
        ("DO INSTEAD (;; DELETE FROM kept;;)", "empty actions"),
        ("DO (;)", "nothing but a semicolon"),
        (
            "WHERE ((old.id) > (0)) DO (SELECT (1); SELECT ((2)); DELETE FROM kept)",
            "nested parentheses",
        ),
        (
            "DO (SELECT ')', E'\\');', $$);$$, $a$)$$;$a$, 1 AS \");\"; DELETE FROM kept)",
            "closed only inside quotes",
        ),
        (
            "DO ( -- );\n SELECT 1; /* ); /* ) */ ; */ DELETE FROM kept -- )\n)",
            "closed only inside comments",
        ),
        (
            "DO (NOTIFY qa_rule; WITH gone AS (SELECT 1) DELETE FROM kept\n;\r\n)",
            "a notification, a query with a name and other line ends",
        ),
        (
            "DO (UPDATE kept SET id = CASE WHEN id = 1 THEN 2 END; DELETE FROM kept)",
            "an END",
        ),
    ] {
        for create in [
            "CREATE RULE rule",
            "create or/**/replace\nrule rule",
            "CREATE OR REPLACE RULE \"rule\"",
        ] {
            let sql = format!(
                "SELECT 'before'; {create} AS ON DELETE TO watched {body}; SELECT 'after';\n\
                 DROP RULE rule ON watched"
            );
            let output = fixture.script(&sql);
            assert!(output.status.success(), "{what}: {sql}\n{output:?}");
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(text.contains("before") && text.contains("after"), "{text}");
            assert_eq!(fixture.kept(), "1", "{what}: an action ran");
        }
    }
}

/// `ignatius ddl` writes the rules of a table. Its script makes them again.
#[test]
fn the_script_that_ddl_writes_can_be_run() {
    let Some(fixture) = Fixture::or_skip("ddl") else {
        return;
    };
    // One statement for the server, so that this holds without the splitter.
    fixture.value(&format!("DO $qa$ BEGIN {RULE}; END $qa$"));
    let before = fixture.definition();
    let schema = fixture.schema.clone();
    let ddl = fixture.run(
        &[
            "ddl",
            "--schema",
            &schema,
            "--object",
            "watched",
            &fixture.uri,
        ],
        "",
    );
    assert!(ddl.status.success(), "{ddl:?}");
    let ddl = String::from_utf8(ddl.stdout).expect("SQL is text");
    fixture.value("DROP TABLE watched");

    let output = fixture.script(&ddl);
    assert!(output.status.success(), "{ddl}\n{output:?}");
    assert_eq!(fixture.definition(), before, "{ddl}");
    assert_eq!(fixture.kept(), "1");
}

/// Whoever stops in the middle of a rule has run nothing of it.
#[test]
fn a_rule_that_is_never_closed_runs_none_of_its_actions() {
    let Some(fixture) = Fixture::or_skip("open") else {
        return;
    };
    let open = RULE.strip_suffix(')').expect("the last parenthesis");
    let output = fixture.plain(&[], &format!("{open};\nDROP TABLE kept;\n"));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!text.contains("Completed"), "{output:?}");
    assert_eq!(fixture.kept(), "1");

    let output = fixture.script(&format!("{open};\nDROP TABLE kept;\n"));
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert_eq!(fixture.kept(), "1");
    assert_eq!(fixture.rules(), "");
}

/// Only a rule waits for its parenthesis. A typing mistake elsewhere is answered at
/// once and does not take in the next line.
#[test]
fn plain_mode_does_not_wait_for_any_other_parenthesis() {
    let Some(fixture) = Fixture::or_skip("other") else {
        return;
    };
    let input = "SELECT (1;\nCREATE TABLE rule (id int;\nSELECT 'still here';\n\\q\n";
    let output = fixture.plain(&[], input);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.matches("syntax error").count(), 2, "{stderr}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("still here"), "{output:?}");
}

/// Production asks once, about the rule, and takes no line of it for an answer.
#[test]
fn plain_mode_asks_once_for_a_rule_on_production() {
    let Some(fixture) = Fixture::or_skip("production") else {
        return;
    };
    let production = ["--environment", "production"];
    let question = "This statement changes structure";
    for (answer, rules) in [("", ""), ("yes", "wipe")] {
        let output = fixture.plain(&production, &format!("{RULE};\n{answer}\n\\q\n"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.matches(question).count(), 1, "{stderr}");
        assert!(!stderr.contains("destroys data"), "{stderr}");
        assert_eq!(fixture.rules(), rules);
        assert_eq!(fixture.kept(), "1");
    }
}

/// A rewrite of the rule under the caret is still that rule for PostgreSQL.
#[test]
fn a_rewritten_rule_is_the_same_rule() {
    type Rewrite = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;
    let Some(fixture) = Fixture::or_skip("rewrite") else {
        return;
    };
    let rule = RULE.replacen("CREATE", "CREATE OR REPLACE", 1);
    assert!(fixture.script(&rule).status.success());
    let expected = fixture.definition();
    let buffer = format!("SELECT 'before';\n{rule};\nSELECT 'after';\n");
    let caret = buffer.find("DELETE FROM kept").expect("the action") + 3;
    let rewrites: [(&str, Rewrite); 6] = [
        ("format", statement_ops::format_statement_at),
        ("minify", statement_ops::minify_statement_at),
        ("upper case", statement_ops::uppercase_statement_keywords_at),
        ("lower case", statement_ops::lowercase_statement_keywords_at),
        ("duplicate", statement_ops::duplicate_statement_at),
        ("DO block", statement_ops::wrap_statement_in_do_block_at),
    ];
    for (name, rewrite) in rewrites {
        let edit = rewrite(&buffer, caret).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let mut text = buffer.clone();
        text.replace_range(edit.range, &edit.replacement);
        fixture.value("DROP RULE wipe ON watched");
        let output = fixture.script(&text);
        assert!(output.status.success(), "{name}: {text}\n{output:?}");
        assert_eq!(fixture.definition(), expected, "{name}: {text}");
        assert_eq!(fixture.kept(), "1", "{name}");
    }
}

// 2. In the client.

/// However far the rule has been typed, nothing in it is ready to be sent.
#[test]
fn no_part_of_a_rule_is_complete_while_it_is_typed() {
    for end in 1..=RULE.len() {
        let typed = &RULE[..end];
        let found = split(typed);
        assert_eq!(found.len(), 1, "{typed}");
        assert!(!found[0].terminated, "{typed}");
    }
    assert!(split(&format!("{RULE};"))[0].terminated);
}

fn workbench(sql: &str, caret: usize, environment: Environment) -> Model {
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
        environment,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };
    update(&mut model, Message::Connected(Box::new(info)));
    model.editor.set_text(sql);
    model.editor.set_cursor(caret);
    model
}

/// Run Statement sends the rule from every place in it, and its neighbours alone.
#[test]
fn run_statement_sends_the_whole_rule_from_any_caret_in_it() {
    let buffer = format!("SELECT 'before';\n{RULE};\nSELECT 'after';");
    let start = buffer.find(RULE).expect("the rule");
    let places = (start..=start + RULE.len())
        .map(|caret| (caret, RULE))
        .chain([(3, "SELECT 'before'"), (buffer.len() - 3, "SELECT 'after'")]);
    for (caret, expected) in places {
        let mut model = workbench(&buffer, caret, Environment::Local);
        let effects = update(&mut model, Message::Action(Action::RunStatement));
        let [Effect::Execute { sql, .. }] = &effects[..] else {
            panic!("caret {caret}: {effects:?}");
        };
        assert_eq!(sql.trim_end_matches(';'), expected, "caret {caret}");
    }
}

/// On production the question is about the rule that will be sent.
#[test]
fn the_workbench_asks_about_the_rule_and_not_about_an_action() {
    let caret = RULE.find("DELETE FROM").expect("the action");
    let mut model = workbench(RULE, caret, Environment::Production);
    let effects = update(&mut model, Message::Action(Action::RunStatement));
    assert!(effects.is_empty(), "{effects:?}");
    let pending = model.pending_run.as_ref().expect("a question");
    assert_eq!(pending.sql, RULE);
    assert_eq!(pending.impact, Impact::Structural);
}

/// Each statement of a buffer is a cell of its runbook, and the rule is one.
#[test]
fn a_rule_is_one_cell_of_a_runbook() {
    let buffer = format!("SELECT 'before';\n{RULE};\nSELECT 'after';");
    let runbook = parse_buffer_runbook(&buffer, "qa");
    let cells: Vec<_> = runbook.cells.iter().map(|cell| cell.sql.as_str()).collect();
    assert_eq!(
        cells,
        ["SELECT 'before';", &format!("{RULE};"), "SELECT 'after';"]
    );
}
