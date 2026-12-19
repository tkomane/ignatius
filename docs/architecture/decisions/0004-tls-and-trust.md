# ADR-0004: rustls with the platform trust store

- Status: Accepted, amended 2026-12-19 (crypto provider)
- Date: 2026-08-15

## Context

`sslmode` values are not interchangeable, and conflating them is the most
consequential lie a database client can tell. `require` encrypts and verifies
nothing. `verify-full` checks the chain and the host name. A user who believes
they have the second while holding the first has no protection against an active
attacker.

## Decision

rustls 0.23.49 or later with the `aws-lc-rs` provider, `tokio-postgres-rustls` as
the connector, and `rustls-platform-verifier` for trust decisions so the macOS
Keychain, the Windows certificate stores and the usual Linux bundles work without
exporting anything.

### Post-quantum key exchange (amended 2026-12-19)

The provider was `ring` until this amendment. `ring` has no post-quantum key
exchange, and rustls 0.23.48 deprecated its default provider for that reason.
A client that cannot offer one leaves every recorded session open to a quantum
computer later, which is not acceptable for a database client. The provider is
now `aws-lc-rs`, whose first key exchange preference is the hybrid
`X25519MLKEM768`.

What this does and does not give:

- **Hybrid key exchange only.** X25519 and ML-KEM-768 are combined, so a session
  stays safe unless both are broken. It applies to **TLS 1.3 only**.
- **Only when the server offers it.** A server that does not, and every TLS 1.2
  server, gets a classical group and the connection works as before. Nothing is
  retried or downgraded by the client.
- **PostgreSQL does not offer it by default.** The default `ssl_groups` is
  `X25519:prime256v1`, observed on the 18.7 fixture. A server needs PostgreSQL 18
  built against OpenSSL 3.5 or later and `ssl_groups` naming `X25519MLKEM768`,
  for example `X25519MLKEM768:X25519:prime256v1`. How to offer it on PostgreSQL 17
  and earlier was not checked.
- **Certificates and signatures stay classical.** This protects confidentiality
  against later decryption. It does not make server identity quantum-safe.
- **The product does not yet show the negotiated group.** `pg_stat_ssl` has no
  column for it, and the connector does not expose it, so the status bar never
  claims a connection is post-quantum. A test reads the group back from a real
  handshake instead.

Costs accepted with the change:

- **A C library in the build.** `aws-lc-sys` compiles AWS-LC with the platform C
  compiler. On Windows the `rustls` feature enables prebuilt NASM objects, so no
  assembler is installed. macOS needed neither CMake nor NASM locally.
- **Licences.** The new crates declare ISC, Apache-2.0, MIT and BSD-3-Clause,
  all already on the `deny.toml` allow list. The AWS-LC source tree also carries
  OpenSSL-derived code under the OpenSSL licence in its own LICENSE file, which
  the crate metadata does not list. Shipping binaries needs third-party notices
  that include it; the repository has no notices file yet. That is a release
  decision for the owner, not something this change settles.
- **Larger first flight.** The hybrid key share is 1,216 bytes, so the
  ClientHello grows to about 1.5 KB. A middlebox that mishandles large
  ClientHello messages could break a connection that worked before. There is no
  switch to turn the group off yet.

Supported modes in this release: `disable`, `prefer`, `require`, `verify-full`.
`verify-ca` is **refused with an explanatory error**, not silently treated as
something else.

The negotiated state is not assumed from what was requested. It is read back from
the server through `pg_stat_ssl`, and reported as `Unknown` when that view is not
readable.

## Alternatives considered

- **native-tls.** Uses each platform's own stack, which is attractive, but gives
  less control over the policy differences between the `sslmode` values and less
  consistent error detail across platforms.
- **rustls with `webpki-roots`.** A bundled root store means the product's idea
  of trust silently diverges from the machine's, including for corporate
  interception roots that are legitimately installed. Rejected.
- **Implementing `verify-ca` by ignoring host name errors.** Possible, but it is
  a security-relevant custom verifier written under time pressure. Refusing is
  the honest answer until it can be built and tested properly.

## Consequences

- A TLS failure is never retried without TLS. Verified by test.
- Remote hosts default to `verify-full`; loopback and Unix sockets default to
  `prefer`, decided from the literal address, never guessed from a name.
- Client certificates, `sslrootcert`, `channel_binding` and `gssencmode` are not
  supported, and supplying any of them fails the connection rather than
  proceeding with weaker protection than the user asked for.

## Reversibility

Medium. The policy is in `src/postgres/tls.rs` and `src/connection/target.rs`.
