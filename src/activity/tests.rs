use super::{
    ActivityViewMode, BackendProcess, DatabaseHealthMetrics, MAX_ACTIVITY_BACKENDS,
    ServerActivitySnapshot,
};

fn sample_backend(
    pid: i32,
    user: &str,
    state: &str,
    age_ms: i64,
    blocked_by: Vec<i32>,
    query: &str,
) -> BackendProcess {
    BackendProcess {
        pid,
        backend_start: Some("2026-12-24T08:00:00.000001Z".into()),
        query_start: Some("2026-12-24T09:00:00.000002Z".into()),
        database: "ignatius_demo".to_owned(),
        username: user.to_owned(),
        application_name: "ignatius".to_owned(),
        client_addr: "127.0.0.1".to_owned(),
        state: state.to_owned(),
        wait_event_type: if blocked_by.is_empty() {
            None
        } else {
            Some("Lock".to_owned())
        },
        wait_event: if blocked_by.is_empty() {
            None
        } else {
            Some("transactionid".to_owned())
        },
        query_age_ms: Some(age_ms),
        xact_age_ms: Some(age_ms),
        query: query.to_owned(),
        blocked_by,
        lock_summary: Some("ExclusiveLock on orders".to_owned()),
        is_self: false,
    }
}

#[test]
fn lock_blocker_tree_orders_root_holder_and_nested_waiters() {
    let snapshot = ServerActivitySnapshot {
        metrics: DatabaseHealthMetrics {
            database: "ignatius_demo".to_owned(),
            active_connections: 3,
            xact_commit: 120,
            xact_rollback: 2,
            cache_hit_bps: 9945,
            deadlocks: 0,
            temp_bytes: 0,
        },
        backends: vec![
            sample_backend(
                14288,
                "app_backend",
                "active",
                38_000,
                vec![14201],
                "UPDATE orders SET total_cents = 100 WHERE id = 1;",
            ),
            sample_backend(
                14201,
                "analyst_user",
                "idle in transaction",
                42_000,
                vec![],
                "BEGIN; UPDATE orders SET total_cents = 200 WHERE id = 1;",
            ),
            sample_backend(
                14302,
                "web_worker",
                "active",
                15_000,
                vec![14288],
                "SELECT * FROM orders WHERE id = 1 FOR UPDATE;",
            ),
        ],
        truncated_from: None,
    }
    .bounded();

    let tree = snapshot.lock_blocker_tree();
    assert_eq!(tree.len(), 3);
    assert_eq!(tree[0].backend.pid, 14201);
    assert_eq!(tree[0].depth, 0);
    assert_eq!(tree[0].blocking_pids, vec![14288]);

    assert_eq!(tree[1].backend.pid, 14288);
    assert_eq!(tree[1].depth, 1);
    assert_eq!(tree[1].blocking_pids, vec![14302]);

    assert_eq!(tree[2].backend.pid, 14302);
    assert_eq!(tree[2].depth, 2);
    assert!(tree[2].blocking_pids.is_empty());

    let rendered_tree = snapshot.render_text(ActivityViewMode::LocksTree, true);
    assert!(rendered_tree.contains("[BLOCKER] PID 14201 (analyst_user)"));
    assert!(rendered_tree.contains("└─ [WAITING] PID 14288 (app_backend)"));
    assert!(rendered_tree.contains("  └─ [WAITING] PID 14302 (web_worker)"));
}

#[test]
fn snapshot_bounding_and_json_rendering_are_deterministic() {
    let mut backends = Vec::new();
    for idx in 0..(MAX_ACTIVITY_BACKENDS + 15) {
        backends.push(sample_backend(
            1000 + i32::try_from(idx).unwrap_or(0),
            "role_a",
            "active",
            100,
            vec![],
            "SELECT 1;",
        ));
    }
    let snapshot = ServerActivitySnapshot {
        metrics: DatabaseHealthMetrics {
            database: "ignatius_demo".to_owned(),
            active_connections: 215,
            xact_commit: 500,
            xact_rollback: 1,
            cache_hit_bps: 9980,
            deadlocks: 0,
            temp_bytes: 0,
        },
        backends,
        truncated_from: None,
    }
    .bounded();

    assert_eq!(snapshot.backends.len(), MAX_ACTIVITY_BACKENDS);
    assert_eq!(snapshot.truncated_from, Some(MAX_ACTIVITY_BACKENDS + 15));

    let json = snapshot.render_json();
    let read: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    assert_eq!(read["backends_truncated_from"], MAX_ACTIVITY_BACKENDS + 15);
    assert!(json.contains("\"database\": \"ignatius_demo\""));
    assert!(json.contains("\"cache_hit_ratio\": \"99.80%\""));
}

#[test]
fn reviewed_signal_sql_renders_cancel_and_terminate_statements() {
    let backend = sample_backend(
        4242,
        "ignatius_test",
        "active",
        5_400,
        vec![],
        "SELECT pg_sleep(60);",
    );
    let cancel_sql = ServerActivitySnapshot::reviewed_backend_signal_sql(&backend, false);
    assert!(cancel_sql.contains("CANCEL running query for PID 4242"));
    assert!(cancel_sql.ends_with(
        "SELECT a.pid, pg_catalog.pg_cancel_backend(a.pid) AS signalled\n  \
         FROM pg_catalog.pg_stat_activity AS a\n \
         WHERE a.pid = 4242\n   \
         AND a.backend_start = '2026-12-24T08:00:00.000001Z'::timestamptz\n   \
         AND a.query_start = '2026-12-24T09:00:00.000002Z'::timestamptz;\n"
    ));

    let terminate_sql = ServerActivitySnapshot::reviewed_backend_signal_sql(&backend, true);
    assert!(terminate_sql.contains("TERMINATE session for PID 4242"));
    assert!(terminate_sql.ends_with(
        "SELECT a.pid, pg_catalog.pg_terminate_backend(a.pid) AS signalled\n  \
         FROM pg_catalog.pg_stat_activity AS a\n \
         WHERE a.pid = 4242\n   \
         AND a.backend_start = '2026-12-24T08:00:00.000001Z'::timestamptz;\n"
    ));
}

#[test]
fn a_signal_that_cannot_name_its_session_is_not_drafted() {
    let mut backend = sample_backend(7, "other", "idle", 0, vec![], "");
    backend.query_start = None;
    for (terminate, started, has_statement) in [
        (false, true, false),
        (true, true, true),
        (true, false, false),
    ] {
        if !started {
            backend.backend_start = None;
        }
        let sql = ServerActivitySnapshot::reviewed_backend_signal_sql(&backend, terminate);
        let statements = crate::query::statements::split(&sql);
        assert_eq!(statements.len(), usize::from(has_statement), "{sql}");
        assert_eq!(sql.contains("Nothing to run"), !has_statement, "{sql}");
    }
}

#[test]
fn the_report_and_the_reviewed_signal_escape_every_server_text() {
    use crate::query::value::tests::assert_report_is_safe;
    let backend = |name: &dyn Fn(&str) -> String, pid: i32, blocked_by: Vec<i32>| BackendProcess {
        pid,
        backend_start: Some("2026-12-24T08:00:00.000001Z".into()),
        query_start: Some("2026-12-24T09:00:00.000002Z".into()),
        database: name("db"),
        username: name("user"),
        application_name: name("app"),
        client_addr: name("addr"),
        state: name("state"),
        wait_event_type: Some(name("type")),
        wait_event: Some(name("event")),
        query_age_ms: Some(1),
        xact_age_ms: None,
        query: name("SELECT 1"),
        blocked_by,
        lock_summary: Some(name("lock")),
        is_self: false,
    };
    for mode in [ActivityViewMode::Backends, ActivityViewMode::LocksTree] {
        assert_report_is_safe(|name| {
            ServerActivitySnapshot {
                metrics: DatabaseHealthMetrics {
                    database: name("db"),
                    ..Default::default()
                },
                backends: vec![backend(name, 1, vec![]), backend(name, 2, vec![1])],
                truncated_from: None,
            }
            .render_text(mode, true)
        });
    }
    // The names stand in comments, where a line break would start a statement.
    assert_report_is_safe(|name| {
        ServerActivitySnapshot::reviewed_backend_signal_sql(&backend(name, 1, vec![]), true)
    });
}

#[test]
fn a_hidden_session_has_an_unknown_age_and_the_report_says_why() {
    let mut hidden = sample_backend(7, "other", "unknown", 0, vec![], "<insufficient privilege>");
    hidden.query_age_ms = None;
    let own = sample_backend(8, "me", "active", 0, vec![7], "SELECT 1");
    let snapshot = ServerActivitySnapshot {
        backends: vec![hidden, own],
        ..Default::default()
    };
    let text = snapshot.render_text(ActivityViewMode::Backends, false);
    assert!(text.contains("unknown  "), "{text}");
    assert!(
        text.contains("1 session(s) of other roles hide their state"),
        "{text}"
    );
    let json: serde_json::Value =
        serde_json::from_str(&snapshot.render_json()).expect("valid JSON");
    assert!(json["backends"][0]["query_age_ms"].is_null(), "{json}");
    assert_eq!(json["backends"][1]["query_age_ms"], 0, "{json}");
}

#[test]
fn a_long_queue_on_one_lock_is_listed_once_per_session() {
    // PostgreSQL names everyone ahead in the queue, so each waiter waits for the
    // holder and for all earlier waiters.
    let backends = (0..200)
        .map(|n| {
            sample_backend(
                1000 + n,
                "app",
                "active",
                1000,
                (1000..1000 + n).collect(),
                "SELECT 1",
            )
        })
        .collect();
    let snapshot = ServerActivitySnapshot {
        backends,
        ..ServerActivitySnapshot::default()
    };
    let tree = snapshot.lock_blocker_tree();
    assert_eq!(tree.len(), 200);
    assert_eq!(
        (tree[0].backend.pid, tree[0].blocking_pids.len()),
        (1000, 199)
    );
    let text = snapshot.render_text(ActivityViewMode::LocksTree, false);
    assert!(text.contains("(200 process(es) involved)"), "{text}");
    assert!(text.contains("blocks=199"), "{text}");
}
