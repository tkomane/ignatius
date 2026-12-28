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
