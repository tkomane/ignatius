//! Sidecar tests for the pure `psql` meta-command lexer and bounded watch dispatcher.

use super::*;

#[test]
fn constants_and_bounds_match_contract() {
    assert_eq!(DEFAULT_WATCH_INTERVAL_SECS, 2);
    assert_eq!(MAX_WATCH_INTERVAL_SECS, 3600);
    assert_eq!(MAX_WATCH_ITERATIONS, 1000);
    assert_eq!(CATALOG_ROW_LIMIT, 500);
}

#[test]
fn every_prepared_literal_parses_as_a_supported_command() {
    for template in COMMAND_TEMPLATES {
        assert!(
            matches!(parse_input(template.literal), Some(Ok(_))),
            "{template:?}"
        );
    }
}

#[test]
fn directive_spans_keep_the_companion_and_original_whitespace() {
    for (input, command, remaining) in [
        (" \t\\d \"A name\"  \r\n", "\\d \"A name\"", " \t  \r\n"),
        ("SELECT 'é'; \\watch 5", "\\watch 5", "SELECT 'é'; "),
        (
            "SELECT $$\\watch 7$$;\r\n  \\watch 5  \r\n",
            "\\watch 5",
            "SELECT $$\\watch 7$$;\r\n    \r\n",
        ),
    ] {
        let span = command_span(input).expect("supported directive");
        assert_eq!(input.get(span.clone()), Some(command));
        let mut edited = input.to_owned();
        edited.replace_range(span, "");
        assert_eq!(edited, remaining);
    }

    for sql in [
        "SELECT '\\watch 2';",
        "SELECT \"\\watch 2\";",
        "SELECT 1 -- \\watch 2",
        "SELECT 1 /* \\watch 2 */;",
        "SELECT 1;\n\\watch stop",
        "SELECT 1;\n\\watch 2\nSELECT 3;",
    ] {
        assert!(command_span(sql).is_none(), "{sql:?}");
    }
}

#[test]
fn guided_removal_spans_recover_invalid_directives_and_keep_outside_bytes() {
    let sql = concat!(
        "SELECT 'é \\watch 4', $$\\watch 5$$, \"\\watch 6\" FROM t; -- \\watch 7\r\n",
        "/* outer /* \\watch 8 */ comment */\r\n",
    );
    let watched = format!("{sql}\t\\watch\t3601 ;  \r\n");
    let companion = format!("{sql}\t  \r\n");
    for (input, directive, remaining) in [
        (" \t\\x\tmaybe ;  \r\n", "\\x\tmaybe ;", " \t  \r\n"),
        (r"\l tenant.Café", r"\l tenant.Café", ""),
        (watched.as_str(), "\\watch\t3601 ;", companion.as_str()),
        (r"SELECT 1;\watch 0;", r"\watch 0;", "SELECT 1;"),
    ] {
        let span = removable_command_span(input).expect("recoverable directive");
        assert_eq!(input.get(span.clone()), Some(directive));
        let mut edited = input.to_owned();
        edited.replace_range(span, "");
        assert_eq!(edited, remaining);
        assert!(command_span(input).is_none(), "{input:?}");
        assert!(parse_input(input).unwrap().is_err(), "{input:?}");
        assert!(!can_run_offline(input, false), "{input:?}");
        assert!(!can_run_offline(input, true), "{input:?}");
    }
}

#[test]
fn same_line_watches_have_no_guided_span_but_still_parse_the_last_watch() {
    for (prefix, suffix, ending) in [
        ("SELECT 1;\n\\watch ", r"\watch 5;", "\n"),
        ("SELECT 1;\r\n\\watch 2 \t\\watch 3 ", r"\watch 5;", "\r\n"),
        ("SELECT 1; \\watch 3\r", r"\watch 5;", ""),
    ] {
        let input = format!("{prefix}{suffix}{ending}");
        assert!(has_ambiguous_watch_target(&input), "{input:?}");
        assert!(command_span(&input).is_none(), "{input:?}");
        assert!(removable_command_span(&input).is_none(), "{input:?}");
        assert_eq!(watch_start(&input), Some(prefix.len()), "{input:?}");
        assert_eq!(
            parse_input(&input).unwrap().unwrap(),
            MetaCommand::StartWatch {
                interval_secs: 5,
                companion_sql: Some(prefix.trim().to_owned()),
            },
            "{input:?}"
        );
    }

    let standalone = " \t\\watch \\watch 5;\r\n";
    assert!(has_ambiguous_watch_target(standalone));
    assert!(parse_input(standalone).unwrap().is_err());
    assert!(command_span(standalone).is_none());
    assert!(removable_command_span(standalone).is_none());
    assert!(!has_ambiguous_watch_target(
        "SELECT 1;\n\\watch \\watch 5;\n-- note"
    ));

    let invalid = r"SELECT 1; \watch 2 \watch 3601";
    assert!(has_ambiguous_watch_target(invalid));
    assert!(parse_input(invalid).unwrap().is_err());
    assert!(removable_command_span(invalid).is_none());
}

#[test]
fn guided_removal_keeps_the_last_valid_watch_on_a_separate_line() {
    for ending in ["\n", "\r\n"] {
        let prefix = format!("SELECT 1;{ending}\\watch 1 \\watch 2{ending}SELECT 2;{ending}");
        let invalid = format!("{prefix}\\watch 3601;{ending}");
        let argument = editable_argument(&invalid).expect("last watch has a recoverable argument");
        assert!(argument.validation_error().is_some());
        assert!(!has_ambiguous_watch_target(&invalid));
        assert!(removable_command_span(&invalid).is_none(), "{invalid:?}");

        let directive = r"\watch 3;";
        let valid = format!("{prefix}{directive}{ending}");
        let span = prefix.len()..prefix.len() + directive.len();
        assert!(!has_ambiguous_watch_target(&valid));
        assert_eq!(command_span(&valid), Some(span.clone()));
        assert_eq!(removable_command_span(&valid), Some(span.clone()));
        assert_eq!(editable_argument(&valid).unwrap().value, "3");
        let mut removed = valid;
        removed.replace_range(span, "");
        assert_eq!(removed, format!("{prefix}{ending}"));
    }
}

#[test]
fn protected_watch_lookalikes_on_the_target_line_do_not_block_guided_edits() {
    let sql = r#"SELECT '\watch 2' AS "\watch 3", $tag$\watch 4$tag$ /* \watch 5 */;"#;
    let input = format!("{sql} \\watch 6;\r\n");
    let start = sql.len() + 1;
    let span = start..start + r"\watch 6;".len();
    assert!(!has_ambiguous_watch_target(&input));
    assert_eq!(command_span(&input), Some(span.clone()));
    assert_eq!(removable_command_span(&input), Some(span));
    assert_eq!(editable_argument(&input).unwrap().value, "6");
}

#[test]
fn invalid_removal_rejects_decoys_and_ambiguous_argument_boundaries() {
    for input in [
        "",
        "SELECT 1;",
        r"SELECT '\watch 0';",
        r#"SELECT "\watch 0" FROM t;"#,
        r"SELECT $$\watch 0$$;",
        r"SELECT 1; -- \watch 0",
        r"SELECT 1 /* outer /* \watch 0 */ comment */;",
        r"\unknown maybe",
        r"\h extra",
        r"\conninfo extra",
        r"\timing maybe off",
        r#"\dt "unfinished"#,
        r"\x maybe ; trailing",
        "\\x \"bad\nline\"",
        "SELECT 1;\n\\watch 3601 2",
        "SELECT 1;\n\\watch 3601 ; -- trailing",
        "SELECT 1;\n\\watch 3601\nSELECT 2;",
    ] {
        assert!(removable_command_span(input).is_none(), "{input:?}");
    }
}

#[test]
fn guided_removal_preserves_strict_directives_and_stop_intent() {
    for input in [r"\?", r"\conninfo", r"\timing on", "SELECT 1;\n\\watch 2"] {
        let strict_span = command_span(input).expect("existing strict span");
        assert_eq!(removable_command_span(input), Some(strict_span));
    }

    for stop in [r"\watch stop", r#"\watch "oFf";"#] {
        let strict_span = command_span(stop).expect("existing strict stop span");
        assert_eq!(removable_command_span(stop), Some(strict_span));
        assert!(!can_run_offline(stop, false));
        assert!(can_run_offline(stop, true));

        let with_sql = format!("SELECT 1;\r\n{stop}");
        assert!(parse_input(&with_sql).unwrap().is_err());
        assert!(removable_command_span(&with_sql).is_none());
        assert!(!can_run_offline(&with_sql, true));
    }
}

#[test]
fn watch_preparation_preserves_line_endings_and_rejects_other_input() {
    assert_eq!(watch_suffix("SELECT 1; -- look"), Some("\n\\watch"));
    assert_eq!(watch_suffix("SELECT\r\n  1;"), Some("\r\n\\watch"));
    assert_eq!(watch_suffix("SELECT 1;\r\n"), Some("\\watch"));
    assert_eq!(
        watch_suffix("SELECT ':literal'::text, $tag$:body$tag$ AS \":alias\"; -- :comment"),
        Some("\n\\watch")
    );
    for sql in [
        "",
        "-- draft",
        "SELECT 1; SELECT 2;",
        "DELETE FROM t;",
        "SELECT $x$unfinished",
        "SELECT :customer_id::text;",
        "\\dt",
        "SELECT 1;\n\\watch 2",
    ] {
        assert!(watch_suffix(sql).is_none(), "{sql:?}");
    }
}

#[test]
fn watch_preparation_rejects_nonterminal_live_watches_and_preserves_protected_tokens() {
    for sql in [
        "SELECT 1\n\\watch 3\n-- note",
        "SELECT 1\r\n\\watch 3\r\n-- note",
        "SELECT 1; \\watch 3\nSELECT 2;",
    ] {
        assert!(contains_watch_directive(sql), "{sql:?}");
        assert!(watch_suffix(sql).is_none(), "{sql:?}");
    }

    let protected = concat!(
        r#"SELECT '\watch 1' AS "\watch 2", $body$\watch 3$body$;"#,
        " -- \\watch 4\r\n/* outer /* \\watch 5 */ comment */",
    );
    assert!(!contains_watch_directive(protected));
    assert_eq!(watch_suffix(protected), Some("\r\n\\watch"));
}

#[test]
fn watch_start_uses_the_full_submission_before_validating_arguments() {
    for (prefix, directive) in [
        ("  \r\n\t", r"\watch"),
        ("\u{2003}", "\\watch\u{2003}"),
        (" \t", "\\watch 1;\nSELECT 2;"),
        ("", r"\watch 1; extra"),
        ("SELECT 'é' ", r"\watch 1"),
        ("SELECT 2;", r"\watch"),
        ("SELECT 2;\r\n\t", "\\watch 0;  \r\n"),
        ("SELECT 2; -- comment\r\n", r"\watch stop"),
        ("SELECT 2;\n\\watch 1;\nSELECT 3;\n", r"\watch 4"),
    ] {
        let input = format!("{prefix}{directive}");
        assert_eq!(watch_start(&input), Some(prefix.len()), "{input:?}");
        assert!(contains_watch_directive(&input), "{input:?}");
    }
}

#[test]
fn watch_detection_distinguishes_non_trailing_tokens_from_watch_submissions() {
    for input in [
        "SELECT 2;\n\\watch 1;\nSELECT 3;",
        "SELECT 2 \\watch 1\nSELECT 3;",
        "\\dt\n\\watch 1",
        "\\watching;\n\\watch 1",
    ] {
        assert_eq!(watch_start(input), None, "{input:?}");
        assert!(contains_watch_directive(input), "{input:?}");
    }
}

#[test]
fn watch_detection_requires_the_exact_token_outside_protected_sql() {
    for input in [
        "",
        "SELECT 1;",
        r"\watching",
        r"\WATCH",
        r"SELECT 1\watch 2",
        r"SELECT 2; \watchdog",
        r"SELECT 'quote '' \watch 2';",
        r"SELECT E'quote \' \watch 2';",
        r#"SELECT "quoted "" \watch 2";"#,
        r"SELECT $café$body; \watch 2$café$;",
        r"SELECT 1; -- \watch 2",
        r"SELECT 1; /* outer /* nested */ \watch 2 */",
    ] {
        assert_eq!(watch_start(input), None, "{input:?}");
        assert!(!contains_watch_directive(input), "{input:?}");
    }
}

#[test]
fn contains_metacommand_detects_standalone_and_companion_watch_only_outside_quotes() {
    assert!(contains_metacommand("\\dt"));
    assert!(contains_metacommand("  \\d+ orders;  "));
    assert!(contains_metacommand("SELECT now();\n\\watch 5"));
    assert!(contains_metacommand("SELECT now() \\watch 2"));
    assert!(contains_metacommand("SELECT 1;\\watch"));

    assert!(!contains_metacommand(""));
    assert!(!contains_metacommand("   \n\t  "));
    assert!(!contains_metacommand("SELECT 1;"));
    assert!(!contains_metacommand("SELECT '\\watch 2';"));
    assert!(!contains_metacommand("SELECT E'hello \\watch 2';"));
    assert!(!contains_metacommand("SELECT \"\\watch 2\" FROM t;"));
    assert!(!contains_metacommand("SELECT $$\\watch 2$$;"));
    assert!(!contains_metacommand("SELECT $body$\\watch 2$body$;"));
    assert!(!contains_metacommand("SELECT 1; -- \\watch 2"));
    assert!(!contains_metacommand("SELECT 1 /* \\watch 2 */;"));
    assert!(!contains_metacommand(
        "SELECT 1 /* outer /* inner */ \\watch 2 */;"
    ));
    assert!(!contains_metacommand("SELECT 1;\n\\watch 2\nSELECT 2;"));
}

#[test]
fn plain_sql_with_embedded_watch_or_backslashes_returns_none() {
    for sql in [
        "SELECT 1;",
        "SELECT '\\dt';",
        "SELECT E'line1\\nline2 \\watch 2';",
        "SELECT \"col\\watch\" FROM items;",
        "SELECT $$\\watch 3$$;",
        "SELECT $fn$BEGIN RETURN '\\watch 4'; END;$fn$;",
        "SELECT 1 -- \\watch 5",
        "SELECT 1 /* \\watch 6 */",
        "SELECT 1 /* a /* b */ \\watch 7 */",
        "SELECT 'unterminated \\watch 2",
    ] {
        assert_eq!(
            parse_input(sql),
            None,
            "SQL must not be parsed as metacommand: {sql}"
        );
    }
}

#[test]
fn catalog_commands_generate_bounded_pg_catalog_queries() {
    let cases = [
        ("\\d", "\\d", "pg_catalog.pg_class", "LIMIT 500;"),
        ("\\d;", "\\d", "pg_catalog.pg_class", "LIMIT 500;"),
        ("\\d+", "\\d+", "pg_total_relation_size", "LIMIT 500;"),
        ("\\dt", "\\dt", "c.relkind IN ('r', 'p')", "LIMIT 500;"),
        ("\\dt+", "\\dt+", "pg_total_relation_size", "LIMIT 500;"),
        ("\\dv", "\\dv", "c.relkind IN ('v')", "LIMIT 500;"),
        ("\\dm", "\\dm", "c.relkind IN ('m')", "LIMIT 500;"),
        ("\\di", "\\di", "c.relkind IN ('i', 'I')", "LIMIT 500;"),
        ("\\ds", "\\ds", "c.relkind IN ('S')", "LIMIT 500;"),
        ("\\dn", "\\dn", "pg_catalog.pg_namespace", "LIMIT 500;"),
        ("\\du", "\\du", "pg_catalog.pg_roles", "LIMIT 500;"),
        ("\\dg", "\\dg", "pg_catalog.pg_roles", "LIMIT 500;"),
        ("\\df", "\\df", "pg_catalog.pg_proc", "LIMIT 500;"),
        ("\\dx", "\\dx", "pg_catalog.pg_extension", "LIMIT 500;"),
        ("\\l", "\\l", "pg_catalog.pg_database", "LIMIT 500;"),
        ("\\l+", "\\l+", "pg_catalog.pg_database_size", "LIMIT 500;"),
    ];

    for (input, expected_cmd, expected_fragment, expected_limit) in cases {
        let parsed = parse_input(input)
            .unwrap_or_else(|| panic!("expected Some for {input}"))
            .unwrap_or_else(|e| panic!("expected Ok for {input}: {}", e.headline));
        match parsed {
            MetaCommand::CatalogQuery {
                command,
                title,
                sql,
            } => {
                assert_eq!(command, expected_cmd, "input: {input}");
                assert!(!title.is_empty(), "title empty for {input}");
                assert!(
                    sql.contains(expected_fragment),
                    "sql for {input} missing `{expected_fragment}`: {sql}"
                );
                assert!(
                    sql.ends_with(expected_limit),
                    "sql for {input} must be bounded by `{expected_limit}`: {sql}"
                );
            }
            other => panic!("expected CatalogQuery for {input}, got {other:?}"),
        }
    }

    let conninfo = parse_input("\\conninfo").expect("Some").expect("Ok");
    match conninfo {
        MetaCommand::CatalogQuery { command, sql, .. } => {
            assert_eq!(command, "\\conninfo");
            assert!(sql.contains("current_database()"));
            assert!(sql.contains("current_user"));
            assert!(sql.contains("inet_server_addr()"));
            assert!(sql.contains("inet_server_port()"));
            assert!(sql.contains("version()"));
        }
        other => panic!("expected CatalogQuery for \\conninfo, got {other:?}"),
    }
}

#[test]
fn describe_table_inspects_attributes_types_defaults_not_null_and_comments() {
    let basic = parse_input("\\d orders").expect("Some").expect("Ok");
    match basic {
        MetaCommand::CatalogQuery { command, sql, .. } => {
            assert_eq!(command, "\\d");
            assert!(sql.contains("pg_catalog.pg_attribute"));
            assert!(sql.contains("pg_catalog.format_type"));
            assert!(sql.contains("NOT a.attnotnull AS nullable"));
            assert!(sql.contains("pg_catalog.pg_attrdef"));
            assert!(sql.contains("pg_catalog.col_description"));
            assert!(sql.contains("c.relname LIKE 'orders' ESCAPE '!'"));
            assert!(sql.ends_with("LIMIT 500;"));
        }
        other => panic!("expected CatalogQuery, got {other:?}"),
    }

    let detailed = parse_input("\\d+ billing.orders;")
        .expect("Some")
        .expect("Ok");
    match detailed {
        MetaCommand::CatalogQuery { command, sql, .. } => {
            assert_eq!(command, "\\d+");
            assert!(sql.contains("n.nspname LIKE 'billing' ESCAPE '!'"));
            assert!(sql.contains("c.relname LIKE 'orders' ESCAPE '!'"));
            assert!(sql.contains("attstorage"));
            assert!(sql.contains("pg_total_relation_size"));
            assert!(sql.contains("pg_catalog.pg_index"));
            assert!(sql.ends_with("LIMIT 500;"));
        }
        other => panic!("expected CatalogQuery, got {other:?}"),
    }
}

#[test]
fn pattern_globs_convert_wildcards_and_split_schema_and_double_quotes() {
    let parsed = parse_input("\\dt app_*.ord?").expect("Some").expect("Ok");
    match parsed {
        MetaCommand::CatalogQuery { sql, .. } => {
            assert!(sql.contains("n.nspname LIKE 'app!_%' ESCAPE '!'"));
            assert!(sql.contains("c.relname LIKE 'ord_' ESCAPE '!'"));
        }
        other => panic!("expected CatalogQuery, got {other:?}"),
    }

    let quoted = parse_input("\\d \"public\".\"my.table%1!\"")
        .expect("Some")
        .expect("Ok");
    match quoted {
        MetaCommand::CatalogQuery { sql, .. } => {
            assert!(sql.contains("n.nspname LIKE 'public' ESCAPE '!'"));
            assert!(sql.contains("c.relname LIKE 'my.table!%1!!' ESCAPE '!'"));
        }
        other => panic!("expected CatalogQuery, got {other:?}"),
    }

    let err_multi_dot = parse_input("\\dt a.b.c").expect("Some").unwrap_err();
    assert_eq!(err_multi_dot.kind, DiagnosticKind::Usage);

    let err_empty_schema = parse_input("\\dt .orders").expect("Some").unwrap_err();
    assert_eq!(err_empty_schema.kind, DiagnosticKind::Usage);

    let err_unqualified_dot = parse_input("\\dn a.b").expect("Some").unwrap_err();
    assert_eq!(err_unqualified_dot.kind, DiagnosticKind::Usage);
}

#[test]
fn pattern_quoting_blocks_sql_injection_attempts() {
    // Quoted single-token injection payload is escaped inside the LIKE string literal.
    let quoted_payload = parse_input("\\dt \"O'Reilly; DROP TABLE x; --\"")
        .expect("Some")
        .expect("Ok");
    match quoted_payload {
        MetaCommand::CatalogQuery { sql, .. } => {
            assert!(
                sql.contains("c.relname LIKE 'O''Reilly; DROP TABLE x; --' ESCAPE '!'"),
                "expected escaped literal, got: {sql}"
            );
            assert!(sql.starts_with("SELECT "));
            assert_eq!(sql.matches(';').count(), 3); // two inside literal, one terminator
            assert_eq!(crate::query::statements::split(&sql).len(), 1);
        }
        other => panic!("expected CatalogQuery, got {other:?}"),
    }

    // Compact unquoted single-token quote payload is also escaped cleanly.
    let compact_payload = parse_input("\\d+ O'Reilly;--").expect("Some").expect("Ok");
    match compact_payload {
        MetaCommand::CatalogQuery { sql, .. } => {
            assert!(sql.contains("c.relname LIKE 'O''Reilly;--' ESCAPE '!'"));
        }
        other => panic!("expected CatalogQuery, got {other:?}"),
    }

    // Space-separated injection payload is rejected as extra arguments before any SQL is built.
    let multi_token_payload = parse_input("\\dt O'Reilly; DROP TABLE x; --")
        .expect("Some")
        .unwrap_err();
    assert_eq!(multi_token_payload.kind, DiagnosticKind::Usage);
}

#[test]
fn toggle_commands_parse_optional_and_explicit_booleans() {
    assert_eq!(
        parse_input("\\x"),
        Some(Ok(MetaCommand::ToggleExpanded(None)))
    );
    assert_eq!(
        parse_input("\\x on;"),
        Some(Ok(MetaCommand::ToggleExpanded(Some(true))))
    );
    assert_eq!(
        parse_input("\\x OFF"),
        Some(Ok(MetaCommand::ToggleExpanded(Some(false))))
    );
    assert_eq!(
        parse_input("\\timing"),
        Some(Ok(MetaCommand::ToggleTiming(None)))
    );
    assert_eq!(
        parse_input("\\timing true"),
        Some(Ok(MetaCommand::ToggleTiming(Some(true))))
    );
    assert_eq!(
        parse_input("\\timing 0;"),
        Some(Ok(MetaCommand::ToggleTiming(Some(false))))
    );

    assert_eq!(
        parse_input("\\x maybe").expect("Some").unwrap_err().kind,
        DiagnosticKind::Usage
    );
    assert_eq!(
        parse_input("\\timing on extra")
            .expect("Some")
            .unwrap_err()
            .kind,
        DiagnosticKind::Usage
    );
}

#[test]
fn watch_command_handles_standalone_companion_stop_and_interval_bounds() {
    assert_eq!(
        parse_input("\\watch"),
        Some(Ok(MetaCommand::StartWatch {
            interval_secs: DEFAULT_WATCH_INTERVAL_SECS,
            companion_sql: None,
        }))
    );
    assert_eq!(
        parse_input("\\watch 15;"),
        Some(Ok(MetaCommand::StartWatch {
            interval_secs: 15,
            companion_sql: None,
        }))
    );
    assert_eq!(
        parse_input("\\watch 3600"),
        Some(Ok(MetaCommand::StartWatch {
            interval_secs: MAX_WATCH_INTERVAL_SECS,
            companion_sql: None,
        }))
    );
    assert_eq!(
        parse_input("SELECT count(*) FROM orders;\n\\watch 5"),
        Some(Ok(MetaCommand::StartWatch {
            interval_secs: 5,
            companion_sql: Some("SELECT count(*) FROM orders;".to_owned()),
        }))
    );
    assert_eq!(
        parse_input("SELECT now() \\watch 2"),
        Some(Ok(MetaCommand::StartWatch {
            interval_secs: 2,
            companion_sql: Some("SELECT now()".to_owned()),
        }))
    );
    assert_eq!(
        parse_input("SELECT now();\n\\watch\n  "),
        Some(Ok(MetaCommand::StartWatch {
            interval_secs: DEFAULT_WATCH_INTERVAL_SECS,
            companion_sql: Some("SELECT now();".to_owned()),
        }))
    );
    assert_eq!(
        parse_input("\\watch stop"),
        Some(Ok(MetaCommand::StopWatch))
    );
    assert_eq!(
        parse_input("\\watch OFF;"),
        Some(Ok(MetaCommand::StopWatch))
    );

    for invalid in [
        "\\watch 0",
        "\\watch -1",
        "\\watch 3601",
        "\\watch 99999999999999999999999999",
        "\\watch abc",
        "\\watch 1.5",
        "\\watch 2 extra",
        "SELECT 1;\n\\watch 0",
        "SELECT 1;\n\\watch stop",
    ] {
        let err = parse_input(invalid)
            .unwrap_or_else(|| panic!("expected Some(Err) for `{invalid}`"))
            .unwrap_err();
        assert_eq!(err.kind, DiagnosticKind::Usage, "input: {invalid}");
    }
}

#[test]
fn shell_escapes_and_unsupported_psql_commands_are_refused_with_guidance() {
    let shell_err = parse_input("\\! ls -la").expect("Some").unwrap_err();
    assert_eq!(shell_err.kind, DiagnosticKind::Usage);
    assert!(shell_err.headline.contains("\\!"));
    assert!(
        shell_err
            .next_action
            .as_deref()
            .is_some_and(|n| n.contains("\\?"))
    );

    let include_err = parse_input("\\i schema.sql").expect("Some").unwrap_err();
    assert_eq!(include_err.kind, DiagnosticKind::Usage);
    assert!(
        include_err
            .next_action
            .as_deref()
            .is_some_and(|n| n.contains("ignatius query -f") && n.contains("\\?"))
    );

    let copy_err = parse_input("\\copy orders to 'out.csv'")
        .expect("Some")
        .unwrap_err();
    assert_eq!(copy_err.kind, DiagnosticKind::Usage);
    assert!(
        copy_err
            .next_action
            .as_deref()
            .is_some_and(|n| n.contains("ignatius import") && n.contains("\\?"))
    );

    for bad in [
        "\\set FOO bar",
        "\\",
        "\\dt;;",
        "\\dt a b",
        "\\dt\n\\du",
        "\\d+orders",
    ] {
        let err = parse_input(bad)
            .unwrap_or_else(|| panic!("expected Some(Err) for `{bad}`"))
            .unwrap_err();
        assert_eq!(err.kind, DiagnosticKind::Usage, "input: {bad}");
    }
}

#[test]
fn help_command_and_result_set_cover_supported_commands() {
    assert_eq!(parse_input("\\?"), Some(Ok(MetaCommand::Help)));
    assert_eq!(parse_input("\\h;"), Some(Ok(MetaCommand::Help)));
    assert_eq!(
        parse_input("\\? extra").expect("Some").unwrap_err().kind,
        DiagnosticKind::Usage
    );

    let help = help_result();
    assert_eq!(help.columns, vec!["Command", "Syntax", "Description"]);
    assert!(!help.rows.is_empty());
    assert!(!help.is_truncated());
    let commands: Vec<&str> = help
        .rows
        .iter()
        .filter_map(|row| row.first().and_then(Cell::raw))
        .collect();
    for expected in [
        "\\d",
        "\\d+",
        "\\dt",
        "\\du",
        "\\l+",
        "\\conninfo",
        "\\x",
        "\\timing",
        "\\watch",
    ] {
        assert!(
            commands.contains(&expected),
            "help_result missing {expected}"
        );
    }
}

#[test]
fn a_catalog_pattern_holding_a_backslash_is_one_portable_literal() {
    assert_eq!(like_literal(r"a\'b*"), r"E'a\\''b%' ESCAPE '!'");
    assert_eq!(like_literal("a*"), "'a%' ESCAPE '!'");
}

#[test]
fn a_hidden_write_is_never_watched() {
    assert_eq!(watch_suffix(r"SELECT '\''; DELETE FROM t; --'"), None);
    assert!(watch_suffix(r"SELECT 'C:\temp\'").is_some());
}
