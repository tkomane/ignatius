use super::*;
use crate::diagnostics::DiagnosticKind;
use std::cell::Cell;

fn error(state: &str, message: &str) -> Diagnostic {
    Diagnostic::new(DiagnosticKind::Query, message, "reading").technical("SQLSTATE", state)
}

/// Runs a read that gives `answers` in turn, and counts how many were taken.
fn read(answers: &[Result<u8, (&str, &str)>]) -> (Result<u8, String>, usize) {
    let taken = Cell::new(0);
    let result = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime")
        .block_on(read_past_drops(|| {
            let answer = answers[taken.get()];
            taken.set(taken.get() + 1);
            async move { answer.map_err(|(state, message)| error(state, message)) }
        }));
    (result.map_err(|error| error.headline), taken.get())
}

const FIRST: (&str, &str) = ("XX000", "could not open relation with OID 16401");
const SECOND: (&str, &str) = ("XX000", "cache lookup failed for type 16402");

#[test]
fn a_dropped_object_starts_the_read_again() {
    assert_eq!(read(&[Ok(1)]), (Ok(1), 1));
    assert_eq!(read(&[Err(FIRST), Ok(1)]), (Ok(1), 2));
    assert_eq!(read(&[Err(FIRST), Err(SECOND), Ok(1)]), (Ok(1), 3));
}

#[test]
fn an_object_that_stays_missing_is_reported() {
    assert_eq!(
        read(&[Err(FIRST), Err(FIRST), Ok(1)]),
        (Err(FIRST.1.to_owned()), 2)
    );
}

#[test]
fn any_other_error_ends_the_read_at_once() {
    for other in [
        ("42501", "permission denied for table t"),
        ("42P01", "relation \"public.t\" does not exist"),
        ("XX000", "could not read block 3 in file \"base/1/2\""),
        ("XX001", "could not open relation with OID 16401"),
        ("57014", "canceling statement due to user request"),
    ] {
        assert_eq!(read(&[Err(other), Ok(1)]), (Err(other.1.to_owned()), 1));
        assert_eq!(
            read(&[Err(FIRST), Err(other), Ok(1)]),
            (Err(other.1.to_owned()), 2)
        );
    }
}

#[test]
fn inside_a_failed_transaction_the_first_error_is_the_one_that_counts() {
    let refused = ("25P02", "current transaction is aborted");
    assert_eq!(
        read(&[Err(FIRST), Err(refused)]),
        (Err(FIRST.1.to_owned()), 2)
    );
    assert_eq!(read(&[Err(refused)]), (Err(refused.1.to_owned()), 1));
}

#[test]
fn a_read_that_never_settles_ends_and_says_why() {
    let taken = Cell::new(0_usize);
    let failed = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime")
        .block_on(read_past_drops(|| {
            taken.set(taken.get() + 1);
            let message = format!("could not open relation with OID {}", taken.get());
            async move { Err::<(), _>(error("XX000", &message)) }
        }))
        .expect_err("no read succeeded");
    assert_eq!(taken.get(), MAX_READS);
    assert!(
        failed
            .likely_cause
            .expect("a cause")
            .contains("kept dropping")
    );
}
