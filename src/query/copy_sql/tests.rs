use super::*;

#[test]
fn where_clause_formats_null_empty_and_escaped_literals() {
    assert_eq!(
        build_where_clause("user_id", &Cell::Null),
        Ok("WHERE \"user_id\" IS NULL".to_owned())
    );
    assert_eq!(
        build_where_clause("name", &Cell::Text(String::new())),
        Ok("WHERE \"name\" = ''".to_owned())
    );
    assert_eq!(
        build_where_clause("quote\"col", &Cell::Text("O'Reilly".to_owned())),
        Ok("WHERE \"quote\"\"col\" = 'O''Reilly'".to_owned())
    );
    assert_eq!(
        build_where_clause("literal_null", &Cell::Text("NULL".to_owned())),
        Ok("WHERE \"literal_null\" = 'NULL'".to_owned())
    );
}

#[test]
fn where_clause_refuses_nul_bytes_and_oversized_payloads() {
    assert!(build_where_clause("col", &Cell::Text("abc\0def".to_owned())).is_err());
    assert!(build_where_clause("bad\0col", &Cell::Null).is_err());

    let exact_limit = "a".repeat(MAX_COPY_SQL_BYTES);
    assert!(build_where_clause("c", &Cell::Text(exact_limit)).is_err());

    let fits = "a".repeat(MAX_COPY_SQL_BYTES - "WHERE \"c\" = ''".len());
    assert!(build_where_clause("c", &Cell::Text(fits)).is_ok());
}

#[test]
fn in_list_deduplicates_in_encounter_order_and_ignores_nulls() {
    let cells = [
        Cell::Null,
        Cell::Text("beta".to_owned()),
        Cell::Text("alpha".to_owned()),
        Cell::Text("beta".to_owned()),
        Cell::Null,
        Cell::Text("it's".to_owned()),
        Cell::Text(String::new()),
    ];
    let refs: Vec<&Cell> = cells.iter().collect();

    let (sql, count, truncated) =
        build_in_list("status", &refs, DEFAULT_IN_LIST_MAX_VALUES).expect("valid IN list");
    assert_eq!(sql, "\"status\" IN ('beta', 'alpha', 'it''s', '')");
    assert_eq!(count, 4);
    assert!(!truncated);
}

#[test]
fn in_list_caps_at_max_values_and_reports_truncation() {
    let owned: Vec<Cell> = (0..250).map(|i| Cell::Text(format!("v{i}"))).collect();
    let refs: Vec<&Cell> = owned.iter().collect();

    let (sql, count, truncated) =
        build_in_list("id", &refs, DEFAULT_IN_LIST_MAX_VALUES).expect("capped IN list");
    assert_eq!(count, 200);
    assert!(truncated);
    assert!(sql.starts_with("\"id\" IN ('v0', 'v1',"));
    assert!(sql.contains("'v199'"));
    assert!(!sql.contains("'v200'"));
}

#[test]
fn in_list_refuses_all_null_zero_limit_nul_bytes_and_oversized() {
    let only_nulls = [Cell::Null, Cell::Null];
    let null_refs: Vec<&Cell> = only_nulls.iter().collect();
    assert!(build_in_list("col", &null_refs, 200).is_err());

    let empty_refs: Vec<&Cell> = Vec::new();
    assert!(build_in_list("col", &empty_refs, 200).is_err());

    let valid = [Cell::Text("ok".to_owned())];
    let valid_refs: Vec<&Cell> = valid.iter().collect();
    assert!(build_in_list("col", &valid_refs, 0).is_err());

    let with_nul = [Cell::Text("ok".to_owned()), Cell::Text("bad\0".to_owned())];
    let nul_refs: Vec<&Cell> = with_nul.iter().collect();
    assert!(build_in_list("col", &nul_refs, 200).is_err());

    let huge = [
        Cell::Text("a".repeat(600_000)),
        Cell::Text("b".repeat(600_000)),
    ];
    let huge_refs: Vec<&Cell> = huge.iter().collect();
    assert!(build_in_list("col", &huge_refs, 200).is_err());
}

#[test]
fn row_json_is_compact_deterministic_and_distinguishes_null_from_empty() {
    let columns = vec![
        "z_col".to_owned(),
        "a_null".to_owned(),
        "b_empty".to_owned(),
        "c_lit".to_owned(),
    ];
    let row = vec![
        Cell::Text("42".to_owned()),
        Cell::Null,
        Cell::Text(String::new()),
        Cell::Text("NULL".to_owned()),
    ];
    let json = build_row_json(&columns, &row).expect("valid row JSON");
    assert_eq!(
        json,
        r#"{"a_null":null,"b_empty":"","c_lit":"NULL","z_col":"42"}"#
    );
}

#[test]
fn row_json_enforces_one_mib_bound() {
    let columns = vec!["big".to_owned()];
    let row = vec![Cell::Text("x".repeat(MAX_COPY_SQL_BYTES))];
    assert!(build_row_json(&columns, &row).is_err());
}

#[test]
fn row_insert_quotes_identifiers_handles_null_and_empty_and_falls_back() {
    let columns = vec!["id".to_owned(), "quote\"col".to_owned(), "note".to_owned()];
    let row = vec![
        Cell::Text("7".to_owned()),
        Cell::Null,
        Cell::Text("it's empty: ".to_owned()),
    ];
    let qualified = build_row_insert(Some((Some("public"), "orders")), &columns, &row)
        .expect("qualified INSERT");
    assert_eq!(
        qualified,
        "INSERT INTO \"public\".\"orders\" (\"id\", \"quote\"\"col\", \"note\") VALUES ('7', NULL, 'it''s empty: ');"
    );

    let fallback = build_row_insert(None, &["k".to_owned()], &[Cell::Text(String::new())])
        .expect("fallback INSERT");
    assert_eq!(fallback, "INSERT INTO \"table_name\" (\"k\") VALUES ('');");

    assert!(build_row_insert(None, &[], &[]).is_err());
    assert!(build_row_insert(Some((None, "bad\0tbl")), &["a".to_owned()], &[Cell::Null]).is_err());
    assert!(build_row_insert(None, &["a".to_owned()], &[Cell::Text("bad\0".to_owned())]).is_err());
}

#[test]
fn row_csv_follows_rfc4180_and_distinguishes_null_from_empty_string() {
    let columns = vec![
        "plain".to_owned(),
        "empty".to_owned(),
        "missing".to_owned(),
        "quoted,col".to_owned(),
    ];
    let row = vec![
        Cell::Text("alpha".to_owned()),
        Cell::Text(String::new()),
        Cell::Null,
        Cell::Text("a \"quote\", line1\nline2".to_owned()),
    ];
    let csv = build_row_csv(&columns, &row).expect("valid CSV");
    assert_eq!(
        csv,
        "plain,empty,missing,\"quoted,col\"\nalpha,\"\",,\"a \"\"quote\"\", line1\nline2\""
    );
    assert!(build_row_csv(&[], &[]).is_err());
    assert!(build_row_csv(&["a".to_owned()], &[Cell::Text("x\0y".to_owned())]).is_err());
}

#[test]
fn markdown_table_escapes_pipes_newlines_caps_rows_and_enforces_byte_bound() {
    let columns = vec!["id".to_owned(), "msg|hdr".to_owned(), "opt".to_owned()];
    let r1 = [
        Cell::Text("1".to_owned()),
        Cell::Text("hello | world\r\nnext".to_owned()),
        Cell::Null,
    ];
    let r2 = [
        Cell::Text("2".to_owned()),
        Cell::Text("plain".to_owned()),
        Cell::Text(String::new()),
    ];
    let rows: Vec<&[Cell]> = vec![&r1, &r2];

    let (md, count, truncated) =
        build_markdown_table(&columns, &rows, MAX_MARKDOWN_COPY_ROWS).expect("valid MD");
    assert_eq!(count, 2);
    assert!(!truncated);
    assert_eq!(
        md,
        concat!(
            "| id | msg\\|hdr | opt |\n",
            "| --- | --- | --- |\n",
            "| 1 | hello \\| world next | [null] |\n",
            "| 2 | plain |  |",
        )
    );

    let many: Vec<[Cell; 1]> = (0..205).map(|i| [Cell::Text(format!("row_{i}"))]).collect();
    let many_refs: Vec<&[Cell]> = many.iter().map(|r| &r[..]).collect();
    let (capped, included, was_truncated) =
        build_markdown_table(&["name".to_owned()], &many_refs, MAX_MARKDOWN_COPY_ROWS)
            .expect("capped MD");
    assert_eq!(included, MAX_MARKDOWN_COPY_ROWS);
    assert!(was_truncated);
    assert!(capped.contains("row_199"));
    assert!(!capped.contains("row_200"));

    let oversized = [Cell::Text("x".repeat(MAX_COPY_SQL_BYTES))];
    assert!(build_markdown_table(&["big".to_owned()], &[&oversized], 10).is_err());
}

#[test]
fn table_csv_and_json_preserve_nulls_escape_and_cap_rows() {
    let columns = vec!["id".to_owned(), "note".to_owned(), "tag,1".to_owned()];
    let r1 = [
        Cell::Text("1".to_owned()),
        Cell::Text("hello \"a\", b".to_owned()),
        Cell::Null,
    ];
    let r2 = [
        Cell::Text("2".to_owned()),
        Cell::Text(String::new()),
        Cell::Text("ok".to_owned()),
    ];
    let rows: Vec<&[Cell]> = vec![&r1, &r2];

    let (csv, csv_count, csv_trunc) = build_table_csv(&columns, &rows, 10).unwrap();
    assert_eq!(csv_count, 2);
    assert!(!csv_trunc);
    assert_eq!(
        csv,
        "id,note,\"tag,1\"\n1,\"hello \"\"a\"\", b\",\n2,\"\",ok"
    );

    let (json, json_count, json_trunc) = build_table_json(&columns, &rows, 1).unwrap();
    assert_eq!(json_count, 1);
    assert!(json_trunc);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 1);
    assert_eq!(parsed[0]["note"], "hello \"a\", b");
    assert!(parsed[0]["tag,1"].is_null());

    assert!(build_table_csv(&[], &rows, 10).is_err());
    assert!(build_table_json(&columns, &[], 10).is_err());
}

#[test]
fn column_values_and_values_cte_handle_nulls_escaping_and_caps() {
    let cells = [
        Cell::Null,
        Cell::Text("alpha".to_owned()),
        Cell::Text(String::new()),
        Cell::Text("alpha".to_owned()),
        Cell::Text("omega".to_owned()),
    ];
    let refs: Vec<&Cell> = cells.iter().collect();
    let (joined, included, truncated) = build_column_values(&refs, 3).unwrap();
    assert_eq!(joined, "alpha\n\nalpha");
    assert_eq!(included, 3);
    assert!(truncated);

    assert!(build_column_values(&[&Cell::Null], 10).is_err());
    assert!(build_column_values(&[&Cell::Text("x\0y".to_owned())], 10).is_err());

    let cols = vec!["id".to_owned(), "who's".to_owned()];
    let r1 = [
        Cell::Text("1".to_owned()),
        Cell::Text("O'Reilly".to_owned()),
    ];
    let r2 = [Cell::Text("2".to_owned()), Cell::Null];
    let (cte, cte_rows, cte_trunc) = build_values_cte(&cols, &[&r1, &r2], 10).unwrap();
    assert_eq!(cte_rows, 2);
    assert!(!cte_trunc);
    assert_eq!(
        cte,
        concat!(
            "WITH sample (\"id\", \"who's\") AS (\n",
            "    VALUES\n",
            "        ('1', 'O''Reilly'),\n",
            "        ('2', NULL)\n",
            ")\n",
            "SELECT *\n",
            "FROM sample;"
        )
    );
}

#[test]
fn quoted_column_name_and_list_escape_identifiers_and_reject_invalid_inputs() {
    assert_eq!(
        build_quoted_column_name("Order \"Id\"").unwrap(),
        "\"Order \"\"Id\"\"\""
    );
    assert!(build_quoted_column_name("").is_err());
    assert!(build_quoted_column_name("bad\0col").is_err());

    let cols = vec![
        "id".to_owned(),
        "user name".to_owned(),
        "o\"quote".to_owned(),
    ];
    assert_eq!(
        build_quoted_column_list(&cols).unwrap(),
        "\"id\", \"user name\", \"o\"\"quote\""
    );
    assert!(build_quoted_column_list(&[]).is_err());
    assert!(build_quoted_column_list(&["ok".to_owned(), "bad\0".to_owned()]).is_err());
}

#[test]
fn cell_sql_literal_and_order_by_clause_escape_safely_and_refuse_invalid() {
    assert_eq!(build_cell_sql_literal(&Cell::Null).unwrap(), "NULL");
    assert_eq!(
        build_cell_sql_literal(&Cell::Text("".to_owned())).unwrap(),
        "''"
    );
    assert_eq!(
        build_cell_sql_literal(&Cell::Text("O'Reilly".to_owned())).unwrap(),
        "'O''Reilly'"
    );
    assert!(build_cell_sql_literal(&Cell::Text("bad\0".to_owned())).is_err());
    assert!(build_cell_sql_literal(&Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1))).is_err());

    assert_eq!(
        build_order_by_clause("total \"amount\"", true).unwrap(),
        "ORDER BY \"total \"\"amount\"\"\" ASC NULLS LAST"
    );
    assert_eq!(
        build_order_by_clause("created_at", false).unwrap(),
        "ORDER BY \"created_at\" DESC NULLS LAST"
    );
    assert!(build_order_by_clause("", true).is_err());
    assert!(build_order_by_clause("bad\0", false).is_err());
}

#[test]
fn table_tsv_row_where_and_row_jsonb_literal_escape_safely() {
    let cols = vec![
        "id".to_owned(),
        "user \"name\"".to_owned(),
        "note".to_owned(),
    ];
    let r1 = [
        Cell::Text("1".to_owned()),
        Cell::Text("O'Reilly\tLine1\r\nLine2".to_owned()),
        Cell::Null,
    ];
    let r2 = [
        Cell::Text("2".to_owned()),
        Cell::Text("clean".to_owned()),
        Cell::Text("".to_owned()),
    ];

    let (tsv, included, truncated) = build_table_tsv(&cols, &[&r1, &r2], 1).unwrap();
    assert_eq!(included, 1);
    assert!(truncated);
    assert_eq!(tsv, "id\tuser \"name\"\tnote\n1\tO'Reilly Line1 Line2\t");
    assert!(build_table_tsv(&[], &[&r1], 10).is_err());
    assert!(build_table_tsv(&cols, &[&r1], 0).is_err());
    assert!(build_table_tsv(&cols, &[&[Cell::Text("a\0b".to_owned())]], 10).is_err());

    let row_where = build_row_where_clause(&cols, &r1).unwrap();
    assert_eq!(
        row_where,
        "WHERE \"id\" = '1'\n  AND \"user \"\"name\"\"\" = 'O''Reilly\tLine1\r\nLine2'\n  AND \"note\" IS NULL"
    );
    assert!(build_row_where_clause(&[], &r1).is_err());
    assert!(build_row_where_clause(&cols, &[Cell::Text("bad\0".to_owned())]).is_err());

    let row_jsonb = build_row_jsonb_literal(&cols, &r1).unwrap();
    assert!(row_jsonb.ends_with("::jsonb"), "{row_jsonb}");
    assert!(row_jsonb.contains("''"));
    assert!(row_jsonb.contains("\"note\":null"));
    assert!(build_row_jsonb_literal(&[], &r1).is_err());
    assert!(build_row_jsonb_literal(&["bad\0".to_owned()], &[Cell::Null]).is_err());
    assert!(build_row_jsonb_literal(&cols, &[Cell::Text("bad\0".to_owned())]).is_err());
}

#[test]
fn table_ndjson_insert_array_literal_and_row_update_escape_and_bound_cleanly() {
    let cols = vec![
        "id".to_owned(),
        "tag \"name\"".to_owned(),
        "note".to_owned(),
    ];
    let r1 = [
        Cell::Text("1".to_owned()),
        Cell::Text("O'Reilly".to_owned()),
        Cell::Null,
    ];
    let r2 = [
        Cell::Text("2".to_owned()),
        Cell::Text("alpha".to_owned()),
        Cell::Text("line1\nline2".to_owned()),
    ];

    let (ndjson, included, truncated) = build_table_ndjson(&cols, &[&r1, &r2], 1).unwrap();
    assert_eq!(included, 1);
    assert!(truncated);
    assert_eq!(
        ndjson,
        r#"{"id":"1","note":null,"tag \"name\"":"O'Reilly"}"#
    );
    assert!(build_table_ndjson(&[], &[&r1], 10).is_err());
    assert!(build_table_ndjson(&cols, &[&r1], 0).is_err());
    assert!(build_table_ndjson(&["bad\0".to_owned()], &[&r1], 10).is_err());

    let (insert_sql, ins_rows, ins_trunc) = build_table_insert_sql(
        Some((Some("Analytics"), "o'connor")),
        &cols,
        &[&r1, &r2],
        10,
    )
    .unwrap();
    assert_eq!(ins_rows, 2);
    assert!(!ins_trunc);
    assert_eq!(
        insert_sql,
        "INSERT INTO \"Analytics\".\"o'connor\" (\"id\", \"tag \"\"name\"\"\", \"note\")\n\
         VALUES\n  ('1', 'O''Reilly', NULL),\n  ('2', 'alpha', 'line1\nline2');"
    );
    assert!(build_table_insert_sql(None, &cols, &[&r1], 0).is_err());
    assert!(build_table_insert_sql(Some((Some("bad\0"), "t")), &cols, &[&r1], 10).is_err());

    let cells = [
        &Cell::Null,
        &Cell::Text("O'Reilly".to_owned()),
        &Cell::Text("O'Reilly".to_owned()),
        &Cell::Text("alpha".to_owned()),
        &Cell::Text("beta".to_owned()),
    ];
    let (array_sql, arr_count, arr_trunc) = build_column_array_literal(&cells, 2).unwrap();
    assert_eq!(arr_count, 2);
    assert!(arr_trunc);
    assert_eq!(array_sql, "ARRAY['O''Reilly', 'alpha']");
    assert!(build_column_array_literal(&cells, 0).is_err());
    assert!(build_column_array_literal(&[&Cell::Null], 5).is_err());
    assert!(build_column_array_literal(&[&Cell::Text("bad\0".to_owned())], 5).is_err());

    let update_sql =
        build_row_update_sql(Some((Some("Analytics"), "o'connor")), &cols, &r1, &[0]).unwrap();
    assert_eq!(
        update_sql,
        "UPDATE \"Analytics\".\"o'connor\"\nSET \"tag \"\"name\"\"\" = 'O''Reilly',\n    \"note\" = NULL\nWHERE \"id\" = '1';"
    );
    let single_update =
        build_row_update_sql(None, &["only_col".to_owned()], &[Cell::Null], &[0]).unwrap();
    assert_eq!(
        single_update,
        "UPDATE \"table_name\"\nSET \"only_col\" = NULL\nWHERE \"only_col\" IS NULL;"
    );
    assert!(build_row_update_sql(None, &cols, &r1, &[9]).is_err());
    assert!(build_row_update_sql(None, &[], &r1, &[0]).is_err());

    let delete_sql =
        build_row_delete_sql(Some((Some("Analytics"), "o'connor")), &cols, &r1, &[0]).unwrap();
    assert_eq!(
        delete_sql,
        "DELETE FROM \"Analytics\".\"o'connor\"\nWHERE \"id\" = '1';"
    );
    let delete_null = build_row_delete_sql(None, &cols, &[Cell::Null], &[0]).unwrap();
    assert_eq!(
        delete_null,
        "DELETE FROM \"table_name\"\nWHERE \"id\" IS NULL;"
    );
    assert!(build_row_delete_sql(None, &cols, &r1, &[9]).is_err());
    assert!(build_row_delete_sql(None, &[], &r1, &[0]).is_err());

    let upsert_sql =
        build_row_upsert_sql(Some((Some("Analytics"), "o'connor")), &cols, &r1, 0).unwrap();
    assert_eq!(
        upsert_sql,
        "INSERT INTO \"Analytics\".\"o'connor\" (\"id\", \"tag \"\"name\"\"\", \"note\")\nVALUES ('1', 'O''Reilly', NULL)\nON CONFLICT (\"id\") DO UPDATE\nSET \"tag \"\"name\"\"\" = EXCLUDED.\"tag \"\"name\"\"\",\n    \"note\" = EXCLUDED.\"note\";"
    );
    let single_upsert =
        build_row_upsert_sql(None, &["id".to_owned()], &[Cell::Text("7".to_owned())], 0).unwrap();
    assert_eq!(
        single_upsert,
        "INSERT INTO \"table_name\" (\"id\")\nVALUES ('7')\nON CONFLICT (\"id\") DO NOTHING;"
    );
    assert!(build_row_upsert_sql(None, &cols, &r1, 9).is_err());
    assert!(build_row_upsert_sql(None, &[], &r1, 0).is_err());

    let (distinct_vals, dist_count, dist_trunc) = build_column_distinct_values(&cells, 2).unwrap();
    assert_eq!(dist_count, 2);
    assert!(dist_trunc);
    assert_eq!(distinct_vals, "O'Reilly\nalpha");
    assert!(build_column_distinct_values(&cells, 0).is_err());
    assert!(build_column_distinct_values(&[&Cell::Null], 5).is_err());
    assert!(build_column_distinct_values(&[&Cell::Text("bad\0".to_owned())], 5).is_err());

    let tsv_row = build_row_tsv(
        &cols,
        &[
            Cell::Text("1".to_owned()),
            Cell::Text("a\tb".to_owned()),
            Cell::Text("line1\r\nline2".to_owned()),
        ],
    )
    .unwrap();
    assert_eq!(tsv_row, "id\ttag \"name\"\tnote\n1\ta b\tline1 line2");
    assert!(build_row_tsv(&[], &r1).is_err());
    assert!(build_row_tsv(&cols, &[Cell::Text("bad\0".to_owned())]).is_err());
}

#[test]
fn column_any_not_in_and_row_yaml_quote_escape_and_validate() {
    let col = "tag \"name\"";
    let c_alpha = Cell::Text("alpha".to_owned());
    let c_oreilly = Cell::Text("O'Reilly".to_owned());
    let c_beta = Cell::Text("beta".to_owned());
    let cells = vec![&c_alpha, &Cell::Null, &c_oreilly, &c_alpha, &c_beta];

    let (any_sql, any_count, any_trunc) = build_column_any_clause(col, &cells, 2).unwrap();
    assert_eq!(any_count, 2);
    assert!(any_trunc);
    assert_eq!(
        any_sql,
        "\"tag \"\"name\"\"\" = ANY(ARRAY['alpha', 'O''Reilly'])"
    );
    assert!(build_column_any_clause("", &cells, 5).is_err());
    assert!(build_column_any_clause("bad\0", &cells, 5).is_err());
    assert!(build_column_any_clause(col, &[&Cell::Null], 5).is_err());

    let (not_in_sql, not_in_count, not_in_trunc) =
        build_column_not_in_list(col, &cells, 2).unwrap();
    assert_eq!(not_in_count, 2);
    assert!(not_in_trunc);
    assert_eq!(
        not_in_sql,
        "\"tag \"\"name\"\"\" NOT IN ('alpha', 'O''Reilly')"
    );
    assert!(build_column_not_in_list("", &cells, 5).is_err());
    assert!(build_column_not_in_list("bad\0", &cells, 5).is_err());
    assert!(build_column_not_in_list(col, &cells, 0).is_err());

    let yaml = build_row_yaml(
        &[
            "id".to_owned(),
            "flag".to_owned(),
            "tag \"name\"".to_owned(),
            "note".to_owned(),
            "missing".to_owned(),
        ],
        &[
            Cell::Text("42".to_owned()),
            Cell::Text("true".to_owned()),
            Cell::Text("hello: world\nnext".to_owned()),
            Cell::Text("plain_ok".to_owned()),
            Cell::Null,
        ],
    )
    .unwrap();
    assert_eq!(
        yaml,
        "id: \"42\"\nflag: \"true\"\n\"tag \\\"name\\\"\": \"hello: world\\nnext\"\nnote: plain_ok\nmissing: null"
    );
    assert!(build_row_yaml(&[], &[]).is_err());
    assert!(build_row_yaml(&["bad\0".to_owned()], &[Cell::Null]).is_err());
    assert!(build_row_yaml(&["id".to_owned()], &[Cell::Text("bad\0".to_owned())]).is_err());
}

#[test]
fn column_not_any_negated_where_table_yaml_and_column_json_array_validate_and_cap() {
    let col = "tag \"name\"";
    let c_alpha = Cell::Text("alpha".to_owned());
    let c_oreilly = Cell::Text("O'Reilly".to_owned());
    let c_beta = Cell::Text("beta".to_owned());
    let cells = vec![&c_alpha, &Cell::Null, &c_oreilly, &c_alpha, &c_beta];

    let (not_any_sql, not_any_count, not_any_trunc) =
        build_column_not_any_clause(col, &cells, 2).unwrap();
    assert_eq!(not_any_count, 2);
    assert!(not_any_trunc);
    assert_eq!(
        not_any_sql,
        "\"tag \"\"name\"\"\" <> ALL(ARRAY['alpha', 'O''Reilly'])"
    );
    assert!(build_column_not_any_clause("", &cells, 5).is_err());
    assert!(build_column_not_any_clause("bad\0", &cells, 5).is_err());
    assert!(build_column_not_any_clause(col, &[&Cell::Null], 5).is_err());
    assert!(build_column_not_any_clause(col, &cells, 0).is_err());
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES));
    assert!(build_column_not_any_clause("c", &[&oversized_cell], 5).is_err());

    assert_eq!(
        build_not_where_clause(col, &c_oreilly),
        Ok("WHERE \"tag \"\"name\"\"\" <> 'O''Reilly'".to_owned())
    );
    assert_eq!(
        build_not_where_clause("empty_col", &Cell::Text(String::new())),
        Ok("WHERE \"empty_col\" <> ''".to_owned())
    );
    assert_eq!(
        build_not_where_clause("note", &Cell::Null),
        Ok("WHERE \"note\" IS NOT NULL".to_owned())
    );
    assert!(build_not_where_clause("", &Cell::Null).is_err());
    assert!(build_not_where_clause("bad\0", &Cell::Null).is_err());
    assert!(build_not_where_clause("c", &Cell::Text("bad\0".to_owned())).is_err());
    assert!(build_not_where_clause("c", &oversized_cell).is_err());

    let yaml_cols = vec![
        "id".to_owned(),
        "flag".to_owned(),
        "tag \"name\"".to_owned(),
        "note".to_owned(),
    ];
    let row_one = vec![
        Cell::Text("42".to_owned()),
        Cell::Text("true".to_owned()),
        Cell::Text("hello: world\nnext".to_owned()),
        Cell::Text("plain_ok".to_owned()),
    ];
    let row_two = vec![Cell::Text("43".to_owned()), Cell::Null];
    let row_three = vec![Cell::Text("44".to_owned())];
    let rows = vec![row_one.as_slice(), row_two.as_slice(), row_three.as_slice()];

    let (table_yaml, yaml_rows, yaml_trunc) = build_table_yaml(&yaml_cols, &rows, 2).unwrap();
    assert_eq!(yaml_rows, 2);
    assert!(yaml_trunc);
    assert_eq!(
        table_yaml,
        "- id: \"42\"\n  flag: \"true\"\n  \"tag \\\"name\\\"\": \"hello: world\\nnext\"\n  note: plain_ok\n- id: \"43\"\n  flag: null\n  \"tag \\\"name\\\"\": null\n  note: null"
    );
    assert!(build_table_yaml(&yaml_cols, &rows, 0).is_err());
    assert!(build_table_yaml(&[], &rows, 5).is_err());
    assert!(build_table_yaml(&yaml_cols, &[], 5).is_err());
    assert!(build_table_yaml(&["bad\0".to_owned()], &[row_two.as_slice()], 5).is_err());
    let nul_row = [Cell::Text("bad\0".to_owned())];
    assert!(build_table_yaml(&["id".to_owned()], &[nul_row.as_slice()], 5).is_err());
    let oversized_row = [oversized_cell.clone()];
    assert!(build_table_yaml(&["id".to_owned()], &[oversized_row.as_slice()], 5).is_err());

    let c_escaped = Cell::Text("line1\n\"quoted\"\\tail".to_owned());
    let json_cells = vec![&c_alpha, &Cell::Null, &c_oreilly, &c_alpha, &c_escaped];
    let (json_array, json_count, json_trunc) = build_column_json_array(&json_cells, 4).unwrap();
    assert_eq!(json_count, 4);
    assert!(json_trunc);
    assert_eq!(json_array, "[\"alpha\",null,\"O'Reilly\",\"alpha\"]");

    let (full_json, full_count, full_trunc) = build_column_json_array(&json_cells, 10).unwrap();
    assert_eq!(full_count, 5);
    assert!(!full_trunc);
    let parsed: Vec<Option<String>> = serde_json::from_str(&full_json).expect("valid JSON array");
    assert_eq!(
        parsed,
        vec![
            Some("alpha".to_owned()),
            None,
            Some("O'Reilly".to_owned()),
            Some("alpha".to_owned()),
            Some("line1\n\"quoted\"\\tail".to_owned()),
        ]
    );
    assert!(build_column_json_array(&json_cells, 0).is_err());
    assert!(build_column_json_array(&[], 5).is_err());
    assert!(build_column_json_array(&[&Cell::Text("bad\0".to_owned())], 5).is_err());
    assert!(build_column_json_array(&[&oversized_cell], 5).is_err());
}

#[test]
fn cell_ilike_unnest_cte_columnar_json_and_sql_literals_build_and_reject_safely() {
    let ilike_cell = Cell::Text("100%_A\\B's".to_owned());
    assert_eq!(
        build_cell_ilike_clause("tag \"name\"", &ilike_cell),
        Ok(
            "WHERE \"tag \"\"name\"\"\" ILIKE E'%100\\\\%\\\\_A\\\\\\\\B''s%' ESCAPE E'\\\\'"
                .to_owned()
        )
    );
    assert!(build_cell_ilike_clause("note", &Cell::Null).is_err());
    assert!(build_cell_ilike_clause("note", &Cell::Text(String::new())).is_err());
    assert!(build_cell_ilike_clause("", &ilike_cell).is_err());
    assert!(build_cell_ilike_clause("bad\0", &ilike_cell).is_err());
    assert!(build_cell_ilike_clause("note", &Cell::Text("bad\0".to_owned())).is_err());
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES));
    assert!(build_cell_ilike_clause("note", &oversized_cell).is_err());

    let c_alpha = Cell::Text("alpha".to_owned());
    let c_oreilly = Cell::Text("O'Reilly".to_owned());
    let c_beta = Cell::Text("beta".to_owned());
    let cells = vec![&c_alpha, &Cell::Null, &c_oreilly, &c_alpha, &c_beta];

    let (unnest_sql, unnest_count, unnest_trunc) =
        build_column_unnest_cte("tag \"name\"", &cells, 2).unwrap();
    assert_eq!(unnest_count, 2);
    assert!(unnest_trunc);
    assert_eq!(
        unnest_sql,
        "WITH vals(\"tag \"\"name\"\"\") AS (\n    SELECT * FROM unnest(ARRAY['alpha', 'O''Reilly'])\n)\nSELECT * FROM vals;"
    );
    assert!(build_column_unnest_cte("", &cells, 5).is_err());
    assert!(build_column_unnest_cte("bad\0", &cells, 5).is_err());
    assert!(build_column_unnest_cte("c", &[&Cell::Null], 5).is_err());
    assert!(build_column_unnest_cte("c", &cells, 0).is_err());
    assert!(build_column_unnest_cte("c", &[&oversized_cell], 5).is_err());

    let cols = vec!["id".to_owned(), "note".to_owned()];
    let row_one = vec![Cell::Text("1".to_owned()), Cell::Text("ok".to_owned())];
    let row_two = vec![Cell::Text("2".to_owned()), Cell::Null];
    let row_three = vec![Cell::Text("3".to_owned()), Cell::Text("skip".to_owned())];
    let rows = vec![row_one.as_slice(), row_two.as_slice(), row_three.as_slice()];
    let (col_json, included_rows, col_trunc) = build_table_columnar_json(&cols, &rows, 2).unwrap();
    assert_eq!(included_rows, 2);
    assert!(col_trunc);
    let parsed: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&col_json).expect("valid columnar JSON");
    assert_eq!(parsed.get("id"), Some(&serde_json::json!(["1", "2"])));
    assert_eq!(parsed.get("note"), Some(&serde_json::json!(["ok", null])));
    assert!(build_table_columnar_json(&cols, &rows, 0).is_err());
    assert!(build_table_columnar_json(&[], &rows, 5).is_err());
    assert!(build_table_columnar_json(&cols, &[], 5).is_err());
    assert!(build_table_columnar_json(&[String::new()], &[row_two.as_slice()], 5).is_err());
    assert!(build_table_columnar_json(&["bad\0".to_owned()], &[row_two.as_slice()], 5).is_err());
    let nul_row = [Cell::Text("bad\0".to_owned())];
    assert!(build_table_columnar_json(&["id".to_owned()], &[nul_row.as_slice()], 5).is_err());
    let oversized_row = [oversized_cell.clone()];
    assert!(build_table_columnar_json(&["id".to_owned()], &[oversized_row.as_slice()], 5).is_err());

    let (literals, lit_count, lit_trunc) = build_column_sql_literals(&cells, 2).unwrap();
    assert_eq!(lit_count, 2);
    assert!(lit_trunc);
    assert_eq!(literals, "'alpha', 'O''Reilly'");
    assert!(build_column_sql_literals(&cells, 0).is_err());
    assert!(build_column_sql_literals(&[&Cell::Null], 5).is_err());
    assert!(build_column_sql_literals(&[&Cell::Text("bad\0".to_owned())], 5).is_err());
    assert!(build_column_sql_literals(&[&oversized_cell], 5).is_err());
}

#[test]
fn cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_escape_and_bound() {
    let cell = Cell::Text("100%_A\\B's".to_owned());
    assert_eq!(
        build_cell_not_ilike_clause("tag \"name\"", &cell),
        Ok(
            "WHERE \"tag \"\"name\"\"\" NOT ILIKE E'%100\\\\%\\\\_A\\\\\\\\B''s%' ESCAPE E'\\\\'"
                .to_owned()
        )
    );
    assert!(build_cell_not_ilike_clause("note", &Cell::Null).is_err());
    assert!(build_cell_not_ilike_clause("note", &Cell::Text(String::new())).is_err());
    assert!(build_cell_not_ilike_clause("", &cell).is_err());
    assert!(build_cell_not_ilike_clause("bad\0", &cell).is_err());
    assert!(build_cell_not_ilike_clause("note", &Cell::Text("bad\0".to_owned())).is_err());
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES));
    assert!(build_cell_not_ilike_clause("note", &oversized_cell).is_err());

    let c_alpha = Cell::Text("alpha".to_owned());
    let c_oreilly = Cell::Text("O'Reilly".to_owned());
    let c_beta = Cell::Text("beta\nline".to_owned());
    let cells = vec![&c_alpha, &Cell::Null, &c_oreilly, &c_alpha, &c_beta];

    let (values_sql, values_count, values_trunc) =
        build_column_values_cte("tag \"name\"", &cells, 2).unwrap();
    assert_eq!(values_count, 2);
    assert!(values_trunc);
    assert_eq!(
        values_sql,
        "WITH vals(\"tag \"\"name\"\"\") AS (\n    VALUES ('alpha'), ('O''Reilly')\n)\nSELECT * FROM vals;"
    );
    assert!(build_column_values_cte("", &cells, 5).is_err());
    assert!(build_column_values_cte("bad\0", &cells, 5).is_err());
    assert!(build_column_values_cte("c", &[&Cell::Null], 5).is_err());
    assert!(build_column_values_cte("c", &cells, 0).is_err());
    assert!(build_column_values_cte("c", &[&oversized_cell], 5).is_err());

    let cols = vec!["id".to_owned(), "a<b&\"c\"".to_owned()];
    let row_one = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("<ok & 'hi'>".to_owned()),
    ];
    let row_two = vec![Cell::Text("2".to_owned()), Cell::Null];
    let row_three = vec![Cell::Text("3".to_owned()), Cell::Text("skip".to_owned())];
    let rows = vec![row_one.as_slice(), row_two.as_slice(), row_three.as_slice()];
    let (html, included_rows, html_trunc) = build_table_html(&cols, &rows, 2).unwrap();
    assert_eq!(included_rows, 2);
    assert!(html_trunc);
    assert!(html.contains("<th>a&lt;b&amp;&quot;c&quot;</th>"), "{html}");
    assert!(
        html.contains("<td>&lt;ok &amp; &#39;hi&#39;&gt;</td>"),
        "{html}"
    );
    assert!(html.contains("<td><em>NULL</em></td>"), "{html}");
    assert!(!html.contains("skip"), "{html}");
    assert!(build_table_html(&cols, &rows, 0).is_err());
    assert!(build_table_html(&[], &rows, 5).is_err());
    assert!(build_table_html(&cols, &[], 5).is_err());
    assert!(build_table_html(&[String::new()], &[row_two.as_slice()], 5).is_err());
    assert!(build_table_html(&["bad\0".to_owned()], &[row_two.as_slice()], 5).is_err());
    let nul_row = [Cell::Text("bad\0".to_owned())];
    assert!(build_table_html(&["id".to_owned()], &[nul_row.as_slice()], 5).is_err());
    let oversized_row = [oversized_cell.clone()];
    assert!(build_table_html(&["id".to_owned()], &[oversized_row.as_slice()], 5).is_err());

    let (md_list, md_count, md_trunc) = build_column_markdown_list(&cells, 5).unwrap();
    assert_eq!(md_count, 3);
    assert!(!md_trunc);
    assert_eq!(md_list, "- alpha\n- O'Reilly\n- beta line");
    let (_, trunc_count, trunc_flag) = build_column_markdown_list(&cells, 2).unwrap();
    assert_eq!(trunc_count, 2);
    assert!(trunc_flag);
    assert!(build_column_markdown_list(&cells, 0).is_err());
    assert!(build_column_markdown_list(&[&Cell::Null], 5).is_err());
    assert!(build_column_markdown_list(&[&Cell::Text("bad\0".to_owned())], 5).is_err());
    assert!(build_column_markdown_list(&[&oversized_cell], 5).is_err());
}

#[test]
fn cell_is_not_distinct_column_between_row_html_and_table_sql_values_work_and_bound() {
    let text = Cell::Text("O'Reilly".to_owned());
    assert_eq!(
        build_cell_is_not_distinct_clause("tag\"name", &text),
        Ok("WHERE \"tag\"\"name\" IS NOT DISTINCT FROM 'O''Reilly'".to_owned())
    );
    assert_eq!(
        build_cell_is_not_distinct_clause("tag", &Cell::Null),
        Ok("WHERE \"tag\" IS NOT DISTINCT FROM NULL".to_owned())
    );
    assert!(build_cell_is_not_distinct_clause("", &text).is_err());
    assert!(build_cell_is_not_distinct_clause("bad\0", &text).is_err());
    assert!(build_cell_is_not_distinct_clause("tag", &Cell::Text("a\0b".to_owned())).is_err());
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1));
    assert!(build_cell_is_not_distinct_clause("tag", &oversized_cell).is_err());

    let n2 = Cell::Text("2".to_owned());
    let n10 = Cell::Text("10".to_owned());
    let n5 = Cell::Text("5".to_owned());
    let num_cells = [&n10, &Cell::Null, &n2, &n5];
    let (between_num, num_count, num_trunc) =
        build_column_between_clause("qty", &num_cells, 2).unwrap();
    assert_eq!(num_count, 2);
    assert!(num_trunc);
    assert_eq!(between_num, "WHERE \"qty\" BETWEEN '2' AND '10'");

    let infinite = Cell::Text("Infinity".to_owned());
    let (with_infinity, _, _) =
        build_column_between_clause("qty", &[&n10, &infinite, &n2], 5).unwrap();
    assert_eq!(with_infinity, "WHERE \"qty\" BETWEEN '2' AND 'Infinity'");

    let a = Cell::Text("beta".to_owned());
    let b = Cell::Text("alpha'1".to_owned());
    let str_cells = [&a, &b];
    let (between_str, str_count, str_trunc) =
        build_column_between_clause("label", &str_cells, 5).unwrap();
    assert_eq!(str_count, 2);
    assert!(!str_trunc);
    assert_eq!(between_str, "WHERE \"label\" BETWEEN 'alpha''1' AND 'beta'");
    assert!(build_column_between_clause("", &str_cells, 5).is_err());
    assert!(build_column_between_clause("label", &str_cells, 0).is_err());
    assert!(build_column_between_clause("label", &[&Cell::Null], 5).is_err());
    assert!(build_column_between_clause("label", &[&oversized_cell], 5).is_err());

    let cols = vec!["a<b".to_owned(), "note\"1".to_owned()];
    let row = vec![Cell::Text("<script>&'".to_owned()), Cell::Null];
    let row_html = build_row_html(&cols, &row).unwrap();
    assert!(row_html.starts_with("<table>\n<thead><tr><th>Column</th><th>Value</th></tr></thead>"));
    assert!(
        row_html.contains("<tr><th>a&lt;b</th><td>&lt;script&gt;&amp;&#39;</td></tr>"),
        "{row_html}"
    );
    assert!(
        row_html.contains("<tr><th>note&quot;1</th><td><em>NULL</em></td></tr>"),
        "{row_html}"
    );
    assert!(build_row_html(&[], &row).is_err());
    assert!(build_row_html(&[String::new()], &row).is_err());
    assert!(build_row_html(&["a".to_owned()], std::slice::from_ref(&oversized_cell)).is_err());

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("O'Reilly".to_owned()),
    ];
    let r2 = vec![Cell::Text("2".to_owned()), Cell::Null];
    let r3 = vec![Cell::Text("3".to_owned()), Cell::Text("skip".to_owned())];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (vals, vals_count, vals_trunc) = build_table_sql_values(&cols, &rows, 2).unwrap();
    assert_eq!(vals_count, 2);
    assert!(vals_trunc);
    assert_eq!(vals, "VALUES ('1', 'O''Reilly'),\n       ('2', NULL)");
    assert!(build_table_sql_values(&cols, &rows, 0).is_err());
    assert!(build_table_sql_values(&[], &rows, 5).is_err());
    assert!(build_table_sql_values(&cols, &[], 5).is_err());
    assert!(build_table_sql_values(&["a".to_owned()], &[&[oversized_cell]], 5).is_err());
}

#[test]
fn cell_is_distinct_column_not_between_row_toml_and_table_toml_work_and_bound() {
    let text = Cell::Text("O'Reilly".to_owned());
    assert_eq!(
        build_cell_is_distinct_clause("tag\"name", &text),
        Ok("WHERE \"tag\"\"name\" IS DISTINCT FROM 'O''Reilly'".to_owned())
    );
    assert_eq!(
        build_cell_is_distinct_clause("tag", &Cell::Null),
        Ok("WHERE \"tag\" IS DISTINCT FROM NULL".to_owned())
    );
    assert!(build_cell_is_distinct_clause("", &text).is_err());
    assert!(build_cell_is_distinct_clause("bad\0", &text).is_err());
    assert!(build_cell_is_distinct_clause("tag", &Cell::Text("a\0b".to_owned())).is_err());
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1));
    assert!(build_cell_is_distinct_clause("tag", &oversized_cell).is_err());

    let n2 = Cell::Text("2".to_owned());
    let n10 = Cell::Text("10".to_owned());
    let n5 = Cell::Text("5".to_owned());
    let num_cells = [&n10, &Cell::Null, &n2, &n5];
    let (not_between_num, num_count, num_trunc) =
        build_column_not_between_clause("qty", &num_cells, 2).unwrap();
    assert_eq!(num_count, 2);
    assert!(num_trunc);
    assert_eq!(not_between_num, "WHERE \"qty\" NOT BETWEEN '2' AND '10'");

    let a = Cell::Text("beta".to_owned());
    let b = Cell::Text("alpha'1".to_owned());
    let str_cells = [&a, &b];
    let (not_between_str, str_count, str_trunc) =
        build_column_not_between_clause("label", &str_cells, 5).unwrap();
    assert_eq!(str_count, 2);
    assert!(!str_trunc);
    assert_eq!(
        not_between_str,
        "WHERE \"label\" NOT BETWEEN 'alpha''1' AND 'beta'"
    );
    assert!(build_column_not_between_clause("", &str_cells, 5).is_err());
    assert!(build_column_not_between_clause("label", &str_cells, 0).is_err());
    assert!(build_column_not_between_clause("label", &[&Cell::Null], 5).is_err());
    assert!(build_column_not_between_clause("label", &[&oversized_cell], 5).is_err());

    let cols = vec![
        "order_id".to_owned(),
        "customer name".to_owned(),
        "note".to_owned(),
    ];
    let row = vec![
        Cell::Text("42".to_owned()),
        Cell::Text("a\"b\\c\nline\t\x08\x0c\r\x1f".to_owned()),
        Cell::Null,
    ];
    let row_toml = build_row_toml(&cols, &row).unwrap();
    assert!(row_toml.contains("# note = null"), "{row_toml}");
    let parsed_row: toml::Value = toml::from_str(&row_toml).expect("valid row TOML");
    assert_eq!(
        parsed_row.get("order_id").and_then(|v| v.as_str()),
        Some("42")
    );
    assert_eq!(
        parsed_row.get("customer name").and_then(|v| v.as_str()),
        Some("a\"b\\c\nline\t\x08\x0c\r\x1f")
    );
    assert!(parsed_row.get("note").is_none());
    assert!(build_row_toml(&[], &row).is_err());
    assert!(build_row_toml(&[String::new()], &row).is_err());
    assert!(build_row_toml(&["a".to_owned()], std::slice::from_ref(&oversized_cell)).is_err());

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let r2 = vec![
        Cell::Text("2".to_owned()),
        Cell::Text("Bob\n".to_owned()),
        Cell::Null,
    ];
    let r3 = vec![
        Cell::Text("3".to_owned()),
        Cell::Text("Skip".to_owned()),
        Cell::Text("x".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (table_toml, toml_count, toml_trunc) = build_table_toml(&cols, &rows, 2).unwrap();
    assert_eq!(toml_count, 2);
    assert!(toml_trunc);
    assert!(table_toml.contains("# note = null"), "{table_toml}");
    let parsed_table: toml::Value = toml::from_str(&table_toml).expect("valid table TOML");
    let array = parsed_table
        .get("rows")
        .and_then(|v| v.as_array())
        .expect("rows array");
    assert_eq!(array.len(), 2);
    assert_eq!(
        array[1].get("customer name").and_then(|v| v.as_str()),
        Some("Bob\n")
    );
    assert!(build_table_toml(&cols, &rows, 0).is_err());
    assert!(build_table_toml(&[], &rows, 5).is_err());
    assert!(build_table_toml(&cols, &[], 5).is_err());
    assert!(build_table_toml(&["a".to_owned()], &[&[oversized_cell]], 5).is_err());
}

#[test]
fn cell_gte_lte_row_xml_and_table_xml_validate_escape_and_bound() {
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1));

    assert_eq!(
        build_cell_gte_clause("o\"id", &Cell::Text("42'a".to_owned())).unwrap(),
        "WHERE \"o\"\"id\" >= '42''a'"
    );
    assert_eq!(
        build_cell_lte_clause("o\"id", &Cell::Text("99'z".to_owned())).unwrap(),
        "WHERE \"o\"\"id\" <= '99''z'"
    );
    assert!(build_cell_gte_clause("", &Cell::Text("1".to_owned())).is_err());
    assert!(build_cell_lte_clause("a\0b", &Cell::Text("1".to_owned())).is_err());
    assert!(build_cell_gte_clause("o\"id", &Cell::Null).is_err());
    assert!(build_cell_lte_clause("o\"id", &Cell::Null).is_err());
    assert!(build_cell_gte_clause("o\"id", &Cell::Text("bad\0val".to_owned())).is_err());
    assert!(build_cell_lte_clause("o\"id", &oversized_cell).is_err());

    let cols = vec!["a&b".to_owned(), "quote'col".to_owned(), "note".to_owned()];
    let row = vec![
        Cell::Text("<tag val=\"x&y\">'hi'</tag>".to_owned()),
        Cell::Text("\x1b[31mred".to_owned()),
        Cell::Null,
    ];
    let row_xml = build_row_xml(&cols, &row).unwrap();
    assert!(row_xml.starts_with("<row>\n"), "{row_xml}");
    assert!(row_xml.ends_with("\n</row>"), "{row_xml}");
    assert!(
        row_xml.contains(
            "<column name=\"a&amp;b\">&lt;tag val=&quot;x&amp;y&quot;&gt;&apos;hi&apos;&lt;/tag&gt;</column>"
        ),
        "{row_xml}"
    );
    assert!(row_xml.contains("name=\"quote&apos;col\""), "{row_xml}");
    assert!(!row_xml.contains('\x1b'), "{row_xml}");
    assert!(
        row_xml.contains("<column name=\"note\" null=\"true\"/>"),
        "{row_xml}"
    );
    assert!(build_row_xml(&[], &row).is_err());
    assert!(build_row_xml(&[String::new()], &row).is_err());
    assert!(build_row_xml(&["a\0b".to_owned()], &row).is_err());
    assert!(build_row_xml(&["a".to_owned()], &[Cell::Text("a\0b".to_owned())]).is_err());
    assert!(build_row_xml(&["a".to_owned()], std::slice::from_ref(&oversized_cell)).is_err());

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let r2 = vec![
        Cell::Text("2".to_owned()),
        Cell::Text("Bob".to_owned()),
        Cell::Null,
    ];
    let r3 = vec![
        Cell::Text("3".to_owned()),
        Cell::Text("Skip".to_owned()),
        Cell::Text("x".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (table_xml, xml_count, xml_trunc) = build_table_xml(&cols, &rows, 2).unwrap();
    assert_eq!(xml_count, 2);
    assert!(xml_trunc);
    assert!(table_xml.starts_with("<table>\n  <row>\n"), "{table_xml}");
    assert!(table_xml.ends_with("\n  </row>\n</table>"), "{table_xml}");
    assert!(
        table_xml.contains("<column name=\"note\" null=\"true\"/>"),
        "{table_xml}"
    );
    assert!(!table_xml.contains("Skip"), "{table_xml}");
    assert!(build_table_xml(&cols, &rows, 0).is_err());
    assert!(build_table_xml(&[], &rows, 5).is_err());
    assert!(build_table_xml(&cols, &[], 5).is_err());
    assert!(build_table_xml(&["a".to_owned()], &[&[oversized_cell]], 5).is_err());
}

#[test]
fn cell_gt_lt_row_sql_values_and_table_ascii_validate_escape_and_bound() {
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1));

    assert_eq!(
        build_cell_gt_clause("o\"id", &Cell::Text("42'a".to_owned())).unwrap(),
        "WHERE \"o\"\"id\" > '42''a'"
    );
    assert_eq!(
        build_cell_lt_clause("o\"id", &Cell::Text("99'z".to_owned())).unwrap(),
        "WHERE \"o\"\"id\" < '99''z'"
    );
    assert!(build_cell_gt_clause("", &Cell::Text("1".to_owned())).is_err());
    assert!(build_cell_lt_clause("a\0b", &Cell::Text("1".to_owned())).is_err());
    assert!(build_cell_gt_clause("o\"id", &Cell::Null).is_err());
    assert!(build_cell_lt_clause("o\"id", &Cell::Null).is_err());
    assert!(build_cell_gt_clause("o\"id", &Cell::Text("bad\0val".to_owned())).is_err());
    assert!(build_cell_lt_clause("o\"id", &oversized_cell).is_err());

    let cols = vec!["id".to_owned(), "customer".to_owned(), "note".to_owned()];
    let row = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("O'Reilly\n\t\x1b[31m".to_owned()),
        Cell::Null,
    ];
    let row_values = build_row_sql_values(&cols, &row).unwrap();
    assert_eq!(row_values, "VALUES ('1', 'O''Reilly\n\t\x1b[31m', NULL)");
    assert!(build_row_sql_values(&[], &row).is_err());
    assert!(build_row_sql_values(&["a".to_owned()], &[Cell::Text("bad\0".to_owned())]).is_err());
    assert!(
        build_row_sql_values(&["a".to_owned()], std::slice::from_ref(&oversized_cell)).is_err()
    );

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice\nB".to_owned()),
        Cell::Null,
    ];
    let r2 = vec![
        Cell::Text("2".to_owned()),
        Cell::Text("Bob\x1b[31m".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let r3 = vec![
        Cell::Text("3".to_owned()),
        Cell::Text("Skip".to_owned()),
        Cell::Text("z".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (ascii, count, trunc) = build_table_ascii(&cols, &rows, 2).unwrap();
    assert_eq!(count, 2);
    assert!(trunc);
    assert!(
        ascii.starts_with("+----+-------------+------+\n"),
        "{ascii}"
    );
    assert!(ascii.ends_with("\n+----+-------------+------+"), "{ascii}");
    assert!(ascii.contains("| 1  | Alice\\nB    | NULL |"), "{ascii}");
    assert!(ascii.contains("| 2  | Bob\\x1B[31m | ok   |"), "{ascii}");
    assert!(!ascii.contains('\x1b'), "{ascii}");
    assert!(!ascii.contains("Skip"), "{ascii}");
    assert!(build_table_ascii(&cols, &rows, 0).is_err());
    assert!(build_table_ascii(&[], &rows, 5).is_err());
    assert!(build_table_ascii(&[String::new()], &[&[Cell::Null]], 5).is_err());
    assert!(build_table_ascii(&["a".to_owned()], &[&[oversized_cell]], 5).is_err());
}

#[test]
fn cell_like_not_like_row_ascii_and_table_psql_validate_escape_and_bound() {
    let oversized_cell = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1));

    assert_eq!(
        build_cell_like_clause("o\"id", &Cell::Text("100%_\\'a".to_owned())).unwrap(),
        "WHERE \"o\"\"id\" LIKE E'%100\\\\%\\\\_\\\\\\\\''a%' ESCAPE E'\\\\'"
    );
    assert_eq!(
        build_cell_not_like_clause("o\"id", &Cell::Text("100%_\\'a".to_owned())).unwrap(),
        "WHERE \"o\"\"id\" NOT LIKE E'%100\\\\%\\\\_\\\\\\\\''a%' ESCAPE E'\\\\'"
    );
    assert!(build_cell_like_clause("", &Cell::Text("a".to_owned())).is_err());
    assert!(build_cell_not_like_clause("a\0b", &Cell::Text("a".to_owned())).is_err());
    assert!(build_cell_like_clause("col", &Cell::Null).is_err());
    assert!(build_cell_not_like_clause("col", &Cell::Null).is_err());
    assert!(build_cell_like_clause("col", &Cell::Text(String::new())).is_err());
    assert!(build_cell_not_like_clause("col", &Cell::Text(String::new())).is_err());
    assert!(build_cell_like_clause("col", &Cell::Text("a\0b".to_owned())).is_err());
    assert!(build_cell_not_like_clause("col", &oversized_cell).is_err());

    let cols = vec!["id".to_owned(), "customer".to_owned(), "note".to_owned()];
    let row = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice\n\x1b[31m".to_owned()),
        Cell::Null,
    ];
    let row_ascii = build_row_ascii(&cols, &row).unwrap();
    assert!(
        row_ascii.starts_with("+----------+-----------------+\n"),
        "{row_ascii}"
    );
    assert!(
        row_ascii.contains("| Column   | Value           |\n"),
        "{row_ascii}"
    );
    assert!(
        row_ascii.contains("| customer | Alice\\n\\x1B[31m |\n"),
        "{row_ascii}"
    );
    assert!(
        row_ascii.contains("| note     | NULL            |\n"),
        "{row_ascii}"
    );
    assert!(!row_ascii.contains('\x1b'), "{row_ascii}");
    assert!(build_row_ascii(&[], &row).is_err());
    assert!(build_row_ascii(&[String::new()], &[Cell::Null]).is_err());
    assert!(build_row_ascii(&["a".to_owned()], &[Cell::Text("bad\0".to_owned())]).is_err());
    assert!(build_row_ascii(&["a".to_owned()], std::slice::from_ref(&oversized_cell)).is_err());

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice\nB".to_owned()),
        Cell::Null,
    ];
    let r2 = vec![
        Cell::Text("2".to_owned()),
        Cell::Text("Bob\x1b[31m".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let r3 = vec![
        Cell::Text("3".to_owned()),
        Cell::Text("Skip".to_owned()),
        Cell::Text("z".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (psql_two, count, trunc) = build_table_psql(&cols, &rows, 2).unwrap();
    assert_eq!(count, 2);
    assert!(trunc);
    assert_eq!(
        psql_two,
        " id | customer    | note\n----+-------------+------\n 1  | Alice\\nB    | NULL\n 2  | Bob\\x1B[31m | ok\n(2 rows)"
    );
    assert!(!psql_two.contains('\x1b'));
    assert!(!psql_two.contains("Skip"));

    let (psql_one, count_one, trunc_one) = build_table_psql(&cols, &rows[..1], 5).unwrap();
    assert_eq!(count_one, 1);
    assert!(!trunc_one);
    assert!(psql_one.ends_with("\n(1 row)"), "{psql_one}");

    assert!(build_table_psql(&cols, &rows, 0).is_err());
    assert!(build_table_psql(&[], &rows, 5).is_err());
    assert!(build_table_psql(&cols, &[], 5).is_err());
    assert!(build_table_psql(&[String::new()], &[&[Cell::Null]], 5).is_err());
    assert!(build_table_psql(&["a".to_owned()], &[&[oversized_cell]], 5).is_err());
}

#[test]
fn cell_prefix_suffix_and_psql_expanded_render_align_and_enforce_bounds() {
    let cols = vec!["id".to_owned(), "customer".to_owned(), "note".to_owned()];

    let prefix = build_cell_prefix_clause("tag\"x", &Cell::Text("100%\\_a'b".to_owned())).unwrap();
    assert_eq!(
        prefix,
        "WHERE \"tag\"\"x\" LIKE E'100\\\\%\\\\\\\\\\\\_a''b%' ESCAPE E'\\\\'"
    );
    let suffix = build_cell_suffix_clause("tag", &Cell::Text("_end%".to_owned())).unwrap();
    assert_eq!(
        suffix,
        "WHERE \"tag\" LIKE E'%\\\\_end\\\\%' ESCAPE E'\\\\'"
    );
    assert!(build_cell_prefix_clause("tag", &Cell::Null).is_err());
    assert!(build_cell_suffix_clause("tag", &Cell::Text(String::new())).is_err());
    assert!(build_cell_prefix_clause("", &Cell::Text("a".to_owned())).is_err());
    assert!(build_cell_suffix_clause("tag", &Cell::Text("bad\0".to_owned())).is_err());

    let row = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice\n\x1b[31m".to_owned()),
        Cell::Null,
    ];
    let row_exp = build_row_psql_expanded(&cols, &row).unwrap();
    assert_eq!(
        row_exp,
        "-[ RECORD 1 ]-+----------------\nid            | 1\ncustomer      | Alice\\n\\x1B[31m\nnote          | NULL"
    );
    assert!(!row_exp.contains('\x1b'));
    assert!(build_row_psql_expanded(&[], &row).is_err());
    assert!(build_row_psql_expanded(&[String::new()], &[Cell::Null]).is_err());
    assert!(build_row_psql_expanded(&["a".to_owned()], &[Cell::Text("bad\0".to_owned())]).is_err());

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice".to_owned()),
        Cell::Null,
    ];
    let r2 = vec![
        Cell::Text("2".to_owned()),
        Cell::Text("Bob".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let r3 = vec![
        Cell::Text("3".to_owned()),
        Cell::Text("Skip".to_owned()),
        Cell::Text("z".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (exp_two, count, trunc) = build_table_psql_expanded(&cols, &rows, 2).unwrap();
    assert_eq!(count, 2);
    assert!(trunc);
    assert_eq!(
        exp_two,
        "-[ RECORD 1 ]-+------\nid            | 1\ncustomer      | Alice\nnote          | NULL\n-[ RECORD 2 ]-+------\nid            | 2\ncustomer      | Bob\nnote          | ok"
    );
    assert!(!exp_two.contains("Skip"));

    let oversized = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES));
    assert!(build_row_psql_expanded(&["a".to_owned()], std::slice::from_ref(&oversized)).is_err());
    assert!(build_table_psql_expanded(&["a".to_owned()], &[&[oversized]], 5).is_err());
    assert!(build_table_psql_expanded(&cols, &rows, 0).is_err());
    assert!(build_table_psql_expanded(&[], &rows, 5).is_err());
    assert!(build_table_psql_expanded(&cols, &[], 5).is_err());
}

#[test]
fn ascii_and_psql_table_exports_align_wide_emoji_and_combining_characters() {
    use crate::query::value::display_width;

    let cols = vec!["名".to_owned(), "label".to_owned(), "note".to_owned()];
    let r1 = vec![
        Cell::Text("中文".to_owned()),
        Cell::Text("e\u{0301}".to_owned()),
        Cell::Text("🚀".to_owned()),
    ];
    let r2 = vec![
        Cell::Text("ab".to_owned()),
        Cell::Text("plain".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice()];

    let (ascii_tbl, _, _) = build_table_ascii(&cols, &rows, 10).unwrap();
    let ascii_widths: Vec<usize> = ascii_tbl.lines().map(display_width).collect();
    assert!(
        ascii_widths.iter().all(|&w| w == ascii_widths[0]),
        "misaligned ASCII table widths {ascii_widths:?}:\n{ascii_tbl}"
    );
    let pipe_positions = |line: &str| {
        line.char_indices()
            .filter(|&(_, ch)| ch == '|')
            .map(|(idx, _)| display_width(&line[..idx]))
            .collect::<Vec<_>>()
    };
    let ascii_lines: Vec<&str> = ascii_tbl.lines().collect();
    assert_eq!(
        pipe_positions(ascii_lines[1]),
        pipe_positions(ascii_lines[3])
    );
    assert_eq!(
        pipe_positions(ascii_lines[1]),
        pipe_positions(ascii_lines[4])
    );

    let row_ascii = build_row_ascii(&cols, &r1).unwrap();
    let row_widths: Vec<usize> = row_ascii.lines().map(display_width).collect();
    assert!(
        row_widths.iter().all(|&w| w == row_widths[0]),
        "misaligned row ASCII widths {row_widths:?}:\n{row_ascii}"
    );
    let row_lines: Vec<&str> = row_ascii.lines().collect();
    for line in [row_lines[3], row_lines[4], row_lines[5]] {
        assert_eq!(
            pipe_positions(row_lines[1]),
            pipe_positions(line),
            "{row_ascii}"
        );
    }

    let (psql_tbl, _, _) = build_table_psql(&cols, &rows, 10).unwrap();
    let psql_lines: Vec<&str> = psql_tbl.lines().collect();
    let plus_positions: Vec<usize> = psql_lines[1]
        .char_indices()
        .filter(|&(_, ch)| ch == '+')
        .map(|(idx, _)| display_width(&psql_lines[1][..idx]))
        .collect();
    for line in [psql_lines[0], psql_lines[2], psql_lines[3]] {
        assert_eq!(pipe_positions(line), plus_positions, "{psql_tbl}");
    }

    let expanded = build_table_psql_expanded(&cols, &rows, 10).unwrap().0;
    let exp_lines: Vec<&str> = expanded.lines().collect();
    let plus_pos = exp_lines[0]
        .find('+')
        .map(|idx| display_width(&exp_lines[0][..idx]))
        .unwrap();
    for idx in [1, 2, 3, 5, 6, 7] {
        let pipe_pos = exp_lines[idx]
            .find('|')
            .map(|p| display_width(&exp_lines[idx][..p]))
            .unwrap();
        assert_eq!(pipe_pos, plus_pos, "{expanded}");
    }
    let wide_cols = vec!["长长长长长长长长".to_owned()];
    let wide_exp = build_row_psql_expanded(&wide_cols, &[Cell::Text("中文".to_owned())]).unwrap();
    let wide_lines: Vec<&str> = wide_exp.lines().collect();
    let header_plus = wide_lines[0]
        .find('+')
        .map(|idx| display_width(&wide_lines[0][..idx]))
        .unwrap();
    let val_pipe = wide_lines[1]
        .find('|')
        .map(|idx| display_width(&wide_lines[1][..idx]))
        .unwrap();
    assert_eq!(val_pipe, header_plus, "{wide_exp}");
}

#[test]
fn cell_iprefix_isuffix_and_copy_stdin_escape_nulls_and_enforce_bounds() {
    let cols = vec!["id".to_owned(), "customer".to_owned(), "note".to_owned()];

    let iprefix =
        build_cell_iprefix_clause("tag\"x", &Cell::Text("100%\\_a'b".to_owned())).unwrap();
    assert_eq!(
        iprefix,
        "WHERE \"tag\"\"x\" ILIKE E'100\\\\%\\\\\\\\\\\\_a''b%' ESCAPE E'\\\\'"
    );
    let isuffix = build_cell_isuffix_clause("tag", &Cell::Text("_end%".to_owned())).unwrap();
    assert_eq!(
        isuffix,
        "WHERE \"tag\" ILIKE E'%\\\\_end\\\\%' ESCAPE E'\\\\'"
    );
    assert!(build_cell_iprefix_clause("tag", &Cell::Null).is_err());
    assert!(build_cell_isuffix_clause("tag", &Cell::Text(String::new())).is_err());
    assert!(build_cell_iprefix_clause("", &Cell::Text("a".to_owned())).is_err());
    assert!(build_cell_isuffix_clause("tag", &Cell::Text("bad\0".to_owned())).is_err());

    let row = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("a\tb\nc\rd\\e\x08\x0c\x0b\\.".to_owned()),
        Cell::Null,
    ];
    let row_copy = build_row_copy_stdin(Some((Some("public"), "orders")), &cols, &row).unwrap();
    assert_eq!(
        row_copy,
        "COPY \"public\".\"orders\" (\"id\", \"customer\", \"note\") FROM STDIN;\n1\ta\\tb\\nc\\rd\\\\e\\b\\f\\v\\\\.\t\\N\n\\."
    );

    let fallback_row = vec![
        Cell::Text(String::new()),
        Cell::Text("\\.".to_owned()),
        Cell::Null,
    ];
    let fallback_copy = build_row_copy_stdin(None, &cols, &fallback_row).unwrap();
    assert_eq!(
        fallback_copy,
        "COPY \"table_name\" (\"id\", \"customer\", \"note\") FROM STDIN;\n\t\\\\.\t\\N\n\\."
    );

    assert!(build_row_copy_stdin(None, &[], &row).is_err());
    assert!(build_row_copy_stdin(None, &[String::new()], &[Cell::Null]).is_err());
    assert!(build_row_copy_stdin(None, &["a\0".to_owned()], &[Cell::Null]).is_err());
    assert!(
        build_row_copy_stdin(None, &["a".to_owned()], &[Cell::Text("bad\0".to_owned())]).is_err()
    );

    let r1 = vec![
        Cell::Text("1".to_owned()),
        Cell::Text("Alice".to_owned()),
        Cell::Null,
    ];
    let r2 = vec![
        Cell::Text("2".to_owned()),
        Cell::Text(String::new()),
        Cell::Text("line1\nline2".to_owned()),
    ];
    let r3 = vec![
        Cell::Text("3".to_owned()),
        Cell::Text("Skip".to_owned()),
        Cell::Text("z".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice(), r3.as_slice()];
    let (table_copy, count, trunc) =
        build_table_copy_stdin(Some((None, "orders")), &cols, &rows, 2).unwrap();
    assert_eq!(count, 2);
    assert!(trunc);
    assert_eq!(
        table_copy,
        "COPY \"orders\" (\"id\", \"customer\", \"note\") FROM STDIN;\n1\tAlice\t\\N\n2\t\tline1\\nline2\n\\."
    );
    assert!(!table_copy.contains("Skip"));

    let oversized = Cell::Text("x".repeat(MAX_COPY_SQL_BYTES));
    assert!(
        build_row_copy_stdin(None, &["a".to_owned()], std::slice::from_ref(&oversized)).is_err()
    );
    assert!(build_table_copy_stdin(None, &["a".to_owned()], &[&[oversized]], 5).is_err());
    assert!(build_table_copy_stdin(None, &cols, &rows, 0).is_err());
    assert!(build_table_copy_stdin(None, &[], &rows, 5).is_err());
    assert!(build_table_copy_stdin(None, &cols, &[], 5).is_err());
}

fn text(value: &str) -> Cell {
    Cell::Text(value.to_owned())
}

fn names(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

const HOSTILE_VALUES: [(&str, &str); 7] = [
    ("it's", "'it''s'"),
    ("a\\b", "E'a\\\\b'"),
    ("$$x$$", "'$$x$$'"),
    ("x; DROP TABLE t; --", "'x; DROP TABLE t; --'"),
    ("line1\nline2", "'line1\nline2'"),
    ("caf\u{e9}", "'caf\u{e9}'"),
    ("", "''"),
];

#[test]
fn table_upsert_sql_keys_and_escapes() {
    let columns = names(&["order_id", "note", "total"]);
    let first = vec![text("1"), text("new"), text("1.50")];
    let second = vec![text("2"), Cell::Null, text("2")];
    let rows = [first.as_slice(), second.as_slice()];
    let target = Some((Some("public"), "orders"));
    assert_eq!(
        build_table_upsert_sql(target, &columns, &rows, 0, 200),
        Ok((
            "INSERT INTO \"public\".\"orders\" (\"order_id\", \"note\", \"total\")\nVALUES\n  ('1', 'new', '1.50'),\n  ('2', NULL, '2')\nON CONFLICT (\"order_id\") DO UPDATE\nSET \"note\" = EXCLUDED.\"note\",\n    \"total\" = EXCLUDED.\"total\";".to_owned(),
            2,
            false
        ))
    );
    let (middle, _, _) = build_table_upsert_sql(None, &columns, &rows[..1], 1, 200).unwrap();
    assert_eq!(
        middle,
        "INSERT INTO \"table_name\" (\"order_id\", \"note\", \"total\")\nVALUES\n  ('1', 'new', '1.50')\nON CONFLICT (\"note\") DO UPDATE\nSET \"order_id\" = EXCLUDED.\"order_id\",\n    \"total\" = EXCLUDED.\"total\";"
    );
    let key_only = [text("7")];
    assert_eq!(
        build_table_upsert_sql(None, &names(&["id"]), &[&key_only], 0, 200)
            .unwrap()
            .0,
        "INSERT INTO \"table_name\" (\"id\")\nVALUES\n  ('7')\nON CONFLICT (\"id\") DO NOTHING;"
    );
    let (_, included, truncated) =
        build_table_upsert_sql(None, &columns, &rows, 0, 1).expect("capped");
    assert_eq!((included, truncated), (1, true));

    let hostile_columns = names(&["id", "we\"ird"]);
    for (raw, literal) in HOSTILE_VALUES {
        let row = [text("1"), text(raw)];
        assert_eq!(
            build_table_upsert_sql(Some((Some("s\"x"), "t")), &hostile_columns, &[&row], 0, 1)
                .unwrap()
                .0,
            format!(
                "INSERT INTO \"s\"\"x\".\"t\" (\"id\", \"we\"\"ird\")\nVALUES\n  ('1', {literal})\nON CONFLICT (\"id\") DO UPDATE\nSET \"we\"\"ird\" = EXCLUDED.\"we\"\"ird\";"
            )
        );
    }
    let short = [text("1")];
    assert!(
        build_table_upsert_sql(None, &names(&["id", "v"]), &[&short], 0, 1)
            .unwrap()
            .0
            .contains("('1', NULL)")
    );

    let null_key = [Cell::Null, text("x"), text("1")];
    let repeated = [text("1"), text("other"), text("9")];
    let nul_value = [text("1"), text("a\0b"), text("1")];
    for (result, reason) in [
        (
            build_table_upsert_sql(None, &[], &rows, 0, 1),
            "no columns are available for an UPSERT statement",
        ),
        (
            build_table_upsert_sql(None, &columns, &rows, 0, 0),
            "UPSERT row limit must be at least 1",
        ),
        (
            build_table_upsert_sql(None, &columns, &[], 0, 1),
            "no retained rows are available for an UPSERT statement",
        ),
        (
            build_table_upsert_sql(None, &columns, &rows, 3, 1),
            "selected key column is unavailable",
        ),
        (
            build_table_upsert_sql(None, &names(&["id", ""]), &rows, 0, 1),
            "column name must not be empty",
        ),
        (
            build_table_upsert_sql(None, &names(&["id", "a\0"]), &rows, 0, 1),
            "column name contains a NUL byte",
        ),
        (
            build_table_upsert_sql(Some((None, "t\0")), &columns, &rows, 0, 1),
            "table name contains a NUL byte",
        ),
        (
            build_table_upsert_sql(None, &columns, &[&nul_value], 0, 1),
            "cell value contains a NUL byte",
        ),
        (
            build_table_upsert_sql(None, &columns, &[&null_key], 0, 1),
            "key column contains NULL in an included row",
        ),
        (
            build_table_upsert_sql(None, &columns, &[&first, &repeated], 0, 2),
            "key column has duplicate values in the included rows",
        ),
    ] {
        assert_eq!(result, Err(reason));
    }
    // Rows beyond the cap are not included, so their keys do not matter.
    assert!(build_table_upsert_sql(None, &columns, &[&first, &repeated], 0, 1).is_ok());
}

#[test]
fn typed_values_cte_casts_first_row_only() {
    let columns = names(&["order_id", "total", "note"]);
    let types = [Some("int8"), Some("numeric"), Some("text")];
    let first = [text("1"), text("1245.00"), Cell::Null];
    let second = [text("2"), text("89.99"), text("it's")];
    assert_eq!(
        build_typed_values_cte(&columns, &types, &[&first, &second], 200),
        Ok((
            "WITH sample (\"order_id\", \"total\", \"note\") AS (\n    VALUES\n        ('1'::\"int8\", '1245.00'::\"numeric\", NULL::\"text\"),\n        ('2', '89.99', 'it''s')\n)\nSELECT *\nFROM sample;".to_owned(),
            2,
            false
        ))
    );
    let nulls = [Cell::Null, Cell::Null, Cell::Null];
    let (sql, _, truncated) = build_typed_values_cte(
        &columns,
        &[Some("int8"), Some("_text"), Some("char")],
        &[&nulls, &first],
        1,
    )
    .unwrap();
    assert!(truncated);
    assert!(sql.contains("(NULL::\"int8\", NULL::\"_text\", NULL::\"char\")"));
    let one = names(&["v"]);
    let row = [text("x")];
    assert!(
        build_typed_values_cte(&one, &[Some("we\"ird")], &[&row], 1)
            .unwrap()
            .0
            .contains("'x'::\"we\"\"ird\"")
    );
    for (raw, literal) in HOSTILE_VALUES {
        let row = [text(raw)];
        assert_eq!(
            build_typed_values_cte(&one, &[Some("text")], &[&row, &row], 2)
                .unwrap()
                .0,
            format!(
                "WITH sample (\"v\") AS (\n    VALUES\n        ({literal}::\"text\"),\n        ({literal})\n)\nSELECT *\nFROM sample;"
            )
        );
    }

    let unusable = "column type cannot be written as a cast";
    for name in [
        "record",
        "_record",
        "void",
        "unknown",
        "cstring",
        "_cstring",
        "anyarray",
        "pg_node_tree",
        "_pg_node_tree",
        "pg_mcv_list",
        "",
    ] {
        assert_eq!(
            build_typed_values_cte(&one, &[Some(name)], &[&row], 1),
            Err(unusable),
            "{name:?}"
        );
    }
    let nul = [text("a\0")];
    for (result, reason) in [
        (
            build_typed_values_cte(&[], &[], &[&row], 1),
            "no columns are available for a VALUES CTE",
        ),
        (
            build_typed_values_cte(&one, &[Some("text")], &[&row], 0),
            "VALUES CTE row limit must be at least 1",
        ),
        (
            build_typed_values_cte(&one, &[Some("text")], &[], 1),
            "no retained rows are available for a VALUES CTE",
        ),
        (
            build_typed_values_cte(&names(&["a\0"]), &[Some("text")], &[&row], 1),
            "column name contains a NUL byte",
        ),
        (
            build_typed_values_cte(&one, &[Some("text")], &[&nul], 1),
            "cell value contains a NUL byte",
        ),
        (
            build_typed_values_cte(&one, &[], &[&row], 1),
            "column types are unavailable for this result",
        ),
        (
            build_typed_values_cte(&one, &[None], &[&row], 1),
            "column types are unavailable for this result",
        ),
        (
            build_typed_values_cte(&one, &[Some("a\0")], &[&row], 1),
            "column type contains a NUL byte",
        ),
    ] {
        assert_eq!(result, Err(reason));
    }
}

#[test]
fn result_create_table_sql_shape() {
    let columns = names(&["order_id", "note"]);
    let types = [Some("int8"), Some("text")];
    for (target, name) in [
        (Some((Some("public"), "orders")), "\"public\".\"orders\""),
        (Some((None, "orders")), "\"orders\""),
        (None, "\"table_name\""),
    ] {
        assert_eq!(
            build_result_create_table_sql(target, &columns, &types),
            Ok(format!(
                "CREATE TABLE {name} (\n    \"order_id\" \"int8\",\n    \"note\" \"text\"\n);"
            ))
        );
    }
    assert_eq!(
        build_result_create_table_sql(None, &names(&["x\" int); --"]), &[Some("we\"ird")]),
        Ok("CREATE TABLE \"table_name\" (\n    \"x\"\" int); --\" \"we\"\"ird\"\n);".to_owned())
    );
    for (result, reason) in [
        (
            build_result_create_table_sql(None, &[], &[]),
            "no columns are available for a CREATE TABLE statement",
        ),
        (
            build_result_create_table_sql(None, &names(&[""]), &[Some("text")]),
            "column name must not be empty",
        ),
        (
            build_result_create_table_sql(None, &names(&["a\0"]), &[Some("text")]),
            "column name contains a NUL byte",
        ),
        (
            build_result_create_table_sql(None, &names(&["a", "a"]), &types),
            "result has duplicate column names",
        ),
        (
            build_result_create_table_sql(Some((Some("s\0"), "t")), &columns, &types),
            "table name contains a NUL byte",
        ),
        (
            build_result_create_table_sql(None, &columns, &[Some("int8"), None]),
            "column types are unavailable for this result",
        ),
        (
            build_result_create_table_sql(None, &columns, &[Some("int8"), Some("_record")]),
            "column type cannot be written as a cast",
        ),
        (
            build_result_create_table_sql(None, &columns, &[Some("int8"), Some("a\0")]),
            "column type contains a NUL byte",
        ),
    ] {
        assert_eq!(result, Err(reason));
    }
}

#[test]
fn table_exports_refuse_oversized_output_with_one_message() {
    let one = names(&["id"]);
    let huge = [Cell::Text("x".repeat(MAX_COPY_SQL_BYTES + 1))];
    let full = [Cell::Text("x".repeat(MAX_COPY_SQL_BYTES))];
    for row in [&huge, &full] {
        assert_eq!(
            build_table_upsert_sql(None, &one, &[row], 0, 1),
            Err(TABLE_EXPORT_TOO_LARGE)
        );
        assert_eq!(
            build_typed_values_cte(&one, &[Some("text")], &[row], 1),
            Err(TABLE_EXPORT_TOO_LARGE)
        );
    }
    assert_eq!(
        build_result_create_table_sql(
            None,
            &[String::from_utf8(vec![b'c'; MAX_COPY_SQL_BYTES + 1]).unwrap()],
            &[Some("text")]
        ),
        Err(TABLE_EXPORT_TOO_LARGE)
    );
}

#[test]
fn every_json_copy_refuses_two_columns_of_one_name() {
    let columns = vec!["id".to_owned(), "id".to_owned()];
    let row = vec![Cell::Text("1".to_owned()), Cell::Text("2".to_owned())];
    let rows: Vec<&[Cell]> = vec![&row];
    let refusals = [
        build_row_json(&columns, &row).expect_err("row JSON"),
        build_row_jsonb_literal(&columns, &row).expect_err("row JSONB"),
        build_table_json(&columns, &rows, 10).expect_err("table JSON"),
        build_table_ndjson(&columns, &rows, 10).expect_err("table NDJSON"),
        build_table_columnar_json(&columns, &rows, 10).expect_err("columnar JSON"),
    ];
    for refusal in refusals {
        assert!(
            refusal.contains("same name") && refusal.contains(" AS "),
            "{refusal}"
        );
    }
}

#[test]
fn html_and_xml_copies_keep_line_breaks_and_tabs() {
    let cols = vec!["a\tb".to_owned()];
    let row = vec![Cell::Text("one\ntwo\r\n\tthree \\n \u{202e}".to_owned())];
    for html in [
        build_row_html(&cols, &row).unwrap(),
        build_table_html(&cols, &[row.as_slice()], 5).unwrap().0,
    ] {
        assert!(html.contains("<th>a\tb</th>"), "{html}");
        assert!(
            html.contains("<td>one<br>\ntwo&#13;<br>\n\tthree \\n \\u{202E}</td>"),
            "{html}"
        );
    }
    for xml in [
        build_row_xml(&cols, &row).unwrap(),
        build_table_xml(&cols, &[row.as_slice()], 5).unwrap().0,
    ] {
        assert!(
            xml.contains(
                "<column name=\"a&#9;b\">one&#10;two&#13;&#10;&#9;three \\n \\u{202E}</column>"
            ),
            "{xml}"
        );
    }
}

/// Checked with PyYAML 6.0 (YAML 1.1): bare, each of these reads back as a
/// number, fails, or loses a character. YAML 1.2 differs only in some of them.
#[test]
fn yaml_quotes_what_a_reader_takes_for_something_else() {
    for value in [
        "0x1F", "0o17", "0b101", "1_000", "+1", ".inf", ".NaN", "+.INF", "=", "<<", "y", "N",
    ] {
        assert_eq!(yaml_scalar(value), format!("\"{value}\""));
    }
    for value in ["plain text", "caf\u{e9}", "$x", "(a)", "yesterday"] {
        assert_eq!(yaml_scalar(value), value);
    }
    assert_eq!(yaml_scalar("a\u{85}b\u{2028}"), "\"a\\u0085b\\u2028\"");
    assert_eq!(yaml_scalar("\u{feff}\u{7f}\n"), "\"\\uFEFF\\u007F\\n\"");
    let row = build_row_yaml(&["a\u{7f}".to_owned()], &[Cell::Text("x".to_owned())]);
    assert_eq!(row.as_deref(), Ok("\"a\\u007F\": x"));
}

#[test]
fn yaml_and_toml_refuse_two_columns_of_one_name() {
    let columns = ["id".to_owned(), "id".to_owned()];
    let row = [Cell::Text("1".to_owned()), Cell::Text("2".to_owned())];
    let rows = [row.as_slice()];
    for result in [
        build_row_yaml(&columns, &row),
        build_row_toml(&columns, &row),
        build_table_yaml(&columns, &rows, 5).map(|(text, _, _)| text),
        build_table_toml(&columns, &rows, 5).map(|(text, _, _)| text),
    ] {
        assert_eq!(result, Err(REPEATED_KEY_COLUMN));
    }
}

#[test]
fn qa_ascii_and_psql_tables_align_multiline_controls_null_and_empty_with_wide_headers() {
    use crate::query::value::display_width;

    let cols = vec![
        "日本語".to_owned(),
        "e\u{0301}tag".to_owned(),
        "state".to_owned(),
    ];
    let r1 = vec![
        Cell::Text("line1\nline2\t🚀".to_owned()),
        Cell::Text("\x1b[31mred\x1b[0m".to_owned()),
        Cell::Null,
    ];
    let r2 = vec![
        Cell::Text("".to_owned()),
        Cell::Text("NULL".to_owned()),
        Cell::Text("ok".to_owned()),
    ];
    let rows = vec![r1.as_slice(), r2.as_slice()];

    let pipe_cols = |line: &str| -> Vec<usize> {
        line.char_indices()
            .filter(|&(_, ch)| ch == '|')
            .map(|(i, _)| display_width(&line[..i]))
            .collect()
    };

    let (ascii_tbl, included, truncated) = build_table_ascii(&cols, &rows, 10).unwrap();
    assert_eq!((included, truncated), (2, false));
    assert!(!ascii_tbl.contains('\x1b'));
    let ascii_lines: Vec<&str> = ascii_tbl.lines().collect();
    let expected_ascii_w = display_width(ascii_lines[0]);
    for line in &ascii_lines {
        assert_eq!(display_width(line), expected_ascii_w, "{ascii_tbl}");
    }
    let header_pipes = pipe_cols(ascii_lines[1]);
    assert_eq!(header_pipes, pipe_cols(ascii_lines[3]), "{ascii_tbl}");
    assert_eq!(header_pipes, pipe_cols(ascii_lines[4]), "{ascii_tbl}");

    // Row ASCII formatter preserves alignment with escaped controls, multiline, and NULL.
    let row_ascii = build_row_ascii(&cols, &r1).unwrap();
    assert!(!row_ascii.contains('\x1b'));
    let row_lines: Vec<&str> = row_ascii.lines().collect();
    let row_w = display_width(row_lines[0]);
    for line in &row_lines {
        assert_eq!(display_width(line), row_w, "{row_ascii}");
    }
    assert_eq!(
        pipe_cols(row_lines[1]),
        pipe_cols(row_lines[3]),
        "{row_ascii}"
    );

    // psql expanded keeps `|` aligned across wide headers and escaped values.
    let (psql_exp, _, _) = build_table_psql_expanded(&cols, &rows, 10).unwrap();
    assert!(!psql_exp.contains('\x1b'));
    let exp_pipe_cols: Vec<usize> = psql_exp
        .lines()
        .filter(|l| l.contains(" | "))
        .map(|l| display_width(&l[..l.find(" | ").unwrap()]))
        .collect();
    assert_eq!(exp_pipe_cols.len(), 6);
    assert!(
        exp_pipe_cols.iter().all(|&c| c == exp_pipe_cols[0]),
        "{psql_exp}"
    );
    assert!(psql_exp.contains("NULL"));
}
