# Implementation Plan: Schema-aware completion

**Branch**: `codex/012-schema-completion` | **Date**: 2026-09-04 | **Spec**: [spec.md](./spec.md)

## Summary

Implement one schema-aware completion engine for the full-screen editor and
plain mode. A read-only metadata session loads the catalogue snapshot at the
same time as the object tree. It maps relation, function and column rows as
each parameterized query streams them and publishes the snapshot after all
three queries complete. A pure query module reuses the existing SQL
lexer and statement boundaries to identify the word being completed, the
relation or schema scope, aliases, CTEs, literals, and comments. The reducer
owns loading, stale, unavailable, and menu state; the runtime only performs the
catalogue read and timestamps the resulting snapshot.

The TUI gets a keyboard-first, cursor-anchored menu with visible selection,
kind/schema/type detail, bounded truthful counts, one-key acceptance, Esc
dismissal, and one undo step for an accepted replacement. Plain mode gets an
explicit `\complete [prefix]` command that prints numbered candidates and accepts
one by number or exact name, preserving its no-control-sequences contract.
Completion is enabled by default, can be disabled for automatic popups through
`[ui] completion = false`, and remains available through explicit requests.

When the terminal intercepts `Ctrl+Space`, use the existing chord prefix and
an ordinary Space to reach the same editor action. Show the chord in the
footer, help, prefix guide and palette using the active prefix. Keep the direct
alias and prefer an explicit `keys.complete` remap in discovery. The palette
also offers completion in a disconnected editor, where only local candidates
are available. Reuse the existing menu, focus, accept and undo transitions.
Verify keyboard dispatch and labels, the real PTY journey with automatic
completion off, and native Warp input separately.

For mid-token completion, keep candidate matching on the text before the caret
and give both clients the whole lexical token as the replacement range. Use
the existing quoting helper on both parts of an unqualified catalogue-object
choice. Reuse the typed schema in an already qualified reference, matching its
PostgreSQL identifier case. Decode an open quote and any doubled quotes in the
prefix before matching names. In plain mode, check candidate-name uniqueness
before the existing replacement call and keep the list open after ambiguity.

Use the editor popup's geometry for its visibility check at acceptance. When
Enter detects a new viewport, let that frame draw before accepting. Exercise
an actual resize while a candidate is selected, and prove undo restores the
original caret and buffer. Run a plain-mode PostgreSQL journey with same-named
tables in two schemas and choose the second table by its printed number.

Use the same completion layout to map pointer coordinates to visible rows
and popup chrome. Follow the command palette convention of one click to
select and two clicks to accept. Preserve the visible page when a row is
selected, and move selection up to three rows per wheel notch inside the popup.
Limit each step to the number of visible candidates so a narrow popup shows
every intervening candidate.
Reuse the existing reducer, editor replacement and undo transitions. Clear
the completion double-click tracker on refresh, wheel, drag or resize. Drop
a pending pointer gesture if the runtime first notices a new layout or
catalogue revision that changes the popup under it. Exercise the same row
through a real PTY and check compact, obscured and hidden popup hit regions
with the pure reducer and renderer. Timestamp each terminal mouse event on
the input thread so busy redraws and queue delays cannot change the
double-click interval. Verify the interval while a query is running. This
interaction stays local to the editor and sends no SQL.

Use one relation binding in the shared completion engine. Keep the written
quote state for both schema and table, and fold only bare names before
catalogue comparison. Ignore comments during relation and CTE recognition
while retaining the literal and comment exclusion at the caret. Use both
catalogue object identities and column identities to detect duplicate bare
names, including tables whose columns are absent. Keep the completion UI
actionable by asking the user to qualify an ambiguous name.

Resolve references from the active statement's joined inputs and output
columns. A join condition uses the two operands visible at that point. A
`USING` list uses the exact shared names in those operands and excludes other
entries already in the list. Follow PostgreSQL join order when building merged
outputs so a later join can distinguish a merged name from an independent
column with the same name. Keep merged outer-join outputs distinct from the
inputs available by qualifier. Use the existing relation binder and identifier
quoting. Preserve name matching on the column name and show the qualified
insertion when it identifies a source. Resolve catalogue refresh selection
by source and column identity. Keep the analysis local to the editor buffer
and snapshot, with the existing acceptance effects and undo step.
[PostgreSQL 18 table expressions](https://www.postgresql.org/docs/18/queries-table-expressions.html)

Observe the effective namespace on the query backend with `current_schemas(true)`.
Rank matching `pg_class` entries by the returned schema order before checking
relation kind or column privileges. Keep an earlier system, temporary,
unreadable or unsupported winner in the result. Keep its structural columns
for join analysis and offer columns only where the query role can read them.
The observer batches known catalogue names and this backend's temporary names.
On the two PostgreSQL 18.7 fixtures, ranking 10,000 synthetic missing names
took 17.7 to 18.8 ms of server execution. The per-name `to_regclass` prototype
took 338 to 347 ms for the same witness.
[PostgreSQL search-path rules](https://www.postgresql.org/docs/18/runtime-config-client.html#GUC-SEARCH-PATH)

Use Feature 001 T062's empty Query and Feature 012 T046's idle admission.
On PostgreSQL 18.7 a successful `current_schemas` projection occupied the
first-query slot even after rollback to a savepoint. The same projection could
fail a transaction with restricted credentials. Observe only after an idle
response under the query backend's SQL gate.

Mark old evidence stale at user SQL admission. The workbench observes after
the gate is released and a short quiet period, and pauses observations during
a watch. Accept a result only for the current connection, catalogue and SQL
revision. A replaced observer lets admitted work drain through ReadyForQuery
under the same gate, including when the projection fails. A Data Browser
read uses the gate because a view or filter can change session state.
The same observation updates the declared path in session details.
Plain completion attempts an observation on explicit `\complete` when idle
with a catalogue snapshot available, then waits for a new SQL revision before
trying again. If the new revision changes the selected row while Enter is
pending, draw the resulting menu or editor before another Enter can act.
Column selection and editor undo use the local snapshots.

Load the root tree and completion catalogue as one request. The runtime
chooses an installed metadata session for the current connection generation
or uses the query backend's SQL gate. On the shared backend, attempt the
gate without queuing a read behind user SQL and require an idle ReadyForQuery
response before sending catalogue SQL. Keep this gate through the read.
Apply the same admission rule to uncached object-tree expansion. Retain a
complete snapshot and request identity across deferral. Dedicated reads do
not inspect the query backend. For cold plain completion, use the state
reported by the last serial execution and retry on the next explicit
completion after autocommit resumes. Preserve query cancellation by binding
it to the foreground job admitted under the SQL gate. A job cancelled before
admission emits no SQL or history entry. Exercise both connections by holding
the role to one or two disposable backends on plain and verified TLS routes.

## Technical Context

**Language/Version**: Rust 1.90, edition 2024
**Primary Dependencies**: ratatui 0.30.2, crossterm 0.29.0,
tokio-postgres 0.7.18, tokio 1.53.1
**Storage**: PostgreSQL catalogue reads; no completion state is persisted
**Testing**: `cargo test`, focused unit tests, CLI contract tests, PostgreSQL
integration tests, and `cargo --locked xtask verify`
**Target Platform**: macOS terminals, Windows Terminal/ConPTY, Linux
terminals, and plain/screen-reader pipelines
**Project Type**: Rust terminal-native PostgreSQL workbench
**Performance Goals**: no database statement per keystroke; retain one local
catalogue snapshot without silently dropping rows; bound the visible menu and
keep filtering local and immediate
**Constraints**: local-first and private; no network other than the existing
PostgreSQL connection; no credential or SQL buffer persistence; no new runtime
dependency; words must retain meaning with ASCII and colour disabled
**Scale/Scope**: thousands of catalogue objects must remain bounded and report
the true matching/total counts; one editor buffer and one catalogue snapshot per
session

## Constitution Check

*GATE: Pass before Phase 0 research and re-check after Phase 1 design.*

- Delight is truthful: loading, stale, unavailable, unreadable, and truncated
  states are explicit; no false empty list is shown.
- PostgreSQL correctness: catalogue values are read with fixed extended-protocol
  queries and bound parameters; accepted names use the existing unconditional
  identifier quoting helper.
- Local-first/privacy: completion reads only the already-connected database and
  keeps no completion state on disk; keystrokes never send SQL.
- Safe defaults: no candidate is inserted or executed without an explicit
  accept action; dismissing leaves the buffer byte-for-byte unchanged.
- Keyboard-first and discoverable: `Ctrl+K` then `Space`, the palette,
  the `Ctrl+Space` alias, Enter, Esc, arrows, help, and plain `\complete`
  cover the paths.
- Accessible: kind, source schema, type, counts, loading, and failure are words;
  ASCII mode has no semantic dependence on colour or Unicode glyphs.
- Cross-platform: the feature uses existing crossterm actions and ratatui
  rendering, with no terminal-specific escape sequences.
- One source of truth: the query module owns lexing/context/ranking; metadata
  maps server rows into its catalogue types; TUI and plain mode consume the same
  candidate and replacement logic.
- Evidence and recoverability: focused tests cover pure behavior and reducer
  transitions, live tests cover catalogue reads, skips remain explicit, and an
  accepted replacement is one editor undo step.
- Architecture: input becomes `Action`, the pure reducer changes model and
  returns effects, the executor performs I/O, and stale responses are ignored.
- Secrets: the catalogue contains names, kinds, and types only; no passwords,
  tokens, or connection strings enter completion state or diagnostics.
- Dependencies: no new crate is required.

## Project Structure

```text
src/
├── app/
│   ├── editor.rs          # range replacement with one undo snapshot
│   ├── message.rs         # Complete action and catalogue message/effect data
│   ├── model.rs           # completion status and active menu state
│   └── update.rs          # pure loading, filtering, accept/dismiss transitions
├── cli/
│   ├── interactive.rs     # catalogue effect and TUI model configuration
│   └── plain.rs           # explicit \complete command and numbered selection
├── config/
│   ├── schema.rs          # ui.completion default and deserialization
│   └── store.rs            # starter configuration
├── postgres/
│   ├── metadata.rs        # fixed catalogue snapshot query
│   └── session.rs         # session facade for the snapshot
├── query/
│   ├── completion.rs      # pure context, scope, ranking, candidates
│   ├── identifiers.rs     # shared PostgreSQL identifier quoting
│   └── highlight.rs       # shared word/keyword lexer helpers
└── ui/
    ├── keymap.rs          # Completion chord, direct alias and binding metadata
    └── layout.rs          # anchored completion menu in full/compact layouts

docs/
├── design/keymap.md
├── operations/local-development.md
├── product/experience-roadmap.md
└── status.md

specs/012-schema-completion/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/completion.md
└── tasks.md

tests/
├── cli_contract.rs        # plain completion transcript contract
└── postgres_integration.rs # live catalogue snapshot evidence
```

**Structure Decision**: retain the single Rust crate and existing unidirectional
application architecture. Pure completion semantics live under `src/query` so
the TUI, plain mode, and tests cannot grow separate parsers. PostgreSQL maps
catalogue rows into its pure types, while `src/app` owns presentation state.

## Implementation Phases

### Phase 0 - Research

Record the existing lexer, statement-boundary, metadata-session, editor undo,
plain-reader, keymap, and renderer constraints in [research.md](./research.md).
Resolve catalogue query shape, permission wording, identifier quoting, and
plain-mode interaction before changing source.

### Phase 1 - Design

Define the pure catalogue, context, candidate, and UI state in
[data-model.md](./data-model.md). Capture the internal action/message/effect,
catalogue SQL, and plain-mode contracts in
[contracts/completion.md](./contracts/completion.md). Provide operator-facing
examples and verification commands in [quickstart.md](./quickstart.md).

### Phase 2 - Core implementation

1. Add shared lexer helpers and the pure completion analyzer with conservative
   scope detection for relations, aliases, schemas, CTE names, subquery aliases,
   literals, comments, and statement boundaries.
   Detect the relation-name slot from tokens at the qualifier so an alias
   collision can resolve to columns in an expression and to schema objects
   in a relation list.
2. Add the fixed catalogue snapshot query and session facade, preserving
   read-only metadata routing, bound parameters, permission facts, and bounded
   response data.
3. Add editor range replacement, reducer state/action/message handling,
   auto/explicit invocation rules, selection movement, accept/dismiss behavior,
   and stale/unavailable catalog handling.
4. Add configuration, keymap/help/palette discoverability, anchored TUI rendering,
   ASCII/no-colour wording, and explicit plain-mode completion.

### Phase 3 - Verification and documentation

Add focused unit, reducer, renderer, CLI, and PostgreSQL tests; update keymap,
configuration, roadmap, and status documentation; run focused checks followed by
the authoritative locked verification. Run the disposable PostgreSQL integration
gate where available and report any unavailable platform or terminal checks as a
skip rather than a pass.

## Complexity Tracking

No constitution violations or new architectural components require an exception.
