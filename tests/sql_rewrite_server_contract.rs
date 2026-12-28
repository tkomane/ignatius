//! A rewrite of the layout leaves the answer of the server as it was.
//!
//! Generated statements run as typed and as rewritten, against the synthetic
//! fixture. Only statements the server accepts as typed are compared, so the
//! test holds on every supported version. Missing fixture access is an explicit
//! skip.

#![allow(clippy::print_stderr)]

#[path = "support/sql_fuzz.rs"]
mod sql_fuzz;

use ignatius::query::{format_sql, split, statement_ops as ops};
use sql_fuzz::{Rewrite, Rng, applied, base_seed, statement};
use tokio_postgres::{NoTls, SimpleQueryMessage};

/// The rewrites that promise the same statement in another layout.
const SAME_ANSWER: &[(&str, Rewrite)] = &[
    ("format", ops::format_statement_at),
    ("minify", ops::minify_statement_at),
    ("strip comments", ops::strip_statement_comments_at),
    ("uppercase", ops::uppercase_statement_keywords_at),
    ("lowercase", ops::lowercase_statement_keywords_at),
];

/// Column names, values and row count, or `None` when the server refuses.
async fn answer(client: &tokio_postgres::Client, sql: &str) -> Option<Vec<String>> {
    let messages = client.simple_query(sql).await.ok()?;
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
    Some(answer)
}

#[tokio::test]
async fn a_layout_rewrite_does_not_change_the_answer() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty() && !uri.contains("sslmode=verify"))
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set to the plain fixture");
        return;
    };
    let (client, connection) = tokio_postgres::connect(&uri, NoTls)
        .await
        .expect("synthetic fixture accepts a connection");
    tokio::spawn(connection);

    let mut compared = 0;
    for seed in base_seed()..base_seed() + 6_000 {
        let mut rng = Rng(seed);
        // Operators between unlike values mostly make errors, so few have one.
        let operators = rng.below(8) == 0;
        let (sql, _) = statement(&mut rng, operators);
        let Some(expected) = answer(&client, &sql).await else {
            continue;
        };
        compared += 1;

        let statements = split(&sql);
        assert_eq!(statements.len(), 1, "seed {seed}: {sql:?}");
        assert_eq!(
            answer(&client, &statements[0].text).await.as_ref(),
            Some(&expected),
            "split, seed {seed}: {sql:?}"
        );
        let whole = format_sql(&sql, 0).expect("the server accepted it");
        let mut rewritten = vec![("format buffer", whole.text)];
        for (name, rewrite) in SAME_ANSWER {
            if let Ok(edit) = rewrite(&sql, 0) {
                rewritten.push((name, applied(&sql, &edit)));
            }
        }
        for (name, after) in rewritten {
            assert_eq!(
                answer(&client, &after).await.as_ref(),
                Some(&expected),
                "{name}, seed {seed}: {sql:?} became {after:?}"
            );
        }
    }
    assert!(compared > 500, "the server accepted only {compared}");
}
