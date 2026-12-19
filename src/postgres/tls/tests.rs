use super::*;

#[test]
fn disable_produces_no_tls_configuration() {
    assert!(
        client_config(&TlsOptions {
            mode: SslMode::Disable,
            ..TlsOptions::default()
        })
        .expect("build")
        .is_none()
    );
}

#[test]
fn every_other_mode_produces_a_configuration() {
    for mode in [
        SslMode::Prefer,
        SslMode::Require,
        SslMode::VerifyCa,
        SslMode::VerifyFull,
    ] {
        assert!(
            client_config(&TlsOptions {
                mode,
                ..TlsOptions::default()
            })
            .expect("build")
            .is_some(),
            "{mode:?} should produce a TLS configuration"
        );
    }
}

#[test]
fn require_and_verify_full_are_never_described_identically() {
    let require = TlsState::Active {
        version: "TLSv1.3".into(),
        cipher: "TLS_AES_256_GCM_SHA384".into(),
        mode: SslMode::Require,
        key_exchange: KeyExchange::Unknown,
    };
    let verify = TlsState::Active {
        version: "TLSv1.3".into(),
        cipher: "TLS_AES_256_GCM_SHA384".into(),
        mode: SslMode::VerifyFull,
        key_exchange: KeyExchange::Unknown,
    };
    assert_ne!(require.description(), verify.description());
    assert!(require.description().contains("no identity check"));
    assert!(verify.description().contains("matching host name"));
    assert!(require.is_encrypted() && verify.is_encrypted());
}

#[test]
fn an_unencrypted_session_says_so_rather_than_staying_silent() {
    assert!(!TlsState::NotNegotiated.is_encrypted());
    assert_eq!(TlsState::NotNegotiated.label(), "TLS not negotiated");
    assert!(
        TlsState::NotNegotiated
            .description()
            .contains("not encrypted")
    );
    assert!(TlsState::Disabled.description().contains("not encrypted"));
}

#[test]
fn an_unconfirmable_tls_state_is_reported_as_unknown_not_as_encrypted() {
    assert!(!TlsState::Unknown.is_encrypted());
    assert_eq!(TlsState::Unknown.label(), "TLS state unknown");
    assert!(
        TlsState::Unknown
            .description()
            .contains("cannot be confirmed")
    );
}

#[test]
fn labels_stay_short_enough_for_a_status_bar() {
    let state = TlsState::Active {
        version: "TLSv1.3".into(),
        cipher: "TLS_AES_256_GCM_SHA384".into(),
        mode: SslMode::VerifyFull,
        key_exchange: KeyExchange::Unknown,
    };
    assert!(state.label().len() <= 24, "{}", state.label());
    assert!(state.label().contains("verify-full"));

    // Naming the group makes it longer, and the longest group name offered is
    // X25519MLKEM768, so this is the real bound for a label that has one.
    let named = TlsState::Active {
        version: "TLSv1.3".into(),
        cipher: "TLS_AES_256_GCM_SHA384".into(),
        mode: SslMode::VerifyFull,
        key_exchange: KeyExchange::Negotiated(NamedGroup::X25519MLKEM768),
    };
    assert!(named.label().len() <= 40, "{}", named.label());
    assert_eq!(named.protection_label(), state.label());
}

// ---------------------------------------------------- post-quantum key exchange

#[test]
fn the_first_key_exchange_preference_is_the_hybrid_post_quantum_group() {
    let provider = crypto_provider();
    let first = provider.kx_groups.first().expect("at least one group");
    assert_eq!(
        first.name(),
        rustls::NamedGroup::X25519MLKEM768,
        "a dependency update changed the first key exchange preference"
    );
}

#[test]
fn classical_groups_stay_available_for_servers_without_the_hybrid_group() {
    let provider = crypto_provider();
    let names: Vec<_> = provider.kx_groups.iter().map(|g| g.name()).collect();
    for classical in [rustls::NamedGroup::X25519, rustls::NamedGroup::secp256r1] {
        assert!(
            names.contains(&classical),
            "{classical:?} is missing from {names:?}"
        );
    }
}

/// The first flight a client sends. Reading it is the only way to prove, with
/// no server involved, that the hybrid group is offered and not merely
/// configured.
fn client_hello(mode: SslMode) -> Vec<u8> {
    let config = client_config(&TlsOptions {
        mode,
        ..TlsOptions::default()
    })
    .expect("build")
    .expect("tls enabled");
    let name = ServerName::try_from("localhost").expect("name");
    let mut connection = rustls::ClientConnection::new(Arc::new(config), name).expect("connection");
    let mut hello = Vec::new();
    connection.write_tls(&mut hello).expect("first flight");
    hello
}

#[test]
fn every_tls_mode_sends_a_hybrid_key_share() {
    // A key share entry is the group code point then its length. X25519MLKEM768
    // is 0x11EC and its share is 1184 bytes of ML-KEM-768 plus 32 of X25519.
    let entry = [0x11, 0xEC, 0x04, 0xC0];
    for mode in [
        SslMode::Prefer,
        SslMode::Require,
        SslMode::VerifyCa,
        SslMode::VerifyFull,
    ] {
        let hello = client_hello(mode);
        assert!(
            hello.windows(entry.len()).any(|window| window == entry),
            "{mode:?} did not send an X25519MLKEM768 key share"
        );
    }
}

// -------------------------------------------- the negotiated key exchange group

fn active(key_exchange: KeyExchange) -> TlsState {
    TlsState::Active {
        version: "TLSv1.3".into(),
        cipher: "TLS_AES_256_GCM_SHA384".into(),
        mode: SslMode::VerifyFull,
        key_exchange,
    }
}

fn server_name() -> ServerName<'static> {
    ServerName::try_from("localhost").expect("name").to_owned()
}

#[test]
fn group_names_are_the_registered_names() {
    let name = |group| KeyExchange::Negotiated(group).group_name();
    assert_eq!(
        name(NamedGroup::X25519MLKEM768).as_deref(),
        Some("X25519MLKEM768")
    );
    assert_eq!(name(NamedGroup::X25519).as_deref(), Some("X25519"));
    assert_eq!(name(NamedGroup::secp256r1).as_deref(), Some("secp256r1"));
    assert_eq!(
        name(NamedGroup::Unknown(0xfe00)).as_deref(),
        Some("unrecognised group 0xfe00")
    );
    assert_eq!(KeyExchange::Unknown.group_name(), None);
}

#[test]
fn the_label_names_the_group_only_when_it_was_read_back() {
    let hybrid = active(KeyExchange::Negotiated(NamedGroup::X25519MLKEM768));
    let unread = active(KeyExchange::Unknown);

    assert_eq!(hybrid.label(), "TLS TLSv1.3 verify-full X25519MLKEM768");
    assert_eq!(unread.label(), "TLS TLSv1.3 verify-full");
    // A server that starts or stops offering the hybrid group must not change
    // what a record bound to this connection was bound to.
    assert_eq!(hybrid.protection_label(), unread.protection_label());
    assert_eq!(hybrid.protection_label(), "TLS TLSv1.3 verify-full");
}

#[test]
fn only_the_states_with_a_session_can_name_a_group() {
    for state in [
        TlsState::Disabled,
        TlsState::NotNegotiated,
        TlsState::Unknown,
    ] {
        assert_eq!(state.label(), state.protection_label());
    }
}

#[test]
fn a_group_that_was_not_read_is_described_as_unknown_not_as_either_kind() {
    let text = active(KeyExchange::Unknown).description();
    assert!(text.contains("not read back"), "{text}");
    assert!(text.contains("not claimed to be post-quantum"), "{text}");
    assert!(!text.contains("is classical"), "{text}");
    assert!(!text.contains("is post-quantum"), "{text}");
}

#[test]
fn only_a_group_that_is_post_quantum_is_described_as_post_quantum() {
    let hybrid = active(KeyExchange::Negotiated(NamedGroup::X25519MLKEM768)).description();
    assert!(
        hybrid.contains("X25519MLKEM768 is post-quantum"),
        "{hybrid}"
    );
    assert!(hybrid.contains("certificate and its signature are still classical"));

    for classical in [
        NamedGroup::X25519,
        NamedGroup::secp256r1,
        NamedGroup::secp384r1,
    ] {
        let text = active(KeyExchange::Negotiated(classical)).description();
        assert!(text.contains("is classical, not post-quantum"), "{text}");
        assert!(!text.contains("is post-quantum"), "{text}");
    }
}

#[test]
fn a_group_the_client_does_not_classify_is_not_called_classical() {
    // A group rustls does not list as post-quantum is not thereby classical, so
    // nothing outside the explicit classical list gets that word.
    for group in [
        NamedGroup::Unknown(0xfe00),
        NamedGroup::secp384r1MLKEM1024,
        NamedGroup::MLKEM512,
    ] {
        if GroupKind::of(group) == GroupKind::PostQuantum {
            continue;
        }
        let text = active(KeyExchange::Negotiated(group)).description();
        assert!(text.contains("not one this client classifies"), "{text}");
        assert!(text.contains("not claimed to be post-quantum"), "{text}");
        assert!(!text.contains("is classical"), "{text}");
        assert!(!text.contains("is post-quantum"), "{text}");
    }
    let text = active(KeyExchange::Negotiated(NamedGroup::Unknown(0xfe00))).description();
    assert!(text.contains("0xfe00"), "{text}");
}

#[test]
fn every_group_the_client_offers_is_classified_as_one_kind_or_the_other() {
    // A rustls update that adds a group to the default list must not leave it
    // described as something it was never checked to be.
    let provider = crypto_provider();
    assert!(!provider.kx_groups.is_empty());
    for group in provider.kx_groups.iter().map(|group| group.name()) {
        let kind = GroupKind::of(group);
        assert_ne!(
            kind,
            GroupKind::Unclassified,
            "{group:?} is offered but unclassified"
        );
        assert_eq!(
            kind == GroupKind::PostQuantum,
            group.post_quantum_secure(),
            "{group:?}"
        );
    }
    assert_eq!(
        GroupKind::of(NamedGroup::X25519MLKEM768),
        GroupKind::PostQuantum
    );
    assert_eq!(GroupKind::of(NamedGroup::X25519), GroupKind::Classical);
    assert_eq!(GroupKind::of(NamedGroup::secp256r1), GroupKind::Classical);
    assert_eq!(GroupKind::of(NamedGroup::secp384r1), GroupKind::Classical);
}

#[test]
fn a_group_is_kept_only_when_the_server_agrees_the_session_is_tls_1_3() {
    let group = KeyExchange::Negotiated(NamedGroup::X25519MLKEM768);
    assert_eq!(group.confirmed_against("TLSv1.3"), group);
    for other in ["TLSv1.2", "TLSv1.1", "TLS", ""] {
        assert_eq!(
            group.confirmed_against(other),
            KeyExchange::Unknown,
            "{other:?}"
        );
    }
    assert_eq!(
        KeyExchange::Unknown.confirmed_against("TLSv1.3"),
        KeyExchange::Unknown
    );
}

#[test]
fn an_observer_has_read_nothing_until_a_handshake_reports_a_group() {
    let observer = KeyExchangeObserver::default();
    assert_eq!(observer.key_exchange(), KeyExchange::Unknown);

    observer.record(NamedGroup::X25519);
    assert_eq!(
        observer.key_exchange(),
        KeyExchange::Negotiated(NamedGroup::X25519)
    );

    // The most recent handshake wins, and a clone sees the same answer.
    let clone = observer.clone();
    observer.record(NamedGroup::X25519MLKEM768);
    assert_eq!(
        clone.key_exchange(),
        KeyExchange::Negotiated(NamedGroup::X25519MLKEM768)
    );

    observer.reset();
    assert_eq!(clone.key_exchange(), KeyExchange::Unknown);
}

#[test]
fn the_recorder_keeps_the_group_rustls_reports_and_nothing_else() {
    let observer = KeyExchangeObserver::default();
    let recorder = KeyExchangeRecorder {
        observer: observer.clone(),
    };

    recorder.set_kx_hint(server_name(), NamedGroup::X25519MLKEM768);
    assert_eq!(
        observer.key_exchange(),
        KeyExchange::Negotiated(NamedGroup::X25519MLKEM768)
    );

    // A hint handed back would make rustls offer that one group only, which
    // would drop the hybrid share the next time. No session is stored either, so
    // no handshake is resumed past the point where the group is reported.
    assert_eq!(recorder.kx_hint(&server_name()), None);
    assert!(recorder.tls12_session(&server_name()).is_none());
    assert!(recorder.take_tls13_ticket(&server_name()).is_none());
}

#[test]
fn every_configuration_carries_its_own_observer() {
    let options = TlsOptions {
        mode: SslMode::Require,
        ..TlsOptions::default()
    };
    let (first_config, first) = client_config_with_observer(&options)
        .expect("build")
        .expect("tls enabled");
    let (_, second) = client_config_with_observer(&options)
        .expect("build")
        .expect("tls enabled");

    first.record(NamedGroup::X25519);
    assert_eq!(second.key_exchange(), KeyExchange::Unknown);
    assert!(
        format!("{:?}", first_config.resumption).contains("KeyExchangeRecorder"),
        "the configuration does not report handshakes to its observer: {:?}",
        first_config.resumption
    );
    assert!(
        client_config_with_observer(&TlsOptions::default())
            .expect("build")
            .is_some(),
        "the default mode is not disable"
    );
}

#[test]
fn disable_has_no_connector_and_so_nothing_to_observe() {
    assert!(
        observed_connector(&TlsOptions {
            mode: SslMode::Disable,
            ..TlsOptions::default()
        })
        .expect("build")
        .is_none()
    );
}

#[test]
fn a_new_connection_attempt_clears_what_an_earlier_one_reported() {
    // One configuration serves every address a host name resolves to. An
    // earlier attempt that completed a handshake and then failed, for example on
    // a password, must not be reported for the attempt that follows it.
    let mut connector = observed_connector(&TlsOptions {
        mode: SslMode::Require,
        ..TlsOptions::default()
    })
    .expect("build")
    .expect("tls enabled");
    let observer = connector.observer();

    observer.record(NamedGroup::X25519MLKEM768);
    assert_ne!(observer.key_exchange(), KeyExchange::Unknown);

    <ObservedConnector as MakeTlsConnect<tokio::io::DuplexStream>>::make_tls_connect(
        &mut connector,
        "db.example.test",
    )
    .expect("a connector");
    assert_eq!(observer.key_exchange(), KeyExchange::Unknown);
}
