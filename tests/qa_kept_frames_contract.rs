//! QA contract: what the workbench keeps between two frames never shows. After any step the
//! rows on the screen, the row an action takes and the statement that runs are the ones that
//! a workbench without any memory of earlier frames would show, take and run.
//!
//! The live tests drive the real workbench on the server that `IGNATIUS_TEST_PG_URI` names.
//! Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::message::{Direction, Effect};
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::ThemeChoice;
use ignatius::connection::Environment;
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::value::Cell;
use ignatius::ui::theme::ColorDepth;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme, render};
use ratatui::{buffer::Buffer, layout::Rect};
use std::time::Duration;

#[cfg(unix)]
#[path = "support/pty_screen.rs"]
mod pty_screen;

const SIZE: (u16, u16) = (120, 40);

fn connected() -> Model {
    let mut model = Model::new(500);
    model.keymap_snapshot = Keymap::new().snapshot();
    model.size = SIZE;
    model.reduced_motion = true;
    model.presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::TrueColor),
        Glyphs::new(GlyphTier::Unicode),
        true,
    );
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
    model
}

fn screen(model: &Model) -> Buffer {
    let area = Rect::new(0, 0, SIZE.0, SIZE.1);
    let mut buffer = Buffer::empty(area);
    render(model, &Keymap::new(), area, &mut buffer);
    buffer
}

/// Does one step in a model that has drawn every earlier frame, and in a copy that has
/// drawn none, and compares what follows from it.
fn step(lived: &mut Model, name: &str, message: &Message) -> Vec<Effect> {
    let mut fresh = lived.clone();
    let expected = update(&mut fresh, message.clone());
    let effects = update(lived, message.clone());
    assert_eq!(effects, expected, "{name}: another effect");
    assert_eq!(lived.editor.text(), fresh.editor.text(), "{name}");
    assert_same(name, lived);
    effects
}

fn assert_same(name: &str, lived: &Model) {
    let fresh = lived.clone();
    let shown = lived.displayed_rows();
    assert_eq!(shown, fresh.displayed_rows(), "{name}: other rows");
    let mut in_source_order = shown.to_vec();
    in_source_order.sort_unstable();
    assert_eq!(in_source_order, fresh.filtered_rows(), "{name}: the filter");
    assert_eq!(
        lived.selected_source_row(),
        fresh.selected_source_row(),
        "{name}: another row under the cursor"
    );
    let (kept, new) = (screen(lived), screen(&fresh));
    assert!(
        kept == new,
        "{name}: a stale frame, {:?}",
        new.diff(&kept).into_iter().next()
    );
}

/// The answer to whatever runs: always the same shape, never the same values or types.
fn answer(model: &Model, job: JobId, run: usize) -> Message {
    let types = [
        ["integer", "money", "text"],
        ["text", "text", "integer"],
        ["numeric", "interval", "text"],
    ][run % 3];
    let mut set = ResultSet::with_column_types(
        ["id", "price", "note"].map(str::to_owned).to_vec(),
        types.map(|name| Some(name.to_owned())).to_vec(),
        500,
    );
    for row in 0..45 {
        let value = (row * 37 + run * 13) % 101;
        set.push(vec![
            Cell::Text(value.to_string()),
            match value % 7 {
                0 => Cell::Null,
                1 => Cell::Text(format!("{} days", value % 9)),
                _ => Cell::Text(format!("${}.00", value * 40)),
            },
            Cell::Text(format!("né {value} {}", "x".repeat(value % (5 + run % 11)))),
        ]);
    }
    let other = |values: &[&str]| {
        let mut set = ResultSet::new(vec!["other".into()], 500);
        for value in values {
            set.push(vec![Cell::Text((*value).to_owned())]);
        }
        set
    };
    let result = |set| StatementResult {
        rows_affected: None,
        result_set: set,
        elapsed: Duration::from_millis(1),
        notices: Vec::new(),
    };
    Message::ExecutionFinished(Box::new(Execution {
        notice_report: NoticeReport::default(),
        job,
        // Several result sets, and now and then none in front of the one that is shown.
        statements: match run % 5 {
            4 => vec![result(None), result(Some(set)), result(Some(other(&["1"])))],
            3 => vec![result(Some(other(&["9", "10"]))), result(Some(set))],
            _ => vec![result(Some(set))],
        },
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: model.transaction,
    }))
}

struct Walk(u64);

impl Walk {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % below
    }
}

fn walk(seed: u64, focus: Focus, actions: &[Action]) {
    let mut walk = Walk(seed);
    let mut model = connected();
    model
        .editor
        .set_text("SELECT 'é;1'; -- 日本\nSELECT (2);\r\n\nSELECT 3");
    let mut runs = 0;
    for at in 0..500 {
        model.focus = focus;
        let action = match (at, at % 20) {
            (0, _) => Action::RunBuffer,
            (_, 19) => Action::Dismiss,
            _ => actions[walk.next(actions.len())].clone(),
        };
        let name = format!("seed {seed}, step {at}, {action:?}");
        step(&mut model, &name, &Message::Action(action));
        if let Some(job) = model.phase.job() {
            runs += 1;
            let finished = answer(&model, job, runs);
            step(&mut model, &format!("{name}, answered"), &finished);
        }
        // The rows and the types are open to any code, which need not tell the grid.
        if at % 7 == 6
            && let Some(set) = model.last_execution.as_mut().and_then(|last| {
                last.statements
                    .iter_mut()
                    .find_map(|s| s.result_set.as_mut())
            })
            && !set.rows.is_empty()
        {
            let row = walk.next(set.rows.len());
            match at % 4 {
                0 => set.rows[row][0] = Cell::Text(format!("{at} changed in place")),
                1 => set.rows.swap(0, row),
                2 => set.rows.truncate(row.max(1)),
                _ => set.column_types.reverse(),
            }
            assert_same(&format!("{name}, then changed in place"), &model);
        }
        if model.editor.text().len() > 600 {
            model.editor.set_text("SELECT 1; SELECT '日本'");
        }
    }
    assert!(runs > 5, "the walk ran {runs} statements");
    assert_eq!(model.transaction, TransactionState::Autocommit);
}

#[test]
fn any_order_of_steps_in_the_results_leaves_nothing_stale() {
    let actions = [
        Action::SortResultColumn,
        Action::SortResultColumn,
        Action::RefreshResult,
        Action::RefreshResult,
        Action::RunStatement,
        Action::Move(Direction::Down),
        Action::Move(Direction::Down),
        Action::Move(Direction::Right),
        Action::Move(Direction::Left),
        Action::MovePage(Direction::Down),
        Action::MoveBufferEnd,
        Action::StartFilter,
        Action::Insert('1'),
        Action::Insert('é'),
        Action::Backspace,
        Action::Activate,
        Action::FilterBySelectedCell,
        Action::ExcludeBySelectedCell,
        Action::FilterColumnNull,
        Action::FilterColumnNotNull,
        Action::ClearResultFilter,
        Action::ClearResultFilter,
        Action::HideResultColumn,
        Action::ShowAllResultColumns,
        Action::WidenColumn,
        Action::NarrowColumn,
        Action::ToggleColumnStats,
        Action::ToggleFreezeFirstColumn,
        Action::ToggleExpandedRow,
        Action::ToggleInspector,
        Action::ResetResultView,
        Action::PinResultSnapshot,
        Action::CompareResultSnapshot,
        Action::CopyRowAsCsv,
        Action::CopyColumnValues,
        Action::CopyColumnStats,
        Action::InsertRowWhereClause,
        Action::InsertRowDeleteSql,
        Action::InsertCellSqlLiteral,
    ];
    for seed in 1..=4 {
        walk(seed, Focus::Results, &actions);
    }
}

#[test]
fn any_order_of_steps_in_the_editor_leaves_nothing_stale() {
    let actions = [
        Action::Insert('\''),
        Action::Insert(';'),
        Action::Insert('('),
        Action::Insert('日'),
        Action::Insert('-'),
        Action::Insert('x'),
        Action::Activate,
        Action::Backspace,
        Action::DeleteForward,
        Action::DeleteWordLeft,
        Action::Undo,
        Action::Undo,
        Action::Redo,
        Action::Move(Direction::Left),
        Action::Move(Direction::Up),
        Action::Move(Direction::Down),
        Action::MoveBufferStart,
        Action::MoveBufferEnd,
        Action::NextStatement,
        Action::PrevStatement,
        Action::RunStatement,
        Action::RunStatement,
        Action::RunBuffer,
        Action::CopyStatementSql,
        Action::FormatStatement,
        Action::DeleteStatement,
        Action::DuplicateStatement,
        Action::ToggleStatementComment,
        Action::ToggleLineComment,
        Action::MoveLineUp,
        Action::DeleteLine,
        Action::DuplicateLine,
        Action::NewEditorBuffer,
        Action::DuplicateEditorBuffer,
        Action::NextEditorBuffer,
        Action::NextEditorBuffer,
        Action::PrevEditorBuffer,
        Action::ToggleEditorSplit,
        Action::CloseEditorBuffer,
    ];
    for seed in 11..=14 {
        walk(seed, Focus::Editor, &actions);
    }
}

#[cfg(unix)]
mod live {
    use super::pty_screen;
    use std::io::Write as _;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    /// Only a step that never comes reaches this. A slow machine can take many seconds.
    const STEP_LIMIT: Duration = Duration::from_secs(60);
    const ROWS: usize = 40;
    const COLUMNS: usize = 120;
    const CONFIG: &str = "[ui]\ncompletion = false\n[keys]\n\
        sort-result-column = \"f7\"\nstart-filter = \"f8\"\ninsert-row-delete-sql = \"f10\"\n\
        clear-result-filter = \"f11\"\nnext-buffer = \"f12\"\nnew-buffer = \"f2\"\n";
    const NEW_TAB: &[u8] = b"\x1bOQ";
    const REFRESH: &[u8] = b"\x1b[17~";
    const SORT: &[u8] = b"\x1b[18~";
    const FILTER: &[u8] = b"\x1b[19~";
    const DELETE_ROW_SQL: &[u8] = b"\x1b[21~";
    const NEXT_TAB: &[u8] = b"\x1b[24~";
    const RUN_STATEMENT: &[u8] = b"\x14";
    const RUN_BUFFER: &[u8] = b"\x12";
    const DOWN: &[u8] = b"\x1b[B";
    const UP: &[u8] = b"\x1b[A";
    const RIGHT: &[u8] = b"\x1b[C";
    const START: &[u8] = b"\x1b[1;5H";
    const UNDO: &[u8] = b"\x1a";

    fn uri_or_skip() -> Option<String> {
        match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => Some(uri),
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                None
            }
        }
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

    /// A table of its own, dropped however the test ends.
    struct Table<'a> {
        uri: &'a str,
        name: String,
    }

    impl<'a> Table<'a> {
        fn new(uri: &'a str, label: &str) -> Self {
            let name = format!("qa_kept_{label}_{}", std::process::id());
            query(
                uri,
                &format!(
                    "CREATE TABLE {name} (id int PRIMARY KEY, fruit text, amount int); \
                     INSERT INTO {name} VALUES (1, 'apple', 30), (2, 'banana', 10), \
                     (3, 'cherry', 20), (4, 'avocado', 5)"
                ),
            );
            Self { uri, name }
        }
    }

    impl Drop for Table<'_> {
        fn drop(&mut self) {
            query(self.uri, &format!("DROP TABLE {}", self.name));
        }
    }

    /// The real workbench in a terminal of its own, with its files in a private folder.
    struct Workbench {
        child: Child,
        root: tempfile::TempDir,
    }

    impl Workbench {
        fn open(target: &str, sql: &str) -> Option<Self> {
            const INNER: &str = r#"stty sane rows 40 cols 120 && printf '%s' "$$" > "$QA_PID" &&
exec "$QA_BINARY" --ascii --color never connect "$QA_TARGET" -f "$QA_SQL""#;
            let root = tempfile::tempdir().expect("private state");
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
                .stdin(Stdio::piped())
                .stdout(screen)
                .spawn();
            match child {
                Ok(child) => {
                    let mut bench = Self { child, root };
                    bench.wait_for("a connection", |screen| {
                        screen.contains("No query has run yet") && !screen.contains("Connecting")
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

        fn send(&mut self, bytes: &[u8]) {
            let stdin = self.child.stdin.as_mut().expect("the keyboard");
            stdin.write_all(bytes).expect("press keys");
        }

        fn screen(&self) -> String {
            let bytes = std::fs::read(self.root.path().join("screen")).expect("read the screen");
            let transcript = String::from_utf8_lossy(&bytes);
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
    }

    impl Drop for Workbench {
        fn drop(&mut self) {
            if matches!(self.child.try_wait(), Ok(None)) {
                if let Ok(pid) = std::fs::read_to_string(self.root.path().join("pid")) {
                    let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
                }
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    /// Whether the words stand on the screen in this order.
    fn in_order(screen: &str, words: &[&str]) -> bool {
        let mut rest = screen;
        words.iter().all(|word| {
            rest.find(word).is_some_and(|at| {
                rest = &rest[at + word.len()..];
                true
            })
        })
    }

    #[test]
    fn live_the_selected_row_is_the_one_that_a_refresh_brought() {
        let Some(uri) = uri_or_skip() else { return };
        let table = Table::new(&uri, "refresh");
        let name = &table.name;
        let sql = format!("SELECT id, fruit, amount FROM {name} ORDER BY id;");
        let Some(mut bench) = Workbench::open(&uri, &sql) else {
            return;
        };
        bench.press(RUN_BUFFER, "the rows", |screen| {
            in_order(screen, &["apple", "banana", "cherry", "avocado"])
        });
        bench.send(b"\t");
        bench.send(RIGHT);
        bench.send(RIGHT);
        bench.press(SORT, "the rows by amount", |screen| {
            in_order(screen, &["avocado", "banana", "cherry", "apple"])
        });
        bench.press(FILTER, "the filter", |screen| screen.contains("ilter"));
        bench.press(b"fruit:an\r", "one row", |screen| {
            screen.contains("banana") && !screen.contains("cherry") && !screen.contains("avocado")
        });
        // The same shape and other rows: what passes the filter now is what did not before.
        query(
            &uri,
            &format!(
                "UPDATE {name} SET fruit = CASE id WHEN 2 THEN 'plum' WHEN 3 THEN 'orange' \
                 WHEN 4 THEN 'mango' ELSE fruit END, amount = 100 - amount"
            ),
        );
        bench.press(REFRESH, "the new rows", |screen| {
            in_order(screen, &["apple", "plum", "orange", "mango"])
        });
        bench.send(RIGHT);
        bench.send(RIGHT);
        bench.press(SORT, "the new rows by amount", |screen| {
            in_order(screen, &["apple", "orange", "plum", "mango"])
        });
        bench.send(FILTER);
        bench.press(b"fruit:an\r", "two rows", |screen| {
            in_order(screen, &["orange", "mango"])
                && !screen.contains("apple")
                && !screen.contains("plum")
        });
        bench.send(DOWN);
        bench.press(DELETE_ROW_SQL, "a DELETE of the mango", |screen| {
            in_order(screen, &["DELETE FROM", "WHERE \"amount\" = '95'"])
        });
        bench.press(RUN_STATEMENT, "the DELETE", |s| {
            s.contains("1 row affected")
        });
        assert_eq!(
            query(&uri, &format!("SELECT id FROM {name} ORDER BY id")),
            "id\n1\n2\n3\n"
        );
    }

    #[test]
    fn live_a_watch_shows_what_the_last_run_brought() {
        let Some(uri) = uri_or_skip() else { return };
        let table = Table::new(&uri, "watch");
        let name = &table.name;
        let sql = format!("SELECT id, fruit, amount FROM {name} ORDER BY id \\watch 1");
        let Some(mut bench) = Workbench::open(&uri, &sql) else {
            return;
        };
        bench.press(RUN_BUFFER, "the first rows", |screen| {
            in_order(screen, &["apple", "banana", "cherry", "avocado"])
        });
        query(
            &uri,
            &format!("UPDATE {name} SET fruit = 'a much longer name ' || id, amount = id"),
        );
        // The statistics below the grid follow as well: 1 + 2 + 3 + 4.
        bench.wait_for("the new rows in wider columns", |screen| {
            in_order(screen, &["a much longer name 1", "a much longer name 4"])
                && !screen.contains("banana")
        });
        query(&uri, &format!("UPDATE {name} SET id = id + 700"));
        bench.wait_for("the new statistics", |screen| {
            in_order(screen, &["701", "704", "min 701 .. 704", "sum 2810"])
        });
    }

    #[test]
    fn live_the_statement_at_the_cursor_is_the_one_that_was_edited() {
        let Some(uri) = uri_or_skip() else { return };
        let sql = "SELECT 'é日本;' AS one, 1100 + 11;\nSELECT 2200 + 22;\nSELECT 3300 + 33;";
        let Some(mut bench) = Workbench::open(&uri, sql) else {
            return;
        };
        bench.send(START);
        bench.press(RUN_STATEMENT, "the first", |screen| screen.contains("1111"));
        bench.send(DOWN);
        bench.press(RUN_STATEMENT, "the second", |s| s.contains("2222"));
        // A statement in front of the second moves every later one, and undo moves them back.
        bench.send(b"SELECT 4400 + 44;\x1b[D");
        bench.press(RUN_STATEMENT, "the inserted one", |s| s.contains("4444"));
        bench.send(DOWN);
        bench.press(RUN_STATEMENT, "the last", |s| s.contains("3333"));
        bench.send(UP);
        bench.press(&UNDO.repeat(12), "the text without it", |s| {
            !s.contains("4400")
        });
        bench.press(RUN_STATEMENT, "the second again", |s| s.contains("2222"));
        bench.press(NEW_TAB, "an empty tab", |s| !s.contains("2200 + 22"));
        bench.send(b"SELECT 5500 + 55;");
        bench.press(RUN_STATEMENT, "that of the new tab", |s| s.contains("5555"));
        bench.press(NEXT_TAB, "the first tab", |s| s.contains("2200 + 22"));
        bench.press(RUN_STATEMENT, "that of the first tab", |s| {
            s.contains("2222")
        });
    }
}
