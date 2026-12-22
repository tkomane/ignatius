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
- **The negotiated group is shown when it was read back, and says so when it
  was not.** See "Showing the negotiated group" below.

### Showing the negotiated group (amended 2026-12-19)

A client that offers the hybrid group is not a connection that used it, so the
connection details, the plain connection summary and the `--check` report name the
group a session negotiated, for example `TLS TLSv1.3 verify-full X25519MLKEM768`,
and never describe a session as post-quantum on the strength of what was offered.

`pg_stat_ssl` has no column for the group, and `tokio-postgres-rustls` keeps the
rustls connection private, so neither the server nor the connector can say.
rustls can. After a TLS 1.3 handshake has verified the server's Finished message
it passes the group the server chose to the configuration's session store, as a
hint for the next connection to that name. `src/postgres/tls.rs` installs a store
that keeps the answer for its own connection and nothing else
(`KeyExchangeObserver`).

Routes considered, smallest first:

- **Session store hook (chosen).** A public rustls trait, no new crate, no
  `unsafe`, no leaked allocations, and no change to the connector. The group is
  the one the live handshake derived its keys with.
- **Wrapping the key exchange groups.** The provider holds `&'static` groups, so
  recording per connection needs a leaked wrapper for every connection or global
  state to tell connections apart.
- **Replacing or vendoring the connector.** It would expose the connection, but
  means owning its channel binding and certificate digest code.
- **A second probing handshake.** Rejected: the server could choose differently
  for the probe than for the live session, which would report a group the session
  never used.

What it does and does not tell:

- **Read for TLS 1.3 only.** rustls does not call the store for TLS 1.2, so those
  sessions report the group as not read back. None of the TLS 1.2 groups is
  post-quantum, so nothing is claimed that could be wrong.
- **Kept only when the server agrees.** The group is the client's record and the
  version is the server's view of its own end. The group is dropped unless
  `pg_stat_ssl` reports `TLSv1.3`.
- **One connection attempt.** One configuration is reused across every address a
  host name resolves to, so the observer is cleared when tokio-postgres begins
  each attempt. An earlier attempt that finished a handshake and then failed
  cannot be reported for a later one.
- **Resumption is off and no hint is returned.** Every handshake is a full one,
  so it reaches the store, and a returned hint would make rustls offer only that
  group next time and drop the hybrid share. Each connection already built its
  own configuration, so no ticket was ever reused.
- **The client's leg.** Behind a pooler or proxy that ends TLS, the group is the
  one negotiated with the proxy, while `pg_stat_ssl` describes the proxy's own
  connection to the server.
- **Classical is a list, not a default.** A group is called classical only when
  it is on an explicit list of groups known to be. rustls's own post-quantum
  answer omits `secp384r1MLKEM1024`, so a group on neither list is reported as
  not classified rather than as classical. A test checks every group the client
  offers, so a rustls update that adds one fails the build.
- **Confidentiality of the key exchange only.** A post-quantum group does not
  make the certificate or its signature post-quantum.

Costs accepted with the change:

- **A C library in the build.** `aws-lc-sys` compiles AWS-LC with the platform C
  compiler. On Windows the `rustls` feature enables prebuilt NASM objects, so no
  assembler is installed. macOS needed neither CMake nor NASM locally.
- **Licences.** The new crates declare ISC, Apache-2.0, MIT and BSD-3-Clause,
  all already on the `deny.toml` allow list. The `aws-lc-sys` 0.48.0 `LICENSE`
  file also records BoringSSL, OpenSSL/SSLeay (Apache-2.0), `mlkem-native`,
  `mldsa-native`, Fiat Cryptography, `s2n-bignum`, Jitter Entropy RNG
  (BSD-3-Clause) and CC0 reference code notices that crate metadata does not
  enumerate. That release notice obligation is satisfied by root
  `THIRD_PARTY_NOTICES.md`, shipped in the repository and attached alongside
  release sidecars on GitHub Releases without altering the single-binary
  archive contract.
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
