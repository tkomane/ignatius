//! QA contract: a quit asks when it would drop a draft and only then, a workbench
//! whose terminal is gone ends and keeps the drafts, and the header
//! of a plan keeps what it promises in small terminals.
//!
//! The models are driven through messages. The terminal tests run the real client.

#![allow(clippy::print_stderr)]

use ignatius::app::message::Effect;
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::ThemeChoice;
use ignatius::connection::Environment;
use ignatius::history::{Entry, Outcome, Recorded};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::{Execution, ExecutionStatus, NoticeReport, TransactionState};
use ignatius::ui::keymap::CHORDS;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::time::Duration;

const ONE_DRAFT: &str = "1 draft is not saved.";

fn workbench(width: u16, height: u16) -> Model {
    let mut model = Model::new(100);
    model.keymap_snapshot = Keymap::new().snapshot();
    model.presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        true,
    );
    model.size = (width, height);
    model
}

fn connected(width: u16, height: u16) -> Model {
    let mut model = workbench(width, height);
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

fn typed(sql: &str) -> Model {
    let mut model = connected(120, 40);
    model.focus = Focus::Editor;
    update(&mut model, Message::Pasted(sql.into()));
    assert_eq!(model.editor.text(), sql);
    model
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn screen(model: &Model) -> String {
    let (width, height) = model.size;
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

fn kept(model: &mut Model, sql: &str) {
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

/// Whether the first quit stays and names one draft, and the second one leaves.
fn asks_once(model: &mut Model) -> bool {
    let first = press(model, Action::Quit);
    if first == [Effect::Quit] {
        return false;
    }
    assert!(first.is_empty(), "{first:?}");
    let shown = screen(model);
    assert!(shown.contains(ONE_DRAFT), "{shown}");
    assert_eq!(press(model, Action::Quit), [Effect::Quit]);
    true
}

// 1. The question.

/// Whatever is on screen, the draft behind it is asked about, and no screen holds
/// the user a second time.
#[test]
fn over_every_screen_a_draft_is_asked_about_once() {
    let mut screens = vec![
        vec![],
        vec![Action::ToggleHelp],
        vec![Action::FindInBuffer],
        vec![Action::OpenPalette],
        vec![Action::OpenSetup],
    ];
    screens.extend(
        CHORDS
            .iter()
            // This one closes the tab, and the draft with it.
            .filter(|(key, ..)| *key != '-')
            .map(|(key, ..)| vec![Action::BeginPrefix, Action::Insert(*key)]),
    );
    for actions in screens {
        let mut model = typed("SELECT 1;");
        for action in &actions {
            press(&mut model, action.clone());
        }
        // A chord can put SQL into the editor, or open it in a second tab.
        let first = press(&mut model, Action::Quit);
        assert!(first.is_empty(), "{actions:?}: {first:?}");
        let shown = screen(&model);
        assert!(shown.contains("not saved"), "{actions:?}\n{shown}");
        let second = press(&mut model, Action::Quit);
        assert_eq!(second, [Effect::Quit], "{actions:?}");
    }
}

/// What the history cannot give back is a draft: a part that did not run, a note
/// that was written after the run, and a line below a command of the client.
#[test]
fn text_that_the_history_does_not_hold_is_asked_about() {
    for (ran, text) in [
        ("SELECT 1", "SELECT 1 FROM t;"),
        ("SELECT 1", "SELECT 1;\nSELECT 2;"),
        ("SELECT 1", "SELECT 1;\nSELECT '"),
        ("SELECT 1", "\\dt\nSELECT 2;"),
        ("SELECT 1", "SELECT 2 \\watch 5"),
        ("SELECT 1", "-- why this month is wrong"),
    ] {
        let mut model = typed(text);
        kept(&mut model, ran);
        assert!(asks_once(&mut model), "{text:?} was dropped without a word");
    }
}

/// A comment is only what the server skips, and a pause keeps nothing of either.
#[test]
fn comments_in_strings_and_a_paused_history_are_told_apart() {
    for (ran, text, asks) in [
        ("SELECT '-- no note';", "SELECT '-- no note';", false),
        ("SELECT '/* a */ ; b';", "SELECT '/* a */ ; b'", false),
        (
            "SELECT $$x -- y$$; -- note",
            "SELECT $$x -- y$$;\n\n-- note\n",
            false,
        ),
        ("SELECT 1; -- one\nSELECT 2;", "SELECT 1;\nSELECT 2;", true),
        ("SELECT 1; -- one", "SELECT 1; -- two", true),
        ("SELECT 1", "/* one */ ; SELECT 1", true),
        ("SELECT '-- note'", "SELECT 1;\n-- note", true),
        ("SELECT 1", "-- a\n-- b", true),
    ] {
        let mut model = typed(text);
        kept(&mut model, ran);
        assert_eq!(asks_once(&mut model), asks, "{ran:?} then {text:?}");
        // While the history is paused, what it holds from before still counts.
        let mut model = typed(text);
        kept(&mut model, ran);
        model.history_paused = true;
        assert_eq!(asks_once(&mut model), asks, "paused, {text:?}");
    }
    let mut model = typed("SELECT 1; -- note");
    model.history_paused = true;
    let effects = press(&mut model, Action::RunBuffer);
    assert!(
        matches!(effects[..], [Effect::Execute { .. }]),
        "{effects:?}"
    );
    let shown = {
        press(&mut model, Action::Quit);
        screen(&model)
    };
    assert!(shown.contains(ONE_DRAFT), "{shown}");
}

/// Comments are part of what was written, wherever they stand.
#[test]
fn a_note_below_sql_that_ran_is_not_dropped_without_a_word() {
    for text in [
        "SELECT 1;\n-- why this month is wrong",
        "SELECT 1;\n/* the next step:\n   compare with the ledger */\n",
    ] {
        let mut model = typed(text);
        kept(&mut model, "SELECT 1");
        assert!(asks_once(&mut model), "{text:?} was dropped without a word");
    }
}

#[test]
fn what_ran_as_a_whole_or_in_parts_is_no_draft() {
    for (ran, text) in [
        (vec!["SELECT 1;"], "SELECT 1"),
        (vec!["SELECT 2;", "SELECT 1"], "SELECT 1;\n\nSELECT 2;\n"),
        (
            vec!["-- first\nSELECT 1;\nSELECT 2;"],
            "-- first\nSELECT 1;\nSELECT 2;",
        ),
        (vec!["SELECT 1"], "SELECT 1 \\watch 5"),
    ] {
        let mut model = typed(text);
        for sql in ran {
            kept(&mut model, sql);
        }
        assert!(!asks_once(&mut model), "{text:?}");
    }
}

/// A history file that cannot be written keeps nothing, so what ran is a draft again
/// once that is known. While the answer is on its way, the quit waits for the file.
#[test]
fn sql_that_the_history_file_did_not_take_is_a_draft() {
    let mut model = typed("SELECT 1;");
    let effects = press(&mut model, Action::RunBuffer);
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    let done = Execution {
        notice_report: NoticeReport::default(),
        job: *job,
        statements: Vec::new(),
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::ZERO,
        error: None,
        transaction: TransactionState::Autocommit,
    };
    let effects = update(&mut model, Message::ExecutionFinished(Box::new(done)));
    assert!(
        matches!(effects[..], [Effect::RecordHistory { .. }]),
        "{effects:?}"
    );
    assert!(!asks_once(&mut model.clone()), "it is on its way");
    update(
        &mut model,
        Message::HistoryRecorded {
            entry: Box::new(None),
            recorded: Recorded::Failed,
        },
    );
    assert!(screen(&model).contains("[not in history]"));
    assert!(asks_once(&mut model));
}

/// With work that runs and a draft at once, in every size down to 40x8, light, dark
/// and without colour: how to leave and how to stay are there, and the words can be
/// told from what is behind them.
#[test]
fn the_question_about_work_and_a_draft_is_whole_in_small_terminals() {
    for (theme, colour) in [
        (ThemeChoice::Dark, true),
        (ThemeChoice::Light, true),
        (ThemeChoice::Light, false),
    ] {
        for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
            for (width, height) in [(40, 8), (40, 12), (60, 10), (80, 24), (120, 40)] {
                for runs in [false, true] {
                    let mut model = typed("SELECT 1;");
                    model.presentation =
                        Presentation::new(Theme::new(theme, colour), Glyphs::new(tier), true);
                    model.size = (width, height);
                    if runs {
                        press(&mut model, Action::RunBuffer);
                    }
                    assert!(press(&mut model, Action::Quit).is_empty());
                    let place = format!("{theme:?} {colour} {width}x{height} runs {runs}");
                    let shown = screen(&model);
                    let words = shown
                        .replace(['|', '\u{2502}', '\u{2503}', '+'], " ")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    for needed in ["not saved.", "quit again", "Ctrl Q.", "Esc to stay"] {
                        assert!(words.contains(needed), "{needed:?}, {place}\n{shown}");
                    }
                    assert_eq!(words.contains("still running."), runs, "{place}\n{shown}");
                    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit], "{place}");
                }
            }
        }
    }
}

// 2. The header of a plan.

/// The header takes one row where the details have room, two in a lower pane, and
/// a plan that was cut says so in both.
#[test]
fn a_plan_that_was_cut_says_so_in_every_pane_that_shows_its_header() {
    let scan = r#"{"Node Type":"Seq Scan","Relation Name":"t","Startup Cost":0,"Total Cost":1,"Plan Rows":1,"Plan Width":4}"#;
    let json = format!(
        r#"[{{"Plan":{{"Node Type":"Append","Startup Cost":0,"Total Cost":9,"Plan Rows":1,"Plan Width":4,"Plans":[{}]}}}}]"#,
        vec![scan; 600].join(",")
    );
    let plan = ignatius::query::PlanDocument::parse(&json, false).expect("a plan");
    assert!(plan.truncated);
    let (mut long, mut short) = (0, 0);
    for (width, focus) in [
        (80, Focus::Results),
        (120, Focus::Results),
        (120, Focus::Editor),
    ] {
        for height in 9..=44 {
            let mut model = connected(width, height);
            model.plan.ready(plan.clone());
            model.focus = focus;
            let shown = screen(&model);
            if shown.contains(" Nodes ") {
                short += 1;
                assert!(shown.contains("500 (cut short)"), "{shown}");
                assert!(shown.contains("Selected: "), "{shown}");
                assert!(!shown.contains("node(s)"), "said once\n{shown}");
            } else if shown.contains("node(s)") {
                long += 1;
                // 80 columns cut this wording, as they always did.
                assert!(
                    width == 80 || shown.contains("truncated"),
                    "{width}x{height}\n{shown}"
                );
            }
        }
    }
    assert!(long > 0 && short > 0, "both headers were seen");
}

/// The hotspot can be far down in the tree, so the header names it. At 80 columns
/// it had a row of its own before the header became one row.
#[test]
fn the_header_of_a_plan_names_the_hotspot_at_80_columns() {
    let json = r#"[{"Plan":{"Node Type":"Limit","Startup Cost":0,"Total Cost":26,"Plan Rows":10,"Plan Width":48,"Actual Startup Time":9.0,"Actual Total Time":9.1,"Actual Rows":10,"Actual Loops":1,"Plans":[{"Node Type":"Sort","Startup Cost":0,"Total Cost":25.5,"Plan Rows":10,"Plan Width":48,"Actual Startup Time":0.01,"Actual Total Time":9.0,"Actual Rows":10,"Actual Loops":1}]},"Planning Time":0.38,"Execution Time":12.9}]"#;
    let plan = ignatius::query::PlanDocument::parse(json, true).expect("a plan");
    assert!(plan.has_attention());
    for (width, height) in [(80, 24), (80, 30), (100, 30), (120, 40)] {
        let mut model = connected(width, height);
        model.plan.ready(plan.clone());
        model.focus = Focus::Results;
        let shown = screen(&model);
        assert!(
            shown.contains("Hotspot Sort") || shown.contains("Attention: Sort"),
            "{width}x{height}\n{shown}"
        );
    }
}

/// In every pane from 40 to 120 columns, however low: the hotspot is named, a cut plan
/// says so, no number is cut, and a page of the tree is as long as what is drawn.
#[test]
fn a_plan_header_keeps_its_promises_in_low_and_narrow_panes() {
    let scan = |name: &str| {
        format!(
            r#"{{"Node Type":"{name}","Startup Cost":0,"Total Cost":1,"Plan Rows":1,"Plan Width":4,"Actual Startup Time":0.01,"Actual Total Time":0.5,"Actual Rows":1,"Actual Loops":1}}"#
        )
    };
    let mut rows = vec![scan("Bitmap Heap Scan").replace("0.5", "9.0")];
    rows.extend(std::iter::repeat_n(scan("Seq Scan"), 40));
    let json = format!(
        r#"[{{"Plan":{{"Node Type":"Append","Startup Cost":0,"Total Cost":9,"Plan Rows":1,"Plan Width":4,"Actual Startup Time":0.1,"Actual Total Time":30.0,"Actual Rows":1,"Actual Loops":1,"Plans":[{}]}},"Planning Time":1234.56,"Execution Time":98765.43}}]"#,
        rows.join(",")
    );
    let whole = ignatius::query::PlanDocument::parse(&json, true).expect("a plan");
    let mut cut = whole.clone();
    cut.truncated = true;
    let mut unnamed = Vec::new();
    for plan in [whole, cut] {
        // Below 40 columns the workbench says that the terminal is too small.
        for width in 40..=120 {
            // Two borders, and the two rows of the workbench.
            for inner in 8..=14 {
                let mut model = connected(width, inner + 4);
                model.plan.ready(plan.clone());
                model.focus = Focus::Results;
                let shown = screen(&model);
                let place = format!("{width}, {inner} rows, cut {}\n{shown}", plan.truncated);
                let lines: Vec<&str> = shown.lines().collect();
                let first = lines.iter().position(|line| line.contains("Append |"));
                // Below the line of the connection and the title of the pane.
                let header = lines[2..first.expect("the tree")].join("\n");
                if !header.contains("Bitmap Heap Scan") {
                    unnamed.push((width, inner, plan.truncated));
                }
                assert!(!header.contains("..."), "{place}");
                for (name, time) in [("xecution", "98"), ("lanning", "1")] {
                    assert!(
                        !header.contains(name) || header.contains(&format!("{name} {time}")),
                        "{place}"
                    );
                }
                assert_eq!(
                    header.contains("cut short") || header.contains("truncated"),
                    plan.truncated,
                    "{place}"
                );
            }
        }
    }
    assert!(
        unnamed.is_empty(),
        "no hotspot at (columns, rows, cut): {unnamed:?}"
    );
}

// 3. A terminal that is gone.

#[cfg(unix)]
mod terminal {
    use ignatius::recovery::{RECOVERY_DIR_NAME, RecoveryJournal};
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    const LIMIT: Duration = Duration::from_secs(60);
    const DRAFT: &str = "SELECT 'kept';";

    /// `script` owns the terminal. Its shell leads the session, ignores the hangup
    /// and starts the client, so that nobody tells the client. Only that shell
    /// ignores it.
    struct Terminal {
        script: Child,
        root: tempfile::TempDir,
        client: i32,
    }

    fn until(what: &str, mut ready: impl FnMut() -> bool) {
        let end = Instant::now() + LIMIT;
        while !ready() {
            assert!(Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn signal(name: &str, pid: i32) {
        let sent = Command::new("kill")
            .args([name, &pid.to_string()])
            .stderr(Stdio::null())
            .status();
        assert!(sent.is_ok(), "{name}");
    }

    /// The state letters of a process, or `None` when it is gone.
    fn state(pid: i32) -> Option<String> {
        let shown = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .expect("ps");
        let state = String::from_utf8_lossy(&shown.stdout).trim().to_owned();
        (!state.is_empty() && !state.starts_with('Z')).then_some(state)
    }

    fn journal(root: &Path) -> Option<RecoveryJournal> {
        RecoveryJournal::load_from_disk(&root.join("data").join(RECOVERY_DIR_NAME))
            .ok()
            .flatten()
    }

    fn holds_draft(root: &Path) -> bool {
        journal(root).is_some_and(|journal| {
            journal.has_recoverable_content()
                && journal
                    .buffers
                    .iter()
                    .any(|buffer| buffer.sql.contains(DRAFT))
        })
    }

    impl Terminal {
        fn open() -> Option<Self> {
            if Command::new("script").arg("-h").output().is_err() {
                eprintln!("skipping: `script` is not available to allocate a pty");
                return None;
            }
            const SHELL: &str = r#"stty sane rows 30 cols 100; trap '' HUP
sh -c 'echo $$ > "$QA_PID"; exec "$QA_CLIENT" --ascii --color never connect "$QA_TARGET"'
sleep 1"#;
            let root = tempfile::tempdir().expect("private state");
            let pid_file: PathBuf = root.path().join("pid");
            let shown = std::fs::File::create(root.path().join("shown")).expect("a transcript");
            let mut command = Command::new("script");
            if cfg!(target_os = "linux") {
                command.args(["-e", "-q", "-c", SHELL, "/dev/null"]);
            } else {
                command.args(["-q", "/dev/null", "sh", "-c", SHELL]);
            }
            let script = command
                .env_clear()
                .env("PATH", std::env::var_os("PATH").expect("a path"))
                .env("SHELL", "/bin/sh")
                .env("TERM", "xterm-256color")
                .env("HOME", root.path())
                .env("IGNATIUS_CONFIG_DIR", root.path())
                .env("IGNATIUS_DATA_DIR", root.path().join("data"))
                .env("IGNATIUS_NO_SETUP", "1")
                .env("PGPASSFILE", root.path().join("missing"))
                .env("QA_PID", &pid_file)
                .env("QA_CLIENT", env!("CARGO_BIN_EXE_ignatius"))
                .env(
                    "QA_TARGET",
                    "postgres://someone@127.0.0.1:1/nothing?connect_timeout=2",
                )
                .stdin(Stdio::piped())
                .stdout(shown)
                .stderr(Stdio::null())
                .spawn()
                .expect("a terminal");
            let mut terminal = Self {
                script,
                root,
                client: 0,
            };
            until("the client starts", || {
                terminal.client = std::fs::read_to_string(&pid_file)
                    .ok()
                    .and_then(|pid| pid.trim().parse().ok())
                    .unwrap_or(0);
                terminal.client > 1 && terminal.shown().contains("Connection failed")
            });
            Some(terminal)
        }

        fn shown(&self) -> String {
            let bytes = std::fs::read(self.root.path().join("shown")).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        }

        fn send(&mut self, bytes: &[u8]) {
            let input = self.script.stdin.as_mut().expect("the keyboard");
            input.write_all(bytes).expect("type");
        }

        fn type_draft(&mut self) {
            self.send(DRAFT.as_bytes());
            let root = self.root.path().to_owned();
            until("a checkpoint of the draft", || holds_draft(&root));
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            if self.client > 1 && state(self.client).is_some() {
                signal("-KILL", self.client);
            }
            let _ = self.script.kill();
            let _ = self.script.wait();
        }
    }

    #[test]
    fn a_client_that_nobody_tells_about_the_hangup_ends_and_keeps_its_draft() {
        let Some(mut terminal) = Terminal::open() else {
            return;
        };
        terminal.type_draft();
        // The window is closed: the only holder of the other end is gone.
        terminal.script.kill().expect("close the terminal");
        terminal.script.wait().expect("closed");
        until("the client ends", || state(terminal.client).is_none());
        assert!(holds_draft(terminal.root.path()), "the draft is kept");
    }

    #[test]
    fn a_client_that_was_stopped_goes_on_in_the_same_terminal() {
        let Some(mut terminal) = Terminal::open() else {
            return;
        };
        signal("-STOP", terminal.client);
        until("it stops", || {
            state(terminal.client).is_some_and(|state| state.starts_with('T'))
        });
        // Longer than a few of its looks at the terminal.
        std::thread::sleep(Duration::from_millis(1200));
        signal("-CONT", terminal.client);
        terminal.type_draft();
        std::thread::sleep(Duration::from_millis(600));
        assert!(state(terminal.client).is_some(), "it is still open");
        terminal.send(b"\x11");
        until("the question", || terminal.shown().contains("Not saved"));
        terminal.send(b"\x11");
        until("the second quit", || state(terminal.client).is_none());
    }

    #[test]
    fn sigterm_and_sighup_leave_at_once_with_the_draft_kept() {
        for name in ["-TERM", "-HUP"] {
            let Some(mut terminal) = Terminal::open() else {
                return;
            };
            terminal.type_draft();
            signal(name, terminal.client);
            until("it ends", || state(terminal.client).is_none());
            assert!(!terminal.shown().contains("Not saved"), "{name}");
            assert!(holds_draft(terminal.root.path()), "{name}");
        }
    }
}
