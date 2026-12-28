//! QA contract: a narrow report screen names its tabs whole, every maintenance notice
//! can be reached, and the Pub/Sub screen shows each notification once.
//!
//! Every state is reached through messages, the way the terminal reaches it. The last
//! test needs `IGNATIUS_TEST_PG_URI`. Without it, it skips.

#![allow(clippy::print_stderr)]

use ignatius::app::message::{Direction, Effect};
use ignatius::app::model::Focus;
use ignatius::app::tree::MetadataPayload;
use ignatius::app::{Action, Message, Model, update};
use ignatius::cluster::{AvailableExtension, ClusterReport, SettingEntry};
use ignatius::config::{Config, ThemeChoice};
use ignatius::connection::{ConnectionArgs, EnvSnapshot, Environment, resolve};
use ignatius::ops::{MaintenanceResult, PubSubNotification, TakenNotifications};
use ignatius::postgres::metadata::SchemaSummary;
use ignatius::postgres::session::{self, KEPT_NOTIFICATIONS, SessionInfo};
use ignatius::postgres::tls::TlsState;
use ignatius::postgres::{ObjectKind, ObjectSummary};
use ignatius::ui::keymap::chord_action;
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// The keys that open a report screen with `[1]`, `[2]` and so on in one row. The
/// result profiler, the two diffs and the benchmark need more than a connection.
const TABBED: &str = "^&*)|+#@\"?";

/// The schema diff and the import wizard number a closed tab without brackets.
const NUMBERED: [(char, [[&str; 2]; 3]); 2] = [
    (
        'k',
        [
            ["Schema Diff", "Diff"],
            ["Table Designer", "Designer"],
            ["Migration SQL", "SQL"],
        ],
    ),
    (
        '<',
        [
            ["Source File", "File"],
            ["Column Mapping", "Columns"],
            ["Review & Run", "Run"],
        ],
    ),
];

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
    model
}

fn open(tier: GlyphTier, key: char) -> Model {
    let mut model = connected(tier);
    // The runbook opens on the statement in the editor.
    for character in "SELECT 1".chars() {
        press(&mut model, Action::Insert(character));
    }
    if key == '<' {
        select_a_table(&mut model);
    }
    press(&mut model, chord_action(key).expect("a chord"));
    model
}

/// The import wizard asks for a table first.
fn select_a_table(model: &mut Model) {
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
    press(model, Action::Move(Direction::Down));
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn frame(model: &mut Model, width: u16, height: u16) -> String {
    update(model, Message::Resized(width, height));
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

/// The row that names the tabs, between the borders of its screen.
fn tab_row(frame: &str) -> Option<String> {
    let row = frame
        .lines()
        .find(|row| row.contains("[1]") && row.contains("[2]"))?;
    // The bars between tabs are ASCII. In that tier they look like the border.
    let row = &row[row.find("[1]")?..];
    let end = row.find(['\u{2503}', '\u{2551}']).or_else(|| {
        row.rfind('|')
            .map(|last| row[..last].rfind('|').unwrap_or(last))
    });
    Some(row[..end.unwrap_or(row.len())].trim_end().to_owned())
}

/// `[1] Slots (0)` as its number, name and count.
fn tabs(row: &str) -> Vec<(String, String, String)> {
    row.split('[')
        .filter_map(|part| part.split_once(']'))
        .filter(|(number, _)| number.parse::<u8>().is_ok())
        .map(|(number, rest)| {
            let rest = rest.trim().trim_end_matches('|').trim();
            let (name, count) = rest.split_once(" (").unwrap_or((rest, ""));
            (number.into(), name.into(), count.into())
        })
        .collect()
}

/// From 40 columns, the narrowest terminal that the workbench draws in.
#[test]
fn a_narrow_report_screen_numbers_every_tab_and_cuts_no_name_count_or_badge() {
    let mut cut = Vec::new();
    for key in TABBED.chars() {
        let mut model = open(GlyphTier::Unicode, key);
        let wide_row =
            tab_row(&frame(&mut model, 250, 24)).unwrap_or_else(|| panic!("no tabs: {key}"));
        let wide = tabs(&wide_row);
        assert!(wide.len() >= 2, "{key}: {wide_row}");
        // `[MODE: ESTIMATE]` and the like, after the last tab.
        let badge = wide_row.rfind('[').map(|at| wide_row[at..].to_owned());
        let badge = badge.filter(|badge| badge.contains(": "));
        let mut names = vec![BTreeSet::new(); wide.len()];
        for width in (40..=250).rev() {
            let shown = frame(&mut model, width, 24);
            let row = tab_row(&shown).unwrap_or_else(|| panic!("{key} at {width}\n{shown}"));
            let narrow = tabs(&row);
            let numbered = narrow.len() == wide.len();
            let counted = narrow
                .iter()
                .zip(&wide)
                .enumerate()
                .all(|(index, (now, all))| {
                    // Only the open tab, here the first, must keep its name.
                    (index > 0 && now.1.is_empty() && now.2.is_empty()) || now.2 == all.2
                });
            let badged = badge
                .as_ref()
                .is_none_or(|badge| row.contains(badge.as_str()));
            for (names, tab) in names.iter_mut().zip(&narrow) {
                names.insert(tab.1.clone());
            }
            if !(numbered && counted && badged) {
                cut.push(format!("Ctrl+K {key} at {width}: {row}"));
                break;
            }
        }
        // A tab has a whole name, a short one or none. A cut one would add more.
        if names.iter().any(|names| names.len() > 3) {
            cut.push(format!("Ctrl+K {key} has cut names: {names:?}"));
        }
    }
    assert!(cut.is_empty(), "{}", cut.join("\n"));
}

#[test]
fn a_narrow_schema_diff_and_import_wizard_name_all_three_tabs() {
    for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
        for (key, names) in NUMBERED {
            let mut model = open(tier, key);
            for opened in 0..3_usize {
                let digit = char::from_digit(opened as u32 + 1, 10).expect("a digit");
                press(&mut model, Action::Insert(digit));
                for width in 40..=130 {
                    let shown = frame(&mut model, width, 24);
                    // All whole names or all short ones, each after its number.
                    let named = (0..2).any(|length| {
                        shown.lines().any(|row| {
                            let mut rest = row;
                            (0..3).all(|index| {
                                let number = index + 1;
                                let name = names[index][length];
                                let tab = if index == opened {
                                    format!("[{number}] {name}")
                                } else {
                                    format!(" {number}  {name}")
                                };
                                let Some(at) = rest.find(&tab) else {
                                    return false;
                                };
                                rest = &rest[at + tab.len()..];
                                true
                            })
                        })
                    });
                    assert!(named, "Ctrl+K {key}, tab {digit} at {width}\n{shown}");
                    if width >= 100 {
                        assert!(shown.contains(names[2][0]), "{shown}");
                    }
                }
            }
        }
    }
}

/// A server with three-digit counts, and two settings that somebody changed.
fn server_config() -> ClusterReport {
    let setting = |n: usize| SettingEntry {
        name: format!("setting_{n:03}"),
        setting: "on".into(),
        unit: None,
        category: "Test".into(),
        context: "user".into(),
        source: "default".into(),
        boot_val: None,
        reset_val: None,
        pending_restart: false,
        is_non_default: n <= 2,
    };
    let extension = |n: usize| AvailableExtension {
        name: format!("extension_{n}"),
        default_version: Some("1.0".into()),
        installed_version: None,
        comment: None,
        upgrade_available: false,
    };
    ClusterReport {
        settings: (1..=390).map(setting).collect(),
        extensions: (1..=120).map(extension).collect(),
        ..ClusterReport::default()
    }
}

/// From 60 columns: with the filter on, the open tab, four numbers and the badge
/// need 53 cells, and more than that is not promised for a narrower terminal.
#[test]
fn server_config_numbers_five_tabs_and_says_when_a_filter_hides_settings() {
    const BADGE: &str = "[Modified-only: ON]";
    let whole = [
        "Settings (390)",
        "HBA Auth (0)",
        "Extensions (120)",
        "Tablespaces (0)",
        "FDWs (0)",
    ];
    let short = [
        "Settings (390)",
        "HBA (0)",
        "Ext (120)",
        "Spaces (0)",
        "FDWs (0)",
    ];
    for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
        let mut model = connected(tier);
        let effects = press(&mut model, chord_action('@').expect("a chord"));
        let [Effect::LoadClusterConfig { request }] = effects[..] else {
            panic!("expected the server config to load: {effects:?}");
        };
        update(
            &mut model,
            Message::ClusterConfigLoaded {
                request,
                result: Box::new(Ok(server_config())),
            },
        );
        for filtered in [false, true, false] {
            for opened in 0..5_usize {
                let digit = char::from_digit(opened as u32 + 1, 10).expect("a digit");
                press(&mut model, Action::Insert(digit));
                let first = if filtered { 60 } else { 40 };
                for width in first..=160 {
                    let shown = frame(&mut model, width, 24);
                    let row = shown
                        .lines()
                        .find(|row| (1..=5).all(|n| row.contains(&format!("[{n}]"))))
                        .unwrap_or_else(|| panic!("a tab is missing at {width}\n{shown}"));
                    let count = |name: &str| {
                        if filtered {
                            name.replace("390", "2")
                        } else {
                            name.to_owned()
                        }
                    };
                    let named = [whole[opened], short[opened]]
                        .iter()
                        .any(|name| row.contains(&format!("[{digit}] {}", count(name))));
                    assert!(named, "tab {digit} at {width}: {row}");
                    assert_eq!(row.contains(BADGE), filtered, "{width}: {row}");
                    // A badge that is off must not leave a part of itself.
                    assert_eq!(row.contains("Mod"), filtered, "{width}: {row}");
                    // The key that switches the filter is named, on or off.
                    assert!(shown.contains("[m] Modified"), "{shown}");
                    if width == 160 {
                        for name in whole {
                            assert!(row.contains(&count(name)), "{row}");
                        }
                    }
                }
            }
            press(&mut model, Action::Insert('m'));
        }
    }
}

fn maintenance_with(notices: Vec<String>, tier: GlyphTier) -> Model {
    let mut model = open(tier, '>');
    press(&mut model, Action::Insert('2'));
    press(&mut model, Action::Insert('d'));
    let effects = press(&mut model, Action::Insert('r'));
    let [Effect::ExecuteMaintenance { request, .. }] = &effects[..] else {
        panic!("expected maintenance to run: {effects:?}");
    };
    let result = MaintenanceResult {
        executed_sql: "VACUUM (VERBOSE, ANALYZE);".into(),
        success: true,
        elapsed_ms: 1.0,
        notices,
        message: "Maintenance completed".into(),
    };
    update(
        &mut model,
        Message::MaintenanceExecuted {
            request: *request,
            result: Box::new(Ok(result)),
        },
    );
    model
}

#[test]
fn every_maintenance_notice_can_be_read_a_page_or_a_row_at_a_time() {
    let page = Action::MovePage(Direction::Down);
    let row = Action::Move(Direction::Down);
    for (tier, width, height, step) in [
        (GlyphTier::Unicode, 80, 24, &page),
        (GlyphTier::Ascii, 60, 20, &page),
        (GlyphTier::Ascii, 80, 24, &row),
        (GlyphTier::Unicode, 40, 12, &page),
    ] {
        let notices = (1..=30)
            .map(|n| format!("pages {n}\n\u{1b}[2J{} {n}<", "\u{6f22}".repeat(30)))
            .collect();
        let mut model = maintenance_with(notices, tier);
        let mut seen = String::new();
        for _ in 0..120 {
            seen.push_str(&frame(&mut model, width, height));
            press(&mut model, step.clone());
        }
        assert!(!seen.contains('\u{1b}'));
        for n in 1..=30 {
            assert!(seen.contains(&format!(" {n}<")), "{n} at {width}x{height}");
        }
        let end = frame(&mut model, width, height);
        assert!(end.contains(" 30<") && end.contains(" of "), "{end}");
        press(&mut model, Action::MoveLineStart);
        assert!(frame(&mut model, width, height).contains("Target: Whole database"));
    }
}

/// What a session holds after `last` notifications.
fn held(last: u64) -> TakenNotifications {
    let kept = u64::try_from(KEPT_NOTIFICATIONS).expect("a small number");
    let dropped = last.saturating_sub(kept);
    TakenNotifications {
        events: (dropped + 1..=last)
            .map(|n| PubSubNotification {
                timestamp: "2026-12-28 06:39:18 UTC".into(),
                channel: "events".into(),
                sender_pid: 118,
                payload: format!("{n}!"),
            })
            .collect(),
        dropped,
    }
}

fn poll(model: &mut Model, notifications: TakenNotifications) {
    let effects = press(model, Action::Insert('r'));
    let [Effect::PollNotifications { request }] = effects[..] else {
        panic!("expected a poll: {effects:?}");
    };
    let ops = model.maintenance_ops.as_ref().expect("the screen");
    let channels = ops.channels.clone();
    update(
        model,
        Message::NotificationsPolled {
            request,
            notifications,
            channels,
        },
    );
}

/// The row that the arrow keys select is on the screen, wherever it is.
#[test]
fn the_selected_notification_is_on_the_screen_at_every_width() {
    let mut hidden = Vec::new();
    for last in [30, 620] {
        let mut model = open(GlyphTier::Ascii, '>');
        let effects = press(&mut model, Action::Insert('l'));
        let [Effect::SubscribeChannel { request, channel }] = &effects[..] else {
            panic!("expected LISTEN: {effects:?}");
        };
        update(
            &mut model,
            Message::ChannelSubscribed {
                request: *request,
                channel: channel.clone(),
                result: Box::new(Ok(())),
            },
        );
        poll(&mut model, held(last));
        for _ in 0..25 {
            press(&mut model, Action::Move(Direction::Down));
        }
        for width in 40..=120 {
            for height in [16, 24] {
                let shown = frame(&mut model, width, height);
                if !shown.contains("> 2026-12-28") {
                    hidden.push(format!("{last} received, {width}x{height}"));
                }
            }
        }
    }
    assert!(hidden.is_empty(), "no selected row: {}", hidden.join("; "));
}

#[test]
fn polling_shows_what_is_held_and_never_twice() {
    let mut model = open(GlyphTier::Ascii, '>');
    for last in [2, 2, 3] {
        poll(&mut model, held(last));
    }
    let shown = frame(&mut model, 100, 30);
    for payload in [" 1!", " 2!", " 3!"] {
        assert_eq!(shown.matches(payload).count(), 1, "{shown}");
    }
    assert!(shown.contains("Total Received: 3"), "{shown}");

    poll(&mut model, held(620));
    let shown = frame(&mut model, 100, 30);
    assert!(shown.contains("Total Received: 620"), "{shown}");
    assert!(shown.contains("120 older ones were dropped"), "{shown}");
}

/// `c` forgets what was read, on the session itself, and keeps what came after it.
#[tokio::test]
async fn cleared_notifications_stay_cleared_on_a_real_session() {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    }
    let target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("the synthetic fixture resolves");
    let session = session::connect(&target, Duration::ZERO)
        .await
        .expect("connects");
    let channel = format!("qa_whole_{}", std::process::id());
    session.listen_channel(&channel).await.expect("LISTEN");
    let send = async |from: u64, to: u64| {
        for n in from..=to {
            let payload = n.to_string();
            session
                .notify_channel(&channel, Some(&payload))
                .await
                .expect("NOTIFY");
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let held = session.notifications().await;
            if held
                .events
                .last()
                .is_some_and(|event| event.payload == to.to_string())
            {
                return held;
            }
            assert!(Instant::now() < deadline, "{to} never arrived");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let read = send(1, 510).await;
    assert_eq!(
        (read.received(), read.dropped, read.events.len()),
        (510, 10, 500)
    );
    assert_eq!(session.notifications().await, read, "reading takes nothing");

    send(511, 512).await;
    session.forget_notifications(read.received());
    let left = session.notifications().await;
    let payloads: Vec<_> = left
        .events
        .iter()
        .map(|event| event.payload.as_str())
        .collect();
    assert_eq!((payloads, left.dropped), (vec!["511", "512"], 0));
}
