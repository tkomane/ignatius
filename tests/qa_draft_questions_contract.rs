//! QA contract: no tab and no quit takes SQL away that is nowhere else, unless the
//! question about it was the last thing that the user answered. And the other way round:
//! where nothing would be lost, nobody is asked.
//!
//! A walk through the editor keeps its own books on what every tab opened, saved and ran,
//! and compares them with what the workbench does.

use ignatius::app::message::{Direction, Effect};
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::history::{Entry, Outcome, Recorded};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::queries::{Library, SavedQueryRevision, SavedQueryWrite};
use ignatius::ui::Keymap;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const DROP_ONE: &str = "1 draft is not saved. Close again to drop it.";

fn workbench() -> Model {
    let mut model = Model::new(100);
    model.keymap_snapshot = Keymap::new().snapshot();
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
    model.focus = Focus::Editor;
    model
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn paste(model: &mut Model, sql: &str) {
    model.focus = Focus::Editor;
    update(model, Message::Pasted(sql.into()));
}

fn chord(model: &mut Model, key: char) {
    press(model, Action::BeginPrefix);
    press(model, Action::Insert(key));
}

/// Runs a command by typing part of its name in the palette.
fn from_palette(model: &mut Model, name: &str) {
    press(model, Action::OpenPalette);
    for letter in name.chars() {
        press(model, Action::Insert(letter));
    }
    press(model, Action::Activate);
}

/// The tabs with the text in them now.
fn tabs(model: &Model) -> HashMap<u64, String> {
    let open = model.buffers.active_buffer().id;
    model
        .buffers
        .buffers
        .iter()
        .map(|tab| {
            let editor = if tab.id == open {
                &model.editor
            } else {
                &tab.editor
            };
            (tab.id, editor.text().to_owned())
        })
        .collect()
}

/// What of each tab is also somewhere else.
#[derive(Default)]
struct Books {
    kept: HashMap<u64, HashSet<String>>,
    ran: HashSet<String>,
}

impl Books {
    fn would_lose(&self, tab: u64, text: &str) -> bool {
        !text.trim().is_empty()
            && !self.ran.contains(text.trim())
            && !self.kept.get(&tab).is_some_and(|kept| kept.contains(text))
    }

    fn drafts(&self, model: &Model) -> usize {
        tabs(model)
            .iter()
            .filter(|(tab, text)| self.would_lose(**tab, text))
            .count()
    }
}

/// Answers a save as the runtime does, with a real file.
fn save(model: &mut Model, library: &Library, name: &str) -> bool {
    press(model, Action::SaveQuery);
    if model.name_prompt.is_none() {
        return false;
    }
    update(model, Message::Pasted(name.into()));
    let effects = press(model, Action::Activate);
    let Some(Effect::SaveQuery {
        name,
        sql,
        source,
        request,
        ..
    }) = effects.into_iter().next()
    else {
        press(model, Action::Dismiss);
        return false;
    };
    let path = library.save(&name, &sql).expect("write the file");
    let listed = library.list().expect("read the folder");
    let version = listed.iter().find(|saved| saved.path == path);
    let version = version.and_then(|saved| saved.version).expect("its bytes");
    let written = SavedQueryWrite::Saved {
        revision: SavedQueryRevision { path, version },
        recovery: None,
    };
    let answer = Message::QuerySaved {
        name,
        source,
        request,
        result: Box::new(Ok(written)),
    };
    assert!(update(model, answer).is_empty());
    true
}

fn ran(model: &mut Model, sql: &str) {
    let entry = Entry::now(
        "app@localhost",
        "orders",
        "local",
        sql,
        Outcome::Succeeded,
        Duration::ZERO,
    );
    update(
        model,
        Message::HistoryRecorded {
            entry: Box::new(Some(entry)),
            recorded: Recorded::Written,
        },
    );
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

#[test]
fn no_order_of_steps_drops_a_draft_unasked_or_asks_about_nothing() {
    let actions = [
        Action::Insert('a'),
        Action::Insert('b'),
        Action::Backspace,
        Action::Backspace,
        Action::Undo,
        Action::Undo,
        Action::Undo,
        Action::Redo,
        Action::DeleteLine,
        Action::ToggleLineComment,
        Action::Move(Direction::Left),
        Action::Dismiss,
        Action::NewEditorBuffer,
        Action::DuplicateEditorBuffer,
        Action::NextEditorBuffer,
        Action::PrevEditorBuffer,
        Action::TogglePinEditorBuffer,
        Action::CloseEditorBuffer,
        Action::CloseEditorBuffer,
        Action::CloseEditorBuffer,
        Action::CloseOtherEditorBuffers,
        Action::CloseOtherEditorBuffers,
    ];
    let folder = tempfile::tempdir().expect("a folder");
    let library = Library::new(folder.path());
    let (mut asked, mut closed, mut dropped, mut quits) = (0, 0, 0, 0);
    for seed in 1..=60 {
        let mut walk = Walk(seed);
        let mut model = workbench();
        let mut books = Books::default();
        for (tab, text) in tabs(&model) {
            books.kept.entry(tab).or_default().insert(text);
        }
        // The close command whose question is the last thing on screen.
        let mut question: Option<Action> = None;
        for at in 0..300 {
            let before = tabs(&model);
            let open = model.buffers.active_buffer().id;
            let step = walk.next(actions.len() + 3);
            let name = format!("seed {seed}, step {at}: {:?}", actions.get(step));
            model.focus = Focus::Editor;
            let Some(action) = actions.get(step).cloned() else {
                let text = model.editor.text().to_owned();
                // An answer of the server is nothing that the user did.
                if step - actions.len() != 1 {
                    question = None;
                }
                match step - actions.len() {
                    0 => {
                        if save(&mut model, &library, &format!("q{seed}_{at}")) {
                            books.kept.insert(open, HashSet::from([text]));
                        }
                    }
                    1 if !text.trim().is_empty() && text.trim().lines().count() == 1 => {
                        ran(&mut model, text.trim());
                        books.ran.insert(text.trim().to_owned());
                    }
                    2 => {
                        // Loading replaces the tab and is not typing.
                        model.editor.set_text(format!("SELECT {at}"));
                        let text = model.editor.text().to_owned();
                        books.kept.insert(open, HashSet::from([text]));
                    }
                    _ => {}
                }
                continue;
            };
            let copied_draft = books.would_lose(open, &before[&open]);
            press(&mut model, action.clone());
            let after = tabs(&model);
            let closing = matches!(
                action,
                Action::CloseEditorBuffer | Action::CloseOtherEditorBuffers
            );
            for (tab, text) in after.iter().filter(|(tab, _)| !before.contains_key(tab)) {
                // A new tab starts from its text. A copy of a draft is a draft.
                let kept = books.kept.entry(*tab).or_default();
                if action != Action::DuplicateEditorBuffer || !copied_draft {
                    kept.insert(text.clone());
                }
            }
            if !closing {
                question = None;
                continue;
            }
            let gone: Vec<_> = before
                .iter()
                .filter(|(tab, _)| !after.contains_key(tab))
                .collect();
            let lost = gone
                .iter()
                .filter(|(tab, text)| books.would_lose(**tab, text))
                .count();
            if gone.is_empty() {
                let notice = model.buffer_notice.clone().unwrap_or_default();
                if notice.contains("Close again to drop") {
                    let at_stake = before
                        .iter()
                        .filter(|(tab, _)| (**tab == open) == (action == Action::CloseEditorBuffer))
                        .filter(|(tab, text)| books.would_lose(**tab, text))
                        .count();
                    assert!(at_stake > 0, "{name}: asked about nothing");
                    assert_ne!(question.as_ref(), Some(&action), "{name}: asked twice");
                    question = Some(action);
                    asked += 1;
                } else {
                    question = None;
                }
                continue;
            }
            closed += 1;
            if lost > 0 {
                dropped += 1;
                assert_eq!(
                    question.as_ref(),
                    Some(&action),
                    "{name}: {lost} drafts went without a question: {gone:?}"
                );
            }
            question = None;
        }
        // The quit goes by the same books.
        let drafts = books.drafts(&model);
        let effects = press(&mut model, Action::Quit);
        assert_eq!(effects.is_empty(), drafts > 0, "seed {seed}: {drafts}");
        quits += usize::from(drafts > 0);
    }
    assert!(asked > 100, "{asked} questions");
    assert!(closed > dropped && dropped > 50, "{dropped} of {closed}");
    assert!(quits > 10, "{quits} quits asked");
}

/// The footer has long moved on, and so has the user. An answer to a question that is no
/// longer there is no answer.
#[test]
fn a_question_about_a_tab_ends_with_the_next_thing_the_user_does() {
    let others = |model: &mut Model| from_palette(model, "close other");
    let one = |model: &mut Model| chord(model, '-');
    type Step = fn(&mut Model);
    let steps: [(&str, Step); 7] = [
        ("Esc", |model| {
            press(model, Action::Dismiss);
        }),
        ("a movement", |model| {
            press(model, Action::Move(Direction::Left));
        }),
        ("the palette, opened and left", |model| {
            press(model, Action::OpenPalette);
            press(model, Action::Dismiss);
        }),
        ("the chord guide, opened and left", |model| {
            press(model, Action::BeginPrefix);
            press(model, Action::Dismiss);
        }),
        ("another command", |model| chord(model, 'b')),
        ("another pane", |model| {
            press(model, Action::FocusNext);
        }),
        ("typing that is taken back", |model| {
            press(model, Action::Insert('x'));
            press(model, Action::Backspace);
        }),
    ];
    for close in [others, one] {
        let mut asked = workbench();
        paste(&mut asked, "SELECT 'first';");
        press(&mut asked, Action::NewEditorBuffer);
        paste(&mut asked, "SELECT 'second';");
        close(&mut asked);
        assert_eq!(asked.buffer_notice.as_deref(), Some(DROP_ONE));
        assert_eq!(asked.buffers.count(), 2);

        // The answer that was asked for.
        let mut dropped = asked.clone();
        close(&mut dropped);
        assert_eq!(dropped.buffers.count(), 1);

        for (name, step) in steps {
            let mut model = asked.clone();
            step(&mut model);
            model.focus = Focus::Editor;
            close(&mut model);
            assert_eq!(model.buffers.count(), 2, "after {name} the draft went");
            assert_eq!(model.buffer_notice.as_deref(), Some(DROP_ONE), "{name}");
        }
    }
}

/// The copy can be the only one left.
#[test]
fn a_copy_of_a_draft_is_a_draft() {
    let mut model = workbench();
    paste(&mut model, "SELECT 'only here';");
    press(&mut model, Action::DuplicateEditorBuffer);
    assert_eq!(model.buffers.count(), 2);
    from_palette(&mut model, "close other");
    from_palette(&mut model, "close other");
    assert_eq!(model.buffers.count(), 1);
    assert_eq!(model.editor.text(), "SELECT 'only here';");
    assert!(press(&mut model, Action::Quit).is_empty(), "it asks");
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);

    // A copy of what is kept elsewhere is not.
    let mut model = workbench();
    model.editor.set_text("SELECT 'a file';");
    press(&mut model, Action::DuplicateEditorBuffer);
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
}
