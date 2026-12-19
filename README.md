<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/banner-light.svg" />
  <img src="docs/assets/banner-dark.svg" alt="Ignatius, the PostgreSQL workbench for your terminal" width="96%" />
</picture>

<p><em>A fast, full-powered PostgreSQL workbench for your terminal.</em></p>

[![CI](https://github.com/tkomane/ignatius/actions/workflows/ci.yml/badge.svg)](https://github.com/tkomane/ignatius/actions/workflows/ci.yml)
[![PostgreSQL 14-18](https://img.shields.io/badge/postgresql-14--18-25486B?labelColor=1B1917&logo=postgresql&logoColor=FAF5EC)](docs/support/compatibility.md)
[![Telemetry: none](https://img.shields.io/badge/telemetry-none-144F63?labelColor=1B1917)](docs/security/data-handling.md)
[![License](https://img.shields.io/badge/license-Apache--2.0-4B443C?labelColor=1B1917)](LICENSE)

<a href="#quick-start">Quick start</a> &middot;
<a href="#everyday-keys">Keys</a> &middot;
<a href="#connecting">Connecting</a> &middot;
<a href="#scripting-and-ci">Scripting</a> &middot;
<a href="#screenshots">Screenshots</a> &middot;
<a href="#documentation">Docs</a>

<br />

<img src="docs/assets/screenshots/workbench-atelier.png" alt="The Atelier workbench with SQL editor tabs, namespace braces for schemas, numbered-list icons for sequences, and a sorted result grid distinguishing null, empty text, and literal NULL." width="96%" />

</div>

Ignatius is a PostgreSQL workbench that runs in your terminal: one fast, local Rust binary with a multi-tab SQL editor, a live schema tree, `EXPLAIN ANALYZE` forensics, A/B benchmarks, ER diagrams and schema diffs. The same engine also runs headlessly for scripts and CI.

No account, no cloud sync, no telemetry. It is keyboard-first with optional mouse support, works over SSH, and keeps guardrails on when you need them: `[PROD]` badges, `--read-only` server transactions and reviewed confirmations before writes.

**Fast.** Instant startup and async execution that yields to every keystroke.<br />
**Deep.** SQL studio, schema-aware completion, plan forensics, benchmarks, diagrams, diffs and live locks in one workspace.<br />
**Scriptable.** The TUI and the CLI share one engine, one configuration and one exit-code contract.

---

## Quick start

You need a Rust toolchain (rustup selects the pinned version; the minimum is 1.90.0) and Docker for the disposable practice database. No release binary has been published yet, so Ignatius is built from source.

```bash
git clone https://github.com/tkomane/ignatius.git
cd ignatius
cargo xtask db up      # disposable PostgreSQL 18 on ports 55432 and 55433
cargo xtask run        # open Ignatius against the practice fixture
```

On a fresh configuration the Studio Preference Tuner previews the workbench before you save anything. Then try:

- `SELECT label, value FROM rendering_cases;` with `Ctrl+R` shows `[null]`, empty text and literal `NULL` side by side.
- `Ctrl+K l` with the cursor on `SELECT * FROM orders WHERE customer_id = 10482;` opens an estimated query plan.
- `Tab` into Results, pick a cell and press `Enter` for the structured Cell Detail inspector.
- `Ctrl+P`, then `Theme:`, previews every theme live.

`cargo xtask db down` removes the practice containers. To install a release build into `~/.local/bin` (or `--dir PATH`), run `cargo xtask install`, then check a real server without opening the full-screen UI:

```bash
ignatius connect --check "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"
ignatius connect "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"
```

CI builds and tests macOS, Linux and Windows. Warp on macOS and Windows Terminal on Windows 11 are first-class targets, and human interactive acceptance gates are tracked in [the compatibility guide](docs/support/compatibility.md). The three-pane workspace fits 80x24 and adapts down to 40x8.

---

## Everyday keys

| Key | What it does |
| --- | --- |
| `Ctrl+R` | Run the whole buffer (`F5` also works) |
| `Ctrl+T` | Run the statement at the cursor (`F9` also works) |
| `Ctrl+C` | Cancel the running statement or benchmark |
| `Tab` | Move focus between the object tree, editor, and results |
| `Ctrl+P` | Open the command palette |
| `Ctrl+K` | Start a two-key chord and display every follow-up key |
| `Ctrl+K`, then `Space` | Show schema completion (use this where the terminal swallows `Ctrl+Space`) |
| `Ctrl+Shift+F` | Format the SQL buffer locally |
| `F1` | Show or hide help (`Ctrl+G` where `F1` is unavailable) |
| `Ctrl+Q` | Quit |

Every action has a configurable name under `[keys]`. The full chord menu and mouse gestures are in [keys and mouse](docs/reference/keys.md), and every binding is in [the keymap](docs/design/keymap.md).

---

## Connecting

```bash
# A connection URI. Keep the password out of it.
ignatius connect "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"

# A named profile
ignatius connect @production-orders
```

Passwords come from the connection string, `PGPASSWORD`, `.pgpass`, then a masked prompt, and never land in config or history. Remote hosts default to `sslmode=verify-full`, and a TLS failure is never retried without TLS. TLS 1.3 connections offer the hybrid post-quantum key exchange `X25519MLKEM768` first, which is designed to keep a recorded session from being decrypted later by a quantum computer, when the server offers it too. PostgreSQL does not by default: it needs version 18 built against OpenSSL 3.5 or later and `ssl_groups` including that group, and certificates stay classical ([ADR-0004](docs/architecture/decisions/0004-tls-and-trust.md)). Multi-host failover, session timeouts, cloud identity tokens and every flag are in [connecting](docs/reference/connecting.md).

### Configuration Profiles (`config.toml`)

Configuration lives in `~/.config/ignatius/config.toml` on Linux and macOS, or `%APPDATA%\ignatius\config.toml` on Windows. Profiles never store passwords. Run `ignatius setup` to reopen the first-run tuner.

```toml
schema_version = 1

[ui]
theme = "auto"              # "dark", "light", "high-contrast", "field-industrial", "material", "atelier", "paper", "custom", or "auto" (OSC 11)
mouse = true                # enable mouse clicks, drags, and scrolling
density = "comfortable"     # "comfortable" or "compact"
reduced-motion = false      # set true to disable animations
glyphs = "nerd-font"        # "unicode", "ascii", or "nerd-font"

[profiles.local-dev]
host = "127.0.0.1"
port = 55432
dbname = "ignatius_demo"
user = "ignatius_test"
sslmode = "disable"
environment = "dev"

[profiles.staging-analytics]
host = "staging-db.internal"
port = 5432
dbname = "analytics"
user = "analyst"
sslmode = "require"
environment = "staging"

[profiles.production-orders]
host = "orders-primary.internal"
port = 5432
dbname = "orders"
user = "readonly_admin"
sslmode = "verify-full"
environment = "prod"        # triggers [PROD] header badge and write guards
read-only = true            # enforces PostgreSQL session read-only transaction mode
```

With profiles configured and no target argument, Ignatius opens a searchable connection picker; `Ctrl+K n` brings it back at any time.

---

## Privacy

- **Zero third-party network calls.** No telemetry, no update pings, no accounts. Ignatius connects only to the PostgreSQL servers you name.
- **Result rows stay ephemeral** unless you export them. History logs SQL text only, never result data, and skips statements with password-like tokens.
- **Unsaved buffers survive crashes** in a bounded recovery journal you can inspect, export or discard.

Details, including how to pause history, are in [privacy and recovery](docs/reference/privacy.md).

---

## Scripting and CI

```bash
ignatius query "$DATABASE_URL" -c "SELECT order_id, total FROM orders" --format json
IGNATIUS_MONTH=2026-11 ignatius query "$DATABASE_URL" -f monthly.sql --param-env month=IGNATIUS_MONTH
ignatius query "$DATABASE_URL" -c "SELECT * FROM audit_log" --format csv --output audit.csv
```

Formats are `table`, `csv`, `tsv`, `json`, `ndjson`, `markdown` and `insert`. Against a production-classified target, `ignatius query` and `ignatius bench` refuse any non-read statement unless `--allow-write` is passed. Exit codes are stable (`0` success, `2` usage or guard refusal, `4` unreachable, `5` credentials rejected, `6` TLS failed, `7` statement error). [Scripting and CI](docs/reference/cli.md) lists every exit code and every command with an example.

---

## Screenshots

<table>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/workbench-overview.png" alt="Dark workbench with the production badge and read-only posture" width="100%" /><br /><sub>Overview</sub></td>
    <td align="center"><img src="docs/assets/screenshots/studio-preference-tuner.png" alt="Studio Preference Tuner first-run review" width="100%" /><br /><sub>First-run tuner</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/completion-menu.png" alt="Schema-aware completion beside the cursor" width="100%" /><br /><sub>Completion</sub></td>
    <td align="center"><img src="docs/assets/screenshots/palette-preview.png" alt="Saved queries palette over the workbench" width="100%" /><br /><sub>Command palette</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/guided-psql-command.png" alt="Guided psql command staged in a scratch tab" width="100%" /><br /><sub>Guided psql</sub></td>
    <td align="center"><img src="docs/assets/screenshots/plan-explorer.png" alt="EXPLAIN ANALYZE plan explorer with self-time bars" width="100%" /><br /><sub>Plan explorer</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/error-diagnostics.png" alt="Server error with the offending token underlined" width="100%" /><br /><sub>Error diagnostics</sub></td>
    <td align="center"><img src="docs/assets/screenshots/reviewed-update.png" alt="Reviewed cell update showing the exact parameterized UPDATE" width="100%" /><br /><sub>Reviewed update</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/workbench-light.png" alt="Workbench in the light theme" width="100%" /><br /><sub>Light</sub></td>
    <td align="center"><img src="docs/assets/screenshots/workbench-field-industrial.png" alt="Workbench in the field-industrial theme" width="100%" /><br /><sub>Field industrial</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/workbench-material.png" alt="Workbench in the material theme" width="100%" /><br /><sub>Material</sub></td>
    <td align="center"><img src="docs/assets/screenshots/workbench-atelier.png" alt="Workbench in the atelier theme, the default" width="100%" /><br /><sub>Atelier</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/workbench-paper.png" alt="Workbench in the paper theme" width="100%" /><br /><sub>Paper</sub></td>
    <td align="center"><img src="docs/assets/screenshots/query-bench.png" alt="A/B query benchmark with latency deltas" width="100%" /><br /><sub>Benchmark</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/schema-snapshot.png" alt="Schema snapshot and drift guard" width="100%" /><br /><sub>Schema drift</sub></td>
    <td align="center"><img src="docs/assets/screenshots/sql-runbook.png" alt="SQL runbook dry-run planner with blocked write cells" width="100%" /><br /><sub>Runbook</sub></td>
  </tr>
</table>

More walkthroughs are in the [workbench tour](docs/reference/workbench-tour.md), and [capabilities, themes and plain mode](docs/reference/capabilities.md) lists everything the workbench and command line can do.

---

## Documentation

- [Workbench tour](docs/reference/workbench-tour.md), [keys and mouse](docs/reference/keys.md), [connecting](docs/reference/connecting.md), [scripting and CI](docs/reference/cli.md), [privacy and recovery](docs/reference/privacy.md) and [capabilities](docs/reference/capabilities.md): the reference pages that used to live in this file
- [Product vision](docs/product/vision.md): the problem, principles, and built-in guardrails
- [Compatibility](docs/support/compatibility.md): supported PostgreSQL versions, terminals, platforms, and open acceptance boundaries
- [Keymap](docs/design/keymap.md): every binding, chord, and mouse gesture
- [Diagnostics](docs/support/diagnostics.md): reading server errors and exit codes
- [Data handling](docs/security/data-handling.md) and [threat model](docs/security/threat-model.md): local persistence, privacy, and secret boundaries
- [Icons and motion](docs/design/icons-and-motion.md) and [theme tokens](docs/design/theme-tokens.md): visual hierarchy, contrast guarantees, and bounded motion grammar
- [Local development](docs/operations/local-development.md) and [verification](docs/operations/verification.md): the practice database, `cargo xtask verify`, and `cargo xtask security`
- [Release operations](docs/operations/release.md): release checklist and open ADR-0008 owner gates
- [Status](docs/status.md): current wave ledger and unverified gates
- [Contributing](CONTRIBUTING.md) and [security policy](SECURITY.md)

## License

Apache-2.0. See [LICENSE](LICENSE).
