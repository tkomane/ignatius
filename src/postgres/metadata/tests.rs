use super::*;

#[test]
fn identifiers_are_quoted_so_hostile_names_cannot_escape() {
    assert_eq!(quote_identifier("orders"), "\"orders\"");
    // Quoting unconditionally is what makes reserved words and mixed case work.
    assert_eq!(quote_identifier("select"), "\"select\"");
    assert_eq!(quote_identifier("Mixed Case"), "\"Mixed Case\"");
    // An embedded quote is doubled, which is PostgreSQL's own rule.
    assert_eq!(quote_identifier("we\"ird"), "\"we\"\"ird\"");
    // The shape someone would use to break out of a quoted identifier.
    assert_eq!(
        quote_identifier("x\"; DROP TABLE orders; --"),
        "\"x\"\"; DROP TABLE orders; --\""
    );
}

#[test]
fn a_qualified_name_is_safe_to_paste_into_sql() {
    let object = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "we\"ird name".into(),
        readable: true,
        detail: None,
    };
    assert_eq!(object.qualified_sql(), "\"public\".\"we\"\"ird name\"");
}

#[test]
fn every_kind_has_a_singular_and_a_plural_noun() {
    for kind in [
        ObjectKind::Table,
        ObjectKind::View,
        ObjectKind::MaterializedView,
        ObjectKind::Sequence,
        ObjectKind::ForeignTable,
        ObjectKind::PartitionedTable,
        ObjectKind::Function,
        ObjectKind::Index,
        ObjectKind::Extension,
        ObjectKind::Column,
    ] {
        assert!(!kind.singular().is_empty());
        assert!(!kind.plural().is_empty());
        assert_ne!(kind.singular(), kind.plural());
    }
}

#[test]
fn relkinds_round_trip() {
    for kind in ObjectKind::IN_SCHEMA {
        if let Some(relkind) = kind.relkind() {
            assert_eq!(ObjectKind::from_relkind(relkind), Some(*kind));
        }
    }
    assert_eq!(
        ObjectKind::from_relkind("t"),
        None,
        "toast tables are not shown"
    );
    assert_eq!(ObjectKind::from_relkind(""), None);
}

#[test]
fn schema_counts_default_to_zero_rather_than_being_absent() {
    let mut counts = BTreeMap::new();
    counts.insert(ObjectKind::Table, 18);
    let summary = SchemaSummary {
        name: "public".into(),
        usable: true,
        counts,
    };
    assert_eq!(summary.count(ObjectKind::Table), 18);
    assert_eq!(summary.count(ObjectKind::View), 0);
    assert_eq!(summary.total(), 18);
}

#[derive(Clone)]
enum MockPgBouncerCell {
    Int8(i64),
    Int4(i32),
    Int2(i16),
    Text(String),
    Null,
}

struct MockPgBouncerRow(BTreeMap<&'static str, MockPgBouncerCell>);

impl PgBouncerIntSource for MockPgBouncerRow {
    fn try_get_i64(&self, column: &str) -> Option<i64> {
        match self.0.get(column) {
            Some(MockPgBouncerCell::Int8(value)) => Some(*value),
            _ => None,
        }
    }

    fn try_get_i32(&self, column: &str) -> Option<i32> {
        match self.0.get(column) {
            Some(MockPgBouncerCell::Int4(value)) => Some(*value),
            _ => None,
        }
    }

    fn try_get_i16(&self, column: &str) -> Option<i16> {
        match self.0.get(column) {
            Some(MockPgBouncerCell::Int2(value)) => Some(*value),
            _ => None,
        }
    }

    fn try_get_str(&self, column: &str) -> Option<&str> {
        match self.0.get(column) {
            Some(MockPgBouncerCell::Text(value)) => Some(value.as_str()),
            _ => None,
        }
    }
}

#[test]
fn pgbouncer_integer_decoder_accepts_int8_int4_int2_text_and_falls_back_cleanly() {
    let mut cells = BTreeMap::new();
    cells.insert("cl_active", MockPgBouncerCell::Int4(42));
    cells.insert("cl_waiting", MockPgBouncerCell::Int8(7_000_000_000));
    cells.insert("sv_active", MockPgBouncerCell::Int2(12));
    cells.insert("sv_idle", MockPgBouncerCell::Text(" 19 ".to_owned()));
    cells.insert("sv_used", MockPgBouncerCell::Text("-3".to_owned()));
    cells.insert("sv_tested", MockPgBouncerCell::Null);
    cells.insert(
        "sv_login",
        MockPgBouncerCell::Text("not-a-number".to_owned()),
    );
    cells.insert("maxwait", MockPgBouncerCell::Text("".to_owned()));
    let row = MockPgBouncerRow(cells);

    assert_eq!(decode_pgbouncer_i64(&row, "cl_active"), 42);
    assert_eq!(decode_pgbouncer_i64(&row, "cl_waiting"), 7_000_000_000);
    assert_eq!(decode_pgbouncer_i64(&row, "sv_active"), 12);
    assert_eq!(decode_pgbouncer_i64(&row, "sv_idle"), 19);
    assert_eq!(decode_pgbouncer_i64(&row, "sv_used"), -3);
    assert_eq!(decode_pgbouncer_i64(&row, "sv_tested"), 0);
    assert_eq!(decode_pgbouncer_i64(&row, "sv_login"), 0);
    assert_eq!(decode_pgbouncer_i64(&row, "maxwait"), 0);
    assert_eq!(decode_pgbouncer_i64(&row, "missing_col"), 0);
}

#[test]
fn schema_filters_use_exact_case_sensitive_matching() {
    for (label, sql) in [
        (
            "partition::PARENTS_SQL",
            crate::postgres::partition::PARENTS_SQL,
        ),
        (
            "partition::PARTITIONS_SQL",
            crate::postgres::partition::PARTITIONS_SQL,
        ),
        (
            "growth::RELATIONS_SQL",
            crate::postgres::growth::RELATIONS_SQL,
        ),
        (
            "growth::SEQUENCES_SQL",
            crate::postgres::growth::SEQUENCES_SQL,
        ),
        ("DIAGRAM_COLUMNS_QUERY", DIAGRAM_COLUMNS_QUERY),
        ("DIAGRAM_FK_QUERY", DIAGRAM_FK_QUERY),
        ("AUDIT_TABLES_RLS_QUERY", AUDIT_TABLES_RLS_QUERY),
        ("AUDIT_POLICIES_QUERY", AUDIT_POLICIES_QUERY),
        ("AUDIT_GRANTS_QUERY", AUDIT_GRANTS_QUERY),
    ] {
        assert!(
            !sql.to_ascii_lowercase().contains("lower("),
            "{label} must not case-fold schema names: {sql}"
        );
    }
    assert!(crate::postgres::partition::PARENTS_SQL.contains("n.nspname = $1"));
    assert!(crate::postgres::partition::PARTITIONS_SQL.contains("n.nspname = $1"));
    assert!(crate::postgres::growth::RELATIONS_SQL.contains("n.nspname = $1"));
    assert!(crate::postgres::growth::SEQUENCES_SQL.contains("schemaname = $1"));
    assert!(DIAGRAM_COLUMNS_QUERY.contains("n.nspname = $1"));
    assert!(DIAGRAM_FK_QUERY.contains("src_ns.nspname = $1 OR tgt_ns.nspname = $1"));
    assert!(AUDIT_TABLES_RLS_QUERY.contains("n.nspname = $1"));
    assert!(AUDIT_POLICIES_QUERY.contains("n.nspname = $1"));
    assert!(AUDIT_GRANTS_QUERY.contains("n.nspname = $1"));
}

#[test]
fn diagram_unique_index_checks_exclude_partial_and_invalid_indexes() {
    assert!(
        DIAGRAM_FK_QUERY.contains("AND idx.indpred IS NULL")
            && DIAGRAM_FK_QUERY.contains("AND idx.indisvalid"),
        "is_one_to_one must ignore partial and invalid unique indexes: {DIAGRAM_FK_QUERY}"
    );
    assert!(
        DIAGRAM_COLUMNS_QUERY.contains("AND i.indpred IS NULL AND i.indisvalid"),
        "column is_unique must ignore partial and invalid unique indexes: {DIAGRAM_COLUMNS_QUERY}"
    );
}

#[test]
fn telemetry_and_pool_queries_fetch_limit_plus_one_for_truthful_truncation() {
    for (name, sql) in [
        ("TELEMETRY_DATABASES_SQL", TELEMETRY_DATABASES_SQL),
        ("POOL_GROUPS_SQL", POOL_GROUPS_SQL),
        ("POOL_WAITING_CLIENTS_SQL", POOL_WAITING_CLIENTS_SQL),
    ] {
        assert!(
            sql.contains("LIMIT 51"),
            "{name} must fetch 51 rows to detect truncation: {sql}"
        );
    }
}

#[test]
fn completion_catalog_queries_are_explicitly_bounded_and_status_reports_truncation() {
    assert!(COMPLETION_RELATIONS_SQL.contains("LIMIT $2"));
    assert!(COMPLETION_FUNCTIONS_SQL.contains("LIMIT $1"));
    assert!(COMPLETION_COLUMNS_SQL.contains("LIMIT $2"));

    let truncated_catalog = crate::query::completion::CompletionCatalog {
        truncated: true,
        ..Default::default()
    };
    let status = crate::app::completion::CatalogStatus::Ready {
        catalog: truncated_catalog,
        loaded_at: "12:00".to_owned(),
    };
    assert!(status.is_truncated());
    assert!(
        status.message().contains("truncated at catalog bound"),
        "{}",
        status.message()
    );
}

#[test]
fn qa_pgbouncer_boundaries_and_deferred_truncated_completion_status() {
    let mut cells = BTreeMap::new();
    cells.insert("max_i64", MockPgBouncerCell::Text(i64::MAX.to_string()));
    cells.insert("min_i64", MockPgBouncerCell::Text(i64::MIN.to_string()));
    cells.insert("min_i32", MockPgBouncerCell::Int4(i32::MIN));
    cells.insert("max_i16", MockPgBouncerCell::Int2(i16::MAX));
    cells.insert(
        "overflow",
        MockPgBouncerCell::Text("99999999999999999999999".to_owned()),
    );
    cells.insert("float_text", MockPgBouncerCell::Text("3.5".to_owned()));
    let row = MockPgBouncerRow(cells);

    assert_eq!(decode_pgbouncer_i64(&row, "max_i64"), i64::MAX);
    assert_eq!(decode_pgbouncer_i64(&row, "min_i64"), i64::MIN);
    assert_eq!(decode_pgbouncer_i64(&row, "min_i32"), i64::from(i32::MIN));
    assert_eq!(decode_pgbouncer_i64(&row, "max_i16"), i64::from(i16::MAX));
    assert_eq!(decode_pgbouncer_i64(&row, "overflow"), 0);
    assert_eq!(decode_pgbouncer_i64(&row, "float_text"), 0);

    let mut completion = crate::app::completion::CompletionState::default();
    completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: crate::query::completion::CompletionCatalog {
            truncated: true,
            ..Default::default()
        },
        loaded_at: "11:45".to_owned(),
    };
    completion.defer(crate::postgres::session::CatalogueDeferral::Busy);
    assert!(completion.catalog.is_truncated());
    assert!(
        completion
            .catalog
            .message()
            .contains("Truncated snapshot from 11:45"),
        "{}",
        completion.catalog.message()
    );
}

#[test]
fn a_routine_row_names_every_kind_but_a_function() {
    let detail = |prokind, returns, readable| {
        let object = ObjectSummary {
            kind: ObjectKind::Function,
            schema: "public".into(),
            name: "r".into(),
            readable,
            detail: routine_detail(prokind, returns),
        };
        object.tree_detail().map(std::borrow::Cow::into_owned)
    };
    for (prokind, returns, shown, denied) in [
        (
            "f",
            Some("TABLE(a integer, b text)"),
            "returns TABLE(a integer, b text)",
            "not readable",
        ),
        ("p", None, "procedure", "procedure, not readable"),
        (
            "a",
            Some("bigint"),
            "aggregate, returns bigint",
            "aggregate, not readable",
        ),
        (
            "w",
            Some("bigint"),
            "window function, returns bigint",
            "window function, not readable",
        ),
    ] {
        assert_eq!(detail(prokind, returns, true).as_deref(), Some(shown));
        assert_eq!(detail(prokind, returns, false).as_deref(), Some(denied));
    }
}
