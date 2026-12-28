//! QA contract: a routine is profiled with the values that were given.
//!
//! The author's tests hold the plain path. These hold what could go wrong beside
//! it: a `NULL` against a text, a value that looks like SQL, the kinds of
//! parameter, a refusal that must send nothing, and a report on the screen that
//! must never stand beside values it was not made with.
//!
//! Set `IGNATIUS_TEST_PG_URI` to run them. Without it they skip.
#![allow(clippy::print_stderr)]

use ignatius::app::message::Effect;
use ignatius::app::{Action, Direction, Message, Model, update};
use ignatius::config::ThemeChoice;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::session::{self, Session};
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use serde_json::Value;
use std::process::{Command, Output};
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

/// Runs the real client with nothing from the machine.
fn run(arguments: &[&str]) -> Output {
    let state = tempfile::tempdir().expect("private directories");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"))
        .args(arguments)
        .output()
        .expect("run ignatius")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("UTF-8")
}

/// Every routine says what it was called with. `f` also takes a number from a
/// sequence, which no rollback gives back, so a call cannot go unnoticed.
const ROUTINES: &str = "CREATE SEQUENCE calls; \
    CREATE FUNCTION f(n int, note text DEFAULT 'usual') RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
      PERFORM nextval('SCHEMA.calls'); \
      RAISE NOTICE 'n=% note=%', n, coalesce(quote_literal(note), 'no value'); RETURN n; END $$; \
    CREATE FUNCTION pick(a int) RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
      RAISE NOTICE 'int %', a; RETURN a; END $$; \
    CREATE FUNCTION pick(a text) RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
      RAISE NOTICE 'text %', a; RETURN 1; END $$; \
    CREATE FUNCTION many(VARIADIC tags text[]) RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
      RAISE NOTICE '% tags: %', cardinality(tags), tags; RETURN 1; END $$; \
    CREATE FUNCTION bare(int, text) RETURNS int LANGUAGE plpgsql AS $$ BEGIN \
      RAISE NOTICE '% and %', $1, $2; RETURN 1; END $$; \
    CREATE PROCEDURE proc(a int, OUT b int, INOUT c int DEFAULT 4) LANGUAGE plpgsql AS $$ BEGIN \
      RAISE NOTICE 'a=% c=%', a, c; b := a; END $$; \
    CREATE FUNCTION trg() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END $$; \
    CREATE TABLE kept (v int); \
    CREATE FUNCTION writes(n int) RETURNS int LANGUAGE sql AS \
      $$ INSERT INTO SCHEMA.kept VALUES (n) RETURNING v $$;";

/// A schema of its own, removed again whether the test passes or not.
struct Schema {
    uri: String,
    name: String,
}

impl Schema {
    fn create(uri: &str, subject: &str) -> Self {
        let name = format!("qa_profile_{subject}_{}", std::process::id());
        let schema = Self {
            uri: uri.to_owned(),
            name,
        };
        let sql = format!(
            "CREATE SCHEMA {0}; SET search_path = {0}; {1}",
            schema.name,
            ROUTINES.replace("SCHEMA", &schema.name)
        );
        let made = run(&["query", uri, "-c", &sql]);
        assert_eq!(made.status.code(), Some(0), "{made:?}");
        schema
    }

    fn profile(&self, routine: &str, values: &[&str]) -> Output {
        let routine = format!("{}.{routine}", self.name);
        let mut arguments = vec!["profile-routine", &self.uri, &routine, "--format", "json"];
        for value in values {
            arguments.extend(["-a", value]);
        }
        run(&arguments)
    }

    /// The report of a profile that ended well.
    fn report(&self, routine: &str, values: &[&str]) -> Value {
        let output = self.profile(routine, values);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        serde_json::from_slice(&output.stdout).expect("JSON")
    }

    fn scalar(&self, expression: &str) -> String {
        let sql = format!("SELECT {expression} AS it");
        let output = run(&["query", &self.uri, "--format", "csv", "-c", &sql]);
        let answer = text(&output.stdout);
        answer.trim().trim_start_matches("it\n").to_owned()
    }

    fn calls(&self) -> String {
        let sequence = format!("(SELECT last_value FROM {}.calls)", self.name);
        self.scalar(&sequence)
    }
}

impl Drop for Schema {
    fn drop(&mut self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name);
        run(&["query", &self.uri, "-c", &sql]);
    }
}

fn said(report: &Value) -> &str {
    assert!(report["sample_call_error"].is_null(), "{report:#}");
    report["notices"][0]["message"].as_str().expect("a notice")
}

// ---------------------------------------------------------------- the command

#[test]
fn a_value_reaches_the_routine_exactly_and_null_unset_and_empty_stay_apart() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "exact");
    for (values, expected) in [
        (&["n=5"][..], "n=5 note='usual'"),
        (&["n=5", "note=NULL"], "n=5 note=no value"),
        (&["n=5", "note='null'"], "n=5 note='null'"),
        (&["n=5", "note="], "n=5 note=''"),
        (&["n=5", "note='  kept  '"], "n=5 note='  kept  '"),
        (&["007", "$2=a=b"], "n=7 note='a=b'"),
        (&["note=first", "$1=8"], "n=8 note='first'"),
        (&["n=null", "note=x"], "n=<NULL> note='x'"),
        (
            &["n=1", "note=x'::text); DROP SCHEMA public; --"],
            "n=1 note='x''::text); DROP SCHEMA public; --'",
        ),
        (
            &["n=1", "note=a\\b\u{1b}[31m\n\u{202e}\u{6f22}"],
            "n=1 note=E'a\\\\b\u{1b}[31m\n\u{202e}\u{6f22}'",
        ),
    ] {
        let report = schema.report("f", values);
        assert_eq!(said(&report), expected, "{values:?}");
        assert_eq!(report["rolled_back"], true);
    }

    // The table is for a terminal, so nothing in a value may act on it.
    let routine = format!("{}.f", schema.name);
    let hostile = "note=a\u{1b}[31m\u{202e}\r\n=== forged ===";
    let table = run(&["profile-routine", &uri, &routine, "-a", "1", "-a", hostile]);
    let table = text(&table.stdout);
    assert!(table.contains("a\\x1B[31m"), "{table}");
    assert!(
        !table.contains(['\u{1b}', '\u{202e}', '\r']) && !table.contains("\n=== forged"),
        "{table:?}"
    );
}

#[test]
fn each_kind_of_parameter_takes_its_value() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "kinds");
    for (routine, values, expected) in [
        ("pick(integer)", &["7"][..], "int 7"),
        ("pick(text)", &["7"], "text 7"),
        ("many", &["tags={a,\"b c\"}"], "2 tags: {a,\"b c\"}"),
        ("bare", &["arg1=3", "arg2=x"], "3 and x"),
        ("bare", &["3", "x"], "3 and x"),
        ("proc", &["7"], "a=7 c=4"),
        ("proc", &["7", "9"], "a=7 c=9"),
        ("proc", &["a=7", "c=9"], "a=7 c=9"),
    ] {
        let report = schema.report(routine, values);
        assert_eq!(said(&report), expected, "{routine} {values:?}");
    }
}

#[test]
fn a_refused_argument_ends_with_two_and_calls_nothing() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "refused");
    schema.report("f", &["1"]);
    let before = schema.calls();
    for (routine, values, reason) in [
        ("f", &["N=1"][..], "n differs only in upper and lower case"),
        ("f", &["1", "x", "y"], "no input parameter at position 3"),
        ("f", &["n=1", "$1=private"], "parameter n is given twice"),
        ("f", &["n=private", "n=private"], "n is given twice"),
        ("proc", &["a=1", "b=2"], "b is an output"),
        ("trg", &["private"], "no input parameter at position 1"),
        ("pick", &["7"], "2 routines match"),
    ] {
        let refused = schema.profile(routine, values);
        assert_eq!(refused.status.code(), Some(2), "{routine} {values:?}");
        assert!(refused.stdout.is_empty(), "no report: {refused:?}");
        let error = text(&refused.stderr);
        assert!(error.contains(reason), "{error}");
        assert!(
            !error.contains("private"),
            "the value is not named: {error}"
        );
    }
    assert_eq!(schema.calls(), before, "a refusal reached the routine");
}

/// No server is needed to see that one name was given twice.
#[test]
fn a_repeated_argument_is_refused_before_a_connection_is_tried() {
    let nowhere = "postgres://nobody@127.0.0.1:1/none";
    let refused = run(&["profile-routine", nowhere, "f", "-a", "1", "-a", "$1=2"]);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    let error = text(&refused.stderr);
    assert!(error.contains("position 1 is given twice"), "{error}");
    assert!(error.contains("ignatius profile-routine"), "{error}");
}

#[test]
fn a_routine_that_writes_is_sampled_with_the_value_and_keeps_nothing() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "writes");
    let report = schema.report("writes", &["n=41"]);
    assert!(report["elapsed_ms"].is_number(), "{report:#}");
    let sql = report["invocation_sql"].as_str().expect("the call");
    assert!(sql.contains("('41'::integer)"), "{sql}");
    let rows = format!("(SELECT count(*) FROM {}.kept)", schema.name);
    assert_eq!(schema.scalar(&rows), "0");
}

// ------------------------------------------------------------------ the screen

struct Runner {
    runtime: tokio::runtime::Runtime,
    session: Session,
    model: Model,
}

impl Runner {
    fn open(uri: &str, schema: &Schema, routine: &str) -> Self {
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
        let routines = runtime
            .block_on(session.discover_routines(Some(&schema.name), Some(routine)))
            .expect("the routines");

        let mut model = Model::new(100);
        let connected = Message::Connected(Box::new(session.info().clone()));
        update(&mut model, connected);
        update(&mut model, Message::Action(Action::RoutineRunner));
        let request = model.routine_runner_request;
        let result = Box::new(Ok(routines));
        update(&mut model, Message::RoutinesLoaded { request, result });
        Self {
            runtime,
            session,
            model,
        }
    }

    fn act(&mut self, action: Action) -> Vec<Effect> {
        update(&mut self.model, Message::Action(action))
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.chars() {
            let effects = self.act(Action::Insert(key));
            assert!(effects.is_empty(), "{key} caused {effects:?}");
        }
    }

    fn type_value(&mut self, value: &str) {
        self.keys("2v");
        self.keys(value);
        assert!(self.act(Action::Activate).is_empty());
    }

    /// Presses `p` and gives back what the workbench would send.
    fn press_profile(&mut self) -> Effect {
        let mut effects = self.act(Action::Insert('p'));
        assert_eq!(effects.len(), 1, "{effects:?}");
        effects.remove(0)
    }

    /// Does what the effect says on the server, and hands over the answer.
    fn answer(&mut self, effect: Effect) {
        let Effect::ProfileRoutine {
            request,
            routine,
            args,
        } = effect
        else {
            panic!("a profile, got {effect:?}")
        };
        let work = self.session.profile_routine(&routine, &args);
        let result = Box::new(self.runtime.block_on(work));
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

    fn has_report(&self) -> bool {
        let runner = self.model.routine_runner.as_ref().expect("the runner");
        runner.last_profile.is_some()
    }

    /// The call the report holds, and the one the screen writes, are the same.
    fn assert_the_shown_call_was_made(&mut self) {
        let runner = self.model.routine_runner.as_ref().expect("the runner");
        let made = runner.last_profile.as_ref().expect("a report");
        let made = made.invocation_sql.clone().expect("a call");
        let screen = self.screen(GlyphTier::Unicode, 200, 50);
        let shown = screen
            .lines()
            .find_map(|line| line.split_once("Sample call: ")?.1.split_once(';'))
            .unwrap_or_else(|| panic!("{screen}"))
            .0;
        assert!(made.contains(shown), "{shown}\n{made}");
    }
}

#[test]
fn p_calls_the_routine_with_what_was_typed_and_shows_that_call() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "typed");
    let mut runner = Runner::open(&uri, &schema, "f");

    // The letters of the value are keys of the screen, and must not act on it.
    runner.type_value("5");
    runner.act(Action::Move(Direction::Down));
    runner.type_value("it's a prune; NULL");
    let effect = runner.press_profile();
    runner.answer(effect);
    let screen = runner.screen(GlyphTier::Unicode, 200, 50);
    assert!(
        screen.contains("[NOTICE] n=5 note='it''s a prune; NULL'"),
        "{screen}"
    );
    assert!(screen.contains("('5'::integer, 'it''s a prune; NULL'::text)"));

    // `n` is NULL and `u` is the default again, and each empties the report.
    for (key, expected) in [('n', "n=5 note=no value"), ('u', "n=5 note='usual'")] {
        runner.keys("2");
        runner.keys(&key.to_string());
        assert!(!runner.has_report(), "{key} left the old report");
        let effect = runner.press_profile();
        runner.answer(effect);
        let screen = runner.screen(GlyphTier::Unicode, 200, 50);
        assert!(screen.contains(expected), "{expected}\n{screen}");
        runner.assert_the_shown_call_was_made();
    }

    // Unset, already the default, changes nothing. Nor does a value given up.
    runner.keys("2uv");
    runner.keys("other");
    runner.act(Action::Dismiss);
    assert!(runner.has_report());
}

#[test]
fn a_report_never_stands_beside_values_it_was_not_made_with() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "held");
    let mut runner = Runner::open(&uri, &schema, "f");
    runner.type_value("5");
    let first = runner.press_profile();

    // While it runs no value can change, and a second request is not sent.
    runner.keys("2nuv");
    let state = runner.model.routine_runner.as_ref().expect("the runner");
    assert!(state.arg_input.is_none(), "no value can be typed now");
    assert_eq!(state.args.len(), 1);
    assert!(runner.act(Action::Insert('p')).is_empty());
    let screen = runner.screen(GlyphTier::Unicode, 80, 24);
    assert!(screen.contains("still running"), "{screen}");
    runner.answer(first);
    runner.assert_the_shown_call_was_made();

    // One that is closed and opened again has no values, and takes no late answer.
    runner.type_value("6");
    let late = runner.press_profile();
    runner.act(Action::Dismiss);
    runner.act(Action::RoutineRunner);
    runner.answer(late);
    assert!(!runner.has_report());
}

#[test]
fn another_overload_does_not_inherit_the_values() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "overload");
    let mut runner = Runner::open(&uri, &schema, "pick");
    runner.type_value("5");
    let effect = runner.press_profile();
    runner.answer(effect);
    runner.keys("1");
    runner.act(Action::Move(Direction::Down));
    assert!(!runner.has_report());
    let effect = runner.press_profile();
    let Effect::ProfileRoutine { args, .. } = &effect else {
        panic!("{effect:?}")
    };
    assert!(args.is_empty(), "{args:?}");
    runner.answer(effect);
    runner.assert_the_shown_call_was_made();
}

/// A long value is cut with a mark, and leaves the reason of a failure on a
/// small screen. What the terminal would act on is written out.
#[test]
fn a_long_or_hostile_value_leaves_the_outcome_on_a_small_screen() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = Schema::create(&uri, "small");
    let mut runner = Runner::open(&uri, &schema, "f");
    runner.type_value("five");
    runner.act(Action::Move(Direction::Down));
    runner.type_value(&"a long value \u{6f22} ".repeat(400));
    let effect = runner.press_profile();
    runner.answer(effect);
    for (tier, mark) in [(GlyphTier::Unicode, "\u{2026}"), (GlyphTier::Ascii, "...")] {
        let screen = runner.screen(tier, 80, 24);
        for part in ["Sample call: ", mark, "Sample call failed: ", "22P02"] {
            assert!(screen.contains(part), "{part}\n{screen}");
        }
    }

    runner.type_value("\u{1b}[31m\u{202e}\n");
    for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
        let effect = runner.press_profile();
        runner.answer(effect);
        let screen = runner.screen(tier, 80, 24);
        assert!(screen.contains("Sample call: "), "{screen}");
        assert!(!screen.contains(['\u{1b}', '\u{202e}']), "{screen:?}");
    }
}
