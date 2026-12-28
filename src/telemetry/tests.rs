//! Unit tests for `telemetry` domain module.

use super::*;

#[test]
fn checkpointer_stats_timed_and_backend_ratios() {
    let stats = CheckpointerStats {
        timed_checkpoints: 90,
        requested_checkpoints: 10,
        write_time_ms: 12000.0,
        sync_time_ms: 3500.0,
        buffers_checkpoint: 8000,
        buffers_clean: 1500,
        buffers_backend: Some(500),
        buffers_backend_fsync: Some(0),
        buffers_alloc: 25000,
    };

    assert!((stats.timed_ratio() - 90.0).abs() < 0.001);
    // Total written = 8000 + 1500 + 500 = 10000. Backend = 500 => 5.0%
    assert!((stats.backend_write_ratio().expect("counted") - 5.0).abs() < 0.001);

    let empty = CheckpointerStats::default();
    assert_eq!(empty.timed_ratio(), 100.0);
    assert_eq!(empty.backend_write_ratio(), None);
}

#[test]
fn database_xact_stats_rollback_ratio() {
    let db = DatabaseXactStats {
        database_name: "prod_db".to_string(),
        xact_commit: 950,
        xact_rollback: 50,
        deadlocks: 2,
        conflicts: 0,
        temp_files: 10,
        temp_bytes: 1024 * 1024 * 20,
    };

    // 50 / 1000 = 5.0%
    assert!((db.rollback_ratio() - 5.0).abs() < 0.001);

    let zero = DatabaseXactStats::default();
    assert_eq!(zero.rollback_ratio(), 0.0);
}

#[test]
fn telemetry_report_aggregates_commits_and_rollbacks() {
    let mut report = TelemetryReport::default();
    report.databases.push(DatabaseXactStats {
        database_name: "db1".to_string(),
        xact_commit: 1000,
        xact_rollback: 50,
        deadlocks: 0,
        conflicts: 0,
        temp_files: 0,
        temp_bytes: 0,
    });
    report.databases.push(DatabaseXactStats {
        database_name: "db2".to_string(),
        xact_commit: 2000,
        xact_rollback: 50,
        deadlocks: 1,
        conflicts: 0,
        temp_files: 2,
        temp_bytes: 4096,
    });

    assert_eq!(report.total_commits(), 3000);
    assert_eq!(report.total_rollbacks(), 100);
    // 100 / 3100 = ~3.2258%
    assert!((report.aggregate_rollback_ratio() - 3.2258).abs() < 0.01);
}

#[test]
fn telemetry_section_parsing() {
    assert_eq!(
        TelemetrySection::from_str_loose("all"),
        Some(TelemetrySection::All)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("checkpointer"),
        Some(TelemetrySection::Checkpointer)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("ckpt"),
        Some(TelemetrySection::Checkpointer)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("bgwriter"),
        Some(TelemetrySection::Checkpointer)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("wal"),
        Some(TelemetrySection::Wal)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("archiver"),
        Some(TelemetrySection::Wal)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("transactions"),
        Some(TelemetrySection::Transactions)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("xact"),
        Some(TelemetrySection::Transactions)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("freeze"),
        Some(TelemetrySection::Freeze)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("xid"),
        Some(TelemetrySection::Freeze)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("replication"),
        Some(TelemetrySection::Replication)
    );
    assert_eq!(
        TelemetrySection::from_str_loose("standbys"),
        Some(TelemetrySection::Replication)
    );
    assert_eq!(TelemetrySection::from_str_loose("unknown_sec"), None);
}

#[test]
fn format_bytes_handles_various_scales() {
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(1024), "1.0 KB");
    assert_eq!(format_bytes(1024 * 1024 * 5), "5.0 MB");
    assert_eq!(format_bytes(1024 * 1024 * 1024 * 2), "2.0 GB");
}

#[test]
fn telemetry_report_renders_table_json_and_plain() {
    let mut report = TelemetryReport::default();
    report.wal.current_lsn = "0/15A20B0".to_string();
    report.wal.wal_bytes = Some(1024 * 1024 * 15);
    report.wal.archived_count = Some(142);
    report.checkpointer.timed_checkpoints = 100;
    report.checkpointer.requested_checkpoints = 5;

    report.xid_freeze.push(XidFreezeMetric {
        database_name: "ignatius_demo".to_string(),
        datfrozenxid_age: 15_000_000,
        autovacuum_freeze_max_age: 200_000_000,
        wraparound_pct: 0.75,
        oldest_table_name: Some("orders".to_string()),
        oldest_table_age: Some(14_900_000),
    });

    report.standbys.push(ReplicationStandby {
        pid: 1234,
        client_addr: Some("10.0.0.2".to_string()),
        application_name: "replica_1".to_string(),
        state: "streaming".to_string(),
        sync_state: "async".to_string(),
        sent_lsn: Some("0/15A20B0".to_string()),
        write_lag_bytes: Some(0),
        flush_lag_bytes: Some(0),
        replay_lag_bytes: Some(128),
        replay_lag_ms: Some(1.2),
    });

    // 1. Table
    let table = report.render_table(TelemetrySection::All);
    assert!(table.contains("Ignatius Transaction & WAL Observability"));
    assert!(table.contains("0/15A20B0"));
    assert!(table.contains("Checkpointer & Background Writer"));
    assert!(table.contains("Write-Ahead Log (WAL) & Archiver"));
    assert!(table.contains("Transaction ID (XID) Wraparound Forensics"));
    assert!(table.contains("Streaming Replication Standbys"));
    assert!(table.contains("replica_1"));

    // 2. JSON
    let json = report.render_json();
    assert!(json.contains("\"current_lsn\": \"0/15A20B0\""));
    assert!(json.contains("\"archived_count\": 142"));
    assert!(json.contains("\"standbys\":"));

    // 3. Plain
    let plain = report.render_plain(TelemetrySection::Wal);
    assert!(plain.contains("Write-Ahead Log (WAL) & Archiver"));
}

#[test]
fn the_report_escapes_every_server_text() {
    crate::query::value::tests::assert_report_is_safe(|name| {
        TelemetryReport {
            wal: WalStats {
                current_lsn: name("0/0"),
                last_archived_wal: Some(name("wal")),
                ..Default::default()
            },
            databases: vec![DatabaseXactStats {
                database_name: name("db"),
                ..Default::default()
            }],
            xid_freeze: vec![XidFreezeMetric {
                database_name: name("db"),
                oldest_table_name: Some(name("table")),
                ..Default::default()
            }],
            standbys: vec![ReplicationStandby {
                application_name: name("standby"),
                state: name("state"),
                sync_state: name("sync"),
                ..Default::default()
            }],
            ..Default::default()
        }
        .render_plain(TelemetrySection::All)
    });
}

#[test]
fn what_the_server_did_not_give_reads_unknown_and_not_zero() {
    let report = TelemetryReport {
        standbys: vec![ReplicationStandby {
            sync_state: "unknown".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let text = report.render_table(TelemetrySection::All);
    for line in [
        "WAL Bytes:        unknown (unknown records, unknown FPI)",
        "WAL Write/Sync:   unknown write / unknown sync",
    ] {
        assert!(text.contains(line), "missing {line:?} in:\n{text}");
    }
    let checkpoints = text
        .lines()
        .find(|line| line.starts_with("0 / 0"))
        .expect("the checkpoint counters");
    assert!(checkpoints.trim_end().ends_with("unknown"), "{checkpoints}");
    let standby = text
        .lines()
        .rfind(|line| !line.is_empty())
        .expect("the standby");
    assert!(standby.contains(" unknown "), "{standby}");
    assert!(!standby.contains("0 B"), "{standby}");
    assert_eq!(report.standbys[0].client_label(), "unknown");
}

#[test]
fn a_part_that_could_not_be_read_is_not_shown_as_none() {
    let report = TelemetryReport {
        not_available: vec![
            MissingPart::new("standbys", "permission denied"),
            MissingPart::new("archiver", "timeout"),
        ],
        ..Default::default()
    };
    let text = report.render_table(TelemetrySection::All);
    assert!(
        text.contains("Archived WALs: unknown | Archive Failures: unknown | Standbys: unknown"),
        "{text}"
    );
    assert!(
        text.contains("Archiver Status:  Not available: timeout"),
        "{text}"
    );
    assert!(text.contains("Not available: permission denied"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&report.render_json()).expect("JSON");
    assert!(json["standbys"].is_null(), "{json}");
    assert!(json["wal"]["archived_count"].is_null(), "{json}");
    assert!(json["wal"]["current_lsn"].is_string(), "{json}");
}

#[test]
fn truncated_databases_are_disclosed_in_text_and_json() {
    let report = TelemetryReport {
        databases: vec![DatabaseXactStats {
            database_name: "app".to_owned(),
            xact_commit: 10,
            ..Default::default()
        }],
        truncated_databases: true,
        ..Default::default()
    };

    let text = report.render_table(TelemetrySection::All);
    assert!(
        text.contains("Database transaction metrics truncated at 1 databases"),
        "{text}"
    );
    assert!(
        text.contains("Showing top 1 databases (truncated at catalog bound)."),
        "{text}"
    );

    let json: serde_json::Value = serde_json::from_str(&report.render_json()).expect("JSON");
    assert_eq!(json["truncated_databases"], true);

    let legacy_json = r#"{
        "checkpointer": {"timed_checkpoints":0,"requested_checkpoints":0,"write_time_ms":0.0,"sync_time_ms":0.0,"buffers_checkpoint":0,"buffers_clean":0,"buffers_backend":null,"buffers_backend_fsync":null,"buffers_alloc":0},
        "wal": {"current_lsn":"0/0","wal_records":null,"wal_fpi":null,"wal_bytes":null,"wal_buffers_full":null,"wal_write_time_ms":null,"wal_sync_time_ms":null,"archived_count":null,"failed_count":null,"last_archived_wal":null,"last_failed_wal":null},
        "databases": [],
        "xid_freeze": [],
        "standbys": []
    }"#;
    let parsed: TelemetryReport = serde_json::from_str(legacy_json).expect("legacy json");
    assert!(!parsed.truncated_databases);
}
