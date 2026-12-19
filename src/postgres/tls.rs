//! TLS policy.
//!
//! Two rules govern everything here:
//!
//! 1. A TLS failure is never retried without TLS. If the requested mode says TLS
//!    is required, a handshake failure ends the attempt.
//! 2. `require` and `verify-full` are never described as the same thing.
//!    `require` encrypts and verifies nothing; the status bar and the connection
//!    report both say so.
//!
//! Trust roots come from the operating system through `rustls-platform-verifier`,
//! so the Keychain on macOS, the Windows certificate stores, and the usual Linux
//! bundles all work without the user exporting anything.

use crate::connection::SslMode;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{
    ClientSessionStore, Resumption, Tls12ClientSessionValue, Tls12Resumption,
    Tls13ClientSessionValue,
};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, NamedGroup, SignatureScheme};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_postgres::tls::MakeTlsConnect;
use tokio_postgres_rustls::MakeRustlsConnect;

/// Everything the transport policy needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TlsOptions {
    /// What protection was asked for.
    pub mode: SslMode,
    /// An explicit trust root, instead of the operating system's.
    pub root_cert: Option<PathBuf>,
    /// A client certificate to present.
    pub client_cert: Option<PathBuf>,
    /// The key for that certificate.
    pub client_key: Option<PathBuf>,
}

/// The crypto provider every connection uses (ADR 0004).
///
/// aws-lc-rs is chosen for one reason: its default key exchange list starts with
/// the hybrid `X25519MLKEM768`, so a TLS 1.3 handshake with a server that offers
/// it is protected against a recorded session being decrypted later by a quantum
/// computer. A server that does not offer it, and every TLS 1.2 server, gets a
/// classical group instead and the connection still works. Certificates and
/// signatures stay classical either way, and nothing here says otherwise.
///
/// A test pins the first preference, so a dependency update that reorders the
/// defaults fails a build instead of silently dropping the protection.
fn crypto_provider() -> CryptoProvider {
    rustls::crypto::aws_lc_rs::default_provider()
}

/// Builds the rustls configuration for a policy, or `None` when TLS is disabled.
///
/// The observer that [`client_config_with_observer`] returns is dropped here, so
/// this is for callers that do not report the negotiated group: the cancel
/// request, and tests that drive a handshake themselves.
pub fn client_config(options: &TlsOptions) -> Result<Option<rustls::ClientConfig>, Diagnostic> {
    Ok(client_config_with_observer(options)?.map(|(config, _observer)| config))
}

/// Builds the rustls configuration for a policy together with the observer that
/// reads back which key exchange group a handshake using it settled on.
///
/// `None` when TLS is disabled. See [`KeyExchangeObserver`] for what the
/// observer can and cannot tell.
pub fn client_config_with_observer(
    options: &TlsOptions,
) -> Result<Option<(rustls::ClientConfig, KeyExchangeObserver)>, Diagnostic> {
    if options.mode == SslMode::Disable {
        return Ok(None);
    }

    let provider = Arc::new(crypto_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Tls,
                "could not initialise TLS",
                "preparing the TLS configuration",
            )
            .likely_cause(err.to_string())
            .next_action("report this: the built-in TLS provider should always initialise")
        })?;

    let verifier: Arc<dyn ServerCertVerifier> = if options.mode.verifies_certificate() {
        let base = base_verifier(options, &provider)?;
        if options.mode == SslMode::VerifyCa {
            // verify-ca checks the chain and deliberately does not check the
            // host name. That is a weaker guarantee than verify-full and is
            // described that way everywhere it is shown.
            Arc::new(NameAgnostic { inner: base })
        } else {
            base
        }
    } else {
        // require and prefer: encrypt, verify nothing, and say so.
        Arc::new(NoIdentityCheck::new(crypto_provider()))
    };

    let builder = builder
        .dangerous()
        .with_custom_certificate_verifier(verifier);

    let mut config = match (&options.client_cert, &options.client_key) {
        (Some(cert), Some(key)) => {
            let chain = load_certificates(cert)?;
            let key = load_private_key(key)?;
            builder.with_client_auth_cert(chain, key).map_err(|err| {
                Diagnostic::new(
                    DiagnosticKind::Tls,
                    "the client certificate and key could not be used together",
                    "preparing the TLS configuration",
                )
                .likely_cause(err.to_string())
                .next_action("check that the key belongs to the certificate")
            })?
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Tls,
                "a client certificate needs both a certificate and a key",
                "preparing the TLS configuration",
            )
            .likely_cause("only one of sslcert and sslkey was given")
            .next_action("supply both, or neither"));
        }
        (None, None) => builder.with_no_client_auth(),
    };

    let observer = KeyExchangeObserver::default();
    config.resumption = Resumption::store(Arc::new(KeyExchangeRecorder {
        observer: observer.clone(),
    }))
    .tls12_resumption(Tls12Resumption::Disabled);

    Ok(Some((config, observer)))
}

/// Reads back which key exchange group the handshake of one connection settled
/// on, so the product can say so only when it knows.
///
/// `pg_stat_ssl` has no column for the group, and `tokio-postgres-rustls` keeps
/// the rustls connection private, so neither the server nor the connector can
/// answer. rustls itself does: when a TLS 1.3 handshake has verified the server's
/// Finished message it tells its session store which group the server chose, to
/// make a later connection to the same name cheaper. The configuration's session
/// store is replaced by one that keeps the answer instead of using it. That is the group the
/// handshake of this connection derived its keys with, not a second handshake
/// that could differ from it.
///
/// What it cannot tell, and says nothing about:
///
/// - **TLS 1.2.** rustls does not call the store, so the group stays unread. None
///   of the TLS 1.2 groups is post-quantum, so nothing is lost by not claiming one.
/// - **A resumed session.** Resumption is switched off, so every handshake is a
///   full one and reaches the store.
/// - **Which party answered.** The group comes from this client's own handshake.
///   Behind a pooler or proxy that ends TLS, that is the leg to the proxy, while
///   `pg_stat_ssl` describes the leg to the server.
///
/// One observer belongs to one configuration. [`ObservedConnector`] clears it
/// when a new connection attempt starts, because one configuration is reused for
/// each address a host name resolves to, and an earlier attempt that finished a
/// handshake and then failed must not be reported for a later one.
#[derive(Debug, Clone, Default)]
pub struct KeyExchangeObserver {
    slot: Arc<Mutex<Option<NamedGroup>>>,
}

impl KeyExchangeObserver {
    /// What the latest handshake settled on, or [`KeyExchange::Unknown`] when no
    /// handshake has reported a group.
    #[must_use]
    pub fn key_exchange(&self) -> KeyExchange {
        (*self.slot()).map_or(KeyExchange::Unknown, KeyExchange::Negotiated)
    }

    fn reset(&self) {
        *self.slot() = None;
    }

    fn record(&self, group: NamedGroup) {
        *self.slot() = Some(group);
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<NamedGroup>> {
        // The slot holds a plain value, so a panic elsewhere cannot leave it
        // half written. Recover rather than report a poisoned lock as unknown.
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The session store that rustls hands the chosen group to.
///
/// It keeps nothing else: no tickets and no TLS 1.2 sessions, so no handshake is
/// ever resumed. It never returns a hint either. A returned hint makes rustls
/// offer only that one group next time, which would drop the hybrid share the
/// product intends to send first, so the offer stays the same for every attempt.
#[derive(Debug)]
struct KeyExchangeRecorder {
    observer: KeyExchangeObserver,
}

impl ClientSessionStore for KeyExchangeRecorder {
    fn set_kx_hint(&self, _server_name: ServerName<'static>, group: NamedGroup) {
        self.observer.record(group);
    }

    fn kx_hint(&self, _server_name: &ServerName<'_>) -> Option<NamedGroup> {
        None
    }

    fn set_tls12_session(
        &self,
        _server_name: ServerName<'static>,
        _value: Tls12ClientSessionValue,
    ) {
    }

    fn tls12_session(&self, _server_name: &ServerName<'_>) -> Option<Tls12ClientSessionValue> {
        None
    }

    fn remove_tls12_session(&self, _server_name: &ServerName<'static>) {}

    fn insert_tls13_ticket(
        &self,
        _server_name: ServerName<'static>,
        _value: Tls13ClientSessionValue,
    ) {
    }

    fn take_tls13_ticket(
        &self,
        _server_name: &ServerName<'static>,
    ) -> Option<Tls13ClientSessionValue> {
        None
    }
}

/// `tokio-postgres-rustls` with a [`KeyExchangeObserver`] that is cleared at the
/// start of every connection attempt.
///
/// tokio-postgres asks for a fresh TLS connector once per attempt, so clearing
/// there ties what the observer holds to the attempt that produced the session:
/// an attempt that never reaches a handshake, such as `sslmode=prefer` meeting a
/// server without TLS, reports nothing.
#[derive(Clone)]
pub struct ObservedConnector {
    inner: MakeRustlsConnect,
    observer: KeyExchangeObserver,
}

impl std::fmt::Debug for ObservedConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObservedConnector")
            .field("observer", &self.observer)
            .finish_non_exhaustive()
    }
}

impl ObservedConnector {
    /// The observer to read once the connection is open.
    #[must_use]
    pub fn observer(&self) -> KeyExchangeObserver {
        self.observer.clone()
    }
}

impl<S> MakeTlsConnect<S> for ObservedConnector
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    type Stream = <MakeRustlsConnect as MakeTlsConnect<S>>::Stream;
    type TlsConnect = <MakeRustlsConnect as MakeTlsConnect<S>>::TlsConnect;
    type Error = <MakeRustlsConnect as MakeTlsConnect<S>>::Error;

    fn make_tls_connect(&mut self, domain: &str) -> Result<Self::TlsConnect, Self::Error> {
        self.observer.reset();
        MakeTlsConnect::<S>::make_tls_connect(&mut self.inner, domain)
    }
}

/// The TLS connector for a policy, or `None` when TLS is disabled.
pub fn observed_connector(options: &TlsOptions) -> Result<Option<ObservedConnector>, Diagnostic> {
    Ok(
        client_config_with_observer(options)?.map(|(config, observer)| ObservedConnector {
            inner: MakeRustlsConnect::new(config),
            observer,
        }),
    )
}

/// The key exchange group of one session, when it could be read back.
///
/// It is the group the client's own handshake settled on and is shown only when
/// that was read; `Unknown` never means classical, and never means post-quantum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyExchange {
    /// No group was read back for this session: TLS 1.2, a handshake that did
    /// not report one, or a server that does not say which protocol it used.
    Unknown,
    /// The group the handshake of this session derived its keys with.
    Negotiated(NamedGroup),
}

impl KeyExchange {
    /// Keeps a group only when the server agrees the session is TLS 1.3, since
    /// that is the only protocol the group is read for. A mismatch means the
    /// group may belong to another handshake, so it is dropped, not guessed.
    #[must_use]
    pub fn confirmed_against(self, server_protocol: &str) -> Self {
        if server_protocol == "TLSv1.3" {
            self
        } else {
            Self::Unknown
        }
    }

    /// The group's registered name, such as `X25519MLKEM768`.
    #[must_use]
    pub fn group_name(&self) -> Option<String> {
        match self {
            Self::Unknown => None,
            Self::Negotiated(NamedGroup::Unknown(code)) => {
                Some(format!("unrecognised group 0x{code:04x}"))
            }
            Self::Negotiated(group) => Some(format!("{group:?}")),
        }
    }

    /// A sentence for the connection report. It claims post-quantum protection
    /// only for a group that was read back and is one, and calls a group
    /// classical only when it is on a list of groups known to be.
    #[must_use]
    pub fn description(&self) -> String {
        let name = self.group_name().unwrap_or_default();
        match self.kind() {
            None => "The key exchange group was not read back for this session, \
                 so it is not claimed to be post-quantum."
                .to_owned(),
            Some(GroupKind::PostQuantum) => format!(
                "Key exchange {name} is post-quantum, so a quantum computer is believed \
                 unable to recover this session's keys from a recording of it. The \
                 certificate and its signature are still classical."
            ),
            Some(GroupKind::Classical) => {
                format!("Key exchange {name} is classical, not post-quantum.")
            }
            Some(GroupKind::Unclassified) => format!(
                "The key exchange group ({name}) is not one this client classifies, \
                 so it is not claimed to be post-quantum."
            ),
        }
    }

    /// What kind of group was negotiated, or `None` when none was read back.
    fn kind(&self) -> Option<GroupKind> {
        match self {
            Self::Unknown => None,
            Self::Negotiated(group) => Some(GroupKind::of(*group)),
        }
    }
}

/// What a negotiated group is known to be.
///
/// rustls answers "is it post-quantum" for the groups it lists, and a group it
/// does not list is not necessarily classical. So a group is called classical
/// only when it is on this explicit list of groups that are, and anything else
/// is left unclassified rather than guessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupKind {
    PostQuantum,
    Classical,
    Unclassified,
}

impl GroupKind {
    fn of(group: NamedGroup) -> Self {
        if group.post_quantum_secure() {
            return Self::PostQuantum;
        }
        match group {
            NamedGroup::X25519
            | NamedGroup::X448
            | NamedGroup::secp256r1
            | NamedGroup::secp384r1
            | NamedGroup::secp521r1
            | NamedGroup::FFDHE2048
            | NamedGroup::FFDHE3072
            | NamedGroup::FFDHE4096
            | NamedGroup::FFDHE6144
            | NamedGroup::FFDHE8192 => Self::Classical,
            _ => Self::Unclassified,
        }
    }
}

/// The verifier that checks the chain: explicit roots when given, otherwise the
/// operating system's own trust store.
fn base_verifier(
    options: &TlsOptions,
    provider: &Arc<rustls::crypto::CryptoProvider>,
) -> Result<Arc<dyn ServerCertVerifier>, Diagnostic> {
    let Some(path) = &options.root_cert else {
        let verifier =
            rustls_platform_verifier::Verifier::new(provider.clone()).map_err(|err| {
                Diagnostic::new(
                    DiagnosticKind::Tls,
                    "could not read this machine's certificate trust store",
                    "preparing certificate verification",
                )
                .likely_cause(err.to_string())
                .next_action(
                    "check the system trust store, supply sslrootcert, or connect with \
                 sslmode=require to accept encryption without an identity check",
                )
            })?;
        return Ok(Arc::new(verifier));
    };

    // An explicit root replaces the system store rather than adding to it,
    // which is what libpq's sslrootcert does and what someone pinning an
    // internal authority expects.
    let mut roots = rustls::RootCertStore::empty();
    for certificate in load_certificates(path)? {
        roots.add(certificate).map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Tls,
                format!("{} is not a usable trust root", path.display()),
                "preparing certificate verification",
            )
            .likely_cause(err.to_string())
            .next_action("check that the file holds a certificate authority in PEM form")
        })?;
    }

    rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map(|verifier| verifier as Arc<dyn ServerCertVerifier>)
        .map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Tls,
                "the trust root could not be used",
                "preparing certificate verification",
            )
            .likely_cause(err.to_string())
            .next_action("check the certificate in sslrootcert")
        })
}

fn load_certificates(path: &Path) -> Result<Vec<CertificateDer<'static>>, Diagnostic> {
    use rustls::pki_types::pem::PemObject;
    CertificateDer::pem_file_iter(path)
        .and_then(|iter| iter.collect::<Result<Vec<_>, _>>())
        .map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Tls,
                format!("could not read certificates from {}", path.display()),
                "preparing the TLS configuration",
            )
            .likely_cause(err.to_string())
            .next_action("check the path, and that the file is PEM-encoded")
        })
}

fn load_private_key(path: &Path) -> Result<PrivateKeyDer<'static>, Diagnostic> {
    use rustls::pki_types::pem::PemObject;
    PrivateKeyDer::from_pem_file(path).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Tls,
            format!("could not read a private key from {}", path.display()),
            "preparing the TLS configuration",
        )
        .likely_cause(err.to_string())
        .next_action(
            "check the path, and that the key is PEM-encoded and not encrypted: \
             encrypted keys are not supported yet",
        )
    })
}

/// Verifies the chain but not the host name, which is what `verify-ca` means.
///
/// It exists for the setup where a certificate is trusted but presented under a
/// name that does not match, such as a load balancer or an internal address. It
/// is a real, weaker guarantee, and the interface never shows it as verify-full.
#[derive(Debug)]
struct NameAgnostic {
    inner: Arc<dyn ServerCertVerifier>,
}

impl ServerCertVerifier for NameAgnostic {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        ) {
            // The one error this mode forgives, and only this one. Every other
            // failure, including an untrusted or expired chain, still fails.
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::NotValidForName))
            | Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// A verifier that accepts any certificate.
///
/// Used only for `sslmode=require` and `sslmode=prefer`, where libpq also does no
/// verification. Signature checking is still delegated to the crypto provider, so
/// the handshake itself remains sound; what is absent is any statement about who
/// is on the other end. Every place this applies says so in words.
#[derive(Debug)]
struct NoIdentityCheck {
    provider: Arc<CryptoProvider>,
}

impl NoIdentityCheck {
    fn new(provider: CryptoProvider) -> Self {
        Self {
            provider: Arc::new(provider),
        }
    }
}

impl ServerCertVerifier for NoIdentityCheck {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// What protection the session actually ended up with, according to the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsState {
    /// TLS was not requested.
    Disabled,
    /// TLS was requested but the server did not use it. Only reachable under
    /// `prefer`, and always shown rather than glossed over.
    NotNegotiated,
    /// The server would not say whether TLS is in use, because `pg_stat_ssl` was
    /// not readable. Reported as unknown rather than assumed from the request.
    Unknown,
    /// TLS is in use.
    Active {
        /// Protocol version reported by the server, for example `TLSv1.3`.
        version: String,
        /// Cipher suite reported by the server.
        cipher: String,
        /// The mode that was requested, which determines what was verified.
        mode: SslMode,
        /// The key exchange group this client's handshake used, when it was
        /// read back from that handshake. `pg_stat_ssl` cannot supply it.
        key_exchange: KeyExchange,
    },
}

impl TlsState {
    /// A compact label. Always states what was verified, and names the key
    /// exchange group only when it was read back from this session.
    #[must_use]
    pub fn label(&self) -> String {
        let protection = self.protection_label();
        match self {
            Self::Active { key_exchange, .. } => match key_exchange.group_name() {
                Some(group) => format!("{protection} {group}"),
                None => protection,
            },
            _ => protection,
        }
    }

    /// The label without the key exchange group.
    ///
    /// Stable for as long as the transport protection is, so it can bind a
    /// record to a connection without the record breaking when a server starts
    /// or stops offering a different group.
    #[must_use]
    pub fn protection_label(&self) -> String {
        match self {
            Self::Disabled => "TLS off".to_owned(),
            Self::NotNegotiated => "TLS not negotiated".to_owned(),
            Self::Unknown => "TLS state unknown".to_owned(),
            Self::Active { mode, version, .. } => format!("TLS {version} {}", mode.as_str()),
        }
    }

    /// The full sentence used in the connection report and the error panel.
    #[must_use]
    pub fn description(&self) -> String {
        match self {
            Self::Disabled => "The connection is not encrypted (sslmode=disable).".to_owned(),
            Self::NotNegotiated => {
                "The server did not offer TLS and sslmode=prefer allows that, so this \
                 connection is not encrypted."
                    .to_owned()
            }
            Self::Unknown => {
                "This session could not read pg_stat_ssl, so whether the connection is \
                 encrypted cannot be confirmed from here."
                    .to_owned()
            }
            Self::Active {
                version,
                cipher,
                mode,
                key_exchange,
            } => format!(
                "{version} using {cipher}. With sslmode={}, this gives {}. {}",
                mode.as_str(),
                mode.guarantee(),
                key_exchange.description()
            ),
        }
    }

    /// Whether traffic is encrypted.
    #[must_use]
    pub const fn is_encrypted(&self) -> bool {
        matches!(self, Self::Active { .. })
    }
}

#[cfg(test)]
mod tests;
