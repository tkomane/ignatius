# Status archive: sections without a date

The seven standing sections of the old `docs/status.md`, as they stood on
25 December 2026. Most of the text is from August and September 2026, so read it
as history. The current state is on [the status page](../../status.md). This file
is closed.

## Where the work is

**Current continuation**: Feature 024 explicit retained-result refresh and the
first W02 identity-transition hardening slice are integrated into `main` at
merge commit `a8a2b19664699b46a2edc3fff9478eb38f60ae40`, pushed to
`origin/main` on 2026-09-04. The integrated source is now the resumption point;
the older local feature branch was deleted after the merge. With Results
focused, portable `F6`, the
command palette and the contextual footer request one deliberate refresh from
the retained source; terminals with enhanced modifier reporting also accept
`Ctrl+Shift+R`. Only one read-classified statement is eligible; the editor stays
unchanged, named parameters are prompted again, outcomes are visible, and
focus, filtering, sorting, reconnect or failure never replays the query.
Focused, live and locked-verifier evidence is recorded below; manual terminal
and screen-reader checks and the semantic Unix-socket gate remain separate
evidence boundaries. Feature 023 reviewable cell-to-UPDATE and Feature 022
prompted named parameters are integrated and have their evidence below.
Feature 020 connection picking and Feature 019 formatting are integrated as
well. Feature 012 schema-aware completion is in ancestor commit `3168e7c`;
Feature 017
connection trust remains implemented and was previously pushed to `main` as
`9f80bef3040ba80d017dae3d5d0ae120a4cfc264` on 2026-09-03. No tag, signing,
release or publication operation was performed for this integration. Feature 008 release evidence
remains the separate release-readiness boundary. Its documentation was first pushed at
`b1e032f0344b88c0002c8fb32c08be13d72d73d9`; the hosted candidate
evidence is bound to source revision
`259ac76de6477719b8a3515777f3623b24237dd6`. That revision hardens the hosted
workflow's deterministic archive builds (`/Brepro` for Windows) and corrects
the exact runtime bundle layout. The pre-push `cargo --locked xtask verify` gate
passed formatting, lints, 515 unit/layout tests, 39 CLI contract tests and 38
PostgreSQL integration tests against disposable PostgreSQL 18.4 services, with
no skips.

Owner-authorized non-publishing workflow run `33689674455` passed all target
archive, repeat-build comparison, runtime smoke and aggregate jobs. The
macOS, Windows and Linux repeat archives were byte-identical. Each runtime job
passed identity, diagnostics, configuration initialisation and validation,
non-interactive refusal, side-by-side candidate validation, controlled invalid
configuration exit 3 and known-good rollback validation. The retained
aggregate contains exactly nine ordinary files: three archives, one aggregate
record, one combined manifest, `SHA256SUMS` and three runtime sidecars. The
downloaded allowlist, record, combined manifest and archive checksums passed
independent local verification. Artifacts are retained through 2026-09-09.

The candidate is still correctly blocked. The readiness check names eight
issues: the canonical evidence path is not materialised, the source is detached
and untagged, the record is incomplete and non-publishable, and verified
signature and provenance evidence are absent. The runtime sidecars are
automated smoke evidence only and do not exercise a database query or the
direct `IGNATIUS_LOG=debug` privacy audit. The historical hosted candidate's
privacy failure and the local remediation remain documented in
`docs/operations/verification.md`.

T034 is complete. T033 remains open for Windows/Linux hand-terminal checks,
direct runtime privacy review of the corrected binaries, canonical evidence
materialisation and the remaining supply-chain evidence. T035 remains open
because the accepted release criteria are not all evidenced; the roadmap stays
in planning. No tag, signing, release or publication operation was performed.

The merged CI-hardening work preserves that hosted aggregate as historical
evidence while adding exhaustive local verification, Rust 1.90 and PostgreSQL
14-18 coverage, a real Linux Unix-socket job, immutable action and
workflow-security contracts, bounded jobs, semantic workflow linting, and
independent dependency and secret controls. Its release preflight freezes the
source and runs the same security and verifier gates before retaining target
evidence; the aggregate job rechecks transport, scope, target, product, source
and build identity before retaining its six-file package.

Those changes first passed locally in an isolated integration worktree, including
Actionlint and YAML parsing, 80 release contracts, 7 workflow contracts,
Cargo-deny 0.20.2, digest-pinned Gitleaks history scanning and Rust 1.90. The
full verifier passed PostgreSQL 18.4 plain and TLS; the Unix-socket check was
explicitly skipped because its URI was not configured. The later main CI
readback above now proves PostgreSQL 15/17, the socket job, Rust 1.90 and
workflow linting at that source. It does not prove the separate hardened
release preflight or a new release candidate's runtime evidence.
An explicit macOS Docker socket attempt is not counted as a pass: the bind
mount rejected PostgreSQL's socket-permission change before startup. The
socket job deliberately targets Ubuntu, where the runner filesystem supports
the required Unix-domain socket boundary.

**Earlier implemented product feature**: cloud identity authentication and its
read-only connection trust surface, implemented and pushed in
`9f80bef3040ba80d017dae3d5d0ae120a4cfc264`. The
owner asked for Entra ID first and for a first-class experience on other clouds,
and checking the other two turned that instruction from a generalisation into the
obvious shape: Azure, AWS and Google Cloud authenticate a PostgreSQL connection
identically. A command-line tool returns a short-lived bearer token, the token
is presented as the password, and the transport must be encrypted. Only the
command differs, so the command is data: three built-ins ship and
`[auth.providers]` defines a fourth without waiting for a release.

The interactive client now makes that route inspectable from the command
palette with `Connection and auth details`. The surface names the target,
environment, server posture, observed TLS state, provider command summary,
credential lifetime caveat, and provider remedy. It is display-only: opening it
does not execute a provider, refresh a token, or perform network I/O; arguments
and token values are never rendered. A password-authenticated session says that
no cloud token was requested instead of guessing which password route won.

Two refusals are the security of it. Nothing is fetched for a target whose
`sslmode` would permit an unencrypted connection - the check runs before the
program does, so the token was never asked for rather than asked for and
discarded. And nothing falls back to the password prompt: a token was accepted
or refused on its own terms, so asking a person would describe the wrong problem
and take a real password on the way. `postgres::connect` refuses outright if a
target names a provider and carries no credential, which turns a forgotten call
site into a loud defect rather than a quiet prompt.

Proven end to end against the TLS container with no cloud account: a provider
whose program prints the container's synthetic password, through the subprocess,
the extraction, the `SecretString` and a real authenticated session. What is
**not** proven is that `az`, `aws` and `gcloud` behave as documented - that needs
an account, and `docs/support/compatibility.md` carries a separate column per
provider rather than letting one word cover both.

Also: `query --format json` no longer writes `[]` for a run that failed, which
to a stdout-only reader was indistinguishable from a query that matched nothing.

**Feature 012 implementation**: the TUI and plain mode now consume one shared,
lexer-backed completion engine and one PostgreSQL catalogue snapshot with bounded
visible candidate lists.
The editor offers keywords, schema objects, relations, functions, columns,
aliases and CTEs at the cursor; acceptance quotes identifiers and is one undo
step, while dismissal leaves the buffer and cursor unchanged. Loading, stale,
unavailable, unreadable and bounded states are written in the UI. Explicit
completion remains available when automatic popups are disabled, and plain
mode uses `\complete` plus `\use` without executing a partial buffer. The focused
completion run, locked verifier, and live catalogue test pass against disposable
PostgreSQL 18.4. The Unix-socket gate is explicitly skipped because its URI is
not configured; cross-platform terminal evidence remains pending.

**Feature 013 implementation**: query failures now retain the server's
statement ordinal and structured schema, table, column, and constraint fields.
For a valid position in the unchanged buffer, the TUI moves the caret to the
server's answer, marks the line with `!`, emphasizes the smallest known token,
and keeps the error explanation visible. A changed buffer, missing position, or
unmappable position is labelled instead of guessed. Plain mode renders the same
statement, line, column, source excerpt, and caret without terminal control
sequences; failed JSON queries keep stdout empty and place the structured
diagnostic on stderr. The live PostgreSQL suite covers syntax, unique,
foreign-key, not-null, and check failures. Focused and full evidence is recorded
below; cross-platform terminal, screen-reader, and Unix-socket evidence remain
separate gaps.

**Feature 014 implementation**: the interactive grid is now a local, reversible
view over retained result rows. Sort cycles through ascending, descending, and
original server order without an execution effect and preserves the selected
source row. A searchable `Ctrl+K g` palette controls source-column visibility,
bounded widths, optional server type labels, and a frozen first visible column;
duplicate labels remain distinct by source position, the last visible column is
protected, and reset or a new execution clears result-specific shape. The
existing filter, inspector, expanded row, editor, history, plain, JSON, and
streaming-export contracts remain separate.

**Feature 015 implementation**: guided discovery is now derived from the current
model and the active configured keymap. The first frame names the connection
state and a valid next action; empty and blocked editor, result and object states
explain their boundary; and the footer presents no more than five contextual
action/key pairs. The general command palette identifies itself, searches by
intent, groups useful actions, and keeps prerequisites beside unavailable chord
entries. Opening, searching, rendering and dismissing these surfaces are
presentation-only and do not execute SQL, reload metadata, write files, record
history, transfer clipboard data, or persist onboarding state.

**Feature 018 implementation**: copying a retained text cell is now an explicit,
opt-in terminal action. `Ctrl+K c`, the inspector and the command palette stage
only the result job, source row, source column and UTF-8 counts; confirmation
revalidates that identity before creating the redacted payload. The interactive
runtime writes one base64-framed OSC 52 sequence and flushes it. Disabled,
NULL, empty, oversized, stale, unsupported and failed paths remain value-free,
and success reports bytes and characters while leaving terminal acceptance
unconfirmed. The terminal, SSH path, or multiplexer may observe or retain the
value; the client never reads or clears the destination. Plain, JSON, NDJSON,
history, export and SQL editing remain outside the transport boundary.

**Feature 019 implementation**: the editor and plain mode now share one bounded,
deterministic SQL formatter. `Ctrl+Shift+F`, `Ctrl+K q`, the command palette,
and plain `\format` format the complete local buffer without contacting
PostgreSQL or creating any effect. Major clauses, boolean predicates and
eligible lists receive readable layout; strings, quoted identifiers,
dollar-quoted bodies and comments remain byte-for-byte exact. A changed buffer
is one undoable edit with logical cursor recovery, while empty, comment-only,
malformed and over-limit input remains untouched with value-free next-action
wording. Plain mode keeps the formatted statement pending, writes its sanitized
preview to stderr, and leaves result stdout unchanged.

**Previous**: the four open decisions are closed, and the product has a
direction rather than a finished roadmap. The owner named the real requirement
on 2026-08-16 - Microsoft Entra ID against Azure Database for PostgreSQL, for a
production application - and it turns out not to need libpq at all: Entra
authenticates with a token presented as the password over TLS, which this
adapter already does. ADR-0012 records that and supersedes ADR-0009. The
credential store is rejected (ADR-0011), copy goes through OSC 52 opt-in
(ADR-0013), and `docs/product/experience-roadmap.md` sets out what "the best
experience anyone has used" means in concrete features, first of which is
completion that knows the schema. Specifications were written for cloud identity
(since renamed to `specs/011-cloud-identity/`) and completion
(`specs/012-schema-completion/`); neither was implemented at that point.

Also fixed: the two Feature 005 editor defects the audit of `555203f` found.
Enter now reaches `Editor::insert_newline()` so indentation survives a line
break through the real key path, and every cursor movement ends the undo
coalescing run so typing either side of a move is two undo steps. Both are
proven by tests that were watched failing with the fix removed - and the first
version of the movement test passed without the fix, so it was rewritten until
it could fail.

That handoff also unblocked `tests/editor_contract.rs`, the acceptance contract
for the same feature, which had been held behind `#[ignore]` waiting
for it. Two steps in it needed correcting and both are the same mistake in
different clothes: it removed inherited indentation with forward-delete, which
was a no-op that happened to leave the right text behind while Enter still
inserted a bare newline. Backspace is what a person would press and what the
implemented behaviour requires. The pty half also asserted only that
`FROM orders AS o` appeared somewhere, which a line still carrying four
inherited spaces satisfies; it now says the clause is top level. The three
contracts are active and pass in the normal focused test run.

**Previous**: consolidation, and the bug it found. Five chords - the
definition panel, dependencies, save, open and write - were documented, palette-
listed and bound to nothing: the features worked and no key reached them. A new
suite compares the keymap document, the bindable action names, the profile
fields and the exit codes against the build in both directions, and it fails when
either side drifts. That is checked by making each side drift on purpose.

**Previous**: consolidation. The password prompt's happy path is now
proven under a real pseudo-terminal against the container - typed, connected,
and the password absent from the transcript afterwards - which was the largest
gap in recent work. Four features had been built without specifications, against
the constitution's own rule; `specs/010-asking-and-keeping/spec.md` records them
and says plainly that it was written after the fact.

**Previous**: writing the rows on screen to a file, and saved queries.
The export from the client says how many rows it will write and what it will not
contain before it writes anything, because what is on screen is not what the
query returned whenever the result was truncated.

**Previous**: saved queries. `Ctrl+K w` and `Ctrl+K o` write and open
ordinary `.sql` files in the directory `config paths` has advertised since the
first release and nothing had ever used. A name is checked before it reaches the
filesystem, and that check is tested as the security boundary it is.

**Previous**: `config init`, a password prompt in plain mode, and named
connections. ADR-0011 proposes where a stored credential would live and is
waiting on the owner: `.pgpass` already exists and is shared with `psql`, so
whether to carry a keyring dependency at all is a decision, not a default.
Plain mode now asks without echoing when the server demands a password, on the
same rule the client follows: a terminal at both ends or no question at all.

**Previous**: named connections. A `[profiles]` table says where a
database is and how it is classified, reached as `@name` or `--profile name`. The
classification is the reason it exists: written down once, the production write
guard applies every time. A profile that tries to hold a password is refused by
name. Specified in `specs/009-connection-profiles/spec.md`.

**Previous**: a password prompt. When the server refuses for want of a
password, the client asks for one and retries; the characters are masked, held
only until the attempt is made, and printed by nothing. That closes half of the
"no password prompting" gap - the full-screen client. Plain mode still relies on
the other password routes.

**Previous**: configurable key bindings. A `[keys]` table in
`config.toml` replaces the built-in binding for an action; an unknown action
name, an unreadable key and two actions on one key are all errors reported before
the terminal is taken. That completes roadmap Feature 007 apart from
hand-verification, which is evidence rather than code.

**Previous**: dependency navigation. `Ctrl+K y` lists what an object is
used by and what it depends on, with the reason for each edge, following the two
edges PostgreSQL records - view rewrite rules and foreign keys - and saying that
a function body's reads are not among them. That completes roadmap Feature 005.

**Previous**: the object tree has a connection of its own, so a long
query cannot delay it. Same resolved target, moved rather than re-derived, with
two deliberate differences the server can see: an `application_name` saying it is
the tree, and a read-only session. If it cannot be opened the tree shares the
session's connection and the header says so.

**Previous**: indexes and extensions in the object tree, and object
definitions. `Ctrl+K d` on an object in the tree
shows what it is, coloured by the same lexer that colours the editor. Views,
indexes and functions come from PostgreSQL's own renderers; a table is assembled
from its columns, constraints and indexes and is labelled as a description rather
than a script. Specified in `specs/007-object-definitions/spec.md`.

**Previous**: a filter over the result rows, on the same key that filters
the object tree. It searches retained rows, which is all there is to search, and
the count line says so: `matching 3 of 10000 retained rows, of 200000 returned`.
Row numbers stay the rows' own, and the inspector and expanded view follow the
selection to the real row. That leaves copying a value out as the only unbuilt
part of Feature 004, and it is waiting on the clipboard decision.

**Previous**: the statement history. Interactive sessions record what ran,
`Ctrl+K s` searches it and puts a statement back in the editor, and every control
over it is explicit: a credential-bearing statement is never written, recording
pauses for a run (`--no-history`) or a session (`Ctrl+K v`), configuration can
switch it off entirely, and `ignatius history list` and `clear` show and remove
what is kept. Scripted `query` runs are not recorded. Specified in
`specs/006-statement-history/spec.md`.

**Previous**: syntax colouring, and a real editor for the SQL buffer.
Keywords, literals, numbers, comments, quoted identifiers and placeholders are
coloured from the statement lexer's own rules rather than a second set, and a bar
in the gutter marks the statement `Ctrl+T` would run. Vertical movement with a
remembered column, line and buffer ends, word movement and deletion, movement by
a screenful, and undo and redo a word at a time including over loaded text. The
window follows the cursor rather than being stored, so there is one source of
truth for where the cursor is. Specified in `specs/005-sql-editing/spec.md`.
Syntax highlighting and query history are the rest of roadmap Feature 003.

**Previous**: reading a result. `Ctrl+K x` lays one row down the screen,
one column per line; Enter on a cell opens it in full, wrapped, scrollable, with
what the value is stated in words. Specified in
`specs/004-result-inspection/spec.md`. That is two of the four items Feature 004
had left. Result filtering and copying a value out remain; copying waits on a
decision about the clipboard route, not on time, because it moves data out of
this process.

**Previous**: a plain, line-oriented client behind `--plain`. No
alternate screen, no raw mode, no cursor addressing: it works in `TERM=dumb`,
stays in the scrollback, and can be driven by a pipe. It is the accessibility
item that had been unchecked in the Feature 001 quality checklist since it was
written.

**Previous**: transaction state, read from the server rather than inferred.

**Previous**: 006, production-aware safety. A production-classified
connection holds back writes until they are confirmed, and `--read-only` asks
the server to enforce it.

**Previous**: transport hardening. `verify-ca` and client certificates
are implemented natively and tested against a TLS server, which closes the
largest honesty gap the project had: the headline differentiator had never been
exercised against a server that speaks TLS.

**Previous**: 004, result export. Streaming export is implemented and
verified with a 200,000-row result in 13 MB of resident memory.

**Previous**: 003, credential routes. Password files and service files
are implemented and verified against a real server.

**Previous**: 002, object navigation. Implemented and verified on macOS
and in CI. Feature 001 is complete apart from the hand-verification gaps below.

The owner asked for navigation ahead of the libpq migration in ADR-0009. The
reorder is safe because this feature touches no credential route: it reads the
catalogue over an existing session.

**Product name**: Ignatius, confirmed by the owner on 2026-08-15. The
availability check is recorded in `docs/product/landscape.md`. A trademark search
and a domain remain outstanding before publishing; neither blocks development.

## Previous green verification

Run on 2026-08-16 at committed HEAD `20bb3c3`, macOS 26.6.1 on Apple silicon,
rustc 1.97.1 (Homebrew), against `postgres:18.4-alpine` both plain and with TLS,
with `cargo xtask db up` running. 692 tests, and **one skip**: the Unix-socket
integration check, which needs `IGNATIUS_TEST_PG_SOCKET_URI` and a server
reachable over a socket, which the container does not publish. Everything else
ran. The count of skips is stated rather than the absence of failures, because
an earlier run in this same session reported these numbers with the database
down and the PostgreSQL suites had skipped rather than passed.

| Gate | Result |
| --- | --- |
| Formatting and clippy, `-D warnings` | Pass |
| Library tests | 513 passed |
| CLI contract tests | 38 passed |
| PostgreSQL integration tests | 38 passed, plain and TLS |
| Editor acceptance, reducer and pty | 3 passed |
| Password prompt, in a pty | 2 passed |
| Terminal restoration, in a pty | 3 passed |
| Documentation against the build | 6 passed |
| Cloud identity, against the TLS container | 4 passed |
| Release archive, native, core, notes and schema contracts | 3, 1, 71, 7 and 1 passed |
| CI, all jobs | Green on macOS, Windows and Linux |

Live evidence recorded in `docs/operations/verification.md`.

Separately, and not the same class of evidence: a statically linked x86-64
Linux binary built from `4bec4e3` was run on a bare Alpine container with
nothing installed, connected to PostgreSQL 18.4, and returned rows. From that
same artefact, three refusals and one success that matter:

- it refused a plain connection under `sslmode=verify-full` rather than
  downgrading;
- it opened a TLS session with a credential supplied by a provider program;
- it refused `sslmode=disable` for that provider without asking for the
  credential at all.

Those are the claims this feature rests on, made by something distributable
rather than by a test binary. A Windows binary exists from CI run
`31962001053` at the same revision and has done nothing but start and report
its own identity. No human has used either interactively yet.

Both are in `~/Downloads/ignatius-handoff-2026-08-16/` on the development
machine with their digests and a README, for hand-verification on 2026-08-17.

## What is proven, and by what

| Claim | Evidence |
| --- | --- |
| A query runs and renders | Integration tests, plus a pty capture of the client |
| A long statement is cancelled | Server confirms SQLSTATE 57014, in under a second |
| Results stay bounded | 5000 rows capped at 10 with the true count kept |
| An export stays bounded | 200,000 rows exported in 13 MB resident memory |
| An interrupted export keeps its rows | Subprocess test: exit 9, `.partial` file, count reported |
| verify-full checks the name | Refuses a certificate that does not cover the address used |
| verify-ca does not | Accepts that same certificate, against the same server |
| A client certificate authenticates | Connects as `cert_user` with no password at all |
| TLS is never silently dropped | A server refusing TLS exits 6, not 4 |
| Hostile values cannot drive the terminal | Escapes rendered as text, in values and object names |
| Hostile object names cannot alter SQL | A table named to break interpolation is listed and queried |
| Passwords never leak | Subprocess tests over failing connections |
| A failed transaction is reported | Read from the server, with ROLLBACK named as the way out |
| Plain mode emits nothing screen-reader-hostile | Subprocess test under `TERM=dumb`: no escape sequences at all |
| Plain mode still guards production | Subprocess test: a write to a production target is confirmed in words |
| Every action has a way in | A test over the list of actions rather than the list of keys |
| The documentation matches the build | A suite comparing keys, actions, profile fields and exit codes both ways |
| A typed password opens a session and is not echoed | pty test against the container: typed, connected, absent from the transcript |
| An export from the client says what it leaves out | Reducer test over a truncated and filtered result |
| A saved query's name can never escape its directory | Unit tests over separators, `..`, drive letters and control characters |
| A pipe is never asked for a password | Subprocess test with stdin closed: it exits 5 rather than waiting |
| A profile classified as production guards it | Subprocess test: the write is refused with no flag typed |
| A profile cannot hold a password | Subprocess test: refused by name, and the value is not echoed |
| A key binding that would do nothing is refused | Subprocess test: three broken files, each exiting 3 with what to fix |
| Dependencies are read in both directions | Integration test over a view and the table it reads |
| The tree's connection is separate and read-only | Integration test: two backend pids, and a write refused with SQLSTATE 25006 |
| An object's definition is what the server renders | Integration tests over a view, a function and a table |
| A hostile object name is safe to describe | Integration test: the definition is read, `orders` still exists |
| A credential never reaches the history file | Subprocess test: the statement runs, the file does not hold it |
| A paused session records nothing and says so | Subprocess test over a real session |
| The history file is the owner's alone | Subprocess test asserting 0600 after writing and after trimming |
| Colouring never alters the buffer | Property test rebuilding the text from its tokens |
| A buffer of any length can be navigated | Layout test: the window follows the cursor and the line numbers stay right |
| A deleted word comes back | Reducer test through the real key actions |
| A value is never abbreviated without recourse | The inspector renders it whole, wrapped, with its position stated |
| NULL, empty and the text NULL are distinguishable | Layout test asserting the words for each |
| Every documented exit code | Produced by a real invocation |

## Known gaps

These are real and none of them is hidden anywhere else:

1. **Windows and Linux are CI-verified, not hand-verified.** CI builds them and
   runs the unit, layout and CLI contract tests plus a startup smoke test on
   both. Nobody has yet opened the full-screen client on either platform and
   used it. Warp's own renderer and a live terminal resize are likewise
   unverified anywhere.
2. **Hosted database integration runs on Linux.** PostgreSQL 14-18 and the
   PostgreSQL 18 socket passed at remote main `52872ac`, rechecked on
   2026-09-04. The macOS and Windows CI jobs do not connect to a server.
   Newer local features have recorded macOS PostgreSQL 18.4 evidence and
   require a fresh candidate-source hosted matrix and native platform checks.
3. Every documented exit code now has a real producer with subprocess-level
   evidence, including 9 from an interrupted export.
4. **GSSAPI, Kerberos and Windows SSPI are unsupported**, and stay that way.
   ADR-0012 closed the libpq migration: the enterprise requirement that actually
   exists is Entra ID, which is a token over TLS and needs no driver capability
   this adapter lacks. If a real Kerberos requirement appears the decision
   reopens on the same terms.
5. **No OS credential store, by decision.** ADR-0011 is rejected. The routes are
   a password file, the environment, the connection string and the prompt, and
   `.pgpass` is shared with `psql`.
5a. **Live cloud authentication.** A configured provider exercised the
   token-over-TLS mechanism with disposable PostgreSQL. Live `entra`,
   `aws` and `gcp` acceptance requires controlled vendor accounts and
   databases. [Provider support](../../support/compatibility.md#cloud-identity-providers)
5b. **Windows CLI launch.** The account-free probes verified the Azure CLI
   x64 MSI fallback and the direct AWS CLI v2 MSI launch on hosted Windows
   Server 2025 x64. The stock GCP launch reported a missing program with the
   verified archive. Its bundled interpreter passed the shell-free version
   check. An automatic GCP route needs trusted discovery and a supportable
   startup contract.
   [Azure launch](2026-11.md#wave-78---launch-the-built-in-entra-provider-through-the-windows-msi---25-november-2026)
   [AWS launch](2026-11.md#wave-81---verify-the-installed-windows-aws-cli-launch---25-november-2026)
   [Google Cloud CLI launch](2026-11.md#wave-83---verify-google-cloud-cli-archive-launch-on-windows-x64---26-november-2026)
   [Bundled interpreter](2026-11.md#wave-84---check-the-bundled-google-cloud-cli-interpreter-directly---26-november-2026)
6. **No screen reader has been used with this.** `--plain` is built and proven
   to emit no escape sequences under `TERM=dumb`, which is the mechanical part.
   Whether it is pleasant with VoiceOver or NVDA is unknown, because neither has
   been driven by hand.
7. **Terminal restoration is proven automatically on Unix**, by tests that run
   owned real PTYs. Published `7d167a9` now has three actual Windows ConPTY control
   passes and partial Guard raw/mouse/buffer evidence. Its hidden-cursor
   capability check fails; calibration and full T055a acceptance remain open.
   Warp's own renderer and a live terminal resize have not been exercised by
   hand; the PTY runs use a forced size.
8. **The secret scan was previously scanning nothing.** It walks the commit
   range of a push, which the default shallow checkout could not resolve, so it
   reported no leaks after scanning zero bytes. Fixed on 2026-08-15 by fetching
   full history for that job. Every earlier green run of that gate should be read
   as "did not run".
9. **Main is protected by an active ruleset as of 2026-10-25.** The older
   2026-09-04 `protected: false` snapshot is superseded. Current required PRs,
   13 CI contexts and resolved threads are enforced without bypass actors;
   approvals are zero and strict up-to-date/code-owner approval are off. The
   three CodeQL contexts are absent despite the documented blocking gate.
   W13 has prepared the exact owner decision; no remote setting was changed.
10. **`rust-toolchain.toml` is inert on the development machine**, which uses a
   Homebrew rustc rather than rustup. This is an environment limitation, not a
   defect.
11. **Feature 005 editor is closed.** Enter routes to
    `Editor::insert_newline()` and every movement ends the undo coalescing run,
    both proven by tests confirmed to fail without the fix. The acceptance
    scenario in `tests/editor_contract.rs` is active: an eight-line statement is
    typed, corrected, navigated and run through the reducer, and the same
    journey runs through a real pty at 100 by 30. All three tests pass, along
    with the two focused keymap contracts.

## Decisions taken

- **Name**: Ignatius, confirmed 2026-08-15.
- **Driver**: `tokio-postgres` stays. ADR-0012 supersedes ADR-0009 on
  2026-08-16 and closes Feature 001a unimplemented: the enterprise requirement
  is Entra ID, which is a token presented as a password over TLS. The `unsafe`
  exception ADR-0009 granted is withdrawn, ADR-0010 is moot, and the binary
  stays self-contained.
- **Credential store**: rejected, ADR-0011, 2026-08-16.
- **Copying a value out**: OSC 52, off unless configuration turns it on, no new
  dependency. ADR-0013, 2026-08-16. Decided on the environment it will be used
  in: a Linux clipboard crate needs a display that WSL does not have, and
  Windows Terminal implements the write half of OSC 52 and deliberately not the
  read half.
- **Repository**: public at `tkomane/ignatius` since 2026-09-11, an owner
  decision taken to restore CI after the private Actions quota was exhausted.
  Route options remain in `docs/operations/release.md`; distribution beyond
  source is still deferred.

## Decisions still pending

1. **Trademark search and a domain**, before publishing only. Neither blocks
   development.
2. **Release trust choices in ADR-0008:** inventory/SBOM, signing identity and
   custody, provenance verification and retention. W11 prepares a concrete
   decision package before seeking the owner's choice.
3. **Public distribution/support and repository-governance actions:** W13
   prepares the routes and changes; W14 obtains authority for the exact
   candidate and external operation. Historical non-publishing authority is
   not a public release decision.

The credential-store, driver and initial clipboard decisions are closed.
Controlled provider accounts and native/assistive-technology access are
evidence dependencies, not reasons to reopen those decisions.

## Next actions, in order

1. **W08/W09:** complete installed Warp, Windows 11 Terminal, Linux desktop
   and applicable WSL journeys with a human operator. Capture VoiceOver and
   NVDA plain-mode evidence and measure first-use and daily-use journeys.
   Windows Guard restoration (W07-064 and 001 T055a) already has the 24-case
   native automated evidence. Foundation T051/T052 and Plain Mode T032/T033
   remain open for their respective hand-use scopes.
2. **W06:** obtain controlled Entra, AWS and GCP accounts and database access
   for the live authentication rows. Record each provider and platform separately.
3. **W05/W10:** use the merged `98327c5` PostgreSQL matrix as the current
   automated baseline. Repeat affected paths after Session or protocol changes.
   Reuse the W10-008 allocation boundary when specifying a wire limit for an
   observed problem. Any such change must account for PostgreSQL outcomes and
   streaming export compatibility.
4. **W11/W13, then W12/W14:** review release identity, trust, canonical evidence
   retention and distribution decisions before selecting and verifying the exact
   candidate. Feature 008 T033/T035 remain open. Signing, tagging and public
   release require explicit owner authority.
