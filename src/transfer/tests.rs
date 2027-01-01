use super::backup_file::PendingBackup;
use super::client_tool::*;
use super::*;
use crate::connection::{ConnectionArgs, ConnectionTarget, EnvSnapshot, resolve};

fn target(uri: &str, env: &[(&str, &str)]) -> ConnectionTarget {
    resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_pairs(env),
        &crate::config::schema::ConnectionConfig::default(),
    )
    .expect("a valid target")
}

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
        // Whatever the buffer size, so also with a break between any two bytes.
        for capacity in 1..=data.len().max(1) {
            let mut source = std::io::BufReader::with_capacity(capacity, data.as_bytes());
            let taken = skip_text_header(&mut source).expect("readable");
            let mut rest = String::new();
            std::io::Read::read_to_string(&mut source, &mut rest).expect("readable");
            assert_eq!(rest, expected, "{data:?} read {capacity} bytes at a time");
            assert_eq!(taken as usize, data.len() - expected.len(), "{data:?}");
        }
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
fn only_the_header_line_names_a_delimiter() {
    for (sample, expected) in [
        ("note\nhello; world\n", b','),
        ("note\r\na|b|c\r\n", b','),
        ("\"a;b\"\nx\n", b','),
        ("\"a\nb\";c\n", b';'),
        ("price;now,total\n", b','),
        ("a|b;c|d\n", b'|'),
        ("", b','),
    ] {
        assert_eq!(detect_csv_delimiter(sample), expected, "{sample:?}");
    }
}

#[test]
fn a_typed_delimiter_is_one_character_that_the_format_can_use() {
    use TransferFormat::{Binary, Csv, Tsv};

    for (typed, format, expected) in [
        (";", Csv, b';'),
        ("\t", Csv, b'\t'),
        ("\\t", Csv, b'\t'),
        ("\\", Csv, b'\\'),
        ("\\t", Tsv, b'\t'),
    ] {
        assert_eq!(parse_delimiter(typed, format).ok(), Some(expected));
    }
    for (typed, format) in [
        ("||", Csv),
        ("", Csv),
        ("\u{e9}", Csv),
        ("\"", Csv),
        ("\n", Csv),
        ("\0", Csv),
        (";", Tsv),
        (",", Binary),
    ] {
        let refused = parse_delimiter(typed, format).expect_err(typed);
        assert_eq!(refused.kind, DiagnosticKind::Usage, "{typed:?}");
    }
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
        connection: ToolConnection {
            host: Some("db.internal".to_owned()),
            port: Some("5432".to_owned()),
            user: Some("dba".to_owned()),
            environment: vec![("PGSSLMODE".to_owned(), "verify-full".to_owned())],
        },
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
    assert!(args.contains(&"\"public\"".to_owned()));
    assert_eq!(
        env,
        vec![
            ("PGSSLMODE".to_owned(), "verify-full".to_owned()),
            ("PGPASSWORD".to_owned(), "[redacted]".to_owned())
        ]
    );

    let restore_options = RestoreOptions {
        database: "staging_db".to_owned(),
        connection: ToolConnection::default(),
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

#[test]
fn the_client_tools_get_the_resolved_tls_policy() {
    let variables = |uri: &str| {
        ToolConnection::for_target(&target(uri, &[]))
            .expect("a policy the tools can keep")
            .environment
    };
    let pairs = |expected: &[(&str, &str)]| -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    };
    let timeout = ("PGCONNECT_TIMEOUT", "10");
    let no_kerberos = ("PGGSSENCMODE", "disable");

    // A remote host defaults to verify-full, here as everywhere else.
    assert_eq!(
        variables("postgres://u:p@db.example/d"),
        pairs(&[
            ("PGSSLMODE", "verify-full"),
            ("PGSSLROOTCERT", "system"),
            no_kerberos,
            timeout
        ])
    );
    assert_eq!(
        variables(
            "postgres://u:p@db.example/d?sslmode=verify-ca&sslrootcert=/ca.pem&sslcert=/c.pem&sslkey=/k.pem"
        ),
        pairs(&[
            ("PGSSLMODE", "verify-ca"),
            ("PGSSLROOTCERT", "/ca.pem"),
            ("PGSSLCERT", "/c.pem"),
            ("PGSSLKEY", "/k.pem"),
            no_kerberos,
            timeout
        ])
    );
    assert_eq!(
        variables("postgres://u:p@db.example/d?sslmode=require&connect_timeout=3"),
        pairs(&[
            ("PGSSLMODE", "require"),
            no_kerberos,
            ("PGCONNECT_TIMEOUT", "3")
        ])
    );
    assert!(
        variables("postgres://u:p@db.example/d?connect_timeout=0")
            .contains(&("PGCONNECT_TIMEOUT".to_owned(), "0".to_owned())),
        "no limit has its own spelling, not a very large number"
    );
    assert_eq!(
        variables("postgres://u:p@127.0.0.1/d"),
        pairs(&[("PGSSLMODE", "prefer"), timeout])
    );
}

#[test]
fn a_tls_policy_the_client_tools_cannot_keep_is_refused() {
    let refused = ToolConnection::for_target(&target(
        "postgres://u:p@db.example/d?sslmode=verify-ca",
        &[],
    ))
    .expect_err("libpq has no verify-ca against the system store");
    assert_eq!(refused.kind, DiagnosticKind::Tls);

    let system = ToolConnection::for_target(&target("postgres://u:p@db.example/d", &[]))
        .expect("verify-full with the system store");
    assert!(system.needs_system_roots());
    assert!(check_system_roots(&system, "pg_dump", 16).is_ok());
    let old = check_system_roots(&system, "pg_dump", 15).expect_err("15 looks for a file");
    assert_eq!(old.kind, DiagnosticKind::Tls);
    assert!(old.headline.contains("pg_dump 15"), "{}", old.headline);

    let file = ToolConnection::for_target(&target(
        "postgres://u:p@db.example/d?sslrootcert=/ca.pem",
        &[],
    ))
    .expect("verify-full with a file");
    assert!(check_system_roots(&file, "pg_dump", 14).is_ok());
}

#[test]
fn the_client_tools_get_every_host_and_the_password_file_for_it() {
    let uri =
        "postgres://u@a.example,b.example:5433/d?sslmode=require&target_session_attrs=primary";
    let several = target(uri, &[("PGPASSFILE", "/secrets/pgpass")]);
    let connection = ToolConnection::for_target(&several).expect("connection");
    assert_eq!(connection.host.as_deref(), Some("a.example,b.example"));
    assert_eq!(connection.port.as_deref(), Some("5432,5433"));
    let has = |name: &str, value: &str| {
        connection
            .environment
            .contains(&(name.to_owned(), value.to_owned()))
    };
    assert!(has("PGTARGETSESSIONATTRS", "primary"));
    assert!(has("PGPASSFILE", "/secrets/pgpass"));
    assert_eq!(tool_password(&several), None);

    let explicit = target(uri, &[("PGPASSWORD", "one-for-all")]);
    assert_eq!(tool_password(&explicit), Some("one-for-all"));
    let connection = ToolConnection::for_target(&explicit).expect("connection");
    assert!(
        !connection
            .environment
            .iter()
            .any(|(_, value)| value.contains("one-for-all")),
        "the shown environment holds no password"
    );
}

#[test]
fn names_reach_the_client_tools_as_names() {
    assert_eq!(exact_schema_pattern("Mixed Case"), "\"Mixed Case\"");
    assert_eq!(exact_schema_pattern("app.*"), "\"app.*\"");
    assert_eq!(exact_schema_pattern("a\"b"), "\"a\"\"b\"");
    assert_eq!(exact_schema_pattern("\"Typed\""), "\"Typed\"");
    assert_eq!(exact_table_pattern("Orders"), "\"Orders\"");
    assert_eq!(exact_table_pattern("sales.orders"), "sales.orders");

    assert_eq!(database_argument("orders"), "orders");
    assert_eq!(
        database_argument("x' sslmode=disable \\"),
        "dbname='x\\' sslmode=disable \\\\'"
    );
    assert_eq!(
        database_argument("postgres://other/db"),
        "dbname='postgres://other/db'"
    );

    let shown = display_command("pg_dump", &["-n".into(), "\"It's\"".into(), String::new()]);
    assert_eq!(shown, r#"pg_dump -n '"It'\''s"' ''"#);
}

#[test]
fn tool_versions_and_archive_names_are_read() {
    for (printed, expected) in [
        ("pg_dump (PostgreSQL) 18.7", Some(18)),
        (
            "pg_restore (PostgreSQL) 16.16 (Ubuntu 16.16-0ubuntu0.24.04.1)",
            Some(16),
        ),
        ("pg_dump (PostgreSQL) 19beta1", Some(19)),
        ("something else", None),
        ("", None),
    ] {
        assert_eq!(tool_major_version(printed), expected, "{printed}");
    }

    let listing = ";\n; Archive created at 2026-12-24\n;     dbname: my orders\n;\n215; 1259 16400 TABLE public ;     dbname: other\n";
    assert_eq!(archive_database(listing), Some("my orders"));
    assert_eq!(
        archive_database("215; 1259 1 TABLE a b c\n;     dbname: late\n"),
        None
    );
}

#[test]
fn only_one_counted_error_can_be_the_unknown_setting() {
    let read = |text: &str| {
        let mut messages = RestoreMessages::default();
        text.lines().for_each(|line| messages.read(line));
        (
            messages.errors_ignored(),
            messages.only_the_unknown_setting_failed(),
        )
    };
    let setting = format!(
        "pg_restore: error: could not execute query: ERROR:  unrecognized configuration parameter \"transaction_timeout\"\n{UNKNOWN_SETTING}\n"
    );
    let count = |n: u32| format!("pg_restore: warning: errors ignored on restore: {n}\n");

    assert_eq!(read(&format!("{setting}{}\n", count(1))), (Some(1), true));
    // Another error, one that repeats the harmless text, and an early stop.
    assert_eq!(read(&format!("{setting}{}", count(2))), (Some(2), false));
    assert_eq!(
        read(&format!("{setting}{setting}{}", count(2))),
        (Some(2), false)
    );
    assert_eq!(
        read(&format!(
            "{setting}{}pg_restore: error: could not write\n",
            count(1)
        )),
        (None, false)
    );
    assert_eq!(read(&setting), (None, false));
    // One error that is not this one.
    assert_eq!(
        read(&format!("pg_restore: error: other\n{}", count(1))),
        (Some(1), false)
    );

    assert!(sends_unknown_setting(18, 14) && sends_unknown_setting(17, 16));
    assert!(!sends_unknown_setting(16, 14) && !sends_unknown_setting(18, 17));
}

#[test]
fn a_backup_takes_its_final_name_only_when_it_is_complete() {
    let directory = tempfile::tempdir().expect("temp dir");
    let destination = directory.path().join("latest.dump");
    let create =
        |force| PendingBackup::create(&destination, BackupFormat::Custom, force).expect("reserve");

    let first = create(false);
    assert!(!destination.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = first.partial().metadata().expect("partial").permissions();
        assert_eq!(mode.mode() & 0o777, 0o600);
    }
    // Two backups cannot write the same partial file.
    let taken = PendingBackup::create(&destination, BackupFormat::Custom, false)
        .expect_err("the partial name is taken");
    assert_eq!(taken.kind, DiagnosticKind::Usage);
    std::fs::write(first.partial(), "first").expect("write");
    first.publish().expect("publish");
    assert_eq!(std::fs::read(&destination).expect("backup"), b"first");

    assert!(PendingBackup::create(&destination, BackupFormat::Custom, false).is_err());
    let failed = create(true);
    std::fs::write(failed.partial(), "cut").expect("write");
    let partial = failed.partial().to_path_buf();
    assert!(failed.discard().contains("is unchanged"));
    assert!(!partial.exists());
    assert_eq!(std::fs::read(&destination).expect("backup"), b"first");

    let empty = create(true);
    let refused = empty.publish().expect_err("nothing was written");
    assert_eq!(refused.kind, DiagnosticKind::ExportInterrupted);
    assert!(!partial.exists());
    assert_eq!(std::fs::read(&destination).expect("backup"), b"first");

    let second = create(true);
    std::fs::write(second.partial(), "second").expect("write");
    second.publish().expect("replace");
    assert_eq!(std::fs::read(&destination).expect("backup"), b"second");
}

#[test]
fn a_directory_backup_never_replaces_a_directory_with_contents() {
    let directory = tempfile::tempdir().expect("temp dir");
    let destination = directory.path().join("archive");
    std::fs::create_dir(&destination).expect("empty directory");

    let pending = PendingBackup::create(&destination, BackupFormat::Directory, true)
        .expect("an empty directory can be replaced");
    std::fs::write(pending.partial().join("toc.dat"), "toc").expect("write");
    pending.publish().expect("publish");
    assert!(destination.join("toc.dat").exists());

    for format in [BackupFormat::Directory, BackupFormat::Custom] {
        let refused = PendingBackup::create(&destination, format, true).expect_err("occupied");
        assert_eq!(refused.kind, DiagnosticKind::Usage, "{format:?}");
    }
    assert!(destination.join("toc.dat").exists());
}

#[test]
fn a_header_line_is_read_as_copy_reads_the_format() {
    use super::header::header_names;

    let csv = |text: &str| header_names(text.as_bytes(), TransferFormat::Csv, b',');
    assert_eq!(csv("a,b\n1,2\n"), ["a", "b"]);
    assert_eq!(csv("a,b"), ["a", "b"]);
    assert_eq!(csv("a,b\r1,2"), ["a", "b"]);
    assert_eq!(csv("\u{feff}\"a\",b\r\n"), ["a", "b"]);
    assert_eq!(
        csv("\"x,\"\"y\"\"\",\"two\nlines\"\n"),
        ["x,\"y\"", "two\nlines"]
    );
    assert_eq!(
        csv(" a, b \n"),
        [" a", " b "],
        "spaces belong to a CSV field"
    );
    assert_eq!(csv("\na,b\n"), [""], "COPY skips the blank line");
    assert_eq!(csv("a,b,\n"), ["a", "b", ""]);
    assert!(csv("").is_empty());

    let tsv = |text: &str| header_names(text.as_bytes(), TransferFormat::Tsv, b'\t');
    assert_eq!(tsv("a\tb\n1\t2\n"), ["a", "b"]);
    assert_eq!(tsv("\u{feff}a\tb\r\n"), ["a", "b"]);
    assert_eq!(
        tsv("x\\ty\tback\\\\slash\tl\\nf\n"),
        ["x\ty", "back\\slash", "l\nf"]
    );
    assert_eq!(
        tsv("\"a\"\tb\n"),
        ["\"a\"", "b"],
        "this format has no quotes"
    );
    assert!(header_names(b"PGCOPY\n", TransferFormat::Binary, b',').is_empty());
}

#[test]
fn clear_header_names_choose_the_columns_and_doubtful_ones_never_cross() {
    use super::header::{FieldOrder, TargetColumn, field_order};

    let column = |name: &str, generated| TargetColumn {
        name: name.to_owned(),
        generated,
    };
    let columns = [
        column("id", false),
        column("first_name", false),
        column("twice", true),
        column("Name", false),
    ];
    let order = |names: &[&str]| {
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        field_order(&names, &columns, "s.t")
    };
    let notice = |names: &[&str]| order(names).expect("loads").notice("s.t");

    assert_eq!(notice(&["id", "first_name", "Name"]), None);
    assert_eq!(
        order(&["Name", "id", "first_name"]).expect("loads"),
        FieldOrder::Names {
            reordered: true,
            left_out: Vec::new()
        }
    );
    assert_eq!(
        notice(&["Name", "id"]).expect("a notice"),
        "The header has another order than the table, so each field goes to the column that it \
         names. Not in the header, so left to the default: \"first_name\"."
    );
    // PostgreSQL refuses a value for a generated column, and says so itself.
    assert!(matches!(
        order(&["id", "first_name", "twice", "Name"]),
        Ok(FieldOrder::Names { .. })
    ));

    // In the order of the table, and nothing in the names speaks against it.
    for (names, reason) in [
        (
            ["ID", "First Name", "name"],
            "none of them is a column of s.t",
        ),
        (
            ["4711", "secret value", "x"],
            "none of them is a column of s.t",
        ),
        (["id", "given", "Name"], "s.t has no column \"given\""),
    ] {
        assert_eq!(
            notice(&names).expect("a notice"),
            format!(
                "The header names were not used, because {reason}. The fields are loaded in the \
                 order of the table."
            )
        );
    }

    // By the order of the table these would load into the wrong column, or not at all.
    for names in [
        &["first_name", "ID", "Name"][..],
        &["first_name", "x", "y"],
        &["id", "name", "First Name"],
        &["id", "id", "Name"],
        &["\"Name\"", "x", "y"],
        &["a", "b"],
        &["id", "first_name", "Name", ""],
        &["id", "id"],
    ] {
        let refused = order(names).expect_err("a header that does not fit");
        assert_eq!(refused.kind, DiagnosticKind::Usage, "{names:?}");
        assert!(
            refused.headline.ends_with("nothing was imported"),
            "{refused:?}"
        );
    }
    let data = format!("{:?}", order(&["4711", "secret value"]).expect_err("count"));
    assert!(!data.contains("secret"), "{data}");
}
