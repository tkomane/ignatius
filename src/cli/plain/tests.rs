use super::*;
use crate::connection::Environment;

#[test]
fn a_statement_runs_when_it_is_finished_and_not_before() {
    let mut reader = Reader::default();
    assert_eq!(reader.feed("SELECT customer_id"), Input::Incomplete);
    assert!(
        reader.is_continuing(),
        "the prompt should show a continuation"
    );
    assert_eq!(reader.feed("FROM orders"), Input::Incomplete);

    let Input::Statement(sql) = reader.feed("WHERE total > 0;") else {
        panic!("the statement should be complete");
    };
    assert!(sql.contains("SELECT customer_id"));
    assert!(sql.contains("WHERE total > 0;"));
    assert!(!reader.is_continuing(), "the buffer is emptied");
}

#[test]
fn a_semicolon_inside_a_string_does_not_end_the_statement() {
    let mut reader = Reader::default();
    assert_eq!(reader.feed("SELECT 'a;b'"), Input::Incomplete);
    assert!(
        reader.is_continuing(),
        "sending half a statement is exactly what the lexer prevents"
    );
    assert!(matches!(reader.feed(";"), Input::Statement(_)));
}

#[test]
fn a_dollar_quoted_body_keeps_the_input_going() {
    let mut reader = Reader::default();
    reader.feed("CREATE FUNCTION f() RETURNS int AS $$");
    assert_eq!(reader.feed("  SELECT 1; SELECT 2;"), Input::Incomplete);
    assert!(matches!(
        reader.feed("$$ LANGUAGE sql;"),
        Input::Statement(_)
    ));
}

#[test]
fn meta_commands_are_only_meta_at_the_start_of_a_statement() {
    let mut reader = Reader::default();
    assert_eq!(reader.feed("\\q"), Input::Command(Command::Quit));
    assert_eq!(reader.feed("\\?"), Input::Command(Command::Help));
    assert_eq!(reader.feed("\\format"), Input::Command(Command::Format));
    assert_eq!(
        reader.feed("\\complete ord"),
        Input::Command(Command::Complete {
            prefix: Some("ord".into())
        })
    );
    assert_eq!(
        reader.feed("\\use 1"),
        Input::Command(Command::Use("1".into()))
    );
    assert_eq!(reader.feed("  \\help  "), Input::Command(Command::Help));
    assert_eq!(
        reader.feed("\\nonsense"),
        Input::Command(Command::Unknown("nonsense".into()))
    );

    // Mid-statement, a backslash is just text.
    reader.feed("SELECT 'a\\b'");
    assert!(reader.is_continuing());
    assert_eq!(
        reader.feed("\\q"),
        Input::Incomplete,
        "a backslash inside SQL must not be intercepted"
    );
}

#[test]
fn plain_completion_commands_keep_the_sql_buffer_and_replace_only_on_use() {
    let mut reader = Reader::default();
    assert_eq!(reader.feed("SELECT * FROM ord"), Input::Incomplete);
    let before = reader.buffer().to_owned();
    assert!(matches!(
        reader.feed("\\complete"),
        Input::Command(Command::Complete { prefix: None })
    ));
    assert_eq!(reader.buffer(), before);
    let end = reader.completion_cursor();
    let start = end - "ord".len();
    assert!(reader.apply_completion(start..end, "\"orders\""));
    assert_eq!(reader.buffer(), "SELECT * FROM \"orders\"\n");
}

#[test]
fn plain_completion_name_choice_prefers_case_exact_then_unique_case_insensitive() {
    use crate::query::completion::{Candidate, CandidateKind, CompletionResult, CompletionScope};

    let candidate = |label: &str| Candidate {
        qualified: false,
        label: label.into(),
        insert_text: format!("\"{label}\""),
        kind: CandidateKind::Keyword,
        schema: None,
        source: None,
        detail: None,
    };
    let result = CompletionResult {
        replacement: 0..0,
        prefix: String::new(),
        scope: CompletionScope::Keywords,
        candidates: vec![candidate("Orders"), candidate("orders")],
        matching_count: 2,
        total_count: 2,
    };

    assert!(matches!(
        choose_plain_completion(&result, "Orders"),
        PlainChoice::Selected(candidate) if candidate.label == "Orders"
    ));
    assert!(matches!(
        choose_plain_completion(&result, "ORDERS"),
        PlainChoice::Ambiguous
    ));

    let unique = CompletionResult {
        candidates: vec![candidate("Orders")],
        matching_count: 1,
        total_count: 1,
        ..result
    };
    assert!(matches!(
        choose_plain_completion(&unique, "orders"),
        PlainChoice::Selected(candidate) if candidate.label == "Orders"
    ));
    assert!(matches!(
        choose_plain_completion(&unique, "missing"),
        PlainChoice::Invalid
    ));
}

#[test]
fn numbered_plain_completion_displays_and_inserts_the_selected_join_source() {
    use crate::query::completion::{
        Candidate, CandidateKind, CompletionCatalog, CompletionResult, CompletionScope,
    };

    let mut reader = Reader::default();
    assert_eq!(reader.feed("SELECT sh"), Input::Incomplete);
    let end = reader.completion_cursor();
    let result = CompletionResult {
        replacement: end - 2..end,
        prefix: "sh".into(),
        scope: CompletionScope::Columns,
        candidates: ["l", "r"]
            .into_iter()
            .map(|source| Candidate {
                label: "shared_id".into(),
                insert_text: format!(r#""{source}"."shared_id""#),
                qualified: true,
                kind: CandidateKind::Column,
                schema: Some("public".into()),
                source: Some(source.into()),
                detail: Some("integer".into()),
            })
            .collect(),
        matching_count: 2,
        total_count: 2,
    };

    let mut output = Vec::new();
    write_plain_completion(
        &mut output,
        &result,
        Some(&CompletionCatalog::default()),
        false,
    );
    let output = String::from_utf8(output).expect("plain completion is UTF-8");
    assert!(output.contains(r#"1  "l"."shared_id""#), "{output}");
    assert!(output.contains(r#"2  "r"."shared_id""#), "{output}");
    assert!(matches!(
        choose_plain_completion(&result, "shared_id"),
        PlainChoice::Ambiguous
    ));

    let PlainChoice::Selected(candidate) = choose_plain_completion(&result, "2") else {
        panic!("the printed choice must select the right source");
    };
    assert!(reader.apply_completion(result.replacement.clone(), &candidate.insert_text));
    assert_eq!(reader.buffer().trim_end(), r#"SELECT "r"."shared_id""#);
}

#[test]
fn plain_format_command_keeps_pending_sql_and_replaces_only_on_success() {
    let mut reader = Reader::default();
    reader.feed("select o.id,o.total from orders o where o.total>0");
    let before = reader.buffer().to_owned();

    assert_eq!(reader.feed("\\format"), Input::Command(Command::Format));
    assert_eq!(reader.buffer(), before);

    let source = reader.buffer().to_owned();
    let formatted = crate::query::format_sql(&source, reader.completion_cursor())
        .expect("format should succeed");
    reader.replace_buffer(formatted.text.clone());
    assert_eq!(reader.buffer(), formatted.text);
    assert!(reader.buffer().contains("\nfrom orders"));

    assert!(matches!(reader.feed(";"), Input::Statement(sql) if sql.contains("\nfrom orders")));
    assert!(!reader.is_continuing());
}

#[test]
fn plain_format_command_treats_comment_only_input_as_empty() {
    let mut reader = Reader::default();
    reader.feed("-- only a note");
    assert_eq!(reader.feed("\\format"), Input::Command(Command::Format));
    assert_eq!(reader.buffer(), "-- only a note\n");
    assert!(crate::query::statements::split(reader.buffer()).is_empty());
}

#[test]
fn a_completion_command_inside_a_dollar_quoted_body_is_not_intercepted() {
    let mut reader = Reader::default();
    reader.feed("DO $$");
    assert_eq!(reader.feed("\\complete"), Input::Incomplete);
    assert!(reader.is_continuing());
}

#[test]
fn a_format_command_inside_a_dollar_quoted_body_is_not_intercepted() {
    let mut reader = Reader::default();
    reader.feed("DO $$");
    assert_eq!(reader.feed("\\format"), Input::Incomplete);
    assert!(reader.buffer().contains("\\format"));
}

#[test]
fn a_blank_line_at_the_start_does_nothing() {
    let mut reader = Reader::default();
    assert_eq!(reader.feed(""), Input::Blank);
    assert_eq!(reader.feed("   "), Input::Blank);
    assert!(!reader.is_continuing());
}

#[test]
fn the_prompt_carries_the_facts_a_person_needs_before_pressing_enter() {
    let plain = prompt(
        "orders",
        &Environment::Local,
        TransactionState::Autocommit,
        false,
    );
    assert_eq!(plain, "orders => ");

    let production = prompt(
        "orders",
        &Environment::Production,
        TransactionState::Autocommit,
        false,
    );
    assert!(
        production.contains("[PROD]"),
        "the classification is never left off: {production}"
    );

    let failed = prompt(
        "orders",
        &Environment::Local,
        TransactionState::Failed,
        false,
    );
    assert!(failed.contains("[transaction failed]"), "{failed}");

    let open = prompt("orders", &Environment::Local, TransactionState::Open, false);
    assert!(open.contains("[in transaction]"), "{open}");

    assert_eq!(
        prompt(
            "orders",
            &Environment::Production,
            TransactionState::Open,
            true
        ),
        "... > ",
        "a continuation line stays out of the way"
    );
}

#[test]
fn the_outcome_line_says_what_happened_and_what_to_do() {
    use crate::query::result::{ExecutionStatus, JobId, ResultSet, StatementResult};
    use crate::query::value::Cell;
    use std::time::Duration;

    let mut set = ResultSet::new(vec!["n".into()], 10);
    set.push(vec![Cell::Text("1".into())]);
    let execution = Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(1),
            elapsed: Duration::from_millis(4),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(5),
        error: None,
        transaction: TransactionState::Failed,
    };

    let line = outcome_line(&execution);
    assert!(line.contains("Completed"), "{line}");
    assert!(line.contains("1 row"), "{line}");
    assert!(
        line.contains("ROLLBACK"),
        "a failed transaction names the way out even here: {line}"
    );
}

#[test]
fn a_production_write_is_confirmed_in_words() {
    let pending = PendingRun {
        sql: "DROP TABLE orders".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    };
    let question = confirmation_question(&pending);
    assert!(question.contains("destroys data"), "{question}");
    assert!(question.contains("production"), "{question}");
    assert!(
        question.contains("orders"),
        "it names what to type: {question}"
    );

    assert!(confirmation_accepted(&pending, "orders"));
    assert!(confirmation_accepted(&pending, " orders \n"));
    assert!(!confirmation_accepted(&pending, "yes"));
    assert!(!confirmation_accepted(&pending, ""));

    let lesser = PendingRun {
        impact: crate::query::Impact::Write,
        ..pending
    };
    assert!(confirmation_accepted(&lesser, "yes"));
    assert!(confirmation_accepted(&lesser, "YES"));
    assert!(!confirmation_accepted(&lesser, ""));
}

#[test]
fn plain_errors_keep_statement_location_and_a_safe_source_caret() {
    let sql = "SELECT 1;\nSELECT café FROM orders WHERE id = 0;\n";
    let diagnostic = crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Query,
        "syntax error",
        "running statement 2",
    )
    .in_statement(2)
    .at_position(19);
    let mut out = Vec::new();
    write_error_location(&mut out, sql, &diagnostic, false);
    let text = String::from_utf8(out).expect("plain UTF-8");
    assert!(
        text.contains("Location: statement 2, line 2, column 19"),
        "{text}"
    );
    assert!(text.contains("2 | SELECT café FROM orders"), "{text}");
    assert!(text.contains('^'), "{text}");
    assert!(!text.contains('\x1b'), "terminal controls leaked: {text:?}");
}

#[test]
fn plain_errors_explain_when_a_server_position_is_unavailable() {
    let diagnostic = crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Query,
        "permission denied",
        "running statement 1",
    )
    .in_statement(1);
    let mut out = Vec::new();
    write_error_location(&mut out, "SELECT 1;", &diagnostic, false);
    let text = String::from_utf8(out).expect("plain UTF-8");
    assert!(text.contains("Location: unavailable"), "{text}");
    assert!(!text.contains('^'), "a missing position must not guess");
}

#[test]
fn plain_parameter_prompt_refuses_without_a_terminal_and_names_the_safe_route() {
    let template = crate::query::discover_parameters("SELECT :secret").expect("template");
    let mut out = Vec::new();
    let result = prompt_parameters(&template, &mut out).expect("refusal is not an error");
    assert!(result.is_none());
    let text = String::from_utf8(out).expect("plain UTF-8");
    assert!(text.contains("no interactive terminal"), "{text}");
    assert!(text.contains("--param-env NAME=VARIABLE"), "{text}");
    assert!(!text.contains("secret-value"));
}

#[test]
fn plain_parameterized_errors_do_not_draw_a_template_caret() {
    let diagnostic = crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Query,
        "syntax error",
        "running statement 1",
    )
    .in_statement(1)
    .at_position(17);
    let mut out = Vec::new();
    write_error_location(&mut out, "SELECT :value;", &diagnostic, true);
    let text = String::from_utf8(out).expect("plain UTF-8");
    assert!(text.contains("expanded request"), "{text}");
    assert!(
        !text.contains('^'),
        "the expanded position cannot mark a template"
    );
}

#[test]
fn help_lists_every_command_that_exists() {
    let help = help_text();
    for command in ["\\q", "\\?", "\\c", "\\format"] {
        assert!(help.contains(command), "{command} missing from help");
    }
    assert!(help.contains("Ctrl+C"), "cancelling must be discoverable");
    assert!(
        help.contains("In a started statement, \\q is SQL: press Ctrl+C first."),
        "the way out of a started statement must be discoverable: {help}"
    );
    assert!(help.contains("semicolon"), "how to run a statement: {help}");
}

#[test]
fn the_confirmation_says_when_only_the_string_setting_makes_it_destructive() {
    let pending = PendingRun {
        sql: r"SELECT '\''; DELETE FROM t; --'".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    };
    let question = confirmation_question(&pending);
    assert!(
        question.contains("only if standard_conforming_strings is off"),
        "{question}"
    );
}

#[test]
fn plain_prompt_confirmation_and_summary_escape_untrusted_server_text() {
    let hostile = "app\x1b[31m\x1b]52;c;ZGF0YQ==\x07\u{202E}db";
    let assert_clean = |text: &str| {
        assert!(
            text.chars().all(|c| c == '\n' || !c.is_control()),
            "raw control leaked: {text:?}"
        );
        assert!(
            !text.contains('\u{202E}'),
            "raw BiDi override leaked: {text:?}"
        );
    };

    let line = prompt(
        hostile,
        &Environment::Production,
        TransactionState::Autocommit,
        false,
    );
    assert_clean(&line);
    assert!(line.contains("[PROD]"), "{line}");
    assert!(line.contains("\\x1B[31m"), "{line}");
    assert!(line.contains("\\u{202E}"), "{line}");

    let pending = PendingRun {
        sql: "DROP TABLE orders".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: hostile.into(),
        source: None,
    };
    let question = confirmation_question(&pending);
    assert_clean(&question);
    assert!(question.contains("\\x1B[31m"), "{question}");
    assert!(question.contains("\\u{202E}"), "{question}");

    let info = crate::postgres::SessionInfo {
        target: "postgres://user@localhost/app".into(),
        database: hostile.into(),
        user: "role\x1b[32m\u{202E}".into(),
        server_version: "18.7\x1b]52;c;ZGF0YQ==\x07\u{202E}".into(),
        backend_pid: "1".into(),
        search_path: "public".into(),
        read_only: true,
        tls: crate::postgres::tls::TlsState::Disabled,
        environment: Environment::Production,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };
    let summary = connection_summary(&info);
    assert_clean(&summary);
    assert!(summary.contains("[PROD]"), "{summary}");
    assert!(summary.contains("\\x1B[31m"), "{summary}");
    assert!(summary.contains("\\x1B[32m"), "{summary}");
    assert!(summary.contains("\\u{202E}"), "{summary}");
}

#[test]
fn qa_plain_sanitization_preserves_utf8_and_confirmation_matches_raw_name() {
    let name = "café\x1b[31m";
    let with_crlf = "café\x1b[31m\r\n";
    let line = prompt(
        with_crlf,
        &Environment::Local,
        TransactionState::Autocommit,
        false,
    );
    assert!(line.contains("café"), "{line}");
    assert!(!line.contains('\x1b') && !line.contains('\r') && !line.contains('\n'));

    let pending = PendingRun {
        sql: "DROP TABLE orders".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: name.into(),
        source: None,
    };
    let q = confirmation_question(&pending);
    assert!(q.contains("café"), "{q}");
    assert!(q.contains("\\x1B[31m"), "{q}");
    assert!(confirmation_accepted(&pending, name));
    assert!(!confirmation_accepted(&pending, "café\\x1B[31m"));
}

#[test]
fn finish_flushes_trailing_statements_and_skips_whitespace_or_closed_comments() {
    let mut empty = Reader::default();
    assert_eq!(empty.finish(), EofInput::Empty);

    let mut whitespace = Reader::default();
    assert_eq!(whitespace.feed("   "), Input::Blank);
    assert_eq!(whitespace.finish(), EofInput::Empty);

    let mut comment = Reader::default();
    assert_eq!(comment.feed("-- trailing note"), Input::Incomplete);
    assert_eq!(comment.finish(), EofInput::Empty);

    let mut block_comment = Reader::default();
    assert_eq!(
        block_comment.feed("/* outer /* inner */ outer */"),
        Input::Incomplete
    );
    assert_eq!(block_comment.finish(), EofInput::Empty);

    let mut single = Reader::default();
    assert_eq!(single.feed("SELECT 1"), Input::Incomplete);
    assert_eq!(single.finish(), EofInput::Statement("SELECT 1\n".into()));
    assert!(!single.is_continuing(), "finish clears the buffer");
    assert_eq!(single.finish(), EofInput::Empty);

    let mut multi = Reader::default();
    assert_eq!(multi.feed("SELECT 1; SELECT 2"), Input::Incomplete);
    assert_eq!(
        multi.finish(),
        EofInput::Statement("SELECT 1; SELECT 2\n".into())
    );

    let mut with_comments = Reader::default();
    with_comments.feed("-- lead");
    with_comments.feed("SELECT 1 -- tail");
    assert_eq!(
        with_comments.finish(),
        EofInput::Statement("-- lead\nSELECT 1 -- tail\n".into())
    );

    let mut dollar_body = Reader::default();
    dollar_body.feed("CREATE FUNCTION f() RETURNS int AS $$");
    dollar_body.feed("  SELECT 1; SELECT 2;");
    dollar_body.feed("$$ LANGUAGE sql");
    assert_eq!(
        dollar_body.finish(),
        EofInput::Statement(
            "CREATE FUNCTION f() RETURNS int AS $$\n  SELECT 1; SELECT 2;\n$$ LANGUAGE sql\n"
                .into()
        )
    );

    // Under standard_conforming_strings = on, backslash inside '...' is literal.
    let mut standard_string = Reader::default();
    assert_eq!(standard_string.feed("SELECT 'a\\'"), Input::Incomplete);
    assert_eq!(
        standard_string.finish(),
        EofInput::Statement("SELECT 'a\\'\n".into())
    );

    // A meta-command after a started statement stays part of the SQL sent at EOF.
    let mut trailing_quit = Reader::default();
    assert_eq!(trailing_quit.feed("SELECT 1"), Input::Incomplete);
    assert_eq!(trailing_quit.feed("\\q"), Input::Incomplete);
    assert_eq!(
        trailing_quit.finish(),
        EofInput::Statement("SELECT 1\n\\q\n".into())
    );
}

#[test]
fn finish_reports_unclosed_quotes_dollar_tags_and_block_comments() {
    for lines in [
        &["SELECT 'unclosed"][..],
        &["SELECT E'unclosed\\"][..],
        &["SELECT \"unclosed"][..],
        &["SELECT $$unclosed"][..],
        &["SELECT $tag$unclosed"][..],
        &["/* unclosed comment"][..],
        &["/* outer /* inner */ still open"][..],
        &["SELECT 1; SELECT 'unclosed"][..],
        &["SELECT 1; /* unclosed"][..],
    ] {
        let mut reader = Reader::default();
        for line in lines {
            assert_eq!(reader.feed(line), Input::Incomplete, "{lines:?}");
        }
        let EofInput::Unterminated { line: 1, complete } = reader.finish() else {
            panic!("{lines:?}");
        };
        assert_eq!(complete, lines[0].matches("SELECT 1;").count(), "{lines:?}");
        assert!(!reader.is_continuing(), "finish clears the buffer");
    }
}

#[test]
fn plain_reader_and_eof_diagnostics_use_contract_exit_codes() {
    assert_eq!(
        unterminated_eof_diagnostic(1, 0).exit_code(),
        crate::ExitCode::Query
    );
    assert_eq!(
        reader_stopped_diagnostic().exit_code(),
        crate::ExitCode::Internal
    );
    assert_eq!(
        read_input_diagnostic(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "not UTF-8"
        ))
        .exit_code(),
        crate::ExitCode::Internal
    );
}

#[test]
fn an_unfinished_end_says_from_which_line_on_nothing_was_sent() {
    let mut reader = Reader::default();
    assert!(matches!(reader.feed("SELECT 1;"), Input::Statement(_)));
    assert_eq!(reader.feed(""), Input::Blank);
    assert!(matches!(reader.feed("\\c"), Input::Command(_)));
    reader.skip_line();
    assert_eq!(reader.feed("SELECT 2; SELECT 3; SELECT"), Input::Incomplete);
    assert_eq!(reader.feed("'4"), Input::Incomplete);
    assert_eq!(
        reader.finish(),
        EofInput::Unterminated {
            line: 5,
            complete: 2
        }
    );
    for (complete, end) in [
        (0, "Nothing from line 5 on was sent"),
        (
            1,
            "line 5 on was sent, the complete statement before it included",
        ),
        (
            2,
            "line 5 on was sent, the 2 complete statements before it included",
        ),
    ] {
        let headline = unterminated_eof_diagnostic(5, complete).headline;
        assert!(headline.ends_with(end), "{headline}");
    }
}

/// The reader skips lines that cannot complete a statement. That may never change
/// where a statement ends, so every order of these lines is compared with a reader
/// that reads everything again.
#[test]
fn skipping_lines_without_a_semicolon_never_moves_the_end_of_a_statement() {
    const LINES: [&str; 11] = [
        "SELECT 1", ";", "'", "x;'", "/* a", "*/", "$$", "-- note;", "2; /* b", "\"; \"", "3;",
    ];
    for number in 0..LINES.len().pow(4) {
        let mut reader = Reader::default();
        let mut whole = String::new();
        let mut rest = number;
        for _ in 0..4 {
            let line = LINES[rest % LINES.len()];
            rest /= LINES.len();
            whole.push_str(line);
            whole.push('\n');
            let scan = statements::scan(&whole, statements::Strings::Standard);
            let expected = if scan.closed && scan.statements.last().is_some_and(|s| s.terminated) {
                Input::Statement(std::mem::take(&mut whole))
            } else {
                Input::Incomplete
            };
            assert_eq!(reader.feed(line), expected, "{number}");
        }
    }
}
