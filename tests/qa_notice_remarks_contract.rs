//! QA contract: the detail and hint of a server notice, from the user's side.
//!
//! The author's tests hold the plain path. These hold what could go wrong beside
//! it: a value that must stay hidden, a flood, text that imitates the report
//! around it, output that a script reads, and a screen with too little room.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run them. Without it they skip.
#![allow(clippy::print_stderr)]

use ignatius::app::message::Effect;
use ignatius::app::{Action, Message, Model, update};
use ignatius::config::ThemeChoice;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session::{self, Session, StatementCancellation};
use ignatius::routine::{RoutineCall, RoutineExecutionOptions, RoutineSignature};
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::process::{Command, Stdio};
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

struct Ran {
    code: Option<i32>,
    out: String,
    err: String,
}

/// Runs the real client with nothing from the machine. `QA_VALUE` is there for
/// the statements that take a parameter.
fn run(arguments: &[&str], input: &str) -> Ran {
    let state = tempfile::tempdir().expect("private directories");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    let mut child = command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"))
        .env("QA_VALUE", "synthetic-parameter-value")
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run ignatius");
    let mut stdin = child.stdin.take().expect("its input");
    // A client that refuses its arguments may be gone before it reads this.
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    let output = child.wait_with_output().expect("its output");
    Ran {
        code: output.status.code(),
        out: String::from_utf8(output.stdout).expect("UTF-8"),
        err: String::from_utf8(output.stderr).expect("UTF-8"),
    }
}

fn query(uri: &str, options: &[&str], sql: &str) -> Ran {
    let mut arguments = vec!["query", uri];
    arguments.extend(options);
    arguments.extend(["-c", sql]);
    run(&arguments, "")
}

fn one_object(text: &str) -> Value {
    assert_eq!(text.lines().count(), 1, "one JSON object: {text}");
    serde_json::from_str(text).expect("JSON")
}

/// A schema of its own, removed again whether the test passes or not.
struct Schema {
    uri: String,
    name: String,
}

impl Schema {
    fn create(uri: &str, subject: &str, objects: &str) -> Self {
        let name = format!("qa_remarks_{subject}_{}", std::process::id());
        let schema = Self {
            uri: uri.to_owned(),
            name,
        };
        let sql = format!(
            "CREATE SCHEMA {name}; SET search_path = {name}; {objects}",
            name = schema.name
        );
        let made = query(uri, &[], &sql);
        assert_eq!(made.code, Some(0), "{}", made.err);
        schema
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name);
        query(&self.uri, &[], &sql);
    }
}

#[test]
fn a_failed_statement_still_says_what_its_notices_said() {
    let Some(uri) = uri_or_skip() else { return };
    let sql = "DO $$ BEGIN \
               RAISE WARNING 'before it failed' USING DETAIL = 'the detail', HINT = 'the hint'; \
               RAISE EXCEPTION 'it failed'; END $$;";

    let text = query(&uri, &[], sql);
    let shown = "WARNING: before it failed\n  Detail: the detail\n  Hint: the hint\n";
    let at = text
        .err
        .find(shown)
        .unwrap_or_else(|| panic!("{}", text.err));
    assert!(
        text.err[at..].contains("it failed\n"),
        "the error comes after: {}",
        text.err
    );

    let json = query(&uri, &["--format", "json"], sql);
    assert_eq!(
        json.code, text.code,
        "the format does not change the exit code"
    );
    assert_ne!(json.code, Some(0));
    let error = one_object(&json.err);
    let notice = &error["notices"][0];
    assert_eq!(notice["detail"], "the detail");
    assert_eq!(notice["hint"], "the hint");
    let context = notice["context"].as_str().expect("a context");
    assert!(context.contains("inline_code_block"), "{context}");
}

#[test]
fn a_notice_without_them_has_no_empty_lines_and_null_in_the_json() {
    let Some(uri) = uri_or_skip() else { return };
    let sql = "DROP TABLE IF EXISTS qa_remarks_never_there;";
    let text = query(&uri, &[], sql);
    assert_eq!(text.code, Some(0));
    assert!(
        text.err.contains("does not exist, skipping\n"),
        "{}",
        text.err
    );
    for label in ["Detail:", "Hint:", "Context:"] {
        assert!(!text.err.contains(label), "{}", text.err);
    }

    let json = one_object(&query(&uri, &["--format", "json"], sql).err);
    let notice = json["notices"][0].as_object().expect("a notice");
    for key in ["detail", "hint", "context"] {
        assert_eq!(
            notice.get(key),
            Some(&Value::Null),
            "{key} is there: {json}"
        );
    }
}

#[test]
fn a_script_gets_the_same_rows_with_and_without_a_notice() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(
        &uri,
        "rows",
        "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
         RAISE NOTICE 'said' USING DETAIL = 'the detail', HINT = 'the hint'; RETURN 7; END $$; \
         CREATE FUNCTION quiet() RETURNS int LANGUAGE plpgsql AS $$ BEGIN RETURN 7; END $$;",
    );
    for format in ["csv", "tsv", "ndjson"] {
        let ask = |function: &str| {
            let sql = format!("SELECT {}.{function}() AS value", schema.name);
            query(&uri, &["--format", format], &sql)
        };
        let (loud, quiet) = (ask("f"), ask("quiet"));
        assert_eq!(loud.out, quiet.out, "{format}");
        assert!(
            loud.err
                .contains("  Detail: the detail\n  Hint: the hint\n")
        );
        assert_eq!(quiet.err, "", "{format}");
    }

    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("rows.csv");
    let sql = format!("SELECT {}.f() AS value", schema.name);
    let output = file.to_str().expect("UTF-8");
    let export = query(&uri, &["--format", "csv", "--output", output], &sql);
    assert_eq!(export.code, Some(0), "{}", export.err);
    assert!(
        export
            .err
            .contains("NOTICE: said\n  Detail: the detail\n  Hint: the hint\n"),
        "{}",
        export.err
    );
    let rows = std::fs::read_to_string(&file).expect("the export");
    assert_eq!(rows.replace("\r\n", "\n"), "value\n7\n");
}

#[test]
fn a_parameter_value_stays_hidden_in_every_part_of_a_notice() {
    let Some(uri) = uri_or_skip() else { return };
    // The value reaches the message, the detail and the hint, and the context
    // too, because that quotes the inner DO statement.
    let schema = Schema::create(
        &uri,
        "private",
        "CREATE FUNCTION f(v text) RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
         EXECUTE format('DO %L', format('BEGIN RAISE NOTICE %L USING DETAIL = %L, HINT = %L; END', \
         'm ' || v, 'd ' || v, 'h ' || v)); \
         RETURN 7; END $$;",
    );
    let shown = query(&uri, &[], &format!("SELECT {}.f('literal')", schema.name));
    assert!(shown.err.contains("  Detail: d literal\n"), "{}", shown.err);

    let sql = format!("SELECT {}.f(:v) AS value", schema.name);
    for format in ["table", "json", "csv"] {
        let ran = query(
            &uri,
            &["--param-env", "v=QA_VALUE", "--format", format],
            &sql,
        );
        assert_eq!(ran.code, Some(0), "{}", ran.err);
        assert!(ran.out.contains('7'), "{}", ran.out);
        assert!(
            ran.err.contains("omitted to protect parameter values"),
            "{}",
            ran.err
        );
        assert!(
            !ran.err.contains("synthetic-parameter-value"),
            "{}",
            ran.err
        );
        assert!(!ran.err.contains("Detail:"), "{}", ran.err);
        if format == "json" {
            for notice in one_object(&ran.err)["notices"].as_array().expect("a list") {
                for key in ["detail", "hint", "context"] {
                    assert_eq!(notice[key], Value::Null, "{notice}");
                }
            }
        }
    }
}

#[test]
fn a_flood_of_long_details_is_shortened_counted_and_never_an_error() {
    let Some(uri) = uri_or_skip() else { return };
    // 40 details of 70 000 bytes are more than the 1 MiB kept for details, and
    // that must cost no message.
    let sql = "DO $$ BEGIN FOR i IN 1..40 LOOP \
               RAISE NOTICE 'number %', i USING DETAIL = repeat('d', 70000), HINT = 'the hint'; \
               END LOOP; END $$;";
    let json = query(&uri, &["--format", "json"], sql);
    assert_eq!(json.code, Some(0), "{}", json.err);
    let status = one_object(&json.err);
    let notices = status["notices"].as_array().expect("a list");
    assert_eq!(notices.len(), 40, "every message is there");
    for (index, notice) in notices.iter().enumerate() {
        assert_eq!(notice["message"], format!("number {}", index + 1));
        assert_eq!(notice["hint"], "the hint", "a short hint still fits");
        // 15 of 64 KiB fit beside the hints and contexts. The rest are left out.
        match notice["detail"].as_str() {
            Some(detail) => {
                assert!(index < 15, "{index}");
                assert!(detail.len() <= 65_536 && detail.ends_with("[notice truncated]"));
            }
            None => assert!(index >= 15, "{index}"),
        }
    }
    let report = &status["notice_report"];
    assert_eq!(report["omitted"]["count"], 0);
    assert_eq!(
        report["shortened"]["count"], 40,
        "cut or left out, once each"
    );
    assert_eq!(report["limits"]["remark_bytes"], 1_048_576);

    let text = query(&uri, &[], sql);
    assert_eq!(text.code, Some(0));
    assert!(!text.err.contains("Client omitted"));
    assert!(
        text.err
            .contains("Client shortened 40 retained server notice")
    );
}

/// What a flood is made of, for each command that shows the notices of a call.
const FLOODS: &str = "\
    CREATE FUNCTION deep(n int) RETURNS int LANGUAGE plpgsql SET search_path FROM CURRENT \
    AS $$ BEGIN RAISE NOTICE 'said %.', n; IF n > 1 THEN PERFORM deep(n - 1); END IF; \
    RETURN n; END $$; \
    CREATE FUNCTION stack(a int DEFAULT 1) RETURNS int IMMUTABLE LANGUAGE plpgsql \
    SET search_path FROM CURRENT AS $$ BEGIN PERFORM deep(200); RETURN a; END $$; \
    CREATE FUNCTION long(a int DEFAULT 1) RETURNS int IMMUTABLE LANGUAGE plpgsql AS $$ BEGIN \
    FOR i IN 1..40 LOOP RAISE NOTICE 'said %.', i USING DETAIL = repeat('d', 70000); END LOOP; \
    RETURN a; END $$; \
    CREATE FUNCTION many(a int DEFAULT 1) RETURNS int IMMUTABLE LANGUAGE plpgsql AS $$ BEGIN \
    FOR i IN 1..300 LOOP RAISE NOTICE 'said %.', i; END LOOP; RETURN a; END $$;";

#[test]
fn every_command_shows_all_messages_or_says_how_many_are_missing() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "floods", FLOODS);
    let omitted = "Client omitted 44 observed server notices";
    let shortened = "Client shortened 40 retained server notice";
    for (function, shown, says) in [
        ("stack", 200, None),
        ("long", 40, Some(shortened)),
        ("many", 256, Some(omitted)),
    ] {
        let name = format!("{}.{function}", schema.name);
        // Building the index raises them too, so the table is made for each.
        let table = format!("{}.t_{function}", schema.name);
        let made = query(
            &uri,
            &[],
            &format!(
                "SET search_path = {}; CREATE TABLE {table} AS SELECT 1 AS a; \
                 CREATE INDEX ON {table} ({function}(a));",
                schema.name
            ),
        );
        assert_eq!(made.code, Some(0), "{}", made.err);

        for arguments in [
            vec!["run-routine", &uri, &name],
            vec!["run-routine", &uri, &name, "-f", "json"],
            vec!["profile-routine", &uri, &name],
            vec!["profile-routine", &uri, &name, "-f", "json"],
            vec!["maintain", &uri, "reindex", &table],
        ] {
            let ran = run(&arguments, "");
            assert_eq!(ran.code, Some(0), "{}", ran.err);
            let place = if arguments[0] == "maintain" {
                &ran.err
            } else {
                &ran.out
            };
            let what = format!("{} of {function}", arguments[0]);
            // Not the `RAISE` in the source that a profile shows.
            let messages = place
                .split("said ")
                .skip(1)
                .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
            assert_eq!(messages.count(), shown, "{what}");
            let lines: Vec<_> = ran
                .err
                .lines()
                .filter(|line| line.starts_with("Client "))
                .collect();
            match says {
                Some(says) => assert!(lines.len() == 1 && lines[0].starts_with(says), "{what}"),
                None => assert!(lines.is_empty(), "{what}: {lines:?}"),
            }
            assert!(!ran.out.contains("Client "), "{what}: stdout is the report");
            if arguments.contains(&"json") {
                serde_json::from_str::<Value>(&ran.out).expect("still one JSON value");
            }
        }
    }
}

#[test]
fn a_cut_context_keeps_the_innermost_call_and_says_that_it_is_cut() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "context", FLOODS);
    let sql = format!(
        "SET search_path = {}; SELECT deep(60) AS value",
        schema.name
    );
    let status = one_object(&query(&uri, &["--format", "json"], &sql).err);
    let notices = status["notices"].as_array().expect("a list");
    assert_eq!(notices.len(), 60);
    let deepest = notices[59]["context"].as_str().expect("a context");
    assert!(deepest.len() <= 1024, "{}", deepest.len());
    assert!(deepest.starts_with("PL/pgSQL function "), "{deepest}");
    assert!(deepest.ends_with("[notice truncated]"), "{deepest}");
    // A cut context is not a loss that the user is told of.
    assert_eq!(status["notice_report"], Value::Null, "{status}");
}

#[test]
fn server_text_cannot_pass_for_a_line_of_the_client() {
    let Some(uri) = uri_or_skip() else { return };
    let sql = r"DO $$ BEGIN RAISE NOTICE E'one\nERROR: from the message'
        USING DETAIL = E'two\nERROR: from the detail\r\x1b]0;title\x07',
              HINT = E'three\nERROR: from the hint \u202e'; END $$;";
    let text = query(&uri, &[], sql);
    let plain = run(
        &["--plain", "connect", &uri],
        &format!("{}\n\\q\n", sql.replace('\n', " ")),
    );
    for (mode, said) in [("query", &text.err), ("plain", &plain.err)] {
        assert!(said.contains("  Hint: three\n"), "{mode}: {said}");
        for line in said.lines() {
            assert!(!line.trim_start().starts_with("ERROR:"), "{mode}: {line}");
            assert!(
                !line.contains(['\u{1b}', '\u{7}', '\r', '\u{202e}']),
                "{mode}: {line:?}"
            );
        }
    }
}

#[test]
fn two_notices_that_differ_only_in_their_detail_are_both_shown() {
    let Some(uri) = uri_or_skip() else { return };
    let sql = "DO $$ BEGIN RAISE NOTICE 'same' USING DETAIL = 'first'; \
               RAISE NOTICE 'same' USING DETAIL = 'second'; END $$;";
    let text = query(&uri, &[], sql);
    let shown = "NOTICE: same\n  Detail: first\nNOTICE: same\n  Detail: second\n";
    assert!(text.err.contains(shown), "{}", text.err);
}

// ------------------------------------------------------------------ the screen

/// A routine with a notice of three lines, one more notice, and a row.
const ROUTINE: &str = "CREATE FUNCTION f(n int DEFAULT 5) RETURNS int LANGUAGE plpgsql \
    AS $$ BEGIN \
    RAISE NOTICE 'first message' USING DETAIL = E'first \\x1b[31mdetail', HINT = 'first hint'; \
    RAISE WARNING 'last message' USING HINT = 'last hint'; \
    RETURN n * 2; END $$;";

struct Runner {
    runtime: tokio::runtime::Runtime,
    session: Session,
    routine: RoutineSignature,
    model: Model,
}

impl Runner {
    fn open(uri: &str, schema: &Schema) -> Self {
        let target = resolve(
            Some(uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &ignatius::config::Config::default().connection,
        )
        .expect("a target");
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let opened = runtime.block_on(session::connect_reported(&target, Duration::from_secs(90)));
        let session = opened.value.expect("a session");
        let mut routines = runtime
            .block_on(session.discover_routines(Some(&schema.name), Some("f")))
            .expect("the routines");
        let routine = routines.remove(0);

        let mut model = Model::new(100);
        update(
            &mut model,
            Message::Connected(Box::new(session.info().clone())),
        );
        let effects = update(&mut model, Message::Action(Action::RoutineRunner));
        assert!(
            matches!(effects[..], [Effect::LoadRoutines { .. }]),
            "{effects:?}"
        );
        let request = model.routine_runner_request;
        let result = Box::new(Ok(vec![routine.clone()]));
        update(&mut model, Message::RoutinesLoaded { request, result });
        Self {
            runtime,
            session,
            routine,
            model,
        }
    }

    /// Calls the routine on the server and gives the workbench the answer.
    fn call(&mut self) {
        let call = RoutineCall {
            routine: self.routine.clone(),
            options: RoutineExecutionOptions {
                args: BTreeMap::new(),
                rollback_savepoint: true,
                timeout_ms: None,
            },
        };
        let cancellation = StatementCancellation::new();
        let result = Box::new(
            self.runtime
                .block_on(self.session.call_routine(&call, &cancellation)),
        );
        let request = self.model.routine_runner_request;
        update(
            &mut self.model,
            Message::RoutineExecuted { request, result },
        );
    }

    fn profile(&mut self) {
        let result = Box::new(
            self.runtime.block_on(
                self.session
                    .profile_routine(&self.routine, &BTreeMap::new()),
            ),
        );
        let request = self.model.routine_runner_request;
        update(
            &mut self.model,
            Message::RoutineProfiled { request, result },
        );
    }

    fn screen(&mut self, tier: GlyphTier, width: u16, height: u16) -> String {
        let presentation = Presentation::new(
            Theme::new(ThemeChoice::Dark, false),
            Glyphs::new(tier),
            true,
        );
        self.model.presentation = presentation.clone();
        self.model.size = (width, height);
        let keymap = Keymap::default();
        render_to_string(&self.model, &keymap, &presentation, width, height)
    }
}

#[test]
fn the_runner_keeps_the_returned_row_and_counts_what_it_cuts() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "runner", ROUTINE);
    let mut runner = Runner::open(&uri, &schema);
    runner.call();

    // The outcome is a row, a notice of three lines and one of two.
    let parts = [
        "ROW: '10'",
        "[NOTICE 1 of 2] first message",
        "Detail: first \\x1B[31mdetail",
        "Hint: first hint",
        "[WARNING 2 of 2] last message",
        "Hint: last hint",
    ];
    for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
        let tall = runner.screen(tier, 100, 50);
        let at: Vec<_> = parts
            .iter()
            .map(|part| tall.find(part).unwrap_or_else(|| panic!("{part}\n{tall}")))
            .collect();
        assert!(at.is_sorted(), "the row first, then in order\n{tall}");
        assert!(!tall.contains("more lines"), "{tall}");
        assert!(!tall.contains(" Rows "), "{tall}");

        for height in 22..50 {
            let screen = runner.screen(tier, 80, height);
            assert!(screen.contains(parts[0]), "{height} rows\n{screen}");
            assert!(!screen.contains("more lines"), "{height} rows\n{screen}");
            let shown = parts.iter().filter(|part| screen.contains(*part)).count();
            let window = screen.lines().find_map(|line| {
                let rest = line.split_once(" Rows ")?.1;
                let (range, total) = rest.split_once(" of ")?;
                let (start, end) = range.split_once('-')?;
                let start: usize = start.parse().ok()?;
                let end: usize = end.parse().ok()?;
                let total: usize = total.split_whitespace().next()?.parse().ok()?;
                Some((start, end, total))
            });
            let hidden = if let Some((start, end, total)) = window {
                assert_eq!(start, 1, "{height} rows\n{screen}");
                // Outcome lines are the status line plus all `parts` (no rule row).
                assert_eq!(total, parts.len() + 1, "{height} rows\n{screen}");
                assert_eq!(end, shown + 1, "{height} rows\n{screen}");
                total - end
            } else {
                0
            };
            assert_eq!(shown + hidden, parts.len(), "{height} rows\n{screen}");
        }
    }
}

#[test]
fn the_profile_tab_lists_the_notices_of_the_sample_call() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "profile", ROUTINE);
    let mut runner = Runner::open(&uri, &schema);
    runner.profile();
    for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
        let screen = runner.screen(tier, 80, 40);
        for part in [
            "[NOTICE] first message",
            "Detail: first \\x1B[31mdetail",
            "Hint: first hint",
            "[WARNING] last message",
            "Hint: last hint",
        ] {
            assert!(screen.contains(part), "{part}\n{screen}");
        }
    }
}

#[test]
fn a_wide_hint_ends_in_an_ellipsis_and_five_arguments_leave_the_row() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(
        &uri,
        "wide",
        "CREATE FUNCTION f(a int DEFAULT 1, b int DEFAULT 2, c int DEFAULT 3, d int DEFAULT 4, \
         e int DEFAULT 5, g int DEFAULT 6) RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
         RAISE NOTICE 'said' USING HINT = repeat('wide ', 40) || 'END'; RETURN 77; END $$;",
    );
    let mut runner = Runner::open(&uri, &schema);
    runner.call();
    for (tier, mark) in [(GlyphTier::Unicode, "\u{2026}"), (GlyphTier::Ascii, "...")] {
        let small = runner.screen(tier, 80, 24);
        assert!(small.contains("ROW: '77'"), "{small}");
        let tall = runner.screen(tier, 80, 40);
        let hint = tall
            .lines()
            .find(|line| line.contains("Hint: wide"))
            .expect("the hint");
        assert!(hint.contains(mark), "{hint}");
    }
}

#[test]
fn long_notices_do_not_slow_the_profile_tab() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(
        &uri,
        "slow",
        "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $$ BEGIN FOR i IN 1..15 LOOP \
         RAISE NOTICE 'said' USING DETAIL = repeat(chr(27), 65000); END LOOP; RETURN 1; END $$;",
    );
    let mut runner = Runner::open(&uri, &schema);
    runner.profile();
    let start = std::time::Instant::now();
    for _ in 0..10 {
        let screen = runner.screen(GlyphTier::Unicode, 80, 24);
        assert!(screen.contains("[NOTICE] said"), "{screen}");
    }
    // One frame took seconds before. The margin is for a busy machine.
    let took = start.elapsed();
    assert!(took < Duration::from_secs(5), "10 frames took {took:?}");
}

#[test]
fn a_routine_report_in_a_file_holds_the_remarks_too() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "file", ROUTINE);
    let name = format!("{}.f", schema.name);
    let folder = tempfile::tempdir().expect("a folder");
    for command in ["run-routine", "profile-routine"] {
        let file = folder.path().join(command);
        let output = file.to_str().expect("UTF-8");
        let ran = run(&[command, &uri, &name, "--output", output], "");
        assert_eq!(ran.code, Some(0), "{}", ran.err);
        let table = std::fs::read_to_string(&file).expect("the report");
        let shown = "[NOTICE] first message\n  Detail: first \\x1B[31mdetail\n  Hint: first hint\n\
                     [WARNING] last message\n  Hint: last hint\n";
        assert!(table.contains(shown), "{command}\n{table}");

        // A call with a typed value sends it as text, not as a parameter, so
        // its notices stay readable.
        if command == "run-routine" {
            let json = run(&[command, &uri, &name, "-a", "n=6", "-f", "json"], "");
            let report: Value = serde_json::from_str(&json.out).expect("JSON");
            assert_eq!(report["notices"][1]["hint"], "last hint");
            assert_eq!(report["notices"][1]["detail"], Value::Null);
        }
    }
}

/// Text whose characters can have no width, and escapes, which get wider.
const NARROW: &str = "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $$ \
    DECLARE part text; many int; BEGIN \
    FOREACH part IN ARRAY ARRAY[E'\\u0e17\\u0e35\\u0e48 ', E'e\\u0301', \
        E'x\\u0301\\u0301\\u0301\\u0301\\u0301\\u0301\\u0301', E'\\x1b'] LOOP \
      FOREACH many IN ARRAY ARRAY[3, 30, 36, 45, 60, 75, 90, 140, 180, 900] LOOP \
        RAISE NOTICE 'said' USING DETAIL = repeat(part, many) || 'END', HINT = 'after'; \
      END LOOP; \
    END LOOP; RETURN 7; END $$;";

#[test]
fn text_with_accents_is_shown_to_its_end_or_marked_as_cut() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "narrow", NARROW);
    let mut runner = Runner::open(&uri, &schema);
    for tab in ["arguments", "profile"] {
        if tab == "arguments" {
            runner.call();
        } else {
            runner.profile();
        }
        for (tier, mark) in [(GlyphTier::Unicode, "\u{2026}"), (GlyphTier::Ascii, "...")] {
            for width in [80, 100] {
                let screen = runner.screen(tier, width, 400);
                let details: Vec<_> = screen
                    .split("Detail: ")
                    .skip(1)
                    .map(|rest| rest.split("Hint: after").next().expect("its text"))
                    .collect();
                assert_eq!(details.len(), 40, "{tab}\n{screen}");
                let cut = details.iter().filter(|text| text.contains(mark)).count();
                assert!((4..40).contains(&cut), "{tab}: {cut} are cut");
                for detail in details {
                    assert_ne!(
                        detail.contains("END"),
                        detail.contains(mark),
                        "{tab} at {width}: whole or marked\n{detail}"
                    );
                }
            }
        }
    }
}

// -------------------------------------------- a call that fails or loses its result

#[test]
fn a_failed_call_keeps_its_notices_its_exit_code_and_a_clean_stdout() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(
        &uri,
        "fails",
        "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
         FOR i IN 1..300 LOOP RAISE NOTICE 'said %.', i USING HINT = 'the hint'; END LOOP; \
         RAISE EXCEPTION 'it failed'; END $$;",
    );
    let name = format!("{}.f", schema.name);
    let folder = tempfile::tempdir().expect("a folder");
    for command in ["run-routine", "profile-routine"] {
        for format in ["table", "json"] {
            let ran = run(&[command, &uri, &name, "-f", format], "");
            let what = format!("{command} -f {format}\n{}", ran.err);
            // Every notice that was kept, in order, each with its hint.
            let said: String = (1..=256)
                .map(|i| format!("NOTICE: said {i}.\n  Hint: the hint\n"))
                .collect();
            let after = ran.err.strip_prefix(&said).expect(&what);
            assert!(
                after.starts_with("Client omitted 44 observed server notices"),
                "{what}"
            );
            assert!(!after.contains("abandoned"), "{what}");
            if command == "run-routine" {
                assert_eq!(ran.code, Some(7), "{what}");
                assert_eq!(ran.out, "", "{what}");
                assert!(after.contains("\nQuery error: it failed\n"), "{what}");
            } else {
                // The rest of the profile stands, so it is still a success.
                assert_eq!(ran.code, Some(0), "{what}");
                assert!(ran.out.contains("it failed"), "{what}");
                assert!(!ran.out.contains("Hint: the hint"), "{what}");
                if format == "json" {
                    let report: Value = serde_json::from_str(&ran.out).expect("JSON");
                    assert_eq!(report["sample_call_error"]["message"], "it failed");
                }
            }
        }
    }
    let file = folder.path().join("result");
    let output = file.to_str().expect("UTF-8");
    let ran = run(&["run-routine", &uri, &name, "--output", output], "");
    assert_eq!(ran.code, Some(7), "{}", ran.err);
    assert!(!file.exists(), "a failed call leaves no result file");
}

/// `/dev/full` refuses every write, as a full disk does.
#[cfg(target_os = "linux")]
#[test]
fn a_result_is_written_although_the_counts_cannot_be() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(
        &uri,
        "full",
        "CREATE TABLE t (a int); \
         CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql SET search_path FROM CURRENT AS $$ BEGIN \
         INSERT INTO t VALUES (1); FOR i IN 1..300 LOOP RAISE NOTICE 'said %.', i; END LOOP; \
         RETURN 4711; END $$;",
    );
    let name = format!("{}.f", schema.name);
    let to_full = |arguments: &[&str]| {
        let state = tempfile::tempdir().expect("private directories");
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .expect("/dev/full");
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", state.path())
            .env("IGNATIUS_DATA_DIR", state.path().join("data"))
            .args(arguments)
            .stdin(Stdio::null())
            .stderr(full)
            .output()
            .expect("run ignatius");
        String::from_utf8(output.stdout).expect("UTF-8")
    };

    // The call commits, so its result cannot be asked for again.
    let kept = to_full(&["run-routine", &uri, &name, "--rollback=false", "-f", "json"]);
    let result: Value = serde_json::from_str(&kept).expect("the whole result");
    assert_eq!(result["notices"].as_array().map(Vec::len), Some(256));
    assert!(kept.contains("4711"), "{kept}");
    let rows = query(
        &uri,
        &["--format", "csv"],
        &format!("SELECT count(*) AS n FROM {}.t", schema.name),
    );
    assert_eq!(rows.out.replace("\r\n", "\n"), "n\n1\n", "it committed");

    let table = to_full(&["run-routine", &uri, &name]);
    assert!(table.contains("4711\n(1 rows)"), "{table}");
    let profile = to_full(&["profile-routine", &uri, &name, "-f", "json"]);
    let report: Value = serde_json::from_str(&profile).expect("the whole profile");
    assert_eq!(report["notices"].as_array().map(Vec::len), Some(256));
}
