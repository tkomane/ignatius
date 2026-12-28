//! A `CREATE RULE` whose actions stand in parentheses reaches the server whole.
//!
//! Split at the semicolons between them, the rule failed and the actions in the
//! middle ran as statements of their own: a `DELETE` meant for later emptied its
//! table at once. Set `IGNATIUS_TEST_PG_URI` for these tests. Without it they skip.

#![allow(clippy::print_stderr)]

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// A schema and a folder for one test, both gone at its end.
struct Fixture {
    uri: String,
    schema: String,
    dir: PathBuf,
}

impl Fixture {
    fn or_skip(name: &str) -> Option<Self> {
        let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
        if uri.is_empty() {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        }
        let schema = format!("rule_actions_{name}_{}", std::process::id());
        let dir = std::env::temp_dir().join(&schema);
        std::fs::create_dir_all(&dir).expect("create the folder");
        let fixture = Self { uri, schema, dir };
        fixture.query(&format!("CREATE SCHEMA {}", fixture.schema));
        Some(fixture)
    }

    /// The script, with `{s}` standing for the schema. The second action must not run
    /// before a row is deleted from `watched`.
    fn script(&self) -> String {
        "CREATE TABLE {s}.watched (id int);\n\
         CREATE TABLE {s}.kept AS SELECT 1 AS id;\n\
         CREATE RULE wipe AS ON DELETE TO {s}.watched\n  \
           WHERE (old.id > 0)\n  \
           DO ALSO (\n    \
             INSERT INTO {s}.kept VALUES (2);\n    \
             DELETE FROM {s}.kept;\n    \
             INSERT INTO {s}.kept VALUES (3);\n  \
           );\n"
            .replace("{s}", &self.schema)
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .args(["--config-dir".as_ref(), self.dir.as_os_str()])
            .args(args)
            .env("XDG_STATE_HOME", &self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the client");
        child
            .stdin
            .take()
            .expect("a pipe")
            .write_all(input.as_bytes())
            .expect("write the input");
        child.wait_with_output().expect("wait for the client")
    }

    fn query(&self, sql: &str) -> String {
        let out = self.run(&["query", &self.uri, "--format", "csv", "-c", sql], "");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{sql}\n{text}\n{out:?}");
        text
    }

    /// The table is as it was, the rule is there, and it holds all three actions.
    fn assert_rule_made(&self) {
        let s = &self.schema;
        assert_eq!(self.query(&format!("SELECT id FROM {s}.kept")), "id\n1\n");
        self.query(&format!("INSERT INTO {s}.watched VALUES (1)"));
        self.query(&format!("DELETE FROM {s}.watched"));
        assert_eq!(
            self.query(&format!("SELECT id FROM {s}.kept")),
            "id\n3\n",
            "a deleted row runs the three actions in order"
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.run(
            &[
                "query",
                &self.uri,
                "-c",
                &format!("DROP SCHEMA {} CASCADE", self.schema),
            ],
            "",
        );
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn query_makes_the_rule_and_runs_none_of_its_actions() {
    let Some(fixture) = Fixture::or_skip("query") else {
        return;
    };
    let out = fixture.run(&["query", &fixture.uri, "-f", "-"], &fixture.script());
    assert!(out.status.success(), "{out:?}");
    fixture.assert_rule_made();
}

#[test]
fn plain_mode_waits_for_the_closing_parenthesis() {
    let Some(fixture) = Fixture::or_skip("plain") else {
        return;
    };
    let input = format!("{}\\q\n", fixture.script());
    let out = fixture.run(&["connect", "--plain", &fixture.uri], &input);
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{out:?}");
    assert!(!text.contains("error"), "{text}");
    assert_eq!(text.matches("Completed.").count(), 3, "{text}");
    fixture.assert_rule_made();
}
