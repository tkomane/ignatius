//! Separate QA pass on the editor's rewrites, from the side of the person who
//! presses the key: what was typed, what the buffer holds afterwards, and what
//! the server then does with it. Tests that need a server skip out loud when
//! the synthetic fixture is not there.

#![allow(clippy::print_stderr)]

use ignatius::lint::lint_source;
use ignatius::query::completion::context;
use ignatius::query::statement_ops::{self as ops, StatementEdit, StatementOpError};
use ignatius::query::{format_sql, split, tokens};
use std::time::{Duration, Instant};
use tokio_postgres::{Client, NoTls, SimpleQueryMessage};

type Rewrite = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;

const LAYOUT: &[(&str, Rewrite)] = &[
    ("format", ops::format_statement_at),
    ("minify", ops::minify_statement_at),
    ("strip comments", ops::strip_statement_comments_at),
    ("uppercase", ops::uppercase_statement_keywords_at),
    ("lowercase", ops::lowercase_statement_keywords_at),
];

fn applied(sql: &str, edit: &StatementEdit) -> String {
    let mut after = sql.to_owned();
    after.replace_range(edit.range.clone(), &edit.replacement);
    after
}

/// Unary operators typed apart, and what formatting must not write instead.
const APART: &[(&str, &str)] = &[
    ("SELECT - -1 AS n", "--"),
    ("SELECT (- -1) AS n", "--"),
    ("SELECT 1 AS a, - -2 AS b", "--"),
    ("SELECT 1 AS a WHERE - -0 = 0", "--"),
    ("SELECT - - - 1", "--"),
    ("SELECT - ~1", "-~"),
    ("SELECT + @ -1", "+@"),
    ("SELECT\r\n- -1 AS n", "--"),
];

#[test]
fn formatting_never_joins_two_operators_into_a_comment_or_another_operator() {
    for (sql, joined) in APART {
        let whole = format_sql(sql, 0).expect("formats").text;
        assert!(!whole.contains(joined), "{sql:?} became {whole:?}");
        let one = applied(sql, &ops::format_statement_at(sql, 0).expect("formats"));
        assert!(!one.contains(joined), "{sql:?} became {one:?}");
    }
    // Operators that were typed together, or need no space, stay as they were.
    assert_eq!(
        format_sql("SELECT -1, 2 - -3", 0).expect("formats").text,
        "SELECT -1,\n  2 - -3"
    );
    assert_eq!(
        format_sql("SELECT +-1", 0).expect("formats").text,
        "SELECT +-1"
    );
}

#[test]
fn formatting_a_windows_buffer_never_leaves_the_caret_inside_a_line_break() {
    for sql in [
        "select  a ,\r\n\r\n   é from   t",
        "select 1 -- é\r\n, 'é' from t\r\n",
        "select a, b from t where x = 1 and y = 2\r\n",
    ] {
        for cursor in (0..=sql.len()).filter(|&at| sql.is_char_boundary(at)) {
            let edit = ops::format_statement_at(sql, cursor).expect("formats");
            let after = applied(sql, &edit);
            let at = edit.cursor;
            assert!(after.is_char_boundary(at), "{sql:?} at {cursor}: {after:?}");
            assert!(
                !(after[..at].ends_with('\r') && after[at..].starts_with('\n')),
                "{sql:?} at {cursor}: caret {at} splits a line break of {after:?}"
            );
        }
    }
}

/// Adding or taking out a word moves everything after it, the caret included.
#[test]
fn no_rewrite_leaves_the_caret_inside_a_character_or_a_line_break() {
    const TOGGLES: &[(&str, Rewrite)] = &[
        ("distinct", ops::toggle_statement_distinct_at),
        ("limit", ops::toggle_statement_limit_at),
        ("offset", ops::toggle_statement_offset_at),
        ("fetch first", ops::toggle_statement_fetch_first_at),
        ("returning", ops::toggle_statement_returning_at),
    ];
    let long = "é😀".repeat(12);
    let mut tried = 0;
    for sql in [
        format!("SELECT '{long}'"),
        format!("SELECT DISTINCT '{long}'"),
        format!("SELECT a,\r\n\r\n\r\n\r\n/* {long} */\r\nb FROM t"),
        format!("SELECT 1 LIMIT 100 /* {long} */"),
        format!("SELECT 1 OFFSET 100 /* {long} */"),
        format!("SELECT 1 FETCH FIRST 100 ROWS ONLY /* {long} */"),
        format!("DELETE FROM t RETURNING * /* {long} */"),
        format!("SELECT /* {long} */\r\n\r\n   1,\r\n   '{long}'"),
    ] {
        let splits = |text: &str, at: usize| {
            !text.is_char_boundary(at)
                || (text[..at].ends_with('\r') && text[at..].starts_with('\n'))
        };
        for cursor in (0..=sql.len()).filter(|&at| !splits(&sql, at)) {
            for (name, rewrite) in LAYOUT.iter().chain(TOGGLES) {
                let Ok(edit) = rewrite(&sql, cursor) else {
                    continue;
                };
                tried += 1;
                let after = applied(&sql, &edit);
                let at = edit.cursor;
                assert!(
                    !splits(&after, at),
                    "{name}, {cursor}: caret {at} splits a character or a line break of {after:?}"
                );
            }
        }
    }
    assert!(tried > 1_000, "only {tried} rewrites");
}

/// The editor colours the buffer for every frame, so a long run of one
/// character may not cost the square of its length.
#[test]
fn a_long_run_of_one_piece_is_read_in_linear_time() {
    for unit in [
        "+", "-+", "=+-", "'a'\n", "$a", ":a", "1e", "/**/", "é", "(", "\r\n",
    ] {
        let sql = format!("SELECT ({}", unit.repeat(40_000 / unit.len()));
        let start = Instant::now();
        let _ = tokens(&sql);
        let _ = ops::minify_statement_at(&sql, 0);
        let _ = ops::toggle_statement_explain_at(&format!("EXPLAIN {}", &sql[7..]), 0);
        // Linear work takes milliseconds here, quadratic work half a minute.
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{unit:?} took {:?}",
            start.elapsed()
        );
    }
    // The signs are still one piece each, up to a comment.
    let runs = [
        ("SELECT 1 +-+- 2", "SELECT 1 + -+-2"),
        ("SELECT 1 +-+--c\n2", "SELECT 1 + -+ --c\n2"),
    ];
    for (sql, expected) in runs {
        assert_eq!(format_sql(sql, 0).expect("formats").text, expected);
    }
}

#[test]
fn the_bound_of_a_slice_still_completes_as_a_name() {
    let sql = "SELECT a[1:col] FROM t";
    let at = sql.find("col").expect("present") + 2;
    let found = context(sql, at);
    assert_eq!(found.prefix, "co");
    assert_eq!(&sql[found.replacement], "col");
}

#[test]
fn a_leading_wildcard_is_reported_whatever_prefix_the_string_has() {
    for pattern in ["'%x'", "E'%x'", "N'%x'", "n'%x'", "U&'%x'"] {
        let report = lint_source(None, &format!("SELECT a FROM t WHERE a LIKE {pattern}"));
        assert!(
            format!("{report:?}").contains("leading-wildcard-like"),
            "{pattern}: {report:?}"
        );
    }
    let plain = lint_source(None, "SELECT a FROM t WHERE a LIKE N'x%'");
    assert!(!format!("{plain:?}").contains("leading-wildcard-like"));
}

/// PostgreSQL 14 reads each as a number and an alias, 16 and later as one number.
/// PostgreSQL 15 refuses both.
const NUMBERS: &str = "SELECT 0x1F, 1_000";

/// Statements where a comment, a line break or a space decides the meaning.
const AWKWARD: &[&str] = &[
    "SELECT 'a'\r\n'b' AS x, 'c\\d'",
    "SELECT 'a' -- it's\r\n  'b;' AS x",
    "SELECT E'a'\r\n'\\'; b' AS x",
    "SELECT 'a'/* c */ AS x",
    "SELECT U&'d!0061t' UESCAPE '!' AS U&\"d!0061t\" UESCAPE '!'",
    "SELECT U&\"d\\0061t\" FROM (SELECT 1 AS dat) AS U&\"t\"",
    "SELECT $é$ -- ;\r\n $é$ AS é, $q$/*$q$ AS \"--\"",
    "SELECT 2*-3, 2 *-/* c */3, 5 != - 1, -.5e-1",
    NUMBERS,
    "SELECT - -1 AS n, - ~1 AS m, + @ -1 AS p",
    "SELECT 1--c\r\n, 2/*c*/AS\"b\"",
    "SELECT (ARRAY[1,2,3])[1:2] AS a, (ARRAY[1,2])[ 1 ] AS b",
    "SELECT '{\"a\":{\"b\":1}}'::jsonb #>> '{a,b}' AS v, '{\"a\":1}'::jsonb->>'a' AS w",
    "SELECT 1 AS é, 'ü\u{a0}' AS \"ü\"",
    "SELECT point '(1,1)' <-> point '(2,2)' AS d, @-@ lseg '[(0,0),(1,1)]' AS l",
    "SELECT x FROM (VALUES (1),(2)) AS v(x) WHERE - -x = 1 AND x BETWEEN - -1 AND 2",
    "SELECT /* a /* nested */ ; */ 1 AS x -- ; ' \"\r\n",
];

async fn server() -> Option<Client> {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty() && !uri.contains("sslmode=verify"))
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set to the plain fixture");
        return None;
    };
    let (client, connection) = tokio_postgres::connect(&uri, NoTls)
        .await
        .expect("synthetic fixture accepts a connection");
    tokio::spawn(connection);
    Some(client)
}

/// The awkward statements that the version of this server accepts.
async fn awkward(client: &Client) -> Vec<&'static str> {
    let version = answer(client, "SHOW server_version_num")
        .await
        .expect("a server names its version");
    let refuses_numbers = version.iter().any(|text| text.starts_with("Some(\"15"));
    let mut statements = AWKWARD.to_vec();
    statements.retain(|&sql| !(refuses_numbers && sql == NUMBERS));
    statements
}

async fn answer(client: &Client, sql: &str) -> Result<Vec<String>, String> {
    let messages = client
        .simple_query(sql)
        .await
        .map_err(|error| format!("{:?}", error.as_db_error().map(|e| e.message())))?;
    let mut answer = Vec::new();
    for message in messages {
        match message {
            SimpleQueryMessage::RowDescription(columns) => {
                answer.extend(columns.iter().map(|column| column.name().to_owned()));
            }
            SimpleQueryMessage::Row(row) => {
                answer.extend((0..row.len()).map(|i| format!("{:?}", row.get(i))));
            }
            SimpleQueryMessage::CommandComplete(rows) => answer.push(format!("rows {rows}")),
            _ => {}
        }
    }
    Ok(answer)
}

#[tokio::test]
async fn awkward_statements_answer_the_same_after_every_layout_rewrite() {
    let Some(client) = server().await else {
        return;
    };
    for sql in awkward(&client).await {
        let expected = answer(&client, sql)
            .await
            .unwrap_or_else(|error| panic!("{sql:?} must be valid: {error}"));
        let mut rewritten = vec![("format buffer", format_sql(sql, 0).expect("formats").text)];
        for (name, rewrite) in LAYOUT {
            if let Ok(edit) = rewrite(sql, 0) {
                rewritten.push((name, applied(sql, &edit)));
            }
        }
        for (name, after) in rewritten {
            assert_eq!(
                answer(&client, &after).await.as_ref(),
                Ok(&expected),
                "{name}: {sql:?} became {after:?}"
            );
        }
    }
}

#[tokio::test]
async fn wrapped_awkward_statements_are_still_accepted_and_keep_their_rows() {
    let Some(client) = server().await else {
        return;
    };
    for sql in awkward(&client).await {
        let rows = split(sql);
        assert_eq!(rows.len(), 1, "{sql:?}");
        let expected = client
            .simple_query(sql)
            .await
            .expect("valid as typed")
            .iter()
            .filter(|message| matches!(message, SimpleQueryMessage::Row(_)))
            .count();
        let count = ops::wrap_statement_in_count_at(sql, 0).expect("counts");
        let after = applied(sql, &count);
        let total = answer(&client, &after)
            .await
            .unwrap_or_else(|error| panic!("count of {sql:?} is {after:?}: {error}"));
        assert!(
            total.contains(&format!("{:?}", Some(expected.to_string().as_str()))),
            "{after:?} answered {total:?}, not {expected}"
        );
        for (name, rewrite) in [
            (
                "transaction",
                ops::wrap_statement_in_transaction_at as Rewrite,
            ),
            ("explain", ops::toggle_statement_explain_at),
        ] {
            let after = applied(sql, &rewrite(sql, 0).expect("wraps"));
            if let Err(error) = answer(&client, &after).await {
                panic!("{name}: {sql:?} became {after:?}: {error}");
            }
        }
    }
}

#[tokio::test]
async fn a_transaction_wrap_of_a_delete_full_of_traps_deletes_nothing_for_good() {
    let Some(client) = server().await else {
        return;
    };
    client
        .batch_execute("CREATE TEMP TABLE qa_keep (id int, note text); INSERT INTO qa_keep VALUES (1, 'a;b'), (2, 'c')")
        .await
        .expect("temporary table");
    for sql in [
        "DELETE FROM qa_keep -- ROLLBACK;\r\nWHERE note <> 'x'\r\n'; COMMIT;'",
        "DELETE FROM qa_keep /* ; COMMIT; */ WHERE note <> $$; COMMIT; $$",
        "DELETE FROM qa_keep WHERE note <> E'\\'; COMMIT; --' -- ' ; COMMIT",
    ] {
        let after = applied(
            sql,
            &ops::wrap_statement_in_transaction_at(sql, 0).expect("wraps"),
        );
        answer(&client, &after)
            .await
            .unwrap_or_else(|error| panic!("{after:?}: {error}"));
        let left = answer(&client, "SELECT count(*) FROM qa_keep").await;
        assert!(
            left.as_ref()
                .is_ok_and(|left| left.contains(&"Some(\"2\")".to_owned())),
            "{after:?} left {left:?}"
        );
    }
}

#[tokio::test]
async fn generated_operator_runs_answer_the_same_after_formatting() {
    let Some(client) = server().await else {
        return;
    };
    const UNARY: &[&str] = &["-", "+", "~", "@"];
    const BINARY: &[&str] = &["+", "-", "*", "=", "<", "%"];
    const GAP: &[&str] = &[" ", " ", "", "\r\n", "/* c */"];
    let mut state = std::env::var("IGNATIUS_FUZZ_SEED")
        .ok()
        .and_then(|seed| seed.parse::<u64>().ok())
        .unwrap_or(0);
    let mut pick = move |from: &[&'static str]| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        from[(state >> 33) as usize % from.len()]
    };
    let mut compared = 0;
    for _ in 0..3_000 {
        let mut sql = String::from("SELECT ");
        for part in 0..2 {
            if part > 0 {
                sql.push_str(pick(BINARY));
                sql.push_str(pick(GAP));
            }
            for _ in 0..pick(&["1", "2", "3"]).len() + usize::from(pick(&["", "x"]).is_empty()) {
                sql.push_str(pick(UNARY));
                sql.push_str(pick(GAP));
            }
            sql.push_str(pick(&["1", "7"]));
            sql.push_str(pick(GAP));
        }
        let Ok(expected) = answer(&client, &sql).await else {
            continue;
        };
        compared += 1;
        let after = format_sql(&sql, 0).expect("the server accepted it").text;
        assert_eq!(
            answer(&client, &after).await.as_ref(),
            Ok(&expected),
            "{sql:?} became {after:?}"
        );
    }
    assert!(compared > 300, "the server accepted only {compared}");
}

/// A colon that is not a parameter: what follows is one piece to the server.
#[tokio::test]
async fn formatting_keeps_what_follows_the_colon_of_an_array_slice_whole() {
    let slices = [
        (
            "né",
            "SELECT (ARRAY[1,2,3])[1:né] AS a FROM (SELECT 2 AS né) t",
        ),
        (
            "x$y",
            "SELECT (ARRAY[1,2,3])[1:x$y] AS a FROM (SELECT 2 AS x$y) t",
        ),
        ("e'2'", "SELECT (ARRAY[1,2,3])[1:e'2'::int] AS a"),
        ("N'2'", "SELECT (ARRAY[1,2,3])[1:N'2'::int] AS a"),
        ("E'\\062'", "SELECT (ARRAY[1,2,3])[1:E'\\062'::int] AS a"),
    ];
    for (piece, sql) in slices {
        let whole = format_sql(sql, 0).expect("formats").text;
        let one = applied(sql, &ops::format_statement_at(sql, 0).expect("formats"));
        for after in [whole, one] {
            assert!(after.contains(piece), "{sql:?} became {after:?}");
        }
    }
    let Some(client) = server().await else {
        return;
    };
    for (_, sql) in slices {
        let expected = answer(&client, sql).await.expect("valid as typed");
        let after = format_sql(sql, 0).expect("formats").text;
        assert_eq!(
            answer(&client, &after).await.as_ref(),
            Ok(&expected),
            "{sql:?} became {after:?}"
        );
    }
}

/// PostgreSQL 14 reads the letters after a number as its alias, up to and with
/// a dollar sign. Later versions refuse them, and must go on refusing them.
#[tokio::test]
async fn letters_run_onto_a_number_stay_with_it() {
    let statements = [("1a$b", "SELECT 1a$b"), (".5é$1", "SELECT .5é$1")];
    for (piece, sql) in statements {
        let after = format_sql(sql, 0).expect("formats").text;
        assert!(after.contains(piece), "{sql:?} became {after:?}");
    }
    let Some(client) = server().await else {
        return;
    };
    for (_, sql) in statements {
        let expected = answer(&client, sql).await.ok();
        let after = format_sql(sql, 0).expect("formats").text;
        assert_eq!(answer(&client, &after).await.ok(), expected, "{after:?}");
    }
}
