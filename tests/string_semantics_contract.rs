//! `standard_conforming_strings = off` against a live server.
//!
//! With the setting off, a backslash in a plain `'...'` literal escapes the next
//! character, so SQL that reads as harmless with it on can run something else.
//! Every object here is temporary and every value synthetic. Missing fixture
//! access is an explicit skip.

#![allow(clippy::print_stderr)]

use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::crud::{BrowseRequest, KeysetCursor};
use ignatius::postgres::{Session, session};
use ignatius::query::copy_sql;
use ignatius::query::identifiers::quote_literal;
use ignatius::query::result::JobId;
use ignatius::query::value::Cell;
use ignatius::transfer::{ExportOptions, ImportOptions, TransferFormat};
use std::time::Duration;

/// Values that end, reopen or escape a plain literal under one setting or other.
const CORPUS: [&str; 11] = [
    "\\",
    r"a\",
    r"\'",
    r"\\'",
    "''",
    r"C:\temp\",
    r"\n",
    r"%_\",
    "é\\",
    r"x\'; DELETE FROM scs_t; --",
    "plain",
];

async fn fixture() -> Option<Session> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    let Some(uri) = uri else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    };
    let target = resolve(
        Some(&uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("synthetic fixture target resolves");
    Some(
        tokio::time::timeout(
            Duration::from_secs(5),
            session::connect(&target, Duration::ZERO),
        )
        .await
        .expect("fixture connection is bounded")
        .expect("disposable fixture connects"),
    )
}

/// Runs `sql` and returns the rows of its last statement, failing on any error.
async fn rows(session: &Session, sql: &str) -> Vec<Vec<Cell>> {
    let execution = session.execute(sql, 100, JobId(900)).await;
    assert!(execution.error.is_none(), "{sql}: {:?}", execution.error);
    execution
        .statements
        .last()
        .and_then(|statement| statement.result_set.as_ref())
        .map(|set| set.rows.clone())
        .unwrap_or_default()
}

async fn run(session: &Session, sql: &str) {
    rows(session, sql).await;
}

/// The single text value `sql` returns.
async fn value(session: &Session, sql: &str) -> String {
    let rows = rows(session, sql).await;
    rows[0][0].raw().expect("a non-null value").to_owned()
}

/// Fails rather than passes when a server will not turn the setting off.
async fn set_strings(session: &Session, setting: &str) {
    run(
        session,
        &format!("SET standard_conforming_strings = {setting}"),
    )
    .await;
    assert_eq!(
        value(session, "SHOW standard_conforming_strings").await,
        setting
    );
}

#[tokio::test]
async fn a_stored_key_cannot_run_sql_from_the_data_browser_with_the_setting_off() {
    let Some(session) = fixture().await else {
        return;
    };
    let hostile = r"x\'; DELETE FROM scs_k; --";
    run(&session, "CREATE TEMP TABLE scs_k(k text PRIMARY KEY)").await;
    run(
        &session,
        r"INSERT INTO scs_k VALUES ('a'), (E'x\\''; DELETE FROM scs_k; --'), ('z')",
    )
    .await;

    let columns = vec!["k".to_owned()];
    let mut request = BrowseRequest::new("pg_temp", "scs_k");
    request.columns = columns.clone();
    request.pk_columns = columns.clone();
    request.cursor = Some(KeysetCursor {
        pk_columns: columns,
        pk_values: vec![Some(hostile.to_owned())],
    });

    for setting in ["off", "on"] {
        set_strings(&session, setting).await;
        let page = session
            .browse_table_page(&request)
            .await
            .expect("the page after the hostile key");
        assert_eq!(
            value(&session, "SELECT count(*) FROM scs_k").await,
            "3",
            "{setting}: the stored key ran as SQL"
        );
        assert_eq!(
            page.result_set.rows,
            vec![vec![Cell::Text("z".to_owned())]],
            "{setting}"
        );
    }
}

#[tokio::test]
async fn built_literals_return_the_same_bytes_under_either_setting() {
    let Some(session) = fixture().await else {
        return;
    };
    run(&session, "CREATE TEMP TABLE scs_t(v text)").await;

    for setting in ["on", "off"] {
        set_strings(&session, setting).await;
        for raw in CORPUS {
            let cell = Cell::Text(raw.to_owned());
            run(&session, "TRUNCATE scs_t").await;
            run(
                &session,
                &format!("INSERT INTO scs_t VALUES ({})", quote_literal(raw)),
            )
            .await;
            assert_eq!(
                value(&session, "SELECT v FROM scs_t").await,
                raw,
                "{setting}: {raw}"
            );
            let literal = copy_sql::build_cell_sql_literal(&cell).expect("cell literal");
            assert_eq!(
                value(&session, &format!("SELECT {literal}")).await,
                raw,
                "{setting}: {raw}"
            );
            // The LIKE predicate matches its own value and nothing widened.
            let clause = copy_sql::build_cell_like_clause("v", &cell).expect("LIKE");
            assert_eq!(
                value(&session, &format!("SELECT count(*) FROM scs_t {clause}")).await,
                "1",
                "{setting}: {clause}"
            );
            assert_eq!(
                value(&session, "SELECT count(*) FROM scs_t").await,
                "1",
                "{setting}: {raw}"
            );
        }
    }
}

#[tokio::test]
async fn portable_literals_are_accepted_where_the_grammar_wants_a_string_constant() {
    let Some(session) = fixture().await else {
        return;
    };
    let raw = r"a\'b";
    run(&session, "CREATE TEMP TABLE scs_i(a text, b text)").await;

    for setting in ["on", "off"] {
        set_strings(&session, setting).await;

        run(&session, &ignatius::ops::build_notify_sql("scs", Some(raw))).await;

        let labels = [raw.to_owned()];
        run(&session, "DROP TYPE IF EXISTS pg_temp.scs_e").await;
        run(
            &session,
            &ignatius::ddl::format_enum_ddl("pg_temp", "scs_e", &labels),
        )
        .await;
        assert_eq!(
            value(&session, "SELECT enum_first(NULL::pg_temp.scs_e)::text").await,
            raw
        );

        run(&session, "BEGIN").await;
        run(
            &session,
            &format!(
                "CREATE EXTENSION IF NOT EXISTS plpgsql VERSION {}",
                quote_literal(raw)
            ),
        )
        .await;
        run(
            &session,
            &format!(
                "CREATE FOREIGN DATA WRAPPER scs_w OPTIONS (path {0}); \
                 CREATE SERVER scs_s TYPE {0} VERSION {0} FOREIGN DATA WRAPPER scs_w",
                quote_literal(raw)
            ),
        )
        .await;
        run(&session, "ROLLBACK").await;

        let out = session
            .execute_export(&ExportOptions {
                query: "SELECT NULL::text AS a, 'v' AS b".to_owned(),
                output_path: None,
                format: TransferFormat::Csv,
                delimiter: b',',
                has_header: false,
                null_string: r"\N".to_owned(),
                quote: b'"',
                escape: b'\\',
            })
            .await
            .expect("COPY TO accepts portable options");
        assert_eq!(out, b"\\N,v\n", "{setting}");

        run(&session, "TRUNCATE scs_i").await;
        session
            .execute_import(
                &ImportOptions {
                    schema: "pg_temp".to_owned(),
                    table: "scs_i".to_owned(),
                    has_header: false,
                    null_string: r"\N".to_owned(),
                    ..ImportOptions::default()
                },
                b"\\N,N\n",
            )
            .await
            .expect("COPY FROM accepts a portable NULL marker");
        assert_eq!(
            value(
                &session,
                "SELECT count(*) FROM scs_i WHERE a IS NULL AND b = 'N'"
            )
            .await,
            "1",
            "{setting}: the NULL marker changed meaning"
        );
    }
}
