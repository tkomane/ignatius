//! Unit tests for PL/pgSQL routine runner and profiler domain engine.

use super::*;

fn text(value: &str) -> RoutineArgument {
    RoutineArgument::Text(value.to_owned())
}

/// A parameter as the catalog holds it: mode, name, type and default.
type Declared<'a> = (&'a str, &'a str, &'a str, Option<&'a str>);

fn params(declared: &[Declared<'_>]) -> Vec<RoutineParam> {
    declared
        .iter()
        .enumerate()
        .map(|(index, &(mode, name, data_type, default))| {
            RoutineParam::from_catalog(
                index + 1,
                name.to_owned(),
                mode,
                data_type.to_owned(),
                default.map(str::to_owned),
            )
        })
        .collect()
}

fn sample_function() -> RoutineSignature {
    RoutineSignature {
        oid: 0,
        schema: "public".to_string(),
        name: "calculate_tax".to_string(),
        identity: "public.calculate_tax(numeric, numeric)".to_string(),
        kind: RoutineKind::Function,
        language: "plpgsql".to_string(),
        return_type: Some("numeric".to_string()),
        is_set_returning: false,
        params: vec![
            RoutineParam {
                name: "subtotal".to_string(),
                data_type: "numeric".to_string(),
                mode: ParamMode::In,
                default_value: None,
                has_default: false,
            },
            RoutineParam {
                name: "tax_rate".to_string(),
                data_type: "numeric".to_string(),
                mode: ParamMode::In,
                default_value: Some("0.0825".to_string()),
                has_default: true,
            },
        ],
        source: "BEGIN\n  RETURN subtotal * tax_rate;\nEND;".to_string(),
        volatility: "immutable".to_string(),
        security_definer: false,
    }
}

fn sample_procedure() -> RoutineSignature {
    RoutineSignature {
        oid: 0,
        schema: "billing".to_string(),
        name: "archive_invoices".to_string(),
        identity: "billing.archive_invoices(date)".to_string(),
        kind: RoutineKind::Procedure,
        language: "plpgsql".to_string(),
        return_type: None,
        is_set_returning: false,
        params: vec![
            RoutineParam {
                name: "before_date".to_string(),
                data_type: "date".to_string(),
                mode: ParamMode::In,
                default_value: None,
                has_default: false,
            },
            RoutineParam {
                name: "archived_count".to_string(),
                data_type: "integer".to_string(),
                mode: ParamMode::Out,
                default_value: None,
                has_default: false,
            },
        ],
        source: "BEGIN\n  DELETE FROM billing.invoices;\nEND;".to_string(),
        volatility: "volatile".to_string(),
        security_definer: true,
    }
}

#[test]
fn routine_kind_labels_and_keywords() {
    assert_eq!(RoutineKind::Function.label(), "Function");
    assert_eq!(RoutineKind::Procedure.label(), "Procedure");
    assert_eq!(RoutineKind::Function.sql_keyword(), "FUNCTION");
    assert_eq!(RoutineKind::Procedure.sql_keyword(), "PROCEDURE");
}

#[test]
fn param_mode_from_catalog_and_keywords() {
    assert_eq!(ParamMode::from_catalog_char('i'), ParamMode::In);
    assert_eq!(ParamMode::from_catalog_char('o'), ParamMode::Out);
    assert_eq!(ParamMode::from_catalog_char('b'), ParamMode::InOut);
    assert_eq!(ParamMode::from_catalog_char('v'), ParamMode::Variadic);
    assert_eq!(ParamMode::from_catalog_char('t'), ParamMode::Table);
    assert_eq!(ParamMode::In.sql_keyword(), "IN");
    assert_eq!(ParamMode::Out.sql_keyword(), "OUT");
}

#[test]
fn display_signature_formats_cleanly() {
    let func = sample_function();
    let sig = func.display_signature();
    assert_eq!(
        sig,
        "public.calculate_tax(subtotal numeric, tax_rate numeric DEFAULT 0.0825) -> numeric"
    );

    let proc = sample_procedure();
    let proc_sig = proc.display_signature();
    assert_eq!(
        proc_sig, "billing.archive_invoices(before_date date, OUT archived_count integer)",
        "a procedure has no return type"
    );
}

#[test]
fn build_routine_call_sql_for_function_and_procedure() {
    let func = sample_function();
    let mut args = BTreeMap::new();
    args.insert("subtotal".to_string(), text("100.00"));
    args.insert("tax_rate".to_string(), text("0.05"));

    let sql = build_routine_call_sql(&func, &args);
    assert_eq!(
        sql,
        "SELECT \"public\".\"calculate_tax\"('100.00'::numeric, '0.05'::numeric);"
    );

    // Procedure CALL
    let proc = sample_procedure();
    let mut proc_args = BTreeMap::new();
    proc_args.insert("before_date".to_string(), text("2026-01-01"));
    let proc_sql = build_routine_call_sql(&proc, &proc_args);
    assert_eq!(
        proc_sql, "CALL \"billing\".\"archive_invoices\"('2026-01-01'::date, NULL::integer);",
        "CALL needs a placeholder for the OUT parameter"
    );

    // The placeholder takes no value, so `$1` stays the first input.
    let mut out_first = proc;
    out_first.params.reverse();
    let args = BTreeMap::from([("$1".to_string(), text("2026-01-01"))]);
    assert_eq!(
        build_routine_call_sql(&out_first, &args),
        "CALL \"billing\".\"archive_invoices\"(NULL::integer, '2026-01-01'::date);"
    );

    // A function returns its OUT parameters, so SELECT must not pass them.
    let mut function = sample_function();
    function.params.push(RoutineParam {
        name: "total".to_string(),
        data_type: "numeric".to_string(),
        mode: ParamMode::Out,
        default_value: None,
        has_default: false,
    });
    assert_eq!(
        build_routine_call_sql(&function, &BTreeMap::new()),
        "SELECT \"public\".\"calculate_tax\"(NULL::numeric, 0.0825::numeric);"
    );
}

#[test]
fn a_profile_report_says_whether_its_sample_call_failed() {
    let mut report = RoutineProfileReport {
        routine: sample_function(),
        findings: Vec::new(),
        analyzer: RoutineAnalyzer::Builtin,
        invocation_sql: Some("SELECT 1;".to_string()),
        notices: Vec::new(),
        elapsed_ms: Some(1.5),
        sample_call_error: None,
        sample_call_skipped: None,
        rolled_back: true,
        has_plpgsql_check: false,
        plpgsql_check_error: None,
    };
    let table = render_routine_profile_table(&report);
    assert!(
        table.contains(
            "Profiler: builtin static analyzer | Execution Elapsed: 1.50ms | Rollback: YES\n\n"
        ),
        "{table}"
    );
    assert!(!table.contains("Sample call"), "{table}");

    // The reason is the server's text, so it must not control the terminal.
    let failure = Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Query,
        "bad \u{1b}[2Jvalue",
        "fixture",
    );
    report.elapsed_ms = None;
    report.sample_call_error = Some(failure.clone().technical("SQLSTATE", "22000").into());
    let table = render_routine_profile_table(&report);
    assert!(
        table.contains(
            "| Sample call: FAILED | Rollback: YES\n\
             Sample call failed: bad \\x1B[2Jvalue (SQLSTATE 22000)\n\n"
        ),
        "{table}"
    );
    assert!(!table.contains("Elapsed"), "{table}");
    let json: serde_json::Value =
        serde_json::from_str(&render_routine_profile_json(&report)).unwrap();
    assert!(json["elapsed_ms"].is_null());
    assert_eq!(json["sample_call_error"]["sqlstate"], "22000");

    // A failure the server did not report has no SQLSTATE to show.
    report.sample_call_error = Some(failure.into());
    assert!(!render_routine_profile_table(&report).contains("SQLSTATE"));
}

#[test]
fn only_the_two_trigger_types_keep_a_routine_from_being_called() {
    let mut routine = sample_function();
    for (return_type, reason) in [
        (
            Some("trigger"),
            Some("only a trigger can run this function"),
        ),
        (
            Some("event_trigger"),
            Some("only an event trigger can run this function"),
        ),
        // A table can have either name. PostgreSQL then writes its schema.
        (Some("public.trigger"), None),
        (Some("integer"), None),
        (None, None),
    ] {
        routine.return_type = return_type.map(str::to_owned);
        assert_eq!(routine.trigger_only_reason(), reason, "{return_type:?}");
    }
}

#[test]
fn a_plpgsql_check_finding_is_an_error_only_when_the_extension_says_so() {
    // Every level in the extension's `error_level_str`, version 2.12.1.
    for (level, severity) in [
        (Some("error"), ProfileFindingSeverity::Error),
        (Some("warning"), ProfileFindingSeverity::Warning),
        (Some("warning extra"), ProfileFindingSeverity::Warning),
        (Some("performance"), ProfileFindingSeverity::Warning),
        (Some("security"), ProfileFindingSeverity::Warning),
        (Some("security extra"), ProfileFindingSeverity::Warning),
        (Some("compatibility"), ProfileFindingSeverity::Warning),
        (None, ProfileFindingSeverity::Warning),
    ] {
        assert_eq!(plpgsql_check_severity(level), severity, "{level:?}");
    }
}

fn found_on(message: &str, table: &str, triggers: &[&str]) -> ProfileFinding {
    ProfileFinding {
        code: "plpgsql_check".to_owned(),
        severity: ProfileFindingSeverity::Warning,
        message: message.to_owned(),
        line: Some(1),
        statement: None,
        detail: None,
        hint: None,
        tables: vec![CheckedTable {
            name: table.to_owned(),
            triggers: triggers.iter().map(ToString::to_string).collect(),
        }],
    }
}

#[test]
fn findings_are_joined_only_when_their_triggers_are_all_that_differs() {
    let hinted = ProfileFinding {
        hint: Some("only here".to_owned()),
        ..found_on("same", "public.c", &["x"])
    };
    let merged = merge_tables(vec![
        // The same words twice about one table are two problems.
        found_on("same", "public.a", &["x"]),
        found_on("same", "public.a", &["x"]),
        found_on("other", "public.a", &["x"]),
        found_on("same", "public.b", &["y"]),
        found_on("same", "public.b", &["y"]),
        // One table, seen again with other transition tables.
        found_on("same", "public.b", &["z"]),
        hinted.clone(),
    ]);
    let seen: Vec<_> = merged
        .iter()
        .map(|finding| (finding.message.as_str(), finding.remarks().join(" | ")))
        .collect();
    let expected = [
        (
            "same",
            "Tables: public.a (trigger x), public.b (triggers y, z)",
        ),
        ("same", "Tables: public.a (trigger x), public.b (trigger y)"),
        ("other", "Table: public.a (trigger x)"),
        ("same", "Hint: only here | Table: public.c (trigger x)"),
    ];
    assert_eq!(seen, expected.map(|(m, r)| (m, r.to_owned())));

    // Without a table there is nothing to tell two rows apart, so both stay.
    let plain = ProfileFinding {
        tables: Vec::new(),
        ..hinted
    };
    assert_eq!(merge_tables(vec![plain.clone(), plain]).len(), 2);
}

#[test]
fn a_finding_on_many_tables_counts_the_ones_it_does_not_name() {
    let on = |count: usize| {
        let tables = (1..=count).map(|n| found_on("m", &format!("public.t{n}"), &["x"]));
        merge_tables(tables.collect()).remove(0)
    };
    assert!(on(5).remarks()[0].ends_with("public.t5 (trigger x)"));
    let seven = on(7);
    assert!(
        seven.remarks()[0].ends_with("public.t5 (trigger x) and 2 more"),
        "{:?}",
        seven.remarks()
    );
    assert_eq!(seven.tables.len(), 7, "JSON has them all");

    // These are the server's words and names, so they must not control the terminal.
    let mut hostile = found_on("m", "public.\"\u{1b}[2J\"", &["\n"]);
    hostile.detail = Some("a\u{1b}b".to_owned());
    assert_eq!(
        hostile.remarks(),
        [
            "Detail: a\\x1Bb",
            "Table: public.\"\\x1B[2J\" (trigger \\n)"
        ]
    );
}

#[test]
fn a_comment_names_the_table_only_through_the_extensions_relid_option() {
    for (source, expected) in [
        ("-- @plpgsql_check_options: relid = t\nBEGIN END", true),
        (
            "/* @plpgsql_check_options: fatal_errors = off, RELID=s.t */",
            true,
        ),
        ("-- @plpgsql_check_options: newtable = added", false),
        (
            "-- @plpgsql_check_options: anyelementtype = my_relid",
            false,
        ),
        (
            "-- @plpgsql_check_options: fatal_errors = off\n-- relid = t",
            false,
        ),
        ("BEGIN PERFORM relid FROM t; END", false),
    ] {
        assert_eq!(comment_names_checked_table(source), expected, "{source}");
    }
}

#[test]
fn build_test_harness_sql_wraps_in_savepoint_rollback() {
    let func = sample_function();
    let mut args = BTreeMap::new();
    args.insert("subtotal".to_string(), text("50.0"));

    let rollback_sql = build_test_harness_sql(&func, &args, true);
    assert!(rollback_sql.contains("BEGIN;"));
    assert!(rollback_sql.contains("SAVEPOINT ignatius_routine_test;"));
    assert!(rollback_sql.contains("ROLLBACK TO SAVEPOINT ignatius_routine_test;"));
    assert!(rollback_sql.contains("ROLLBACK;"));
    assert!(
        rollback_sql
            .contains("SELECT \"public\".\"calculate_tax\"('50.0'::numeric, 0.0825::numeric);")
    );

    let direct_sql = build_test_harness_sql(&func, &args, false);
    assert!(!direct_sql.contains("SAVEPOINT"));
    assert_eq!(
        direct_sql,
        "SELECT \"public\".\"calculate_tax\"('50.0'::numeric, 0.0825::numeric);"
    );
}

#[test]
fn build_test_harness_sql_with_timeout_sets_local_statement_timeout_and_clamps() {
    let func = sample_function();
    let mut args = BTreeMap::new();
    args.insert("subtotal".to_string(), text("50.0"));

    let rollback_timed = build_test_harness_sql_with_timeout(&func, &args, true, Some(10_000));
    assert!(rollback_timed.contains(
        "BEGIN;\nSET LOCAL statement_timeout = '10000ms';\nSAVEPOINT ignatius_routine_test;"
    ));
    assert!(rollback_timed.contains("ROLLBACK TO SAVEPOINT ignatius_routine_test;\nROLLBACK;"));

    let commit_timed = build_test_harness_sql_with_timeout(&func, &args, false, Some(2_500));
    assert!(commit_timed.contains("BEGIN;\nSET LOCAL statement_timeout = '2500ms';\n"));
    assert!(commit_timed.ends_with("\nCOMMIT;"));

    assert_eq!(
        local_statement_timeout_sql(u64::MAX),
        format!("SET LOCAL statement_timeout = '{}ms';", i32::MAX)
    );
}

#[test]
fn static_inspect_routine_source_catches_unbounded_mutation() {
    let proc = sample_procedure();
    let findings = static_inspect_routine_source(&proc);
    assert!(!findings.is_empty());
    assert!(findings.iter().any(|f| f.code == "unbounded_mutation"));
}

#[test]
fn a_parameter_keeps_the_name_mode_type_and_default_the_catalog_gives() {
    let read = params(&[
        ("i", "", "double precision", None),
        ("i", "a, b", "text", Some("'x, DEFAULT ('::text")),
        ("o", "c (d", "timestamp with time zone", None),
        ("b", "MyArg", "integer", None),
        ("v", "", "text[]", None),
        ("t", "my col", "bit varying", None),
    ]);
    let shown: Vec<_> = read
        .iter()
        .map(|p| (p.name.as_str(), p.mode, p.data_type.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("arg1", ParamMode::In, "double precision"),
            ("a, b", ParamMode::In, "text"),
            ("c (d", ParamMode::Out, "timestamp with time zone"),
            ("MyArg", ParamMode::InOut, "integer"),
            ("arg5", ParamMode::Variadic, "text[]"),
            ("my col", ParamMode::Table, "bit varying"),
        ]
    );
    assert_eq!(
        read[1].default_value.as_deref(),
        Some("'x, DEFAULT ('::text")
    );
    let with_default: Vec<_> = read.iter().map(|p| p.has_default).collect();
    assert_eq!(with_default, [false, true, false, false, false, false]);
}

#[test]
fn a_set_returning_signature_says_setof_once() {
    // `pg_get_function_result` answers with the whole result clause.
    let routine = RoutineSignature {
        name: "f".to_owned(),
        return_type: Some("SETOF text".to_owned()),
        is_set_returning: true,
        params: Vec::new(),
        ..sample_function()
    };
    assert_eq!(routine.display_signature(), "public.f() -> SETOF text");
}

#[test]
fn a_signature_quotes_a_name_that_would_not_read_as_one() {
    let routine = RoutineSignature {
        name: "f".to_owned(),
        return_type: Some("TABLE(total integer)".to_owned()),
        params: params(&[
            ("i", "", "double precision", None),
            ("i", "plain_1", "text", None),
            ("i", "a, b", "text", None),
            ("i", "MyArg", "integer", None),
            ("i", "out", "text", None),
            ("i", "say \"hi\"", "text", None),
            ("t", "total", "integer", None),
        ]),
        ..sample_function()
    };
    assert_eq!(
        routine.display_signature(),
        "public.f(arg1 double precision, plain_1 text, \"a, b\" text, \"MyArg\" integer, \
         \"out\" text, \"say \"\"hi\"\"\" text) -> TABLE(total integer)"
    );
}

#[test]
fn render_routine_result_table_and_json() {
    let result = RoutineExecutionResult {
        routine_name: "public.calculate_tax".to_string(),
        success: true,
        columns: vec!["calculate_tax".to_string()],
        rows: vec![vec![Cell::Text("8.25".to_string())]],
        notices: vec![RoutineNotice {
            severity: "NOTICE".to_string(),
            message: "Tax calculation completed".to_string(),
            detail: None,
            hint: None,
            context: None,
        }],
        elapsed_ms: 1.42,
        rolled_back: true,
        executed_sql: "SELECT calculate_tax(100.0, 0.0825);".to_string(),
    };

    let table = render_routine_result_table(&result);
    assert!(table.contains("Status: SUCCESS"));
    assert!(table.contains("Tax calculation completed"));
    assert!(table.contains("8.25"));

    let json = render_routine_result_json(&result);
    assert!(json.contains("\"success\": true"));
    assert!(json.contains("calculate_tax"));
}

#[test]
fn null_an_empty_text_and_the_text_null_differ_in_the_table_and_the_json() {
    let cell = |value| Cell::from_option(value);
    let result = RoutineExecutionResult {
        routine_name: "public.f".to_owned(),
        success: true,
        columns: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
        rows: vec![
            vec![cell(None), cell(Some("")), cell(Some("NULL"))],
            vec![cell(Some("NULL")), cell(None), cell(Some(""))],
        ],
        notices: Vec::new(),
        elapsed_ms: 1.0,
        rolled_back: true,
        executed_sql: String::new(),
    };
    let table = render_routine_result_table(&result);
    assert!(
        table.contains("\n[null] |  | NULL\nNULL | [null] | \n(2 rows)\n"),
        "{table}"
    );

    let json = render_routine_result_json(&result);
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    assert_eq!(
        value["rows"],
        serde_json::json!([[null, "", "NULL"], ["NULL", null, ""]])
    );
    let read: RoutineExecutionResult = serde_json::from_str(&json).expect("reads back");
    assert_eq!(read, result);
}

/// Server text that would turn the terminal red, clear it, and add a line of its
/// own that looks like output of this program.
fn hostile(field: &str) -> String {
    format!("{field}\u{1b}[31m\u{9b}2J\r\n({field} forged)\u{202e}")
}

/// Asserts that a table shows each field escaped, in one piece, and holds
/// nothing else that can control a terminal.
fn assert_shown_escaped(table: &str, fields: &[&str]) {
    for field in fields {
        let shown = format!("{field}\\x1B[31m\\u{{009B}}2J\\r\\n({field} forged)\\u{{202E}}");
        assert!(table.contains(&shown), "{field} is not in:\n{table:?}");
    }
    assert!(
        !table
            .chars()
            .any(|c| (c.is_control() && c != '\n') || c == '\u{202e}'),
        "{table:?}"
    );
}

#[test]
fn the_result_table_escapes_every_server_text_and_the_json_keeps_it() {
    let result = RoutineExecutionResult {
        routine_name: hostile("routine"),
        success: true,
        columns: vec![hostile("column"), "plain".to_owned()],
        rows: vec![vec![Cell::Text(hostile("value")), Cell::Null]],
        notices: vec![RoutineNotice {
            severity: hostile("severity"),
            message: hostile("message"),
            detail: Some(hostile("detail")),
            hint: Some(hostile("hint")),
            context: None,
        }],
        elapsed_ms: 1.0,
        rolled_back: true,
        executed_sql: hostile("sql"),
    };

    let table = render_routine_result_table(&result);
    assert_shown_escaped(
        &table,
        &[
            "routine", "column", "value", "severity", "message", "detail", "hint",
        ],
    );
    // Heading, status, blank, notices (4), blank, records (4), count.
    assert_eq!(table.lines().count(), 13, "{table}");

    let read: RoutineExecutionResult =
        serde_json::from_str(&render_routine_result_json(&result)).expect("reads back");
    assert_eq!(read, result);
}

#[test]
fn the_profile_table_escapes_every_server_text_and_the_json_keeps_it() {
    let mut routine = sample_function();
    routine.schema = hostile("schema");
    routine.name = hostile("name");
    routine.language = hostile("language");
    routine.volatility = hostile("volatility");
    routine.return_type = Some(hostile("return"));
    routine.params[0].name = hostile("parameter");
    routine.params[0].data_type = hostile("type");
    routine.params[0].default_value = Some(hostile("default"));
    let report = RoutineProfileReport {
        routine,
        findings: vec![ProfileFinding {
            code: "plpgsql_check".to_owned(),
            severity: ProfileFindingSeverity::Warning,
            message: hostile("finding"),
            line: Some(3),
            statement: Some(hostile("statement")),
            detail: Some(hostile("detail")),
            hint: Some(hostile("hint")),
            tables: vec![CheckedTable {
                name: hostile("table"),
                triggers: vec![hostile("trigger")],
            }],
        }],
        analyzer: RoutineAnalyzer::Builtin,
        invocation_sql: Some("BEGIN;\nSELECT '\u{1b}[2J\r\n--- Findings ---';".to_owned()),
        notices: vec![RoutineNotice {
            severity: hostile("severity"),
            message: hostile("message"),
            detail: Some(hostile("notice detail")),
            hint: Some(hostile("notice hint")),
            context: None,
        }],
        elapsed_ms: None,
        sample_call_skipped: Some(hostile("skipped")),
        sample_call_error: Some(RoutineCallError {
            message: hostile("error"),
            sqlstate: Some(hostile("state")),
        }),
        rolled_back: true,
        has_plpgsql_check: true,
        plpgsql_check_error: Some(RoutineCallError {
            message: hostile("check"),
            sqlstate: Some(hostile("check state")),
        }),
    };

    let table = render_routine_profile_table(&report);
    assert_shown_escaped(
        &table,
        &[
            "schema",
            "name",
            "language",
            "volatility",
            "return",
            "parameter",
            "type",
            "default",
            "check",
            "check state",
            "skipped",
            "error",
            "state",
            "finding",
            "statement",
            "detail",
            "hint",
            "table",
            "trigger",
            "severity",
            "message",
            "notice detail",
            "notice hint",
        ],
    );
    // The SQL keeps its lines, indented so that none can pass for a heading.
    assert!(
        table.contains(
            "\nInvocation SQL:\n  BEGIN;\n  SELECT '\\x1B[2J\\r\n  --- Findings ---';\n\n"
        ),
        "{table:?}"
    );
    // Heading (3), check, skipped call, failed call, blank, invocation (4), blank, findings (6), blank, notices (4).
    assert_eq!(table.lines().count(), 23, "{table}");

    let read: RoutineProfileReport =
        serde_json::from_str(&render_routine_profile_json(&report)).expect("reads back");
    assert_eq!(read, report);
}

#[test]
fn a_call_error_is_escaped_wherever_it_is_shown() {
    let error = RoutineCallError {
        message: hostile("error"),
        sqlstate: Some(hostile("state")),
    };
    assert_shown_escaped(&error.to_string(), &["error", "state"]);
}

#[test]
fn a_routine_argument_holding_a_backslash_is_one_portable_literal() {
    let routine = RoutineSignature {
        oid: 0,
        schema: "public".to_owned(),
        name: "f".to_owned(),
        identity: "public.f(text)".to_owned(),
        kind: RoutineKind::Function,
        language: "sql".to_owned(),
        return_type: Some("text".to_owned()),
        is_set_returning: false,
        params: params(&[("i", "v", "text", None)]),
        source: String::new(),
        volatility: "stable".to_owned(),
        security_definer: false,
    };
    let args = std::collections::BTreeMap::from([("v".to_owned(), text(r"x\y"))]);
    let sql = build_routine_call_sql(&routine, &args);
    assert!(sql.contains(r"E'x\\y'::text"), "{sql}");
}

/// A function `f` in `public`, and the values supplied for it.
fn declared(
    arguments: &[Declared<'_>],
    supplied: &[(&str, RoutineArgument)],
) -> (RoutineSignature, BTreeMap<String, RoutineArgument>) {
    let routine = RoutineSignature {
        name: "f".to_owned(),
        return_type: Some("text".to_owned()),
        params: params(arguments),
        ..sample_function()
    };
    let args = supplied
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect();
    (routine, args)
}

/// The arguments the call to that function gets.
fn call_with(arguments: &[Declared<'_>], supplied: &[(&str, RoutineArgument)]) -> String {
    let (routine, args) = declared(arguments, supplied);
    build_routine_call_sql(&routine, &args)
        .strip_prefix("SELECT \"public\".\"f\"(")
        .and_then(|rest| rest.strip_suffix(");"))
        .expect("a scalar call")
        .to_owned()
}

#[test]
fn a_supplied_value_is_one_literal_whatever_it_looks_like() {
    for (value, literal) in [
        ("", "''"),
        ("NULL", "'NULL'"),
        ("'tis", "'''tis'"),
        ("'quoted'", "'''quoted'''"),
        ("x'); DROP TABLE t; --", "'x''); DROP TABLE t; --'"),
        ("'); COMMIT; --", "'''); COMMIT; --'"),
        ("  padded  ", "'  padded  '"),
        ("007", "'007'"),
        ("-1", "'-1'"),
        ("nan", "'nan'"),
        ("TRUE", "'TRUE'"),
        ("two\nlines", "'two\nlines'"),
    ] {
        assert_eq!(
            call_with(&[("i", "v", "text", None)], &[("$1", text(value))]),
            format!("{literal}::text"),
            "{value:?}"
        );
    }
}

#[test]
fn null_default_and_nothing_set_are_told_apart() {
    let params = params(&[
        ("i", "a", "text", None),
        ("i", "b", "text", Some("'x'::text")),
    ]);
    let none = BTreeMap::new();
    assert_eq!(bound_argument(&params[0], 0, &none), BoundArgument::Missing);
    assert_eq!(
        bound_argument(&params[1], 1, &none),
        BoundArgument::Default("'x'::text")
    );
    let set = BTreeMap::from([
        (argument_key(0), RoutineArgument::Null),
        (argument_key(1), text("")),
    ]);
    assert_eq!(bound_argument(&params[0], 0, &set), BoundArgument::Null);
    assert_eq!(
        bound_argument(&params[1], 1, &set),
        BoundArgument::Text(""),
        "an empty text replaces the default"
    );
}

#[test]
fn a_position_never_reaches_a_parameter_named_like_another_ones_placeholder() {
    // The second parameter has no name, so it is listed as `arg2`, which is
    // what the first one is really called.
    let arguments = &[("i", "arg2", "integer", None), ("i", "", "integer", None)];
    assert_eq!(
        call_with(arguments, &[("$2", text("5"))]),
        "NULL::integer, '5'::integer"
    );
    assert_eq!(
        call_with(arguments, &[("$1", text("4")), ("$2", text("5"))]),
        "'4'::integer, '5'::integer"
    );
}

#[test]
fn a_cast_never_shortens_a_value() {
    for (declared, cast) in [
        ("character", "\"bpchar\""),
        ("character[]", "\"bpchar\"[]"),
        ("bit", "\"bit\""),
        ("bit[]", "\"bit\"[]"),
        ("character varying", "character varying"),
        ("bit varying", "bit varying"),
        ("\"char\"", "\"char\""),
        ("timestamp with time zone", "timestamp with time zone"),
    ] {
        assert_eq!(
            call_with(&[("i", "v", declared, None)], &[("v", text("101"))]),
            format!("'101'::{cast}")
        );
    }
    assert_eq!(
        call_with(&[("i", "v", "character", Some("'abc'::bpchar"))], &[]),
        "'abc'::bpchar::\"bpchar\""
    );
}

#[test]
fn a_variadic_value_is_passed_as_the_whole_array() {
    let arguments = &[("i", "label", "text", None), ("v", "v", "integer[]", None)];
    assert_eq!(
        call_with(arguments, &[("$1", text("a")), ("$2", text("{1,2}"))]),
        "'a'::text, VARIADIC '{1,2}'::integer[]"
    );
    assert_eq!(
        call_with(arguments, &[]),
        "NULL::text, VARIADIC NULL::integer[]"
    );
}

#[test]
fn a_name_that_reads_as_a_position_takes_no_value_meant_for_another() {
    let arguments = &[("i", "$2", "text", None), ("i", "1", "text", None)];
    assert_eq!(
        call_with(arguments, &[("$2", text("second"))]),
        "NULL::text, 'second'::text"
    );
    assert_eq!(
        call_with(arguments, &[("$1", text("first"))]),
        "'first'::text, NULL::text"
    );
    // Only a whole number is a position.
    assert_eq!(
        call_with(&[("i", "$2x", "text", None)], &[("$2x", text("named"))]),
        "'named'::text"
    );
}

/// The refusal for a call of `f`, if there is one.
fn refusal(arguments: &[Declared<'_>], supplied: &[(&str, RoutineArgument)]) -> Option<String> {
    let (routine, args) = declared(arguments, supplied);
    call_refusal(&routine, &args)
}

#[test]
fn a_call_is_refused_when_nothing_says_which_type_is_meant() {
    for data_type in [
        "anyelement",
        "anyarray",
        "anynonarray",
        "anyenum",
        "anyrange",
        "anymultirange",
        "anycompatiblerange",
        "anycompatiblemultirange",
        "internal",
    ] {
        let arguments = &[("i", "n", "integer", None), ("i", "v", data_type, None)];
        for supplied in [
            &[][..],
            &[("v", text("5"))],
            &[("v", RoutineArgument::Null)],
        ] {
            let reason = refusal(arguments, supplied)
                .unwrap_or_else(|| panic!("{data_type} {supplied:?} is sent"));
            assert!(
                reason.contains(&format!("parameter v is {data_type}")),
                "{reason}"
            );
        }
    }
    assert!(refusal(&[("v", "", "\"any\"", None)], &[("$1", text("5"))]).is_some());

    // PostgreSQL reads these on its own: as `text`, or without a type.
    for data_type in [
        "anycompatible",
        "anycompatiblearray",
        "anycompatiblenonarray",
        "\"any\"",
        "text",
        "record",
        "public.anyelement",
    ] {
        let arguments = &[("i", "v", data_type, None)];
        assert_eq!(refusal(arguments, &[("v", text("5"))]), None, "{data_type}");
    }
}

#[test]
fn a_default_says_which_type_its_own_family_means() {
    let refused = |value: &str, default: &str| {
        refusal(
            &[("i", "v", value, None), ("i", "d", default, Some("d()"))],
            &[("v", text("5"))],
        )
        .is_some()
    };
    for (value, default) in [
        ("anyelement", "anyelement"),
        ("anyarray", "anyelement"),
        ("anyenum", "anynonarray"),
        ("anyelement", "anyrange"),
        ("anyrange", "anymultirange"),
        ("anycompatiblerange", "anycompatiblemultirange"),
    ] {
        assert!(!refused(value, default), "{value} with {default}");
    }
    for (value, default) in [
        ("anyrange", "anyelement"),
        ("anycompatiblerange", "anycompatible"),
        ("anyelement", "anycompatible"),
        ("anyelement", "integer"),
    ] {
        assert!(refused(value, default), "{value} with {default}");
    }

    // A value in place of the default takes the type away again.
    let arguments = &[("i", "v", "anyelement", Some("5"))];
    assert_eq!(refusal(arguments, &[]), None);
    assert!(refusal(arguments, &[("v", text("5"))]).is_some());
}

#[test]
fn the_types_a_call_sends_are_known_unless_a_parameter_is_polymorphic() {
    let param = |mode: &str, data_type: &str| {
        RoutineParam::from_catalog(1, String::new(), mode, data_type.to_owned(), None)
    };
    let mut routine = sample_function();
    routine.params = vec![
        param("i", "character"),
        param("o", "integer"),
        param("v", "text[]"),
        param("t", "integer"),
    ];
    let typed = |nulls: &[&str]| Some(nulls.iter().map(|null| (*null).to_owned()).collect());
    assert_eq!(
        typed_nulls(&routine),
        typed(&["NULL::\"bpchar\"", "NULL::text[]"])
    );
    // `CALL` has a place for an `OUT` parameter as well.
    routine.kind = RoutineKind::Procedure;
    assert_eq!(
        typed_nulls(&routine),
        typed(&["NULL::\"bpchar\"", "NULL::integer", "NULL::text[]"])
    );
    for open in ["anyelement", "anycompatiblearray", "\"any\""] {
        routine.params[0] = param("i", open);
        assert_eq!(typed_nulls(&routine), None, "{open}");
    }
    routine.params.clear();
    assert_eq!(typed_nulls(&routine), typed(&[]));
}

#[test]
fn a_polymorphic_argument_is_written_without_a_cast() {
    let arguments = &[
        ("i", "a", "anyarray", None),
        ("i", "b", "anyelement", Some("5")),
        ("i", "c", "anycompatible", None),
        ("i", "d", "\"any\"", None),
        ("v", "e", "anycompatiblearray", None),
    ];
    assert_eq!(
        call_with(arguments, &[("a", text("{1}")), ("e", text("{x}"))]),
        "'{1}', 5, NULL, NULL, VARIADIC '{x}'"
    );
}

/// Why an argument supplied for `f` would be left out, if one would be.
fn unused(arguments: &[Declared<'_>], supplied: &[&str]) -> Option<String> {
    let supplied: Vec<_> = supplied.iter().map(|key| (*key, text("5"))).collect();
    let (routine, args) = declared(arguments, &supplied);
    unused_argument(&routine, &args)
}

#[test]
fn an_argument_that_no_parameter_takes_is_named() {
    let arguments = &[
        ("o", "total", "integer", None),
        ("i", "MyArg", "integer", None),
        ("b", "note", "text", Some("'x'::text")),
        ("i", "", "integer", None),
        ("t", "line", "text", None),
    ];
    for supplied in [
        &[][..],
        &["MyArg", "note", "arg4"],
        &["$1", "$2", "$3"],
        &["0", "1", "2"],
        &["MyArg", "$2", "2"],
    ] {
        assert_eq!(unused(arguments, supplied), None, "{supplied:?}");
    }
    for (supplied, reason) in [
        (&["typo"][..], "it has no input parameter typo"),
        (&["MyArg", "typo"], "it has no input parameter typo"),
        (&[""], "it has no input parameter \"\""),
        // A name is used exactly as typed, so another case is another name.
        (
            &["myarg"],
            "it has no input parameter myarg. \"MyArg\" differs only in upper and lower case",
        ),
        (
            &["NOTE"],
            "it has no input parameter \"NOTE\". note differs only in upper and lower case",
        ),
        // Positions count inputs, and only as they are written.
        (&["$4"], "it has no input parameter at position 4"),
        (&["$0"], "it has no input parameter at position 0"),
        (&["$01"], "it has no input parameter at position 01"),
        (&["3"], "it has no input parameter \"3\""),
        (&["$"], "it has no input parameter \"$\""),
        // Outputs have names, and take nothing.
        (&["total"], "total is an output, which takes no value"),
        (&["line"], "line is an output, which takes no value"),
        // One of two values would be dropped.
        (
            &["MyArg", "$1"],
            "parameter \"MyArg\" is given twice, as \"MyArg\" and as position 1",
        ),
        (
            &["note", "1"],
            "parameter note is given twice, as note and as \"1\"",
        ),
        (
            &["$3", "2"],
            "parameter arg4 is given twice, as position 3 and as \"2\"",
        ),
    ] {
        assert_eq!(
            unused(arguments, supplied).as_deref(),
            Some(reason),
            "{supplied:?}"
        );
    }
    assert!(unused(&[], &["$1"]).is_some());

    // An input may share its name with an output, and takes the value.
    let shared = &[("i", "x", "integer", None), ("o", "x", "integer", None)];
    assert_eq!(unused(shared, &["x"]), None);
}

#[test]
fn an_argument_is_unused_exactly_when_the_call_leaves_it_out() {
    let shapes: [&[Declared<'_>]; 5] = [
        &[],
        &[("i", "a", "text", None), ("i", "B", "text", Some("'d'"))],
        &[("i", "$2", "text", None), ("i", "1", "text", None)],
        &[("o", "a", "text", None), ("i", "", "text", None)],
        &[("i", "$", "text", None), ("t", "a", "text", None)],
    ];
    let keys = [
        "a", "b", "B", "arg1", "arg2", "$", "$0", "$1", "$2", "$3", "0", "1", "2", "01", "",
    ];
    for arguments in shapes {
        for first in keys {
            for second in keys {
                let supplied = [(first, text("<first>")), (second, text("<second>"))];
                let (routine, args) = declared(arguments, &supplied);
                let sql = build_routine_call_sql(&routine, &args);
                let all_sent = args.values().all(|value| match value {
                    RoutineArgument::Text(value) => sql.contains(value.as_str()),
                    RoutineArgument::Null => unreachable!("only texts are supplied"),
                });
                assert_eq!(
                    unused_argument(&routine, &args).is_none(),
                    all_sent,
                    "{arguments:?} with {first:?} and {second:?}: {sql}"
                );
            }
        }
    }
}

#[test]
fn the_arguments_a_routine_takes_are_listed_as_they_can_be_given() {
    let listed = |arguments: &[Declared<'_>]| accepted_arguments(&declared(arguments, &[]).0);
    assert_eq!(
        listed(&[
            ("i", "MyArg", "integer", None),
            ("o", "total", "integer", None),
            ("i", "", "integer", None),
            // Only a position reaches a parameter that is named like one.
            ("i", "$1", "integer", None),
            ("v", "tags", "text[]", None),
            ("t", "line", "text", None),
        ]),
        "give only arguments that public.f takes: \"MyArg\", arg3, $3, tags"
    );
    assert_eq!(
        listed(&[("o", "total", "integer", None)]),
        "give no arguments, because public.f takes none"
    );
}

#[test]
fn names_in_an_argument_refusal_cannot_control_the_terminal() {
    let hostile = "A\u{1b}[31m\u{202e}\n";
    let arguments = &[("i", hostile, "integer", None)];
    let messages = [
        unused(arguments, &[&hostile.to_lowercase()]).expect("another case"),
        unused(arguments, &[hostile, "$1"]).expect("given twice"),
        unused(&[("o", hostile, "integer", None)], &[hostile]).expect("an output"),
        unused(&[], &[hostile]).expect("unknown"),
        accepted_arguments(&declared(arguments, &[]).0),
    ];
    for message in messages {
        assert!(
            message.contains(r"\x1B[31m\u{202E}\n"),
            "not shown escaped: {message:?}"
        );
        assert_eq!(message, sanitize_for_display(&message));
    }
}

fn findings_of(source: &str, declared: &[Declared<'_>]) -> Vec<(String, Option<usize>)> {
    let mut routine = sample_function();
    routine.source = source.to_owned();
    routine.params = params(declared);
    static_inspect_routine_source(&routine)
        .into_iter()
        .map(|finding| (finding.code, finding.line))
        .collect()
}

#[test]
fn a_statement_is_judged_to_its_end_and_not_by_its_first_line() {
    for whole in [
        "UPDATE t\nSET a = 1\nWHERE id = 2;",
        "DELETE FROM t\nWHERE id = 2;",
        "WITH gone AS (\n  DELETE FROM t\n  WHERE id = 2 RETURNING id\n) SELECT 1;",
        "INSERT INTO t VALUES (1) ON CONFLICT (id) DO\nUPDATE SET a = 1;",
        "EXECUTE format('SELECT %I', c)\n  USING x;",
        "IF a THEN b := 1; EXECUTE format('SELECT %I', c) USING x; END IF;",
    ] {
        assert_eq!(findings_of(whole, &[]), [], "{whole}");
    }
    for (every_row, line) in [
        ("UPDATE t\nSET a = 1;\nSELECT 1 FROM t WHERE id = 2;", 1),
        (
            "BEGIN\n  UPDATE t\n  SET a = (SELECT 1 WHERE true);\nEND",
            2,
        ),
        ("DELETE FROM t -- WHERE id = 2\n;", 1),
    ] {
        assert_eq!(
            findings_of(every_row, &[]),
            [("unbounded_mutation".to_owned(), Some(line))],
            "{every_row}"
        );
    }
}

#[test]
fn a_parameter_used_by_number_or_in_another_case_is_not_unused() {
    let declared = [("i", "", "int", None), ("i", "p_id", "int", None)];
    assert_eq!(findings_of("RETURN $1 + p_id;", &declared), []);
    assert_eq!(findings_of("RETURN P_ID;", &declared[1..]), []);
    assert_eq!(
        findings_of("RETURN 1;", &declared[1..]),
        [("unused_parameter".to_owned(), None)]
    );
}
