<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/banner-light.svg" />
  <img src="docs/assets/banner-dark.svg" alt="Ignatius, the PostgreSQL workbench for your terminal" width="100%" />
</picture>

[![CI](https://github.com/tkomane/ignatius/actions/workflows/ci.yml/badge.svg)](https://github.com/tkomane/ignatius/actions/workflows/ci.yml)
[![PostgreSQL 14-18](https://img.shields.io/badge/postgresql-14--18-25486B?labelColor=1B1917)](docs/support/compatibility.md)
[![Telemetry: none](https://img.shields.io/badge/telemetry-none-144F63?labelColor=1B1917)](docs/security/data-handling.md)
[![License](https://img.shields.io/badge/license-Apache--2.0-4B443C?labelColor=1B1917)](LICENSE)

<a href="#tour">Tour</a> &middot;
<a href="#on-production">On production</a> &middot;
<a href="#in-scripts-and-ci">Scripts and CI</a> &middot;
<a href="#where-it-is-going">Where it is going</a> &middot;
<a href="#try-it">Try it</a> &middot;
<a href="#documentation">Docs</a>

<h3>The plan, the locks and the data, in the terminal you already have open.</h3>

</div>

Ignatius is a full-screen PostgreSQL client for the terminal. It has an editor that completes from your catalogue, a result grid you can sort and filter, a plan view that names the slow step, and a lock tree that shows which session is holding up the rest. It needs no browser or desktop session, so it runs over SSH, and the same binary works without the interface in scripts and CI.

It supports PostgreSQL 14 to 18 and no other database, so plans, locks, roles, types and `COPY` appear as PostgreSQL has them. A [test version](https://github.com/tkomane/ignatius/releases) has binaries for Apple silicon Macs, Windows x64 and Linux x64; or [build it from source](#try-it).

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/workbench-tour-still.png" />
  <img src="docs/assets/motion/workbench-tour.gif" alt="The workbench opens with an object tree, an empty editor and an empty result pane. The user types a query, completes the table name from a list of objects in the schema, and runs it. Nine rows land in the grid. They are sorted by amount without running the query again, and then one JSONB value opens as a tree that the cursor walks through." width="100%" />
</picture>

<sub>The recordings show the real interface responding to real key presses. The server's answers are scripted, timings included. The shortcut just pressed is shown at the top right.</sub>

## Tour

### Sort and filter without running it again

Ignatius keeps the rows it fetched, up to 10,000 by default, and says when there were more. Sort them, filter them or open a JSONB value as a tree, and the query does not run again. NULL, an empty string and the text `NULL` are drawn differently, and the bar under the grid summarises the selected column.

### Find the slow step in a plan

PostgreSQL reports each node's time together with everything beneath it, so the top of a plan always looks slowest. Ignatius separates the two and names the node that did the work. Here the planner also expected 5 invoices and got 4000, and that node is marked `estimate mismatch`. `Ctrl+K a` measures with `EXPLAIN ANALYZE`, which runs the statement, so Ignatius asks first.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/query-plan-still.png" />
  <img src="docs/assets/motion/query-plan.gif" alt="A slow join between invoices and payments is in the editor. Ctrl+K a asks for confirmation, because EXPLAIN ANALYZE runs the statement. The plan opens as a tree with a time bar on each node and names the Nested Loop as the hotspot. The user moves down to the scan on invoices, marked estimate mismatch: 5 rows estimated, 4000 actual." width="100%" />
</picture>

### See who is blocking whom

An `ALTER TABLE` hangs, and requests queue up behind it. Ignatius draws the queue as a tree, with the blocking session at the root. Press `x` on a session and the `pg_terminate_backend` call appears in your editor, with its role, state, age and last query above it as comments. Nothing runs until you run it.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/lock-chains-still.png" />
  <img src="docs/assets/motion/lock-chains.gif" alt="Ctrl+K j opens the server activity screen on a production connection: six backends, two of them blocked. Pressing l draws the lock tree, with PID 71, idle in transaction, blocking PID 88, which blocks PID 95. The user selects PID 71 and presses x, and a pg_terminate_backend statement appears in the editor under comments naming its role, state, age and last query." width="100%" />
</picture>

### Read the UPDATE before it runs

Edit a cell and Ignatius writes the `UPDATE` from the table's primary key, then shows it to you before it is sent. The `WHERE` clause also checks the old value, so if somebody changed the cell in the meantime no row is updated and you are told.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/reviewed-edit-still.png" />
  <img src="docs/assets/motion/reviewed-edit.gif" alt="A result of 14 orders is on screen. The user selects a status cell reading pending, presses Ctrl+K u and types paid. A review shows the target, the primary key, the check on the old value and the exact UPDATE, with the words: Nothing has been sent yet. Enter runs it once, PostgreSQL reports one row affected, and F6 refreshes the grid to show paid." width="100%" />
</picture>

### Go straight to the error

When PostgreSQL rejects a word, the editor cursor moves to it. The error pane gives a likely cause and a next step, and `Ctrl+D` opens the SQLSTATE, the hint and the server's other fields. If the failure left a transaction aborted, Ignatius says so and tells you to run `ROLLBACK`.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/error-to-fix-still.png" />
  <img src="docs/assets/motion/error-to-fix.gif" alt="A query with a misspelled column fails. The error pane reprints the line with custmer underlined and a caret beneath it, and the editor cursor is already on the word. Ctrl+D shows SQLSTATE 42703 and the hint from the server. The user adds the missing letter, runs the query again and five rows arrive." width="100%" />
</picture>

### Preview a theme before you apply it

There are seven, and each is drawn as a small workbench while you move through the list. Nothing changes until you press Enter. Every text colour is tested to a contrast ratio of at least 4.5:1, before your terminal dims the secondary text. With colour turned off, every state still appears as a word.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/theme-picker-still.png" />
  <img src="docs/assets/motion/theme-picker.gif" alt="Ctrl+P opens the command palette and typing theme: narrows it to the seven themes. Each step down the list redraws a small workbench in the next theme. Choosing paper sweeps the whole workbench from dark to light, then field-industrial and atelier are applied the same way." width="100%" />
</picture>

Any key ends an animation, and `ui.reduced-motion = true` turns them all off.

### Everything else

`Ctrl+P` searches more than 400 commands by name. `Ctrl+K` starts a two-key chord and shows the ones that fit on screen; [keys and mouse](docs/reference/keys.md) has them all. Most screens have a matching command for scripts.

| | In the workbench | On the command line |
| --- | --- | --- |
| Compare two queries over repeated runs, rolled back by default | `Ctrl+K '` | `ignatius bench` |
| Draw the tables and their foreign keys | `Ctrl+K m` | `ignatius diagram` |
| Audit roles, privileges and row-level security | `Ctrl+K t` | `ignatius audit` |
| Read the DDL of a table, view, function or index | `Ctrl+K d` | `ignatius ddl` |
| Load a file with `COPY` | `Ctrl+K <` | `ignatius import` |
| Find slow statements in `pg_stat_statements` | `Ctrl+K %` | `ignatius profile-queries` |
| Check indexes and bloat | `Ctrl+K ^` | `ignatius index-advisor` |
| Inspect logical replication and slots | `Ctrl+K #` | `ignatius replication` |
| Run a Markdown file of SQL as a runbook | | `ignatius runbook` |
| Compare two schemas and draft the migration | | `ignatius diff` |
| Restore a backup into a scratch database and check it | | `ignatius restore-drill` |

[Capabilities](docs/reference/capabilities.md) goes through what the screens and commands do, and the [workbench tour](docs/reference/workbench-tour.md) shows the main ones.

## On production

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/cancel-query-still.png" />
  <img src="docs/assets/motion/cancel-query.gif" alt="A slow count runs on a production connection with a live clock and a moving marker. The user presses Ctrl+C and the status changes to Cancellation requested, with the words: The server has been asked to stop. It may still be running. The clock keeps going until the server confirms, and then the status reads Query cancelled by server." width="100%" />
</picture>

- **Cancelled means the server confirmed it.** After `Ctrl+C`, Ignatius shows `Cancellation requested`, with the clock still running, until PostgreSQL answers. If the connection drops first, it says the outcome is unknown.
- **Production is labelled.** Mark a profile `prod` and the header reads `[PROD]` in every theme and at every width. `[READ ONLY]`, `[TX ACTIVE]` and `[TX FAILED]` sit beside it when they apply.
- **Writes are checked.** On a `prod` profile, cell edits are refused, running a write from the editor stops for review, and `DROP`, `TRUNCATE` and `DELETE` ask you to type the database name. In a script, `ignatius query` and `ignatius export` refuse anything they do not recognise as a read on a target marked `prod`, unless you pass `--allow-write`, or `--read-only` for a single statement, which the server then keeps from writing. A bare connection string carries no mark, so add `--environment prod`. These checks catch mistakes. They do not replace the permissions of the role you connect with.
- **Remote TLS is verified by default.** Remote hosts use `sslmode=verify-full` unless you say otherwise, a failed handshake is never retried in the clear, and the TLS state on screen is the one the server reports.
- **No account, telemetry or update check.** Ignatius connects only to the servers you name, and it does not cache results on disk. The SQL you run is kept in a local history file and open buffers are saved as you type, so a crash costs you little. `--no-history` turns both off.

## In scripts and CI

Without the interface, the same binary writes results to stdout and diagnostics to stderr, and the exit code says what failed: `4` for an unreachable server, `5` for a rejected password, `7` for a failed statement.

```bash
# Rows as JSON, CSV, TSV, NDJSON, Markdown or INSERT statements
ignatius query "$DATABASE_URL" -c "SELECT order_id, total FROM orders" --format json

# Lint migrations offline, with SARIF for code scanning
ignatius lint migrations/ --fail-on error --format sarif --output lint.sarif

# Fail the build on a breaking schema change
ignatius snapshot check "$DATABASE_URL" --against schema.snapshot.json --fail-on breaking
```

A schema snapshot is a JSON file you commit. It covers tables, columns, constraints, indexes, row-level security, views, sequences and enums. Check a live database against it and each difference is graded: a dropped column or a table that lost its row-level security is breaking, an added column is information. The workbench makes the same comparison against a baseline you pin in the session.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/schema-drift-still.png" />
  <img src="docs/assets/motion/schema-drift.gif" alt="Ctrl+K then a double quote captures a snapshot of a five-table schema, and b pins it as the baseline. After the schema changes, r captures it again and reports drift: a dropped column, row-level security disabled on payments and a changed type are breaking, a dropped index is a warning, an added column is information." width="100%" />
</picture>

[Scripting and CI](docs/reference/cli.md) covers the commands and every exit code.

## Where it is going

The aim is one tool you can open on any machine you can SSH to, with the whole job in front of you: write the query, read the plan, clear the lock, audit the role, check the migration. Every daily and administrative task that people open pgAdmin for should be possible in the terminal, and from a script.

Every area in [that plan](docs/architecture/pgadmin-parity-plan.md) now has an implementation on `main`, though not every item within each area is finished. What stands between that and a first stable release:

- **Use by people who did not build it**, on real work and without help. Whatever stops them gets fixed.
- **Testing by hand** in Warp, Windows Terminal and Linux desktop terminals, with VoiceOver and NVDA, and against live Entra, AWS and Google Cloud databases. Automated checks already run on macOS, Linux and Windows.
- **A signed stable release** that you can [verify](docs/operations/pipeline.md#verify-a-download), install and roll back. The test version is signed the same way.

Two larger ideas are proposed for later: worksheets that keep the results of several statements together, and one search across commands, objects, saved queries and history.

It will stay PostgreSQL only, with no cloud account, no dashboard builder and no AI wrapper that uploads your schema. The [vision](docs/product/vision.md) and the [roadmap](docs/product/roadmap.md) have the detail.

## Try it

You need Rust, Docker and OpenSSL. This starts a throwaway PostgreSQL 18 with sample data and opens the workbench on it:

```bash
git clone https://github.com/tkomane/ignatius.git
cd ignatius
cargo xtask db up
cargo xtask run
```

The first start offers a few display settings, and `Esc` keeps the defaults. After that, `Ctrl+P` finds any command by name. `cargo xtask db down` removes the practice database.

To use your own database, install a release build into `~/.local/bin` and give it a URI or a saved profile:

```bash
cargo xtask install
ignatius connect "postgres://app_user@db.internal:5432/analytics"
ignatius connect --check @production-orders    # test a profile and exit
```

Another open-source tool, for drawing data models, also has the command `ignatius` and can install to the same folder, where the later one replaces the other. If you use both, give this one its own folder with `cargo xtask install --dir PATH`. In bash and zsh, `type -a ignatius` lists what your shell finds, and `ignatius version` of this one answers `Ignatius` and a version number.

Passwords come from the URI, `PGPASSWORD`, `.pgpass` or a masked prompt, and are never written to configuration or history. Profiles can also ask your `az`, `aws` or `gcloud` CLI for a short-lived token. [Connecting](docs/reference/connecting.md) covers failover, timeouts, certificates and cloud identity.

### Configuration Profiles (`config.toml`)

Profiles live in `~/.config/ignatius/config.toml`, or `%APPDATA%\ignatius\config.toml` on Windows. Once you have saved one, starting Ignatius without a target opens a searchable picker.

```toml
schema_version = 1

[ui]
theme = "auto"              # follow the terminal background, or name one of the seven themes
mouse = true                # false hands every gesture back to the terminal
density = "comfortable"     # or "compact"
glyphs = "unicode"          # "nerd-font" adds icons, "ascii" removes box drawing
reduced-motion = false      # true turns every animation off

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

## Limits

- **Not every `psql` script runs.** `\d`, `\dt`, `\df`, `\x` and `\watch` work. `\if`, `\gset` and `\!` are out of scope.
- **No GSSAPI, Kerberos or SSPI.** SCRAM-SHA-256, client certificates and cloud tokens are supported. Cloud tokens are tested against PostgreSQL itself and not yet against each provider's hosted service.
- **80x24 for the full layout.** Smaller terminals get one pane at a time, down to 40x8. `ignatius --plain connect` is a line-oriented mode with no colour or box drawing, for pipes and `TERM=dumb`.

[Compatibility](docs/support/compatibility.md) lists what is supported and what has been tested.

## Documentation

| Using it | Security and support | Contributing |
| --- | --- | --- |
| [Workbench tour](docs/reference/workbench-tour.md) | [Compatibility](docs/support/compatibility.md) | [Contributing guide](CONTRIBUTING.md) |
| [Keys and mouse](docs/reference/keys.md) | [Diagnostics](docs/support/diagnostics.md) | [Local development](docs/operations/local-development.md) |
| [Connecting](docs/reference/connecting.md) | [Data handling](docs/security/data-handling.md) | [Verification](docs/operations/verification.md) |
| [Scripting and CI](docs/reference/cli.md) | [Threat model](docs/security/threat-model.md) | [Status](docs/status.md) |
| [Privacy and recovery](docs/reference/privacy.md) | [Security policy](SECURITY.md) | [Changelog](CHANGELOG.md) |
| [Verify a download](docs/operations/pipeline.md#verify-a-download) | [How it is built, tested and released](docs/operations/pipeline.md) | [Release guide](docs/operations/release.md) |

## License

Apache-2.0. See [LICENSE](LICENSE).
