//! `standard_conforming_strings = off` against a live server.
//!
//! With the setting off, a backslash in a plain `'...'` literal escapes the next
//! character, so SQL that reads as harmless with it on can run something else.
//! Every object here is temporary and every value synthetic. Missing fixture
//! access is an explicit skip.

#![allow(clippy::print_stderr)]

use ignatius::bench::BenchConfig;
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::crud::{BatchCrudPlan, BrowseRequest, KeysetCursor, RowMutation};
use ignatius::diagnostics::DiagnosticKind;
use ignatius::postgres::{Session, StreamEvent, StreamStop, session};
use ignatius::query::copy_sql;
use ignatius::query::identifiers::{quote_identifier, quote_literal};
use ignatius::query::result::JobId;
use ignatius::query::value::Cell;
use ignatius::query::{Impact, classify_all, classify_sql, split};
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
            Duration::from_secs(30),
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
        .map(|set| set.rows.to_vec())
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
        sort: None,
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

/// Runs a delete with the setting off and hides it from the standard reading.
const HIDDEN_DELETE: &str = r"SELECT '\''; DELETE FROM scs_t; --'";

/// A temporary table with one row, whose count says whether a delete ran.
async fn canary(session: &Session) {
    run(session, "DROP TABLE IF EXISTS pg_temp.scs_t").await;
    run(session, "CREATE TEMP TABLE scs_t(id int)").await;
    run(session, "INSERT INTO scs_t VALUES (1)").await;
}

async fn remaining(session: &Session) -> String {
    value(session, "SELECT count(*) FROM scs_t").await
}

#[tokio::test]
async fn the_server_runs_what_the_legacy_reading_says_it_will() {
    let Some(session) = fixture().await else {
        return;
    };
    // An off session, then a buffer that turns the setting off for itself.
    canary(&session).await;
    set_strings(&session, "off").await;
    run(&session, HIDDEN_DELETE).await;
    assert_eq!(remaining(&session).await, "0");
    assert_eq!(classify_sql(HIDDEN_DELETE), Impact::Destructive);

    canary(&session).await;
    set_strings(&session, "on").await;
    let buffer = format!("SET standard_conforming_strings = off; {HIDDEN_DELETE}");
    run(&session, &buffer).await;
    assert_eq!(remaining(&session).await, "0");
    assert_eq!(classify_sql(&buffer), Impact::Destructive);

    // One message: only the reading of the whole buffer finds the delete.
    canary(&session).await;
    set_strings(&session, "off").await;
    let across = r"SELECT 'x\'; SELECT '; DELETE FROM scs_t; --'";
    let delivered = session.stream(across, &mut |_| Ok(())).await;
    assert!(matches!(delivered, Ok(1)), "{delivered:?}");
    assert_eq!(remaining(&session).await, "0");
    assert_eq!(classify_all(&split(across)), Impact::Read);
    assert_eq!(classify_sql(across), Impact::Destructive);

    // A bit or hex string takes no escapes, so this lexes to the end on the
    // server. COMMIT keeps the delete when the last statement then fails.
    for tail in [r"SELECT X'\'", r"SELECT B'\'"] {
        canary(&session).await;
        let sql = format!(r"SELECT '\''; DELETE FROM scs_t; COMMIT; {tail}");
        let _ = session.stream(&sql, &mut |_| Ok(())).await;
        assert_eq!(remaining(&session).await, "0", "{sql}");
        assert_eq!(classify_sql(&sql), Impact::Destructive, "{sql}");
    }

    // A legacy reading left open runs nothing at all, so it can hide nothing.
    let mut events = 0;
    let refused = session
        .stream(
            r"SELECT 1 AS first_ran; SELECT 'C:\temp\' AS p",
            &mut |_: StreamEvent| {
                events += 1;
                Ok(())
            },
        )
        .await;
    assert!(matches!(refused, Err(StreamStop::Server(_))), "{refused:?}");
    assert_eq!(events, 0);
    set_strings(&session, "on").await;
}

#[tokio::test]
async fn wrappers_refuse_a_hidden_second_statement_before_sending() {
    let Some(session) = fixture().await else {
        return;
    };
    canary(&session).await;
    set_strings(&session, "off").await;

    let plan = session
        .explain_extended(HIDDEN_DELETE, false, "scs")
        .await
        .expect_err("plan refused");
    assert_eq!(plan.kind, DiagnosticKind::Usage, "{plan:?}");
    let bench = session
        .run_benchmark(HIDDEN_DELETE, &BenchConfig::default(), "scs")
        .await
        .expect_err("benchmark refused");
    assert_eq!(bench.kind, DiagnosticKind::Usage, "{bench:?}");
    assert_eq!(remaining(&session).await, "1");
    set_strings(&session, "on").await;
}

#[tokio::test]
async fn ordinary_backslash_strings_still_run_and_still_read_as_reads() {
    let Some(session) = fixture().await else {
        return;
    };
    set_strings(&session, "on").await;
    for sql in [
        r"SELECT 'C:\temp\' AS p",
        r"SELECT 'a1' ~ '\d+'",
        r"SELECT 'x' LIKE '50\%' ESCAPE '\'",
    ] {
        run(&session, sql).await;
        assert_eq!(classify_sql(sql), Impact::Read, "{sql}");
    }
}

#[tokio::test]
async fn a_filter_cannot_turn_a_stored_key_into_sql() {
    let Some(session) = fixture().await else {
        return;
    };
    run(&session, "CREATE TEMP TABLE scs_f(k text PRIMARY KEY)").await;
    run(
        &session,
        "INSERT INTO scs_f VALUES ('a'), ('); DELETE FROM scs_f; --'), ('z')",
    )
    .await;
    let columns = vec!["k".to_owned()];
    let mut request = BrowseRequest::new("pg_temp", "scs_f");
    request.columns = columns.clone();
    request.pk_columns = columns.clone();
    request.filter_predicate = Some(r"k <> 'C:\'".to_owned());
    request.cursor = Some(KeysetCursor {
        pk_columns: columns,
        pk_values: vec![Some("); DELETE FROM scs_f; --".to_owned())],
        sort: None,
    });

    set_strings(&session, "off").await;
    let refused = session.browse_table_page(&request).await;
    assert_eq!(value(&session, "SELECT count(*) FROM scs_f").await, "3");
    assert_eq!(
        refused.expect_err("refused").kind,
        DiagnosticKind::Usage,
        "refused by the client, not by the server"
    );
    set_strings(&session, "on").await;
}

#[tokio::test]
async fn built_statements_change_only_their_own_rows_under_either_setting() {
    let Some(session) = fixture().await else {
        return;
    };
    let columns = vec!["id".to_owned(), "v".to_owned()];
    run(
        &session,
        "CREATE TEMP TABLE scs_u(id text PRIMARY KEY, v text)",
    )
    .await;

    for setting in ["on", "off"] {
        set_strings(&session, setting).await;
        run(&session, "TRUNCATE scs_u").await;
        let rows: Vec<[Cell; 2]> = CORPUS
            .iter()
            .map(|raw| [Cell::Text((*raw).to_owned()), Cell::Text((*raw).to_owned())])
            .collect();
        let borrowed: Vec<&[Cell]> = rows.iter().map(<[Cell; 2]>::as_slice).collect();
        let (upsert, _, _) = copy_sql::build_table_upsert_sql(
            Some((None, "scs_u")),
            &columns,
            &borrowed,
            0,
            CORPUS.len(),
        )
        .expect("upsert");
        run(&session, &upsert).await;
        for raw in CORPUS {
            let found = format!(
                "SELECT count(*) FROM scs_u WHERE id = {0} AND v = {0}",
                quote_literal(raw)
            );
            assert_eq!(value(&session, &found).await, "1", "{setting}: {raw}");
        }

        // The reviewed delete removes the one row its key names.
        let reviewed = BatchCrudPlan {
            schema: "pg_temp".to_owned(),
            table: "scs_u".to_owned(),
            pk_columns: vec!["id".to_owned()],
            mutations: vec![RowMutation::Delete {
                pk_match: vec![("id".to_owned(), r"x\'; DELETE FROM scs_t; --".to_owned())],
            }],
            dry_run_rollback: false,
        }
        .build_reviewed_sql()
        .expect("reviewed SQL");
        run(&session, &reviewed).await;
        assert_eq!(
            value(&session, "SELECT count(*) FROM scs_u").await,
            (CORPUS.len() - 1).to_string(),
            "{setting}"
        );
    }
    set_strings(&session, "on").await;
}

/// Names are stored data or come from a file header, so a `"` in one must not
/// end the identifier around it.
#[tokio::test]
async fn hostile_names_stay_inside_their_identifiers() {
    let Some(session) = fixture().await else {
        return;
    };
    canary(&session).await;
    let channel = r#"x"; DELETE FROM scs_t; --"#;
    for sql in [
        ignatius::ops::build_notify_sql(channel, Some("p")),
        ignatius::ops::build_listen_sql(channel),
        ignatius::ops::build_unlisten_sql(channel),
    ] {
        session.execute(&sql, 10, JobId(901)).await;
        assert_eq!(remaining(&session).await, "1", "{sql}");
    }

    let columns = [r#"we"ird"#, r#"x") FROM STDIN; --"#];
    run(
        &session,
        &format!(
            "CREATE TEMP TABLE {} ({} text, {} text)",
            quote_identifier(r#"scs"n"#),
            quote_identifier(columns[0]),
            quote_identifier(columns[1]),
        ),
    )
    .await;
    let imported = session
        .execute_import(
            &ImportOptions {
                schema: "pg_temp".to_owned(),
                table: r#"scs"n"#.to_owned(),
                columns: columns.map(str::to_owned).to_vec(),
                has_header: false,
                ..ImportOptions::default()
            },
            b"a,b\n",
        )
        .await
        .expect("the names are identifiers, not SQL");
    assert_eq!(imported.rows_imported, 1);
}
