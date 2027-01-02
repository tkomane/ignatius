//! QA contract: the workbench finds its way back to the server that it was started with, the
//! object tree keeps working when its own connection is refused or ends, and what is drafted
//! or sent from a screen reaches one row, one channel and one file, whatever they are called.
//!
//! The live tests open the real workbench on the server that `IGNATIUS_TEST_PG_URI` names.
//! Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::connection_picker::StartedConnection;
use ignatius::app::{Action, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::TransactionState;

#[cfg(unix)]
#[path = "support/pty_screen.rs"]
mod pty_screen;

/// Connecting again drops the session, and an open transaction with it. The picker says so
/// before Enter, because one Enter is all that it takes.
#[test]
fn the_picker_says_that_it_ends_an_open_transaction() {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "ada@127.0.0.1:5432/shop".into(),
            database: "shop".into(),
            user: "ada".into(),
            server_version: "18.7".into(),
            backend_pid: "42".into(),
            search_path: "public".into(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Production,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );
    model.started_connection = Some(StartedConnection {
        target: "ada@127.0.0.1:5432/shop".into(),
        transport: "prefer".into(),
        environment: Environment::Production,
        read_only: false,
        auth: None,
        provider_presentation: None,
    });
    for (transaction, warned) in [
        (TransactionState::Autocommit, false),
        (TransactionState::Open, true),
        (TransactionState::Failed, true),
    ] {
        model.transaction = transaction;
        update(&mut model, Message::Action(Action::OpenConnectionPicker));
        let picker = model.palette.take().expect("the picker");
        let note = picker.context_note.expect("a note");
        assert_eq!(note.contains("rolls it back"), warned, "{note}");
    }
}

/// The way back to the server is in the footer, and does not push the way out from it.
#[test]
fn a_failed_first_connection_names_the_picker_and_the_way_out() {
    let mut model = Model::new(100);
    model.started_connection = Some(StartedConnection {
        target: "ada@127.0.0.1:1/shop".into(),
        transport: "prefer".into(),
        environment: Environment::Unclassified,
        read_only: false,
        auth: None,
        provider_presentation: None,
    });
    update(&mut model, Message::Pasted("SELECT version();".into()));
    update(
        &mut model,
        Message::ConnectionFailed(Box::new(ignatius::diagnostics::Diagnostic::new(
            ignatius::diagnostics::DiagnosticKind::Connection,
            "could not reach 127.0.0.1",
            "connecting",
        ))),
    );
    for width in [100, 120, 160] {
        let screen = ignatius::ui::layout::render_to_string(
            &model,
            &ignatius::ui::Keymap::new(),
            &model.presentation,
            width,
            30,
        );
        let footer = screen.trim_end().lines().last().expect("a footer");
        for key in ["Connections", "Palette", "Help", "Quit"] {
            assert!(footer.contains(key), "{width} columns: {footer}");
        }
    }
}

#[cfg(unix)]
mod live {
    use super::pty_screen;
    use std::io::Write as _;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    /// Only a step that never comes reaches this. A slow machine can take many seconds.
    const STEP_LIMIT: Duration = Duration::from_secs(60);
    const COLUMNS: usize = 160;
    const ROWS: usize = 40;
    const CONFIG: &str = "[ui]\ncompletion = false\n[keys]\ninsert-row-delete-sql = \"f8\"\n\
                          insert-row-update-sql = \"f7\"\n";
    const DELETE_ROW_SQL: &[u8] = b"\x1b[19~";
    const UPDATE_ROW_SQL: &[u8] = b"\x1b[18~";
    const RUN_BUFFER: &[u8] = b"\x12";
    const RUN_STATEMENT: &[u8] = b"\x14";
    const PICKER: &[u8] = b"\x0bn";
    const FILTER_TREE: &[u8] = b"\x0bf";
    const DOWN: &[u8] = b"\x1b[B";
    const RIGHT: &[u8] = b"\x1b[C";
    const LEFT: &[u8] = b"\x1b[D";

    fn uri_or_skip() -> Option<String> {
        match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => Some(uri),
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                None
            }
        }
    }

    /// The address with another setting in its query part.
    fn with(uri: &str, setting: &str) -> String {
        let joined = if uri.contains('?') { '&' } else { '?' };
        format!("{uri}{joined}{setting}")
    }

    fn query(uri: &str, sql: &str) -> String {
        let state = tempfile::tempdir().expect("private state");
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .args(["query", uri, "-c", sql, "--format", "csv"])
            .env("IGNATIUS_CONFIG_DIR", state.path())
            .env("IGNATIUS_DATA_DIR", state.path())
            .env("IGNATIUS_NO_SETUP", "1")
            .output()
            .expect("run the client");
        assert!(output.status.success(), "{sql}: {output:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn lines(uri: &str, sql: &str) -> Vec<String> {
        query(uri, sql).lines().skip(1).map(str::to_owned).collect()
    }

    /// Something on the server that goes when the test ends, however it ends.
    struct Cleanup<'a>(&'a str, String);

    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            query(self.0, &self.1);
        }
    }

    /// The real workbench in a terminal of its own, with its files in a private folder.
    struct Workbench {
        child: Child,
        root: tempfile::TempDir,
    }

    impl Workbench {
        /// `flags` are split at spaces.
        fn open(target: &str, flags: &str, sql: &str) -> Option<Self> {
            let root = tempfile::tempdir().expect("private state");
            Self::open_in(root, target, flags, sql)
        }

        fn open_in(root: tempfile::TempDir, target: &str, flags: &str, sql: &str) -> Option<Self> {
            const INNER: &str = r#"stty sane rows 40 cols 160 && printf '%s' "$$" > "$QA_PID" &&
exec "$QA_BINARY" --ascii --color never connect $QA_FLAGS "$QA_TARGET" -f "$QA_SQL""#;
            std::fs::write(root.path().join("config.toml"), CONFIG).expect("write the config");
            std::fs::write(root.path().join("draft.sql"), sql).expect("write the SQL");
            let screen = std::fs::File::create(root.path().join("screen")).expect("the screen");
            let mut command = Command::new("script");
            if cfg!(target_os = "linux") {
                command.args(["-e", "-q", "-c", INNER, "/dev/null"]);
            } else {
                command.args(["-q", "/dev/null", "sh", "-c", INNER]);
            }
            let child = command
                .env_clear()
                .env(
                    "PATH",
                    std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
                )
                .env("SHELL", "/bin/sh")
                .env("TERM", "xterm-256color")
                .env("LANG", "en_US.UTF-8")
                .env("HOME", root.path())
                .env("IGNATIUS_CONFIG_DIR", root.path())
                .env("IGNATIUS_DATA_DIR", root.path().join("data"))
                .env("IGNATIUS_NO_SETUP", "1")
                .env("PGPASSFILE", root.path().join("no-passfile"))
                .env("QA_BINARY", env!("CARGO_BIN_EXE_ignatius"))
                .env("QA_PID", root.path().join("pid"))
                .env("QA_SQL", root.path().join("draft.sql"))
                .env("QA_TARGET", target)
                .env("QA_FLAGS", flags)
                .stdin(Stdio::piped())
                .stdout(screen)
                .spawn();
            match child {
                Ok(child) => {
                    let mut bench = Self { child, root };
                    bench.wait_for("a connection", |screen| {
                        screen.contains("No query has run yet") && screen.contains("Autocommit")
                    });
                    Some(bench)
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    eprintln!("skipping: `script` is not available to allocate a pty");
                    None
                }
                Err(error) => panic!("open the workbench: {error}"),
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.root.path().join(name)
        }

        fn transcript(&self) -> String {
            let bytes = std::fs::read(self.path("screen")).expect("read the screen");
            String::from_utf8_lossy(&bytes).into_owned()
        }

        fn send(&mut self, bytes: &[u8]) {
            let stdin = self.child.stdin.as_mut().expect("the keyboard");
            stdin.write_all(bytes).expect("press keys");
        }

        fn screen(&self) -> String {
            let transcript = self.transcript();
            let painted = transcript
                .rsplit_once("\x1b[?25l")
                .map_or("", |(frame, _)| frame);
            pty_screen::rendered_screen(painted, COLUMNS, ROWS, false).join("\n")
        }

        fn wait_for(&mut self, what: &str, ready: impl Fn(&str) -> bool) -> String {
            let deadline = Instant::now() + STEP_LIMIT;
            loop {
                let screen = self.screen();
                if ready(&screen) {
                    return screen;
                }
                assert!(
                    self.child.try_wait().expect("poll").is_none(),
                    "the workbench ended before {what}:\n{screen}"
                );
                assert!(Instant::now() < deadline, "no {what}:\n{screen}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn press(&mut self, keys: &[u8], what: &str, ready: impl Fn(&str) -> bool) -> String {
            self.send(keys);
            self.wait_for(what, ready)
        }

        /// Empties the line of a prompt and types this instead.
        fn answer_prompt(&mut self, text: &str) {
            let mut keys = b"\x7f".repeat(40);
            keys.extend_from_slice(text.as_bytes());
            self.press(&keys, "what was typed", |screen| screen.contains(text));
            self.send(b"\r");
        }
    }

    impl Drop for Workbench {
        fn drop(&mut self) {
            if matches!(self.child.try_wait(), Ok(None)) {
                if let Ok(pid) = std::fs::read_to_string(self.path("pid")) {
                    let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
                }
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    fn header(screen: &str) -> &str {
        screen.lines().next().unwrap_or_default()
    }

    fn password(uri: &str) -> Option<&str> {
        let login = uri.split_once("://")?.1.split_once('@')?.0;
        Some(login.split_once(':')?.1)
    }

    /// One Enter in the picker leads back after a lost connection, with the classification,
    /// the read-only session and every other flag. The password of the address shows nowhere.
    #[test]
    fn live_connecting_again_keeps_every_flag_and_shows_no_password() {
        let Some(uri) = uri_or_skip() else { return };
        let app = format!("qa_back_{}", std::process::id());
        let target = with(&uri, &format!("application_name={app}"));
        let sql = "SELECT current_setting('transaction_read_only') || ' ' || \
                   current_setting('statement_timeout') AS kept;";
        let Some(mut bench) = Workbench::open(
            &target,
            "--environment production --read-only --statement-timeout 77s",
            sql,
        ) else {
            return;
        };
        let end = format!(
            "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity \
             WHERE application_name LIKE '{app}%'"
        );
        for _ in 0..2 {
            query(&uri, &end);
            bench.wait_for("the loss", |s| header(s).contains("connection lost"));
            let screen = bench.press(PICKER, "the picker", |screen| {
                screen.contains("Connect again as started")
            });
            assert!(
                screen.contains("environment PROD") && screen.contains("read-only"),
                "{screen}"
            );
            bench.press(b"\r", "the same connection", |screen| {
                let line = header(screen);
                line.contains("[PROD]")
                    && line.contains("[READ ONLY]")
                    && !line.contains("connection lost")
                    && screen.contains("Autocommit")
            });
            bench.press(RUN_BUFFER, "what the session has", |screen| {
                screen.contains("on 77s")
            });
        }
        if let Some(password) = password(&uri) {
            assert!(!bench.transcript().contains(password));
            for file in ["data/history.jsonl", "data/ignatius.log"] {
                if let Ok(text) = std::fs::read_to_string(bench.path(file)) {
                    assert!(!text.contains(password), "{file}");
                }
            }
        }
    }

    /// The tree's own connection comes back once. When it ends again at once, it stays away,
    /// so that a server which ends it each time gets no endless row of them. The tree and
    /// its filter then work on the connection of the queries, also in groups nobody opened.
    #[test]
    fn live_the_tree_survives_the_end_of_its_own_connection_without_a_storm() {
        let Some(uri) = uri_or_skip() else { return };
        let mark = format!("qa_tree_{}", std::process::id());
        let all = 1..=6;
        let _schemas = Cleanup(
            &uri,
            all.clone()
                .map(|n| format!("DROP SCHEMA IF EXISTS {mark}_{n} CASCADE;"))
                .collect(),
        );
        let make: String = all
            .map(|n| {
                format!("CREATE SCHEMA {mark}_{n}; CREATE TABLE {mark}_{n}.needle_{n} (id int);")
            })
            .collect();
        query(&uri, &make);
        let target = with(&uri, &format!("application_name={mark}"));
        let Some(mut bench) = Workbench::open(&target, "", "SELECT 1;") else {
            return;
        };
        let pids = |own: &str| {
            lines(
                &uri,
                &format!(
                    "SELECT pid FROM pg_stat_activity WHERE application_name LIKE '{mark}%' \
                     AND (application_name LIKE '%(objects)') = {own}"
                ),
            )
        };
        let wait = |what: &str, ready: &dyn Fn(&[String]) -> bool| {
            let deadline = Instant::now() + STEP_LIMIT;
            loop {
                let found = pids("true");
                if ready(&found) {
                    return found;
                }
                assert!(Instant::now() < deadline, "{what}: {found:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let session = pids("false");
        assert_eq!(session.len(), 1);
        let first = wait("the tree's connection", &|found| found.len() == 1);
        query(&uri, &format!("SELECT pg_terminate_backend({})", first[0]));
        let second = wait("a new one", &|found| found.len() == 1 && found != first);
        query(&uri, &format!("SELECT pg_terminate_backend({})", second[0]));
        bench.wait_for("word of it", |screen| {
            header(screen).contains("its own ended")
        });
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            assert!(pids("true").is_empty(), "no third one in the same minute");
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(pids("false"), session, "the queries keep their connection");

        // Each of the groups is read, one after the other, on the one connection.
        bench.send(FILTER_TREE);
        bench.press(b"needle_", "all six", |screen| {
            (1..=6).all(|n| screen.contains(&format!("needle_{n}")))
        });
    }

    /// The filter reads closed groups. What it read is no answer after a statement that
    /// makes a table and drops another.
    #[test]
    fn live_the_tree_shows_what_a_statement_made_after_a_filter() {
        let Some(uri) = uri_or_skip() else { return };
        let (new, old) = ("aaa_new", "aaa_old");
        // The first schema is open at the start, so this one sorts before the others.
        let schema = format!("aa_tree_{}", std::process::id());
        let _schema = Cleanup(&uri, format!("DROP SCHEMA IF EXISTS {schema} CASCADE"));
        query(
            &uri,
            &format!("CREATE SCHEMA {schema}; CREATE TABLE {schema}.{old} (i int)"),
        );
        let change = format!("CREATE TABLE {schema}.{new} (i int); DROP TABLE {schema}.{old};");
        let Some(mut bench) = Workbench::open(&uri, "", &change) else {
            return;
        };
        let in_tree = |screen: &str, name: &str| {
            let is_row = |line: &str| {
                let tree: String = line.chars().take(38).collect();
                tree.contains(name) && !tree.contains('.') && !tree.contains('/')
            };
            screen.lines().skip(2).any(is_row)
        };
        bench.wait_for("the schema", |screen| in_tree(screen, "tables (1)"));
        bench.send(FILTER_TREE);
        bench.press(old.as_bytes(), "the old table", |screen| {
            in_tree(screen, old)
        });
        bench.press(b"\x1b", "the whole tree", |screen| !in_tree(screen, old));
        bench.press(RUN_BUFFER, "the change", |screen| {
            screen.contains("Completed")
        });

        // The tree still has the keys. Opening the group reads it.
        bench.send(b"\x1b[H");
        bench.send(DOWN);
        let screen = bench.press(RIGHT, "the group", |screen| {
            in_tree(screen, new) || in_tree(screen, old)
        });
        assert!(in_tree(&screen, new) && !in_tree(&screen, old), "{screen}");
        bench.press(LEFT, "the closed group", |screen| !in_tree(screen, new));
        bench.send(FILTER_TREE);
        bench.press(new.as_bytes(), "the new table", |screen| {
            in_tree(screen, new)
        });
    }

    /// What is drafted from a row, run as it stands, changes that row and no other, for keys
    /// that are quoted, composite or bytes. Where one row cannot be named, it says so.
    #[test]
    fn live_a_drafted_statement_reaches_the_selected_row_only() {
        let Some(uri) = uri_or_skip() else { return };
        let schema = format!("qa_Draft {}", std::process::id());
        let _schema = Cleanup(&uri, format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"));
        let make = [
            format!("CREATE SCHEMA \"{schema}\""),
            format!("SET search_path = \"{schema}\""),
            "CREATE TABLE \"Order Items\" (\"Order ID\" int, \"line\"\"no\" int, note text, \
             PRIMARY KEY (\"Order ID\", \"line\"\"no\"))"
                .to_owned(),
            "INSERT INTO \"Order Items\" VALUES (1, 1, 'same'), (1, 2, 'same'), (2, 1, 'same')"
                .to_owned(),
            "CREATE TABLE bytes (note text, at timestamptz, k bytea PRIMARY KEY, j json)"
                .to_owned(),
            "INSERT INTO bytes VALUES ('same', NULL, '\\x00', '{}'), \
             ('same', '2026-03-04 05:06:07.891234+02', '\\x0001ff', '{\"a\": \"it''s\"}')"
                .to_owned(),
            "CREATE TABLE parent (id int PRIMARY KEY, note text)".to_owned(),
            "CREATE TABLE child () INHERITS (parent)".to_owned(),
            "INSERT INTO parent VALUES (1, 'same')".to_owned(),
            "INSERT INTO child VALUES (1, 'same')".to_owned(),
        ];
        query(&uri, &make.join("; "));

        // The table, how far down and right the cursor goes, and what is left.
        let cases = [
            (
                "Order Items",
                "\"Order ID\", \"line\"\"no\"",
                1,
                2,
                "1,1;2,1",
            ),
            ("bytes", "k", 1, 0, "\\x00"),
        ];
        for (table, key, down, right, left) in cases {
            let name = format!("\"{schema}\".\"{table}\"");
            // No `;`, so the draft also has to end this statement before it begins.
            let sql = format!("SELECT * FROM {name} ORDER BY {key}");
            let Some(mut bench) = Workbench::open(&uri, "", &sql) else {
                return;
            };
            bench.press(RUN_BUFFER, "the rows", |screen| {
                screen.contains("Completed")
            });
            bench.send(b"\t");
            bench.send(&DOWN.repeat(down));
            bench.send(&RIGHT.repeat(right));
            let screen = bench.press(UPDATE_ROW_SQL, "the UPDATE", |screen| {
                screen.contains("Drafted UPDATE")
            });
            assert!(!screen.contains("May match several"), "{screen}");
            bench.press(RUN_STATEMENT, "one row updated", |screen| {
                screen.contains("1 row affected")
            });
            drop(bench);
            let Some(mut bench) = Workbench::open(&uri, "", &sql) else {
                return;
            };
            bench.press(RUN_BUFFER, "the rows", |screen| {
                screen.contains("Completed")
            });
            bench.send(b"\t");
            bench.send(&DOWN.repeat(down));
            bench.send(&RIGHT.repeat(right));
            let screen = bench.press(DELETE_ROW_SQL, "the DELETE", |screen| {
                screen.contains("Drafted DELETE")
            });
            assert!(!screen.contains("May match several"), "{screen}");
            bench.press(RUN_STATEMENT, "one row deleted", |screen| {
                screen.contains("1 row affected")
            });
            let kept = lines(&uri, &format!("SELECT {key} FROM {name} ORDER BY {key}"));
            assert_eq!(kept.join(";"), left, "{table}");
        }

        // The key of a parent says nothing about the rows of its children.
        let Some(mut bench) = Workbench::open(
            &uri,
            "",
            &format!("SELECT * FROM \"{schema}\".parent ORDER BY id;"),
        ) else {
            return;
        };
        bench.press(RUN_BUFFER, "the rows", |screen| {
            screen.contains("Completed")
        });
        bench.send(b"\t");
        bench.press(DELETE_ROW_SQL, "a DELETE that says so", |screen| {
            screen.contains("It may match several rows") && screen.contains("-- May match several")
        });
    }

    /// A channel is a name and never SQL, and it is the same one for `LISTEN` and `NOTIFY`.
    #[test]
    fn live_the_pubsub_screen_takes_any_channel_name() {
        let Some(uri) = uri_or_skip() else { return };
        let table = format!("qa_channel_{}", std::process::id());
        let _table = Cleanup(&uri, format!("DROP TABLE IF EXISTS {table}"));
        query(&uri, &format!("CREATE TABLE {table} (id int)"));
        let Some(mut bench) = Workbench::open(&uri, "", "SELECT 1;") else {
            return;
        };
        bench.press(b"\x0b>", "the screen", |screen| {
            screen.contains("Target: events")
        });
        let channel = format!("Jobs\"; DROP TABLE {table}; --");
        bench.press(b"t", "the prompt", |screen| {
            screen.contains("Notification channel")
        });
        bench.answer_prompt(&channel);
        bench.wait_for("the channel", |screen| {
            screen.contains(&format!("Target: {channel}"))
        });
        bench.press(b"l", "the subscription", |screen| {
            screen.contains("Subscribed to")
        });
        query(
            &uri,
            &format!("SELECT pg_notify('{channel}', 'qa_payload')"),
        );
        bench.press(b"r", "what was sent", |screen| {
            screen.contains("qa_payload")
        });
        // A name in other letters is another channel.
        query(
            &uri,
            &format!("SELECT pg_notify(lower('{channel}'), 'qa_other')"),
        );
        bench.press(b"n", "its own", |screen| {
            screen.contains("Notification sent to")
        });
        bench.press(b"r", "two", |screen| screen.contains("Total Received: 2"));
        assert!(!bench.screen().contains("qa_other"));
        assert!(lines(&uri, &format!("SELECT count(*) FROM {table}")) == ["0"]);
    }

    /// The file that is typed is the one that is previewed and loaded, with spaces, a quote
    /// and `~` in its path. One that cannot be read loads nothing.
    #[test]
    fn live_the_import_screen_loads_the_file_that_was_typed() {
        let Some(uri) = uri_or_skip() else { return };
        let table = format!("qa_import_{}", std::process::id());
        let _table = Cleanup(&uri, format!("DROP TABLE IF EXISTS {table}"));
        query(&uri, &format!("CREATE TABLE {table} (id int, note text)"));
        let root = tempfile::tempdir().expect("private state");
        let folder = root.path().join("it's mine");
        std::fs::create_dir_all(folder.join("a folder.csv")).expect("a folder");
        std::fs::write(folder.join("new rows.csv"), "id,note\n7,seven\n").expect("a file");
        let Some(mut bench) = Workbench::open_in(root, &uri, "", "SELECT 1;") else {
            return;
        };
        bench.send(FILTER_TREE);
        bench.press(table.as_bytes(), "the table", |screen| {
            screen.contains(&format!("> {table}"))
        });
        // Down to the table, past its schema and its group.
        bench.send(&DOWN.repeat(2));
        bench.send(b"\r");
        bench.press(b"\x0b<", "the import screen", |screen| {
            screen.contains("Import & Bulk Data Transfer") && screen.contains(&table)
        });
        for (path, says) in [
            ("~/it's mine/a folder.csv", "Could not read import file"),
            ("~/it's mine/new rows.csv", "seven"),
        ] {
            bench.press(b"f", "the prompt", |screen| {
                screen.contains("File to import")
            });
            bench.answer_prompt(path);
            bench.wait_for(path, |screen| {
                screen.contains(says) && screen.contains(&format!("File path: {path}"))
            });
        }
        bench.send(b"3");
        bench.press(b"\r", "the row", |screen| {
            screen.contains("1 row") || screen.contains("Imported")
        });
        let deadline = Instant::now() + STEP_LIMIT;
        while lines(&uri, &format!("TABLE {table}")) != ["7,seven"] {
            assert!(Instant::now() < deadline, "{}", bench.screen());
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
