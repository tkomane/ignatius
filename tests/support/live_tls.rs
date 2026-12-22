//! Addresses for tests that connect to the TLS development server.

/// The certificate authority that `cargo xtask db up` generates.
fn development_ca() -> String {
    format!("{}/docker/tls/generated/ca.crt", env!("CARGO_MANIFEST_DIR"))
}

/// Makes a repository-relative `sslrootcert` absolute, so that the client finds
/// it from any directory. An address without one is returned unchanged.
pub(crate) fn with_absolute_root_certificate(uri: &str) -> String {
    let Some((prefix, after)) = uri.split_once("sslrootcert=") else {
        return uri.to_owned();
    };
    let (path, rest) = match after.find('&') {
        Some(end) => after.split_at(end),
        None => (after, ""),
    };
    let resolved = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!(
            "{}/{}",
            env!("CARGO_MANIFEST_DIR"),
            path.strip_prefix("./").unwrap_or(path)
        )
    };
    let fallback = development_ca();
    let found =
        if !std::path::Path::new(&resolved).exists() && std::path::Path::new(&fallback).exists() {
            fallback
        } else {
            resolved
        };
    format!("{prefix}sslrootcert={found}{rest}")
}

/// The address of the TLS server with `verify-full` and a root certificate.
///
/// Whatever is missing is added, on any port and even when the certificate file
/// does not exist. The client then refuses to connect and the test fails. Left
/// alone, a loopback address means `sslmode=prefer`, which verifies nothing.
/// The last value of a repeated parameter wins, so a weaker mode is overridden.
pub(crate) fn verifying_the_certificate(uri: &str) -> String {
    let mut uri = with_absolute_root_certificate(uri);
    uri.push(if uri.contains('?') { '&' } else { '?' });
    uri.push_str("sslmode=verify-full");
    if !uri.contains("sslrootcert=") {
        uri.push_str("&sslrootcert=");
        uri.push_str(&development_ca());
    }
    uri
}
