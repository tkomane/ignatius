# Status

**Updated: 2027-01-02.** This file is the resumption point. Read it, then check
`git log`, `specs/001-foundation-vertical-slice/tasks.md`, and the working tree
before trusting anything else.

It says what is true now, in under 200 lines. What was done, why and on what evidence
is in the [dated entries](#where-a-new-entry-goes).

## In short

- The product is built and merged. The version in `Cargo.toml` is `0.1.0-rc.6`.
- `0.1.0-rc.5` has been a public test version since 30 December 2026
  ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.5),
  [approval](architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc5---2026-12-30)).
  It replaces `0.1.0-rc.3` of 28 December, which hangs in the workbench on a statement that
  ends in one unclosed double quote. Its [notes](../release-notes/0.1.0-rc.5.md) say what
  changes for scripts.
- `0.1.0-rc.5` loads a file into the wrong columns when its header has another order than the
  table. `0.1.0-rc.6` has the fix and those of most limits that its notes list, and no
  published version has them yet
  ([entry](status/entries/2027-01-02-most-known-limits-fixed.md)).
- `0.1.0-rc.6` is prepared to replace it, and is not tagged or published yet. The owner
  approved it on [2 January 2027](architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc6---2027-01-02). Its
  [notes](../release-notes/0.1.0-rc.6.md) say what changes for scripts
  ([entry](status/entries/2027-01-02-sixth-test-version.md)).
- `0.1.0-rc.4` is skipped and never published. After its tag of 29 December 2026 a fault was
  found: `seed --insert` failed on tables that `0.1.0-rc.3` filled. The owner chose the same
  day to
  [go to `0.1.0-rc.5`](architecture/decisions/0008-packaging-and-release.md#010-rc4-is-skipped---2026-12-29).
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
| Release path | On 30 December 2026 `v0.1.0-rc.5` was built, signed, checked again and published by the three release workflows, as the three published test versions before it were. The public Linux archive passed 31 spot checks on PostgreSQL 18.7 and 14.25 | [Runs and checksums](operations/release.md#current-candidate-review), [entry](status/entries/2026-12-30-fifth-test-version.md) |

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
| `008` T033, T035 | The full release check, and after it the roadmap and this page |

Also missing, without a task of their own:

- Use by hand in Warp. Automated checks in an installed Warp passed on
  [21 November 2026](status/archive/2026-11.md#wave-64---p3-warp-acceptance-pr-121-and-adr-0008-review---21-november-2026).
- A sign-in to a real Entra, AWS or Google Cloud database. The mechanism is proven
  against a local server only. [Providers](support/compatibility.md#cloud-identity-providers)

## Known gaps

What PostgreSQL features, settings and platforms are supported is in
[compatibility](support/compatibility.md), with the limits of each command. The faults that
a user can meet are in the [notes of 0.1.0-rc.6](../release-notes/0.1.0-rc.6.md#known-limitations)
and, the lesser ones, in [compatibility](support/compatibility.md#known-faults-of-010-rc6).

## Waiting for the owner

1. The signing rehearsal and the tag of `0.1.0-rc.6`, for one exact commit. The rehearsal
   writes to a public log. [Steps](operations/release.md#steps)
2. The approval of `0.1.0` itself. Those for the test versions do not cover it.
   [Checklist](operations/release.md#owner-release-decision-checklist-adr-0008)
3. A trademark search, and whether to register a domain. The name stays, although another
   tool has the same command.
   [What was checked](product/landscape.md)
4. A test of the private report route in [`SECURITY.md`](../SECURITY.md).
5. Whether `0.1.0` may go out without use by hand in Warp, Windows Terminal, a Linux desktop
   and a screen reader, on the automated runs alone.
6. Whether the workbench may try out a routine that writes, with rollback on. Today
   PostgreSQL refuses it there.
   [Entry](status/archive/2026-12.md#the-routine-runner-works-with-procedures-and-writes---22-december-2026)

Decisions already made are in the [decision records](architecture/decisions/) and the
[constitution](../.specify/memory/constitution.md). Do not reopen the credential store
([ADR-0011](architecture/decisions/0011-credential-store.md)) or libpq (ADR-0012)
without the evidence that they ask for.

## Next actions, in order

1. Rehearse `0.1.0-rc.6` on `main`, then sign, tag and publish it once the owner has said yes.
   [Steps](operations/release.md#steps)
2. Use the newest test version by hand in Warp, Windows Terminal and a Linux desktop, and plain
   mode with a screen reader. Record each in `docs/support/compatibility.md`.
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
