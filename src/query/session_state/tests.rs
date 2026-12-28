use super::{Answered, Left, SessionTrace, Traced};

const DONE: Answered = Answered {
    idle: true,
    committed: false,
    rolled_back: false,
};
const OPEN: Answered = Answered {
    idle: false,
    ..DONE
};
const COMMITTED: Answered = Answered {
    committed: true,
    ..DONE
};
const UNDONE: Answered = Answered {
    rolled_back: true,
    ..DONE
};

fn words(traced: Option<Traced>) -> Vec<String> {
    traced.map_or_else(Vec::new, |it| it.left.iter().map(Left::words).collect())
}

/// What stays after each statement ran on its own, in the words of the message.
fn left(sql: &str) -> String {
    let mut trace = SessionTrace::default();
    trace.ran(sql, DONE, false);
    let words = words(trace.take());
    words.join(", ")
}

#[test]
fn every_way_to_leave_something_is_recognised() {
    for (sql, expected) in [
        ("SET work_mem = '64MB'", "work_mem"),
        ("set Work_Mem to default", "work_mem"),
        ("/* a */ SET -- b\n SESSION work_mem = 1", "work_mem"),
        ("SET \"DateStyle\" = 'ISO'", "datestyle"),
        ("SET my_app.tenant = '7'", "my_app.tenant"),
        ("SET TIME ZONE 'UTC'", "timezone"),
        ("SET SESSION TIME ZONE LOCAL", "timezone"),
        ("SET NAMES 'UTF8'", "client_encoding"),
        ("SET SCHEMA 'sales'", "search_path"),
        ("SET ROLE admin", "the role"),
        ("SET SESSION ROLE admin", "the role"),
        ("SET SESSION AUTHORIZATION admin", "the role"),
        ("RESET SESSION AUTHORIZATION", "the role"),
        (
            "SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY",
            "default_transaction_read_only",
        ),
        (
            "SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL SERIALIZABLE",
            "default_transaction_isolation",
        ),
        ("RESET work_mem", "work_mem"),
        ("RESET TIME ZONE", "timezone"),
        ("RESET ALL", "the reset of every setting"),
        ("DISCARD ALL", "the reset of every setting"),
        ("LISTEN orders", "the subscription to a channel"),
        ("UNLISTEN *", "the subscription to a channel"),
        ("PREPARE p AS SELECT 1", "a prepared statement"),
        ("CREATE TEMP TABLE t (a int)", "a temporary object"),
        (
            "CREATE LOCAL TEMPORARY TABLE t (a int)",
            "a temporary object",
        ),
        (
            "CREATE OR REPLACE TEMP VIEW v AS SELECT 1",
            "a temporary object",
        ),
        ("SELECT 1 AS a INTO TEMP t", "a temporary object"),
        (
            "CREATE TABLE IF NOT EXISTS pg_temp.t (a int)",
            "a temporary object",
        ),
        ("SELECT set_config('a.b', '1', current_user = 't')", "a.b"),
        ("CREATE TYPE pg_temp.t AS (a int)", "a temporary object"),
        (
            "CREATE TABLE t AS SELECT set_config('a.b', '1', false)",
            "a.b",
        ),
        (
            "COPY (SELECT set_config('a.b', '1', false)) TO STDOUT",
            "a.b",
        ),
        (
            "EXPLAIN ANALYZE SELECT set_config('a.b', '1', false)",
            "a.b",
        ),
        (
            "EXPLAIN (COSTS off, ANALYZE) SELECT set_config('a.b', '1', false)",
            "a.b",
        ),
        ("SELECT set_config('a.b', '1', not true)", "a.b"),
        ("DECLARE c CURSOR WITH HOLD FOR SELECT 1", "a cursor"),
        ("SELECT pg_advisory_lock(1)", "an advisory lock"),
        (
            "SELECT pg_catalog.pg_try_advisory_lock(1)",
            "an advisory lock",
        ),
        ("SELECT set_config('work_mem', '1MB', false)", "work_mem"),
        ("SELECT \"set_config\"('a.b', f(1, true), 'off')", "a.b"),
        ("SELECT set_config(name, '1', false) FROM s", "a setting"),
        (
            "SELECT set_config('a.b', '1', false), set_config('c.d', '2', true), set_config('e.f', '3', false)",
            "a.b, e.f",
        ),
    ] {
        assert_eq!(left(sql), expected, "{sql}");
    }
}

#[test]
fn what_leaves_nothing_is_not_mentioned() {
    for sql in [
        "",
        "SET LOCAL work_mem = '64MB'",
        "SET LOCAL ROLE admin",
        "SET TRANSACTION READ ONLY",
        "SET CONSTRAINTS ALL DEFERRED",
        "PREPARE TRANSACTION 'x'",
        "DISCARD PLANS",
        "CREATE TABLE temp (a int)",
        "CREATE TABLE t (temp int)",
        "CREATE TEMP TABLE t (a int) ON COMMIT DROP",
        "DECLARE c CURSOR FOR SELECT 1",
        "SELECT set_config('work_mem', '1MB', true)",
        "SELECT set_config('work_mem', '1MB', is_local => true)",
        "SELECT set_config('work_mem', '1MB', 't')",
        "SELECT current_setting('work_mem')",
        "SELECT pg_advisory_xact_lock(1)",
        "SELECT pg_advisory_unlock(1)",
        "SELECT 'SET work_mem = 1; set_config(''a'', ''b'', false)'",
        "SELECT set_config FROM t",
        "UPDATE t SET work_mem = 1",
        "INSERT INTO temp VALUES (1)",
        "CREATE FUNCTION f() RETURNS text LANGUAGE sql AS $$ SELECT set_config('a.b', '1', false) $$",
        "SELECT set_config('work_mem', '1MB', true::boolean)",
        "DROP TABLE t",
        "SET transaction_read_only = on",
        "CREATE INDEX ON pg_temp.t (a)",
        "CREATE TABLE t AS TABLE pg_temp.s",
        "CREATE TABLE t (LIKE pg_temp.s)",
        "SELECT * INTO t FROM pg_temp.s",
        "SET transaction_isolation TO 'serializable'",
        "DEALLOCATE p",
        "CLOSE ALL",
        "EXPLAIN (ANALYZE off) SELECT set_config('a.b', '1', false)",
        "EXPLAIN SELECT set_config('a.b', '1', false)",
        "SHOW work_mem",
    ] {
        assert_eq!(left(sql), "", "{sql}");
    }
}

/// Runs a transaction and says what stays before and after its end.
fn transaction(inside: &[&str], last: (&str, Answered)) -> (Vec<String>, Vec<String>) {
    let mut trace = SessionTrace::default();
    trace.ran("BEGIN", OPEN, false);
    for sql in inside {
        let undone = sql.starts_with("ROLLBACK");
        trace.ran(
            sql,
            Answered {
                rolled_back: undone,
                ..OPEN
            },
            false,
        );
    }
    let before = trace.take();
    trace.ran(last.0, last.1, false);
    (words(before), words(trace.take()))
}

#[test]
fn a_transaction_decides_at_its_end() {
    let commit = ("COMMIT", COMMITTED);
    let rollback = ("ROLLBACK", UNDONE);
    let set = "SET work_mem = '1MB'";
    let cases: [(&[&str], _, &[&str]); 10] = [
        (&[set], commit, &["work_mem"]),
        (&[set, set], commit, &["work_mem"]),
        (&[set], rollback, &[]),
        // The server answers a COMMIT in a failed transaction with ROLLBACK.
        (&[set], ("COMMIT", UNDONE), &[]),
        (&[set, "RESET work_mem"], commit, &[]),
        (&["RESET work_mem"], commit, &["work_mem"]),
        (&["LISTEN a", "UNLISTEN a"], commit, &[]),
        (
            &["PREPARE p AS SELECT 1", "SELECT pg_advisory_lock(1)", set],
            rollback,
            &["a prepared statement", "an advisory lock"],
        ),
        (
            &[set, "SAVEPOINT a", "SET ROLE b", "ROLLBACK TO SAVEPOINT A"],
            commit,
            &["work_mem"],
        ),
        (
            &[
                "SAVEPOINT a",
                set,
                "SAVEPOINT \"b c\"",
                "ROLLBACK WORK TO a",
            ],
            commit,
            &[],
        ),
    ];
    for (inside, last, expected) in cases {
        let (before, after) = transaction(inside, last);
        assert_eq!(before, [""; 0], "{inside:?} is not settled yet");
        assert_eq!(after, expected, "{inside:?} {last:?}");
    }
}

/// Another transaction is open after `COMMIT AND CHAIN`, and the first one is over.
#[test]
fn a_chained_transaction_waits_until_the_session_is_idle() {
    let mut trace = SessionTrace::default();
    let chained = Answered {
        committed: true,
        ..OPEN
    };
    trace.ran("BEGIN", OPEN, false);
    trace.ran("SET work_mem = '1MB'", OPEN, true);
    trace.ran("COMMIT AND CHAIN", chained, false);
    trace.ran("SET jit = off", OPEN, false);
    assert_eq!(trace.take(), None);
    trace.ran("ROLLBACK", UNDONE, false);
    let traced = trace.take().expect("the first transaction");
    assert!(traced.private);
    assert_eq!(words(Some(traced)), ["work_mem"]);
    assert_eq!(trace.take(), None);
}

#[test]
fn what_a_transaction_removes_again_does_not_stay() {
    let commit = ("COMMIT", COMMITTED);
    let made = [
        "PREPARE p AS SELECT 1",
        "CREATE TEMP TABLE IF NOT EXISTS t (a int)",
        "DECLARE c CURSOR WITH HOLD FOR SELECT 1",
        "SELECT pg_advisory_lock(1, 2)",
    ];
    for (removes, stays) in [
        ("DEALLOCATE PREPARE P", 3),
        ("DEALLOCATE ALL", 3),
        ("DROP TABLE IF EXISTS other, pg_temp.t CASCADE", 3),
        ("CLOSE c", 3),
        ("CLOSE ALL", 3),
        ("SELECT pg_advisory_unlock(1,2)", 3),
        ("SELECT pg_advisory_unlock_all()", 3),
        ("DISCARD TEMP", 3),
        ("DROP TABLE public.t", 4),
        // Others of the same kind.
        ("DEALLOCATE q", 4),
        ("DROP TABLE u", 4),
        ("SELECT pg_advisory_unlock(1)", 4),
    ] {
        let inside: Vec<_> = made.into_iter().chain([removes]).collect();
        assert_eq!(transaction(&inside, commit).1.len(), stays, "{removes}");
    }
    // A rollback brings back what was removed after the savepoint.
    let inside = [
        "SET work_mem = '1MB'",
        "SAVEPOINT a",
        "RESET work_mem",
        "ROLLBACK TO a",
    ];
    assert_eq!(transaction(&inside, commit).1, ["work_mem"]);
}

#[test]
fn a_commit_that_fails_takes_everything_back() {
    let mut trace = SessionTrace::default();
    trace.ran("BEGIN", OPEN, false);
    trace.ran("SET work_mem = '1MB'", OPEN, false);
    trace.ran("PREPARE p AS SELECT 1", OPEN, false);
    trace.failed_and_idle();
    assert_eq!(words(trace.take()), ["a prepared statement"]);
}

#[test]
fn statements_sent_together_count_when_all_of_them_ran() {
    for (sql, expected) in [
        ("SET work_mem = '1MB'; SELECT 1", vec!["work_mem"]),
        ("SET work_mem = '1MB'; ROLLBACK; SET jit = off", vec!["jit"]),
        ("BEGIN; SET LOCAL jit = off; COMMIT; SELECT 1", vec![]),
    ] {
        let mut trace = SessionTrace::default();
        trace.ran_together(sql, usize::MAX, true, false);
        assert_eq!(words(trace.take()), expected, "{sql}");
    }
}

#[test]
fn a_set_back_to_the_start_is_a_reset() {
    for (set, back) in [
        ("SET work_mem = '1MB'", "SET work_mem TO DEFAULT"),
        ("SET work_mem = '1MB'", "SET SESSION work_mem = DEFAULT"),
        ("SET ROLE a", "SET ROLE NONE"),
        ("SET ROLE a", "SET ROLE 'none'"),
        ("SET ROLE a", "RESET ROLE"),
        (
            "SET SESSION AUTHORIZATION a",
            "SET SESSION AUTHORIZATION DEFAULT",
        ),
        ("SET TIME ZONE 'UTC'", "SET TIME ZONE LOCAL"),
        ("LISTEN a", "UNLISTEN *"),
    ] {
        let commit = ("COMMIT", COMMITTED);
        assert_eq!(transaction(&[set, back], commit).1, [""; 0], "{back}");
        // On its own it changes what another client may have set.
        assert_ne!(left(back), "", "{back}");
    }
    let one = ["LISTEN a", "LISTEN b", "UNLISTEN a"];
    let commit = ("COMMIT", COMMITTED);
    assert_eq!(transaction(&one, commit).1.len(), 1);
}

#[test]
fn savepoints_nest_and_can_be_released() {
    let commit = ("COMMIT", COMMITTED);
    let inside = [
        "SAVEPOINT a",
        "SET work_mem = '1MB'",
        "SAVEPOINT a",
        "RELEASE SAVEPOINT a",
        "ROLLBACK TO a",
    ];
    assert_eq!(transaction(&inside, commit).1, [""; 0]);
    // A closed cursor is not opened again.
    let inside = [
        "DECLARE c CURSOR WITH HOLD FOR SELECT 1",
        "SAVEPOINT a",
        "CLOSE c",
        "ROLLBACK TO a",
    ];
    assert_eq!(transaction(&inside, commit).1, [""; 0]);
}
