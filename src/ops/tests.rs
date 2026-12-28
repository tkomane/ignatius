use super::*;

#[test]
fn build_maintenance_sql_vacuum_variants() {
    let plain_vacuum = MaintenanceOptions {
        kind: MaintenanceKind::Vacuum {
            full: false,
            freeze: false,
            verbose: false,
            analyze: false,
        },
        target: None,
        confirm_production: false,
    };
    assert_eq!(build_maintenance_sql(&plain_vacuum).unwrap(), "VACUUM;");

    let full_target = MaintenanceOptions {
        kind: MaintenanceKind::Vacuum {
            full: true,
            freeze: true,
            verbose: true,
            analyze: true,
        },
        target: Some("public.orders".to_string()),
        confirm_production: false,
    };
    assert_eq!(
        build_maintenance_sql(&full_target).unwrap(),
        "VACUUM (FULL, FREEZE, VERBOSE, ANALYZE) \"public\".\"orders\";"
    );
}

#[test]
fn build_maintenance_sql_analyze() {
    let opts = MaintenanceOptions {
        kind: MaintenanceKind::Analyze { verbose: true },
        target: Some("public.users".to_string()),
        confirm_production: false,
    };
    assert_eq!(
        build_maintenance_sql(&opts).unwrap(),
        "ANALYZE (VERBOSE) \"public\".\"users\";"
    );
}

#[test]
fn build_maintenance_sql_reindex_scopes() {
    let table_reindex = MaintenanceOptions {
        kind: MaintenanceKind::Reindex {
            concurrently: true,
            scope: ReindexScope::Table,
        },
        target: Some("public.orders".to_string()),
        confirm_production: false,
    };
    assert_eq!(
        build_maintenance_sql(&table_reindex).unwrap(),
        "REINDEX TABLE CONCURRENTLY \"public\".\"orders\";"
    );

    let index_reindex = MaintenanceOptions {
        kind: MaintenanceKind::Reindex {
            concurrently: false,
            scope: ReindexScope::Index,
        },
        target: Some("public.orders_pkey".to_string()),
        confirm_production: false,
    };
    assert_eq!(
        build_maintenance_sql(&index_reindex).unwrap(),
        "REINDEX INDEX \"public\".\"orders_pkey\";"
    );

    let schema_reindex = MaintenanceOptions {
        kind: MaintenanceKind::Reindex {
            concurrently: true,
            scope: ReindexScope::Schema,
        },
        target: Some("reporting".to_string()),
        confirm_production: false,
    };
    assert_eq!(
        build_maintenance_sql(&schema_reindex).unwrap(),
        "REINDEX SCHEMA CONCURRENTLY \"reporting\";"
    );

    let db_reindex = MaintenanceOptions {
        kind: MaintenanceKind::Reindex {
            concurrently: false,
            scope: ReindexScope::Database,
        },
        target: Some("My-Db".to_string()),
        confirm_production: false,
    };
    assert_eq!(
        build_maintenance_sql(&db_reindex).unwrap(),
        "REINDEX DATABASE \"My-Db\";"
    );
    let unnamed = MaintenanceOptions {
        target: None,
        ..db_reindex
    };
    assert!(build_maintenance_sql(&unnamed).is_err());
}

#[test]
fn estimate_maintenance_lock_levels() {
    let full_vac = MaintenanceKind::Vacuum {
        full: true,
        freeze: false,
        verbose: false,
        analyze: false,
    };
    assert!(estimate_maintenance_lock_level(&full_vac).contains("AccessExclusiveLock"));

    let standard_vac = MaintenanceKind::Vacuum {
        full: false,
        freeze: false,
        verbose: true,
        analyze: true,
    };
    assert!(estimate_maintenance_lock_level(&standard_vac).contains("ShareUpdateExclusiveLock"));

    let conc_reindex = MaintenanceKind::Reindex {
        concurrently: true,
        scope: ReindexScope::Table,
    };
    assert!(estimate_maintenance_lock_level(&conc_reindex).contains("ShareUpdateExclusiveLock"));

    let lock_reindex = MaintenanceKind::Reindex {
        concurrently: false,
        scope: ReindexScope::Table,
    };
    assert!(estimate_maintenance_lock_level(&lock_reindex).contains("AccessExclusiveLock"));
}

#[test]
fn listen_unlisten_notify_sql_building() {
    assert_eq!(build_listen_sql("order_events"), "LISTEN \"order_events\";");
    assert_eq!(
        build_unlisten_sql("order_events"),
        "UNLISTEN \"order_events\";"
    );
    assert_eq!(build_unlisten_sql("*"), "UNLISTEN *;");

    assert_eq!(
        build_notify_sql("order_events", None),
        "NOTIFY \"order_events\";"
    );
    assert_eq!(
        build_notify_sql("order_events", Some("{\"id\": 42}")),
        "NOTIFY \"order_events\", '{\"id\": 42}';"
    );
    assert_eq!(
        build_notify_sql("chat", Some("It's alive")),
        "NOTIFY \"chat\", 'It''s alive';"
    );
}

#[test]
fn render_notifications_table_and_jsonl() {
    let empty: Vec<PubSubNotification> = Vec::new();
    assert_eq!(
        render_notifications_table(&empty),
        "No pub/sub notifications received.\n"
    );

    let sample = vec![PubSubNotification {
        timestamp: "2026-11-11T12:00:00Z".to_string(),
        channel: "order_events".to_string(),
        sender_pid: 14205,
        payload: "{\"status\": \"paid\"}".to_string(),
    }];

    let table = render_notifications_table(&sample);
    assert!(table.contains("order_events"));
    assert!(table.contains("14205"));
    assert!(table.contains("{\"status\": \"paid\"}"));

    let jsonl = render_notifications_jsonl(&sample);
    assert!(jsonl.contains("\"channel\":\"order_events\""));
    assert!(jsonl.contains("\"sender_pid\":14205"));
}

#[test]
fn a_payload_cannot_control_the_terminal_from_the_table() {
    let payload = "\u{1b}[2J first\nsecond \u{202e}";
    let events = [PubSubNotification {
        timestamp: "2026-12-22 12:00:00 UTC".to_owned(),
        channel: "orders".to_owned(),
        sender_pid: 1,
        payload: payload.to_owned(),
    }];

    let table = render_notifications_table(&events);
    assert!(
        table.ends_with("\\x1B[2J first\\nsecond \\u{202E}\n"),
        "{table:?}"
    );
    assert_eq!(table.lines().count(), 3, "one line for each notification");

    // A program reads this one, so it keeps the exact value.
    let line = render_notifications_jsonl(&events);
    let read: PubSubNotification = serde_json::from_str(&line).expect("a JSON line");
    assert_eq!(read.payload, payload);
}

#[test]
fn render_maintenance_progress_table_and_json() {
    let empty: Vec<MaintenanceProgressEntry> = Vec::new();
    assert!(render_maintenance_progress_table(&empty).contains("No active vacuum"));

    let entries = vec![MaintenanceProgressEntry {
        pid: 29481,
        datname: "ignatius_demo".to_string(),
        relname: Some("orders".to_string()),
        command: "VACUUM".to_string(),
        phase: Some("scanning_heap".to_string()),
        heap_blks_total: Some(1000),
        heap_blks_scanned: Some(450),
        heap_blks_vacuumed: Some(0),
        index_vacuum_count: Some(0),
        percent: Some(45.0),
    }];

    let table = render_maintenance_progress_table(&entries);
    assert!(table.contains("29481"));
    assert!(table.contains("orders"));
    assert!(table.contains("45.0%"));
    assert!(table.contains("450 / 1000"));

    let json = render_maintenance_progress_json(&entries);
    assert!(json.contains("\"command\": \"VACUUM\""));
    assert!(json.contains("\"percent\": 45.0"));
}

#[test]
fn production_confirmation_follows_the_lock_the_screen_shows() {
    let vacuum = |full| MaintenanceKind::Vacuum {
        full,
        freeze: true,
        verbose: true,
        analyze: true,
    };
    let mut kinds = vec![
        (vacuum(true), true),
        (vacuum(false), false),
        (MaintenanceKind::Analyze { verbose: true }, false),
        (MaintenanceKind::Cluster { verbose: false }, true),
    ];
    for scope in [
        ReindexScope::Table,
        ReindexScope::Index,
        ReindexScope::Schema,
        ReindexScope::Database,
    ] {
        for concurrently in [false, true] {
            kinds.push((
                MaintenanceKind::Reindex {
                    concurrently,
                    scope,
                },
                !concurrently,
            ));
        }
    }
    for (kind, asks) in kinds {
        assert_eq!(kind.needs_production_confirmation(), asks, "{kind:?}");
        assert_eq!(
            estimate_maintenance_lock_level(&kind).starts_with("AccessExclusiveLock"),
            asks,
            "{kind:?}"
        );
    }
}

#[test]
fn notifications_and_progress_escape_every_server_text() {
    use crate::query::value::tests::assert_report_is_safe;
    assert_report_is_safe(|name| {
        render_notifications_table(&[PubSubNotification {
            timestamp: "2026-12-24".to_owned(),
            channel: name("channel"),
            sender_pid: 1,
            payload: name("payload"),
        }])
    });
    assert_report_is_safe(|name| {
        render_maintenance_progress_table(&[MaintenanceProgressEntry {
            pid: 1,
            datname: name("db"),
            relname: Some(name("table")),
            command: name("VACUUM"),
            phase: Some(name("scanning")),
            heap_blks_total: None,
            heap_blks_scanned: None,
            heap_blks_vacuumed: None,
            index_vacuum_count: None,
            percent: None,
        }])
    });
}

#[test]
fn a_warning_never_reads_as_completed() {
    let notice = |severity: &str, code: &str, message: &str| crate::query::Notice {
        severity: severity.to_owned(),
        message: message.to_owned(),
        code: Some(code.to_owned()),
        ..crate::query::Notice::default()
    };
    let options = |target: Option<&str>| MaintenanceOptions {
        kind: MaintenanceKind::Analyze { verbose: true },
        target: target.map(str::to_owned),
        confirm_production: false,
    };
    let skip = notice(
        "WARNING",
        "01000",
        "permission denied to analyze \"t\", skipping it",
    );
    let info = notice("INFO", "00000", "analyzing \"public.t\"");
    // The severity is translated with lc_messages, the code is not.
    let translated = notice("WARNUNG", "01000", "keine Berechtigung");
    for (target, notices, expected) in [
        (Some("t"), vec![info.clone()], MaintenanceOutcome::Done),
        (
            Some("t"),
            vec![info, skip.clone()],
            MaintenanceOutcome::TargetSkipped,
        ),
        (None, vec![skip], MaintenanceOutcome::SomeSkipped),
        (Some("t"), vec![translated], MaintenanceOutcome::Warned),
    ] {
        let outcome = MaintenanceOutcome::read(&options(target), &notices);
        assert_eq!(outcome, expected);
        assert_eq!(
            outcome.message(1.0).contains("completed"),
            expected == MaintenanceOutcome::Done
        );
    }
}

#[test]
fn a_full_queue_keeps_the_newest_and_counts_what_gave_way() {
    let event = |payload: usize| PubSubNotification {
        timestamp: "2026-12-28 01:00:00 UTC".into(),
        channel: "orders".into(),
        sender_pid: 7,
        payload: payload.to_string(),
    };
    let payloads = |events: &[PubSubNotification]| -> Vec<String> {
        events.iter().map(|event| event.payload.clone()).collect()
    };
    let mut queue = NotificationQueue::new(3);
    (1..=5).for_each(|n| queue.push(event(n)));
    assert_eq!(payloads(&queue.waiting().events), ["3", "4", "5"]);

    assert_eq!(queue.waiting().dropped, 2);

    let taken = queue.take();
    assert_eq!(payloads(&taken.events), ["3", "4", "5"]);
    assert_eq!(taken.dropped, 2);
    assert_eq!(queue.take(), TakenNotifications::default());

    (1..=3).for_each(|n| queue.push(event(n)));
    queue.set_limit(1);
    let taken = queue.take();
    assert_eq!(
        (payloads(&taken.events), taken.dropped),
        (vec!["3".into()], 2)
    );
}

#[test]
fn forgetting_what_was_read_leaves_what_arrived_since() {
    let event = |payload: usize| PubSubNotification {
        timestamp: "2026-12-28 01:00:00 UTC".into(),
        channel: "orders".into(),
        sender_pid: 7,
        payload: payload.to_string(),
    };
    let left = |queue: &NotificationQueue| -> (Vec<String>, u64) {
        let held = queue.waiting();
        let payloads = held.events.into_iter().map(|event| event.payload);
        (payloads.collect(), held.dropped)
    };
    let mut queue = NotificationQueue::new(3);
    (1..=5).for_each(|n| queue.push(event(n)));
    let read = queue.waiting().received();
    assert_eq!(read, 5);

    // Two more arrive before the read ones are forgotten.
    (6..=7).for_each(|n| queue.push(event(n)));
    queue.forget(read);
    assert_eq!(left(&queue), (vec!["6".into(), "7".into()], 0));

    // Unread ones that were dropped still count.
    (8..=10).for_each(|n| queue.push(event(n)));
    queue.forget(1);
    assert_eq!(left(&queue), (vec!["8".into(), "9".into(), "10".into()], 1));
    queue.forget(u64::MAX);
    assert_eq!(left(&queue), (vec![], 0));

    // Before anything was dropped, and when one that was read gave way since.
    (1..=2).for_each(|n| queue.push(event(n)));
    let read = queue.waiting().received();
    queue.push(event(3));
    queue.forget(read);
    assert_eq!(left(&queue), (vec!["3".into()], 0));
    let read = queue.waiting().received();
    (4..=8).for_each(|n| queue.push(event(n)));
    queue.forget(read);
    assert_eq!(left(&queue), (vec!["6".into(), "7".into(), "8".into()], 2));
}
