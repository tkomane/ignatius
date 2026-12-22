use super::SessionSettings;
use std::time::Duration;

fn everything() -> SessionSettings {
    SessionSettings {
        read_only: true,
        statement_timeout: Some(Duration::from_millis(1500)),
        lock_timeout: Some(Duration::ZERO),
        idle_in_transaction_session_timeout: Some(Duration::from_secs(9)),
        search_path: Some(vec!["App".to_owned(), "SET x".to_owned()]),
    }
}

#[test]
fn a_session_gets_the_settings_until_it_ends() {
    assert_eq!(
        everything().for_session(),
        "SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY; SET statement_timeout = 1500; \
         SET lock_timeout = 0; SET idle_in_transaction_session_timeout = 9000; \
         SET search_path TO \"App\", \"SET x\""
    );
}

#[test]
fn a_transaction_takes_every_setting_with_it_when_it_ends() {
    assert_eq!(
        everything().for_transaction(false),
        "BEGIN READ ONLY; SET LOCAL statement_timeout = 1500; SET LOCAL lock_timeout = 0; \
         SET LOCAL idle_in_transaction_session_timeout = 9000; \
         SET LOCAL search_path TO \"App\", \"SET x\""
    );
    let none = SessionSettings::default();
    assert_eq!(none.for_transaction(true), "BEGIN READ ONLY");
    assert_eq!(none.for_transaction(false), "BEGIN");
}

#[test]
fn what_is_kept_is_not_held_back() {
    let all = everything();
    assert_eq!(all.clone().without(&SessionSettings::default()), all);
    assert!(all.clone().without(&all).is_empty());

    let rest = all.without(&SessionSettings::READ_ONLY);
    assert_eq!(
        rest.names(),
        [
            "statement_timeout",
            "lock_timeout",
            "idle_in_transaction_session_timeout",
            "search_path"
        ]
    );
}

#[test]
fn the_callers_limit_only_fills_a_gap() {
    let mut settings = SessionSettings::default();
    settings.limit_statements(Duration::ZERO);
    assert!(settings.is_empty());
    settings.limit_statements(Duration::from_secs(30));
    assert_eq!(settings.statement_timeout, Some(Duration::from_secs(30)));

    // Zero was asked for: it lifts a limit of the role or the database.
    settings.statement_timeout = Some(Duration::ZERO);
    settings.limit_statements(Duration::from_secs(30));
    assert_eq!(settings.statement_timeout, Some(Duration::ZERO));
    assert!(!settings.is_empty());
}
