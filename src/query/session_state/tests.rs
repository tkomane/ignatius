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
