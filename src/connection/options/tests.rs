use super::*;

fn parse(raw: &str) -> Result<ServerOptions, Diagnostic> {
    ServerOptions::parse(raw, "PGOPTIONS")
}

#[test]
fn settings_this_client_has_are_applied_in_every_spelling_the_server_reads() {
    let options = parse(
        r"-c statement_timeout=5000 -clock_timeout=2s --idle-in-transaction-session-timeout=1min -c search_path=App,\ public -c DEFAULT_TRANSACTION_READ_ONLY=on",
    )
    .expect("known settings");
    assert_eq!(
        options,
        ServerOptions {
            // Bare numbers are milliseconds here, unlike the flag's seconds.
            statement_timeout: Some(Duration::from_secs(5)),
            lock_timeout: Some(Duration::from_secs(2)),
            idle_in_transaction_session_timeout: Some(Duration::from_secs(60)),
            search_path: Some(vec!["app".to_owned(), "public".to_owned()]),
            read_only: true,
        }
    );
    assert_eq!(parse("  ").expect("empty"), ServerOptions::default());

    let quoted = parse(r#"-c search_path="App",Public,"$user""#).expect("quoted name");
    assert_eq!(
        quoted.search_path,
        Some(vec!["App".into(), "public".into(), "$user".into()])
    );
}

#[test]
fn durations_follow_postgresql_units() {
    for (text, millis) in [
        ("0", 0),
        ("250", 250),
        ("250ms", 250),
        ("3 s", 3_000),
        ("5min", 300_000),
        ("1h", 3_600_000),
        ("1d", 86_400_000),
    ] {
        assert_eq!(timeout(text), Ok(Duration::from_millis(millis)), "{text}");
    }
    for text in ["", "5m", "1.5s", "-1", "10us", "2d", "99999999999999999999"] {
        assert!(timeout(text).is_err(), "{text}");
    }
}

#[test]
fn anything_else_is_refused_by_name_without_its_value() {
    for (raw, name) in [
        ("-c timezone=UTC", "timezone"),
        ("-c search_path=app -c role=owner", "role"),
        (
            "-c default_transaction_read_only=off",
            "default_transaction_read_only",
        ),
        ("endpoint=ep-cool-name-123", "endpoint"),
        ("-c app.token=hunter2", "app.token"),
        ("--cluster=blue-1", "cluster"),
    ] {
        let error = parse(raw).expect_err(raw);
        assert_eq!(error.exit_code(), crate::ExitCode::Config, "{raw}");
        assert!(
            error.headline.contains(name) && error.headline.contains("PGOPTIONS"),
            "{raw}: {}",
            error.headline
        );
        let text = error.render_plain(true);
        for value in ["hunter2", "ep-cool", "blue-1", "owner"] {
            assert!(!text.contains(value), "{raw}: {text}");
        }
    }
    let error = parse("endpoint=ep-cool-name-123").expect_err("routing option");
    assert!(error.next_action.expect("advice").contains("host name"));

    for raw in ["-c", "-d 5", "hunter2", "-c hunter2", "-e"] {
        let error = parse(raw).expect_err(raw);
        assert!(!error.render_plain(true).contains("hunter2"), "{raw}");
    }
}
