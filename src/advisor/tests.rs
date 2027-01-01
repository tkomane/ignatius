//! Unit tests for index advisor, bloat forensics, and hypothetical indexing.

use super::*;

#[test]
fn redundant_index_generates_safe_concurrent_drop_sql() {
    let item = RedundantIndex {
        schema: "public".into(),
        table: "orders".into(),
        index_name: "idx_orders_user_id".into(),
        covering_index: Some("idx_orders_user_id_status".into()),
        reason: RedundantReason::PrefixCovered,
        columns: vec!["user_id".into()],
        size_bytes: 16 * 1024 * 1024,
        scans: 12,
    };

    assert_eq!(
        item.suggested_drop_sql(),
        "DROP INDEX CONCURRENTLY IF EXISTS \"public\".\"idx_orders_user_id\";"
    );
    assert_eq!(item.reason.label(), "PREFIX COVERED");
}

#[test]
fn bloated_index_generates_safe_concurrent_reindex_sql() {
    let item = IndexBloatMetric {
        schema: "ecommerce".into(),
        table: "line_items".into(),
        index_name: "line_items_pkey".into(),
        total_bytes: 100 * 1024 * 1024,
        wasted_bytes: 42 * 1024 * 1024,
        bloat_pct: 42.0,
    };

    assert_eq!(
        item.suggested_reindex_sql(),
        "REINDEX INDEX CONCURRENTLY \"ecommerce\".\"line_items_pkey\";"
    );
}

#[test]
fn unindexed_foreign_key_generates_canonical_concurrent_create_sql() {
    let fk = UnindexedForeignKey {
        constraint_name: "fk_order_customer".into(),
        schema: "public".into(),
        child_table: "orders".into(),
        columns: vec!["customer_id".into(), "tenant_id".into()],
        parent_table: "customers".into(),
    };

    assert_eq!(
        fk.suggested_index_name(),
        "idx_orders_customer_id_tenant_id"
    );
    assert_eq!(
        fk.suggested_create_sql(),
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS \"idx_orders_customer_id_tenant_id\" ON \"public\".\"orders\" (\"customer_id\", \"tenant_id\");"
    );
}

#[test]
fn advisor_report_calculates_health_score_and_reclaimable_space() {
    let mut report = AdvisorReport::default();
    assert_eq!(report.health_score(), 100);
    assert_eq!(report.total_reclaimable_bytes(), 0);

    report.redundant_indexes.push(RedundantIndex {
        schema: "public".into(),
        table: "users".into(),
        index_name: "users_email_idx".into(),
        covering_index: None,
        reason: RedundantReason::ExactDuplicate,
        columns: vec!["email".into()],
        size_bytes: 10 * 1024 * 1024,
        scans: 0,
    });

    report.bloated_indexes.push(IndexBloatMetric {
        schema: "public".into(),
        table: "events".into(),
        index_name: "events_created_at_idx".into(),
        total_bytes: 50 * 1024 * 1024,
        wasted_bytes: 25 * 1024 * 1024,
        bloat_pct: 50.0,
    });

    report.unindexed_foreign_keys.push(UnindexedForeignKey {
        constraint_name: "fk_event_actor".into(),
        schema: "public".into(),
        child_table: "events".into(),
        columns: vec!["actor_id".into()],
        parent_table: "actors".into(),
    });

    // 100 - (1*3 + 1*5 + 1*4) = 100 - 12 = 88%
    assert_eq!(report.health_score(), 88);
    // 10 MB + 25 MB = 35 MB
    assert_eq!(report.total_reclaimable_bytes(), 35 * 1024 * 1024);
    assert_eq!(report.format_reclaimable(), "35.0 MB");
}

#[test]
fn advisor_report_renders_table_json_and_plain() {
    let mut report = AdvisorReport {
        hypopg_installed: true,
        ..Default::default()
    };

    report.redundant_indexes.push(RedundantIndex {
        schema: "public".into(),
        table: "users".into(),
        index_name: "users_email_idx".into(),
        covering_index: Some("users_email_unique".into()),
        reason: RedundantReason::ExactDuplicate,
        columns: vec!["email".into()],
        size_bytes: 5 * 1024 * 1024,
        scans: 0,
    });

    report.hypo_tests.push(HypoIndexTestResult {
        proposed_index_sql: "CREATE INDEX ON users(status);".into(),
        query_text: "SELECT * FROM users WHERE status = 'active'".into(),
        hypo_available: true,
        original_cost: 1420.5,
        hypo_cost: 12.3,
        cost_reduction_pct: 99.1,
        used_in_plan: true,
        notice: None,
    });

    let table = report.render_table(AdvisorSection::All);
    assert!(table.contains("Ignatius Index Advisor & Bloat Forensics"));
    assert!(table.contains("users_email_idx"));
    assert!(table.contains("EXACT DUPLICATE"));
    assert!(table.contains("HypoPG Status: ENABLED"));

    let json = report.render_json();
    assert!(json.contains("\"users_email_idx\""));
    assert!(json.contains("\"hypopg_installed\": true"));

    let plain = report.render_plain(AdvisorSection::Redundant);
    assert!(plain.contains("Redundant & Unused Indexes"));
}

#[test]
fn format_bytes_handles_various_scales() {
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KB");
    assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MB");
    assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.0 GB");
}

#[test]
fn advisor_section_parsing() {
    assert_eq!(
        AdvisorSection::from_str_loose("all"),
        Some(AdvisorSection::All)
    );
    assert_eq!(
        AdvisorSection::from_str_loose("redundant"),
        Some(AdvisorSection::Redundant)
    );
    assert_eq!(
        AdvisorSection::from_str_loose("duplicates"),
        Some(AdvisorSection::Redundant)
    );
    assert_eq!(
        AdvisorSection::from_str_loose("bloat"),
        Some(AdvisorSection::Bloat)
    );
    assert_eq!(
        AdvisorSection::from_str_loose("unindexed"),
        Some(AdvisorSection::Unindexed)
    );
    assert_eq!(
        AdvisorSection::from_str_loose("hypo"),
        Some(AdvisorSection::Hypo)
    );
    assert_eq!(AdvisorSection::from_str_loose("unknown"), None);
}

#[test]
fn the_report_escapes_every_server_text() {
    crate::query::value::tests::assert_report_is_safe(|name| {
        AdvisorReport {
            redundant_indexes: vec![RedundantIndex {
                schema: name("s"),
                table: name("t"),
                index_name: name("i"),
                covering_index: Some(name("c")),
                reason: RedundantReason::Unused,
                columns: vec![name("col")],
                size_bytes: 1,
                scans: 0,
            }],
            bloated_indexes: vec![IndexBloatMetric {
                schema: name("s"),
                table: name("t"),
                index_name: name("i"),
                total_bytes: 2,
                wasted_bytes: 1,
                bloat_pct: 50.0,
            }],
            unindexed_foreign_keys: vec![UnindexedForeignKey {
                constraint_name: name("fk"),
                schema: name("s"),
                child_table: name("child"),
                columns: vec![name("col")],
                parent_table: name("parent"),
            }],
            hypo_tests: vec![HypoIndexTestResult {
                proposed_index_sql: name("CREATE INDEX"),
                query_text: name("SELECT 1"),
                hypo_available: true,
                original_cost: 2.0,
                hypo_cost: 1.0,
                cost_reduction_pct: 50.0,
                used_in_plan: true,
                notice: None,
            }],
            hypopg_installed: true,
            ..Default::default()
        }
        .render_plain(AdvisorSection::All)
    });
}

fn index(name: &str, keys: &[&str]) -> IndexFacts {
    IndexFacts {
        schema: "s".into(),
        table: "t".into(),
        index_name: name.into(),
        access_method: "btree".into(),
        keys: keys
            .iter()
            .map(|definition| IndexKey {
                definition: (*definition).into(),
                operator_class: 1978,
                collation: 0,
                sort_options: 0,
                class_options: String::new(),
            })
            .collect(),
        included: Vec::new(),
        predicate: None,
        storage_options: Vec::new(),
        enforces: false,
        foreign_keys: Vec::new(),
        usable: true,
        size_bytes: 8192,
        scans: 1,
    }
}

/// Names of the redundant indexes with their covers.
fn covers(indexes: &[IndexFacts]) -> Vec<(String, Option<String>)> {
    redundant_indexes(indexes, 0)
        .into_iter()
        .map(|found| (found.index_name, found.covering_index))
        .collect()
}

#[test]
fn an_index_that_differs_in_any_way_that_matters_is_not_a_duplicate() {
    assert_eq!(
        covers(&[index("one", &["a"]), index("two", &["a"])]),
        [("two".to_owned(), Some("one".to_owned()))]
    );
    let changes: [fn(&mut IndexFacts); 9] = [
        |index| index.predicate = Some("(b > 5)".into()),
        |index| index.included = vec!["c".into()],
        |index| index.access_method = "hash".into(),
        |index| index.keys[0].operator_class = 1994,
        |index| index.keys[0].collation = 950,
        |index| index.keys[0].sort_options = 1,
        |index| index.keys[0].class_options = "{siglen=32}".into(),
        |index| index.table = "other".into(),
        |index| index.usable = false,
    ];
    for (at, change) in changes.iter().enumerate() {
        let mut other = index("two", &["a"]);
        change(&mut other);
        // With INCLUDE it covers the other, and never the other way round.
        let expected = if at == 1 {
            vec![("one".to_owned(), Some("two".to_owned()))]
        } else {
            Vec::new()
        };
        assert_eq!(covers(&[index("one", &["a"]), other]), expected, "{at}");
    }
}

#[test]
fn an_index_that_enforces_something_is_never_redundant_and_may_cover() {
    let mut key = index("key", &["a"]);
    key.enforces = true;
    key.scans = 0;
    key.size_bytes = 1;
    let mut other = key.clone();
    other.index_name = "other_key".into();
    assert_eq!(
        covers(&[key.clone(), other, index("wide", &["a", "b"])]),
        []
    );
    // The plain index goes, although it is the larger one.
    assert_eq!(
        covers(&[key, index("plain", &["a"])]),
        [("plain".to_owned(), Some("key".to_owned()))]
    );
}

#[test]
fn an_index_that_covers_another_is_not_called_unused() {
    let mut wide = index("wide", &["a", "b"]);
    wide.scans = 0;
    let mut alone = index("alone", &["z"]);
    alone.scans = 0;
    assert_eq!(
        covers(&[index("narrow", &["a"]), wide, alone]),
        [
            ("narrow".to_owned(), Some("wide".to_owned())),
            ("alone".to_owned(), None)
        ]
    );
}

#[test]
fn an_index_without_scans_stays_when_a_foreign_key_has_no_other() {
    let unused = |name: &str, keys: &[&str], foreign_keys: &[u32]| {
        let mut index = index(name, keys);
        index.scans = 0;
        index.foreign_keys = foreign_keys.to_vec();
        index
    };
    // The only one for the key 7.
    assert_eq!(covers(&[unused("fk", &["a"], &[7])]), []);
    // Each of two could go, but not both.
    let other = unused("other", &["a", "c"], &[7]);
    assert_eq!(
        covers(&[unused("fk", &["a", "b"], &[7]), other.clone()]),
        []
    );
    // One that stays supports it too, so this one is only unused.
    let mut scanned = other.clone();
    scanned.scans = 1;
    assert_eq!(
        covers(&[unused("fk", &["a", "b"], &[7]), scanned.clone()]),
        [("fk".to_owned(), None)]
    );
    // But not for the key 8, and an index that is being built supports nothing.
    assert_eq!(
        covers(&[unused("fk", &["a", "b"], &[7, 8]), scanned.clone()]),
        []
    );
    scanned.usable = false;
    assert_eq!(covers(&[unused("fk", &["a", "b"], &[7]), scanned]), []);
    // A duplicate goes whether or not a foreign key needs one of the two.
    assert_eq!(
        covers(&[unused("one", &["a"], &[7]), unused("two", &["a"], &[7])]),
        [("two".to_owned(), Some("one".to_owned()))]
    );
}

#[test]
fn a_prefix_covers_only_in_a_btree() {
    let mut narrow = index("narrow", &["a"]);
    let mut wide = index("wide", &["a", "b"]);
    narrow.access_method = "brin".into();
    wide.access_method = "brin".into();
    assert_eq!(covers(&[narrow, wide]), []);
}

#[test]
fn the_expected_size_follows_the_width_of_the_columns() {
    let column = |average_width, type_length, alignment| StoredColumn {
        average_width,
        null_fraction: 0.0,
        type_length,
        alignment,
    };
    // PostgreSQL 18.7 builds 2745 pages for a million bigint keys.
    let pages = expected_btree_pages(1e6, &[column(8, 8, 8)], 90, 8192).expect("pages");
    assert!((2_700..2_800).contains(&pages), "{pages}");
    let wide = expected_btree_pages(1e6, &[column(65, -1, 4)], 90, 8192).expect("pages");
    assert!(wide > pages * 3, "{wide}");
    assert_eq!(
        expected_btree_pages(-1.0, &[column(8, 8, 8)], 90, 8192),
        None
    );
    assert_eq!(expected_btree_pages(1.0, &[], 90, 8192), None);
}

#[test]
fn a_missing_part_is_unknown_in_the_table_and_null_in_json() {
    let report = AdvisorReport {
        not_available: vec![
            MissingPart::new("bloated_indexes", "no \u{1b}[31mright"),
            MissingPart::new("unindexed_foreign_keys", "timeout"),
        ],
        ..Default::default()
    };
    let text = report.render_table(AdvisorSection::All);
    assert!(text.contains("Health Score: unknown"), "{text}");
    assert!(
        text.contains("Bloated: unknown | Unindexed FKs: unknown"),
        "{text}"
    );
    assert!(text.contains("Not available: timeout"), "{text}");
    assert!(!text.contains("No bloated"), "{text}");
    assert!(!text.contains("All foreign keys"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
    let json: serde_json::Value = serde_json::from_str(&report.render_json()).expect("JSON");
    assert!(json["bloated_indexes"].is_null(), "{json}");
    assert!(json["unindexed_foreign_keys"].is_null(), "{json}");
    assert_eq!(json["not_available"][1]["reason"], "timeout");
}

#[test]
fn the_health_score_does_not_wrap_around() {
    let report = AdvisorReport {
        redundant_indexes: redundant_indexes(
            &(0..100)
                .map(|at| {
                    let mut unused = index(&format!("i{at}"), &["a"]);
                    unused.table = format!("t{at}");
                    unused.scans = 0;
                    unused
                })
                .collect::<Vec<_>>(),
            0,
        ),
        ..Default::default()
    };
    assert_eq!(report.redundant_indexes.len(), 100);
    assert_eq!(report.health_score(), 10);
}

#[test]
fn long_index_names_stay_apart_after_postgresql_cuts_them() {
    let name = |column: &str| {
        UnindexedForeignKey {
            constraint_name: "fk".into(),
            schema: "public".into(),
            child_table: "é".repeat(27),
            columns: vec![column.into()],
            parent_table: "parent".into(),
        }
        .suggested_index_name()
    };
    let (billing, shipping) = (name("billing_address_id"), name("shipping_address_id"));
    assert_ne!(billing, shipping);
    for name in [billing, shipping] {
        // PostgreSQL keeps 63 bytes.
        assert!(name.len() <= 63 && name.starts_with("idx_é"), "{name}");
    }
}
