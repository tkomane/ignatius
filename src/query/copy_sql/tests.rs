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
