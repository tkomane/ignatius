use super::*;

fn catalog() -> CompletionCatalog {
    CompletionCatalog {
        objects: vec![
            CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: "orders".into(),
                readable: true,
                detail: None,
            },
            CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: "order_items".into(),
                readable: true,
                detail: None,
            },
            CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "sales".into(),
                name: "orders".into(),
                readable: false,
                detail: None,
            },
            CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: "we\"ird name".into(),
                readable: true,
                detail: None,
            },
        ],
        relations: vec![CatalogRelation {
            schema: "public".into(),
            name: "orders".into(),
            columns: vec![
                CatalogColumn {
                    name: "order_id".into(),
                    data_type: "bigint".into(),
                },
                CatalogColumn {
                    name: "Total Value".into(),
                    data_type: "numeric(12,2)".into(),
                },
            ],
        }],
        ..CompletionCatalog::default()
    }
}

#[test]
fn relation_completion_is_prefix_ordered_and_bounded() {
    let sql = "SELECT * FROM ord";
    let result = complete(sql, sql.len(), Some(&catalog()));
    assert_eq!(result.scope, CompletionScope::Relations);
    assert_eq!(result.prefix, "ord");
    assert_eq!(result.candidates[0].label, "order_items");
    assert_eq!(result.candidates[1].label, "orders");
    assert_eq!(result.candidates[1].insert_text, r#""public"."orders""#);
    assert_eq!(result.candidates[2].insert_text, r#""sales"."orders""#);
    assert!(result.candidates[0].kind != CandidateKind::Keyword);
    assert_eq!(
        result
            .candidates
            .last()
            .map(|candidate| candidate.label.as_str()),
        Some("ORDER")
    );
}

#[test]
fn completion_mid_token_matches_the_prefix_and_replaces_the_whole_token() {
    let catalog = catalog();
    for (sql, before_caret, token, label, expected) in [
        (
            "SELECT * FROM order LIMIT 1",
            "SELECT * FROM ord",
            "order",
            "orders",
            r#"SELECT * FROM "public"."orders" LIMIT 1"#,
        ),
        (
            "SELECT * FROM ord$archive LIMIT 1",
            "SELECT * FROM ord",
            "ord$archive",
            "orders",
            r#"SELECT * FROM "public"."orders" LIMIT 1"#,
        ),
        (
            r#"SELECT * FROM public."we""ïrd old" LIMIT 1"#,
            r#"SELECT * FROM public."we"#,
            r#""we""ïrd old""#,
            "we\"ird name",
            r#"SELECT * FROM public."we""ird name" LIMIT 1"#,
        ),
        (
            r#"SELECT * FROM public."we""ïrd old" LIMIT 1"#,
            r#"SELECT * FROM public."we"""#,
            r#""we""ïrd old""#,
            "we\"ird name",
            r#"SELECT * FROM public."we""ird name" LIMIT 1"#,
        ),
    ] {
        let result = complete(sql, before_caret.len(), Some(&catalog));
        assert_eq!(&sql[result.replacement.clone()], token);
        let candidate = result
            .candidates
            .iter()
            .find(|candidate| {
                candidate.label == label && candidate.schema.as_deref() == Some("public")
            })
            .unwrap_or_else(|| panic!("missing matching candidate in {result:?} for {sql}"));
        let mut updated = sql.to_owned();
        assert!(replace_range(
            &mut updated,
            result.replacement,
            &candidate.insert_text
        ));
        assert_eq!(updated, expected);
    }
}

#[test]
fn alias_completion_offers_only_the_alias_relation_columns() {
    let mut catalog = catalog();
    catalog.objects.retain(|object| object.schema == "public");
    let sql = "SELECT * FROM orders o WHERE o.";
    let result = complete(sql, sql.len(), Some(&catalog));
    assert_eq!(result.scope, CompletionScope::QualifiedColumns("o".into()));
    assert_eq!(
        result
            .candidates
            .iter()
            .map(|candidate| candidate.label.as_str())
            .collect::<Vec<_>>(),
        vec!["order_id", "Total Value"]
    );
    assert_eq!(result.candidates[1].insert_text, "\"Total Value\"");
}

#[test]
fn schema_completion_restricts_objects_to_that_schema() {
    let sql = "SELECT * FROM public.or";
    let result = complete(sql, sql.len(), Some(&catalog()));
    assert_eq!(result.scope, CompletionScope::Schema("public".into()));
    assert!(
        result
            .candidates
            .iter()
            .all(|candidate| candidate.schema.as_deref() == Some("public"))
    );
}

#[test]
fn schema_completion_respects_postgresql_identifier_case_and_quotes_each_component() {
    let mut catalog = catalog();
    catalog.objects.extend([
        CatalogObject {
            kind: CatalogObjectKind::Table,
            schema: "Sales".into(),
            name: "orders".into(),
            readable: true,
            detail: None,
        },
        CatalogObject {
            kind: CatalogObjectKind::Table,
            schema: "Ops\"west".into(),
            name: "table name".into(),
            readable: true,
            detail: None,
        },
    ]);
    for (sql, schema) in [
        ("SELECT * FROM SALES.or", "sales"),
        (r#"SELECT * FROM "Sales".or"#, "Sales"),
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        let [candidate] = result.candidates.as_slice() else {
            panic!("expected one object for {sql}: {result:?}");
        };
        assert_eq!(candidate.schema.as_deref(), Some(schema));
        assert_eq!(candidate.insert_text, r#""orders""#);
    }

    let sql = r#"SELECT * FROM "table na"#;
    let result = complete(sql, sql.len(), Some(&catalog));
    assert_eq!(
        result.candidates[0].insert_text,
        r#""Ops""west"."table name""#
    );
}

#[test]
fn comments_around_a_schema_dot_keep_the_existing_qualifier() {
    let catalog = catalog();
    for sql in [
        "SELECT * FROM public. /* report source */ ord",
        "SELECT * FROM public /* report source */ .ord",
        "SELECT * FROM public /* schema */ . -- table follows\n ord",
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        assert_eq!(result.scope, CompletionScope::Schema("public".into()));
        let selected = result
            .candidates
            .iter()
            .find(|candidate| candidate.label == "orders")
            .expect("orders in the explicit schema");
        assert_eq!(selected.insert_text, r#""orders""#);
        let mut updated = sql.to_owned();
        assert!(replace_range(
            &mut updated,
            result.replacement,
            &selected.insert_text
        ));
        assert_eq!(
            updated,
            format!("{}\"orders\"", sql.strip_suffix("ord").unwrap())
        );
    }
}

#[test]
fn quoted_relations_containing_a_dollar_keep_exact_column_lookup() {
    let mut catalog = catalog();
    for (name, column) in [
        ("Orders$archive", "upper_only"),
        ("orders$archive", "lower_only"),
    ] {
        catalog.relations.push(CatalogRelation {
            schema: "public".into(),
            name: name.into(),
            columns: vec![CatalogColumn {
                name: column.into(),
                data_type: "integer".into(),
            }],
        });
    }
    let sql = r#"SELECT * FROM public."orders$archive" o WHERE o."#;
    let result = complete(sql, sql.len(), Some(&catalog));
    let [column] = result.candidates.as_slice() else {
        panic!("expected the aliased relation's column: {result:?}");
    };
    assert_eq!(column.label, "lower_only");
}

#[test]
fn explicit_column_binding_obeys_case_in_every_part_of_the_relation() {
    let catalog = CompletionCatalog {
        objects: Vec::new(),
        relations: [
            ("Sales", "Orders", "bound_quoted_both"),
            ("Sales", "orders", "bound_quoted_schema"),
            ("sales", "Orders", "bound_quoted_table"),
            ("sales", "orders", "bound_bare_both"),
        ]
        .into_iter()
        .map(|(schema, name, column)| CatalogRelation {
            schema: schema.into(),
            name: name.into(),
            columns: vec![CatalogColumn {
                name: column.into(),
                data_type: "integer".into(),
            }],
        })
        .collect(),
        ..CompletionCatalog::default()
    };

    for (reference, expected) in [
        (r#""Sales"."Orders""#, "bound_quoted_both"),
        (r#""Sales".ORDERS"#, "bound_quoted_schema"),
        (r#"sales."Orders""#, "bound_quoted_table"),
        ("SALES.ORDERS", "bound_bare_both"),
        (
            r#""sales" /* schema */ . /* relation */ "orders""#,
            "bound_bare_both",
        ),
    ] {
        for expression in ["Q.bound", "bound"] {
            let sql = format!(
                "SELECT * FROM /* source */ {reference} AS /* alias */ q WHERE {expression}"
            );
            let result = complete(&sql, sql.len(), Some(&catalog));
            let [column] = result.candidates.as_slice() else {
                panic!("{sql}: {result:?}");
            };
            assert_eq!(column.kind, CandidateKind::Column, "{sql}");
            assert_eq!(column.label, expected, "{sql}");
        }
    }

    let sql =
        r#"SELECT * FROM "Sales".orders JOIN sales.orders ON TRUE WHERE "Sales".orders.bound"#;
    let result = complete(sql, sql.len(), Some(&catalog));
    let [column] = result.candidates.as_slice() else {
        panic!("expected the explicitly named relation in the join: {result:?}");
    };
    assert_eq!(column.label, "bound_quoted_schema");

    let sql = r#"SELECT * FROM "Sales".orders JOIN sales.orders ON TRUE WHERE orders.bound"#;
    let result = complete(sql, sql.len(), Some(&catalog));
    assert_eq!(
        result.scope,
        CompletionScope::AmbiguousRelation("orders".into())
    );
    assert!(result.candidates.is_empty());

    let sql = r#"SELECT * FROM "Sales".orders AS chosen WHERE "Sales".orders.bound"#;
    assert!(
        complete(sql, sql.len(), Some(&catalog))
            .candidates
            .is_empty()
    );
}

#[test]
fn duplicate_bare_names_show_a_hint_without_leaking_another_tables_columns() {
    let catalog = catalog();
    for (sql, expects_keyword) in [
        ("SELECT * FROM orders o WHERE o.", false),
        ("SELECT * FROM orders WHERE or", true),
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        assert_eq!(
            result.scope,
            CompletionScope::AmbiguousRelation("orders".into())
        );
        assert_eq!(result.scope.label(), "qualify orders with its schema");
        assert!(
            !result
                .candidates
                .iter()
                .any(|choice| choice.kind == CandidateKind::Column)
        );
        assert_eq!(
            result.candidates.iter().any(|choice| choice.label == "OR"),
            expects_keyword
        );
    }
}

#[test]
fn cte_names_shadow_bare_relations_and_use_the_names_postgresql_sees() {
    let mut catalog = catalog();
    catalog.objects.retain(|object| object.schema == "public");
    for definition in [
        "WITH Orders AS (SELECT 1 AS cte_value)",
        "WITH Orders ( /* column */ cte_value) AS (SELECT 1)",
    ] {
        for expression in ["o.order_", "order_"] {
            let sql = format!("{definition} SELECT * FROM orders o WHERE {expression}");
            assert!(
                complete(&sql, sql.len(), Some(&catalog))
                    .candidates
                    .iter()
                    .all(|choice| choice.kind != CandidateKind::Column),
                "{sql}"
            );
        }
        let sql = format!("{definition} SELECT * FROM public.orders o WHERE o.order_");
        let result = complete(&sql, sql.len(), Some(&catalog));
        assert_eq!(result.candidates[0].label, "order_id", "{sql}");

        let sql = format!("{definition} SELECT * FROM ord");
        let result = complete(&sql, sql.len(), Some(&catalog));
        let candidate = result
            .candidates
            .iter()
            .find(|choice| choice.kind == CandidateKind::Cte);
        assert_eq!(
            candidate.map(|choice| choice.insert_text.as_str()),
            Some("\"orders\"")
        );
    }
}

#[test]
fn a_cte_cannot_shadow_a_relation_outside_its_scope() {
    let mut catalog = catalog();
    catalog.objects.retain(|object| object.schema == "public");
    for sql in [
        "WITH orders AS (SELECT * FROM orders o WHERE o.order_",
        "SELECT * FROM orders o JOIN \
         (WITH orders AS (SELECT 1 AS private_column) SELECT * FROM orders) inner_cte \
         ON TRUE WHERE o.order_",
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        let [column] = result.candidates.as_slice() else {
            panic!("{sql}: {result:?}");
        };
        assert_eq!(column.label, "order_id", "{sql}");
    }
}

#[test]
fn a_relation_alias_shadows_a_schema_in_expressions() {
    let catalog = catalog();
    for (sql, qualifier) in [
        (
            "SELECT * FROM public.orders AS sales WHERE sales.To",
            "sales",
        ),
        (
            "SELECT * FROM public.orders AS sales WHERE coalesce(NULL, sales.To",
            "sales",
        ),
        (
            "SELECT * FROM public.orders AS sales JOIN public.orders o ON ARRAY[NULL, sales.To",
            "sales",
        ),
        (
            "SELECT * FROM public.orders AS SALES WHERE sales.To",
            "sales",
        ),
        (
            "SELECT * FROM public.orders AS sales WHERE SALES.To",
            "SALES",
        ),
        (
            r#"SELECT * FROM public.orders AS SALES WHERE "sales".To"#,
            "sales",
        ),
        (
            r#"SELECT * FROM public.orders AS "Sales" WHERE "Sales".To"#,
            "Sales",
        ),
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        assert_eq!(
            result.scope,
            CompletionScope::QualifiedColumns(qualifier.into()),
            "{sql}"
        );
        assert_eq!(&sql[result.replacement], "To", "{sql}");
        assert_eq!(result.total_count, 2, "{sql}");
        assert_eq!(result.matching_count, 1, "{sql}");
        let [column] = result.candidates.as_slice() else {
            panic!("expected the aliased column: {sql}");
        };
        assert_eq!(column.label, "Total Value");
        assert_eq!(column.insert_text, "\"Total Value\"");
        assert_eq!(column.kind, CandidateKind::Column);
        assert_eq!(column.schema.as_deref(), Some("public"));
        assert_eq!(column.source.as_deref(), Some(qualifier));
        assert_eq!(column.detail.as_deref(), Some("numeric(12,2)"));
    }
}

#[test]
fn known_aliases_without_catalogue_columns_keep_empty_column_scope() {
    let catalog = catalog();
    for sql in [
        "SELECT * FROM public.unlisted AS sales WHERE sales.",
        "SELECT * FROM (/* scoped */ SELECT 1 AS unrelated) AS sales WHERE sales.",
        "WITH orders AS (SELECT 1 AS unrelated) SELECT * FROM orders AS sales WHERE sales.",
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        assert_eq!(
            result.scope,
            CompletionScope::QualifiedColumns("sales".into()),
            "{sql}"
        );
        assert_eq!(result.matching_count, 0, "{sql}");
        assert!(result.candidates.is_empty(), "{sql}");
    }
}

#[test]
fn a_schema_remains_available_where_no_matching_relation_is_visible() {
    let catalog = catalog();
    for sql in [
        "SELECT sales.or",
        "SELECT * FROM public.sales AS o WHERE sales.or",
        "SELECT (SELECT 1 FROM public.orders AS sales) WHERE sales.or",
        "SELECT (/* scoped */ SELECT 1 FROM public.orders AS sales) WHERE sales.or",
        "SELECT (-- scoped\nWITH inner_cte AS (SELECT 1) SELECT 1 FROM public.orders AS sales) WHERE sales.or",
        r#"SELECT * FROM public.orders AS "Sales" WHERE sales.or"#,
        r#"SELECT * FROM public."Sales" WHERE sales.or"#,
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        assert_eq!(
            result.scope,
            CompletionScope::Schema("sales".into()),
            "{sql}"
        );
        let [object] = result.candidates.as_slice() else {
            panic!("expected one schema object: {sql}");
        };
        assert_eq!(object.label, "orders");
        assert_eq!(object.kind, CandidateKind::Object(CatalogObjectKind::Table));
    }
}

#[test]
fn a_schema_wins_in_qualified_relation_name_slots() {
    let catalog = catalog();
    for sql in [
        "SELECT * FROM sales.or",
        "SELECT * FROM public.orders AS sales JOIN sales.or",
        "SELECT * FROM public.orders AS sales JOIN LATERAL /* source */ sales.or",
        "SELECT * FROM public.orders AS sales JOIN ONLY (sales.or",
        "SELECT * FROM public.orders AS sales, sales.or",
        "SELECT * FROM public.orders AS sales JOIN public.orders o ON (TRUE), sales.or",
    ] {
        let result = complete(sql, sql.len(), Some(&catalog));
        assert_eq!(
            result.scope,
            CompletionScope::Schema("sales".into()),
            "{sql}"
        );
        assert_eq!(&sql[result.replacement], "or", "{sql}");
        let [object] = result.candidates.as_slice() else {
            panic!("expected one schema object: {sql}");
        };
        assert_eq!(object.label, "orders");
        assert_eq!(object.kind, CandidateKind::Object(CatalogObjectKind::Table));
    }
}

#[test]
fn strings_and_comments_are_hard_boundaries() {
    let string = "SELECT 'ord";
    let comment = "SELECT 1 -- ord";
    let block = "SELECT /* ord";
    assert!(
        complete(string, string.len(), Some(&catalog()))
            .candidates
            .is_empty()
    );
    assert!(
        complete(comment, comment.len(), Some(&catalog()))
            .candidates
            .is_empty()
    );
    assert!(
        complete(block, block.len(), Some(&catalog()))
            .candidates
            .is_empty()
    );
}

#[test]
fn ctes_are_offered_even_when_the_catalogue_has_no_cte_row() {
    let sql = "WITH recent_orders AS (SELECT 1) SELECT * FROM rec";
    let result = complete(sql, sql.len(), Some(&catalog()));
    assert!(result.candidates.iter().any(|candidate| {
        candidate.label == "recent_orders" && candidate.kind == CandidateKind::Cte
    }));
}

#[test]
fn hostile_names_are_quoted_for_acceptance() {
    let sql = "SELECT * FROM public.we";
    let result = complete(sql, sql.len(), Some(&catalog()));
    let candidate = result
        .candidates
        .iter()
        .find(|candidate| candidate.label == "we\"ird name")
        .expect("hostile name should be offered");
    assert_eq!(candidate.insert_text, "\"we\"\"ird name\"");
}

#[test]
fn no_catalogue_still_offers_keywords_without_claiming_objects() {
    let result = complete("SEL", 3, None);
    assert_eq!(result.scope, CompletionScope::Mixed);
    assert!(
        result
            .candidates
            .iter()
            .any(|candidate| candidate.label == "SELECT")
    );
    assert_eq!(result.total_count, highlight::KEYWORDS.len());
}

#[test]
fn a_prefix_longer_than_the_visible_limit_reports_the_true_match_count() {
    let mut catalog = catalog();
    for index in 0..20 {
        catalog.objects.push(CatalogObject {
            kind: CatalogObjectKind::Table,
            schema: "public".into(),
            name: format!("thing_{index:02}"),
            readable: true,
            detail: None,
        });
    }
    let sql = "SELECT * FROM thing_";
    let result = complete(sql, sql.len(), Some(&catalog));
    assert_eq!(result.matching_count, 20);
    assert_eq!(result.candidates.len(), MAX_VISIBLE_CANDIDATES);
}

#[test]
fn an_incomplete_previous_statement_does_not_make_completion_panic() {
    let sql = "SELECT ( FROM orders; SELECT * FROM ord";
    let result = complete(sql, sql.len(), Some(&catalog()));
    assert_eq!(result.scope, CompletionScope::Relations);
    assert!(
        result
            .candidates
            .iter()
            .any(|candidate| candidate.label == "orders")
    );
}

#[test]
fn context_ranges_are_utf8_boundaries() {
    let sql = "SELECT café";
    let result = complete(sql, sql.len(), None);
    assert!(sql.is_char_boundary(result.replacement.start));
    assert!(sql.is_char_boundary(result.replacement.end));
    assert_eq!(result.prefix, "café");
}

fn join_catalog() -> CompletionCatalog {
    let relations = [
        (
            "app",
            "items",
            [
                ("left_marker", "text"),
                ("shared_id", "bigint"),
                ("shared_tag", "text"),
            ],
        ),
        (
            "archive",
            "items",
            [
                ("right_marker", "text"),
                ("shared_id", "bigint"),
                ("shared_tag", "text"),
            ],
        ),
        (
            "app",
            "extra",
            [
                ("shared_id", "bigint"),
                ("extra_flag", "boolean"),
                ("shared_other", "text"),
            ],
        ),
    ]
    .map(|(schema, name, columns)| CatalogRelation {
        schema: schema.into(),
        name: name.into(),
        columns: columns
            .into_iter()
            .map(|(name, data_type)| CatalogColumn {
                name: name.into(),
                data_type: data_type.into(),
            })
            .collect(),
    });
    CompletionCatalog {
        objects: relations
            .iter()
            .map(|relation| CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: relation.schema.clone(),
                name: relation.name.clone(),
                readable: true,
                detail: None,
            })
            .collect(),
        relations: relations.to_vec(),
        ..CompletionCatalog::default()
    }
}

fn complete_join(sql: &str) -> CompletionResult {
    let (before, after) = sql.split_once('¦').expect("caret marker");
    complete(
        &format!("{before}{after}"),
        before.len(),
        Some(&join_catalog()),
    )
}

fn inserted_columns(result: &CompletionResult) -> Vec<&str> {
    result
        .candidates
        .iter()
        .filter(|candidate| candidate.kind == CandidateKind::Column)
        .map(|candidate| candidate.insert_text.as_str())
        .collect()
}

#[test]
fn join_completion_qualifies_duplicate_names_in_the_select_condition_and_filter() {
    for sql in [
        r#"SELECT shared_i¦d FROM app.items AS l JOIN archive.items AS "R.part""a" ON true"#,
        r#"SELECT * FROM app.items AS l JOIN archive.items AS "R.part""a" ON shared_i¦d > 0"#,
        r#"SELECT * FROM app.items AS l JOIN archive.items AS "R.part""a" ON true WHERE shared_i¦d > 0"#,
    ] {
        let result = complete_join(sql);
        assert_eq!(result.scope, CompletionScope::Columns, "{sql}");
        assert_eq!(
            inserted_columns(&result),
            [r#""l"."shared_id""#, r#""R.part""a"."shared_id""#],
            "{sql}"
        );
    }

    let result = complete_join(
        r#"SELECT * FROM app.items AS l JOIN archive.items AS r ON true WHERE r.shared_i¦d > 0"#,
    );
    assert_eq!(result.scope, CompletionScope::QualifiedColumns("r".into()));
    assert_eq!(inserted_columns(&result), [r#""shared_id""#]);

    let result =
        complete_join("SELECT * FROM app.items JOIN archive.items ON true WHERE shared_i¦");
    assert_eq!(
        inserted_columns(&result),
        [
            r#""app"."items"."shared_id""#,
            r#""archive"."items"."shared_id""#
        ]
    );
    let result = complete_join(
        "SELECT * FROM app.items JOIN archive.items ON true WHERE archive.items.shared_i¦",
    );
    assert_eq!(inserted_columns(&result), [r#""shared_id""#]);
}

#[test]
fn join_condition_sees_its_operands_and_leaves_a_set_operation_sort_unqualified() {
    let result = complete_join(
        "SELECT * FROM app.extra AS x, app.items AS l JOIN archive.items AS r \
         ON shared_i¦ > 0 JOIN app.extra AS later USING (shared_id)",
    );
    assert_eq!(
        inserted_columns(&result),
        [r#""l"."shared_id""#, r#""r"."shared_id""#]
    );
    let result = complete_join(
        "SELECT * FROM app.items AS l JOIN LATERAL (SELECT 42 AS shared_id) AS opaque \
         ON true WHERE shared_i¦",
    );
    assert_eq!(inserted_columns(&result), [r#""l"."shared_id""#]);
    let result = complete_join(
        "SELECT shared_id FROM app.items UNION ALL \
         SELECT l.shared_id FROM app.items AS l JOIN archive.items AS r ON true ORDER BY shared_i¦",
    );
    assert!(inserted_columns(&result).is_empty(), "{result:?}");
}

#[test]
fn completion_inside_a_table_function_cannot_see_a_later_join_source() {
    let result = complete_join(
        "SELECT * FROM app.items AS l CROSS JOIN LATERAL unnest(ARRAY[r.shared_i¦]) AS f \
         CROSS JOIN archive.items AS r",
    );
    assert!(result.candidates.is_empty(), "{result:?}");
}

#[test]
fn join_using_list_completes_unused_shared_names_and_replaces_the_current_entry() {
    for sql in [
        "SELECT * FROM app.items l JOIN archive.items r USING (shared_id, shared_t¦)",
        "SELECT * FROM app.items l JOIN archive.items r USING (shared_t¦ag, shared_id)",
        "SELECT * FROM app.items l JOIN archive.items r USING (shared_id, shared_t¦",
    ] {
        let result = complete_join(sql);
        assert_eq!(result.scope, CompletionScope::JoinUsing, "{sql}");
        assert_eq!(result.total_count, 1, "{result:?}");
        assert_eq!(inserted_columns(&result), [r#""shared_tag""#]);
    }

    let result = complete_join("SELECT * FROM app.items l JOIN archive.items r USING (l.¦)");
    assert_eq!(result.scope, CompletionScope::JoinUsing);
    assert!(result.candidates.is_empty(), "{result:?}");
}

#[test]
fn joined_outputs_keep_natural_columns_merged_and_using_aliases_addressable() {
    let result = complete_join("SELECT shared_i¦ FROM app.items NATURAL FULL JOIN archive.items");
    assert_eq!(inserted_columns(&result), [r#""shared_id""#]);
    assert!(result.candidates[0].source.is_none());

    let result = complete_join(
        "SELECT shared_i¦ FROM app.items l FULL JOIN archive.items r USING (shared_id) \
         CROSS JOIN app.extra AS x",
    );
    assert_eq!(inserted_columns(&result), [r#""x"."shared_id""#]);
    let result = complete_join(
        "SELECT shared_i¦ FROM app.items l FULL JOIN archive.items r USING (shared_id) AS j \
         CROSS JOIN app.extra AS x",
    );
    assert_eq!(
        inserted_columns(&result),
        [r#""j"."shared_id""#, r#""x"."shared_id""#]
    );
    let result = complete_join(
        "SELECT j.shared_i¦ FROM app.items l FULL JOIN archive.items r USING (shared_id) AS j",
    );
    assert_eq!(inserted_columns(&result), [r#""shared_id""#]);
}

#[test]
fn completion_preserves_join_output_order_when_a_group_renames_its_columns() {
    let result = complete_join(
        "SELECT x.out_¦ FROM (app.items FULL JOIN archive.items USING (shared_id)) \
         AS x(out_key, out_left, out_left_tag, out_right, out_right_tag)",
    );
    assert_eq!(
        result
            .candidates
            .iter()
            .map(|candidate| (candidate.label.as_str(), candidate.detail.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("out_key", Some("joined column")),
            ("out_left", Some("text")),
            ("out_left_tag", Some("text")),
            ("out_right", Some("text")),
            ("out_right_tag", Some("text")),
        ]
    );
    let result = complete_join(
        "SELECT items.left_¦ FROM (app.items FULL JOIN archive.items USING (shared_id)) AS x",
    );
    assert!(result.candidates.is_empty(), "{result:?}");
}

#[test]
fn join_completion_keeps_sampled_sources_and_bounds_the_visible_list() {
    use std::fmt::Write;

    let result = complete_join(
        "SELECT shared_i¦ FROM app.items AS l TABLESAMPLE SYSTEM (10) REPEATABLE (5) \
         JOIN archive.items AS r ON true",
    );
    assert_eq!(
        inserted_columns(&result),
        [r#""l"."shared_id""#, r#""r"."shared_id""#]
    );
    let mut sql = String::from("SELECT shared_i¦ FROM app.items AS s000");
    for index in 1..128 {
        write!(sql, " CROSS JOIN app.items AS s{index:03}").unwrap();
    }
    let result = complete_join(&sql);
    assert_eq!(result.matching_count, 128);
    assert_eq!(result.candidates.len(), MAX_VISIBLE_CANDIDATES);
    assert_eq!(result.candidates[0].insert_text, r#""s000"."shared_id""#);
}

fn namespace_for(relations: &[(&str, &str, &[&str])]) -> EffectiveNamespace {
    let mut winners = std::collections::BTreeMap::new();
    for (schema, name, columns) in relations {
        let relation = CatalogRelation {
            schema: (*schema).into(),
            name: (*name).into(),
            columns: columns
                .iter()
                .map(|column| CatalogColumn {
                    name: (*column).into(),
                    data_type: "text".into(),
                })
                .collect(),
        };
        winners.insert(
            (*name).into(),
            Some(NamespaceRelation {
                selectable_columns: relation
                    .columns
                    .iter()
                    .map(|column| column.name.clone())
                    .collect(),
                relation,
            }),
        );
    }
    EffectiveNamespace {
        declared_path: "public".into(),
        relations: winners,
    }
}

#[test]
fn namespace_binding_uses_the_server_winner_even_when_catalogue_order_is_reversed() {
    let catalog = CompletionCatalog {
        relations: vec![
            CatalogRelation {
                schema: "first".into(),
                name: "orders".into(),
                columns: vec![CatalogColumn {
                    name: "first_only".into(),
                    data_type: "text".into(),
                }],
            },
            CatalogRelation {
                schema: "second".into(),
                name: "orders".into(),
                columns: vec![CatalogColumn {
                    name: "second_only".into(),
                    data_type: "text".into(),
                }],
            },
        ],
        ..CompletionCatalog::default()
    };
    let namespace = namespace_for(&[("second", "orders", &["second_only"])]);
    let sql = "SELECT * FROM orders WHERE second_";
    let result = complete_with_namespace(sql, sql.len(), Some(&catalog), None, Some(&namespace));
    assert_eq!(inserted_columns(&result), ["\"second_only\""]);
}

#[test]
fn namespace_binding_keeps_implicit_temp_shadow_and_fails_closed_without_proof() {
    let catalog = CompletionCatalog {
        relations: vec![CatalogRelation {
            schema: "public".into(),
            name: "items".into(),
            columns: vec![CatalogColumn {
                name: "public_only".into(),
                data_type: "text".into(),
            }],
        }],
        ..CompletionCatalog::default()
    };
    let namespace = namespace_for(&[("pg_temp_7", "items", &["temp_only"])]);
    let mut temp_catalog = catalog.clone();
    temp_catalog.relations.push(CatalogRelation {
        schema: "pg_temp_7".into(),
        name: "items".into(),
        columns: vec![CatalogColumn {
            name: "temp_only".into(),
            data_type: "text".into(),
        }],
    });
    let sql = "SELECT * FROM items WHERE temp_";
    let result =
        complete_with_namespace(sql, sql.len(), Some(&temp_catalog), None, Some(&namespace));
    assert_eq!(inserted_columns(&result), ["\"temp_only\""]);

    let unknown = EffectiveNamespace {
        declared_path: "public".into(),
        relations: std::collections::BTreeMap::new(),
    };
    let sql = "SELECT * FROM items WHERE public_";
    let result = complete_with_namespace(sql, sql.len(), Some(&catalog), None, Some(&unknown));
    assert!(inserted_columns(&result).is_empty(), "{result:?}");
}

#[test]
fn namespace_binding_does_not_make_unselectable_join_columns_unique() {
    let relations = [
        CatalogRelation {
            schema: "public".into(),
            name: "left_items".into(),
            columns: vec![
                CatalogColumn {
                    name: "shared_id".into(),
                    data_type: "int".into(),
                },
                CatalogColumn {
                    name: "left_only".into(),
                    data_type: "text".into(),
                },
            ],
        },
        CatalogRelation {
            schema: "public".into(),
            name: "right_items".into(),
            columns: vec![
                CatalogColumn {
                    name: "shared_id".into(),
                    data_type: "int".into(),
                },
                CatalogColumn {
                    name: "right_only".into(),
                    data_type: "text".into(),
                },
            ],
        },
    ];
    let catalog = CompletionCatalog {
        relations: relations.to_vec(),
        ..CompletionCatalog::default()
    };
    let mut namespace = namespace_for(&[
        ("public", "left_items", &["shared_id", "left_only"]),
        ("public", "right_items", &["shared_id", "right_only"]),
    ]);
    namespace
        .relations
        .get_mut("left_items")
        .unwrap()
        .as_mut()
        .unwrap()
        .selectable_columns
        .remove("shared_id");
    let sql = "SELECT * FROM left_items l JOIN right_items r ON shared_id = 1";
    let result = complete_with_namespace(
        sql,
        sql.find("shared_id").unwrap() + "shared_".len(),
        Some(&catalog),
        None,
        Some(&namespace),
    );
    assert_eq!(inserted_columns(&result), ["\"r\".\"shared_id\""]);

    let sql = "SELECT shared_id FROM left_items NATURAL FULL JOIN right_items";
    let result = complete_with_namespace(
        sql,
        "SELECT shared_".len(),
        Some(&catalog),
        None,
        Some(&namespace),
    );
    assert!(inserted_columns(&result).is_empty(), "{result:?}");
}

#[test]
fn large_512kib_buffer_with_unicode_quotes_comments_and_dollar_quotes_completes_accurately() {
    let filler_stmt = concat!(
        "-- café header comment\n",
        "SELECT $tag$SELECT FROM not_a_table; 'inner'$tag$, \"MixedCaseCol\", 123\n",
        "FROM \"public\".\"archive_items\"\n",
        "WHERE note = 'it''s fine' /* block comment with ; and FROM */;\n",
    );
    let target_bytes = 512 * 1024;
    let mut sql = String::with_capacity(target_bytes + 512);
    while sql.len() < target_bytes {
        sql.push_str(filler_stmt);
    }
    let tail = "SELECT o. FROM \"public\".\"Orders\" AS o JOIN \"public\".\"Users\" AS u ON o.user_id = u.id;";
    let cursor = sql.len() + "SELECT o.".len();
    sql.push_str(tail);

    let catalog = CompletionCatalog {
        relations: vec![
            CatalogRelation {
                schema: "public".into(),
                name: "Orders".into(),
                columns: vec![
                    CatalogColumn {
                        name: "user_id".into(),
                        data_type: "bigint".into(),
                    },
                    CatalogColumn {
                        name: "total_cents".into(),
                        data_type: "bigint".into(),
                    },
                    CatalogColumn {
                        name: "CaféNote".into(),
                        data_type: "text".into(),
                    },
                ],
            },
            CatalogRelation {
                schema: "public".into(),
                name: "Users".into(),
                columns: vec![CatalogColumn {
                    name: "id".into(),
                    data_type: "bigint".into(),
                }],
            },
        ],
        ..CompletionCatalog::default()
    };

    let started = std::time::Instant::now();
    let result = complete(&sql, cursor, Some(&catalog));
    let elapsed = started.elapsed();

    assert_eq!(result.scope, CompletionScope::QualifiedColumns("o".into()));
    assert_eq!(
        inserted_columns(&result),
        ["\"CaféNote\"", "\"total_cents\"", "\"user_id\""]
    );
    assert!(
        !result.candidates.iter().any(|c| c.label == "id"),
        "columns from joined table u must not leak into o."
    );
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "512 KiB completion took too long: {elapsed:?}"
    );
}

#[test]
fn ascii_case_insensitive_helpers_match_lowercase_prefix_and_sort_order() {
    assert!(starts_with_ascii_case_insensitive("SELECT", "sel"));
    assert!(starts_with_ascii_case_insensitive("CaféNote", "café"));
    assert!(!starts_with_ascii_case_insensitive("ab", "abc"));
    assert_eq!(
        cmp_ascii_case_insensitive("Alpha", "alpha"),
        Ordering::Equal
    );
    assert_eq!(
        cmp_ascii_case_insensitive("Beta", "alpha"),
        Ordering::Greater
    );
    assert_eq!(cmp_ascii_case_insensitive("CaféA", "caféb"), Ordering::Less);
    assert!(is_relation_keyword("FROM") && is_relation_keyword("jOiN"));
    assert!(!is_relation_keyword("SELECT"));
}

#[test]
fn qa_ascii_case_insensitive_helpers_match_std_reference_on_unicode_and_boundaries() {
    let samples = [
        "",
        "k",
        "K",
        "\u{212a}",
        "ß",
        "SS",
        "ss",
        "café",
        "CAFÉ",
        "Café",
        "rocket 🚀",
        "alpha",
        "ALPHA",
        "alpha_1",
        "a",
        "ab",
        "\0",
    ];
    for &left in &samples {
        let left_lower = left.to_ascii_lowercase();
        for &right in &samples {
            let right_lower = right.to_ascii_lowercase();
            assert_eq!(
                starts_with_ascii_case_insensitive(left, right),
                left_lower.starts_with(&right_lower),
                "starts_with({left:?}, {right:?})"
            );
            assert_eq!(
                cmp_ascii_case_insensitive(left, right),
                left_lower.cmp(&right_lower),
                "cmp({left:?}, {right:?})"
            );
        }
    }

    for kw in ["from", "FROM", "Join", "uPdAtE", "INTO", "references"] {
        assert!(is_relation_keyword(kw), "{kw}");
    }
    for non in ["", "from_x", "join\u{212a}", "select", "where"] {
        assert!(!is_relation_keyword(non), "{non}");
    }
    for kw in ["select", "WITH", "Values", "TABLE"] {
        assert!(is_query_start_keyword(kw), "{kw}");
    }
    for non in ["", "from", "select_1", "insert"] {
        assert!(!is_query_start_keyword(non), "{non}");
    }
    for kw in [
        "SELECT",
        "where",
        "GROUP",
        "having",
        "WINDOW",
        "order",
        "LIMIT",
        "offset",
        "FETCH",
        "for",
        "UNION",
        "intersect",
        "EXCEPT",
        "set",
        "VALUES",
        "returning",
    ] {
        assert!(is_from_list_terminator(kw), "{kw}");
    }
    assert!(!is_from_list_terminator("from"));
    assert!(!is_from_list_terminator("join"));
}

#[test]
fn qa_uppercase_keywords_prefix_override_and_joins_preserve_exact_behavior() {
    let catalog = CompletionCatalog {
        objects: vec![
            CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: "users".into(),
                readable: true,
                detail: None,
            },
            CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: "orders".into(),
                readable: true,
                detail: None,
            },
        ],
        relations: vec![
            CatalogRelation {
                schema: "public".into(),
                name: "users".into(),
                columns: vec![
                    CatalogColumn {
                        name: "id".into(),
                        data_type: "bigint".into(),
                    },
                    CatalogColumn {
                        name: "ID_extra".into(),
                        data_type: "text".into(),
                    },
                    CatalogColumn {
                        name: "kelvin_\u{212a}".into(),
                        data_type: "double precision".into(),
                    },
                ],
            },
            CatalogRelation {
                schema: "public".into(),
                name: "orders".into(),
                columns: vec![
                    CatalogColumn {
                        name: "id".into(),
                        data_type: "bigint".into(),
                    },
                    CatalogColumn {
                        name: "user_id".into(),
                        data_type: "bigint".into(),
                    },
                ],
            },
        ],
        ..CompletionCatalog::default()
    };

    // Mixed-case prefix_override ranks exact case-insensitive matches (from both u and o) before longer prefix match.
    let sql = "SELECT  FROM public.users u JOIN public.orders o ON o.user_id = u.id";
    let res = complete_with_prefix(sql, "SELECT ".len(), Some(&catalog), Some("ID"));
    let labels: Vec<&str> = res.candidates.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["id", "id", "ID_extra"]);

    // Non-ASCII Kelvin sign must not fold to ASCII 'k' under ASCII case-insensitive matching.
    let joined_u = "SELECT u. FROM public.users u JOIN public.orders o ON o.user_id = u.id";
    let kelvin = complete_with_prefix(
        joined_u,
        "SELECT u.".len(),
        Some(&catalog),
        Some("KELVIN_K"),
    );
    assert!(kelvin.candidates.is_empty(), "{kelvin:?}");
    let kelvin_exact = complete_with_prefix(
        joined_u,
        "SELECT u.".len(),
        Some(&catalog),
        Some("KELVIN_\u{212a}"),
    );
    assert_eq!(
        kelvin_exact.scope,
        CompletionScope::QualifiedColumns("u".into())
    );
    assert_eq!(kelvin_exact.candidates.len(), 1);
    assert_eq!(kelvin_exact.candidates[0].label, "kelvin_\u{212a}");

    // Uppercase FROM list with comma preserves relation-position schema lookup even when aliased `public`.
    let from_comma = "SELECT * FROM public.users AS public, public.";
    let rels = complete(from_comma, from_comma.len(), Some(&catalog));
    assert_eq!(rels.scope, CompletionScope::Schema("public".into()));
    assert!(rels.candidates.iter().any(|c| c.label == "orders"));
    assert!(rels.candidates.iter().any(|c| c.label == "users"));

    // Uppercase FROM/JOIN/USING still resolves USING candidates cleanly.
    let using_sql = "SELECT * FROM public.users JOIN public.orders USING (";
    let using_res = complete(using_sql, using_sql.len(), Some(&catalog));
    assert_eq!(inserted_columns(&using_res), ["\"id\""]);

    // Inside a WHERE clause, a comma must NOT be treated as a FROM-list relation separator.
    let where_comma = "SELECT * FROM public.users AS public WHERE id IN (1, public.";
    let where_res = complete(where_comma, where_comma.len(), Some(&catalog));
    assert_eq!(
        where_res.scope,
        CompletionScope::QualifiedColumns("public".into())
    );
    assert!(!where_res.candidates.iter().any(|c| c.label == "orders"));
}
