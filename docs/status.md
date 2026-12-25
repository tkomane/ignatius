# Status

**Updated: 2026-12-25.** This file is the resumption point. Read it, then check
`git log`, `specs/001-foundation-vertical-slice/tasks.md`, and the working tree
before trusting anything else.

It says what is true now, in under 200 lines. What was done, why and on what evidence
is in the [dated entries](#where-a-new-entry-goes).

## In short

- The product is built and merged. The version in `Cargo.toml` is `0.1.0-rc.1`.
- The owner approved `0.1.0-rc.1` as a public test version on
  [25 December 2026](architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25).
  When this page was last updated it was not tagged yet. The
  [releases page](https://github.com/tkomane/ignatius/releases) shows what is published.
- What stands between `main` and `0.1.0` is use by hand on real terminals and decisions
  that only the owner can make. It is not missing code.
- The [roadmap](product/roadmap.md) lists what was delivered, milestone by milestone.
  Each feature's `specs/<feature>/tasks.md` is the authority on its own tasks.

## Done

| Area | State | Read |
| --- | --- | --- |
| Workbench and plain mode | Editor, results, object tree, query plans, reviewed edits, themes and crash recovery are on `main` | [Tour](reference/workbench-tour.md), [keys](reference/keys.md) |
| Commands for scripts | Query, export, import, backup, migrations, schema comparison, sync and the reports are on `main` | [Commands](reference/cli.md) |
| Connections | Passwords, certificates, TLS with `verify-full`, several hosts, profiles and cloud tokens | [Connecting](reference/connecting.md), [compatibility](support/compatibility.md#authentication) |
| PostgreSQL 14 to 18 | Every version is tested in CI on Linux, with and without TLS | [Versions](support/compatibility.md#postgresql-server-versions) |
| macOS, Windows and Linux | CI builds and tests all three. Automated terminal checks ran on each | [Terminals](support/compatibility.md#terminals), [platforms](support/compatibility.md#platforms) |
| Release rehearsal | On 25 December 2026 the build and signing workflows passed on `main` at `5ad43661`: [build](https://github.com/tkomane/ignatius/actions/runs/51708776655), [signing](https://github.com/tkomane/ignatius/actions/runs/51713788824). Neither publishes | [Result](operations/release.md#current-candidate-review) |

## Not done

Only these feature tasks are open. `specs/001a-libpq-migration/` also has unticked
tasks, but [ADR-0012](architecture/decisions/0012-enterprise-authentication-without-libpq.md)
closed that feature without building it.

| Task | What is missing |
| --- | --- |
| `001` T051 | Use by hand in Windows Terminal on Windows 11 |
| `001` T052 | Use by hand on a Linux desktop |
| `007-plain-line-mode` T032 | Plain mode heard through a screen reader on macOS and Windows |
| `007-plain-line-mode` T033 | Both clients used by hand in Windows Terminal and a Linux terminal |
| `008` T033, T035 | The full release check, and the release records after it |

Also missing, without a task of their own:

- A run of `release-publish.yml`, the only workflow that can publish. It cannot be tried
  before a signed tag exists. [Steps](operations/release.md#publish-a-signed-candidate)
- Use by hand in Warp. Automated checks in an installed Warp passed on
  [21 November 2026](status/archive/2026-11.md#wave-64---p3-warp-acceptance-pr-121-and-adr-0008-review---21-november-2026).
- A sign-in to a real Entra, AWS or Google Cloud database. The mechanism is proven
  against a local server only. [Providers](support/compatibility.md#cloud-identity-providers)

## Known gaps

What PostgreSQL features, settings and platforms are supported is in
[compatibility](support/compatibility.md), with the limits of each command. The gaps
below were found while fixing something else and are still open. Each links to the entry
that found it.

**Commands**

- `listen` shows nothing until the wait ends, and keeps only the newest 500
  notifications without saying that it dropped older ones.
  [Entry](status/archive/2026-12.md#ignatius-listen-works---22-december-2026)
- `export` to standard output holds the whole result in memory. With `--output` it does
  not. [Entry](status/archive/2026-12.md#backup-restore-import-and-export-say-and-do-what-was-asked---24-december-2026)
- `Ctrl+C` during `restore-drill` can leave the scratch database behind.
  [Entry](status/archive/2026-12.md#the-connect-timeout-no-longer-limits-statements---22-december-2026)
- A `CREATE RULE` with several actions in parentheses is split at their semicolons and
  fails. Paging through an inheritance parent can miss a row that shares its key with
  another. [Entry](status/archive/2026-12.md#commands-no-longer-claim-an-answer-that-is-wrong-or-cut---24-december-2026)
- An object dropped while a report runs can end the report with an error. Running it
  again works.
  [Entry](status/archive/2026-12.md#a-report-no-longer-fails-or-shows-zero-when-postgresql-has-no-answer---24-december-2026)
- The detail and hint of a notice never reach the result of a routine.
  [Entry](status/archive/2026-12.md#the-routine-tables-escape-what-the-server-sends---22-december-2026)

**Workbench**

- `Ctrl+K d` with nothing selected does nothing and does not say why. The same was
  found for `y`, `n` and `:`. At 80x24 the key guide does not say that it has more keys,
  the tab names of three report screens are cut, and long maintenance notices do not
  scroll.
  [Entry](status/archive/2026-12.md#every-workbench-screen-shows-its-keys-at-80x24-and-a-sweep-of-the-client---24-december-2026)
- Profiling a routine uses its defaults or `NULL`, not the values that were typed.
  [Entry](status/archive/2026-12.md#the-routine-runner-takes-argument-values---22-december-2026)

**Connection poolers**

- A `SET` that you type still reaches other clients of a pool that works by transaction,
  and nothing warns about it. No proxy other than PgBouncer was tried.
  [Entry](status/archive/2026-12.md#a-setting-changed-in-the-client-stays-off-a-shared-server-session---24-december-2026),
  [what to use](support/compatibility.md#connection-poolers)

**Project**

- `PostgreSQL 15`, `16`, `17` and `GitHub Actions security audit` run in CI, but GitHub
  does not require them for a merge.
  [Checks](operations/verification.md#required-gates-before-merging)
- On Windows, the `gcp` sign-in provider does not find Google's own Cloud CLI archive.
  [Entry](status/archive/2026-11.md#wave-84---check-the-bundled-google-cloud-cli-interpreter-directly---26-november-2026)

## Waiting for the owner

1. The approval of `0.1.0` itself. The one for `0.1.0-rc.1` does not cover it.
   [Checklist](operations/release.md#owner-release-decision-checklist-adr-0008)
2. A trademark search, and whether to register a domain.
   [What was checked](product/landscape.md)
3. A test of the private report route in [`SECURITY.md`](../SECURITY.md).
4. Whether to switch on immutable releases on GitHub, which ADR-0008 expects.
   [Before a release](operations/release.md#before-any-public-release)
5. Whether the workbench may try out a routine that writes, with rollback on. Today
   PostgreSQL refuses it there.
   [Entry](status/archive/2026-12.md#the-routine-runner-works-with-procedures-and-writes---22-december-2026)

Decisions already made are in the [decision records](architecture/decisions/) and the
[constitution](../.specify/memory/constitution.md). Do not reopen the credential store
([ADR-0011](architecture/decisions/0011-credential-store.md)) or libpq (ADR-0012)
without the evidence that they ask for.

## Next actions, in order

1. Tag, sign and publish `0.1.0-rc.1`, inside the approval.
   [Steps](operations/release.md#publish-a-signed-candidate)
2. Use that version by hand in Warp, Windows Terminal and a Linux desktop, and plain mode
   with a screen reader. Record each in `docs/support/compatibility.md`.
3. Get controlled Entra, AWS and Google Cloud accounts with a database, and record each
   provider and platform on its own.
4. Close `008` T033 on the exact commit that is to become `0.1.0`, then ask the owner.

The [delivery plan](product/agent-delivery-plan.md) has the work packages behind these
steps.

## Where a new entry goes

Give each change that needs a record a file of its own:
`docs/status/entries/YYYY-MM-DD-short-title.md`. Two pull requests then never write to
the same place. Start it with `# Title - 25 December 2026` and say what was wrong or
wanted, what changed, what is still open and how it was checked.

Change this page only when something on it stops being true, and replace the old text
instead of adding to it. A test fails when the page reaches 200 lines or 16 KiB.

| Read this for | Place |
| --- | --- |
| New entries, one file each | [`docs/status/entries/`](status/entries/) |
| Entries that stood on this page until 25 December 2026, unchanged | [December](status/archive/2026-12.md), [November](status/archive/2026-11.md), [October](status/archive/2026-10.md) and [September 2026](status/archive/2026-09.md) |
| The old page's sections without a date | [Undated sections](status/archive/undated.md) |

The archive is long. Search it, for example with
`git grep -n "keyword" docs/status/`, and do not read it whole.
