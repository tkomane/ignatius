use super::*;

fn columns() -> Vec<UpdateColumn> {
    vec![
        UpdateColumn {
            name: "order_id".into(),
            primary_key: true,
        },
        UpdateColumn {
            name: "note".into(),
            primary_key: false,
        },
        UpdateColumn {
            name: "total".into(),
            primary_key: false,
        },
    ]
}

fn source(sql: &str, result_columns: &[&str], selected: usize) -> UpdateSource {
    parse_source(
        sql,
        &result_columns
            .iter()
            .map(|column| (*column).to_owned())
            .collect::<Vec<_>>(),
        selected,
    )
    .expect("source")
}

fn plan(replacement: &str) -> UpdatePlan {
    let result_columns = vec!["order_id".to_owned(), "note".to_owned()];
    let selected = source(
        "SELECT order_id, note FROM public.orders WHERE order_id = 1",
        &["order_id", "note"],
        1,
    );
    plan_update(
        &selected,
        "public",
        "orders",
        &result_columns,
        &[
            Cell::Text("1".into()),
            Cell::Text("prior-cell-value".into()),
        ],
        &columns(),
        replacement,
    )
    .expect("plan")
}

#[test]
fn parses_a_direct_schema_qualified_projection_and_alias() {
    let source = source(
        "SELECT o.order_id, o.note AS customer_note FROM public.orders o WHERE o.order_id = 1 ORDER BY o.order_id",
        &["order_id", "customer_note"],
        1,
    );
    assert_eq!(source.relation.schema.as_deref(), Some("public"));
    assert_eq!(source.relation.relation, "orders");
    assert_eq!(source.projected_columns, ["order_id", "note"]);
    assert_eq!(source.target_column, "note");
}

#[test]
fn star_uses_the_server_result_shape_and_bare_names_remain_unresolved() {
    let source = source("SELECT * FROM orders", &["order_id", "note"], 1);
    assert_eq!(source.relation.schema, None);
    assert_eq!(source.projected_columns, ["order_id", "note"]);
}

#[test]
fn comments_and_quoted_identifiers_do_not_change_the_source_shape() {
    let source = source(
        "/* read */ SELECT \"order_id\", \"note\" FROM \"public\".\"orders\"",
        &["order_id", "note"],
        0,
    );
    assert_eq!(source.relation.schema.as_deref(), Some("public"));
    assert_eq!(source.relation.relation, "orders");
    assert_eq!(source.target_column, "order_id");
}

#[test]
fn from_only_is_refused_without_breaking_a_quoted_only_relation() {
    for sql in [
        "SELECT id, note FROM ONLY orders",
        "SELECT id, note FROM ONLY public.orders",
        "SELECT id, note FROM ONLY orders AS o",
        "SELECT id, note FROM ONLY orders o",
        "SELECT id, note FROM ONLY (public.orders)",
    ] {
        assert_eq!(
            parse_source(sql, &["id".into(), "note".into()], 0),
            Err(UpdateRefusal::UnsupportedSource(
                "FROM ONLY is not editable through a result cell because an update can reach inherited rows"
            )),
            "{sql} must be refused as FROM ONLY"
        );
    }

    let quoted = source("SELECT id, note FROM \"only\"", &["id", "note"], 0);
    assert_eq!(quoted.relation.schema, None);
    assert_eq!(quoted.relation.relation, "only");

    for (sql, relation) in [
        ("SELECT id, note FROM onlys", "onlys"),
        ("SELECT id, note FROM only_t", "only_t"),
    ] {
        let accepted = source(sql, &["id", "note"], 0);
        assert_eq!(accepted.relation.relation, relation, "{sql} is not ONLY");
    }
}

#[test]
fn joins_expressions_ctes_and_set_operations_are_refused() {
    for sql in [
        "SELECT o.id, o.note FROM orders o JOIN notes n ON n.id = o.id",
        "SELECT id, lower(note) FROM orders",
        "WITH rows AS (SELECT id, note FROM orders) SELECT id, note FROM rows",
        "SELECT id, note FROM orders UNION SELECT id, note FROM archived_orders",
        "SELECT id, note FROM orders WHERE id = 1; DELETE FROM orders",
    ] {
        assert!(
            parse_source(sql, &["id".into(), "note".into()], 1).is_err(),
            "{sql} must be refused"
        );
    }
    assert!(
        parse_source(
            "SELECT id, note FROM orders;",
            &["id".into(), "note".into()],
            1
        )
        .is_ok()
    );
}

#[test]
fn duplicate_and_mismatched_result_columns_are_refused() {
    assert!(matches!(
        parse_source("SELECT id, id FROM orders", &["id".into(), "id".into()], 0),
        Err(UpdateRefusal::DuplicateColumn(_))
    ));
    assert_eq!(
        parse_source(
            "SELECT id, note FROM orders",
            &["id".into(), "renamed".into()],
            0
        ),
        Err(UpdateRefusal::ProjectionMismatch)
    );
}

#[test]
fn missing_and_null_primary_keys_are_refused() {
    let selected = source("SELECT note FROM orders", &["note"], 0);
    assert_eq!(
        plan_update(
            &selected,
            "public",
            "orders",
            &["note".into()],
            &[Cell::Text("old".into())],
            &columns(),
            "new",
        ),
        Err(UpdateRefusal::PrimaryKeyNotProjected("order_id".into()))
    );

    let source = source(
        "SELECT order_id, note FROM orders",
        &["order_id", "note"],
        1,
    );
    assert_eq!(
        plan_update(
            &source,
            "public",
            "orders",
            &["order_id".into(), "note".into()],
            &[Cell::Null, Cell::Text("old".into())],
            &columns(),
            "new",
        ),
        Err(UpdateRefusal::NullPrimaryKey("order_id".into()))
    );
}

#[test]
fn primary_key_cell_is_not_an_editable_target() {
    let source = source(
        "SELECT order_id, note FROM orders",
        &["order_id", "note"],
        0,
    );
    assert_eq!(
        plan_update(
            &source,
            "public",
            "orders",
            &["order_id".into(), "note".into()],
            &[
                Cell::Text("1".into()),
                Cell::Text("prior-cell-value".into())
            ],
            &columns(),
            "2",
        ),
        Err(UpdateRefusal::PrimaryKeyTarget("order_id".into()))
    );
}

#[test]
fn plan_quotes_identifiers_binds_literal_values_and_keeps_debug_safe() {
    let value = "new ' note \\\\ line\n ; --";
    let plan = plan(value);
    assert_eq!(
        plan.sql_template,
        format!(
            "UPDATE \"public\".\"orders\" SET \"note\" = :__ignatius_new_value WHERE \"order_id\" = :__ignatius_key_0 AND \"note\" IS NOT NULL AND pg_catalog.format('%s', \"note\") COLLATE pg_catalog.\"C\" OPERATOR(pg_catalog.=) :__ignatius_old_value AND EXISTS (SELECT 1 FROM pg_catalog.pg_class AS c WHERE c.oid = pg_catalog.to_regclass(:__ignatius_relation)::pg_catalog.oid AND {NO_INHERITANCE_CHILDREN_SQL})"
        )
    );
    assert!(plan.optimistic_guard);
    assert!(!plan.guarded);
    assert_eq!(
        plan.parameters.names(),
        &[
            "__ignatius_new_value",
            "__ignatius_key_0",
            "__ignatius_old_value",
            "__ignatius_relation",
        ]
    );
    let bound = plan.bound_sql().expect("bound SQL");
    assert!(bound.contains("new \\\' note"), "{bound}");
    assert!(bound.contains("\\\\ line\\n"), "{bound}");
    assert!(bound.contains("E'prior-cell-value'"), "{bound}");
    assert!(
        bound.contains("pg_catalog.to_regclass(E'\"public\".\"orders\"')::pg_catalog.oid"),
        "{bound}"
    );
    assert!(!plan.sql_template.contains("tableoid"));
    let debug = format!("{plan:?}");
    assert!(debug.contains("sql_template"));
    assert!(debug.contains("optimistic_guard"));
    assert!(!debug.contains("new ' note"));
    assert!(!debug.contains("prior-cell-value"));
}

#[test]
fn null_and_non_null_observed_cells_produce_optimistic_predicates_and_respect_limits() {
    let selected = source(
        "SELECT order_id, note FROM public.orders WHERE order_id = 1",
        &["order_id", "note"],
        1,
    );
    let null_plan = plan_update(
        &selected,
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[Cell::Text("1".into()), Cell::Null],
        &columns(),
        "filled",
    )
    .expect("null observed plan");
    assert_eq!(
        null_plan.sql_template,
        format!(
            "UPDATE \"public\".\"orders\" SET \"note\" = :__ignatius_new_value WHERE \"order_id\" = :__ignatius_key_0 AND \"note\" IS NULL AND EXISTS (SELECT 1 FROM pg_catalog.pg_class AS c WHERE c.oid = pg_catalog.to_regclass(:__ignatius_relation)::pg_catalog.oid AND {NO_INHERITANCE_CHILDREN_SQL})"
        )
    );
    assert_eq!(
        null_plan.parameters.names(),
        &[
            "__ignatius_new_value",
            "__ignatius_key_0",
            "__ignatius_relation",
        ]
    );
    assert!(null_plan.optimistic_guard);
    assert!(!null_plan.guarded);

    let secret_old = "super-secret-observed-cell";
    let secret_plan = plan_update(
        &selected,
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[Cell::Text("1".into()), Cell::Text(secret_old.into())],
        &columns(),
        "replacement-value",
    )
    .expect("non-null observed plan");
    assert!(!secret_plan.sql_template.contains(secret_old));
    assert!(!format!("{secret_plan:?}").contains(secret_old));
    assert!(
        secret_plan
            .bound_sql()
            .expect("bound sql")
            .contains(secret_old)
    );

    // Combined replacement + observed value exceeding 16 KiB after binding is refused.
    let half_limit = MAX_UPDATE_SQL_BYTES / 2 + 128;
    let combined_too_large = plan_update(
        &selected,
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[Cell::Text("1".into()), Cell::Text("a".repeat(half_limit))],
        &columns(),
        &"b".repeat(half_limit),
    )
    .expect_err("combined bound statement exceeds limit");
    assert!(matches!(combined_too_large, UpdateRefusal::TooLarge { .. }));

    // A NUL byte in the observed value is refused without disclosing the value.
    let nul_observed = plan_update(
        &selected,
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[Cell::Text("1".into()), Cell::Text("hidden\0old".into())],
        &columns(),
        "clean",
    )
    .expect_err("NUL in observed value");
    assert_eq!(nul_observed, UpdateRefusal::NulValue);
    assert!(!format!("{nul_observed:?}").contains("hidden"));
}

#[test]
fn empty_values_are_valid_but_nul_and_oversized_values_are_refused() {
    let empty = plan("");
    assert!(
        empty
            .bound_sql()
            .expect("empty literal")
            .contains("\"note\" = E''")
    );
    // The planner intentionally does not expose the value in the refusal.
    let refusal = plan_update(
        &source(
            "SELECT order_id, note FROM orders",
            &["order_id", "note"],
            1,
        ),
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[
            Cell::Text("1".into()),
            Cell::Text("prior-cell-value".into()),
        ],
        &columns(),
        "safe\0marker",
    )
    .expect_err("NUL");
    assert_eq!(refusal, UpdateRefusal::NulValue);
    assert!(!format!("{refusal:?}").contains("safe"));
    let refusal = plan_update(
        &source(
            "SELECT order_id, note FROM orders",
            &["order_id", "note"],
            1,
        ),
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[
            Cell::Text("1".into()),
            Cell::Text("prior-cell-value".into()),
        ],
        &columns(),
        &"x".repeat(MAX_UPDATE_SQL_BYTES),
    )
    .expect_err("bound");
    assert!(matches!(refusal, UpdateRefusal::TooLarge { .. }));
}

#[test]
fn insert_columns_follow_the_projection_not_the_result_labels() {
    let mapped = |sql: &str, labels: &[&str], positions: &[usize]| {
        let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
        map_insert_columns(sql, &labels, positions)
            .map(|target| target.map(|target| target.columns))
    };
    let names = |columns: &[&str]| {
        Ok(Some(
            columns.iter().map(|column| (*column).to_owned()).collect(),
        ))
    };

    for (sql, labels, expected) in [
        ("SELECT b AS a, a AS b FROM t", ["a", "b"], ["b", "a"]),
        (
            "SELECT DISTINCT x.one AS \"A\", two b FROM s.t AS x",
            ["A", "b"],
            ["one", "two"],
        ),
        (
            "SELECT DISTINCT ON (one) one, two FROM t",
            ["one", "two"],
            ["", "two"],
        ),
        (
            "SELECT public.t.b, public.t.a AS z FROM public.t",
            ["b", "z"],
            ["b", "a"],
        ),
        ("SELECT * FROM t", ["a", "b"], ["a", "b"]),
        ("SELECT t.* FROM t", ["a", "b"], ["a", "b"]),
        (
            "SELECT \"null\" AS a, \"user\" AS b FROM t",
            ["a", "b"],
            ["null", "user"],
        ),
    ] {
        // An empty expectation marks a position that must be refused.
        let positions: Vec<usize> = (0..2).filter(|&i| !expected[i].is_empty()).collect();
        let wanted: Vec<&str> = positions.iter().map(|&i| expected[i]).collect();
        assert_eq!(mapped(sql, &labels, &positions), names(&wanted), "{sql}");
    }

    for sql in [
        "SELECT a + 1 AS a, b FROM t",
        "SELECT true AS a, b FROM t",
        "SELECT CURRENT_TIMESTAMP AS a, b FROM t",
        "SELECT 1 AS a, b FROM t",
        "SELECT a::text AS a, b FROM t",
        "SELECT other.a AS a, b FROM t",
        "SELECT other.t.a, b FROM public.t",
        "SELECT *, b FROM t",
        "SELECT c FROM t",
        "SELECT z AS stale, b FROM t",
    ] {
        assert_eq!(
            mapped(sql, &["a", "b"], &[0, 1]),
            Err(InsertColumnRefusal::Unmapped("a".to_owned())),
            "{sql}"
        );
    }
    assert_eq!(
        mapped("SELECT a, a AS b FROM t", &["a", "b"], &[0, 1]),
        Err(InsertColumnRefusal::Repeated("a".to_owned()))
    );

    for sql in [
        "SELECT a, b FROM t JOIN u ON true",
        "SELECT a, b FROM t UNION SELECT c, d FROM u",
        "WITH c AS (SELECT 1) SELECT a, b FROM c",
        "SELECT 1 AS a, 2 AS b",
    ] {
        assert_eq!(mapped(sql, &["a", "b"], &[0, 1]), Ok(None), "{sql}");
    }
}

#[test]
fn insert_columns_refuse_rather_than_guess_past_an_unknown_expansion() {
    let labels =
        |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).to_owned()).collect() };
    // `(t).*` expands to an unknown number of columns, and the array's comma
    // makes the item count agree with the column count by accident.
    let repro = "SELECT (t).*, a AS b, ARRAY[1,2] FROM t";
    let result = labels(&["a", "b", "b", "array"]);
    for (position, label) in result.iter().enumerate() {
        assert_eq!(
            map_insert_columns(repro, &result, &[position]),
            Err(InsertColumnRefusal::Unmapped(label.clone())),
            "{position}"
        );
    }
    for (sql, names) in [
        ("SELECT (f(t)).* FROM t", &["a"][..]),
        ("SELECT (t).* FROM t", &["a", "b"]),
        ("SELECT (t).*, a FROM t", &["a", "b", "a"]),
        ("SELECT other.* FROM t", &["a"]),
        ("SELECT a, (t).* FROM t", &["a", "b"]),
    ] {
        let names = labels(names);
        assert_eq!(
            map_insert_columns(sql, &names, &[0]),
            Err(InsertColumnRefusal::Unmapped("a".to_owned())),
            "{sql}"
        );
    }
    // The source relation's own star, however it is qualified, is not unknown.
    for sql in ["SELECT public.t.* FROM public.t", "SELECT x.* FROM t AS x"] {
        let names = labels(&["a", "b"]);
        let mapped = map_insert_columns(sql, &names, &[0, 1])
            .expect("star columns map")
            .expect("one relation");
        assert_eq!(mapped.columns, ["a", "b"], "{sql}");
    }
    // A comma inside brackets is not an item boundary.
    let names = labels(&["a", "array", "c"]);
    let mapped = map_insert_columns("SELECT a, ARRAY[1,2], c FROM t", &names, &[0, 2])
        .expect("plain columns map")
        .expect("one relation");
    assert_eq!(mapped.columns, ["a", "c"]);
}

#[test]
fn insert_columns_name_the_relation_that_is_really_read() {
    for sql in [
        "SELECT a, name'\\' FROM real_t WHERE n = ' FROM decoy'",
        "SELECT a, name'\\' AS tag FROM real_t WHERE n = ' FROM decoy'",
        "SELECT a, ARRAY[x IS DISTINCT FROM y] FROM real_t",
    ] {
        let names = vec!["a".to_owned(), "tag".to_owned()];
        let mapped = map_insert_columns(sql, &names, &[0])
            .expect("the first column maps")
            .expect("one relation");
        assert_eq!(mapped.relation.relation, "real_t", "{sql}");
        assert_eq!(mapped.columns, ["a"], "{sql}");
    }
    // With standard_conforming_strings off these read `FROM decoy`, so no
    // relation is named for them.
    for sql in [
        "SELECT a, name'\\' FROM real_t -- ' FROM decoy",
        "SELECT a, name'\\' AS tag FROM real_t WHERE n = ' FROM decoy --'",
    ] {
        let names = vec!["a".to_owned(), "tag".to_owned()];
        assert_eq!(map_insert_columns(sql, &names, &[0]), Ok(None), "{sql}");
    }
}

#[test]
fn insert_columns_read_a_relation_after_a_comment_ended_by_a_carriage_return() {
    let names = vec!["a".to_owned()];
    let mapped = map_insert_columns("SELECT a -- c\rFROM real_t", &names, &[0])
        .expect("maps")
        .expect("one relation");
    assert_eq!(mapped.relation.relation, "real_t");
}

#[test]
fn a_source_that_reads_differently_with_the_setting_off_is_not_mapped() {
    let names = ["id".to_owned(), "name".to_owned()];
    let hidden = r"SELECT id, name FROM t WHERE note = '\'' --'";
    assert_eq!(map_insert_columns(hidden, &names, &[0, 1]), Ok(None));
    assert!(!may_update_source(hidden));
    assert!(matches!(
        parse_source(hidden, &names, 0),
        Err(UpdateRefusal::UnsupportedSource(_))
    ));
    // Neither a Windows path nor a client-built literal is in the way.
    for portable in [
        r"SELECT id, name FROM t WHERE note = 'C:\'",
        r"SELECT id, name FROM t WHERE note = E'x\\''; DELETE FROM t; --'",
    ] {
        assert!(
            matches!(map_insert_columns(portable, &names, &[0, 1]), Ok(Some(_))),
            "{portable}"
        );
        assert!(may_update_source(portable), "{portable}");
    }
}

#[test]
fn a_keyword_used_as_a_name_is_read_as_that_name() {
    // PostgreSQL takes any keyword after a dot, and after `AS` in a select list.
    for (sql, labels, relation, columns) in [
        (
            "SELECT a AS group, b FROM t",
            ["group", "b"],
            "t",
            ["a", "b"],
        ),
        ("SELECT a AS from, b FROM t", ["from", "b"], "t", ["a", "b"]),
        ("SELECT b, a AS from FROM t", ["b", "from"], "t", ["b", "a"]),
        (
            "SELECT a AS UNION, b FROM t",
            ["union", "b"],
            "t",
            ["a", "b"],
        ),
        ("SELECT a AS as, b FROM t", ["as", "b"], "t", ["a", "b"]),
        (
            "SELECT o.from, o.group FROM s.t AS o",
            ["from", "group"],
            "t",
            ["from", "group"],
        ),
        ("SELECT * FROM s.order", ["a", "b"], "order", ["a", "b"]),
        (
            "SELECT o.a, o.b FROM s.Union o WHERE o.a > 0",
            ["a", "b"],
            "union",
            ["a", "b"],
        ),
    ] {
        let labels = labels.map(str::to_owned);
        let mapped = map_insert_columns(sql, &labels, &[0, 1])
            .unwrap_or_else(|refusal| panic!("{sql}: {refusal}"))
            .unwrap_or_else(|| panic!("{sql}: no relation"));
        assert_eq!(mapped.relation.relation, relation, "{sql}");
        assert_eq!(mapped.columns, columns, "{sql}");

        let edited = parse_source(sql, &labels, 0).unwrap_or_else(|e| panic!("{sql}: {e}"));
        assert_eq!(edited.relation.relation, relation, "{sql}");
        assert_eq!(edited.target_column, columns[0], "{sql}");
    }

    // The cell editor does not take a schema-qualified column, whatever its name.
    let labels = ["id".to_owned(), "limit".to_owned()];
    let mapped = map_insert_columns(
        "SELECT s.order.id, s.order.limit FROM s.order",
        &labels,
        &[0, 1],
    )
    .expect("maps")
    .expect("one relation");
    assert_eq!(mapped.relation.relation, "order");
    assert_eq!(mapped.columns, labels);

    // `1.` ends at its dot, so what follows is not a name.
    let labels = ["a".to_owned(), "n".to_owned()];
    let mapped = map_insert_columns("SELECT a, 1.FROM t", &labels, &[0])
        .expect("maps")
        .expect("one relation");
    assert_eq!(mapped.relation.relation, "t");

    // The same words are still clauses everywhere else.
    let labels = ["a".to_owned(), "b".to_owned()];
    for sql in [
        "SELECT a, b FROM t UNION SELECT a, b FROM u",
        "SELECT a, b FROM t AS x JOIN u ON true",
        "SELECT a, b FROM t LEFT JOIN u ON true",
        "SELECT a, b FROM t, u",
    ] {
        assert_eq!(map_insert_columns(sql, &labels, &[0, 1]), Ok(None), "{sql}");
        assert!(parse_source(sql, &labels, 0).is_err(), "{sql}");
    }
}

#[test]
fn unterminated_quotes_and_comments_are_refused_without_panicking() {
    let labels = ["id".to_owned()];
    for sql in [
        "SELECT \"",
        "SELECT \"é",
        "SELECT id FROM \"orders",
        "SELECT id FROM orders WHERE note = '",
        "SELECT id FROM orders WHERE note = 'é",
        r"SELECT id FROM orders WHERE note = E'a\'",
        "SELECT id FROM orders WHERE note = $$open",
        "SELECT id FROM orders WHERE note = $tag$open",
        "SELECT id FROM orders /* unclosed",
        "SELECT id FROM orders /* outer /* inner */",
    ] {
        assert!(!may_update_source(sql), "{sql}");
        assert!(
            matches!(
                parse_source(sql, &labels, 0),
                Err(UpdateRefusal::UnsupportedSource(_))
            ),
            "{sql}"
        );
        assert_eq!(map_insert_columns(sql, &labels, &[0]), Ok(None), "{sql}");
    }

    assert!(may_update_source(
        "SELECT id FROM orders -- trailing comment"
    ));
    let unicode_ident = source("SELECT \"é\" FROM \"public\".\"orders\"", &["é"], 0);
    assert_eq!(unicode_ident.relation.schema.as_deref(), Some("public"));
    assert_eq!(unicode_ident.relation.relation, "orders");
    assert_eq!(unicode_ident.target_column, "é");
}

#[test]
fn qa_update_lexer_handles_escaped_quotes_unicode_idents_and_multibyte_dollar_tags() {
    let labels = ["id".to_owned()];
    for unclosed in [
        "SELECT \"\"\"",
        "SELECT U&\"é",
        "SELECT id FROM orders WHERE note = $café$open",
        "SELECT id FROM orders WHERE note = 'a' || 'b",
        "SELECT id FROM orders WHERE note = U&'é",
    ] {
        assert!(!may_update_source(unclosed), "{unclosed}");
        assert!(
            matches!(
                parse_source(unclosed, &labels, 0),
                Err(UpdateRefusal::UnsupportedSource(_))
            ),
            "{unclosed}"
        );
    }

    for valid in [
        "SELECT id FROM orders WHERE note = E'a\\\\'",
        "SELECT id FROM orders WHERE note = '\\'",
        "SELECT id FROM orders WHERE note = '*/' -- /* unclosed in line comment",
        "SELECT id FROM orders WHERE note = $café$closed$café$",
    ] {
        assert!(may_update_source(valid), "{valid}");
        assert!(parse_source(valid, &labels, 0).is_ok(), "{valid}");
    }
}

#[test]
fn plain_and_guarded_updates_share_target_inheritance_predicate_and_quote_relation_param() {
    let selected = source("SELECT order_id, note FROM t", &["order_id", "note"], 1);
    let schema = "My.Schema's";
    let relation = "Order\"Items\\1";
    let plain = plan_update(
        &selected,
        schema,
        relation,
        &["order_id".into(), "note".into()],
        &[Cell::Text("1".into()), Cell::Text("old".into())],
        &columns(),
        "new",
    )
    .expect("plain plan");
    assert!(plain.sql_template.contains(NO_INHERITANCE_CHILDREN_SQL));
    assert!(
        plain
            .sql_template
            .contains("pg_catalog.to_regclass(:__ignatius_relation)::pg_catalog.oid")
    );
    assert!(!plain.sql_template.contains("tableoid"));
    let expected_target = format!(
        "{}.{}",
        quote_identifier(schema),
        quote_identifier(relation)
    );
    let bound = plain.bound_sql().expect("bound SQL");
    let escaped_target = expected_target.replace('\\', "\\\\").replace('\'', "\\'");
    assert!(
        bound.contains(&format!(
            "pg_catalog.to_regclass(E'{escaped_target}')::pg_catalog.oid"
        )),
        "{bound}"
    );

    let guarded = plan_guarded_update(
        &selected,
        schema,
        relation,
        &["order_id".into(), "note".into()],
        &[Cell::Text("1".into()), Cell::Text("{\"a\":1}".into())],
        &columns(),
        GuardedValue {
            text: "{\"a\":2}",
            origin: crate::structured::Origin {
                table: 42,
                attribute: 2,
                type_oid: 3802,
                typmod: -1,
            },
            kind: crate::structured::Kind::Jsonb,
        },
    )
    .expect("guarded plan");
    assert!(guarded.sql_template.contains(NO_INHERITANCE_CHILDREN_SQL));
    assert!(
        guarded
            .sql_template
            .contains("pg_catalog.to_regclass(:__ignatius_relation)::pg_catalog.oid")
    );
}
