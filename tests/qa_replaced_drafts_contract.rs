//! QA contract: SQL that generated SQL replaced is asked about for as long as undo alone
//! holds it, and no longer.
//!
//! A walk of random steps keeps its own books on which drafts were replaced, undone, run
//! or saved, and compares them with what quitting asks.

use ignatius::activity::{BackendProcess, DatabaseHealthMetrics, ServerActivitySnapshot};
use ignatius::app::message::Effect;
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::history::{Entry, Outcome, Recorded};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::queries::{Library, SavedQueryRevision, SavedQueryWrite};
use ignatius::ui::Keymap;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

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

/// Lets the screen of server activity put a script for this process into the editor.
fn generate(model: &mut Model, pid: i32) {
    press(model, Action::ServerActivity);
    let snapshot = ServerActivitySnapshot {
        metrics: DatabaseHealthMetrics {
            database: "orders".into(),
            active_connections: 2,
            xact_commit: 10,
            xact_rollback: 0,
            cache_hit_bps: 9900,
            deadlocks: 0,
            temp_bytes: 0,
        },
        backends: vec![BackendProcess {
            pid,
            backend_start: Some("2026-12-24T08:00:00.000001Z".into()),
            query_start: Some("2026-12-24T09:00:00.000002Z".into()),
            database: "orders".into(),
            username: "analyst".into(),
            application_name: "psql".into(),
            client_addr: "127.0.0.1".into(),
            state: "active".into(),
            wait_event_type: None,
            wait_event: None,
            query_age_ms: Some(1200),
            xact_age_ms: Some(2400),
            query: "SELECT 1;".into(),
            blocked_by: Vec::new(),
            lock_summary: None,
            is_self: false,
        }],
        truncated_from: None,
    };
    let request = model.server_activity_request;
    let result = Box::new(Ok(snapshot));
    update(model, Message::ServerActivityLoaded { request, result });
    press(model, Action::Insert('c'));
    assert!(model.editor.text().contains(&pid.to_string()));
}

/// One draft that a script took the place of.
struct Replaced {
    draft: String,
    script: String,
}

#[derive(Default)]
struct Books {
    /// What each tab opened or saved last.
    kept: HashMap<u64, String>,
    ran: HashSet<String>,
    /// The drafts of each tab that only undo holds, and those that undo brought back.
    replaced: HashMap<u64, Vec<Replaced>>,
    undone: HashMap<u64, Vec<Replaced>>,
}

impl Books {
    fn lost(&self, tab: u64, text: &str) -> bool {
        // The history knows each statement, also of several that ran together.
        let mut statements = text.split(';').map(str::trim);
        statements.any(|one| !one.is_empty() && !self.ran.contains(one))
            && self.kept.get(&tab).is_none_or(|kept| kept != text)
    }

    /// Whether quitting loses something of this tab, and whether undo alone holds it.
    fn stakes(&self, tab: u64, text: &str) -> (bool, bool) {
        let in_undo = self.replaced.get(&tab).is_some_and(|all| {
            all.iter()
                .any(|one| !text.contains(one.draft.trim()) && self.lost(tab, &one.draft))
        });
        (in_undo || self.lost(tab, text), in_undo)
    }
}

#[test]
fn a_replaced_draft_is_asked_about_while_undo_alone_holds_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let library = Library::new(folder.path());
    let (mut only_undo, mut nothing, mut brought_back) = (0, 0, 0);
    for seed in 1..=300_u64 {
        let mut state = seed;
        let mut next = |below: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % below
        };
        let mut model = workbench();
        let mut books = Books {
            kept: tabs(&model),
            ..Books::default()
        };
        for at in 0..next(28) {
            model.focus = Focus::Editor;
            let open = model.buffers.active_buffer().id;
            let before = model.editor.text().to_owned();
            let step = next(12);
            match step {
                0..=1 => {
                    update(&mut model, Message::Pasted(format!("SELECT {at};")));
                    books.undone.remove(&open);
                }
                2..=4 => {
                    generate(&mut model, 10_000 + at as i32);
                    books.undone.remove(&open);
                    // What was opened or saved last is in a file, and no draft.
                    if books.kept.get(&open) != Some(&before) {
                        let script = model.editor.text().to_owned();
                        let draft = before.clone();
                        let all = books.replaced.entry(open).or_default();
                        all.push(Replaced { draft, script });
                    }
                }
                5..=6 => {
                    press(&mut model, Action::Undo);
                    let text = model.editor.text();
                    let all = books.replaced.entry(open).or_default();
                    if all
                        .last()
                        .is_some_and(|one| one.script == before && one.draft == text)
                    {
                        brought_back += 1;
                        books.undone.entry(open).or_default().extend(all.pop());
                    }
                }
                7 => {
                    press(&mut model, Action::Redo);
                    let text = model.editor.text();
                    let all = books.undone.entry(open).or_default();
                    if all
                        .last()
                        .is_some_and(|one| one.draft == before && one.script == text)
                    {
                        books.replaced.entry(open).or_default().extend(all.pop());
                    }
                }
                8 => {
                    if save(&mut model, &library, &format!("q{seed}_{at}")) {
                        books.kept.insert(open, before);
                    }
                }
                9 if before.trim().lines().count() == 1 => {
                    ran(&mut model, before.trim());
                    books
                        .ran
                        .extend(before.split(';').map(|one| one.trim().to_owned()));
                }
                10 => {
                    press(&mut model, Action::NewEditorBuffer);
                    for (tab, text) in tabs(&model) {
                        books.kept.entry(tab).or_insert(text);
                    }
                }
                _ => {
                    press(&mut model, Action::NextEditorBuffer);
                }
            }
        }
        let stakes: Vec<(bool, bool)> = tabs(&model)
            .iter()
            .map(|(tab, text)| books.stakes(*tab, text))
            .collect();
        let asks = stakes.iter().any(|(lost, _)| *lost);
        let effects = press(&mut model, Action::Quit);
        assert_eq!(effects.is_empty(), asks, "seed {seed}: {stakes:?}");
        if asks {
            let screen = ignatius::ui::layout::render_to_string(
                &model,
                &Keymap::new(),
                &ignatius::ui::Presentation::default(),
                120,
                40,
            );
            let in_undo = stakes.iter().any(|(_, in_undo)| *in_undo);
            let hint = "Generated SQL replaced a draft.";
            assert_eq!(screen.contains(hint), in_undo, "seed {seed}:\n{screen}");
            only_undo += usize::from(in_undo);
        } else {
            nothing += 1;
        }
    }
    assert!(
        only_undo > 40 && nothing > 40 && brought_back > 40,
        "{only_undo} {nothing} {brought_back}"
    );
}
