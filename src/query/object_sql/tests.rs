//! Unit tests for pure Object Tree quick-SQL builders.

use super::*;
use crate::query::parameters;

fn s(val: &str) -> String {
    val.to_owned()
}

fn column(name: &str, requires_default_on_insert: bool) -> ColumnInfo {
    ColumnInfo {
        name: name.to_owned(),
        data_type: "integer".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert,
    }
}

#[test]
fn select_preview_uses_loaded_columns_or_falls_back_to_star() {
    let star = build_select_preview_sql("public", "orders", &[], DEFAULT_PREVIEW_LIMIT)
        .expect("star preview");
    assert_eq!(star, "SELECT *\nFROM \"public\".\"orders\"\nLIMIT 100;");

    let cols = build_select_preview_sql("Sales", "Order Items", &[s("id"), s("unit\"price")], 25)
        .expect("column preview");
    assert_eq!(
        cols,
        "SELECT \"id\", \"unit\"\"price\"\nFROM \"Sales\".\"Order Items\"\nLIMIT 25;"
    );

    let zero_limit = build_select_preview_sql("public", "orders", &[], 0).expect("clamped limit");
    assert!(zero_limit.ends_with("LIMIT 1;"), "{zero_limit}");
}

#[test]
fn count_sql_quotes_identifiers_safely() {
    let sql = build_count_sql("my-schema", "weird\"table").expect("count sql");
    assert_eq!(
        sql,
        "SELECT count(*) AS row_count\nFROM \"my-schema\".\"weird\"\"table\";"
    );
}

#[test]
fn insert_template_numbers_and_deduplicates_only_explicit_values_in_catalogue_order() {
    let cols = [
        column("id", true),
        column("user.name", true),
        column("user name", false),
        column("calc", true),
        column("終", false),
        column("user-name", false),
        column("1st_col", false),
        column("unit\"price", false),
    ];
    let sql = build_insert_template_sql("Sales", "events", &cols.each_ref()).expect("template");
    assert_eq!(
        sql,
        concat!(
            "INSERT INTO \"Sales\".\"events\" (\"user name\", \"終\", \"user-name\", \"1st_col\", \"unit\"\"price\")\n",
            "VALUES (:user_name, :param_2, :user_name_2, :p_1st_col, :unit_price);"
        )
    );

    let discovered = parameters::discover(&sql).expect("valid placeholders");
    assert_eq!(
        discovered.names(),
        &[
            "user_name",
            "param_2",
            "user_name_2",
            "p_1st_col",
            "unit_price"
        ]
    );
}

#[test]
fn insert_template_uses_default_values_when_all_known_columns_require_them() {
    let cols = [column("identity", true), column("generated", true)];
    let sql = build_insert_template_sql("my-schema", "ord\"ers", &cols.each_ref()).unwrap();
    assert_eq!(
        sql,
        "INSERT INTO \"my-schema\".\"ord\"\"ers\" DEFAULT VALUES;"
    );
    assert!(parameters::discover(&sql).unwrap().is_empty());
}

#[test]
fn column_list_and_insert_template_require_non_empty_columns() {
    assert_eq!(build_column_list_sql(&[]), Err(ObjectSqlError::NoColumns));
    assert_eq!(
        build_insert_template_sql("public", "orders", &[]),
        Err(ObjectSqlError::NoColumns)
    );
    let cols = vec![s("id"), s("café")];
    assert_eq!(
        build_column_list_sql(&cols).expect("column list"),
        "\"id\", \"café\""
    );
}

#[test]
fn builders_reject_empty_identifiers_and_nul_bytes() {
    assert_eq!(
        build_count_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_count_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_column_list_sql(&[s("")]),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_count_sql("pub\0lic", "orders"),
        Err(ObjectSqlError::EmbeddedNul { what: "schema" })
    );
    assert_eq!(
        build_count_sql("public", "ord\0ers"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_select_preview_sql("public", "orders", &[s("a\0b")], 10),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
    for (name, expected) in [
        ("", ObjectSqlError::EmptyIdentifier { what: "column" }),
        ("a\0b", ObjectSqlError::EmbeddedNul { what: "column" }),
    ] {
        let cols = [column("user_value", false), column(name, true)];
        assert_eq!(
            build_insert_template_sql("public", "orders", &cols.each_ref()),
            Err(expected)
        );
    }
}

#[test]
fn insert_template_limits_all_loaded_columns_before_filtering() {
    let columns: Vec<_> = (0..=MAX_OBJECT_SQL_COLUMNS)
        .map(|i| column(&format!("c_{i}"), i != 0))
        .collect();
    let refs: Vec<_> = columns.iter().collect();
    let sql = build_insert_template_sql("public", "wide", &refs[..MAX_OBJECT_SQL_COLUMNS]).unwrap();
    assert_eq!(
        sql,
        "INSERT INTO \"public\".\"wide\" (\"c_0\")\nVALUES (:c_0);"
    );
    assert_eq!(
        build_insert_template_sql("public", "wide", &refs),
        Err(ObjectSqlError::TooManyColumns {
            count: MAX_OBJECT_SQL_COLUMNS + 1,
            max: MAX_OBJECT_SQL_COLUMNS,
        })
    );
}

#[test]
fn insert_template_discovers_64_values_even_with_an_extra_generated_column() {
    let names: Vec<_> = (1..=64).map(|i| format!("c_{i}")).collect();
    let mut columns: Vec<_> = names.iter().map(|name| column(name, false)).collect();
    columns.push(column("computed", true));
    let refs: Vec<_> = columns.iter().collect();
    for loaded in [&refs[..64], refs.as_slice()] {
        assert_eq!(insert_template_parameter_count(loaded), Ok(64));
        let sql = build_insert_template_sql("public", "wide", loaded).unwrap();
        assert_eq!(
            parameters::discover(&sql).unwrap().names(),
            names.as_slice()
        );
        assert!(!sql.contains("computed"));
    }
}

#[test]
fn insert_template_refuses_65_writable_columns_and_accepts_65_generated_columns() {
    let mut columns: Vec<_> = (1..=65).map(|i| column(&format!("c_{i}"), false)).collect();
    let refs: Vec<_> = columns.iter().collect();
    let error = insert_template_parameter_count(&refs).unwrap_err();
    assert_eq!(
        error,
        ObjectSqlError::TooManyNamedParameters { count: 65, max: 64 }
    );
    assert_eq!(error.to_string(), "65 values, max 64. Column list");
    assert_eq!(
        build_insert_template_sql("public", "wide", &refs),
        Err(error)
    );

    for col in &mut columns {
        col.requires_default_on_insert = true;
    }
    let refs: Vec<_> = columns.iter().collect();
    assert_eq!(insert_template_parameter_count(&refs), Ok(0));
    assert_eq!(
        build_insert_template_sql("public", "wide", &refs).unwrap(),
        "INSERT INTO \"public\".\"wide\" DEFAULT VALUES;"
    );
}

#[test]
fn insert_template_validates_raw_column_count_and_names_before_prompt_limit() {
    let mut columns: Vec<_> = (0..=MAX_OBJECT_SQL_COLUMNS)
        .map(|i| column(&format!("c_{i}"), false))
        .collect();
    columns[65] = column("bad\0name", true);
    let refs: Vec<_> = columns.iter().collect();
    assert_eq!(
        build_insert_template_sql("public", "wide", &refs),
        Err(ObjectSqlError::TooManyColumns {
            count: MAX_OBJECT_SQL_COLUMNS + 1,
            max: MAX_OBJECT_SQL_COLUMNS,
        })
    );
    assert_eq!(
        build_insert_template_sql("public", "wide", &refs[..66]),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn insert_template_limits_final_sql_bytes_for_both_insert_shapes() {
    for requires_default in [false, true] {
        let col = column("value", requires_default);
        let shortest = build_insert_template_sql("s", "t", &[&col]).unwrap();
        let mut schema = "s".repeat(MAX_OBJECT_SQL_BYTES - shortest.len() + 1);
        let at_limit = build_insert_template_sql(&schema, "t", &[&col]).unwrap();
        assert_eq!(at_limit.len(), MAX_OBJECT_SQL_BYTES);
        schema.push('s');
        assert_eq!(
            build_insert_template_sql(&schema, "t", &[&col]),
            Err(ObjectSqlError::ExceedsByteCap {
                bytes: MAX_OBJECT_SQL_BYTES + 1,
                max: MAX_OBJECT_SQL_BYTES,
            })
        );
    }
}

#[test]
fn builders_enforce_column_and_byte_caps() {
    let too_many: Vec<String> = (0..=MAX_OBJECT_SQL_COLUMNS)
        .map(|i| format!("c_{i}"))
        .collect();
    assert_eq!(
        build_column_list_sql(&too_many),
        Err(ObjectSqlError::TooManyColumns {
            count: MAX_OBJECT_SQL_COLUMNS + 1,
            max: MAX_OBJECT_SQL_COLUMNS,
        })
    );
    assert_eq!(
        build_select_preview_sql("public", "wide", &too_many, 10),
        Err(ObjectSqlError::TooManyColumns {
            count: MAX_OBJECT_SQL_COLUMNS + 1,
            max: MAX_OBJECT_SQL_COLUMNS,
        })
    );

    let giant = "x".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_count_sql("public", &giant),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn relation_kind_predicates_match_postgresql_semantics() {
    for kind in [
        ObjectKind::Table,
        ObjectKind::View,
        ObjectKind::MaterializedView,
        ObjectKind::PartitionedTable,
        ObjectKind::ForeignTable,
    ] {
        assert!(is_queryable_relation(kind));
    }
    assert!(!is_queryable_relation(ObjectKind::Index));
    assert!(!is_queryable_relation(ObjectKind::Function));
    assert!(!is_queryable_relation(ObjectKind::Sequence));

    assert!(is_insertable_relation(ObjectKind::Table));
    assert!(is_insertable_relation(ObjectKind::PartitionedTable));
    assert!(is_insertable_relation(ObjectKind::ForeignTable));
    assert!(!is_insertable_relation(ObjectKind::View));
    assert!(!is_insertable_relation(ObjectKind::MaterializedView));
}

fn pk_column(name: &str) -> ColumnInfo {
    ColumnInfo {
        primary_key: true,
        ..column(name, true)
    }
}

#[test]
fn qualified_name_sql_quotes_identifiers_and_rejects_invalid_inputs() {
    assert_eq!(
        build_qualified_name_sql("public", "orders").unwrap(),
        "\"public\".\"orders\""
    );
    assert_eq!(
        build_qualified_name_sql("My\"Schema", "order items").unwrap(),
        "\"My\"\"Schema\".\"order items\""
    );
    assert_eq!(
        build_qualified_name_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_qualified_name_sql("public", "bad\0tbl"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
}

#[test]
fn update_template_guards_with_primary_keys_or_safe_false_condition() {
    let mut id = pk_column("id");
    id.requires_default_on_insert = true;
    let tenant = pk_column("tenant_id");
    let generated = column("total_cents", true);
    let label = column("display name", false);
    let dup = column("display-name", false);
    let cols = [&id, &tenant, &generated, &label, &dup];

    let sql = build_update_template_sql("Sales", "Order Items", &cols).unwrap();
    assert_eq!(
        sql,
        concat!(
            "UPDATE \"Sales\".\"Order Items\"\n",
            "SET \"display name\" = :display_name,\n",
            "    \"display-name\" = :display_name_2\n",
            "WHERE \"id\" = :id\n",
            "  AND \"tenant_id\" = :tenant_id;"
        )
    );
    assert_eq!(
        parameters::discover(&sql).unwrap().names(),
        &["display_name", "display_name_2", "id", "tenant_id"]
    );

    // Table without loaded primary keys emits explicit safe false guard.
    let no_pk = [column("note", false)];
    let guarded = build_update_template_sql("public", "notes", &no_pk.each_ref()).unwrap();
    assert_eq!(
        guarded,
        "UPDATE \"public\".\"notes\"\nSET \"note\" = :note\nWHERE /* add condition */ false;"
    );

    // Table whose columns are all primary keys or generated has nothing updatable.
    assert_eq!(
        build_update_template_sql("public", "pk_only", &[&id, &generated]),
        Err(ObjectSqlError::NoUpdatableColumns)
    );

    // Over 64 combined SET + WHERE distinct parameters is refused.
    let wide: Vec<ColumnInfo> = (0..65).map(|i| column(&format!("c_{i}"), false)).collect();
    let refs: Vec<&ColumnInfo> = wide.iter().collect();
    assert_eq!(
        build_update_template_sql("public", "wide", &refs),
        Err(ObjectSqlError::TooManyNamedParameters { count: 65, max: 64 })
    );
}

#[test]
fn delete_template_guards_with_primary_keys_or_safe_false_condition() {
    let pk1 = pk_column("org_id");
    let pk2 = pk_column("user_id");
    let note = column("note", false);
    let cols = [&pk1, &pk2, &note];

    let sql = build_delete_template_sql("auth", "memberships", &cols).unwrap();
    assert_eq!(
        sql,
        concat!(
            "DELETE FROM \"auth\".\"memberships\"\n",
            "WHERE \"org_id\" = :org_id\n",
            "  AND \"user_id\" = :user_id;"
        )
    );
    assert_eq!(
        parameters::discover(&sql).unwrap().names(),
        &["org_id", "user_id"]
    );

    // Unexpanded table without loaded columns still builds safely.
    let unexpanded = build_delete_template_sql("public", "temp\"tbl", &[]).unwrap();
    assert_eq!(
        unexpanded,
        "DELETE FROM \"public\".\"temp\"\"tbl\"\nWHERE /* add condition */ false;"
    );
}

#[test]
fn select_latest_column_distribution_distinct_and_relation_size_quote_safely() {
    let pk = pk_column("id");
    let created = column("created_at", false);
    let status = column("status", false);
    let cols = [&pk, &created, &status];

    // Defaults to PK DESC ordering when no preferred column is provided.
    let by_pk = build_select_latest_sql("public", "orders", &cols, None, 100).unwrap();
    assert_eq!(
        by_pk,
        "SELECT \"id\", \"created_at\", \"status\"\nFROM \"public\".\"orders\"\nORDER BY \"id\" DESC\nLIMIT 100;"
    );

    // Preferred column overrides PK ordering.
    let by_col =
        build_select_latest_sql("public", "orders", &cols, Some("created_at"), 50).unwrap();
    assert!(by_col.contains("ORDER BY \"created_at\" DESC\nLIMIT 50;"));

    // Table without PK falls back to first column DESC.
    let no_pk_cols = [&created, &status];
    let fallback = build_select_latest_sql("public", "events", &no_pk_cols, None, 100).unwrap();
    assert!(fallback.contains("ORDER BY \"created_at\" DESC"));

    let dist = build_column_distribution_sql("Analytics", "o'connor", "user name", 100).unwrap();
    assert_eq!(
        dist,
        "SELECT \"user name\", count(*) AS row_count\nFROM \"Analytics\".\"o'connor\"\nGROUP BY \"user name\"\nORDER BY row_count DESC\nLIMIT 100;"
    );

    let distinct = build_column_distinct_sql("public", "orders", "status", 0).unwrap();
    assert_eq!(
        distinct,
        "SELECT DISTINCT \"status\"\nFROM \"public\".\"orders\"\nORDER BY \"status\"\nLIMIT 1;"
    );

    let size = build_relation_size_sql("Analytics", "o'connor\"v1").unwrap();
    assert!(size.contains("'\"Analytics\".\"o''connor\"\"v1\"'::regclass"));
    assert!(size.contains("pg_total_relation_size"));
    assert!(size.contains("pg_relation_size"));
    assert!(size.contains("pg_indexes_size"));

    assert_eq!(
        build_select_latest_sql("public", "orders", &[], None, 100),
        Err(ObjectSqlError::NoColumns)
    );
    assert_eq!(
        build_column_distribution_sql("public", "orders", "", 100),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_relation_size_sql("public", "bad\0name"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
}

#[test]
fn table_stats_index_usage_null_check_and_analyze_escape_cleanly() {
    let stats = build_table_stats_sql("o'brian", "o'connor\"v1").unwrap();
    assert!(stats.contains("FROM pg_stat_user_tables"));
    assert!(stats.contains("schemaname = 'o''brian'"));
    assert!(stats.contains("relname = 'o''connor\"v1'"));

    let idx = build_index_usage_sql("public", "o'connor").unwrap();
    assert!(idx.contains("FROM pg_stat_user_indexes"));
    assert!(idx.contains("relname = 'o''connor'"));
    assert!(idx.contains("pg_size_pretty(pg_relation_size(indexrelid))"));

    let nulls = build_column_null_check_sql("public", "orders", "note\"col").unwrap();
    assert!(nulls.contains("count(\"note\"\"col\") AS non_null_rows"));
    assert!(nulls.contains("FROM \"public\".\"orders\";"));

    let analyze = build_analyze_template_sql("Analytics", "o'connor\"v1").unwrap();
    assert_eq!(analyze, "ANALYZE VERBOSE \"Analytics\".\"o'connor\"\"v1\";");

    assert_eq!(
        build_column_null_check_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_table_stats_sql("public", "bad\0name"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_analyze_template_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
}

#[test]
fn duplicates_locks_and_create_index_builders_enforce_quoting_and_pg_limits() {
    let dups = build_column_duplicates_sql("public", "orders", "email", 0).unwrap();
    assert_eq!(
        dups,
        "SELECT \"email\", count(*) AS duplicate_count\nFROM \"public\".\"orders\"\nGROUP BY \"email\"\nHAVING count(*) > 1\nORDER BY duplicate_count DESC, \"email\" ASC\nLIMIT 100;"
    );

    let locks = build_table_locks_sql("Analytics", "o'connor\"v1").unwrap();
    assert!(locks.contains("FROM pg_locks l"));
    assert!(locks.contains("'\"Analytics\".\"o''connor\"\"v1\"'::regclass"));

    let idx = build_create_index_template_sql("public", "orders", "user_id", false).unwrap();
    assert_eq!(
        idx,
        "CREATE INDEX CONCURRENTLY \"idx_orders_user_id\" ON \"public\".\"orders\" (\"user_id\");"
    );

    let idx_part =
        build_create_index_template_sql("public", "events_part", "created_at", true).unwrap();
    assert_eq!(
        idx_part,
        "CREATE INDEX \"idx_events_part_created_at\" ON \"public\".\"events_part\" (\"created_at\");"
    );

    let long_table = "t".repeat(45);
    let long_col = "c".repeat(45);
    let long_idx =
        build_create_index_template_sql("public", &long_table, &long_col, false).unwrap();
    let between_quotes = long_idx.split('"').nth(1).unwrap();
    assert!(between_quotes.len() <= 63, "{between_quotes}");

    assert_eq!(
        build_column_duplicates_sql("public", "orders", "", 10),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_table_locks_sql("public", "bad\0name"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_create_index_template_sql("", "orders", "id", false),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
}

#[test]
fn constraints_triggers_policies_and_vacuum_builders_quote_and_filter_safely() {
    for kind in [
        ObjectKind::Table,
        ObjectKind::PartitionedTable,
        ObjectKind::View,
        ObjectKind::MaterializedView,
        ObjectKind::ForeignTable,
        ObjectKind::Sequence,
        ObjectKind::Function,
        ObjectKind::Index,
    ] {
        assert_eq!(
            is_table_relation(kind),
            matches!(kind, ObjectKind::Table | ObjectKind::PartitionedTable)
        );
        assert_eq!(
            is_trigger_relation(kind),
            matches!(
                kind,
                ObjectKind::Table
                    | ObjectKind::View
                    | ObjectKind::PartitionedTable
                    | ObjectKind::ForeignTable
            )
        );
    }

    let cons = build_table_constraints_sql("Analytics", "o'connor\"1").unwrap();
    assert!(cons.contains("FROM pg_catalog.pg_constraint c"));
    assert!(cons.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(cons.contains("pg_catalog.pg_get_constraintdef(c.oid, true)"));

    let trigs = build_table_triggers_sql("Analytics", "o'connor\"1").unwrap();
    assert!(trigs.contains("FROM pg_catalog.pg_trigger t"));
    assert!(trigs.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(trigs.contains("AND NOT t.tgisinternal"));
    assert!(trigs.contains("pg_catalog.pg_get_triggerdef(t.oid, true)"));

    let pols = build_table_policies_sql("Analytics", "o'connor\"1").unwrap();
    assert!(pols.contains("FROM pg_catalog.pg_policies p"));
    assert!(pols.contains("p.schemaname = 'Analytics'"));
    assert!(pols.contains("p.tablename = 'o''connor\"1'"));

    let vac = build_vacuum_template_sql("Analytics", "o'connor\"1").unwrap();
    assert_eq!(
        vac,
        "VACUUM (VERBOSE, ANALYZE) \"Analytics\".\"o'connor\"\"1\";"
    );

    assert_eq!(
        build_table_constraints_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_triggers_sql("public", "bad\0trig"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_policies_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_vacuum_template_sql("public\0x", "orders"),
        Err(ObjectSqlError::EmbeddedNul { what: "schema" })
    );
}

#[test]
fn grants_io_partitions_and_column_stats_builders_quote_escape_and_validate() {
    let grants = build_table_grants_sql("Analytics", "o'connor\"1").unwrap();
    assert!(grants.contains("pg_catalog.aclexplode"));
    assert!(grants.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(grants.contains("pg_catalog.pg_get_userbyid"));

    let io_stats = build_table_io_stats_sql("Analytics", "o'connor\"1").unwrap();
    assert!(io_stats.contains("FROM pg_catalog.pg_statio_user_tables"));
    assert!(io_stats.contains("WHERE schemaname = 'Analytics'"));
    assert!(io_stats.contains("AND relname = 'o''connor\"1'"));
    assert!(io_stats.contains("AS heap_hit_pct"));

    let parts = build_table_partitions_sql("Analytics", "o'connor\"1").unwrap();
    assert!(parts.contains("FROM pg_catalog.pg_inherits i"));
    assert!(parts.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(parts.contains("pg_catalog.pg_get_expr(c.relpartbound, c.oid)"));

    let stats = build_column_stats_sql("Analytics", "o'connor\"1", "item's_key").unwrap();
    assert!(stats.contains("FROM pg_catalog.pg_stats"));
    assert!(stats.contains("WHERE schemaname = 'Analytics'"));
    assert!(stats.contains("AND tablename = 'o''connor\"1'"));
    assert!(stats.contains("AND attname = 'item''s_key'"));
    assert!(stats.contains("most_common_vals::text AS most_common_vals"));

    assert_eq!(
        build_table_grants_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_io_stats_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_partitions_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_column_stats_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_stats_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn foreign_keys_options_toast_and_column_minmax_builders_quote_escape_and_validate() {
    let fks = build_table_foreign_keys_sql("Analytics", "o'connor\"1").unwrap();
    assert!(fks.contains("FROM pg_catalog.pg_constraint c"));
    assert!(fks.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(fks.contains("WHERE c.contype = 'f'"));

    let opts = build_table_options_sql("Analytics", "o'connor\"1").unwrap();
    assert!(opts.contains("FROM pg_catalog.pg_class c"));
    assert!(opts.contains("LEFT JOIN pg_catalog.pg_tablespace ts"));
    assert!(opts.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(opts.contains("c.reloptions"));

    let toast = build_table_toast_sql("Analytics", "o'connor\"1").unwrap();
    assert!(toast.contains("LEFT JOIN pg_catalog.pg_class t ON t.oid = c.reltoastrelid"));
    assert!(toast.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(toast.contains("AS toast_total_size"));

    let minmax = build_column_minmax_sql("Analytics", "o'connor\"1", "unit\"price").unwrap();
    assert_eq!(
        minmax,
        "SELECT min(\"unit\"\"price\") AS min_value,\n       max(\"unit\"\"price\") AS max_value,\n       count(DISTINCT \"unit\"\"price\") AS distinct_values,\n       count(\"unit\"\"price\") AS non_null_rows,\n       count(*) AS total_rows\nFROM \"Analytics\".\"o'connor\"\"1\";"
    );

    assert_eq!(
        build_table_foreign_keys_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_options_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_toast_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_column_minmax_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_minmax_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn indexes_vacuum_columns_and_length_stats_builders_quote_escape_and_validate() {
    let idx = build_table_indexes_sql("Analytics", "o'connor\"1").unwrap();
    assert!(idx.contains("FROM pg_catalog.pg_index i"));
    assert!(idx.contains("LEFT JOIN pg_catalog.pg_am am"));
    assert!(idx.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));

    let vac = build_table_vacuum_status_sql("Analytics", "o'connor\"1").unwrap();
    assert!(vac.contains("FROM pg_catalog.pg_stat_user_tables s"));
    assert!(vac.contains("pg_catalog.age(c.relfrozenxid) AS xid_age"));
    assert!(vac.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));

    let cols = build_table_columns_sql("Analytics", "o'connor\"1").unwrap();
    assert!(cols.contains("FROM pg_catalog.pg_attribute a"));
    assert!(cols.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));
    assert!(cols.contains("AND NOT a.attisdropped"));

    let len = build_column_length_stats_sql("Analytics", "o'connor\"1", "full\"name").unwrap();
    assert!(len.contains("min(char_length(\"full\"\"name\"::text)) AS min_chars"));
    assert!(len.contains("max(octet_length(\"full\"\"name\"::text)) AS max_bytes"));
    assert!(len.contains("FROM \"Analytics\".\"o'connor\"\"1\";"));

    assert_eq!(
        build_table_indexes_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_vacuum_status_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_columns_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_column_length_stats_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_length_stats_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn table_rules_sequences_dependencies_and_column_percentiles_sql_quote_and_validate() {
    let rules = build_table_rules_sql("Analytics", "o'connor\"1").unwrap();
    assert!(rules.contains("FROM pg_catalog.pg_rewrite r"));
    assert!(rules.contains("pg_catalog.pg_get_ruledef(r.oid, true) AS definition"));
    assert!(rules.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));

    let seqs = build_table_sequences_sql("Analytics", "o'connor\"1").unwrap();
    assert!(seqs.contains("FROM pg_catalog.pg_depend d"));
    assert!(seqs.contains("JOIN pg_catalog.pg_sequence s ON s.seqrelid = sc.oid"));
    assert!(seqs.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));

    let deps = build_table_dependencies_sql("Analytics", "o'connor\"1").unwrap();
    assert!(deps.contains("LEFT JOIN pg_catalog.pg_rewrite rw"));
    assert!(deps.contains("<> 'pg_toast'"));
    assert!(deps.contains("'\"Analytics\".\"o''connor\"\"1\"'::pg_catalog.regclass"));

    let pct = build_column_percentiles_sql("Analytics", "o'connor\"1", "unit\"score").unwrap();
    assert!(pct.contains("percentile_disc(0.05) WITHIN GROUP (ORDER BY \"unit\"\"score\") AS p05"));
    assert!(pct.contains("percentile_disc(0.99) WITHIN GROUP (ORDER BY \"unit\"\"score\") AS p99"));
    assert!(pct.contains("FROM \"Analytics\".\"o'connor\"\"1\";"));

    assert_eq!(
        build_table_rules_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_sequences_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_dependencies_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_column_percentiles_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_percentiles_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn table_publications_extended_stats_index_io_and_column_whitespace_sql_quote_and_validate() {
    let pubs = build_table_publications_sql("O'Brien", "my\"tbl").unwrap();
    assert!(pubs.contains("FROM pg_catalog.pg_publication_tables pt"));
    assert!(pubs.contains("WHERE pt.schemaname = 'O''Brien'"));
    assert!(pubs.contains("AND pt.tablename = 'my\"tbl'"));

    let ext = build_table_extended_stats_sql("O'Brien", "my\"tbl").unwrap();
    assert!(ext.contains("FROM pg_catalog.pg_statistic_ext s"));
    assert!(ext.contains("pg_catalog.pg_get_statisticsobjdef(s.oid) AS definition"));
    assert!(ext.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let index_io = build_table_index_io_sql("O'Brien", "my\"tbl").unwrap();
    assert!(index_io.contains("FROM pg_catalog.pg_statio_user_indexes s"));
    assert!(index_io.contains("s.idx_blks_hit"));
    assert!(index_io.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let ws = build_column_whitespace_check_sql("O'Brien", "my\"tbl", "full\"note").unwrap();
    assert!(
        ws.contains(
            "count(*) FILTER (WHERE \"full\"\"note\"::text ~ '^\\s') AS leading_space_rows"
        )
    );
    assert!(ws.contains(
        "count(*) FILTER (WHERE \"full\"\"note\"::text ~ '[^\\x01-\\x7F]') AS non_ascii_rows"
    ));
    assert!(ws.contains("FROM \"O'Brien\".\"my\"\"tbl\";"));

    assert_eq!(
        build_table_publications_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_publications_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_extended_stats_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_extended_stats_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_index_io_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_index_io_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_column_whitespace_check_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_whitespace_check_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn table_inheritance_comments_referencing_views_and_column_case_conflicts_quote_escape_and_bound() {
    let inh = build_table_inheritance_sql("O'Brien", "my\"tbl").unwrap();
    assert!(inh.contains("FROM pg_catalog.pg_inherits i"));
    assert!(inh.contains("'parent' AS direction"));
    assert!(inh.contains("'child' AS direction"));
    assert!(inh.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let comments = build_table_comments_sql("O'Brien", "my\"tbl").unwrap();
    assert!(comments.contains("FROM pg_catalog.pg_description d"));
    assert!(comments.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let views = build_table_referencing_views_sql("O'Brien", "my\"tbl").unwrap();
    assert!(views.contains("FROM pg_catalog.pg_depend d"));
    assert!(views.contains("v.relkind IN ('v', 'm')"));
    assert!(views.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let clash = build_column_case_conflicts_sql("O'Brien", "my\"tbl", "full\"tag").unwrap();
    assert!(clash.contains("lower(\"full\"\"tag\"::text) AS normalized_value"));
    assert!(clash.contains("HAVING count(DISTINCT \"full\"\"tag\"::text) > 1"));
    assert!(clash.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_inheritance_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_inheritance_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_comments_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_comments_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_referencing_views_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_referencing_views_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_column_case_conflicts_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_case_conflicts_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_case_conflicts_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn table_replica_identity_defaults_bloat_and_column_cardinality_quote_escape_and_bound() {
    let repl = build_table_replica_identity_sql("O'Brien", "my\"tbl").unwrap();
    assert!(repl.contains("AS replica_identity"));
    assert!(repl.contains("LEFT JOIN pg_catalog.pg_index idx"));
    assert!(repl.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let defs = build_table_column_defaults_sql("O'Brien", "my\"tbl").unwrap();
    assert!(defs.contains("FROM pg_catalog.pg_attribute a"));
    assert!(defs.contains("pg_catalog.pg_get_expr(ad.adbin, ad.adrelid)"));
    assert!(defs.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let bloat = build_table_bloat_estimate_sql("O'Brien", "my\"tbl").unwrap();
    assert!(bloat.contains("LEFT JOIN pg_catalog.pg_stat_all_tables s"));
    assert!(bloat.contains("AS dead_pct"));
    assert!(bloat.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let card = build_column_cardinality_sql("O'Brien", "my\"tbl", "cur\"col").unwrap();
    assert!(card.contains("count(DISTINCT \"cur\"\"col\") AS distinct_values"));
    assert!(card.contains("AS selectivity_pct"));
    assert!(card.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_replica_identity_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_replica_identity_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_column_defaults_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_bloat_estimate_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_cardinality_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_cardinality_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_cardinality_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn table_autovacuum_thresholds_unused_indexes_column_grants_and_pattern_profile_quote_escape_and_bound()
 {
    let autovac = build_table_autovacuum_thresholds_sql("O'Brien", "my\"tbl").unwrap();
    assert!(autovac.contains("AS vacuum_threshold"));
    assert!(autovac.contains("AS analyze_threshold"));
    assert!(autovac.contains("pg_catalog.pg_options_to_table(c.reloptions)"));
    assert!(autovac.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let unused = build_table_unused_indexes_sql("O'Brien", "my\"tbl").unwrap();
    assert!(unused.contains("LEFT JOIN pg_catalog.pg_stat_all_indexes s"));
    assert!(unused.contains("AND COALESCE(s.idx_scan, 0) = 0"));
    assert!(unused.contains("AND NOT i.indisprimary"));
    assert!(unused.contains("AND NOT i.indisunique"));
    assert!(unused.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let grants = build_table_column_grants_sql("O'Brien", "my\"tbl").unwrap();
    assert!(grants.contains("CROSS JOIN LATERAL pg_catalog.aclexplode(a.attacl) p"));
    assert!(grants.contains("AND a.attacl IS NOT NULL"));
    assert!(grants.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let pattern = build_column_pattern_profile_sql("O'Brien", "my\"tbl", "cur\"col").unwrap();
    assert!(pattern.contains("regexp_replace(regexp_replace(regexp_replace(\"cur\"\"col\"::text"));
    assert!(pattern.contains("AS value_pattern"));
    assert!(pattern.contains("FROM \"O'Brien\".\"my\"\"tbl\""));
    assert!(pattern.contains("LIMIT 50;"));

    assert_eq!(
        build_table_autovacuum_thresholds_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_autovacuum_thresholds_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_unused_indexes_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_column_grants_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_pattern_profile_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_pattern_profile_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_pattern_profile_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn table_freeze_age_duplicate_indexes_unindexed_fks_and_column_empty_vs_null_quote_escape_and_bound()
 {
    let freeze = build_table_freeze_age_sql("O'Brien", "my\"tbl").unwrap();
    assert!(freeze.contains("pg_catalog.age(c.relfrozenxid) AS xid_age"));
    assert!(freeze.contains("pg_catalog.mxid_age(c.relminmxid) AS mxid_age"));
    assert!(freeze.contains("autovacuum_freeze_max_age"));
    assert!(freeze.contains("toast_xid_age"));
    assert!(freeze.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let dups = build_table_duplicate_indexes_sql("O'Brien", "my\"tbl").unwrap();
    assert!(dups.contains("string_to_array(i.indkey::text, ' ')::int2[]"));
    assert!(dups.contains("AS redundant_index"));
    assert!(dups.contains("AS covering_index"));
    assert!(dups.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let fks = build_table_unindexed_fks_sql("O'Brien", "my\"tbl").unwrap();
    assert!(fks.contains("WHERE c.contype = 'f'"));
    assert!(fks.contains("AND NOT EXISTS"));
    assert!(fks.contains("string_to_array(i.indkey::text, ' ')::int2[]"));
    assert!(fks.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let empty = build_column_empty_vs_null_sql("O'Brien", "my\"tbl", "note\"col").unwrap();
    assert!(empty.contains("AS null_rows"));
    assert!(empty.contains("AS empty_string_rows"));
    assert!(empty.contains("AS whitespace_only_rows"));
    assert!(empty.contains("pg_catalog.btrim(\"note\"\"col\"::text)"));
    assert!(empty.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_freeze_age_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_freeze_age_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_duplicate_indexes_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_unindexed_fks_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_empty_vs_null_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_empty_vs_null_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_empty_vs_null_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn table_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_quote_escape_and_bound() {
    let invalid = build_table_invalid_indexes_sql("O'Brien", "my\"tbl").unwrap();
    assert!(invalid.contains("FROM pg_catalog.pg_index i"));
    assert!(invalid.contains("NOT i.indisvalid OR NOT i.indisready OR NOT i.indislive"));
    assert!(invalid.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let hot = build_table_hot_updates_sql("O'Brien", "my\"tbl").unwrap();
    assert!(hot.contains("FROM pg_catalog.pg_stat_user_tables s"));
    assert!(hot.contains("AS hot_update_pct"));
    assert!(hot.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let storage = build_table_column_storage_sql("O'Brien", "my\"tbl").unwrap();
    assert!(storage.contains("FROM pg_catalog.pg_attribute a"));
    assert!(storage.contains("CASE a.attcompression"));
    assert!(storage.contains("pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type"));
    assert!(storage.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let non_ascii = build_column_non_ascii_sql("O'Brien", "my\"tbl", "note\"col").unwrap();
    assert!(non_ascii.contains("WHERE \"note\"\"col\"::text ~ '[^ -~]'"));
    assert!(non_ascii.contains("AS non_ascii_pct"));
    assert!(non_ascii.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_invalid_indexes_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_invalid_indexes_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_hot_updates_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_column_storage_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_non_ascii_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_non_ascii_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_non_ascii_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn not_valid_constraints_disabled_triggers_seq_vs_idx_scans_and_column_rare_values_validate_and_escape()
 {
    let not_valid = build_table_not_valid_constraints_sql("O'Brien", "my\"tbl").unwrap();
    assert!(not_valid.contains("FROM pg_catalog.pg_constraint c"));
    assert!(not_valid.contains("AND NOT c.convalidated"));
    assert!(not_valid.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let disabled_triggers = build_table_disabled_triggers_sql("O'Brien", "my\"tbl").unwrap();
    assert!(disabled_triggers.contains("FROM pg_catalog.pg_trigger t"));
    assert!(disabled_triggers.contains("AND NOT t.tgisinternal"));
    assert!(disabled_triggers.contains("AND t.tgenabled <> 'O'"));
    assert!(disabled_triggers.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let scans = build_table_seq_vs_idx_scans_sql("O'Brien", "my\"tbl").unwrap();
    assert!(scans.contains("FROM pg_catalog.pg_stat_user_tables s"));
    assert!(scans.contains("AS avg_seq_rows"));
    assert!(scans.contains("AS idx_scan_pct"));
    assert!(scans.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let rare = build_column_rare_values_sql("O'Brien", "my\"tbl", "note\"col").unwrap();
    assert!(rare.contains("SELECT \"note\"\"col\"::text AS value_text"));
    assert!(rare.contains("WHERE \"note\"\"col\" IS NOT NULL"));
    assert!(rare.contains("ORDER BY occurrences ASC, value_text ASC"));
    assert!(rare.contains("LIMIT 50;"));
    assert!(rare.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_not_valid_constraints_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_not_valid_constraints_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_disabled_triggers_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_seq_vs_idx_scans_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_rare_values_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_rare_values_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_rare_values_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn check_constraints_dml_activity_column_collations_and_column_top_lengths_validate_and_escape() {
    let checks = build_table_check_constraints_sql("O'Brien", "my\"tbl").unwrap();
    assert!(checks.contains("FROM pg_catalog.pg_constraint c"));
    assert!(checks.contains("AND c.contype = 'c'"));
    assert!(checks.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let dml = build_table_dml_activity_sql("O'Brien", "my\"tbl").unwrap();
    assert!(dml.contains("FROM pg_catalog.pg_stat_user_tables s"));
    assert!(dml.contains("AS total_writes"));
    assert!(dml.contains("AS insert_pct"));
    assert!(dml.contains("AS n_mod_since_analyze"));
    assert!(dml.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let collations = build_table_column_collations_sql("O'Brien", "my\"tbl").unwrap();
    assert!(collations.contains("JOIN pg_catalog.pg_collation col ON col.oid = a.attcollation"));
    assert!(collations.contains("WHEN 'i' THEN 'icu'"));
    assert!(collations.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let top_len = build_column_top_lengths_sql("O'Brien", "my\"tbl", "note\"col").unwrap();
    assert!(top_len.contains("SELECT \"note\"\"col\"::text AS value_text"));
    assert!(top_len.contains("char_length(\"note\"\"col\"::text) AS char_len"));
    assert!(top_len.contains("octet_length(\"note\"\"col\"::text) AS octet_len"));
    assert!(top_len.contains("ORDER BY char_len DESC, octet_len DESC, value_text ASC"));
    assert!(top_len.contains("LIMIT 25;"));
    assert!(top_len.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_check_constraints_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_check_constraints_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_dml_activity_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_column_collations_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_top_lengths_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_top_lengths_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_top_lengths_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

#[test]
fn table_exclusion_constraints_generated_columns_partial_indexes_and_column_prefix_distribution_quote_and_reject_safely()
 {
    let excl = build_table_exclusion_constraints_sql("O'Brien", "my\"tbl").unwrap();
    assert!(excl.contains("FROM pg_catalog.pg_constraint con"));
    assert!(excl.contains("AND con.contype = 'x'"));
    assert!(excl.contains("am.amname AS access_method"));
    assert!(excl.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let gen_cols = build_table_generated_columns_sql("O'Brien", "my\"tbl").unwrap();
    assert!(gen_cols.contains("FROM pg_catalog.pg_attribute a"));
    assert!(gen_cols.contains("WHEN 's' THEN 'stored'"));
    assert!(gen_cols.contains("WHEN 'a' THEN 'always'"));
    assert!(gen_cols.contains("AND (a.attgenerated <> '' OR a.attidentity <> '')"));
    assert!(gen_cols.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let partial = build_table_partial_indexes_sql("O'Brien", "my\"tbl").unwrap();
    assert!(partial.contains("FROM pg_catalog.pg_index i"));
    assert!(partial.contains("(i.indpred IS NOT NULL) AS is_partial"));
    assert!(partial.contains("(i.indexprs IS NOT NULL) AS is_expression"));
    assert!(partial.contains("AND (i.indpred IS NOT NULL OR i.indexprs IS NOT NULL)"));
    assert!(partial.contains("'\"O''Brien\".\"my\"\"tbl\"'::pg_catalog.regclass"));

    let prefix = build_column_prefix_distribution_sql("O'Brien", "my\"tbl", "note\"col").unwrap();
    assert!(prefix.contains("SELECT left(\"note\"\"col\"::text, 3) AS prefix"));
    assert!(prefix.contains("WHERE \"note\"\"col\" IS NOT NULL"));
    assert!(prefix.contains("GROUP BY left(\"note\"\"col\"::text, 3)"));
    assert!(prefix.contains("LIMIT 25;"));
    assert!(prefix.contains("FROM \"O'Brien\".\"my\"\"tbl\""));

    assert_eq!(
        build_table_exclusion_constraints_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_table_exclusion_constraints_sql("public", "bad\0rel"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
    assert_eq!(
        build_table_generated_columns_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert_eq!(
        build_table_partial_indexes_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_column_prefix_distribution_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_prefix_distribution_sql("public", "orders", "bad\0col"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );

    let giant_col = "c".repeat(MAX_OBJECT_SQL_BYTES);
    assert!(matches!(
        build_column_prefix_distribution_sql("public", "orders", &giant_col),
        Err(ObjectSqlError::ExceedsByteCap { .. })
    ));
}

const HOSTILE_SCHEMA: &str = "sch\"ema";
const HOSTILE_TABLE: &str = "we\"ird \"; DROP TABLE orders; --";
const HOSTILE_COLUMN: &str = "it's \"x\"";
const HOSTILE_RELATION: &str = r#""sch""ema"."we""ird ""; DROP TABLE orders; --""#;
const HOSTILE_REGCLASS: &str =
    r#"'"sch""ema"."we""ird ""; DROP TABLE orders; --"'::pg_catalog.regclass"#;

#[test]
fn select_sample_sql_is_quoted_and_bounded() {
    assert_eq!(
        build_select_sample_sql("public", "orders").unwrap(),
        "SELECT *\nFROM \"public\".\"orders\" TABLESAMPLE SYSTEM (1)\nLIMIT 100;"
    );
    assert_eq!(
        build_select_sample_sql(HOSTILE_SCHEMA, HOSTILE_TABLE).unwrap(),
        format!("SELECT *\nFROM {HOSTILE_RELATION} TABLESAMPLE SYSTEM (1)\nLIMIT 100;")
    );
    for name in ["$$", "/* c */", "a\nb", "select", "caf\u{e9}.b"] {
        let sql = build_select_sample_sql("public", name).unwrap();
        assert!(
            sql.contains(&format!("\"public\".\"{name}\" TABLESAMPLE")),
            "{sql}"
        );
    }
    assert_eq!(
        build_select_sample_sql("", "orders"),
        Err(ObjectSqlError::EmptyIdentifier { what: "schema" })
    );
    assert_eq!(
        build_select_sample_sql("public", "a\0b"),
        Err(ObjectSqlError::EmbeddedNul { what: "object" })
    );
}

#[test]
fn column_indexes_sql_is_quoted_and_bounded() {
    assert_eq!(
        build_column_indexes_sql("public", "orders", "order_id").unwrap(),
        r#"SELECT ic.relname AS index_name,
       am.amname AS access_method,
       i.indisprimary AS is_primary,
       i.indisunique AS is_unique,
       i.indisvalid AS is_valid,
       pg_catalog.array_position(i.indkey::int2[], a.attnum) + 1 AS key_position,
       (pg_catalog.array_position(i.indkey::int2[], a.attnum) + 1 <= i.indnkeyatts) AS is_key_column,
       (i.indpred IS NOT NULL) AS is_partial,
       pg_catalog.pg_get_indexdef(i.indexrelid) AS definition
FROM pg_catalog.pg_attribute a
JOIN pg_catalog.pg_index i ON i.indrelid = a.attrelid
JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid
LEFT JOIN pg_catalog.pg_am am ON am.oid = ic.relam
WHERE a.attrelid = '"public"."orders"'::pg_catalog.regclass
  AND a.attname = 'order_id'
  AND NOT a.attisdropped
  AND (a.attnum = ANY (i.indkey::int2[])
       OR EXISTS (
           SELECT 1
           FROM pg_catalog.pg_depend d
           WHERE d.classid = 'pg_catalog.pg_class'::pg_catalog.regclass
             AND d.objid = i.indexrelid
             AND d.refclassid = 'pg_catalog.pg_class'::pg_catalog.regclass
             AND d.refobjid = a.attrelid
             AND d.refobjsubid = a.attnum))
ORDER BY key_position ASC NULLS LAST, ic.relname ASC;"#
    );
    let hostile = build_column_indexes_sql(HOSTILE_SCHEMA, HOSTILE_TABLE, HOSTILE_COLUMN).unwrap();
    assert!(hostile.contains(HOSTILE_REGCLASS), "{hostile}");
    assert!(hostile.contains("a.attname = 'it''s \"x\"'\n"), "{hostile}");
    assert_eq!(
        build_column_indexes_sql("public", "orders", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_indexes_sql("public", "orders", "a\0b"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn table_visibility_map_sql_is_quoted_and_bounded() {
    assert_eq!(
        build_table_visibility_map_sql("public", "orders").unwrap(),
        r#"SELECT c.relpages AS pages,
       c.relallvisible AS all_visible_pages,
       round(100.0 * c.relallvisible / NULLIF(c.relpages, 0), 2) AS all_visible_pct,
       CASE WHEN c.reltuples < 0 THEN NULL ELSE c.reltuples::bigint END AS estimated_rows,
       s.n_dead_tup,
       s.n_ins_since_vacuum,
       s.last_vacuum,
       s.last_autovacuum
FROM pg_catalog.pg_class c
LEFT JOIN pg_catalog.pg_stat_all_tables s ON s.relid = c.oid
WHERE c.oid = '"public"."orders"'::pg_catalog.regclass;"#
    );
    let hostile = build_table_visibility_map_sql(HOSTILE_SCHEMA, HOSTILE_TABLE).unwrap();
    assert!(hostile.contains(HOSTILE_REGCLASS), "{hostile}");
    assert!(!hostile.contains("relallfrozen"), "{hostile}");
    assert_eq!(
        build_table_visibility_map_sql("public", ""),
        Err(ObjectSqlError::EmptyIdentifier { what: "object" })
    );
    assert!(has_visibility_map(ObjectKind::Table));
    assert!(has_visibility_map(ObjectKind::MaterializedView));
    assert!(!has_visibility_map(ObjectKind::PartitionedTable));
    assert!(!has_visibility_map(ObjectKind::View));
}

#[test]
fn column_time_buckets_sql_gates_on_temporal_types() {
    for accepted in [
        "timestamp with time zone",
        "timestamp(3) without time zone",
        "DATE",
        " date ",
        "timestamptz",
    ] {
        assert!(
            build_column_time_buckets_sql("public", "orders", "created_at", accepted).is_ok(),
            "{accepted}"
        );
    }
    for refused in [
        "timestamp with time zone[]",
        "date[]",
        "text",
        "interval",
        "time without time zone",
        "integer",
        "timestamp_log",
        "daterange",
        "",
    ] {
        assert_eq!(
            build_column_time_buckets_sql("public", "orders", "created_at", refused),
            Err(ObjectSqlError::NotTemporalColumn),
            "{refused}"
        );
    }
    // A date is its own bucket: date_trunc would return a session-zone timestamp.
    // Infinite values are not days and would otherwise sort first.
    assert_eq!(
        build_column_time_buckets_sql("public", "orders", "created_at", " DATE ").unwrap(),
        "SELECT \"created_at\" AS bucket,\n       count(*) AS row_count\nFROM \"public\".\"orders\"\nWHERE isfinite(\"created_at\")\nGROUP BY 1\nORDER BY 1 DESC\nLIMIT 100;"
    );
    assert_eq!(
        build_column_time_buckets_sql("public", "orders", "created_at", "timestamptz").unwrap(),
        "SELECT date_trunc('day', \"created_at\") AS bucket,\n       count(*) AS row_count\nFROM \"public\".\"orders\"\nWHERE isfinite(\"created_at\")\nGROUP BY 1\nORDER BY 1 DESC\nLIMIT 100;"
    );
    let hostile =
        build_column_time_buckets_sql(HOSTILE_SCHEMA, HOSTILE_TABLE, HOSTILE_COLUMN, "date")
            .unwrap();
    assert!(
        hostile.contains(&format!("FROM {HOSTILE_RELATION}\n")),
        "{hostile}"
    );
    assert!(hostile.contains(r#""it's ""x""" AS bucket"#), "{hostile}");
    assert_eq!(
        build_column_time_buckets_sql("public", "orders", "", "date"),
        Err(ObjectSqlError::EmptyIdentifier { what: "column" })
    );
    assert_eq!(
        build_column_time_buckets_sql("public", "orders", "a\0b", "date"),
        Err(ObjectSqlError::EmbeddedNul { what: "column" })
    );
}

#[test]
fn sample_index_visibility_and_bucket_builders_enforce_the_byte_cap() {
    let giant = "n".repeat(MAX_OBJECT_SQL_BYTES);
    for built in [
        build_select_sample_sql("public", &giant),
        build_column_indexes_sql("public", "orders", &giant),
        build_table_visibility_map_sql("public", &giant),
        build_column_time_buckets_sql("public", "orders", &giant, "date"),
    ] {
        assert!(matches!(built, Err(ObjectSqlError::ExceedsByteCap { .. })));
    }
}
