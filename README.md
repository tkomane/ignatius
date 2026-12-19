<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/banner-light.svg" />
  <img src="docs/assets/banner-dark.svg" alt="Ignatius, the PostgreSQL workbench for your terminal" width="96%" />
</picture>

[![CI](https://github.com/tkomane/ignatius/actions/workflows/ci.yml/badge.svg)](https://github.com/tkomane/ignatius/actions/workflows/ci.yml)
[![PostgreSQL 14-18](https://img.shields.io/badge/postgresql-14--18-25486B?labelColor=1B1917&logo=postgresql&logoColor=FAF5EC)](docs/support/compatibility.md)
[![Telemetry: none](https://img.shields.io/badge/telemetry-none-144F63?labelColor=1B1917)](docs/security/data-handling.md)
[![License](https://img.shields.io/badge/license-Apache--2.0-4B443C?labelColor=1B1917)](LICENSE)

<a href="#tour">Tour</a> &middot;
<a href="#interface">Interface</a> &middot;
<a href="#coming-from-another-client">Switching</a> &middot;
<a href="#limits">Limits</a> &middot;
<a href="#quick-start">Quick start</a> &middot;
<a href="#everyday-keys">Keys</a> &middot;
<a href="#connecting">Connecting</a> &middot;
<a href="#scripting-and-ci">Scripting</a> &middot;
<a href="#documentation">Docs</a>

<br />

<img src="docs/assets/screenshots/workbench-atelier.png" alt="Ignatius connected to a database: object tree on the left, a SQL editor with three open tabs, and a 14-row result grid sorted by amount_cents with a column statistics bar beneath it." width="100%" />

</div>

`psql` is the client you trust next to production, and a wide result in it wraps into a wall of text. The graphical clients read well and want a desktop session, a browser or a JVM. Ignatius is a bet that the trade is unnecessary: a full-screen PostgreSQL workbench that runs in the terminal beside the rest of your tools, and is built not to claim more than the server has confirmed.

It is for PostgreSQL and nothing else. Types, plans, locks, roles and `COPY` are handled as PostgreSQL has them, not through a layer that also has to fit MySQL. No account, no telemetry, no update check: the only connections it makes are to the servers you name.

- **Run a query.** `Ctrl+R`, and the rows are in a grid, not wrapped lines. Sort, filter or open a JSONB cell as a tree without running it again. A NULL reads `[null]`. [Running a query](#running-a-query)
- **It is slow.** `Ctrl+K a` draws `EXPLAIN ANALYZE` as a tree, with the node that spent the time named at the top and bad row estimates flagged. [Query plans](#query-plans)
- **You mistype a column.** The error is drawn under the token, with its SQLSTATE. In a failed transaction it says to run `ROLLBACK`. [Server errors](#server-errors)
- **One value is wrong.** `Ctrl+K u` on the cell shows the exact `UPDATE` before anything is sent. On a connection marked production it refuses. [Editing data](#editing-data)
- **A query has run for a minute on production.** `Ctrl+C`. The screen reads `Cancellation requested`, not "cancelled", until PostgreSQL confirms it. The header has said `[PROD]` throughout, as a word. [Cancelling a query](#cancelling-a-query)
- **CI should keep it working.** The same binary runs headless: JSON out, a schema drift check that fails the build, and exit codes that tell an unreachable server from a rejected password. [In CI](#in-ci)

Keys, the command palette, themes and motion are under [Interface](#interface). Coming from `psql`, pgcli, pgAdmin or Harlequin: [what changes](#coming-from-another-client).

No release binary is published yet. It builds from source with Rust 1.90 or later; see [Quick start](#quick-start).

---

## Tour

### Running a query

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/run-and-settle-still.png" />
  <img src="docs/assets/motion/run-and-settle.png" alt="A query runs: a marker moves back and forth beside the word Running and an elapsed clock, then 14 rows arrive, the status reads Completed, and the grid shows a NULL, an empty string and the text NULL as three different cells." width="100%" />
</picture>

`Ctrl+R` runs the buffer, `Ctrl+T` the statement under the cursor. While it runs, the status shows the word `Running`, the elapsed time and a marker that travels back and forth. It is deliberately not a bar that fills: PostgreSQL reports no progress for a running statement, so the interface does not imply one.

When the rows arrive, rows 2, 3 and 4 of the `notes` column show three values that are easy to confuse: a real NULL drawn as `[null]`, an empty string, and the text `NULL`. By default `psql` leaves the first two equally blank. The bar under the grid summarises the selected column: row, null and distinct counts, plus min, max, sum and average for numbers. The screenshot at the top of this page is the same result sorted by `amount_cents`; the sort is local to the rows already fetched and the header says so.

`/` filters rows (`^prefix`, `min..max`, `col:null`, negation), `Ctrl+K g` freezes or hides columns, and `Ctrl+K i` opens JSONB, arrays, ranges, PostGIS and pgvector values as a tree. Up to 16 editor tabs stay open, and unsaved buffers are journalled so they survive a crash.

### Query plans

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/format-and-plan-still.png" />
  <img src="docs/assets/motion/format-and-plan.png" alt="A SQL buffer is formatted in place, then EXPLAIN ANALYZE opens a plan tree. The header names Sort as the hotspot and the selected Seq Scan on orders is marked estimate mismatch: estimated 10 rows, actual 420." width="100%" />
</picture>

`Ctrl+K l` shows the estimated plan without running the statement. `Ctrl+K a` runs `EXPLAIN ANALYZE`. The plan opens as a tree with a bar per node sized by that node's own time, not the cumulative time PostgreSQL reports, so the hotspot is the node doing the work (here the `Sort`, not the `Merge Join` above it). A node whose actual row count is at least 10x off the planner's estimate is tagged `[estimate mismatch]`; in the capture the scan on `orders` was estimated at 10 rows and returned 420.

`Ctrl+K /` and `ignatius plan-diff` compare the plans of two statements side by side.

### Server errors

<img src="docs/assets/screenshots/error-diagnostics.png" alt="A query error for a misspelled column. The statement is reprinted with custmer_id underlined and a caret beneath it, followed by a likely cause, a next step, SQLSTATE 42703 and severity ERROR." width="100%" />

A server error is located to its statement, line and column. The error pane reprints the statement with the failing token underlined and a caret beneath it, then gives the SQLSTATE, a likely cause and a next step. `Ctrl+D` collapses the detail. A multi-statement buffer stops at the first failure and keeps the results that came before it.

### Cancelling a query

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/cancel-honestly-still.png" />
  <img src="docs/assets/motion/cancel-honestly.png" alt="A slow aggregate is cancelled with Ctrl+C. The result pane reads Cancellation requested with a running clock and the note: The server has been asked to stop. It may still be running." width="100%" />
</picture>

`Ctrl+C` sends a PostgreSQL cancel request. Until the server answers, the status reads `Cancellation requested` and the clock keeps running, because the statement may still be executing. It changes only when PostgreSQL confirms with SQLSTATE `57014`. A statement still queued on the client is withdrawn before it is sent. If the connection drops mid-statement the message is `Connection lost - query outcome unknown`, not a guess.

### Editing data

<img src="docs/assets/screenshots/reviewed-update.png" alt="The Confirm cell update dialog. It names the target table, column and primary key, prints the exact UPDATE statement with its optimistic check, and states that nothing has been sent yet." width="100%" />

`Ctrl+K u` on a selected cell builds a single-row `UPDATE` keyed on the table's primary key and shows the exact statement before anything is sent. The `WHERE` clause also requires the cell to still hold the value on screen, so a row changed by someone else since the `SELECT` updates nothing; that is reported as a conflict and not retried.

Profiles carry an environment. On one marked `prod` the header shows `[PROD]`, cell edits are refused, writes typed in the editor stop for confirmation and destructive DDL asks for the database name to be typed. `--read-only`, or `read-only = true` in a profile, has the server enforce read-only transactions, so the guard does not depend on the client.

### Completion

<img src="docs/assets/screenshots/completion-menu.png" alt="The completion popup after FROM. The first candidate is active_orders, labelled CTE, defined in this statement, followed by tables, views and functions with their schema and return type." width="100%" />

`Ctrl+K` then `Space` opens completion (`Ctrl+Space` too, where the terminal forwards it). Candidates come from the connected catalogue and from the statement being written: in the capture the CTE declared earlier in the statement is offered alongside tables, views and functions, each labelled with its kind, schema and return type.

---

## Interface

### Keys and the command palette

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/palette-themes-still.png" />
  <img src="docs/assets/motion/palette-themes.png" alt="Ctrl+P opens the command palette. Typing Theme: narrows it to the seven themes, and moving down the list redraws a small workbench preview in each one: header, a line of SQL, two result rows and colour swatches. Enter applies paper and the new colours sweep across the panes." width="100%" />
</picture>

Plain keys type SQL. Commands are on `Ctrl` combinations and function keys, and the less frequent ones on two-key chords: `Ctrl+K` opens a guide that lists every key that can follow, then one more key acts or `Esc` backs out.

The footer lists the keys that apply to what is on screen at that moment. In the screenshot at the top it offers Format, Run and Plan; while a query is being cancelled, Cancel and Format; with the completion popup open, Accept, Move and Cancel; in the palette, Choose, Move and Close. Before the first query the empty result pane says which keys to press (the `material` capture below).

`Ctrl+P` searches everything by name: commands, saved queries, statement history and connection profiles, with a preview of the selected entry beside the list. The recording shows it choosing a theme. Typing `Theme:` leaves the seven themes, each move of the selection redraws the preview in that theme, and nothing changes until `Enter`.

The mouse is on by default and optional. Click to focus a pane or select a cell, double-click to inspect, click a column header to sort, drag a divider to resize, scroll with the wheel. Hold `Shift` while dragging and the terminal's own text selection takes over. `ui.mouse = false` turns it off without removing a feature. Every action can be rebound under `[keys]`.

### Themes

<table>
  <tr>
    <td width="50%" align="center"><a href="docs/assets/screenshots/workbench-atelier.png"><img src="docs/assets/screenshots/workbench-atelier.png" alt="The workbench in the atelier theme" width="100%" /></a><br /><sub><code>atelier</code>, the default</sub></td>
    <td width="50%" align="center"><a href="docs/assets/screenshots/workbench-paper.png"><img src="docs/assets/screenshots/workbench-paper.png" alt="The workbench in the paper theme" width="100%" /></a><br /><sub><code>paper</code></sub></td>
  </tr>
  <tr>
    <td width="50%" align="center"><a href="docs/assets/screenshots/workbench-overview.png"><img src="docs/assets/screenshots/workbench-overview.png" alt="The workbench in the dark theme" width="100%" /></a><br /><sub><code>dark</code></sub></td>
    <td width="50%" align="center"><a href="docs/assets/screenshots/workbench-light.png"><img src="docs/assets/screenshots/workbench-light.png" alt="The workbench in the light theme" width="100%" /></a><br /><sub><code>light</code></sub></td>
  </tr>
  <tr>
    <td width="50%" align="center"><a href="docs/assets/screenshots/workbench-field-industrial.png"><img src="docs/assets/screenshots/workbench-field-industrial.png" alt="The workbench in the field-industrial theme" width="100%" /></a><br /><sub><code>field-industrial</code></sub></td>
    <td width="50%" align="center"><a href="docs/assets/screenshots/workbench-material.png"><img src="docs/assets/screenshots/workbench-material.png" alt="The workbench in the material theme before any query has run. The empty result pane reads: No query has run yet, and lists Ctrl+R to run the buffer and Ctrl+P for the command palette." width="100%" /></a><br /><sub><code>material</code>, before the first query</sub></td>
  </tr>
</table>

Seven themes are built in: the six above and `high-contrast`, which holds text to 7:1. Five of the frames are the same query and result so that only the colour differs, and `material` is shown before its first query; click any of them for full size. `ui.theme = "auto"` asks the terminal for its background colour and picks a dark or light palette, and a `[theme]` table overrides individual colours of any built-in.

A unit test holds every text colour in all seven themes to a contrast ratio of at least 4.5:1 against each of the four surface colours it can be drawn on. On a 16-colour terminal, or with `NO_COLOR` set, backgrounds are left to the terminal and every distinction is carried by a word: `[PROD]`, `[null]`, `[focused]`, `[modified]`.

### Motion

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/boot-reveal-still.png" />
  <img src="docs/assets/motion/boot-reveal.png" alt="Connecting to a server. The header names each stage in turn: resolving the profile, TLS handshake, server handshake, loading catalogue, while the Ignatius wordmark is drawn from left to right. The workbench then opens." width="100%" />
</picture>

Animation is used where a state changes, and it follows rules that are written down and tested:

- **The new state is on screen in the first frame.** A transition only changes how that state is painted for a moment. Switching theme repaints the header and footer at once and sweeps the panes in 320 ms; a finished query shows its row count immediately and only text colours settle. A failure, a cancellation or a lost connection does not animate at all.
- **Input wins.** Any key, paste or click ends every transition at its final frame, and the key is still delivered. No transition lasts longer than 800 ms.
- **The safety labels never animate.** `[PROD]`, `[READ ONLY]`, `[TX ACTIVE]` and `[TX FAILED]` are never dimmed, faded or drawn half in one theme. While a confirmation or review is open, nothing moves.
- **Connecting says what it is doing.** The header names the stage (profile, TLS handshake, server handshake, catalogue) while the wordmark is drawn. That takes about a second under its own cap of 1.4 s, happens once per process, and any key skips it.
- **It can be turned off completely.** With `ui.reduced-motion = true` no transition starts and the running marker is not drawn; the same words and the same elapsed time remain. Tests render two different moments under reduced motion and require the frames to be byte-identical. The recordings on this page each carry a still for `prefers-reduced-motion`.

### Small terminals, no colour, screen readers

The three-pane layout needs 80x24. Below that it becomes one pane at a time, and below 40x8 it says what size it has and what it needs. Glyphs come in three tiers: `unicode` box drawing by default, `nerd-font` icons only when asked for, and `ascii` with `+-|` borders. `ignatius --plain connect` drops the full-screen interface for a line-oriented one with no colour or box drawing, for screen readers, `TERM=dumb` and pipes, and keeps the production safeguards.

---

## In CI

### Schema snapshots and drift

<img src="docs/assets/screenshots/schema-snapshot.png" alt="The schema snapshot and drift guard. Against a pinned baseline it lists one breaking change, a dropped column public.orders.legacy_note, and one informational change, an added column public.orders.notes." width="100%" />

`ignatius snapshot capture` writes a SHA-256 fingerprinted description of a schema. `snapshot check` compares a live database against it and classifies each difference by severity. In the capture, a dropped column is reported as breaking and an added nullable column as informational. With `--fail-on breaking` the command exits `1`, which makes it a CI gate. `Ctrl+K "` opens the same comparison in the workbench.

### From a script

```bash
# Rows as JSON, CSV, TSV, NDJSON, Markdown or INSERT statements
ignatius query "$DATABASE_URL" -c "SELECT order_id, total FROM orders" --format json

# Fail the build when the schema has drifted from the committed snapshot
ignatius snapshot check "$DATABASE_URL" --against schema.snapshot.json --fail-on breaking

# Lint migrations offline, with SARIF for code scanning
ignatius lint migrations/ --fail-on error --format sarif --output lint.sarif

# Warm up twice, then time ten runs
ignatius bench "$DATABASE_URL" -c "SELECT * FROM public.orders" --warmup 2 --runs 10
```

Exit codes are fixed and distinguish the failures a pipeline cares about: `4` server unreachable, `5` credentials rejected, `6` TLS failed, `7` statement error, `8` cancelled. Against a profile marked `prod`, `query` and `bench` refuse anything that is not a read unless `--allow-write` is passed. Details are under [Scripting and CI](#scripting-and-ci).

---

## Also included

Each of these is a `Ctrl+K` chord in the workbench and a subcommand on the command line.

| | Chord | Command |
| --- | --- | --- |
| Sessions, locks and blocker chains | `Ctrl+K j` | `ignatius activity` |
| ER diagram, exported as Mermaid, DOT or SVG | `Ctrl+K m` | `ignatius diagram` |
| DDL for a schema or object | `Ctrl+K d` | `ignatius ddl` |
| Schema comparison and migration script | `Ctrl+K k` | `ignatius diff` |
| Roles, privilege matrix and row-level security audit | `Ctrl+K t` | `ignatius audit` |
| A/B query benchmark, rolled back by default | `Ctrl+K '` | `ignatius bench` |
| Streaming `COPY` import; export from the command line | `Ctrl+K <` | `ignatius import`, `ignatius export` |
| `LISTEN`/`NOTIFY` monitor, guarded `VACUUM`, `ANALYZE`, `REINDEX` | `Ctrl+K >` | `ignatius listen`, `ignatius maintain` |

`Ctrl+K` on its own lists every chord. `ignatius --plain connect` is a line-oriented mode with no alternate screen, colour or box drawing, for screen readers, `TERM=dumb` and pipes. The full list is in [capabilities](docs/reference/capabilities.md), and the [workbench tour](docs/reference/workbench-tour.md) walks through each screen.

<details>
<summary><strong>More screens</strong>: plan detail, benchmark, runbook, saved queries, psql commands, first-run setup</summary>
<br />

<img src="docs/assets/screenshots/plan-explorer.png" alt="The plan explorer with the Seq Scan on orders selected. The detail pane lists estimated and actual rows, startup and total time, loops, self time and cost." width="100%" />

Plan explorer, detail pane for the selected node.

<img src="docs/assets/screenshots/query-bench.png" alt="The query benchmark comparing a baseline and a candidate statement over 10 runs in rollback mode, with min, mean, p50, p95, p99, max, queries per second and a latency histogram for each." width="100%" />

A/B benchmark (`Ctrl+K '`): two statements, warm-up plus measured runs, inside a transaction that is rolled back.

<img src="docs/assets/screenshots/sql-runbook.png" alt="The SQL runbook dry-run plan with two cells. The read cell is planned and the write cell is blocked by the write guard." width="100%" />

Runbook dry run (`Ctrl+K ?`): SQL cells in a Markdown file, with write cells blocked until writes are allowed.

<img src="docs/assets/screenshots/palette-preview.png" alt="The saved queries picker listing 36 saved queries, with the SQL of the selected one previewed on the right." width="100%" />

Saved queries (`Ctrl+K o`), with the SQL previewed before it is opened.

<img src="docs/assets/screenshots/guided-psql-command.png" alt="A psql meta-command, backslash d, staged in the editor with a status line saying it can be edited or run." width="100%" />

A `psql` meta-command staged in the editor from the palette, to edit or run.

<img src="docs/assets/screenshots/studio-preference-tuner.png" alt="The first-run setup dialog on its Save step, showing the configuration file path and the ui settings that will be written." width="100%" />

First-run setup shows the file it will write and its contents before saving. `Esc` on a first run takes the built-in defaults instead.

</details>

---

## Coming from another client

| Coming from | What changes |
| --- | --- |
| `psql` | A grid, a plan tree and an error that points at the token, in place of the pager. `\d`, `\dt`, `\df`, `\x` and `\watch` still work; `\if`, `\gset` and `\!` do not. |
| pgcli | Schema-aware completion as well, plus what a REPL has no room for: a plan explorer, reviewed cell edits, A/B benchmarks, schema diffs and a lock dashboard. |
| pgAdmin, DBeaver | The administrative screens (ER diagram, DDL, activity and locks, roles and row-level security, import and export, routine runner) run in a terminal with no browser or desktop session, each has a CLI counterpart, and a change proposed from those screens arrives as SQL to read before it runs. |
| Harlequin, Lazysql | PostgreSQL only, by design, which is what leaves room for plans, locks, roles and row-level security, and a headless mode with fixed exit codes. |

---

## Limits

- **No release binary.** Nothing is published to a package manager or to crates.io; it is built from source.
- **Not a `psql` script runner.** The built-in meta-commands cover inspection and `\watch`. `\if`, `\gset` and shell escapes with `\!` are out of scope.
- **No GSSAPI, Kerberos or SSPI authentication**, and none is planned. SCRAM-SHA-256, certificates and cloud identity tokens are supported; the token route is tested against a real PostgreSQL server but not yet against each cloud's hosted service.
- **PostgreSQL 14 to 18.** CI runs the integration suite against all five. PostgreSQL 19 is outside the declared window.
- **Terminals.** The full layout needs 80x24 and degrades to a single pane below that. Automated terminal checks pass on macOS, Linux and Windows; hands-on acceptance in Warp and Windows Terminal is still open. [Compatibility](docs/support/compatibility.md) has the detail.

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
