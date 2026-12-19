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
    };
    let verify = TlsState::Active {
        version: "TLSv1.3".into(),
        cipher: "TLS_AES_256_GCM_SHA384".into(),
        mode: SslMode::VerifyFull,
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
    };
    assert!(state.label().len() <= 24, "{}", state.label());
    assert!(state.label().contains("verify-full"));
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
