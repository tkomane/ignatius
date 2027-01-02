<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/banner-light.svg" />
  <img src="docs/assets/banner-dark.svg" alt="Ignatius, the PostgreSQL workbench for your terminal" width="100%" />
</picture>

[![CI](https://github.com/tkomane/ignatius/actions/workflows/ci.yml/badge.svg)](https://github.com/tkomane/ignatius/actions/workflows/ci.yml)
[![PostgreSQL 14-18](https://img.shields.io/badge/postgresql-14--18-25486B?labelColor=1B1917)](docs/support/compatibility.md)
[![Telemetry: none](https://img.shields.io/badge/telemetry-none-9A3115?labelColor=1B1917)](docs/security/data-handling.md)
[![License](https://img.shields.io/badge/license-Apache--2.0-4B443C?labelColor=1B1917)](LICENSE)

<a href="#tour">Tour</a> &middot;
<a href="#on-production">On production</a> &middot;
<a href="#in-scripts-and-ci">Scripts and CI</a> &middot;
<a href="#try-it">Try it</a> &middot;
<a href="#limits">Limits</a> &middot;
<a href="#where-it-is-going">Where it is going</a> &middot;
<a href="#documentation">Docs</a>

<p><strong>The plan, the locks and the data, in the terminal you already have open.</strong></p>

</div>

Ignatius is a full-screen PostgreSQL client for the terminal. It has an editor that completes from your catalogue (`Ctrl+K Space`), a result grid you can sort and filter, a plan view that names the slow step, and a lock tree that shows which session is holding up the rest. Unlike line-oriented `psql` or desktop GUIs that need a window server and flatten PostgreSQL semantics, it runs over SSH with no browser or desktop session, and the same binary works without the interface in scripts and CI.

It supports PostgreSQL 14 to 18 and no other database, so plans, locks, roles, types and `COPY` appear as PostgreSQL has them. A [test version](https://github.com/tkomane/ignatius/releases) has binaries for Apple silicon Macs, Windows x64 and Linux x64; or [build it from source](#try-it).

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/workbench-tour-still.png" />
  <img src="docs/assets/motion/workbench-tour.gif" alt="The workbench opens with an object tree, an empty editor and an empty result pane. The user types a query, completes the table name from a list of objects in the schema, and runs it. Nine rows land in the grid. They are sorted by amount without running the query again, and then one JSONB value opens as a tree that the cursor walks through." width="100%" />
</picture>

<sub>The recordings show the real interface responding to real key presses, with scripted server answers and timings. The shortcut just pressed appears at the top right. Readers with <code>prefers-reduced-motion</code> set see static posters here; inside the workbench, any key ends an animation and <code>ui.reduced-motion = true</code> turns them all off.</sub>

## Tour

### Sort and filter without running it again

In the recording above, Ignatius completes a table name from the schema catalogue (`Ctrl+K Space`), runs the query, and keeps the fetched rows, up to 10,000 by default, saying when there were more. Sort them, filter them or open a JSONB value as a tree, and the query does not run again. NULL, an empty string and the text `NULL` are drawn differently, and the bar under the grid summarises the selected column.

### Find the slow step in a plan

PostgreSQL reports each node's time together with everything beneath it, so the top of a plan always looks slowest. Ignatius separates the two and names the node that did the work. Here the planner also expected 5 invoices and got 4,000, and that node is marked `estimate mismatch`. `Ctrl+K l` asks for an estimated plan; `Ctrl+K a` measures with `EXPLAIN ANALYZE`, which runs the statement, so Ignatius asks first.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/query-plan-still.png" />
  <img src="docs/assets/motion/query-plan.gif" alt="A slow join between invoices and payments is in the editor. Ctrl+K a asks for confirmation, because EXPLAIN ANALYZE runs the statement. The plan opens as a tree with a time bar on each node and names the Nested Loop as the hotspot. The user moves down to the scan on invoices, marked estimate mismatch: 5 rows estimated, 4000 actual." width="100%" />
</picture>

<sub>Estimated plans use <code>Ctrl+K l</code>; <code>Ctrl+K a</code> asks before running <code>EXPLAIN ANALYZE</code>.</sub>

### See who is blocking whom

An `ALTER TABLE` hangs, and requests queue up behind it. Ignatius draws the queue as a tree, with the blocking session at the root. Press `x` on a session and the `pg_terminate_backend` call appears in your editor, with its role, state, age and last query above it as comments. Nothing runs until you run it.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/lock-chains-still.png" />
  <img src="docs/assets/motion/lock-chains.gif" alt="Ctrl+K j opens the server activity screen on a production connection: six backends, two of them blocked. Pressing l draws the lock tree, with PID 71, idle in transaction, blocking PID 88, which blocks PID 95. The user selects PID 71 and presses x, and a pg_terminate_backend statement appears in the editor under comments naming its role, state, age and last query." width="100%" />
</picture>

<sub><code>Ctrl+K j</code> opens activity, <code>l</code> draws the lock tree, and <code>x</code> drafts <code>pg_terminate_backend</code> without executing it.</sub>

### Read the UPDATE before it runs

Edit a cell with `Ctrl+K u` and Ignatius writes the `UPDATE` from the table's primary key, then shows it to you before it is sent. The `WHERE` clause also checks the old value, so if somebody changed the cell in the meantime no row is updated and you are told.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/reviewed-edit-still.png" />
  <img src="docs/assets/motion/reviewed-edit.gif" alt="A result of 14 orders is on screen. The user selects a status cell reading pending, presses Ctrl+K u and types paid. A review shows the target, the primary key, the check on the old value and the exact UPDATE, with the words: Nothing has been sent yet. Enter runs it once, PostgreSQL reports one row affected, and F6 refreshes the grid to show paid." width="100%" />
</picture>

<sub><code>Ctrl+K u</code> stages a reviewed <code>UPDATE</code>; <code>F6</code> refreshes the grid after it runs.</sub>

### Go straight to the error

When PostgreSQL rejects a word, the editor cursor moves to it. The error pane gives a likely cause and a next step, and `Ctrl+D` opens the SQLSTATE, the hint and the server's other fields. If the failure left a transaction aborted, Ignatius says so and tells you to run `ROLLBACK`.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/error-to-fix-still.png" />
  <img src="docs/assets/motion/error-to-fix.gif" alt="A query with a misspelled column fails. The error pane reprints the line with custmer underlined and a caret beneath it, and the editor cursor is already on the word. Ctrl+D shows SQLSTATE 42703 and the hint from the server. The user adds the missing letter, runs the query again and five rows arrive." width="100%" />
</picture>

<sub><code>Ctrl+D</code> toggles SQLSTATE, hint and full server error fields.</sub>

### Preview a theme before you apply it

There are seven built-in themes. Open `Ctrl+P`, type `theme:`, and each one is drawn as a small workbench while you move through the list. Nothing changes until you press Enter. Every text colour is tested to at least 4.5:1 contrast across each surface tier (7:1 in `high-contrast`), and with colour turned off every state still appears as a word.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/theme-picker-still.png" />
  <img src="docs/assets/motion/theme-picker.gif" alt="Ctrl+P opens the command palette and typing theme: narrows it to the seven themes. Each step down the list redraws a small workbench in the next theme. Choosing paper sweeps the whole workbench from dark to light, then field-industrial and atelier are applied the same way." width="100%" />
</picture>

<sub><a href="docs/reference/workbench-tour.md#live-theme-previews-and-seven-adaptive-palettes">See all seven themes in the workbench tour</a>.</sub>

## Everything else

`Ctrl+P` searches more than 400 commands by name. `Ctrl+K` starts a two-key chord and shows the ones that fit on screen; [keys and mouse](docs/reference/keys.md) has them all. Most screens have a matching command for scripts.

| Task | In the workbench | On the command line |
| --- | --- | --- |
| Compare two queries over repeated runs, rolled back by default | `Ctrl+K '` | `ignatius bench` |
| Draw the tables and their foreign keys | `Ctrl+K m` | `ignatius diagram` |
| Audit roles, privileges and row-level security | `Ctrl+K t` | `ignatius audit` |
| Read the DDL of a table, view, function or index | `Ctrl+K d` | `ignatius ddl` |
| Load a CSV, TSV or binary file with `COPY` | `Ctrl+K <` | `ignatius import` |
| Find slow statements in `pg_stat_statements` | `Ctrl+K %` | `ignatius profile-queries` |
| Check indexes and bloat | `Ctrl+K ^` | `ignatius index-advisor` |
| Inspect logical replication and slots | `Ctrl+K #` | `ignatius replication` |
| Run or profile functions and procedures with overload checks | `Ctrl+K (` | `ignatius run-routine`, `ignatius profile-routine` |
| Run guarded `VACUUM`, `ANALYZE` and `REINDEX` or watch `LISTEN`/`NOTIFY` | `Ctrl+K >` | `ignatius maintain`, `ignatius listen` |
| Run a Markdown file of SQL as a runbook | `Ctrl+K ?` | `ignatius runbook` |
| Compare schemas (including across different schema names) and draft the migration | `Ctrl+K k` | `ignatius diff` |
| Restore a backup into a scratch database and check it | CLI only | `ignatius restore-drill` |

[Capabilities](docs/reference/capabilities.md) goes through what the screens and commands do, and the [workbench tour](docs/reference/workbench-tour.md) shows the main ones.

## On production

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/cancel-query-still.png" />
  <img src="docs/assets/motion/cancel-query.gif" alt="A slow count runs on a production connection with a live clock and a moving marker. The user presses Ctrl+C and the status changes to Cancellation requested, with the words: The server has been asked to stop. It may still be running. The clock keeps going until the server confirms, and then the status reads Query cancelled by server." width="100%" />
</picture>

<sub><code>Cancellation requested</code> stays on screen until PostgreSQL confirms the cancel or the connection drops.</sub>

- **Cancelled means the server confirmed it.** After `Ctrl+C`, Ignatius shows `Cancellation requested`, with the clock still running, until PostgreSQL answers. If the connection drops first, it says the outcome is unknown.
- **Production is labelled.** Mark a profile `prod` and the header reads `[PROD]` in every theme and at every width. `[READ ONLY]`, `[TX ACTIVE]` and `[TX FAILED]` sit beside it when they apply.
- **Workbench write checks.** On a `prod` profile, cell edits are refused, running a write from the editor stops for review, and `DROP`, `TRUNCATE`, `DELETE` and locking maintenance (`VACUUM FULL`, `CLUSTER`, non-concurrent `REINDEX`) ask you to type the database name.
- **Script and CI write checks.** On a target marked `prod` (add `--environment prod` for a bare connection string), `ignatius query`, `ignatius export` and `ignatius bench` refuse anything they do not recognise as a read unless you pass `--allow-write`. In `query` and `export`, `--read-only` also lets a single data statement run, with the server enforcing read-only; for `bench`, only `--allow-write` bypasses that check. These checks catch mistakes. They do not replace the permissions of the role you connect with.
- **Remote TLS is verified by default.** Remote hosts use `sslmode=verify-full` unless you say otherwise, and a failed handshake is never retried in the clear. Protocol and cipher come from `pg_stat_ssl`; the negotiated TLS 1.3 key-exchange group (offering hybrid `X25519MLKEM768` first, which needs PostgreSQL 18, OpenSSL 3.5+ and `ssl_groups` on the server) is read from the client's own handshake because `pg_stat_ssl` has no column for it.
- **No account, telemetry or update check.** Ignatius connects only to the servers you name, and it does not cache results on disk. The SQL you run is kept in a local history file and open buffers are saved as you type, so a crash costs you little. `Ctrl+K v` pauses history recording only; `--no-history` turns off both history and crash recovery. See [privacy and recovery](docs/reference/privacy.md).

## In scripts and CI

Without the interface, the same binary writes results to stdout and diagnostics to stderr. For pipes, screen readers and `TERM=dumb`, `ignatius --plain` switches to line-oriented output with no colour or box drawing.

```bash
# Rows as JSON, CSV, TSV, NDJSON, Markdown or INSERT statements
ignatius query "$DATABASE_URL" -c "SELECT order_id, total FROM orders" --format json

# Lint migrations offline, with SARIF for code scanning
ignatius lint migrations/ --fail-on error --format sarif --output lint.sarif

# Capture a schema snapshot, then fail the build on a breaking change
ignatius snapshot capture "$DATABASE_URL" --schema public -o schema.snapshot.json
ignatius snapshot check "$DATABASE_URL" --against schema.snapshot.json --schema public --fail-on breaking
```

`ignatius export` and `ignatius import` handle CSV, TSV and PostgreSQL `binary` `COPY` data (`--format jsonl` and `--format sql` are refused with exit `2`; for JSON lines or `INSERT` output use `ignatius query --format ndjson` or `--format insert`, and to run a file of `INSERT` statements use `ignatius query --file`; there is no JSON lines import). TSV exports write a header by default (refused on PostgreSQL 14 without `--no-header`), and TSV imports skip the first line unless `--no-header` is passed.

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | Findings at or above threshold (`lint`, `snapshot check`, `growth`, `bench`, `fleet`) |
| `2` | Usage error or guard refusal |
| `3` | Configuration error |
| `4` | Server unreachable (DNS, TCP, socket or timeout) |
| `5` | Authentication rejected |
| `6` | TLS failed under the requested policy |
| `7` | PostgreSQL reported an error for a statement |
| `8` | Cancelled by the user or server |
| `9` | Export interrupted; a `.partial` file may remain |
| `70` | Internal error |

A schema snapshot is a JSON file you commit. It covers tables, columns, constraints, indexes, row-level security, views, sequences and enums. Check a live database against it and each difference is graded: a dropped column or a table that lost its row-level security is breaking, an added column is information. The workbench makes the same comparison against a baseline you pin in the session.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/schema-drift-still.png" />
  <img src="docs/assets/motion/schema-drift.gif" alt="Ctrl+K then a double quote captures a snapshot of a five-table schema, and b pins it as the baseline. After the schema changes, r captures it again and reports drift: a dropped column, row-level security disabled on payments and a changed type are breaking, a dropped index is a warning, an added column is information." width="100%" />
</picture>

<sub><code>Ctrl+K "</code> captures a baseline, <code>b</code> pins it, and <code>r</code> captures again to report drift.</sub>

[Scripting and CI](docs/reference/cli.md#exit-codes) covers every command and exit code.

## Try it

Building Ignatius needs Rust (MSRV `1.90`, pinned `1.97.1`) and a platform C compiler. Running the throwaway practice database also needs Docker and OpenSSL (to generate its local TLS certificates):

```bash
git clone https://github.com/tkomane/ignatius.git
cd ignatius
cargo xtask db up
cargo xtask run
```

The first start offers a few display settings, and `Esc` keeps the defaults; reopen them later with `ignatius setup` or skip with `--no-setup`. After that, `Ctrl+P` finds any command by name. `cargo xtask db down` removes the practice database.

To use your own database (no Docker or OpenSSL needed), install a release build into `~/.local/bin` (make sure it is on your `PATH`) and give it a URI or a saved profile:

```bash
cargo xtask install
ignatius connect "postgres://app_user@db.internal:5432/analytics"
ignatius connect --check @production-orders    # test a profile and exit
```

Another open-source tool, for drawing data models, also has the command `ignatius` and can install to the same folder, where the later one replaces the other. If you use both, give this one its own folder with `cargo xtask install --dir PATH`. In bash and zsh, `type -a ignatius` lists what your shell finds, and `ignatius version` of this one answers `Ignatius` and a version number.

Passwords come from the URI, `PGPASSWORD`, `.pgpass` or a masked prompt, and are never written to configuration or history. Profiles can also ask your `az`, `aws` or `gcloud` CLI for a short-lived token. [Connecting](docs/reference/connecting.md#cloud-identity) covers failover, timeouts, certificates and cloud identity.

### Configuration Profiles (`config.toml`)

Profiles live in `~/.config/ignatius/config.toml`, or `%APPDATA%\ignatius\config.toml` on Windows. Once you have saved one, starting Ignatius without a target opens a searchable picker.

```toml
schema_version = 1

[ui]
theme = "auto"              # opt in to terminal background detection; built-in default is "atelier"
mouse = true                # false hands every gesture back to the terminal
density = "comfortable"     # or "compact"
glyphs = "unicode"          # built-in default is "auto"; "nerd-font" adds icons, "ascii" avoids box drawing
reduced-motion = false      # true turns every in-app animation off

# Matches cargo xtask db up
[profiles.local-dev]
host = "127.0.0.1"
port = 55432
dbname = "ignatius_demo"
user = "ignatius_test"
sslmode = "disable"
environment = "dev"

[profiles.production-orders]
host = "orders-primary.internal"
port = 5432
dbname = "orders"
user = "readonly_admin"
sslmode = "verify-full"
environment = "prod"        # shows [PROD] and turns on the write checks
read-only = true            # starts the session read-only, enforced by PostgreSQL
```

Check your file with `ignatius config validate`, and run `ignatius doctor` to verify local setup before connecting.

## Limits

- **PostgreSQL 14 upstream EOL.** PostgreSQL 14 reached upstream end of life on 12 November 2026. It is carried best-effort in `0.1.x` and scheduled to be dropped in `0.2.0`; PostgreSQL 19.0 support is planned for `0.2.0`.
- **32 MiB retained-result allowance.** Interactive and buffered script runs keep up to 33,554,432 bytes of logical result data per execution (alongside row caps). Streaming exports bypass this allowance and keep complete values.
- **Not every `psql` script runs.** `\d`, `\dt`, `\df`, `\x` and `\watch` work. `\if`, `\gset` and `\!` are out of scope.
- **No GSSAPI, Kerberos or SSPI.** SCRAM-SHA-256, client certificates and cloud tokens are supported. Cloud tokens are tested against PostgreSQL itself and not yet against each provider's hosted service.
- **80x24 for the full layout.** Smaller terminals get one pane at a time, down to 40x8. For pipes, screen readers and `TERM=dumb`, use `ignatius --plain connect`.

[Compatibility](docs/support/compatibility.md) lists supported PostgreSQL versions, resource bounds, TLS policies and tested terminals, along with what has and has not been verified.

## Where it is going

The aim is one tool you can open on any machine you can SSH to, with the whole job in front of you: write the query, read the plan, clear the lock, audit the role, check the migration. Every daily and administrative task that people open pgAdmin for should be possible in the terminal, and from a script.

Every area in [that plan](docs/architecture/pgadmin-parity-plan.md) now has an implementation on `main`, though not every item within each area is finished. What stands between that and a first stable release:

- **Use by people who did not build it**, on real work and without help. Whatever stops them gets fixed ([contributing guide](CONTRIBUTING.md), [issues](https://github.com/tkomane/ignatius/issues)).
- **Testing by hand** in Warp, Windows Terminal and Linux desktop terminals, with VoiceOver and NVDA, and against live Entra, AWS and Google Cloud databases. Automated checks already run on macOS, Linux and Windows.
- **A signed stable release** that you can [verify](docs/operations/pipeline.md#verify-a-download), install and roll back. The test version is signed the same way.

Beyond the first stable release: worksheets that keep the results of several statements together, and one search across commands, objects, saved queries and history.

It will stay PostgreSQL only, with no cloud account, no dashboard builder and no AI wrapper that uploads your schema. The [vision](docs/product/vision.md) and the [roadmap](docs/product/roadmap.md) have the detail.

## Research, diagrams and showcase

- **Offline showcase site** ([`site/index.html`](site/index.html), [notes](site/README.md)): standalone static site with Atelier and Paper polarities, real terminal recordings, an interactive seven-theme preview, and editorial backdrops and keystone sculptures generated via Antigravity's built-in `image-generator` subagent (Nano Banana, no API key required). It makes zero external network requests and collects no telemetry; preview locally with `python3 -m http.server -d site 8080`.
- **Architecture and contrast diagrams** ([markdown report](docs/research/visual-architecture.md), [self-contained HTML](docs/research/visual-architecture.html)): generated by [`scripts/render-demolab-visuals.py`](scripts/render-demolab-visuals.py) into [`docs/assets/visuals/`](docs/assets/visuals/) covering the [execution safety pipeline](docs/assets/visuals/01_execution_safety_pipeline.png), [TLS and credential boundary](docs/assets/visuals/02_tls_and_credential_boundary.png), [theme contrast matrix](docs/assets/visuals/03_theme_contrast_matrix.png), and [PostgreSQL 14-19 support window](docs/assets/visuals/04_postgresql_support_window.png).
- **Ecosystem research report** ([`docs/research/postgresql-terminal-landscape-2027.md`](docs/research/postgresql-terminal-landscape-2027.md)): dated snapshot (2027-01-02) with primary citations for the PostgreSQL 14-19 lifecycle, ten peer clients, hybrid post-quantum TLS 1.3 (`X25519MLKEM768`), and `NO_COLOR`/WCAG 2.2 accessibility standards.
- **Icon and favicon bundle** ([`docs/assets/icon/`](docs/assets/icon/)): [`ignatius-icon-1024.png`](docs/assets/icon/ignatius-icon-1024.png), [`ignatius-icon-512.png`](docs/assets/icon/ignatius-icon-512.png), [`apple-touch-icon.png`](docs/assets/icon/apple-touch-icon.png), [`favicon-64.png`](docs/assets/icon/favicon-64.png), [`favicon-32.png`](docs/assets/icon/favicon-32.png), and [`favicon.ico`](docs/assets/icon/favicon.ico), generated via Antigravity's built-in `image-generator` subagent (Nano Banana, no API key required).

These artefacts follow the `deep-research`, `research-visuals`, `gemini-frontend-design`, and `nano-banana-parallax` workflows from [`google-gemini/demolab`](https://github.com/google-gemini/demolab) (v1.3.0, Apache-2.0).

## Documentation

| Using it | Security and support | Contributing |
| --- | --- | --- |
| [Workbench tour](docs/reference/workbench-tour.md) | [Compatibility](docs/support/compatibility.md) | [Contributing guide](CONTRIBUTING.md) |
| [Keys and mouse](docs/reference/keys.md) | [Diagnostics](docs/support/diagnostics.md) | [Local development](docs/operations/local-development.md) |
| [Connecting](docs/reference/connecting.md) | [Data handling](docs/security/data-handling.md) | [Verification](docs/operations/verification.md) |
| [Scripting and CI](docs/reference/cli.md) | [Threat model](docs/security/threat-model.md) | [Status](docs/status.md) |
| [Privacy and recovery](docs/reference/privacy.md) | [Security policy](SECURITY.md) | [Changelog](CHANGELOG.md) |
| [Verify a download](docs/operations/pipeline.md#verify-a-download) | [How it is built, tested and released](docs/operations/pipeline.md) | [Release guide](docs/operations/release.md) |
| [Offline showcase site](site/README.md) | [Architecture and contrast diagrams](docs/research/visual-architecture.md) | [Landscape research (2027)](docs/research/postgresql-terminal-landscape-2027.md) |

## License

Apache-2.0. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
