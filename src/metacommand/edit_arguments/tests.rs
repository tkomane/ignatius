use super::*;
use crate::metacommand::{can_run_offline, command_span, parse_input};

#[test]
fn argument_splices_preserve_quoted_patterns_and_surrounding_source_bytes() {
    let input = "  \t\\dt+\t\"sales.eu\".\"Café \"\"items\"\"\"  ;\r\n";
    let current = r#""sales.eu"."Café ""items""""#;
    let argument = editable_argument(input).unwrap();
    assert_eq!(argument.command, r"\dt+");
    assert_eq!(argument.kind, ArgumentKind::Pattern);
    let start = input.find(current).unwrap();
    assert_eq!(argument.range, start..start + current.len());
    assert_eq!(argument.value, current);
    assert_eq!(argument.replacement(current).unwrap(), current);
    for new in [
        r#""tenant.eu"."name;part""#,
        "a;part",
        "public.orders_*",
        "",
    ] {
        let mut edited = input.to_owned();
        edited.replace_range(argument.range.clone(), &argument.replacement(new).unwrap());
        assert_eq!(edited, format!("  \t\\dt+\t{new}  ;\r\n"));
        assert!(matches!(
            super::super::parse_input(&edited),
            Some(Ok(MetaCommand::CatalogQuery { .. }))
        ));
    }
}

#[test]
fn absent_arguments_reuse_the_separator_or_insert_one_before_the_terminator() {
    for (input, expected) in [
        (r"\dt", r"\dt sales"),
        ("\\dt;\r\n", "\\dt sales;\r\n"),
        ("\\dt \t;  \r\n", "\\dt \tsales;  \r\n"),
        ("\\dt \t\r\n", "\\dt \tsales\r\n"),
    ] {
        let field = editable_argument(input).unwrap();
        assert_eq!(field.value, "");
        assert!(field.range.is_empty());
        assert_eq!(field.replacement("").unwrap(), "");
        let mut edited = input.to_owned();
        edited.replace_range(field.range.clone(), &field.replacement("sales").unwrap());
        assert_eq!(edited, expected);
    }
}

#[test]
fn argument_validation_uses_the_command_specific_grammar_and_exact_token() {
    let pattern = editable_argument(r"\dt").unwrap();
    for value in [
        "a b",
        "a;",
        ";",
        r#""unfinished"#,
        "a\nb",
        "a\rb",
        "a\tb",
        "a\0b",
        "a\u{2028}b",
    ] {
        assert!(pattern.replacement(value).is_err(), "{value:?}");
    }
    assert_eq!(pattern.replacement("a;b").unwrap(), " a;b");
    assert_eq!(pattern.replacement(r#""a;b""#).unwrap(), r#" "a;b""#);
    let simple = editable_argument(r"\l existing").unwrap();
    assert!(simple.replacement("sales.name").is_err());
    assert_eq!(
        simple.replacement(r#""sales.name""#).unwrap(),
        r#""sales.name""#
    );

    for cmd in [r"\x", r"\timing"] {
        let field = editable_argument(cmd).unwrap();
        assert_eq!(field.kind, ArgumentKind::Toggle);
        for value in ["on", "off", "true", "FALSE", "1", "0"] {
            assert_eq!(field.replacement(value).unwrap(), format!(" {value}"));
        }
        assert_eq!(field.replacement("").unwrap(), "");
        for value in ["maybe", "on off", "off;"] {
            assert!(field.replacement(value).is_err());
        }
    }
}

#[test]
fn argument_validation_accounts_for_the_submission_trimming_and_terminator() {
    let bare = editable_argument(r"\dt").unwrap();
    for whitespace in ["\u{a0}", "sales.\u{a0}"] {
        assert!(bare.replacement(whitespace).is_err(), "{whitespace:?}");
    }

    for (source, value, expected) in [
        (r"\dt", "\"sales.\u{a0}\"", "\\dt \"sales.\u{a0}\""),
        ("\\dt;\r\n", "sales.\u{a0}", "\\dt sales.\u{a0};\r\n"),
    ] {
        let argument = editable_argument(source).unwrap();
        let mut edited = source.to_owned();
        edited.replace_range(
            argument.range.clone(),
            &argument.replacement(value).unwrap(),
        );
        assert_eq!(edited, expected);
        assert!(matches!(
            super::super::parse_input(&edited),
            Some(Ok(MetaCommand::CatalogQuery { .. }))
        ));
        assert_eq!(editable_argument(&edited).unwrap().value, value);
    }
}

#[test]
fn watch_interval_edits_target_only_the_recognized_standalone_or_trailing_argument() {
    for input in [r"\watch 2;", "SELECT '\\watch 2';\r\n\t\\watch\t2;\r\n"] {
        let field = editable_argument(input).unwrap();
        assert_eq!(field.command, r"\watch");
        assert_eq!(field.kind, ArgumentKind::WatchInterval);
        assert_eq!(field.value, "2");
        assert_eq!(field.range.start, input.rfind('2').unwrap());
        for value in ["1", "3600", ""] {
            let mut edited = input.to_owned();
            edited.replace_range(field.range.clone(), &field.replacement(value).unwrap());
            let (prefix, suffix) = input.rsplit_once('2').unwrap();
            assert_eq!(edited, format!("{prefix}{value}{suffix}"));
        }
        for value in ["0", "3601", "-1", "2.1", "3 4", "stop", "OFF"] {
            assert!(field.replacement(value).is_err(), "{value:?}");
        }
    }
    let bare = editable_argument("SELECT 1;\r\n\\watch;\r\n").unwrap();
    assert_eq!(bare.replacement("12").unwrap(), " 12");
}

#[test]
fn recover_invalid_toggle_without_relaxing_execution_validation() {
    let source = "  \\x\tmaybe ;\r\n";
    let field = editable_argument(source).unwrap();
    assert_eq!(field.command, r"\x");
    assert_eq!(field.kind, ArgumentKind::Toggle);
    assert_eq!(field.value, "maybe");
    let start = source.find("maybe").unwrap();
    assert_eq!(field.range, start..start + "maybe".len());
    assert_eq!(
        field.validation_error(),
        Some("Enter on, off, or leave empty")
    );
    assert!(parse_input(source).unwrap().is_err());
    assert!(command_span(source).is_none());
    assert!(!can_run_offline(source, false));

    for value in [field.value, "  maybe  ", "auto", "on off", "off;"] {
        assert_eq!(
            field.replacement(value),
            Err(field.validation_error().unwrap())
        );
    }

    for (value, expected, state) in [
        ("", "  \\x\t ;\r\n", None),
        ("  on  ", "  \\x\ton ;\r\n", Some(true)),
    ] {
        let mut edited = source.to_owned();
        edited.replace_range(field.range.clone(), &field.replacement(value).unwrap());
        assert_eq!(edited, expected);
        assert_eq!(
            parse_input(&edited).unwrap().unwrap(),
            MetaCommand::ToggleExpanded(state)
        );
        assert_eq!(editable_argument(&edited).unwrap().validation_error(), None);
        assert!(command_span(&edited).is_some());
        assert!(can_run_offline(&edited, false));
    }
}

#[test]
fn recover_invalid_catalogue_pattern_with_a_quoted_replacement() {
    let source = "  \\l tenant.Café  \r\n";
    let field = editable_argument(source).unwrap();
    assert_eq!(field.kind, ArgumentKind::Pattern);
    assert_eq!(field.value, "tenant.Café");
    assert_eq!(field.validation_error(), Some("Enter one valid pattern"));
    assert!(field.replacement(field.value).is_err());
    assert!(field.replacement("tenant.other").is_err());

    let mut edited = source.to_owned();
    edited.replace_range(
        field.range.clone(),
        &field.replacement(r#""tenant.Café""#).unwrap(),
    );
    assert_eq!(edited, "  \\l \"tenant.Café\"  \r\n");
    assert!(matches!(
        parse_input(&edited),
        Some(Ok(MetaCommand::CatalogQuery { .. }))
    ));
}

#[test]
fn recover_only_the_real_trailing_watch_interval_and_never_apply_stop() {
    let standalone = editable_argument(r"\watch 0").unwrap();
    assert_eq!(standalone.kind, ArgumentKind::WatchInterval);
    assert_eq!(standalone.value, "0");
    assert!(standalone.validation_error().is_some());

    let sql = "SELECT 'é \\watch 3601';";
    let source = format!("{sql}\r\n\t\\watch\t3601 ;\r\n");
    let field = editable_argument(&source).unwrap();
    assert_eq!(field.command, r"\watch");
    assert_eq!(field.kind, ArgumentKind::WatchInterval);
    assert_eq!(field.value, "3601");
    assert_eq!(field.range.start, source.rfind("3601").unwrap());
    assert_eq!(
        field.validation_error(),
        Some("Enter 1-3600 seconds or clear")
    );
    assert!(parse_input(&source).unwrap().is_err());
    assert!(command_span(&source).is_none());
    for value in [field.value, "stop", "OFF", r#""sToP""#, "0", "3 4"] {
        assert_eq!(
            field.replacement(value),
            Err(field.validation_error().unwrap())
        );
    }

    for (value, interval_secs) in [("3600", 3600), ("", 2)] {
        let mut edited = source.clone();
        edited.replace_range(field.range.clone(), &field.replacement(value).unwrap());
        assert_eq!(edited, format!("{sql}\r\n\t\\watch\t{value} ;\r\n"));
        assert_eq!(
            parse_input(&edited).unwrap().unwrap(),
            MetaCommand::StartWatch {
                interval_secs,
                companion_sql: Some(sql.to_owned()),
            }
        );
    }
}

#[test]
fn legacy_valid_argument_with_controls_keeps_its_unchanged_spelling() {
    let field = editable_argument("\\dt \"a\tb\"").unwrap();
    assert_eq!(field.validation_error(), None);
    assert_eq!(field.replacement(field.value).unwrap(), "\"a\tb\"");
    assert!(field.replacement("\"x\ty\"").is_err());
}

#[test]
fn noneditable_or_ambiguous_directives_do_not_open_a_field() {
    for sql in [
        r"\?",
        r"\? extra",
        r"\h",
        r"\h extra",
        r"\conninfo",
        r"\conninfo extra",
        r"\watch stop",
        r"\watch off",
        r#"\watch "OFF";"#,
        r"\dt a b",
        r#"\dt "unfinished"#,
        r"\x maybe; later",
        r"\x ; maybe",
        r"\x maybe ;;",
        r"\x maybe -- suffix",
        r"\x maybe; -- suffix",
        r"\x maybe \watch 0",
        "\\x maybe\ron",
        "\\x maybe\non",
        "\\x maybe\u{2028}on",
        "\\x \"bad\nline\"",
        "\\x may\0be",
        r"\unsupported",
        r"\unsupported extra",
        "SELECT 1;\n\\watch stop",
        "SELECT 1;\n\\watch \"sToP\";",
        "SELECT 1;\n\\watch \\watch 5;",
        "SELECT 1;\r\n\\watch 2 \\watch 3 \\watch 5;\r\n",
        r"SELECT 1; \watch 2 \watch 3601",
        "SELECT 1;\n\\watch 0\nSELECT 2;",
        "SELECT '\\watch 0",
        "SELECT '\\watch 0';",
        "SELECT '\\watch 5';",
        "SELECT $$\\watch 0$$;",
        "SELECT $$\\watch 5$$;",
        r#"SELECT "\watch 0";"#,
        r#"SELECT "\watch 5";"#,
        "SELECT 1; -- \\watch 0",
        "SELECT 1; -- \\watch 5",
        "SELECT 1 /* \\watch 0 */;",
        "SELECT 1 /* \\watch 5 */;",
    ] {
        assert!(editable_argument(sql).is_none(), "{sql:?}");
    }
}
