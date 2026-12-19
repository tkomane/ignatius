//! The key exchange group a session reports is the one its handshake used.
//!
//! These run a real TLS handshake in memory against a rustls server, so they
//! need no database and no PostgreSQL 18, and they can make the server choose
//! each group in turn. The server certificate is the throwaway one that
//! `cargo xtask db up` generates under `docker/tls/generated`. Without it every
//! test here skips, and a skip proves nothing.
//!
//! Each test asks rustls itself which group the same connection negotiated and
//! compares it with what the product's observer recorded.

#![allow(clippy::print_stderr)]

use ignatius::connection::SslMode;
use ignatius::postgres::KeyExchange;
use ignatius::postgres::tls::{TlsOptions, client_config_with_observer};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConnection, NamedGroup, ServerConnection, SupportedProtocolVersion};
use std::path::PathBuf;
use std::sync::Arc;

fn generated(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("docker/tls/generated")
        .join(name)
}

/// What a server is configured to accept.
struct Server {
    groups: Vec<&'static dyn rustls::crypto::SupportedKxGroup>,
    versions: &'static [&'static SupportedProtocolVersion],
}

impl Server {
    fn config(&self) -> Option<Arc<rustls::ServerConfig>> {
        let (cert, key) = (generated("server.crt"), generated("server.key"));
        if !cert.is_file() || !key.is_file() {
            eprintln!(
                "skipping: docker/tls/generated has no server certificate. \
                 `cargo xtask db up` generates it. Nothing was proved here."
            );
            return None;
        }
        let chain = CertificateDer::pem_file_iter(&cert)
            .expect("read certificate")
            .collect::<Result<Vec<_>, _>>()
            .expect("parse certificate");
        let key = PrivateKeyDer::from_pem_file(&key).expect("read key");

        let mut provider: CryptoProvider = aws_lc_rs::default_provider();
        provider.kx_groups.clone_from(&self.groups);
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(self.versions)
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .expect("certificate and key");
        Some(Arc::new(config))
    }
}

/// What one handshake left behind.
struct Outcome {
    /// What the product's observer recorded.
    observed: KeyExchange,
    /// What rustls reports for the same connection.
    rustls_group: Option<NamedGroup>,
    /// The protocol the connection ended up on.
    version: Option<rustls::ProtocolVersion>,
}

/// Runs a handshake between the product's client configuration and `server`.
fn handshake(server: &Server) -> Option<Outcome> {
    let server_config = server.config()?;
    let (client_config, observer) = client_config_with_observer(&TlsOptions {
        mode: SslMode::Require,
        ..TlsOptions::default()
    })
    .expect("client configuration")
    .expect("tls is enabled");

    let name = rustls::pki_types::ServerName::try_from("localhost").expect("name");
    let mut client = ClientConnection::new(Arc::new(client_config), name).expect("client");
    let mut peer = ServerConnection::new(server_config).expect("server");

    let mut guard = 0;
    while client.is_handshaking() || peer.is_handshaking() {
        guard += 1;
        assert!(guard < 20, "the handshake did not finish");
        pump(&mut client, &mut peer);
        pump_back(&mut peer, &mut client);
    }

    Some(Outcome {
        observed: observer.key_exchange(),
        rustls_group: client
            .negotiated_key_exchange_group()
            .map(|group| group.name()),
        version: client.protocol_version(),
    })
}

fn pump(client: &mut ClientConnection, peer: &mut ServerConnection) {
    let mut bytes = Vec::new();
    while client.wants_write() {
        client.write_tls(&mut bytes).expect("client writes");
    }
    if !bytes.is_empty() {
        peer.read_tls(&mut bytes.as_slice()).expect("server reads");
        peer.process_new_packets().expect("server processes");
    }
}

fn pump_back(peer: &mut ServerConnection, client: &mut ClientConnection) {
    let mut bytes = Vec::new();
    while peer.wants_write() {
        peer.write_tls(&mut bytes).expect("server writes");
    }
    if !bytes.is_empty() {
        client
            .read_tls(&mut bytes.as_slice())
            .expect("client reads");
        client.process_new_packets().expect("client processes");
    }
}

const TLS13: &[&SupportedProtocolVersion] = &[&rustls::version::TLS13];
const TLS12: &[&SupportedProtocolVersion] = &[&rustls::version::TLS12];

fn all_groups() -> Vec<&'static dyn rustls::crypto::SupportedKxGroup> {
    aws_lc_rs::default_provider().kx_groups
}

#[test]
fn a_server_that_prefers_the_hybrid_group_is_reported_as_using_it() {
    let server = Server {
        groups: all_groups(),
        versions: TLS13,
    };
    let Some(outcome) = handshake(&server) else {
        return;
    };
    assert_eq!(outcome.rustls_group, Some(NamedGroup::X25519MLKEM768));
    assert_eq!(
        outcome.observed,
        KeyExchange::Negotiated(NamedGroup::X25519MLKEM768),
        "the observer disagrees with rustls about the same connection"
    );
}

#[test]
fn a_server_without_the_hybrid_group_is_reported_with_the_classical_group_it_chose() {
    // The client sends an X25519 share beside the hybrid one, so this finishes
    // in one round trip with no retry.
    let server = Server {
        groups: vec![aws_lc_rs::kx_group::X25519],
        versions: TLS13,
    };
    let Some(outcome) = handshake(&server) else {
        return;
    };
    assert_eq!(outcome.rustls_group, Some(NamedGroup::X25519));
    assert_eq!(
        outcome.observed,
        KeyExchange::Negotiated(NamedGroup::X25519)
    );
}

#[test]
fn a_group_chosen_after_a_hello_retry_request_is_the_one_reported() {
    // Neither key share the client sent suits this server, so it asks for a
    // third. The group to report is the one the retry completed, not the first.
    let server = Server {
        groups: vec![aws_lc_rs::kx_group::SECP256R1],
        versions: TLS13,
    };
    let Some(outcome) = handshake(&server) else {
        return;
    };
    assert_eq!(outcome.rustls_group, Some(NamedGroup::secp256r1));
    assert_eq!(
        outcome.observed,
        KeyExchange::Negotiated(NamedGroup::secp256r1)
    );
}

#[test]
fn a_tls_1_2_session_reports_no_group_even_though_it_has_one() {
    // rustls knows the TLS 1.2 group but does not pass it to the session store,
    // so the product says it was not read rather than naming one it did not see.
    let server = Server {
        groups: all_groups(),
        versions: TLS12,
    };
    let Some(outcome) = handshake(&server) else {
        return;
    };
    assert_eq!(outcome.version, Some(rustls::ProtocolVersion::TLSv1_2));
    assert!(
        outcome.rustls_group.is_some(),
        "this check exists to show the group is unread, not absent"
    );
    assert_eq!(outcome.observed, KeyExchange::Unknown);
}
