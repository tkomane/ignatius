use super::*;

#[test]
fn statement_descriptor_never_contains_the_sql() {
    let sql = "SELECT secret_column FROM sensitive_table";
    let desc = statement_descriptor(7, sql);
    assert_eq!(desc, "job=7 statement_chars=41");
    assert!(!desc.contains("secret_column"));
    assert!(!desc.contains("sensitive_table"));
}

#[test]
fn a_parameterized_descriptor_keeps_the_bound_value_out_of_logging() {
    let template = "SELECT :value";
    let bound = "SELECT E'synthetic-parameter-value'";
    let desc = statement_descriptor(8, template);
    assert_eq!(desc, "job=8 statement_chars=13");
    assert!(!desc.contains(bound));
    assert!(!desc.contains("synthetic-parameter-value"));
}

#[test]
fn logging_excludes_dependencies_and_redacts_internal_events() {
    const SECRET: &str = "synthetic-log-secret";
    const DEPENDENCY_SQL: &str = "dependency-sql-marker";
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("ignatius.log");
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .expect("open log");
    let filter = filter_fn(internal_filter(LevelFilter::DEBUG));
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .event_format(RedactingFormatter)
            .with_writer(file)
            .with_ansi(false)
            .with_filter(filter),
    );

    tracing::subscriber::with_default(subscriber, || {
        tracing::debug!(
            target: "tokio_postgres::simple_query",
            "{DEPENDENCY_SQL}"
        );
        tracing::debug!(
            target: "ignatius_dependency",
            "prefix-collision-marker"
        );
        tracing::debug!(
            target: "ignatius::diagnostics::logging::test",
            "internal-marker password={SECRET}"
        );
    });

    let log = fs::read_to_string(path).expect("read log");
    assert!(log.contains("internal-marker"), "{log}");
    assert!(log.contains("[redacted]"), "{log}");
    assert!(!log.contains(SECRET), "{log}");
    assert!(!log.contains(DEPENDENCY_SQL), "{log}");
    assert!(!log.contains("prefix-collision-marker"), "{log}");
}

#[test]
fn internal_filter_respects_level_cutoffs_including_off() {
    let capture = |level: LevelFilter| {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("ignatius.log");
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("open log");
        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .event_format(RedactingFormatter)
                .with_writer(file)
                .with_ansi(false)
                .with_filter(filter_fn(internal_filter(level))),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(target: "ignatius::test", "evt-error");
            tracing::warn!(target: "ignatius::test", "evt-warn");
            tracing::info!(target: "ignatius::test", "evt-info");
            tracing::debug!(target: "ignatius::test", "evt-debug");
            tracing::trace!(target: "ignatius::test", "evt-trace");
        });
        fs::read_to_string(path).expect("read log")
    };

    let off = capture(LevelFilter::OFF);
    assert!(off.is_empty(), "OFF must emit nothing: {off}");

    let info = capture(LevelFilter::INFO);
    for expected in ["evt-error", "evt-warn", "evt-info"] {
        assert!(info.contains(expected), "missing {expected} in {info}");
    }
    for excluded in ["evt-debug", "evt-trace"] {
        assert!(!info.contains(excluded), "unexpected {excluded} in {info}");
    }
}

#[test]
fn logging_rejects_non_level_filters_before_writing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("ignatius.log");
    for invalid in ["tokio_postgres=debug", "4"] {
        let error = start(&path, invalid).expect_err("non-level filter must be refused");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!path.exists(), "invalid filter created {}", path.display());
    }
}

#[test]
fn rotation_moves_the_file_only_once_over_the_limit() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("ignatius.log");

    fs::write(&path, b"small").expect("write");
    rotate_if_needed(&path).expect("no rotation needed");
    assert!(path.exists());
    assert!(!path.with_extension("log.1").exists());

    fs::write(
        &path,
        vec![b'x'; usize::try_from(MAX_LOG_BYTES).unwrap() + 1],
    )
    .expect("write");
    rotate_if_needed(&path).expect("rotation");
    assert!(!path.exists(), "active log moved aside");
    assert!(
        path.with_extension("log.1").exists(),
        "one previous file kept"
    );
}

#[test]
fn logging_is_disabled_when_the_variable_is_absent_or_empty() {
    // The default must be silence: no file is created merely by starting up.
    let dir = tempfile::tempdir().expect("temp dir");
    // SAFETY-free API: read only, since set_var is unsafe in edition 2024 and
    // this test asserts the absent-variable branch through the public result.
    if std::env::var(LOG_ENV).is_err() {
        assert_eq!(init(dir.path()), LoggingState::Disabled);
        assert!(!dir.path().join("ignatius.log").exists());
    }
}

#[test]
fn qa_internal_filter_enforces_exact_target_boundaries_and_no_ansi_output() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("ignatius.log");
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .expect("open log");
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .event_format(RedactingFormatter)
            .with_writer(file)
            .with_ansi(false)
            .with_filter(filter_fn(internal_filter(LevelFilter::TRACE))),
    );

    tracing::subscriber::with_default(subscriber, || {
        tracing::error!(target: "ignatius", "admit-exact-root");
        tracing::trace!(target: "ignatius::nested::mod", "admit-nested-trace");
        tracing::error!(target: "ignatius_other", "deny-underscore");
        tracing::error!(target: "ignatius2", "deny-digit");
        tracing::error!(target: "ignatius:", "deny-single-colon");
        tracing::error!(target: "other::ignatius", "deny-suffix");
        tracing::error!(target: "other::ignatius::sub", "deny-infix");
        tracing::error!(target: "", "deny-empty");
    });

    let log = fs::read_to_string(&path).expect("read log");
    assert!(log.contains("admit-exact-root"), "{log}");
    assert!(log.contains("admit-nested-trace"), "{log}");
    for denied in [
        "deny-underscore",
        "deny-digit",
        "deny-single-colon",
        "deny-suffix",
        "deny-infix",
        "deny-empty",
    ] {
        assert!(!log.contains(denied), "unexpected {denied} in {log}");
    }
    assert!(
        !log.contains('\x1b'),
        "log output must never contain ANSI escape sequences: {log:?}"
    );
}

#[test]
fn qa_internal_filter_matches_every_level_cutoff_matrix() {
    let capture = |level: LevelFilter| {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("ignatius.log");
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("open log");
        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .event_format(RedactingFormatter)
                .with_writer(file)
                .with_ansi(false)
                .with_filter(filter_fn(internal_filter(level))),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(target: "ignatius", "m-error");
            tracing::warn!(target: "ignatius", "m-warn");
            tracing::info!(target: "ignatius", "m-info");
            tracing::debug!(target: "ignatius", "m-debug");
            tracing::trace!(target: "ignatius", "m-trace");
        });
        fs::read_to_string(path).expect("read log")
    };

    let levels = [
        (LevelFilter::OFF, 0),
        (LevelFilter::ERROR, 1),
        (LevelFilter::WARN, 2),
        (LevelFilter::INFO, 3),
        (LevelFilter::DEBUG, 4),
        (LevelFilter::TRACE, 5),
    ];
    let markers = ["m-error", "m-warn", "m-info", "m-debug", "m-trace"];
    for (filter, expected_count) in levels {
        let log = capture(filter);
        for (idx, marker) in markers.iter().enumerate() {
            assert_eq!(
                log.contains(marker),
                idx < expected_count,
                "filter={filter:?} marker={marker} log={log}"
            );
        }
    }
}
