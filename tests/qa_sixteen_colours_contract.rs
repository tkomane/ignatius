//! QA contract: at 16 colours a screen says all that it says without colour.
//!
//! At this depth the client does not know the background, so colour may only be
//! added to words, bold, dim and reverse, never used in their place. The screens
//! here are a result, an error, a question before a write, the palette and what
//! the `Ctrl+K` keys open, in a wide and in an 80x24 terminal.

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
    for (name, model) in screens {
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
