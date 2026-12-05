use super::*;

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
fn directives_without_an_editable_argument_do_not_open_a_field() {
    for sql in [
        r"\?",
        r"\h",
        r"\conninfo",
        r"\watch stop",
        r"\watch off",
        r"\watch 0",
        r"\dt a b",
        r"\unsupported",
        "SELECT 1;\n\\watch stop",
        "SELECT '\\watch 5';",
        "SELECT $$\\watch 5$$;",
        r#"SELECT "\watch 5";"#,
        "SELECT 1; -- \\watch 5",
        "SELECT 1 /* \\watch 5 */;",
    ] {
        assert!(editable_argument(sql).is_none(), "{sql:?}");
    }
}
