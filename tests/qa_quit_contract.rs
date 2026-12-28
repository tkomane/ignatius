//! QA contract: quitting while the user's work runs asks once, the box tells the
//! truth on every screen, the next quit always leaves, and the keys that the
//! workbench shows first work in a terminal without the Kitty keyboard protocol.
//!
//! Every state is reached through messages, the way the terminal reaches it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ignatius::app::message::{Effect, MouseButton, MouseKind, MouseModifiers};
use ignatius::app::tree::{Node, NodeKind};
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::schema::KeySpec;
use ignatius::config::{Density, ThemeChoice};
use ignatius::connection::Environment;
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::{Execution, ExecutionStatus, NoticeReport, TransactionState};
use ignatius::query::tx::TxOperation;
use ignatius::routine::{RoutineKind, RoutineSignature};
use ignatius::ui::keymap::CHORDS;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::collections::BTreeMap;
use std::time::Duration;

const PRESS: &str = "Press Ctrl+C to cancel it.";

fn connected(sql: &str) -> Model {
    let mut model = Model::new(100);
    model.keymap_snapshot = Keymap::new().snapshot();
    model.presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        true,
    );
    model.size = (120, 40);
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
    model.editor.set_text(sql);
    model
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn screen_at(model: &Model, width: u16, height: u16) -> String {
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

fn screen(model: &Model) -> String {
    let (width, height) = model.size;
    screen_at(model, width, height)
}

fn asks(model: &Model) -> bool {
    screen(model).contains("is still running.")
}

/// The words inside the box with this title, with single spaces.
fn boxed(shown: &str, title: &str) -> String {
    let rows: Vec<&str> = shown.lines().collect();
    let top = rows
        .iter()
        .position(|row| row.contains(title))
        .unwrap_or_else(|| panic!("no box {title:?}:\n{shown}"));
    let at = rows[top].find(title).expect("the title");
    let from = rows[top][..at].rfind('+').expect("a corner");
    let to = from + 1 + rows[top][from + 1..].find('+').expect("a corner");
    rows[top + 1..]
        .iter()
        .take_while(|row| &row[from..=from] != "+")
        .flat_map(|row| row[from + 1..to].split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

fn running() -> Model {
    let mut model = connected("INSERT INTO t SELECT 1 FROM pg_sleep(8);");
    let effects = press(&mut model, Action::RunBuffer);
    assert!(
        matches!(effects[..], [Effect::Execute { .. }]),
        "{effects:?}"
    );
    model
}

fn benchmark() -> Model {
    let mut model = connected("SELECT 1;");
    let effects = press(&mut model, Action::QueryBench);
    assert!(
        matches!(effects[..], [Effect::RunQueryBench { .. }]),
        "{effects:?}"
    );
    model
}

fn maintenance() -> Model {
    let mut model = connected("");
    press(&mut model, Action::MaintenanceOps);
    let request = model.maintenance_ops_request;
    update(
        &mut model,
        Message::MaintenanceProgressLoaded {
            request,
            result: Box::new(Ok(Vec::new())),
        },
    );
    press(&mut model, Action::Insert('2'));
    press(&mut model, Action::Insert('d'));
    let effects = press(&mut model, Action::Activate);
    assert!(
        matches!(effects[..], [Effect::ExecuteMaintenance { .. }]),
        "{effects:?}"
    );
    model
}

fn routine(rollback: bool) -> Model {
    let mut model = connected("");
    press(&mut model, Action::RoutineRunner);
    let request = model.routine_runner_request;
    let signature = RoutineSignature {
        oid: 0,
        schema: "public".into(),
        name: "close_month".into(),
        identity: "public.close_month()".into(),
        kind: RoutineKind::Procedure,
        language: "plpgsql".into(),
        return_type: None,
        is_set_returning: false,
        params: Vec::new(),
        source: "BEGIN DELETE FROM open_items; END;".into(),
        volatility: "volatile".into(),
        security_definer: false,
    };
    update(
        &mut model,
        Message::RoutinesLoaded {
            request,
            result: Box::new(Ok(vec![signature])),
        },
    );
    if !rollback {
        press(&mut model, Action::Insert('s'));
    }
    let effects = press(&mut model, Action::Activate);
    assert!(
        matches!(effects[..], [Effect::ExecuteRoutine { .. }]),
        "{effects:?}"
    );
    model
}

fn plan() -> Model {
    let mut model = connected("DELETE FROM t;");
    let effects = press(&mut model, Action::ExplainPlan);
    assert!(
        matches!(effects[..], [Effect::Explain { .. }]),
        "{effects:?}"
    );
    model
}

fn browser() -> Model {
    let mut model = connected("");
    model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "orders".into(),
        readable: true,
        detail: None,
    }))];
    let effects = press(&mut model, Action::DataBrowser);
    assert!(
        matches!(effects[..], [Effect::LoadBrowsePage { .. }]),
        "{effects:?}"
    );
    model
}

fn commit() -> Model {
    let mut model = connected("");
    model.tx_control_in_flight = Some(TxOperation::Commit);
    model
}

fn every_work() -> Vec<(&'static str, Model)> {
    vec![
        ("a statement", running()),
        ("a plan", plan()),
        ("a benchmark", benchmark()),
        ("a maintenance command", maintenance()),
        ("a routine", routine(false)),
        ("a routine that rolls back", routine(true)),
        ("a page of the data browser", browser()),
        ("a COMMIT", commit()),
    ]
}

/// What a user can open on top of running work, one key after the other.
fn every_screen() -> Vec<(String, Vec<Action>)> {
    let mut screens = vec![
        ("nothing".to_owned(), Vec::new()),
        ("the key guide".to_owned(), vec![Action::BeginPrefix]),
        ("help".to_owned(), vec![Action::ToggleHelp]),
        (
            "help and the key guide".to_owned(),
            vec![Action::ToggleHelp, Action::BeginPrefix],
        ),
        ("find".to_owned(), vec![Action::FindInBuffer]),
        ("replace".to_owned(), vec![Action::ReplaceInBuffer]),
        ("jump to line".to_owned(), vec![Action::JumpToLine]),
        ("the palette".to_owned(), vec![Action::OpenPalette]),
        (
            "help and the palette".to_owned(),
            vec![Action::ToggleHelp, Action::OpenPalette],
        ),
        ("the setup".to_owned(), vec![Action::OpenSetup]),
        ("completion".to_owned(), vec![Action::Complete]),
    ];
    for (key, _, description) in CHORDS {
        screens.push((
            format!("Ctrl+K {key} ({description})"),
            vec![Action::BeginPrefix, Action::Insert(*key)],
        ));
    }
    screens
}

/// Quit asks and touches nothing, the box fits, `Ctrl+C` cancels exactly where
/// the box says so, Esc changes nothing but the box, and the second quit leaves.
#[test]
fn over_every_screen_quitting_asks_once_and_the_box_is_true() {
    let mut cancelled = 0;
    for (work, base) in every_work() {
        // The focus matters only where no screen of the work takes the keys.
        for focus in [Focus::Editor, Focus::Objects] {
            if focus == Focus::Objects && work != "a statement" {
                continue;
            }
            for (name, keys) in every_screen() {
                let at = format!("{work}, {focus:?}, {name}");
                let mut model = base.clone();
                model.focus = focus;
                for key in keys {
                    press(&mut model, key);
                }
                // A screen may have closed the one whose work was tracked.
                let before = screen(&model);
                let first = press(&mut model, Action::Quit);
                if first == [Effect::Quit] {
                    assert!(
                        work.contains("data browser") || work.contains("rolls back"),
                        "{at}: left without a word"
                    );
                    continue;
                }
                assert!(first.is_empty() && !model.should_quit, "{at}: {first:?}");
                let shown = screen(&model);
                assert!(asks(&model), "{at}\n{shown}");
                assert!(shown.contains("quit again with Ctrl+Q"), "{at}\n{shown}");
                assert!(shown.contains("Esc to stay"), "{at}\n{shown}");

                let mut stays = model.clone();
                assert!(press(&mut stays, Action::Dismiss).is_empty(), "{at}");
                assert_eq!(screen(&stays), before, "{at}: Esc did more than stay");

                let mut cancels = model.clone();
                let effects = press(&mut cancels, Action::Cancel);
                let cancel = effects.iter().any(|effect| {
                    matches!(
                        effect,
                        Effect::Cancel { .. }
                            | Effect::CancelQueryBench
                            | Effect::CancelRoutine
                            | Effect::CancelMaintenance { .. }
                    )
                });
                assert_eq!(cancel, shown.contains(PRESS), "{at}: {effects:?}\n{shown}");
                cancelled += usize::from(cancel);

                assert_eq!(press(&mut model, Action::Quit), [Effect::Quit], "{at}");
                assert!(model.should_quit, "{at}");
            }
        }
    }
    assert!(cancelled > 200, "only {cancelled} cancels were seen");
}

#[test]
fn with_nothing_running_one_quit_leaves_every_screen() {
    for (name, keys) in every_screen() {
        let mut model = connected("");
        for key in keys {
            press(&mut model, key);
        }
        // These two start a read of the user's own.
        if name.contains("browser") || name.contains("Browse") {
            continue;
        }
        assert_eq!(press(&mut model, Action::Quit), [Effect::Quit], "{name}");
    }
    let mut never_connected = Model::new(100);
    assert_eq!(press(&mut never_connected, Action::Quit), [Effect::Quit]);
}

/// A watched query starts by itself. It must not turn each quit into a first one.
#[test]
fn a_watched_query_never_holds_the_second_quit() {
    let finish = |model: &mut Model| {
        let job = model.phase.job().expect("the watched query runs");
        update(
            model,
            Message::ExecutionFinished(Box::new(Execution {
                job,
                statements: Vec::new(),
                elapsed: Duration::ZERO,
                status: ExecutionStatus::Succeeded,
                transaction: TransactionState::Autocommit,
                error: None,
                notice_report: NoticeReport::default(),
            })),
        );
    };
    let watched = || {
        let mut model = connected("SELECT now() \\watch 2");
        press(&mut model, Action::RunBuffer);
        assert!(model.watch.is_some());
        model
    };
    let mut model = watched();
    if model.phase.job().is_none() {
        update(&mut model, Message::WatchTick);
    }
    press(&mut model, Action::Quit);
    assert!(asks(&model));
    finish(&mut model);
    assert!(!asks(&model), "nothing runs any more");
    update(&mut model, Message::WatchTick);
    assert!(model.phase.job().is_some(), "the watch goes on");
    assert!(!asks(&model), "the question comes back by itself");
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);

    // A key in between makes the next quit a first one again.
    let mut model = watched();
    if model.phase.job().is_none() {
        update(&mut model, Message::WatchTick);
    }
    press(&mut model, Action::Quit);
    finish(&mut model);
    press(&mut model, Action::Insert('x'));
    update(&mut model, Message::WatchTick);
    assert!(press(&mut model, Action::Quit).is_empty());
    assert!(asks(&model));
}

fn mouse(kind: MouseKind, column: u16, row: u16) -> Message {
    Message::Mouse {
        kind,
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    }
}

/// The box covers part of the palette. A double click on it must not run the
/// command that is out of sight below.
#[test]
fn the_pointer_reaches_nothing_under_the_question() {
    let mut palette = running();
    press(&mut palette, Action::OpenPalette);
    let mut rows = running();
    rows.focus = Focus::Objects;
    for base in [palette, rows] {
        let before = screen(&base);
        let mut asked = base.clone();
        press(&mut asked, Action::Quit);
        let question = screen(&asked);
        for (column, row) in (0..40).flat_map(|row| [(3, row), (30, row), (60, row), (100, row)]) {
            let mut model = asked.clone();
            for wheel in [MouseKind::ScrollDown, MouseKind::ScrollUp, MouseKind::Moved] {
                update(&mut model, mouse(wheel, column, row));
                assert_eq!(screen(&model), question, "{wheel:?} at {column},{row}");
            }
            let left = MouseKind::Down(MouseButton::Left);
            assert!(update(&mut model, mouse(left, column, row)).is_empty());
            assert_eq!(screen(&model), before, "a click at {column},{row}");
        }
        // A resize is no answer either.
        let mut model = asked.clone();
        update(&mut model, Message::Resized(100, 30));
        assert!(asks(&model));
        assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
    }
}

/// The words that say how to leave are there down to the smallest usable
/// terminal, and below it the second quit still leaves.
#[test]
fn a_small_terminal_shows_how_to_leave_and_never_holds_the_user() {
    let sizes = [
        (80, 24),
        (60, 20),
        (40, 12),
        (40, 8),
        (39, 7),
        (20, 4),
        (1, 1),
    ];
    for (work, base) in every_work() {
        for (index, (width, height)) in sizes.repeat(2).into_iter().enumerate() {
            let density = [Density::Compact, Density::Comfortable][index / sizes.len()];
            let mut model = base.clone();
            model.presentation = model.presentation.with_density(density);
            update(&mut model, Message::Resized(width, height));
            assert!(press(&mut model, Action::Quit).is_empty(), "{work}");
            let shown = screen(&model);
            if width >= 40 {
                let words = boxed(&shown, "Still running");
                for whole in [" is still running.", "quit again with Ctrl+Q."] {
                    let at = format!("{work} at {width}x{height}: {whole}");
                    assert!(words.contains(whole), "{at}\n{words}\n{shown}");
                }
                if height > 8 {
                    assert!(words.contains("server may still finish"), "{work}\n{shown}");
                }
            }
            assert_eq!(press(&mut model, Action::Quit), [Effect::Quit], "{work}");
        }
    }
}

/// However long the reason is, the field and the whole promise are on screen.
#[test]
fn the_password_promise_survives_any_reason() {
    use ignatius::diagnostics::{Diagnostic, DiagnosticKind};

    let long = "the server says a great deal about why it turned this password down, ".repeat(60);
    let reasons = [
        "the server requires a password".to_owned(),
        long.clone(),
        "x".repeat(4000),
        format!("{}\u{65e5}\u{672c}", long.trim()),
    ];
    for reason in reasons {
        for (width, height) in [(60, 20), (80, 24), (120, 40)] {
            for typed in [0, 7, 200] {
                let mut model = Model::new(100);
                model.presentation = connected("").presentation;
                model.size = (width, height);
                let failure = Diagnostic::new(
                    DiagnosticKind::Authentication,
                    reason.clone(),
                    "app@localhost:5432/orders",
                );
                update(&mut model, Message::ConnectionFailed(Box::new(failure)));
                for _ in 0..typed {
                    press(&mut model, Action::Insert('s'));
                }
                let shown = screen(&model);
                let words = boxed(&shown, "Password ");
                for whole in [
                    "It is used for this connection and kept nowhere: not in the configuration \
                     file, not in the history, not on disk.",
                    "Password: ",
                    "app@localhost:5432/orders",
                ] {
                    assert!(words.contains(whole), "{width}x{height}: {whole}\n{shown}");
                }
                assert_eq!(shown.matches('*').count(), typed, "{shown}");
                assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
            }
        }
    }
}

/// The byte sequences of a plain terminal, as the terminal library reads them.
fn as_a_plain_terminal_sends(event: KeyEvent) -> KeyEvent {
    let control = event.modifiers.contains(KeyModifiers::CONTROL);
    match event.code {
        KeyCode::Char('/') if control => KeyEvent::new(KeyCode::Char('7'), KeyModifiers::CONTROL),
        KeyCode::Char(_) if control => KeyEvent::new(event.code, KeyModifiers::CONTROL),
        KeyCode::Enter => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        _ => event,
    }
}

fn typed(label: &str) -> KeyEvent {
    let mut modifiers = KeyModifiers::NONE;
    let mut rest = label;
    for (name, modifier) in [
        ("Ctrl+", KeyModifiers::CONTROL),
        ("Alt+", KeyModifiers::ALT),
        ("Shift+", KeyModifiers::SHIFT),
    ] {
        if let Some(key) = rest.strip_prefix(name) {
            modifiers |= modifier;
            rest = key;
        }
    }
    let code = match rest {
        "Space" => KeyCode::Char(' '),
        "Enter" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "Esc" => KeyCode::Esc,
        "Up" => KeyCode::Up,
        "Down" => KeyCode::Down,
        "Left" => KeyCode::Left,
        "Right" => KeyCode::Right,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "Delete" => KeyCode::Delete,
        "Backspace" => KeyCode::Backspace,
        key if key.len() > 1 => KeyCode::F(key[1..].parse().expect("a function key")),
        key => KeyCode::Char(
            key.chars()
                .next()
                .expect("one character")
                .to_ascii_lowercase(),
        ),
    };
    KeyEvent::new(code, modifiers)
}

/// What a sequence of labels such as `Ctrl+K q` does in a plain terminal.
fn action_of(keymap: &Keymap, shown: &str) -> Option<Action> {
    let mut keys = shown.split(' ');
    let first = keymap.resolve(&as_a_plain_terminal_sends(typed(keys.next()?)))?;
    let Some(second) = keys.next() else {
        return Some(first);
    };
    assert_eq!(first, Action::BeginPrefix, "{shown}");
    let second = if second == "Space" {
        ' '
    } else {
        second.chars().next()?
    };
    CHORDS
        .iter()
        .find(|(key, _, _)| *key == second)
        .map(|(_, action, _)| action.clone())
}

#[test]
fn every_key_that_is_shown_works_in_a_plain_terminal_or_says_what_it_needs() {
    let keymap = Keymap::new();
    let snapshot = keymap.snapshot();
    for (key, name) in keymap.hints() {
        assert!(action_of(&keymap, &key).is_some(), "{key} {name}");
    }
    let mut wrong = Vec::new();
    for binding in &snapshot.bindings {
        let (key, words) = (&binding.key, &binding.description);
        // The one hint for an action, as a footer or a notice shows it.
        let (hint, _) = keymap.contextual_hint(&binding.action).expect("a hint");
        let needs = |words: &str| words.contains("enhanced") || words.contains("Kitty");
        if hint != "Up/Down/Left/Right"
            && action_of(&keymap, &hint).as_ref() != Some(&binding.action)
            && !needs(words)
        {
            wrong.push(format!("hint {hint}: {words}"));
        }
        if action_of(&keymap, key).as_ref() != Some(&binding.action) && !needs(words) {
            wrong.push(format!("help {key}: {words}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The screen itself leads with a key that works.
    let model = connected("select 1");
    let footer = screen(&model).lines().last().expect("a footer").to_owned();
    assert!(footer.contains("Ctrl+K q Format"), "{footer}");
    assert!(!footer.contains("Ctrl+Shift"), "{footer}");
}

#[test]
fn a_users_own_key_is_shown_and_works_in_the_question_and_the_hints() {
    let keys: BTreeMap<String, KeySpec> = serde_json::from_str(
        r#"{"quit": "f10", "cancel": "f8", "dismiss": "f7", "format-buffer": "ctrl+e",
            "toggle-comment": "ctrl+7"}"#,
    )
    .expect("keys");
    let keymap = Keymap::from_config(&keys).expect("a keymap");
    let mut model = running();
    model.keymap_snapshot = keymap.snapshot();
    let draw = |model: &Model| render_to_string(model, &keymap, &model.presentation, 120, 40);
    let footer = draw(&model).lines().last().expect("a footer").to_owned();
    assert!(!footer.contains("Ctrl+K q"), "{footer}");
    press(&mut model, Action::Quit);
    let shown = draw(&model);
    for words in [
        "Press F8 to cancel it.",
        "quit again with F10.",
        "F7 to stay",
    ] {
        assert!(shown.contains(words), "{words}\n{shown}");
    }
    assert_eq!(action_of(&keymap, "Ctrl+E"), Some(Action::FormatBuffer));
    assert_eq!(
        keymap.contextual_hint(&Action::FormatBuffer),
        Some(("Ctrl+E".to_owned(), "Format"))
    );
    // Ctrl+/ and Ctrl+7 are one byte in a plain terminal. A key of the user wins.
    assert_eq!(
        action_of(&keymap, "Ctrl+7"),
        Some(Action::ToggleLineComment)
    );
}
