//! QA contract: a column of intervals has one order, that of PostgreSQL, whatever
//! `IntervalStyle` it is written in, also with a filter, also after a refresh that brings the
//! same rows in another style, and for the smallest and the largest value of `analytics`.
//!
//! The values come from the server that `IGNATIUS_TEST_PG_URI` names, and so does the order
//! that they are compared with. Without it the tests skip.

#![allow(clippy::print_stderr)]

use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, Environment, resolve};
use ignatius::postgres::session::{SessionInfo, connect};
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::value::Cell;
use ignatius::ui::Keymap;
use std::process::{Command, Stdio};
use std::time::Duration;

const STYLES: [&str; 4] = ["postgres", "postgres_verbose", "sql_standard", "iso_8601"];

fn server() -> Option<String> {
    let uri = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty());
    if uri.is_none() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
    }
    uri
}

/// The rows of a query whose first column says which value it is and whose second is the
/// interval, in one style.
fn answers(uri: &str, statements: &[String]) -> Vec<ResultSet> {
    let target = resolve(
        Some(uri),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &Config::default().connection,
    )
    .expect("the fixture's address resolves");
    tokio::runtime::Runtime::new()
        .expect("a runtime")
        .block_on(async {
            let session = connect(&target, Duration::ZERO).await.expect("a session");
            let done = session
                .execute(&statements.join(";\n"), 20_000, JobId(1))
                .await;
            assert_eq!(done.status, ExecutionStatus::Succeeded, "{:?}", done.error);
            done.statements
                .into_iter()
                .filter_map(|statement| statement.result_set)
                .collect()
        })
}

fn workbench() -> Model {
    let mut model = Model::new(20_000);
    model.keymap_snapshot = Keymap::new().snapshot();
    model.size = (120, 40);
    let info = SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "18.7".into(),
        backend_pid: "42".into(),
        search_path: "public".into(),
        read_only: false,
        tls: TlsState::Disabled,
        environment: Environment::Local,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    };
    update(&mut model, Message::Connected(Box::new(info)));
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT n, v, t FROM spans");
    model
}

/// Sends what is typed or refreshed, and answers it with these rows.
fn answer(model: &mut Model, action: Action, set: ResultSet) {
    update(model, Message::Action(action));
    let job = model.phase.job().expect("a statement was sent");
    let execution = Execution {
        notice_report: NoticeReport::default(),
        job,
        statements: vec![StatementResult {
            rows_affected: None,
            result_set: Some(set),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    };
    update(model, Message::ExecutionFinished(Box::new(execution)));
    model.focus = Focus::Results;
}

/// The numbers of the rows on screen, from the top.
fn shown(model: &Model) -> Vec<String> {
    let set = model.last_execution.as_ref().expect("a result").statements[0]
        .result_set
        .as_ref()
        .expect("rows");
    model
        .displayed_rows()
        .iter()
        .map(|row| text(&set.rows[*row][0]))
        .collect()
}

fn text(cell: &Cell) -> String {
    match cell {
        Cell::Text(text) => text.clone(),
        other => format!("{other:?}"),
    }
}

fn numbers(set: &ResultSet) -> Vec<String> {
    set.rows.iter().map(|row| text(&row[0])).collect()
}

#[test]
fn a_column_sorts_and_filters_alike_after_a_refresh_in_another_style() {
    let Some(uri) = server() else { return };
    // Every size and sign of the three parts, and fractions down to one microsecond. No two
    // values are equal, so there is only one right order.
    let spans = "SELECT DISTINCT ON (v) n, v, CASE WHEN n % 3 = 0 THEN 'yes' ELSE 'no' END AS t \
         FROM (SELECT n, make_interval(\
             months => (hashint4(n) % (10 ^ (1 + abs(hashint4(n + 7)) % 8))::int), \
             days => (hashint4(n + 1000000) % (10 ^ (1 + abs(hashint4(n + 9)) % 7))::int)) \
             + (hashint8(n + 2000000) % (10 ^ (1 + abs(hashint4(n + 11)) % 9))::int) \
               * (CASE n % 3 WHEN 0 THEN interval '1 us' WHEN 1 THEN interval '1 ms' \
                  ELSE interval '1 s' END) AS v \
             FROM generate_series(1, 4000) AS n) AS made ORDER BY v, n";
    let mut statements = Vec::new();
    for style in STYLES {
        statements.push(format!("SET intervalstyle = {style}"));
        statements.push(format!("SELECT n, v, t FROM ({spans}) AS s ORDER BY n"));
    }
    statements.push(format!("SELECT n FROM ({spans}) AS s ORDER BY v"));
    statements.push(format!(
        "SELECT n FROM ({spans}) AS s WHERE t = 'yes' ORDER BY v"
    ));
    let sets = answers(&uri, &statements);
    let [by_style @ .., all, some] = &sets[..] else {
        panic!("{} results", sets.len())
    };
    assert_eq!(by_style.len(), STYLES.len());
    let (all, some) = (numbers(all), numbers(some));
    assert!(all.len() > 3500 && some.len() > 1000, "{}", all.len());
    let backwards = |rows: &[String]| rows.iter().rev().cloned().collect::<Vec<_>>();

    let mut model = workbench();
    answer(&mut model, Action::RunBuffer, by_style[0].clone());
    for (style, set) in STYLES
        .iter()
        .zip(by_style)
        .chain(STYLES.iter().zip(by_style))
    {
        answer(&mut model, Action::RefreshResult, set.clone());
        assert_eq!(
            shown(&model),
            numbers(set),
            "{style}, as the server sent it"
        );
        model.selected_column = 1;
        update(&mut model, Message::Action(Action::SortResultColumn));
        let order = shown(&model);
        let wrong = order
            .iter()
            .zip(&all)
            .position(|(ours, theirs)| ours != theirs);
        assert_eq!(wrong, None, "{style}: the order differs from the server's");
        assert_eq!(order.len(), all.len(), "{style}");

        update(&mut model, Message::Action(Action::StartFilter));
        update(&mut model, Message::Pasted("yes".into()));
        update(&mut model, Message::Action(Action::Activate));
        assert_eq!(shown(&model), some, "{style}, filtered");

        update(&mut model, Message::Action(Action::SortResultColumn));
        assert_eq!(
            shown(&model),
            backwards(&some),
            "{style}, filtered, backwards"
        );
        update(&mut model, Message::Action(Action::ClearResultFilter));
        assert_eq!(shown(&model), backwards(&all), "{style}, backwards");
    }
}

#[test]
fn analytics_names_the_smallest_and_the_largest_interval_in_every_style() {
    let Some(uri) = server() else { return };
    for (style, smallest, largest) in [
        (
            "postgres",
            "-1 years -2 mons -40 days -25:00:00",
            "1 year 1 mon 100 days 100:00:00",
        ),
        (
            "postgres_verbose",
            "@ 1 year 2 mons 40 days 25 hours ago",
            "@ 1 year 1 mon 100 days 100 hours",
        ),
        ("sql_standard", "-1-2 -40 -25:00:00", "+1-1 +100 +100:00:00"),
        ("iso_8601", "P-1Y-2M-40DT-25H", "P1Y1M100DT100H"),
    ] {
        let sql = format!(
            "WITH style AS MATERIALIZED (SELECT set_config('intervalstyle', '{style}', false) AS name) \
             SELECT make_interval(months => m, days => d, hours => h) AS v \
             FROM style, unnest('{{-14,-1,0,2,13}}'::int[]) AS m, \
             unnest('{{-40,-1,0,9,100}}'::int[]) AS d, unnest('{{-25,-1,0,3,100}}'::int[]) AS h \
             WHERE style.name IS NOT NULL"
        );
        let root = tempfile::tempdir().expect("private directories");
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", root.path())
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .args(["analytics", &uri, "--format", "json", "-c", &sql])
            .stdin(Stdio::null())
            .output()
            .expect("run ignatius");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{style}: {said}");
        let report: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("a JSON report");
        let column = &report["columns"][0];
        assert_eq!(column["total_rows"], 125, "{column}");
        assert_eq!(column["min_value"], smallest, "{style}");
        assert_eq!(column["max_value"], largest, "{style}");
    }
}
