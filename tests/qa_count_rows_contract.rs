//! QA contract: the row of counts above a report screen loses no count without a
//! sign. It goes on in a second row, and a window too small for that says how many
//! counts are missing.
//!
//! Every screen is opened by its key and filled by messages, the way the terminal
//! does it, and read back from what it draws. No test here needs a server.

use ignatius::activity::ServerActivitySnapshot;
use ignatius::app::message::{BenchTarget, Direction, Effect};
use ignatius::app::model::Focus;
use ignatius::app::tree::MetadataPayload;
use ignatius::app::{Action, Message, Model, update};
use ignatius::bench::{BenchSample, compute_bench_stats};
use ignatius::cluster::{ClusterReport, SettingEntry};
use ignatius::config::ThemeChoice;
use ignatius::connection::Environment;
use ignatius::diagram::SchemaGraph;
use ignatius::postgres::metadata::SchemaSummary;
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::postgres::{ObjectKind, ObjectSummary};
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::value::Cell;
use ignatius::snapshot::{SchemaSnapshot, TableSnapshot};
use ignatius::ui::keymap::chord_action;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::time::Duration;

const TIERS: [GlyphTier; 2] = [GlyphTier::Unicode, GlyphTier::Ascii];

/// The result diff has no `Ctrl+K` key of its own.
const RESULT_DIFF: char = 'D';

/// The screens that have an empty row between the counts or tabs and the list.
const WITH_SPACER: &str = "%^&*)|+";

/// Every screen with a row of counts, by the key after `Ctrl+K`, with all its counts.
const SCREENS: [(char, &[&str]); 20] = [
    ('j', &["Active", "Idle", "Blocked", "Waiting"]),
    ('m', &["TABLES", "EDGES", "DEPTH", "FORMAT"]),
    ('%', &["HIT RATIO", "SHOWN", "CALLS", "EXEC TIME", "SORT"]),
    (
        '^',
        &[
            "HEALTH",
            "RECLAIMABLE",
            "REDUNDANT",
            "BLOATED",
            "UNINDEXED FK",
            "HYPOPG",
        ],
    ),
    (
        '&',
        &[
            "COMMITS",
            "ROLLBACK",
            "WAL WRITE",
            "CHECKPOINTS",
            "MAX XID AGE",
            "STANDBYS",
        ],
    ),
    (
        '*',
        &[
            "MODE",
            "SATURATION",
            "HEADROOM",
            "ACTIVE",
            "IDLE",
            "WAIT QUEUE",
            "POOLS",
        ],
    ),
    (')', &["CANDIDATES", "POLICIES", "VIEW PREFIX", "ENGINE"]),
    ('|', &["TABLES", "TOPOLOGY", "MODE", "PROTOCOL"]),
    (
        '+',
        &[
            "TABLES",
            "ROWS/TABLE",
            "PRNG SEED",
            "TOTAL ROWS",
            "INTEGRITY",
        ],
    ),
    (';', &["SNIPPETS", "CATEGORY", "SCOPE"]),
    ('!', &["FINDINGS", "ERRORS", "WARNINGS"]),
    ('#', &["SLOTS", "INACTIVE", "MAX WAL", "PUBS", "SUBS"]),
    (
        '@',
        &[
            "MODIFIED",
            "RESTART",
            "HBA RISKS",
            "EXT UPGRADES",
            "FOREIGN SERVERS",
        ],
    ),
    ('_', &["TABLE", "PK", "ROWS", "SORT", "END"]),
    ('/', &["UNCHANGED", "NO PLANS CAPTURED"]),
    ('$', &["ROWS", "COLUMNS", "PROFILE"]),
    ('\'', &["BENCHMARK", "MODE", "WARMUP", "RUNS", "SLOWER"]),
    (
        '"',
        &[
            "SNAPSHOT v1",
            "SHA256",
            "TABLES",
            "VIEWS",
            "BREAKING",
            "WARN",
            "INFO",
        ],
    ),
    ('?', &["RUNBOOK", "CELLS", "WRITES", "WRITE-GUARD"]),
    (
        RESULT_DIFF,
        &["+ADDED", "-REMOVED", "~CHANGED", "=SAME", "ALIGN"],
    ),
];

fn connected(tier: GlyphTier, colour: bool) -> Model {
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
        Theme::new(ThemeChoice::Dark, colour),
        Glyphs::new(tier),
        true,
    );
    model
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn type_text(model: &mut Model, text: &str) {
    for character in text.chars() {
        press(model, Action::Insert(character));
    }
}

fn frame(model: &mut Model, width: u16, height: u16) -> String {
    update(model, Message::Resized(width, height));
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

/// The data browser opens on the table that is selected in the tree.
fn select_a_table(model: &mut Model, name: &str) {
    let schema = SchemaSummary {
        name: "public".into(),
        usable: true,
        counts: [(ObjectKind::Table, 1)].into(),
    };
    update(model, Message::SchemasLoaded(Box::new(Ok(vec![schema]))));
    model.focus = Focus::Objects;
    press(model, Action::Move(Direction::Right));
    press(model, Action::Move(Direction::Down));
    let effects = press(model, Action::Move(Direction::Right));
    let [Effect::LoadMetadata { request, path, .. }] = &effects[..] else {
        panic!("expected the tables to load: {effects:?}");
    };
    let table = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: name.into(),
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
    press(model, Action::Move(Direction::Down));
}

fn result(rows: usize) -> Execution {
    let mut set = ResultSet::new(vec!["id".into(), "name".into()], rows);
    for row in 0..rows {
        assert!(set.push(vec![Cell::Text(row.to_string()), Cell::Text("x".into())]));
    }
    Execution {
        notice_report: NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(rows as u64),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    }
}

/// Answers the benchmark that `effects` asks for: query B takes twice as long.
fn answer_benchmark(model: &mut Model, mut effects: Vec<Effect>) {
    while let Some(Effect::RunQueryBench {
        request,
        target,
        sql,
        config,
    }) = effects.pop()
    {
        let duration_ms = if target == BenchTarget::Baseline {
            10.0
        } else {
            20.0
        };
        let samples: Vec<_> = (1..=config.measured_runs)
            .map(|iteration| BenchSample {
                iteration,
                duration_ms,
                rows_returned: 1,
            })
            .collect();
        let stats = compute_bench_stats("query", &sql, &config, &samples);
        effects = update(
            model,
            Message::QueryBenchLoaded {
                request,
                target,
                result: Box::new(Ok(stats)),
            },
        );
    }
}

fn answer_snapshot(model: &mut Model, effects: &[Effect], tables: usize) {
    let [Effect::CaptureSchemaSnapshot { request, .. }] = effects else {
        panic!("expected a snapshot to be captured: {effects:?}");
    };
    let mut snapshot = SchemaSnapshot::new(None);
    snapshot.tables = (0..tables)
        .map(|number| TableSnapshot {
            schema: "public".into(),
            name: format!("t{number}"),
            columns: Vec::new(),
            constraints: Vec::new(),
            indexes: Vec::new(),
            rls_enabled: false,
            rls_forced: false,
            policies: Vec::new(),
        })
        .collect();
    update(
        model,
        Message::SchemaSnapshotLoaded {
            request: *request,
            result: Box::new(Ok(snapshot.finalize())),
        },
    );
}

/// Opens a screen with all the counts that [`SCREENS`] names for it.
fn open(tier: GlyphTier, key: char) -> Model {
    let mut model = connected(tier, true);
    // The benchmark compares two statements and the runbook needs one.
    type_text(&mut model, "SELECT 1; SELECT 2");
    match key {
        '_' => select_a_table(&mut model, "orders"),
        '$' | RESULT_DIFF => model.last_execution = Some(result(3)),
        _ => {}
    }
    if key == RESULT_DIFF {
        press(&mut model, Action::PinResultSnapshot);
        model.last_execution = Some(result(5));
        press(&mut model, Action::CompareResultSnapshot);
        assert!(model.result_diff.is_some());
        return model;
    }
    let effects = press(&mut model, chord_action(key).expect("a chord"));
    match key {
        'm' => {
            let [Effect::LoadSchemaDiagram { request, .. }] = effects[..] else {
                panic!("expected the diagram to load: {effects:?}");
            };
            update(
                &mut model,
                Message::SchemaDiagramLoaded {
                    request,
                    result: Box::new(Ok(SchemaGraph::default())),
                },
            );
        }
        'j' => {
            let [Effect::LoadServerActivity { request }] = effects[..] else {
                panic!("expected the activity to load: {effects:?}");
            };
            update(
                &mut model,
                Message::ServerActivityLoaded {
                    request,
                    result: Box::new(Ok(ServerActivitySnapshot::default())),
                },
            );
        }
        '\'' => answer_benchmark(&mut model, effects),
        '"' => {
            answer_snapshot(&mut model, &effects, 3);
            press(&mut model, Action::Insert('b'));
            let again = press(&mut model, Action::Insert('r'));
            answer_snapshot(&mut model, &again, 1);
        }
        _ => {}
    }
    model
}

/// Whether the screen shows this count from its opening to its closing bracket.
fn shows(frame: &str, name: &str) -> bool {
    [format!("[{name}: "), format!("[{name}]")]
        .iter()
        .any(|start| {
            frame.lines().any(|row| {
                row.match_indices(start.as_str()).any(|(at, _)| {
                    let rest = &row[at + 1..];
                    let end = rest.find(']').unwrap_or(rest.len());
                    end < rest.len() && !rest[..end].contains('[')
                })
            })
        })
}

/// The number in `+3 more`, and the row it stands in.
fn missing(frame: &str) -> Option<(usize, usize)> {
    frame.lines().enumerate().find_map(|(row, line)| {
        let (before, _) = line.split_once(" more")?;
        let (_, number) = before.rsplit_once('+')?;
        Some((number.parse().ok()?, row))
    })
}

#[test]
fn every_count_of_every_screen_is_whole_in_a_window_of_ordinary_height() {
    let mut cut = Vec::new();
    for tier in TIERS {
        for (key, names) in SCREENS {
            let mut model = open(tier, key);
            for width in (40..=160).chain([250]) {
                let shown = frame(&mut model, width, 24);
                let lost: Vec<_> = names.iter().filter(|name| !shows(&shown, name)).collect();
                if !lost.is_empty() || missing(&shown).is_some() {
                    cut.push(format!("{key} at {width}x24 lost {lost:?}\n{shown}"));
                    break;
                }
            }
        }
    }
    assert!(cut.is_empty(), "{}", cut.join("\n"));
}

/// In a shorter window either a count is shown, or it is in the number at the end.
#[test]
fn a_short_window_shows_or_counts_every_count() {
    let mut wrong = Vec::new();
    for tier in TIERS {
        for (key, names) in SCREENS {
            let mut model = open(tier, key);
            for (width, height) in [40, 60, 80, 100]
                .into_iter()
                .flat_map(|width| (12..24).map(move |height| (width, height)))
            {
                let shown = frame(&mut model, width, height);
                let whole = names.iter().filter(|name| shows(&shown, name)).count();
                let more = missing(&shown).map_or(0, |(number, _)| number);
                if whole + more != names.len() {
                    wrong.push(format!(
                        "{key} at {width}x{height}: {whole} whole, {more} more\n{shown}"
                    ));
                    break;
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The empty row is for the counts. It does not stay empty while counts are missing.
#[test]
fn no_count_is_left_out_beside_an_empty_row_that_could_hold_it() {
    let mut wasted = Vec::new();
    for key in WITH_SPACER.chars() {
        let mut model = open(GlyphTier::Unicode, key);
        for height in 13..24 {
            let shown = frame(&mut model, 80, height);
            let Some((number, row)) = missing(&shown) else {
                continue;
            };
            // Query performance has no tabs: its empty row follows the counts.
            let empty = shown.lines().skip(row + 1).take(2).any(|line| {
                line.split('\u{2503}')
                    .any(|part| part.chars().count() > 60 && part.trim().is_empty())
            });
            if empty {
                wasted.push(format!(
                    "Ctrl+K {key} at 80x{height}: +{number} more\n{shown}"
                ));
            }
        }
    }
    assert!(wasted.is_empty(), "{}", wasted.join("\n"));
}

/// At 80x24 the list starts and ends where it does in a wide window.
#[test]
fn the_second_row_of_counts_takes_the_empty_row_and_not_one_of_the_list() {
    for key in WITH_SPACER.chars() {
        let mut model = open(GlyphTier::Unicode, key);
        // What the screen says while it reads the server is the top of its body.
        let body = |shown: &str| {
            shown.lines().position(|row| {
                [
                    "Gathering",
                    "Analyzing",
                    "Polling",
                    "Scanning",
                    "Discovering",
                ]
                .iter()
                .any(|word| row.contains(word))
            })
        };
        let narrow = frame(&mut model, 80, 24);
        let wide = frame(&mut model, 160, 24);
        assert!(body(&wide).is_some(), "{wide}");
        assert_eq!(body(&narrow), body(&wide), "Ctrl+K {key}\n{narrow}\n{wide}");
    }
}

/// The snippet library has that empty row too, and it lists its snippets at once.
#[test]
fn the_first_snippet_stays_on_its_row_when_the_counts_need_a_second_one() {
    for tier in TIERS {
        let mut model = open(tier, ';');
        for width in 45..=160 {
            let shown = frame(&mut model, width, 24);
            let row = |text: &str| shown.lines().position(|row| row.contains(text));
            let counts = row("[SNIPPETS: ").expect("the counts");
            let first = row("> [PRF] cache").expect("the first snippet, selected");
            assert_eq!(first, counts + 2, "{width}x24\n{shown}");
            let wrapped = row("[SCOPE: ") == Some(counts + 1);
            assert!(width > 45 || wrapped, "one row at {width}\n{shown}");
        }
    }
}

/// Where one row has the room, it has the spacing that it always had.
#[test]
fn a_wide_window_keeps_one_row_with_its_old_spacing() {
    for (key, row) in [
        ('!', "  [FINDINGS: 0]   [ERRORS: 0]   [WARNINGS: 0]  "),
        (
            '@',
            "  [MODIFIED: 0]   [RESTART: 0]   [HBA RISKS: 0]   [EXT UPGRADES: 0]   [FOREIGN SERVERS: 0]  ",
        ),
        (
            '&',
            " [COMMITS: 0]   [ROLLBACK: 0 (0.00%)]   [WAL WRITE: 0 B]   [CHECKPOINTS: 100.0% TIMED]   [MAX XID AGE: 0]   [STANDBYS: 0]  ",
        ),
        ('/', "  [UNCHANGED]   [NO PLANS CAPTURED]  "),
    ] {
        let shown = frame(&mut open(GlyphTier::Unicode, key), 180, 40);
        assert!(shown.contains(row), "Ctrl+K {key}\n{shown}");
    }
}

/// The rows of counts may take lines from the list, never the line that is selected.
#[test]
fn the_selected_setting_stays_on_the_screen_under_the_second_row_of_counts() {
    let setting = |number: usize| SettingEntry {
        name: format!("setting_{number:03}"),
        setting: "on".into(),
        unit: None,
        category: "Test".into(),
        context: "user".into(),
        source: "default".into(),
        boot_val: None,
        reset_val: None,
        pending_restart: false,
        is_non_default: false,
    };
    let mut model = connected(GlyphTier::Ascii, false);
    let effects = press(&mut model, chord_action('@').expect("a chord"));
    let [Effect::LoadClusterConfig { request }] = effects[..] else {
        panic!("expected the server config to load: {effects:?}");
    };
    let report = ClusterReport {
        settings: (0..390).map(setting).collect(),
        ..ClusterReport::default()
    };
    update(
        &mut model,
        Message::ClusterConfigLoaded {
            request,
            result: Box::new(Ok(report)),
        },
    );
    for selected in 0..60 {
        for (width, height) in [(80, 24), (60, 16), (40, 14), (40, 24)] {
            let shown = frame(&mut model, width, height);
            assert!(
                shown.contains(&format!("> setting_{selected:03}")),
                "{selected} at {width}x{height}\n{shown}"
            );
        }
        press(&mut model, Action::Move(Direction::Down));
    }
}

/// The safety states that a person can bring onto these screens.
#[test]
fn a_safety_state_is_whole_in_every_window() {
    let mut runbook = open(GlyphTier::Unicode, '?');
    press(&mut runbook, Action::Insert('w'));
    let mut bench = open(GlyphTier::Unicode, '\'');
    press(&mut bench, Action::Insert('m'));
    let drift = open(GlyphTier::Unicode, '"');
    for (mut model, state) in [
        (runbook, "[WRITES: ALLOWED]"),
        (bench, "[MODE: LIVE]"),
        (drift, "[BREAKING: 2]"),
    ] {
        for width in 40..=120 {
            for height in 10..=26 {
                let shown = frame(&mut model, width, height);
                assert!(shown.contains(state), "{state} {width}x{height}\n{shown}");
            }
        }
    }
}

/// Which table is open is what the data browser may leave out last.
#[test]
fn a_long_table_name_is_shortened_inside_its_bracket_and_never_left_out() {
    let mut wrong = Vec::new();
    for name in [
        "a_table_name_of_sixty_three_bytes_which_is_the_longest_allowed_".to_owned(),
        "\u{6f22}".repeat(21),
        "e\u{301}".repeat(21),
    ] {
        let mut model = connected(GlyphTier::Unicode, true);
        select_a_table(&mut model, &name);
        press(&mut model, chord_action('_').expect("a chord"));
        for (width, height) in [(80, 24), (60, 24), (40, 24), (60, 14), (40, 14), (40, 12)] {
            let shown = frame(&mut model, width, height);
            let start = name.chars().take(6).collect::<String>();
            let closed = shown.lines().any(|row| {
                // The second cell of a wide character is not always a space.
                let row = row.replace(' ', "");
                row.split_once("[TABLE:public.")
                    .is_some_and(|(_, rest)| rest.starts_with(&start) && rest.contains(']'))
            });
            if !closed {
                wrong.push(format!("{name} at {width}x{height}\n{shown}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A name with an escape sequence and a line break stays text in one bracket.
#[test]
fn a_hostile_table_name_does_not_leave_its_bracket() {
    for tier in TIERS {
        let mut model = connected(tier, false);
        select_a_table(&mut model, "x\u{1b}[2J\n\u{202e}y] [END] +9 more");
        press(&mut model, chord_action('_').expect("a chord"));
        for width in 40..=130 {
            let shown = frame(&mut model, width, 24);
            assert!(!shown.contains(['\u{1b}', '\u{202e}']), "{shown}");
            for name in ["PK", "ROWS", "SORT"] {
                assert!(shows(&shown, name), "{name} at {width}\n{shown}");
            }
        }
    }
}
