use super::*;

fn texts(sql: &str) -> Vec<String> {
    split(sql).into_iter().map(|s| s.text).collect()
}

#[test]
fn splits_plain_statements() {
    assert_eq!(
        texts("SELECT 1; SELECT 2;"),
        vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()]
    );
}

#[test]
fn an_unterminated_final_statement_is_still_a_statement() {
    let statements = split("SELECT 1;\nSELECT 2");
    assert_eq!(statements.len(), 2);
    assert!(statements[0].terminated);
    assert!(
        !statements[1].terminated,
        "the buffer ended without a semicolon"
    );
}

#[test]
fn a_semicolon_inside_a_string_is_not_a_boundary() {
    assert_eq!(texts("SELECT 'a;b'"), vec!["SELECT 'a;b'".to_owned()]);
    assert_eq!(
        texts("SELECT 'it''s; fine', 2"),
        vec!["SELECT 'it''s; fine', 2".to_owned()]
    );
    assert_eq!(
        texts(r"SELECT E'escaped \' quote; still one'"),
        vec![r"SELECT E'escaped \' quote; still one'".to_owned()]
    );
}

#[test]
fn a_semicolon_inside_a_quoted_identifier_is_not_a_boundary() {
    assert_eq!(
        texts(r#"SELECT * FROM "weird;name""#),
        vec![r#"SELECT * FROM "weird;name""#.to_owned()]
    );
    assert_eq!(
        texts(r#"SELECT "a""b;c" FROM t"#),
        vec![r#"SELECT "a""b;c" FROM t"#.to_owned()]
    );
}

#[test]
fn dollar_quoted_function_bodies_survive_intact() {
    let sql =
        "CREATE FUNCTION f() RETURNS int AS $$\n  SELECT 1; SELECT 2;\n$$ LANGUAGE sql;\nSELECT 3;";
    let statements = texts(sql);
    assert_eq!(statements.len(), 2, "{statements:#?}");
    assert!(statements[0].contains("SELECT 1; SELECT 2;"));
    assert_eq!(statements[1], "SELECT 3");
}

#[test]
fn an_sql_function_body_is_one_statement() {
    let next = "SELECT 'after'";
    for body in [
        "CREATE FUNCTION f(a int) RETURNS int BEGIN ATOMIC SELECT 1; SELECT a; END",
        "create or replace /* ; */ function f() returns int language sql\nbegin -- ;\natomic\n;; select 1;\nend",
        "CREATE PROCEDURE p() BEGIN ATOMIC INSERT INTO t VALUES (1); DELETE FROM t; END",
        "CREATE FUNCTION f(a int DEFAULT (1)) RETURNS int BEGIN ATOMIC RETURN CASE WHEN a > 0 THEN 1 ELSE 2 END; END",
        // `end` and `case` are column names here, as PostgreSQL reads them.
        "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1 AS end, 2 case; SELECT 1 end; END",
        "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC END",
    ] {
        assert_eq!(texts(&format!("{body}; {next};")), [body, next]);
    }
    let open = split("CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1;");
    assert_eq!(open.len(), 1);
    assert!(!open[0].terminated, "the body is not closed yet");
}

#[test]
fn begin_atomic_opens_a_body_only_in_a_routine() {
    for (sql, count) in [
        ("BEGIN; SELECT 1; END", 3),
        ("SELECT 1 AS begin, atomic; SELECT 2", 2),
        ("SELECT begin atomic FROM t; SELECT 2", 2),
        ("CREATE TABLE function (begin atomic); SELECT 2", 2),
        (
            "CREATE FUNCTION f(begin atomic) RETURNS int AS 'SELECT 1'; SELECT 2",
            2,
        ),
        (
            "CREATE FUNCTION f() RETURNS int AS 'BEGIN ATOMIC'; SELECT 2; END",
            3,
        ),
        (
            "CREATE FUNCTION f() RETURNS \"begin\" \"atomic\"; SELECT 2",
            2,
        ),
        ("CREATE FUNCTION f() RETURNS int BEGIN; ATOMIC; SELECT 2", 3),
        (
            "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1; END; DROP TABLE t; END",
            3,
        ),
    ] {
        assert_eq!(texts(sql).len(), count, "{sql}");
    }
}

#[test]
fn the_actions_of_a_rule_are_one_statement() {
    let next = "SELECT 'after'";
    for rule in [
        "CREATE RULE r AS ON INSERT TO t DO ALSO (INSERT INTO a VALUES (1); DELETE FROM b)",
        "create or replace /* ; */ rule r as on update to t\ndo instead ( -- ;\n;; select (1);\nnotify c;\n)",
        "CREATE RULE \"_RETURN\" AS ON SELECT TO t DO INSTEAD (SELECT ';)' AS a;)",
        // A condition in parentheses, and a column whose name is the keyword.
        "CREATE RULE r AS ON DELETE TO t WHERE (old.do IN (1, 2)) DO (SELECT 1; SELECT 2)",
        "CREATE RULE r AS ON DELETE TO t DO INSTEAD NOTHING",
        "CREATE RULE r AS ON DELETE TO t DO DELETE FROM a WHERE b = (old.b)",
    ] {
        assert_eq!(texts(&format!("{rule}; {next};")), [rule, next]);
    }
    let open = split("CREATE RULE r AS ON DELETE TO t DO (SELECT 1; SELECT 2;");
    assert_eq!(open.len(), 1);
    assert!(!open[0].terminated, "the actions are not closed yet");
}

#[test]
fn parentheses_hold_statements_only_in_a_rule() {
    for (sql, count) in [
        ("SELECT (1; SELECT 2", 2),
        ("CREATE TABLE rule (a int; SELECT 2", 2),
        ("ALTER RULE r ON t RENAME TO (s; SELECT 2", 2),
        ("CREATE \"rule\" (a; SELECT 2", 2),
        // What follows a rule is read from its beginning again.
        (
            "CREATE RULE r AS ON DELETE TO t DO (SELECT 1; SELECT 2); DROP TABLE t; \
             CREATE RULE s AS ON DELETE TO t DO (SELECT 1; SELECT 2)",
            3,
        ),
    ] {
        assert_eq!(texts(sql).len(), count, "{sql}");
    }
}

#[test]
fn tagged_dollar_quotes_are_matched_by_tag() {
    let sql = "DO $body$ BEGIN PERFORM 1; END $body$;";
    assert_eq!(texts(sql).len(), 1);
    // A different tag inside the body must not close it.
    let sql = "DO $outer$ SELECT $inner$ a; b $inner$; $outer$;";
    assert_eq!(texts(sql).len(), 1);
}

#[test]
fn w03_unicode_tag_protects_semicolons_and_keeps_utf8_byte_offsets() {
    let sql = "SELECT $café$note:label; next$café$ AS message; SELECT 2;";
    let statements = split(sql);
    assert_eq!(statements.len(), 2, "{statements:#?}");
    assert_eq!(
        statements[0].text,
        "SELECT $café$note:label; next$café$ AS message"
    );
    assert_eq!(statements[1].text, "SELECT 2");
    for statement in &statements {
        assert!(sql.is_char_boundary(statement.start));
        assert!(sql.is_char_boundary(statement.end));
        assert_eq!(&sql[statement.start..statement.end], statement.text);
    }
    assert_eq!(
        statements[1].start,
        sql.find("SELECT 2").expect("second statement")
    );
}

#[test]
fn w03_dollar_in_unquoted_identifier_does_not_open_a_quote() {
    let sql = "SELECT 1 AS amount$usd$; SELECT 2;";
    let statements = split(sql);
    assert_eq!(statements.len(), 2, "{statements:#?}");
    assert_eq!(statements[0].text, "SELECT 1 AS amount$usd$");
    assert_eq!(statements[1].text, "SELECT 2");
}

#[test]
fn w03_unicode_dollar_tag_matching_is_case_sensitive() {
    let sql = "SELECT $É2$a;$é2$:inside$É2$; SELECT 2;";
    let statements = split(sql);
    assert_eq!(statements.len(), 2, "{statements:#?}");
    assert_eq!(statements[0].text, "SELECT $É2$a;$é2$:inside$É2$");
    assert_eq!(statements[1].text, "SELECT 2");
}

#[test]
fn w03_unfinished_unicode_dollar_tag_keeps_the_statement_unsplit() {
    let sql = "SELECT $É2$a;$é2$;";
    let statements = split(sql);
    assert_eq!(statements.len(), 1, "{statements:#?}");
    assert_eq!(statements[0].text, "SELECT $É2$a;$é2$;");
    assert!(!statements[0].terminated);
}

#[test]
fn parameter_placeholders_are_not_dollar_quotes() {
    assert_eq!(
        texts("SELECT $1; SELECT $2;"),
        vec!["SELECT $1".to_owned(), "SELECT $2".to_owned()]
    );
}

#[test]
fn comments_are_not_boundaries_and_comment_only_input_yields_nothing() {
    assert_eq!(
        texts("SELECT 1 -- trailing; comment\n;"),
        vec!["SELECT 1 -- trailing; comment".to_owned()]
    );
    assert_eq!(
        texts("/* a; b */ SELECT 1;"),
        vec!["/* a; b */ SELECT 1".to_owned()]
    );
    assert!(texts("-- nothing here\n").is_empty());
    assert!(texts("/* nor here */").is_empty());
    assert!(texts("   \n\t  ").is_empty());
    assert!(texts(";;;").is_empty(), "stray semicolons send nothing");
}

#[test]
fn statement_emptiness_distinguishes_leading_comments_from_quoted_markers() {
    for (text, empty) in [
        ("\u{2003}-- only\n/* outer /* inner */ end */", true),
        ("\u{2003}/* leading */ '--still SQL'", false),
        ("\u{2003}'/* literal */'", false),
    ] {
        let statement = Statement {
            text: text.to_owned(),
            start: 0,
            end: text.len(),
            terminated: false,
        };
        assert_eq!(statement.is_effectively_empty(), empty, "{text:?}");
    }
}

#[test]
fn nested_block_comments_close_correctly() {
    let sql = "/* outer /* inner */ still comment; */ SELECT 1;";
    assert_eq!(
        texts(sql),
        vec!["/* outer /* inner */ still comment; */ SELECT 1".to_owned()]
    );
}

#[test]
fn offsets_point_at_the_statement_in_the_original_buffer() {
    let sql = "  SELECT 1;\n\n  SELECT 2;";
    let statements = split(sql);
    assert_eq!(&sql[statements[0].start..statements[0].end], "SELECT 1");
    assert_eq!(&sql[statements[1].start..statements[1].end], "SELECT 2");
}

#[test]
fn statement_at_cursor_picks_the_statement_under_the_caret() {
    let sql = "SELECT 1;\nSELECT 2;\nSELECT 3;";
    assert_eq!(statement_at(sql, 3).expect("first").text, "SELECT 1");
    assert_eq!(statement_at(sql, 12).expect("second").text, "SELECT 2");
    // Just after a semicolon, the statement just typed wins.
    assert_eq!(statement_at(sql, 9).expect("boundary").text, "SELECT 1");
    assert_eq!(statement_at(sql, sql.len()).expect("end").text, "SELECT 3");
    assert!(
        statement_at("   ", 1).is_none(),
        "no statement in whitespace"
    );
}

#[test]
fn unterminated_quotes_do_not_hang_or_panic() {
    for sql in [
        "SELECT 'unterminated",
        "SELECT \"unterminated",
        "SELECT $$unterminated",
        "SELECT /* unterminated",
        "SELECT $tag$ unterminated",
        "SELECT E'unterminated \\",
    ] {
        let statements = split(sql);
        assert_eq!(statements.len(), 1, "{sql:?} should stay one statement");
        assert!(!statements[0].terminated);
    }
}

#[test]
fn multibyte_text_keeps_offsets_on_character_boundaries() {
    let sql = "SELECT 'héllo wörld';\nSELECT '日本語';";
    let statements = split(sql);
    assert_eq!(statements.len(), 2);
    for statement in &statements {
        assert_eq!(&sql[statement.start..statement.end], statement.text);
    }
}

#[test]
fn next_and_prev_statement_start_navigate_multi_statement_sql() {
    let sql = "SELECT 'a;b';\nSELECT $$x;y$$;\nSELECT 3;";
    let splits = split(sql);
    assert_eq!(splits.len(), 3);

    assert_eq!(next_statement_start(sql, 0), Some(splits[1].start));
    assert_eq!(
        next_statement_start(sql, splits[1].start),
        Some(splits[2].start)
    );
    assert_eq!(next_statement_start(sql, splits[2].start), None);

    // Inside statement 2 jumps first to statement 2's start, then to statement 1's start.
    assert_eq!(
        prev_statement_start(sql, splits[1].start + 4),
        Some(splits[1].start)
    );
    assert_eq!(
        prev_statement_start(sql, splits[1].start),
        Some(splits[0].start)
    );
    assert_eq!(prev_statement_start(sql, splits[0].start), None);
    assert_eq!(next_statement_start("  -- comment only\n", 0), None);
}

#[test]
fn a_quote_after_a_name_ending_in_e_is_not_an_escape_string() {
    for head in [
        "name", "date", "LIKE", "ée", "é_e", "a_e", "a1e", "a$e", "1.name",
    ] {
        let sql = format!("SELECT {head}'\\'; DELETE FROM t; -- '");
        assert_eq!(
            texts(&sql),
            vec![format!("SELECT {head}'\\'"), "DELETE FROM t".to_owned()],
            "{sql}"
        );
    }
}

#[test]
fn a_real_escape_string_still_protects_its_semicolons() {
    for before in [
        "SELECT ",
        "SELECT (",
        "SELECT 1,",
        "SELECT a=",
        "SELECT\n",
        "",
    ] {
        for e in ["E", "e"] {
            let sql = format!("{before}{e}'\\'; DELETE FROM t; --'");
            assert_eq!(texts(&sql), vec![sql.trim().to_owned()], "{sql}");
        }
    }
}

#[test]
fn a_continued_escape_string_stays_in_escape_mode() {
    // PostgreSQL joins quoted segments separated by a newline, and the joined
    // segment keeps the escape rules of the first one.
    for gap in ["\n", "  \r\n  ", " -- note\n", "\n-- note\n\t"] {
        let sql = format!("SELECT E'a'{gap}'\\''; DELETE FROM t; -- '");
        assert_eq!(
            texts(&sql),
            vec![format!("SELECT E'a'{gap}'\\''"), "DELETE FROM t".to_owned()],
            "{sql:?}"
        );
    }
    // Without a newline there is no continuation, and a plain string never has
    // escape rules however it is continued.
    for sql in [
        "SELECT E'a' '\\'; DELETE FROM t",
        "SELECT 'a'\n'\\'; DELETE FROM t",
    ] {
        assert_eq!(texts(sql).len(), 2, "{sql:?}");
    }
}

#[test]
fn an_e_string_directly_after_a_literal_is_read_as_a_plain_string() {
    // Known limit of the one-byte rule. PostgreSQL rejects both of these as
    // syntax errors, and reading them as plain strings shows the guard more
    // statements rather than hiding one.
    for head in ["$$x$$", "1"] {
        let sql = format!("SELECT {head}e'\\'; DELETE FROM t; -- '");
        assert_eq!(texts(&sql).len(), 2, "{sql}");
    }
}

#[test]
fn a_line_comment_ends_at_a_carriage_return_or_a_line_feed() {
    for eol in ["\r", "\n", "\r\n"] {
        let sql = format!("SELECT 1 --c{eol}; DELETE FROM t");
        assert_eq!(
            texts(&sql),
            vec!["SELECT 1 --c".to_owned(), "DELETE FROM t".to_owned()],
            "{sql:?}"
        );
        assert_eq!(
            strip_comments(&format!("--c{eol}DELETE")).trim(),
            "DELETE",
            "{eol:?}"
        );
        // The newline that continues an escape string may follow a comment.
        let sql = format!("SELECT E'a' -- c{eol}'\\''; DELETE FROM t");
        assert_eq!(texts(&sql).len(), 2, "{sql:?}");
    }
}

/// Runs under `standard_conforming_strings = off` as two statements.
const HIDDEN_DELETE: &str = r"SELECT '\''; DELETE FROM t; --'";

fn legacy_texts(sql: &str) -> Option<Vec<String>> {
    legacy_reading(sql).map(|statements| statements.into_iter().map(|s| s.text).collect())
}

#[test]
fn the_legacy_reading_finds_statements_the_standard_one_hides_in_a_string() {
    assert_eq!(split(HIDDEN_DELETE).len(), 1, "sending is unchanged");
    assert_eq!(
        legacy_texts(HIDDEN_DELETE),
        Some(vec![r"SELECT '\''".to_owned(), "DELETE FROM t".to_owned()])
    );
    assert!(single_statement(HIDDEN_DELETE).is_none());
    // Probe B: the standard reading already splits, in the wrong place.
    let across = r"SELECT 'x\'; SELECT '; DELETE FROM t; --'";
    assert_eq!(split(across).len(), 2);
    assert_eq!(
        legacy_texts(across),
        Some(vec![
            r"SELECT 'x\'; SELECT '".to_owned(),
            "DELETE FROM t".to_owned()
        ])
    );
}

#[test]
fn ordinary_backslashes_have_no_legacy_reading() {
    for sql in [
        r"SELECT 'C:\temp\' AS p",
        r"SELECT * FROM t WHERE a LIKE '50\%' ESCAPE '\'",
        r"SELECT 'a1' ~ '\d+'",
        r"SELECT replace(p, '\', '/') FROM t",
        r"SELECT E'C:\\temp\\'",
        "SELECT 'a'\n'b' AS x, 'c\\d'",
        r"SELECT 'a\', '/*'",
        r"SELECT $$\'$$; SELECT 1",
        r#"SELECT 1 AS "a\"; DELETE FROM t; --""#,
        "SELECT 1",
    ] {
        assert_eq!(legacy_texts(sql), None, "{sql}");
    }
    assert_eq!(
        single_statement("SELECT 1;").map(|s| s.text),
        Some("SELECT 1".to_owned())
    );
}

/// PostgreSQL never reads a backslash as an escape in a bit or hex string, so
/// these lex to the end with the setting off and hide nothing behind them.
#[test]
fn bit_and_hex_strings_keep_their_backslashes_in_the_legacy_reading() {
    for tail in [r"SELECT X'\'", r"SELECT b'\'", "SELECT x'1'\n'\\'"] {
        let sql = format!(r"SELECT '\''; DELETE FROM t; COMMIT; {tail}");
        let found = legacy_texts(&sql).unwrap_or_default();
        assert_eq!(found.len(), 4, "{sql}: {found:?}");
        assert!(single_statement(&sql).is_none(), "{sql}");
    }
    // Only a `b` or `x` of its own opens one: `max'...'` is a typed literal.
    assert_eq!(legacy_texts(r"SELECT max'\', 1"), None);
}

#[test]
fn create_rule_with_parenthesized_actions_handles_edge_cases() {
    let next = "SELECT 'after'";
    for rule in [
        r#"CREATE OR REPLACE RULE r AS ON INSERT TO "my;table" WHERE (a > 0) DO INSTEAD (NOTIFY ch; DELETE FROM t WHERE id = NEW.id)"#,
        "CREATE RULE r AS ON INSERT TO t DO ( ; )",
        "CREATE RULE r AS ON INSERT TO t DO ()",
        "CREATE RULE r AS ON INSERT TO t WHERE EXISTS (SELECT 1 DO) DO INSTEAD (INSERT INTO a VALUES (1); UPDATE b SET x = 1)",
        "CREATE RULE r AS ON INSERT TO t WHERE a = ')' AND b = 'do' DO ALSO (INSERT INTO log VALUES (');', E'\\');', $$);$$, $tag$);$tag$); /* ); */ -- );\n UPDATE \"t);1\" SET c = 1)",
        r#"CREATE RULE "do" AS ON INSERT TO "do" DO ALSO (SELECT 1; SELECT 2)"#,
    ] {
        assert_eq!(texts(&format!("{rule}; {next};")), [rule, next], "{rule}");
    }
    let legacy =
        r"CREATE RULE r AS ON INSERT TO t DO (SELECT 1; SELECT '\''); DELETE FROM t; --' )";
    assert_eq!(split(legacy).len(), 1);
    assert_eq!(
        legacy_texts(legacy),
        Some(vec![
            r"CREATE RULE r AS ON INSERT TO t DO (SELECT 1; SELECT '\'')".to_owned(),
            "DELETE FROM t".to_owned(),
        ])
    );
    assert!(single_statement(legacy).is_none());
}

#[test]
fn statement_range_at_and_navigation_match_split_at_every_byte_offset() {
    let sql = "  -- leading comment\n  SELECT 'héllo;1';\n\n  CREATE RULE r AS ON INSERT TO t DO ALSO (INSERT INTO log VALUES (NEW.id); UPDATE stats SET n = n + 1;);\n  /* trailing */ SELECT 3  ";
    let statements = split(sql);
    assert_eq!(statements.len(), 3, "{statements:#?}");

    for offset in 0..=sql.len() {
        let expected_stmt = statements
            .iter()
            .find(|s| offset >= s.start && offset <= s.end)
            .or_else(|| statements.iter().rev().find(|s| s.end <= offset))
            .or_else(|| statements.first())
            .cloned();
        assert_eq!(statement_at(sql, offset), expected_stmt, "offset={offset}");
        assert_eq!(
            statement_range_at(sql, offset),
            expected_stmt.as_ref().map(|s| (s.start, s.end)),
            "offset={offset}"
        );
        assert_eq!(
            range_at(&statement_ranges(sql), offset),
            statement_range_at(sql, offset),
            "offset={offset}"
        );
        assert_eq!(
            next_statement_start(sql, offset),
            statements
                .iter()
                .find(|s| s.start > offset)
                .map(|s| s.start),
            "next offset={offset}"
        );
        assert_eq!(
            prev_statement_start(sql, offset),
            statements
                .iter()
                .rfind(|s| s.start < offset)
                .map(|s| s.start),
            "prev offset={offset}"
        );
    }

    assert_eq!(
        statement_range_at(sql, usize::MAX),
        statements.last().map(|s| (s.start, s.end))
    );

    for empty in ["", "   \n\t ", "-- only comment\n", "/* block */ ; ; "] {
        assert_eq!(statement_range_at(empty, 0), None, "{empty:?}");
        assert_eq!(range_at(&statement_ranges(empty), 0), None, "{empty:?}");
        assert_eq!(statement_at(empty, 0), None, "{empty:?}");
        assert_eq!(next_statement_start(empty, 0), None, "{empty:?}");
        assert_eq!(prev_statement_start(empty, 0), None, "{empty:?}");
    }
}

#[test]
fn qa_is_effectively_empty_and_span_lookup_match_reference_on_adversarial_inputs() {
    for sample in [
        "",
        "   \t\r\n  ",
        "\u{00A0}-- comment\n/* c */",
        "/* outer /* inner */ still outer */",
        "/* unclosed comment with SELECT 1",
        "-- cr comment\r-- second\r\n/* third */",
        "-- cr comment\rSELECT 1",
        "/",
        "-",
        "/* c */ 'x'",
        "/* /* nested */ */ -- line\nSELECT 'ok'",
    ] {
        let reference = strip_comments(sample).trim().is_empty();
        assert_eq!(
            is_effectively_empty_str(sample),
            reference,
            "sample={sample:?}"
        );
    }

    for sql in [
        "/* lead */ CREATE FUNCTION f() RETURNS int LANGUAGE sql BEGIN ATOMIC CASE WHEN true THEN RETURN 1; END; END; SELECT 'é';",
        "CREATE RULE r AS ON INSERT TO t DO (SELECT 'a;b'; INSERT INTO log VALUES (1)); SELECT 2",
        "SELECT $tag$body; with 'quotes' and /* comment */$tag$; -- unclosed tail\n/* open",
        "SELECT 'unterminated string; still inside",
        "-- only comment\r/* nested /* c */ */ ; ;",
    ] {
        let statements = split(sql);
        for offset in (0..=sql.len()).chain([usize::MAX]) {
            let expected = statements
                .iter()
                .find(|s| offset >= s.start && offset <= s.end)
                .or_else(|| statements.iter().rev().find(|s| s.end <= offset))
                .or_else(|| statements.first())
                .cloned();
            assert_eq!(
                statement_at(sql, offset),
                expected,
                "sql={sql:?} offset={offset}"
            );
            assert_eq!(
                statement_range_at(sql, offset),
                expected.as_ref().map(|s| (s.start, s.end)),
                "sql={sql:?} offset={offset}"
            );
            assert_eq!(
                range_at(&statement_ranges(sql), offset),
                statement_range_at(sql, offset),
                "sql={sql:?} offset={offset}"
            );
            assert_eq!(
                next_statement_start(sql, offset),
                statements
                    .iter()
                    .find(|s| s.start > offset)
                    .map(|s| s.start),
                "next sql={sql:?} offset={offset}"
            );
            assert_eq!(
                prev_statement_start(sql, offset),
                statements
                    .iter()
                    .rfind(|s| s.start < offset)
                    .map(|s| s.start),
                "prev sql={sql:?} offset={offset}"
            );
        }
    }
}
