//! QA contract: at 16 colours a screen says all that it says without colour, and
//! with more colours no text is left in the terminal's own colour.
//!
//! At 16 colours the client does not know the background, so colour may only be
//! added to words, bold, dim and reverse, never used in their place. From 256
//! colours on it paints every background itself, so it must colour every text too:
//! the terminal's own colour can be the same as the painted background.
//!
//! The screens here are a result, an error, the questions, the prompts, the palette
//! and what the `Ctrl+K` keys open, in a wide and in an 80x24 terminal.

use ignatius::app::palette::Purpose;
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::ThemeChoice;
use ignatius::connection::Environment;
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::value::Cell;
use ignatius::ui::keymap::chord_action;
use ignatius::ui::theme::ColorDepth;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use std::time::Duration;

const THEMES: [ThemeChoice; 7] = [
    ThemeChoice::Dark,
    ThemeChoice::Light,
    ThemeChoice::HighContrast,
    ThemeChoice::FieldIndustrial,
    ThemeChoice::Material,
    ThemeChoice::Atelier,
    ThemeChoice::Paper,
];

fn connected() -> Model {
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
        environment: Environment::Production,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };
    update(&mut model, Message::Connected(Box::new(info)));
    model
        .editor
        .set_text("SELECT 'word', 42, \"Name\" FROM t WHERE a = $1 -- why");
    model
}

fn with_result(error: Option<Diagnostic>) -> Model {
    let mut set = ResultSet::new(vec!["nothing".into(), "word".into()], 10);
    for word in ["[null]", "", "NULL"] {
        assert!(set.push(vec![Cell::Null, Cell::Text(word.into())]));
    }
    let mut model = connected();
    let failed = error.is_some();
    model.error = error.clone();
    model.last_execution = Some(Execution {
        notice_report: NoticeReport::default(),
        job: JobId(1),
        statements: (!failed)
            .then(|| StatementResult {
                result_set: Some(set),
                rows_affected: Some(3),
                elapsed: Duration::from_millis(1),
                notices: Vec::new(),
            })
            .into_iter()
            .collect(),
        status: if failed {
            ExecutionStatus::Failed
        } else {
            ExecutionStatus::Succeeded
        },
        elapsed: Duration::from_millis(1),
        error,
        transaction: TransactionState::Autocommit,
    });
    model
}

/// The screens, each with a name for a failure.
fn screens() -> Vec<(String, Model)> {
    let mut screens = vec![
        ("result".to_owned(), with_result(None)),
        (
            "error".to_owned(),
            with_result(Some(Diagnostic::new(
                DiagnosticKind::Query,
                "no such table",
                "running",
            ))),
        ),
    ];
    for focus in [Focus::Objects, Focus::Results] {
        let mut model = with_result(None);
        model.focus = focus;
        screens.push((format!("{focus:?}"), model));
    }
    let mut question = connected();
    question.editor.set_text("DELETE FROM customers");
    update(&mut question, Message::Action(Action::RunStatement));
    assert!(question.pending_run.is_some());
    screens.push(("question".into(), question));
    let mut palette = with_result(None);
    update(&mut palette, Message::Action(Action::OpenPalette));
    // Not a theme: its preview is drawn in another way without colour.
    for character in "run the".chars() {
        update(&mut palette, Message::Action(Action::Insert(character)));
    }
    assert!(palette.palette.is_some());
    screens.push(("palette".into(), palette));
    let mut guide = with_result(None);
    guide.prefix_pending = true;
    screens.push(("guide".into(), guide));
    for letter in ('!'..='~').filter(|letter| *letter != 'q') {
        let Some(action) = chord_action(letter) else {
            continue;
        };
        let mut model = with_result(None);
        update(&mut model, Message::Action(action));
        screens.push((format!("Ctrl+K {letter}"), model));
    }
    screens
}

/// The questions, the prompts, the first screen and the reports with an answer.
fn more_screens() -> Vec<(String, Model)> {
    let failure = |kind| Box::new(Diagnostic::new(kind, "it said no", "app@localhost"));
    let mut screens = vec![("not connected".to_owned(), Model::new(100))];
    for kind in [DiagnosticKind::Authentication, DiagnosticKind::Connection] {
        let mut model = Model::new(100);
        update(&mut model, Message::ConnectionFailed(failure(kind)));
        assert_eq!(
            model.password_prompt.is_some(),
            kind == DiagnosticKind::Authentication
        );
        screens.push((format!("{kind:?}"), model));
    }
    let mut running = connected();
    running.editor.set_text("SELECT pg_sleep(8)");
    update(&mut running, Message::Action(Action::RunStatement));
    assert!(running.phase.job().is_some());
    for (name, action) in [
        ("running", None),
        ("help", Some(Action::ToggleHelp)),
        ("find", Some(Action::FindInBuffer)),
        ("replace", Some(Action::ReplaceInBuffer)),
        ("line", Some(Action::JumpToLine)),
        ("setup", Some(Action::OpenSetup)),
        ("completion", Some(Action::Complete)),
    ] {
        let mut model = running.clone();
        if let Some(action) = action {
            update(&mut model, Message::Action(action));
        }
        screens.push((name.to_owned(), model.clone()));
        update(&mut model, Message::Action(Action::Quit));
        assert!(!model.should_quit, "{name}: the question comes first");
        screens.push((format!("{name}, then quit"), model));
    }
    let mut parameter = connected();
    parameter.editor.set_text("SELECT :id");
    update(&mut parameter, Message::Action(Action::RunStatement));
    assert!(parameter.parameter_prompt.is_some());
    screens.push(("parameter".into(), parameter));
    let mut replace = connected();
    update(&mut replace, Message::Action(Action::OpenPalette));
    replace.palette.as_mut().expect("a palette").purpose = Purpose::ConfirmSavedReplacement;
    screens.push(("replace a file".into(), replace));

    macro_rules! reports {
        ($($open:ident $answer:ident $request:ident),* $(,)?) => {$(
            for ok in [true, false] {
                let mut model = connected();
                update(&mut model, Message::Action(Action::$open));
                let request = model.$request;
                let result = if ok {
                    Ok(Default::default())
                } else {
                    Err(*failure(DiagnosticKind::Query))
                };
                let result = Box::new(result);
                update(&mut model, Message::$answer { request, result });
                for tab in '1'..='6' {
                    update(&mut model, Message::Action(Action::Insert(tab)));
                    let name = format!("{} {tab}, {ok}", stringify!($open));
                    screens.push((name, model.clone()));
                }
            }
        )*};
    }
    reports! {
        SchemaDiagram SchemaDiagramLoaded schema_diagram_request,
        ServerActivity ServerActivityLoaded server_activity_request,
        SecurityAudit SecurityAuditLoaded security_audit_request,
        SchemaDiff SchemaDiffLoaded schema_diff_request,
        RoutineRunner RoutinesLoaded routine_runner_request,
        MaintenanceOps MaintenanceProgressLoaded maintenance_ops_request,
        IndexAdvisor IndexAdvisorLoaded index_advisor_request,
        WalObservability WalObservabilityLoaded wal_observability_request,
        ConnectionPool ConnectionPoolLoaded connection_pool_request,
        DataMasking DataMaskingLoaded data_masking_request,
        DataSync DataSyncLoaded data_sync_request,
        SyntheticSeed SyntheticSeedLoaded synthetic_seed_request,
        LogicalReplication LogicalReplicationLoaded logical_replication_request,
        ClusterConfig ClusterConfigLoaded cluster_config_request,
    }
    screens
}

fn draw(model: &Model, theme: Theme, size: (u16, u16)) -> Buffer {
    let mut model = model.clone();
    model.size = size;
    model.presentation = Presentation::new(theme, Glyphs::new(GlyphTier::Unicode), true);
    let area = Rect::new(0, 0, size.0, size.1);
    let mut buf = Buffer::empty(area);
    ignatius::ui::layout::render(&model, &Keymap::new(), area, &mut buf);
    buf
}

#[test]
fn sixteen_colours_add_to_what_a_screen_without_colour_says_and_replace_nothing() {
    let screens = screens();
    assert!(screens.len() > 30, "only {} screens", screens.len());
    for (name, model) in screens.into_iter().chain(more_screens()) {
        for size in [(120, 36), (80, 24)] {
            let sixteen = |choice| {
                draw(
                    &model,
                    Theme::new(choice, true).with_depth(ColorDepth::Basic16),
                    size,
                )
            };
            let plain = draw(&model, Theme::new(ThemeChoice::Dark, false), size);
            let drawn = sixteen(ThemeChoice::Dark);
            for (position, (cell, without)) in drawn.content.iter().zip(&plain.content).enumerate()
            {
                let (x, y) = drawn.pos_of(position);
                let place = format!("{name} {size:?}: {:?} at {x},{y}", cell.symbol());
                assert_eq!(cell.symbol(), without.symbol(), "{place}");
                assert_eq!(cell.bg, Color::Reset, "{place}");
                assert!(
                    matches!(cell.fg, Color::Reset | Color::Indexed(9 | 12)),
                    "{place} is {:?}",
                    cell.fg
                );
                assert!(
                    cell.modifier.contains(without.modifier),
                    "{place} is {:?} and without colour {:?}",
                    cell.modifier,
                    without.modifier
                );
                if cell.fg != Color::Reset && !cell.symbol().trim().is_empty() {
                    assert!(
                        cell.modifier
                            .intersects(Modifier::BOLD | Modifier::REVERSED),
                        "{place} has a colour and no other sign"
                    );
                }
            }
            for choice in THEMES {
                assert_eq!(sixteen(choice).content, drawn.content, "{name} {choice:?}");
            }
        }
    }
}

/// Three lines of the question that quitting asks had no colour of their own, so a
/// light terminal drew them black on the dark box.
#[test]
fn where_the_client_paints_the_background_it_colours_every_text() {
    let mut faults = std::collections::BTreeSet::new();
    let mut questions = 0;
    for (name, model) in screens().into_iter().chain(more_screens()) {
        for size in [(120, 36), (80, 24), (40, 8), (30, 6)] {
            for choice in THEMES {
                for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
                    let theme = Theme::new(choice, true).with_depth(depth);
                    let buf = draw(&model, theme, size);
                    for line in buf.content.chunks(usize::from(size.0)) {
                        let text = |of: &dyn Fn(&ratatui::buffer::Cell) -> bool| -> String {
                            let cells = line.iter().filter(|cell| of(cell));
                            cells.map(|cell| cell.symbol()).collect()
                        };
                        questions += usize::from(text(&|_| true).contains("is still running."));
                        // A reversed or underlined blank shows its text colour too.
                        let bare = text(&|cell| {
                            cell.bg == Color::Reset
                                || cell.fg == Color::Reset
                                    && (cell.symbol() != " "
                                        || cell
                                            .modifier
                                            .intersects(Modifier::REVERSED | Modifier::UNDERLINED))
                        });
                        if !bare.is_empty() {
                            faults.insert(format!("{name} {size:?} {choice:?} {depth:?}: {bare}"));
                        }
                    }
                }
            }
        }
    }
    let faults: Vec<_> = faults.into_iter().collect();
    assert!(
        faults.is_empty(),
        "{} faults:\n{}",
        faults.len(),
        faults.join("\n")
    );
    // Over seven screens, in three sizes, seven themes and two depths.
    assert!(questions >= 7 * 3 * 7 * 2, "only {questions} questions");
}

/// The states that a person has to tell apart are words or marks on the screen.
#[test]
fn an_error_a_null_the_selection_and_production_are_told_without_colour() {
    let text = |model: &Model| -> Vec<String> {
        let theme = Theme::new(ThemeChoice::Light, true).with_depth(ColorDepth::Basic16);
        draw(model, theme, (120, 36))
            .content
            .chunks(120)
            .map(|line| line.iter().map(|cell| cell.symbol()).collect())
            .collect()
    };
    let result = with_result(None);
    let error = with_result(Some(Diagnostic::new(
        DiagnosticKind::Query,
        "no such table",
        "running",
    )));
    for model in [&result, &error] {
        assert!(text(model)[0].contains("[PROD]"));
    }
    assert!(text(&result).iter().any(|line| line.contains("Completed")));
    assert!(
        !text(&result)
            .iter()
            .any(|line| line.contains("no such table"))
    );
    for words in ["✗ Query error", "no such table"] {
        assert!(text(&error).iter().any(|line| line.contains(words)));
    }
    assert!(text(&result).iter().any(|line| line.contains("1 [null]")));

    let mut focused = result;
    focused.focus = Focus::Results;
    focused.selected_row = 1;
    let theme = Theme::new(ThemeChoice::Light, true).with_depth(ColorDepth::Basic16);
    let buf = draw(&focused, theme, (120, 36));
    let marked: Vec<usize> = buf
        .content
        .chunks(120)
        .enumerate()
        .filter(|(_, line)| {
            line.iter()
                .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
                .count()
                > 40
        })
        .map(|(y, _)| y)
        .collect();
    assert_eq!(marked.len(), 1, "one row is selected: {marked:?}");
    assert!(text(&focused)[marked[0]].contains("2 [null]"));
}
