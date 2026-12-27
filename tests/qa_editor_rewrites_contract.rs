//! Separate QA pass on the editor's rewrites, from the side of the person who
//! presses the key: what was typed, what the buffer holds afterwards, and what
//! the server then does with it. Tests that need a server skip out loud when
//! the synthetic fixture is not there.

#![allow(clippy::print_stderr)]

use ignatius::query::statement_ops::{self as ops, StatementEdit, StatementOpError};
use ignatius::query::{format_sql, split};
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

/// Statements where a comment, a line break or a space decides the meaning.
const AWKWARD: &[&str] = &[
    "SELECT 'a'\r\n'b' AS x, 'c\\d'",
    "SELECT 'a' -- it's\r\n  'b;' AS x",
    "SELECT E'a'\r\n'\\'; b' AS x",
    "SELECT 'a'/* c */ AS x",
    "SELECT U&'d!0061t' UESCAPE '!' AS U&\"d!0061t\" UESCAPE '!'",
    "SELECT U&\"d\\0061t\" FROM (SELECT 1 AS dat) AS U&\"t\"",
    "SELECT $é$ -- ;\r\n $é$ AS é, $q$/*$q$ AS \"--\"",
    "SELECT 2*-3, 2 *-/* c */3, 5 != - 1, -.5e-1, 0x1F, 1_000",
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
    for sql in AWKWARD {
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
    for sql in AWKWARD {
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
