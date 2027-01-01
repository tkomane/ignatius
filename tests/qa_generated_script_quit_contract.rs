//! QA contract: replacing editor text with a generated or overlay script keeps the
//! saved baseline, so quit and tab-close guards still protect the editor until the
//! user saves or undoes back to a clean baseline.
//!
//! Pure state-machine tests drive every overlay replacement route through `update`
//! and `render_to_string`. The Unix terminal test opens the real client in a PTY
//! against `IGNATIUS_TEST_PG_URI` (skipping cleanly when unset).

#![allow(clippy::print_stderr)]

use ignatius::activity::{BackendProcess, DatabaseHealthMetrics, ServerActivitySnapshot};
use ignatius::advisor::{AdvisorReport, RedundantIndex, RedundantReason};
use ignatius::app::message::Effect;
use ignatius::app::model::{IndexAdvisorState, QueryPerformanceState};
use ignatius::app::tree::{Node, NodeKind};
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::audit::{
    RlsPolicyEntry, RoleAuditEntry, SecurityAuditSnapshot, TableGrantEntry, TableRlsAudit,
};
use ignatius::config::ThemeChoice;
use ignatius::connection::Environment;
use ignatius::ddl::canonical_drop_statement;
use ignatius::history::{Entry, Outcome, Recorded};
use ignatius::migration::{ColumnDef, SchemaDiff, TableDef};
use ignatius::perf::{PerformanceSortOrder, QueryPerformanceSnapshot, StatStatementEntry};
use ignatius::postgres::metadata::{Definition, DefinitionSource, ObjectKind, ObjectSummary};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::queries::{Library, SavedQueryRevision, SavedQueryWrite};
use ignatius::replication::{
    PublicationSummary, ReplicationReport, ReplicationSlotSummary, SlotRiskSeverity,
};
use ignatius::routine::{RoutineKind, RoutineSignature};
use ignatius::transfer::{ImportColumnMapping, ImportPreview};
use ignatius::ui::layout::render_to_string;
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use std::time::Duration;

const ONE_DRAFT_QUIT: &str = "1 draft is not saved.";
const ONE_DRAFT_CLOSE: &str = "1 draft is not saved. Close again to drop it.";

fn workbench() -> Model {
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
    model.focus = Focus::Editor;
    model
}

fn with_selected_table(saved_sql: Option<&str>) -> Model {
    let mut model = workbench();
    model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "orders".into(),
        readable: true,
        detail: None,
    }))];
    if let Some(sql) = saved_sql {
        model.editor.set_text(sql);
        model.sync_active_buffer_from_editor();
    }
    model
}

fn press(model: &mut Model, action: Action) -> Vec<Effect> {
    update(model, Message::Action(action))
}

fn paste(model: &mut Model, sql: &str) {
    model.focus = Focus::Editor;
    update(model, Message::Pasted(sql.into()));
}

fn screen(model: &Model) -> String {
    let (width, height) = model.size;
    render_to_string(model, &Keymap::new(), &model.presentation, width, height)
}

fn normalized_screen(model: &Model) -> String {
    screen(model)
        .replace(['|', '\u{2502}', '\u{2503}', '+'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn assert_quit_prompts_and_stays(model: &mut Model, label: &str) {
    let first = press(model, Action::Quit);
    assert!(
        first.is_empty(),
        "{label}: expected first quit to stay, got {first:?}"
    );
    let words = normalized_screen(model);
    for needed in [ONE_DRAFT_QUIT, "quit again", "Esc to stay"] {
        assert!(
            words.contains(needed),
            "{label}: missing {needed:?}\n{words}"
        );
    }
    press(model, Action::Dismiss);
}

fn assert_close_prompts_and_stays(model: &mut Model, label: &str) {
    let before = model.buffers.count();
    press(model, Action::CloseEditorBuffer);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some(ONE_DRAFT_CLOSE),
        "{label}: close should warn about the replacement script"
    );
    assert_eq!(
        model.buffers.count(),
        before,
        "{label}: close should keep the tab open until confirmed"
    );
    press(model, Action::Dismiss);
}

fn save_to_library(model: &mut Model, library: &Library, name: &str) -> SavedQueryRevision {
    press(model, Action::SaveQuery);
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
        panic!("expected Effect::SaveQuery");
    };
    let path = library.save(&name, &sql).expect("write saved query");
    let listed = library.list().expect("list saved queries");
    let version = listed
        .iter()
        .find(|saved| saved.path == path)
        .and_then(|saved| saved.version)
        .expect("saved query version");
    let revision = SavedQueryRevision { path, version };
    let written = SavedQueryWrite::Saved {
        revision: revision.clone(),
        recovery: None,
    };
    update(
        model,
        Message::QuerySaved {
            name,
            source,
            request,
            result: Box::new(Ok(written)),
        },
    );
    revision
}

fn definition_of(name: &str) -> Definition {
    Definition {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: name.to_owned(),
        source: DefinitionSource::Assembled,
        text: "    id bigint NOT NULL,\n    total numeric(12,2) NOT NULL".to_owned(),
        drop_statement: canonical_drop_statement(ObjectKind::Table, "public", name, None),
    }
}

fn load_definition_into_editor(model: &mut Model, name: &str) {
    let effects = press(model, Action::ShowDefinition);
    let Effect::LoadDefinition { request, .. } = &effects[0] else {
        panic!("expected LoadDefinition, got {effects:?}");
    };
    let request = *request;
    update(
        model,
        Message::DefinitionLoaded {
            request,
            result: Box::new(Ok(definition_of(name))),
        },
    );
    press(model, Action::Insert('e'));
}

fn activity_snapshot() -> ServerActivitySnapshot {
    ServerActivitySnapshot {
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
            pid: 14201,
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
            query: "SELECT * FROM orders;".into(),
            blocked_by: Vec::new(),
            lock_summary: None,
            is_self: false,
        }],
        truncated_from: None,
    }
}

fn audit_snapshot() -> SecurityAuditSnapshot {
    SecurityAuditSnapshot {
        roles: vec![RoleAuditEntry {
            name: "analyst".to_owned(),
            is_superuser: false,
            can_login: true,
            can_create_db: false,
            can_create_role: false,
            inherit: true,
            bypass_rls: false,
            connection_limit: 5,
            member_of: Vec::new(),
        }],
        tables: vec![TableRlsAudit {
            schema: "public".to_owned(),
            table: "orders".to_owned(),
            owner: "postgres".to_owned(),
            rls_enabled: false,
            rls_forced: false,
            policies: vec![RlsPolicyEntry {
                schema: "public".to_owned(),
                table: "orders".to_owned(),
                policy_name: "orders_read".to_owned(),
                permissive: true,
                command: "SELECT".to_owned(),
                roles: vec!["analyst".to_owned()],
                using_expr: Some("true".to_owned()),
                with_check_expr: None,
            }],
        }],
        grants: vec![TableGrantEntry {
            schema: "public".to_owned(),
            table: "orders".to_owned(),
            grantee: "analyst".to_owned(),
            privileges: vec!["SELECT".to_owned()],
            grantable: Vec::new(),
        }],
        truncated: false,
    }
}

fn record_history(model: &mut Model, sql: &str) {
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

#[test]
fn generated_script_replacing_saved_tab_guards_quit_close_and_query_open() {
    let folder = tempfile::tempdir().expect("temp library");
    let library = Library::new(folder.path());
    let mut model = with_selected_table(None);
    paste(&mut model, "SELECT id FROM orders;");
    let first_rev = save_to_library(&mut model, &library, "orders.sql");
    assert_eq!(press(&mut model.clone(), Action::Quit), [Effect::Quit]);

    load_definition_into_editor(&mut model, "orders");
    let generated = model.editor.text().to_owned();
    assert!(generated.contains("total numeric(12,2)"));
    assert!(model.editor.is_modified());

    assert_quit_prompts_and_stays(&mut model, "definition over saved tab");
    assert_eq!(model.editor.text(), generated);
    assert_close_prompts_and_stays(&mut model, "definition over saved tab");

    // Opening another saved query must preserve the modified generated script in its own tab.
    let source = model.editor_submission(None);
    update(
        &mut model,
        Message::QueryLoaded {
            name: "other.sql".into(),
            source,
            revision: first_rev,
            result: Box::new(Ok(Some("SELECT 2;".into()))),
        },
    );
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.editor.text(), "SELECT 2;");

    // Switching back shows the generated script still intact and dirty; undo restores baseline.
    press(&mut model, Action::PrevEditorBuffer);
    assert_eq!(model.editor.text(), generated);
    assert_quit_prompts_and_stays(&mut model, "tab 1 after opening other.sql");

    press(&mut model, Action::Undo);
    assert_eq!(model.editor.text(), "SELECT id FROM orders;");
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
}

#[test]
fn generated_script_replacing_draft_supports_undo_redo_and_other_tab_guards() {
    for key in ['c', 'x'] {
        let mut model = workbench();
        paste(&mut model, "SELECT 'unsaved draft';");
        press(&mut model, Action::ServerActivity);
        let request = model.server_activity_request;
        update(
            &mut model,
            Message::ServerActivityLoaded {
                request,
                result: Box::new(Ok(activity_snapshot())),
            },
        );
        press(&mut model, Action::Insert(key));
        let generated = model.editor.text().to_owned();
        assert!(
            generated.contains(if key == 'c' {
                "pg_cancel_backend"
            } else {
                "pg_terminate_backend"
            }),
            "key {key}: {generated}"
        );
        assert_quit_prompts_and_stays(&mut model, &format!("activity {key}"));

        // From a clean second tab, both Quit and CloseOtherEditorBuffers still protect tab 1.
        press(&mut model, Action::NewEditorBuffer);
        assert!(model.editor.text().is_empty());
        assert_quit_prompts_and_stays(&mut model, &format!("activity {key} from tab 2"));
        press(&mut model, Action::CloseOtherEditorBuffers);
        assert_eq!(model.buffers.count(), 2);
        assert_eq!(
            model.buffer_notice.as_deref(),
            Some(ONE_DRAFT_CLOSE),
            "activity {key}: close-others must warn"
        );
        press(&mut model, Action::Dismiss);

        // Back on tab 1: undo restores the draft (still unsaved); redo restores the script.
        press(&mut model, Action::PrevEditorBuffer);
        press(&mut model, Action::Undo);
        assert_eq!(model.editor.text(), "SELECT 'unsaved draft';");
        assert_quit_prompts_and_stays(&mut model, &format!("activity {key} undone draft"));

        press(&mut model, Action::Redo);
        assert_eq!(model.editor.text(), generated);
        assert_quit_prompts_and_stays(&mut model, &format!("activity {key} redone script"));

        // Confirming a second quit leaves immediately.
        assert!(press(&mut model, Action::Quit).is_empty());
        assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
    }
}

#[test]
fn identical_generated_script_preserves_clean_or_dirty_state() {
    let exact = definition_of("orders").full_script(false);

    // Clean saved buffer matching generated output stays unmodified and adds no undo entry.
    let mut clean = with_selected_table(None);
    clean.editor = ignatius::app::editor::Editor::with_text(&exact);
    clean.sync_active_buffer_from_editor();
    let before_rev = clean.editor.revision();
    load_definition_into_editor(&mut clean, "orders");
    assert_eq!(clean.editor.revision(), before_rev);
    assert!(!clean.editor.is_modified());
    assert!(!clean.editor.can_undo());
    assert_eq!(press(&mut clean, Action::Quit), [Effect::Quit]);

    // Unsaved draft whose text happens to match generated output stays modified.
    let mut dirty = with_selected_table(None);
    paste(&mut dirty, &exact);
    let dirty_rev = dirty.editor.revision();
    load_definition_into_editor(&mut dirty, "orders");
    assert_eq!(dirty.editor.revision(), dirty_rev);
    assert!(dirty.editor.is_modified());
    assert_quit_prompts_and_stays(&mut dirty, "identical replacement over dirty buffer");
}

#[test]
fn reviewed_sql_over_whitespace_only_saved_buffer_guards_until_undone() {
    let mut model = workbench();
    model.editor.set_text("   \n  ");
    model.sync_active_buffer_from_editor();
    assert_eq!(press(&mut model.clone(), Action::Quit), [Effect::Quit]);

    press(&mut model, Action::LogicalReplication);
    let request = model.logical_replication_request;
    let report = ReplicationReport {
        publications: vec![PublicationSummary {
            name: "orders_pub".into(),
            owner: "postgres".into(),
            all_tables: true,
            insert: true,
            update: true,
            delete: true,
            truncate: false,
            tables: Vec::new(),
            tables_truncated: false,
        }],
        subscriptions: Vec::new(),
        slots: vec![ReplicationSlotSummary {
            slot_name: "stale_slot".into(),
            plugin: Some("pgoutput".into()),
            slot_type: "logical".into(),
            database: Some("orders".into()),
            temporary: false,
            active: false,
            active_pid: None,
            wal_status: "extended".into(),
            retained_bytes: Some(200 * 1024 * 1024),
            safe_wal_size: None,
            risk: SlotRiskSeverity::Warning,
            finding: Some("inactive slot retains 200 MiB of WAL".into()),
        }],
        ..Default::default()
    };
    update(
        &mut model,
        Message::LogicalReplicationLoaded {
            request,
            result: Box::new(Ok(report)),
        },
    );
    press(&mut model, Action::Insert('2'));
    press(&mut model, Action::Activate);

    assert_ne!(model.editor.text().trim(), "");
    assert_quit_prompts_and_stays(&mut model, "reviewed SQL over whitespace buffer");
    assert_close_prompts_and_stays(&mut model, "reviewed SQL over whitespace buffer");

    press(&mut model, Action::Undo);
    assert_eq!(model.editor.text(), "   \n  ");
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
}

#[test]
fn remaining_overlay_replacement_routes_guard_quit_and_close_until_undone() {
    const BASELINE: &str = "SELECT 'saved_baseline';";
    let assert_guard_cycle = |model: &mut Model, label: &str| {
        assert_ne!(
            model.editor.text(),
            BASELINE,
            "{label}: should replace text"
        );
        assert!(model.editor.is_modified(), "{label}: should mark modified");
        assert_quit_prompts_and_stays(model, label);
        assert_close_prompts_and_stays(model, label);
        press(model, Action::Undo);
        assert_eq!(model.editor.text(), BASELINE, "{label}: undo restores");
        assert_eq!(
            press(model, Action::Quit),
            [Effect::Quit],
            "{label}: undone clean baseline exits immediately"
        );
    };

    // Security audit ('e')
    let mut model = with_selected_table(Some(BASELINE));
    press(&mut model, Action::SecurityAudit);
    let request = model.security_audit_request;
    update(
        &mut model,
        Message::SecurityAuditLoaded {
            request,
            result: Box::new(Ok(audit_snapshot())),
        },
    );
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "security audit");

    // Schema diff ('e')
    let mut model = with_selected_table(Some(BASELINE));
    press(&mut model, Action::SchemaDiff);
    let request = model.schema_diff_request;
    let diff = SchemaDiff {
        source_schema: "public".to_owned(),
        target_schema: "public".to_owned(),
        added_tables: vec![TableDef {
            schema: "public".to_owned(),
            name: "audit_logs".to_owned(),
            columns: vec![ColumnDef {
                name: "id".to_owned(),
                data_type: "bigint".to_owned(),
                is_nullable: false,
                default_expr: None,
                identity: None,
                generated: None,
                is_pk: true,
            }],
            constraints: Vec::new(),
            indexes: Vec::new(),
            partition_key: None,
            partitions: Vec::new(),
        }],
        ..SchemaDiff::default()
    };
    update(
        &mut model,
        Message::SchemaDiffLoaded {
            request,
            result: Box::new(Ok(diff)),
        },
    );
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "schema diff");

    // Import wizard ('e')
    let mut model = with_selected_table(Some(BASELINE));
    press(&mut model, Action::ImportData);
    let request = model.import_wizard_request;
    let preview = ImportPreview {
        headers: vec!["id".to_owned()],
        sample_rows: vec![vec!["1".to_owned()]],
        column_mappings: vec![ImportColumnMapping {
            source_column: "id".to_owned(),
            target_column: "id".to_owned(),
            target_type: "bigint".to_owned(),
            is_nullable: false,
            skip: false,
        }],
        estimated_rows: 1,
        delimiter: b',',
    };
    update(
        &mut model,
        Message::ImportPreviewLoaded {
            request,
            result: Box::new(Ok(preview)),
        },
    );
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "import wizard");

    // Routine runner ('e')
    let mut model = with_selected_table(Some(BASELINE));
    press(&mut model, Action::RoutineRunner);
    let request = model.routine_runner_request;
    let routines = vec![RoutineSignature {
        oid: 0,
        schema: "public".to_owned(),
        name: "ping".to_owned(),
        identity: "public.ping()".to_owned(),
        kind: RoutineKind::Function,
        language: "sql".to_owned(),
        return_type: Some("int4".to_owned()),
        is_set_returning: false,
        params: Vec::new(),
        source: "SELECT 1".to_owned(),
        volatility: "immutable".to_owned(),
        security_definer: false,
    }];
    update(
        &mut model,
        Message::RoutinesLoaded {
            request,
            result: Box::new(Ok(routines)),
        },
    );
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "routine runner");

    // Maintenance ops ('e')
    let mut model = with_selected_table(Some(BASELINE));
    press(&mut model, Action::MaintenanceOps);
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "maintenance ops");

    // Query performance ('e')
    let mut model = with_selected_table(Some(BASELINE));
    model.query_performance = Some(QueryPerformanceState {
        snapshot: Some(QueryPerformanceSnapshot {
            extension_available: true,
            missing_reason: None,
            queries: vec![StatStatementEntry {
                query_id: Some(7),
                query: "SELECT id FROM orders WHERE total > $1".to_owned(),
                calls: 3,
                total_exec_time_ms: 12.0,
                min_exec_time_ms: 2.0,
                max_exec_time_ms: 6.0,
                mean_exec_time_ms: 4.0,
                stddev_exec_time_ms: 1.0,
                rows: 9,
                shared_blks_hit: 10,
                shared_blks_read: 0,
                shared_blks_dirtied: 0,
                shared_blks_written: 0,
            }],
            total_calls: 3,
            total_time_ms: 12.0,
            global_hit_ratio: 100.0,
            sort_order: PerformanceSortOrder::MeanTime,
        }),
        ..QueryPerformanceState::default()
    });
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "query performance");

    // Index advisor ('e')
    let mut model = with_selected_table(Some(BASELINE));
    model.index_advisor = Some(IndexAdvisorState {
        report: Some(AdvisorReport {
            redundant_indexes: vec![RedundantIndex {
                schema: "public".to_owned(),
                table: "orders".to_owned(),
                index_name: "orders_dup_idx".to_owned(),
                covering_index: Some("orders_pkey".to_owned()),
                reason: RedundantReason::ExactDuplicate,
                columns: vec!["id".to_owned()],
                size_bytes: 8192,
                scans: 0,
            }],
            ..AdvisorReport::default()
        }),
        ..IndexAdvisorState::default()
    });
    press(&mut model, Action::Insert('e'));
    assert_guard_cycle(&mut model, "index advisor");
}

#[test]
fn replacing_a_draft_with_text_from_the_history_still_asks() {
    let mut model = workbench();
    record_history(&mut model, "SELECT 42;");
    paste(&mut model, "SELECT 'not in history yet';");
    assert_quit_prompts_and_stays(&mut model, "unkept draft before replacement");

    model.query_performance = Some(QueryPerformanceState {
        snapshot: Some(QueryPerformanceSnapshot {
            extension_available: true,
            missing_reason: None,
            queries: vec![StatStatementEntry {
                query_id: Some(9),
                query: "SELECT 42;".to_owned(),
                calls: 1,
                total_exec_time_ms: 1.0,
                min_exec_time_ms: 1.0,
                max_exec_time_ms: 1.0,
                mean_exec_time_ms: 1.0,
                stddev_exec_time_ms: 0.0,
                rows: 1,
                shared_blks_hit: 1,
                shared_blks_read: 0,
                shared_blks_dirtied: 0,
                shared_blks_written: 0,
            }],
            total_calls: 1,
            total_time_ms: 1.0,
            global_hit_ratio: 100.0,
            sort_order: PerformanceSortOrder::MeanTime,
        }),
        ..QueryPerformanceState::default()
    });
    press(&mut model, Action::Insert('e'));
    assert_eq!(model.editor.text(), "SELECT 42;");
    assert!(model.editor.is_modified());
    // The text on screen has run, but the draft that it replaced has not.
    assert_quit_prompts_and_stays(&mut model, "history text over a draft");
}

#[cfg(unix)]
mod terminal {
    use std::io::Write as _;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    const LIMIT: Duration = Duration::from_secs(60);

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

    fn state(pid: i32) -> Option<String> {
        let shown = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .expect("ps");
        let state = String::from_utf8_lossy(&shown.stdout).trim().to_owned();
        (!state.is_empty() && !state.starts_with('Z')).then_some(state)
    }

    fn signal(name: &str, pid: i32) {
        let _ = Command::new("kill")
            .args([name, &pid.to_string()])
            .stderr(Stdio::null())
            .status();
    }

    fn strip_ansi(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    impl Terminal {
        fn open(uri: &str) -> Option<Self> {
            if Command::new("script").arg("-h").output().is_err() {
                eprintln!("skipping: `script` is not available to allocate a pty");
                return None;
            }
            const SHELL: &str = r#"stty sane rows 30 cols 100
sh -c 'echo $$ > "$QA_PID"; exec "$QA_CLIENT" --ascii --color never connect "$QA_TARGET"'
sleep 1"#;
            let root = tempfile::tempdir().expect("private state");
            let pid_file: PathBuf = root.path().join("pid");
            let shown = std::fs::File::create(root.path().join("shown")).expect("transcript");
            let mut command = Command::new("script");
            if cfg!(target_os = "linux") {
                command.args(["-e", "-q", "-c", SHELL, "/dev/null"]);
            } else {
                command.args(["-q", "/dev/null", "sh", "-c", SHELL]);
            }
            let script = command
                .env_clear()
                .env("PATH", std::env::var_os("PATH").expect("PATH"))
                .env("SHELL", "/bin/sh")
                .env("TERM", "xterm-256color")
                .env("HOME", root.path())
                .env("IGNATIUS_CONFIG_DIR", root.path())
                .env("IGNATIUS_DATA_DIR", root.path().join("data"))
                .env("IGNATIUS_NO_SETUP", "1")
                .env("PGPASSFILE", root.path().join("missing"))
                .env("QA_PID", &pid_file)
                .env("QA_CLIENT", env!("CARGO_BIN_EXE_ignatius"))
                .env("QA_TARGET", uri)
                .stdin(Stdio::piped())
                .stdout(shown)
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn script PTY");
            let mut terminal = Self {
                script,
                root,
                client: 0,
            };
            let deadline = Instant::now() + LIMIT;
            loop {
                terminal.client = std::fs::read_to_string(&pid_file)
                    .ok()
                    .and_then(|pid| pid.trim().parse().ok())
                    .unwrap_or(0);
                let shown = terminal.shown();
                if terminal.client > 1 && shown.contains("Ready") && shown.contains("tables") {
                    break;
                }
                if Instant::now() >= deadline {
                    let preview: String = shown.chars().rev().take(1200).collect();
                    let preview: String = preview.chars().rev().collect();
                    panic!("timed out: workbench connects to Postgres\ntail:\n{preview}");
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Some(terminal)
        }

        fn shown(&self) -> String {
            let bytes = std::fs::read(self.root.path().join("shown")).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        }

        fn len(&self) -> usize {
            std::fs::metadata(self.root.path().join("shown"))
                .map_or(0, |meta| usize::try_from(meta.len()).unwrap_or(0))
        }

        fn since(&self, offset: usize) -> String {
            let bytes = std::fs::read(self.root.path().join("shown")).unwrap_or_default();
            let slice = bytes.get(offset..).unwrap_or(&[]);
            String::from_utf8_lossy(slice).into_owned()
        }

        fn send(&mut self, bytes: &[u8]) {
            let input = self.script.stdin.as_mut().expect("pty stdin");
            input.write_all(bytes).expect("write pty");
            input.flush().expect("flush pty");
        }

        fn load_activity_cancel_script(&mut self) {
            let before_activity = self.len();
            self.send(b"\x0bj");
            let deadline = Instant::now() + LIMIT;
            loop {
                let text = strip_ansi(&self.since(before_activity));
                if text.contains("backends") {
                    break;
                }
                if Instant::now() >= deadline {
                    let preview: String = text.chars().rev().take(1200).collect();
                    let preview: String = preview.chars().rev().collect();
                    panic!("timed out: server activity loads a backend row\ntail:\n{preview}");
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            // Let the rest of the activity frame finish flushing before capturing the marker.
            std::thread::sleep(Duration::from_millis(150));
            let before_replace = self.len();
            self.send(b"c");
            let deadline = Instant::now() + LIMIT;
            loop {
                let text = strip_ansi(&self.since(before_replace));
                if text.contains("pg_cancel_backend") {
                    break;
                }
                if Instant::now() >= deadline {
                    let preview: String = text.chars().rev().take(1200).collect();
                    let preview: String = preview.chars().rev().collect();
                    panic!("timed out: generated cancel SQL replaces the editor\ntail:\n{preview}");
                }
                std::thread::sleep(Duration::from_millis(25));
            }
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
    fn real_workbench_asks_on_ctrl_q_after_generated_script_and_undo_clears_it() {
        let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return;
        };
        if uri.is_empty() {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is empty");
            return;
        }
        let Some(mut terminal) = Terminal::open(&uri) else {
            return;
        };
        // Give initial metadata load a brief moment to settle, then load generated SQL via Ctrl+K j -> c.
        std::thread::sleep(Duration::from_millis(300));
        terminal.load_activity_cancel_script();

        // First Ctrl+Q must warn and keep the workbench open.
        let before_quit = terminal.len();
        terminal.send(b"\x11");
        until("quit warning appears", || {
            let out = terminal.since(before_quit);
            out.contains("Not saved") || out.contains("not saved")
        });
        assert!(
            state(terminal.client).is_some(),
            "first Ctrl+Q exited after generated script replaced the editor"
        );

        // Esc dismisses the quit warning and keeps the generated script.
        terminal.send(b"\x1b");
        std::thread::sleep(Duration::from_millis(250));
        assert!(
            state(terminal.client).is_some(),
            "Esc must keep workbench open"
        );

        // Undo returns to the clean starter query, so Ctrl+Q exits cleanly without prompting.
        let before_undo = terminal.len();
        terminal.send(b"\x1a");
        until("undo restores starter query", || {
            terminal.since(before_undo).contains("current_database")
        });
        let before_clean_quit = terminal.len();
        terminal.send(b"\x11");
        until("workbench exits after undo to clean baseline", || {
            state(terminal.client).is_none()
        });
        assert!(
            !terminal.since(before_clean_quit).contains("not saved"),
            "unexpected quit prompt after undoing back to clean starter query"
        );
    }

    #[test]
    fn real_workbench_exits_on_second_ctrl_q_after_generated_script() {
        let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return;
        };
        if uri.is_empty() {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is empty");
            return;
        }
        let Some(mut terminal) = Terminal::open(&uri) else {
            return;
        };
        std::thread::sleep(Duration::from_millis(300));
        terminal.load_activity_cancel_script();

        let before_quit = terminal.len();
        terminal.send(b"\x11");
        until("quit warning appears", || {
            let out = terminal.since(before_quit);
            out.contains("Not saved") || out.contains("not saved")
        });
        assert!(state(terminal.client).is_some());

        terminal.send(b"\x11");
        until("second Ctrl+Q exits", || state(terminal.client).is_none());
    }
}

/// A workbench where the cancel script of server activity has just replaced `draft`.
fn draft_replaced_by_cancel_script(draft: &str) -> Model {
    let mut model = workbench();
    paste(&mut model, draft);
    press(&mut model, Action::ServerActivity);
    let request = model.server_activity_request;
    update(
        &mut model,
        Message::ServerActivityLoaded {
            request,
            result: Box::new(Ok(activity_snapshot())),
        },
    );
    press(&mut model, Action::Insert('c'));
    assert!(model.editor.text().contains("pg_cancel_backend"));
    model
}

#[test]
fn a_replaced_draft_still_counts_once_the_generated_script_has_run() {
    const HINT: &str = "Generated SQL replaced a draft. Undo with Ctrl Z to get it back.";
    let draft = "SELECT 'replaced draft';";
    let mut model = draft_replaced_by_cancel_script(draft);
    let generated = model.editor.text().to_owned();
    record_history(&mut model, &generated);

    assert_quit_prompts_and_stays(&mut model, "the script ran");
    assert!(press(&mut model, Action::Quit).is_empty());
    let words = normalized_screen(&model);
    assert!(words.contains(HINT), "{words}");
    press(&mut model, Action::Dismiss);
    assert_close_prompts_and_stays(&mut model, "the script ran");

    // The same from another tab, for all the ways out.
    press(&mut model, Action::NewEditorBuffer);
    assert_quit_prompts_and_stays(&mut model, "from tab 2");
    press(&mut model, Action::CloseOtherEditorBuffers);
    assert_eq!(model.buffer_notice.as_deref(), Some(ONE_DRAFT_CLOSE));
    press(&mut model, Action::Dismiss);
    press(&mut model, Action::PrevEditorBuffer);

    // Undone, it is the text of the tab, and no longer one that was replaced.
    press(&mut model, Action::Undo);
    assert_eq!(model.editor.text(), draft);
    assert!(press(&mut model, Action::Quit).is_empty());
    assert!(!normalized_screen(&model).contains(HINT));
    press(&mut model, Action::Dismiss);
    press(&mut model, Action::Redo);
    assert_quit_prompts_and_stays(&mut model, "redone");

    // A draft that ran is in the history, and quitting asks nothing.
    record_history(&mut model, draft);
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
}

#[test]
fn a_replaced_draft_needs_no_question_when_it_was_saved_or_put_back() {
    // Put back by undo and run from there.
    let draft = "SELECT 'replaced draft';";
    let mut model = draft_replaced_by_cancel_script(draft);
    press(&mut model, Action::Undo);
    record_history(&mut model, draft);
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);

    // Put back beside the script, and both ran.
    let mut model = draft_replaced_by_cancel_script(draft);
    let generated = model.editor.text().to_owned();
    paste(&mut model, &format!("\n{draft}"));
    record_history(&mut model, &generated);
    assert!(press(&mut model, Action::Quit).is_empty());
    press(&mut model, Action::Dismiss);
    record_history(&mut model, draft);
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);

    // Saved before it was replaced: the script alone is at stake, until it ran.
    let folder = tempfile::tempdir().expect("temp library");
    let library = Library::new(folder.path());
    let mut model = with_selected_table(None);
    paste(&mut model, draft);
    save_to_library(&mut model, &library, "kept.sql");
    load_definition_into_editor(&mut model, "orders");
    assert_quit_prompts_and_stays(&mut model, "a script over a saved query");
    let generated = model.editor.text().to_owned();
    record_history(&mut model, &generated);
    assert_eq!(press(&mut model, Action::Quit), [Effect::Quit]);
}

#[test]
fn saving_the_generated_script_does_not_save_the_draft_it_replaced() {
    let folder = tempfile::tempdir().expect("temp library");
    let library = Library::new(folder.path());
    let mut model = draft_replaced_by_cancel_script("SELECT 'replaced draft';");

    // While the script is being saved, quitting does not leave as if that were all.
    press(&mut model, Action::SaveQuery);
    update(&mut model, Message::Pasted("cancel.sql".into()));
    assert_eq!(press(&mut model, Action::Activate).len(), 1);
    assert!(press(&mut model, Action::Quit).is_empty());
    let words = normalized_screen(&model);
    assert!(words.contains(ONE_DRAFT_QUIT), "{words}");

    let mut model = draft_replaced_by_cancel_script("SELECT 'replaced draft';");
    save_to_library(&mut model, &library, "cancel.sql");
    assert_quit_prompts_and_stays(&mut model, "the script was saved");
}
