use super::{Doubt, Leaves, SessionSettings, left_behind_note, probe_for_left};
use crate::query::session_state::Left;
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

#[test]
fn a_refused_change_names_itself_the_reason_and_the_way_round() {
    let target = crate::connection::resolve(
        Some("postgres://someone@localhost/somewhere"),
        &crate::connection::ConnectionArgs::default(),
        &crate::connection::EnvSnapshot::default(),
        &crate::config::Config::default().connection,
    )
    .expect("a synthetic target");
    for (change, undone, instead) in [
        (
            Leaves::Setting("work_mem"),
            "work_mem was not changed, ",
            "use SET LOCAL work_mem after BEGIN.",
        ),
        (
            Leaves::Role,
            "ROLE was not changed, ",
            "use SET LOCAL ROLE after BEGIN.",
        ),
        (
            Leaves::ReadOnly,
            "read-only was not changed, ",
            "use BEGIN READ ONLY or BEGIN READ WRITE.",
        ),
        (
            Leaves::Isolation,
            "the isolation level was not changed, ",
            "BEGIN ISOLATION LEVEL.",
        ),
    ] {
        let known = change.refused_when_shared(&target, true);
        let unknown = change.refused_when_shared(&target, false);
        for refusal in [&known, &unknown] {
            assert!(refusal.headline.starts_with(undone), "{refusal:?}");
            let next = refusal.next_action.as_deref().expect("a next action");
            assert!(next.contains(instead), "{next}");
        }
        assert!(known.headline.contains("other clients share"), "{known:?}");
        // Not known, so not claimed.
        assert!(unknown.headline.contains("may share"), "{unknown:?}");
        let next = unknown.next_action.expect("a next action");
        assert!(next.starts_with("try again"), "{next}");
    }
}

#[test]
fn only_a_setting_that_postgresql_reports_can_be_kept_by_a_proxy() {
    for kept in [
        Leaves::ReadOnly,
        Leaves::Setting("TimeZone"),
        Leaves::Setting("application_name"),
        Leaves::Setting("search_path"),
        Leaves::Setting(crate::connection::SessionPlannerGuc::DateStyle.guc_name()),
        Leaves::Setting(crate::connection::SessionPlannerGuc::IntervalStyle.guc_name()),
    ] {
        assert!(kept.probe().is_some(), "{kept:?}");
    }
    for lost in [
        Leaves::Setting("statement_timeout"),
        Leaves::Setting("work_mem"),
        Leaves::Isolation,
        Leaves::Role,
        Leaves::Subscription,
        Leaves::MigrationLock,
        Leaves::HypotheticalIndex,
    ] {
        assert!(lost.probe().is_none(), "{lost:?}");
    }
}

fn setting(name: &str) -> Left {
    Left::Setting(Some(name.to_owned()))
}

#[test]
fn a_note_names_what_was_left_and_advice_that_fits_it() {
    for (left, expected) in [
        (
            vec![setting("work_mem")],
            "work_mem can reach other clients of the proxy or be missing here. \
             Use SET LOCAL in a transaction.",
        ),
        (
            vec![Left::TemporaryObject("t".to_owned())],
            "a temporary object can reach other clients of the proxy or be missing here. \
             Use ON COMMIT DROP in a transaction.",
        ),
        (
            vec![Left::AdvisoryLock("1".to_owned())],
            "an advisory lock can reach other clients of the proxy or be missing here. \
             Use pg_advisory_xact_lock in a transaction.",
        ),
        // No single way round fits both.
        (
            vec![setting("work_mem"), Left::Subscription("c".to_owned())],
            "work_mem, the subscription to a channel can reach other clients of the proxy or be \
             missing here. Connect directly or through a pool in session mode.",
        ),
        (
            ["a", "b", "c", "d", "e"].map(setting).to_vec(),
            "a, b, c and 2 more can reach other clients of the proxy or be missing here. \
             Use SET LOCAL in a transaction.",
        ),
    ] {
        assert_eq!(left_behind_note(&left, None, false), expected);
    }
}

#[test]
fn a_note_claims_and_shows_no_more_than_it_may() {
    // Not known, so not claimed.
    for (doubt, why) in [
        (Doubt::Unasked, "got no answer in time"),
        (Doubt::Unfinished, "had not finished"),
    ] {
        let unknown = left_behind_note(&[setting("work_mem")], Some(doubt), false);
        assert!(
            unknown.contains("may reach") && unknown.contains(why),
            "{unknown}"
        );
    }
    // The name can be the value of a parameter.
    let private = left_behind_note(&[setting("s3cret"), setting("other")], None, true);
    assert!(private.starts_with("a setting can reach"), "{private}");
    let hostile = left_behind_note(&[setting("a\u{1b}[2J")], None, false);
    assert!(!hostile.contains('\u{1b}'), "{hostile}");
}

#[test]
fn a_typed_setting_is_asked_about_as_one_of_the_client_is() {
    assert!(probe_for_left(&setting("timezone")).is_some());
    assert!(probe_for_left(&setting("default_transaction_read_only")).is_some());
    assert!(probe_for_left(&setting("work_mem")).is_none());
    assert!(probe_for_left(&Left::Role).is_none());
}
