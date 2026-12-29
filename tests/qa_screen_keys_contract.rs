//! QA contract: a narrow terminal shows every key that a wide one shows.
//!
//! The screens are opened by their own `Ctrl+K` keys, and the keys to expect are
//! read from a wide terminal, so a key that is added later is covered as well. The
//! last tests need `IGNATIUS_TEST_PG_URI`. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::message::{Direction, Effect};
use ignatius::app::tree::MetadataPayload;
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::ThemeChoice;
use ignatius::connection::Environment;
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary, SchemaSummary};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::ui::keymap::chord_action;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::process::Command;

const TIERS: [GlyphTier; 2] = [GlyphTier::Unicode, GlyphTier::Ascii];

/// The keys that open a screen with a row of keys. The snippet library, the result
/// profiler and the benchmark need more than a connection.
const SCREENS: &str = "mjtk<(>%^&*)|+!#@_/\"?";

fn connected(tier: GlyphTier) -> Model {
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
    model.presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(tier),
        true,
    );
    type_text(&mut model, "SELECT 1");
    model
}

/// Opens the screen behind `Ctrl+K` and `key`. The import and the data browser ask
/// for a table first.
fn open(tier: GlyphTier, key: char) -> Model {
    let mut model = connected(tier);
    if matches!(key, '<' | '_') {
        select_a_table(&mut model);
    }
    update(
        &mut model,
        Message::Action(chord_action(key).expect("a chord")),
    );
    model
}

fn select_a_table(model: &mut Model) {
    let step =
        |model: &mut Model, direction| update(model, Message::Action(Action::Move(direction)));
    let schema = SchemaSummary {
        name: "public".into(),
        usable: true,
        counts: [(ObjectKind::Table, 1)].into(),
    };
    update(model, Message::SchemasLoaded(Box::new(Ok(vec![schema]))));
    model.focus = Focus::Objects;
    step(model, Direction::Right);
    step(model, Direction::Down);
    let effects = step(model, Direction::Right);
    let [Effect::LoadMetadata { request, path, .. }] = &effects[..] else {
        panic!("expected the tables to load: {effects:?}");
    };
    let table = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "orders".into(),
        readable: true,
        detail: None,
    };
    update(
        model,
        Message::MetadataLoaded {
            request: *request,
            path: path.clone(),
            payload: Box::new(Ok(MetadataPayload::Objects(vec![table]))),
        },
    );
    step(model, Direction::Down);
}

fn type_text(model: &mut Model, text: &str) {
    for character in text.chars() {
        update(model, Message::Action(Action::Insert(character)));
    }
}

fn frame(model: &mut Model, width: u16, height: u16) -> String {
    update(model, Message::Resized(width, height));
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

/// The hints of the screen's own row of keys, such as `[r] Refresh`.
fn hints(frame: &str) -> Vec<String> {
    let mut rows: Vec<&str> = frame.lines().collect();
    rows.pop(); // The workbench has its own keys in the last row.
    let row = rows
        .iter()
        .rev()
        .find(|row| row.contains("[Esc] Close") || row.contains(" Esc Close"))
        .unwrap_or_else(|| panic!("no row of keys\n{frame}"));
    let border = |character: char| "|\u{2502}\u{2503}\u{2551}".contains(character);
    let end = row.find("Esc] Close").or_else(|| row.find("Esc Close"));
    let end = end.expect("found above") + "Esc Close".len();
    let row = &row[..end + usize::from(row.contains("[Esc]"))];
    if row.contains("[Esc]") {
        let first = row.find('[').expect("a key");
        // The label of one hint ends where the bracket of the next begins.
        row[first..]
            .split("  [")
            .enumerate()
            .map(|(index, hint)| {
                if index == 0 {
                    hint.into()
                } else {
                    format!("[{hint}")
                }
            })
            .collect()
    } else {
        // Keycaps: `Enter Jump | r Re-lint`, and the border before the first.
        row.split([' ', '\u{a0}'])
            .collect::<Vec<_>>()
            .join(" ")
            .split(|character| border(character) || character == '\u{b7}')
            .map(|hint| hint.trim().to_owned())
            .filter(|hint| !hint.is_empty())
            .rev()
            .take_while(|hint| hint.contains(' ') && hint.len() < 40)
            .collect()
    }
}

/// From 40 columns, the narrowest terminal that the workbench draws in.
#[test]
fn every_key_of_a_screen_is_whole_at_every_width() {
    let mut missing = Vec::new();
    for tier in TIERS {
        for key in SCREENS.chars() {
            let mut model = open(tier, key);
            let expected = hints(&frame(&mut model, 200, 24));
            assert!(expected.len() >= 4, "{key}: {expected:?}");
            for width in 40..=120 {
                let narrow = frame(&mut model, width, 24);
                let absent: Vec<_> = expected
                    .iter()
                    .filter(|hint| !narrow.contains(hint.as_str()))
                    .collect();
                if !absent.is_empty() {
                    missing.push(format!("{tier:?} Ctrl+K {key} at {width}: {absent:?}"));
                    break;
                }
                assert!(
                    tier != GlyphTier::Ascii || narrow.is_ascii(),
                    "Ctrl+K {key} at {width}\n{narrow}"
                );
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// A row that takes the place of another must not underflow in a tiny terminal.
#[test]
fn every_screen_survives_every_small_terminal() {
    for key in SCREENS.chars() {
        let mut model = open(GlyphTier::Unicode, key);
        for width in (1..=48).chain([80]) {
            for height in 1..=14 {
                frame(&mut model, width, height);
            }
        }
    }
}

/// The export and the save say so in the footer, and the next key clears it.
#[test]
fn an_export_is_confirmed_until_the_next_key() {
    for tier in TIERS {
        let mut model = connected(tier);
        let message = "3 row(s) written to /tmp/orders.csv";
        update(
            &mut model,
            Message::RowsExported(Box::new(Ok(message.into()))),
        );
        let shown = frame(&mut model, 80, 24);
        let footer = shown.lines().last().expect("a footer");
        assert!(footer.contains(message), "{footer}");
        type_text(&mut model, "x");
        assert!(!frame(&mut model, 80, 24).contains("written to"));
    }
}

/// The path comes from the person, but a control character in it must not reach the
/// terminal.
#[test]
fn a_confirmation_escapes_the_path_it_names() {
    let mut model = connected(GlyphTier::Ascii);
    update(
        &mut model,
        Message::RowsExported(Box::new(Ok("1 row(s) written to a\u{1b}[2Jb".into()))),
    );
    let shown = frame(&mut model, 120, 24);
    assert!(!shown.contains('\u{1b}'), "{shown}");
    assert!(shown.contains("written to a"), "{shown}");
}

/// The footer no longer counts the notices that a run returned, and a small terminal
/// shows only the first ones. So the screen itself has to say how many there are.
#[test]
fn a_run_with_more_notices_than_fit_says_how_many_there_are() {
    for tier in TIERS {
        let mut model = connected(tier);
        update(&mut model, Message::Action(Action::MaintenanceOps));
        type_text(&mut model, "2");
        let ops = model.maintenance_ops.as_mut().expect("the screen");
        ops.last_result = Some(ignatius::ops::MaintenanceResult {
            executed_sql: "ANALYZE (VERBOSE);".into(),
            success: true,
            elapsed_ms: 1.0,
            notices: (1..=153)
                .map(|n| format!("analyzing table {n}\nsecond line"))
                .collect(),
            message: "Maintenance completed".into(),
        });
        let shown = frame(&mut model, 80, 24);
        assert!(
            shown.contains("Notice 1 of 153: analyzing table 1 "),
            "{shown}"
        );
        assert!(!shown.contains("analyzing table 153"), "{shown}");
    }
}

/// `/` filters what has the focus and is an ordinary character in the editor.
#[test]
fn slash_in_the_editor_is_still_a_character() {
    let mut model = connected(GlyphTier::Ascii);
    model.focus = Focus::Editor;
    type_text(&mut model, " / 2");
    assert!(frame(&mut model, 100, 24).contains("SELECT 1 / 2"));
    // Without rows there is nothing to filter, and the client says so.
    model.focus = Focus::Results;
    type_text(&mut model, "/");
    let shown = frame(&mut model, 100, 24);
    assert!(shown.contains("before filtering results"), "{shown}");
}

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

fn ignatius(arguments: &[&str]) -> String {
    let state = tempfile::tempdir().expect("a private directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", state.path())
        .env("IGNATIUS_DATA_DIR", state.path().join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in ["PGHOST", "PGPORT", "PGDATABASE", "PGUSER", "PGPASSWORD"] {
        command.env_remove(key);
    }
    let output = command.args(arguments).output().expect("run ignatius");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{arguments:?}: {stderr}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// PostgreSQL already says `SETOF` and `TABLE`, so the signature repeats its words.
#[test]
fn a_signature_says_what_the_server_says_a_routine_returns() {
    let Some(uri) = uri_or_skip() else { return };
    let schema = format!("qa_returns_{}", std::process::id());
    ignatius(&[
        "query",
        &uri,
        "-c",
        &format!(
            "CREATE SCHEMA {schema}; \
             CREATE FUNCTION {schema}.many() RETURNS SETOF text LANGUAGE plpgsql \
                 AS 'BEGIN RETURN NEXT 1; END'; \
             CREATE FUNCTION {schema}.columns() RETURNS TABLE(a int, b text) LANGUAGE plpgsql \
                 AS 'BEGIN RETURN; END'; \
             CREATE FUNCTION {schema}.one() RETURNS int LANGUAGE plpgsql \
                 AS 'BEGIN RETURN 1; END';"
        ),
    ]);
    let result = std::panic::catch_unwind(|| {
        for (routine, returns) in [
            ("many", "SETOF text"),
            ("columns", "TABLE(a integer, b text)"),
            ("one", "integer"),
        ] {
            let name = format!("{schema}.{routine}");
            let shown = ignatius(&["profile-routine", &uri, &name]);
            let expected = format!("{name}() -> {returns}");
            assert!(shown.contains(&expected), "{expected}\n{shown}");
        }
    });
    ignatius(&[
        "query",
        &uri,
        "-c",
        &format!("DROP SCHEMA {schema} CASCADE"),
    ]);
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}
