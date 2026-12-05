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
