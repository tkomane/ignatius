# Agent delivery plan

**Planned 2026-09-04.** This is the assignment catalogue for the
[roadmap](roadmap.md). Read the [baseline](planning-baseline.md),
[architecture](../architecture/containers-and-components.md) and
[agent playbook](../operations/agent-playbook.md) first. Outcome IDs and journeys
refer to [product acceptance](acceptance.md).

Work-package IDs (`W01`-`W16`) are coordination identifiers, not feature
numbers. They group existing work and identify new specification work. Existing
`specs/<full-slug>/tasks.md` files remain authoritative for implementation
completion. New behaviour requires its own spec, plan and tasks before code.
The coordinator records package progress in `docs/status/entries/` and keeps the next
actions in `docs/status.md` true.
Nothing below is already complete merely because it is planned.

## Scheduling and ownership

| Package | Priority | Accountable role | Prerequisites | Exit enables |
| --- | --- | --- | --- | --- |
| W01 Reconcile and integrate the current feature chain | P0 | Integration lead | Current worktree and owner of existing edits identified | A reproducible baseline for all acceptance work |
| W02 Preserve session and result identity across features | P0 | Runtime engineer | W01 baseline | O1/O3/O4 correctness |
| W03 Verify query, parameter and reviewed-write semantics | P0 | PostgreSQL engineer | W01 baseline; coordinate W02 shared files | O1/O3/O5 correctness |
| W04 Prove runtime privacy across every route | P0 | Security reviewer | W01 baseline; repeat after W02/W03/W06 changes | O1/O5 privacy; candidate privacy scenarios |
| W05 Refresh database and protocol evidence | P0 | PostgreSQL verifier | Stable W02/W03 changes | Candidate-source PostgreSQL evidence |
| W06 Make cloud authentication verifiable on each platform | P0 | Auth/platform engineer | W01; explicit controlled account access for live checks | Per-provider support facts |
| W07 Automate terminal restoration on all primary targets | P0 | Terminal engineer | W01; Windows-native host for ConPTY | Foundation T055a and lifecycle evidence |
| W08 Verify terminals, accessibility and core journeys by hand | P0 | Accessibility/terminal verifier | Stable relevant W02-W07 behaviour | Platform and plain-mode acceptance |
| W09 Prove the daily experience and remove observed friction | P1 | Product/UX engineer | W01 pilot baseline; final pass after W08 | Measured O2/O3 experience |
| W10 Bound resources and prove local-state recovery | P1 | Reliability engineer | W01 baseline; stable code before final measurement | Performance and recovery evidence |
| W11 Resolve the release trust mechanism | P0 before release | Release engineer, owner decides trust choices | ADR-0008 and Feature 008 contracts | Approved mechanism implemented with dry validation |
| W12 Assemble and verify the exact release candidate | P0 before release | Release engineer | W02-W11 accepted, W13 support prerequisites | Feature 008 T033 evidence |
| W13 Prepare support, naming and repository governance | P0 before public distribution | Maintainer | Current repository and intended distribution audience | Reviewable operational release decision |
| W14 Obtain the release decision and execute the authorized scope | Owner gate | Maintainer/release owner | W12 and W13 | Feature 008 T035 and any separately authorized distribution |
| W15 Maintain the supported release | After distribution | Maintainer | W14 for published-version work | Repeatable patch/recovery/support process |
| W16 Expand only where observed jobs justify it | Later | Product owner with feature engineer | W09 evidence and stable release baseline | Next specified vertical slice |

P0 denotes a correctness or release dependency, not permission to preempt a
different agent's files. W11 and W13 preparation can begin while W01 runs.
After W01, W06 and W07 can use isolated platform scopes while the integration
lead sequences W02/W03. W04 is independently reviewed, but its final evidence
must follow the last relevant implementation change. W08-W10 can gather early
feedback; their acceptance run must identify the final candidate they cover.

There is no calendar promise without assigned people, available platforms and
provider accounts. Estimate each scoped feature after the first failing
reproduction or baseline measurement. The critical path is integration ->
correctness/platform/experience evidence -> candidate trust -> owner decision.
An unavailable account blocks its provider row, not unrelated local work.

## W01 - Reconcile and integrate the current feature chain

**Result:** one reproducible development baseline that contains the intended
experience and has an honest evidence record. Owns integration and status;
does not authorize discarding pre-existing work or publishing it.

1. Recheck branch, HEAD, remote main, modified/untracked paths and active
   `.specify/feature.json`. Preserve existing edits. Identify the owner of
   shared implementation files before any consolidation.
2. Recheck `024-retained-result-refresh/tasks.md` T001-T021 and the recorded
   2026-09-04 completion evidence. They completed during the planning pass;
   do not restart the implementation. Carry forward only evidence matching
   the source under review and retain terminal/socket gaps. Re-run affected
   focused checks when integration changes the covered behaviour.
3. Review the combined dependency chain: 012 -> 013, 012/004 -> 014,
   014/015 -> 018/021, 005/013 -> 019, 009/011/017 -> 020,
   005/006 -> 022, 014/022 -> 023, and retained source/022/023 -> 024.
   These are integration relationships, not claims that all files can be split
   into independent commits without inspection.
4. Prepare reviewable, coherent commits or patches by behaviour, preserving
   every side of a shared-file change. Reconcile feature headers, checkboxes,
   changelog, compatibility and key/documentation contracts. Do not reset the
   worktree to make a branch look tidy.
5. Record `cargo --locked xtask verify` against the integrated source and
   skips separately. Reuse the recorded run only if its implementation inputs
   remain unchanged; otherwise run it with disposable PostgreSQL. Obtain fresh
   candidate-source hosted evidence only when
   push/workflow authority exists. Historical main CI does not close this step.

**Handoff:** exact source/worktree identity, scoped diff, feature task links,
focused/full/live results, remaining gates and next work package. **Exit:**
the inherited implementation status is reconciled; all included behaviours have
traceability; the next engineer can reproduce the same baseline. Hosted
integration remains explicitly pending if publication of source is not authorized.

## W02 - Preserve session and result identity across features

**Outcomes:** O1, O3, O4. **Primary files:** `src/app/model.rs`,
`src/app/message.rs`, `src/app/update.rs`, `src/cli/interactive.rs`, and the pure
grid/completion/plan modules. The integration lead serializes these shared files.

Use Features 012, 014, 016, 020, 023 and 024 as the requirements. Build a
cross-feature transition matrix for: query in flight; cancellation requested;
connection loss; quiet connection switch; old metadata/plan completions;
sorted/filtered rows; pending copy/update/parameter prompts; refresh followed
by a new editor buffer. Reproduce failures through messages and effects, then
through the runtime boundary where scheduling is material.

Assert source job, row and column identity rather than current view position.
An old connection generation must not restore old facts. A pending confirmation
must be invalidated when its source changes. Local sort, filter, inspection,
formatting, palette discovery and plan navigation must not execute SQL.
Refresh is one explicit new request; it neither changes the displayed source
to the edited buffer nor reuses prior parameter answers.

**Exit:** meaningful interleaving tests and applicable runtime evidence cover
the matrix, all affected existing contracts pass, and each discovered behaviour
change has a scoped spec/task update. Do not rewrite the state architecture
solely to make its types more uniform.

## W03 - Verify query, parameter and reviewed-write semantics

**Outcomes:** O1, O3, O5. **Primary files:** `src/query/parameters.rs`,
`src/query/update.rs`, `src/query/statements.rs`, `src/postgres/session.rs`,
`src/postgres/metadata.rs`, CLI/plain adapters and PostgreSQL contracts.

Follow Features 001, 016, 022-024. Prove protected SQL regions, quoting,
repeated names, empty values, NUL refusal, error-position mapping after binding,
transaction state and no secret values in history. The current binding route
is escaped text at the simple-query boundary; do not describe it as extended-
protocol prepared statements.

For generated UPDATE, prove live relation and ordered primary-key metadata,
privilege and production/read-only refusals, exact reviewed statement, one
execution, and an accurate zero/one/multiple-row outcome. Exercise row changes
or deletion between review and send, composite/quoted keys, views, joins,
ambiguous projection and stale selection. Document the accepted concurrency
semantics: review does not lock a row or prove the old value is unchanged.
If optimistic conflict detection is required, specify it as new behaviour
before adding predicates or changing transactions.

For EXPLAIN, ANALYZE and refresh, prove the effect boundary and state why
classification is advisory: a read-looking function may have side effects.
Verify the `standard_conforming_strings` assumption and its existing refusal
or compatibility boundary; never silently bind under incompatible semantics.
No auto-rollback, write retry or implicit SELECT replay may be introduced.

**Exit:** focused adversarial tests plus live synthetic PostgreSQL evidence
for changed semantics, with the locked verifier and compatibility documentation
updated. A schema/key/privilege test alone does not prove review-to-execution
identity or concurrent-update behaviour.

## W04 - Prove runtime privacy across every route

**Outcomes:** O1, O5. **Primary files:** existing redaction/logging, history,
prompt and diagnostic modules; focused subprocess tests; security docs.

Audit raw secrets and SQL through success, failure, cancel, timeout and panic
paths, including provider stdout/stderr, parameter expansion, generated UPDATE
review, refresh and clipboard confirmation. Use unique synthetic sentinels and
isolated files. Inspect emitted stderr, debug formatting, configured logs,
history and support identity output; distinguish intentional query/result output
and the explicit review surface from prohibited disclosure.

Keep one redaction implementation. Verify dependency logging remains excluded
even at supported debug levels; full SQL leaked through a historical hosted
artifact, so local unit tests alone cannot close the release privacy gate.
Prove provider values are absent from child arguments/environment, and that
plain prompts do not echo values. Treat best-effort zeroing as best effort.

**Exit:** source audit findings resolved or explicitly blocking, focused
privacy tests and safe local runtime evidence recorded. W12 must repeat the
privacy scenarios against each exact packaged candidate, replacing the failed
historical artifact's evidence rather than relabelling it.

## W05 - Refresh database and protocol evidence

**Outcomes:** O1, O4, O5. **Primary files:** PostgreSQL tests, disposable fixture
configuration, CI and compatibility evidence. Coordinate workflow changes with W12.

Run the current source against the repository's PostgreSQL 14-18 matrix with
plain and TLS fixtures, plus the real Linux socket fixture. Cover type/NULL
rendering, hostile identifiers, multistatement errors, SQLSTATE, notices,
cancellation, failed transactions, read-only enforcement, TLS identity failures,
completion catalogue permissions and the object session's read-only fallback.
Include the new parameter/update/refresh contracts where applicable.

Record actual server versions and fixture identities. Keep native macOS and
Windows database runtime evidence distinct from Linux CI; W08 supplies those
target journeys. A harness returning early because a URI is absent is a skip.
Follow the supported window in compatibility; upstream-window changes are
reviewed policy changes, not automatic removal of old coverage.

**Exit:** candidate-source matrix jobs and real socket query evidence, with
every missing combination named. The success of `52872ac` is the starting
baseline, not the acceptance result for later code.

## W06 - Make cloud authentication verifiable on each platform

**Outcomes:** O1, O5. **Primary files:** `src/connection/cloud.rs`, platform
adapter, cloud identity tests, Feature 011/017 specs and compatibility rows.

First reproduce Windows-native launch behaviour for installed Azure, Google
Cloud and AWS tools. `az`/`gcloud` script-launcher concerns are recorded
suspicions, not established defects. Add synthetic portable subprocess
coverage for discovery, timeout, non-zero exit, malformed output and redaction.
Verify current vendor CLI contracts from official documentation before choosing
a repair. Do not silently add a general shell or interpolate credentials into
commands to make one platform pass. A shell-boundary exception needs an
explicit spec/threat-model decision; the closed libpq migration is irrelevant.

Then, with explicitly authorized controlled accounts and databases, run Entra,
AWS and GCP separately. Capture safe tool/version, OS, provider, server version,
observed TLS, authenticated role, read query outcome and remedy facts. Confirm
unencrypted targets refuse before acquisition, failed providers do not fall
back to password prompts, and the trust view does not acquire/refresh tokens.
Do not create cloud resources, grants, charges or production changes under a
read-only verification assignment. An absent account stays a dated evidence gap.

**Exit:** documented native launch policy, automated subprocess evidence and
one truthful support row per provider/platform tested. A synthetic TLS token
proves the mechanism, never a vendor integration by itself.

## W07 - Automate terminal restoration on all primary targets

**Outcomes:** O4, O6. **Primary files:** `tests/terminal_restore.rs`,
`tests/support/windows_conpty/`, `src/ui/terminal.rs` and the platform workflows.
Owns 001 T055a and related REL-001 evidence.

Add a Windows-native ConPTY acceptance harness with a narrowly scoped test
boundary. Exercise normal quit, startup failure after acquisition, cancellation,
supported signal/control-event handling and panic restoration where supported.
Extend Unix process evidence for uncovered exit paths using the same assertions:
cursor restored, raw/input modes restored, paste/mouse modes undone and alternate
screen left in the correct order. Preserve crate-wide unsafe denial; a test
helper is not permission to introduce production FFI.

**Exit:** executable target-specific tests, failure output that identifies the
missing restoration step, and live native Windows plus Unix process results.
W08 still verifies real terminal renderers and human shell usability. A Windows
compile or startup-refusal test does not satisfy T055a.

Progress on 25 October 2026: `7d167a9` ran four owned native ConPTY children on
the hosted Windows runner. No-guard, known-unrestored and acknowledged hung-child
controls passed; actual Guard raw/mouse and buffer observations are partial
evidence. The hidden-cursor capability failed. W07-064's adopted contract now
pins one persistent-actor cursor calibration before further matrix admission.
Published `65cf237` completes that separate diagnostic: native setters/main VT
are observable, alternate VT is not tracked by the retained sensor. The original
capability remains failed, with all five owned trees cleaned up. A different
faithful observation seam is required before matrix admission; no product defect
or installed-source cause is established. Feature025 T055's independently
reproduced Results selection defect proceeds on a sibling branch before custom
themes, without changing this Windows gate.
On 26 October 2026 the experiment moved to the explicitly dispatched
`windows-conpty-diagnostic.yml` workflow with its native assertions and evidence
allowlist. Matrix admission was still open at that point. Routine CI continued
the product suites on all three platforms.

On 20 November 2026 the calibrated Windows Terminal renderer and native
bracketed-paste query verified console modes, cursor, paste state and the main
screen for all 24 actual Guard cases on Windows Server 2025 x64. This completed
W07-064 and 001 T055a for the automated Windows restoration scope. The archived
client also ran a read-only query in native Windows Terminal with PowerShell
7.6.10 on Windows 11 ARM64 and returned to the same PowerShell prompt.
Windows 11 hand use remains open under 001 T051 and W08.
[Guard matrix](../operations/verification.md#native-windows-bracketed-paste-restoration---20-november-2026)
[Windows 11 workbench](../operations/verification.md#windows-11-powershell-workbench---20-november-2026)

## W08 - Verify terminals, accessibility and core journeys by hand

**Outcomes:** O1-O6. **Primary artifacts:** terminal compatibility, keymap,
plain-mode evidence, product journey records and related feature task lists.

Execute the applicable [acceptance journeys](acceptance.md) in macOS/Warp,
Windows 11/Windows Terminal with PowerShell, Linux, and WSL in Windows Terminal.
Native Windows and WSL are separate rows. Record versions, build identity and
server version. Include a real database query and verified TLS on the primary
native targets, not only opening the screen.

Cover 100x30, 80x24, 60x20 and 30x6 meaning, live resize, dark/light/high-contrast,
ASCII/no-colour, reduced motion, configurable keys, keyboard-only operation and
mouse-disabled operation. Check whether advertised modified keys reach the
program and that the palette/chord alternatives remain discoverable.

Use VoiceOver and NVDA with `--plain` for connect/query/error/cancel/export and
recovery. Verify focus/order/wording with a person, not only a byte scan. Test
opt-in OSC 52 with a synthetic cell on terminal, WSL, SSH and a representative
multiplexer path; record actual acceptance or refusal without clipboard reads.

**Exit:** scenario-level observations and resolved blockers, with 001
T051/T052 and plain-mode T032-T034 updated only where their exact scope is met.
Shared scenario evidence may support several features, but each affected
feature must link to it. Missing access leaves that row open.

## W09 - Prove the daily experience and remove observed friction

**Outcomes:** O2, O3. **Primary artifacts:** acceptance observations, journeys,
discovery/keymap/interaction specs; UI code only through a specified fix.

Run the first-use and daily-use protocol in `acceptance.md`. Prioritize wrong
safety beliefs, blocked tasks, lost edits, unfindable actions and unnecessary
repetition before decorative polish. Trace each observation to a journey and
feature. Propose the smallest complete vertical slice that removes the cause,
including empty/refusal/error and accessible states.

Compare a changed interaction on the same fixture and terminal with its
baseline; retain useful branding, visual meaning and calm feedback. New motion
must respect reduced-motion and plain/ASCII modes. Do not add onboarding state,
telemetry or extra confirmations without a specified user benefit.

**Exit:** measured acceptance targets met or explicitly failed, daily-use
abandonment reasons addressed, and repeat evidence for changed journeys. Record
the actual sample size; an agent's opinion is not user research.

## W10 - Bound resources and prove local-state recovery

**Outcomes:** O3-O5. **Primary files:** result/export/format/plan code,
configuration/history/query stores and targeted reliability tests.

Baseline the measurement scenarios in `acceptance.md`. Inspect the largest
single value, notice, metadata snapshot and provider output as well as row
counts; one capped collection does not prove bounded process memory. Specify
any missing byte/time bounds, refusal wording and cancel/recovery path before
implementation. Profile measured bottlenecks before choosing dependencies or
moving code between modules.

Exercise invalid configuration/schema versions, unknown settings, interrupted
atomic writes, full/unwritable destinations, filename collisions, path traversal,
symlink boundaries, history trimming/clear and saved-query recovery. Confirm
an export's visible scope, partial status and counts after interruption.
Measure cancellation and responsiveness while metadata/query/export work runs.

**Exit:** reproducible measurements, documented resource limits and residual
risks, implemented scoped fixes where needed, and targeted failure/recovery
evidence. Never use destructive cleanup of the user's files as a test fixture.

## W11 - Resolve the release trust mechanism

**Outcome:** O6. **Primary artifacts:** ADR-0008, Feature 008 plan/tasks,
`release-evidence/` contracts, release workflow design.

Prepare the decision package before asking the owner: inventory format and
generator with lockfile/input binding; signing mechanism and verification
identity; custody, expiry, rotation/revocation and outage behaviour; provenance
format, builder identity and independent verifier; retention location and
privacy allowlist. Compare viable choices using current primary documentation,
required permissions, operational burden and costs if any. Do not invent a
provider choice or treat checksums as signatures.

Separate non-publishing build/readiness permissions from any future signing or
distribution job. Define the minimum rights and review exact workflow changes
before requesting credentials or owner authority. Keep the current read-only
workflow contract until an explicit decision changes it.

**Exit:** concrete owner-reviewed trust decision recorded in ADR-0008 and a
scoped implementation/task plan, followed by implementation of the approved
inventory generator, trust adapters and independent verification commands.
Test missing/expired/mismatched evidence and provider outages with dry fixtures;
keep live credentials outside source/configuration and keep live actions gated.
Unconfigured choices continue to block readiness. Research and dry validation
can proceed without acquiring keys or enabling a live release route. Exact
candidate signatures and provenance are collected under W12's authority.

## W12 - Assemble and verify the exact release candidate

**Outcome:** O6. **Authority:** Feature 008 T033; release operations guide,
schemas and the existing `xtask release` command surface.

Freeze an approved source revision and product version from their authorities.
Follow the canonical release quickstart for target builds, repeat-byte
comparison, manifest/checksum verification, inventory and independently verified
signature/provenance binding. Materialise only allowlisted evidence under the
canonical path; reject mixed attempts, stale targets, missing files and invalid
or expired trust evidence. Tagging/signing/hosted dispatch require their own
existing owner authority; preparing the inputs does not supply it.

Run J8 and the W04 privacy probes on each exact archive for macOS Apple silicon,
Windows x86_64 and Linux x86_64 GNU targets declared by the release workflow.
Do not label an older musl handoff binary as the current GNU candidate. Record
install, identity, real query/TLS, invalid config, preservation and rollback
facts per target. Bind W05/W08-W10 evidence to that source, rerunning affected
scenarios after changes. Keep historical failed artifacts and newer corrective
evidence distinguishable.

**Exit:** `cargo --locked xtask release validate <record-path>` validates the
record contract and independent checks prove its technical evidence. Run
`cargo --locked xtask release check <record-path>` separately: it enforces
readiness, including the controlled owner-authorization reference. An outstanding
owner gate remains an explicit blocker for W14, and T033 remains open until
its complete scope is met. A deliberately blocked rehearsal proves enforcement,
not readiness. Do not require an already-authorized release before presenting
the concrete candidate for the final owner decision.

## W13 - Prepare support, naming and repository governance

**Outcome:** O6. **Primary artifacts:** `SECURITY.md`, contribution/support and
release documentation, landscape naming record, repository governance proposal.

Prepare a private vulnerability-reporting route, a privacy-safe bug template
using the existing identity/doctor fields, triage severity and escalation
ownership, and supported platform/server claims. Make install, uninstall,
rollback, history removal and configuration repair discoverable. Reconcile
README, changelog and release catalogue with the included features.

Before public distribution, obtain the outstanding naming/trademark and domain
decision using appropriately qualified review; this plan neither clears a
trademark nor purchases a domain. Read current repository rules and propose
enforceable review/check protection for the owner's chosen hosting plan. Local
hooks are useful, but cannot be described as server enforcement. No paid plan,
repository visibility change, report transmission or new public contact is
authorized by this preparation assignment.

**Exit:** concrete, tested local documentation and a reviewable list of the
external configuration/owner actions still needed. Enable and verify those
external routes only under explicit authority before claiming they exist.

## W14 - Obtain the release decision and execute the authorized scope

**Outcome:** O6. **Authority:** Feature 008 T035 and explicit owner decision.

Present the exact candidate identity, included capabilities, evidence matrix,
remaining limitations, trust-verification commands, install/rollback routes and
proposed distribution destination. Record whether the owner accepts, defers or
rejects that concrete candidate. Do not substitute permission to push source,
run CI or prepare a package for permission to tag, sign or publish it.

If authorized, record the controlled authorization reference and rerun the
readiness check. Resolve all remaining blockers and close T033 only with its
complete evidence before distribution. Execute only the authorized scope,
independently download/read back the
published bytes and metadata, verify signatures/provenance/digests and smoke
the supported installation routes. Update the catalogue, changelog, support
matrix and status from those facts. If rejected or blocked, retain the candidate
and the unresolved gate; no release claim or checkbox is earned by waiting.

**Exit:** a recorded release decision and, only if authorized and successful,
verified distribution. The package version remains governed by `Cargo.toml`;
roadmap milestones do not assign or automatically advance version numbers.

## W15 - Maintain the supported release

**Outcome:** sustained O1-O6. Reuse CI dependency, licence, secret and server
matrix controls. Review scheduled results, supported PostgreSQL versions,
toolchain compatibility and credential-provider CLI changes. Triage security or
data-loss reports before new features; preserve exact affected build identity.

For every patch, reproduce the defect, specify the changed contract, keep the
fix narrow, run the affected/full gates and repeat the relevant packaged-runtime
evidence. Practise rollback and trust-key revocation with synthetic or dry
evidence before an incident. Publish only through W14's explicit release route.

**Exit for each maintenance cycle:** source/evidence/support state agrees,
reported failures have a disposition, and the next cycle has an assigned
maintainer. No silent updater or telemetry is added.

## W16 - Expand only where observed jobs justify it

This is a conditional backlog, not a commitment or a release prerequisite.
Rank candidates by frequency of a demonstrated blocked job, safety benefit,
implementation/review cost and ongoing support burden. Do not use feature count
or an invented market comparison as the priority score.

| Candidate | Evidence required to open a feature | Architectural constraint |
| --- | --- | --- |
| Deeper PostgreSQL workflows such as COPY or additional type/plan support | A repeated task cannot be completed through current documented routes | PostgreSQL semantics, bounded streaming, explicit side effects and CLI contracts |
| Safer concurrent cell editing | Real need to detect a changed row between read/review/write | Specify conflict detection and transaction semantics; never silently retry writes |
| Additional connection/security options or pooler support | A named target requires a currently refused/unsupported capability | No silent TLS or authentication weakening; current vendor/server evidence |
| Native clipboard or credential storage | Observed daily friction justifies reopening ADR-0013 or ADR-0011 | Explicit transfer/storage consent, removal/recovery, platform tests and threat model |
| Direct cloud token acquisition | Vendor CLI setup is a measured adoption blocker | New network/cache/browser trust design before implementation; preserve local core |
| Additional architectures/distribution channels | Identified users cannot install the current targets | Full build/runtime/rollback/signing/support cost, not compile-only expansion |
| Session/workspace convenience | Measured navigation or repetition problem after W09 | No automatic query replay, result persistence or hidden connection switching |

### Milestone 6: Full pgAdmin Replacement Parity Packages (Features 026-033)

Milestone 6 expands Ignatius into a complete, terminal-native replacement for pgAdmin 4.
Each slice has an architectural blueprint in the [pgAdmin replacement parity plan](../architecture/pgadmin-parity-plan.md)
and follows the strict Elm reducer architecture, bounded memory, and explicit SQL preview invariants.

| Package & Feature Slug | Primary Modules | CLI / TUI Surfaces | Safety & Privacy Invariants | Verification Gates |
| --- | --- | --- | --- | --- |
| **`026-schema-er-diagrams`**<br>Interactive Schema & ER Diagrams | `src/ui/widgets/diagram.rs`<br>`src/ui/canvas/`<br>`src/postgres/schema_graph.rs` | TUI canvas (`Ctrl+K m`), palette action, CLI `ignatius diagram` (`--format mermaid\|dot\|svg\|ascii`) | Bounded 200-node graph cap; neighbourhood 1-hop/2-hop filtering; no mutations | Pure reducer graph layout tests, CLI format snapshot tests, 80x24 ASCII degradation |
| **`027-deep-catalog-and-ddl-generator`**<br>Deep Catalog & DDL Generator | `src/postgres/catalog.rs`<br>`src/query/ddl.rs`<br>`src/ui/widgets/sidebar.rs` | Sidebar inspection (`Ctrl+K d`), review overlay, CLI `ignatius ddl` | Zero hidden writes; exact reconstructed DDL; safe identifier quoting; no side effects | Full `pg_catalog` query tests across PG14-18, deterministic DDL diff tests |
| **`028-data-import-export-and-backup`**<br>Streaming COPY & Backup/Restore | `src/postgres/copy.rs`<br>`src/ui/widgets/import_wizard.rs`<br>`src/cli/backup.rs` | TUI import column mapper, CLI `ignatius import`/`export`/`backup`/`restore` | Constant memory streaming; dry-run preview; transactional rollback on error; credential redaction | Subprocess isolation tests, streaming memory benchmark, rollback verification |
| **`029-server-activity-and-locks-dashboard`**<br>Server Activity & Locks Dashboard | `src/postgres/activity.rs`<br>`src/ui/widgets/activity.rs` | Dedicated activity view (`Ctrl+K s`), CLI `ignatius activity`/`locks`/`kill` | Read-only session refusal; explicit multi-step PID confirmation; query preview | Lock tree hierarchy tests, termination confirmation mock tests, PG14-18 matrix |
| **`030-visual-schema-designer-and-migrations`**<br>Visual Schema Designer & Migrations | `src/ui/widgets/designer.rs`<br>`src/postgres/diff.rs` | Form-driven TUI designer, CLI `ignatius diff` (`--output migration.sql`) | Zero automatic DDL application; strictly transactional migrations (`BEGIN; ... COMMIT;`) | Schema diffing unit tests, transactional migration syntax checks |
| **`031-roles-privileges-and-rls-auditor`**<br>Roles, Privileges & RLS Auditor | `src/postgres/security.rs`<br>`src/ui/widgets/security_audit.rs` | Security audit matrix overlay, CLI `ignatius audit` | Explicit SQL preview for all grants/revocations/policies; no privilege escalation | Role inheritance graph tests, RLS policy parser tests, ACL permission matrix |
| **`032-plpgsql-routine-runner-and-profiler`**<br>PL/pgSQL Routine Runner & Profiler | `src/postgres/routines.rs`<br>`src/ui/widgets/routine_runner.rs` | Typed argument modal, CLI `ignatius run-routine`/`profile-routine` | Optional rollback savepoints; safe parameter binding; diagnostic stream redaction | Parameter harness unit tests, notice stream capture tests, rollback verification |
| **`033-listen-notify-and-maintenance-ops`**<br>LISTEN/NOTIFY & Maintenance Ops | `src/postgres/pubsub.rs`<br>`src/postgres/maintenance.rs`<br>`src/ui/widgets/maintenance.rs` | Asynchronous pub/sub monitor, maintenance runner, CLI `ignatius listen`/`notify`/`maintain` | Lock escalation warnings; live progress tracking; explicit production confirmation | Async event notification tests, progress parser tests, maintenance dry-run checks |

### Post-M6 Milestones (M7-M35: Features 034-081)

Post-M6 milestones follow the same pure-core TEA architecture, explicit write
guards, memory bounds and explicit TUI or CLI contracts.

| Milestone & Feature Slugs | Primary Modules | CLI / TUI Surfaces | Status |
| --- | --- | --- | --- |
| **M7 (`034`-`037`)** Observability & Perf | `src/perf/`, `src/advisor/`, `src/telemetry/`, `src/pool/` | `Ctrl+K` telemetry overlays; `ignatius profile-queries`, `index-advisor`, `wal-stats`, `pool-stats` | Implemented |
| **M8 (`038`-`040`)** Privacy, Sync & Seed | `src/mask/`, `src/sync/`, `src/seed/` | Masking, sync, and seed overlays; `ignatius mask-rules`, `sync`, `seed` | Implemented |
| **M9 (`041`-`043`)** Multi-Buffer & Recovery | `src/buffer/`, `src/snippet/`, `src/recovery/` | `Ctrl+K =`/`-` tabs, snippets, recovery modal; `ignatius snippet`, `recovery` | Implemented |
| **M10 (`044`-`046`)** Workflow & CI Automation | `src/lint/`, `src/migrate/`, `src/dbdoc/` | Lint/migration/docs panels; `ignatius lint`, `migrate`, `docs` | Implemented |
| **M11 (`047`-`049`)** Operational Lifecycle | `src/drill/`, `src/partition/`, `src/growth/` | `Ctrl+K %`/`^`/`&`; `ignatius restore-drill`, `partition`, `growth` | Implemented |
| **M12 (`050`-`052`)** `psql` & Cluster Parity | `src/metacommand/`, `src/replication/`, `src/cluster/` | `\d`/`\dt`/`\watch`, `Ctrl+K :`/`#`/`@`; `ignatius replication`, `cluster` | Implemented |
| **M13 (`053`-`055`)** CRUD, Plan Diff & Analytics | `src/crud/`, `src/plandiff/`, `src/analytics/` | `Ctrl+K _`/`/`/`$`/`e`; `ignatius browse`, `plan-diff`, `analytics` | Implemented |
| **M14 (`056`-`058`)** Bench, Snapshot & Runbook | `src/bench/`, `src/snapshot/`, `src/runbook/`, `src/ui/theme.rs` | `Ctrl+K '`/`"`/`?`, `material` theme; `ignatius bench`, `snapshot`, `runbook` | Implemented |
| **M15 (`059`-`061`)** Structured Values, Plan History & Fleet Health | `src/structured/`, `src/plan_history/`, `src/fleet/` | Cell Detail, `ignatius plan-history` and `ignatius fleet` | Source and evidence in [Wave 43](../status/archive/2026-11.md#wave-43-milestone-15-and-readiness-checks---19-november-2026) |
| **M16 (`062`)** Editorial TUI Aesthetic, Atelier & Paper Themes | `src/ui/theme.rs`, `src/ui/widgets/`, `src/config/schema.rs` | `atelier` & `paper` themes, `Theme::keycap` / `recessed_pill`, editorial workbench & modal chrome | Source, 14 2x PNG visual audit, and verification in [Wave 65](../status/archive/2026-11.md#wave-65---milestone-16-editorial-tui-polish-atelier-and-paper-themes---21-november-2026) |
| **M17 (`063`)** Living Surfaces | `src/ui/motion.rs`, `src/ui/widgets/`, `src/app/` | Bounded theme curtain, result settle, heartbeat comet, static modal recession, header capsules | Source and verification in [roadmap](roadmap.md#milestones-and-exit-gates) |
| **M18 (`064`)** Tactile Craft, Motion & DevSecOps | `xtask/src/security.rs`, `src/bench/`, `src/ui/` | `cargo xtask security`, benchmark `Ctrl+C` cancel + `--allow-write`, bracket match, self-time plan bars | Source and verification in [roadmap](roadmap.md#milestones-and-exit-gates) |
| **M19 (`065`)** Terminal Workbench Identity & Kinetic UX | `src/branding.rs`, `src/ui/motion.rs`, `src/ui/widgets/` | Workbench identity reframe, `FocusPulse`/`TabGlide`/`PlanSweep`, live Spotlight theme previews, modal shadows | Source and verification in [Wave 71](../status/archive/2026-11.md#wave-71---roadmap-evidence-and-resource-boundaries---25-november-2026) |
| **M20 (`066`)** Optimistic Cell Concurrency & Session Routing | `src/query/update.rs`, `src/ui/review.rs`, `src/connection/target.rs`, `src/postgres/session.rs` | Optimistic cell `WHERE` guard + `Some(0)` conflict notice, `--target-session-attrs` / `PGTARGETSESSIONATTRS` / profile `target-session-attrs` | Source and verification in [Wave 116](../status/archive/2026-11.md#wave-116---m20-optimistic-cell-concurrency-guard-and-target_session_attrs-routing---26-november-2026) |
| **M21 (`067`)** 3-Column Chords, Tab Pin/Rename & Result Diff | `src/ui/widgets/overlays.rs`, `src/buffer/mod.rs`, `src/ui/widgets/editor.rs`, `src/result_diff/` | 1/2/3-column `Ctrl+K` guide, `Ctrl+K 9`/`0` tab pin/rename, `pin-result`/`compare-result` overlay, `ignatius result-diff` | Source and verification in [Wave 117](../status/archive/2026-11.md#wave-117---m21-adaptive-multi-column-chords-tab-pinning-and-result-snapshot-diffing---26-november-2026) |
| **M22 (`068`)** Saved Query Collections & Roadmap Sync | `src/queries.rs`, `src/app/palette.rs`, `src/ui/widgets/palette.rs`, `src/cli/mod.rs`, `docs/` | `collection/name` folders, `-- @tag:`/`-- @description:` metadata, palette search/preview, `ignatius queries list\|show`, doc sync | Source and verification in [Wave 118](../status/archive/2026-11.md#wave-118---m22-saved-query-collections-offline-cli-and-documentation-alignment---27-november-2026) |
| **M23 (`069`)** Multi-Host Failover & Session Timeouts | `src/connection/target.rs`, `src/postgres/session.rs`, `src/config/schema.rs`, `src/cli/mod.rs` | Comma-separated `host`/`port` failover (`MAX_ENDPOINTS = 16`), `--statement-timeout` / `--lock-timeout`, profile & `[connection]` defaults, `doctor` | Source and verification in [Wave 119](../status/archive/2026-11.md#wave-119---m23-multi-host-failover-and-session-timeouts---27-november-2026) |
| **M24 (`070`)** SQL Editor Power Tools | `src/app/editor.rs`, `src/app/model.rs`, `src/app/update.rs`, `src/ui/keymap.rs`, `src/ui/widgets/` | `Ctrl+/` comment, `Ctrl+Shift+D` duplicate, `Alt+Up`/`Down` move, `Ctrl+L` jump, `Ctrl+F`/`Ctrl+H`/`F3`/`Shift+F3` literal Find & Replace | Source and verification in [Wave 120](../status/archive/2026-11.md#wave-120---m24-sql-editor-power-tools---27-november-2026) |
| **M25 (`071`)** Grid Quick-Stats, SQL/JSON Copy & Docs Sync | `src/app/grid.rs`, `src/query/copy_sql.rs`, `src/ui/widgets/results.rs`, `src/ui/review.rs`, `docs/` | `ColumnQuickStats` bar, `toggle-column-stats`, `insert-where-clause`, `insert-in-list`, opt-in `copy-row-json`, M23-M25 doc sync | Source and verification in [Wave 121](../status/archive/2026-11.md#wave-121---m25-result-grid-quick-stats-query-ready-sqljson-copy-and-docs-sync---28-november-2026) |
| **M26 (`072`)** Session Search Path & Idle-in-Tx Timeout | `src/connection/target.rs`, `src/config/schema.rs`, `src/postgres/session.rs`, `src/app/`, `src/cli/` | `--idle-in-transaction-session-timeout`, `--search-path`, `MAX_SEARCH_PATH_SCHEMAS = 32`, `set-search-path` interactive switcher | Source and verification in [Wave 122](../status/archive/2026-11.md#wave-122---m26-session-search_path-and-idle_in_transaction_session_timeout---28-november-2026) |
| **M27 (`073`)** Structured Result Filtering & Object Quick SQL | `src/app/result_filter.rs`, `src/query/object_sql.rs`, `src/app/`, `src/ui/widgets/results.rs` | Structured `/` predicates, `filter-by-cell`, `object-select-preview`, `object-count-rows`, `object-insert-template`, `object-column-list` | Source and verification in [Wave 123](../status/archive/2026-11.md#wave-123---m27-structured-result-filtering-and-object-quick-sql---28-november-2026) |
| **M28 (`074`)** History Search/Export & M26-M28 Docs Sync | `src/history.rs`, `src/cli/mod.rs`, `src/app/palette.rs`, `src/ui/widgets/palette.rs`, `docs/` | Offline `ignatius history search\|stats\|export`, TUI History Spotlight preview + `@db:`/`@env:`/`@status:` tokens, M26-M28 doc sync | Source and verification in [Wave 124](../status/archive/2026-11.md#wave-124---m28-offline-history-searchstatsexport-tui-preview-and-m26-m28-docs-sync---28-november-2026) |
| **M29 (`075`)** First-Run Studio Tuner & Font Setup | `src/app/setup.rs`, `src/ui/widgets/setup.rs`, `src/platform/font.rs`, `assets/fonts/` | 4-step preference tuner (`Tune preferences`), `ignatius setup --install-font`, `--no-setup` / `IGNATIUS_NO_SETUP` | Source and verification in [075 tasks](../../specs/075-first-run-studio-tuner-and-font-setup/tasks.md) and PR #213 |
| **M30 (`076`)** Guided Command Editing & Workbench QA | `src/metacommand/`, `src/queries.rs`, `src/snippet/`, `src/recovery/`, `src/app/`, `src/ui/` | Offline `psql` completion, `Prepare`/`Edit arguments`/`Remove`, reviewed `Save`/`Open`/`Remove`, slot-locked recovery, 40x8 QA | Source and verification in [076 tasks](../../specs/076-guided-command-editing-and-workbench-qa/tasks.md) and [status](../status/archive/2026-12.md#find-and-confirm-guided-psql-edits-076-t061---5-december-2026) |
| **M31 (`077`)** Interactive Transaction Controls & Savepoints | `src/query/tx.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `src/cli/interactive.rs` | `begin-transaction`, `commit-transaction` (PROD review), `rollback-transaction`, `create-savepoint`, `rollback-to-savepoint`, `release-savepoint`, `[sp: N]` | Source and verification in [077 tasks](../../specs/077-transaction-savepoints-and-tx-controls/tasks.md) |
| **M32 (`078`)** SQL Statement Outline & Quick Jump | `src/query/outline.rs`, `src/app/palette.rs`, `src/ui/widgets/palette.rs`, `src/app/update.rs` | `statement-outline` offline outline (`MAX_OUTLINE_BYTES = 1_048_576`, `MAX_OUTLINE_STATEMENTS = 500`), `-- @name:` labels, Spotlight SQL preview | Source and verification in [078 tasks](../../specs/078-sql-statement-outline-and-quick-jump/tasks.md) |
| **M33 (`079`)** Result Copy Markdown/CSV & Row Insert | `src/query/copy_sql.rs`, `src/app/model.rs`, `src/ui/review.rs`, `src/app/update.rs` | `insert-row-sql`, opt-in OSC 52 `copy-row-csv`, `copy-row-markdown`, `copy-table-markdown` (`MAX_MARKDOWN_COPY_ROWS = 200`) | Source and verification in [079 tasks](../../specs/079-result-copy-markdown-csv-and-row-insert/tasks.md) |
| **M34 (`080`)** Live Session Timeout & Read-Only Controls | `src/connection/target.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `src/cli/interactive.rs` | `set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`, `toggle-read-only` (`PROD` review) | Source and verification in [080 tasks](../../specs/080-live-session-timeout-and-readonly-controls/tasks.md) |
| **M35 (`081`)** Statement-Level Editor Transforms | `src/query/statement_ops.rs`, `src/app/model.rs`, `src/ui/review.rs`, `src/app/update.rs` | `format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, opt-in OSC 52 `copy-statement-sql` | Source and verification in [081 tasks](../../specs/081-statement-editor-transforms/tasks.md) |
| **M36 (`082`)** Live Transaction Isolation & Session Details | `src/query/tx.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `src/cli/interactive.rs` | `set-session-isolation`, `begin-transaction-isolation`, `[iso: RR\|SER]` badge, `Backend`/`Transaction`/`Isolation` details | Source and verification in [082 tasks](../../specs/082-transaction-isolation-and-session-details/tasks.md) |
| **M37 (`083`)** Object Quick UPDATE, DELETE & Qualified Name | `src/query/object_sql.rs`, `src/app/model.rs`, `src/ui/review.rs`, `src/ui/keymap.rs`, `src/app/` | `object-update-template`, `object-delete-template`, `object-insert-name`, `object-copy-name` | Source and verification in [083 tasks](../../specs/083-object-quick-sql-update-delete-and-copy/tasks.md) |
| **M38 (`084`)** Result Table CSV/JSON & VALUES CTE | `src/query/copy_sql.rs`, `src/app/model.rs`, `src/ui/review.rs`, `src/ui/keymap.rs`, `src/app/` | `copy-table-csv`, `copy-table-json`, `copy-column-values`, `insert-values-cte` | Source and verification in [084 tasks](../../specs/084-result-table-csv-json-and-values-cte/tasks.md) |
| **M39 (`085`)** Live Session TimeZone & Application Name | `src/connection/target.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `src/cli/interactive.rs` | `set-session-timezone`, `set-application-name`, parameterized `set_config`/`RESET`, `Connection details` rows | Source and verification in [085 tasks](../../specs/085-live-session-timezone-and-app-name/tasks.md) |
| **M40 (`086`)** Result Grid Navigation & Quick Controls | `src/app/grid.rs`, `src/app/`, `src/ui/` | `jump-to-column`, `jump-to-row`, `sort-result-column`, `toggle-freeze-column`, `reset-result-view` | Source and verification in [086 tasks](../../specs/086-result-grid-navigation-and-quick-controls/tasks.md) |
| **M41 (`087`)** Editor Buffer Switcher & Statement Nav | `src/buffer/mod.rs`, `src/query/statements.rs`, `src/app/editor.rs`, `src/app/`, `src/ui/` | `switch-buffer`, `duplicate-buffer`, `close-other-buffers`, `next-statement`, `prev-statement`, `delete-line` | Source and verification in [087 tasks](../../specs/087-editor-buffer-switcher-and-statement-nav/tasks.md) |
| **M42 (`088`)** Live Session Role & work_mem Controls | `src/connection/target.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `src/cli/interactive.rs` | `set-session-role`, `set-work-mem`, `SET ROLE`/`set_config`, `Connection details` rows | Source and verification in [088 tasks](../../specs/088-live-session-role-and-work-mem/tasks.md) |
| **M43 (`089`)** Composable Result Filters & Cell Exclude | `src/app/result_filter.rs`, `src/app/`, `src/ui/keymap.rs` | `col:^prefix`/`$suffix`/`empty`/`min..max`, `exclude-by-cell`, `filter-column-null`, `filter-column-not-null`, `clear-result-filter` | Source and verification in [089 tasks](../../specs/089-composable-result-filters-and-cell-exclude/tasks.md) |
| **M44 (`090`)** Object Column Analytics & Size SQL | `src/query/object_sql.rs`, `src/app/tree.rs`, `src/app/`, `src/ui/keymap.rs` | `object-select-latest`, `object-column-distribution`, `object-column-distinct`, `object-table-size` | Source and verification in [090 tasks](../../specs/090-object-column-analytics-and-size-sql/tasks.md) |
| **M45 (`091`)** Statement Count Wrap, Case & Duplicate | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs` | `wrap-statement-in-count`, `uppercase-statement-keywords`, `lowercase-statement-keywords`, `duplicate-statement` | Source and verification in [091 tasks](../../specs/091-statement-count-wrap-case-and-duplicate/tasks.md) |
| **M46 (`092`)** Result Column Visibility & Projection SQL | `src/app/grid.rs`, `src/query/copy_sql.rs`, `src/app/`, `src/ui/keymap.rs` | `hide-result-column`, `show-all-result-columns`, `insert-result-column-name`, `insert-visible-column-list` | Source and verification in [092 tasks](../../specs/092-result-column-visibility-and-projection-sql/tasks.md) |
| **M47 (`093`)** Live Session JIT & Planner Controls | `src/connection/target.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `src/cli/interactive.rs` | `set-session-jit`, `set-enable-seqscan`, `set-parallel-workers`, `SHOW` read-back, `Connection details` rows | Source and verification in [093 tasks](../../specs/093-live-session-jit-and-planner-controls/tasks.md) |
| **M48 (`094`)** Query Plan Navigation & Summary Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs` | `plan-jump-hotspot`, `plan-jump-mismatch`, `plan-expand-all`, `plan-collapse-all`, `copy-plan-summary` | Source and verification in [094 tasks](../../specs/094-query-plan-navigation-and-summary-copy/tasks.md) |
| **M49 (`095`)** Object Stats, Index Usage, NULL Check & Analyze | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-stats`, `object-index-usage`, `object-column-null-check`, `object-analyze-template` | Source and verification in [095 tasks](../../specs/095-object-stats-index-usage-null-check-and-analyze/tasks.md) |
| **M50 (`096`)** Results Filter SQL, ORDER BY, Cell Literal & Stats Copy | `src/app/result_filter.rs`, `src/query/copy_sql.rs`, `src/app/grid.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `insert-filter-where-clause`, `insert-result-order-by`, `insert-cell-sql-literal`, `copy-column-stats` | Source and verification in [096 tasks](../../specs/096-results-filter-sql-order-by-literal-and-stats-copy/tasks.md) |
| **M51 (`097`)** Statement LIMIT Toggle, Tx Wrap, Strip Comments & Minify | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `toggle-statement-limit`, `wrap-statement-in-transaction`, `strip-statement-comments`, `minify-statement` | Source and verification in [097 tasks](../../specs/097-statement-limit-tx-wrap-strip-comments-and-minify/tasks.md) |
| **M52 (`098`)** Object Tree Controls, Duplicates, Locks & Index SQL | `src/app/tree.rs`, `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-collapse-all`, `clear-object-filter`, `object-column-duplicates`, `object-table-locks`, `object-create-index-template` | Source and verification in [098 tasks](../../specs/098-object-tree-controls-duplicates-locks-and-index-sql/tasks.md) |
| **M53 (`099`)** Live Session Index Scan, Join & Cost Controls | `src/connection/target.rs`, `src/postgres/session.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-indexscan`, `set-enable-hashjoin`, `set-enable-nestloop`, `set-random-page-cost`, `Connection details` rows | Source and verification in [099 tasks](../../specs/099-live-session-indexscan-join-and-cost-controls/tasks.md) |
| **M54 (`100`)** Query Plan Scan, Spill & Filter Jumps + Node Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-seq-scan`, `plan-jump-disk-spill`, `plan-jump-filter-discard`, `copy-plan-node`, `DISPLAY_FACTS` spill metrics | Source and verification in [100 tasks](../../specs/100-plan-scan-spill-filter-jumps-and-node-copy/tasks.md) |
| **M55 (`101`)** Object Constraints, Triggers, Policies & Vacuum SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-constraints`, `object-table-triggers`, `object-table-policies`, `object-vacuum-template` | Source and verification in [101 tasks](../../specs/101-object-constraints-triggers-policies-and-vacuum-sql/tasks.md) |
| **M56 (`102`)** Results TSV, Row WHERE, JSONB Literal & IN-List Copy | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `copy-table-tsv`, `insert-row-where-clause`, `insert-row-jsonb-literal`, `copy-column-in-list` | Source and verification in [102 tasks](../../specs/102-results-tsv-row-where-jsonb-literal-and-in-list-copy/tasks.md) |
| **M57 (`103`)** Statement EXPLAIN Toggle, Subquery/Temp-Table Wrap & Delete | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `toggle-statement-explain`, `wrap-statement-in-subquery`, `wrap-statement-in-temp-table`, `delete-statement` | Source and verification in [103 tasks](../../specs/103-statement-explain-subquery-temp-table-and-delete/tasks.md) |
| **M58 (`104`)** Live Session Bitmap Scan, Merge Join & Memory Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-bitmapscan`, `set-enable-mergejoin`, `set-maintenance-work-mem`, `set-effective-cache-size`, `Connection details` rows | Source and verification in [104 tasks](../../specs/104-live-session-bitmapscan-mergejoin-and-memory-controls/tasks.md) |
| **M59 (`105`)** Query Plan Nested Loop, Index Scan & Parallel Jumps + Markdown Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-nested-loop`, `plan-jump-index-scan`, `plan-jump-parallel`, `copy-plan-markdown`, `render_markdown` | Source and verification in [105 tasks](../../specs/105-plan-nested-loop-index-parallel-jumps-and-markdown-copy/tasks.md) |
| **M60 (`106`)** Object Grants, I/O Stats, Partitions & Column Stats SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-grants`, `object-table-io-stats`, `object-table-partitions`, `object-column-stats` | Source and verification in [106 tasks](../../specs/106-object-grants-io-partitions-and-column-stats-sql/tasks.md) |
| **M61 (`107`)** Results NDJSON, Multi-Row INSERT, ARRAY Literal & Row UPDATE SQL | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `copy-table-ndjson`, `copy-table-insert-sql`, `insert-column-array-literal`, `insert-row-update-sql` | Source and verification in [107 tasks](../../specs/107-results-ndjson-table-insert-array-literal-and-row-update-sql/tasks.md) |
| **M62 (`108`)** Statement DISTINCT/RETURNING Toggles, jsonb_agg & DO Block Wrap | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `toggle-statement-distinct`, `toggle-statement-returning`, `wrap-statement-in-json-agg`, `wrap-statement-in-do-block` | Source and verification in [108 tasks](../../specs/108-statement-distinct-returning-json-agg-and-do-block/tasks.md) |
| **M63 (`109`)** Live Session Index-Only Scan, Sort, Hash Agg & Seq Cost Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`, `set-seq-page-cost`, `Connection details` rows | Source and verification in [109 tasks](../../specs/109-live-session-indexonlyscan-sort-hashagg-and-seq-cost-controls/tasks.md) |
| **M64 (`110`)** Query Plan Sort, Hash & Buffer Read Jumps + JSON Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`, `copy-plan-json`, `render_json` | Source and verification in [110 tasks](../../specs/110-plan-sort-hash-buffer-read-jumps-and-json-copy/tasks.md) |
| **M65 (`111`)** Object Foreign Keys, Table Options, TOAST & Column Min/Max SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-foreign-keys`, `object-table-options`, `object-table-toast`, `object-column-minmax` | Source and verification in [111 tasks](../../specs/111-object-foreign-keys-table-options-toast-and-column-minmax-sql/tasks.md) |
| **M66 (`112`)** Results Row DELETE/UPSERT, Distinct Column & Row TSV Copy | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-row-delete-sql`, `insert-row-upsert-sql`, `copy-column-distinct-values`, `copy-row-tsv` | Source and verification in [112 tasks](../../specs/112-results-row-delete-upsert-tsv-and-distinct-column-copy/tasks.md) |
| **M67 (`113`)** Statement EXISTS, Temp View, Materialized CTE & FOR UPDATE Toggle | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-exists`, `wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`, `toggle-statement-for-update` | Source and verification in [113 tasks](../../specs/113-statement-exists-temp-view-materialized-cte-and-for-update/tasks.md) |
| **M68 (`114`)** Live Session Materialize, Memoize, Incremental Sort & Join Collapse Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-material`, `set-enable-memoize`, `set-enable-incremental-sort`, `set-join-collapse-limit`, `Connection details` rows | Source and verification in [114 tasks](../../specs/114-live-session-material-memoize-incremental-sort-and-join-collapse-controls/tasks.md) |
| **M69 (`115`)** Query Plan CTE, Bitmap & Aggregate Jumps + CSV Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-cte`, `plan-jump-bitmap-scan`, `plan-jump-aggregate`, `copy-plan-csv`, `render_csv` | Source and verification in [115 tasks](../../specs/115-plan-cte-bitmap-aggregate-jumps-and-csv-copy/tasks.md) |
| **M70 (`116`)** Object Indexes, Vacuum Status, Columns & Column Length Stats SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-indexes`, `object-table-vacuum-status`, `object-table-columns`, `object-column-length-stats` | Source and verification in [116 tasks](../../specs/116-object-indexes-vacuum-status-columns-and-column-length-stats-sql/tasks.md) |
| **M71 (`117`)** Results Column = ANY, NOT IN, VALUES CTE & Row YAML Copy | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-column-any-clause`, `insert-column-not-in-list`, `copy-table-values-cte`, `copy-row-yaml` | Source and verification in [117 tasks](../../specs/117-results-column-any-not-in-values-cte-and-row-yaml-copy/tasks.md) |
| **M72 (`118`)** Statement NOT MATERIALIZED CTE, row_number, PREPARE & ON CONFLICT Toggle | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`, `wrap-statement-in-prepare`, `toggle-statement-on-conflict-do-nothing` | Source and verification in [118 tasks](../../specs/118-statement-not-materialized-cte-row-number-prepare-and-on-conflict/tasks.md) |
| **M73 (`119`)** Live Session Gather Merge, Parallel Hash, Partition Pruning & From Collapse Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-gathermerge`, `set-enable-parallel-hash`, `set-enable-partition-pruning`, `set-from-collapse-limit`, `Connection details` rows | Source and verification in [119 tasks](../../specs/119-live-session-gathermerge-parallel-hash-partition-pruning-and-from-collapse-controls/tasks.md) |
| **M74 (`120`)** Query Plan Merge Join, Materialize & Append Jumps + TSV Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-merge-join`, `plan-jump-materialize`, `plan-jump-append`, `copy-plan-tsv`, `render_tsv` | Source and verification in [120 tasks](../../specs/120-plan-merge-join-materialize-append-jumps-and-tsv-copy/tasks.md) |
| **M75 (`121`)** Object Rules, Sequences, Dependencies & Column Percentiles SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-rules`, `object-table-sequences`, `object-table-dependencies`, `object-column-percentiles` | Source and verification in [121 tasks](../../specs/121-object-rules-sequences-dependencies-and-column-percentiles-sql/tasks.md) |
| **M76 (`122`)** Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-column-not-any-clause`, `insert-cell-not-equal-clause`, `copy-table-yaml`, `copy-column-json-array` | Source and verification in [122 tasks](../../specs/122-results-column-not-any-cell-not-equal-table-yaml-and-column-json-array/tasks.md) |
| **M77 (`123`)** Statement NOT EXISTS, jsonb_pretty, EXPLAIN JSON & FETCH FIRST Ops | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`, `wrap-statement-in-explain-json`, `toggle-statement-fetch-first` | Source and verification in [123 tasks](../../specs/123-statement-not-exists-json-pretty-explain-json-and-fetch-first-ops/tasks.md) |
| **M78 (`124`)** Live Session Parallel Append, Partitionwise & GEQO Threshold Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-parallel-append`, `set-enable-partitionwise-join`, `set-enable-partitionwise-aggregate`, `set-geqo-threshold`, `Connection details` rows | Source and verification in [124 tasks](../../specs/124-live-session-parallel-append-partitionwise-and-geqo-threshold-controls/tasks.md) |
| **M79 (`125`)** Query Plan Limit, ModifyTable & Function Scan Jumps + YAML Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-limit`, `plan-jump-modify-table`, `plan-jump-function-scan`, `copy-plan-yaml`, `render_yaml` | Source and verification in [125 tasks](../../specs/125-plan-limit-modify-table-function-scan-jumps-and-yaml-copy/tasks.md) |
| **M80 (`126`)** Object Publications, Extended Stats, Index I/O & Column Whitespace SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-publications`, `object-table-extended-stats`, `object-table-index-io`, `object-column-whitespace-check` | Source and verification in [126 tasks](../../specs/126-object-publications-extended-stats-index-io-and-column-whitespace-sql/tasks.md) |
| **M81 (`127`)** Results Cell ILIKE, Column unnest CTE, Columnar JSON & SQL Literals | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-ilike-clause`, `insert-column-unnest-cte`, `copy-table-columnar-json`, `copy-column-sql-literals` | Source and verification in [127 tasks](../../specs/127-results-cell-ilike-column-unnest-cte-columnar-json-and-sql-literals/tasks.md) |
| **M82 (`128`)** Statement EXPLAIN (ANALYZE, BUFFERS), Row JSON, Distinct Count & OFFSET Ops | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-analyze-buffers`, `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`, `toggle-statement-offset` | Source and verification in [128 tasks](../../specs/128-statement-explain-analyze-buffers-row-json-distinct-count-and-offset-ops/tasks.md) |
| **M83 (`129`)** Live Session TID Scan, Async Append, GEQO & Statistics Target Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-enable-tidscan`, `set-enable-async-append`, `set-geqo`, `set-default-statistics-target`, `Connection details` rows | Source and verification in [129 tasks](../../specs/129-live-session-tidscan-async-append-geqo-and-statistics-target-controls/tasks.md) |
| **M84 (`130`)** Query Plan TID Scan, Window & Multi-Loop Jumps + NDJSON Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-tid-scan`, `plan-jump-window`, `plan-jump-multi-loop`, `copy-plan-ndjson`, `render_ndjson` | Source and verification in [130 tasks](../../specs/130-plan-tid-scan-window-multi-loop-jumps-and-ndjson-copy/tasks.md) |
| **M85 (`131`)** Object Inheritance, Comments, Referencing Views & Case Conflicts SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-inheritance`, `object-table-comments`, `object-table-referencing-views`, `object-column-case-conflicts` | Source and verification in [131 tasks](../../specs/131-object-inheritance-comments-referencing-views-and-column-case-conflicts-sql/tasks.md) |
| **M86 (`132`)** Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column MD List | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-not-ilike-clause`, `insert-column-values-cte`, `copy-table-html`, `copy-column-markdown-list` | Source and verification in [132 tasks](../../specs/132-results-cell-not-ilike-column-values-cte-table-html-and-column-markdown-list/tasks.md) |
| **M87 (`133`)** Statement EXPLAIN ANALYZE JSON, Result Checksum, Cursor & FOR SHARE | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`, `wrap-statement-in-declare-cursor`, `toggle-statement-for-share` | Source and verification in [133 tasks](../../specs/133-statement-explain-analyze-json-result-checksum-cursor-and-for-share-ops/tasks.md) |
| **M88 (`134`)** Live Session Plan Cache Mode, Constraint Exclusion, Parallel Leader & Hash Mem Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, `set-hash-mem-multiplier`, `Connection details` rows | Source and verification in [134 tasks](../../specs/134-live-session-plan-cache-hash-mem-parallel-leader-and-constraint-exclusion-controls/tasks.md) |
| **M89 (`135`)** Query Plan Subquery Scan, SetOp & LockRows Jumps + Mermaid Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-subquery-scan`, `plan-jump-setop`, `plan-jump-lock-rows`, `copy-plan-mermaid`, `render_mermaid` | Source and verification in [135 tasks](../../specs/135-plan-subquery-setop-lock-rows-jumps-and-mermaid-copy/tasks.md) |
| **M90 (`136`)** Object Replica Identity, Column Defaults, Bloat & Column Cardinality SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-replica-identity`, `object-table-column-defaults`, `object-table-bloat-estimate`, `object-column-cardinality` | Source and verification in [136 tasks](../../specs/136-object-replica-identity-defaults-bloat-and-column-cardinality-sql/tasks.md) |
| **M91 (`137`)** Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-is-not-distinct-clause`, `insert-column-between-clause`, `copy-row-html`, `copy-table-sql-values` | Source and verification in [137 tasks](../../specs/137-results-cell-is-not-distinct-column-between-row-html-and-table-sql-values/tasks.md) |
| **M92 (`138`)** Statement EXPLAIN VERBOSE SETTINGS, Duplicate Rows, Temp Table Drop & FOR NO KEY UPDATE | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`, `wrap-statement-in-temp-table-drop`, `toggle-statement-for-no-key-update` | Source and verification in [138 tasks](../../specs/138-statement-explain-verbose-settings-duplicate-rows-temp-drop-and-for-no-key-update-ops/tasks.md) |
| **M93 (`139`)** Live Session CPU Tuple, Parallel Setup/Tuple & JIT Above Cost Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-cpu-tuple-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, `set-jit-above-cost`, `Connection details` rows | Source and verification in [139 tasks](../../specs/139-live-session-cpu-tuple-parallel-costs-and-jit-above-cost-controls/tasks.md) |
| **M94 (`140`)** Query Plan Values Scan, Unique & Result Jumps + DOT Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-values-scan`, `plan-jump-unique`, `plan-jump-result`, `copy-plan-dot`, `render_dot` | Source and verification in [140 tasks](../../specs/140-plan-values-scan-unique-result-jumps-and-dot-copy/tasks.md) |
| **M95 (`141`)** Object Autovacuum Thresholds, Unused Indexes, Column Grants & Pattern Profile SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-autovacuum-thresholds`, `object-table-unused-indexes`, `object-table-column-grants`, `object-column-pattern-profile` | Source and verification in [141 tasks](../../specs/141-object-autovacuum-thresholds-unused-indexes-column-grants-and-column-pattern-profile-sql/tasks.md) |
| **M96 (`142`)** Results Cell IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-is-distinct-clause`, `insert-column-not-between-clause`, `copy-row-toml`, `copy-table-toml` | Source and verification in [142 tasks](../../specs/142-results-cell-is-distinct-column-not-between-row-toml-and-table-toml/tasks.md) |
| **M97 (`143`)** Statement EXPLAIN ANALYZE VERBOSE, Sample Rows, Distinct Rows & FOR KEY SHARE | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`, `wrap-statement-in-distinct-rows`, `toggle-statement-for-key-share` | Source and verification in [143 tasks](../../specs/143-statement-explain-analyze-verbose-sample-rows-distinct-rows-and-for-key-share-ops/tasks.md) |
| **M98 (`144`)** Live Session CPU Index, CPU Operator & JIT Inline/Optimize Cost Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-cpu-index-tuple-cost`, `set-cpu-operator-cost`, `set-jit-inline-above-cost`, `set-jit-optimize-above-cost` | Source and verification in [144 tasks](../../specs/144-live-session-cpu-index-operator-and-jit-inline-optimize-cost-controls/tasks.md) |
| **M99 (`145`)** Query Plan ProjectSet, Recursive Union & WorkTable Scan Jumps + TOML Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-project-set`, `plan-jump-recursive-union`, `plan-jump-worktable-scan`, `copy-plan-toml`, `render_toml` | Source and verification in [145 tasks](../../specs/145-plan-project-set-recursive-union-worktable-jumps-and-toml-copy/tasks.md) |
| **M100 (`146`)** Object Freeze Age, Duplicate Indexes, Unindexed FKs & Empty vs NULL SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-freeze-age`, `object-table-duplicate-indexes`, `object-table-unindexed-fks`, `object-column-empty-vs-null` | Source and verification in [146 tasks](../../specs/146-object-freeze-age-duplicate-indexes-unindexed-fks-and-column-empty-vs-null-sql/tasks.md) |
| **M101 (`147`)** Results Cell >= and <=, Row XML & Table XML | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-gte-clause`, `insert-cell-lte-clause`, `copy-row-xml`, `copy-table-xml` | Source and verification in [147 tasks](../../specs/147-results-cell-gte-lte-row-xml-and-table-xml/tasks.md) |
| **M102 (`148`)** Statement EXPLAIN COSTS OFF, EXPLAIN WAL, First Row & UNION ALL | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-costs-off`, `wrap-statement-in-explain-wal`, `wrap-statement-in-first-row`, `toggle-statement-union-all` | Source and verification in [148 tasks](../../specs/148-statement-explain-costs-off-explain-wal-first-row-and-union-all-ops/tasks.md) |
| **M103 (`149`)** Live Session Min Parallel Scan Sizes, Cursor Fraction & GEQO Effort Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-min-parallel-table-scan-size`, `set-min-parallel-index-scan-size`, `set-cursor-tuple-fraction`, `set-geqo-effort` | Source and verification in [149 tasks](../../specs/149-live-session-min-parallel-scan-sizes-cursor-fraction-and-geqo-effort-controls/tasks.md) |
| **M104 (`150`)** Query Plan Sample Scan, Table Function Scan & Group Jumps + XML Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-sample-scan`, `plan-jump-table-function`, `plan-jump-group`, `copy-plan-xml`, `render_xml` | Source and verification in [150 tasks](../../specs/150-plan-sample-scan-table-function-group-jumps-and-xml-copy/tasks.md) |
| **M105 (`151`)** Object Invalid Indexes, HOT Updates, Column Storage & Column Non-ASCII SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-invalid-indexes`, `object-table-hot-updates`, `object-table-column-storage`, `object-column-non-ascii` | Source and verification in [151 tasks](../../specs/151-object-invalid-indexes-hot-updates-column-storage-and-column-non-ascii-sql/tasks.md) |
| **M106 (`152`)** Results Cell > and <, Row SQL VALUES & Table ASCII Box | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-gt-clause`, `insert-cell-lt-clause`, `copy-row-sql-values`, `copy-table-ascii` | Source and verification in [152 tasks](../../specs/152-results-cell-gt-lt-row-sql-values-and-table-ascii-box/tasks.md) |
| **M107 (`153`)** Statement EXPLAIN YAML, No Timing, EXPLAIN XML & NOWAIT | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-yaml`, `wrap-statement-in-explain-no-timing`, `wrap-statement-in-explain-xml`, `toggle-statement-nowait` | Source and verification in [153 tasks](../../specs/153-statement-explain-yaml-no-timing-explain-xml-and-nowait-ops/tasks.md) |
| **M108 (`154`)** Live Session JIT Expressions, Tuple Deforming, GEQO Selection Bias & Seed Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-jit-expressions`, `set-jit-tuple-deforming`, `set-geqo-selection-bias`, `set-geqo-seed` | Source and verification in [154 tasks](../../specs/154-live-session-jit-expressions-tuple-deforming-geqo-selection-bias-and-seed-controls/tasks.md) |
| **M109 (`155`)** Query Plan Memoize, Incremental Sort & SubPlan Jumps + HTML Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-memoize`, `plan-jump-incremental-sort`, `plan-jump-subplan`, `copy-plan-html`, `render_html` | Source and verification in [155 tasks](../../specs/155-plan-memoize-incremental-sort-subplan-jumps-and-html-copy/tasks.md) |
| **M110 (`156`)** Object Not-Valid Constraints, Disabled Triggers, Seq vs Idx Scans & Column Rare Values SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-not-valid-constraints`, `object-table-disabled-triggers`, `object-table-seq-vs-idx-scans`, `object-column-rare-values` | Source and verification in [156 tasks](../../specs/156-object-not-valid-constraints-disabled-triggers-seq-vs-idx-scans-and-column-rare-values-sql/tasks.md) |
| **M111 (`157`)** Results Cell LIKE and NOT LIKE, Row ASCII Box & Table psql Export | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-like-clause`, `insert-cell-not-like-clause`, `copy-row-ascii`, `copy-table-psql` | Source and verification in [157 tasks](../../specs/157-results-cell-like-not-like-row-ascii-box-and-table-psql-export/tasks.md) |
| **M112 (`158`)** Statement EXPLAIN Summary, Settings, Verbose & SKIP LOCKED | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-summary`, `wrap-statement-in-explain-settings`, `wrap-statement-in-explain-verbose`, `toggle-statement-skip-locked` | Source and verification in [158 tasks](../../specs/158-statement-explain-summary-settings-verbose-and-skip-locked-ops/tasks.md) |
| **M113 (`159`)** Live Session Synchronous Commit, Bytea Output, IntervalStyle & Extra Float Digits Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-synchronous-commit`, `set-bytea-output`, `set-intervalstyle`, `set-extra-float-digits` | Source and verification in [159 tasks](../../specs/159-live-session-synchronous-commit-bytea-output-intervalstyle-and-extra-float-digits-controls/tasks.md) |
| **M114 (`160`)** Query Plan Index-Only Scan, Gather & Merge Append Jumps + ASCII Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-index-only-scan`, `plan-jump-gather`, `plan-jump-merge-append`, `copy-plan-ascii`, `render_ascii` | Source and verification in [160 tasks](../../specs/160-query-plan-index-only-scan-gather-merge-append-jumps-and-ascii-copy/tasks.md) |
| **M115 (`161`)** Object Check Constraints, DML Activity, Column Collations & Column Top Lengths SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-check-constraints`, `object-table-dml-activity`, `object-table-column-collations`, `object-column-top-lengths` | Source and verification in [161 tasks](../../specs/161-object-check-constraints-dml-activity-column-collations-and-column-top-lengths-sql/tasks.md) |
| **M116 (`162`)** Results Cell Prefix & Suffix LIKE and psql Expanded Export | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-prefix-clause`, `insert-cell-suffix-clause`, `copy-row-psql-expanded`, `copy-table-psql-expanded` | Source and verification in [162 tasks](../../specs/162-results-cell-prefix-suffix-and-psql-expanded-export/tasks.md) |
| **M117 (`163`)** Statement EXPLAIN BUFFERS, Column NULL Profile, INTERSECT ALL & EXCEPT ALL | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `wrap-statement-in-explain-buffers`, `wrap-statement-in-column-nulls`, `toggle-statement-intersect-all`, `toggle-statement-except-all` | Source and verification in [163 tasks](../../specs/163-statement-explain-buffers-column-nulls-intersect-all-and-except-all-ops/tasks.md) |
| **M118 (`164`)** Live Session Client Messages, Quote Identifiers, Check Function Bodies & Row Security Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-client-min-messages`, `set-quote-all-identifiers`, `set-check-function-bodies`, `set-row-security` | Source and verification in [164 tasks](../../specs/164-live-session-client-min-messages-quote-idents-check-fn-bodies-and-row-security-controls/tasks.md) |
| **M119 (`165`)** Query Plan Anti Join, Semi Join & Outer Join Jumps + Tree Copy | `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-anti-join`, `plan-jump-semi-join`, `plan-jump-outer-join`, `copy-plan-tree`, `render_tree` | Source and verification in [165 tasks](../../specs/165-query-plan-anti-semi-outer-join-jumps-and-tree-copy/tasks.md) |
| **M120 (`166`)** Object Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-table-exclusion-constraints`, `object-table-generated-columns`, `object-table-partial-indexes`, `object-column-prefix-distribution` | Source and verification in [166 tasks](../../specs/166-object-exclusion-constraints-generated-columns-partial-indexes-and-column-prefix-distribution-sql/tasks.md) |
| **M121 (`167`)** Results Cell Case-Insensitive Prefix & Suffix ILIKE and COPY FROM STDIN Export | `src/query/copy_sql.rs`, `src/app/`, `src/ui/review.rs`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`, `copy-row-copy-stdin`, `copy-table-copy-stdin` | Source and verification in [167 tasks](../../specs/167-results-cell-iprefix-isuffix-and-copy-stdin-export/tasks.md) |
| **M122 (`168`)** Statement DDL Safety Toggles | `src/query/statement_ops.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `toggle-statement-concurrently`, `toggle-statement-not-valid`, `toggle-statement-if-exists`, `toggle-statement-if-not-exists` | Source and verification in [168 tasks](../../specs/168-statement-concurrently-not-valid-if-exists-and-if-not-exists-toggles/tasks.md) |
| **M123 (`169`)** Live Session Date Style, Maintenance Workers, IO Concurrency & Vacuum Delay Controls | `src/connection/target.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `set-datestyle-order`, `set-parallel-maintenance-workers`, `set-effective-io-concurrency`, `set-vacuum-cost-delay`; session settings refused inside a transaction | Source and verification in [169 tasks](../../specs/169-live-session-datestyle-order-parallel-maintenance-workers-io-concurrency-and-vacuum-cost-delay-controls/tasks.md) |
| **M124 (`170`)** Query Plan Diagnostic Jumps | `src/query/plan.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `plan-jump-heap-fetches`, `plan-jump-lossy-bitmap`, `plan-jump-worker-shortfall`, `plan-jump-never-executed` | Source and verification in [170 tasks](../../specs/170-query-plan-heap-fetches-lossy-bitmap-worker-shortfall-and-never-executed-jumps/tasks.md) |
| **M125 (`171`)** Object Tree Sample, Column Index, Visibility Map & Time Bucket SQL | `src/query/object_sql.rs`, `src/app/`, `src/ui/keymap.rs`, `tests/postgres_integration.rs` | `object-select-sample`, `object-column-indexes`, `object-table-visibility-map`, `object-column-time-buckets` | Source and verification in [171 tasks](../../specs/171-object-select-sample-column-indexes-visibility-map-and-column-time-buckets-sql/tasks.md) |
| **M126 (`172`)** Results Table Upsert, Typed VALUES CTE & CREATE TABLE Exports | `src/query/copy_sql.rs`, `src/app/`, `src/ui/`, `tests/postgres_integration.rs` | `copy-table-upsert-sql`, `copy-table-typed-values-cte`, `copy-table-create-table-sql` | Source and verification in [172 tasks](../../specs/172-results-table-upsert-typed-values-cte-and-create-table-exports/tasks.md) |

Generic databases, an AI upload path, accounts/sync, BI and a plugin
marketplace remain outside the vision. Reopening a constitutional constraint
requires the constitution's explicit amendment process, not a roadmap task.
