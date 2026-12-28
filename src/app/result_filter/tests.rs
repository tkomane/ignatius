use super::*;

fn sample_set() -> ResultSet {
    let mut set = ResultSet::new(
        vec![
            "id".into(),
            "status".into(),
            "amount".into(),
            "notes".into(),
            "created_at".into(),
        ],
        100,
    );
    set.push(vec![
        Cell::Text("1".into()),
        Cell::Text("paid".into()),
        Cell::Text("125.50".into()),
        Cell::Text("null".into()), // literal text "null", NOT SQL NULL
        Cell::Text("2026-11-28 12:30:00".into()),
    ]);
    set.push(vec![
        Cell::Text("2".into()),
        Cell::Text("failed".into()),
        Cell::Text("40".into()),
        Cell::Null, // actual SQL NULL
        Cell::Text("https://example.test:8443/pay".into()),
    ]);
    set.push(vec![
        Cell::Text("3".into()),
        Cell::Text("pending".into()),
        Cell::Text("250".into()),
        Cell::Text("vip customer".into()),
        Cell::Text("2026-11-28 14:00:00".into()),
    ]);
    set
}

#[test]
fn plain_substrings_timestamps_urls_and_negation_work() {
    let set = sample_set();
    assert_eq!(filter_rows(&set, "paid"), vec![0]);
    assert_eq!(filter_rows(&set, "12:30:00"), vec![0]);
    assert_eq!(filter_rows(&set, "https://example.test:8443"), vec![1]);
    assert_eq!(filter_rows(&set, "!failed"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "\"vip customer\""), vec![2]);
}

#[test]
fn column_predicates_distinguish_null_exact_not_equal_and_numeric() {
    let set = sample_set();

    // SQL NULL vs literal string "null"
    assert_eq!(filter_rows(&set, "notes:null"), vec![1]);
    assert_eq!(filter_rows(&set, "notes:is:null"), vec![1]);
    assert_eq!(filter_rows(&set, "notes:=null"), vec![0]);
    assert_eq!(filter_rows(&set, "notes:!null"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "notes:notnull"), vec![0, 2]);

    // Exact vs substring vs !=
    assert_eq!(filter_rows(&set, "status:=paid"), vec![0]);
    assert_eq!(filter_rows(&set, "status:p"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "status:!=failed"), vec![0, 2]);

    // Numeric comparisons
    assert_eq!(filter_rows(&set, "amount:>100"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "amount:>=125.5"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "amount:<100"), vec![1]);
    assert_eq!(filter_rows(&set, "amount:<=40"), vec![1]);
    assert!(filter_rows(&set, "status:>10").is_empty());

    // Combined AND terms
    assert_eq!(filter_rows(&set, "amount:>100 !paid"), vec![2]);
}

#[test]
fn unknown_column_with_explicit_operator_returns_empty_and_reports_column() {
    let set = sample_set();
    let parsed = ParsedResultFilter::parse("missing_col:=abc", &set.columns);
    assert_eq!(parsed.unknown_columns, vec!["missing_col".to_owned()]);
    assert!(filter_rows(&set, "missing_col:=abc").is_empty());

    let parsed_gt = ParsedResultFilter::parse("nope:>5", &set.columns);
    assert_eq!(parsed_gt.unknown_columns, vec!["nope".to_owned()]);
    assert!(filter_rows(&set, "nope:>5").is_empty());
}

#[test]
fn cell_filter_builder_round_trips_spaces_quotes_and_null() {
    let mut set = ResultSet::new(vec!["user name".into(), "note".into()], 10);
    set.push(vec![Cell::Text("alice \"dev\"".into()), Cell::Null]);
    set.push(vec![Cell::Text("bob".into()), Cell::Text("ok".into())]);

    let expr_text = build_cell_filter_expression("user name", &set.rows[0][0]);
    assert_eq!(filter_rows(&set, &expr_text), vec![0]);

    let expr_null = build_cell_filter_expression("note", &set.rows[0][1]);
    assert_eq!(expr_null, "note:null");
    assert_eq!(filter_rows(&set, &expr_null), vec![0]);
}

#[test]
fn filter_bounds_cap_terms_and_bytes() {
    let set = sample_set();
    let many_terms = (0..30)
        .map(|i| format!("t{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let parsed = ParsedResultFilter::parse(&many_terms, &set.columns);
    assert!(parsed.truncated);

    let long_filter = "a".repeat(MAX_FILTER_LEN + 200);
    let parsed_long = ParsedResultFilter::parse(&long_filter, &set.columns);
    assert!(parsed_long.truncated);
}

#[test]
fn bang_prefix_windows_paths_and_unknown_null_column_behave_accurately() {
    let mut set = ResultSet::new(vec!["flag".into(), "path".into()], 10);
    set.push(vec![
        Cell::Text("!urgent".into()),
        Cell::Text(r"C:\Users\alice".into()),
    ]);
    set.push(vec![Cell::Text("normal".into()), Cell::Text("ok".into())]);

    let expr = build_cell_filter_expression("flag", &set.rows[0][0]);
    assert_eq!(filter_rows(&set, &expr), vec![0]);

    assert_eq!(filter_rows(&set, r"path:C:\Users\alice"), vec![0]);

    let parsed = ParsedResultFilter::parse("missing_col:null", &set.columns);
    assert_eq!(parsed.unknown_columns, vec!["missing_col"]);
}

#[test]
fn prefix_suffix_empty_and_numeric_range_operators_filter_accurately() {
    let mut set = ResultSet::new(vec!["email".into(), "note".into(), "delta".into()], 20);
    set.push(vec![
        Cell::Text("Ada@example.com".into()),
        Cell::Text("".into()),
        Cell::Text("-5.5".into()),
    ]);
    set.push(vec![
        Cell::Text("Grace@corp.org".into()),
        Cell::Text("urgent item".into()),
        Cell::Text("12".into()),
    ]);
    set.push(vec![
        Cell::Text("linus@example.com".into()),
        Cell::Null,
        Cell::Text("100".into()),
    ]);

    assert_eq!(filter_rows(&set, "email:^ada"), vec![0]);
    assert_eq!(filter_rows(&set, "email:$example.com"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "note:empty"), vec![0]);
    assert_eq!(filter_rows(&set, "note:!empty"), vec![1]);
    assert_eq!(filter_rows(&set, "delta:-10..20"), vec![0, 1]);
    assert_eq!(filter_rows(&set, "delta:12..12"), vec![1]);

    // Unknown column with new operators reports unknown_columns with zero matches.
    let unknown = ParsedResultFilter::parse("nope:^ada nope:empty nope:1..5", &set.columns);
    assert_eq!(unknown.unknown_columns, vec!["nope"]);
    assert!(filter_rows(&set, "nope:1..5").is_empty());

    // Reversed range never matches anything as NumericRange.
    assert!(filter_rows(&set, "delta:20..10").is_empty());
}

#[test]
fn cell_exclude_column_null_and_append_filter_term_compose_cleanly() {
    assert_eq!(
        build_cell_exclude_expression("status", &Cell::Text("failed".into())),
        "status:!=failed"
    );
    assert_eq!(
        build_cell_exclude_expression("deleted_at", &Cell::Null),
        "deleted_at:!null"
    );
    assert_eq!(build_column_null_expression("note", true), "note:null");
    assert_eq!(build_column_null_expression("note", false), "note:!null");

    let first = append_filter_term("", "status:!=failed").unwrap();
    assert_eq!(first, "status:!=failed");
    // Idempotent duplicate term does not grow filter.
    assert_eq!(
        append_filter_term(&first, "status:!=failed").unwrap(),
        "status:!=failed"
    );
    let second = append_filter_term(&first, "note:!null").unwrap();
    assert_eq!(second, "status:!=failed note:!null");

    // 16-term limit rejects a 17th distinct term cleanly.
    let full = (0..MAX_FILTER_TERMS)
        .map(|i| format!("c{i}:1"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(append_filter_term(&full, "extra:2").is_err());

    // Byte limit rejects oversized term cleanly.
    let huge = "x".repeat(MAX_FILTER_LEN + 1);
    assert!(append_filter_term("", &huge).is_err());
    assert!(append_filter_term("a", &"y".repeat(MAX_FILTER_LEN)).is_err());
}

#[test]
fn build_filter_where_clause_compiles_structured_operators_and_refuses_invalid_inputs() {
    let cols = vec![
        "status".to_owned(),
        "amount".to_owned(),
        "note".to_owned(),
        "user name".to_owned(),
    ];

    let sql = build_filter_where_clause(
        "status:=Paid amount:>100 amount:10..50 note:null \"user name\":^O'R !\"debug%\"",
        &cols,
    )
    .expect("valid structured filter compiles to WHERE SQL");
    assert_eq!(
        sql,
        concat!(
            "WHERE lower(concat(\"status\")) = lower('Paid') ",
            "AND \"amount\" > 100 ",
            "AND \"amount\" BETWEEN 10 AND 50 ",
            "AND \"note\" IS NULL ",
            "AND \"user name\"::text ILIKE 'O''R%' ESCAPE E'\\\\' ",
            "AND NOT (COALESCE(\"status\"::text, '') ILIKE E'%debug\\\\%%' ESCAPE E'\\\\' ",
            "OR COALESCE(\"amount\"::text, '') ILIKE E'%debug\\\\%%' ESCAPE E'\\\\' ",
            "OR COALESCE(\"note\"::text, '') ILIKE E'%debug\\\\%%' ESCAPE E'\\\\' ",
            "OR COALESCE(\"user name\"::text, '') ILIKE E'%debug\\\\%%' ESCAPE E'\\\\')"
        )
    );

    let like_escaped = build_filter_where_clause("note:100%_a\\b", &cols).expect("LIKE escapes");
    assert_eq!(
        like_escaped,
        "WHERE \"note\"::text ILIKE E'%100\\\\%\\\\_a\\\\\\\\b%' ESCAPE E'\\\\'"
    );

    let distinct = build_filter_where_clause(
        "status:!=Failed note:!null \"user name\":$end status:empty",
        &cols,
    )
    .expect("distinct/null/suffix/empty operators");
    assert_eq!(
        distinct,
        concat!(
            "WHERE lower(concat(\"status\")) IS DISTINCT FROM lower('Failed') ",
            "AND \"note\" IS NOT NULL ",
            "AND \"user name\"::text ILIKE '%end' ESCAPE E'\\\\' ",
            "AND \"status\"::text = ''"
        )
    );

    let dup_cols = vec!["id".to_owned(), "id".to_owned(), "name".to_owned()];
    let deduped = build_filter_where_clause("id:=7 alice", &dup_cols).expect("deduped cols");
    assert_eq!(
        deduped,
        "WHERE \"id\" = '7' AND (\"id\"::text ILIKE '%alice%' ESCAPE E'\\\\' OR \"name\"::text ILIKE '%alice%' ESCAPE E'\\\\')"
    );
}

#[test]
fn build_filter_where_clause_refuses_unknown_columns_truncation_wide_any_and_nul() {
    let cols = vec!["id".to_owned(), "status".to_owned()];
    assert!(build_filter_where_clause("", &cols).is_err());
    assert!(build_filter_where_clause("   ", &cols).is_err());
    assert!(build_filter_where_clause("status:=ok", &[]).is_err());
    assert!(build_filter_where_clause("missing:=1", &cols).is_err());
    assert!(build_filter_where_clause("\"missing\":abc", &cols).is_err());
    assert!(build_filter_where_clause("status:bad\0", &cols).is_err());
    assert!(build_filter_where_clause("status:=ok", &["bad\0".to_owned()]).is_err());

    let too_many_terms = (0..=MAX_FILTER_TERMS)
        .map(|i| format!("status:=v{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(build_filter_where_clause(&too_many_terms, &cols).is_err());

    let too_long = "a".repeat(MAX_FILTER_LEN + 1);
    assert!(build_filter_where_clause(&too_long, &cols).is_err());

    let wide_cols: Vec<String> = (0..=MAX_SQL_FILTER_ANY_COLUMNS)
        .map(|i| format!("c{i}"))
        .collect();
    assert!(build_filter_where_clause("needle", &wide_cols).is_err());
    assert!(build_filter_where_clause("!needle", &wide_cols).is_err());
    // Explicit column predicate still succeeds even when table has > 64 columns.
    assert_eq!(
        build_filter_where_clause("c0:=ok", &wide_cols).unwrap(),
        "WHERE lower(concat(\"c0\")) = lower('ok')"
    );
}

#[test]
fn an_exact_term_ignores_case_in_sql_as_it_does_on_screen() {
    let cols = vec!["state".to_owned(), "id".to_owned()];
    let sql = |filter: &str| build_filter_where_clause(filter, &cols).expect("SQL");
    assert_eq!(
        sql("state:!=Open"),
        "WHERE lower(concat(\"state\")) IS DISTINCT FROM lower('Open')"
    );
    // Nothing to fold.
    assert_eq!(sql("id:=7"), "WHERE \"id\" = '7'");
}

#[test]
fn case_insensitive_matching_handles_ascii_fast_path_and_unicode_fallback() {
    let mut set = ResultSet::new(vec!["name".into(), "tag".into()], 20);
    set.push(vec![
        Cell::Text("Alice_Smith".into()),
        Cell::Text("Café".into()),
    ]);
    set.push(vec![
        Cell::Text("Bob".into()),
        Cell::Text("\u{212a}ilo".into()), // Kelvin sign folds to 'k'
    ]);
    set.push(vec![
        Cell::Text("CHARLIE".into()),
        Cell::Text("Straße".into()),
    ]);

    // ASCII fast-path operators
    assert_eq!(filter_rows(&set, "ALICE"), vec![0]);
    assert_eq!(filter_rows(&set, "!bob"), vec![0, 2]);
    assert_eq!(filter_rows(&set, "name:=charlie"), vec![2]);
    assert_eq!(filter_rows(&set, "name:!=CHARLIE"), vec![0, 1]);
    assert_eq!(filter_rows(&set, "name:^ali"), vec![0]);
    assert_eq!(filter_rows(&set, "name:$SMITH"), vec![0]);
    assert_eq!(filter_rows(&set, "name:^char"), vec![2]);
    assert_eq!(filter_rows(&set, "name:$lie"), vec![2]);
    assert!(filter_rows(&set, "name:^alicesmith").is_empty());

    // Unicode fallback (non-ASCII haystack and/or needle)
    assert_eq!(filter_rows(&set, "tag:=CAFÉ"), vec![0]);
    assert_eq!(filter_rows(&set, "tag:^caf"), vec![0]);
    assert_eq!(filter_rows(&set, "tag:$FÉ"), vec![0]);
    assert_eq!(filter_rows(&set, "tag:kilo"), vec![1]);
    assert_eq!(filter_rows(&set, "tag:^k"), vec![1]);
    assert_eq!(filter_rows(&set, "tag:STRAßE"), vec![2]);
    assert!(filter_rows(&set, "tag:STRASSE").is_empty());
}
