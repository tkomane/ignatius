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
fn a_statement_that_ends_in_a_character_longer_than_a_byte_is_copied() {
    for name in ["café", "日本", "😀"] {
        let sql = format!("SELECT 1;\nSELECT *\nFROM {name}");
        let copied = extract_statement_for_copy(&sql, sql.len()).expect("extract");
        assert_eq!(copied.text, format!("SELECT *\nFROM {name}"));
        assert_eq!((copied.start_line, copied.end_line), (2, 3));
    }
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

#[test]
fn wrap_statement_in_count_handles_select_values_with_comments_crlf_and_rejects_dml() {
    let sql = concat!(
        "-- @name: Orders\r\n",
        "WITH recent AS (SELECT id FROM orders)\r\n",
        "SELECT id\r\n",
        "FROM recent;\r\n",
        "SELECT 2;",
    );
    let cursor = sql.find("FROM recent").unwrap();
    let edit = wrap_statement_in_count_at(sql, cursor).expect("wrap WITH query");
    let mut out = sql.to_owned();
    out.replace_range(edit.range, &edit.replacement);
    assert_eq!(
        out,
        concat!(
            "-- @name: Orders\r\n",
            "SELECT count(*) AS row_count\r\n",
            "FROM (\r\n",
            "  WITH recent AS (SELECT id FROM orders)\r\n",
            "  SELECT id\r\n",
            "  FROM recent\r\n",
            ") AS sub;\r\n",
            "SELECT 2;",
        )
    );

    assert!(wrap_statement_in_count_at("VALUES (1), (2);", 1).is_ok());
    assert!(wrap_statement_in_count_at("SELECT 1", 0).is_ok());
    assert_eq!(
        wrap_statement_in_count_at("DELETE FROM orders WHERE id = 1;", 2),
        Err(StatementOpError::NotWrappableInCount)
    );
}

#[test]
fn uppercase_and_lowercase_keywords_respect_strings_comments_quotes_dots_and_casts() {
    let sql = concat!(
        "select 1;\n",
        "select \"select\", t.from, 'select from where', $q$select update$q$, E'\\nfrom', col::text -- select comment\n",
        "/* where block */ from orders where id = 1;",
    );
    let cursor = sql.find("orders").unwrap();

    let upper = uppercase_statement_keywords_at(sql, cursor).expect("uppercase second statement");
    assert!(upper.changed);
    let mut upper_out = sql.to_owned();
    upper_out.replace_range(upper.range, &upper.replacement);
    assert_eq!(
        upper_out,
        concat!(
            "select 1;\n",
            "SELECT \"select\", t.from, 'select from where', $q$select update$q$, E'\\nfrom', col::text -- select comment\n",
            "/* where block */ FROM orders WHERE id = 1;",
        )
    );

    let already_upper =
        uppercase_statement_keywords_at(&upper_out, cursor).expect("idempotent uppercase");
    assert!(!already_upper.changed);

    let lower = lowercase_statement_keywords_at(&upper_out, cursor).expect("lowercase back");
    assert!(lower.changed);
    let mut lower_out = upper_out;
    lower_out.replace_range(lower.range, &lower.replacement);
    assert_eq!(lower_out, sql);
}

#[test]
fn duplicate_statement_handles_terminated_unterminated_crlf_and_limit() {
    let terminated = "SELECT 1;\r\nSELECT id FROM users;\r\nSELECT 3;";
    let cursor = terminated.find("users").unwrap();
    let edit = duplicate_statement_at(terminated, cursor).expect("duplicate middle statement");
    let mut out = terminated.to_owned();
    out.replace_range(edit.range, &edit.replacement);
    assert_eq!(
        out,
        "SELECT 1;\r\nSELECT id FROM users;\r\n\r\nSELECT id FROM users;\r\nSELECT 3;"
    );
    assert_eq!(&out[edit.cursor..edit.cursor + 6], "SELECT");

    let unterminated = "SELECT id\nFROM orders";
    let unterm_edit = duplicate_statement_at(unterminated, 0).expect("duplicate unterminated");
    let mut unterm_out = unterminated.to_owned();
    unterm_out.replace_range(unterm_edit.range, &unterm_edit.replacement);
    assert_eq!(
        unterm_out,
        "SELECT id\nFROM orders;\n\nSELECT id\nFROM orders"
    );
    assert_eq!(
        &unterm_out[unterm_edit.cursor..unterm_edit.cursor + 6],
        "SELECT"
    );

    let near_limit = "SELECT '".to_owned() + &"a".repeat(MAX_STATEMENT_OP_BYTES / 2 + 10) + "';";
    assert_eq!(
        duplicate_statement_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn toggle_statement_limit_appends_removes_and_refuses_complex_or_non_query() {
    let simple = "SELECT * FROM orders";
    let added = toggle_statement_limit_at(simple, 0).expect("append LIMIT 100");
    assert_eq!(added.replacement, "SELECT * FROM orders LIMIT 100");

    let removed = toggle_statement_limit_at(&added.replacement, 0).expect("remove LIMIT 100");
    assert_eq!(removed.replacement, "SELECT * FROM orders");

    // Multi-line or comment-terminated queries put LIMIT 100 on its own line.
    let multiline =
        "WITH cte AS (\n  SELECT id FROM items LIMIT 5\n)\nSELECT * FROM cte -- comment";
    let added_ml = toggle_statement_limit_at(multiline, 0).expect("append on new line");
    assert_eq!(
        added_ml.replacement,
        "WITH cte AS (\n  SELECT id FROM items LIMIT 5\n)\nSELECT * FROM cte -- comment\nLIMIT 100"
    );
    let toggled_off = toggle_statement_limit_at(&added_ml.replacement, 0).expect("remove trailing");
    assert_eq!(toggled_off.replacement, multiline);

    // Refuses OFFSET, FETCH, FOR UPDATE, non-literal LIMIT, and non-SELECT statements.
    for complex in [
        "SELECT * FROM orders LIMIT 10 OFFSET 5",
        "SELECT * FROM orders FETCH FIRST 10 ROWS ONLY",
        "SELECT * FROM orders FOR UPDATE",
        "SELECT * FROM orders LIMIT $1",
        "SELECT * FROM orders LIMIT 100 ORDER BY id",
    ] {
        assert_eq!(
            toggle_statement_limit_at(complex, 0),
            Err(StatementOpError::ComplexLimitClause),
            "{complex}"
        );
    }
    assert_eq!(
        toggle_statement_limit_at("DELETE FROM orders WHERE id = 1", 0),
        Err(StatementOpError::NotLimitable)
    );
}

#[test]
fn wrap_statement_in_transaction_preserves_comments_consumes_semicolon_and_refuses_unsafe() {
    let sql = "-- preview\r\nSELECT 1;\r\nINSERT INTO orders (id) VALUES (1);\r\nSELECT 2;";
    let cursor = sql.find("INSERT").unwrap();
    let edit = wrap_statement_in_transaction_at(sql, cursor).expect("wrap INSERT");
    let mut out = sql.to_owned();
    out.replace_range(edit.range, &edit.replacement);
    assert_eq!(
        out,
        "-- preview\r\nSELECT 1;\r\nBEGIN;\r\nINSERT INTO orders (id) VALUES (1);\r\nROLLBACK;\r\nSELECT 2;"
    );

    let with_comment = "-- keep\nUPDATE users SET active = false;";
    let c_edit = wrap_statement_in_transaction_at(with_comment, with_comment.len()).unwrap();
    assert_eq!(
        c_edit.replacement,
        "-- keep\nBEGIN;\nUPDATE users SET active = false;\nROLLBACK;"
    );

    for blocked in [
        "BEGIN;",
        "COMMIT;",
        "ROLLBACK;",
        "VACUUM orders;",
        "CREATE INDEX CONCURRENTLY idx_orders ON orders (id);",
        "ALTER SYSTEM SET work_mem = '64MB';",
    ] {
        assert_eq!(
            wrap_statement_in_transaction_at(blocked, 0),
            Err(StatementOpError::NotWrappableInTransaction),
            "{blocked}"
        );
    }
}

#[test]
fn strip_comments_and_minify_preserve_literals_and_reject_unsafe_flattening() {
    let commented = concat!(
        "-- header comment\n",
        "SELECT/*c*/1 AS one, '-- keep' AS s, $tag$/* also keep */$tag$ AS d -- inline\n",
        "/* outer /* nested */ block */\n",
        "FROM orders WHERE id = 1",
    );
    let stripped = strip_statement_comments_at(commented, 0).expect("strip comments");
    assert!(stripped.changed);
    assert_eq!(
        stripped.replacement,
        "SELECT 1 AS one, '-- keep' AS s, $tag$/* also keep */$tag$ AS d\nFROM orders WHERE id = 1"
    );

    let already_clean = strip_statement_comments_at("SELECT 1", 0).unwrap();
    assert!(!already_clean.changed);

    let minified = minify_statement_at(&stripped.replacement, 0).expect("minify clean SQL");
    assert!(minified.changed);
    assert_eq!(
        minified.replacement,
        "SELECT 1 AS one, '-- keep' AS s, $tag$/* also keep */$tag$ AS d FROM orders WHERE id = 1"
    );
    let idempotent = minify_statement_at(&minified.replacement, 0).unwrap();
    assert!(!idempotent.changed);

    assert_eq!(
        minify_statement_at("SELECT 1 -- comment", 0),
        Err(StatementOpError::CannotMinifyWithLineComment)
    );
    assert_eq!(
        minify_statement_at("SELECT 'line1\nline2'", 0),
        Err(StatementOpError::CannotMinifyMultilineToken)
    );
    assert_eq!(
        minify_statement_at("SELECT $$a\nb$$", 0),
        Err(StatementOpError::CannotMinifyMultilineToken)
    );
    assert_eq!(
        minify_statement_at("SELECT /* a\nb */ 1", 0),
        Err(StatementOpError::CannotMinifyMultilineToken)
    );
}

#[test]
fn toggle_explain_wrap_subquery_temp_table_and_delete_statement_work_cleanly() {
    let commented = "-- @name orders_probe\nSELECT id FROM orders WHERE total > 0;";
    let explained = toggle_statement_explain_at(commented, commented.len()).unwrap();
    assert!(explained.changed);
    assert_eq!(
        explained.replacement,
        "-- @name orders_probe\nEXPLAIN (ANALYZE, BUFFERS)\nSELECT id FROM orders WHERE total > 0"
    );

    let toggled_off = toggle_statement_explain_at(&explained.replacement, 0).unwrap();
    assert_eq!(
        toggled_off.replacement,
        "-- @name orders_probe\nSELECT id FROM orders WHERE total > 0"
    );

    let legacy = toggle_statement_explain_at("EXPLAIN ANALYZE VERBOSE SELECT 1;", 0).unwrap();
    assert_eq!(legacy.replacement, "SELECT 1");
    let modern = toggle_statement_explain_at(
        "EXPLAIN (FORMAT JSON, COSTS false) WITH c AS (SELECT 1) SELECT * FROM c;",
        0,
    )
    .unwrap();
    assert_eq!(modern.replacement, "WITH c AS (SELECT 1) SELECT * FROM c");

    assert_eq!(
        toggle_statement_explain_at("BEGIN;", 0),
        Err(StatementOpError::NotExplainable)
    );
    assert_eq!(
        toggle_statement_explain_at("SET work_mem = '8MB';", 0),
        Err(StatementOpError::NotExplainable)
    );

    let sub = wrap_statement_in_subquery_at("WITH x AS (SELECT 1)\r\nSELECT * FROM x;", 0).unwrap();
    assert_eq!(
        sub.replacement,
        "SELECT *\r\nFROM (\r\n  WITH x AS (SELECT 1)\r\n  SELECT * FROM x\r\n) AS sub"
    );
    let tmp = wrap_statement_in_temp_table_at("-- keep\nTABLE orders;", 10).unwrap();
    assert_eq!(
        tmp.replacement,
        "-- keep\nCREATE TEMP TABLE tmp_result AS\nTABLE orders"
    );
    assert_eq!(tmp.cursor, "-- keep\nCREATE TEMP TABLE ".len());

    for bad in ["INSERT INTO t VALUES (1);", "DELETE FROM t;", "BEGIN;"] {
        assert_eq!(
            wrap_statement_in_subquery_at(bad, 0),
            Err(StatementOpError::NotWrappableInSubquery)
        );
        assert_eq!(
            wrap_statement_in_temp_table_at(bad, 0),
            Err(StatementOpError::NotWrappableInTempTable)
        );
    }

    let one_del = delete_statement_at("SELECT 1;", 2).unwrap();
    assert_eq!(one_del.range, 0..9);
    assert!(one_del.replacement.is_empty());

    let multi = "SELECT 1;\n\nSELECT 2;\n\nSELECT 3;";
    let del_first = delete_statement_at(multi, 2).unwrap();
    assert_eq!(del_first.range, 0..11);
    assert_eq!(&multi[del_first.range.end..], "SELECT 2;\n\nSELECT 3;");

    let del_mid = delete_statement_at(multi, 13).unwrap();
    let mut after_mid = multi.to_owned();
    after_mid.replace_range(del_mid.range, &del_mid.replacement);
    assert_eq!(after_mid, "SELECT 1;\n\nSELECT 3;");

    let two = "SELECT 1;\n\nSELECT 2;";
    let del_last = delete_statement_at(two, two.len() - 2).unwrap();
    let mut after_last = two.to_owned();
    after_last.replace_range(del_last.range, &del_last.replacement);
    assert_eq!(after_last, "SELECT 1;");
}

#[test]
fn distinct_returning_json_agg_and_do_block_transform_and_refuse_safely() {
    // 1. DISTINCT toggle on single-line, multi-line, SELECT ALL, and DISTINCT ON refusal.
    let add_dist = toggle_statement_distinct_at("SELECT a, b FROM t", 3).unwrap();
    assert_eq!(add_dist.replacement, "SELECT DISTINCT a, b FROM t");
    let strip_dist = toggle_statement_distinct_at(&add_dist.replacement, 3).unwrap();
    assert_eq!(strip_dist.replacement, "SELECT a, b FROM t");

    let ml_dist = toggle_statement_distinct_at("SELECT DISTINCT\n  a FROM t", 0).unwrap();
    assert_eq!(ml_dist.replacement, "SELECT\n  a FROM t");

    let all_dist = toggle_statement_distinct_at("SELECT ALL a FROM t", 0).unwrap();
    assert_eq!(all_dist.replacement, "SELECT DISTINCT a FROM t");

    assert_eq!(
        toggle_statement_distinct_at("SELECT DISTINCT ON (a) a FROM t", 0),
        Err(StatementOpError::ComplexDistinctClause)
    );
    assert_eq!(
        toggle_statement_distinct_at("INSERT INTO t VALUES (1)", 0),
        Err(StatementOpError::NotDistinctToggleable)
    );

    // 2. RETURNING * toggle on single-line, multiline/trailing-comment, DELETE/MERGE, and custom refusal.
    let add_ret = toggle_statement_returning_at("INSERT INTO t VALUES (1)", 0).unwrap();
    assert_eq!(add_ret.replacement, "INSERT INTO t VALUES (1) RETURNING *");
    let strip_ret = toggle_statement_returning_at(&add_ret.replacement, 0).unwrap();
    assert_eq!(strip_ret.replacement, "INSERT INTO t VALUES (1)");

    let ml_ret = toggle_statement_returning_at("DELETE FROM t\nWHERE id = 1 -- filter", 0).unwrap();
    assert_eq!(
        ml_ret.replacement,
        "DELETE FROM t\nWHERE id = 1 -- filter\nRETURNING *"
    );
    let ml_strip = toggle_statement_returning_at(&ml_ret.replacement, 0).unwrap();
    assert_eq!(
        ml_strip.replacement,
        "DELETE FROM t\nWHERE id = 1 -- filter"
    );

    assert_eq!(
        toggle_statement_returning_at("INSERT INTO t VALUES (1) RETURNING id", 0),
        Err(StatementOpError::ComplexReturningClause)
    );
    assert_eq!(
        toggle_statement_returning_at("SELECT 1", 0),
        Err(StatementOpError::NotReturningToggleable)
    );

    // 3. jsonb_agg wrapping preserves CRLF / leading comments and refuses non-queries.
    let jwrap = wrap_statement_in_json_agg_at("-- keep\r\nSELECT id FROM t;", 10).unwrap();
    assert_eq!(
        jwrap.replacement,
        "-- keep\r\nSELECT COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb) AS rows_json\r\nFROM (\r\n  SELECT id FROM t\r\n) AS sub"
    );
    assert_eq!(
        wrap_statement_in_json_agg_at("DELETE FROM t;", 0),
        Err(StatementOpError::NotWrappableInJsonAgg)
    );

    // 4. DO block wrapping chooses collision-free dollar tag, handles trailing comment, and refuses BEGIN/DO.
    let do_basic = wrap_statement_in_do_block_at("UPDATE t SET x = 1 -- note", 0).unwrap();
    assert_eq!(
        do_basic.replacement,
        "DO $$\nBEGIN\n  UPDATE t SET x = 1 -- note\n  ;\nEND\n$$"
    );
    let do_dollar = wrap_statement_in_do_block_at("SELECT $$hi$$", 0).unwrap();
    assert!(do_dollar.replacement.starts_with("DO $do$\nBEGIN\n"));
    assert!(do_dollar.replacement.ends_with("\nEND\n$do$"));

    for bad in ["DO $$ BEGIN NULL; END $$;", "BEGIN;", "VACUUM t;"] {
        assert_eq!(
            wrap_statement_in_do_block_at(bad, 0),
            Err(StatementOpError::NotWrappableInDoBlock)
        );
    }
}

#[test]
fn wrap_exists_temp_view_and_materialized_cte_wrap_queries_and_preserve_neighbors() {
    let sql = "SELECT 1;\r\n-- keep comment\r\nSELECT id FROM users;\r\nSELECT 2;";
    let cursor = sql.find("FROM users").expect("middle query");

    let exists = wrap_statement_in_exists_at(sql, cursor).expect("exists wrap");
    let mut exists_buf = sql.to_owned();
    exists_buf.replace_range(exists.range, &exists.replacement);
    assert_eq!(
        exists_buf,
        "SELECT 1;\r\n-- keep comment\r\nSELECT EXISTS (\r\n  SELECT id FROM users\r\n) AS has_rows;\r\nSELECT 2;"
    );

    let view = wrap_statement_in_temp_view_at(sql, cursor).expect("temp view wrap");
    let mut view_buf = sql.to_owned();
    view_buf.replace_range(view.range, &view.replacement);
    assert_eq!(
        view_buf,
        "SELECT 1;\r\n-- keep comment\r\nCREATE OR REPLACE TEMP VIEW tmp_view AS\r\n  SELECT id FROM users;\r\nSELECT 2;"
    );

    let cte = wrap_statement_in_materialized_cte_at(sql, cursor).expect("materialized cte wrap");
    let mut cte_buf = sql.to_owned();
    cte_buf.replace_range(cte.range, &cte.replacement);
    assert_eq!(
        cte_buf,
        "SELECT 1;\r\n-- keep comment\r\nWITH base AS MATERIALIZED (\r\n  SELECT id FROM users\r\n)\r\nSELECT * FROM base;\r\nSELECT 2;"
    );

    for bad in [
        "DELETE FROM users;",
        "CREATE TEMP TABLE t (id int);",
        "BEGIN;",
    ] {
        assert_eq!(
            wrap_statement_in_exists_at(bad, 0),
            Err(StatementOpError::NotWrappableInExists)
        );
        assert_eq!(
            wrap_statement_in_temp_view_at(bad, 0),
            Err(StatementOpError::NotWrappableInTempView)
        );
        assert_eq!(
            wrap_statement_in_materialized_cte_at(bad, 0),
            Err(StatementOpError::NotWrappableInMaterializedCte)
        );
    }
}

#[test]
fn toggle_for_update_adds_strips_and_refuses_complex_or_non_query_clauses() {
    let single = "SELECT 1; SELECT id FROM jobs WHERE state = 'ready'; SELECT 2;";
    let cursor = single.find("FROM jobs").expect("middle query");

    let added = toggle_statement_for_update_at(single, cursor).expect("add skip locked");
    let mut buf = single.to_owned();
    buf.replace_range(added.range, &added.replacement);
    assert_eq!(
        buf,
        "SELECT 1; SELECT id FROM jobs WHERE state = 'ready' FOR UPDATE SKIP LOCKED; SELECT 2;"
    );

    let stripped = toggle_statement_for_update_at(&buf, added.cursor).expect("strip skip locked");
    buf.replace_range(stripped.range, &stripped.replacement);
    assert_eq!(buf, single);

    for variant in [
        "SELECT id\r\nFROM jobs\r\nFOR UPDATE;",
        "SELECT id\r\nFROM jobs\r\nFOR UPDATE NOWAIT;",
        "SELECT id\r\nFROM jobs\r\nFOR UPDATE SKIP LOCKED;",
    ] {
        let stripped = toggle_statement_for_update_at(variant, 0).expect("strip lock clause");
        let mut out = variant.to_owned();
        out.replace_range(stripped.range, &stripped.replacement);
        assert_eq!(out, "SELECT id\r\nFROM jobs;");
    }

    let with_sub_for = "SELECT substring(name FROM 1 FOR 3) FROM jobs;";
    let added_sub = toggle_statement_for_update_at(with_sub_for, 0).expect("ignore paren FOR");
    let mut sub_out = with_sub_for.to_owned();
    sub_out.replace_range(added_sub.range, &added_sub.replacement);
    assert_eq!(
        sub_out,
        "SELECT substring(name FROM 1 FOR 3) FROM jobs FOR UPDATE SKIP LOCKED;"
    );

    for complex in [
        "SELECT id FROM jobs FOR SHARE;",
        "SELECT id FROM jobs FOR KEY SHARE;",
        "SELECT id FROM jobs FOR NO KEY UPDATE;",
        "SELECT id FROM jobs FOR UPDATE OF jobs;",
        "SELECT id FROM jobs FOR UPDATE LIMIT 5;",
    ] {
        assert_eq!(
            toggle_statement_for_update_at(complex, 0),
            Err(StatementOpError::ComplexLockClause)
        );
    }

    for non_query in [
        "DELETE FROM jobs;",
        "WITH d AS (SELECT 1) DELETE FROM jobs;",
        "BEGIN;",
        "VALUES (1);",
    ] {
        assert_eq!(
            toggle_statement_for_update_at(non_query, 0),
            Err(StatementOpError::NotForUpdateToggleable)
        );
    }
}

#[test]
fn wrap_not_materialized_cte_row_number_and_prepare_isolate_statements_and_refuse_invalid_heads() {
    let sql = "SELECT 1;\r\n-- leading comment\r\nSELECT id, label FROM jobs;\r\nSELECT 3;";
    let cursor = sql.find("FROM jobs").expect("middle query");

    let cte_edit =
        wrap_statement_in_not_materialized_cte_at(sql, cursor).expect("not materialized cte wrap");
    let mut cte_out = sql.to_owned();
    cte_out.replace_range(cte_edit.range, &cte_edit.replacement);
    assert_eq!(
        cte_out,
        "SELECT 1;\r\n-- leading comment\r\nWITH base AS NOT MATERIALIZED (\r\n  SELECT id, label FROM jobs\r\n)\r\nSELECT * FROM base;\r\nSELECT 3;"
    );

    let rn_edit = wrap_statement_in_row_number_at(sql, cursor).expect("row_number wrap");
    let mut rn_out = sql.to_owned();
    rn_out.replace_range(rn_edit.range, &rn_edit.replacement);
    assert_eq!(
        rn_out,
        "SELECT 1;\r\n-- leading comment\r\nSELECT row_number() OVER () AS row_num, sub.*\r\nFROM (\r\n  SELECT id, label FROM jobs\r\n) AS sub;\r\nSELECT 3;"
    );

    let prep_edit = wrap_statement_in_prepare_at(sql, cursor).expect("prepare wrap");
    let mut prep_out = sql.to_owned();
    prep_out.replace_range(prep_edit.range, &prep_edit.replacement);
    assert_eq!(
        prep_out,
        "SELECT 1;\r\n-- leading comment\r\nPREPARE ignatius_stmt AS\r\nSELECT id, label FROM jobs;\r\nSELECT 3;"
    );

    for query in [
        "VALUES (1);",
        "TABLE jobs;",
        "WITH x AS (SELECT 1) SELECT * FROM x;",
    ] {
        assert!(wrap_statement_in_not_materialized_cte_at(query, 0).is_ok());
        assert!(wrap_statement_in_row_number_at(query, 0).is_ok());
        assert!(wrap_statement_in_prepare_at(query, 0).is_ok());
    }

    for dml in [
        "INSERT INTO jobs VALUES (1);",
        "UPDATE jobs SET state = 'ok';",
        "DELETE FROM jobs WHERE id = 1;",
        "MERGE INTO jobs USING src ON jobs.id = src.id WHEN MATCHED THEN DELETE;",
    ] {
        assert_eq!(
            wrap_statement_in_not_materialized_cte_at(dml, 0),
            Err(StatementOpError::NotWrappableInNotMaterializedCte)
        );
        assert_eq!(
            wrap_statement_in_row_number_at(dml, 0),
            Err(StatementOpError::NotWrappableInRowNumber)
        );
        assert!(wrap_statement_in_prepare_at(dml, 0).is_ok(), "{dml}");
    }

    for bad_all in [
        "CREATE TEMP TABLE t (id int);",
        "VACUUM;",
        "PREPARE ignatius_stmt AS SELECT 1;",
    ] {
        assert_eq!(
            wrap_statement_in_not_materialized_cte_at(bad_all, 0),
            Err(StatementOpError::NotWrappableInNotMaterializedCte)
        );
        assert_eq!(
            wrap_statement_in_row_number_at(bad_all, 0),
            Err(StatementOpError::NotWrappableInRowNumber)
        );
        assert_eq!(
            wrap_statement_in_prepare_at(bad_all, 0),
            Err(StatementOpError::NotWrappableInPrepare)
        );
    }
}

#[test]
fn toggle_on_conflict_do_nothing_adds_strips_handles_returning_and_refuses_invalid_shapes() {
    let single = "SELECT 1; INSERT INTO jobs (id) VALUES (1); SELECT 2;";
    let cursor = single.find("INTO jobs").expect("middle insert");

    let added = toggle_statement_on_conflict_do_nothing_at(single, cursor).expect("add conflict");
    let mut buf = single.to_owned();
    buf.replace_range(added.range, &added.replacement);
    assert_eq!(
        buf,
        "SELECT 1; INSERT INTO jobs (id) VALUES (1) ON CONFLICT DO NOTHING; SELECT 2;"
    );

    let stripped =
        toggle_statement_on_conflict_do_nothing_at(&buf, added.cursor).expect("strip conflict");
    buf.replace_range(stripped.range, &stripped.replacement);
    assert_eq!(buf, single);

    let with_returning = "INSERT INTO jobs (id) VALUES (1) RETURNING *;";
    let added_ret =
        toggle_statement_on_conflict_do_nothing_at(with_returning, 0).expect("before returning");
    let mut ret_buf = with_returning.to_owned();
    ret_buf.replace_range(added_ret.range, &added_ret.replacement);
    assert_eq!(
        ret_buf,
        "INSERT INTO jobs (id) VALUES (1) ON CONFLICT DO NOTHING RETURNING *;"
    );
    let stripped_ret =
        toggle_statement_on_conflict_do_nothing_at(&ret_buf, 0).expect("strip before returning");
    ret_buf.replace_range(stripped_ret.range, &stripped_ret.replacement);
    assert_eq!(ret_buf, with_returning);

    let multiline_ret = "INSERT INTO jobs (id)\r\nVALUES (1) -- note\r\nRETURNING id;";
    let added_multi =
        toggle_statement_on_conflict_do_nothing_at(multiline_ret, 0).expect("multi returning");
    let mut multi_buf = multiline_ret.to_owned();
    multi_buf.replace_range(added_multi.range, &added_multi.replacement);
    assert_eq!(
        multi_buf,
        "INSERT INTO jobs (id)\r\nVALUES (1) -- note\r\nON CONFLICT DO NOTHING\r\nRETURNING id;"
    );
    let stripped_multi =
        toggle_statement_on_conflict_do_nothing_at(&multi_buf, 0).expect("strip multi returning");
    multi_buf.replace_range(stripped_multi.range, &stripped_multi.replacement);
    assert_eq!(multi_buf, multiline_ret);

    let insert_join = "INSERT INTO dst (id) SELECT a.id FROM a JOIN b ON a.id = b.id;";
    let added_join = toggle_statement_on_conflict_do_nothing_at(insert_join, 0)
        .expect("join ON is not ON CONFLICT");
    let mut join_buf = insert_join.to_owned();
    join_buf.replace_range(added_join.range, &added_join.replacement);
    assert_eq!(
        join_buf,
        "INSERT INTO dst (id) SELECT a.id FROM a JOIN b ON a.id = b.id ON CONFLICT DO NOTHING;"
    );

    for non_insert in [
        "SELECT 1;",
        "UPDATE jobs SET state = 'ok';",
        "DELETE FROM jobs;",
        "WITH s AS (SELECT 1) INSERT INTO jobs VALUES (1);",
    ] {
        assert_eq!(
            toggle_statement_on_conflict_do_nothing_at(non_insert, 0),
            Err(StatementOpError::NotOnConflictToggleable)
        );
    }

    for complex in [
        "INSERT INTO jobs (id) VALUES (1) ON CONFLICT (id) DO NOTHING;",
        "INSERT INTO jobs (id) VALUES (1) ON CONFLICT ON CONSTRAINT jobs_pkey DO NOTHING;",
        "INSERT INTO jobs (id) VALUES (1) ON CONFLICT (id) DO UPDATE SET state = 'dup';",
    ] {
        assert_eq!(
            toggle_statement_on_conflict_do_nothing_at(complex, 0),
            Err(StatementOpError::ComplexOnConflictClause)
        );
    }

    let oversized = format!(
        "INSERT INTO jobs VALUES ({});",
        "1".repeat(MAX_STATEMENT_OP_BYTES)
    );
    assert_eq!(
        toggle_statement_on_conflict_do_nothing_at(&oversized, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn not_exists_json_pretty_explain_json_and_fetch_first_wrap_toggle_and_refuse_safely() {
    let multi = "SELECT 1;\n-- active query\nSELECT id, name\nFROM items\nORDER BY id;";
    let cursor = multi.find("FROM items").unwrap();

    // 1. wrap_statement_in_not_exists_at preserves sibling and leading comments.
    let not_exists = wrap_statement_in_not_exists_at(multi, cursor).expect("not exists wrap");
    let mut buf1 = multi.to_owned();
    buf1.replace_range(not_exists.range, &not_exists.replacement);
    assert_eq!(
        buf1,
        "SELECT 1;\n-- active query\nSELECT NOT EXISTS (\n  SELECT id, name\n  FROM items\n  ORDER BY id\n) AS is_empty;"
    );

    // 2. wrap_statement_in_json_pretty_at wraps indented body.
    let json_pretty = wrap_statement_in_json_pretty_at(multi, cursor).expect("json pretty wrap");
    let mut buf2 = multi.to_owned();
    buf2.replace_range(json_pretty.range, &json_pretty.replacement);
    assert_eq!(
        buf2,
        "SELECT 1;\n-- active query\nSELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)) AS rows_json\nFROM (\n  SELECT id, name\n  FROM items\n  ORDER BY id\n) AS sub;"
    );

    // 3. wrap_statement_in_explain_json_at wraps query/DML and refuses existing EXPLAIN or DDL.
    let dml = "UPDATE items SET name = 'ok';";
    let explain_json = wrap_statement_in_explain_json_at(dml, 0).expect("explain json dml");
    let mut buf3 = dml.to_owned();
    buf3.replace_range(explain_json.range, &explain_json.replacement);
    assert_eq!(buf3, "EXPLAIN (FORMAT JSON)\nUPDATE items SET name = 'ok';");
    assert_eq!(
        wrap_statement_in_explain_json_at("EXPLAIN SELECT 1;", 0),
        Err(StatementOpError::NotWrappableInExplainJson)
    );
    assert_eq!(
        wrap_statement_in_explain_json_at("CREATE TABLE foo (id int);", 0),
        Err(StatementOpError::NotWrappableInExplainJson)
    );

    // Refusals on DML for NOT EXISTS / jsonb_pretty.
    assert_eq!(
        wrap_statement_in_not_exists_at(dml, 0),
        Err(StatementOpError::NotWrappableInNotExists)
    );
    assert_eq!(
        wrap_statement_in_json_pretty_at(dml, 0),
        Err(StatementOpError::NotWrappableInJsonPretty)
    );

    // 4. toggle_statement_fetch_first_at adds and removes simple trailing FETCH clauses.
    let single = "SELECT id FROM items ORDER BY id;";
    let added = toggle_statement_fetch_first_at(single, 0).expect("add fetch first");
    let mut fbuf = single.to_owned();
    fbuf.replace_range(added.range, &added.replacement);
    assert_eq!(
        fbuf,
        "SELECT id FROM items ORDER BY id FETCH FIRST 100 ROWS ONLY;"
    );
    let removed = toggle_statement_fetch_first_at(&fbuf, 0).expect("remove fetch first");
    fbuf.replace_range(removed.range, &removed.replacement);
    assert_eq!(fbuf, single);

    let crlf_multi = "SELECT id\r\nFROM items\r\nORDER BY id;";
    let added_crlf = toggle_statement_fetch_first_at(crlf_multi, 0).expect("add crlf fetch");
    let mut crlf_buf = crlf_multi.to_owned();
    crlf_buf.replace_range(added_crlf.range, &added_crlf.replacement);
    assert_eq!(
        crlf_buf,
        "SELECT id\r\nFROM items\r\nORDER BY id\r\nFETCH FIRST 100 ROWS ONLY;"
    );
    let rem_crlf = toggle_statement_fetch_first_at(&crlf_buf, 0).expect("rem crlf fetch");
    crlf_buf.replace_range(rem_crlf.range, &rem_crlf.replacement);
    assert_eq!(crlf_buf, crlf_multi);

    // Variants without count or using NEXT / ROW.
    for variant in [
        "SELECT id FROM items FETCH NEXT 25 ROWS ONLY;",
        "SELECT id FROM items FETCH FIRST ROW ONLY;",
        "SELECT id FROM items FETCH NEXT ROW ONLY;",
    ] {
        let rem = toggle_statement_fetch_first_at(variant, 0).expect("strip fetch variant");
        let mut out = variant.to_owned();
        out.replace_range(rem.range, &rem.replacement);
        assert_eq!(out, "SELECT id FROM items;");
    }

    for non_query in ["INSERT INTO t VALUES (1);", "CREATE TABLE t (id int);"] {
        assert_eq!(
            toggle_statement_fetch_first_at(non_query, 0),
            Err(StatementOpError::NotFetchFirstToggleable)
        );
    }

    for complex in [
        "SELECT id FROM items LIMIT 10;",
        "SELECT id FROM items OFFSET 5;",
        "SELECT id FROM items FOR UPDATE;",
        "SELECT id FROM items FETCH FIRST 10 ROWS WITH TIES;",
        "SELECT id FROM items FETCH FIRST 10 ROWS ONLY OFFSET 5;",
    ] {
        assert_eq!(
            toggle_statement_fetch_first_at(complex, 0),
            Err(StatementOpError::ComplexFetchClause)
        );
    }
}

#[test]
fn statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_and_validate() {
    let script = "SELECT 1;\n-- probe query\nSELECT id, name FROM orders WHERE active;\nSELECT 2;";
    let cursor = script.find("FROM orders").expect("middle query");

    // 1. EXPLAIN (ANALYZE, BUFFERS) wrap preserves sibling statements and leading comments.
    let exp_edit =
        wrap_statement_in_explain_analyze_buffers_at(script, cursor).expect("explain analyze");
    let mut exp_buf = script.to_owned();
    exp_buf.replace_range(exp_edit.range, &exp_edit.replacement);
    assert_eq!(
        exp_buf,
        "SELECT 1;\n-- probe query\nEXPLAIN (ANALYZE, BUFFERS)\nSELECT id, name FROM orders WHERE active;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_explain_analyze_buffers_at("EXPLAIN SELECT 1;", 0),
        Err(StatementOpError::NotWrappableInExplainAnalyzeBuffers)
    );
    assert_eq!(
        wrap_statement_in_explain_analyze_buffers_at("CREATE TABLE x (id int);", 0),
        Err(StatementOpError::NotWrappableInExplainAnalyzeBuffers)
    );

    // 2. to_jsonb(sub.*) AS row_json wrap preserves comments and rejects DML/DDL.
    let row_edit = wrap_statement_in_row_json_at(script, cursor).expect("row json");
    let mut row_buf = script.to_owned();
    row_buf.replace_range(row_edit.range, &row_edit.replacement);
    assert_eq!(
        row_buf,
        "SELECT 1;\n-- probe query\nSELECT to_jsonb(sub.*) AS row_json\nFROM (\n  SELECT id, name FROM orders WHERE active\n) AS sub;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_row_json_at("INSERT INTO t VALUES (1);", 0),
        Err(StatementOpError::NotWrappableInRowJson)
    );

    // 3. count(DISTINCT sub.*) + count(*) wrap preserves comments and rejects DML/DDL.
    let cnt_edit = wrap_statement_in_distinct_count_at(script, cursor).expect("distinct count");
    let mut cnt_buf = script.to_owned();
    cnt_buf.replace_range(cnt_edit.range, &cnt_edit.replacement);
    assert_eq!(
        cnt_buf,
        "SELECT 1;\n-- probe query\nSELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows\nFROM (\n  SELECT id, name FROM orders WHERE active\n) AS sub;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_distinct_count_at("UPDATE t SET a = 1;", 0),
        Err(StatementOpError::NotWrappableInDistinctCount)
    );

    // 4. toggle_statement_offset_at composes with LIMIT, removes ROW/ROWS, and refuses complex shapes.
    let with_limit = "SELECT id FROM items ORDER BY id LIMIT 50;";
    let added = toggle_statement_offset_at(with_limit, 0).expect("add offset");
    let mut off_buf = with_limit.to_owned();
    off_buf.replace_range(added.range, &added.replacement);
    assert_eq!(
        off_buf,
        "SELECT id FROM items ORDER BY id LIMIT 50 OFFSET 100;"
    );
    let removed = toggle_statement_offset_at(&off_buf, 0).expect("remove offset");
    off_buf.replace_range(removed.range, &removed.replacement);
    assert_eq!(off_buf, with_limit);

    for variant in [
        "SELECT id FROM items OFFSET 25 ROW;",
        "SELECT id FROM items OFFSET 25 ROWS;",
    ] {
        let strip = toggle_statement_offset_at(variant, 0).expect("strip offset variant");
        let mut out = variant.to_owned();
        out.replace_range(strip.range, &strip.replacement);
        assert_eq!(out, "SELECT id FROM items;");
    }

    let crlf_multi = "SELECT id\r\nFROM items\r\nORDER BY id;";
    let added_crlf = toggle_statement_offset_at(crlf_multi, 0).expect("add crlf offset");
    let mut crlf_buf = crlf_multi.to_owned();
    crlf_buf.replace_range(added_crlf.range, &added_crlf.replacement);
    assert_eq!(
        crlf_buf,
        "SELECT id\r\nFROM items\r\nORDER BY id\r\nOFFSET 100;"
    );
    let rem_crlf = toggle_statement_offset_at(&crlf_buf, 0).expect("rem crlf offset");
    crlf_buf.replace_range(rem_crlf.range, &rem_crlf.replacement);
    assert_eq!(crlf_buf, crlf_multi);

    for non_query in ["INSERT INTO t VALUES (1);", "DROP TABLE t;"] {
        assert_eq!(
            toggle_statement_offset_at(non_query, 0),
            Err(StatementOpError::NotOffsetToggleable)
        );
    }

    for complex in [
        "SELECT id FROM items FETCH FIRST 10 ROWS ONLY;",
        "SELECT id FROM items FOR UPDATE;",
        "SELECT id FROM items OFFSET 10 LIMIT 5;",
        "SELECT id FROM items OFFSET $1;",
        "SELECT id FROM (SELECT 1 OFFSET 1) s OFFSET 5 OFFSET 2;",
    ] {
        assert_eq!(
            toggle_statement_offset_at(complex, 0),
            Err(StatementOpError::ComplexOffsetClause)
        );
    }
}

#[test]
fn explain_analyze_json_result_checksum_declare_cursor_and_for_share_isolate_statement_and_validate()
 {
    let script = "SELECT 1;\n-- probe query\nSELECT id, name FROM orders WHERE active;\nSELECT 2;";
    let cursor = script.find("FROM orders").expect("target statement");

    // 1. EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) isolates middle statement and preserves comment.
    let exp =
        wrap_statement_in_explain_analyze_json_at(script, cursor).expect("wrap explain json+");
    let mut exp_buf = script.to_owned();
    exp_buf.replace_range(exp.range, &exp.replacement);
    assert_eq!(
        exp_buf,
        "SELECT 1;\n-- probe query\nEXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)\nSELECT id, name FROM orders WHERE active;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_explain_analyze_json_at("EXPLAIN SELECT 1;", 0),
        Err(StatementOpError::NotWrappableInExplainAnalyzeJson)
    );
    assert_eq!(
        wrap_statement_in_explain_analyze_json_at("DROP TABLE t;", 0),
        Err(StatementOpError::NotWrappableInExplainAnalyzeJson)
    );

    // 2. Result checksum isolates middle query and refuses DML.
    let cksum = wrap_statement_in_result_checksum_at(script, cursor).expect("wrap checksum");
    let mut cksum_buf = script.to_owned();
    cksum_buf.replace_range(cksum.range, &cksum.replacement);
    assert_eq!(
        cksum_buf,
        "SELECT 1;\n-- probe query\nSELECT count(*) AS row_count, md5(COALESCE(string_agg(md5(sub.*::text), '' ORDER BY sub.*::text), '')) AS result_md5\nFROM (\n  SELECT id, name FROM orders WHERE active\n) AS sub;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_result_checksum_at("DELETE FROM orders;", 0),
        Err(StatementOpError::NotWrappableInResultChecksum)
    );

    // 3. Declare cursor isolates middle query and preserves CRLF.
    let crlf_sql = "SELECT 1;\r\n-- cursor probe\r\nSELECT id FROM orders;\r\nSELECT 2;";
    let cur = wrap_statement_in_declare_cursor_at(crlf_sql, crlf_sql.find("FROM orders").unwrap())
        .expect("wrap cursor");
    let mut cur_buf = crlf_sql.to_owned();
    cur_buf.replace_range(cur.range, &cur.replacement);
    assert_eq!(
        cur_buf,
        "SELECT 1;\r\n-- cursor probe\r\nDECLARE ignatius_cur CURSOR FOR\r\nSELECT id FROM orders;\r\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_declare_cursor_at("UPDATE t SET a = 1;", 0),
        Err(StatementOpError::NotWrappableInDeclareCursor)
    );

    // 4. FOR SHARE toggles cleanly on single-line and CRLF multiline queries and refuses FOR UPDATE / OF.
    let base = "SELECT id FROM items ORDER BY id;";
    let added = toggle_statement_for_share_at(base, 0).expect("add FOR SHARE");
    let mut share_buf = base.to_owned();
    share_buf.replace_range(added.range, &added.replacement);
    assert_eq!(share_buf, "SELECT id FROM items ORDER BY id FOR SHARE;");
    let removed = toggle_statement_for_share_at(&share_buf, 0).expect("remove FOR SHARE");
    share_buf.replace_range(removed.range, &removed.replacement);
    assert_eq!(share_buf, base);

    for variant in [
        "SELECT id FROM items FOR SHARE NOWAIT;",
        "SELECT id FROM items FOR SHARE SKIP LOCKED;",
    ] {
        let strip = toggle_statement_for_share_at(variant, 0).expect("strip FOR SHARE variant");
        let mut out = variant.to_owned();
        out.replace_range(strip.range, &strip.replacement);
        assert_eq!(out, "SELECT id FROM items;");
    }

    let crlf_multi = "SELECT id\r\nFROM items\r\nORDER BY id;";
    let added_crlf = toggle_statement_for_share_at(crlf_multi, 0).expect("add crlf FOR SHARE");
    let mut crlf_buf = crlf_multi.to_owned();
    crlf_buf.replace_range(added_crlf.range, &added_crlf.replacement);
    assert_eq!(
        crlf_buf,
        "SELECT id\r\nFROM items\r\nORDER BY id\r\nFOR SHARE;"
    );
    let rem_crlf = toggle_statement_for_share_at(&crlf_buf, 0).expect("rem crlf FOR SHARE");
    crlf_buf.replace_range(rem_crlf.range, &rem_crlf.replacement);
    assert_eq!(crlf_buf, crlf_multi);

    assert_eq!(
        toggle_statement_for_share_at("INSERT INTO t VALUES (1);", 0),
        Err(StatementOpError::NotForShareToggleable)
    );
    assert_eq!(
        toggle_statement_for_share_at("SELECT id FROM items FOR UPDATE;", 0),
        Err(StatementOpError::ComplexLockClause)
    );
    assert_eq!(
        toggle_statement_for_share_at("SELECT id FROM items FOR SHARE OF items;", 0),
        Err(StatementOpError::ComplexLockClause)
    );

    let near_limit = format!("SELECT '{}'", "x".repeat(MAX_STATEMENT_OP_BYTES - 12));
    assert_eq!(
        toggle_statement_for_share_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn explain_verbose_settings_duplicate_rows_temp_table_drop_and_for_no_key_update_isolate_statement_and_validate()
 {
    let script = "SELECT 1;\n-- probe query\nSELECT id, name FROM orders WHERE active;\nSELECT 2;";
    let cursor = script.find("FROM orders").expect("target statement");

    // 1. EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON) isolates middle statement and preserves comment.
    let exp = wrap_statement_in_explain_verbose_settings_at(script, cursor)
        .expect("wrap explain verbose settings");
    let mut exp_buf = script.to_owned();
    exp_buf.replace_range(exp.range, &exp.replacement);
    assert_eq!(
        exp_buf,
        "SELECT 1;\n-- probe query\nEXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)\nSELECT id, name FROM orders WHERE active;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_explain_verbose_settings_at("EXPLAIN SELECT 1;", 0),
        Err(StatementOpError::NotWrappableInExplainVerboseSettings)
    );
    assert_eq!(
        wrap_statement_in_explain_verbose_settings_at("DROP TABLE t;", 0),
        Err(StatementOpError::NotWrappableInExplainVerboseSettings)
    );

    // 2. Duplicate rows wrapper isolates middle query and refuses DML.
    let dup = wrap_statement_in_duplicate_rows_at(script, cursor).expect("wrap duplicate rows");
    let mut dup_buf = script.to_owned();
    dup_buf.replace_range(dup.range, &dup.replacement);
    assert_eq!(
        dup_buf,
        "SELECT 1;\n-- probe query\nSELECT to_jsonb(sub.*) AS row_json, count(*) AS duplicate_count\nFROM (\n  SELECT id, name FROM orders WHERE active\n) AS sub\nGROUP BY to_jsonb(sub.*)\nHAVING count(*) > 1\nORDER BY duplicate_count DESC;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_duplicate_rows_at("DELETE FROM orders;", 0),
        Err(StatementOpError::NotWrappableInDuplicateRows)
    );

    // 3. Temp table ON COMMIT DROP isolates middle query, preserves CRLF, and refuses DML.
    let crlf_sql = "SELECT 1;\r\n-- temp probe\r\nSELECT id FROM orders;\r\nSELECT 2;";
    let tmp = wrap_statement_in_temp_table_drop_at(crlf_sql, crlf_sql.find("FROM orders").unwrap())
        .expect("wrap temp table drop");
    let mut tmp_buf = crlf_sql.to_owned();
    tmp_buf.replace_range(tmp.range, &tmp.replacement);
    assert_eq!(
        tmp_buf,
        "SELECT 1;\r\n-- temp probe\r\nCREATE TEMP TABLE tmp_result ON COMMIT DROP AS\r\nSELECT id FROM orders;\r\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_temp_table_drop_at("UPDATE t SET a = 1;", 0),
        Err(StatementOpError::NotWrappableInTempTableDrop)
    );

    // 4. FOR NO KEY UPDATE toggles cleanly on single-line and CRLF multiline queries and refuses other lock modes / OF.
    let base = "SELECT id FROM items ORDER BY id;";
    let added = toggle_statement_for_no_key_update_at(base, 0).expect("add FOR NO KEY UPDATE");
    let mut lock_buf = base.to_owned();
    lock_buf.replace_range(added.range, &added.replacement);
    assert_eq!(
        lock_buf,
        "SELECT id FROM items ORDER BY id FOR NO KEY UPDATE;"
    );
    let removed =
        toggle_statement_for_no_key_update_at(&lock_buf, 0).expect("remove FOR NO KEY UPDATE");
    lock_buf.replace_range(removed.range, &removed.replacement);
    assert_eq!(lock_buf, base);

    for variant in [
        "SELECT id FROM items FOR NO KEY UPDATE NOWAIT;",
        "SELECT id FROM items FOR NO KEY UPDATE SKIP LOCKED;",
    ] {
        let strip = toggle_statement_for_no_key_update_at(variant, 0)
            .expect("strip FOR NO KEY UPDATE variant");
        let mut out = variant.to_owned();
        out.replace_range(strip.range, &strip.replacement);
        assert_eq!(out, "SELECT id FROM items;");
    }

    let crlf_multi = "SELECT id\r\nFROM items\r\nORDER BY id;";
    let added_crlf =
        toggle_statement_for_no_key_update_at(crlf_multi, 0).expect("add crlf FOR NO KEY UPDATE");
    let mut crlf_buf = crlf_multi.to_owned();
    crlf_buf.replace_range(added_crlf.range, &added_crlf.replacement);
    assert_eq!(
        crlf_buf,
        "SELECT id\r\nFROM items\r\nORDER BY id\r\nFOR NO KEY UPDATE;"
    );
    let rem_crlf =
        toggle_statement_for_no_key_update_at(&crlf_buf, 0).expect("rem crlf FOR NO KEY UPDATE");
    crlf_buf.replace_range(rem_crlf.range, &rem_crlf.replacement);
    assert_eq!(crlf_buf, crlf_multi);

    assert_eq!(
        toggle_statement_for_no_key_update_at("INSERT INTO t VALUES (1);", 0),
        Err(StatementOpError::NotForNoKeyUpdateToggleable)
    );
    for complex in [
        "SELECT id FROM items FOR UPDATE;",
        "SELECT id FROM items FOR SHARE;",
        "SELECT id FROM items FOR KEY SHARE;",
        "SELECT id FROM items FOR NO KEY UPDATE OF items;",
    ] {
        assert_eq!(
            toggle_statement_for_no_key_update_at(complex, 0),
            Err(StatementOpError::ComplexLockClause),
            "{complex}"
        );
    }

    let near_limit = format!("SELECT '{}'", "x".repeat(MAX_STATEMENT_OP_BYTES - 20));
    assert_eq!(
        toggle_statement_for_no_key_update_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn explain_analyze_verbose_sample_rows_distinct_rows_and_for_key_share_work_cleanly() {
    // 1. EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON) preserves leading comments and refuses DDL.
    let led = "-- full verbose plan\nSELECT id FROM orders;\nSELECT 2;";
    let exp = wrap_statement_in_explain_analyze_verbose_at(led, led.find("orders").unwrap())
        .expect("wrap explain analyze verbose");
    let mut exp_buf = led.to_owned();
    exp_buf.replace_range(exp.range, &exp.replacement);
    assert_eq!(
        exp_buf,
        "-- full verbose plan\nEXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)\nSELECT id FROM orders;\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_explain_analyze_verbose_at("CREATE TABLE x (id int);", 0),
        Err(StatementOpError::NotWrappableInExplainAnalyzeVerbose)
    );

    // 2. Sample rows wraps query cleanly and refuses DML.
    let smpl = wrap_statement_in_sample_rows_at("SELECT id, tag FROM items;", 0)
        .expect("wrap sample rows");
    assert_eq!(
        smpl.replacement,
        "SELECT *\nFROM (\n  SELECT id, tag FROM items\n) AS sub\nORDER BY random()\nLIMIT 20"
    );
    assert_eq!(
        wrap_statement_in_sample_rows_at("DELETE FROM items;", 0),
        Err(StatementOpError::NotWrappableInSampleRows)
    );

    // 3. Distinct rows isolates middle query, preserves CRLF, and refuses DML.
    let crlf_sql = "SELECT 1;\r\n-- distinct probe\r\nSELECT tag FROM orders;\r\nSELECT 2;";
    let dist = wrap_statement_in_distinct_rows_at(crlf_sql, crlf_sql.find("FROM orders").unwrap())
        .expect("wrap distinct rows");
    let mut dist_buf = crlf_sql.to_owned();
    dist_buf.replace_range(dist.range, &dist.replacement);
    assert_eq!(
        dist_buf,
        "SELECT 1;\r\n-- distinct probe\r\nSELECT DISTINCT *\r\nFROM (\r\n  SELECT tag FROM orders\r\n) AS sub;\r\nSELECT 2;"
    );
    assert_eq!(
        wrap_statement_in_distinct_rows_at("UPDATE t SET a = 1;", 0),
        Err(StatementOpError::NotWrappableInDistinctRows)
    );

    // 4. FOR KEY SHARE toggles cleanly on single-line and CRLF multiline queries and refuses other lock modes / OF.
    let base = "SELECT id FROM items ORDER BY id;";
    let added = toggle_statement_for_key_share_at(base, 0).expect("add FOR KEY SHARE");
    let mut lock_buf = base.to_owned();
    lock_buf.replace_range(added.range, &added.replacement);
    assert_eq!(lock_buf, "SELECT id FROM items ORDER BY id FOR KEY SHARE;");
    let removed = toggle_statement_for_key_share_at(&lock_buf, 0).expect("remove FOR KEY SHARE");
    lock_buf.replace_range(removed.range, &removed.replacement);
    assert_eq!(lock_buf, base);

    for variant in [
        "SELECT id FROM items FOR KEY SHARE NOWAIT;",
        "SELECT id FROM items FOR KEY SHARE SKIP LOCKED;",
    ] {
        let strip =
            toggle_statement_for_key_share_at(variant, 0).expect("strip FOR KEY SHARE variant");
        let mut out = variant.to_owned();
        out.replace_range(strip.range, &strip.replacement);
        assert_eq!(out, "SELECT id FROM items;");
    }

    let crlf_multi = "SELECT id\r\nFROM items\r\nORDER BY id;";
    let added_crlf =
        toggle_statement_for_key_share_at(crlf_multi, 0).expect("add crlf FOR KEY SHARE");
    let mut crlf_buf = crlf_multi.to_owned();
    crlf_buf.replace_range(added_crlf.range, &added_crlf.replacement);
    assert_eq!(
        crlf_buf,
        "SELECT id\r\nFROM items\r\nORDER BY id\r\nFOR KEY SHARE;"
    );
    let rem_crlf = toggle_statement_for_key_share_at(&crlf_buf, 0).expect("rem crlf FOR KEY SHARE");
    crlf_buf.replace_range(rem_crlf.range, &rem_crlf.replacement);
    assert_eq!(crlf_buf, crlf_multi);

    assert_eq!(
        toggle_statement_for_key_share_at("INSERT INTO t VALUES (1);", 0),
        Err(StatementOpError::NotForKeyShareToggleable)
    );
    for complex in [
        "SELECT id FROM items FOR UPDATE;",
        "SELECT id FROM items FOR SHARE;",
        "SELECT id FROM items FOR NO KEY UPDATE;",
        "SELECT id FROM items FOR KEY SHARE OF items;",
    ] {
        assert_eq!(
            toggle_statement_for_key_share_at(complex, 0),
            Err(StatementOpError::ComplexLockClause),
            "{complex}"
        );
    }

    let near_limit = format!("SELECT '{}'", "x".repeat(MAX_STATEMENT_OP_BYTES - 15));
    assert_eq!(
        toggle_statement_for_key_share_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn explain_costs_off_explain_wal_first_row_and_union_all_ops_transform_and_refuse_safely() {
    // 1. EXPLAIN (COSTS OFF) and EXPLAIN (ANALYZE, BUFFERS, WAL) preserve comments & CRLF.
    let crlf_dml = "-- tag\r\nDELETE FROM items WHERE id = 1;";
    let costs_off = wrap_statement_in_explain_costs_off_at(crlf_dml, 0).expect("explain costs off");
    assert_eq!(
        costs_off.replacement,
        "-- tag\r\nEXPLAIN (COSTS OFF)\r\nDELETE FROM items WHERE id = 1"
    );
    let wal = wrap_statement_in_explain_wal_at(crlf_dml, 0).expect("explain wal");
    assert_eq!(
        wal.replacement,
        "-- tag\r\nEXPLAIN (ANALYZE, BUFFERS, WAL)\r\nDELETE FROM items WHERE id = 1"
    );
    assert_eq!(
        wrap_statement_in_explain_costs_off_at("CREATE TABLE x (id int);", 0),
        Err(StatementOpError::NotWrappableInExplainCostsOff)
    );
    assert_eq!(
        wrap_statement_in_explain_wal_at("BEGIN;", 0),
        Err(StatementOpError::NotWrappableInExplainWal)
    );

    // 2. First row wraps SELECT/WITH/VALUES and refuses DML/TX.
    let with_q = "-- note\nWITH s AS (SELECT 1 AS a) SELECT * FROM s;";
    let first_row = wrap_statement_in_first_row_at(with_q, 0).expect("wrap first row");
    assert_eq!(
        first_row.replacement,
        "-- note\nSELECT *\nFROM (\n  WITH s AS (SELECT 1 AS a) SELECT * FROM s\n) AS sub\nLIMIT 1"
    );
    assert_eq!(
        wrap_statement_in_first_row_at("DELETE FROM items;", 0),
        Err(StatementOpError::NotWrappableInFirstRow)
    );

    // 3. toggle_statement_union_all_at handles single, chained, and parenthesized UNION / UNION ALL.
    let u_base = "SELECT 1\nUNION\nSELECT 2\nUNION\nSELECT 3;";
    let u_all = toggle_statement_union_all_at(u_base, 0).expect("add ALL");
    let mut u_buf = u_base.to_owned();
    u_buf.replace_range(u_all.range, &u_all.replacement);
    assert_eq!(u_buf, "SELECT 1\nUNION ALL\nSELECT 2\nUNION ALL\nSELECT 3;");
    let u_back = toggle_statement_union_all_at(&u_buf, 0).expect("remove ALL");
    u_buf.replace_range(u_back.range, &u_back.replacement);
    assert_eq!(u_buf, u_base);

    let paren = "(SELECT 1 ORDER BY 1) UNION (SELECT 2 ORDER BY 1);";
    let paren_all = toggle_statement_union_all_at(paren, 0).expect("paren add ALL");
    let mut paren_buf = paren.to_owned();
    paren_buf.replace_range(paren_all.range, &paren_all.replacement);
    assert_eq!(
        paren_buf,
        "(SELECT 1 ORDER BY 1) UNION ALL (SELECT 2 ORDER BY 1);"
    );

    // Ignores nested CTE UNION without top-level UNION.
    assert_eq!(
        toggle_statement_union_all_at(
            "WITH u AS (SELECT 1 UNION SELECT 2) SELECT 'UNION' FROM u /* UNION */;",
            0
        ),
        Err(StatementOpError::NotUnionAllToggleable)
    );
    assert_eq!(
        toggle_statement_union_all_at("SELECT 1 UNION DISTINCT SELECT 2;", 0),
        Err(StatementOpError::ComplexUnionClause)
    );
    assert_eq!(
        toggle_statement_union_all_at("SELECT 1 UNION ALL SELECT 2 UNION SELECT 3;", 0),
        Err(StatementOpError::ComplexUnionClause)
    );
    assert_eq!(
        toggle_statement_union_all_at("SELECT 1 UNION /* keep */ ALL SELECT 2;", 0),
        Err(StatementOpError::ComplexUnionClause)
    );
    assert_eq!(
        toggle_statement_union_all_at("CREATE VIEW v AS SELECT 1 UNION SELECT 2;", 0),
        Err(StatementOpError::NotUnionAllToggleable)
    );

    let near_limit = format!(
        "SELECT 1 UNION SELECT '{}'",
        "x".repeat(MAX_STATEMENT_OP_BYTES - 26)
    );
    assert_eq!(
        toggle_statement_union_all_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn explain_yaml_no_timing_explain_xml_and_nowait_ops_work_and_refuse_safely() {
    let comment_sql = "-- keep comment\nSELECT 1;";
    let yaml = wrap_statement_in_explain_yaml_at(comment_sql, 0).expect("explain yaml");
    assert_eq!(
        yaml.replacement,
        "-- keep comment\nEXPLAIN (FORMAT YAML)\nSELECT 1"
    );

    let no_timing =
        wrap_statement_in_explain_no_timing_at(comment_sql, 0).expect("explain no timing");
    assert_eq!(
        no_timing.replacement,
        "-- keep comment\nEXPLAIN (ANALYZE, BUFFERS, TIMING OFF)\nSELECT 1"
    );

    let xml = wrap_statement_in_explain_xml_at(comment_sql, 0).expect("explain xml");
    assert_eq!(
        xml.replacement,
        "-- keep comment\nEXPLAIN (FORMAT XML)\nSELECT 1"
    );

    for bad in ["CREATE TABLE t (id int);", "EXPLAIN SELECT 1;"] {
        assert_eq!(
            wrap_statement_in_explain_yaml_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainYaml)
        );
        assert_eq!(
            wrap_statement_in_explain_no_timing_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainNoTiming)
        );
        assert_eq!(
            wrap_statement_in_explain_xml_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainXml)
        );
    }

    for clause in [
        "FOR UPDATE",
        "FOR NO KEY UPDATE",
        "FOR SHARE",
        "FOR KEY SHARE",
    ] {
        let base = format!("SELECT id FROM orders {clause};");
        let add = toggle_statement_nowait_at(&base, 0).expect("add NOWAIT");
        let mut buf = base.clone();
        buf.replace_range(add.range, &add.replacement);
        assert_eq!(buf, format!("SELECT id FROM orders {clause} NOWAIT;"));

        let remove = toggle_statement_nowait_at(&buf, 0).expect("remove NOWAIT");
        buf.replace_range(remove.range, &remove.replacement);
        assert_eq!(buf, base);
    }

    assert_eq!(
        toggle_statement_nowait_at("SELECT 1;", 0),
        Err(StatementOpError::NotNowaitToggleable)
    );
    assert_eq!(
        toggle_statement_nowait_at("INSERT INTO t VALUES (1);", 0),
        Err(StatementOpError::NotNowaitToggleable)
    );
    assert_eq!(
        toggle_statement_nowait_at("SELECT 1 FOR UPDATE SKIP LOCKED;", 0),
        Err(StatementOpError::ComplexLockClause)
    );
    assert_eq!(
        toggle_statement_nowait_at("SELECT 1 FOR UPDATE OF orders;", 0),
        Err(StatementOpError::ComplexLockClause)
    );
    assert_eq!(
        toggle_statement_nowait_at("SELECT 1 FOR UPDATE /* keep */ NOWAIT;", 0),
        Err(StatementOpError::ComplexLockClause)
    );

    let near_limit = format!(
        "SELECT '{}' FOR UPDATE",
        "x".repeat(MAX_STATEMENT_OP_BYTES - 24)
    );
    assert_eq!(
        toggle_statement_nowait_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn explain_summary_settings_verbose_and_skip_locked_work_and_refuse_safely() {
    let comment_sql = "-- keep comment\r\nSELECT 1;";
    let summary = wrap_statement_in_explain_summary_at(comment_sql, 0).expect("explain summary");
    assert_eq!(
        summary.replacement,
        "-- keep comment\r\nEXPLAIN (SUMMARY ON)\r\nSELECT 1"
    );

    let settings = wrap_statement_in_explain_settings_at(comment_sql, 0).expect("explain settings");
    assert_eq!(
        settings.replacement,
        "-- keep comment\r\nEXPLAIN (SETTINGS ON)\r\nSELECT 1"
    );

    let verbose = wrap_statement_in_explain_verbose_at(comment_sql, 0).expect("explain verbose");
    assert_eq!(
        verbose.replacement,
        "-- keep comment\r\nEXPLAIN (VERBOSE)\r\nSELECT 1"
    );

    for bad in ["CREATE TABLE t (id int);", "EXPLAIN SELECT 1;"] {
        assert_eq!(
            wrap_statement_in_explain_summary_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainSummary)
        );
        assert_eq!(
            wrap_statement_in_explain_settings_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainSettings)
        );
        assert_eq!(
            wrap_statement_in_explain_verbose_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainVerbose)
        );
    }

    for clause in [
        "FOR UPDATE",
        "FOR NO KEY UPDATE",
        "FOR SHARE",
        "FOR KEY SHARE",
    ] {
        let base = format!("SELECT id FROM orders {clause};");
        let add = toggle_statement_skip_locked_at(&base, 0).expect("add SKIP LOCKED");
        let mut buf = base.clone();
        buf.replace_range(add.range, &add.replacement);
        assert_eq!(buf, format!("SELECT id FROM orders {clause} SKIP LOCKED;"));

        let remove = toggle_statement_skip_locked_at(&buf, 0).expect("remove SKIP LOCKED");
        buf.replace_range(remove.range, &remove.replacement);
        assert_eq!(buf, base);
    }

    let multi = "SELECT 1;\nSELECT id FROM orders FOR UPDATE;\nSELECT 2;";
    let edit = toggle_statement_skip_locked_at(multi, 14).expect("second stmt toggle");
    let mut edited_multi = multi.to_owned();
    edited_multi.replace_range(edit.range, &edit.replacement);
    assert_eq!(
        edited_multi,
        "SELECT 1;\nSELECT id FROM orders FOR UPDATE SKIP LOCKED;\nSELECT 2;"
    );

    assert_eq!(
        toggle_statement_skip_locked_at("SELECT 1;", 0),
        Err(StatementOpError::NotSkipLockedToggleable)
    );
    assert_eq!(
        toggle_statement_skip_locked_at(
            "WITH w AS (INSERT INTO t VALUES (1)) SELECT * FROM w FOR UPDATE;",
            0
        ),
        Err(StatementOpError::NotSkipLockedToggleable)
    );
    assert_eq!(
        toggle_statement_skip_locked_at("SELECT 1 FOR UPDATE NOWAIT;", 0),
        Err(StatementOpError::ComplexLockClause)
    );
    assert_eq!(
        toggle_statement_skip_locked_at("SELECT 1 FOR UPDATE OF orders;", 0),
        Err(StatementOpError::ComplexLockClause)
    );
    assert_eq!(
        toggle_statement_skip_locked_at("SELECT 1 FOR UPDATE /* keep */ SKIP LOCKED;", 0),
        Err(StatementOpError::ComplexLockClause)
    );
    assert_eq!(
        toggle_statement_skip_locked_at("SELECT 1 FOR UPDATE SKIP /* keep */ LOCKED;", 0),
        Err(StatementOpError::ComplexLockClause)
    );

    let near_limit = format!(
        "SELECT '{}' FOR UPDATE",
        "x".repeat(MAX_STATEMENT_OP_BYTES - 24)
    );
    assert_eq!(
        toggle_statement_skip_locked_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn explain_buffers_column_nulls_intersect_all_and_except_all_work_and_refuse_safely() {
    let comment_sql = "-- keep comment\r\nSELECT 1;";
    let buffers = wrap_statement_in_explain_buffers_at(comment_sql, 0).expect("explain buffers");
    assert_eq!(
        buffers.replacement,
        "-- keep comment\r\nEXPLAIN (BUFFERS)\r\nSELECT 1"
    );

    let nulls = wrap_statement_in_column_nulls_at(comment_sql, 0).expect("column nulls");
    assert_eq!(
        nulls.replacement,
        "-- keep comment\r\nSELECT kv.key AS column_name, count(*) AS total_rows, count(*) FILTER (WHERE json_typeof(kv.value) = 'null') AS null_or_json_null_count, count(*) FILTER (WHERE json_typeof(kv.value) <> 'null') AS other_value_count\r\nFROM (\r\n  SELECT 1\r\n) AS sub\r\nCROSS JOIN LATERAL json_each(to_json(sub.*)) WITH ORDINALITY AS kv(key, value, ordinality)\r\nGROUP BY kv.ordinality, kv.key\r\nORDER BY kv.ordinality"
    );
    for ok in [
        "VALUES (1, NULL);",
        "WITH cte AS (SELECT 1 AS a) SELECT * FROM cte;",
        "TABLE orders;",
    ] {
        assert!(wrap_statement_in_column_nulls_at(ok, 0).is_ok(), "{ok}");
    }

    for bad in ["CREATE TABLE t (id int);", "EXPLAIN SELECT 1;"] {
        assert_eq!(
            wrap_statement_in_explain_buffers_at(bad, 0),
            Err(StatementOpError::NotWrappableInExplainBuffers)
        );
        assert_eq!(
            wrap_statement_in_column_nulls_at(bad, 0),
            Err(StatementOpError::NotWrappableInColumnNulls)
        );
    }
    assert_eq!(
        wrap_statement_in_column_nulls_at("DELETE FROM orders WHERE id = 1;", 0),
        Err(StatementOpError::NotWrappableInColumnNulls)
    );

    let intersect_chain = "VALUES (1), (1) INTERSECT VALUES (1) INTERSECT VALUES (1);";
    let add_intersect =
        toggle_statement_intersect_all_at(intersect_chain, 0).expect("add INTERSECT ALL");
    let mut intersect_buf = intersect_chain.to_owned();
    intersect_buf.replace_range(add_intersect.range, &add_intersect.replacement);
    assert_eq!(
        intersect_buf,
        "VALUES (1), (1) INTERSECT ALL VALUES (1) INTERSECT ALL VALUES (1);"
    );
    let remove_intersect =
        toggle_statement_intersect_all_at(&intersect_buf, 0).expect("remove INTERSECT ALL");
    intersect_buf.replace_range(remove_intersect.range, &remove_intersect.replacement);
    assert_eq!(intersect_buf, intersect_chain);

    let except_chain = "VALUES (1), (1) EXCEPT VALUES (1) EXCEPT VALUES (2);";
    let add_except = toggle_statement_except_all_at(except_chain, 0).expect("add EXCEPT ALL");
    let mut except_buf = except_chain.to_owned();
    except_buf.replace_range(add_except.range, &add_except.replacement);
    assert_eq!(
        except_buf,
        "VALUES (1), (1) EXCEPT ALL VALUES (1) EXCEPT ALL VALUES (2);"
    );
    let remove_except = toggle_statement_except_all_at(&except_buf, 0).expect("remove EXCEPT ALL");
    except_buf.replace_range(remove_except.range, &remove_except.replacement);
    assert_eq!(except_buf, except_chain);

    let multi = concat!(
        "SELECT 1 UNION SELECT 2;\n",
        "SELECT * FROM (SELECT 1 INTERSECT SELECT 1) sub INTERSECT SELECT 1;\n",
        "SELECT 3 EXCEPT SELECT 4;",
    );
    let cursor = multi.find("sub INTERSECT").unwrap();
    let edit_multi =
        toggle_statement_intersect_all_at(multi, cursor).expect("middle INTERSECT toggle");
    let mut multi_out = multi.to_owned();
    multi_out.replace_range(edit_multi.range, &edit_multi.replacement);
    assert_eq!(
        multi_out,
        concat!(
            "SELECT 1 UNION SELECT 2;\n",
            "SELECT * FROM (SELECT 1 INTERSECT SELECT 1) sub INTERSECT ALL SELECT 1;\n",
            "SELECT 3 EXCEPT SELECT 4;",
        )
    );

    assert_eq!(
        toggle_statement_intersect_all_at("SELECT 1 UNION SELECT 2;", 0),
        Err(StatementOpError::NotIntersectAllToggleable)
    );
    assert_eq!(
        toggle_statement_intersect_all_at("INSERT INTO t VALUES (1);", 0),
        Err(StatementOpError::NotIntersectAllToggleable)
    );
    assert_eq!(
        toggle_statement_except_all_at("SELECT 1 INTERSECT SELECT 2;", 0),
        Err(StatementOpError::NotExceptAllToggleable)
    );
    assert_eq!(
        toggle_statement_except_all_at(
            "WITH w AS (SELECT 1 EXCEPT SELECT 2) DELETE FROM t USING w;",
            0
        ),
        Err(StatementOpError::NotExceptAllToggleable)
    );

    for bad_intersect in [
        "SELECT 1 INTERSECT DISTINCT SELECT 1;",
        "SELECT 1 INTERSECT SELECT 1 INTERSECT ALL SELECT 1;",
        "SELECT 1 INTERSECT /* keep */ ALL SELECT 1;",
    ] {
        assert_eq!(
            toggle_statement_intersect_all_at(bad_intersect, 0),
            Err(StatementOpError::ComplexIntersectClause),
            "{bad_intersect}"
        );
    }

    for bad_except in [
        "SELECT 1 EXCEPT DISTINCT SELECT 1;",
        "SELECT 1 EXCEPT SELECT 1 EXCEPT ALL SELECT 1;",
        "SELECT 1 EXCEPT /* keep */ ALL SELECT 1;",
    ] {
        assert_eq!(
            toggle_statement_except_all_at(bad_except, 0),
            Err(StatementOpError::ComplexExceptClause),
            "{bad_except}"
        );
    }

    let near_limit = format!(
        "SELECT '{}' INTERSECT SELECT 'y'",
        "x".repeat(MAX_STATEMENT_OP_BYTES - 32)
    );
    assert_eq!(
        toggle_statement_intersect_all_at(&near_limit, 0),
        Err(StatementOpError::TooLarge)
    );
    let near_limit_except = format!(
        "SELECT '{}' EXCEPT SELECT 'y'",
        "x".repeat(MAX_STATEMENT_OP_BYTES - 29)
    );
    assert_eq!(
        toggle_statement_except_all_at(&near_limit_except, 0),
        Err(StatementOpError::TooLarge)
    );
}

#[test]
fn column_nulls_refuses_a_data_modifying_with_and_keeps_read_only_ones() {
    for sql in [
        "WITH d AS (DELETE FROM w RETURNING *) SELECT * FROM d",
        "with d as materialized (insert into w values (1) returning *) select * from d",
        "WITH a AS (SELECT 1), b(id) AS NOT MATERIALIZED (/* c */ UPDATE w SET id = 2 RETURNING id) SELECT * FROM b",
        "WITH x AS (SELECT 1) DELETE FROM w",
        "WITH x AS (SELECT 1), y AS (SELECT 2) MERGE INTO w USING x ON false WHEN NOT MATCHED THEN DO NOTHING",
        "WITH o AS (WITH d AS (DELETE FROM w RETURNING *) SELECT * FROM d) SELECT * FROM o",
        "-- note\nWITH d AS (\n  DELETE FROM w RETURNING *\n)\nSELECT * FROM d;",
    ] {
        assert_eq!(
            wrap_statement_in_column_nulls_at(sql, sql.len().saturating_sub(2)),
            Err(StatementOpError::NotWrappableInColumnNulls),
            "{sql}"
        );
    }
    for sql in [
        "WITH a AS (SELECT 'delete me' AS note) SELECT * FROM a",
        "WITH a AS (SELECT id FROM w) SELECT * FROM a FOR UPDATE",
        "WITH a AS (SELECT id FROM w FOR NO KEY UPDATE) SELECT * FROM a",
        "WITH a AS (SELECT \"delete\", update FROM w) SELECT count(update) AS insert FROM a",
        "WITH update AS (SELECT 1) SELECT * FROM update",
    ] {
        assert!(wrap_statement_in_column_nulls_at(sql, 0).is_ok(), "{sql}");
    }
}

type Wrap = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;

#[test]
fn read_query_wraps_refuse_a_data_modifying_with() {
    use StatementOpError as E;

    let writes = "WITH d AS (DELETE FROM w RETURNING *) SELECT * FROM d";
    let family: [(Wrap, E); 21] = [
        (wrap_statement_in_count_at, E::NotWrappableInCount),
        (wrap_statement_in_subquery_at, E::NotWrappableInSubquery),
        (wrap_statement_in_temp_table_at, E::NotWrappableInTempTable),
        (wrap_statement_in_json_agg_at, E::NotWrappableInJsonAgg),
        (wrap_statement_in_exists_at, E::NotWrappableInExists),
        (wrap_statement_in_temp_view_at, E::NotWrappableInTempView),
        (
            wrap_statement_in_materialized_cte_at,
            E::NotWrappableInMaterializedCte,
        ),
        (
            wrap_statement_in_not_materialized_cte_at,
            E::NotWrappableInNotMaterializedCte,
        ),
        (wrap_statement_in_row_number_at, E::NotWrappableInRowNumber),
        (wrap_statement_in_not_exists_at, E::NotWrappableInNotExists),
        (
            wrap_statement_in_json_pretty_at,
            E::NotWrappableInJsonPretty,
        ),
        (wrap_statement_in_row_json_at, E::NotWrappableInRowJson),
        (
            wrap_statement_in_distinct_count_at,
            E::NotWrappableInDistinctCount,
        ),
        (
            wrap_statement_in_result_checksum_at,
            E::NotWrappableInResultChecksum,
        ),
        (
            wrap_statement_in_declare_cursor_at,
            E::NotWrappableInDeclareCursor,
        ),
        (
            wrap_statement_in_duplicate_rows_at,
            E::NotWrappableInDuplicateRows,
        ),
        (
            wrap_statement_in_temp_table_drop_at,
            E::NotWrappableInTempTableDrop,
        ),
        (
            wrap_statement_in_sample_rows_at,
            E::NotWrappableInSampleRows,
        ),
        (
            wrap_statement_in_distinct_rows_at,
            E::NotWrappableInDistinctRows,
        ),
        (wrap_statement_in_first_row_at, E::NotWrappableInFirstRow),
        (
            wrap_statement_in_column_nulls_at,
            E::NotWrappableInColumnNulls,
        ),
    ];
    for (wrap, refusal) in family {
        assert_eq!(wrap(writes, 0), Err(refusal.clone()), "{refusal:?}");
        assert!(refusal.message().contains("read-only WITH"), "{refusal:?}");
        for reads in [
            "WITH a AS (SELECT 'delete me' AS note) SELECT * FROM a",
            "WITH a AS (SELECT id FROM w) SELECT * FROM a FOR UPDATE",
        ] {
            assert!(wrap(reads, 0).is_ok(), "{refusal:?}: {reads}");
        }
    }

    // PREPARE and EXPLAIN take data-modifying statements by design.
    let accepting: [Wrap; 15] = [
        wrap_statement_in_prepare_at,
        wrap_statement_in_explain_json_at,
        wrap_statement_in_explain_analyze_buffers_at,
        wrap_statement_in_explain_analyze_json_at,
        wrap_statement_in_explain_verbose_settings_at,
        wrap_statement_in_explain_analyze_verbose_at,
        wrap_statement_in_explain_costs_off_at,
        wrap_statement_in_explain_wal_at,
        wrap_statement_in_explain_yaml_at,
        wrap_statement_in_explain_no_timing_at,
        wrap_statement_in_explain_xml_at,
        wrap_statement_in_explain_summary_at,
        wrap_statement_in_explain_settings_at,
        wrap_statement_in_explain_verbose_at,
        wrap_statement_in_explain_buffers_at,
    ];
    for (index, wrap) in accepting.into_iter().enumerate() {
        assert!(wrap(writes, 0).is_ok(), "accepting wrap {index}");
    }
}

/// `SEARCH` and `CYCLE` sit between a CTE body and the statement after the list,
/// and may name columns after the keywords that start a write.
const RECURSIVE: &str =
    "WITH RECURSIVE r AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM r WHERE id < 3)";

#[test]
fn a_search_or_cycle_clause_cannot_hide_a_write_from_a_wrap() {
    for tail in [
        "SEARCH DEPTH FIRST BY id SET ord DELETE FROM t USING r WHERE t.id = r.id",
        "SEARCH BREADTH FIRST BY id, \"n\" SET ord INSERT INTO t SELECT id FROM r",
        "CYCLE id SET seen USING path DELETE FROM t USING r WHERE t.id = r.id",
        "CYCLE id, n SET seen TO 'Y' DEFAULT 'N' USING path UPDATE t SET id = 1 FROM r",
        "SEARCH DEPTH FIRST BY id SET ord CYCLE id SET seen USING path /* c */ DELETE FROM t",
        "SEARCH DEPTH FIRST BY id SET ord, d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
        "SEARCH DEPTH FIRST BY id SET ord, b AS (SELECT 1) DELETE FROM t",
    ] {
        let sql = format!("{RECURSIVE} {tail}");
        assert_eq!(
            wrap_statement_in_count_at(&sql, 0),
            Err(StatementOpError::NotWrappableInCount),
            "{sql}"
        );
    }
    for tail in [
        "SEARCH DEPTH FIRST BY id SET ord SELECT * FROM r ORDER BY ord",
        "SEARCH DEPTH FIRST BY update, set SET delete SELECT * FROM r",
        "CYCLE merge SET insert TO 'Y' DEFAULT 'N' USING update SELECT * FROM r",
        "SEARCH BREADTH FIRST BY id SET delete CYCLE id SET merge USING insert SELECT * FROM r",
    ] {
        let sql = format!("{RECURSIVE} {tail}");
        assert!(wrap_statement_in_count_at(&sql, 0).is_ok(), "{sql}");
    }
}

#[test]
fn row_lock_and_set_op_toggles_refuse_a_data_modifying_with() {
    use StatementOpError as E;

    let toggles: [(Wrap, &str, E); 9] = [
        (
            toggle_statement_for_update_at,
            "",
            E::NotForUpdateToggleable,
        ),
        (toggle_statement_for_share_at, "", E::NotForShareToggleable),
        (
            toggle_statement_for_no_key_update_at,
            "",
            E::NotForNoKeyUpdateToggleable,
        ),
        (
            toggle_statement_for_key_share_at,
            "",
            E::NotForKeyShareToggleable,
        ),
        // FOR SHARE, because FOR UPDATE holds a keyword that also starts a write.
        (
            toggle_statement_nowait_at,
            " FOR SHARE",
            E::NotNowaitToggleable,
        ),
        (
            toggle_statement_skip_locked_at,
            " FOR SHARE",
            E::NotSkipLockedToggleable,
        ),
        (
            toggle_statement_union_all_at,
            " UNION SELECT 1",
            E::NotUnionAllToggleable,
        ),
        (
            toggle_statement_intersect_all_at,
            " INTERSECT SELECT 1",
            E::NotIntersectAllToggleable,
        ),
        (
            toggle_statement_except_all_at,
            " EXCEPT SELECT 1",
            E::NotExceptAllToggleable,
        ),
    ];
    let writes = [
        "WITH w AS (DELETE FROM t RETURNING id) SELECT id FROM w".to_owned(),
        "with a as (select 1), w(id) as materialized (/* c */ update t set id = 2 returning id) select id from w".to_owned(),
        "WITH a AS (SELECT 1 AS id) INSERT INTO t SELECT id FROM a".to_owned(),
        format!("{RECURSIVE} SEARCH DEPTH FIRST BY id SET ord INSERT INTO t SELECT id FROM r"),
        format!("{RECURSIVE} CYCLE id SET seen USING path INSERT INTO t SELECT id FROM r"),
    ];
    for (index, (toggle, suffix, refusal)) in toggles.into_iter().enumerate() {
        for write in &writes {
            let sql = format!("{write}{suffix};");
            assert_eq!(
                toggle(&sql, 0),
                Err(refusal.clone()),
                "toggle {index}: {sql}"
            );
        }
    }
}

#[test]
fn row_lock_toggles_work_on_a_read_only_with_that_already_locks_for_update() {
    let with = "WITH a AS (SELECT 1 AS id) SELECT * FROM a";
    let apply = |toggle: Wrap, sql: &str| {
        let edit = toggle(sql, 0).unwrap_or_else(|error| panic!("{sql}: {error:?}"));
        let mut out = sql.to_owned();
        out.replace_range(edit.range, &edit.replacement);
        out
    };

    let locks: [(Wrap, &str); 2] = [
        (toggle_statement_for_update_at, "FOR UPDATE"),
        (toggle_statement_for_no_key_update_at, "FOR NO KEY UPDATE"),
    ];
    let suffixes: [(Wrap, &str); 2] = [
        (toggle_statement_nowait_at, "NOWAIT"),
        (toggle_statement_skip_locked_at, "SKIP LOCKED"),
    ];
    for (toggle, lock) in locks {
        let locked = format!("{with} {lock};");
        assert_eq!(apply(toggle, &locked), format!("{with};"));
        for (toggle_suffix, suffix) in suffixes {
            let suffixed = format!("{with} {lock} {suffix};");
            assert_eq!(apply(toggle_suffix, &locked), suffixed);
            assert_eq!(apply(toggle_suffix, &suffixed), locked);
            assert_eq!(apply(toggle, &suffixed), format!("{with};"));
        }
        // A different lock is refused as a lock conflict, not as a write.
        assert_eq!(
            toggle_statement_for_share_at(&locked, 0),
            Err(StatementOpError::ComplexLockClause),
            "{locked}"
        );
    }

    let added = apply(toggle_statement_for_update_at, with);
    assert_eq!(added, format!("{with} FOR UPDATE SKIP LOCKED"));
    assert_eq!(apply(toggle_statement_for_update_at, &added), with);
}

#[test]
fn set_op_toggles_read_past_names_that_match_write_keywords() {
    let sql = "WITH a AS (SELECT 1 AS id) SELECT id AS update FROM a UNION SELECT 2;";
    let edit = toggle_statement_union_all_at(sql, 0).expect("add ALL");
    let mut out = sql.to_owned();
    out.replace_range(edit.range, &edit.replacement);
    assert_eq!(out, sql.replace("UNION", "UNION ALL"));
}

#[test]
fn a_mis_read_string_cannot_hide_a_data_modifying_with_from_a_wrap() {
    for sql in [
        "WITH x AS (SELECT name'\\'), d AS (DELETE FROM t RETURNING *) SELECT * FROM d -- '",
        "WITH x AS (SELECT a$e'\\'), d AS (DELETE FROM t RETURNING *) SELECT * FROM d -- '",
        "WITH x AS (SELECT E'a'\n'\\'' ), d AS (DELETE FROM t RETURNING *) SELECT * FROM d -- '",
        // Not a quoting case: the scanner must read `é$$` as one name, or the
        // `$$` opens a dollar quote that swallows the DELETE.
        "WITH é$$ AS (SELECT 1), d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
    ] {
        assert_eq!(
            wrap_statement_in_count_at(sql, 0),
            Err(StatementOpError::NotWrappableInCount),
            "{sql:?}"
        );
    }
}

#[test]
fn a_comment_ended_by_a_carriage_return_cannot_get_a_write_past_a_wrap() {
    let writes = "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d";
    for sql in [
        "WITH a AS (SELECT 1 --c\r), d AS (DELETE FROM t RETURNING *) SELECT * FROM d".to_owned(),
        format!("--c\r{writes}"),
        format!("({writes})"),
        format!("(({writes}))"),
        format!("-- c\r{}", writes.replacen(") SELECT", ")\nSELECT", 1)),
    ] {
        assert_eq!(
            wrap_statement_in_temp_table_at(&sql, sql.len() - 1),
            Err(StatementOpError::NotWrappableInTempTable),
            "{sql:?}"
        );
        assert_eq!(
            wrap_statement_in_count_at(&sql, sql.len() - 1),
            Err(StatementOpError::NotWrappableInCount),
            "{sql:?}"
        );
    }
}

#[test]
fn comment_editing_treats_a_carriage_return_as_a_line_end() {
    let apply = |sql: &str, edit: StatementEdit| {
        let mut out = sql.to_owned();
        out.replace_range(edit.range, &edit.replacement);
        out
    };
    // Removing comments must not remove the code after a lone CR.
    let sql = "DELETE FROM t --c\rWHERE id = 1";
    let stripped = apply(sql, strip_statement_comments_at(sql, 0).expect("strips"));
    assert!(stripped.contains("WHERE id = 1"), "{stripped:?}");
    // Commenting a statement out must comment every line the server sees.
    let sql = "EXPLAIN\rDELETE FROM t";
    let commented = apply(sql, toggle_statement_comment_at(sql, 0).expect("comments"));
    assert_eq!(commented, "-- EXPLAIN\r-- DELETE FROM t");
    let back = apply(
        &commented,
        toggle_statement_comment_at(&commented, 0).expect("uncomments"),
    );
    assert_eq!(back, sql);
}

#[test]
fn transforms_never_write_onto_a_trailing_comment_line() {
    // Comment removal, minify and format are not listed: they move comments.
    type Transform = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;
    let transforms: [(&str, Transform); 61] = [
        ("concurrently", toggle_statement_concurrently_at),
        ("not valid", toggle_statement_not_valid_at),
        ("if exists", toggle_statement_if_exists_at),
        ("if not exists", toggle_statement_if_not_exists_at),
        ("cte", wrap_statement_in_cte_at),
        ("count", wrap_statement_in_count_at),
        ("subquery", wrap_statement_in_subquery_at),
        ("temp table", wrap_statement_in_temp_table_at),
        ("json agg", wrap_statement_in_json_agg_at),
        ("exists", wrap_statement_in_exists_at),
        ("temp view", wrap_statement_in_temp_view_at),
        ("materialized", wrap_statement_in_materialized_cte_at),
        (
            "not materialized",
            wrap_statement_in_not_materialized_cte_at,
        ),
        ("row number", wrap_statement_in_row_number_at),
        ("prepare", wrap_statement_in_prepare_at),
        ("not exists", wrap_statement_in_not_exists_at),
        ("json pretty", wrap_statement_in_json_pretty_at),
        ("explain json", wrap_statement_in_explain_json_at),
        (
            "explain analyze buffers",
            wrap_statement_in_explain_analyze_buffers_at,
        ),
        ("row json", wrap_statement_in_row_json_at),
        ("distinct count", wrap_statement_in_distinct_count_at),
        (
            "explain analyze json",
            wrap_statement_in_explain_analyze_json_at,
        ),
        ("checksum", wrap_statement_in_result_checksum_at),
        ("cursor", wrap_statement_in_declare_cursor_at),
        (
            "explain verbose settings",
            wrap_statement_in_explain_verbose_settings_at,
        ),
        ("duplicate rows", wrap_statement_in_duplicate_rows_at),
        ("temp drop", wrap_statement_in_temp_table_drop_at),
        (
            "explain analyze verbose",
            wrap_statement_in_explain_analyze_verbose_at,
        ),
        ("sample", wrap_statement_in_sample_rows_at),
        ("distinct rows", wrap_statement_in_distinct_rows_at),
        ("costs off", wrap_statement_in_explain_costs_off_at),
        ("wal", wrap_statement_in_explain_wal_at),
        ("first row", wrap_statement_in_first_row_at),
        ("yaml", wrap_statement_in_explain_yaml_at),
        ("no timing", wrap_statement_in_explain_no_timing_at),
        ("xml", wrap_statement_in_explain_xml_at),
        ("summary", wrap_statement_in_explain_summary_at),
        ("settings", wrap_statement_in_explain_settings_at),
        ("verbose", wrap_statement_in_explain_verbose_at),
        ("buffers", wrap_statement_in_explain_buffers_at),
        ("column nulls", wrap_statement_in_column_nulls_at),
        ("transaction", wrap_statement_in_transaction_at),
        ("do block", wrap_statement_in_do_block_at),
        ("limit", toggle_statement_limit_at),
        ("explain", toggle_statement_explain_at),
        ("distinct", toggle_statement_distinct_at),
        ("returning", toggle_statement_returning_at),
        ("for update", toggle_statement_for_update_at),
        ("for share", toggle_statement_for_share_at),
        ("for no key update", toggle_statement_for_no_key_update_at),
        ("for key share", toggle_statement_for_key_share_at),
        ("on conflict", toggle_statement_on_conflict_do_nothing_at),
        ("fetch first", toggle_statement_fetch_first_at),
        ("offset", toggle_statement_offset_at),
        ("union all", toggle_statement_union_all_at),
        ("nowait", toggle_statement_nowait_at),
        ("skip locked", toggle_statement_skip_locked_at),
        ("duplicate", duplicate_statement_at),
        ("delete", delete_statement_at),
        ("intersect all", toggle_statement_intersect_all_at),
        ("except all", toggle_statement_except_all_at),
    ];
    let bodies = [
        "SELECT a FROM t",
        "SELECT a\nFROM t",
        "SELECT a FROM t FOR UPDATE",
        "INSERT INTO t VALUES (1)",
        "INSERT INTO t VALUES (1) RETURNING *",
        "DELETE FROM t",
        "SELECT 1 UNION SELECT 2",
    ];
    let mut failures = Vec::new();
    for (name, transform) in transforms {
        for body in bodies {
            for eol in ["\n", "\r", "\r\n"] {
                for tail in [String::new(), format!("{eol};{eol}SELECT 2;")] {
                    let sql = format!("{body} -- c{eol}{tail}");
                    let Ok(edit) = transform(&sql, 0) else {
                        continue;
                    };
                    let mut out = sql.clone();
                    out.replace_range(edit.range, &edit.replacement);
                    let swallowed = out.match_indices("-- c").any(|(at, marker)| {
                        !matches!(
                            out[at + marker.len()..].chars().next(),
                            None | Some('\r' | '\n')
                        )
                    });
                    if swallowed {
                        failures.push(format!("{name}: {sql:?} -> {out:?}"));
                    }
                }
            }
        }
    }
    // The same when a toggle removes a clause that followed a comment.
    let clauses = [
        "LIMIT 100",
        "OFFSET 100",
        "FETCH FIRST 100 ROWS ONLY",
        "FOR UPDATE",
        "FOR UPDATE SKIP LOCKED",
        "FOR UPDATE NOWAIT",
        "FOR SHARE",
        "FOR NO KEY UPDATE",
        "FOR KEY SHARE",
        "RETURNING *",
        "ON CONFLICT DO NOTHING",
    ];
    for (name, transform) in transforms {
        for clause in clauses {
            for eol in ["\n", "\r", "\r\n"] {
                let head = if clause.starts_with("RETURNING") || clause.starts_with("ON ") {
                    "INSERT INTO t VALUES (1)"
                } else {
                    "SELECT a FROM t"
                };
                let sql = format!("{head} -- c{eol}{clause};{eol}SELECT 2;");
                let Ok(edit) = transform(&sql, 0) else {
                    continue;
                };
                let mut out = sql.clone();
                out.replace_range(edit.range, &edit.replacement);
                let swallowed = out.match_indices("-- c").any(|(at, marker)| {
                    !matches!(
                        out[at + marker.len()..].chars().next(),
                        None | Some('\r' | '\n')
                    )
                });
                if swallowed {
                    failures.push(format!("removal {name}: {sql:?} -> {out:?}"));
                }
            }
        }
    }
    // And when the word a toggle removes follows a comment inside the statement.
    let shapes = [
        "SELECT -- c{eol}DISTINCT{eol}a FROM t",
        "SELECT 1 UNION -- c{eol}ALL{eol}SELECT 2",
        "SELECT 1 INTERSECT -- c{eol}ALL{eol}SELECT 2",
        "SELECT 1 EXCEPT -- c{eol}ALL{eol}SELECT 2",
        "SELECT a FROM t FOR UPDATE -- c{eol}NOWAIT",
        "SELECT a FROM t FOR UPDATE -- c{eol}SKIP LOCKED",
        "EXPLAIN -- c{eol}SELECT 1",
        "CREATE INDEX -- c{eol}CONCURRENTLY i ON t (a)",
        "DROP TABLE -- c{eol}IF EXISTS t",
        "CREATE TABLE IF NOT -- c{eol}EXISTS t (a int)",
        "ALTER TABLE t ADD CHECK (a > 0) -- c{eol}NOT VALID",
    ];
    for (name, transform) in transforms {
        for shape in shapes {
            for eol in ["\n", "\r", "\r\n"] {
                let sql = format!("{};{eol}SELECT 2;", shape.replace("{eol}", eol));
                let Ok(edit) = transform(&sql, 0) else {
                    continue;
                };
                let mut out = sql.clone();
                out.replace_range(edit.range, &edit.replacement);
                // Whatever followed the comment on a later line must stay there.
                let swallowed = out.match_indices("-- c").any(|(at, marker)| {
                    !matches!(
                        out[at + marker.len()..].chars().next(),
                        None | Some('\r' | '\n')
                    )
                });
                if swallowed {
                    failures.push(format!("shape {name}: {sql:?} -> {out:?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_copied_statement_keeps_its_semicolon_off_a_trailing_comment() {
    for eol in ["\n", "\r", "\r\n"] {
        let sql = format!("SELECT 1 -- c{eol};");
        let copied = extract_statement_for_copy(&sql, 0).expect("copies");
        let break_used = if eol == "\r\n" { "\r\n" } else { "\n" };
        assert_eq!(
            copied.text,
            format!("SELECT 1 -- c{break_used};"),
            "{eol:?}"
        );
    }
}

type DdlToggle = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;

/// Applies `toggle` to a one-statement buffer. `^` in `marked` is the caret.
#[track_caller]
fn ddl_gives(toggle: DdlToggle, before: &str, marked: &str) {
    let expected = marked.replacen('^', "", 1);
    let caret = marked.find('^').expect("caret marker");
    let edit = toggle(before, 0).unwrap_or_else(|error| panic!("{before:?}: {error:?}"));
    assert!(edit.changed, "{before:?}");
    assert_eq!(edit.range, 0..before.len(), "{before:?}");
    assert_eq!(edit.replacement, expected, "{before:?}");
    assert_eq!(edit.cursor, caret, "{before:?}");
}

/// Adding then removing restores the input byte for byte.
#[track_caller]
fn ddl_round_trips(toggle: DdlToggle, without: &str, with: &str) {
    ddl_gives(toggle, &without.replacen('^', "", 1), with);
    ddl_gives(toggle, &with.replacen('^', "", 1), without);
}

#[track_caller]
fn ddl_refuses(toggle: DdlToggle, sql: &str, error: &StatementOpError) {
    assert_eq!(toggle(sql, 0).as_ref(), Err(error), "{sql:?}");
}

#[test]
fn toggle_statement_concurrently_adds_removes_and_refuses() {
    let toggle: DdlToggle = toggle_statement_concurrently_at;
    for (without, with) in [
        (
            "CREATE INDEX^ orders_customer_idx ON public.orders (customer_id)",
            "CREATE INDEX CONCURRENTLY^ orders_customer_idx ON public.orders (customer_id)",
        ),
        (
            "CREATE UNIQUE INDEX^ i ON t (a)",
            "CREATE UNIQUE INDEX CONCURRENTLY^ i ON t (a)",
        ),
        (
            "CREATE INDEX^ IF NOT EXISTS i ON t (a)",
            "CREATE INDEX CONCURRENTLY^ IF NOT EXISTS i ON t (a)",
        ),
        ("DROP INDEX^ public.i", "DROP INDEX CONCURRENTLY^ public.i"),
        (
            "DROP INDEX^ IF EXISTS i",
            "DROP INDEX CONCURRENTLY^ IF EXISTS i",
        ),
        (
            "REFRESH MATERIALIZED VIEW^ m",
            "REFRESH MATERIALIZED VIEW CONCURRENTLY^ m",
        ),
        (
            "REFRESH MATERIALIZED VIEW^ m WITH DATA",
            "REFRESH MATERIALIZED VIEW CONCURRENTLY^ m WITH DATA",
        ),
        ("REINDEX INDEX^ i", "REINDEX INDEX CONCURRENTLY^ i"),
        ("REINDEX TABLE^ t", "REINDEX TABLE CONCURRENTLY^ t"),
        ("REINDEX SCHEMA^ s", "REINDEX SCHEMA CONCURRENTLY^ s"),
        ("REINDEX DATABASE^ d", "REINDEX DATABASE CONCURRENTLY^ d"),
    ] {
        ddl_round_trips(toggle, without, with);
    }
    for (statement, target) in [
        (
            "CREATE UNIQUE INDEX i ON t (a)",
            ConcurrentlyTarget::CreateIndex,
        ),
        ("-- c\rDROP INDEX i", ConcurrentlyTarget::DropIndex),
        ("REINDEX SCHEMA s", ConcurrentlyTarget::Reindex),
        (
            "REFRESH MATERIALIZED VIEW m",
            ConcurrentlyTarget::RefreshMaterializedView,
        ),
    ] {
        assert_eq!(
            concurrently_target(statement),
            Some(target),
            "{statement:?}"
        );
    }
    assert_eq!(concurrently_target("DROP TABLE t"), None);
    for (before, marked) in [
        (
            "create index concurrently i on t (a)",
            "create index^ i on t (a)",
        ),
        (
            "CREATE INDEX\n  CONCURRENTLY i ON t (a)",
            "CREATE INDEX^ i ON t (a)",
        ),
        (
            "CREATE INDEX\r\n  CONCURRENTLY i ON t (a)",
            "CREATE INDEX^ i ON t (a)",
        ),
        (
            "CREATE INDEX\rCONCURRENTLY\ri ON t (a)",
            "CREATE INDEX^\ri ON t (a)",
        ),
        // Removal is allowed even where adding would be refused.
        ("DROP INDEX CONCURRENTLY a, b", "DROP INDEX^ a, b"),
    ] {
        ddl_gives(toggle, before, marked);
    }

    for sql in [
        "REINDEX SYSTEM d",
        "CREATE TABLE t (a int)",
        "ALTER INDEX i RENAME TO j",
        "EXPLAIN CREATE INDEX i ON t (a)",
        "DO $$ BEGIN CREATE INDEX i ON t (a); END $$",
        "SELECT 1",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::NotConcurrentlyToggleable);
    }
    for sql in [
        "REINDEX (VERBOSE) TABLE t",
        "REINDEX (CONCURRENTLY) TABLE t",
        "DROP INDEX a, b",
        "DROP INDEX i CASCADE",
        "DROP INDEX IF EXISTS CONCURRENTLY i",
        "REFRESH MATERIALIZED VIEW m WITH NO DATA",
        "CREATE INDEX /* c */ CONCURRENTLY i ON t (a)",
        "CREATE INDEX -- c\nCONCURRENTLY i ON t (a)",
        "CREATE INDEX -- c\rCONCURRENTLY i ON t (a)",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::ComplexConcurrentlyClause);
    }
}

#[test]
fn toggle_statement_not_valid_adds_removes_and_refuses() {
    let toggle: DdlToggle = toggle_statement_not_valid_at;
    for base in [
        "ALTER TABLE public.orders ADD CONSTRAINT orders_total_chk CHECK (total >= 0)",
        "ALTER TABLE t ADD CHECK (a > 0)",
        "ALTER TABLE t ADD FOREIGN KEY (a) REFERENCES p (id)",
        "ALTER TABLE t ADD CONSTRAINT \"c x\" FOREIGN KEY (a, b) REFERENCES p (x, y) \
         ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED",
        "ALTER TABLE IF EXISTS ONLY s.t ADD CHECK (a > 0)",
        "ALTER TABLE ONLY (s.t) ADD CHECK (a > 0)",
        "ALTER TABLE add.add * ADD CONSTRAINT add CHECK (a > 0)",
        "ALTER TABLE \"S\".\"T\" ADD CHECK (a > 0)",
        "alter table add add check (a > 0)",
        "ALTER TABLE t ADD CHECK (a > 0) NO INHERIT",
    ] {
        ddl_round_trips(toggle, &format!("{base}^"), &format!("{base} NOT VALID^"));
    }
    // The clause lands before trailing comments, which stay where they were.
    for comment in [" -- note", " /* NOT VALID */", "\r\n-- note"] {
        ddl_round_trips(
            toggle,
            &format!("ALTER TABLE t ADD CHECK (a > 0)^{comment}"),
            &format!("ALTER TABLE t ADD CHECK (a > 0) NOT VALID^{comment}"),
        );
    }
    ddl_gives(
        toggle,
        "ALTER TABLE t ADD CHECK (a > 0)\r\nNOT\r\nVALID",
        "ALTER TABLE t ADD CHECK (a > 0)^",
    );
}

#[test]
fn toggle_statement_not_valid_reads_a_unicode_escaped_name_as_one_name() {
    ddl_round_trips(
        toggle_statement_not_valid_at,
        "ALTER TABLE t ADD CONSTRAINT U&\"c\" CHECK (a > 0)^",
        "ALTER TABLE t ADD CONSTRAINT U&\"c\" CHECK (a > 0) NOT VALID^",
    );
}

#[test]
fn toggle_statement_not_valid_refuses_other_shapes() {
    let toggle: DdlToggle = toggle_statement_not_valid_at;
    for sql in [
        "ALTER TABLE t ADD CONSTRAINT c UNIQUE (a)",
        "ALTER TABLE t ADD PRIMARY KEY (a)",
        "ALTER TABLE t ADD CONSTRAINT c EXCLUDE USING gist (a WITH &&)",
        "ALTER TABLE t ADD CONSTRAINT c NOT NULL a",
        "ALTER TABLE t ADD COLUMN c int CHECK (c > 0)",
        "ALTER TABLE t ADD c int CHECK (c > 0)",
        "ALTER TABLE t ADD COLUMN c int CONSTRAINT add CHECK (c > 0)",
        "ALTER TABLE t ADD c int CONSTRAINT add CHECK (c > 0)",
        "ALTER TABLE t RENAME TO add",
        "ALTER TABLE t VALIDATE CONSTRAINT c",
        "ALTER DOMAIN d ADD CHECK (VALUE > 0)",
        "ALTER FOREIGN TABLE t ADD CHECK (a > 0)",
        // Unterminated input would absorb the clause.
        "ALTER TABLE t ADD CHECK (a > 0",
        "ALTER TABLE t ADD CHECK (a <> 'x",
        "ALTER TABLE t ADD FOREIGN KEY (a) REFERENCES \"p",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::NotNotValidToggleable);
    }
    for sql in [
        "ALTER TABLE t ADD CHECK (a > 0), ADD CHECK (b > 0)",
        "ALTER TABLE t ADD CHECK (a > 0) NOT VALID DEFERRABLE",
        "ALTER TABLE t ADD CHECK (a > 0) NOT /* x */ VALID",
        "ALTER TABLE t ADD CHECK (a > 0) NOT -- x\rVALID",
        // Removing the clause must never take a comment with it.
        "ALTER TABLE t ADD CHECK (a > 0) /* keep */ NOT VALID",
        "ALTER TABLE t ADD CHECK (a > 0) -- keep\nNOT VALID",
        "ALTER TABLE t ADD CHECK (a > 0) -- keep\rNOT VALID",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::ComplexNotValidClause);
    }
}

#[test]
fn toggle_statement_if_exists_adds_removes_and_refuses() {
    let toggle: DdlToggle = toggle_statement_if_exists_at;
    let kinds = [
        "TABLE",
        "VIEW",
        "MATERIALIZED VIEW",
        "FOREIGN TABLE",
        "INDEX",
        "SEQUENCE",
        "SCHEMA",
        "FUNCTION",
        "PROCEDURE",
        "ROUTINE",
        "AGGREGATE",
        "TYPE",
        "DOMAIN",
        "EXTENSION",
        "TRIGGER",
        "POLICY",
        "RULE",
        "ROLE",
        "USER",
        "COLLATION",
        "STATISTICS",
        "PUBLICATION",
        "DATABASE",
    ];
    assert_eq!(kinds.len(), 23);
    for kind in kinds {
        ddl_round_trips(
            toggle,
            &format!("DROP {kind}^ x"),
            &format!("DROP {kind} IF EXISTS^ x"),
        );
    }
    ddl_round_trips(
        toggle,
        "DROP INDEX CONCURRENTLY^ public.orders_customer_idx",
        "DROP INDEX CONCURRENTLY IF EXISTS^ public.orders_customer_idx",
    );
    ddl_gives(toggle, "drop table if\r\nexists t", "drop table^ t");
    ddl_gives(toggle, "DROP TABLE\rIF\rEXISTS t", "DROP TABLE^ t");

    for sql in [
        "DROP USER MAPPING FOR r SERVER s",
        "DROP OWNED BY r",
        "DROP FOREIGN DATA WRAPPER w",
        "DROP OPERATOR + (int, int)",
        "DROP CAST (int AS text)",
        "DROP EVENT TRIGGER e",
        "DROP",
        "SELECT 1",
        "EXPLAIN DROP TABLE t",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::NotIfExistsToggleable);
    }
    for sql in [
        "DROP TABLE IF /* c */ EXISTS t",
        "DROP TABLE /* c */ IF EXISTS t",
        "DROP TABLE IF -- c\rEXISTS t",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::ComplexIfExistsClause);
    }
}

#[test]
fn toggle_statement_if_not_exists_adds_removes_and_refuses() {
    let toggle: DdlToggle = toggle_statement_if_not_exists_at;
    for (head, tail) in [
        ("CREATE TABLE", " t (a int)"),
        ("CREATE GLOBAL TEMPORARY TABLE", " t (a int)"),
        ("CREATE LOCAL TEMP TABLE", " t (a int)"),
        ("CREATE TEMP TABLE", " t (a int)"),
        ("CREATE UNLOGGED TABLE", " t (a int)"),
        ("CREATE TABLE", " t AS SELECT 1"),
        ("CREATE TABLE", " p PARTITION OF t FOR VALUES IN (1)"),
        ("CREATE FOREIGN TABLE", " f (a int) SERVER s"),
        ("CREATE INDEX", " i ON t (a)"),
        ("CREATE UNIQUE INDEX", " i ON t (a)"),
        (
            "CREATE UNIQUE INDEX CONCURRENTLY",
            " orders_note_key ON public.orders (note)",
        ),
        ("CREATE SEQUENCE", " s"),
        ("CREATE TEMP SEQUENCE", " s"),
        ("CREATE TEMPORARY SEQUENCE", " s"),
        ("CREATE UNLOGGED SEQUENCE", " s"),
        ("CREATE SCHEMA", " s"),
        ("CREATE EXTENSION", " pgcrypto"),
        ("CREATE MATERIALIZED VIEW", " m AS SELECT 1"),
    ] {
        ddl_round_trips(
            toggle,
            &format!("{head}^{tail}"),
            &format!("{head} IF NOT EXISTS^{tail}"),
        );
    }
    ddl_gives(
        toggle,
        "CREATE TABLE IF\rNOT\r\nEXISTS t ()",
        "CREATE TABLE^ t ()",
    );

    for sql in [
        "CREATE VIEW v AS SELECT 1",
        "CREATE TEMP VIEW v AS SELECT 1",
        "CREATE OR REPLACE FUNCTION f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
        "CREATE TYPE e AS ENUM ('a')",
        "CREATE ROLE r",
        "CREATE DATABASE d",
        "CREATE POLICY p ON t",
        "CREATE TRIGGER g BEFORE INSERT ON t EXECUTE FUNCTION f()",
        "CREATE UNLOGGED MATERIALIZED VIEW m AS SELECT 1",
        "CREATE GLOBAL SEQUENCE s",
        "CREATE UNIQUE TABLE t (a int)",
        "CREATE FOREIGN DATA WRAPPER w",
        "ALTER TABLE t ADD c int",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::NotIfNotExistsToggleable);
    }
    for sql in [
        "CREATE INDEX ON t (a)",
        "CREATE UNIQUE INDEX CONCURRENTLY ON t (a)",
        "CREATE TABLE IF /* c */ NOT EXISTS t (a int)",
        "CREATE TABLE IF NOT -- c\rEXISTS t (a int)",
    ] {
        ddl_refuses(toggle, sql, &StatementOpError::ComplexIfNotExistsClause);
    }
}

#[test]
fn ddl_toggles_ignore_strings_comments_dollar_quotes_and_quoted_identifiers() {
    let concurrently: DdlToggle = toggle_statement_concurrently_at;
    let not_valid: DdlToggle = toggle_statement_not_valid_at;
    let if_exists: DdlToggle = toggle_statement_if_exists_at;
    let if_not_exists: DdlToggle = toggle_statement_if_not_exists_at;

    ddl_round_trips(
        concurrently,
        "CREATE INDEX^ \"CONCURRENTLY\" ON t (a)",
        "CREATE INDEX CONCURRENTLY^ \"CONCURRENTLY\" ON t (a)",
    );
    let text = " i ON t (a) WHERE note = 'x; DROP INDEX CONCURRENTLY y' -- CONCURRENTLY";
    ddl_round_trips(
        concurrently,
        &format!("CREATE INDEX^{text}"),
        &format!("CREATE INDEX CONCURRENTLY^{text}"),
    );
    let text = " i ON t (lower(a)) WHERE a <> $q$IF NOT EXISTS; CONCURRENTLY$q$";
    ddl_round_trips(
        concurrently,
        &format!("CREATE INDEX^{text}"),
        &format!("CREATE INDEX CONCURRENTLY^{text}"),
    );
    ddl_round_trips(
        if_not_exists,
        &format!("CREATE INDEX^{text}"),
        &format!("CREATE INDEX IF NOT EXISTS^{text}"),
    );
    let text = "ALTER TABLE \"we\"\"ird\" ADD CONSTRAINT \"NOT VALID\" \
                CHECK (note <> E'NOT VALID\\'; --')";
    ddl_round_trips(
        not_valid,
        &format!("{text}^"),
        &format!("{text} NOT VALID^"),
    );
    ddl_round_trips(
        if_exists,
        "DROP TABLE^ \"IF\", \"EXISTS\"",
        "DROP TABLE IF EXISTS^ \"IF\", \"EXISTS\"",
    );
    ddl_round_trips(
        concurrently,
        "CREATE INDEX^ \"idx_caf\u{e9}\" ON t (a)",
        "CREATE INDEX CONCURRENTLY^ \"idx_caf\u{e9}\" ON t (a)",
    );
    // A leading comment ends at a carriage return as well as at a line feed.
    for eol in ["\n", "\r", "\r\n"] {
        ddl_round_trips(
            concurrently,
            &format!("-- CREATE INDEX CONCURRENTLY old{eol}CREATE INDEX^ i ON t (a)"),
            &format!("-- CREATE INDEX CONCURRENTLY old{eol}CREATE INDEX CONCURRENTLY^ i ON t (a)"),
        );
    }

    // `LIKE'a\'` is a plain string that ends at its second quote.
    ddl_gives(
        not_valid,
        r"ALTER TABLE t ADD CHECK (note LIKE'a\') NOT VALID",
        r"ALTER TABLE t ADD CHECK (note LIKE'a\')^",
    );
    // A lone carriage return ends the comment, so `WHERE` stays outside it.
    ddl_round_trips(
        concurrently,
        "CREATE INDEX^ i ON t (a) -- CONCURRENTLY\rWHERE a > 0",
        "CREATE INDEX CONCURRENTLY^ i ON t (a) -- CONCURRENTLY\rWHERE a > 0",
    );

    // Only the statement under the cursor changes, and no semicolon is added.
    for (toggle, statement, expected, keyword) in [
        (
            concurrently,
            "CREATE INDEX i ON t (a)",
            "CREATE INDEX CONCURRENTLY i ON t (a)",
            "CONCURRENTLY",
        ),
        (
            not_valid,
            "ALTER TABLE t ADD CHECK (a > 0)",
            "ALTER TABLE t ADD CHECK (a > 0) NOT VALID",
            "NOT VALID",
        ),
        (
            if_exists,
            "DROP TABLE t",
            "DROP TABLE IF EXISTS t",
            "IF EXISTS",
        ),
        (
            if_not_exists,
            "CREATE TABLE t ()",
            "CREATE TABLE IF NOT EXISTS t ()",
            "IF NOT EXISTS",
        ),
    ] {
        for eol in ["\n", "\r", "\r\n"] {
            let sql = format!("SELECT 1;{eol}{statement};{eol}SELECT ';';");
            let start = sql.find(statement).expect("statement");
            let edit = toggle(&sql, start + 3).expect("toggles the second statement");
            assert_eq!(edit.range, start..start + statement.len(), "{sql:?}");
            assert_eq!(edit.replacement, expected, "{sql:?}");
            let caret = start + expected.find(keyword).expect("keyword") + keyword.len();
            assert_eq!(edit.cursor, caret, "{sql:?}");
        }
    }

    let oversized = format!("DROP TABLE t -- {}", "x".repeat(MAX_STATEMENT_OP_BYTES));
    let near_limit = |head: &str| {
        let pad = MAX_STATEMENT_OP_BYTES - head.len() - " -- ".len();
        format!("{head} -- {}", "x".repeat(pad))
    };
    for (toggle, head, refused) in [
        (
            concurrently,
            "CREATE INDEX i ON t (a)",
            StatementOpError::NotConcurrentlyToggleable,
        ),
        (
            not_valid,
            "ALTER TABLE t ADD CHECK (a > 0)",
            StatementOpError::NotNotValidToggleable,
        ),
        (
            if_exists,
            "DROP TABLE t",
            StatementOpError::NotIfExistsToggleable,
        ),
        (
            if_not_exists,
            "CREATE TABLE t ()",
            StatementOpError::NotIfNotExistsToggleable,
        ),
    ] {
        ddl_refuses(toggle, "", &StatementOpError::NoStatement);
        ddl_refuses(
            toggle,
            "-- only a comment\r",
            &StatementOpError::NoStatement,
        );
        ddl_refuses(toggle, &oversized, &StatementOpError::TooLarge);
        ddl_refuses(toggle, &near_limit(head), &StatementOpError::TooLarge);
        ddl_refuses(
            toggle,
            "DO $$ BEGIN CREATE INDEX i ON t (a); END $$",
            &refused,
        );
        ddl_refuses(toggle, &format!("'{head}'"), &refused);
        ddl_refuses(toggle, &format!("({head})"), &refused);
    }
}

#[test]
fn a_statement_that_reads_differently_with_the_setting_off_is_not_wrapped() {
    assert_eq!(
        wrap_statement_in_count_at(r"SELECT '\''; DELETE FROM t; --'", 0),
        Err(StatementOpError::NotWrappableInCount)
    );
    assert!(wrap_statement_in_count_at(r"SELECT 'C:\temp\'", 0).is_ok());
}

#[test]
fn explain_toggles_after_a_block_comment_and_leaves_the_comment_whole() {
    let plain = "/* daily\n   report */\nSELECT 1";
    let explained = "/* daily\n   report */\nEXPLAIN SELECT 1";
    let off = toggle_statement_explain_at(explained, 0).unwrap();
    assert_eq!(off.replacement, plain);
    let on = toggle_statement_explain_at(plain, 0).unwrap();
    assert_eq!(
        on.replacement,
        "/* daily\n   report */\nEXPLAIN (ANALYZE, BUFFERS)\nSELECT 1"
    );
}
