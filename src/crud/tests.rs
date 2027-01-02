use super::*;

fn sample_request() -> BrowseRequest {
    BrowseRequest {
        schema: "public".to_owned(),
        table: "orders".to_owned(),
        columns: vec!["id".to_owned(), "customer".to_owned(), "status".to_owned()],
        pk_columns: vec!["id".to_owned()],
        sort_column: None,
        has_ctid: true,
        sort_order: SortOrder::Asc,
        page_size: DEFAULT_PAGE_SIZE,
        cursor: None,
        direction: PageDirection::Next,
        filter_predicate: None,
    }
}

#[test]
fn constants_match_documented_bounds() {
    assert_eq!(DEFAULT_PAGE_SIZE, 50);
    assert_eq!(MAX_PAGE_SIZE, 500);
    assert_eq!(MAX_BATCH_MUTATIONS, 200);
}

#[test]
fn build_keyset_browse_sql_initial_page_and_clamping() {
    let mut req = sample_request();
    let sql = build_keyset_browse_sql(&req).expect("valid browse request");
    assert_eq!(
        sql,
        "SELECT \"id\", \"customer\", \"status\" FROM \"public\".\"orders\" ORDER BY \"id\" ASC LIMIT 51;"
    );

    req.page_size = 0;
    assert_eq!(req.effective_page_size(), 1);
    let min_sql = build_keyset_browse_sql(&req).expect("clamps 0 to 1");
    assert!(min_sql.ends_with("LIMIT 2;"));

    req.page_size = 9_999;
    assert_eq!(req.effective_page_size(), MAX_PAGE_SIZE);
    let max_sql = build_keyset_browse_sql(&req).expect("clamps oversized page");
    assert!(max_sql.ends_with("LIMIT 501;"));
}

#[test]
fn build_keyset_browse_sql_quotes_identifiers_and_supports_ctid_fallback() {
    let req = BrowseRequest {
        schema: "my\"schema".to_owned(),
        table: "odd\"table".to_owned(),
        columns: Vec::new(),
        pk_columns: Vec::new(),
        sort_column: Some("created\"at".to_owned()),
        has_ctid: true,
        sort_order: SortOrder::Desc,
        page_size: 25,
        cursor: None,
        direction: PageDirection::Next,
        filter_predicate: None,
    };
    let sql = build_keyset_browse_sql(&req).expect("ctid fallback query");
    assert_eq!(
        sql,
        "SELECT * FROM \"my\"\"schema\".\"odd\"\"table\" ORDER BY \"created\"\"at\" DESC, ctid DESC LIMIT 26;"
    );

    let mut no_sort = req;
    no_sort.sort_column = None;
    let sql_no_sort = build_keyset_browse_sql(&no_sort).expect("pure ctid fallback");
    assert!(sql_no_sort.contains("ORDER BY ctid DESC LIMIT 26;"));
}

#[test]
fn build_keyset_browse_sql_deduplicates_sort_column_from_pk_tiebreaker() {
    let mut req = sample_request();
    req.pk_columns = vec!["tenant_id".to_owned(), "id".to_owned()];
    req.sort_column = Some("tenant_id".to_owned());
    let sql = build_keyset_browse_sql(&req).expect("deduplicated sort column");
    assert!(sql.contains("ORDER BY \"tenant_id\" ASC, \"id\" ASC LIMIT 51;"));
}

#[test]
fn build_keyset_browse_sql_composite_cursor_and_prev_reversal() {
    let mut req = sample_request();
    req.pk_columns = vec!["tenant_id".to_owned(), "id".to_owned()];
    req.cursor = Some(KeysetCursor {
        pk_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
        pk_values: vec![Some("acme'co".to_owned()), Some("42".to_owned())],
        sort: None,
    });

    let next_asc = build_keyset_browse_sql(&req).expect("composite next asc");
    assert!(!req.needs_row_reversal());
    assert!(next_asc.contains("WHERE (\"tenant_id\", \"id\") > ('acme''co', '42')"));
    assert!(next_asc.contains("ORDER BY \"tenant_id\" ASC, \"id\" ASC LIMIT 51;"));

    req.sort_order = SortOrder::Desc;
    let next_desc = build_keyset_browse_sql(&req).expect("composite next desc");
    assert!(next_desc.contains("WHERE (\"tenant_id\", \"id\") < ('acme''co', '42')"));
    assert!(next_desc.contains("ORDER BY \"tenant_id\" DESC, \"id\" DESC LIMIT 51;"));

    req.sort_order = SortOrder::Asc;
    req.direction = PageDirection::Prev;
    assert!(req.needs_row_reversal());
    let prev_asc = build_keyset_browse_sql(&req).expect("composite prev asc");
    assert!(prev_asc.contains("WHERE (\"tenant_id\", \"id\") < ('acme''co', '42')"));
    assert!(prev_asc.contains("ORDER BY \"tenant_id\" DESC, \"id\" DESC LIMIT 51;"));
    assert!(prev_asc.contains("reverse rows after trim"));

    req.sort_order = SortOrder::Desc;
    let prev_desc = build_keyset_browse_sql(&req).expect("composite prev desc");
    assert!(prev_desc.contains("WHERE (\"tenant_id\", \"id\") > ('acme''co', '42')"));
    assert!(prev_desc.contains("ORDER BY \"tenant_id\" ASC, \"id\" ASC LIMIT 51;"));
}

#[test]
fn build_keyset_browse_sql_rejects_invalid_identifiers_and_cursors() {
    let mut bad_schema = sample_request();
    bad_schema.schema = "  ".to_owned();
    let err = build_keyset_browse_sql(&bad_schema).expect_err("empty schema");
    assert_eq!(err.kind, DiagnosticKind::Usage);

    let mut no_pk_cursor = sample_request();
    no_pk_cursor.pk_columns.clear();
    no_pk_cursor.cursor = Some(KeysetCursor {
        pk_columns: vec!["id".to_owned()],
        pk_values: vec![Some("1".to_owned())],
        sort: None,
    });
    let err = build_keyset_browse_sql(&no_pk_cursor).expect_err("cursor without pk");
    assert_eq!(err.kind, DiagnosticKind::Usage);

    let mut mismatch = sample_request();
    mismatch.cursor = Some(KeysetCursor {
        pk_columns: vec!["other_id".to_owned()],
        pk_values: vec![Some("1".to_owned())],
        sort: None,
    });
    let err = build_keyset_browse_sql(&mismatch).expect_err("cursor column mismatch");
    assert_eq!(err.kind, DiagnosticKind::Usage);

    let mut null_cursor = sample_request();
    null_cursor.cursor = Some(KeysetCursor {
        pk_columns: vec!["id".to_owned()],
        pk_values: vec![None],
        sort: None,
    });
    let err = build_keyset_browse_sql(&null_cursor).expect_err("null cursor value");
    assert_eq!(err.kind, DiagnosticKind::Usage);
}

#[test]
fn build_keyset_browse_sql_validates_filter_predicates() {
    let mut req = sample_request();
    req.filter_predicate = Some("status = 'O''Brien' AND (total > 10 OR vip = true)".to_owned());
    req.cursor = Some(KeysetCursor {
        pk_columns: vec!["id".to_owned()],
        pk_values: vec![Some("100".to_owned())],
        sort: None,
    });
    let sql = build_keyset_browse_sql(&req).expect("safe single expression filter");
    assert!(
        sql.contains(
            "WHERE (status = 'O''Brien' AND (total > 10 OR vip = true)) AND \"id\" > '100'"
        )
    );

    for payload in [
        "1 = 1; DROP TABLE orders",
        "1 = 1 -- trailing comment",
        "1 = 1 /* block comment */",
        "id > 0) OR (1 = 1",
        "status = 'unterminated",
        "status = 'nul\0byte'",
    ] {
        req.filter_predicate = Some(payload.to_owned());
        let err = build_keyset_browse_sql(&req)
            .expect_err(&format!("expected filter rejection for {payload}"));
        assert_eq!(err.kind, DiagnosticKind::Usage);
    }
}

#[test]
fn cursor_extraction_handles_rows_and_cells() {
    let cols = vec!["name".to_owned(), "id".to_owned(), "tenant".to_owned()];
    let pks = vec!["tenant".to_owned(), "id".to_owned()];
    let row = vec![
        Some("alice".to_owned()),
        Some("7".to_owned()),
        Some("t1".to_owned()),
    ];
    let cursor = extract_cursor_from_row(&cols, &pks, &row).expect("extract cursor");
    assert_eq!(
        cursor,
        KeysetCursor {
            pk_columns: pks.clone(),
            pk_values: vec![Some("t1".to_owned()), Some("7".to_owned())],
            sort: None,
        }
    );

    let cells = vec![
        Cell::Text("alice".to_owned()),
        Cell::Text("7".to_owned()),
        Cell::Text("t1".to_owned()),
    ];
    assert_eq!(extract_cursor_from_cells(&cols, &pks, &cells), Some(cursor));

    let null_cells = vec![
        Cell::Text("alice".to_owned()),
        Cell::Null,
        Cell::Text("t1".to_owned()),
    ];
    assert_eq!(extract_cursor_from_cells(&cols, &pks, &null_cells), None);
    assert_eq!(extract_cursor_from_row(&cols, &[], &row), None);
}

#[test]
fn batch_crud_plan_builds_escaped_transactional_sql() {
    let plan = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
        mutations: vec![
            RowMutation::Insert {
                values: vec![
                    ("tenant_id".to_owned(), Some("t1".to_owned())),
                    (
                        "name".to_owned(),
                        Some("O'Reilly; DROP TABLE users;--".to_owned()),
                    ),
                    ("notes".to_owned(), None),
                ],
            },
            RowMutation::Update {
                pk_match: vec![
                    ("id".to_owned(), "42".to_owned()),
                    ("tenant_id".to_owned(), "t1".to_owned()),
                ],
                changes: vec![
                    ("name".to_owned(), Some("Alice".to_owned())),
                    ("notes".to_owned(), None),
                ],
            },
            RowMutation::Delete {
                pk_match: vec![
                    ("tenant_id".to_owned(), "t1".to_owned()),
                    ("id".to_owned(), "99".to_owned()),
                ],
            },
        ],
        dry_run_rollback: true,
    };

    let sql = plan.build_reviewed_sql().expect("valid dry-run batch plan");
    assert!(sql.contains("BEGIN;\n"));
    assert!(sql.contains(
        "INSERT INTO \"public\".\"users\" (\"tenant_id\", \"name\", \"notes\") VALUES ('t1', 'O''Reilly; DROP TABLE users;--', NULL);"
    ));
    assert!(sql.contains(
        "UPDATE \"public\".\"users\" SET \"name\" = 'Alice', \"notes\" = NULL WHERE \"tenant_id\" = 't1' AND \"id\" = '42';"
    ));
    assert!(sql.contains(
        "DELETE FROM \"public\".\"users\" WHERE \"tenant_id\" = 't1' AND \"id\" = '99';"
    ));
    assert!(sql.ends_with("ROLLBACK; -- dry-run\n"));

    let mut commit_plan = plan;
    commit_plan.dry_run_rollback = false;
    let commit_sql = commit_plan.build_reviewed_sql().expect("commit plan");
    assert!(commit_sql.ends_with("COMMIT;\n"));
}

#[test]
fn batch_crud_plan_refuses_keyless_writes_and_invalid_batches() {
    let empty_plan = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: vec!["id".to_owned()],
        mutations: Vec::new(),
        dry_run_rollback: true,
    };
    assert_eq!(
        empty_plan
            .build_reviewed_sql()
            .expect_err("empty batch")
            .kind,
        DiagnosticKind::Usage
    );

    let too_many = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: vec!["id".to_owned()],
        mutations: vec![
            RowMutation::Delete {
                pk_match: vec![("id".to_owned(), "1".to_owned())],
            };
            MAX_BATCH_MUTATIONS + 1
        ],
        dry_run_rollback: true,
    };
    assert_eq!(
        too_many
            .build_reviewed_sql()
            .expect_err("exceeds batch cap")
            .kind,
        DiagnosticKind::Usage
    );

    let keyless_update = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: Vec::new(),
        mutations: vec![RowMutation::Update {
            pk_match: vec![("id".to_owned(), "1".to_owned())],
            changes: vec![("name".to_owned(), Some("bob".to_owned()))],
        }],
        dry_run_rollback: true,
    };
    assert_eq!(
        keyless_update
            .build_reviewed_sql()
            .expect_err("keyless update")
            .kind,
        DiagnosticKind::Usage
    );

    let keyless_delete = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: Vec::new(),
        mutations: vec![RowMutation::Delete {
            pk_match: vec![("id".to_owned(), "1".to_owned())],
        }],
        dry_run_rollback: true,
    };
    assert_eq!(
        keyless_delete
            .build_reviewed_sql()
            .expect_err("keyless delete")
            .kind,
        DiagnosticKind::Usage
    );

    let partial_pk = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: vec!["tenant_id".to_owned(), "id".to_owned()],
        mutations: vec![RowMutation::Delete {
            pk_match: vec![("id".to_owned(), "1".to_owned())],
        }],
        dry_run_rollback: true,
    };
    assert_eq!(
        partial_pk
            .build_reviewed_sql()
            .expect_err("partial pk match")
            .kind,
        DiagnosticKind::Usage
    );

    let empty_changes = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        pk_columns: vec!["id".to_owned()],
        mutations: vec![RowMutation::Update {
            pk_match: vec![("id".to_owned(), "1".to_owned())],
            changes: Vec::new(),
        }],
        dry_run_rollback: true,
    };
    assert_eq!(
        empty_changes
            .build_reviewed_sql()
            .expect_err("empty update changes")
            .kind,
        DiagnosticKind::Usage
    );
}

#[test]
fn browse_page_renderers_produce_plain_ascii_and_distinguish_null() {
    let page = BrowsePage {
        schema: "public".to_owned(),
        table: "users".to_owned(),
        columns: vec!["id".to_owned(), "name".to_owned(), "bio".to_owned()],
        pk_columns: vec!["id".to_owned()],
        rows: vec![
            vec![Some("1".to_owned()), Some("alice\x1b[31m".to_owned()), None],
            vec![
                Some("2".to_owned()),
                Some(String::new()),
                Some("NULL".to_owned()),
            ],
        ],
        page_size: 50,
        has_more: true,
        has_prev: false,
        next_cursor: Some(KeysetCursor {
            pk_columns: vec!["id".to_owned()],
            pk_values: vec![Some("2".to_owned())],
            sort: None,
        }),
        prev_cursor: None,
        key_reach: crate::crud::KeyReach::OneRow,
    };

    let table = page.render_table();
    assert!(table.is_ascii());
    assert!(table.contains("[null]"));
    assert!(table.contains("alice\\x1B[31m"));
    assert!(table.contains("next_cursor: --after=2\n"));

    let plain = page.render_plain();
    assert!(plain.is_ascii());
    assert!(plain.contains("bio=[null]"));
    assert!(plain.contains("name=\"\""));
    assert!(plain.contains("bio=NULL"));

    let json = page.render_json();
    assert!(json.is_ascii());
    let round_trip: BrowsePage = serde_json::from_str(&json).expect("valid BrowsePage JSON");
    assert_eq!(round_trip, page);
}

#[test]
fn filter_predicate_reads_escape_strings_as_the_server_does() {
    let mut req = sample_request();
    // The server closes `E'\''` after the escaped quote, so this closes the
    // filter's parentheses and reopens them.
    for payload in ["status = E'\\'' ) OR ( E'\\''", "status = E'a\\'"] {
        req.filter_predicate = Some(payload.to_owned());
        let err = build_keyset_browse_sql(&req)
            .expect_err(&format!("expected filter rejection for {payload}"));
        assert_eq!(err.kind, DiagnosticKind::Usage);
    }
    for payload in ["status = E'it\\'s ) fine'", "name'\\' = status"] {
        req.filter_predicate = Some(payload.to_owned());
        build_keyset_browse_sql(&req).unwrap_or_else(|err| panic!("{payload}: {err:?}"));
    }
}

#[test]
fn a_filter_that_would_swallow_a_cursor_literal_with_the_setting_off_is_refused() {
    let columns = vec!["k".to_owned()];
    let mut request = BrowseRequest::new("public", "t");
    request.columns = columns.clone();
    request.pk_columns = columns.clone();
    request.filter_predicate = Some(r"k <> 'C:\'".to_owned());
    assert!(build_keyset_browse_sql(&request).is_ok(), "no cursor yet");
    request.cursor = Some(KeysetCursor {
        pk_columns: columns,
        pk_values: vec![Some("z".to_owned())],
        sort: None,
    });
    assert!(build_keyset_browse_sql(&request).is_ok(), "a harmless key");
    request.cursor.as_mut().expect("cursor").pk_values =
        vec![Some("); DELETE FROM t; --".to_owned())];
    let refused = build_keyset_browse_sql(&request).expect_err("the key would run as SQL");
    assert!(
        refused.headline.contains("standard_conforming_strings"),
        "{}",
        refused.headline
    );
}

#[test]
fn a_table_name_cannot_end_the_comment_above_a_batch() {
    let plan = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "x\nDROP TABLE users; --".to_owned(),
        pk_columns: vec!["id".to_owned()],
        mutations: vec![RowMutation::Delete {
            pk_match: vec![("id".to_owned(), "1".to_owned())],
        }],
        dry_run_rollback: false,
    };
    let sql = plan.build_reviewed_sql().expect("a valid plan");
    assert_eq!(sql.lines().nth(1), Some("BEGIN;"), "{sql}");
}

#[test]
fn a_sorted_page_continues_after_the_sort_value_and_then_the_key() {
    let page = |order: SortOrder, direction: PageDirection, value: Option<&str>| {
        let mut request = sample_request();
        request.sort_column = Some("status".to_owned());
        request.sort_order = order;
        request.direction = direction;
        request.cursor = Some(KeysetCursor {
            pk_columns: vec!["id".to_owned()],
            pk_values: vec![Some("9".to_owned())],
            sort: Some(SortAnchor {
                column: "status".to_owned(),
                value: value.map(str::to_owned),
            }),
        });
        let sql = build_keyset_browse_sql(&request).expect("sorted page");
        let (_, rest) = sql.split_once(" WHERE ").expect("a condition");
        rest.split_once(" LIMIT ").expect("a limit").0.to_owned()
    };
    // NULL is last in ascending order and first in descending order.
    assert_eq!(
        page(SortOrder::Asc, PageDirection::Next, Some("paid")),
        "(\"status\" > 'paid' OR \"status\" IS NULL OR (\"status\" = 'paid' AND \"id\" > '9')) \
         ORDER BY \"status\" ASC, \"id\" ASC"
    );
    assert_eq!(
        page(SortOrder::Asc, PageDirection::Next, None),
        "(\"status\" IS NULL AND \"id\" > '9') ORDER BY \"status\" ASC, \"id\" ASC"
    );
    assert_eq!(
        page(SortOrder::Desc, PageDirection::Next, Some("paid")),
        "(\"status\" < 'paid' OR (\"status\" = 'paid' AND \"id\" < '9')) \
         ORDER BY \"status\" DESC, \"id\" DESC"
    );
    assert_eq!(
        page(SortOrder::Desc, PageDirection::Next, None),
        "(\"status\" IS NOT NULL OR \"id\" < '9') ORDER BY \"status\" DESC, \"id\" DESC"
    );
    // A step back is a step forward in the opposite order.
    for (order, opposite) in [
        (SortOrder::Asc, SortOrder::Desc),
        (SortOrder::Desc, SortOrder::Asc),
    ] {
        for value in [None, Some("paid")] {
            assert_eq!(
                page(order, PageDirection::Prev, value),
                page(opposite, PageDirection::Next, value)
            );
        }
    }
}

#[test]
fn a_sort_by_a_later_key_column_leads_the_comparison() {
    let mut request = sample_request();
    request.pk_columns = vec!["tenant".to_owned(), "id".to_owned()];
    request.sort_column = Some("id".to_owned());
    request.cursor = Some(KeysetCursor {
        pk_columns: request.pk_columns.clone(),
        pk_values: vec![Some("a".to_owned()), Some("9".to_owned())],
        sort: None,
    });
    let sql = build_keyset_browse_sql(&request).expect("sorted by the key");
    assert!(
        sql.contains("(\"id\", \"tenant\") > ('9', 'a') ORDER BY \"id\" ASC, \"tenant\" ASC"),
        "{sql}"
    );
}

#[test]
fn a_cursor_from_another_sort_is_refused() {
    let mut request = sample_request();
    request.sort_column = Some("status".to_owned());
    for sort in [
        None,
        Some(SortAnchor {
            column: "customer".to_owned(),
            value: None,
        }),
    ] {
        request.cursor = Some(KeysetCursor {
            pk_columns: vec!["id".to_owned()],
            pk_values: vec![Some("9".to_owned())],
            sort,
        });
        let refusal = build_keyset_browse_sql(&request).expect_err("no sort value");
        assert_eq!(refusal.kind, DiagnosticKind::Usage);
    }
}

#[test]
fn a_relation_without_ctid_is_read_in_the_order_it_comes() {
    let mut request = BrowseRequest::new("public", "v");
    request.has_ctid = false;
    let sql = build_keyset_browse_sql(&request).expect("a view");
    assert_eq!(sql, "SELECT * FROM \"public\".\"v\" LIMIT 51;");
}

#[test]
fn an_unsorted_cursor_serializes_as_before() {
    let columns = vec!["id".to_owned(), "status".to_owned()];
    let row = vec![Some("9".to_owned()), None];
    let mut request = sample_request();
    let cursor = cursor_for_row(&request, &columns, &row).expect("a cursor");
    assert_eq!(
        serde_json::to_string(&cursor).expect("JSON"),
        r#"{"pk_columns":["id"],"pk_values":["9"]}"#
    );
    request.sort_column = Some("status".to_owned());
    let cursor = cursor_for_row(&request, &columns, &row).expect("a cursor");
    assert_eq!(
        cursor.sort,
        Some(SortAnchor {
            column: "status".to_owned(),
            value: None
        })
    );
}

const SHARED: KeyReach = KeyReach::Shared {
    nullable: false,
    addressed: true,
};
const NULLABLE: KeyReach = KeyReach::Shared {
    nullable: true,
    addressed: true,
};

fn cursor_with_address(value: Option<&str>) -> KeysetCursor {
    KeysetCursor {
        pk_columns: ["id", "tableoid", "ctid"].map(str::to_owned).to_vec(),
        pk_values: vec![
            value.map(str::to_owned),
            Some("16400".to_owned()),
            Some("(0,1)".to_owned()),
        ],
        sort: None,
    }
}

#[test]
fn a_key_shared_by_inheritance_children_is_completed_with_the_row_address() {
    let mut req = sample_request();
    req.cursor = Some(cursor_with_address(Some("5")));
    assert_eq!(
        build_browse_sql(&req, SHARED).expect("a page"),
        "SELECT \"id\", \"customer\", \"status\", tableoid, ctid FROM \"public\".\"orders\" \
         WHERE (\"id\", \"tableoid\", \"ctid\") > ('5', '16400', '(0,1)') \
         ORDER BY \"id\" ASC, tableoid ASC, ctid ASC LIMIT 51;"
    );
    // The key alone would skip the other rows that have it.
    req.cursor = Some(KeysetCursor {
        pk_columns: vec!["id".to_owned()],
        pk_values: vec![Some("5".to_owned())],
        sort: None,
    });
    assert!(build_browse_sql(&req, SHARED).is_err());
    assert!(build_browse_sql(&req, KeyReach::OneRow).is_ok());
}

#[test]
fn a_child_that_allows_a_null_key_is_paged_past_it() {
    let mut req = sample_request();
    req.cursor = Some(cursor_with_address(Some("5")));
    let sql = build_browse_sql(&req, NULLABLE).expect("a page");
    assert!(sql.contains("\"id\" > '5' OR \"id\" IS NULL OR"), "{sql}");
    req.cursor = Some(cursor_with_address(None));
    let sql = build_browse_sql(&req, NULLABLE).expect("a page");
    assert!(sql.contains("(\"id\" IS NULL AND (\"tableoid\""), "{sql}");
    assert!(build_browse_sql(&req, SHARED).is_err());

    let columns = ["id", "tableoid", "ctid"].map(str::to_owned);
    let row = [None, Some("7".to_owned()), Some("(0,2)".to_owned())];
    let cursor = cursor_for_row_of(&req, NULLABLE, &columns, &row);
    assert_eq!(cursor.expect("a cursor").pk_values, row);
    assert!(cursor_for_row_of(&req, SHARED, &columns, &row).is_none());
}

#[test]
fn a_role_that_may_not_read_the_row_address_is_not_asked_for_it() {
    for nullable in [false, true] {
        let reach = KeyReach::Shared {
            nullable,
            addressed: false,
        };
        let mut req = sample_request();
        let first = build_browse_sql(&req, reach).expect("a page");
        assert_eq!(first, build_keyset_browse_sql(&req).expect("a page"));
        req.cursor = Some(KeysetCursor {
            pk_columns: vec!["id".to_owned()],
            pk_values: vec![Some("5".to_owned())],
            sort: None,
        });
        let next = build_browse_sql(&req, reach).expect("a page");
        assert!(!next.contains("tableoid"), "{next}");
        assert_eq!(next.contains("\"id\" IS NULL"), nullable, "{next}");
    }
}

#[test]
fn a_quoted_name_in_a_filter_may_hold_quotes_and_parentheses() {
    let validate = super::validate_filter_predicate;
    for filter in [
        r#""customer's note" = 'a'"#,
        r#""size (cm)" > 3 AND ("a)" = 1)"#,
        r#""a""(" = 1"#,
    ] {
        assert!(validate(filter).is_ok(), "{filter}");
    }
    for filter in [
        r#""open = 1"#,
        // The apostrophe is in the name, so both parentheses count.
        r#""a'" = 1) OR (b = 'x'"#,
    ] {
        assert!(validate(filter).is_err(), "{filter}");
    }
}

#[test]
fn filter_predicate_allows_punctuation_inside_literals_and_quoted_identifiers() {
    let mut req = sample_request();
    for predicate in [
        "note = 'a;b'",
        "tag = 'a--b'",
        "note = 'a/*b*/'",
        "\"a'b\" = 'ok'",
        "\"a(b\" = 1",
        "\"a;b\" = 1 AND \"a--b\" = 2",
        "body = $$a;b -- ($$",
        "body = $tag$a;b -- ($tag$",
        "note = 'a''b;c--d(e'",
    ] {
        req.filter_predicate = Some(predicate.to_owned());
        let sql = build_keyset_browse_sql(&req)
            .unwrap_or_else(|err| panic!("expected valid filter for {predicate}: {err:?}"));
        assert!(sql.contains(&format!("WHERE ({predicate})")), "{sql}");
    }
}

#[test]
fn filter_predicate_rejects_dollar_quote_bypass_and_unterminated_tokens() {
    let mut req = sample_request();
    for payload in [
        "$$ ( $$ = '' ) UNION SELECT 1 WHERE ( '' = $$ ) $$",
        "$tag$ ( $tag$ = '' ) OR ( '' = $tag$ ) $tag$",
        "body = $$unterminated",
        "body = $tag$unterminated",
        "\"unterminated = 1",
        "1 = 1 /* unterminated",
        "1 = 1 */",
        "status = 'ok'; DROP TABLE orders",
    ] {
        req.filter_predicate = Some(payload.to_owned());
        let err = build_keyset_browse_sql(&req)
            .expect_err(&format!("expected filter rejection for {payload}"));
        assert_eq!(err.kind, DiagnosticKind::Usage, "{payload}: {err:?}");
    }
}

#[test]
fn qa_filter_predicate_edge_cases_with_unicode_escapes_comments_and_legacy_strings() {
    let mut req = sample_request();
    for valid in [
        "note = 'a*/b'",
        "note = E'a\\''",
        "U&\"col;name\" = U&'a;b'",
        "note = $a$); DROP TABLE x; --$a$",
        "note = $$a\\'; DROP TABLE x; --$$",
    ] {
        req.filter_predicate = Some(valid.to_owned());
        assert!(build_keyset_browse_sql(&req).is_ok(), "{valid}");
    }

    for rejected in [
        "note = E'a\\\\'; DROP TABLE orders; --'",
        "1 = 1 /* outer /* inner */",
        "1 = 1 /* outer /* inner */ */",
        "1 = 1 \r-- comment",
        "U&\"unclosed = 'x'",
        "U&'unclosed",
        "note = 'a\\'; SELECT 1; --'",
        "a ~*/ b",
    ] {
        req.filter_predicate = Some(rejected.to_owned());
        assert!(build_keyset_browse_sql(&req).is_err(), "{rejected}");
    }
}

/// Cells with wide characters keep the lines of the table straight, cut or not.
#[test]
fn a_browse_table_of_wide_characters_lines_up() {
    let text = |value: &str| Some(value.to_owned());
    let page = BrowsePage {
        schema: "public".to_owned(),
        table: "t".to_owned(),
        columns: vec!["名前".to_owned(), "n".to_owned()],
        pk_columns: vec!["n".to_owned()],
        rows: vec![
            vec![text("日本語"), text("1")],
            vec![text(&"長い".repeat(40)), text("2")],
            vec![text("plain"), None],
        ],
        page_size: 50,
        has_more: false,
        has_prev: false,
        next_cursor: None,
        prev_cursor: None,
        key_reach: crate::crud::KeyReach::OneRow,
    };
    let table = page.render_table();
    let widths: Vec<usize> = table
        .lines()
        .filter(|line| line.starts_with(['|', '+']))
        .map(display_width)
        .collect();
    assert_eq!(widths.len(), 5, "{table}");
    assert!(widths.iter().all(|width| *width == widths[0]), "{table}");
}

#[test]
fn a_printed_cursor_is_the_flags_that_continue_from_it() {
    let flags = |values: &[Option<&str>]| {
        cursor_flags(&KeysetCursor {
            pk_columns: vec!["k".to_owned(); values.len()],
            pk_values: values
                .iter()
                .map(|value| value.map(str::to_owned))
                .collect(),
            sort: None,
        })
    };
    assert_eq!(flags(&[Some("-5")]), "--after=-5");
    assert_eq!(flags(&[Some("")]), "--after=''");
    assert_eq!(flags(&[Some("k=!hist")]), "--after='k=!hist'");
    assert_eq!(flags(&[Some("it's")]), r"--after='it'\''s'");
    assert_eq!(flags(&[Some("a,b"), Some("2")]), "--after=a,b --after=2");
    assert_eq!(
        flags(&[None, Some("16400"), Some("(0,1)")]),
        "--after='[null]' --after=16400 --after='(0,1)'"
    );
    assert_eq!(
        flags(&[Some("a\n'\\\t\u{1b}[31m\u{202e}\u{e9}")]),
        "--after=$'a\\n\\'\\\\\\t\\x1B[31m\\xE2\\x80\\xAE\u{e9}'"
    );
}
