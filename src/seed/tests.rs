use super::*;

#[test]
fn prng_is_deterministic_and_reproducible() {
    let mut prng1 = DeterministicPrng::new(42);
    let mut prng2 = DeterministicPrng::new(42);

    let seq1: Vec<u64> = (0..20).map(|_| prng1.next_u64()).collect();
    let seq2: Vec<u64> = (0..20).map(|_| prng2.next_u64()).collect();

    assert_eq!(seq1, seq2);

    let mut prng3 = DeterministicPrng::new(999);
    let seq3: Vec<u64> = (0..20).map(|_| prng3.next_u64()).collect();
    assert_ne!(seq1, seq3);
}

#[test]
fn prng_next_range_bounds() {
    let mut prng = DeterministicPrng::new(12345);
    for _ in 0..100 {
        let v = prng.next_range(10, 25);
        assert!((10..=25).contains(&v));
    }

    assert_eq!(prng.next_range(5, 5), 5);
    assert_eq!(prng.next_range(10, 5), 10);
}

#[test]
fn prng_choose_slice() {
    let mut prng = DeterministicPrng::new(777);
    let empty: [i32; 0] = [];
    assert_eq!(prng.choose(&empty), None);

    let items = ["apple", "banana", "cherry"];
    let chosen = prng.choose(&items);
    assert!(chosen.is_some());
    assert!(items.contains(chosen.unwrap()));
}

#[test]
fn column_generator_inference_heuristics() {
    let col_id = ColumnGenerator::infer("id", "integer", true, false, None, None);
    assert!(col_id.is_primary_key);
    assert_eq!(
        col_id.strategy,
        SeedStrategy::IntegerSequence { start: 1, step: 1 }
    );

    let col_uuid = ColumnGenerator::infer("account_id", "uuid", false, false, None, None);
    assert_eq!(col_uuid.strategy, SeedStrategy::UuidV4);

    let col_email = ColumnGenerator::infer("user_email", "varchar", false, true, None, None);
    assert_eq!(col_email.strategy, SeedStrategy::Email);

    let col_phone = ColumnGenerator::infer("phone_number", "text", false, true, None, None);
    assert_eq!(col_phone.strategy, SeedStrategy::PhoneNumber);

    let col_city = ColumnGenerator::infer("shipping_city", "text", false, true, None, None);
    assert_eq!(col_city.strategy, SeedStrategy::City);

    let col_country = ColumnGenerator::infer("billing_country", "text", false, true, None, None);
    assert_eq!(col_country.strategy, SeedStrategy::Country);

    let col_bool = ColumnGenerator::infer("is_active", "boolean", false, true, None, None);
    assert_eq!(
        col_bool.strategy,
        SeedStrategy::BooleanRatio { true_percent: 50 }
    );

    let col_amount = ColumnGenerator::infer("total_amount", "numeric", false, true, None, None);
    assert_eq!(
        col_amount.strategy,
        SeedStrategy::NumericDecimal {
            min_cents: 500,
            max_cents: 99_900,
            scale: 2
        }
    );

    let parent_key = TableKey::new("public", "authors");
    let col_fk = ColumnGenerator::infer(
        "author_id",
        "integer",
        false,
        true,
        Some((&parent_key, "id")),
        None,
    );
    assert_eq!(
        col_fk.strategy,
        SeedStrategy::ForeignKeySample {
            parent_table: TableKey::new("public", "authors"),
            parent_column: "id".to_string(),
        }
    );
}

#[test]
fn generate_fixtures_parent_child_referential_integrity() {
    let authors_table = TableGenerator {
        key: TableKey::new("public", "authors"),
        has_identity: false,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            ColumnGenerator {
                name: "id".to_string(),
                data_type: "integer".to_string(),
                is_primary_key: true,
                is_nullable: false,
                strategy: SeedStrategy::IntegerSequence {
                    start: 100,
                    step: 1,
                },
            },
            ColumnGenerator {
                name: "name".to_string(),
                data_type: "text".to_string(),
                is_primary_key: false,
                is_nullable: false,
                strategy: SeedStrategy::PersonName,
            },
            ColumnGenerator {
                name: "email".to_string(),
                data_type: "text".to_string(),
                is_primary_key: false,
                is_nullable: false,
                strategy: SeedStrategy::Email,
            },
        ],
    };

    let books_table = TableGenerator {
        key: TableKey::new("public", "books"),
        has_identity: false,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            ColumnGenerator {
                name: "id".to_string(),
                data_type: "integer".to_string(),
                is_primary_key: true,
                is_nullable: false,
                strategy: SeedStrategy::IntegerSequence { start: 1, step: 1 },
            },
            ColumnGenerator {
                name: "author_id".to_string(),
                data_type: "integer".to_string(),
                is_primary_key: false,
                is_nullable: false,
                strategy: SeedStrategy::ForeignKeySample {
                    parent_table: TableKey::new("public", "authors"),
                    parent_column: "id".to_string(),
                },
            },
            ColumnGenerator {
                name: "title".to_string(),
                data_type: "text".to_string(),
                is_primary_key: false,
                is_nullable: false,
                strategy: SeedStrategy::CompanyName,
            },
            ColumnGenerator {
                name: "price".to_string(),
                data_type: "numeric".to_string(),
                is_primary_key: false,
                is_nullable: false,
                strategy: SeedStrategy::NumericDecimal {
                    min_cents: 1000,
                    max_cents: 5000,
                    scale: 2,
                },
            },
        ],
    };

    let report = generate_fixtures(&[authors_table, books_table], 5, 42);

    assert_eq!(report.total_rows, 10);
    assert_eq!(report.tables.len(), 2);

    let authors_data = &report.tables[0];
    assert_eq!(authors_data.rows.len(), 5);
    let author_ids: Vec<String> = authors_data.rows.iter().map(|r| r[0].clone()).collect();
    assert_eq!(author_ids, vec!["100", "101", "102", "103", "104"]);

    let books_data = &report.tables[1];
    assert_eq!(books_data.rows.len(), 5);
    for row in &books_data.rows {
        let fk_val = &row[1];
        assert!(
            author_ids.contains(fk_val),
            "Child FK {fk_val} must be in parent PKs {author_ids:?}"
        );
    }
}

#[test]
fn fixture_report_formatters() {
    let users_table = TableGenerator {
        key: TableKey::new("public", "users"),
        has_identity: false,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            ColumnGenerator {
                name: "id".to_string(),
                data_type: "integer".to_string(),
                is_primary_key: true,
                is_nullable: false,
                strategy: SeedStrategy::IntegerSequence { start: 1, step: 1 },
            },
            ColumnGenerator {
                name: "name".to_string(),
                data_type: "text".to_string(),
                is_primary_key: false,
                is_nullable: false,
                strategy: SeedStrategy::ConstantText {
                    text: "Alice".to_string(),
                },
            },
        ],
    };

    let report = generate_fixtures(&[users_table], 2, 99);

    let sql = report.render_sql();
    assert!(sql.contains("BEGIN;"));
    assert!(sql.contains("INSERT INTO \"public\".\"users\" (\"id\", \"name\") VALUES"));
    assert!(sql.contains("(1, 'Alice')"));
    assert!(sql.contains("(2, 'Alice')"));
    assert!(sql.contains("COMMIT;"));

    let jsonl = report.render_jsonl();
    assert!(jsonl.contains("\"_table\":\"public.users\""));
    assert!(jsonl.contains("\"id\":\"1\""));
    assert!(jsonl.contains("\"name\":\"Alice\""));
    assert!(jsonl.contains("\"id\":\"2\""));

    let csv = report.render_csv();
    assert!(csv.contains("# Table: public.users"));
    assert!(csv.contains("id,name"));
    assert!(csv.contains("1,Alice"));
    assert!(csv.contains("2,Alice"));

    let table = report.render_table();
    assert!(table.contains("Seed: 99"));
    assert!(table.contains("public"));
    assert!(table.contains("users"));
    assert!(table.contains("COLUMNS"));
    assert!(table.contains("ROWS"));
}

#[test]
fn strategy_serde_roundtrip() {
    let strat = SeedStrategy::NumericDecimal {
        min_cents: 10,
        max_cents: 200,
        scale: 2,
    };
    let serialized = serde_json::to_string(&strat).expect("serialize");
    let deserialized: SeedStrategy = serde_json::from_str(&serialized).expect("deserialize");
    assert_eq!(strat, deserialized);
}

#[test]
fn a_constant_holding_a_backslash_is_a_portable_literal_and_exports_unchanged() {
    let generator = ColumnGenerator {
        name: "k".to_owned(),
        data_type: "text".to_owned(),
        is_nullable: false,
        is_primary_key: false,
        strategy: SeedStrategy::ConstantText {
            text: r"a\b".to_owned(),
        },
    };
    let literal = generator.generate_sql_literal(
        &mut DeterministicPrng::new(1),
        0,
        &std::collections::HashMap::new(),
    );
    assert_eq!(literal, r"E'a\\b'");
    assert_eq!(bare_value(&literal), r"a\b");
    assert_eq!(bare_value("'plain'"), "plain");
    assert_eq!(bare_value("7"), "7");
}

#[test]
fn the_table_and_the_script_comments_escape_every_server_text() {
    let report = |name: &dyn Fn(&str) -> String| FixtureReport {
        tables: vec![GeneratedTableData {
            key: TableKey {
                schema: name("s"),
                table: name("t"),
            },
            columns: vec![name("col")],
            sets_identity: false,
            rows: vec![vec![name("1")]],
        }],
        ..Default::default()
    };
    crate::query::value::tests::assert_report_is_safe(|name| report(name).render_table());

    let sql = report(&|_| "x\nDROP TABLE users; --".to_owned()).render_sql();
    assert!(
        sql.contains(
            "\n-- Fixtures for table: x\\nDROP TABLE users; --.x\\nDROP TABLE users; -- (1 rows)\n"
        ),
        "{sql}"
    );
}

#[test]
fn a_type_is_read_as_a_whole_and_unknown_ones_are_named() {
    let strategy = |name: &str, data_type: &str, pk: bool| {
        ColumnGenerator::infer(name, data_type, pk, false, None, None).strategy
    };
    for data_type in [
        "interval",
        "point",
        "json",
        "jsonb",
        "integer[]",
        "text[]",
        "inet",
        "bytea",
        "time without time zone",
        "int4range",
        "daterange",
        "\"char\"",
        "app.mood",
    ] {
        for name in ["x", "email", "price"] {
            assert_eq!(
                strategy(name, data_type, true),
                SeedStrategy::Unsupported,
                "{name} {data_type}"
            );
        }
    }
    // The name of a column no longer outranks its type.
    assert!(matches!(
        strategy("telemetry_count", "integer", false),
        SeedStrategy::IntegerRange { .. }
    ));
    assert!(matches!(
        strategy("reading", "double precision", false),
        SeedStrategy::NumericDecimal { .. }
    ));
    assert!(matches!(
        strategy("at", "timestamp(3) with time zone", false),
        SeedStrategy::TimestampRange { .. }
    ));
    assert_eq!(
        strategy("contact_email", "extensions.citext", false),
        SeedStrategy::Email
    );
}

#[test]
fn a_value_fits_the_precision_and_the_length_of_its_column() {
    let values = |name: &str, data_type: &str| {
        let column = ColumnGenerator::infer(name, data_type, false, false, None, None);
        let mut prng = DeterministicPrng::new(7);
        (0..200)
            .map(|row| column.generate_sql_literal(&mut prng, row, &HashMap::new()))
            .collect::<Vec<_>>()
    };
    for (data_type, limit) in [
        ("numeric(4,2)", 100.0),
        ("numeric(3,2)", 10.0),
        ("numeric(2,0)", 99.5),
        ("numeric(2,2)", 1.0),
        ("numeric", 1000.0),
    ] {
        for value in values("x", data_type) {
            assert!(
                value.parse::<f64>().unwrap() < limit,
                "{value} in {data_type}"
            );
        }
    }
    for value in values("owner_name", "character varying(6)") {
        assert!(bare_value(&value).chars().count() <= 6, "{value}");
    }
    assert_eq!(values("code", "character(3)")[0], "'sam'");
    assert_eq!(values("code", "character varying(11)")[0], "'sample_code'");
    assert_eq!(values("it's", "character varying(9)")[0], "'sample_it'");
    assert_eq!(values("it's", "character varying(10)")[0], "'sample_it'''");
}

#[test]
fn an_insert_names_the_columns_it_cannot_fill() {
    let table = |data_type: &str| TableGenerator {
        key: TableKey::new("app", "events"),
        has_identity: false,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            ColumnGenerator::infer("id", "integer", true, false, None, None),
            ColumnGenerator::infer("payload", data_type, false, true, None, None),
        ],
    };
    assert!(refuse_unsupported_columns(&[table("text")]).is_ok());
    let text = refuse_unsupported_columns(&[table("text"), table("jsonb")])
        .unwrap_err()
        .render_plain(false);
    assert!(text.contains("nothing was inserted"), "{text}");
    assert!(text.contains("app.events.payload (jsonb)"), "{text}");
}

#[test]
fn an_identity_column_is_overridden_and_a_table_can_refer_to_itself() {
    let key = TableKey::new("app", "staff");
    let mut id = ColumnGenerator::infer("id", "integer", true, false, None, None);
    id.strategy = SeedStrategy::IntegerSequence { start: 50, step: 1 };
    let table = TableGenerator {
        key: key.clone(),
        has_identity: true,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            id,
            ColumnGenerator::infer("boss", "integer", false, true, Some((&key, "id")), None),
        ],
    };
    let report = generate_fixtures(&[table], 20, 3);
    assert!(
        report
            .render_sql()
            .contains("(\"id\", \"boss\") OVERRIDING SYSTEM VALUE VALUES\n")
    );
    for (row, values) in report.tables[0].rows.iter().enumerate() {
        let boss: usize = values[1].parse().unwrap();
        assert!(
            (50..=50 + row).contains(&boss),
            "row {row} refers to {boss}"
        );
    }
}

/// A foreign key may point at a unique column beside the primary key.
#[test]
fn a_foreign_key_gets_values_of_the_column_it_references() {
    let parent = TableKey::new("public", "country");
    let column = |name: &str, data_type: &str, is_pk: bool, fk: Option<(&TableKey, &str)>| {
        ColumnGenerator::infer(name, data_type, is_pk, false, fk, None)
    };
    let table = |key: &TableKey, columns: Vec<ColumnGenerator>| TableGenerator {
        key: key.clone(),
        columns,
        has_identity: false,
        composite_foreign_keys: Vec::new(),
    };
    let tables = [
        table(
            &parent,
            vec![
                column("id", "integer", true, None),
                column("code", "uuid", false, None),
            ],
        ),
        table(
            &TableKey::new("public", "city"),
            vec![
                column("country_code", "uuid", false, Some((&parent, "code"))),
                column("country_id", "integer", false, Some((&parent, "id"))),
            ],
        ),
    ];
    let report = generate_fixtures(&tables, 5, 42);
    let made = |index: usize| -> Vec<&String> {
        report.tables[0]
            .rows
            .iter()
            .map(|row| &row[index])
            .collect()
    };
    for row in &report.tables[1].rows {
        assert!(made(1).contains(&&row[0]), "{row:?}");
        assert!(made(0).contains(&&row[1]), "{row:?}");
    }
}

/// One table with one text column that holds `literal`.
fn report_of(name: &str, literal: &str) -> FixtureReport {
    FixtureReport {
        tables: vec![GeneratedTableData {
            key: TableKey::new("public", "t"),
            columns: vec![name.to_owned()],
            sets_identity: false,
            rows: vec![vec![literal.to_owned()]],
        }],
        ..Default::default()
    }
}

#[test]
fn an_exported_value_is_the_one_the_insert_writes() {
    for value in ["", "'", "O'Brien", "'quoted'", "it's\\", "\\'", "plain"] {
        let report = report_of("name", &quote_literal(value));
        let line: serde_json::Value =
            serde_json::from_str(report.render_jsonl().trim()).expect("json");
        assert_eq!(line["data"]["name"], value);
    }
    assert!(report_of("n", "42").render_csv().contains("n\n42\n"));
}

#[test]
fn a_csv_export_quotes_names_and_line_breaks() {
    let csv = report_of("a,\"b\"", &quote_literal("one\ntwo")).render_csv();
    assert!(csv.contains("\"a,\"\"b\"\"\"\n\"one\ntwo\"\n"), "{csv}");
}

/// The low bits of the generator repeat after a few steps, and with two draws a
/// row a choice of two was the same in every row.
#[test]
fn a_choice_of_two_takes_both_values_in_a_table_of_two_columns() {
    let choice = |name: &str| ColumnGenerator {
        name: name.to_owned(),
        data_type: "text".to_owned(),
        is_nullable: false,
        is_primary_key: false,
        strategy: SeedStrategy::EnumChoice {
            choices: vec!["yes".to_owned(), "no".to_owned()],
        },
    };
    let table = TableGenerator {
        key: TableKey::new("public", "answers"),
        columns: vec![choice("first"), choice("second")],
        has_identity: false,
        composite_foreign_keys: Vec::new(),
    };
    let report = generate_fixtures(&[table], 100, 42);
    for column in 0..2 {
        let yes = report.tables[0]
            .rows
            .iter()
            .filter(|row| row[column] == "'yes'")
            .count();
        assert!((25..=75).contains(&yes), "column {column}: {yes} of 100");
    }
}

fn plain_col(name: &str, data_type: &str, is_pk: bool, is_nullable: bool) -> ColumnGenerator {
    ColumnGenerator::infer(name, data_type, is_pk, is_nullable, None, None)
}

#[test]
fn composite_fk_two_and_three_columns_keep_parent_tuples_intact() {
    let users_key = TableKey::new("public", "users");
    let users = TableGenerator {
        key: users_key.clone(),
        has_identity: false,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            ColumnGenerator {
                name: "tenant_id".to_owned(),
                data_type: "integer".to_owned(),
                is_nullable: false,
                is_primary_key: true,
                strategy: SeedStrategy::IntegerSequence { start: 10, step: 1 },
            },
            ColumnGenerator {
                name: "id".to_owned(),
                data_type: "integer".to_owned(),
                is_nullable: false,
                is_primary_key: true,
                strategy: SeedStrategy::IntegerSequence {
                    start: 1000,
                    step: 7,
                },
            },
        ],
    };
    let orders = TableGenerator {
        key: TableKey::new("public", "orders"),
        has_identity: false,
        composite_foreign_keys: vec![CompositeForeignKey {
            name: "orders_user_fk".to_owned(),
            columns: vec!["tenant_id".to_owned(), "user_id".to_owned()],
            parent_table: users_key.clone(),
            parent_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
        }],
        columns: vec![
            plain_col("order_id", "integer", true, false),
            plain_col("tenant_id", "integer", false, false),
            plain_col("user_id", "integer", false, false),
        ],
    };

    let items_key = TableKey::new("public", "items");
    let items = TableGenerator {
        key: items_key.clone(),
        has_identity: false,
        composite_foreign_keys: Vec::new(),
        columns: vec![
            plain_col("org_id", "integer", true, false),
            plain_col("tenant_id", "integer", true, false),
            plain_col("code", "uuid", true, false),
        ],
    };
    let line_items = TableGenerator {
        key: TableKey::new("public", "line_items"),
        has_identity: false,
        composite_foreign_keys: vec![CompositeForeignKey {
            name: "line_items_item_fk".to_owned(),
            columns: vec![
                "org_id".to_owned(),
                "tenant_id".to_owned(),
                "item_code".to_owned(),
            ],
            parent_table: items_key,
            parent_columns: vec![
                "org_id".to_owned(),
                "tenant_id".to_owned(),
                "code".to_owned(),
            ],
        }],
        columns: vec![
            plain_col("id", "integer", true, false),
            plain_col("org_id", "integer", false, false),
            plain_col("tenant_id", "integer", false, false),
            plain_col("item_code", "uuid", false, false),
        ],
    };

    let plan = [users, orders, items, line_items];
    assert!(refuse_unsupported_composite_fks(&plan).is_ok());
    let report = generate_fixtures(&plan, 25, 42);

    let user_tuples: std::collections::HashSet<(String, String)> = report.tables[0]
        .rows
        .iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect();
    for row in &report.tables[1].rows {
        assert!(
            user_tuples.contains(&(row[1].clone(), row[2].clone())),
            "child order tuple ({}, {}) not in parent users",
            row[1],
            row[2]
        );
    }

    let item_tuples: std::collections::HashSet<(String, String, String)> = report.tables[2]
        .rows
        .iter()
        .map(|row| (row[0].clone(), row[1].clone(), row[2].clone()))
        .collect();
    for row in &report.tables[3].rows {
        assert!(
            item_tuples.contains(&(row[1].clone(), row[2].clone(), row[3].clone())),
            "child line_item tuple not in parent items: {row:?}"
        );
    }
}

#[test]
fn composite_fk_handles_reversed_column_order_and_three_level_chain() {
    let gp_key = TableKey::new("public", "accounts");
    let p_key = TableKey::new("public", "projects");
    let c_key = TableKey::new("public", "tasks");
    let tables = [
        TableGenerator {
            key: gp_key.clone(),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![
                plain_col("region", "uuid", true, false),
                plain_col("account_id", "integer", true, false),
            ],
        },
        TableGenerator {
            key: p_key.clone(),
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "projects_account_fk".to_owned(),
                columns: vec!["acct".to_owned(), "reg".to_owned()],
                parent_table: gp_key,
                parent_columns: vec!["account_id".to_owned(), "region".to_owned()],
            }],
            columns: vec![
                plain_col("reg", "uuid", true, false),
                plain_col("acct", "integer", true, false),
                plain_col("project_id", "integer", true, false),
            ],
        },
        TableGenerator {
            key: c_key,
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "tasks_project_fk".to_owned(),
                columns: vec!["proj".to_owned(), "reg".to_owned()],
                parent_table: p_key,
                parent_columns: vec!["project_id".to_owned(), "reg".to_owned()],
            }],
            columns: vec![
                plain_col("reg", "uuid", false, false),
                plain_col("proj", "integer", false, false),
            ],
        },
    ];
    assert!(refuse_unsupported_composite_fks(&tables).is_ok());
    let report = generate_fixtures(&tables, 12, 7);

    let gp_tuples: std::collections::HashSet<(String, String)> = report.tables[0]
        .rows
        .iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect();
    let p_tuples: std::collections::HashSet<(String, String)> = report.tables[1]
        .rows
        .iter()
        .map(|row| {
            assert!(gp_tuples.contains(&(row[0].clone(), row[1].clone())));
            (row[0].clone(), row[2].clone())
        })
        .collect();
    for row in &report.tables[2].rows {
        assert!(p_tuples.contains(&(row[0].clone(), row[1].clone())));
    }
}

#[test]
fn composite_fk_supports_mixed_case_quoted_identifiers_and_nullable_columns() {
    let parent_key = TableKey::new("My.Schema", "Parent \"Rows\"");
    let child_key = TableKey::new("My.Schema", "Child \"Rows\"");
    let tables = [
        TableGenerator {
            key: parent_key.clone(),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![
                plain_col("TenantId", "integer", true, false),
                plain_col("Item\"Code", "uuid", true, false),
            ],
        },
        TableGenerator {
            key: child_key,
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "Child_Parent_FK".to_owned(),
                columns: vec!["TenantRef".to_owned(), "Item\"Ref".to_owned()],
                parent_table: parent_key,
                parent_columns: vec!["TenantId".to_owned(), "Item\"Code".to_owned()],
            }],
            columns: vec![
                plain_col("TenantRef", "integer", false, true),
                plain_col("Item\"Ref", "uuid", false, true),
            ],
        },
    ];
    assert!(refuse_unsupported_composite_fks(&tables).is_ok());
    let report = generate_fixtures(&tables, 5, 19);
    let sql = report.render_sql();
    assert!(
        sql.contains("INSERT INTO \"My.Schema\".\"Child \"\"Rows\"\"\" (\"TenantRef\", \"Item\"\"Ref\") VALUES"),
        "{sql}"
    );

    // When parent has 0 rows and all child FK columns are nullable, emit NULL tuples.
    let empty_parent = generate_fixtures(&tables, 0, 19);
    assert!(empty_parent.tables[1].rows.is_empty());

    let parent_only_null = [
        TableGenerator {
            key: TableKey::new("public", "p"),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![
                ColumnGenerator {
                    name: "a".to_owned(),
                    data_type: "text".to_owned(),
                    is_nullable: true,
                    is_primary_key: false,
                    strategy: SeedStrategy::ConstantText {
                        text: "x".to_owned(),
                    },
                },
                ColumnGenerator {
                    name: "b".to_owned(),
                    data_type: "text".to_owned(),
                    is_nullable: true,
                    is_primary_key: false,
                    strategy: SeedStrategy::ConstantText {
                        text: "y".to_owned(),
                    },
                },
            ],
        },
        TableGenerator {
            key: TableKey::new("public", "c"),
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "fk_missing_pool".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: TableKey::new("public", "absent"),
                parent_columns: vec!["a".to_owned(), "b".to_owned()],
            }],
            columns: vec![
                plain_col("a", "integer", false, true),
                plain_col("b", "integer", false, true),
            ],
        },
    ];
    let nullable_report = generate_fixtures(&parent_only_null, 2, 1);
    assert_eq!(
        nullable_report.tables[1].rows,
        vec![vec!["NULL", "NULL"], vec!["NULL", "NULL"]]
    );
}

#[test]
fn composite_fk_generation_is_deterministic_across_runs() {
    let p_key = TableKey::new("public", "p");
    let tables = [
        TableGenerator {
            key: p_key.clone(),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![
                plain_col("k1", "integer", true, false),
                plain_col("k2", "uuid", true, false),
            ],
        },
        TableGenerator {
            key: TableKey::new("public", "c"),
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "c_p_fk".to_owned(),
                columns: vec!["k1".to_owned(), "k2".to_owned()],
                parent_table: p_key,
                parent_columns: vec!["k1".to_owned(), "k2".to_owned()],
            }],
            columns: vec![
                plain_col("k1", "integer", false, false),
                plain_col("k2", "uuid", false, false),
            ],
        },
    ];
    let r1 = generate_fixtures(&tables, 10, 1234);
    let r2 = generate_fixtures(&tables, 10, 1234);
    let r3 = generate_fixtures(&tables, 10, 5678);
    assert_eq!(r1.render_sql(), r2.render_sql());
    assert_ne!(r1.render_sql(), r3.render_sql());
}

#[test]
fn composite_fk_refuses_cycles_self_refs_missing_parents_and_overlaps() {
    let p_key = TableKey::new("public", "p");
    let c_key = TableKey::new("public", "c");
    let make_table = |key: TableKey, cols: &[&str], fks: Vec<CompositeForeignKey>| TableGenerator {
        key,
        has_identity: false,
        composite_foreign_keys: fks,
        columns: cols
            .iter()
            .map(|name| plain_col(name, "integer", false, false))
            .collect(),
    };
    let fk = |name: &str, cols: &[&str], parent: &TableKey, pcols: &[&str]| CompositeForeignKey {
        name: name.to_owned(),
        columns: cols.iter().map(|s| (*s).to_owned()).collect(),
        parent_table: parent.clone(),
        parent_columns: pcols.iter().map(|s| (*s).to_owned()).collect(),
    };

    // Self-reference
    let self_ref = [make_table(
        p_key.clone(),
        &["a", "b"],
        vec![fk("self_fk", &["a", "b"], &p_key, &["a", "b"])],
    )];
    let err = refuse_unsupported_composite_fks(&self_ref)
        .unwrap_err()
        .render_plain(false);
    assert!(
        err.contains("self_fk") && err.contains("self-referential"),
        "{err}"
    );

    // Forward reference / multi-table cycle
    let forward = [
        make_table(
            c_key.clone(),
            &["a", "b"],
            vec![fk("forward_fk", &["a", "b"], &p_key, &["a", "b"])],
        ),
        make_table(p_key.clone(), &["a", "b"], Vec::new()),
    ];
    let err = refuse_unsupported_composite_fks(&forward)
        .unwrap_err()
        .render_plain(false);
    assert!(
        err.contains("forward_fk") && err.contains("seeded after"),
        "{err}"
    );

    // Missing parent table
    let missing_parent = [make_table(
        c_key.clone(),
        &["a", "b"],
        vec![fk("missing_fk", &["a", "b"], &p_key, &["a", "b"])],
    )];
    let err = refuse_unsupported_composite_fks(&missing_parent)
        .unwrap_err()
        .render_plain(false);
    assert!(err.contains("not in the seed plan"), "{err}");

    // Overlapping composite FKs
    let overlap = [
        make_table(p_key.clone(), &["a", "b", "c"], Vec::new()),
        make_table(
            c_key.clone(),
            &["a", "b", "c"],
            vec![
                fk("fk1", &["a", "b"], &p_key, &["a", "b"]),
                fk("fk2", &["b", "c"], &p_key, &["b", "c"]),
            ],
        ),
    ];
    let err = refuse_unsupported_composite_fks(&overlap)
        .unwrap_err()
        .render_plain(false);
    assert!(err.contains("overlaps"), "{err}");

    // Arity mismatch
    let arity = [
        make_table(p_key.clone(), &["a", "b"], Vec::new()),
        make_table(
            c_key,
            &["a", "b"],
            vec![fk("arity_fk", &["a", "b"], &p_key, &["a"])],
        ),
    ];
    let err = refuse_unsupported_composite_fks(&arity)
        .unwrap_err()
        .render_plain(false);
    assert!(err.contains("must match"), "{err}");
}

#[test]
fn composite_fk_skips_parent_tuples_with_null_for_not_null_child_column() {
    let p_key = TableKey::new("public", "p");
    let c_key = TableKey::new("public", "c");
    let tables = [
        TableGenerator {
            key: p_key.clone(),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![
                ColumnGenerator {
                    name: "a".to_owned(),
                    data_type: "integer".to_owned(),
                    is_nullable: true,
                    is_primary_key: false,
                    strategy: SeedStrategy::EnumChoice {
                        choices: vec!["1".to_owned()],
                    },
                },
                ColumnGenerator {
                    name: "b".to_owned(),
                    data_type: "integer".to_owned(),
                    is_nullable: false,
                    is_primary_key: false,
                    strategy: SeedStrategy::ConstantText {
                        text: "ok".to_owned(),
                    },
                },
            ],
        },
        TableGenerator {
            key: c_key,
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "c_p_fk".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: p_key.clone(),
                parent_columns: vec!["a".to_owned(), "b".to_owned()],
            }],
            columns: vec![
                plain_col("a", "integer", false, false),
                plain_col("b", "text", false, false),
            ],
        },
    ];
    let mut prng = DeterministicPrng::new(1);
    let pool = vec![
        vec!["NULL".to_owned(), "'bad'".to_owned()],
        vec!["42".to_owned(), "'good'".to_owned()],
    ];
    let picked = ParentDraw::new(&pool, &tables[1].columns, vec![0, 1]).next(&mut prng);
    assert_eq!(picked, Some(vec!["42".to_owned(), "'good'".to_owned()]));
    assert_eq!(
        ParentDraw::new(&pool[..1], &tables[1].columns, vec![0, 1]).next(&mut prng),
        None
    );
}

#[test]
fn composite_fk_overrides_single_column_fk_and_updates_downstream_single_fk() {
    let tenants_key = TableKey::new("public", "tenants");
    let users_key = TableKey::new("public", "users");
    let orders_key = TableKey::new("public", "orders");
    let items_key = TableKey::new("public", "order_items");
    let tables = [
        TableGenerator {
            key: tenants_key.clone(),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![plain_col("id", "integer", true, false)],
        },
        TableGenerator {
            key: users_key.clone(),
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![
                ColumnGenerator::infer(
                    "tenant_id",
                    "integer",
                    true,
                    false,
                    Some((&tenants_key, "id")),
                    None,
                ),
                plain_col("id", "integer", true, false),
            ],
        },
        TableGenerator {
            key: orders_key.clone(),
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "orders_user_fk".to_owned(),
                columns: vec!["tenant_id".to_owned(), "user_id".to_owned()],
                parent_table: users_key,
                parent_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
            }],
            columns: vec![
                ColumnGenerator::infer(
                    "tenant_id",
                    "integer",
                    false,
                    false,
                    Some((&tenants_key, "id")),
                    None,
                ),
                plain_col("user_id", "integer", false, false),
                plain_col("order_id", "integer", true, false),
            ],
        },
        TableGenerator {
            key: items_key,
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![ColumnGenerator::infer(
                "order_tenant",
                "integer",
                false,
                false,
                Some((&orders_key, "tenant_id")),
                None,
            )],
        },
    ];
    assert!(refuse_unsupported_composite_fks(&tables).is_ok());
    let report = generate_fixtures(&tables, 15, 99);
    let user_pairs: std::collections::HashSet<(String, String)> = report.tables[1]
        .rows
        .iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect();
    let order_tenants: std::collections::HashSet<String> = report.tables[2]
        .rows
        .iter()
        .map(|row| {
            assert!(user_pairs.contains(&(row[0].clone(), row[1].clone())));
            row[0].clone()
        })
        .collect();
    for row in &report.tables[3].rows {
        assert!(order_tenants.contains(&row[0]));
    }
}

#[test]
fn composite_fk_never_emits_empty_sql_literal_when_unfilled_or_invalid() {
    let self_key = TableKey::new("public", "self_comp");
    let missing_key = TableKey::new("public", "missing_parent");
    let invalid_key = TableKey::new("public", "invalid_arity");
    let child_key = TableKey::new("public", "downstream");

    let tables = [
        TableGenerator {
            key: self_key.clone(),
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "self_fk".to_owned(),
                columns: vec!["parent_tenant".to_owned(), "parent_id".to_owned()],
                parent_table: self_key.clone(),
                parent_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
            }],
            columns: vec![
                plain_col("tenant_id", "integer", true, false),
                plain_col("id", "integer", true, false),
                plain_col("parent_tenant", "integer", false, false),
                plain_col("parent_id", "integer", false, false),
            ],
        },
        TableGenerator {
            key: TableKey::new("public", "missing_ref"),
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "missing_fk".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: missing_key,
                parent_columns: vec!["a".to_owned(), "b".to_owned()],
            }],
            columns: vec![
                plain_col("a", "integer", false, false),
                plain_col("b", "integer", false, false),
            ],
        },
        TableGenerator {
            key: invalid_key,
            has_identity: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "bad_arity_fk".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: self_key.clone(),
                parent_columns: vec!["tenant_id".to_owned()],
            }],
            columns: vec![
                plain_col("a", "integer", false, false),
                plain_col("b", "integer", false, false),
            ],
        },
        TableGenerator {
            key: child_key,
            has_identity: false,
            composite_foreign_keys: Vec::new(),
            columns: vec![ColumnGenerator::infer(
                "ref_parent_tenant",
                "integer",
                false,
                false,
                Some((&self_key, "parent_tenant")),
                None,
            )],
        },
    ];

    let report = generate_fixtures(&tables, 3, 42);
    for table in &report.tables {
        for (row_idx, row) in table.rows.iter().enumerate() {
            for (col_idx, value) in row.iter().enumerate() {
                assert!(
                    !value.is_empty(),
                    "table {} row {row_idx} col {col_idx} ({}) emitted empty SQL literal: {row:?}",
                    table.key.display(),
                    table.columns[col_idx]
                );
            }
        }
    }
    let sql = report.render_sql();
    assert!(
        !sql.contains(", ,") && !sql.contains("(,") && !sql.contains(",)"),
        "{sql}"
    );
    // Downstream single-column FK pointing at self_comp.parent_tenant must not get "".
    let self_parent_tenants: std::collections::HashSet<&str> = report.tables[0]
        .rows
        .iter()
        .map(|row| row[2].as_str())
        .collect();
    for row in &report.tables[3].rows {
        assert!(self_parent_tenants.contains(row[0].as_str()), "{row:?}");
    }
}

#[test]
fn a_composite_key_inside_the_primary_key_takes_each_parent_once() {
    let column = |name: &str, is_primary_key: bool, max: i64| ColumnGenerator {
        name: name.into(),
        data_type: "integer".into(),
        is_nullable: false,
        is_primary_key,
        strategy: if is_primary_key {
            SeedStrategy::IntegerSequence { start: 1, step: 1 }
        } else {
            SeedStrategy::IntegerRange { min: 1, max }
        },
    };
    let table = |name: &str, columns: Vec<ColumnGenerator>, keys: Vec<CompositeForeignKey>| {
        TableGenerator {
            key: TableKey::new("public", name),
            columns,
            has_identity: false,
            composite_foreign_keys: keys,
        }
    };
    let key = |columns: [&str; 2], parent: &str| CompositeForeignKey {
        name: format!("{parent}_fkey"),
        columns: columns.map(str::to_owned).to_vec(),
        parent_table: TableKey::new("public", parent),
        parent_columns: vec!["a".into(), "b".into()],
    };
    let parent = |name: &str| {
        let columns = vec![column("a", true, 0), column("b", true, 0)];
        table(name, columns, Vec::new())
    };
    let tables = [
        parent("one"),
        parent("two"),
        // The primary key is the foreign key.
        table(
            "note",
            vec![column("a", true, 0), column("b", true, 0)],
            vec![key(["a", "b"], "one")],
        ),
        // It is made of two.
        table(
            "link",
            ["a", "b", "c", "d"]
                .map(|name| column(name, true, 0))
                .to_vec(),
            vec![key(["a", "b"], "one"), key(["c", "d"], "two")],
        ),
        table("last", vec![column("n", false, 1_000_000)], Vec::new()),
    ];
    for seed in 0..20 {
        let report = generate_fixtures(&tables, 200, seed);
        let parents = &report.tables[0].rows;
        for child in &report.tables[2..4] {
            let mut rows = child.rows.clone();
            assert!(rows.iter().all(|row| parents.contains(&row[..2].to_vec())));
            rows.sort();
            rows.dedup();
            assert_eq!(rows.len(), 200, "{} with seed {seed}", child.key.table);
        }
    }

    // How a parent is taken changes nothing in a table without such a key.
    let mut loose = tables.clone();
    for table in &mut loose[2..4] {
        for column in &mut table.columns {
            column.is_primary_key = false;
        }
    }
    assert_eq!(
        generate_fixtures(&tables, 50, 7).tables[4].rows,
        generate_fixtures(&loose, 50, 7).tables[4].rows
    );
}
