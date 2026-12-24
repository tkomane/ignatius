use super::*;

#[test]
fn canonical_drop_statement_quotes_identifiers_and_supports_function_signatures() {
    assert_eq!(
        canonical_drop_statement(ObjectKind::Table, "public", "orders", None),
        "DROP TABLE IF EXISTS \"public\".\"orders\" CASCADE;"
    );
    assert_eq!(
        canonical_drop_statement(
            ObjectKind::Function,
            "reporting",
            "calc_tax",
            Some("integer, numeric")
        ),
        "DROP FUNCTION IF EXISTS \"reporting\".\"calc_tax\"(integer, numeric) CASCADE;"
    );
    assert_eq!(
        canonical_drop_statement(ObjectKind::Sequence, "public", "orders_id_seq", None),
        "DROP SEQUENCE IF EXISTS \"public\".\"orders_id_seq\" CASCADE;"
    );
}

#[test]
fn sequence_and_enum_formatters_emit_deterministic_postgres_ddl() {
    let seq = format_sequence_ddl(SequenceDdlSpec {
        schema: "public",
        name: "orders_order_id_seq",
        data_type: "bigint",
        start_value: 1,
        increment_by: 1,
        min_value: 1,
        max_value: 9_223_372_036_854_775_807,
        cache_size: 1,
        is_cycled: false,
    });
    assert!(seq.starts_with("CREATE SEQUENCE \"public\".\"orders_order_id_seq\""));
    assert!(seq.contains("AS bigint"));
    assert!(seq.contains("NO CYCLE;"));

    let enum_ddl = format_enum_ddl(
        "public",
        "order_status",
        &[
            "pending".to_owned(),
            "shipped".to_owned(),
            "it's_done".to_owned(),
        ],
    );
    assert_eq!(
        enum_ddl,
        "CREATE TYPE \"public\".\"order_status\" AS ENUM ('pending', 'shipped', 'it''s_done');"
    );
}

#[test]
fn ddl_bundle_orders_categories_and_renders_reverse_drop_headers() {
    let bundle = DdlBundle {
        schema: "public".to_owned(),
        target_object: None,
        objects: vec![
            DdlObject {
                category: DdlCategory::View,
                kind: ObjectKind::View,
                schema: "public".to_owned(),
                name: "recent_orders".to_owned(),
                drop_statement: "DROP VIEW IF EXISTS \"public\".\"recent_orders\" CASCADE;"
                    .to_owned(),
                create_statement:
                    "CREATE OR REPLACE VIEW \"public\".\"recent_orders\" AS\nSELECT * FROM orders;"
                        .to_owned(),
                dependent_statements: Vec::new(),
 late_statements: Vec::new(), id: (0, 0), needs: BTreeSet::new(),
            },
            DdlObject {
                category: DdlCategory::Table,
                kind: ObjectKind::Table,
                schema: "public".to_owned(),
                name: "orders".to_owned(),
                drop_statement: "DROP TABLE IF EXISTS \"public\".\"orders\" CASCADE;".to_owned(),
                create_statement: "CREATE TABLE \"public\".\"orders\" (\n    \"id\" bigint NOT NULL\n);"
                    .to_owned(),
                dependent_statements: vec![
                    "ALTER TABLE \"public\".\"orders\" ADD CONSTRAINT \"orders_pkey\" PRIMARY KEY (id);"
                        .to_owned(),
                ],
 late_statements: Vec::new(), id: (0, 0), needs: BTreeSet::new(),
            },
            DdlObject {
                category: DdlCategory::Type,
                kind: ObjectKind::Table,
                schema: "public".to_owned(),
                name: "order_status".to_owned(),
                drop_statement: "DROP TYPE IF EXISTS \"public\".\"order_status\" CASCADE;"
                    .to_owned(),
                create_statement:
                    "CREATE TYPE \"public\".\"order_status\" AS ENUM ('pending', 'paid');"
                        .to_owned(),
                dependent_statements: Vec::new(),
 late_statements: Vec::new(), id: (0, 0), needs: BTreeSet::new(),
            },
        ],
        ..DdlBundle::default()
    }
    .bounded();

    let rendered = bundle.render_sql(true);
    let drop_view_pos = rendered.find("DROP VIEW IF EXISTS").expect("drop view");
    let drop_table_pos = rendered.find("DROP TABLE IF EXISTS").expect("drop table");
    let drop_type_pos = rendered.find("DROP TYPE IF EXISTS").expect("drop type");
    assert!(
        drop_view_pos < drop_table_pos && drop_table_pos < drop_type_pos,
        "reverse drop order must drop views before tables and tables before types"
    );

    let create_type_pos = rendered.find("CREATE TYPE").expect("create type");
    let create_table_pos = rendered.find("CREATE TABLE").expect("create table");
    let create_view_pos = rendered
        .find("CREATE OR REPLACE VIEW")
        .expect("create view");
    assert!(
        create_type_pos < create_table_pos && create_table_pos < create_view_pos,
        "forward creation order must create types before tables and tables before views"
    );
}

#[test]
fn a_comment_cannot_be_ended_by_a_name() {
    let evil = "x\nDROP TABLE users; --";
    let column = canonical_drop_statement(ObjectKind::Column, evil, evil, None);
    assert_eq!(column.lines().count(), 1, "{column}");
    let empty = DdlBundle {
        schema: evil.to_owned(),
        ..Default::default()
    }
    .render_sql(false);
    assert_eq!(empty.lines().count(), 1, "{empty}");
}

fn object(category: DdlCategory, name: &str, id: u32, needs: &[u32]) -> DdlObject {
    DdlObject {
        category,
        kind: ObjectKind::Table,
        schema: "public".to_owned(),
        name: name.to_owned(),
        drop_statement: format!("DROP {name}"),
        create_statement: format!("CREATE {name}"),
        dependent_statements: Vec::new(),
        late_statements: Vec::new(),
        id: (1, id),
        needs: needs.iter().map(|need| (1, *need)).collect(),
    }
}

#[test]
fn a_schema_script_puts_every_object_after_what_it_needs() {
    let mut first = object(DdlCategory::Table, "a_child", 1, &[2, 4]);
    // The order of the statements does not come from the order they were found in.
    first.late_statements = vec![
        (DdlStage::Comment, "COMMENT ON a_child".to_owned()),
        (DdlStage::ForeignKey, "ADD FOREIGN KEY a".to_owned()),
        (DdlStage::Trigger, "CREATE TRIGGER a".to_owned()),
        (DdlStage::Index, "CREATE INDEX a".to_owned()),
    ];
    let mut parent = object(DdlCategory::Table, "z_parent", 2, &[2]);
    parent.late_statements = vec![(DdlStage::Index, "CREATE INDEX z;".to_owned())];
    let bundle = DdlBundle {
        schema: "public".to_owned(),
        objects: vec![
            first,
            parent,
            object(DdlCategory::View, "a_view", 3, &[5]),
            object(DdlCategory::Routine, "used_by_a_child", 4, &[]),
            object(DdlCategory::View, "b_view", 5, &[1]),
            // A cycle still writes each object once.
            object(DdlCategory::Type, "one", 6, &[7]),
            object(DdlCategory::Type, "two", 7, &[6]),
        ],
        ..DdlBundle::default()
    }
    .bounded();
    let script = bundle.render_sql(true);
    let statements: Vec<&str> = script
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("--"))
        .collect();
    assert_eq!(
        statements,
        [
            "CREATE SCHEMA IF NOT EXISTS \"public\";",
            "DROP a_view;",
            "DROP b_view;",
            "DROP a_child;",
            "DROP used_by_a_child;",
            "DROP z_parent;",
            "DROP one;",
            "DROP two;",
            "SET check_function_bodies = false;",
            "CREATE two;",
            "CREATE one;",
            "CREATE z_parent;",
            "CREATE used_by_a_child;",
            "CREATE a_child;",
            "CREATE b_view;",
            "CREATE a_view;",
            "CREATE INDEX z;",
            "CREATE INDEX a;",
            "ADD FOREIGN KEY a;",
            "CREATE TRIGGER a;",
            "COMMENT ON a_child;",
        ],
        "{script}"
    );
}

#[test]
fn a_script_names_what_it_does_not_hold() {
    let evil = "table x\nDROP TABLE users; --";
    let bundle = DdlBundle {
        schema: "public".to_owned(),
        target_object: Some("one".to_owned()),
        objects: vec![object(DdlCategory::Table, "one", 1, &[])],
        not_written: vec![evil.to_owned()],
        needs_outside: vec![evil.to_owned()],
        truncated_from: None,
    };
    let script = bundle.render_sql(false);
    assert_eq!(
        script,
        "-- Not written: table x\\nDROP TABLE users; --.\n\
         -- Needed and not created here: table x\\nDROP TABLE users; --.\n\
         CREATE one;\n"
    );
    let whole = DdlBundle {
        target_object: None,
        ..bundle
    }
    .render_sql(false);
    assert!(whole.contains("-- Not a complete copy: "), "{whole}");
    assert!(whole.contains("`ignatius backup`"), "{whole}");
    assert!(!whole.contains("\nDROP"), "{whole}");
}
