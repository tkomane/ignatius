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

<a href="#see-it-work">See it work</a> &middot;
<a href="#quick-start">Quick start</a> &middot;
<a href="#everyday-keys">Keys</a> &middot;
<a href="#connecting">Connecting</a> &middot;
<a href="#scripting-and-ci">Scripting</a> &middot;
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

## See it work

<p align="center"><strong>PostgreSQL 14-18</strong> &middot; <strong>16 editor tabs</strong> &middot; <strong>7 themes</strong> &middot; <strong>macOS, Linux, Windows</strong> &middot; <strong>zero telemetry</strong></p>

### Know where you are, always

<p align="center"><img src="docs/assets/screenshots/workbench-overview.png" alt="The workbench: top rail with role, host, database and PROD marker, object tree, SQL editor and sorted results" width="92%" /></p>

The top rail keeps your role, host, database, `[PROD]` or `[STAGING]` label, `[READ ONLY]` mode and `[TX ACTIVE]` state in view, so you never wonder which server a statement is about to hit.

### Run it, watch it, cancel it honestly

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/run-and-settle-still.png" />
    <img src="docs/assets/motion/run-and-settle.png" alt="A running query with a travelling comet and live clock, then rows landing with a green settle" width="92%" />
  </picture>
</p>

A live clock while it runs, and rows that land with `[null]`, empty text and a literal `NULL` told apart even without colour. `Ctrl+C` shows *Cancellation requested* until PostgreSQL confirms the cancel.

### Format it, then read the plan

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/format-and-plan-still.png" />
    <img src="docs/assets/motion/format-and-plan.png" alt="Formatting a buffer, then EXPLAIN ANALYZE opening a plan explorer with a KPI strip and per-node bars" width="92%" />
  </picture>
</p>

`Ctrl+Shift+F` formats locally and `Ctrl+Z` undoes the whole change. `EXPLAIN ANALYZE` opens a plan explorer with a KPI strip, per-node self-time bars, the hotspot called out, and a marker wherever the planner's estimate was far off.

<table>
  <tr>
    <td width="50%" align="center"><a href="docs/assets/screenshots/plan-explorer.png"><img src="docs/assets/screenshots/plan-explorer.png" alt="The plan explorer with KPI strip, self-time bars and estimate mismatch markers" width="100%" /></a><br /><sub>Plan forensics</sub></td>
    <td width="50%" align="center"><a href="docs/assets/screenshots/error-diagnostics.png"><img src="docs/assets/screenshots/error-diagnostics.png" alt="A server error with the misspelled column underlined and SQLSTATE 42703 with next steps" width="100%" /></a><br /><sub>Errors that point at the token</sub></td>
  </tr>
</table>

### Writes you can read before they happen

<p align="center"><img src="docs/assets/screenshots/reviewed-update.png" alt="A reviewed cell update showing the exact parameterized UPDATE before anything is written" width="86%" /></p>

Editing a cell previews the exact parameterized `UPDATE` and checks the value has not changed underneath you before writing. Writes against `[PROD]` pause for confirmation, destructive DDL asks you to type the database name, and `--read-only` makes the server enforce it.

### Find anything, complete everything

<table>
  <tr>
    <td width="33%" align="center"><a href="docs/assets/screenshots/palette-preview.png"><img src="docs/assets/screenshots/palette-preview.png" alt="The command palette over the workbench with a live SQL preview card" width="100%" /></a><br /><sub>Ctrl+P palette</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/completion-menu.png"><img src="docs/assets/screenshots/completion-menu.png" alt="Schema-aware completion popup beside the cursor with ranked candidates and their source" width="100%" /></a><br /><sub>Schema-aware completion</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/guided-psql-command.png"><img src="docs/assets/screenshots/guided-psql-command.png" alt="A psql command staged in a scratch tab with a guided footer" width="100%" /></a><br /><sub>Guided psql</sub></td>
  </tr>
</table>

`Ctrl+P` searches commands, saved queries, history and connection profiles with a live SQL preview. Completion knows your schema. Guided psql editing stages `\d` and friends in a scratch tab so you can read them before you run them.

### Make it yours

<table>
  <tr>
    <td width="33%" align="center"><a href="docs/assets/screenshots/workbench-atelier.png"><img src="docs/assets/screenshots/workbench-atelier.png" alt="The atelier theme" width="100%" /></a><br /><sub>Atelier</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/workbench-paper.png"><img src="docs/assets/screenshots/workbench-paper.png" alt="The paper theme" width="100%" /></a><br /><sub>Paper</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/workbench-material.png"><img src="docs/assets/screenshots/workbench-material.png" alt="The material theme" width="100%" /></a><br /><sub>Material</sub></td>
  </tr>
</table>
<table>
  <tr>
    <td width="33%" align="center"><a href="docs/assets/screenshots/workbench-field-industrial.png"><img src="docs/assets/screenshots/workbench-field-industrial.png" alt="The field-industrial theme" width="100%" /></a><br /><sub>Field industrial</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/workbench-light.png"><img src="docs/assets/screenshots/workbench-light.png" alt="The light theme" width="100%" /></a><br /><sub>Light</sub></td>
    <td width="34%"></td>
  </tr>
</table>

Seven themes ship built in, with `auto` matching your terminal, and a test pins every text colour in all seven at WCAG 4.5:1 contrast or better. Preview any of them live from `Ctrl+P` before you apply it.

### Benchmark, diff and rehearse

<table>
  <tr>
    <td width="33%" align="center"><a href="docs/assets/screenshots/query-bench.png"><img src="docs/assets/screenshots/query-bench.png" alt="The A/B query benchmark with speedup, latency deltas and sparklines" width="100%" /></a><br /><sub>A/B benchmark, rollback-safe</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/schema-snapshot.png"><img src="docs/assets/screenshots/schema-snapshot.png" alt="The schema snapshot and drift guard highlighting breaking and informational drift" width="100%" /></a><br /><sub>Schema drift guard</sub></td>
    <td width="33%" align="center"><a href="docs/assets/screenshots/sql-runbook.png"><img src="docs/assets/screenshots/sql-runbook.png" alt="The SQL runbook dry-run planner with blocked write cells" width="100%" /></a><br /><sub>Runbook dry run</sub></td>
  </tr>
</table>

Race two queries against each other in rollback mode, catch breaking schema drift before it ships, and dry-run a runbook to see which write cells it would block.

### A first run that respects you

<table>
  <tr>
    <td width="100%" align="center"><a href="docs/assets/screenshots/studio-preference-tuner.png"><img src="docs/assets/screenshots/studio-preference-tuner.png" alt="The Studio Preference Tuner reviewing the settings file before saving" width="100%" /></a><br /><sub>Preview before you save</sub></td>
  </tr>
</table>
<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/boot-reveal-still.png" />
    <img src="docs/assets/motion/boot-reveal.png" alt="The Ignatius wordmark revealing across the connection stages before the workbench opens" width="80%" />
  </picture>
</p>

The first run previews icons, theme, density, mouse and motion before saving anything. Startup is a reveal of about a second that any keypress skips, and `ui.reduced-motion = true` shows the resting frame.

More walkthroughs are in the [workbench tour](docs/reference/workbench-tour.md), and everything the workbench and command line can do is in [capabilities](docs/reference/capabilities.md).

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
