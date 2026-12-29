//! QA contract for a workbench whose background task stopped: what the person sees
//! is true on every screen that waited, and nothing they typed is lost. Also, that
//! every text action takes any text, because a panic there ends the client.

use ignatius::app::model::{ConnectionState, Model};
use ignatius::app::{Action, Message, update};
use ignatius::connection::Environment;
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;
use ignatius::query::result::TransactionState;
use ignatius::query::statement_ops::{self as ops, StatementEdit, StatementOpError};

fn connected() -> Model {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "app@localhost:5432/orders".into(),
            database: "orders".into(),
            user: "app".into(),
            server_version: "18.6".into(),
            backend_pid: "42".into(),
            search_path: "public".into(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Local,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );
    assert!(matches!(model.connection, ConnectionState::Connected(_)));
    model
}

fn stop(model: &mut Model) -> String {
    let effects = update(
        model,
        Message::WorkerStopped {
            place: "src/x.rs:1".to_owned(),
        },
    );
    assert!(
        effects.is_empty(),
        "nothing is sent, and nothing is retried"
    );
    model.error.clone().expect("the client says so").headline
}

/// The connection is closed, so a transaction that was open on it is gone. Not to
/// say so would leave the person to believe that it waits for a COMMIT.
#[test]
fn an_open_transaction_is_accounted_for() {
    for (state, told) in [
        (TransactionState::Open, true),
        (TransactionState::Failed, true),
        (TransactionState::Autocommit, false),
    ] {
        let mut model = connected();
        model.transaction = state;
        assert_eq!(stop(&mut model).contains("rolled back"), told, "{state:?}");
        assert!(matches!(model.connection, ConnectionState::Lost { .. }));
    }
    // With a statement under way, a COMMIT may have gone through.
    let mut model = connected();
    model.transaction = TransactionState::Open;
    model.editor.set_text("COMMIT");
    update(&mut model, Message::Action(Action::RunBuffer));
    assert!(model.phase.job().is_some());
    let headline = stop(&mut model);
    assert!(headline.contains("outcome"), "{headline}");
    assert!(!headline.contains("rolled back"), "{headline}");
}

/// A screen over the workbench hides the message, so it says the reason itself. It
/// stayed at "Loading" for good.
#[test]
fn a_screen_that_waits_says_why_no_answer_comes() {
    let mut model = connected();
    model.server_activity = Some(ignatius::app::model::ServerActivityState {
        loading: true,
        ..Default::default()
    });
    model.connection_pool = Some(ignatius::app::model::ConnectionPoolState {
        loading: true,
        ..Default::default()
    });
    let mut browser = ignatius::app::model::DataBrowserState::new("public", "orders");
    browser.loading = true;
    model.data_browser = Some(browser);
    model.definition = Some(ignatius::app::model::Definition {
        pending: Some(ignatius::app::tree::RequestId(1)),
        heading: "orders".into(),
        definition: None,
        error: None,
        scroll: 0,
        include_drop: false,
    });
    model.pending_dependencies = Some(ignatius::app::tree::RequestId(2));
    model.palette = Some(ignatius::app::palette::Palette::awaiting_dependencies());
    assert!(model.schema_diagram.is_none());
    let headline = stop(&mut model);
    let activity = model.server_activity.as_ref().expect("still open");
    assert!(!activity.loading);
    assert_eq!(activity.error.as_ref(), Some(&headline));
    let pool = model.connection_pool.as_ref().expect("still open");
    assert!(!pool.loading);
    assert_eq!(pool.status_message.as_ref(), Some(&headline));
    let browser = model.data_browser.as_ref().expect("still open");
    assert!(
        !browser.loading,
        "a quit asks nothing about a read that ended"
    );
    assert_eq!(browser.status_message.as_ref(), Some(&headline));
    let definition = model.definition.as_ref().expect("still open");
    assert_eq!(definition.pending, None);
    assert_eq!(definition.error.as_ref(), Some(&headline));
    assert!(
        model.palette.is_none(),
        "a list that never comes would hide the message"
    );
    assert!(model.schema_diagram.is_none());
}

#[test]
fn without_a_connection_nothing_is_called_lost() {
    let mut model = Model::new(100);
    let before = model.transaction;
    stop(&mut model);
    assert!(matches!(model.connection, ConnectionState::Disconnected));
    assert_eq!(model.transaction, before);
}

type TextAction = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;

const TEXT_ACTIONS: &[(&str, TextAction)] = &[
    ("format_statement_at", ops::format_statement_at),
    (
        "toggle_statement_comment_at",
        ops::toggle_statement_comment_at,
    ),
    ("wrap_statement_in_cte_at", ops::wrap_statement_in_cte_at),
    (
        "wrap_statement_in_count_at",
        ops::wrap_statement_in_count_at,
    ),
    (
        "wrap_statement_in_subquery_at",
        ops::wrap_statement_in_subquery_at,
    ),
    (
        "wrap_statement_in_temp_table_at",
        ops::wrap_statement_in_temp_table_at,
    ),
    (
        "wrap_statement_in_json_agg_at",
        ops::wrap_statement_in_json_agg_at,
    ),
    (
        "wrap_statement_in_exists_at",
        ops::wrap_statement_in_exists_at,
    ),
    (
        "wrap_statement_in_temp_view_at",
        ops::wrap_statement_in_temp_view_at,
    ),
    (
        "wrap_statement_in_materialized_cte_at",
        ops::wrap_statement_in_materialized_cte_at,
    ),
    (
        "wrap_statement_in_not_materialized_cte_at",
        ops::wrap_statement_in_not_materialized_cte_at,
    ),
    (
        "wrap_statement_in_row_number_at",
        ops::wrap_statement_in_row_number_at,
    ),
    (
        "wrap_statement_in_prepare_at",
        ops::wrap_statement_in_prepare_at,
    ),
    (
        "wrap_statement_in_not_exists_at",
        ops::wrap_statement_in_not_exists_at,
    ),
    (
        "wrap_statement_in_json_pretty_at",
        ops::wrap_statement_in_json_pretty_at,
    ),
    (
        "wrap_statement_in_explain_json_at",
        ops::wrap_statement_in_explain_json_at,
    ),
    (
        "wrap_statement_in_explain_analyze_buffers_at",
        ops::wrap_statement_in_explain_analyze_buffers_at,
    ),
    (
        "wrap_statement_in_row_json_at",
        ops::wrap_statement_in_row_json_at,
    ),
    (
        "wrap_statement_in_distinct_count_at",
        ops::wrap_statement_in_distinct_count_at,
    ),
    (
        "wrap_statement_in_explain_analyze_json_at",
        ops::wrap_statement_in_explain_analyze_json_at,
    ),
    (
        "wrap_statement_in_result_checksum_at",
        ops::wrap_statement_in_result_checksum_at,
    ),
    (
        "wrap_statement_in_declare_cursor_at",
        ops::wrap_statement_in_declare_cursor_at,
    ),
    (
        "wrap_statement_in_explain_verbose_settings_at",
        ops::wrap_statement_in_explain_verbose_settings_at,
    ),
    (
        "wrap_statement_in_duplicate_rows_at",
        ops::wrap_statement_in_duplicate_rows_at,
    ),
    (
        "wrap_statement_in_temp_table_drop_at",
        ops::wrap_statement_in_temp_table_drop_at,
    ),
    (
        "wrap_statement_in_explain_analyze_verbose_at",
        ops::wrap_statement_in_explain_analyze_verbose_at,
    ),
    (
        "wrap_statement_in_sample_rows_at",
        ops::wrap_statement_in_sample_rows_at,
    ),
    (
        "wrap_statement_in_distinct_rows_at",
        ops::wrap_statement_in_distinct_rows_at,
    ),
    (
        "wrap_statement_in_explain_costs_off_at",
        ops::wrap_statement_in_explain_costs_off_at,
    ),
    (
        "wrap_statement_in_explain_wal_at",
        ops::wrap_statement_in_explain_wal_at,
    ),
    (
        "wrap_statement_in_first_row_at",
        ops::wrap_statement_in_first_row_at,
    ),
    (
        "wrap_statement_in_explain_yaml_at",
        ops::wrap_statement_in_explain_yaml_at,
    ),
    (
        "wrap_statement_in_explain_no_timing_at",
        ops::wrap_statement_in_explain_no_timing_at,
    ),
    (
        "wrap_statement_in_explain_xml_at",
        ops::wrap_statement_in_explain_xml_at,
    ),
    (
        "wrap_statement_in_explain_summary_at",
        ops::wrap_statement_in_explain_summary_at,
    ),
    (
        "wrap_statement_in_explain_settings_at",
        ops::wrap_statement_in_explain_settings_at,
    ),
    (
        "wrap_statement_in_explain_verbose_at",
        ops::wrap_statement_in_explain_verbose_at,
    ),
    (
        "wrap_statement_in_explain_buffers_at",
        ops::wrap_statement_in_explain_buffers_at,
    ),
    (
        "wrap_statement_in_column_nulls_at",
        ops::wrap_statement_in_column_nulls_at,
    ),
    (
        "uppercase_statement_keywords_at",
        ops::uppercase_statement_keywords_at,
    ),
    (
        "lowercase_statement_keywords_at",
        ops::lowercase_statement_keywords_at,
    ),
    ("duplicate_statement_at", ops::duplicate_statement_at),
    ("toggle_statement_limit_at", ops::toggle_statement_limit_at),
    (
        "wrap_statement_in_transaction_at",
        ops::wrap_statement_in_transaction_at,
    ),
    (
        "strip_statement_comments_at",
        ops::strip_statement_comments_at,
    ),
    ("minify_statement_at", ops::minify_statement_at),
    (
        "toggle_statement_explain_at",
        ops::toggle_statement_explain_at,
    ),
    ("delete_statement_at", ops::delete_statement_at),
    (
        "toggle_statement_distinct_at",
        ops::toggle_statement_distinct_at,
    ),
    (
        "toggle_statement_returning_at",
        ops::toggle_statement_returning_at,
    ),
    (
        "wrap_statement_in_do_block_at",
        ops::wrap_statement_in_do_block_at,
    ),
    (
        "toggle_statement_for_update_at",
        ops::toggle_statement_for_update_at,
    ),
    (
        "toggle_statement_for_share_at",
        ops::toggle_statement_for_share_at,
    ),
    (
        "toggle_statement_for_no_key_update_at",
        ops::toggle_statement_for_no_key_update_at,
    ),
    (
        "toggle_statement_for_key_share_at",
        ops::toggle_statement_for_key_share_at,
    ),
    (
        "toggle_statement_on_conflict_do_nothing_at",
        ops::toggle_statement_on_conflict_do_nothing_at,
    ),
    (
        "toggle_statement_fetch_first_at",
        ops::toggle_statement_fetch_first_at,
    ),
    (
        "toggle_statement_offset_at",
        ops::toggle_statement_offset_at,
    ),
    (
        "toggle_statement_union_all_at",
        ops::toggle_statement_union_all_at,
    ),
    (
        "toggle_statement_intersect_all_at",
        ops::toggle_statement_intersect_all_at,
    ),
    (
        "toggle_statement_except_all_at",
        ops::toggle_statement_except_all_at,
    ),
    (
        "toggle_statement_nowait_at",
        ops::toggle_statement_nowait_at,
    ),
    (
        "toggle_statement_skip_locked_at",
        ops::toggle_statement_skip_locked_at,
    ),
    (
        "toggle_statement_concurrently_at",
        ops::toggle_statement_concurrently_at,
    ),
    (
        "toggle_statement_not_valid_at",
        ops::toggle_statement_not_valid_at,
    ),
    (
        "toggle_statement_if_exists_at",
        ops::toggle_statement_if_exists_at,
    ),
    (
        "toggle_statement_if_not_exists_at",
        ops::toggle_statement_if_not_exists_at,
    ),
];

/// Texts whose statements begin and end in characters longer than a byte, with
/// both line endings, a byte order mark, and no semicolon.
fn texts() -> Vec<String> {
    let mut texts = Vec::new();
    for word in [
        "caf\u{e9}",
        "\u{65e5}\u{672c}",
        "\u{1f600}",
        "e\u{301}",
        "\u{a0}",
    ] {
        for newline in ["\n", "\r\n"] {
            for (start, end) in [
                ("", ""),
                ("", ";"),
                ("\u{feff}", ""),
                ("SELECT 1;", newline),
                ("-- \u{e9}\n", "-- \u{e9}"),
                ("  \t", " /* \u{1f600} */"),
            ] {
                for sql in [
                    format!("SELECT *{newline}FROM {word}"),
                    word.to_owned(),
                    format!("SELECT '{word}'{newline}LIMIT 1 OFFSET 2"),
                    format!("SELECT \"{word}"),
                    format!("SELECT ${word}$ {word}"),
                    format!("INSERT INTO {word} VALUES ('{word}') RETURNING {word}"),
                    format!("DELETE FROM a WHERE b = {word}"),
                    format!("CREATE INDEX {word} ON {word} ({word})"),
                    format!("EXPLAIN SELECT DISTINCT {word} FOR UPDATE OF {word}"),
                ] {
                    texts.push(format!("{start}{sql}{end}"));
                }
            }
        }
    }
    texts
}

#[test]
fn every_text_action_takes_any_text_at_any_cursor() {
    for sql in texts() {
        for cursor in 0..=sql.len() + 1 {
            for (name, action) in TEXT_ACTIONS {
                let Ok(edit) = action(&sql, cursor) else {
                    continue;
                };
                let mut after = sql.clone();
                assert!(
                    sql.get(edit.range.clone()).is_some(),
                    "{name} cuts a character of {sql:?} at {cursor}"
                );
                after.replace_range(edit.range, &edit.replacement);
                // The editor's cursor never stands inside a character.
                assert!(
                    !sql.is_char_boundary(cursor.min(sql.len()))
                        || after.is_char_boundary(edit.cursor),
                    "{name} leaves the cursor inside a character of {after:?}"
                );
            }
        }
    }
}

#[test]
fn a_copied_statement_is_the_text_between_its_lines() {
    for sql in texts() {
        for cursor in 0..=sql.len() {
            let Ok(copied) = ops::extract_statement_for_copy(&sql, cursor) else {
                continue;
            };
            let text = copied.text.trim_end_matches(';').trim_end();
            assert!(sql.contains(text), "{text:?} is not in {sql:?}");
            assert_eq!(copied.bytes, copied.text.len());
            assert_eq!(copied.characters, copied.text.chars().count());
            let lines: Vec<&str> = sql.split('\n').collect();
            let shown = lines[copied.start_line - 1..copied.end_line].join("\n");
            assert!(shown.contains(text), "{shown:?} does not hold {text:?}");
        }
    }
}
