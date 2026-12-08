use super::*;

#[test]
fn format_statement_isolates_active_statement_and_preserves_neighbors_and_crlf() {
    let sql = "SELECT 1;\r\nselect id,name from users where active=true;\r\nSELECT 3;";
    let cursor = sql.find("users").unwrap();
    let edit = format_statement_at(sql, cursor).expect("formatted second statement");
    assert!(edit.changed);

    let mut result = sql.to_owned();
    result.replace_range(edit.range, &edit.replacement);
    assert!(result.starts_with("SELECT 1;\r\nselect id,"), "{result}");
    assert!(result.ends_with(";\r\nSELECT 3;"), "{result}");
    assert!(result.contains("\r\nfrom users\r\n"), "{result}");
}

#[test]
fn toggle_statement_comment_round_trips_multiline_statements_and_preserves_crlf() {
    let sql = "SELECT 1;\r\nSELECT id\r\nFROM orders\r\nWHERE total > 10;\r\nSELECT 2;";
    let cursor = sql.find("orders").unwrap();

    let comment_edit = toggle_statement_comment_at(sql, cursor).expect("comment block");
    let mut commented = sql.to_owned();
    commented.replace_range(comment_edit.range, &comment_edit.replacement);
    assert_eq!(
        commented,
        "SELECT 1;\r\n-- SELECT id\r\n-- FROM orders\r\n-- WHERE total > 10;\r\nSELECT 2;"
    );

    let uncomment_edit =
        toggle_statement_comment_at(&commented, comment_edit.cursor).expect("uncomment block");
    let mut restored = commented;
    restored.replace_range(uncomment_edit.range, &uncomment_edit.replacement);
    assert_eq!(restored, sql);
}

#[test]
fn wrap_statement_in_cte_preserves_leading_comments_and_rejects_writes_or_existing_with() {
    let sql = concat!(
        "-- @name: Active orders\n",
        "SELECT id, total\n",
        "FROM orders\n",
        "WHERE total > 0;\n",
    );
    let cursor = sql.find("FROM").unwrap();
    let edit = wrap_statement_in_cte_at(sql, cursor).expect("wrap SELECT");
    let mut out = sql.to_owned();
    out.replace_range(edit.range, &edit.replacement);
    assert_eq!(
        out,
        concat!(
            "-- @name: Active orders\n",
            "WITH base AS (\n",
            "  SELECT id, total\n",
            "  FROM orders\n",
            "  WHERE total > 0\n",
            ")\n",
            "SELECT *\n",
            "FROM base;\n",
        )
    );

    let values_sql = "VALUES (1, 'a'), (2, 'b');";
    assert!(wrap_statement_in_cte_at(values_sql, 2).is_ok());

    let delete_sql = "DELETE FROM orders WHERE id = 1;";
    assert_eq!(
        wrap_statement_in_cte_at(delete_sql, 2),
        Err(StatementOpError::NotWrappableInCte)
    );

    let cte_sql = "WITH existing AS (SELECT 1) SELECT * FROM existing;";
    assert_eq!(
        wrap_statement_in_cte_at(cte_sql, 10),
        Err(StatementOpError::NotWrappableInCte)
    );
}

#[test]
fn extract_statement_for_copy_includes_semicolon_lines_and_enforces_one_mib() {
    let sql = "SELECT 1;\nSELECT id,\n  name\nFROM users;\nSELECT 3;";
    let cursor = sql.find("name").unwrap();
    let copied = extract_statement_for_copy(sql, cursor).expect("extract");
    assert_eq!(copied.text, "SELECT id,\n  name\nFROM users;");
    assert_eq!(copied.start_line, 2);
    assert_eq!(copied.end_line, 4);
    assert_eq!(copied.bytes, copied.text.len());
    assert_eq!(copied.characters, copied.text.chars().count());

    let huge = "SELECT '".to_owned() + &"a".repeat(MAX_STATEMENT_OP_BYTES + 16) + "';";
    assert_eq!(
        extract_statement_for_copy(&huge, 0),
        Err(StatementOpError::TooLarge)
    );
}
