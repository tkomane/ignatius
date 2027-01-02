use super::*;
use std::collections::HashSet;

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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: vec![CompositeForeignKey {
            name: "orders_user_fk".to_owned(),
            columns: vec!["tenant_id".to_owned(), "user_id".to_owned()],
            parent_table: users_key.clone(),
            parent_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
        }],
        unique_keys: Vec::new(),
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
        computes_key: false,
        composite_foreign_keys: Vec::new(),
        unique_keys: Vec::new(),
        columns: vec![
            plain_col("org_id", "integer", true, false),
            plain_col("tenant_id", "integer", true, false),
            plain_col("code", "uuid", true, false),
        ],
    };
    let line_items = TableGenerator {
        key: TableKey::new("public", "line_items"),
        has_identity: false,
        computes_key: false,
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
        unique_keys: Vec::new(),
        columns: vec![
            plain_col("id", "integer", true, false),
            plain_col("org_id", "integer", false, false),
            plain_col("tenant_id", "integer", false, false),
            plain_col("item_code", "uuid", false, false),
        ],
    };

    let plan = [users, orders, items, line_items];
    let (report, findings) = generate_checked_fixtures(&plan, 25, 42);
    assert_eq!(findings, SeedFindings::default());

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
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("region", "uuid", true, false),
                plain_col("account_id", "integer", true, false),
            ],
        },
        TableGenerator {
            key: p_key.clone(),
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "projects_account_fk".to_owned(),
                columns: vec!["acct".to_owned(), "reg".to_owned()],
                parent_table: gp_key,
                parent_columns: vec!["account_id".to_owned(), "region".to_owned()],
            }],
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("reg", "uuid", true, false),
                plain_col("acct", "integer", true, false),
                plain_col("project_id", "integer", true, false),
            ],
        },
        TableGenerator {
            key: c_key,
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "tasks_project_fk".to_owned(),
                columns: vec!["proj".to_owned(), "reg".to_owned()],
                parent_table: p_key,
                parent_columns: vec!["project_id".to_owned(), "reg".to_owned()],
            }],
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("reg", "uuid", false, false),
                plain_col("proj", "integer", false, false),
            ],
        },
    ];
    let (report, findings) = generate_checked_fixtures(&tables, 12, 7);
    assert_eq!(findings, SeedFindings::default());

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
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("TenantId", "integer", true, false),
                plain_col("Item\"Code", "uuid", true, false),
            ],
        },
        TableGenerator {
            key: child_key,
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "Child_Parent_FK".to_owned(),
                columns: vec!["TenantRef".to_owned(), "Item\"Ref".to_owned()],
                parent_table: parent_key,
                parent_columns: vec!["TenantId".to_owned(), "Item\"Code".to_owned()],
            }],
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("TenantRef", "integer", false, true),
                plain_col("Item\"Ref", "uuid", false, true),
            ],
        },
    ];
    let (report, findings) = generate_checked_fixtures(&tables, 5, 19);
    assert_eq!(findings, SeedFindings::default());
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
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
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
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "fk_missing_pool".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: TableKey::new("public", "absent"),
                parent_columns: vec!["a".to_owned(), "b".to_owned()],
            }],
            unique_keys: Vec::new(),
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
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("k1", "integer", true, false),
                plain_col("k2", "uuid", true, false),
            ],
        },
        TableGenerator {
            key: TableKey::new("public", "c"),
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "c_p_fk".to_owned(),
                columns: vec!["k1".to_owned(), "k2".to_owned()],
                parent_table: p_key,
                parent_columns: vec!["k1".to_owned(), "k2".to_owned()],
            }],
            unique_keys: Vec::new(),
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

/// A table of columns like `a!` in the primary key, `b?` that take NULL, or `c`, each with
/// its type after a colon where it is not an integer.
fn keyed(name: &str, columns: &[&str], keys: &[(&str, &str, &str)]) -> TableGenerator {
    let names = |list: &str| list.split(' ').map(str::to_owned).collect::<Vec<_>>();
    TableGenerator {
        key: TableKey::new("public", name),
        has_identity: false,
        computes_key: false,
        unique_keys: Vec::new(),
        columns: columns
            .iter()
            .map(|column| {
                let (column, data_type) = column.split_once(':').unwrap_or((column, "integer"));
                let name = column.trim_end_matches(['!', '?']);
                plain_col(
                    name,
                    data_type,
                    column.ends_with('!'),
                    column.ends_with('?'),
                )
            })
            .collect(),
        composite_foreign_keys: keys
            .iter()
            .enumerate()
            .map(|(at, (columns, parent, referenced))| CompositeForeignKey {
                name: format!("{name}_key{at}"),
                columns: names(columns),
                parent_table: TableKey::new("public", *parent),
                parent_columns: names(referenced),
            })
            .collect(),
    }
}

/// Fails unless every composite key without a NULL has its parent, and no primary key
/// stands twice.
fn assert_keys_hold(tables: &[TableGenerator], report: &FixtureReport) {
    let find = |key: &TableKey| report.tables.iter().find(|table| table.key == *key);
    let read = |data: &GeneratedTableData, names: &[String]| -> Vec<Vec<String>> {
        let at: Vec<usize> = names
            .iter()
            .map(|name| data.columns.iter().position(|other| other == name).unwrap())
            .collect();
        let rows = data.rows.iter();
        rows.map(|row| at.iter().map(|&at| row[at].clone()).collect())
            .collect()
    };
    for table in tables {
        let data = find(&table.key).unwrap();
        for fk in &table.composite_foreign_keys {
            let parents = read(find(&fk.parent_table).unwrap(), &fk.parent_columns);
            for row in read(data, &fk.columns) {
                assert!(
                    row.iter().any(|value| value == "NULL") || parents.contains(&row),
                    "{} has no parent for {row:?}",
                    fk.name
                );
            }
        }
        let key = table.columns.iter().filter(|column| column.is_primary_key);
        let key: Vec<String> = key.map(|column| column.name.clone()).collect();
        let mut rows = read(data, &key);
        rows.sort();
        rows.dedup();
        assert_eq!(rows.len(), data.rows.len(), "{}", table.key.table);
    }
}

/// The shapes that 0.1.0-rc.3 filled, because every key counted up. Each of them keeps
/// the rows of that version, so that none is filled worse than there.
#[test]
fn keys_made_of_numbers_get_the_rows_that_counting_gives() {
    let pair = |name: &str| keyed(name, &["a!", "b!"], &[]);
    let shapes = [
        vec![
            pair("p"),
            pair("q"),
            keyed(
                "c",
                &["t!", "u!", "g!"],
                &[("t u", "p", "a b"), ("t g", "q", "a b")],
            ),
        ],
        vec![
            pair("p"),
            pair("q"),
            keyed(
                "c",
                &["a!", "b!"],
                &[("a b", "p", "a b"), ("a b", "q", "a b")],
            ),
        ],
        vec![
            pair("p"),
            keyed(
                "c",
                &["a!", "b!"],
                &[("a b", "p", "a b"), ("a b", "p", "a b")],
            ),
        ],
        vec![keyed("c", &["a!", "b!"], &[("a b", "c", "a b")])],
        vec![keyed("c", &["a!", "b!"], &[("b a", "c", "a b")])],
        vec![keyed(
            "c",
            &["a!", "b!", "x!", "y!"],
            &[("x y", "c", "a b")],
        )],
        vec![
            keyed("x", &["a!", "b!"], &[("a b", "y", "a b")]),
            keyed("y", &["a!", "b!"], &[("a b", "x", "a b")]),
        ],
    ];
    for tables in &shapes {
        let (report, findings) = generate_checked_fixtures(tables, 40, 7);
        assert_eq!(findings, SeedFindings::default());
        for table in &report.tables {
            assert_eq!(table.rows.len(), 40);
            for (at, row) in table.rows.iter().enumerate() {
                let number = (at + 1).to_string();
                assert!(row.iter().all(|value| *value == number), "{row:?}");
            }
        }
    }
}

/// An insert counts on from what each table holds. Parents of one child hold different
/// numbers of rows then, and their new rows have to agree all the same.
#[test]
fn parents_that_start_at_different_numbers_count_from_the_same_one() {
    let mut tables = [
        keyed("alone", &["a!"], &[]),
        keyed("usr", &["t!", "id!"], &[]),
        keyed("grp", &["t!", "id!"], &[]),
        keyed("project", &["t!", "u!", "id!"], &[("t u", "usr", "t id")]),
        keyed(
            "member",
            &["t!", "u!", "g!"],
            &[("t u", "project", "t id"), ("t g", "grp", "t id")],
        ),
    ];
    let start = |table: &mut TableGenerator, numbers: &[i64]| {
        for (column, number) in table.columns.iter_mut().zip(numbers) {
            column.strategy = SeedStrategy::IntegerSequence {
                start: *number,
                step: 1,
            };
        }
    };
    start(&mut tables[0], &[7]);
    start(&mut tables[1], &[41, 41]);
    start(&mut tables[2], &[4, 9]);
    let before = tables[0].clone();
    share_first_numbers(&mut tables);
    assert_eq!(tables[0], before);
    let (report, findings) = generate_checked_fixtures(&tables, 30, 1);
    assert_eq!(findings, SeedFindings::default());
    assert_eq!(report.tables[4].rows.len(), 30);
    assert_eq!(report.tables[2].rows[0], ["41", "9"]);
    assert_keys_hold(&tables, &report);
}

/// Users and groups draw their tenant, so only some of them belong together.
fn tenants(member: &[&str]) -> [TableGenerator; 4] {
    let tenant = TableKey::new("public", "tenant");
    let of_tenant = |name: &str| {
        let mut table = keyed(name, &["t!", "id!"], &[]);
        table.columns[0].strategy = SeedStrategy::ForeignKeySample {
            parent_table: tenant.clone(),
            parent_column: "id".into(),
        };
        table
    };
    [
        keyed("tenant", &["id!"], &[]),
        of_tenant("usr"),
        of_tenant("grp"),
        keyed(
            "member",
            member,
            &[("t u", "usr", "t id"), ("t g", "grp", "t id")],
        ),
    ]
}

#[test]
fn keys_that_share_a_column_take_parents_that_agree_on_it() {
    for seed in 0..50 {
        // The primary key counts up, so parents can be used again.
        let tables = tenants(&["id!", "t", "u", "g"]);
        let (report, findings) = generate_checked_fixtures(&tables, 60, seed);
        assert_eq!(findings, SeedFindings::default());
        assert_eq!(report.tables[3].rows.len(), 60);
        assert_keys_hold(&tables, &report);

        // Each user has to be in another group here, and the number of pairs is what the
        // tenants give. All are found, and the note says how many rows are missing.
        let tables = tenants(&["t!", "u!", "g!"]);
        let (report, findings) = generate_checked_fixtures(&tables, 60, seed);
        assert_keys_hold(&tables, &report);
        let of = |table: usize, tenant: &String| {
            let rows = report.tables[table].rows.iter();
            rows.filter(|row| row[0] == *tenant).count()
        };
        let pairs: usize = (1..=60)
            .map(|tenant| tenant.to_string())
            .map(|tenant| of(1, &tenant) * of(2, &tenant))
            .sum();
        assert_eq!(report.tables[3].rows.len(), pairs.min(60), "seed {seed}");
        assert_eq!(findings.refused, [""; 0]);
        assert_eq!(findings.notes.len(), usize::from(pairs < 60));
        if let [note] = findings.notes.as_slice() {
            assert!(
                note.starts_with(&format!("public.member gets {pairs} of 60 rows"))
                    && note.contains("member_key0, member_key1"),
                "{note}"
            );
        }

        // A group that may be missing is left out where the tenant has none.
        let tables = tenants(&["t!", "u!", "g?"]);
        let (report, findings) = generate_checked_fixtures(&tables, 60, seed);
        assert_eq!(findings, SeedFindings::default());
        assert_eq!(report.tables[3].rows.len(), 60);
        assert_keys_hold(&tables, &report);
    }
}

/// The first key can stay empty by itself, and the second one only through the column
/// that both have.
#[test]
fn the_key_that_can_stay_empty_gives_way() {
    let uuids = |name: &str| keyed(name, &["a!:uuid", "b!:uuid"], &[]);
    let tables = [
        uuids("p"),
        uuids("q"),
        keyed(
            "c",
            &["id!", "s?:uuid", "x?:uuid", "y:uuid"],
            &[("s x", "p", "a b"), ("s y", "q", "a b")],
        ),
    ];
    let (report, findings) = generate_checked_fixtures(&tables, 20, 1);
    assert_eq!(findings, SeedFindings::default());
    assert_keys_hold(&tables, &report);
    let rows = &report.tables[2].rows;
    assert!(rows.iter().all(|row| row[1] != "NULL" && row[2] == "NULL"));
}

#[test]
fn three_keys_that_share_a_column_find_every_combination() {
    let mut tables = tenants(&["t!", "u!", "g!", "r!"]).to_vec();
    let mut role = tables[2].clone();
    role.key.table = "role".into();
    let mut member = tables.pop().unwrap();
    let mut third = member.composite_foreign_keys[1].clone();
    third.name = "member_key2".into();
    third.columns = vec!["t".into(), "r".into()];
    third.parent_table = role.key.clone();
    member.composite_foreign_keys.push(third);
    tables.extend([role, member]);
    for seed in 0..50 {
        let (report, _) = generate_checked_fixtures(&tables, 40, seed);
        assert_keys_hold(&tables, &report);
        let of = |table: usize, tenant: &String| {
            let rows = report.tables[table].rows.iter();
            rows.filter(|row| row[0] == *tenant).count()
        };
        let found: usize = (1..=40)
            .map(|tenant| tenant.to_string())
            .map(|tenant| of(1, &tenant) * of(2, &tenant) * of(3, &tenant))
            .sum();
        assert_eq!(report.tables[4].rows.len(), found.min(40), "seed {seed}");
    }
}

#[test]
fn a_key_to_its_own_table_stays_in_the_part_that_is_given() {
    // The tenant is given, so a parent is another row of the same tenant.
    let mut tables = tenants(&["id!"])[..2].to_vec();
    tables[1] = TableGenerator {
        key: TableKey::new("public", "usr"),
        composite_foreign_keys: keyed("usr", &["t"], &[("t boss", "usr", "t id")])
            .composite_foreign_keys,
        ..tables[1].clone()
    };
    tables[1]
        .columns
        .push(plain_col("boss", "integer", false, true));
    let (report, findings) = generate_checked_fixtures(&tables, 300, 7);
    assert_eq!(findings, SeedFindings::default());
    assert_keys_hold(&tables, &report);
    let bosses = report.tables[1].rows.iter().filter(|row| row[2] != "NULL");
    assert!(bosses.count() > 50);

    // Without NULL a row that has nobody above it is its own parent.
    tables[1].columns[2].is_nullable = false;
    let (report, findings) = generate_checked_fixtures(&tables, 300, 7);
    assert_eq!(findings, SeedFindings::default());
    assert_keys_hold(&tables, &report);
    assert!(report.tables[1].rows.iter().all(|row| row[2] != "NULL"));
}

/// PostgreSQL looks at the parents when the statement is done.
#[test]
fn a_parent_in_the_same_table_can_stand_below_its_row() {
    let mut table = keyed("c", &["a!", "b!"], &[("b a", "c", "a b")]);
    for (column, first) in table.columns.iter_mut().zip(["1", "2"]) {
        let other = if first == "1" { "2" } else { "1" };
        column.strategy = SeedStrategy::EnumChoice {
            choices: vec![first.into(), other.into()],
        };
    }
    let mut below = 0;
    for seed in 0..40 {
        let (report, findings) = generate_checked_fixtures(std::slice::from_ref(&table), 2, seed);
        let rows = &report.tables[0].rows;
        let turned = |row: &Vec<String>| vec![row[1].clone(), row[0].clone()];
        assert_eq!(
            findings.refused.is_empty(),
            rows.iter().all(|row| rows.contains(&turned(row))),
            "{rows:?}"
        );
        below += usize::from(rows[0] == turned(&rows[1]) && rows[0] != rows[1]);
    }
    assert!(below > 0);
}

/// What cannot be filled is named before anything is inserted, and nothing is named when
/// no rows are asked for.
#[test]
fn a_key_that_cannot_be_filled_is_refused_and_named() {
    let uuids = |name: &str| keyed(name, &["a!:uuid", "b!:uuid"], &[]);
    let cases = [
        // No row of one parent agrees with a row of the other.
        (
            vec![
                uuids("p"),
                uuids("q"),
                keyed(
                    "c",
                    &["a!:uuid", "b!:uuid"],
                    &[("a b", "p", "a b"), ("a b", "q", "a b")],
                ),
            ],
            "public.c (c_key0, c_key1): the new rows in public.p, public.q do not agree on a, b",
        ),
        // The parent comes later, and its keys cannot be known here.
        (
            vec![
                keyed("c", &["id!", "a:uuid", "b:uuid"], &[("a b", "p", "a b")]),
                uuids("p"),
            ],
            "public.c (c_key0): the new rows in public.p hold no parent for some of these rows",
        ),
        (
            vec![uuids("p"), keyed("c", &["a!", "b!"], &[("a b", "p", "a")])],
            "public.c (c_key0): the columns of both tables must match",
        ),
    ];
    for (tables, reason) in cases {
        let (_, findings) = generate_checked_fixtures(&tables, 5, 1);
        let refusal = findings.refuse().unwrap_err().render_plain(false);
        assert!(refusal.contains(reason), "{refusal}");
        assert!(findings.notes.is_empty());
        let (_, findings) = generate_checked_fixtures(&tables, 0, 1);
        assert_eq!(findings, SeedFindings::default());
    }
}

/// `z` is generated, so the plan does not have it. The rest of the key still comes from
/// the parents, once each where the primary key needs that.
#[test]
fn the_known_part_of_a_key_with_a_generated_column_comes_from_the_parents() {
    let computes = "public.c (c_key0): PostgreSQL computes a column of this key, and rejects the \
                    rows if the value has no parent in public.p";
    let parent = || keyed("p", &["a!:uuid", "b!"], &[]);
    let in_child = [parent(), keyed("c", &["a!:uuid"], &[("a z", "p", "a b")])];
    let (report, findings) = generate_checked_fixtures(&in_child, 4, 1);
    assert!(findings.refuse().is_ok());
    assert_eq!(findings.notes, [computes]);
    let parents: Vec<&String> = report.tables[0].rows.iter().map(|row| &row[0]).collect();
    let children: Vec<&String> = report.tables[1].rows.iter().map(|row| &row[0]).collect();
    assert_eq!(children, parents);

    let in_parent = [
        parent(),
        keyed("c", &["id!", "a:uuid", "b?"], &[("a b", "p", "a z")]),
    ];
    let (report, findings) = generate_checked_fixtures(&in_parent, 4, 1);
    assert_eq!(
        findings.notes,
        [
            "public.c (c_key0): the key stays empty, because PostgreSQL computes a column of it in public.p"
        ]
    );
    assert!(report.tables[1].rows.iter().all(|row| row[2] == "NULL"));

    let parent_later = [
        keyed("c", &["a!", "b!"], &[("a b", "p", "a z")]),
        keyed("p", &["a!", "b!"], &[]),
    ];
    let (_, findings) = generate_checked_fixtures(&parent_later, 4, 1);
    assert_eq!(findings.notes, [computes]);
}

/// A parent outside the run can hold what counting gives, as it could in 0.1.0-rc.3.
#[test]
fn a_parent_outside_the_run_is_named_and_not_refused() {
    let numbered = [keyed("c", &["a!", "b!"], &[("a b", "p", "a b")])];
    let (report, findings) = generate_checked_fixtures(&numbered, 3, 1);
    assert_eq!(report.tables[0].rows, [["1", "1"], ["2", "2"], ["3", "3"]]);
    assert!(findings.refuse().is_ok());
    assert_eq!(
        findings.notes,
        [
            "public.c (c_key0): public.p is not part of this run, so it must already hold \
             the parents of these rows"
        ]
    );
    let optional = [keyed("c", &["id!", "a?", "b?"], &[("a b", "p", "a b")])];
    let (report, findings) = generate_checked_fixtures(&optional, 2, 1);
    assert_eq!(
        report.tables[0].rows,
        [["1", "NULL", "NULL"], ["2", "NULL", "NULL"]]
    );
    assert_eq!(
        findings.notes,
        ["public.c (c_key0): the key stays empty, because public.p is not part of this run"]
    );
}

#[test]
fn a_parent_row_with_a_null_in_its_key_is_not_taken() {
    let tables = [
        // The first row points nowhere.
        keyed("p", &["a!", "b!", "u?", "v?"], &[("u v", "p", "a b")]),
        keyed("c", &["id!", "a", "b"], &[("a b", "p", "u v")]),
        keyed("d", &["a!", "b!"], &[("a b", "p", "u v")]),
    ];
    let (report, _) = generate_checked_fixtures(&tables, 30, 1);
    assert_eq!(report.tables[0].rows[0][2..], ["NULL", "NULL"]);
    for child in &report.tables[1..] {
        assert!(child.rows.iter().flatten().all(|value| value != "NULL"));
    }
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
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
            columns: vec![plain_col("id", "integer", true, false)],
        },
        TableGenerator {
            key: users_key.clone(),
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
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
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "orders_user_fk".to_owned(),
                columns: vec!["tenant_id".to_owned(), "user_id".to_owned()],
                parent_table: users_key,
                parent_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
            }],
            unique_keys: Vec::new(),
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
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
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
    let (report, findings) = generate_checked_fixtures(&tables, 15, 99);
    assert_eq!(findings, SeedFindings::default());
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
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "self_fk".to_owned(),
                columns: vec!["parent_tenant".to_owned(), "parent_id".to_owned()],
                parent_table: self_key.clone(),
                parent_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
            }],
            unique_keys: Vec::new(),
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
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "missing_fk".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: missing_key,
                parent_columns: vec!["a".to_owned(), "b".to_owned()],
            }],
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("a", "integer", false, false),
                plain_col("b", "integer", false, false),
            ],
        },
        TableGenerator {
            key: invalid_key,
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: vec![CompositeForeignKey {
                name: "bad_arity_fk".to_owned(),
                columns: vec!["a".to_owned(), "b".to_owned()],
                parent_table: self_key.clone(),
                parent_columns: vec!["tenant_id".to_owned()],
            }],
            unique_keys: Vec::new(),
            columns: vec![
                plain_col("a", "integer", false, false),
                plain_col("b", "integer", false, false),
            ],
        },
        TableGenerator {
            key: child_key,
            has_identity: false,
            computes_key: false,
            composite_foreign_keys: Vec::new(),
            unique_keys: Vec::new(),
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
            computes_key: false,
            composite_foreign_keys: keys,
            unique_keys: Vec::new(),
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

/// A table whose columns `name>parent.column` draw a parent, and the others as in [`keyed`].
fn drawing(name: &str, columns: &[&str]) -> TableGenerator {
    let plain: Vec<&str> = columns
        .iter()
        .map(|column| column.split('>').next().unwrap())
        .collect();
    let mut table = keyed(name, &plain, &[]);
    for (column, text) in table.columns.iter_mut().zip(columns) {
        if let Some((_, parent)) = text.split_once('>') {
            let (parent_table, parent_column) = parent.split_once('.').unwrap();
            column.strategy = SeedStrategy::ForeignKeySample {
                parent_table: TableKey::new("public", parent_table),
                parent_column: parent_column.to_owned(),
            };
        }
    }
    table
}

fn has_repeated_key(table: &TableGenerator, rows: &[Vec<String>]) -> bool {
    let mut seen = HashSet::new();
    let key = |row: &Vec<String>| {
        let columns = table.columns.iter().zip(row);
        let key = columns.filter(|(column, _)| column.is_primary_key);
        key.map(|(_, value)| value.clone()).collect::<Vec<_>>()
    };
    !rows.iter().all(|row| seen.insert(key(row)))
}

#[test]
fn a_primary_key_of_single_parents_never_repeats() {
    let users = keyed("users", &["id!"], &[]);
    let roles = keyed("roles", &["id!"], &[]);
    for child in [
        drawing("user_roles", &["u!>users.id", "r!>roles.id"]),
        drawing("profile", &["u!>users.id", "bio:text"]),
        drawing("three", &["u!>users.id", "by!>users.id", "r!>roles.id"]),
        drawing("day", &["u!>users.id", "d!:date"]),
        drawing("flag", &["on!:boolean", "u!>users.id"]),
        drawing("word", &["u!>users.id", "lang!:text"]),
    ] {
        let mut repaired = 0;
        for seed in 0..40 {
            for rows in [1, 2, 9, 60] {
                let tables = [users.clone(), roles.clone(), child.clone()];
                let (report, findings) = generate_checked_fixtures(&tables, rows, seed);
                assert_eq!(findings, SeedFindings::default());
                let made = &report.tables[2].rows;
                assert_eq!(made.len(), rows, "{} seed {seed}", child.key.table);
                assert_eq!(report.total_rows, 3 * rows);
                assert!(!has_repeated_key(&child, made), "{made:?}");

                // What the columns draw by themselves is kept where nothing repeats.
                let mut loose = tables.clone();
                for column in &mut loose[2].columns {
                    column.is_primary_key = false;
                }
                let drawn = generate_fixtures(&loose, rows, seed);
                if has_repeated_key(&child, &drawn.tables[2].rows) {
                    repaired += 1;
                } else {
                    assert_eq!(drawn.render_sql(), report.render_sql());
                }
            }
        }
        assert!(repaired > 0, "{} never repeats", child.key.table);
    }
}

#[test]
fn a_reference_to_a_changed_key_finds_the_changed_value() {
    let tables = [
        keyed("users", &["id!"], &[]),
        drawing("profile", &["u!>users.id"]),
        drawing("badge", &["p!>profile.u", "friend?>badge.p"]),
        // A key of two columns that shares its first one with the parent it draws.
        {
            let mut staff = drawing("staff", &["t!>users.id", "name!:text", "boss:text"]);
            staff.composite_foreign_keys = vec![CompositeForeignKey {
                name: "staff_boss".into(),
                columns: vec!["t".into(), "boss".into()],
                parent_table: staff.key.clone(),
                parent_columns: vec!["t".into(), "name".into()],
            }];
            staff
        },
    ];
    for seed in 0..40 {
        let (report, findings) = generate_checked_fixtures(&tables, 30, seed);
        assert_eq!(findings, SeedFindings::default());
        assert_keys_hold(&tables, &report);
        let [users, profile, badge, _] = &report.tables[..] else {
            panic!("four tables");
        };
        let of = |table: &GeneratedTableData, at: usize| -> HashSet<String> {
            table.rows.iter().map(|row| row[at].clone()).collect()
        };
        assert_eq!(of(users, 0), of(profile, 0));
        assert_eq!(of(profile, 0), of(badge, 0));
        assert!(of(badge, 1).is_subset(&of(badge, 0)));
    }
}

/// `5.10` and `5.20` are one value in a column without decimals.
#[test]
fn numbers_that_postgresql_rounds_to_one_value_repeat() {
    let tables = [
        keyed("users", &["id!"], &[]),
        drawing("m", &["u!>users.id", "n!:numeric(1,0)"]),
    ];
    for seed in 0..40 {
        let report = generate_fixtures(&tables, 30, seed);
        let mut seen = HashSet::new();
        for row in &report.tables[1].rows {
            let number: f64 = row[1].parse().unwrap();
            assert!(seen.insert((row[0].clone(), number.round() as i64)));
        }
        assert_eq!(seen.len(), 30);
    }
}

#[test]
fn a_table_gets_the_rows_that_its_parents_allow_and_says_so() {
    let link = drawing("link", &["u!>users.id", "r!>roles.id"]);
    let next = drawing("next", &["l!>link.u"]);
    let tables = [keyed("users", &["id!"], &[]), link, next];
    let (report, findings) = generate_checked_fixtures(&tables, 4, 5);
    let rows: Vec<usize> = report.tables.iter().map(|table| table.rows.len()).collect();
    assert_eq!(rows, [4, 4, 4]);
    assert!(findings.notes.is_empty(), "{findings:?}");

    let (report, findings) = generate_checked_fixtures(&tables[1..], 4, 5);
    let rows: Vec<usize> = report.tables.iter().map(|table| table.rows.len()).collect();
    assert_eq!(rows, [1, 1]);
    assert_eq!(report.total_rows, 2);
    assert!(findings.refused.is_empty());
    assert_eq!(
        findings.notes,
        [
            "public.link gets 1 of 4 rows, because its primary key needs another combination of \
             parent rows in public.users, public.roles for each row (u, r); public.users is not \
             part of this run; public.roles is not part of this run",
            "public.next gets 1 of 4 rows, because its primary key needs another combination of \
             parent rows in public.link for each row (l)",
        ]
    );
}

/// Gives a table its unique keys, each with its columns apart by blanks.
fn unique(mut table: TableGenerator, keys: &[&str]) -> TableGenerator {
    let names = |key: &&str| key.split(' ').map(str::to_owned).collect();
    table.unique_keys = keys
        .iter()
        .map(|key| UniqueKey {
            columns: names(key),
            empty_repeats: false,
            only_where: Vec::new(),
        })
        .collect();
    table
}

fn repeats(table: &TableGenerator, rows: &[Vec<String>], key: &[&str]) -> bool {
    let places: Vec<usize> = key
        .iter()
        .map(|name| table.columns.iter().position(|c| c.name == *name).unwrap())
        .collect();
    let mut seen = HashSet::new();
    rows.iter()
        .map(|row| places.iter().map(|&at| &row[at]).collect::<Vec<_>>())
        .any(|key| key.iter().all(|value| *value != "NULL") && !seen.insert(key))
}

#[test]
fn unique_columns_of_every_type_do_not_repeat_and_keep_their_length() {
    let mut roles = keyed("role", &["id!", "kind:text"], &[]);
    roles.columns[1].strategy = SeedStrategy::EnumChoice {
        choices: ["a", "b", "c"].map(str::to_owned).to_vec(),
    };
    let tables = [
        keyed("currency", &["code!:character(3)"], &[]),
        unique(
            keyed(
                "usr",
                &[
                    "id!:uuid",
                    "email:character varying(20)",
                    "name:text",
                    "badge:integer",
                    "level:smallint",
                    "price:numeric(5,0)",
                ],
                &[],
            ),
            &["email", "name", "badge", "level", "price"],
        ),
        unique(
            drawing("member", &["id!", "u>usr.id", "c>currency.code"]),
            &["u c"],
        ),
        unique(drawing("one", &["id!", "u>usr.id", "slug:text"]), &["u"]),
        unique(roles, &["id kind"]),
    ];
    for seed in 0..20 {
        for rows in [1, 10, 300] {
            let (report, findings) = generate_checked_fixtures(&tables, rows, seed);
            assert_eq!(findings, SeedFindings::default());
            assert_keys_hold(&tables, &report);
            for (table, data) in tables.iter().zip(&report.tables) {
                assert_eq!(data.rows.len(), rows, "{}", data.key.table);
                assert!(!has_repeated_key(table, &data.rows), "{}", data.key.table);
                for key in &table.unique_keys {
                    let key: Vec<&str> = key.columns.iter().map(String::as_str).collect();
                    assert!(!repeats(table, &data.rows, &key), "{key:?} {:?}", data.rows);
                }
                for (at, column) in table.columns.iter().enumerate() {
                    let limit = text_limit(&column.data_type).unwrap_or(usize::MAX);
                    let fits = |row: &Vec<String>| bare_value(&row[at]).chars().count() <= limit;
                    assert!(data.rows.iter().all(fits), "{}", column.name);
                }
            }
            let (again, _) = generate_checked_fixtures(&tables, rows, seed);
            assert_eq!(again.render_sql(), report.render_sql());
        }
    }
}

#[test]
fn a_run_without_a_repeated_key_is_the_same_with_and_without_the_key() {
    let plain = [
        keyed("usr", &["id!", "email:text"], &[]),
        drawing("pair", &["id!", "a>usr.id", "b>usr.id"]),
        keyed("after", &["id!", "n:integer"], &[]),
    ];
    let with_keys = [
        unique(plain[0].clone(), &["email"]),
        unique(plain[1].clone(), &["a b"]),
        plain[2].clone(),
    ];
    let (mut same, mut changed) = (0, 0);
    for seed in 0..40 {
        let plain = generate_fixtures(&plain, 8, seed);
        let report = generate_fixtures(&with_keys, 8, seed);
        // The table after them never notices.
        assert_eq!(plain.tables[2].rows, report.tables[2].rows);
        if repeats(&with_keys[1], &plain.tables[1].rows, &["a", "b"]) {
            changed += 1;
            assert_ne!(plain.tables[1].rows, report.tables[1].rows);
        } else {
            same += 1;
            assert_eq!(plain.render_sql(), report.render_sql());
        }
    }
    assert!(same > 0 && changed > 0);
}

#[test]
fn a_unique_key_without_values_left_gives_fewer_rows_or_stays_empty() {
    let few = |name: &str, nullable: &str| {
        let status = format!("status{nullable}:boolean");
        unique(keyed(name, &["id!", &status], &[]), &["status"])
    };
    let (report, findings) = generate_checked_fixtures(&[few("must", ""), few("can", "?")], 5, 1);
    let rows: Vec<usize> = report.tables.iter().map(|table| table.rows.len()).collect();
    assert_eq!(rows, [2, 5]);
    assert_eq!(report.total_rows, 7);
    let empty = report.tables[1].rows.iter().filter(|row| row[1] == "NULL");
    assert_eq!(empty.count(), 3);
    assert_eq!(
        findings.notes,
        [
            "public.must gets 2 of 5 rows, because seed finds no other value for its unique \
             key (status)",
            "public.can leaves its unique key (status) empty in 3 rows, because seed finds no \
             other value for it",
        ]
    );

    // With NULLS NOT DISTINCT, one empty row is the most.
    let mut once = few("once", "?");
    once.unique_keys[0].empty_repeats = true;
    let (report, _) = generate_checked_fixtures(&[once], 5, 1);
    assert_eq!(report.tables[0].rows.len(), 2);
}

#[test]
fn a_unique_key_of_a_composite_foreign_key_takes_each_parent_once() {
    let tables = [
        keyed("usr", &["t!", "id!"], &[]),
        unique(
            keyed("profile", &["id!", "t", "u"], &[("t u", "usr", "t id")]),
            &["t u"],
        ),
    ];
    for seed in 0..20 {
        let (report, findings) = generate_checked_fixtures(&tables, 40, seed);
        assert_eq!(findings, SeedFindings::default());
        assert_keys_hold(&tables, &report);
        assert_eq!(report.tables[1].rows.len(), 40);
        assert!(!repeats(&tables[1], &report.tables[1].rows, &["t", "u"]));
    }
}

/// A column with fewer values than rows costs a constant time for each row. The time is
/// measured against the same table without the key, so a slow machine changes nothing.
#[test]
fn rows_past_the_last_value_of_a_key_cost_no_search() {
    let measure = |table: &TableGenerator, rows: usize| {
        let (report, _) = generate_checked_fixtures(std::slice::from_ref(table), rows, 42);
        let run = || {
            let start = std::time::Instant::now();
            let _ = generate_checked_fixtures(std::slice::from_ref(table), rows, 42);
            start.elapsed()
        };
        (report.tables[0].rows.len(), run().min(run()))
    };
    for (column, rows) in [
        ("city:text", 30_000),
        ("day:date", 1008),
        ("price:numeric(2,0)", 100),
    ] {
        let plain = keyed("plain", &["id!", column], &[]);
        let name = column.split(':').next().unwrap();
        let (_, without) = measure(&plain, 30_000);
        let (filled, with) = measure(&unique(plain, &[name]), 30_000);
        assert!(
            filled <= rows && filled * 100 >= rows * 95,
            "{column}: {filled}"
        );
        assert!(
            with < without * 40,
            "{column}: {with:?}, {without:?} without"
        );
    }
}

/// Each run finds the rows of all runs before it, and still gets its own.
#[test]
fn the_same_seed_fills_a_table_hundreds_of_times() {
    let table = unique(keyed("visit", &["id!:uuid", "day:date"], &[]), &["day"]);
    let mut known: [HashSet<Vec<String>>; 2] = Default::default();
    for run in 1..=240 {
        let mut beside = Beside::default();
        let rows = loop {
            let (mut report, _) = generate_beside(std::slice::from_ref(&table), 3, 42, &beside);
            let data = report.tables.remove(0);
            let mut is_new = false;
            for (lookup, known) in lookups(&table, &data).into_iter().zip(&known) {
                let held = (table.key.clone(), lookup.columns);
                let held = beside.held.entry(held).or_default();
                let keys = lookup.keys.into_iter().map(|(key, _)| key);
                for key in keys.filter(|key| known.contains(key)) {
                    is_new |= held.insert(key);
                }
            }
            if !is_new {
                break data;
            }
            beside.round += 1;
        };
        assert_eq!(rows.rows.len(), 3, "run {run}");
        for (lookup, known) in lookups(&table, &rows).into_iter().zip(&mut known) {
            for (key, _) in lookup.keys {
                assert!(known.insert(key), "run {run}");
            }
        }
    }
}
