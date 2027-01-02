# PostgreSQL Terminal Client Landscape (January 2027)

**Research date:** 2027-01-02. **Scope:** PostgreSQL 14-19 lifecycle, ten peer database clients, hybrid post-quantum TLS 1.3 (`X25519MLKEM768`), terminal accessibility standards, and honest positioning for Ignatius (`0.1.0-rc.5`).

## Summary

PostgreSQL 14 reached end-of-life on 2026-11-12 and PostgreSQL 19.0 launched on 2026-11-19, leaving PostgreSQL 15 through 19 as the five community-supported major releases while terminal tools remain split between pleasant multi-database explorers and production-trustworthy `psql`. Ignatius occupies the narrow gap between them as a PostgreSQL-only terminal workbench and scriptable CLI (`0.1.0-rc.5`, a public test version since 30 December 2026, with no stable release yet) focused on verified TLS state including hybrid `X25519MLKEM768` read-back, text-labeled environment classification, stable exit codes, and `NO_COLOR`/WCAG AA accessibility rather than multi-database breadth, AI SQL generation, or surpassing `psql` fidelity.

---

## 1. Methodology and Baseline

This report refreshes the historical snapshot in [docs/product/landscape.md](../product/landscape.md) (originally 2026-08-15, with naming re-checks on 2026-12-22 and 2026-12-28). Baseline Ignatius facts come directly from the files of this repository as they were at `0.1.0-rc.5`. The test version `0.1.0-rc.6` replaced that one later the same day:

- Product identity and version: `Ignatius` (`ignatius`), version `0.1.0-rc.5`, Rust edition `2024`, MSRV `1.90`, Apache-2.0, `publish = false` ([Cargo.toml](../../Cargo.toml), [src/branding.rs](../../src/branding.rs)).
- Support window and TLS capabilities: [docs/support/compatibility.md](../support/compatibility.md) and [ADR-0004](../architecture/decisions/0004-tls-and-trust.md).
- Data retention and redaction boundaries: [docs/security/data-handling.md](../security/data-handling.md).
- Process exit codes (11 codes: `0`, `1`, `2`, `3`, `4`, `5`, `6`, `7`, `8`, `9`, `70`): [src/exit_code.rs](../../src/exit_code.rs).
- Palette and contrast enforcement: [docs/design/theme-tokens.md](../design/theme-tokens.md).

External facts were gathered on 2027-01-02 using primary vendor pages, official documentation, package registries, and GitHub repositories. Claims that could not be confirmed verbatim from a primary page appear in Section 7 (`Unresolved`).

---

## 2. PostgreSQL 14-19 Lifecycle

Under the [PostgreSQL versioning policy](https://www.postgresql.org/support/versioning/), each major version receives community support and periodic minor bug/security releases for 5 years from its initial release.

On 2026-11-12, the PostgreSQL Global Development Group issued a coordinated multi-version release covering `18.7`, `17.12`, `16.16`, `15.20`, and the final PostgreSQL 14 patch `14.25` ([PostgreSQL releases](https://www.postgresql.org/about/news/)). One week later, on 2026-11-19, [PostgreSQL 19.0](https://www.postgresql.org/about/news/) reached general availability, introducing `REPACK (CONCURRENTLY)`, `pg_plan_advice`, restart-free logical replication enablement from `wal_level = replica`, standby `WAIT`, parallel index autovacuum, and new monitoring views (`pg_stat_lock`, `pg_stat_recovery`, `pg_stat_autovacuum_scores`).

| Major version | Initial release | End-of-life (EOL) | Status on 2027-01-02 | Latest minor seen | Ignatius status (`0.1.0-rc.5`) |
| --- | --- | --- | --- | --- | --- |
| PostgreSQL 14 | 2021-09-30 | 2026-11-12 | EOL (unsupported) | 14.25 (2026-11-12, final) | Best-effort in `0.1.x`; drop planned for `0.2.0` |
| PostgreSQL 15 | 2022-10-13 | 2027-11-11 | Supported | 15.20 (2026-11-12) | Digest-pinned CI supported |
| PostgreSQL 16 | 2023-09-14 | 2028-11-09 | Supported | 16.16 (2026-11-12) | Digest-pinned CI supported |
| PostgreSQL 17 | 2024-09-26 | 2029-11-08 | Supported | 17.12 (2026-11-12) | Digest-pinned CI supported |
| PostgreSQL 18 | 2025-09-25 | 2030-11-14 | Supported | 18.7 (2026-11-12) | Digest-pinned CI supported; adds `ssl_groups` |
| PostgreSQL 19 | 2026-11-19 | 2031-11-19 (see Section 7) | Supported (current major) | 19.0 (2026-11-19) | Planned for `0.2.0` (not yet in `0.1.0` matrix) |

Sources: [PostgreSQL Versioning Policy](https://www.postgresql.org/support/versioning/), [PostgreSQL News (14, 19.0, 2026-11-12 update)](https://www.postgresql.org/about/news/), [endoflife.date/postgresql](https://endoflife.date/postgresql), and [docs/support/compatibility.md](../support/compatibility.md).

**Key implication for Ignatius:** `0.1.0` still targets PostgreSQL 14 through 18 with digest-pinned CI matrices. Moving the support window to PostgreSQL 15 through 19 in `0.2.0` aligns directly with upstream community support and clears the way to test PostgreSQL 19 features such as `pg_stat_lock`, `pg_stat_recovery`, and `psql` prompt/display additions.

---

## 3. Peer PostgreSQL Client Comparison

The ten peers below cover line-oriented CLIs, pagers, terminal UIs, desktop GUIs, and commercial IDEs. Every tool is actively maintained as of January 2027. For completeness, `Harlequin` and `Beekeeper Studio` were tracked in the August 2026 snapshot ([docs/product/landscape.md](../product/landscape.md)) and are omitted from this refreshed ten-peer core table.

| Client | Latest version seen | Active status | License | Architecture | Primary strengths | Key gaps (relative to Ignatius focus) |
| --- | --- | --- | --- | --- | --- | --- |
| [`psql`](https://www.postgresql.org/docs/current/app-psql.html) | Ships with PG 19.0 (2026-11-19) | Active (core PostgreSQL) | PostgreSQL | C CLI using `libpq` | Reference PG fidelity, full `libpq` matrix, scripting, PG 19 adds `%S` search path, `%i` hot standby, `\pset display_true`/`display_false`, `\dRp+`/`\dRs+`/`\dX+` comments | Line-oriented REPL and pager only; no full-screen query/grid workbench; no built-in text-labeled prod confirmation gate |
| [`pgcli`](https://github.com/dbcli/pgcli) | `4.8.1` ([PyPI](https://pypi.org/project/pgcli/), 2026-12-27) | Active | BSD-3-Clause | Python REPL (`prompt_toolkit`, `psycopg` 3, `pgspecial`, `cli_helpers`, `click`) | Context-aware SQL autocomplete, syntax highlighting, `psql` backslash commands via `pgspecial` | Scrolling REPL rather than full-screen grid TUI; Python runtime dependency; does not surface negotiated TLS key-exchange group |
| [`usql`](https://github.com/xo/usql) | `v0.22.2` ([GitHub](https://github.com/xo/usql/releases), 2026-12-27) | Active | MIT | Go CLI (`database/sql`, `xo/dburl`, build-tagged drivers) | `psql`-style REPL across many databases, named connections (`\cset`), cross-DB `\copy`, `.usqlrc` compatibility | Multi-database abstraction limits deep PG-only semantics; line-oriented CLI rather than TUI workbench |
| [`pspg`](https://github.com/okbob/pspg) | `5.9.2` (late Nov 2026; see Section 7) | Active | BSD-2-Clause | C / `ncurses` tabular pager (`st_menu`) | Fast table-aware pager for `psql`, MySQL, `pgcli`, CSV, TSV; frozen headers/columns, bookmarks, block copy | Display pager only; not a database client, SQL editor, connection manager, or TLS inspector |
| [`pgAdmin 4`](https://www.pgadmin.org/) | `v9.20` (2026-12-10, [pgadmin.org/news](https://www.pgadmin.org/news/)) | Active | PostgreSQL | Python (Flask) backend + ReactJS frontend; Electron desktop or WSGI web server mode | Complete PG admin suite, visual tools, server mode with LDAP/Kerberos/OAuth2/OIDC, Entra ID and PG 18/19 support | Heavy Electron/web stack; not terminal-native, SSH-friendly, or scriptable as a single CLI binary |
| [`DBeaver` CE](https://github.com/dbeaver/dbeaver) | `26.3.1` (2026-12-20, [dbeaver.io](https://dbeaver.io/)) | Active | Apache-2.0 | Java / Eclipse RCP / OSGi desktop GUI with JDBC drivers (bundled OpenJDK 25) | Broad multi-DB GUI, mature grid/ER/SQL tooling; late 2026 adds DataDam sync, MCP bridge, Ollama/DeepSeek AI options | Heavy JVM footprint; desktop GUI only (not TUI/headless); multi-DB abstraction and AI/sync features diverge from local-first PG focus |
| [`DataGrip`](https://www.jetbrains.com/datagrip/) | Not published on landing page | Active (commercial) | Commercial (free non-commercial tier; ~$109/yr individual, ~$259/user/yr org; perpetual fallback after 12 mo) | Java / JetBrains IDE platform with JDBC drivers | Deep code intelligence, refactoring, schema navigation, optional AI Pro add-on | Proprietary; JVM IDE footprint; no terminal/TUI or headless automation mode |
| [`TablePlus`](https://tableplus.com/) | Not published on landing page | Active (commercial) | Commercial (free tier capped at 2 tabs/windows/filters; $99 one-time perpetual w/ 1 yr updates, or $99/yr sub min 3 seats) | Native OS GUIs (macOS, Windows, Linux, iOS) wrapping multi-DB engines | Fast native startup, clean grid editing, broad DB engine support | Proprietary; GUI only (no TUI/CLI automation); multi-DB abstraction rather than PG-only depth |
| [`Rainfrog`](https://github.com/achristmascarl/rainfrog) | `v0.4.7` ([GitHub](https://github.com/achristmascarl/rainfrog/releases), 2026-11-11) | Active | MIT | Rust TUI | Lightweight Vim-style TUI, PG Tier 1 plus MySQL/SQLite Tier 2 (plus DuckDB/Redshift/Oracle) | Multi-database scope; lacks documented 11-code headless CLI contract, `X25519MLKEM768` read-back, and explicit text-labeled prod gates |
| [`lazysql`](https://github.com/jorgerojas26/lazysql) | `v0.7.0` (2026-10-12) | Active | MIT | Go TUI (`lazygit`-inspired) | Cross-platform TUI supporting PG, MySQL, SQLite, MSSQL (growing ClickHouse/MongoDB) | Multi-database scope; interactive TUI only rather than paired scriptable CLI with documented exit codes |
| **Ignatius** (baseline) | `0.1.0-rc.5` (public test version, 2026-12-30) | Active pre-1.0 | Apache-2.0 | Rust TUI + CLI (`ratatui`, `crossterm`, `tokio`, `tokio-postgres`, `rustls` + `aws-lc-rs`) | Negotiated TLS & `X25519MLKEM768` read-back, refusal of unsupported security params, text-labeled `[PROD]` guards, 11 exit codes, WCAG AA build tests, `NO_COLOR`/plain mode | No multi-DB, no AI SQL, no stable release yet, `pgcli` still leads schema autocomplete, `psql` remains the PG fidelity reference, PG 19 pending `0.2.0` |

Note on `Rainfrog`: In the August 2026 landscape note, Rainfrog was described as PostgreSQL-shaped; its repository documentation now explicitly classifies PostgreSQL as Tier 1 and MySQL and SQLite as Tier 2 alongside other supported engines ([achristmascarl/rainfrog](https://github.com/achristmascarl/rainfrog)).

---

## 4. Hybrid Post-Quantum TLS 1.3 (`X25519MLKEM768`)

### Ecosystem status (as of 2027-01-02)

`X25519MLKEM768` pairs classical `X25519` ECDH with NIST FIPS 203 `ML-KEM-768` inside TLS 1.3 to protect recorded traffic against future quantum decryption ("harvest now, decrypt later"). It protects key-exchange confidentiality only; server certificates and signatures remain classical.

- **`rustls` and `aws-lc-rs`:** `rustls` deprecated its `ring` default provider in `0.23.48` because `ring` does not implement post-quantum key exchange ([ADR-0004](../architecture/decisions/0004-tls-and-trust.md)). With `aws-lc-rs` (`aws_lc_rs` feature backed by AWS-LC), `rustls` `0.23.49` supports and prefers `X25519MLKEM768` on TLS 1.3 and falls back transparently to classical groups when a peer does not negotiate it. See Section 7 regarding the historical `prefer-post-quantum` feature flag vs `default_provider()` behavior.
- **PostgreSQL server side:** PostgreSQL 18 replaced `ssl_ecdh_curve` with `ssl_groups` (a colon-separated list passed to OpenSSL's `SSL_CTX_set1_groups_list`) ([PostgreSQL 18 runtime config](https://www.postgresql.org/docs/18/runtime-config-connection.html)). PostgreSQL does not offer `X25519MLKEM768` by default; the default observed on PostgreSQL 18.7 is `X25519:prime256v1` ([ADR-0004](../architecture/decisions/0004-tls-and-trust.md)). Enabling hybrid PQ requires PostgreSQL 18+ built against OpenSSL 3.5+ with `ssl_groups = 'X25519MLKEM768:X25519:prime256v1'` (and compatible OS crypto policy on distributions that restrict PQ groups by default).

### Ignatius implementation and limits

Ignatius pins `rustls = "0.23.49"` with `features = ["std", "aws_lc_rs", "tls12", "logging"]`, `tokio-postgres-rustls = "0.14.0"`, and `rustls-platform-verifier = "0.7.0"` ([Cargo.toml](../../Cargo.toml), [src/postgres/tls.rs](../../src/postgres/tls.rs)).

- **Read-back, never assumed:** `pg_stat_ssl` has no column for the TLS 1.3 key-exchange group, and `tokio-postgres-rustls` hides the inner `rustls` connection. Ignatius installs a per-connection `KeyExchangeObserver` session-store hook that records the server-selected group only after the TLS 1.3 Finished message is verified, clears it across multi-host attempts, disables ticket resumption, and drops the value unless `pg_stat_ssl` agrees the version is `TLSv1.3` ([ADR-0004](../architecture/decisions/0004-tls-and-trust.md)).
- **Explicit classical list:** A group is labeled post-quantum only when negotiated as a PQ group (e.g., `TLS TLSv1.3 verify-full X25519MLKEM768`); TLS 1.2 or unread groups report as not read back.
- **Operational trade-off:** The hybrid key share is `1,216` bytes, increasing the TLS `ClientHello` to roughly `1.5 KB`. There is not yet a user flag to disable `X25519MLKEM768` for buggy middleboxes.
- **Supported `sslmode` matrix:** [docs/support/compatibility.md](../support/compatibility.md) documents `disable`, `allow`/`prefer`, `require`, `verify-ca`, and `verify-full`, plus `sslrootcert`, `sslcert`, and `sslkey` (note: an earlier unamended paragraph in [ADR-0004](../architecture/decisions/0004-tls-and-trust.md) still states `verify-ca` and client certs were deferred in August 2026).

---

## 5. Terminal Accessibility, `NO_COLOR`, and WCAG 2.2

Three open standards frame accessible terminal UX in 2027:

1. **[`NO_COLOR`](https://no-color.org/):** Command-line software that emits ANSI color by default should disable ANSI color when the `NO_COLOR` environment variable is present and non-empty (regardless of its value, e.g., `NO_COLOR=1` or `NO_COLOR=false`). An empty `NO_COLOR=""` does not disable color.
2. **[WCAG 2.2 SC 1.4.3 & SC 1.4.11](https://www.w3.org/TR/WCAG22/) (Level AA):** Normal text requires a luminance contrast ratio of at least `4.5:1` (`3:1` for large text, at least 18 pt regular or 14 pt bold). Non-text UI components and meaningful graphical objects require at least `3:1` against adjacent colors.
3. **[WCAG 2.2 SC 1.4.1](https://www.w3.org/TR/WCAG22/) (Level A, Use of Color):** Color must never be the sole visual means of conveying information, indicating an action, prompting a response, or distinguishing an element.

How Ignatius applies these standards (with explicit boundaries):

- **Build-time palette checks:** All seven built-in palettes (`atelier`, `paper`, `dark`, `light`, `high-contrast`, `field-industrial`, `material`) are tested for WCAG relative luminance `>= 4.5:1` across all four surface tiers for every non-border token (`>= 7:1` across every token in `high-contrast`) ([docs/design/theme-tokens.md](../design/theme-tokens.md)). Resolved RGB checks do not guarantee contrast after terminal color quantization, `DIM` rendering, or display calibration.
- **`NO_COLOR` and `TERM=dumb`:** Both `NO_COLOR` and `TERM=dumb` override even explicit color flags in Ignatius ([src/cli/mod.rs](../../src/cli/mod.rs)), and `ignatius doctor` reports `NO_COLOR` state explicitly.
- **Text-first meaning:** Environment classification is declared by the user (never guessed from hostnames) and shown as a word (such as `[PROD]`), matching SC 1.4.1. When color is off, SQL keywords rely on bold weight and comments on dim weight rather than hue alone.
- **Line-oriented alternative:** Full-screen TUIs remain difficult for screen readers. Ignatius provides `--plain` mode for screen-reader and piped workflows, though full interactive human testing across Windows terminals and screen readers remains open ([docs/support/compatibility.md](../support/compatibility.md)).

---

## 6. Honest Positioning and Naming Status

Consistent with [docs/product/landscape.md](../product/landscape.md), the evidence does **not** support three common marketing claims:

- **Not multi-database:** Ignatius is PostgreSQL-only by design. Users who need MySQL, SQLite, MSSQL, or DuckDB in one tool should use `usql`, `Rainfrog`, `lazysql`, `DBeaver`, `DataGrip`, or `TablePlus`.
- **Not an AI SQL client:** Ignatius rejects AI-generated SQL and telemetry to keep a local-first security boundary. Teams wanting MCP bridges or LLM assistants should look at `DBeaver` (`26.3.1`), `DataGrip` (AI Pro), or `pgAdmin 4` v9.x.
- **Not higher PostgreSQL fidelity than `psql`:** `psql` is the reference implementation shipped with PostgreSQL itself. The defensible claim is PostgreSQL fidelity inside a full-screen terminal workbench, not fidelity beyond `psql`.

What **is** differentiated in the 2027 landscape:

1. **Truthful, read-back transport state:** Showing negotiated `pg_stat_ssl` TLS version and client-observed TLS 1.3 key-exchange group (`X25519MLKEM768` vs classical vs not read back), refusing unsupported security parameters with exit `3`, and never silently retrying without TLS.
2. **Non-color production safeguards:** Explicit user-declared environment labels (`[PROD]`), reviewed cell updates and production prompts, and zero silent password storage (`secrecy::SecretString` and single `diagnostics::redaction` path, with no OS credential store per ADR-0011).
3. **One paired workbench and scriptable CLI:** Eleven stable exit codes (`0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 70`), machine-readable JSON/NDJSON/CSV/TSV/Markdown/`insert` outputs, `NO_COLOR`/`--plain` parity, and atomic `.partial` export publication.

**Known naming collision (2026-12-28 check):** `ignatius` remains unregistered on crates.io, npm, and PyPI, and absent from Homebrew core, but [noormdev/ignatius](https://github.com/noormdev/ignatius) (a Markdown data-model generator tagged `postgresql`, v0.27.1 on 2026-12-01) also installs an `ignatius` binary to `~/.local/bin` ([docs/product/landscape.md](../product/landscape.md)). The project owner kept the name and documented a warning in the install guide. Formal trademark searches and domain registration remain owner-only tasks before the stable release `0.1.0`.

---

## 7. Unresolved

1. **PostgreSQL 19 EOL date convention:** Sources list PostgreSQL 19 EOL as `2031-11-19` (exactly 5 years after `2026-11-19`). Under PostgreSQL's historical second-Thursday-of-November minor-release cadence, that date would be `2031-11-13`. Verify directly against the live HTML table at `postgresql.org/support/versioning/` before finalizing `0.2.0` release docs.
2. **`pspg` `5.9.2` primary GitHub release date:** Search results returned the SourceForge mirror date (late November / 2026-11-29) rather than the exact timestamp from `github.com/okbob/pspg/releases`.
3. **Commercial GUI exact build numbers:** Neither `DataGrip` nor `TablePlus` publishes a current version number on its main landing page; pricing for `DataGrip` (~$109/yr individual, ~$259/user/yr org) came from secondary summaries cross-checked against `jetbrains.com/datagrip/` and should be confirmed at purchase time.
4. **`rustls` `prefer-post-quantum` flag status in `0.23.49`:** Search results mention both the `prefer-post-quantum` feature flag and its later evolution/deprecation in the `0.23` line; Ignatius's `Cargo.toml` omits it while [ADR-0004](../architecture/decisions/0004-tls-and-trust.md) states `aws_lc_rs` `default_provider()` already places `X25519MLKEM768` first. Confirm against `rustls` `0.23.49` release notes if upgrading further.
5. **Pre-18 PostgreSQL post-quantum TLS:** Offering `X25519MLKEM768` on PostgreSQL 17 and earlier was not checked in [ADR-0004](../architecture/decisions/0004-tls-and-trust.md) or in this pass.
6. **Live cloud IAM, Windows terminals, and legal clearance:** Live authentication against Azure Entra, AWS RDS/Aurora, and Google Cloud SQL, native Windows hand-terminal/screen-reader testing, and formal trademark/domain registration remain unverified.
