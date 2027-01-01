use super::*;
use crate::query::statements::split;

fn impact(sql: &str) -> Impact {
    let statements = split(sql);
    assert_eq!(statements.len(), 1, "the fixture should be one statement");
    classify(&statements[0])
}

#[test]
fn reads_are_recognised_as_reads() {
    for sql in [
        "SELECT 1",
        "select * from orders",
        "  SELECT 1",
        "EXPLAIN SELECT 1",
        "SHOW search_path",
        "TABLE orders",
        "VALUES (1)",
    ] {
        assert_eq!(impact(sql), Impact::Read, "{sql}");
    }
}

#[test]
fn writes_are_recognised_as_writes() {
    for sql in [
        "INSERT INTO orders VALUES (1)",
        "update orders set total = 0",
        "MERGE INTO orders USING x ON true",
        "COPY orders FROM stdin",
    ] {
        assert_eq!(impact(sql), Impact::Write, "{sql}");
    }
}

#[test]
fn a_query_that_creates_a_table_is_not_a_read() {
    for sql in [
        "SELECT id INTO copy FROM orders",
        "select * into temp copy from orders",
        "WITH x AS (SELECT 1 AS id) SELECT id/**/INTO copy FROM x",
        "EXPLAIN ANALYZE SELECT id INTO copy FROM orders",
        "SELECT E'\\'' INTO copy",
    ] {
        assert_eq!(impact(sql), Impact::Structural, "{sql}");
    }
    for sql in [
        "SELECT 'moved into place'",
        "SELECT \"into\" FROM orders -- into",
        "SELECT $$into$$, $t$ into $t$, $1",
        "SELECT intoxicated, into_date FROM orders",
        "WITH x AS (SELECT 'go into') SELECT * FROM x",
        "EXPLAIN SELECT id INTO copy FROM orders",
    ] {
        assert_eq!(impact(sql), Impact::Read, "{sql}");
    }
}

#[test]
fn the_statements_people_regret_are_marked_destructive() {
    for sql in [
        "DROP TABLE orders",
        "drop schema public cascade",
        "TRUNCATE orders",
        "DELETE FROM orders",
        "DELETE FROM orders WHERE id = 1",
    ] {
        assert_eq!(impact(sql), Impact::Destructive, "{sql}");
        assert!(classify(&split(sql)[0]).needs_typed_confirmation());
    }
}

#[test]
fn structural_changes_are_their_own_class() {
    for sql in [
        "ALTER TABLE orders ADD COLUMN x int",
        "CREATE TABLE t (id int)",
        "GRANT SELECT ON orders TO app",
        "REVOKE SELECT ON orders FROM app",
    ] {
        assert_eq!(impact(sql), Impact::Structural, "{sql}");
        assert!(classify(&split(sql)[0]).needs_confirmation());
        assert!(
            !classify(&split(sql)[0]).needs_typed_confirmation(),
            "typing a word for every CREATE would train people to type it"
        );
    }
}

#[test]
fn a_write_hidden_in_a_common_table_expression_is_still_found() {
    assert_eq!(
        impact("WITH moved AS (DELETE FROM orders RETURNING *) SELECT * FROM moved"),
        Impact::Destructive
    );
    assert_eq!(
        impact("WITH x AS (INSERT INTO orders VALUES (1) RETURNING *) SELECT * FROM x"),
        Impact::Write
    );
    assert_eq!(
        impact("WITH x AS (SELECT 1) SELECT * FROM x"),
        Impact::Read,
        "a read-only CTE stays a read"
    );
}

#[test]
fn anything_unrecognised_is_treated_as_a_write() {
    // Assuming the safer reading of something we do not understand is the
    // entire point of this module.
    assert_eq!(impact("FROBNICATE THE DATABASE"), Impact::Write);
    assert_eq!(impact("DO $$ BEGIN PERFORM 1; END $$"), Impact::Write);
    assert_eq!(impact("CALL do_something()"), Impact::Write);
}

#[test]
fn comments_cannot_hide_what_a_statement_does() {
    // A comment in front of a destructive statement is the obvious way to
    // slip one past a classifier that stops at the first comment.
    assert_eq!(
        impact("-- a note about this\nDROP TABLE orders"),
        Impact::Destructive
    );
    assert_eq!(
        impact("/* a note */ DROP TABLE orders"),
        Impact::Destructive
    );
    assert_eq!(
        impact("/* multi\n   line */ TRUNCATE orders"),
        Impact::Destructive
    );
    assert_eq!(impact("/* a note */ SELECT 1"), Impact::Read);
    assert_eq!(
        impact("-- SELECT 1 is what this is not\nDELETE FROM orders"),
        Impact::Destructive,
        "a comment that mentions a read must not make it one"
    );
}

#[test]
fn the_strongest_impact_across_a_buffer_is_what_counts() {
    let statements = split("SELECT 1; UPDATE orders SET total = 0; SELECT 2;");
    assert_eq!(classify_all(&statements), Impact::Write);

    let statements = split("SELECT 1; DROP TABLE orders;");
    assert_eq!(classify_all(&statements), Impact::Destructive);

    assert_eq!(classify_all(&split("SELECT 1;")), Impact::Read);
    assert_eq!(
        classify_all(&[]),
        Impact::Read,
        "nothing to run reads nothing"
    );
}

#[test]
fn a_function_call_that_hides_a_write_is_a_documented_false_negative() {
    // This is the limit of the approach, and it is written down rather than
    // pretended away. A SELECT that calls a function which deletes rows
    // reads, as far as this can tell.
    assert_eq!(impact("SELECT wipe_everything()"), Impact::Read);
}

#[test]
fn every_impact_has_a_label_and_they_are_ordered_by_severity() {
    assert!(Impact::Read < Impact::Write);
    assert!(Impact::Write < Impact::Structural);
    assert!(Impact::Structural < Impact::Destructive);
    for impact in [
        Impact::Read,
        Impact::Write,
        Impact::Structural,
        Impact::Destructive,
    ] {
        assert!(!impact.label().is_empty());
    }
    assert!(!Impact::Read.needs_confirmation());
}

#[test]
fn explain_analyze_is_judged_by_the_statement_it_executes() {
    for (sql, expected) in [
        ("EXPLAIN ANALYZE DELETE FROM orders", Impact::Destructive),
        ("explain analyse update orders set total = 0", Impact::Write),
        (
            "EXPLAIN ANALYZE VERBOSE INSERT INTO orders VALUES (1)",
            Impact::Write,
        ),
        (
            "EXPLAIN (ANALYZE, BUFFERS) UPDATE orders SET total = 0",
            Impact::Write,
        ),
        (
            "EXPLAIN (FORMAT JSON, ANALYZE) INSERT INTO orders VALUES (1)",
            Impact::Write,
        ),
        (
            "EXPLAIN (ANALYZE true) DELETE FROM orders",
            Impact::Destructive,
        ),
        ("EXPLAIN(ANALYZE) DELETE FROM orders", Impact::Destructive),
        (
            "-- note\nEXPLAIN ANALYZE DELETE FROM orders",
            Impact::Destructive,
        ),
        (
            "EXPLAIN ANALYZE WITH gone AS (DELETE FROM orders RETURNING *) SELECT * FROM gone",
            Impact::Destructive,
        ),
        ("EXPLAIN ANALYZE EXECUTE refresh_totals", Impact::Write),
        ("EXPLAIN ANALYZE SELECT 1", Impact::Read),
        ("EXPLAIN ANALYZE (SELECT 1)", Impact::Read),
        // Comments are whitespace to the server, so they cannot hide ANALYZE.
        (
            "EXPLAIN ANALYZE--measure\nDELETE FROM orders",
            Impact::Destructive,
        ),
        (
            "EXPLAIN ANALYZE/* why */DELETE FROM orders",
            Impact::Destructive,
        ),
        (
            "EXPLAIN (ANALYZE/**/true) DELETE FROM orders",
            Impact::Destructive,
        ),
        // A parenthesis or a glued value does not end the word early.
        (
            "EXPLAIN ANALYZE(WITH gone AS (DELETE FROM orders RETURNING *) SELECT * FROM gone)",
            Impact::Destructive,
        ),
        (
            "EXPLAIN (ANALYZE'on') DELETE FROM orders",
            Impact::Destructive,
        ),
        (
            "EXPLAIN (ANALYZE+1) DELETE FROM orders",
            Impact::Destructive,
        ),
        // Quoted, unicode-escaped or unknown option names fail safe.
        (
            "EXPLAIN (\"analyze\") DELETE FROM orders",
            Impact::Destructive,
        ),
        (
            "EXPLAIN (U&\"\\0061nalyze\") DELETE FROM orders",
            Impact::Destructive,
        ),
        ("EXPLAIN (MYSTERY) DELETE FROM orders", Impact::Destructive),
    ] {
        assert_eq!(impact(sql), expected, "{sql}");
    }
}

#[test]
fn explain_without_analyze_only_plans() {
    for sql in [
        "EXPLAIN DELETE FROM orders",
        "EXPLAIN VERBOSE UPDATE orders SET total = 0",
        "EXPLAIN (ANALYZE false) DELETE FROM orders",
        "EXPLAIN (ANALYZE off, BUFFERS) DELETE FROM orders",
        "EXPLAIN (COSTS, FORMAT JSON) INSERT INTO orders VALUES (1)",
        "EXPLAIN (ANALYZE 'off', BUFFERS) DELETE FROM orders",
        "EXPLAIN (VERBOSE, ANALYZE no) DELETE FROM orders",
        "EXPLAIN /* plan only */ DELETE FROM orders",
    ] {
        assert_eq!(impact(sql), Impact::Read, "{sql}");
    }
}

#[test]
fn unreadable_explain_syntax_is_treated_as_a_write() {
    for sql in [
        "EXPLAIN (ANALYZE DELETE FROM orders",
        "EXPLAIN ANALYZE EXPLAIN ANALYZE DELETE FROM orders",
    ] {
        assert_eq!(impact(sql), Impact::Write, "{sql}");
    }
}

#[test]
fn deeply_nested_explain_is_classified_without_recursing() {
    let sql = format!("{}SELECT 1", "EXPLAIN ANALYZE ".repeat(10_000));
    assert_eq!(impact(&sql), Impact::Write);
}

#[test]
fn a_mis_read_string_cannot_hide_a_write_from_the_guard() {
    for sql in [
        "SELECT name'\\'; DELETE FROM t; -- '",
        "SELECT date'\\'; DELETE FROM t; -- '",
        "SELECT x FROM y WHERE x LIKE'\\'; DELETE FROM t; -- '",
        "SELECT E'a'\n'\\''; DELETE FROM t; -- '",
    ] {
        assert_eq!(classify_all(&split(sql)), Impact::Destructive, "{sql:?}");
    }
    // A comment marker inside a string is not a comment, so it cannot hide the
    // rest of a WITH statement.
    for sql in [
        "WITH x AS (SELECT '--') DELETE FROM t",
        "WITH x AS (SELECT $$--$$) DELETE FROM t",
        "WITH x AS (SELECT '/*') DELETE FROM t",
        "WITH x AS (SELECT 1 AS \"--\") DELETE FROM t",
        "WITH x AS (SELECT name'\\'), d AS (DELETE FROM t RETURNING *) SELECT * FROM d -- '",
    ] {
        assert_eq!(classify_all(&split(sql)), Impact::Destructive, "{sql:?}");
    }
}

#[test]
fn a_comment_beside_a_keyword_or_inside_a_string_cannot_hide_a_write() {
    for sql in [
        "WITH d AS (DELETE/**/FROM t RETURNING *) SELECT * FROM d",
        "WITH d AS (DELETE-- note\nFROM t RETURNING *) SELECT * FROM d",
        "EXPLAIN ANALYZE WITH x AS (SELECT '--') DELETE FROM t",
        "EXPLAIN (ANALYZE) WITH x AS (SELECT '/*') DELETE FROM t",
    ] {
        assert_eq!(classify_all(&split(sql)), Impact::Destructive, "{sql:?}");
    }
}

#[test]
fn a_comment_ended_by_a_carriage_return_cannot_hide_a_write() {
    for sql in [
        "SELECT 1 --c\r; DELETE FROM t",
        "EXPLAIN ANALYZE --c\rDELETE FROM t",
        "--c\rDELETE FROM t",
        "WITH a AS (SELECT 1 --c\r), d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
    ] {
        assert_eq!(classify_all(&split(sql)), Impact::Destructive, "{sql:?}");
    }
}

#[test]
fn the_more_dangerous_of_the_two_string_readings_wins() {
    for sql in [
        r"SELECT '\''; DELETE FROM t; --'",
        r"SET standard_conforming_strings = off; SELECT '\''; DELETE FROM t; --'",
        r"SELECT 'x\'; SELECT '; DELETE FROM t; --'",
        r"EXPLAIN SELECT '\''; DELETE FROM t; --'",
    ] {
        assert_eq!(classify_sql(sql), Impact::Destructive, "{sql}");
        let note = legacy_only_note(&[sql]).unwrap_or_default();
        assert!(
            note.contains("only if standard_conforming_strings is off"),
            "{sql}: {note}"
        );
    }
    let single = crate::query::statements::split(r"SELECT '\''; DELETE FROM t; --'");
    assert_eq!(classify(&single[0]), Impact::Destructive);
    // Only the whole-buffer reading finds this one.
    let across = crate::query::statements::split(r"SELECT 'x\'; SELECT '; DELETE FROM t; --'");
    assert_eq!(classify_all(&across), Impact::Read);
}

#[test]
fn ordinary_backslash_strings_stay_reads() {
    for sql in [
        r"SELECT 'C:\temp\' AS p",
        r"SELECT * FROM t WHERE a LIKE '50\%' ESCAPE '\'",
        r"SELECT 'a1' ~ '\d+'",
        r"SELECT replace(p, '\', '/') FROM t",
    ] {
        assert_eq!(classify_sql(sql), Impact::Read, "{sql}");
        assert_eq!(legacy_only_note(&[sql]), None, "{sql}");
    }
    let insert = r"INSERT INTO t VALUES ('C:\')";
    assert_eq!(classify_sql(insert), Impact::Write);
    assert_eq!(legacy_only_note(&[insert]), None);
    // Accepted over-warning: SQL text after a backslash-quote.
    let warned = r"SELECT 'C:\dir\', 'x; DROP TABLE t; --'";
    assert_eq!(classify_sql(warned), Impact::Destructive);
    assert!(legacy_only_note(&[warned]).is_some());
}

#[test]
fn a_hex_string_does_not_hide_a_write_behind_the_string_setting() {
    for sql in [
        r"SELECT '\''; DELETE FROM t; COMMIT; SELECT X'\'",
        r"EXPLAIN SELECT '\''; DELETE FROM t; COMMIT; SELECT B'\'",
    ] {
        assert_eq!(classify_sql(sql), Impact::Destructive, "{sql}");
    }
}

#[test]
fn a_read_only_session_binds_only_a_single_data_statement() {
    for sql in [
        "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
        "with d as (select 1) select * from d for update;",
        "/* note */ DELETE FROM t",
        "INSERT INTO t VALUES (';')",
        "MERGE INTO t USING s ON true WHEN MATCHED THEN DELETE",
        "SELECT 1",
    ] {
        assert!(read_only_session_binds(sql), "{sql}");
    }
    // Each of these can change a server from a read-only session.
    for sql in [
        "BEGIN READ WRITE; DELETE FROM t; COMMIT",
        "SET default_transaction_read_only = off; DELETE FROM t",
        "SELECT 1; DELETE FROM t",
        r"SELECT '\''; DELETE FROM t; --'",
        "DO $$ BEGIN COMMIT; SET TRANSACTION READ WRITE; DELETE FROM t; END $$",
        "CALL p()",
        "VACUUM FULL t",
        "REINDEX TABLE t",
        "ALTER SYSTEM SET work_mem = '1GB'",
        "EXPLAIN ANALYZE DELETE FROM t",
        "",
    ] {
        assert!(!read_only_session_binds(sql), "{sql}");
    }
}

#[test]
fn the_commands_that_read_only_does_not_stop_are_named() {
    for (sql, command) in [
        ("VACUUM", "VACUUM"),
        ("vacuum(full) t", "VACUUM"),
        ("/* nightly */ -- note\nVACUUM FULL t", "VACUUM"),
        ("ANALYZE t", "ANALYZE"),
        ("ANALYSE t", "ANALYZE"),
        ("REINDEX TABLE CONCURRENTLY t", "REINDEX"),
        ("CLUSTER", "CLUSTER"),
        ("CHECKPOINT;", "CHECKPOINT"),
        ("alter /**/ system set work_mem = '1GB'", "ALTER SYSTEM"),
        ("COMMIT PREPARED 'x'", "COMMIT PREPARED"),
        ("rollback\nprepared 'x'", "ROLLBACK PREPARED"),
        ("SELECT 1; REINDEX TABLE t", "REINDEX"),
        (r"SELECT '\''; REINDEX TABLE t; --'", "REINDEX"),
    ] {
        assert_eq!(runs_despite_read_only(sql, None), Some(command), "{sql}");
    }
    // PostgreSQL refuses the writes among these itself, and the rest read.
    for sql in [
        "SELECT 1",
        "SELECT 'x' AS vacuum",
        "EXPLAIN SELECT 1",
        "EXPLAIN ANALYZE SELECT 1",
        "EXPLAIN (ANALYZE) DELETE FROM t",
        "SHOW work_mem",
        "ALTER TABLE system ADD a int",
        "COMMIT",
        "COMMIT WORK",
        "ROLLBACK TO SAVEPOINT prepared",
        "PREPARE TRANSACTION 'x'",
        "REFRESH MATERIALIZED VIEW v",
        "DELETE FROM t",
        "SELECT ';VACUUM'",
        "-- VACUUM",
        "",
    ] {
        assert_eq!(runs_despite_read_only(sql, None), None, "{sql}");
    }
}

/// Which reading holds is up to the server, so its answer decides.
#[test]
fn the_server_s_reading_of_strings_decides_what_is_a_command() {
    for (sql, standard, legacy) in [
        (
            r"SELECT 'C:\', '; ANALYZE later; --'",
            None,
            Some("ANALYZE"),
        ),
        (r"SELECT '\''; ANALYZE t; --'", None, Some("ANALYZE")),
        (r"SELECT '\', ''; CHECKPOINT; --'", Some("CHECKPOINT"), None),
        (r"SELECT '\n'; VACUUM", Some("VACUUM"), Some("VACUUM")),
        ("VACUUM", Some("VACUUM"), Some("VACUUM")),
        ("SELECT 1", None, None),
    ] {
        assert_eq!(runs_despite_read_only(sql, Some(true)), standard, "{sql}");
        assert_eq!(runs_despite_read_only(sql, Some(false)), legacy, "{sql}");
        let either = runs_despite_read_only(sql, None);
        assert_eq!(either, standard.or(legacy), "{sql}");
    }
}

#[test]
fn a_statement_that_ends_another_session_is_not_a_read() {
    for sql in [
        "SELECT pg_terminate_backend(71)",
        "SELECT a.pid, pg_catalog.pg_terminate_backend(a.pid) FROM pg_stat_activity a",
        "SELECT \"pg_terminate_backend\" (71)",
        "WITH a AS (SELECT 71 AS pid) SELECT PG_TERMINATE_BACKEND(pid) FROM a",
        "VALUES (pg_terminate_backend(71))",
        "EXPLAIN ANALYZE SELECT pg_terminate_backend(71)",
    ] {
        assert_eq!(impact(sql), Impact::EndsSession, "{sql}");
        assert!(impact(sql).needs_confirmation());
        assert!(!read_only_session_binds(sql), "{sql}");
    }
    for sql in [
        "EXPLAIN SELECT pg_terminate_backend(71)",
        "SELECT pg_cancel_backend(71)",
        "SELECT query FROM pg_stat_activity WHERE query LIKE '%pg_terminate_backend%'",
        "SELECT 1 -- pg_terminate_backend(71)",
    ] {
        assert_eq!(impact(sql), Impact::Read, "{sql}");
    }
    assert_eq!(
        impact("DELETE FROM t WHERE pg_terminate_backend(a)"),
        Impact::Destructive
    );
}
