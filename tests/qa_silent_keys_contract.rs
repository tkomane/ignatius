//! QA contract: a key of the workbench that does nothing says why, the reason is
//! true, and the `Ctrl+K` guide counts its keys and scrolls to each of them.
//!
//! Every state is reached through messages, the way the terminal reaches it.

use ignatius::app::message::{Direction, Effect, PlanExecution};
use ignatius::app::model::{QueryPhase, WatchState};
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::schema::KeySpec;
use ignatius::config::{Density, ThemeChoice};
use ignatius::connection::Environment;
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::metadata::{ObjectKind, UpdateRelation};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::plan::PlanDocument;
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::tx::TxOperation;
use ignatius::query::value::Cell;
use ignatius::ui::keymap::CHORDS;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::collections::BTreeMap;
use std::time::Duration;

const TIERS: [GlyphTier; 2] = [GlyphTier::Unicode, GlyphTier::Ascii];
const FOCUSES: [Focus; 3] = [Focus::Editor, Focus::Objects, Focus::Results];

fn presentation(tier: GlyphTier) -> Presentation {
    Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(tier),
        true,
    )
}

fn connected(sql: &str) -> Model {
    let mut model = Model::new(100);
    model.presentation = presentation(GlyphTier::Ascii);
    model.size = (80, 24);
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
    for character in sql.chars() {
        update(&mut model, Message::Action(Action::Insert(character)));
    }
    model
}

/// Runs the buffer and answers it.
fn finish(model: &mut Model, status: ExecutionStatus, transaction: TransactionState) {
    let effects = update(model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = &effects[..] else {
        panic!("expected the buffer to run: {effects:?}");
    };
    let failed = status == ExecutionStatus::Failed;
    let mut set = ResultSet::new(vec!["value".into()], 100);
    set.rows.push(vec![Cell::Text("7".into())]);
    set.rows_seen = 1;
    let statement = StatementResult {
        result_set: Some(set),
        rows_affected: None,
        elapsed: Duration::ZERO,
        notices: Vec::new(),
    };
    let error = Diagnostic::new(DiagnosticKind::Query, "column does not exist", "running");
    let execution = Execution {
        job: *job,
        statements: if failed { Vec::new() } else { vec![statement] },
        status,
        elapsed: Duration::ZERO,
        error: failed.then_some(error),
        transaction,
        notice_report: NoticeReport::default(),
    };
    update(model, Message::ExecutionFinished(Box::new(execution)));
}

fn with_rows() -> Model {
    let mut model = connected("SELECT 1;");
    finish(
        &mut model,
        ExecutionStatus::Succeeded,
        TransactionState::Autocommit,
    );
    model
}

/// An `UPDATE`, a `CREATE` or a `SET`: it worked, and it returned no rows.
fn with_a_command_that_returned_no_rows() -> Model {
    let mut model = connected("UPDATE t SET a = 1;");
    let effects = update(&mut model, Message::Action(Action::RunStatement));
    let [Effect::Execute { job, .. }] = &effects[..] else {
        panic!("expected the statement to run: {effects:?}");
    };
    let statement = StatementResult {
        result_set: None,
        rows_affected: Some(3),
        elapsed: Duration::ZERO,
        notices: Vec::new(),
    };
    let execution = Execution {
        job: *job,
        statements: vec![statement],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::ZERO,
        error: None,
        transaction: TransactionState::Autocommit,
        notice_report: NoticeReport::default(),
    };
    update(&mut model, Message::ExecutionFinished(Box::new(execution)));
    model
}

fn with_expanded_rows() -> Model {
    let mut model = with_rows();
    update(&mut model, Message::Action(Action::ToggleExpandedRow));
    assert!(model.expanded_row);
    model
}

fn with_plan() -> Model {
    let mut model = with_rows();
    update(&mut model, Message::Action(Action::ExplainPlan));
    let job = model.plan.job().expect("a plan was asked for");
    let json = r#"[{"Plan":{"Node Type":"Result","Startup Cost":0.0,"Total Cost":0.01,"Plan Rows":1,"Plan Width":4}}]"#;
    let plan = PlanExecution {
        job,
        analyzed: false,
        elapsed: Duration::ZERO,
        transaction: TransactionState::Autocommit,
        result: Ok(PlanDocument::parse(json, false).expect("a plan")),
        connection_lost: false,
        notice_report: NoticeReport::default(),
    };
    update(&mut model, Message::PlanFinished(Box::new(plan)));
    model
}

fn states() -> Vec<(&'static str, Model)> {
    let mut disconnected = Model::new(100);
    disconnected.presentation = presentation(GlyphTier::Ascii);
    disconnected.size = (80, 24);
    let mut failed_query = connected("SELECT nope;");
    finish(
        &mut failed_query,
        ExecutionStatus::Failed,
        TransactionState::Autocommit,
    );
    let mut failed_transaction = with_rows();
    failed_transaction.transaction = TransactionState::Failed;
    let mut error_over_rows = with_rows();
    error_over_rows.editor.set_text(r"\watch 0");
    update(&mut error_over_rows, Message::Action(Action::RunBuffer));
    assert!(error_over_rows.error.is_some());
    error_over_rows.editor.set_text("SELECT 1;");
    let mut filtered = with_rows();
    filtered.result_filter = "no such value".into();
    let mut running = with_rows();
    running.phase = QueryPhase::Running {
        job: JobId(99),
        statements: 1,
    };
    let mut plan_loading = with_rows();
    update(&mut plan_loading, Message::Action(Action::ExplainPlan));
    let mut committing = with_rows();
    committing.tx_control_in_flight = Some(TxOperation::Commit);
    vec![
        ("disconnected", disconnected),
        ("empty editor", connected("")),
        ("rows", with_rows()),
        ("expanded rows", with_expanded_rows()),
        (
            "a command without rows",
            with_a_command_that_returned_no_rows(),
        ),
        ("a query plan", with_plan()),
        ("a plan is loading", plan_loading),
        ("a failed query", failed_query),
        ("a failed transaction over rows", failed_transaction),
        ("an error over rows", error_over_rows),
        ("a filter that matches nothing", filtered),
        ("a query runs", running),
        ("a COMMIT runs", committing),
    ]
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn chord(model: &mut Model, key: char) -> Vec<Effect> {
    press(model, Action::BeginPrefix);
    press(model, Action::Insert(key))
}

fn screen(model: &Model) -> String {
    let (width, height) = model.size;
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

/// Collects each key that sent nothing and left the screen as it was.
fn silent(keys: &[(String, Vec<Action>)]) -> Vec<String> {
    let mut silent = Vec::new();
    for (name, state) in states() {
        for focus in FOCUSES {
            let mut state = state.clone();
            state.focus = focus;
            let before = screen(&state);
            for (key, actions) in keys {
                let mut model = state.clone();
                let sent = actions
                    .iter()
                    .map(|action| press(&mut model, action.clone()).len())
                    .sum::<usize>();
                if sent == 0 && screen(&model) == before {
                    silent.push(format!("{name}, {focus:?}: {key}"));
                }
            }
        }
    }
    silent
}

#[test]
fn every_key_after_the_prefix_does_something_or_says_why() {
    let keys: Vec<_> = CHORDS
        .iter()
        .map(|(key, action, _)| {
            (
                format!("Ctrl+K {key} ({action:?})"),
                vec![Action::BeginPrefix, Action::Insert(*key)],
            )
        })
        .collect();
    let silent = silent(&keys);
    assert!(silent.is_empty(), "say nothing:\n{}", silent.join("\n"));
}

#[test]
fn every_key_that_runs_sql_does_something_or_says_why() {
    let keys: Vec<_> = [
        Action::RunBuffer,
        Action::RunStatement,
        Action::RefreshResult,
    ]
    .into_iter()
    .map(|action| (format!("{action:?}"), vec![action]))
    .collect();
    let silent = silent(&keys);
    assert!(silent.is_empty(), "say nothing:\n{}", silent.join("\n"));
}

/// The palette can send COMMIT while the editor holds SQL. Until the server answers,
/// the reason that nothing runs is that COMMIT, not a missing statement.
#[test]
fn a_run_during_transaction_control_does_not_deny_the_sql_in_the_editor() {
    for action in [Action::RunBuffer, Action::RunStatement] {
        let mut model = connected("SELECT 1;");
        model.tx_control_in_flight = Some(TxOperation::Commit);
        assert!(press(&mut model, action.clone()).is_empty());
        let shown = screen(&model);
        assert!(!shown.contains("no SQL statement"), "{action:?}\n{shown}");
        assert!(shown.to_lowercase().contains("wait"), "{action:?}\n{shown}");
    }
}

/// `Ctrl+K :` says that no loop runs. The directive for the same thing must too.
#[test]
fn stopping_a_watch_that_does_not_run_says_so() {
    let mut model = connected(r"\watch stop");
    let before = screen(&model);
    press(&mut model, Action::RunBuffer);
    assert_ne!(screen(&model), before, "{before}");
}

#[test]
fn the_four_reported_keys_name_what_they_need_until_the_next_key() {
    for (key, reason) in [
        ('d', "Select an object in the tree first."),
        ('y', "Select an object in the tree first."),
        ('n', "Add a named profile to config.toml first."),
        (':', r"No psql \watch loop is running."),
    ] {
        let mut model = connected("SELECT 1;");
        assert!(chord(&mut model, key).is_empty());
        let shown = screen(&model);
        let footer = shown.lines().last().expect("a footer");
        assert!(footer.contains(reason), "Ctrl+K {key}: {footer}");
        press(&mut model, Action::Insert(' '));
        assert!(!screen(&model).contains(reason), "Ctrl+K {key}");
    }
}

/// A key that worked must not leave the words of a refusal behind.
#[test]
fn a_key_that_worked_does_not_claim_that_it_did_not() {
    let mut watching = with_rows();
    watching.watch = Some(WatchState {
        sql: "SELECT 1;".into(),
        interval_secs: 2,
        iteration: 3,
    });
    chord(&mut watching, ':');
    assert!(watching.watch.is_none());
    assert!(!screen(&watching).contains("loop is running"));

    for key in ['}', '{', '\\', '-'] {
        let mut model = connected("SELECT 1;");
        chord(&mut model, '=');
        assert_eq!(model.buffers.count(), 2);
        chord(&mut model, key);
        assert!(
            !screen(&model).contains("Only the active"),
            "Ctrl+K {key}\n{}",
            screen(&model)
        );
    }

    for action in [Action::RunBuffer, Action::RunStatement] {
        let mut model = connected("SELECT 1;");
        assert_eq!(press(&mut model, action).len(), 1);
        assert!(!screen(&model).contains("no SQL statement"));
    }
}

/// Reads `Rows 3-24 of 59` from the border of the guide.
fn counted(shown: &str) -> Option<(usize, usize, usize)> {
    let (_, rest) = shown.split_once("Rows ")?;
    let mut numbers = rest
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().expect("digits"));
    Some((numbers.next()?, numbers.next()?, numbers.next()?))
}

/// The count is right and no key is out of reach, with the default keys and with a
/// file that takes two of them out of the guide.
#[test]
fn the_guide_counts_and_reaches_every_key_at_every_size() {
    let taken: BTreeMap<String, KeySpec> =
        serde_json::from_str(r#"{"complete": "space", "open-palette": "p"}"#).expect("keys");
    let configured = Keymap::from_config(&taken).expect("a keymap");
    assert_eq!(configured.snapshot().chords.len(), CHORDS.len() - 2);
    for keymap in [Keymap::new(), configured] {
        let chords = keymap.snapshot().chords;
        let shows = |shown: &str| {
            let named = |text: &str| shown.contains(&text.chars().take(9).collect::<String>());
            chords.iter().all(|chord| named(&chord.description))
        };
        for tier in TIERS {
            for density in [Density::Compact, Density::Comfortable] {
                for (width, height) in [
                    (40, 8),
                    (42, 12),
                    (80, 24),
                    (89, 40),
                    (90, 24),
                    (100, 32),
                    (113, 20),
                    (114, 20),
                    (120, 24),
                    (80, 60),
                    (80, 61),
                    (200, 70),
                ] {
                    let at = format!("{width}x{height} {tier:?} {density:?}");
                    let mut model = connected("SELECT 1;");
                    model.keymap_snapshot = keymap.snapshot();
                    model.presentation = presentation(tier).with_density(density);
                    model.size = (width, height);
                    let draw = |model: &Model| {
                        render_to_string(model, &keymap, &model.presentation, width, height)
                    };
                    press(&mut model, Action::BeginPrefix);
                    let mut shown = draw(&model);
                    let Some((first, mut last, total)) = counted(&shown) else {
                        assert!(shows(&shown), "{at}: keys are missing\n{shown}");
                        continue;
                    };
                    assert_eq!(first, 1, "{at}");
                    let mut all = shown.clone();
                    while last < total {
                        press(&mut model, Action::MovePage(Direction::Down));
                        shown = draw(&model);
                        let (from, to, of) = counted(&shown).expect("still counted");
                        assert!(
                            from <= last + 1 && to > last && of == total,
                            "{at}\n{shown}"
                        );
                        last = to;
                        all.push_str(&shown);
                    }
                    assert!(shows(&all), "{at}: out of reach");
                    press(&mut model, Action::MoveLineStart);
                    assert_eq!(counted(&draw(&model)).map(|rows| rows.0), Some(1), "{at}");
                    // A key that is scrolled away still works.
                    press(&mut model, Action::MoveLineEnd);
                    press(&mut model, Action::Insert('='));
                    assert_eq!(model.buffers.count(), 2, "{at}");
                }
            }
        }
    }
}

/// A second key that replaced or left the open screen worked. It must not be told to
/// close the screen that it has just opened.
#[test]
fn a_key_that_left_the_open_screen_does_not_ask_to_close_it() {
    let bare = |model: &Model| {
        let mut model = model.clone();
        model.buffer_notice = None;
        screen(&model)
    };
    let mut wrong = Vec::new();
    // Help, the value inspector, the filter and the completion menu.
    for owner in ['h', 'i', 'f', ' '] {
        for focus in FOCUSES {
            let mut open = with_rows();
            open.focus = focus;
            chord(&mut open, owner);
            let before = bare(&open);
            for (key, action, _) in CHORDS {
                let mut model = open.clone();
                chord(&mut model, *key);
                if screen(&model).contains("Close the open screen first") && bare(&model) != before
                {
                    wrong.push(format!(
                        "{focus:?}: Ctrl+K {owner}, Ctrl+K {key} ({action:?})"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "it did work:\n{}", wrong.join("\n"));
}

/// `Esc` does not close a plan that still loads, and a `ROLLBACK` that runs is not
/// waiting to be run.
#[test]
fn a_grid_key_names_a_reason_that_the_user_can_act_on() {
    let mut loading = with_rows();
    update(&mut loading, Message::Action(Action::ExplainPlan));
    press(&mut loading, Action::Dismiss);
    assert!(loading.plan.is_visible(), "Esc leaves a loading plan");
    let mut rolling_back = with_rows();
    rolling_back.transaction = TransactionState::Failed;
    rolling_back.tx_control_in_flight = Some(TxOperation::Rollback);
    for (state, wrong) in [
        (loading, "Close the query plan first"),
        (rolling_back, "Run ROLLBACK first"),
    ] {
        for key in ['c', 'g', '[', ']', 'x'] {
            let mut model = state.clone();
            model.focus = Focus::Results;
            chord(&mut model, key);
            let shown = screen(&model);
            assert!(!shown.contains(wrong), "Ctrl+K {key}\n{shown}");
        }
    }
}

/// In a zoomed or a narrow workbench the Results pane can be out of sight.
#[test]
fn a_result_key_is_not_silent_when_the_pane_is_out_of_sight() {
    let mut silent = Vec::new();
    for (size, zoomed) in [((80, 24), true), ((60, 20), false)] {
        for key in ['c', 'g', '[', ']', 'x'] {
            let mut model = with_rows();
            model.size = size;
            model.splits.zoomed = zoomed;
            model.focus = Focus::Editor;
            let before = screen(&model);
            if chord(&mut model, key).is_empty() && screen(&model) == before {
                silent.push(format!("{size:?}, zoomed {zoomed}: Ctrl+K {key}"));
            }
        }
    }
    assert!(silent.is_empty(), "say nothing:\n{}", silent.join("\n"));
}

#[test]
fn an_expanded_directive_says_what_it_did_when_nothing_moves() {
    let mut model = with_rows();
    model.editor.set_text(r"\x off");
    let before = screen(&model);
    press(&mut model, Action::RunBuffer);
    assert_ne!(screen(&model), before, "{before}");
}

/// Whatever the key before it did, and whatever that key left on screen, the next key
/// after `Ctrl+K` gets a word of its own. The footer has other messages to show, and a
/// reason that is stored behind one of them is not said.
#[test]
fn a_reason_is_drawn_whatever_the_key_before_it_left_behind() {
    let mut hidden = Vec::new();
    let mut error_over_rows = with_rows();
    error_over_rows.editor.set_text(r"\watch 0");
    press(&mut error_over_rows, Action::RunBuffer);
    let starts = [
        ("rows", Focus::Results, with_rows()),
        ("rows", Focus::Editor, with_rows()),
        ("an error over rows", Focus::Results, error_over_rows),
    ];
    for ((name, focus, start), (first, first_action, _)) in starts
        .iter()
        .flat_map(|start| CHORDS.iter().map(move |chord| (start, chord)))
    {
        let mut open = start.clone();
        open.focus = *focus;
        chord(&mut open, *first);
        let before = screen(&open);
        for (key, action, _) in CHORDS {
            let mut model = open.clone();
            press(&mut model, Action::BeginPrefix);
            // A question or a palette takes the keys as its own text, and the same key
            // twice has the same answer.
            if !model.prefix_pending || key == first {
                continue;
            }
            let sent = press(&mut model, Action::Insert(*key));
            // The same words twice in a row are still on screen.
            let same_words =
                model.buffer_notice.is_some() && model.buffer_notice == open.buffer_notice;
            if sent.is_empty() && screen(&model) == before && !same_words {
                hidden.push(format!(
                    "{name}, {focus:?}: Ctrl+K {first} ({first_action:?}), Ctrl+K {key} ({action:?})"
                ));
            }
        }
    }
    assert!(hidden.is_empty(), "say nothing:\n{}", hidden.join("\n"));
}

/// The four reported keys, after a buffer was formatted or a paste came while the guide was open.
#[test]
fn the_reported_keys_answer_after_a_format_and_after_a_paste() {
    let formatted = |sql: &str| {
        let mut model = connected(sql);
        chord(&mut model, 'q');
        model
    };
    let mut ignored_paste = connected("SELECT 1;");
    press(&mut ignored_paste, Action::BeginPrefix);
    update(&mut ignored_paste, Message::Pasted("SELECT 2;".into()));
    press(&mut ignored_paste, Action::Dismiss);
    assert!(ignored_paste.paste_notice.is_some());
    let mut silent = Vec::new();
    for (name, state) in [
        (
            "SQL that was formatted",
            formatted("select 1 as a, 2 as b;"),
        ),
        ("SQL that was formatted already", formatted("SELECT 1;")),
        ("nothing to format", formatted("")),
        ("a paste that was ignored", ignored_paste),
    ] {
        for (key, reason) in [
            ('d', "Select an object in the tree first."),
            ('y', "Select an object in the tree first."),
            ('n', "Add a named profile to config.toml first."),
            (':', r"No psql \watch loop is running."),
        ] {
            let mut model = state.clone();
            chord(&mut model, key);
            let shown = screen(&model);
            if !shown.contains(reason) {
                let footer = shown.lines().last().expect("a footer").to_owned();
                silent.push(format!("{name}: Ctrl+K {key}: {footer}"));
            }
        }
    }
    assert!(silent.is_empty(), "no reason:\n{}", silent.join("\n"));
}

/// Copying reads the retained value, and an error or a failed transaction over the grid
/// does not stop it. When copying is off, that is the reason, and not the transaction.
/// Typing and running `ROLLBACK` would replace the rows that the user wants to copy.
#[test]
fn a_copy_that_is_switched_off_does_not_ask_for_a_rollback() {
    for (name, mut state) in states() {
        let wrong = match name {
            "a failed transaction over rows" => "Run ROLLBACK first",
            "an error over rows" => "Close the error first",
            _ => continue,
        };
        state.focus = Focus::Results;
        let mut on = state.clone();
        on.clipboard_osc52 = true;
        chord(&mut on, 'c');
        assert!(
            on.pending_copy.is_some(),
            "{name}: copying needs no such step"
        );

        state.clipboard_osc52 = false;
        chord(&mut state, 'c');
        let shown = screen(&state);
        assert!(!shown.contains(wrong), "{name}\n{shown}");
    }
}

/// A grid command that is refused because the grid is out of sight changes nothing that
/// would show up later.
#[test]
fn a_refused_grid_key_does_not_change_the_grid_unseen() {
    for (name, state) in states() {
        if ![
            "a query plan",
            "an error over rows",
            "a failed transaction over rows",
        ]
        .contains(&name)
        {
            continue;
        }
        for action in [
            Action::SortResultColumn,
            Action::HideResultColumn,
            Action::WidenColumn,
            Action::ToggleColumnStats,
            Action::ToggleExpandedRow,
        ] {
            let mut model = state.clone();
            model.focus = Focus::Results;
            assert!(press(&mut model, action.clone()).is_empty());
            assert_eq!(model.expanded_row, state.expanded_row, "{name}: {action:?}");
            assert_eq!(
                format!("{:?}", model.result_grid),
                format!("{:?}", state.result_grid),
                "{name}: {action:?}"
            );
            assert!(model.buffer_notice.is_some(), "{name}: {action:?}");
        }
    }
}

/// Only the switch stands in the way when the notice says so: with copying on, the same
/// key in the same place opens the question.
#[test]
fn a_copy_names_the_switch_only_when_the_switch_is_the_reason() {
    for (name, state) in states() {
        for focus in FOCUSES {
            let mut off = state.clone();
            off.focus = focus;
            let mut on = off.clone();
            on.clipboard_osc52 = true;
            chord(&mut off, 'c');
            chord(&mut on, 'c');
            let shown = screen(&off);
            assert_eq!(
                shown.contains("Copy is off"),
                on.pending_copy.is_some(),
                "{name}, {focus:?}\n{shown}"
            );
        }
    }
}

/// The answer to a confirmed copy comes after the key, and an error, a failed
/// transaction or expanded rows can stand where it is normally drawn. A copy that is
/// not acknowledged looks like a copy that was not made.
#[test]
fn a_confirmed_copy_is_answered_where_the_user_can_see_it() {
    let mut asked = Vec::new();
    for (name, mut open) in states() {
        open.focus = Focus::Results;
        open.clipboard_osc52 = true;
        chord(&mut open, 'c');
        let Some(pending) = &open.pending_copy else {
            continue;
        };
        let (bytes, characters) = (pending.bytes, pending.characters);
        let mut stale = open.clone();
        asked.push(name);

        let effects = press(&mut open, Action::Activate);
        assert!(
            matches!(effects[..], [Effect::CopyValue { .. }]),
            "{name}: {effects:?}"
        );
        update(&mut open, Message::ClipboardSent { bytes, characters });
        let shown = screen(&open);
        assert_eq!(shown.matches("Sent 1 bytes").count(), 1, "{name}\n{shown}");

        // Another result took the place of the one that the question was about.
        stale.pending_copy.as_mut().expect("a question").result_job = JobId(999);
        assert!(press(&mut stale, Action::Activate).is_empty(), "{name}");
        let shown = screen(&stale);
        let refused = shown.matches("The selected result changed").count();
        assert_eq!(refused, 1, "{name}\n{shown}");
    }
    for name in [
        "rows",
        "expanded rows",
        "a failed transaction over rows",
        "an error over rows",
    ] {
        assert!(asked.contains(&name), "{name}: no copy was offered");
    }
}

/// `Ctrl+K u` asks PostgreSQL about the table first, so a refusal comes after the key.
/// It has to reach the screen, and "Checking" must not stand there when the check is over.
#[test]
fn a_refused_cell_update_is_said_when_the_check_is_over() {
    let mut wrong = Vec::new();
    let mut checked = Vec::new();
    for (name, mut model) in states() {
        model.focus = Focus::Results;
        model.last_sql = Some("SELECT value FROM report;".into());
        let effects = chord(&mut model, 'u');
        let [Effect::LoadUpdateTarget { request, .. }] = effects[..] else {
            continue;
        };
        checked.push(name);
        let view = UpdateRelation {
            schema: "public".into(),
            relation: "report".into(),
            kind: ObjectKind::View,
            readable: true,
            writable: true,
            columns: Vec::new(),
        };
        let answer = Message::UpdateTargetLoaded {
            request,
            result: Box::new(Ok(view)),
            transaction: None,
        };
        update(&mut model, answer);
        let shown = screen(&model);
        if !shown.contains("Cell updates are supported") || shown.contains("Checking read-only") {
            let footer = shown.lines().last().expect("a footer");
            wrong.push(format!("{name}: {footer}"));
        }
    }
    for name in ["rows", "expanded rows"] {
        assert!(checked.contains(&name), "{name}: nothing was checked");
    }
    assert!(wrong.is_empty(), "no refusal:\n{}", wrong.join("\n"));
}

/// The keys that ask for the table first really have nothing to show beside expanded
/// rows, and leave the table as it was.
#[test]
fn a_key_that_asks_for_the_table_could_not_be_seen_beside_expanded_rows() {
    let reason = "Show the rows as a table first.";
    for action in [
        Action::NarrowColumn,
        Action::WidenColumn,
        Action::ToggleFreezeFirstColumn,
        Action::ToggleColumnStats,
    ] {
        // The same change made while the table was there, and then expanded.
        let mut changed = with_rows();
        press(&mut changed, action.clone());
        assert_ne!(
            format!("{:?}", changed.result_grid),
            format!("{:?}", with_rows().result_grid),
            "{action:?} changes a table"
        );
        press(&mut changed, Action::ToggleExpandedRow);
        let expanded = with_expanded_rows();
        assert_eq!(screen(&changed), screen(&expanded), "{action:?}");

        let mut refused = expanded.clone();
        press(&mut refused, action.clone());
        assert!(screen(&refused).contains(reason), "{action:?}");
        assert_eq!(
            format!("{:?}", refused.result_grid),
            format!("{:?}", expanded.result_grid),
            "{action:?}"
        );
    }
    for action in [Action::SortResultColumn, Action::HideResultColumn] {
        let mut model = with_expanded_rows();
        model.focus = Focus::Results;
        press(&mut model, action.clone());
        assert!(!screen(&model).contains(reason), "{action:?}");
    }
}

/// A refused paste means that text the user believes is in the editor is not there. It
/// replaces an older reason, and only a newer answer to the user takes its place.
#[test]
fn a_refused_paste_is_said_and_stays_until_there_is_a_newer_answer() {
    let refusal = "Paste refused";
    for earlier in ['d', 'q'] {
        let mut model = connected("SELECT 1;");
        chord(&mut model, earlier);
        update(&mut model, Message::Pasted("x".repeat((1 << 20) + 1)));
        assert!(screen(&model).contains(refusal), "after Ctrl+K {earlier}");
        // A key that says nothing does not take the words away.
        press(&mut model, Action::FocusNext);
        assert!(screen(&model).contains(refusal), "after Ctrl+K {earlier}");
        chord(&mut model, 'd');
        let shown = screen(&model);
        assert!(shown.contains("Select an object"), "{shown}");
        assert!(!shown.contains(refusal), "{shown}");
    }
}

/// The size keys move the border of the sidebar or of the editor, also while Results has
/// the focus. The words at the limit name a pane, and have to be true of that one.
#[test]
fn a_size_key_at_its_limit_tells_the_truth_about_the_pane_it_names() {
    let extent = |shown: &str, pane: &str| {
        let row = shown.lines().position(|line| line.contains(" Results "));
        let column = shown.lines().find_map(|line| line.find(" Editor "));
        match pane {
            "sidebar" => column.expect("an editor"),
            "editor" => row.expect("results"),
            // Also "this pane", which was Results here and shrank as it "grew".
            other => panic!("{other:?} is not a pane that these keys move"),
        }
    };
    for focus in FOCUSES {
        let at_limit = |action: Action| {
            let mut model = with_rows();
            model.focus = focus;
            for _ in 0..40 {
                press(&mut model, action.clone());
            }
            let shown = screen(&model);
            let footer = shown.lines().last().expect("a footer").to_owned();
            let (before, size) = footer.split_once(" is as ").expect("a limit in the footer");
            let pane = before.split_whitespace().last().expect("a pane").to_owned();
            let size = size.split_whitespace().next().expect("a size").to_owned();
            (shown, pane, size)
        };
        let (grown, pane, large) = at_limit(Action::GrowPane);
        let (shrunk, same_pane, small) = at_limit(Action::ShrinkPane);
        assert_eq!(pane, same_pane, "{focus:?}");
        assert_eq!((&*large, &*small), ("large", "small"), "{focus:?}");
        assert!(
            extent(&grown, &pane) > extent(&shrunk, &pane),
            "{focus:?}: {pane}\n{grown}\n{shrunk}"
        );
    }
}

/// `Ctrl+K u` asks for one step, and that step has to be the one that is still open. It
/// asked for the focus on Results also when Results had it and there was no row. A plan
/// that loads is a query that runs.
#[test]
fn a_cell_update_asks_for_a_step_that_is_still_open() {
    let mut wrong = Vec::new();
    let mut asked = Vec::new();
    for (name, state) in states() {
        for focus in FOCUSES {
            let mut model = state.clone();
            model.focus = focus;
            chord(&mut model, 'u');
            let shown = screen(&model);
            let rows = state.visible_result().is_some();
            let plan = state.plan.is_visible();
            for (words, open) in [
                ("Focus Results on a", focus != Focus::Results && rows),
                ("Run a query that returns rows before", !rows),
                (
                    "Close the query plan before",
                    plan && !state.plan.is_loading(),
                ),
                ("Wait for the current query before", state.phase.is_busy()),
            ] {
                if shown.contains(words) {
                    asked.push(words);
                    if !open {
                        wrong.push(format!("{name}, {focus:?}: {words}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "nothing to do:\n{}", wrong.join("\n"));
    asked.sort_unstable();
    asked.dedup();
    assert_eq!(
        asked.len(),
        4,
        "each step is asked for somewhere: {asked:?}"
    );
}

/// The palette can give the same copy command twice. Every key takes the words out of the
/// footer, so the second command has to say them again.
#[test]
fn a_repeated_copy_command_is_answered_again() {
    for action in [
        Action::CopyStatementSql,
        Action::ObjectCopyQualifiedName,
        Action::CopyPlanSummary,
        Action::CopyPlanTree,
        Action::CopyValue,
        Action::CopyRowAsJson,
    ] {
        let mut model = with_plan();
        model.focus = Focus::Editor;
        let quiet = screen(&model);
        press(&mut model, action.clone());
        let first = screen(&model);
        assert_ne!(first, quiet, "{action:?}");
        press(&mut model, action.clone());
        assert_eq!(screen(&model), first, "{action:?}");
    }
}
