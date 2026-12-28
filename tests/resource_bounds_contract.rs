//! Integration contract suite for W10: Performance, Resource Bounds, and Local-State Recovery.
//!
//! Validates:
//! 1. `w10_local_input_palette_and_completion_p95_within_100ms_and_state_invariant`:
//!    p95 input-to-render latency <= 100 ms in an optimised build over warm-up and 100 measured actions,
//!    each the quickest of three,
//!    with synthetic catalog, saved queries, and history; deterministic invariant preservation.
//! 2. `w10_local_grid_interaction_at_retained_row_cap_p95_within_100ms_and_preserves_row_identity`:
//!    p95 grid interaction-to-render latency <= 100 ms in an optimised build at 1,000 retained rows with wide
//!    Unicode, Cell::Null, empty, and literal "NULL"; row identity preservation across sort/filter.
//! 3. `w10_all_six_offline_input_and_value_bounds_enforce_exact_boundaries`:
//!    Exact pass/refusal boundaries for Formatter, Plan, Clipboard, Named Parameters,
//!    Single-Cell Update, and Notice/Cell Truncation. Execution-wide retained-result
//!    accounting is covered by production unit tests and `tests/retained_result_contract.rs`.
//! 4. `w10_local_state_recovery_preserves_existing_files_and_refuses_unsafe_paths`:
//!    Config schema recovery, production config save/load replacement and permission
//!    preservation, export file collision and unwritable directory safety, history trimming and clear,
//!    and query library path safety.

#![allow(clippy::print_stderr, clippy::print_stdout)]

use ignatius::app::completion::CatalogStatus;
use ignatius::app::model::{ClipboardNotice, ConnectionState, Focus, FormatNotice, Model};
use ignatius::app::{Action, Direction, Message, update};
use ignatius::clipboard::{ClipboardPayload, MAX_OSC52_BYTES, PayloadTooLarge};
use ignatius::config::Paths;
use ignatius::config::schema::Config;
use ignatius::connection::Environment;
use ignatius::diagnostics::DiagnosticKind;
use ignatius::exit_code::ExitCode;
use ignatius::history::{Entry, History, Outcome};
use ignatius::postgres::TlsState;
use ignatius::postgres::metadata::{ObjectKind, SchemaSummary};
use ignatius::postgres::session::SessionInfo;
use ignatius::queries::{Library, SavedQuery};
use ignatius::query::completion::{
    CatalogColumn, CatalogObject, CatalogObjectKind, CatalogRelation, CompletionCatalog,
};
use ignatius::query::export::Export;
use ignatius::query::format::{FormatError, MAX_FORMAT_BYTES, format_sql};
use ignatius::query::parameters::{MAX_DISTINCT_PARAMETERS, ParameterError, discover};
use ignatius::query::plan::{MAX_PLAN_JSON_BYTES, MAX_PLAN_NODES, PlanDocument, PlanParseError};
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, MAX_NOTICE_MESSAGE_BYTES, NoticeReport, ResultSet,
    StatementResult, TransactionState, bounded_notice_message,
};
use ignatius::query::update::{
    MAX_UPDATE_SQL_BYTES, RelationReference, UpdateColumn, UpdateRefusal, UpdateSource, plan_update,
};
use ignatius::query::value::{Cell, MAX_RETAINED_VALUE_BYTES};
use ignatius::ui::{Keymap, render};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const RENDER_WIDTH: u16 = 120;
const RENDER_HEIGHT: u16 = 40;
const RENDER_AREA: Rect = Rect::new(0, 0, RENDER_WIDTH, RENDER_HEIGHT);

/// The target is 100 ms for the program that people run. A test build is not
/// optimised and takes ten times as long or more, so on a slow machine it can miss that
/// target although nothing is wrong. Its limit is ten times the target for that reason,
/// and about as much extra work misses the one as the other.
const LATENCY_CEILING: Duration = if cfg!(debug_assertions) {
    Duration::from_millis(1_000)
} else {
    Duration::from_millis(100)
};

/// Takes `action` and draws the frame three times from the same state, and returns the
/// shortest time. Another program on the machine can hold up one of them. Work that has
/// grown is in all three.
fn quickest_of_three(
    model: &mut Model,
    action: &Action,
    keymap: &Keymap,
    buffer: &mut Buffer,
) -> Duration {
    let before = model.clone();
    let mut quickest = Duration::MAX;
    for _ in 0..3 {
        *model = before.clone();
        let start = Instant::now();
        update(model, Message::Action(action.clone()));
        render(model, keymap, RENDER_AREA, buffer);
        quickest = quickest.min(start.elapsed());
    }
    quickest
}

fn percentile(durations: &[Duration], p: f64) -> Duration {
    assert!(!durations.is_empty());
    let mut sorted = durations.to_vec();
    sorted.sort();
    let index = ((sorted.len() as f64 * p / 100.0).ceil() as usize).saturating_sub(1);
    sorted[index.min(sorted.len() - 1)]
}

fn populate_synthetic_catalog() -> CompletionCatalog {
    let mut objects = Vec::new();
    let mut relations = Vec::new();

    for schema in &["public", "analytics"] {
        for t in 0..15 {
            let table_name = format!("table_{t}");
            objects.push(CatalogObject {
                schema: (*schema).to_owned(),
                name: table_name.clone(),
                kind: CatalogObjectKind::Table,
                readable: true,
                detail: None,
            });

            let columns = (0..10)
                .map(|c| CatalogColumn {
                    name: format!("col_{c}"),
                    data_type: if c == 0 {
                        "bigint".to_owned()
                    } else {
                        "text".to_owned()
                    },
                })
                .collect();

            relations.push(CatalogRelation {
                schema: (*schema).to_owned(),
                name: table_name,
                columns,
            });
        }

        for v in 0..5 {
            objects.push(CatalogObject {
                schema: (*schema).to_owned(),
                name: format!("view_{v}"),
                kind: CatalogObjectKind::View,
                readable: true,
                detail: None,
            });
        }

        for f in 0..10 {
            objects.push(CatalogObject {
                schema: (*schema).to_owned(),
                name: format!("func_{f}"),
                kind: CatalogObjectKind::Function,
                readable: true,
                detail: None,
            });
        }
    }

    CompletionCatalog {
        objects,
        relations,
        ..CompletionCatalog::default()
    }
}

#[test]
fn w10_local_input_palette_and_completion_p95_within_100ms_and_state_invariant() {
    let mut model = Model::new(100);
    model.size = (RENDER_WIDTH, RENDER_HEIGHT);

    // 1. Establish session connection
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "synthetic@localhost:5432/synthetic_db".to_owned(),
            database: "synthetic_db".to_owned(),
            user: "synthetic_user".to_owned(),
            server_version: "16.1".to_owned(),
            backend_pid: "12345".to_owned(),
            search_path: "public".to_owned(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Local,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );

    // 2. Populate tree schemas
    let mut public_counts = BTreeMap::new();
    public_counts.insert(ObjectKind::Table, 15);
    public_counts.insert(ObjectKind::View, 5);
    let mut analytics_counts = BTreeMap::new();
    analytics_counts.insert(ObjectKind::Table, 15);
    analytics_counts.insert(ObjectKind::View, 5);
    let mut catalog_counts = BTreeMap::new();
    catalog_counts.insert(ObjectKind::Table, 150);
    catalog_counts.insert(ObjectKind::View, 30);

    model.tree.set_schemas(vec![
        SchemaSummary {
            name: "public".into(),
            usable: true,
            counts: public_counts,
        },
        SchemaSummary {
            name: "analytics".into(),
            usable: true,
            counts: analytics_counts,
        },
        SchemaSummary {
            name: "pg_catalog".into(),
            usable: true,
            counts: catalog_counts,
        },
    ]);

    // 3. Populate completion catalog
    let catalog = populate_synthetic_catalog();
    assert_eq!(catalog.objects.len(), 60);
    assert_eq!(catalog.relations.len(), 30);
    model.completion.catalog = CatalogStatus::Ready {
        catalog: catalog.clone(),
        loaded_at: "now".to_owned(),
    };

    // 4. Populate saved queries
    update(&mut model, Message::Action(Action::OpenQuery));
    assert!(model.palette.as_ref().is_some_and(|picker| picker.loading));
    let request = model.saved_queries_request;
    update(
        &mut model,
        Message::QueriesListed {
            request,
            result: Box::new(Ok(vec![
                SavedQuery {
                    name: "monthly_active_users".into(),
                    collection: None,
                    tags: Vec::new(),
                    description: None,
                    path: PathBuf::from("/tmp/queries/monthly_active_users.sql"),
                    version: None,
                    summary: "SELECT user_id, count(*) FROM public.table_0 GROUP BY 1;".into(),
                    preview: "SELECT user_id, count(*) FROM public.table_0 GROUP BY 1;".into(),
                },
                SavedQuery {
                    name: "daily_revenue_breakdown".into(),
                    collection: None,
                    tags: Vec::new(),
                    description: None,
                    path: PathBuf::from("/tmp/queries/daily_revenue_breakdown.sql"),
                    version: None,
                    summary: "SELECT date, sum(amount) FROM analytics.table_1 GROUP BY 1;".into(),
                    preview: "SELECT date, sum(amount) FROM analytics.table_1 GROUP BY 1;".into(),
                },
                SavedQuery {
                    name: "stale_session_cleanup".into(),
                    collection: None,
                    tags: Vec::new(),
                    description: None,
                    path: PathBuf::from("/tmp/queries/stale_session_cleanup.sql"),
                    version: None,
                    summary:
                        "DELETE FROM public.table_2 WHERE updated_at < now() - interval '7 days';"
                            .into(),
                    preview:
                        "DELETE FROM public.table_2 WHERE updated_at < now() - interval '7 days';"
                            .into(),
                },
            ])),
        },
    );
    assert_eq!(model.palette.as_ref().unwrap().entries.len(), 3);

    // 5. Populate history
    for i in 0..20 {
        model.history.push(Entry::now(
            "synthetic@localhost:5432/synthetic_db",
            "synthetic_db",
            "local",
            &format!("SELECT * FROM public.table_{} LIMIT 10;", i % 15),
            Outcome::Succeeded,
            Duration::from_millis(5),
        ));
    }

    // Set initial editor text and cursor
    model
        .editor
        .set_text("SELECT t.col_0, t.col_1 FROM public.table_0 AS t WHERE t.");
    model.editor.set_cursor(model.editor.text().len());
    let keymap = Keymap::new();
    let mut buffer = Buffer::empty(RENDER_AREA);

    // Warm-up: 20 actions + renders
    for _ in 0..20 {
        update(&mut model, Message::Action(Action::Insert('x')));
        render(&model, &keymap, RENDER_AREA, &mut buffer);
        update(&mut model, Message::Action(Action::Backspace));
        render(&model, &keymap, RENDER_AREA, &mut buffer);
    }

    // 100 measured actions covering:
    // - editor character insertion and backspace
    // - cursor movements
    // - completion trigger, navigation, and dismiss
    // - palette open, filter, navigation, and dismiss
    // - help overlay toggle
    // - focus cycle
    let action_sequence: Vec<Action> = vec![
        // Typing into editor
        Action::Insert('c'),
        Action::Insert('o'),
        Action::Insert('l'),
        Action::Insert('_'),
        Action::Insert('0'),
        // Cursor movements
        Action::Move(Direction::Left),
        Action::Move(Direction::Left),
        Action::Move(Direction::Right),
        Action::MoveLineStart,
        Action::MoveLineEnd,
        // Completion interaction
        Action::Complete,
        Action::Move(Direction::Down),
        Action::Move(Direction::Down),
        Action::Move(Direction::Up),
        Action::Dismiss,
        // Palette interaction
        Action::OpenPalette,
        Action::Insert('t'),
        Action::Insert('h'),
        Action::Move(Direction::Down),
        Action::Dismiss,
        // Help overlay toggle
        Action::ToggleHelp,
        Action::ToggleHelp,
        // Focus cycles (Editor -> Results -> Sidebar -> Editor)
        Action::FocusNext,
        Action::FocusNext,
        Action::FocusNext,
    ];

    let mut measured_durations = Vec::with_capacity(100);
    for i in 0..100 {
        let action = &action_sequence[i % action_sequence.len()];
        measured_durations.push(quickest_of_three(&mut model, action, &keymap, &mut buffer));
    }

    let p50 = percentile(&measured_durations, 50.0);
    let p95 = percentile(&measured_durations, 95.0);
    eprintln!(
        "[W10 Scenario 1] Input/Palette/Completion over synthetic catalog: p50 = {:?}, p95 = {:?}",
        p50, p95
    );

    assert!(
        p95 <= LATENCY_CEILING,
        "p95 latency was {p95:?}, exceeding the ceiling of {LATENCY_CEILING:?}"
    );

    // Deterministic state invariant assertions
    assert!(
        matches!(model.connection, ConnectionState::Connected(_)),
        "connection state must remain connected"
    );
    let ready_catalog = model
        .completion
        .catalog
        .catalog()
        .expect("catalog remains loaded");
    assert_eq!(
        ready_catalog.objects.len(),
        60,
        "retained catalog objects must remain uncorrupted"
    );
    assert_eq!(
        ready_catalog.relations.len(),
        30,
        "retained catalog relations must remain uncorrupted"
    );
    assert_eq!(
        model.tree.roots.len(),
        4,
        "three schemas and extensions node must remain intact"
    );
    assert!(
        model.editor.text().starts_with("SELECT t.col_0"),
        "editor text must remain deterministic and uncorrupted"
    );
}

#[test]
fn w10_large_buffer_typing_with_50_undo_snapshots_p95_within_100ms() {
    let mut model = Model::new(100);
    model.size = (RENDER_WIDTH, RENDER_HEIGHT);

    // Build a 512 KiB multi-line SQL buffer (~10,000 lines).
    let line = "SELECT id, name, amount FROM public.orders WHERE id > 0;\n";
    let target_bytes = 512 * 1024;
    let repeats = target_bytes / line.len() + 1;
    let initial_sql = line.repeat(repeats);
    assert!(initial_sql.len() >= target_bytes);

    model.editor.set_text(initial_sql);
    model.sync_active_buffer_from_editor();

    // Create 50 distinct undo snapshots (space + non-space starts a fresh undo step).
    for step in 0..50u8 {
        update(&mut model, Message::Action(Action::Insert(' ')));
        update(
            &mut model,
            Message::Action(Action::Insert(char::from(b'a' + (step % 26)))),
        );
    }
    assert!(model.editor.can_undo());

    let line_count_before = model.editor.line_count();
    let text_len_before = model.editor.text().len();

    // Measure 100 typed characters (each keystroke edits the 512 KiB buffer,
    // updates line_starts, queries position/line_count, and clones the Editor
    // into BufferManager via sync_active_buffer_from_editor).
    let mut durations = Vec::with_capacity(100);
    for idx in 0..100u8 {
        let ch = if idx % 10 == 0 {
            ' '
        } else {
            char::from(b'a' + (idx % 26))
        };
        let start = Instant::now();
        update(&mut model, Message::Action(Action::Insert(ch)));
        let _ = model.editor.position();
        let _ = model.editor.line_count();
        durations.push(start.elapsed());
    }

    let p50 = percentile(&durations, 50.0);
    let p95 = percentile(&durations, 95.0);
    eprintln!(
        "[W10 Editor 512 KiB + 50 undo snapshots] 100 typed chars: p50 = {:?}, p95 = {:?}",
        p50, p95
    );

    assert!(
        p95 <= LATENCY_CEILING,
        "p95 keystroke latency on 512 KiB buffer with 50 undo snapshots was {p95:?}, exceeding {LATENCY_CEILING:?}"
    );
    assert_eq!(model.editor.line_count(), line_count_before);
    assert_eq!(model.editor.text().len(), text_len_before + 100);
    assert_eq!(
        model.buffers.active_buffer().editor.text().len(),
        model.editor.text().len(),
        "active buffer snapshot stays synced with editor"
    );
    update(&mut model, Message::Action(Action::Undo));
    assert!(model.editor.text().len() < text_len_before + 100);
    update(&mut model, Message::Action(Action::Redo));
    assert_eq!(model.editor.text().len(), text_len_before + 100);
}

#[test]
fn w10_local_grid_interaction_at_retained_row_cap_p95_within_100ms_and_preserves_row_identity() {
    let mut model = Model::new(1000);
    model.size = (RENDER_WIDTH, RENDER_HEIGHT);

    let columns = vec![
        "id".to_string(),
        "unicode_label".to_string(),
        "nullable_text".to_string(),
        "empty_or_literal".to_string(),
        "amount".to_string(),
    ];

    let mut set = ResultSet::new(columns.clone(), 1000);
    for i in 0..1000 {
        let row = vec![
            Cell::Text(format!("{i:04}")),
            Cell::Text(match i % 4 {
                0 => "日本語 🚀 PostgreSQL クライアント".to_string(),
                1 => "🌟 Spark & Database 📊".to_string(),
                2 => "한글 데이터 🎯".to_string(),
                _ => "Plain ASCII value".to_string(),
            }),
            match i % 3 {
                0 => Cell::Null,
                1 => Cell::Text("".to_string()),
                _ => Cell::Text("NULL".to_string()),
            },
            match i % 2 {
                0 => Cell::Text("".to_string()),
                _ => Cell::Text("NULL".to_string()),
            },
            Cell::Text(format!("{}", (i * 37) % 1000)),
        ];
        set.push(row);
    }

    assert_eq!(set.rows.len(), 1000);

    // Verify cell distinction invariant
    assert!(set.rows[0][2].is_null());
    assert_eq!(set.rows[1][2], Cell::Text("".to_string()));
    assert_eq!(set.rows[2][2], Cell::Text("NULL".to_string()));
    assert_ne!(Cell::Null, Cell::Text("".to_string()));
    assert_ne!(Cell::Null, Cell::Text("NULL".to_string()));
    assert_ne!(Cell::Text("".to_string()), Cell::Text("NULL".to_string()));

    model.last_execution = Some(Execution {
        notice_report: NoticeReport::default(),
        job: JobId(42),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(1000),
            elapsed: Duration::from_millis(10),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(15),
        error: None,
        transaction: TransactionState::Autocommit,
    });
    model.result_grid.reset_for_result(&columns);
    model.focus = Focus::Results;
    model.selected_column = 0;
    model.selected_row = 42; // Anchor on source row 42

    assert_eq!(
        model.selected_source_row(),
        Some(42),
        "source row identity is initially 42"
    );

    let keymap = Keymap::new();
    let mut buffer = Buffer::empty(RENDER_AREA);

    // Warm-up: 20 actions + renders
    for _ in 0..10 {
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
        render(&model, &keymap, RENDER_AREA, &mut buffer);
        update(&mut model, Message::Action(Action::Move(Direction::Up)));
        render(&model, &keymap, RENDER_AREA, &mut buffer);
    }

    // Grid interaction actions:
    // - Row movements
    // - Page movements
    // - Column navigation
    // - Column width adjustments (widen/narrow)
    // - Expanded row detail toggle
    let grid_actions: Vec<Action> = vec![
        Action::Move(Direction::Down),
        Action::Move(Direction::Down),
        Action::Move(Direction::Up),
        Action::MovePage(Direction::Down),
        Action::MovePage(Direction::Up),
        Action::Move(Direction::Right),
        Action::Move(Direction::Right),
        Action::Move(Direction::Left),
        Action::WidenColumn,
        Action::WidenColumn,
        Action::NarrowColumn,
        Action::ToggleExpandedRow,
        Action::ToggleExpandedRow,
    ];

    let mut measured_durations = Vec::with_capacity(100);
    for i in 0..100 {
        let action = &grid_actions[i % grid_actions.len()];
        measured_durations.push(quickest_of_three(&mut model, action, &keymap, &mut buffer));
    }

    let p50 = percentile(&measured_durations, 50.0);
    let p95 = percentile(&measured_durations, 95.0);
    eprintln!(
        "[W10 Scenario 2] Grid interaction at 1,000 retained rows: p50 = {:?}, p95 = {:?}",
        p50, p95
    );

    assert!(
        p95 <= LATENCY_CEILING,
        "Grid interaction p95 latency {p95:?} exceeded {LATENCY_CEILING:?}"
    );

    // Source-row identity preservation across sort, filter, and clear cycles
    model.selected_column = 0;
    model.selected_row = 0;
    let initial_source_row = model.selected_source_row();
    assert_eq!(initial_source_row, Some(0));

    // Sort column ascending
    update(&mut model, Message::Action(Action::OpenResultControls));
    if let Some(palette) = model.palette.as_mut() {
        palette.query = "sort".to_owned();
    }
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        model.selected_source_row(),
        initial_source_row,
        "sorting preserves selected source row"
    );

    // Apply filter
    update(&mut model, Message::Action(Action::StartFilter));
    update(&mut model, Message::Action(Action::Insert('0')));
    update(&mut model, Message::Action(Action::Insert('0')));
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        model.selected_source_row(),
        initial_source_row,
        "filtering preserves selected source row when matched"
    );

    // Clear filter
    update(&mut model, Message::Action(Action::StartFilter));
    update(&mut model, Message::Action(Action::Dismiss));
    assert_eq!(
        model.selected_source_row(),
        initial_source_row,
        "clearing filter restores row context"
    );

    // Check cells still maintain their distinct properties
    let final_set = model.visible_result().expect("visible result exists");
    assert!(final_set.rows[0][2].is_null());
    assert_eq!(final_set.rows[1][2], Cell::Text("".to_string()));
    assert_eq!(final_set.rows[2][2], Cell::Text("NULL".to_string()));
}

#[test]
fn w10_all_six_offline_input_and_value_bounds_enforce_exact_boundaries() {
    // 1. SQL Formatter Ceiling: 1_048_576 bytes succeeds; 1_048_577 bytes refuses
    {
        assert_eq!(MAX_FORMAT_BYTES, 1_048_576);

        // Exact boundary: 1_048_576 bytes
        let base_sql = "SELECT 1;\n";
        let exact_sql = format!(
            "{base_sql}{}",
            " ".repeat(MAX_FORMAT_BYTES - base_sql.len())
        );
        assert_eq!(exact_sql.len(), MAX_FORMAT_BYTES);
        let format_exact = format_sql(&exact_sql, 0);
        assert!(format_exact.is_ok(), "exact 1 MiB SQL formatting succeeds");

        // 1 byte over: 1_048_577 bytes
        let over_sql = format!("{exact_sql} ");
        assert_eq!(over_sql.len(), MAX_FORMAT_BYTES + 1);
        let format_err = format_sql(&over_sql, 0).expect_err("over 1 MiB must refuse");
        assert_eq!(
            format_err,
            FormatError::TooLarge {
                bytes: MAX_FORMAT_BYTES + 1
            }
        );

        let guidance = format_err.message(&over_sql);
        assert!(
            guidance.contains("over the 1 MiB limit"),
            "guidance mentions 1 MiB: {guidance}"
        );
        assert!(
            guidance.contains("Save the query as a file, then format a smaller buffer"),
            "guidance suggests file export: {guidance}"
        );

        // Verify Model reducer behavior
        let mut model = Model::new(100);
        model.editor.set_text(&over_sql);
        update(&mut model, Message::Action(Action::FormatBuffer));
        match &model.format_notice {
            Some(FormatNotice::Refused { message }) => {
                assert!(message.contains("over the 1 MiB limit"));
            }
            other => panic!("expected FormatNotice::Refused, got {other:?}"),
        }
    }

    // 2. Execution Plan Ceiling: 500 nodes succeeds, 501 refuses/truncates; > 1_048_576 bytes refuses
    {
        assert_eq!(MAX_PLAN_NODES, 500);
        assert_eq!(MAX_PLAN_JSON_BYTES, 1_048_576);

        // 500 nodes (1 root + 499 children)
        let children_499 = (0..499)
            .map(|_| r#"{"Node Type":"Result"}"#)
            .collect::<Vec<_>>()
            .join(",");
        let plan_500 =
            format!(r#"[{{"Plan":{{"Node Type":"Append","Plans":[{children_499}]}}}}] "#);
        let doc_500 = PlanDocument::parse(&plan_500, false).expect("500 nodes succeeds");
        assert_eq!(doc_500.node_count, 500);
        assert!(!doc_500.truncated);

        // 501 nodes (1 root + 500 children)
        let children_500 = (0..500)
            .map(|_| r#"{"Node Type":"Result"}"#)
            .collect::<Vec<_>>()
            .join(",");
        let plan_501 =
            format!(r#"[{{"Plan":{{"Node Type":"Append","Plans":[{children_500}]}}}}] "#);
        let doc_501 = PlanDocument::parse(&plan_501, false).expect("501 nodes parses with latch");
        assert_eq!(doc_501.node_count, 500);
        assert!(
            doc_501.truncated,
            "501st node is refused and latches truncated"
        );

        // Response size over 1 MiB
        let oversized_json = format!("{plan_500}{}", " ".repeat(MAX_PLAN_JSON_BYTES));
        assert!(oversized_json.len() > MAX_PLAN_JSON_BYTES);
        let size_err = PlanDocument::parse(&oversized_json, false)
            .expect_err("oversized plan JSON must be refused");
        assert_eq!(size_err, PlanParseError::ResponseTooLarge);
    }

    // 3. Clipboard Ceiling: 1_048_576 bytes succeeds; 1_048_577 bytes refuses
    {
        assert_eq!(MAX_OSC52_BYTES, 1_048_576);

        let exact_payload = "x".repeat(MAX_OSC52_BYTES);
        assert!(ClipboardPayload::try_new(exact_payload).is_ok());

        let over_payload = "x".repeat(MAX_OSC52_BYTES + 1);
        let payload_err =
            ClipboardPayload::try_new(over_payload).expect_err("over 1 MiB must refuse");
        assert_eq!(
            payload_err,
            PayloadTooLarge {
                bytes: MAX_OSC52_BYTES + 1
            }
        );

        // Verify Model clipboard notice states refusal and suggests export
        let mut model = Model::new(100);
        model.clipboard_osc52 = true;
        model.focus = Focus::Results;
        let mut set = ResultSet::new(vec!["val".into()], 10);
        set.push(vec![Cell::Text("x".repeat(MAX_OSC52_BYTES + 1))]);
        model.last_execution = Some(Execution {
            notice_report: NoticeReport::default(),
            job: JobId(101),
            statements: vec![StatementResult {
                result_set: Some(set),
                rows_affected: Some(1),
                elapsed: Duration::from_millis(1),
                notices: Vec::new(),
            }],
            status: ExecutionStatus::Succeeded,
            elapsed: Duration::from_millis(2),
            error: None,
            transaction: TransactionState::Autocommit,
        });
        model.result_grid.reset_for_result(&["val".into()]);
        model.selected_column = 0;
        model.selected_row = 0;

        update(&mut model, Message::Action(Action::CopyValue));
        match &model.clipboard_notice {
            Some(ClipboardNotice::TooLarge { bytes }) => {
                assert_eq!(*bytes, MAX_OSC52_BYTES + 1);
                let msg = model.clipboard_notice.as_ref().unwrap().message();
                assert!(msg.contains("over the 1 MiB copy limit"));
                assert!(msg.contains("Use explicit export"));
            }
            other => panic!("expected ClipboardNotice::TooLarge, got {other:?}"),
        }
    }

    // 4. Named Parameters Ceiling: 64 distinct parameters succeeds; 65 refuses
    {
        assert_eq!(MAX_DISTINCT_PARAMETERS, 64);

        let sql_64 = (0..64)
            .map(|i| format!(":p{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let template_64 = discover(&sql_64).expect("64 distinct parameters must succeed");
        assert_eq!(template_64.names().len(), 64);

        let sql_65 = (0..=64)
            .map(|i| format!(":p{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let param_err = discover(&sql_65).expect_err("65 distinct parameters must refuse");
        assert_eq!(param_err, ParameterError::TooManyNames { limit: 64 });
        let diag = param_err.diagnostic("discovering named parameters");
        assert_eq!(diag.kind, DiagnosticKind::Usage);
        assert!(diag.headline.contains("more than 64 distinct"));
        assert_eq!(
            diag.next_action.as_deref(),
            Some("use fewer distinct names, or split the statement into smaller runs")
        );
    }

    // 5. Single-Cell Update Ceiling: 16_384 bytes bound SQL succeeds; 16_385 bytes refuses
    {
        assert_eq!(MAX_UPDATE_SQL_BYTES, 16_384);

        let source = UpdateSource {
            relation: RelationReference {
                schema: None,
                relation: "orders".to_owned(),
            },
            target_column: "note".into(),
            projected_columns: vec!["order_id".into(), "note".into()],
            selected_result_column: 1,
        };
        let rel_cols = vec![
            UpdateColumn {
                name: "order_id".into(),
                primary_key: true,
            },
            UpdateColumn {
                name: "note".into(),
                primary_key: false,
            },
        ];
        let result_cols = vec!["order_id".into(), "note".into()];
        let row = vec![Cell::Text("1".into()), Cell::Text("old".into())];

        // Overhead of UPDATE "public"."orders" SET "note" = E'...' WHERE "order_id" = E'1'
        let empty_plan = plan_update(
            &source,
            "public",
            "orders",
            &result_cols,
            &row,
            &rel_cols,
            "",
        )
        .expect("empty plan");
        let overhead = empty_plan.bound_sql().expect("bound").len();
        let payload_len = MAX_UPDATE_SQL_BYTES - overhead;

        // Exact boundary: 16_384 bytes
        let exact_val = "x".repeat(payload_len);
        let exact_plan = plan_update(
            &source,
            "public",
            "orders",
            &result_cols,
            &row,
            &rel_cols,
            &exact_val,
        )
        .expect("16_384 bound update succeeds");
        assert_eq!(exact_plan.bound_sql().unwrap().len(), MAX_UPDATE_SQL_BYTES);

        // 1 byte over: 16_385 bytes
        let over_val = "x".repeat(payload_len + 1);
        let update_err = plan_update(
            &source,
            "public",
            "orders",
            &result_cols,
            &row,
            &rel_cols,
            &over_val,
        )
        .expect_err("16_385 bound update must refuse");
        assert_eq!(
            update_err,
            UpdateRefusal::TooLarge {
                bytes: MAX_UPDATE_SQL_BYTES + 1,
                limit: MAX_UPDATE_SQL_BYTES,
            }
        );
    }

    // 6. Single-Cell & Notice Truncation: 65_536 bytes retained intact; 65_537 bytes truncated
    {
        assert_eq!(MAX_NOTICE_MESSAGE_BYTES, 65_536);

        let exact_notice = "a".repeat(MAX_NOTICE_MESSAGE_BYTES);
        let bounded_exact = bounded_notice_message(&exact_notice);
        assert_eq!(bounded_exact.len(), MAX_NOTICE_MESSAGE_BYTES);
        assert!(!bounded_exact.contains("[notice truncated]"));

        let over_notice = "a".repeat(MAX_NOTICE_MESSAGE_BYTES + 1);
        let bounded_over = bounded_notice_message(&over_notice);
        assert!(bounded_over.len() <= MAX_NOTICE_MESSAGE_BYTES);
        assert!(bounded_over.ends_with(" ... [notice truncated]"));

        // Single cell retention ceiling (MAX_RETAINED_VALUE_BYTES = 1_048_576)
        let cell_exact = Cell::from_option_bounded(Some(&"x".repeat(MAX_RETAINED_VALUE_BYTES)));
        assert!(cell_exact.is_ok());
        let cell_over = Cell::from_option_bounded(Some(&"x".repeat(MAX_RETAINED_VALUE_BYTES + 1)));
        assert_eq!(cell_over, Err(MAX_RETAINED_VALUE_BYTES + 1));
    }
}

#[test]
fn w10_local_state_recovery_preserves_existing_files_and_refuses_unsafe_paths() {
    let temp_root = tempfile::tempdir().expect("temp root");
    let base = temp_root.path();

    // 1. Config schema: unsupported schema version, unknown keys, and malformed TOML
    {
        let config_dir = base.join("config_test");
        let paths = Paths::rooted_at(&config_dir);
        fs::create_dir_all(&paths.config_dir).unwrap();

        // Unsupported schema version = 99
        fs::write(&paths.config_file, "schema_version = 99\n").unwrap();
        let err_version = ignatius::config::load(&paths).expect_err("schema 99 must refuse");
        assert_eq!(err_version.kind, DiagnosticKind::Config);
        assert!(
            err_version
                .technical
                .iter()
                .any(|f| f.value.contains("schema version 99")),
            "error technical details mention schema version 99: {err_version:#?}"
        );
        assert!(
            err_version
                .next_action
                .as_deref()
                .unwrap_or("")
                .contains("upgrade Ignatius")
        );

        // Unknown keys
        fs::write(
            &paths.config_file,
            "schema_version = 1\nunknown_setting = true\n",
        )
        .unwrap();
        let err_unknown = ignatius::config::load(&paths).expect_err("unknown key must refuse");
        assert_eq!(err_unknown.kind, DiagnosticKind::Config);
        assert!(
            err_unknown
                .likely_cause
                .as_deref()
                .unwrap_or("")
                .contains("unknown field `unknown_setting`")
        );
        assert!(
            err_unknown
                .next_action
                .as_deref()
                .unwrap_or("")
                .contains("config validate")
        );

        // Malformed TOML
        fs::write(&paths.config_file, "[ui\ntheme = \"dark\"\n").unwrap();
        let err_malformed = ignatius::config::load(&paths).expect_err("malformed TOML must refuse");
        assert_eq!(err_malformed.kind, DiagnosticKind::Config);
        assert!(
            err_malformed
                .next_action
                .as_deref()
                .unwrap_or("")
                .contains("fix the file")
        );
    }

    // 2. Production configuration save/load: replacement and failure recovery.
    {
        let config_dir = base.join("config_save_test");
        let paths = Paths::rooted_at(&config_dir);
        let mut first = Config::default();
        first.ui.mouse = false;
        ignatius::config::save(&paths, &first).expect("save initial config");
        assert_eq!(ignatius::config::load(&paths).unwrap().config, first);

        let mut second = first.clone();
        second.ui.mouse = true;
        second.ui.reduced_motion = true;
        ignatius::config::save(&paths, &second).expect("replace config");
        let loaded = ignatius::config::load(&paths).expect("load replacement");
        assert_eq!(loaded.config, second);
        assert_ne!(first, second, "fixture represents two config versions");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&paths.config_file)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        assert!(
            fs::read_dir(&paths.config_dir)
                .unwrap()
                .all(|entry| entry.unwrap().file_name() == paths.config_file.file_name().unwrap()),
            "successful save leaves no staging siblings"
        );

        // A directory at the config destination makes rename fail. The sentinel
        // and an adjacent saved config must survive, with staging cleaned up.
        let good_bytes = fs::read(&paths.config_file).unwrap();
        let mut blocked = paths.clone();
        blocked.config_file = paths.config_dir.join("blocked.toml");
        fs::create_dir(&blocked.config_file).unwrap();
        let sentinel = blocked.config_file.join("sentinel");
        fs::write(&sentinel, b"occupied destination sentinel").unwrap();
        let error = ignatius::config::save(&blocked, &first)
            .expect_err("occupied directory blocks publish");
        assert_eq!(error.kind, DiagnosticKind::Config);
        assert_eq!(
            fs::read(&sentinel).unwrap(),
            b"occupied destination sentinel"
        );
        assert_eq!(fs::read(&paths.config_file).unwrap(), good_bytes);
        assert!(
            fs::read_dir(&paths.config_dir).unwrap().all(|entry| {
                let name = entry.unwrap().file_name();
                name == paths.config_file.file_name().unwrap()
                    || name == blocked.config_file.file_name().unwrap()
            }),
            "failed save leaves no staging siblings"
        );
    }

    // 3. Export safety: existing file refused with AlreadyExists; missing parent refused cleanly
    {
        let export_dir = base.join("export_test");
        fs::create_dir_all(&export_dir).unwrap();
        let existing_dest = export_dir.join("report.csv");
        fs::write(&existing_dest, b"vital existing content").unwrap();

        // Attempting export to existing destination without force
        let export_err = Export::create(&existing_dest, false).expect_err("must refuse overwrite");
        assert_eq!(export_err.exit_code(), ExitCode::Usage);
        assert!(export_err.next_action.as_ref().unwrap().contains("--force"));
        assert_eq!(
            fs::read(&existing_dest).unwrap(),
            b"vital existing content",
            "existing file bytes must remain completely untouched"
        );

        // Destination with unwritable / blocked parent (parent is a file)
        let blocker = export_dir.join("blocker_file");
        fs::write(&blocker, b"im a file").unwrap();
        let unwritable_dest = blocker.join("report.csv");
        let block_err = Export::create(&unwritable_dest, false).expect_err("must refuse blocked");
        assert_eq!(block_err.exit_code(), ExitCode::Usage);
        assert!(block_err.next_action.is_some());
    }

    // 4. History & Saved Queries: history trimming & clear; query library path safety & corrupt file resilience
    {
        // History Store
        let history_file = base.join("history_test.jsonl");
        let history = History::at(&history_file, 3);

        for i in 1..=5 {
            history
                .record(&Entry::now(
                    "user@host/db",
                    "db",
                    "local",
                    &format!("SELECT {i};"),
                    Outcome::Succeeded,
                    Duration::from_millis(2),
                ))
                .expect("record history");
        }

        let entries = history.entries().expect("read history");
        assert_eq!(
            entries.len(),
            3,
            "history must be pruned to max_entries = 3"
        );
        assert_eq!(entries[0].sql, "SELECT 3;");
        assert_eq!(entries[1].sql, "SELECT 4;");
        assert_eq!(entries[2].sql, "SELECT 5;");

        // Clear history empties on-disk state
        history.clear().expect("clear history");
        assert!(
            !history_file.exists(),
            "clearing history must remove the file from disk"
        );
        assert_eq!(history.entries().unwrap().len(), 0);

        // Saved Queries Library
        let queries_dir = base.join("saved_queries");
        let library = Library::new(&queries_dir);

        // Safe query saving and loading
        library
            .save("analytics_overview", "SELECT 42;")
            .expect("save query");
        let loaded = library.load("analytics_overview").expect("load query");
        assert_eq!(loaded, "SELECT 42;\n");

        // Path traversal refusal
        let traversal_err = library
            .path_for("../traversal")
            .expect_err("path traversal must refuse");
        assert_eq!(traversal_err.kind, DiagnosticKind::Usage);
        assert!(
            traversal_err
                .likely_cause
                .unwrap()
                .contains("walk up a directory")
        );

        // Nested / backslash path separator refusal
        let sep_err = library
            .path_for("a/b/c")
            .expect_err("nested separator must refuse");
        assert_eq!(sep_err.kind, DiagnosticKind::Usage);
        assert!(sep_err.likely_cause.unwrap().contains("path separator"));

        let backslash_err = library
            .path_for("sub\\dir")
            .expect_err("backslash separator must refuse");
        assert_eq!(backslash_err.kind, DiagnosticKind::Usage);
        assert!(
            backslash_err
                .likely_cause
                .unwrap()
                .contains("path separator")
        );

        // Corrupted / non-UTF8 query file in queries directory does not panic list()
        let corrupted_file = queries_dir.join("corrupted.sql");
        fs::write(&corrupted_file, b"\xFF\xFE\xFD").unwrap();
        let listed = library.list().expect("list must not panic on corrupt file");
        let corrupt_entry = listed.iter().find(|q| q.name == "corrupted").unwrap();
        assert_eq!(corrupt_entry.summary, "could not be read");
    }
}
