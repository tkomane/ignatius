use super::*;
use secrecy::ExposeSecret;

const SECRET: &str = "hunter2-not-a-real-password";

fn config() -> ConnectionConfig {
    ConnectionConfig::default()
}

#[test]
fn defaults_apply_when_nothing_is_given() {
    let target = resolve(
        None,
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("resolve");
    assert_eq!(target.host, Host::Tcp("localhost".into()));
    assert_eq!(target.port, DEFAULT_PORT);
    assert_eq!(target.sslmode, SslMode::Prefer, "local default");
    assert_eq!(target.environment, Environment::Unclassified);
    assert!(target.password.is_none());
}

#[test]
fn arguments_beat_connection_string_which_beats_environment() {
    let env = EnvSnapshot::from_pairs(&[
        ("PGHOST", "env-host"),
        ("PGPORT", "1111"),
        ("PGDATABASE", "env-db"),
        ("PGUSER", "env-user"),
    ]);
    let uri = "postgres://uri-user@uri-host:2222/uri-db";

    // Environment alone.
    let target = resolve(None, &ConnectionArgs::default(), &env, &config()).expect("env");
    assert_eq!(target.host, Host::Tcp("env-host".into()));
    assert_eq!(target.port, 1111);
    assert_eq!(target.database, "env-db");
    assert_eq!(target.user, "env-user");

    // Connection string beats environment.
    let target = resolve(Some(uri), &ConnectionArgs::default(), &env, &config()).expect("uri");
    assert_eq!(target.host, Host::Tcp("uri-host".into()));
    assert_eq!(target.port, 2222);
    assert_eq!(target.database, "uri-db");
    assert_eq!(target.user, "uri-user");

    // Arguments beat both.
    let args = ConnectionArgs {
        host: Some("arg-host".into()),
        port: Some(3333),
        dbname: Some("arg-db".into()),
        username: Some("arg-user".into()),
        ..ConnectionArgs::default()
    };
    let target = resolve(Some(uri), &args, &env, &config()).expect("args");
    assert_eq!(target.host, Host::Tcp("arg-host".into()));
    assert_eq!(target.port, 3333);
    assert_eq!(target.database, "arg-db");
    assert_eq!(target.user, "arg-user");
}

#[test]
fn remote_hosts_default_to_full_verification_and_local_ones_do_not() {
    let remote = resolve(
        Some("postgres://app@db.example.net/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("remote");
    assert_eq!(remote.sslmode, SslMode::VerifyFull);
    assert!(remote.notes.iter().any(|n| n.subject == "sslmode"));

    for local in ["localhost", "127.0.0.1", "::1"] {
        let target = resolve(
            Some(&format!("postgres://app@{local}/orders")),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &config(),
        )
        .expect("local");
        assert_eq!(target.sslmode, SslMode::Prefer, "{local}");
    }
}

#[test]
fn ssl_modes_state_different_guarantees() {
    assert!(SslMode::VerifyFull.verifies_certificate());
    assert!(!SslMode::Require.verifies_certificate());
    assert!(SslMode::Require.requires_tls());
    assert!(!SslMode::Prefer.requires_tls());
    assert_ne!(
        SslMode::Require.guarantee(),
        SslMode::VerifyFull.guarantee()
    );
    assert!(SslMode::parse("nonsense").is_err());
    assert_eq!(
        SslMode::parse("VERIFY-FULL").expect("parse"),
        SslMode::VerifyFull
    );
}

#[test]
fn verify_ca_is_accepted_and_stays_weaker_than_verify_full() {
    let target = resolve(
        Some("postgres://app@db.example.net/orders?sslmode=verify-ca"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("verify-ca is implemented now");
    assert_eq!(target.sslmode, SslMode::VerifyCa);
    assert!(target.sslmode.verifies_certificate());
    assert_ne!(
        SslMode::VerifyCa.guarantee(),
        SslMode::VerifyFull.guarantee(),
        "the two must never be described the same way"
    );
}

#[test]
fn certificate_paths_are_carried_through_from_every_layer() {
    let target = resolve(
        Some("host=db sslrootcert=/tmp/ca.pem sslcert=/tmp/client.crt sslkey=/tmp/client.key"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("resolve");
    assert_eq!(
        target.root_cert,
        Some(std::path::PathBuf::from("/tmp/ca.pem"))
    );
    assert_eq!(
        target.client_cert,
        Some(std::path::PathBuf::from("/tmp/client.crt"))
    );
    assert_eq!(
        target.client_key,
        Some(std::path::PathBuf::from("/tmp/client.key"))
    );

    let env = EnvSnapshot::from_pairs(&[("PGSSLROOTCERT", "/env/ca.pem")]);
    let target =
        resolve(Some("host=db"), &ConnectionArgs::default(), &env, &config()).expect("resolve");
    assert_eq!(
        target.root_cert,
        Some(std::path::PathBuf::from("/env/ca.pem"))
    );
}

#[test]
fn security_parameters_fail_and_other_unknowns_only_warn() {
    let err = resolve(
        Some("postgres://app@db.example.net/orders?gssencmode=require"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("security parameter must not be ignored");
    assert!(err.headline.contains("gssencmode"), "{}", err.headline);

    let target = resolve(
        Some("postgres://app@db.example.net/orders?keepalives_idle=60"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("non-security parameter is a note");
    assert!(
        target.notes.iter().any(|n| n.subject == "keepalives_idle"),
        "{:?}",
        target.notes
    );
}

/// Writes a service file and returns its directory and path.
fn service_file(contents: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pg_service.conf");
    std::fs::write(&path, contents).expect("write");
    (dir, path.display().to_string())
}

/// Writes an owner-only password file and returns its directory and path.
fn password_file(contents: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pgpass");
    std::fs::write(&path, contents).expect("write");
    crate::platform::restrict_to_owner(&path).expect("restrict");
    (dir, path.display().to_string())
}

#[test]
fn a_named_service_supplies_the_connection_parameters() {
    let (_dir, path) =
        service_file("[orders-prod]\nhost=db.example.net\nport=6432\ndbname=orders\nuser=app\n");
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &path)]);

    let target = resolve(
        Some("service=orders-prod"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("resolve");
    assert_eq!(target.host, Host::Tcp("db.example.net".into()));
    assert_eq!(target.port, 6432);
    assert_eq!(target.database, "orders");
    assert_eq!(target.user, "app");
    assert!(
        target.notes.iter().any(|n| n.subject == "service"),
        "using a service is worth saying: {:?}",
        target.notes
    );
}

#[test]
fn pgservice_selects_a_service_just_as_the_parameter_does() {
    let (_dir, path) = service_file("[dev]\nhost=localhost\ndbname=orders_dev\n");
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &path), ("PGSERVICE", "dev")]);

    let target = resolve(None, &ConnectionArgs::default(), &env, &config()).expect("resolve");
    assert_eq!(target.database, "orders_dev");
}

#[test]
fn a_service_sits_below_the_connection_string_and_above_the_environment() {
    let (_dir, path) = service_file("[s]\nhost=service-host\nport=6432\ndbname=service-db\n");
    let env = EnvSnapshot::from_pairs(&[
        ("PGSERVICEFILE", &path),
        ("PGHOST", "env-host"),
        ("PGPORT", "1111"),
        ("PGDATABASE", "env-db"),
    ]);

    // The connection string wins over the service.
    let target = resolve(
        Some("service=s host=string-host"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("resolve");
    assert_eq!(target.host, Host::Tcp("string-host".into()));
    // The service wins over the environment.
    assert_eq!(target.port, 6432, "the service beat PGPORT");
    assert_eq!(target.database, "service-db", "the service beat PGDATABASE");

    // And an explicit argument still wins over everything.
    let args = ConnectionArgs {
        host: Some("arg-host".into()),
        ..ConnectionArgs::default()
    };
    let target = resolve(Some("service=s"), &args, &env, &config()).expect("resolve");
    assert_eq!(target.host, Host::Tcp("arg-host".into()));
}

#[test]
fn an_unknown_service_names_the_ones_that_exist() {
    let (_dir, path) = service_file("[prod]\nhost=db\n\n[dev]\nhost=localhost\n");
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &path)]);
    let error = resolve(
        Some("service=stage"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect_err("must fail");
    let cause = error.likely_cause.expect("a cause");
    assert!(cause.contains("prod") && cause.contains("dev"), "{cause}");
}

#[test]
fn a_service_carrying_an_unsupported_security_parameter_is_refused() {
    // A service file is shared across a team, so a parameter that would
    // weaken protection must fail here exactly as it does in a URI.
    let (_dir, path) = service_file("[s]\nhost=db\ngssencmode=require\n");
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &path)]);
    let error = resolve(
        Some("service=s"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect_err("must refuse");
    assert!(error.headline.contains("gssencmode"), "{}", error.headline);
}

#[test]
fn a_password_file_supplies_the_password_when_nothing_else_does() {
    let (_dir, path) = password_file("db.example.net:5432:orders:app:from-the-file\n");
    let env = EnvSnapshot::from_pairs(&[("PGPASSFILE", &path)]);

    let target = resolve(
        Some("postgres://app@db.example.net:5432/orders"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("resolve");
    assert_eq!(
        target.password.as_ref().expect("password").expose_secret(),
        "from-the-file"
    );
    assert!(
        !format!("{target:?}").contains("from-the-file"),
        "Debug leaked the password"
    );
}

#[test]
fn an_explicit_password_beats_the_password_file() {
    let (_dir, path) = password_file("*:*:*:*:from-the-file\n");
    let env = EnvSnapshot::from_pairs(&[("PGPASSFILE", &path)]);
    let target = resolve(
        Some(&format!("postgres://app:{SECRET}@db/orders")),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("resolve");
    assert_eq!(
        target.password.as_ref().expect("password").expose_secret(),
        SECRET
    );
}

#[test]
fn a_password_file_that_matches_nothing_says_so() {
    let (_dir, path) = password_file("other:5432:other:other:nope\n");
    let env = EnvSnapshot::from_pairs(&[("PGPASSFILE", &path)]);
    let target = resolve(
        Some("postgres://app@db.example.net:5432/orders"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("resolve");
    assert!(target.password.is_none());
    assert!(
        target.notes.iter().any(|n| n.subject == "password file"),
        "a file that did not help must say so: {:?}",
        target.notes
    );
}

#[test]
fn a_synthetic_environment_never_reads_a_real_home_directory() {
    // Tests must not depend on, or be broken by, the developer's own
    // ~/.pgpass or ~/.pg_service.conf.
    let target = resolve(
        Some("postgres://app@db.example.net/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("resolve");
    assert!(target.password.is_none());
    assert!(
        !target.notes.iter().any(|n| n.subject == "password file"),
        "no real file should have been consulted: {:?}",
        target.notes
    );
}

#[test]
fn pgpassword_is_consumed_with_a_note_and_never_displayed() {
    let env = EnvSnapshot::from_pairs(&[("PGPASSWORD", SECRET)]);
    let target = resolve(None, &ConnectionArgs::default(), &env, &config()).expect("resolve");
    assert_eq!(
        target.password.as_ref().expect("password").expose_secret(),
        SECRET
    );
    assert!(target.notes.iter().any(|n| n.subject == "PGPASSWORD"));
    assert!(
        !format!("{target:?}").contains(SECRET),
        "Debug leaked the password"
    );
    assert!(!target.safe_display().contains(SECRET));
    assert!(
        !env.names().join(",").contains(SECRET),
        "names must not carry values"
    );
}

#[test]
fn uri_parsing_handles_userinfo_ipv6_sockets_and_escapes() {
    let parsed = parse_connection_string(&format!(
            "postgres://user%40corp:{SECRET}@db.example.net:6432/orders?sslmode=require&application_name=x"
        ))
        .expect("parse");
    assert_eq!(parsed["user"], "user@corp");
    assert_eq!(parsed["password"], SECRET);
    assert_eq!(parsed["host"], "db.example.net");
    assert_eq!(parsed["port"], "6432");
    assert_eq!(parsed["dbname"], "orders");
    assert_eq!(parsed["sslmode"], "require");

    let parsed = parse_connection_string("postgresql://[::1]:5433/orders").expect("ipv6");
    assert_eq!(parsed["host"], "::1");
    assert_eq!(parsed["port"], "5433");

    let parsed =
        parse_connection_string("postgresql:///orders?host=/var/run/postgresql").expect("socket");
    assert_eq!(parsed["dbname"], "orders");
    assert_eq!(parsed["host"], "/var/run/postgresql");
}

#[test]
fn keyword_value_parsing_handles_quotes_and_escapes() {
    let parsed = parse_connection_string(&format!(
        r"host=db port=5432 dbname='my db' password='{SECRET}' user=app"
    ))
    .expect("parse");
    assert_eq!(parsed["dbname"], "my db");
    assert_eq!(parsed["password"], SECRET);
    assert_eq!(parsed["user"], "app");

    let parsed = parse_connection_string(r"host = db  dbname = orders").expect("spaces");
    assert_eq!(parsed["host"], "db");
    assert_eq!(parsed["dbname"], "orders");
}

#[test]
fn a_bare_word_target_is_a_database_name_like_psql() {
    let target = resolve(
        Some("orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("resolve");
    assert_eq!(target.database, "orders");
}

#[test]
fn malformed_connection_strings_fail_with_a_next_action_and_no_secret() {
    let err = parse_connection_string(&format!("host=db password='{SECRET}"))
        .expect_err("unterminated quote");
    assert!(err.next_action.is_some());
    assert!(
        !err.to_json().to_string().contains(SECRET),
        "diagnostic leaked the secret"
    );

    assert!(parse_connection_string("postgres://h/db?x=%ZZ").is_err());
}

#[test]
fn a_socket_host_is_local_and_named_by_its_path() {
    let target = resolve(
        Some("host=/var/run/postgresql dbname=orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    );
    if crate::platform::supports_unix_sockets() {
        let target = target.expect("resolve");
        assert_eq!(
            target.host,
            Host::Socket(PathBuf::from("/var/run/postgresql"))
        );
        assert!(target.host.is_local());
        assert_eq!(target.sslmode, SslMode::Prefer);
    } else {
        assert!(target.is_err(), "platforms without sockets must say so");
    }
}

#[test]
fn environment_classification_is_explicit_never_guessed() {
    // A host called "prod" is not production unless the user says so.
    let target = resolve(
        Some("postgres://app@prod-db.example.net/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("resolve");
    assert_eq!(target.environment, Environment::Unclassified);
    assert!(!target.environment.is_production());

    let args = ConnectionArgs {
        environment: Some(Environment::parse("production").expect("parse")),
        ..ConnectionArgs::default()
    };
    let target = resolve(
        Some("postgres://app@harmless.example.net/orders"),
        &args,
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("resolve");
    assert!(target.environment.is_production());
    assert_eq!(target.environment.label(), "PROD");
}

#[test]
fn environment_labels_are_words_not_symbols() {
    for (input, label) in [
        ("local", "LOCAL"),
        ("dev", "DEV"),
        ("staging", "STAGING"),
        ("prod", "PROD"),
        ("sandbox", "SANDBOX"),
    ] {
        assert_eq!(Environment::parse(input).expect("parse").label(), label);
    }
    assert!(Environment::parse("  ").is_err());
}

#[test]
fn an_invalid_port_is_rejected_with_guidance() {
    let err = resolve(
        Some("postgres://app@host:99999/db"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("port out of range");
    assert!(err.next_action.is_some());
}

#[test]
fn target_session_attrs_parses_all_libpq_values_and_rejects_unknowns() {
    for (input, expected, canonical) in [
        ("any", TargetSessionAttrs::Any, "any"),
        (" ANY ", TargetSessionAttrs::Any, "any"),
        ("read-write", TargetSessionAttrs::ReadWrite, "read-write"),
        ("Read-Write", TargetSessionAttrs::ReadWrite, "read-write"),
        ("read-only", TargetSessionAttrs::ReadOnly, "read-only"),
        ("primary", TargetSessionAttrs::Primary, "primary"),
        ("standby", TargetSessionAttrs::Standby, "standby"),
    ] {
        let parsed = TargetSessionAttrs::parse(input).expect("valid target_session_attrs");
        assert_eq!(parsed, expected);
        assert_eq!(parsed.as_str(), canonical);
        assert!(!parsed.description().is_empty());
    }
    let err = TargetSessionAttrs::parse("prefer-standby").expect_err("must reject unknown");
    assert!(err.contains("target_session_attrs"), "{err}");
    assert!(err.contains("read-write"), "{err}");
}

#[test]
fn target_session_attrs_follows_libpq_precedence_and_object_tree_resets_to_any() {
    let (_dir, service_path) =
        service_file("[s]\nhost=db.example.net\ntarget_session_attrs=standby\n");
    let env_only = EnvSnapshot::from_pairs(&[("PGTARGETSESSIONATTRS", "read-only")]);
    let env_with_service = EnvSnapshot::from_pairs(&[
        ("PGSERVICEFILE", &service_path),
        ("PGTARGETSESSIONATTRS", "read-only"),
    ]);

    // Default is Any.
    let target = resolve(
        None,
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("default");
    assert_eq!(target.target_session_attrs, TargetSessionAttrs::Any);

    // Env applies when nothing higher sets it.
    let target = resolve(None, &ConnectionArgs::default(), &env_only, &config()).expect("env");
    assert_eq!(target.target_session_attrs, TargetSessionAttrs::ReadOnly);

    // Service beats env.
    let target = resolve(
        Some("service=s"),
        &ConnectionArgs::default(),
        &env_with_service,
        &config(),
    )
    .expect("service");
    assert_eq!(target.target_session_attrs, TargetSessionAttrs::Standby);

    // URI/kv beats service and env.
    let target = resolve(
        Some("service=s target_session_attrs=primary"),
        &ConnectionArgs::default(),
        &env_with_service,
        &config(),
    )
    .expect("kv");
    assert_eq!(target.target_session_attrs, TargetSessionAttrs::Primary);

    let uri_target = resolve(
        Some("postgres://app@db.example.net/orders?target_session_attrs=read-write"),
        &ConnectionArgs::default(),
        &env_only,
        &config(),
    )
    .expect("uri");
    assert_eq!(
        uri_target.target_session_attrs,
        TargetSessionAttrs::ReadWrite
    );
    assert!(
        !uri_target
            .notes
            .iter()
            .any(|n| n.subject == "target_session_attrs"),
        "supported key must not emit unsupported note: {:?}",
        uri_target.notes
    );

    // CLI argument beats URI, service, and env (even when CLI selects `any`).
    let cli_target = resolve(
        Some("postgres://app@db.example.net/orders?target_session_attrs=read-write"),
        &ConnectionArgs {
            target_session_attrs: Some(TargetSessionAttrs::Any),
            ..ConnectionArgs::default()
        },
        &env_only,
        &config(),
    )
    .expect("cli overrides uri");
    assert_eq!(cli_target.target_session_attrs, TargetSessionAttrs::Any);

    // Object tree is read-only and resets target_session_attrs to Any.
    let tree_target = uri_target.for_object_tree();
    assert!(tree_target.read_only);
    assert_eq!(tree_target.target_session_attrs, TargetSessionAttrs::Any);
}

#[test]
fn invalid_target_session_attrs_in_uri_service_or_env_fails_with_config_diagnostic() {
    let err = resolve(
        Some("postgres://app@db.example.net/orders?target_session_attrs=invalid"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("invalid uri target_session_attrs");
    assert_eq!(err.kind, DiagnosticKind::Config);
    assert!(err.next_action.is_some());

    let env = EnvSnapshot::from_pairs(&[("PGTARGETSESSIONATTRS", "bogus")]);
    let err = resolve(None, &ConnectionArgs::default(), &env, &config())
        .expect_err("invalid env PGTARGETSESSIONATTRS");
    assert_eq!(err.kind, DiagnosticKind::Config);

    let (_dir, service_path) = service_file("[bad]\nhost=db\ntarget_session_attrs=bogus\n");
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &service_path)]);
    let err = resolve(
        Some("service=bad"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect_err("invalid service target_session_attrs");
    assert_eq!(err.kind, DiagnosticKind::Config);
}

#[test]
fn parse_and_format_timeout_duration_handle_valid_bounds_and_errors() {
    for (input, expected) in [
        ("0", Duration::ZERO),
        ("0ms", Duration::ZERO),
        ("0s", Duration::ZERO),
        ("0M", Duration::ZERO),
        ("0h", Duration::ZERO),
        (" 30 ", Duration::from_secs(30)),
        ("500ms", Duration::from_millis(500)),
        ("500MS", Duration::from_millis(500)),
        ("15s", Duration::from_secs(15)),
        ("2M", Duration::from_secs(120)),
        ("1H", Duration::from_secs(3_600)),
        ("24h", Duration::from_secs(86_400)),
        ("86400", Duration::from_secs(86_400)),
        ("86400000ms", Duration::from_secs(86_400)),
    ] {
        assert_eq!(
            parse_timeout_duration(input).expect("valid timeout"),
            expected,
            "{input:?}"
        );
    }

    for invalid in [
        "",
        "   ",
        "-1",
        "-500ms",
        "+10s",
        "ms",
        "s",
        "abc",
        "1.5s",
        "10 s",
        "10us",
        "1d",
        "25h",
        "1441m",
        "86401",
        "86400001ms",
        "99999999999999999999999s",
    ] {
        assert!(
            parse_timeout_duration(invalid).is_err(),
            "{invalid:?} must be rejected"
        );
    }

    assert_eq!(format_timeout_duration(Duration::ZERO), "disabled");
    assert_eq!(format_timeout_duration(Duration::from_millis(100)), "100ms");
    assert_eq!(
        format_timeout_duration(Duration::from_millis(1_500)),
        "1500ms"
    );
    assert_eq!(format_timeout_duration(Duration::from_secs(30)), "30s");
    assert_eq!(format_timeout_duration(Duration::from_secs(120)), "2m");
    assert_eq!(format_timeout_duration(Duration::from_secs(3_600)), "1h");
}

#[test]
fn session_timeouts_follow_precedence_and_object_tree_bounds() {
    let (_dir, service_path) = service_file(
        "[s]\nhost=db.example.net\nstatement_timeout=20s\nlock_timeout=3s\nidle_in_transaction_session_timeout=4m\n",
    );
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &service_path)]);

    // Default config leaves all unset.
    let default_target = resolve(
        None,
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("default");
    assert!(default_target.statement_timeout.is_none());
    assert!(default_target.lock_timeout.is_none());
    assert!(default_target.idle_in_transaction_session_timeout.is_none());

    // Global config defaults apply when > 0.
    let global_cfg = ConnectionConfig {
        statement_timeout_seconds: 45,
        lock_timeout_seconds: 7,
        idle_in_transaction_session_timeout_seconds: 120,
        ..ConnectionConfig::default()
    };
    let from_global = resolve(
        None,
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &global_cfg,
    )
    .expect("global config");
    assert_eq!(from_global.statement_timeout, Some(Duration::from_secs(45)));
    assert_eq!(from_global.lock_timeout, Some(Duration::from_secs(7)));
    assert_eq!(
        from_global.idle_in_transaction_session_timeout,
        Some(Duration::from_secs(120))
    );

    // Service beats global config.
    let from_service = resolve(
        Some("service=s"),
        &ConnectionArgs::default(),
        &env,
        &global_cfg,
    )
    .expect("service");
    assert_eq!(
        from_service.statement_timeout,
        Some(Duration::from_secs(20))
    );
    assert_eq!(from_service.lock_timeout, Some(Duration::from_secs(3)));
    assert_eq!(
        from_service.idle_in_transaction_session_timeout,
        Some(Duration::from_secs(240))
    );

    // URI/kv beats service and global config, including explicit 0 (disabled).
    let from_uri = resolve(
        Some(
            "postgres://app@db.example.net/orders?statement_timeout=0&lock_timeout=500ms&idle_in_transaction_session_timeout=15s",
        ),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &global_cfg,
    )
    .expect("uri");
    assert_eq!(from_uri.statement_timeout, Some(Duration::ZERO));
    assert_eq!(from_uri.lock_timeout, Some(Duration::from_millis(500)));
    assert_eq!(
        from_uri.idle_in_transaction_session_timeout,
        Some(Duration::from_secs(15))
    );
    assert!(
        !from_uri
            .notes
            .iter()
            .any(|n| n.subject == "statement_timeout"
                || n.subject == "lock_timeout"
                || n.subject == "idle_in_transaction_session_timeout"),
        "supported timeout keys must not emit unsupported notes: {:?}",
        from_uri.notes
    );

    // Explicit CLI args beat URI, service, and global config.
    let from_cli = resolve(
        Some(
            "service=s statement_timeout=2m lock_timeout=10s idle_in_transaction_session_timeout=10m",
        ),
        &ConnectionArgs {
            statement_timeout: Some(Duration::from_millis(250)),
            lock_timeout: Some(Duration::ZERO),
            idle_in_transaction_session_timeout: Some(Duration::from_secs(30)),
            ..ConnectionArgs::default()
        },
        &env,
        &global_cfg,
    )
    .expect("cli");
    assert_eq!(from_cli.statement_timeout, Some(Duration::from_millis(250)));
    assert_eq!(from_cli.lock_timeout, Some(Duration::ZERO));
    assert_eq!(
        from_cli.idle_in_transaction_session_timeout,
        Some(Duration::from_secs(30))
    );

    // Invalid timeout in URI or service fails with Config diagnostic.
    let err = resolve(
        Some("postgres://app@db.example.net/orders?statement_timeout=-5s"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("invalid uri statement_timeout");
    assert_eq!(err.kind, DiagnosticKind::Config);

    let idle_err = resolve(
        Some("postgres://app@db.example.net/orders?idle_in_transaction_session_timeout=25h"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("invalid uri idle_in_transaction_session_timeout");
    assert_eq!(idle_err.kind, DiagnosticKind::Config);

    // Object tree enforces bounded metadata timeouts regardless of user target timeouts.
    let tree_target = from_cli.for_object_tree();
    assert_eq!(
        tree_target.statement_timeout,
        Some(DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT)
    );
    assert_eq!(
        tree_target.lock_timeout,
        Some(DEFAULT_OBJECT_TREE_LOCK_TIMEOUT)
    );
    assert!(
        tree_target.idle_in_transaction_session_timeout.is_none(),
        "object tree must not inherit user idle_in_transaction_session_timeout"
    );
}

#[test]
fn multi_host_and_multi_port_resolve_across_uri_kv_service_env_and_cli() {
    // URI with explicit per-host ports.
    let uri = resolve(
        Some("postgres://app@h1:5432,h2:5433/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("uri multi-host");
    assert_eq!(
        uri.endpoints,
        vec![
            Endpoint {
                host: Host::Tcp("h1".into()),
                port: 5432,
            },
            Endpoint {
                host: Host::Tcp("h2".into()),
                port: 5433,
            },
        ]
    );
    assert_eq!(uri.host, Host::Tcp("h1".into()));
    assert_eq!(uri.port, 5432);
    assert_eq!(uri.safe_display(), "app@h1:5432,h2:5433/orders");

    // URI without ports defaults all endpoints to 5432, and mixed ports default omitted ones.
    let no_ports = resolve(
        Some("postgres://app@h1,h2/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("uri without ports");
    assert_eq!(
        no_ports.endpoints,
        vec![
            Endpoint {
                host: Host::Tcp("h1".into()),
                port: 5432,
            },
            Endpoint {
                host: Host::Tcp("h2".into()),
                port: 5432,
            },
        ]
    );

    let mixed_ports = resolve(
        Some("postgres://app@h1:5433,h2/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("uri mixed ports");
    assert_eq!(
        mixed_ports.endpoints,
        vec![
            Endpoint {
                host: Host::Tcp("h1".into()),
                port: 5433,
            },
            Endpoint {
                host: Host::Tcp("h2".into()),
                port: 5432,
            },
        ]
    );

    // Bracketed IPv6 multi-host URI.
    let ipv6 = resolve(
        Some("postgresql://app@[::1]:5432,[::1]:5433/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("ipv6 multi-host");
    assert_eq!(
        ipv6.endpoints,
        vec![
            Endpoint {
                host: Host::Tcp("::1".into()),
                port: 5432,
            },
            Endpoint {
                host: Host::Tcp("::1".into()),
                port: 5433,
            },
        ]
    );
    assert_eq!(ipv6.sslmode, SslMode::Prefer);

    // Keyword/value with matching ports and single port broadcast.
    let kv = resolve(
        Some("host=h1,h2 port=5432,5433 dbname=orders user=app"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("kv multi-host");
    assert_eq!(kv.endpoints.len(), 2);
    assert_eq!(kv.endpoints[1].port, 5433);

    let kv_single_port = resolve(
        Some("host=h1,h2 port=6432 dbname=orders user=app"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("kv single port broadcast");
    assert_eq!(kv_single_port.endpoints[0].port, 6432);
    assert_eq!(kv_single_port.endpoints[1].port, 6432);

    // pg_service.conf and PGHOST/PGPORT.
    let (_dir, service_path) =
        service_file("[cluster]\nhost=s1,s2\nport=6432,6433\ndbname=orders\n");
    let svc_env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &service_path)]);
    let svc = resolve(
        Some("service=cluster"),
        &ConnectionArgs::default(),
        &svc_env,
        &config(),
    )
    .expect("service multi-host");
    assert_eq!(
        svc.endpoints[0],
        Endpoint {
            host: Host::Tcp("s1".into()),
            port: 6432
        }
    );
    assert_eq!(
        svc.endpoints[1],
        Endpoint {
            host: Host::Tcp("s2".into()),
            port: 6433
        }
    );

    let env = EnvSnapshot::from_pairs(&[("PGHOST", "e1,e2"), ("PGPORT", "7432,7433")]);
    let from_env = resolve(None, &ConnectionArgs::default(), &env, &config()).expect("env");
    assert_eq!(
        from_env.endpoints[0],
        Endpoint {
            host: Host::Tcp("e1".into()),
            port: 7432
        }
    );
    assert_eq!(
        from_env.endpoints[1],
        Endpoint {
            host: Host::Tcp("e2".into()),
            port: 7433
        }
    );

    // CLI --host and --port override URI/env.
    let cli = resolve(
        Some("postgres://app@h1:5432,h2:5433/orders"),
        &ConnectionArgs {
            host: Some("c1,c2".into()),
            port: Some(8432),
            ..ConnectionArgs::default()
        },
        &env,
        &config(),
    )
    .expect("cli overrides");
    assert_eq!(
        cli.endpoints,
        vec![
            Endpoint {
                host: Host::Tcp("c1".into()),
                port: 8432,
            },
            Endpoint {
                host: Host::Tcp("c2".into()),
                port: 8432,
            },
        ]
    );
}

#[test]
fn multi_host_validation_rejects_mismatched_ports_empty_segments_and_too_many_hosts() {
    for bad in [
        "postgres://app@h1,,h2/orders",
        "postgres://app@h1,/orders",
        "postgres://app@,h2/orders",
        "postgres://app@h1:,h2:5432/orders",
        "host=h1,,h2",
        "host=h1,h2 port=5432,5433,5434",
        "host=h1 port=5432,5433",
        "host=h1,h2 port=5432,0",
        "host=h1,h2 port=5432,",
    ] {
        let err = resolve(
            Some(bad),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &config(),
        )
        .expect_err(&format!("must reject {bad}"));
        assert_eq!(err.kind, DiagnosticKind::Config, "{bad}: {err:?}");
    }

    let empty_cli = resolve(
        None,
        &ConnectionArgs {
            host: Some(String::new()),
            ..ConnectionArgs::default()
        },
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("empty CLI host must fail");
    assert_eq!(empty_cli.kind, DiagnosticKind::Config);

    let max_hosts = (1..=MAX_ENDPOINTS)
        .map(|i| format!("h{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let ok = resolve(
        Some(&format!("host={max_hosts}")),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("MAX_ENDPOINTS hosts allowed");
    assert_eq!(ok.endpoints.len(), MAX_ENDPOINTS);

    let too_many = (1..=MAX_ENDPOINTS + 1)
        .map(|i| format!("h{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let err = resolve(
        Some(&format!("host={too_many}")),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect_err("> MAX_ENDPOINTS hosts must fail");
    assert_eq!(err.kind, DiagnosticKind::Config);
}

#[test]
fn multi_host_defaults_sslmode_to_verify_full_if_any_host_is_remote() {
    let all_local = resolve(
        Some("postgres://app@localhost,127.0.0.1,[::1]/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("all local");
    assert_eq!(all_local.sslmode, SslMode::Prefer);

    let mixed_remote = resolve(
        Some("postgres://app@localhost,db.example.net/orders"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("mixed remote");
    assert_eq!(mixed_remote.sslmode, SslMode::VerifyFull);
    assert!(mixed_remote.notes.iter().any(|n| n.subject == "sslmode"));
}

#[test]
fn candidate_targets_reconsult_pgpass_per_endpoint_unless_explicit_password_supplied() {
    let (_dir, path) = password_file(
        "h1:5432:orders:app:pw-one\n\
         h2:5433:orders:app:pw-two\n",
    );
    let env = EnvSnapshot::from_pairs(&[("PGPASSFILE", &path)]);
    let target = resolve(
        Some("postgres://app@h1:5432,h2:5433,h3:5434/orders"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("resolve");

    let candidates = target.candidate_targets();
    assert_eq!(candidates.len(), 3);
    assert_eq!(
        candidates[0]
            .password
            .as_ref()
            .expect("h1 pw")
            .expose_secret(),
        "pw-one"
    );
    assert_eq!(
        candidates[1]
            .password
            .as_ref()
            .expect("h2 pw")
            .expose_secret(),
        "pw-two"
    );
    assert!(candidates[2].password.is_none());
    assert_eq!(candidates[1].safe_display(), "app@h2:5433/orders");
    assert_eq!(candidates[1].endpoints.len(), 1);

    // Explicit password (from URI / PGPASSWORD / prompt) overrides .pgpass for all candidates.
    let prompted = target.with_password(SecretString::from(SECRET.to_owned()));
    let prompted_candidates = prompted.candidate_targets();
    for candidate in &prompted_candidates {
        assert_eq!(
            candidate
                .password
                .as_ref()
                .expect("explicit pw")
                .expose_secret(),
            SECRET
        );
    }

    // Object tree stays pinned to one endpoint and resets target_session_attrs.
    let pinned_tree = target.for_endpoint(&target.endpoints[1]).for_object_tree();
    assert_eq!(pinned_tree.host, Host::Tcp("h2".into()));
    assert_eq!(pinned_tree.port, 5433);
    assert_eq!(pinned_tree.endpoints.len(), 1);
    assert_eq!(pinned_tree.target_session_attrs, TargetSessionAttrs::Any);
    assert_eq!(
        pinned_tree
            .password
            .as_ref()
            .expect("h2 tree pw")
            .expose_secret(),
        "pw-two"
    );

    // for_database preserves endpoints and password.
    let scratch = target.for_database("orders_scratch");
    assert_eq!(scratch.database, "orders_scratch");
    assert_eq!(scratch.endpoints.len(), 3);
}

#[test]
fn search_path_parser_quotes_safely_and_enforces_bounds() {
    assert_eq!(
        parse_search_path("\"$user\", analytics, public").expect("standard search_path"),
        vec![
            "$user".to_owned(),
            "analytics".to_owned(),
            "public".to_owned()
        ]
    );
    assert_eq!(
        parse_search_path("$user, \"my,schema\", \"weird\"\"name\"").expect("quoted search_path"),
        vec![
            "$user".to_owned(),
            "my,schema".to_owned(),
            "weird\"name".to_owned()
        ]
    );

    // PostgreSQL folds a name that is not quoted.
    assert_eq!(
        parse_search_path("Sales, \"Sales\"").expect("two names"),
        vec!["sales".to_owned(), "Sales".to_owned()]
    );

    // SQL injection payload stays safely inside a single quoted identifier.
    let injected = parse_search_path("public; drop table users; --").expect("quoted safely");
    assert_eq!(injected, vec!["public; drop table users; --".to_owned()]);
    assert_eq!(
        format_set_search_path_sql(&injected),
        "SET search_path TO \"public; drop table users; --\""
    );
    assert_eq!(
        format_set_search_path_sql(&["$user".to_owned(), "public".to_owned()]),
        "SET search_path TO \"$user\", \"public\""
    );

    // Rejects empty, empty segments, unclosed quotes, NUL/control, and > MAX_SEARCH_PATH_SCHEMAS.
    for bad in [
        "",
        "   ",
        "a,,b",
        ",public",
        "public,",
        "\"unclosed",
        "a\0b",
        "a\nb",
        "\"\"",
    ] {
        assert!(parse_search_path(bad).is_err(), "{bad:?} must fail");
    }
    let too_many = (0..=MAX_SEARCH_PATH_SCHEMAS)
        .map(|i| format!("s{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    assert!(parse_search_path(&too_many).is_err());

    // URI/service/CLI precedence and object-tree isolation.
    let (_dir, service_path) = service_file("[sp]\nhost=db.example.net\nsearch_path=svc, public\n");
    let env = EnvSnapshot::from_pairs(&[("PGSERVICEFILE", &service_path)]);
    let from_service = resolve(
        Some("service=sp"),
        &ConnectionArgs::default(),
        &env,
        &config(),
    )
    .expect("service search_path");
    assert_eq!(
        from_service.search_path,
        Some(vec!["svc".to_owned(), "public".to_owned()])
    );

    let from_uri = resolve(
        Some("postgres://app@db.example.net/orders?search_path=reporting,public"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config(),
    )
    .expect("uri search_path");
    assert_eq!(
        from_uri.search_path,
        Some(vec!["reporting".to_owned(), "public".to_owned()])
    );
    assert!(
        !from_uri.notes.iter().any(|n| n.subject == "search_path"),
        "supported search_path must not emit unsupported note"
    );
    assert!(from_uri.for_object_tree().search_path.is_none());
}

#[test]
fn live_session_timeout_and_readonly_sql_helpers_stay_bounded_and_round_trip() {
    assert_eq!(
        SessionTimeoutKind::Statement.format_set_sql(Duration::from_millis(500)),
        "SET statement_timeout = 500"
    );
    assert_eq!(
        SessionTimeoutKind::Lock.format_set_sql(Duration::from_secs(5)),
        "SET lock_timeout = 5000"
    );
    assert_eq!(
        SessionTimeoutKind::IdleInTransaction.format_set_sql(Duration::ZERO),
        "SET idle_in_transaction_session_timeout = 0"
    );
    assert_eq!(
        SessionTimeoutKind::Statement.format_set_sql(Duration::from_secs(100_000)),
        "SET statement_timeout = 86400000"
    );

    assert_eq!(format_timeout_input(None), "0");
    assert_eq!(format_timeout_input(Some(Duration::ZERO)), "0");
    for d in [
        Duration::from_millis(250),
        Duration::from_secs(30),
        Duration::from_secs(300),
        Duration::from_secs(3_600),
    ] {
        let text = format_timeout_input(Some(d));
        assert_eq!(parse_timeout_duration(&text), Ok(d));
    }

    assert_eq!(
        format_set_read_only_sql(true),
        "SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY"
    );
    assert_eq!(
        format_set_read_only_sql(false),
        "SET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE"
    );
}

#[test]
fn timezone_and_application_name_validators_enforce_postgresql_bounds() {
    assert_eq!(parse_timezone_input(""), Ok(None));
    assert_eq!(parse_timezone_input("  default "), Ok(None));
    assert_eq!(parse_timezone_input("RESET"), Ok(None));
    assert_eq!(
        parse_timezone_input("  America/New_York "),
        Ok(Some("America/New_York".to_owned()))
    );
    assert_eq!(parse_timezone_input("UTC+2"), Ok(Some("UTC+2".to_owned())));
    assert!(parse_timezone_input("bad\0tz").is_err());
    assert!(parse_timezone_input("America/New;DROP").is_err());
    assert!(parse_timezone_input(&"A".repeat(MAX_TIMEZONE_BYTES + 1)).is_err());

    assert_eq!(validate_application_name_input(""), Ok(None));
    assert_eq!(validate_application_name_input(" default "), Ok(None));
    assert_eq!(validate_application_name_input("reset"), Ok(None));
    assert_eq!(
        validate_application_name_input("  ignatius-prod-01 "),
        Ok(Some("ignatius-prod-01".to_owned()))
    );
    let max_app = "a".repeat(MAX_APPLICATION_NAME_BYTES);
    assert_eq!(validate_application_name_input(&max_app), Ok(Some(max_app)));
    assert!(validate_application_name_input(&"a".repeat(MAX_APPLICATION_NAME_BYTES + 1)).is_err());
    assert!(validate_application_name_input("ignatius\0").is_err());
    assert!(validate_application_name_input("ignatius\u{00e9}").is_err());
}

#[test]
fn role_and_work_mem_validators_enforce_postgresql_bounds_and_normalization() {
    assert_eq!(parse_role_name_input(""), Ok(None));
    assert_eq!(parse_role_name_input("  none "), Ok(None));
    assert_eq!(parse_role_name_input("default"), Ok(None));
    assert_eq!(parse_role_name_input("RESET"), Ok(None));
    assert_eq!(
        parse_role_name_input("  readonly_analyst "),
        Ok(Some("readonly_analyst".to_owned()))
    );
    let max_role = "r".repeat(MAX_ROLE_NAME_BYTES);
    assert_eq!(parse_role_name_input(&max_role), Ok(Some(max_role)));
    assert!(parse_role_name_input(&"r".repeat(MAX_ROLE_NAME_BYTES + 1)).is_err());
    assert!(parse_role_name_input("bad\0role").is_err());
    assert!(parse_role_name_input("bad\nrole").is_err());

    assert_eq!(parse_work_mem_input(""), Ok(None));
    assert_eq!(parse_work_mem_input(" default "), Ok(None));
    assert_eq!(parse_work_mem_input("RESET"), Ok(None));
    assert_eq!(parse_work_mem_input("64"), Ok(Some("64kB".to_owned())));
    assert_eq!(parse_work_mem_input("4096kb"), Ok(Some("4MB".to_owned())));
    assert_eq!(
        parse_work_mem_input(" 256 mb "),
        Ok(Some("256MB".to_owned()))
    );
    assert_eq!(parse_work_mem_input("1024MB"), Ok(Some("1GB".to_owned())));
    assert_eq!(parse_work_mem_input("16gb"), Ok(Some("16GB".to_owned())));
    assert!(parse_work_mem_input("63kB").is_err());
    assert!(parse_work_mem_input("0MB").is_err());
    assert!(parse_work_mem_input("17GB").is_err());
    assert!(parse_work_mem_input("64TB").is_err());
    assert!(parse_work_mem_input("-64MB").is_err());
    assert!(parse_work_mem_input("bad\0mem").is_err());
}

#[test]
fn planner_guc_validators_normalize_aliases_and_enforce_bounds() {
    assert_eq!(SessionPlannerGuc::Jit.parse_input(""), Ok(None));
    assert_eq!(SessionPlannerGuc::Jit.parse_input(" default "), Ok(None));
    assert_eq!(SessionPlannerGuc::Jit.parse_input("RESET"), Ok(None));
    assert_eq!(
        SessionPlannerGuc::Jit.parse_input("true"),
        Ok(Some("on".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::EnableSeqscan.parse_input("FALSE"),
        Ok(Some("off".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::EnableSeqscan.parse_input("1"),
        Ok(Some("on".to_owned()))
    );
    assert!(
        SessionPlannerGuc::EnableSeqscan
            .parse_input("maybe")
            .is_err()
    );
    assert!(SessionPlannerGuc::Jit.parse_input("bad\0jit").is_err());

    assert_eq!(SessionPlannerGuc::ParallelWorkers.parse_input(""), Ok(None));
    assert_eq!(
        SessionPlannerGuc::ParallelWorkers.parse_input("0"),
        Ok(Some("0".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ParallelWorkers.parse_input("64"),
        Ok(Some("64".to_owned()))
    );
    assert!(
        SessionPlannerGuc::ParallelWorkers
            .parse_input("65")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::ParallelWorkers
            .parse_input("-1")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::ParallelWorkers
            .parse_input("2\nworkers")
            .is_err()
    );

    assert_eq!(
        SessionPlannerGuc::EnableIndexscan.parse_input("OFF"),
        Ok(Some("off".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::EnableHashjoin.parse_input("0"),
        Ok(Some("off".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::EnableNestloop.parse_input("yes"),
        Ok(Some("on".to_owned()))
    );
    assert!(
        SessionPlannerGuc::EnableHashjoin
            .parse_input("sometimes")
            .is_err()
    );

    assert_eq!(SessionPlannerGuc::RandomPageCost.parse_input(""), Ok(None));
    assert_eq!(
        SessionPlannerGuc::RandomPageCost.parse_input(" reset "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::RandomPageCost.parse_input("1.100"),
        Ok(Some("1.1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::RandomPageCost.parse_input("4.0"),
        Ok(Some("4".to_owned()))
    );
    assert!(
        SessionPlannerGuc::RandomPageCost
            .parse_input("0.05")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::RandomPageCost
            .parse_input("100.1")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::RandomPageCost
            .parse_input("nan")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::RandomPageCost
            .parse_input("1\n")
            .is_err()
    );

    assert_eq!(
        SessionPlannerGuc::EnableBitmapscan.parse_input("FALSE"),
        Ok(Some("off".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::EnableMergejoin.parse_input("yes"),
        Ok(Some("on".to_owned()))
    );
    assert!(
        SessionPlannerGuc::EnableBitmapscan
            .parse_input("maybe")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::EnableMergejoin
            .parse_input("on\n")
            .is_err()
    );

    assert_eq!(
        SessionPlannerGuc::MaintenanceWorkMem.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::MaintenanceWorkMem.parse_input("256mb"),
        Ok(Some("256MB".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::MaintenanceWorkMem.parse_input("2048kB"),
        Ok(Some("2MB".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::MaintenanceWorkMem.parse_input("64GB"),
        Ok(Some("64GB".to_owned()))
    );
    assert!(
        SessionPlannerGuc::MaintenanceWorkMem
            .parse_input("512kB")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::MaintenanceWorkMem
            .parse_input("65GB")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::MaintenanceWorkMem
            .parse_input("abc")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::MaintenanceWorkMem
            .parse_input("64MB\0")
            .is_err()
    );

    assert_eq!(
        SessionPlannerGuc::EffectiveCacheSize.parse_input(" RESET "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::EffectiveCacheSize.parse_input("4096mb"),
        Ok(Some("4GB".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::EffectiveCacheSize.parse_input("1024GB"),
        Ok(Some("1024GB".to_owned()))
    );
    assert!(
        SessionPlannerGuc::EffectiveCacheSize
            .parse_input("512kB")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::EffectiveCacheSize
            .parse_input("1025GB")
            .is_err()
    );
    assert!(
        SessionPlannerGuc::EffectiveCacheSize
            .parse_input("1TB")
            .is_err()
    );

    assert_eq!(
        SessionPlannerGuc::EnableIndexonlyscan.guc_name(),
        "enable_indexonlyscan"
    );
    assert_eq!(SessionPlannerGuc::EnableSort.guc_name(), "enable_sort");
    assert_eq!(
        SessionPlannerGuc::EnableHashagg.guc_name(),
        "enable_hashagg"
    );
    assert_eq!(SessionPlannerGuc::SeqPageCost.guc_name(), "seq_page_cost");
    assert_eq!(
        SessionPlannerGuc::EnableIndexonlyscan.prompt_label(),
        "Index-only scan: "
    );
    assert_eq!(SessionPlannerGuc::EnableSort.prompt_label(), "Sort: ");
    assert_eq!(
        SessionPlannerGuc::EnableHashagg.prompt_label(),
        "Hash agg: "
    );
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.prompt_label(),
        "Seq page cost: "
    );
    assert_eq!(
        SessionPlannerGuc::EnableIndexonlyscan.prompt_title(),
        "Set enable_indexonlyscan"
    );
    assert_eq!(
        SessionPlannerGuc::EnableSort.prompt_title(),
        "Set enable_sort"
    );
    assert_eq!(
        SessionPlannerGuc::EnableHashagg.prompt_title(),
        "Set enable_hashagg"
    );
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.prompt_title(),
        "Set seq_page_cost"
    );

    for kind in [
        SessionPlannerGuc::EnableIndexonlyscan,
        SessionPlannerGuc::EnableSort,
        SessionPlannerGuc::EnableHashagg,
    ] {
        assert_eq!(kind.parse_input("true"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("0"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert!(kind.parse_input("maybe").is_err());
        assert!(kind.parse_input("off\0").is_err());
    }

    assert_eq!(SessionPlannerGuc::SeqPageCost.parse_input(""), Ok(None));
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.parse_input("0.1"),
        Ok(Some("0.1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.parse_input("2.5000"),
        Ok(Some("2.5".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::SeqPageCost.parse_input("100.0"),
        Ok(Some("100".to_owned()))
    );
    for bad in ["0", "0.05", "100.1", "NaN", "inf", "-1", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::SeqPageCost.parse_input(bad).is_err(),
            "seq_page_cost should reject {bad:?}"
        );
    }
}

#[test]
fn session_material_memoize_incremental_sort_and_join_collapse_validate_cleanly() {
    assert_eq!(
        SessionPlannerGuc::EnableMaterial.guc_name(),
        "enable_material"
    );
    assert_eq!(
        SessionPlannerGuc::EnableMemoize.guc_name(),
        "enable_memoize"
    );
    assert_eq!(
        SessionPlannerGuc::EnableIncrementalSort.guc_name(),
        "enable_incremental_sort"
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.guc_name(),
        "join_collapse_limit"
    );
    assert_eq!(
        SessionPlannerGuc::EnableMaterial.prompt_label(),
        "Materialize: "
    );
    assert_eq!(SessionPlannerGuc::EnableMemoize.prompt_label(), "Memoize: ");
    assert_eq!(
        SessionPlannerGuc::EnableIncrementalSort.prompt_label(),
        "Incremental sort: "
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.prompt_label(),
        "Join collapse: "
    );
    assert_eq!(
        SessionPlannerGuc::EnableMaterial.prompt_title(),
        "Set enable_material"
    );
    assert_eq!(
        SessionPlannerGuc::EnableMemoize.prompt_title(),
        "Set enable_memoize"
    );
    assert_eq!(
        SessionPlannerGuc::EnableIncrementalSort.prompt_title(),
        "Set enable_incremental_sort"
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.prompt_title(),
        "Set join_collapse_limit"
    );

    for kind in [
        SessionPlannerGuc::EnableMaterial,
        SessionPlannerGuc::EnableMemoize,
        SessionPlannerGuc::EnableIncrementalSort,
    ] {
        assert_eq!(kind.parse_input("ON"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("false"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert!(kind.parse_input("invalid").is_err());
        assert!(kind.parse_input("on\0").is_err());
    }

    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.parse_input("1"),
        Ok(Some("1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::JoinCollapseLimit.parse_input("1000"),
        Ok(Some("1000".to_owned()))
    );
    for bad in ["0", "1001", "-1", "8.5", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::JoinCollapseLimit
                .parse_input(bad)
                .is_err(),
            "join_collapse_limit should reject {bad:?}"
        );
    }
}

#[test]
fn gathermerge_parallel_hash_partition_pruning_and_from_collapse_gucs_validate_inputs() {
    assert_eq!(
        SessionPlannerGuc::EnableGathermerge.guc_name(),
        "enable_gathermerge"
    );
    assert_eq!(
        SessionPlannerGuc::EnableParallelHash.guc_name(),
        "enable_parallel_hash"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionPruning.guc_name(),
        "enable_partition_pruning"
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.guc_name(),
        "from_collapse_limit"
    );
    assert_eq!(
        SessionPlannerGuc::EnableGathermerge.label(),
        "enable_gathermerge"
    );
    assert_eq!(
        SessionPlannerGuc::EnableParallelHash.label(),
        "enable_parallel_hash"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionPruning.label(),
        "enable_partition_pruning"
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.label(),
        "from_collapse_limit"
    );
    assert_eq!(
        SessionPlannerGuc::EnableGathermerge.prompt_label(),
        "Gather merge: "
    );
    assert_eq!(
        SessionPlannerGuc::EnableParallelHash.prompt_label(),
        "Parallel hash: "
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionPruning.prompt_label(),
        "Partition pruning: "
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.prompt_label(),
        "From collapse: "
    );
    assert_eq!(
        SessionPlannerGuc::EnableGathermerge.prompt_title(),
        "Set enable_gathermerge"
    );
    assert_eq!(
        SessionPlannerGuc::EnableParallelHash.prompt_title(),
        "Set enable_parallel_hash"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionPruning.prompt_title(),
        "Set enable_partition_pruning"
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.prompt_title(),
        "Set from_collapse_limit"
    );

    for kind in [
        SessionPlannerGuc::EnableGathermerge,
        SessionPlannerGuc::EnableParallelHash,
        SessionPlannerGuc::EnablePartitionPruning,
    ] {
        assert_eq!(kind.parse_input("ON"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("false"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input("1"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("0"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
        assert!(kind.parse_input("maybe").is_err());
        assert!(kind.parse_input("on\0").is_err());
    }

    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.parse_input("1"),
        Ok(Some("1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::FromCollapseLimit.parse_input("1000"),
        Ok(Some("1000".to_owned()))
    );
    for bad in ["0", "1001", "-1", "8.5", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::FromCollapseLimit
                .parse_input(bad)
                .is_err(),
            "from_collapse_limit should reject {bad:?}"
        );
    }
}

#[test]
fn parallel_append_partitionwise_and_geqo_threshold_gucs_validate_inputs() {
    assert_eq!(
        SessionPlannerGuc::EnableParallelAppend.guc_name(),
        "enable_parallel_append"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseJoin.guc_name(),
        "enable_partitionwise_join"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseAggregate.guc_name(),
        "enable_partitionwise_aggregate"
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.guc_name(),
        "geqo_threshold"
    );

    assert_eq!(
        SessionPlannerGuc::EnableParallelAppend.label(),
        "enable_parallel_append"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseJoin.label(),
        "enable_partitionwise_join"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseAggregate.label(),
        "enable_partitionwise_aggregate"
    );
    assert_eq!(SessionPlannerGuc::GeqoThreshold.label(), "geqo_threshold");

    assert_eq!(
        SessionPlannerGuc::EnableParallelAppend.prompt_label(),
        "Parallel append: "
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseJoin.prompt_label(),
        "Partitionwise join: "
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseAggregate.prompt_label(),
        "Partitionwise agg: "
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.prompt_label(),
        "GEQO threshold: "
    );

    assert_eq!(
        SessionPlannerGuc::EnableParallelAppend.prompt_title(),
        "Set enable_parallel_append"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseJoin.prompt_title(),
        "Set enable_partitionwise_join"
    );
    assert_eq!(
        SessionPlannerGuc::EnablePartitionwiseAggregate.prompt_title(),
        "Set enable_partitionwise_aggregate"
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.prompt_title(),
        "Set geqo_threshold"
    );

    for kind in [
        SessionPlannerGuc::EnableParallelAppend,
        SessionPlannerGuc::EnablePartitionwiseJoin,
        SessionPlannerGuc::EnablePartitionwiseAggregate,
    ] {
        assert_eq!(kind.parse_input("ON"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("false"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input("1"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("0"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
        assert!(kind.parse_input("maybe").is_err());
        assert!(kind.parse_input("on\0").is_err());
    }

    assert_eq!(SessionPlannerGuc::GeqoThreshold.parse_input(""), Ok(None));
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.parse_input("2"),
        Ok(Some("2".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.parse_input("12"),
        Ok(Some("12".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoThreshold.parse_input("1000"),
        Ok(Some("1000".to_owned()))
    );
    for bad in ["0", "1", "1001", "-1", "12.5", "abc", "2\n", "2\0"] {
        assert!(
            SessionPlannerGuc::GeqoThreshold.parse_input(bad).is_err(),
            "geqo_threshold should reject {bad:?}"
        );
    }
}

#[test]
fn tidscan_async_append_geqo_and_statistics_target_planner_guc_validate_and_label() {
    assert_eq!(
        SessionPlannerGuc::EnableTidscan.guc_name(),
        "enable_tidscan"
    );
    assert_eq!(
        SessionPlannerGuc::EnableAsyncAppend.guc_name(),
        "enable_async_append"
    );
    assert_eq!(SessionPlannerGuc::Geqo.guc_name(), "geqo");
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.guc_name(),
        "default_statistics_target"
    );

    assert_eq!(SessionPlannerGuc::EnableTidscan.label(), "enable_tidscan");
    assert_eq!(
        SessionPlannerGuc::EnableAsyncAppend.label(),
        "enable_async_append"
    );
    assert_eq!(SessionPlannerGuc::Geqo.label(), "geqo");
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.label(),
        "default_statistics_target"
    );

    assert_eq!(
        SessionPlannerGuc::EnableTidscan.prompt_label(),
        "TID scan: "
    );
    assert_eq!(
        SessionPlannerGuc::EnableAsyncAppend.prompt_label(),
        "Async append: "
    );
    assert_eq!(SessionPlannerGuc::Geqo.prompt_label(), "GEQO: ");
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.prompt_label(),
        "Stats target: "
    );

    assert_eq!(
        SessionPlannerGuc::EnableTidscan.prompt_title(),
        "Set enable_tidscan"
    );
    assert_eq!(
        SessionPlannerGuc::EnableAsyncAppend.prompt_title(),
        "Set enable_async_append"
    );
    assert_eq!(SessionPlannerGuc::Geqo.prompt_title(), "Set geqo");
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.prompt_title(),
        "Set default_statistics_target"
    );

    for kind in [
        SessionPlannerGuc::EnableTidscan,
        SessionPlannerGuc::EnableAsyncAppend,
        SessionPlannerGuc::Geqo,
    ] {
        assert_eq!(kind.parse_input("ON"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("false"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input("1"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("0"), Ok(Some("off".to_owned())));
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
        assert!(kind.parse_input("maybe").is_err());
        assert!(kind.parse_input("on\0").is_err());
    }

    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.parse_input("1"),
        Ok(Some("1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.parse_input("100"),
        Ok(Some("100".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::DefaultStatisticsTarget.parse_input("10000"),
        Ok(Some("10000".to_owned()))
    );
    for bad in ["0", "10001", "-1", "100.5", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::DefaultStatisticsTarget
                .parse_input(bad)
                .is_err(),
            "default_statistics_target should reject {bad:?}"
        );
    }
}

#[test]
fn plan_cache_constraint_exclusion_parallel_leader_and_hash_mem_gucs_validate_and_label() {
    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.guc_name(),
        "plan_cache_mode"
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.guc_name(),
        "constraint_exclusion"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.guc_name(),
        "parallel_leader_participation"
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.guc_name(),
        "hash_mem_multiplier"
    );

    assert_eq!(SessionPlannerGuc::PlanCacheMode.label(), "plan_cache_mode");
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.label(),
        "constraint_exclusion"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.label(),
        "parallel_leader_participation"
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.label(),
        "hash_mem_multiplier"
    );

    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.prompt_label(),
        "Plan cache mode: "
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.prompt_label(),
        "Constraint exclusion: "
    );
    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.prompt_label(),
        "Parallel leader: "
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.prompt_label(),
        "Hash mem mult: "
    );

    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.prompt_title(),
        "Set plan_cache_mode"
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.prompt_title(),
        "Set constraint_exclusion"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.prompt_title(),
        "Set parallel_leader_participation"
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.prompt_title(),
        "Set hash_mem_multiplier"
    );

    assert_eq!(SessionPlannerGuc::PlanCacheMode.parse_input(""), Ok(None));
    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.parse_input(" AUTO "),
        Ok(Some("auto".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.parse_input("Force_Generic_Plan"),
        Ok(Some("force_generic_plan".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::PlanCacheMode.parse_input("force_custom_plan"),
        Ok(Some("force_custom_plan".to_owned()))
    );
    for bad in ["custom", "on", "auto\n", "auto\0"] {
        assert!(
            SessionPlannerGuc::PlanCacheMode.parse_input(bad).is_err(),
            "plan_cache_mode should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.parse_input("default"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.parse_input("RESET"),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.parse_input("PARTITION"),
        Ok(Some("partition".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.parse_input("ON"),
        Ok(Some("on".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ConstraintExclusion.parse_input("off"),
        Ok(Some("off".to_owned()))
    );
    for bad in ["all", "partition\n", "on\0"] {
        assert!(
            SessionPlannerGuc::ConstraintExclusion
                .parse_input(bad)
                .is_err(),
            "constraint_exclusion should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.parse_input("OFF"),
        Ok(Some("off".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ParallelLeaderParticipation.parse_input("1"),
        Ok(Some("on".to_owned()))
    );
    assert!(
        SessionPlannerGuc::ParallelLeaderParticipation
            .parse_input("maybe")
            .is_err()
    );

    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.parse_input(""),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.parse_input(" default "),
        Ok(None)
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.parse_input("1"),
        Ok(Some("1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.parse_input("4.5000"),
        Ok(Some("4.5".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::HashMemMultiplier.parse_input("1000"),
        Ok(Some("1000".to_owned()))
    );
    for bad in ["0.99", "1000.1", "-1", "abc", "2\n", "2\0"] {
        assert!(
            SessionPlannerGuc::HashMemMultiplier
                .parse_input(bad)
                .is_err(),
            "hash_mem_multiplier should reject {bad:?}"
        );
    }
}

#[test]
fn session_cpu_tuple_parallel_costs_and_jit_above_cost_validate_bounds_and_reset() {
    assert_eq!(SessionPlannerGuc::CpuTupleCost.guc_name(), "cpu_tuple_cost");
    assert_eq!(
        SessionPlannerGuc::ParallelSetupCost.guc_name(),
        "parallel_setup_cost"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelTupleCost.guc_name(),
        "parallel_tuple_cost"
    );
    assert_eq!(SessionPlannerGuc::JitAboveCost.guc_name(), "jit_above_cost");

    assert_eq!(SessionPlannerGuc::CpuTupleCost.label(), "cpu_tuple_cost");
    assert_eq!(
        SessionPlannerGuc::ParallelSetupCost.label(),
        "parallel_setup_cost"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelTupleCost.label(),
        "parallel_tuple_cost"
    );
    assert_eq!(SessionPlannerGuc::JitAboveCost.label(), "jit_above_cost");

    assert_eq!(
        SessionPlannerGuc::CpuTupleCost.prompt_label(),
        "CPU tuple cost: "
    );
    assert_eq!(
        SessionPlannerGuc::ParallelSetupCost.prompt_label(),
        "Parallel setup cost: "
    );
    assert_eq!(
        SessionPlannerGuc::ParallelTupleCost.prompt_label(),
        "Parallel tuple cost: "
    );
    assert_eq!(
        SessionPlannerGuc::JitAboveCost.prompt_label(),
        "JIT above cost: "
    );

    assert_eq!(
        SessionPlannerGuc::CpuTupleCost.prompt_title(),
        "Set cpu_tuple_cost"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelSetupCost.prompt_title(),
        "Set parallel_setup_cost"
    );
    assert_eq!(
        SessionPlannerGuc::ParallelTupleCost.prompt_title(),
        "Set parallel_tuple_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitAboveCost.prompt_title(),
        "Set jit_above_cost"
    );

    for kind in [
        SessionPlannerGuc::CpuTupleCost,
        SessionPlannerGuc::ParallelSetupCost,
        SessionPlannerGuc::ParallelTupleCost,
        SessionPlannerGuc::JitAboveCost,
    ] {
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input(" default "), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
        assert_eq!(kind.parse_input("-0"), Ok(Some("0".to_owned())));
        assert_eq!(kind.parse_input("0.0000"), Ok(Some("0".to_owned())));
    }

    assert_eq!(
        SessionPlannerGuc::CpuTupleCost.parse_input("0.0500"),
        Ok(Some("0.05".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::CpuTupleCost.parse_input("100"),
        Ok(Some("100".to_owned()))
    );
    for bad in ["-0.1", "100.1", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::CpuTupleCost.parse_input(bad).is_err(),
            "cpu_tuple_cost should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::ParallelSetupCost.parse_input("250"),
        Ok(Some("250".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ParallelSetupCost.parse_input("1000000"),
        Ok(Some("1000000".to_owned()))
    );
    for bad in ["-0.1", "1000000.1", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::ParallelSetupCost
                .parse_input(bad)
                .is_err(),
            "parallel_setup_cost should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::ParallelTupleCost.parse_input("0.2500"),
        Ok(Some("0.25".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ParallelTupleCost.parse_input("100"),
        Ok(Some("100".to_owned()))
    );
    for bad in ["-0.1", "100.1", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::ParallelTupleCost
                .parse_input(bad)
                .is_err(),
            "parallel_tuple_cost should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::JitAboveCost.parse_input("-1"),
        Ok(Some("-1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::JitAboveCost.parse_input(" -1.0 "),
        Ok(Some("-1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::JitAboveCost.parse_input("500000"),
        Ok(Some("500000".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::JitAboveCost.parse_input("10000000"),
        Ok(Some("10000000".to_owned()))
    );
    for bad in [
        "-0.5",
        "-2",
        "10000000.1",
        "NaN",
        "inf",
        "abc",
        "1\n",
        "1\0",
    ] {
        assert!(
            SessionPlannerGuc::JitAboveCost.parse_input(bad).is_err(),
            "jit_above_cost should reject {bad:?}"
        );
    }
}

#[test]
fn session_cpu_index_operator_and_jit_inline_optimize_costs_validate_bounds_and_reset() {
    assert_eq!(
        SessionPlannerGuc::CpuIndexTupleCost.guc_name(),
        "cpu_index_tuple_cost"
    );
    assert_eq!(
        SessionPlannerGuc::CpuOperatorCost.guc_name(),
        "cpu_operator_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitInlineAboveCost.guc_name(),
        "jit_inline_above_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitOptimizeAboveCost.guc_name(),
        "jit_optimize_above_cost"
    );

    assert_eq!(
        SessionPlannerGuc::CpuIndexTupleCost.label(),
        "cpu_index_tuple_cost"
    );
    assert_eq!(
        SessionPlannerGuc::CpuOperatorCost.label(),
        "cpu_operator_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitInlineAboveCost.label(),
        "jit_inline_above_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitOptimizeAboveCost.label(),
        "jit_optimize_above_cost"
    );

    assert_eq!(
        SessionPlannerGuc::CpuIndexTupleCost.prompt_label(),
        "CPU index tuple cost: "
    );
    assert_eq!(
        SessionPlannerGuc::CpuOperatorCost.prompt_label(),
        "CPU operator cost: "
    );
    assert_eq!(
        SessionPlannerGuc::JitInlineAboveCost.prompt_label(),
        "JIT inline above cost: "
    );
    assert_eq!(
        SessionPlannerGuc::JitOptimizeAboveCost.prompt_label(),
        "JIT optimize above cost: "
    );

    assert_eq!(
        SessionPlannerGuc::CpuIndexTupleCost.prompt_title(),
        "Set cpu_index_tuple_cost"
    );
    assert_eq!(
        SessionPlannerGuc::CpuOperatorCost.prompt_title(),
        "Set cpu_operator_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitInlineAboveCost.prompt_title(),
        "Set jit_inline_above_cost"
    );
    assert_eq!(
        SessionPlannerGuc::JitOptimizeAboveCost.prompt_title(),
        "Set jit_optimize_above_cost"
    );

    for kind in [
        SessionPlannerGuc::CpuIndexTupleCost,
        SessionPlannerGuc::CpuOperatorCost,
        SessionPlannerGuc::JitInlineAboveCost,
        SessionPlannerGuc::JitOptimizeAboveCost,
    ] {
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input(" default "), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
        assert_eq!(kind.parse_input("-0"), Ok(Some("0".to_owned())));
        assert_eq!(kind.parse_input("0.0000"), Ok(Some("0".to_owned())));
    }

    assert_eq!(
        SessionPlannerGuc::CpuIndexTupleCost.parse_input("0.0050"),
        Ok(Some("0.005".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::CpuIndexTupleCost.parse_input("100"),
        Ok(Some("100".to_owned()))
    );
    for bad in ["-0.1", "100.1", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::CpuIndexTupleCost
                .parse_input(bad)
                .is_err(),
            "cpu_index_tuple_cost should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::CpuOperatorCost.parse_input("0.0025"),
        Ok(Some("0.0025".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::CpuOperatorCost.parse_input("100"),
        Ok(Some("100".to_owned()))
    );
    for bad in ["-0.1", "100.1", "abc", "1\n", "1\0"] {
        assert!(
            SessionPlannerGuc::CpuOperatorCost.parse_input(bad).is_err(),
            "cpu_operator_cost should reject {bad:?}"
        );
    }

    for kind in [
        SessionPlannerGuc::JitInlineAboveCost,
        SessionPlannerGuc::JitOptimizeAboveCost,
    ] {
        assert_eq!(kind.parse_input("-1"), Ok(Some("-1".to_owned())));
        assert_eq!(kind.parse_input(" -1.0 "), Ok(Some("-1".to_owned())));
        assert_eq!(kind.parse_input("500000"), Ok(Some("500000".to_owned())));
        assert_eq!(
            kind.parse_input("10000000"),
            Ok(Some("10000000".to_owned()))
        );
        for bad in [
            "-0.5",
            "-2",
            "10000000.1",
            "NaN",
            "inf",
            "abc",
            "1\n",
            "1\0",
        ] {
            assert!(
                kind.parse_input(bad).is_err(),
                "{kind:?} should reject {bad:?}"
            );
        }
    }
}

#[test]
fn session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_validate_bounds_and_reset() {
    assert_eq!(
        SessionPlannerGuc::MinParallelTableScanSize.guc_name(),
        "min_parallel_table_scan_size"
    );
    assert_eq!(
        SessionPlannerGuc::MinParallelIndexScanSize.guc_name(),
        "min_parallel_index_scan_size"
    );
    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.guc_name(),
        "cursor_tuple_fraction"
    );
    assert_eq!(SessionPlannerGuc::GeqoEffort.guc_name(), "geqo_effort");

    assert_eq!(
        SessionPlannerGuc::MinParallelTableScanSize.label(),
        "min_parallel_table_scan_size"
    );
    assert_eq!(
        SessionPlannerGuc::MinParallelIndexScanSize.label(),
        "min_parallel_index_scan_size"
    );
    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.label(),
        "cursor_tuple_fraction"
    );
    assert_eq!(SessionPlannerGuc::GeqoEffort.label(), "geqo_effort");

    assert_eq!(
        SessionPlannerGuc::MinParallelTableScanSize.prompt_label(),
        "Min par table scan: "
    );
    assert_eq!(
        SessionPlannerGuc::MinParallelIndexScanSize.prompt_label(),
        "Min par index scan: "
    );
    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.prompt_label(),
        "Cursor tuple fraction: "
    );
    assert_eq!(
        SessionPlannerGuc::GeqoEffort.prompt_label(),
        "GEQO effort: "
    );

    assert_eq!(
        SessionPlannerGuc::MinParallelTableScanSize.prompt_title(),
        "Set min_parallel_table_scan_size"
    );
    assert_eq!(
        SessionPlannerGuc::MinParallelIndexScanSize.prompt_title(),
        "Set min_parallel_index_scan_size"
    );
    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.prompt_title(),
        "Set cursor_tuple_fraction"
    );
    assert_eq!(
        SessionPlannerGuc::GeqoEffort.prompt_title(),
        "Set geqo_effort"
    );

    for kind in [
        SessionPlannerGuc::MinParallelTableScanSize,
        SessionPlannerGuc::MinParallelIndexScanSize,
        SessionPlannerGuc::CursorTupleFraction,
        SessionPlannerGuc::GeqoEffort,
    ] {
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input(" default "), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
    }

    for kind in [
        SessionPlannerGuc::MinParallelTableScanSize,
        SessionPlannerGuc::MinParallelIndexScanSize,
    ] {
        assert_eq!(kind.parse_input("0"), Ok(Some("0".to_owned())));
        assert_eq!(kind.parse_input("0kB"), Ok(Some("0".to_owned())));
        assert_eq!(kind.parse_input("0MB"), Ok(Some("0".to_owned())));
        assert_eq!(kind.parse_input("0GB"), Ok(Some("0".to_owned())));
        assert_eq!(kind.parse_input("8kB"), Ok(Some("8kB".to_owned())));
        assert_eq!(kind.parse_input("1024kB"), Ok(Some("1MB".to_owned())));
        assert_eq!(kind.parse_input("8MB"), Ok(Some("8MB".to_owned())));
        assert_eq!(kind.parse_input("64GB"), Ok(Some("64GB".to_owned())));
        for bad in ["-1", "4kB", "7", "65GB", "8TB", "abc", "1MB\n", "1MB\0"] {
            assert!(
                kind.parse_input(bad).is_err(),
                "{kind:?} should reject {bad:?}"
            );
        }
    }

    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.parse_input("-0.0"),
        Ok(Some("0".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.parse_input("0.1000"),
        Ok(Some("0.1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::CursorTupleFraction.parse_input("1.0"),
        Ok(Some("1".to_owned()))
    );
    for bad in ["-0.1", "1.01", "NaN", "inf", "abc", "0.5\n", "0.5\0"] {
        assert!(
            SessionPlannerGuc::CursorTupleFraction
                .parse_input(bad)
                .is_err(),
            "cursor_tuple_fraction should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::GeqoEffort.parse_input("1"),
        Ok(Some("1".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoEffort.parse_input(" 5 "),
        Ok(Some("5".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoEffort.parse_input("10"),
        Ok(Some("10".to_owned()))
    );
    for bad in ["0", "-1", "11", "5.5", "abc", "5\n", "5\0"] {
        assert!(
            SessionPlannerGuc::GeqoEffort.parse_input(bad).is_err(),
            "geqo_effort should reject {bad:?}"
        );
    }
}

#[test]
fn session_jit_expressions_tuple_deforming_geqo_selection_bias_and_seed_validate_bounds_and_reset()
{
    assert_eq!(
        SessionPlannerGuc::JitExpressions.guc_name(),
        "jit_expressions"
    );
    assert_eq!(
        SessionPlannerGuc::JitTupleDeforming.guc_name(),
        "jit_tuple_deforming"
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSelectionBias.guc_name(),
        "geqo_selection_bias"
    );
    assert_eq!(SessionPlannerGuc::GeqoSeed.guc_name(), "geqo_seed");

    assert_eq!(SessionPlannerGuc::JitExpressions.label(), "jit_expressions");
    assert_eq!(
        SessionPlannerGuc::JitTupleDeforming.label(),
        "jit_tuple_deforming"
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSelectionBias.label(),
        "geqo_selection_bias"
    );
    assert_eq!(SessionPlannerGuc::GeqoSeed.label(), "geqo_seed");

    assert_eq!(
        SessionPlannerGuc::JitExpressions.prompt_label(),
        "JIT expressions: "
    );
    assert_eq!(
        SessionPlannerGuc::JitTupleDeforming.prompt_label(),
        "JIT tuple deform: "
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSelectionBias.prompt_label(),
        "GEQO selection bias: "
    );
    assert_eq!(SessionPlannerGuc::GeqoSeed.prompt_label(), "GEQO seed: ");

    assert_eq!(
        SessionPlannerGuc::JitExpressions.prompt_title(),
        "Set jit_expressions"
    );
    assert_eq!(
        SessionPlannerGuc::JitTupleDeforming.prompt_title(),
        "Set jit_tuple_deforming"
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSelectionBias.prompt_title(),
        "Set geqo_selection_bias"
    );
    assert_eq!(SessionPlannerGuc::GeqoSeed.prompt_title(), "Set geqo_seed");

    for kind in [
        SessionPlannerGuc::JitExpressions,
        SessionPlannerGuc::JitTupleDeforming,
        SessionPlannerGuc::GeqoSelectionBias,
        SessionPlannerGuc::GeqoSeed,
    ] {
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("   "), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
    }

    for kind in [
        SessionPlannerGuc::JitExpressions,
        SessionPlannerGuc::JitTupleDeforming,
    ] {
        assert_eq!(kind.parse_input("ON"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("false"), Ok(Some("off".to_owned())));
        for bad in ["maybe", "2", "off\n", "on\0"] {
            assert!(
                kind.parse_input(bad).is_err(),
                "{kind:?} should reject {bad:?}"
            );
        }
    }

    assert_eq!(
        SessionPlannerGuc::GeqoSelectionBias.parse_input("1.5"),
        Ok(Some("1.5".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSelectionBias.parse_input(" 2.0 "),
        Ok(Some("2".to_owned()))
    );
    for bad in ["1.49", "2.01", "NaN", "inf", "abc", "1.5\n", "1.5\0"] {
        assert!(
            SessionPlannerGuc::GeqoSelectionBias
                .parse_input(bad)
                .is_err(),
            "geqo_selection_bias should reject {bad:?}"
        );
    }

    assert_eq!(
        SessionPlannerGuc::GeqoSeed.parse_input("-0.0"),
        Ok(Some("0".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSeed.parse_input("0.250"),
        Ok(Some("0.25".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::GeqoSeed.parse_input("1.0"),
        Ok(Some("1".to_owned()))
    );
    for bad in ["-0.1", "1.01", "NaN", "inf", "abc", "0.5\n", "0.5\0"] {
        assert!(
            SessionPlannerGuc::GeqoSeed.parse_input(bad).is_err(),
            "geqo_seed should reject {bad:?}"
        );
    }
}

#[test]
fn session_synchronous_commit_bytea_output_intervalstyle_and_extra_float_digits_validate_bounds_and_reset()
 {
    assert_eq!(
        SessionPlannerGuc::SynchronousCommit.guc_name(),
        "synchronous_commit"
    );
    assert_eq!(SessionPlannerGuc::ByteaOutput.guc_name(), "bytea_output");
    assert_eq!(SessionPlannerGuc::IntervalStyle.guc_name(), "intervalstyle");
    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.guc_name(),
        "extra_float_digits"
    );

    assert_eq!(
        SessionPlannerGuc::SynchronousCommit.label(),
        "synchronous_commit"
    );
    assert_eq!(SessionPlannerGuc::ByteaOutput.label(), "bytea_output");
    assert_eq!(SessionPlannerGuc::IntervalStyle.label(), "intervalstyle");
    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.label(),
        "extra_float_digits"
    );

    assert_eq!(
        SessionPlannerGuc::SynchronousCommit.prompt_label(),
        "Sync commit: "
    );
    assert_eq!(
        SessionPlannerGuc::ByteaOutput.prompt_label(),
        "Bytea output: "
    );
    assert_eq!(
        SessionPlannerGuc::IntervalStyle.prompt_label(),
        "Interval style: "
    );
    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.prompt_label(),
        "Float digits: "
    );

    assert_eq!(
        SessionPlannerGuc::SynchronousCommit.prompt_title(),
        "Set synchronous_commit"
    );
    assert_eq!(
        SessionPlannerGuc::ByteaOutput.prompt_title(),
        "Set bytea_output"
    );
    assert_eq!(
        SessionPlannerGuc::IntervalStyle.prompt_title(),
        "Set intervalstyle"
    );
    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.prompt_title(),
        "Set extra_float_digits"
    );

    for kind in [
        SessionPlannerGuc::SynchronousCommit,
        SessionPlannerGuc::ByteaOutput,
        SessionPlannerGuc::IntervalStyle,
        SessionPlannerGuc::ExtraFloatDigits,
    ] {
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("   "), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
    }

    assert_eq!(
        SessionPlannerGuc::SynchronousCommit.parse_input("REMOTE_APPLY"),
        Ok(Some("remote_apply".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::SynchronousCommit.parse_input(" local "),
        Ok(Some("local".to_owned()))
    );
    for bad in ["sync", "2", "on\n", "off\0"] {
        assert!(
            SessionPlannerGuc::SynchronousCommit
                .parse_input(bad)
                .is_err()
        );
    }

    assert_eq!(
        SessionPlannerGuc::ByteaOutput.parse_input("HEX"),
        Ok(Some("hex".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ByteaOutput.parse_input(" Escape "),
        Ok(Some("escape".to_owned()))
    );
    for bad in ["base64", "binary", "hex\n", "escape\0"] {
        assert!(SessionPlannerGuc::ByteaOutput.parse_input(bad).is_err());
    }

    assert_eq!(
        SessionPlannerGuc::IntervalStyle.parse_input("ISO_8601"),
        Ok(Some("iso_8601".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::IntervalStyle.parse_input(" sql_standard "),
        Ok(Some("sql_standard".to_owned()))
    );
    for bad in ["iso", "postgres_short", "iso_8601\n", "postgres\0"] {
        assert!(SessionPlannerGuc::IntervalStyle.parse_input(bad).is_err());
    }

    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.parse_input("-15"),
        Ok(Some("-15".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.parse_input(" +3 "),
        Ok(Some("3".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ExtraFloatDigits.parse_input("-0"),
        Ok(Some("0".to_owned()))
    );
    for bad in ["-16", "4", "1.5", "abc", "1\n", "0\0"] {
        assert!(
            SessionPlannerGuc::ExtraFloatDigits
                .parse_input(bad)
                .is_err(),
            "extra_float_digits should reject {bad:?}"
        );
    }
}

#[test]
fn session_client_min_messages_quote_idents_check_fn_bodies_and_row_security_validate_and_reset() {
    assert_eq!(
        SessionPlannerGuc::ClientMinMessages.guc_name(),
        "client_min_messages"
    );
    assert_eq!(
        SessionPlannerGuc::QuoteAllIdentifiers.guc_name(),
        "quote_all_identifiers"
    );
    assert_eq!(
        SessionPlannerGuc::CheckFunctionBodies.guc_name(),
        "check_function_bodies"
    );
    assert_eq!(SessionPlannerGuc::RowSecurity.guc_name(), "row_security");

    assert_eq!(
        SessionPlannerGuc::ClientMinMessages.label(),
        "client_min_messages"
    );
    assert_eq!(
        SessionPlannerGuc::QuoteAllIdentifiers.label(),
        "quote_all_identifiers"
    );
    assert_eq!(
        SessionPlannerGuc::CheckFunctionBodies.label(),
        "check_function_bodies"
    );
    assert_eq!(SessionPlannerGuc::RowSecurity.label(), "row_security");

    assert_eq!(
        SessionPlannerGuc::ClientMinMessages.prompt_label(),
        "Client msgs: "
    );
    assert_eq!(
        SessionPlannerGuc::QuoteAllIdentifiers.prompt_label(),
        "Quote idents: "
    );
    assert_eq!(
        SessionPlannerGuc::CheckFunctionBodies.prompt_label(),
        "Check fn bodies: "
    );
    assert_eq!(
        SessionPlannerGuc::RowSecurity.prompt_label(),
        "Row security: "
    );

    assert_eq!(
        SessionPlannerGuc::ClientMinMessages.prompt_title(),
        "Set client_min_messages"
    );
    assert_eq!(
        SessionPlannerGuc::QuoteAllIdentifiers.prompt_title(),
        "Set quote_all_identifiers"
    );
    assert_eq!(
        SessionPlannerGuc::CheckFunctionBodies.prompt_title(),
        "Set check_function_bodies"
    );
    assert_eq!(
        SessionPlannerGuc::RowSecurity.prompt_title(),
        "Set row_security"
    );

    for kind in [
        SessionPlannerGuc::ClientMinMessages,
        SessionPlannerGuc::QuoteAllIdentifiers,
        SessionPlannerGuc::CheckFunctionBodies,
        SessionPlannerGuc::RowSecurity,
    ] {
        assert_eq!(kind.parse_input(""), Ok(None));
        assert_eq!(kind.parse_input("   "), Ok(None));
        assert_eq!(kind.parse_input("default"), Ok(None));
        assert_eq!(kind.parse_input("RESET"), Ok(None));
    }

    assert_eq!(
        SessionPlannerGuc::ClientMinMessages.parse_input("WARNING"),
        Ok(Some("warning".to_owned()))
    );
    assert_eq!(
        SessionPlannerGuc::ClientMinMessages.parse_input(" debug3 "),
        Ok(Some("debug3".to_owned()))
    );
    for bad in ["fatal", "panic", "info", "notice\n", "error\0"] {
        assert!(
            SessionPlannerGuc::ClientMinMessages
                .parse_input(bad)
                .is_err()
        );
    }

    for kind in [
        SessionPlannerGuc::QuoteAllIdentifiers,
        SessionPlannerGuc::CheckFunctionBodies,
        SessionPlannerGuc::RowSecurity,
    ] {
        assert_eq!(kind.parse_input("ON"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input("yes"), Ok(Some("on".to_owned())));
        assert_eq!(kind.parse_input(" Off "), Ok(Some("off".to_owned())));
        for bad in ["maybe", "bogus", "2", "on\n", "off\0"] {
            assert!(kind.parse_input(bad).is_err(), "{kind:?} rejected {bad:?}");
        }
    }
}

#[test]
fn session_datestyle_par_maint_workers_io_concurrency_and_vacuum_cost_delay_validate_and_reset() {
    for (kind, guc, prompt, title) in [
        (
            SessionPlannerGuc::DateStyle,
            "DateStyle",
            "Date style: ",
            "Set DateStyle input order",
        ),
        (
            SessionPlannerGuc::ParallelMaintenanceWorkers,
            "max_parallel_maintenance_workers",
            "Par maint workers: ",
            "Set max_parallel_maintenance_workers",
        ),
        (
            SessionPlannerGuc::EffectiveIoConcurrency,
            "effective_io_concurrency",
            "IO concurrency: ",
            "Set effective_io_concurrency",
        ),
        (
            SessionPlannerGuc::VacuumCostDelay,
            "vacuum_cost_delay",
            "Vacuum delay (ms): ",
            "Set vacuum_cost_delay",
        ),
    ] {
        assert_eq!(kind.guc_name(), guc);
        assert_eq!(kind.label(), guc);
        assert_eq!(kind.prompt_label(), prompt);
        assert_eq!(kind.prompt_title(), title);
        for reset in ["", "  ", "default", "RESET"] {
            assert_eq!(kind.parse_input(reset), Ok(None), "{guc} {reset:?}");
        }
        for control in ["1\n", "1\0"] {
            assert_eq!(
                kind.parse_input(control),
                Err(format!("{guc} must not contain control characters")),
            );
        }
    }

    for (input, order) in [
        ("dmy", "ISO, DMY"),
        (" DMY ", "ISO, DMY"),
        ("ISO, DMY", "ISO, DMY"),
        ("iso,dmy", "ISO, DMY"),
        ("dmy iso", "ISO, DMY"),
        ("ymd", "ISO, YMD"),
        ("MDY", "ISO, MDY"),
    ] {
        assert_eq!(
            parse_datestyle_order_input(input),
            Ok(Some(order.to_owned())),
            "{input:?}"
        );
    }
    for input in [
        "german",
        "sql, dmy",
        "iso",
        "dmy, mdy",
        "iso, dmy, ymd",
        "iso, iso, dmy",
        ",",
        "euro",
        "us",
        "dmy; DROP TABLE x",
        "'dmy'",
        "dmy--",
        "$$dmy$$",
        "\"dmy\"",
        "dmy\n",
        "dmy\0",
    ] {
        assert!(parse_datestyle_order_input(input).is_err(), "{input:?}");
    }

    let workers = SessionPlannerGuc::ParallelMaintenanceWorkers;
    for input in ["0", "4", "1024"] {
        assert_eq!(workers.parse_input(input), Ok(Some(input.to_owned())));
    }
    for input in ["1025", "-1", "2.5", "4;", "4 -- x", "0x10", "+4"] {
        assert!(workers.parse_input(input).is_err(), "{input:?}");
    }

    let concurrency = SessionPlannerGuc::EffectiveIoConcurrency;
    for input in ["0", "32", "1000"] {
        assert_eq!(concurrency.parse_input(input), Ok(Some(input.to_owned())));
    }
    for input in ["1001", "-1", "32kB"] {
        assert!(concurrency.parse_input(input).is_err(), "{input:?}");
    }

    // The suffixed forms are what SHOW prints, so a prefill resubmits cleanly.
    for (input, milliseconds) in [
        ("0", "0"),
        ("2", "2"),
        ("0.5", "0.5"),
        ("2ms", "2"),
        ("2 ms", "2"),
        ("500us", "0.5"),
        ("1us", "0.001"),
        ("100ms", "100"),
        ("100", "100"),
    ] {
        assert_eq!(
            parse_vacuum_cost_delay_input(input),
            Ok(Some(milliseconds.to_owned())),
            "{input:?}"
        );
    }
    for input in [
        "101",
        "-1",
        "2s",
        "2min",
        "2MS",
        "NaN",
        "inf",
        "ms",
        "default ms",
        "2ms; RESET ALL",
        "'2'",
    ] {
        assert_eq!(
            parse_vacuum_cost_delay_input(input),
            Err(
                "Invalid vacuum_cost_delay: use 0..=100 (milliseconds) or empty/default to RESET"
                    .to_owned()
            ),
            "{input:?}"
        );
    }
}

#[test]
fn vacuum_cost_delay_is_not_rounded_before_it_is_sent() {
    for (input, milliseconds) in [("1.23456", 1.23456), ("0.04us", 0.00004)] {
        let sent = parse_vacuum_cost_delay_input(input)
            .expect("in range")
            .expect("not a reset");
        let value: f64 = sent.parse().expect("milliseconds");
        assert!(
            (value - milliseconds).abs() <= milliseconds * 1e-12,
            "{input:?} was sent as {sent:?}"
        );
        assert_eq!(
            parse_vacuum_cost_delay_input(&sent),
            Ok(Some(sent.clone())),
            "the session parses the value again"
        );
    }
    assert_eq!(
        parse_vacuum_cost_delay_input("-0"),
        Ok(Some("0".to_owned()))
    );
}

/// Resolves with nothing but a connection string and the environment.
fn resolve_with(target: &str, env: &[(&str, &str)]) -> Result<ConnectionTarget, Diagnostic> {
    resolve(
        Some(target),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_pairs(env),
        &config(),
    )
}

#[test]
fn parameters_that_would_change_the_connection_are_refused_from_every_source() {
    for (key, variable, value) in [
        ("hostaddr", "PGHOSTADDR", "10.0.0.5"),
        ("require_auth", "PGREQUIREAUTH", "scram-sha-256"),
        (
            "ssl_min_protocol_version",
            "PGSSLMINPROTOCOLVERSION",
            "TLSv1.3",
        ),
        (
            "ssl_max_protocol_version",
            "PGSSLMAXPROTOCOLVERSION",
            "TLSv1.2",
        ),
        ("sslcertmode", "PGSSLCERTMODE", "require"),
        ("sslnegotiation", "PGSSLNEGOTIATION", "direct"),
        ("sslcrl", "PGSSLCRL", "/tmp/crl.pem"),
        ("sslcrldir", "PGSSLCRLDIR", "/tmp/crl"),
        ("requirepeer", "PGREQUIREPEER", "postgres"),
        ("krbsrvname", "PGKRBSRVNAME", "pg"),
        ("sslsni", "PGSSLSNI", "0"),
        ("gssencmode", "PGGSSENCMODE", "require"),
        ("channel_binding", "PGCHANNELBINDING", "require"),
        ("requiressl", "PGREQUIRESSL", "1"),
    ] {
        let uri = format!("postgres://app@db.example.net/orders?{key}={value}");
        let error = resolve_with(&uri, &[]).expect_err(key);
        assert_eq!(error.exit_code(), crate::ExitCode::Config, "{key}");
        assert!(
            error.headline.ends_with(&format!(": {key}")),
            "{}",
            error.headline
        );

        let (_dir, path) = service_file(&format!("[s]\nhost=db\n{key}={value}\n"));
        let error = resolve_with("service=s", &[("PGSERVICEFILE", &path)]).expect_err(key);
        assert!(
            error.headline.ends_with(&format!(": {key}")),
            "{}",
            error.headline
        );

        let error = resolve_with("host=db", &[(variable, value)]).expect_err(variable);
        assert!(
            error.headline.contains(&format!("{key} (from {variable})")),
            "{}",
            error.headline
        );
    }
}

#[test]
fn values_that_ask_for_what_happens_anyway_are_accepted() {
    for (key, value) in [
        ("ssl_min_protocol_version", "TLSv1.2"),
        ("ssl_min_protocol_version", "tlsv1"),
        ("ssl_max_protocol_version", "TLSv1.3"),
        ("sslcertmode", "allow"),
        ("sslnegotiation", "postgres"),
        ("gssencmode", "disable"),
        ("sslsni", "1"),
        ("requiressl", "0"),
        ("require_auth", ""),
    ] {
        let target = resolve_with(&format!("postgres://app@localhost/db?{key}={value}"), &[])
            .unwrap_or_else(|error| panic!("{key}={value}: {}", error.headline));
        assert_eq!(target.unapplied().count(), 0, "{key}={value}");
    }
    // The connection string stands above the environment, here as elsewhere.
    let env = [("PGSSLNEGOTIATION", "direct")];
    assert!(resolve_with("host=db sslnegotiation=postgres", &env).is_ok());
    assert!(resolve_with("host=db", &env).is_err());
}

#[test]
fn sslcertmode_disable_sends_no_client_certificate() {
    let files = "host=db sslcert=/tmp/c.crt sslkey=/tmp/c.key";
    let target = resolve_with(files, &[]).expect("certificate");
    assert!(target.client_cert.is_some() && target.client_key.is_some());
    let target = resolve_with(files, &[("PGSSLCERTMODE", "disable")]).expect("disabled");
    assert!(target.client_cert.is_none() && target.client_key.is_none());
}

#[test]
fn server_options_apply_below_the_parameter_and_flag_of_the_same_name() {
    let options = "-c search_path=tenant_a -c statement_timeout=5s";
    let target = resolve_with("host=localhost", &[("PGOPTIONS", options)]).expect("PGOPTIONS");
    assert_eq!(target.search_path, Some(vec!["tenant_a".to_owned()]));
    assert_eq!(target.statement_timeout, Some(Duration::from_secs(5)));
    assert!(!target.read_only);

    let target = resolve_with(
        "postgres://app@localhost/db?options=-csearch_path%3Dtenant_b%20-cdefault_transaction_read_only%3Don",
        &[("PGOPTIONS", options)],
    )
    .expect("options in the URI");
    assert_eq!(target.search_path, Some(vec!["tenant_b".to_owned()]));
    // The whole value replaces the variable, as it does in libpq.
    assert_eq!(target.statement_timeout, None);
    assert!(target.read_only);

    let target = resolve_with(
        "host=localhost search_path=named",
        &[("PGOPTIONS", options)],
    )
    .expect("named parameter");
    assert_eq!(target.search_path, Some(vec!["named".to_owned()]));

    let error = resolve_with("host=db", &[("PGOPTIONS", "-c role=x")]).expect_err("role");
    assert!(error.headline.contains("PGOPTIONS"), "{}", error.headline);
    let error = resolve_with("host=db options='-c role=x'", &[]).expect_err("role");
    assert!(error.headline.starts_with("options "), "{}", error.headline);
}

#[test]
fn a_service_can_name_the_password_file() {
    let (_passwords, passfile) = password_file(&format!("*:*:*:*:{SECRET}\n"));
    let (_dir, path) = service_file(&format!("[s]\nhost=db\npassfile={passfile}\n"));
    let target = resolve_with("service=s", &[("PGSERVICEFILE", &path)]).expect("resolve");
    assert!(target.password.is_some());
}

/// Every message a refused or unusable connection string can give, as text.
fn everything_said(input: &str) -> String {
    match resolve_with(input, &[]) {
        Ok(target) => format!("{} {:?}", target.safe_display(), target.notes),
        Err(error) => format!("{} {}", error.render_plain(true), error.to_json()),
    }
}

#[test]
fn no_message_repeats_a_password_or_a_part_of_one() {
    // `kiwi` and `plum` stand on either side of what breaks the URI.
    for password in [
        "kiwi/plum",
        "kiwi?plum",
        "kiwi?x=plum",
        "kiwi%plum",
        "kiwi%zzplum",
        "kiwi%",
        "kiwi%ffplum",
        "kiwi@plum",
        "kiwi/plum@kiwi",
        "kiwi#plum",
        "kiwi:plum",
        "12/plum",
        "12?plum",
        "12?x=plum",
        "%+1kiwi",
        "kiwi é/plum",
    ] {
        for uri in [
            format!("postgres://app:{password}@db.example.net/orders"),
            format!("postgresql://app:{password}@db.example.net:5432/orders?sslmode=require"),
            format!("postgresql+asyncpg://app:{password}@db.example.net/orders"),
            format!("dbname=postgres://app:{password}@db.example.net/orders"),
        ] {
            let said = everything_said(&uri);
            assert!(
                !said.contains("kiwi") && !said.contains("plum"),
                "{uri}: {said}"
            );
            let hidden = crate::diagnostics::redact_text(&uri);
            assert!(
                password.contains(' ') || (!hidden.contains("kiwi") && !hidden.contains("plum")),
                "{hidden}"
            );
        }
    }
    for input in [
        "host=db password=kiwi plum",
        "host=db password='kiwi plum",
        "host=db user=app password='kiwi' plum",
        "host=db port=kiwi",
    ] {
        let said = everything_said(input);
        assert!(!said.contains("kiwi") && !said.contains("plum"), "{said}");
    }
}

#[test]
fn a_malformed_uri_says_which_part_and_how_to_write_it() {
    for (uri, part, escape) in [
        ("postgres://app:a%zz@db/orders", "the password", "%25"),
        ("postgres://a%zz:x@db/orders", "the user name", "%25"),
        ("postgres://app@db/or%zz", "the database name", "%25"),
        ("postgres://app:a/b@db/orders", "after the host", "%2F"),
        ("postgres://app:a?b@db/orders", "after the host", "%3F"),
    ] {
        let error = parse_connection_string(uri).expect_err(uri);
        assert!(error.headline.contains(part), "{uri}: {}", error.headline);
        assert!(error.next_action.expect("advice").contains(escape), "{uri}");
    }
    // An @ is ordinary in these places.
    let parsed = parse_connection_string("postgres://db/orders?user=me@srv&password=a@b")
        .expect("known parameters");
    assert_eq!(parsed["user"], "me@srv");
}

#[test]
fn a_backslash_keeps_the_whole_character_after_it() {
    for (input, expected) in [
        (
            r"sslrootcert=C:\Users\Émile\root.crt",
            "C:UsersÉmileroot.crt",
        ),
        (
            r"sslrootcert='C:\\Users\\Émile\\a\ü.crt'",
            r"C:\Users\Émile\aü.crt",
        ),
        (r"sslrootcert=\日", "日"),
        ("sslrootcert=a\\", "a\\"),
    ] {
        let parsed = parse_connection_string(input).expect(input);
        assert_eq!(parsed["sslrootcert"], expected, "{input}");
    }
}

#[test]
fn connect_timeout_is_read_as_libpq_reads_it() {
    let limit = |value: &str| {
        resolve(
            Some(&format!("host=localhost connect_timeout='{value}'")),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &ConnectionConfig::default(),
        )
        .map(|target| target.connect_timeout)
    };
    assert_eq!(limit(" 5 ").expect("seconds"), Duration::from_secs(5));
    for unlimited in ["0", "-1"] {
        assert_eq!(limit(unlimited).expect("no limit"), NO_CONNECT_LIMIT);
    }
    for invalid in ["abc", "", "5x", "5s", "99999999999"] {
        let error = limit(invalid).expect_err(invalid);
        assert!(
            error.headline.starts_with("invalid connect_timeout"),
            "{error:?}"
        );
    }

    let from_environment = resolve(
        Some("host=localhost"),
        &ConnectionArgs::default(),
        &EnvSnapshot::from_pairs(&[("PGCONNECT_TIMEOUT", "soon")]),
        &ConnectionConfig::default(),
    );
    assert!(from_environment.is_err());
}

#[test]
fn a_configured_connect_timeout_of_zero_waits_without_a_limit() {
    let defaults = ConnectionConfig {
        connect_timeout_seconds: 0,
        ..ConnectionConfig::default()
    };
    let target = resolve(
        Some("host=localhost"),
        &ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &defaults,
    )
    .expect("a target");
    assert_eq!(target.connect_timeout, NO_CONNECT_LIMIT);
}
