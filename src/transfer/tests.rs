use super::*;

#[test]
fn copy_from_sql_builder_formats_clean_csv_and_text_statements() {
    let mut options = ImportOptions {
        schema: "public".to_owned(),
        table: "orders".to_owned(),
        file_path: "orders.csv".to_owned(),
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: "".to_owned(),
        quote: b'"',
        escape: b'"',
        columns: vec![
            "id".to_owned(),
            "customer_id".to_owned(),
            "total".to_owned(),
        ],
        dry_run: false,
        transactional: true,
    };

    let sql = build_copy_from_sql(&options);
    assert_eq!(
        sql,
        "COPY \"public\".\"orders\" (\"id\", \"customer_id\", \"total\") FROM STDIN WITH (FORMAT csv, DELIMITER ',', HEADER true, NULL '', QUOTE '\"', ESCAPE '\"')"
    );

    options.format = TransferFormat::Tsv;
    options.delimiter = b'\t';
    options.null_string = "\\N".to_owned();
    let sql_tsv = build_copy_from_sql(&options);
    assert_eq!(
        sql_tsv,
        "COPY \"public\".\"orders\" (\"id\", \"customer_id\", \"total\") FROM STDIN WITH (FORMAT text, DELIMITER E'\\t', NULL E'\\\\N')"
    );
}

#[test]
fn copy_to_sql_builder_formats_select_query_and_table_sources() {
    let mut options = ExportOptions {
        query: "SELECT id, title, price FROM products WHERE active = true;".to_owned(),
        output_path: Some("products.csv".to_owned()),
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: "".to_owned(),
        quote: b'"',
        escape: b'"',
    };

    let sql = build_copy_to_sql(&options).expect("export SQL");
    assert_eq!(
        sql,
        "COPY (SELECT id, title, price FROM products WHERE active = true) TO STDOUT WITH (FORMAT csv, DELIMITER ',', HEADER true, NULL '', QUOTE '\"', ESCAPE '\"')"
    );

    options.query = "reporting.quarterly_summary".to_owned();
    let sql_table = build_copy_to_sql(&options).expect("export SQL");
    assert_eq!(
        sql_table,
        "COPY reporting.quarterly_summary TO STDOUT WITH (FORMAT csv, DELIMITER ',', HEADER true, NULL '', QUOTE '\"', ESCAPE '\"')"
    );
}

#[test]
fn a_tsv_header_is_dropped_where_copy_ends_the_line() {
    for (data, expected) in [
        ("a\tb\n1\tx\n", "1\tx\n"),
        ("a\tb\r\n1\tx\r\n", "1\tx\r\n"),
        ("a\tb\r1\tx\r", "1\tx\r"),
        // A backslash keeps the line break inside the name.
        ("a\\\nb\tc\n1\tx\n", "1\tx\n"),
        ("a\\\\\n1\n", "1\n"),
        ("a\tb\n", ""),
        ("a\tb", ""),
        ("a\\", ""),
        ("", ""),
    ] {
        assert_eq!(
            without_text_header(data.as_bytes()),
            expected.as_bytes(),
            "{data:?}"
        );
    }
}

#[test]
fn a_tsv_export_asks_for_a_header_and_refuses_where_copy_has_none() {
    let mut options = ExportOptions {
        query: "t".to_owned(),
        format: TransferFormat::Tsv,
        ..ExportOptions::default()
    };
    assert_eq!(
        build_copy_to_sql(&options).expect("export SQL"),
        "COPY \"t\" TO STDOUT WITH (FORMAT text, DELIMITER E'\\t', NULL '', HEADER true)"
    );
    let refused = text_header_refusal(&options, "14.25 (Debian 14.25-1)").expect("no header on 14");
    assert_eq!(refused.kind, DiagnosticKind::Usage);
    assert!(refused.headline.contains("PostgreSQL 14"));
    for version in ["15.0", "18.7", "19beta1", "unknown", ""] {
        assert!(
            text_header_refusal(&options, version).is_none(),
            "{version}"
        );
    }

    options.has_header = false;
    assert!(text_header_refusal(&options, "14.25").is_none());
    assert_eq!(
        build_copy_to_sql(&options).expect("export SQL"),
        "COPY \"t\" TO STDOUT WITH (FORMAT text, DELIMITER E'\\t', NULL '')"
    );
    options.has_header = true;
    options.format = TransferFormat::Csv;
    assert!(text_header_refusal(&options, "14.25").is_none());
}

#[test]
fn an_export_argument_is_read_as_a_query_or_as_a_table() {
    let source = |raw| export_source(raw).expect("readable export argument");
    for query in [
        "Select 1 AS a",
        "SELECT .5",
        "select -1",
        "(SELECT 1) UNION (SELECT 2)",
        "TABLE withdrawals",
        "table only s.t",
        "VALUES (1), (2)",
        "values(1)",
        "With x AS (SELECT 1) SELECT * FROM x",
        "-- note\nSELECT 1",
        "/* note */ SELECT 1",
    ] {
        assert_eq!(source(query), format!("({query})"), "{query}");
    }
    assert_eq!(source(" SELECT 1; "), "(SELECT 1)");
    assert_eq!(source("SELECT 1; -- note"), "(SELECT 1)");
    // The closing parenthesis must not end up inside the comment.
    assert_eq!(source("SELECT 1 -- note"), "(SELECT 1 -- note\n)");
    assert_eq!(
        source("SELECT 1) TO STDOUT --"),
        "(SELECT 1) TO STDOUT --\n)"
    );

    // An unqualified name is matched exactly, even when it opens like a query.
    for table in [
        "withdrawals",
        "Selections",
        "values",
        "table",
        "with",
        "my table",
    ] {
        assert_eq!(source(table), format!("\"{table}\""), "{table}");
    }
    // Text with its own quotes or a dot is left for PostgreSQL to read.
    for table in [
        "\"withdrawals\"",
        "\"Orders\" (id)",
        "PUBLIC.ORDERS",
        "public.orders (id, note)",
        "values.t",
        "\"a.b\".\"c;d\"",
    ] {
        assert_eq!(source(table), table, "{table}");
    }
    assert_eq!(source("public.orders;"), "public.orders");
}

#[test]
fn an_export_argument_that_is_not_one_closed_statement_is_refused() {
    for (raw, expected) in [
        ("\"open", "not closed"),
        ("s.\"open", "not closed"),
        ("SELECT 'open", "not closed"),
        ("SELECT 1 /* open", "not closed"),
        ("SELECT 1; SELECT 2", "one query or one table"),
        ("s.a; DROP TABLE s.a", "one query or one table"),
        (
            r"SELECT 'x\', '; DELETE FROM t; --'",
            "standard_conforming_strings",
        ),
    ] {
        let refused = export_source(raw).expect_err(raw);
        assert_eq!(refused.kind, DiagnosticKind::Usage, "{raw}");
        assert!(
            refused.headline.contains(expected),
            "{raw}: {}",
            refused.headline
        );
    }
}

#[test]
fn csv_delimiter_detection_identifies_commas_tabs_semicolons_and_pipes() {
    let csv_sample = "id,name,value\n1,\"item, with comma\",42.50\n2,normal,10.00\n";
    assert_eq!(detect_csv_delimiter(csv_sample), b',');

    let tsv_sample = "id\tname\tvalue\n1\titem\t42.50\n2\tnormal\t10.00\n";
    assert_eq!(detect_csv_delimiter(tsv_sample), b'\t');

    let semi_sample = "id;name;value\n1;item;42.50\n2;normal;10.00\n";
    assert_eq!(detect_csv_delimiter(semi_sample), b';');

    let pipe_sample = "id|name|value\n1|item|42.50\n2|normal|10.00\n";
    assert_eq!(detect_csv_delimiter(pipe_sample), b'|');
}

#[test]
fn csv_parser_handles_quoted_newlines_escapes_and_headers() {
    let data = "id,description,total\n1,\"line 1\nline 2 with \"\"quotes\"\" and , comma\",100.50\n2,simple,200\n";
    let (headers, sample) = parse_csv_header_and_sample(data, b',', 10);

    assert_eq!(headers, vec!["id", "description", "total"]);
    assert_eq!(sample.len(), 2);
    assert_eq!(sample[0][0], "1");
    assert_eq!(sample[0][1], "line 1\nline 2 with \"quotes\" and , comma");
    assert_eq!(sample[0][2], "100.50");
    assert_eq!(sample[1], vec!["2", "simple", "200"]);
}

#[test]
fn column_type_inference_detects_int_float_bool_date_json_and_text() {
    assert_eq!(infer_column_type(&["1", "42", "-100", ""]), "bigint");
    assert_eq!(infer_column_type(&["1.5", "42.0", "-100.25"]), "numeric");
    assert_eq!(infer_column_type(&["true", "false", "t", "f"]), "boolean");
    assert_eq!(
        infer_column_type(&["2026-11-11", "2026-12-01 10:00:00"]),
        "timestamptz"
    );
    assert_eq!(
        infer_column_type(&["{\"key\": 1}", "{\"valid\": true}"]),
        "jsonb"
    );
    assert_eq!(
        infer_column_type(&["[1, 2, 3]", "[\"alpha\", \"beta\"]"]),
        "jsonb"
    );
    assert_eq!(infer_column_type(&["mixed", "123", "text"]), "text");
    assert_eq!(infer_column_type(&["", "null", "\\N"]), "text");
}

#[test]
fn pg_dump_and_restore_command_builders_generate_redacted_env_and_flags() {
    let backup_options = BackupOptions {
        database: "production_db".to_owned(),
        host: Some("db.internal".to_owned()),
        port: Some(5432),
        user: Some("dba".to_owned()),
        output_path: "/tmp/backup.dump".to_owned(),
        format: BackupFormat::Custom,
        schema: Some("public".to_owned()),
        table: None,
        clean: true,
        create: false,
        data_only: false,
        schema_only: false,
        verbose: true,
    };

    let (cmd, args, env) = build_pg_dump_command(&backup_options, Some("supersecret"), true);
    assert_eq!(cmd, "pg_dump");
    assert!(args.contains(&"-F".to_owned()));
    assert!(args.contains(&"c".to_owned()));
    assert!(args.contains(&"--clean".to_owned()));
    assert!(args.contains(&"--verbose".to_owned()));
    assert!(args.contains(&"-n".to_owned()));
    assert!(args.contains(&"public".to_owned()));
    assert_eq!(
        env,
        vec![("PGPASSWORD".to_owned(), "[redacted]".to_owned())]
    );

    let restore_options = RestoreOptions {
        database: "staging_db".to_owned(),
        host: Some("127.0.0.1".to_owned()),
        port: Some(5432),
        user: Some("postgres".to_owned()),
        input_path: "/tmp/backup.dump".to_owned(),
        clean: true,
        create: false,
        data_only: false,
        schema_only: false,
        exit_on_error: true,
        verbose: false,
    };

    let (restore_cmd, restore_args, restore_env) =
        build_pg_restore_command(&restore_options, Some("secretpass"), false);
    assert_eq!(restore_cmd, "pg_restore");
    assert!(restore_args.contains(&"-d".to_owned()));
    assert!(restore_args.contains(&"staging_db".to_owned()));
    assert!(restore_args.contains(&"--clean".to_owned()));
    assert!(restore_args.contains(&"--exit-on-error".to_owned()));
    assert_eq!(
        restore_env,
        vec![("PGPASSWORD".to_owned(), "secretpass".to_owned())]
    );
}

#[test]
fn transfer_result_json_rendering_is_deterministic() {
    let result = ImportResult {
        rows_imported: 4200,
        bytes_processed: 1048576,
        elapsed_ms: 125,
        status: "Committed 4200 rows".to_owned(),
    };

    let json = render_transfer_result_json(&result);
    assert!(json.contains("\"rows\": 4200"));
    assert!(json.contains("\"bytes\": 1048576"));
    assert!(json.contains("\"elapsed_ms\": 125"));
    assert!(json.contains("\"status\": \"Committed 4200 rows\""));
}

#[test]
fn the_exported_query_starts_at_its_first_keyword() {
    for (argument, expected) in [
        ("SELECT 1", Some("SELECT 1")),
        (" ((SELECT 1)) ", Some("SELECT 1))")),
        (
            "/* a /* ( */ b */ ( -- c\n(WITH d AS (SELECT 1) TABLE d))",
            Some("WITH d AS (SELECT 1) TABLE d))"),
        ),
        ("/* \u{e9} */VALUES (1)", Some("VALUES (1)")),
        ("orders", None),
        ("withdrawals", None),
        ("public.orders", None),
        ("/* open", None),
        ("-- only a comment", None),
    ] {
        assert_eq!(export_query(argument), expected, "{argument}");
    }
}
