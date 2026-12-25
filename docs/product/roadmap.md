# Roadmap

**Reconciled 2026-11-28; replanned 2026-09-04.** Deliver a PostgreSQL workbench that is easy to discover,
truthful under pressure and dependable in both a terminal and a script.
The implemented source through Feature 025 (`US1-US10`, `T001-T059`) and the
Waves 13-15 4-tier TUI elevation and showcase suite (`PR53`, `PR54`, `PR57`) is
consolidated on `main`. Resume from `main` and the [current status](../status.md);
its dated PR/check records distinguish integrated code from remaining product,
platform and release acceptance.

Feature 025 `US1-US10` are implemented and merged on `main` (`PR41`, `PR42`,
`PR43`, `PR46`, `PR51`, `PR53`, `PR54`, `PR57`): pasted SQL (`US1`), 4-tier painted surfaces across four colour
depths (`US2`), dense grid headers and range indicators (`US3`), honest
connecting stages (`US4`), manual and `ui.theme = "auto"` OSC 11 luminance
themes (`US5`), mouse verb-table dispatch and default capture with keyboard
parity (`US6`), resizable and zoomable panes with `comfortable`/`compact`
density (`US7`), quiet `200 ms` threshold-gated chrome capsules (`US8`), 80%
height / 60% syntax-highlighted preview command palettes (`US9`), and the bounded `1.4 s` boot
reveal (`US10`). Cross-cutting packages `W02`, `W03`, `W04`, `W06` subprocess
tests, `W08`/`W09` automated reference-journey (`J1-J8`), viewport-matrix
(`100x30`, `80x24`, `60x20`, `30x6`), and 7-scene `112x32` workbench showcase suites, `W10` operational resource bounds
(`W10-008` and `tests/resource_bounds_contract.rs`), `W11`/`W13` release trust
verification (`xtask release sbom` and `trust verify`), and 100% sidecar
`tests.rs` extraction (`PR44`, `PR45`, `PR47`, `PR48`, `PR49`, `PR50`, `PR52`) also
passed all hosted CI and CodeQL checks on `main`. Neither source integration
nor automated checks closes native terminal hand-use acceptance or release
readiness.

The local T059 diagnostic's 1 MiB medians were 138.342 ms/17.063 MiB RSS, with
exact 51,081-cell parity, and `tests/resource_bounds_contract.rs` measured
`p50 = 1.09 ms`, `p95 = 2.40 ms` across 100 local input/palette/completion
actions and `p50 = 3.85 ms`, `p95 = 4.10 ms` across 100 1,000-row wide-Unicode
grid interactions. Detailed source-bound results remain in
[verification](../operations/verification.md).

W07-064 and 001 T055a are complete for automated Windows Terminal and ConPTY
restoration. The 24-case Guard matrix on Windows Server 2025 x64 observed
the original console modes, cursor, bracketed paste and main screen after
every exit. [Windows restoration evidence](../operations/verification.md#native-windows-bracketed-paste-restoration---20-november-2026)

The automated Windows 11 ARM64 PowerShell workbench and Linux xterm journeys
also restored terminal state after live PostgreSQL queries. Hand use in
Windows Terminal, Linux desktop terminals and Warp remains open under W08.
Live cloud-provider account evidence remains separate work.
[Windows 11 journey](../operations/verification.md#windows-11-powershell-workbench---20-november-2026)
[Linux xterm journeys](../operations/verification.md#linux-xterm-renderer-and-restoration---19-november-2026)

W11 may examine historical owner-clone release/inventory prototypes retained in
the pre-cleanup recovery bundle, but their existence does not adopt an older
trust or privacy contract. No release or deployment follows from consolidation.
On 25 October, local M1 work also patched the current dependency advisories,
refreshed five-major PostgreSQL/TLS evidence and closed a Unix startup-signal
window. Feature 025 keyboard panes T039/T041 and density T040 are implemented
locally, with T038 test implementation complete. Feature 018 T037-T040 now
repair the reproduced narrow-review disclosure failure across five sending
surfaces and passed the complete local verifier (1,270 harness cases). W07-062
also proves actual error/panic guard restoration in owned macOS PTYs. W10-007
measured oversized-value/notice retention and exposed silent CSV truncation;
W10-009 now discloses buffered truncation and W10-010 repairs complete-row/
partial-flush reporting. Both passed the combined local gate with Feature 015
T042's scrollable, input-owning help (1,315 harness cases). Native/platform and
different-family acceptance remain distinct from those implementation tasks.
W10-008 retains distinct notice, aggregate-result and incoming-allocation
contracts; observed RSS peaks are not memory ceilings. W10-011's 12 real-writer
pacing samples preserve all output bytes with distinct small/large-value RSS.
W10-012 notice admission/accounting is implemented locally in `d65024b`, with
1,370 combined harness cases and reviewed synthetic buffers. Published `fda16f8`
also passed hosted platform/MSRV, PG14/18 plain/TLS and real-socket gates; native
hand-use remains separate. W10-013's execution-wide retained-data contract is
accepted at published `54056c2`: local 1,431 outer cases/112 styled buffers,
all five PostgreSQL majors plain/TLS, actual socket, pinned/MSRV/platform and
CodeQL checks. In October 2026, W07's published `65cf237` repeated three native
Windows ConPTY control passes and completed a separate cursor calibration.
The sensor tracked native setters and main-screen VT. Its alternate-screen
cursor result stayed constant, leaving the matrix blocked at that stage. The
experiment moved to the explicitly dispatched
`windows-conpty-diagnostic.yml` workflow while routine CI retained all platform
product suites. CLI cancellation and complete resource acceptance remain
separate from these results.
**024 Explicit retained-result refresh** remains part of the integrated feature
chain; the later experience work preserves its source-bound, deliberate action.

| Read this for | Authority |
| --- | --- |
| Product intent and users | [Vision](vision.md), [personas](personas-and-jobs.md), [experience rationale](experience-roadmap.md) |
| Evidence behind this plan and every existing feature | [Dated baseline and feature inventory](planning-baseline.md) |
| What success looks like | [Product outcomes and acceptance journeys](acceptance.md) |
| Assignable work, dependencies and definitions of done | [Agent delivery plan, W01-W16](agent-delivery-plan.md) |
| Architecture and extension boundaries | [Components](../architecture/containers-and-components.md), [runtime](../architecture/runtime-state.md), [trust context](../architecture/context.md) |
| Full pgAdmin replacement parity plan (M6) | [Full pgAdmin replacement parity plan](../architecture/pgadmin-parity-plan.md) |
| How agents take and return work | [Agent playbook](../operations/agent-playbook.md) |
| What is actually done now | [Status](../status.md), current worktree, each feature's `tasks.md` |

## Product scope

The complete product joins six outcomes: trustworthy connection and execution
state; low-recall query authoring; useful result exploration; recoverable
failure; private, consistent automation; and verifiable installation and support.
[O1-O6](acceptance.md) maps each to scenarios and delivery owners.

The intended release scope includes the foundation, existing connection and
query workflows, and experience slices 012-024 once their acceptance is proved.
Feature 008 supplies the release contract. Local implementation, integration,
platform evidence, release readiness and publication are separate states.
Unchecked evidence remains work even when implementation tasks are ticked.

The product stays local-first and PostgreSQL-specific, with a pure state model,
one scriptable binary, deliberate side effects and explicit unsupported
capabilities. The OS credential store was rejected by ADR-0011; libpq was closed
without implementation by ADR-0012. Neither is an open delivery dependency.
The constitutional non-goals in the vision remain outside this roadmap.

## Milestones and exit gates

Milestones express dependency order, not dates or version numbers. `Cargo.toml`
remains the product-version authority. Completion requires the evidence named
below; broadening the feature list does not move a milestone forward.

| Milestone | User-visible result | Work packages | Exit gate |
| --- | --- | --- | --- |
| M0 Reproducible integrated product | The local feature chain is coherent and reviewable | W01 | Intended changes preserved, integrated focused/full verification recorded, exact source boundary known |
| M1 Trustworthy across supported environments | Connection, query, result and recovery behaviour stay truthful on declared platforms | W02-W08, W10 | Interleaving/privacy/protocol checks, PostgreSQL matrix, native/provider evidence, restoration and resource/recovery requirements satisfied for claimed scope |
| M2 Proven daily experience | A newcomer finds the workflow and a daily user can rely on it | W08-W10 | First-use targets assessed, daily-use blockers fixed and affected scenarios repeated; no unresolved material safety misunderstanding |
| M3 Verifiable release candidate | An operator can identify, verify, install and roll back the candidate | W11-W13 plus M1/M2 | Canonical technical evidence, inventory, signatures/provenance, runtime privacy, recovery and support prerequisites accepted; any final owner gate stays blocking in 008 T033 |
| M4 Owner-approved distribution | The reviewed candidate reaches only the authorized destination | W14 | Explicit owner decision, readiness check passes after required authorization, and authorized bytes/metadata independently verified; T033/T035/status/catalogue accurately closed |
| M5 Supported daily tool | Patches keep pace with real usage and supported environments | W15; W16 when justified | Each maintenance cycle closes reported failures and repeats affected release gates; new scope starts from observed jobs |
| M6 Full pgAdmin replacement parity | Every daily and administrative job for which users reach for pgAdmin is completable in the terminal and CLI | W16 (Features 026-033) | Schema/ER diagrams, deep catalog/DDL generator, streaming COPY/backup, server activity/locks, guided schema designer/diff, role/RLS auditor, routine runner and maintenance ops specified, implemented and verified under M1-M3 gates |
| M7 Enterprise Observability & Query Performance Forensics | High-resolution slow query profiling, cache diagnostics, and lock-free bloat intelligence | W16 (Features 034-037) | `pg_stat_statements` slow query profiling, buffer hit ratio diagnostics, transaction freeze monitoring, and zero-lock index bloat intelligence |
| M8 Cross-Environment Data Synchronization, Masking & Seeding | Privacy-compliant test data masking, deterministic synthetic seeding, and cross-environment sync | W16 (Features 038-040) | PII rule-based masking, deterministic synthetic relational data generation adhering to foreign-key DAGs, and reviewable transactional sync scripts |
| M9 Multi-Buffer Editor Workspaces & Scratchpad Persistence | Multi-tab query editing and crash-resilient local scratchpad session persistence | W16 (Features 041-043) | Multi-tab editor workspaces (`Ctrl+K =`/`Ctrl+K -`), persistent named scratchpads under `config_dir/snippets`, and automatic unsaved buffer crash recovery under `IGNATIUS_DATA_DIR` |
| M10 Developer Workflow & CI Automation | Unsafe SQL is caught before CI, migrations apply once with an audit trail, and schema documentation is reproducible | W16 (Features 044-046) | Offline lint findings and thresholds, checksummed forward-only migration ledger with drift refusal, deterministic data dictionary export |
| M11 Operational Data Lifecycle | Backups are proven restorable, partitions are managed deliberately, and growth/retention risks are visible | W16 (Features 047-049) | Restore-drill evidence, reviewed partition lifecycle DDL, bounded retention and growth audit |
| M12 Complete psql & Server/Replication Parity | Interactive `psql` backslash commands, bounded `\watch`, logical replication/slot safety, and server config/HBA/FDW/tablespace management | W16 (Features 050-052) | Pure meta-command lexer & bounded watch timer, `pg_publication`/`pg_subscription`/`pg_replication_slots` safety manager, `pg_settings`/`pg_hba_file_rules`/`pg_available_extensions`/FDW/tablespace inspector |
| M13 Live Data CRUD, Plan Diff & Analytics | Keyset-paginated data browser with reviewed multi-row CRUD, `EXPLAIN (BUFFERS, WAL)` A/B plan diffing, and result sparklines/Parquet export | W16 (Features 053-055) | Table data browser with reviewed INSERT/DELETE/batch UPDATE, baseline plan diffing, terminal histograms/sparklines, HTML/Parquet export |
| M14 Query Benchmarks, Schema Snapshots & Runbooks | Multi-iteration A/B query latency benchmarking, canonical SHA-256 schema snapshots with drift CI gates, Markdown SQL runbooks, and Material Tonal polish | W16 (Features 056-058) | Rollback-safe warmup/measured benchmark engine with regression gates, zero-row `pg_catalog` snapshot diffing, Markdown/`-- @cell` runbooks with write guards, built-in `material` theme |
| M15 Structured Values, Plan History & Fleet Health | Inspect structured cells, track query plan regressions and compare named environments | W16 (Features 059-061) | Reviewed typed edits, digest-only local plan history and bounded read-only fleet comparisons |
| M16 Editorial High-Art TUI Aesthetic & Themes | Curated Obsidian/Paper gallery palettes, elevated rail keycaps, recessed modal badges, and editorial chrome typography | W16 (Feature 062) | WCAG-verified `atelier` and `paper` themes, `Theme::keycap` / `Theme::recessed_pill`, right-aligned footer hints, Spotlight palette input strip, 14 2x showcase PNGs |
| M17 Living Surfaces | Bounded, truthful motion and depth: state first, input wins, reduced motion is stillness, safety rails never move | W16 (Feature 063) | Hard-edge theme curtain, result settle, heartbeat comet meter, static recession behind overlays, header safety capsules at every width, animated real-buffer showcase |
| M18 Tactile Craft, Truthful Motion & DevSecOps | Reproducible local security gate, cancellable safe benchmarks, SQL-aware editor/motion craft, exclusive plan bottleneck bars, and studio showcase | W16 (Feature 064) | `cargo xtask security`, EOF-safe benchmark cancel + `--allow-write`, `FormatRipple`/`NoticeSettle`/`BenchSettle`, 4.5:1 built-in contrast pins, exclusive plan self-time bars, `boot-reveal` APNG & editorial README |
| M19 Terminal Workbench Identity & Kinetic UX | Reframed terminal PostgreSQL workbench identity, gleaming boot reveal, `FocusPulse`/`TabGlide`/`PlanSweep`, live Spotlight theme previews, floating modal shadows, and 6-APNG showcase | W16 (Feature 065) | `IDENTITY_LINE` reframe + gleaming crest (`#144`), kinetic transitions + luminous curtain seam + Objects/Results/Editor polish (`#145`), live theme previews + modal shadows + Plan KPI strip (`#146`), refreshed 14 stills + 6 APNGs + hero SVGs + `README.md` |
| M20 Optimistic Cell Concurrency & Session Role Routing | Safe optimistic cell-to-UPDATE conflict detection and libpq-compatible `target_session_attrs` session routing | W16 (Feature 066) | Observed-cell `WHERE` predicate and 0-row conflict notice (`#194`), `target_session_attrs` across CLI/URI/env/profile/session bootstrap (`#193`) |
| M21 Adaptive Chords, Tab Pin/Rename & Result Snapshot Diff | 3-column `Ctrl+K` chord guide, session tab pinning/renaming, and bounded in-memory/CLI A/B result-set diffing | W16 (Feature 067) | Adaptive 1/2/3-column `render_chords` + pinned/renamable tabs (`#196`), ephemeral `PinnedResult` + `ResultDiff` overlay + offline `ignatius result-diff` (`#195`) |
| M22 Saved Query Collections & Roadmap Alignment | Single-level saved query collections, SQL header tags/descriptions, rich palette preview, offline `ignatius queries`, and reconciled docs | W16 (Feature 068) | Safe `collection/name` paths, `-- @tag:`/`-- @description:` metadata, palette search/preview, offline `ignatius queries list\|show` (`#197`), reconciled status/roadmap/compatibility/README (`#198`) |
| M23 Multi-Host Failover & Session Timeouts | Libpq-compatible multi-host/multi-port sequential failover and configurable PostgreSQL `statement_timeout` / `lock_timeout` bounds | W16 (Feature 069) | `MAX_ENDPOINTS = 16`, conservative `VerifyFull` default, per-endpoint `.pgpass`, sequential failover without post-success retry (`#199`), `statement_timeout` & `lock_timeout` across CLI/URI/profile/config and session startup (`#200`) |
| M24 SQL Editor Power Tools | Everyday SQL editor line operations, direct line jumping, and bounded UTF-8-safe literal Find & Replace | W16 (Feature 070) | `toggle-comment`, `duplicate-line`, `move-line-up`/`down`, `jump-to-line` (`#201`), in-memory Find & Replace with `MAX_FIND_MATCHES = 10_000` and atomic 1-undo Replace All (`#202`) |
| M25 Result-Grid Quick-Stats, SQL Copy & Docs Sync | Live column quick-stats, query-ready `WHERE`/`IN`/JSON copy builders, and reconciled M23-M25 documentation | W16 (Feature 071) | `ColumnQuickStats` (10,000 distinct cap, finite `f64` numerics, `toggle-column-stats`), `insert-where-clause`, `insert-in-list` (200 cap), opt-in OSC 52 `copy-row-json` (`#203`), reconciled status/roadmap/compatibility/CHANGELOG/README (`#204`) |
| M26 Session Search Path & Idle-in-Tx Timeout | Configurable PostgreSQL `idle_in_transaction_session_timeout`, configurable `search_path`, and interactive schema switching | W16 (Feature 072) | `idle_in_transaction_session_timeout` across CLI/URI/kv/profile/`[connection]`/startup (`#207`), `search_path` (`MAX_SEARCH_PATH_SCHEMAS = 32`, `quote_identifier`) + `set-search-path` interactive switcher (`#208`) |
| M27 Structured Result Filtering & Object Quick SQL | Column-aware structured result filtering, `filter-by-cell`, and safe Object-Tree quick SQL builders | W16 (Feature 073) | `result_filter` (`MAX_FILTER_TERMS = 16`, `col:val`, `col:null`, `!negation`, numeric ops, `filter-by-cell`) (`#209`), `object_sql` (`object-select-preview`, `object-count-rows`, `object-insert-template`, `object-column-list`, 200-column / 1 MiB bounds) (`#210`) |
| M28 Rich History Search/Export & Docs Sync | Offline local history search, stats, sanitized export, TUI Spotlight preview, and M26-M28 docs sync | W16 (Feature 074) | Offline `ignatius history search\|stats\|export`, `MAX_HISTORY_QUERY_LIMIT = 10_000`, `@db:`/`@env:`/`@status:` palette filters & SQL preview (`#211`), reconciled M26-M28 status/roadmap/compatibility/CHANGELOG/README |
| M29 First-Run Studio Tuner & Offline Font Setup | Guided 4-step preference tuner (`icons`, `theme`, `density`, `mouse`, `reduced-motion`) and offline Nerd Font symbols installation | W16 (Feature 075) | `ignatius setup` / `--install-font` / `--no-setup`, `SetupState` pure reducer, bundled `SymbolsNerdFontMono-Regular.ttf` (`#213`) |
| M30 Guided Command Editing & Workbench QA | Guided `psql` preparation/argument editing/removal, reviewed saved-query & snippet flows, crash-recovery slot isolation, and 40x8 workbench QA | W16 (Feature 076) | Offline `psql` name completion, `Prepare`/`Edit arguments`/`Remove`, CRLF/line-move/catalogue SQL integrity, reviewed `Save`/`Open`/`Remove`, slot-locked recovery & SIGTERM preservation (`076` `T001-T061`, `#287`) |
| M31 Interactive Transaction Controls & Savepoints | Explicit TUI transaction lifecycle (`BEGIN`/`COMMIT`/`ROLLBACK`) and named savepoint recovery without touching the editor draft | W16 (Feature 077) | `src/query/tx.rs` (`MAX_SAVEPOINTS = 64`, `MAX_SAVEPOINT_NAME_BYTES = 63`), `Session::execute_transaction_control`, `PROD` `COMMIT` review, `[sp: N]` header badge, and `ROLLBACK TO SAVEPOINT` `[TX FAILED]` recovery |
| M32 SQL Statement Outline & Quick Jump | Strictly offline, bounded Spotlight SQL statement outline with `-- @name:` labels, advisory impact badges, and zero-mutation cursor jumping | W16 (Feature 078) | `src/query/outline.rs` (`MAX_OUTLINE_BYTES = 1_048_576`, `MAX_OUTLINE_STATEMENTS = 500`), `statement-outline`, `Purpose::StatementOutline`, Spotlight SQL preview, and `40x8` list degradation |
| M33 Result Copy Markdown/CSV & Row Insert | Offline single-row `INSERT` SQL builder plus RFC 4180 CSV and GFM Markdown row/table copy builders via opt-in OSC 52 review | W16 (Feature 079) | `src/query/copy_sql.rs` (`MAX_MARKDOWN_COPY_ROWS = 200`, `MAX_COPY_SQL_BYTES = 1 MiB`), `insert-row-sql`, `copy-row-csv`, `copy-row-markdown`, `copy-table-markdown` |
| M34 Live Session Timeout & Read-Only Controls | Interactive live `statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout`, and autocommit `READ ONLY` / `READ WRITE` switching | W16 (Feature 080) | `SessionTimeoutKind`, `Session::set_session_timeout`, `Session::set_session_read_only`, `set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`, `toggle-read-only` (`PROD` review) |
| M35 Statement-Level Editor Transforms | Strictly offline single-statement format, comment toggle, `WITH base` CTE wrap, and opt-in OSC 52 statement copy | W16 (Feature 081) | `src/query/statement_ops.rs` (`MAX_STATEMENT_OP_BYTES = 1 MiB`), `format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, `copy-statement-sql` |
| M36 Live Transaction Isolation & Session Details | Autocommit session/transaction isolation pickers with `SHOW` read-back, elevated `[iso: RR\|SER]` header badge, and enriched `Connection details` | W16 (Feature 082) | `IsolationLevel`, `TxOperation::BeginWithIsolation`, `Session::set_session_isolation`, `set-session-isolation`, `begin-transaction-isolation`, `Backend`/`Transaction`/`Isolation` rows |
| M37 Object Quick UPDATE, DELETE & Qualified Name | Offline parameterized Object Tree `UPDATE`/`DELETE` templates (PK-guarded or safe `false`), qualified `"schema"."object"` insert, and opt-in OSC 52 copy | W16 (Feature 083) | `src/query/object_sql.rs`, `object-update-template`, `object-delete-template`, `object-insert-name`, `object-copy-name`, `CopyKind::ObjectQualifiedName` |
| M38 Result Table CSV/JSON & VALUES CTE | Offline visible-table CSV/JSON copy, column values copy via opt-in OSC 52 review, and single-undo `WITH sample AS (VALUES ...)` CTE insertion | W16 (Feature 084) | `src/query/copy_sql.rs` (`MAX_TABLE_COPY_ROWS = 200`), `copy-table-csv`, `copy-table-json`, `copy-column-values`, `insert-values-cte`, `CopyKind::{TableCsv, TableJson, ColumnValues}` |
| M39 Live Session TimeZone & Application Name | Validated interactive `TimeZone` (`<= 128B`) and `application_name` (`<= 63B`) updates/resets with `pg_catalog.set_config`, `SHOW` read-back, and `Connection details` rows | W16 (Feature 085) | `parse_timezone_input`, `validate_application_name_input`, `Session::set_session_timezone`, `Session::set_application_name`, `set-session-timezone`, `set-application-name` |
| M40 Result Grid Navigation & Quick Controls | Zero-SQL searchable column jumping (`jump-to-column`), 1-based visible row jumping (`jump-to-row`), and bindable `sort-result-column`, `toggle-freeze-column`, and `reset-result-view` actions | W16 (Feature 086) | `MAX_COLUMN_JUMP_ENTRIES = 512`, `parse_row_jump`, `column_jump_preview`, `Purpose::ResultColumnJump`, `NamePurpose::JumpToResultRow`, and zero-effect Result grid controls |
| M41 Editor Buffer Switcher & Statement Nav | Searchable multi-tab switcher (`switch-buffer`), scratch duplication (`duplicate-buffer`), pinned-safe `close-other-buffers`, lexer `next-statement`/`prev-statement`, and single-undo `delete-line` | W16 (Feature 087) | `BufferManager::{switch_to_id, duplicate_active, close_others}`, `next_statement_start`/`prev_statement_start`, `Editor::delete_line`, `Purpose::EditorBuffers` |
| M42 Live Session Role & work_mem Controls | Live interactive `SET ROLE` / `RESET ROLE` (`set-session-role`) and normalized `work_mem` (`64kB..=16GB`, `set-work-mem`) with read-back and `Connection details` rows | W16 (Feature 088) | `parse_role_name_input`, `parse_work_mem_input`, `Session::set_session_role`, `Session::set_work_mem`, `Effective role` and `work_mem` rows |
| M43 Composable Result Filters & Cell Exclude | Prefix/suffix/empty/range predicates (`^`/`$`/`empty`/`min..max`) plus composable `exclude-by-cell`, `filter-column-null`, `filter-column-not-null`, and `clear-result-filter` | W16 (Feature 089) | `ColumnFilterOp` extensions, `build_cell_exclude_expression`, `build_column_null_expression`, `append_filter_term`, zero-SQL filter actions |
| M44 Object Column Analytics & Size SQL | Non-executing Object Tree column latest-rows (`object-select-latest`), distribution (`object-column-distribution`), distinct values (`object-column-distinct`), and relation size (`object-table-size`) builders | W16 (Feature 090) | `ObjectTree::selected_column_with_parent`, `build_select_latest_sql`, `build_column_distribution_sql`, `build_column_distinct_sql`, `build_relation_size_sql`, `regclass` single-quote escaping |
| M45 Statement Count Wrap, Case & Duplicate | Offline statement `SELECT count(*)` wrap (`wrap-statement-in-count`), lexer-aware keyword casing (`uppercase-statement-keywords`, `lowercase-statement-keywords`), and `duplicate-statement` | W16 (Feature 091) | `wrap_statement_in_count_at`, `uppercase_statement_keywords_at`, `lowercase_statement_keywords_at`, `duplicate_statement_at` in `src/query/statement_ops.rs` |
| M46 Result Column Visibility & Projection SQL | Zero-SQL Results column hide/show (`hide-result-column`, `show-all-result-columns`) plus single-undo quoted identifier/list drafting (`insert-result-column-name`, `insert-visible-column-list`) | W16 (Feature 092) | `GridCommand::{HideSelected, ShowAllColumns}`, `ResultGridState::show_all_columns`, `build_quoted_column_name`, `build_quoted_column_list` |
| M47 Live Session JIT & Planner Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `jit` (`set-session-jit`), `enable_seqscan` (`set-enable-seqscan`), and `max_parallel_workers_per_gather` (`set-parallel-workers`, `0..=64`) | W16 (Feature 093) | `SessionPlannerGuc`, `parse_pg_bool_guc_input`, `parse_parallel_workers_input`, `Session::set_planner_guc`, warning-styled Connection details rows |
| M48 Query Plan Navigation & Summary Copy | Local hotspot/mismatch jump (`plan-jump-hotspot`, `plan-jump-mismatch`), expand/collapse all (`plan-expand-all`, `plan-collapse-all`), and opt-in OSC 52 plan summary copy (`copy-plan-summary`) | W16 (Feature 094) | `PlanDocument::{estimate_mismatch_paths, render_summary}`, `PlanView::{jump_to_hotspot, jump_to_next_mismatch, expand_all, collapse_all}`, `CopyKind::PlanSummary` |
| M49 Object Stats, Index Usage, NULL Check & Analyze | Offline Object Tree `pg_stat_user_tables` (`object-table-stats`), `pg_stat_user_indexes` (`object-index-usage`), column NULL coverage (`object-column-null-check`), and `ANALYZE VERBOSE` (`object-analyze-template`) builders | W16 (Feature 095) | `build_table_stats_sql`, `build_index_usage_sql`, `build_column_null_check_sql`, `build_analyze_template_sql` in `src/query/object_sql.rs`, live PG verification |
| M50 Results Filter SQL, ORDER BY, Cell Literal & Stats Copy | Active Results filter to PostgreSQL `WHERE` compiler (`insert-filter-where-clause`), sort `ORDER BY` (`insert-result-order-by`), cell literal paste (`insert-cell-sql-literal`), and opt-in OSC 52 column quick-stats copy (`copy-column-stats`) | W16 (Feature 096) | `build_filter_where_clause`, `build_order_by_clause`, `build_cell_sql_literal`, `ColumnQuickStats::render_summary`, `CopyKind::ColumnStats`, live PG verification |
| M51 Statement LIMIT Toggle, Tx Wrap, Strip Comments & Minify | Offline active-statement `LIMIT 100` toggle (`toggle-statement-limit`), `BEGIN ... ROLLBACK` wrapper (`wrap-statement-in-transaction`), lexer-safe comment strip (`strip-statement-comments`), and safe one-line minify (`minify-statement`) | W16 (Feature 097) | `toggle_statement_limit_at`, `wrap_statement_in_transaction_at`, `strip_statement_comments_at`, `minify_statement_at` in `src/query/statement_ops.rs`, live PG verification |
| M52 Object Tree Controls, Duplicates, Locks & Index SQL | Offline Object Tree `object-collapse-all` / `clear-object-filter` plus duplicate values (`object-column-duplicates`), `pg_locks` (`object-table-locks`), and 63-byte-bounded `CREATE INDEX [CONCURRENTLY]` (`object-create-index-template`) builders | W16 (Feature 098) | `ObjectTree::{has_expanded_nodes, collapse_all, clear_filter}`, `build_column_duplicates_sql`, `build_table_locks_sql`, `build_create_index_template_sql`, live PG verification |
| M53 Live Session Index Scan, Join & Cost Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_indexscan`, `enable_hashjoin`, `enable_nestloop`, and `random_page_cost` (`0.1..=100.0`) with Connection details rows | W16 (Feature 099) | `SessionPlannerGuc::{EnableIndexscan, EnableHashjoin, EnableNestloop, RandomPageCost}`, `parse_random_page_cost_input`, live PG verification |
| M54 Query Plan Scan, Spill & Filter Jumps + Node Copy | Local depth-first jumps across `Seq Scan` (`plan-jump-seq-scan`), disk spills (`plan-jump-disk-spill`), and filter discards (`plan-jump-filter-discard`) plus opt-in OSC 52 node detail copy (`copy-plan-node`) | W16 (Feature 100) | `PlanDocument::{seq_scan_paths, disk_spill_paths, filter_discard_paths, render_node_detail}`, `PlanView::jump_to_next_*`, `CopyKind::PlanNode`, live PG verification |
| M55 Object Constraints, Triggers, Policies & Vacuum SQL | Non-executing Object Tree `pg_constraint` (`object-table-constraints`), `pg_trigger` (`object-table-triggers`), `pg_policies` (`object-table-policies`), and `VACUUM (VERBOSE, ANALYZE)` (`object-vacuum-template`) SQL builders | W16 (Feature 101) | `build_table_constraints_sql`, `build_table_triggers_sql`, `build_table_policies_sql`, `build_vacuum_template_sql`, live PG verification |
| M56 Results TSV, Row WHERE, JSONB Literal & IN-List Copy | Bounded TSV copy (`copy-table-tsv`), visible-column composite row `WHERE` (`insert-row-where-clause`), `'...'::jsonb` literal (`insert-row-jsonb-literal`), and column `IN (...)` OSC 52 copy (`copy-column-in-list`) | W16 (Feature 102) | `build_table_tsv`, `build_row_where_clause`, `build_row_jsonb_literal`, `CopyKind::{TableTsv, ColumnInList}`, live PG verification |
| M57 Statement EXPLAIN Toggle, Subquery/Temp-Table Wrap & Delete | Offline single-undo `EXPLAIN (ANALYZE, BUFFERS)` toggle (`toggle-statement-explain`), subquery wrap (`wrap-statement-in-subquery`), `CREATE TEMP TABLE` wrap (`wrap-statement-in-temp-table`), and isolated `delete-statement` | W16 (Feature 103) | `toggle_statement_explain_at`, `wrap_statement_in_subquery_at`, `wrap_statement_in_temp_table_at`, `delete_statement_at`, live PG verification |
| M58 Live Session Bitmap Scan, Merge Join & Memory Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_bitmapscan`, `enable_mergejoin`, `maintenance_work_mem` (`1MB..=64GB`), and `effective_cache_size` (`1MB..=1024GB`) with Connection details rows | W16 (Feature 104) | `SessionPlannerGuc::{EnableBitmapscan, EnableMergejoin, MaintenanceWorkMem, EffectiveCacheSize}`, `parse_maintenance_work_mem_input`, `parse_effective_cache_size_input`, live PG verification |
| M59 Query Plan Nested Loop, Index Scan & Parallel Jumps + Markdown Copy | Local depth-first jumps across `Nested Loop` (`plan-jump-nested-loop`), index scans (`plan-jump-index-scan`), and parallel nodes (`plan-jump-parallel`) plus opt-in OSC 52 Markdown table export (`copy-plan-markdown`) | W16 (Feature 105) | `PlanDocument::{nested_loop_paths, index_scan_paths, parallel_node_paths, render_markdown}`, `PlanView::jump_to_next_*`, `CopyKind::PlanMarkdown`, live PG verification |
| M60 Object Grants, I/O Stats, Partitions & Column Stats SQL | Non-executing Object Tree `aclexplode` grants (`object-table-grants`), `pg_statio_user_tables` I/O stats (`object-table-io-stats`), `pg_inherits` partitions (`object-table-partitions`), and `pg_stats` column planner stats (`object-column-stats`) SQL builders | W16 (Feature 106) | `build_table_grants_sql`, `build_table_io_stats_sql`, `build_table_partitions_sql`, `build_column_stats_sql`, live PG verification |
| M61 Results NDJSON, Multi-Row INSERT, ARRAY Literal & Row UPDATE SQL | Bounded NDJSON copy (`copy-table-ndjson`), multi-row `INSERT` copy (`copy-table-insert-sql`), column `ARRAY[...]` literal (`insert-column-array-literal`), and row `UPDATE` SQL (`insert-row-update-sql`) | W16 (Feature 107) | `build_table_ndjson`, `build_table_insert_sql`, `build_column_array_literal`, `build_row_update_sql`, `CopyKind::{TableNdjson, TableInsertSql}`, live PG verification |
| M62 Statement DISTINCT/RETURNING Toggles, jsonb_agg & DO Block Wrap | Offline single-undo `DISTINCT` toggle (`toggle-statement-distinct`), `RETURNING *` toggle (`toggle-statement-returning`), `jsonb_agg` wrap (`wrap-statement-in-json-agg`), and collision-safe PL/pgSQL `DO` wrap (`wrap-statement-in-do-block`) | W16 (Feature 108) | `toggle_statement_distinct_at`, `toggle_statement_returning_at`, `wrap_statement_in_json_agg_at`, `wrap_statement_in_do_block_at`, live PG verification |
| M63 Live Session Index-Only Scan, Sort, Hash Agg & Seq Cost Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_indexonlyscan`, `enable_sort`, `enable_hashagg`, and `seq_page_cost` (`0.1..=100.0`) with Connection details rows | W16 (Feature 109) | `SessionPlannerGuc::{EnableIndexonlyscan, EnableSort, EnableHashagg, SeqPageCost}`, `parse_seq_page_cost_input`, live PG verification |
| M64 Query Plan Sort, Hash & Buffer Read Jumps + JSON Copy | Local depth-first jumps across `Sort` (`plan-jump-sort`), hash nodes (`plan-jump-hash`), and buffer-reading nodes (`plan-jump-buffer-read`) plus opt-in OSC 52 structured JSON export (`copy-plan-json`) | W16 (Feature 110) | `PlanDocument::{sort_node_paths, hash_node_paths, buffer_read_paths, render_json}`, `PlanView::jump_to_next_*`, `CopyKind::PlanJson`, live PG verification |
| M65 Object Foreign Keys, Table Options, TOAST & Column Min/Max SQL | Non-executing Object Tree `pg_constraint` foreign keys (`object-table-foreign-keys`), `pg_class` options (`object-table-options`), TOAST size (`object-table-toast`), and column `min`/`max` (`object-column-minmax`) SQL builders | W16 (Feature 111) | `build_table_foreign_keys_sql`, `build_table_options_sql`, `build_table_toast_sql`, `build_column_minmax_sql`, live PG verification |
| M66 Results Row DELETE/UPSERT, Distinct Column & Row TSV Copy | Keyed single-row `DELETE` (`insert-row-delete-sql`) and `ON CONFLICT` upsert (`insert-row-upsert-sql`) drafts plus opt-in OSC 52 deduplicated column values (`copy-column-distinct-values`) and sanitized row TSV (`copy-row-tsv`) | W16 (Feature 112) | `build_row_delete_sql`, `build_row_upsert_sql`, `build_column_distinct_values`, `build_row_tsv`, `CopyKind::{RowTsv, ColumnDistinctValues}`, live PG verification |
| M67 Statement EXISTS, Temp View, Materialized CTE & FOR UPDATE Toggle | Offline single-undo `EXISTS` wrap (`wrap-statement-in-exists`), temp view wrap (`wrap-statement-in-temp-view`), materialized CTE wrap (`wrap-statement-in-materialized-cte`), and `FOR UPDATE SKIP LOCKED` toggle (`toggle-statement-for-update`) | W16 (Feature 113) | `wrap_statement_in_exists_at`, `wrap_statement_in_temp_view_at`, `wrap_statement_in_materialized_cte_at`, `toggle_statement_for_update_at`, live PG verification |
| M68 Live Session Materialize, Memoize, Incremental Sort & Join Collapse Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_material`, `enable_memoize`, `enable_incremental_sort`, and `join_collapse_limit` (`1..=1000`) with Connection details rows | W16 (Feature 114) | `SessionPlannerGuc::{EnableMaterial, EnableMemoize, EnableIncrementalSort, JoinCollapseLimit}`, `parse_join_collapse_limit_input`, live PG verification |
| M69 Query Plan CTE, Bitmap & Aggregate Jumps + CSV Copy | Local depth-first jumps across CTE/subplan (`plan-jump-cte`), bitmap scan (`plan-jump-bitmap-scan`), and aggregate/window nodes (`plan-jump-aggregate`) plus opt-in OSC 52 RFC 4180 CSV export (`copy-plan-csv`) | W16 (Feature 115) | `PlanDocument::{cte_node_paths, bitmap_scan_paths, aggregate_node_paths, render_csv}`, `PlanView::jump_to_next_*`, `CopyKind::PlanCsv`, live PG verification |
| M70 Object Indexes, Vacuum Status, Columns & Column Length Stats SQL | Non-executing Object Tree `pg_index` indexes (`object-table-indexes`), `pg_stat_user_tables` vacuum/XID age (`object-table-vacuum-status`), `pg_attribute` columns (`object-table-columns`), and column text length/empty-string stats (`object-column-length-stats`) SQL builders | W16 (Feature 116) | `build_table_indexes_sql`, `build_table_vacuum_status_sql`, `build_table_columns_sql`, `build_column_length_stats_sql`, live PG verification |
| M71 Results Column = ANY, NOT IN, VALUES CTE & Row YAML Copy | Deduplicated column `= ANY(ARRAY[...])` (`insert-column-any-clause`) and `NOT IN (...)` (`insert-column-not-in-list`) drafts plus opt-in OSC 52 visible-row `VALUES` CTE (`copy-table-values-cte`) and YAML row (`copy-row-yaml`) export | W16 (Feature 117) | `build_column_any_clause`, `build_column_not_in_list`, `build_row_yaml`, `CopyKind::{TableValuesCte, RowYaml}`, live PG verification |
| M72 Statement NOT MATERIALIZED CTE, row_number, PREPARE & ON CONFLICT Toggle | Offline single-undo `NOT MATERIALIZED` CTE wrap (`wrap-statement-in-not-materialized-cte`), `row_number() OVER ()` wrap (`wrap-statement-in-row-number`), `PREPARE` wrap (`wrap-statement-in-prepare`), and `ON CONFLICT DO NOTHING` toggle (`toggle-statement-on-conflict-do-nothing`) | W16 (Feature 118) | `wrap_statement_in_not_materialized_cte_at`, `wrap_statement_in_row_number_at`, `wrap_statement_in_prepare_at`, `toggle_statement_on_conflict_do_nothing_at`, live PG verification |
| M73 Live Session Gather Merge, Parallel Hash, Partition Pruning & From Collapse Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_gathermerge`, `enable_parallel_hash`, `enable_partition_pruning`, and `from_collapse_limit` (`1..=1000`) with Connection details rows | W16 (Feature 119) | `SessionPlannerGuc::{EnableGathermerge, EnableParallelHash, EnablePartitionPruning, FromCollapseLimit}`, `parse_from_collapse_limit_input`, live PG verification |
| M74 Query Plan Merge Join, Materialize & Append Jumps + TSV Copy | Local depth-first jumps across `Merge Join` (`plan-jump-merge-join`), `Materialize`/`Memoize` (`plan-jump-materialize`), and `Append`/`Merge Append`/`Recursive Union` (`plan-jump-append`) plus opt-in OSC 52 TSV export (`copy-plan-tsv`) | W16 (Feature 120) | `PlanDocument::{merge_join_paths, materialize_node_paths, append_node_paths, render_tsv}`, `PlanView::jump_to_next_*`, `CopyKind::PlanTsv`, live PG verification |
| M75 Object Rules, Sequences, Dependencies & Column Percentiles SQL | Non-executing Object Tree `pg_rewrite` rules (`object-table-rules`), `pg_sequence` owned/identity sequences (`object-table-sequences`), `pg_depend` dependent objects (`object-table-dependencies`), and `percentile_disc` column percentiles (`object-column-percentiles`) SQL builders | W16 (Feature 121) | `build_table_rules_sql`, `build_table_sequences_sql`, `build_table_dependencies_sql`, `build_column_percentiles_sql`, live PG verification |
| M76 Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array | Deduplicated column `<> ALL(ARRAY[...])` (`insert-column-not-any-clause`) and negated cell `WHERE` (`insert-cell-not-equal-clause`) drafts plus opt-in OSC 52 visible-table YAML sequence (`copy-table-yaml`) and row-ordered JSON array (`copy-column-json-array`) export | W16 (Feature 122) | `build_column_not_any_clause`, `build_not_where_clause`, `build_table_yaml`, `build_column_json_array`, `CopyKind::{TableYaml, ColumnJsonArray}`, live PG verification |
| M77 Statement NOT EXISTS, jsonb_pretty, EXPLAIN JSON & FETCH FIRST Ops | Offline single-undo `NOT EXISTS` wrap (`wrap-statement-in-not-exists`), `jsonb_pretty` wrap (`wrap-statement-in-json-pretty`), `EXPLAIN (FORMAT JSON)` wrap (`wrap-statement-in-explain-json`), and `FETCH FIRST 100 ROWS ONLY` toggle (`toggle-statement-fetch-first`) | W16 (Feature 123) | `wrap_statement_in_not_exists_at`, `wrap_statement_in_json_pretty_at`, `wrap_statement_in_explain_json_at`, `toggle_statement_fetch_first_at`, live PG verification |
| M78 Live Session Parallel Append, Partitionwise & GEQO Threshold Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_parallel_append`, `enable_partitionwise_join`, `enable_partitionwise_aggregate`, and `geqo_threshold` (`2..=1000`) with Connection details rows | W16 (Feature 124) | `SessionPlannerGuc::{EnableParallelAppend, EnablePartitionwiseJoin, EnablePartitionwiseAggregate, GeqoThreshold}`, `parse_geqo_threshold_input`, live PG verification |
| M79 Query Plan Limit, ModifyTable & Function Scan Jumps + YAML Copy | Local depth-first jumps across `Limit` (`plan-jump-limit`), `ModifyTable`/`LockRows` (`plan-jump-modify-table`), and `Function Scan`/`Values Scan`/`ProjectSet` (`plan-jump-function-scan`) plus opt-in OSC 52 YAML 1.2 export (`copy-plan-yaml`) | W16 (Feature 125) | `PlanDocument::{limit_node_paths, modify_table_paths, function_scan_paths, render_yaml}`, `PlanView::jump_to_next_*`, `CopyKind::PlanYaml`, live PG verification |
| M80 Object Publications, Extended Stats, Index I/O & Column Whitespace SQL | Non-executing Object Tree `pg_publication_tables` publications (`object-table-publications`), `pg_statistic_ext` extended planner statistics (`object-table-extended-stats`), `pg_statio_user_indexes` per-index buffer I/O (`object-table-index-io`), and column whitespace/non-ASCII check (`object-column-whitespace-check`) SQL builders | W16 (Feature 126) | `build_table_publications_sql`, `build_table_extended_stats_sql`, `build_table_index_io_sql`, `build_column_whitespace_check_sql`, live PG verification |
| M81 Results Cell ILIKE, Column unnest CTE, Columnar JSON & SQL Literals | Wildcard-escaped cell `ILIKE` WHERE (`insert-cell-ilike-clause`) and deduplicated column `unnest(ARRAY[...])` CTE (`insert-column-unnest-cte`) drafts plus opt-in OSC 52 columnar JSON object (`copy-table-columnar-json`) and SQL literals (`copy-column-sql-literals`) export | W16 (Feature 127) | `build_cell_ilike_clause`, `build_column_unnest_cte`, `build_table_columnar_json`, `build_column_sql_literals`, `CopyKind::{TableColumnarJson, ColumnSqlLiterals}`, live PG verification |
| M82 Statement EXPLAIN (ANALYZE, BUFFERS), Row JSON, Distinct Count & OFFSET Ops | Offline single-undo `EXPLAIN (ANALYZE, BUFFERS)` wrap (`wrap-statement-in-explain-analyze-buffers`), `to_jsonb(sub.*)` row wrap (`wrap-statement-in-row-json`), `count(DISTINCT sub.*)` wrap (`wrap-statement-in-distinct-count`), and composable `OFFSET 100` toggle (`toggle-statement-offset`) | W16 (Feature 128) | `wrap_statement_in_explain_analyze_buffers_at`, `wrap_statement_in_row_json_at`, `wrap_statement_in_distinct_count_at`, `toggle_statement_offset_at`, live PG verification |
| M83 Live Session TID Scan, Async Append, GEQO & Statistics Target Controls | Live `pg_catalog.set_config`/`RESET` with `SHOW` read-back for `enable_tidscan`, `enable_async_append`, `geqo`, and `default_statistics_target` (`1..=10000`) with Connection details rows | W16 (Feature 129) | `SessionPlannerGuc::{EnableTidscan, EnableAsyncAppend, Geqo, DefaultStatisticsTarget}`, `parse_default_statistics_target_input`, live PG verification |
| M84 Query Plan TID Scan, Window & Multi-Loop Jumps + NDJSON Copy | Local depth-first jumps across `Tid Scan`/`Tid Range Scan` (`plan-jump-tid-scan`), `WindowAgg` (`plan-jump-window`), and multi-loop (`plan-jump-multi-loop`, `Actual Loops > 1`) nodes plus opt-in OSC 52 NDJSON export (`copy-plan-ndjson`) | W16 (Feature 130) | `PlanDocument::{tid_scan_paths, window_node_paths, multi_loop_paths, render_ndjson}`, `PlanView::jump_to_next_*`, `CopyKind::PlanNdjson`, live PG verification |
| M85 Object Inheritance, Comments, Referencing Views & Case Conflicts SQL | Non-executing Object Tree `pg_inherits` inheritance (`object-table-inheritance`), `pg_description` comments (`object-table-comments`), `pg_depend`/`pg_rewrite` referencing views (`object-table-referencing-views`), and `lower(col::text)` case-conflict audit (`object-column-case-conflicts`) SQL builders | W16 (Feature 131) | `build_table_inheritance_sql`, `build_table_comments_sql`, `build_table_referencing_views_sql`, `build_column_case_conflicts_sql`, live PG verification |
| M86 Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column MD List | Wildcard-escaped cell `NOT ILIKE` WHERE (`insert-cell-not-ilike-clause`) and deduplicated column `VALUES (...)` CTE (`insert-column-values-cte`) drafts plus opt-in OSC 52 HTML table (`copy-table-html`) and Markdown bulleted list (`copy-column-markdown-list`) export | W16 (Feature 132) | `build_cell_not_ilike_clause`, `build_column_values_cte`, `build_table_html`, `build_column_markdown_list`, `CopyKind::{TableHtml, ColumnMarkdownList}`, live PG verification |
| M87 Statement EXPLAIN ANALYZE JSON, Result Checksum, Cursor & FOR SHARE | Single-statement `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` (`wrap-statement-in-explain-analyze-json`), deterministic result `md5` checksum (`wrap-statement-in-result-checksum`), transactional cursor script (`wrap-statement-in-declare-cursor`), and `FOR SHARE` row lock toggle (`toggle-statement-for-share`) | W16 (Feature 133) | `WrapKind::{ExplainAnalyzeJson, ResultChecksum, DeclareCursor}`, `toggle_statement_row_lock_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M88 Live Session Plan Cache Mode, Constraint Exclusion, Parallel Leader & Hash Mem Controls | Parameterized live session `plan_cache_mode` (`set-plan-cache-mode`), `constraint_exclusion` (`set-constraint-exclusion`), `parallel_leader_participation` (`set-parallel-leader-participation`), and `hash_mem_multiplier` (`set-hash-mem-multiplier`) controls with conditional **Connection details** rows and disconnect reset | W16 (Feature 134) | `SessionPlannerGuc::{PlanCacheMode, ConstraintExclusion, ParallelLeaderParticipation, HashMemMultiplier}`, parser/discovery/layout/update unit tests, live PG 18.7 verification |
| M89 Query Plan Subquery Scan, SetOp & LockRows Jumps + Mermaid Copy | Local depth-first jumps across `Subquery Scan` (`plan-jump-subquery-scan`), `SetOp` (`plan-jump-setop`, retaining `Command` fact), and `LockRows` (`plan-jump-lock-rows`) nodes plus opt-in OSC 52 Mermaid `flowchart TD` export (`copy-plan-mermaid`) | W16 (Feature 135) | `PlanDocument::{subquery_scan_paths, setop_node_paths, lock_rows_paths, render_mermaid}`, `PlanView::jump_to_next_*`, `CopyKind::PlanMermaid`, live PG 18.7 verification |
| M90 Object Replica Identity, Column Defaults, Bloat & Column Cardinality SQL | Non-executing Object Tree `pg_class`/`pg_index` replica identity (`object-table-replica-identity`), `pg_attribute`/`pg_attrdef` column defaults (`object-table-column-defaults`), `pg_stat_all_tables` bloat estimate (`object-table-bloat-estimate`), and distinct/selectivity cardinality audit (`object-column-cardinality`) SQL builders | W16 (Feature 136) | `build_table_replica_identity_sql`, `build_table_column_defaults_sql`, `build_table_bloat_estimate_sql`, `build_column_cardinality_sql`, live PG 18.7 verification |
| M91 Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES | NULL-safe cell `IS NOT DISTINCT FROM` (`insert-cell-is-not-distinct-clause`) and column `BETWEEN` (`insert-column-between-clause`) drafts plus opt-in OSC 52 vertical HTML row (`copy-row-html`) and standalone `VALUES` tuple (`copy-table-sql-values`) export | W16 (Feature 137) | `build_cell_is_not_distinct_clause`, `build_column_between_clause`, `build_row_html`, `build_table_sql_values`, `CopyKind::{RowHtml, TableSqlValues}`, live PG 18.7 verification |
| M92 Statement EXPLAIN VERBOSE SETTINGS, Duplicate Rows, Temp Table Drop & FOR NO KEY UPDATE | Single-statement `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)` (`wrap-statement-in-explain-verbose-settings`), duplicate-row grouping (`wrap-statement-in-duplicate-rows`), transactional `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS` (`wrap-statement-in-temp-table-drop`), and `FOR NO KEY UPDATE` row lock toggle (`toggle-statement-for-no-key-update`) | W16 (Feature 138) | `WrapKind::{ExplainVerboseSettings, DuplicateRows, TempTableDrop}`, multi-word `toggle_statement_row_lock_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M93 Live Session CPU Tuple, Parallel Setup/Tuple & JIT Above Cost Controls | Parameterized live session `cpu_tuple_cost` (`set-cpu-tuple-cost`), `parallel_setup_cost` (`set-parallel-setup-cost`), `parallel_tuple_cost` (`set-parallel-tuple-cost`), and `jit_above_cost` (`set-jit-above-cost`) controls with `-0.0` normalization, conditional **Connection details** rows, and disconnect cleanup | W16 (Feature 139) | `SessionPlannerGuc::{CpuTupleCost, ParallelSetupCost, ParallelTupleCost, JitAboveCost}`, parser/discovery/layout/update unit tests, live PG 18.7 verification |
| M94 Query Plan Values Scan, Unique & Result Jumps + Graphviz DOT Copy | Local depth-first jumps across `Values Scan` (`plan-jump-values-scan`), `Unique` (`plan-jump-unique`), and `Result` (`plan-jump-result`, retaining `One-Time Filter` fact) nodes plus opt-in OSC 52 Graphviz DOT `digraph plan` export (`copy-plan-dot`) | W16 (Feature 140) | `PlanDocument::{values_scan_paths, unique_node_paths, result_node_paths, render_dot}`, `PlanView::jump_to_next_*`, `CopyKind::PlanDot`, live PG 18.7 verification |
| M95 Object Autovacuum Thresholds, Unused Indexes, Column Grants & Column Pattern Profile SQL | Non-executing Object Tree `reloptions`/GUC autovacuum thresholds (`object-table-autovacuum-thresholds`), `pg_index`/`pg_stat_all_indexes` unused index audit (`object-table-unused-indexes`), `aclexplode(attacl)` column grants (`object-table-column-grants`), and `regexp_replace` value-shape pattern profile (`object-column-pattern-profile`) SQL builders | W16 (Feature 141) | `build_table_autovacuum_thresholds_sql`, `build_table_unused_indexes_sql`, `build_table_column_grants_sql`, `build_column_pattern_profile_sql`, live PG 18.7 verification |
| M96 Results Cell IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML | NULL-safe cell `IS DISTINCT FROM` (`insert-cell-is-distinct-clause`) and column `NOT BETWEEN` (`insert-column-not-between-clause`) drafts plus opt-in OSC 52 TOML 1.0 row (`copy-row-toml`) and `[[rows]]` array-of-tables (`copy-table-toml`) export | W16 (Feature 142) | `build_cell_is_distinct_clause`, `build_column_not_between_clause`, `build_row_toml`, `build_table_toml`, `CopyKind::{RowToml, TableToml}`, `toml::from_str` round-trips, live PG 18.7 verification |
| M97 Statement EXPLAIN ANALYZE VERBOSE, Sample Rows, Distinct Rows & FOR KEY SHARE | Single-statement `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)` (`wrap-statement-in-explain-analyze-verbose`), random 20-row sampling (`wrap-statement-in-sample-rows`), `SELECT DISTINCT *` deduplication (`wrap-statement-in-distinct-rows`), and `FOR KEY SHARE` row lock toggle (`toggle-statement-for-key-share`) | W16 (Feature 143) | `WrapKind::{ExplainAnalyzeVerbose, SampleRows, DistinctRows}`, `toggle_statement_for_key_share_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M98 Live Session CPU Index, CPU Operator & JIT Inline/Optimize Cost Controls | Live PostgreSQL session `cpu_index_tuple_cost` (`set-cpu-index-tuple-cost`), `cpu_operator_cost` (`set-cpu-operator-cost`), `jit_inline_above_cost` (`set-jit-inline-above-cost`), and `jit_optimize_above_cost` (`set-jit-optimize-above-cost`) palette controls with bounds validation, prompt prefill, Connection details display, and disconnect reset | W17 (Feature 144) | `SessionPlannerGuc::{CpuIndexTupleCost, CpuOperatorCost, JitInlineAboveCost, JitOptimizeAboveCost}`, target/discovery/keymap/layout/update unit tests, live PG 18.7 verification |
| M99 Query Plan ProjectSet, Recursive Union & WorkTable Scan Jumps + TOML Copy | Local depth-first jumps across `ProjectSet` (`plan-jump-project-set`), `Recursive Union` (`plan-jump-recursive-union`), and `WorkTable Scan` (`plan-jump-worktable-scan`) nodes plus opt-in OSC 52 TOML 1.0 document export (`copy-plan-toml`) | W17 (Feature 145) | `PlanDocument::{project_set_node_paths, recursive_union_node_paths, worktable_scan_node_paths, render_toml}`, `PlanView::jump_to_next_*`, `CopyKind::PlanToml`, live PG 18.7 verification |
| M100 Object Freeze Age, Duplicate Indexes, Unindexed FKs & Column Empty vs NULL SQL | Non-executing Object Tree XID/multixact freeze age (`object-table-freeze-age`), exact/prefix duplicate valid indexes (`object-table-duplicate-indexes`), unindexed foreign keys (`object-table-unindexed-fks`), and column NULL vs empty string vs whitespace breakdown (`object-column-empty-vs-null`) SQL builders | W17 (Feature 146) | `build_table_freeze_age_sql`, `build_table_duplicate_indexes_sql`, `build_table_unindexed_fks_sql`, `build_column_empty_vs_null_sql`, live PG 18.7 verification |
| M101 Results Cell >= and <=, Row XML & Table XML | Non-NULL cell lower/upper bounds (`insert-cell-gte-clause`, `insert-cell-lte-clause`) plus opt-in OSC 52 entity-escaped XML `<row>` (`copy-row-xml`) and bounded `<table>` (`copy-table-xml`) export | W17 (Feature 147) | `build_cell_gte_clause`, `build_cell_lte_clause`, `build_row_xml`, `build_table_xml`, `CopyKind::{RowXml, TableXml}`, live PG 18.7 verification |
| M102 Statement EXPLAIN COSTS OFF, EXPLAIN WAL, First Row & UNION ALL | Single-statement `EXPLAIN (COSTS OFF)` (`wrap-statement-in-explain-costs-off`), `EXPLAIN (ANALYZE, BUFFERS, WAL)` (`wrap-statement-in-explain-wal`), first-row `LIMIT 1` subquery wrapping (`wrap-statement-in-first-row`), and top-level `UNION` / `UNION ALL` toggling (`toggle-statement-union-all`) | W17 (Feature 148) | `WrapKind::{ExplainCostsOff, ExplainWal, FirstRow}`, `toggle_statement_union_all_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M103 Live Session Min Parallel Scan Sizes, Cursor Fraction & GEQO Effort Controls | Live PostgreSQL session `min_parallel_table_scan_size` (`set-min-parallel-table-scan-size`), `min_parallel_index_scan_size` (`set-min-parallel-index-scan-size`), `cursor_tuple_fraction` (`set-cursor-tuple-fraction`), and `geqo_effort` (`set-geqo-effort`) controls with bounds validation, palette prefill, Connection details rows, and disconnect reset | W17 (Feature 149) | `SessionPlannerGuc::{MinParallelTableScanSize, MinParallelIndexScanSize, CursorTupleFraction, GeqoEffort}`, target/discovery/keymap/layout/update unit tests, live PG 18.7 verification |
| M104 Query Plan Sample Scan, Table Function Scan & Group Jumps + XML Copy | Local depth-first jumps across `Sample Scan` (`plan-jump-sample-scan`, retaining `Sampling Method`), `Table Function Scan` (`plan-jump-table-function`, retaining `Table Function Name`), and `Group` (`plan-jump-group`) nodes plus opt-in OSC 52 entity-escaped XML export (`copy-plan-xml`) | W17 (Feature 150) | `PlanDocument::{sample_scan_paths, table_function_scan_paths, group_node_paths, render_xml}`, `PlanView::jump_to_next_*`, `CopyKind::PlanXml`, live PG 18.7 verification |
| M105 Object Invalid Indexes, HOT Updates, Column Storage & Column Non-ASCII SQL | Non-executing Object Tree invalid/unready/dead index audit (`object-table-invalid-indexes`), HOT update ratio & `reloptions` audit (`object-table-hot-updates`), per-column TOAST storage/compression/alignment audit (`object-table-column-storage`), and column non-ASCII audit (`object-column-non-ascii`) SQL builders | W17 (Feature 151) | `build_table_invalid_indexes_sql`, `build_table_hot_updates_sql`, `build_table_column_storage_sql`, `build_column_non_ascii_sql`, live PG 18.7 verification |
| M106 Results Cell > and <, Row SQL VALUES & Table ASCII Box | Non-NULL cell strict lower/upper bounds (`insert-cell-gt-clause`, `insert-cell-lt-clause`) plus opt-in OSC 52 single-row SQL `VALUES (...)` tuple (`copy-row-sql-values`) and bounded plain ASCII box table (`copy-table-ascii`) export | W17 (Feature 152) | `build_cell_gt_clause`, `build_cell_lt_clause`, `build_row_sql_values`, `build_table_ascii`, `CopyKind::{RowSqlValues, TableAscii}`, live PG 18.7 verification |
| M107 Statement EXPLAIN YAML, No Timing, EXPLAIN XML & NOWAIT | Single-statement `EXPLAIN (FORMAT YAML)` (`wrap-statement-in-explain-yaml`), `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` (`wrap-statement-in-explain-no-timing`), `EXPLAIN (FORMAT XML)` (`wrap-statement-in-explain-xml`), and `NOWAIT` row-lock modifier toggling (`toggle-statement-nowait`) | W17 (Feature 153) | `WrapKind::{ExplainYaml, ExplainNoTiming, ExplainXml}`, `toggle_statement_nowait_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M108 Live Session JIT Expressions, Tuple Deforming, GEQO Selection Bias & Seed Controls | Live PostgreSQL session `jit_expressions` (`set-jit-expressions`), `jit_tuple_deforming` (`set-jit-tuple-deforming`), `geqo_selection_bias` (`set-geqo-selection-bias`), and `geqo_seed` (`set-geqo-seed`) controls with bounds validation, palette prefill, Connection details rows, and disconnect reset | W17 (Feature 154) | `SessionPlannerGuc::{JitExpressions, JitTupleDeforming, GeqoSelectionBias, GeqoSeed}`, target/discovery/keymap/layout/update unit tests, live PG 18.7 verification |
| M109 Query Plan Memoize, Incremental Sort & SubPlan Jumps + HTML Copy | Local depth-first jumps across `Memoize` (`plan-jump-memoize`, retaining `Cache Overflows`), `Incremental Sort` (`plan-jump-incremental-sort`, retaining `Presorted Key`), and `SubPlan` / `InitPlan` (`plan-jump-subplan`) nodes plus opt-in OSC 52 HTML `<table>` export (`copy-plan-html`) | W17 (Feature 155) | `PlanDocument::{memoize_paths, incremental_sort_paths, subplan_paths, render_html}`, `PlanView::jump_to_next_*`, `CopyKind::PlanHtml`, live PG 18.7 verification |
| M110 Object Not-Valid Constraints, Disabled Triggers, Seq vs Idx Scans & Column Rare Values SQL | Non-executing Object Tree `NOT VALID` constraints audit (`object-table-not-valid-constraints`), disabled/replica/always trigger audit (`object-table-disabled-triggers`), sequential vs index scan ratio (`object-table-seq-vs-idx-scans`), and least-frequent column values (`object-column-rare-values`) SQL builders | W17 (Feature 156) | `build_table_not_valid_constraints_sql`, `build_table_disabled_triggers_sql`, `build_table_seq_vs_idx_scans_sql`, `build_column_rare_values_sql`, live PG 18.7 verification |
| M111 Results Cell LIKE and NOT LIKE, Row ASCII Box & Table psql Export | Non-NULL non-empty cell case-sensitive `LIKE` / `NOT LIKE` predicates (`insert-cell-like-clause`, `insert-cell-not-like-clause`) plus opt-in OSC 52 single-row vertical ASCII box (`copy-row-ascii`) and bounded classic `psql` aligned table (`copy-table-psql`) export | W17 (Feature 157) | `build_cell_like_clause`, `build_cell_not_like_clause`, `build_row_ascii`, `build_table_psql`, `CopyKind::{RowAscii, TablePsql}`, live PG 18.7 verification |
| M112 Statement EXPLAIN Summary, Settings, Verbose & SKIP LOCKED | Single-statement `EXPLAIN (SUMMARY ON)` (`wrap-statement-in-explain-summary`), `EXPLAIN (SETTINGS ON)` (`wrap-statement-in-explain-settings`), `EXPLAIN (VERBOSE)` (`wrap-statement-in-explain-verbose`), and `SKIP LOCKED` row-lock modifier toggling (`toggle-statement-skip-locked`) | W17 (Feature 158) | `WrapKind::{ExplainSummary, ExplainSettings, ExplainVerbose}`, `toggle_statement_skip_locked_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M113 Live Session Synchronous Commit, Bytea Output, IntervalStyle & Extra Float Digits Controls | Live PostgreSQL session `synchronous_commit` (`set-synchronous-commit`), `bytea_output` (`set-bytea-output`), `intervalstyle` (`set-intervalstyle`), and `extra_float_digits` (`set-extra-float-digits`) controls with enum/integer validation, palette prefill, Connection details rows, and disconnect reset | W17 (Feature 159) | `SessionPlannerGuc::{SynchronousCommit, ByteaOutput, IntervalStyle, ExtraFloatDigits}`, target/discovery/keymap/layout/update unit tests, live PG 18.7 verification |
| M114 Query Plan Index-Only Scan, Gather & Merge Append Jumps + ASCII Copy | Local depth-first jumps across `Index Only Scan` (`plan-jump-index-only-scan`, retaining `Heap Fetches`), `Gather` / `Gather Merge` (`plan-jump-gather`, retaining `Single Copy`), and `Merge Append` (`plan-jump-merge-append`) nodes plus opt-in OSC 52 fixed-width ASCII box table export (`copy-plan-ascii`) | W17 (Feature 160) | `PlanDocument::{index_only_scan_paths, gather_paths, merge_append_paths, render_ascii}`, `PlanView::jump_to_next_*`, `CopyKind::PlanAscii`, live PG 18.7 verification |
| M115 Object Check Constraints, DML Activity, Column Collations & Top Lengths SQL | Non-executing Object Tree `CHECK` constraints audit (`object-table-check-constraints`), DML insert/update/delete activity (`object-table-dml-activity`), per-column collation metadata (`object-table-column-collations`), and longest column values (`object-column-top-lengths`) SQL builders | W17 (Feature 161) | `build_table_check_constraints_sql`, `build_table_dml_activity_sql`, `build_table_column_collations_sql`, `build_column_top_lengths_sql`, live PG 18.7 verification |
| M116 Results Cell Prefix & Suffix LIKE and psql Expanded Export | Non-NULL non-empty cell case-sensitive prefix & suffix `LIKE` predicates (`insert-cell-prefix-clause`, `insert-cell-suffix-clause`) plus opt-in OSC 52 single-row (`copy-row-psql-expanded`) and bounded multi-row (`copy-table-psql-expanded`) `psql \x` expanded export | W17 (Feature 162) | `build_cell_prefix_clause`, `build_cell_suffix_clause`, `build_row_psql_expanded`, `build_table_psql_expanded`, `CopyKind::{RowPsqlExpanded, TablePsqlExpanded}`, live PG 18.7 verification |
| M117 Statement EXPLAIN BUFFERS, Column NULL Profile, INTERSECT ALL & EXCEPT ALL | Single-statement `EXPLAIN (BUFFERS)` (`wrap-statement-in-explain-buffers`), `json_each(to_json(sub.*))` per-column `NULL` profile (`wrap-statement-in-column-nulls`), top-level `INTERSECT` / `INTERSECT ALL` toggling (`toggle-statement-intersect-all`), and top-level `EXCEPT` / `EXCEPT ALL` toggling (`toggle-statement-except-all`) | W17 (Feature 163) | `WrapKind::{ExplainBuffers, ColumnNulls}`, `toggle_set_op_all_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M118 Live Session Client Messages, Quote Identifiers, Check Function Bodies & Row Security Controls | Live PostgreSQL session `client_min_messages` (`set-client-min-messages`), `quote_all_identifiers` (`set-quote-all-identifiers`), `check_function_bodies` (`set-check-function-bodies`), and `row_security` (`set-row-security`) controls with enum/boolean validation, palette prefill, Connection details rows, and disconnect reset | W17 (Feature 164) | `SessionPlannerGuc::{ClientMinMessages, QuoteAllIdentifiers, CheckFunctionBodies, RowSecurity}`, target/discovery/keymap/layout/update unit tests, live PG 18.7 verification |
| M119 Query Plan Anti Join, Semi Join & Outer Join Jumps + Tree Copy | Local depth-first jumps across Anti Join (`plan-jump-anti-join`), Semi Join (`plan-jump-semi-join`), and Outer Join (`plan-jump-outer-join`) nodes retaining `Join Type` in `DISPLAY_FACTS`, plus opt-in OSC 52 indented ASCII tree export (`copy-plan-tree`) | W17 (Feature 165) | `PlanNode::{is_anti_join, is_semi_join, is_outer_join}`, `PlanDocument::{anti_join_paths, semi_join_paths, outer_join_paths, render_tree}`, `PlanView::jump_to_next_*`, `CopyKind::PlanTree`, live PG 18.7 verification |
| M120 Object Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL | Non-executing Object Tree `EXCLUDE` constraints audit (`object-table-exclusion-constraints`), generated/identity columns audit (`object-table-generated-columns`), partial/expression indexes audit (`object-table-partial-indexes`), and 3-char prefix distribution (`object-column-prefix-distribution`) SQL builders | W17 (Feature 166) | `build_table_exclusion_constraints_sql`, `build_table_generated_columns_sql`, `build_table_partial_indexes_sql`, `build_column_prefix_distribution_sql`, live PG 18.7 verification |
| M121 Results Cell Case-Insensitive Prefix & Suffix ILIKE and COPY FROM STDIN Export | Non-NULL non-empty cell case-insensitive prefix & suffix `ILIKE` predicates (`insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`) plus opt-in OSC 52 single-row (`copy-row-copy-stdin`) and bounded multi-row (`copy-table-copy-stdin`) `COPY ... FROM STDIN;` text export | W17 (Feature 167) | `build_cell_iprefix_clause`, `build_cell_isuffix_clause`, `build_row_copy_stdin`, `build_table_copy_stdin`, `CopyKind::{RowCopyStdin, TableCopyStdin}`, live PG 18.7 verification |
| M122 Statement DDL Safety Toggles | Single-statement, offline toggles for `CONCURRENTLY` (`toggle-statement-concurrently`), `NOT VALID` (`toggle-statement-not-valid`), `IF EXISTS` (`toggle-statement-if-exists`), and `IF NOT EXISTS` (`toggle-statement-if-not-exists`) that refuse shapes they do not list | W17 (Feature 168) | `toggle_statement_{concurrently,not_valid,if_exists,if_not_exists}_at`, statement/discovery/update unit tests, live PG 18.7 verification |
| M123 Live Session Date Style, Maintenance Workers, IO Concurrency & Vacuum Delay Controls | Session settings are refused while a transaction is open; live `DateStyle` input order (`set-datestyle-order`), `max_parallel_maintenance_workers` (`set-parallel-maintenance-workers`), `effective_io_concurrency` (`set-effective-io-concurrency`) and `vacuum_cost_delay` (`set-vacuum-cost-delay`) controls with validation, prefill, Connection details rows and disconnect reset | W17 (Feature 169) | Target/discovery/keymap/layout/update unit tests, live PG 18.7 verification |
| M124 Query Plan Diagnostic Jumps | Local depth-first jumps to nodes with heap fetches (`plan-jump-heap-fetches`), lossy bitmap heap blocks (`plan-jump-lossy-bitmap`), worker shortfall (`plan-jump-worker-shortfall`) and never-executed nodes (`plan-jump-never-executed`), from `EXPLAIN ANALYZE` facts only | W17 (Feature 170) | Plan/view/discovery/update unit tests, live PG 18.7 verification |
| M125 Object Tree Sample, Column Index, Visibility Map & Time Bucket SQL | Non-executing Object Tree block sample (`object-select-sample`), indexes using a column (`object-column-indexes`), visibility map estimate (`object-table-visibility-map`) and rows-per-day buckets (`object-column-time-buckets`) SQL builders | W17 (Feature 171) | Builder/discovery/reducer unit tests, live PG 18.7 verification |
| M126 Results Table Upsert, Typed VALUES CTE & CREATE TABLE Exports | Opt-in OSC 52 keyed upsert (`copy-table-upsert-sql`), server-typed `VALUES` CTE (`copy-table-typed-values-cte`) and result shape `CREATE TABLE` (`copy-table-create-table-sql`) exports that name source columns through the column mapper | W17 (Feature 172) | Builder/review/discovery/reducer unit tests, live PG 18.7 verification |

M9 is delivered in source as of 2026-11-12: Features 041, 042 and 043 are
implemented, and each carries focused and full verification recorded in
`docs/status/archive/2026-11.md`. Native hand use, screen-reader use and live terminal resize
remain evidence gaps under M1/M2 rather than M9 source work.

M10 is delivered in source as of 2026-11-12: the linter, migration runner and
documentation generator are implemented and covered by focused and full gates.
The milestone is deliberately CLI-first because those are jobs a team performs
in a repository or release pipeline, not only inside a terminal session.

M11 is delivered in source as of 2026-11-12: Features 047, 048 and 049 are
implemented and carry focused and full verification in `docs/status/archive/2026-11.md` Wave 37.

- **`047-restore-drills`** [Implemented]: `ignatius restore-drill` restores an
  archive into a scratch database created from `TEMPLATE template0`, compares
  user relation counts with the source, never restores into the source, and
  follows an explicit keep/drop retention policy. Production targets require
  `--allow-production`; `--dry-run` shows the plan with credentials redacted.
- **`048-partition-lifecycle`** [Implemented]: `ignatius partition status`
  reports range, list and hash partition sets within fixed bounds, and
  `ignatius partition plan` emits reviewed aligned DDL with overlap refusal and
  optional expiry. It has no apply command; reviewed SQL is applied through the
  migration ledger.
- **`049-retention-and-growth-audit`** [Implemented]: `ignatius growth` is a
  read-only, catalog-statistics audit for sequence exhaustion, vacuum debt and
  partitioning candidates, bounded to 200 relations and 200 sequences.

M12 is delivered in source as of 2026-11-18: Features 050, 051 and 052 are
implemented and recorded in `docs/status/archive/2026-11.md` Wave 39.

- **`050-psql-metacommands-and-watch-mode`** [Implemented]: Interactive TUI and
  headless `-c` backslash meta-commands (`\d`, `\d+`, `\dt`, `\dt+`, `\dv`,
  `\dm`, `\di`, `\ds`, `\dn`, `\du`, `\dg`, `\df`, `\dx`, `\l`, `\l+`,
  `\conninfo`, `\x`, `\timing`, `\?`/`\h`) plus a bounded `[1..3600]s` / 1000
  iteration `\watch` polling loop (`Ctrl+K :` / `stop-watch`) with explicit
  `\!` shell-escape refusal.
- **`051-logical-replication-and-slot-manager`** [Implemented]: Bounded
  inspection of `pg_publication`, `pg_subscription` (redacted `conninfo`), and
  `pg_replication_slots` WAL retention risks via `ignatius replication` and
  `Ctrl+K #` (`logical-replication`) with reviewed SQL insertion.
- **`052-server-config-hba-and-infra-catalog`** [Implemented]: Bounded
  inspection of `pg_settings`, `pg_hba_file_rules` risk classification,
  `pg_available_extensions`, `pg_tablespace`, and FDW/foreign servers (masked
  options) via `ignatius cluster` and `Ctrl+K @` (`cluster-config`).

M13 is delivered in source as of 2026-11-18: Features 053, 054 and 055 are
implemented and recorded in `docs/status/archive/2026-11.md` Wave 40.

- **`053-live-data-browser-and-batch-crud`** [Implemented]: Keyset-paginated
  table browsing (`ignatius browse`, `Ctrl+K _` / `data-browser`) using tuple
  cursors bounded at 500 rows/page, plus reviewed transactional `INSERT`,
  `UPDATE`, and `DELETE` synthesis refusing keyless writes.
- **`054-explain-buffers-wal-and-plan-diff`** [Implemented]: Rollback-safe
  `EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS, FORMAT JSON)` telemetry extractor
  and A/B plan comparison engine (`ignatius plan-diff`, `Ctrl+K /` / `plan-diff`).
- **`055-result-analytics-and-rich-exports`** [Implemented]: Zero-query column
  statistics, p50/p95, histograms, and sparklines (`Ctrl+K $` / `result-analytics`)
  plus dependency-free HTML and streaming Apache Parquet exports (`ignatius analytics`,
  `Ctrl+K e`).

M14 is delivered in source as of 2026-11-19: Features 056, 057 and 058 plus the
built-in `material` theme and Material 3 quiet-precision polish are implemented
and recorded in `docs/status/archive/2026-11.md` Wave 41.

- **`056-query-benchmarks-and-regression-suite`** [Implemented]: Warmup-separated
  multi-iteration query benchmark engine (`DEFAULT_WARMUP_RUNS = 2`,
  `DEFAULT_MEASURED_RUNS = 10`) with Welford mean/stddev, `p50`/`p95`/`p99`
  percentiles, `qps`, 12-bucket latency sparklines, rollback-safe `BEGIN`/`ROLLBACK`
  per-iteration isolation, and A/B regression gate (`ignatius bench`,
  `Ctrl+K '` / `query-bench`).
- **`057-schema-snapshots-and-drift-guard`** [Implemented]: Bounded zero-row-read
  `pg_catalog` snapshot capture and deterministic lowercase SHA-256
  `fingerprint_sha256` across PostgreSQL 14-18, plus `Breaking`/`Warning`/`Info`
  drift diffing with configurable fail thresholds (`ignatius snapshot capture|check`,
  `Ctrl+K "` / `schema-snapshot`).
- **`058-interactive-sql-notebook-runner`** [Implemented]: Markdown fenced SQL
  runbook parser (`-- @name:`, `-- @readonly`, `-- @expect-rows:`) and local
  `-- @cell` buffer splitter with `classify_all` write guards, offline `--dry-run`
  planning, and Markdown/JSON/plain/table reports (`ignatius runbook`,
  `Ctrl+K ?` / `sql-runbook`).

M15 has three source specifications and their accompanying evidence tasks.

- [059 Structured Type and JSONB Inspector](../../specs/059-structured-type-and-jsonb-inspector/spec.md)
  extends Cell Detail with navigation, a raw view and reviewed editing.
- [060 Query Plan History and Regression Timeline](../../specs/060-query-plan-history-and-regression-timeline/spec.md)
  records local observations across index and schema changes.
- [061 Multi-Target Environment Diff and Fleet Health](../../specs/061-multi-target-environment-diff-and-fleet-health/spec.md)
  compares one baseline and up to three candidate profiles with read-only probes.

M16 (`062-editorial-tui-aesthetic-and-atelier-themes`) is delivered in source as
of 2026-11-21:

- [062 Editorial TUI Aesthetic & Atelier/Paper Themes](../../specs/062-editorial-tui-aesthetic-and-atelier-themes/spec.md)
  adds the WCAG-verified `atelier` dark and `paper` light built-in themes,
  `Theme::keycap` and `Theme::recessed_pill` elevation styles, refined editorial
  pane headers, footer hint alignment, Spotlight command palette strip, hairline
  modal separators, width-aware modal capsule bars, and updated 2x showcase
  visuals.

M17 (`063-living-surfaces-and-truthful-motion`) is delivered in source as of
2026-11-24 (#131, #133, #134, #135):

- [063 Living Surfaces and Truthful Motion](../../specs/063-living-surfaces-and-truthful-motion/spec.md)
  adds a pure motion core with a separate 33 ms cadence that runs only while a
  transition is active, a hard-edge theme curtain whose rails change first, a
  result settle on the status word, a heartbeat comet that never implies
  progress, static workbench recession behind blocking overlays, footer keys
  that belong to the open overlay, header safety capsules that survive every
  width, and deterministic animated captures rendered from real widget buffers.
  The focus sweep and overlay arrival fade were specified and then cut after
  design review, because they fired too often to earn their motion.
  The benchmark overlay's unguarded `m` re-run and the `EXPLAIN ANALYZE`
  classification gap, both found during review, were fixed on 2026-11-24.
  M18 delivered running benchmark cancellation in PR #139.

M18 (`064-tactile-craft-motion-and-devsecops`) is delivered in source as of
2026-11-24 (#138-#143):

- [064 Tactile Craft, Truthful Motion, and DevSecOps Hardening](../../specs/064-tactile-craft-motion-and-devsecops/spec.md)
  delivers the reproducible `cargo xtask security` local gate and workflow
  sidecar/AGENTS hygiene contracts (#138, #140), EOF-drained and gate-safe
  benchmark cancellation plus `ignatius bench --allow-write` production
  gating (#139), `FormatRipple` / `NoticeSettle` / `BenchSettle`, SQL-aware
  matching bracket highlighting, hairline scrollbars, inline sort chevrons,
  and `>= 4.5:1` contrast pins across all seven built-in palettes (#141),
  exclusive self-time query plan bottleneck scoring with proportional 5-cell
  micro-bars, palette SQL preview cards and scroll thumbs, and studio modal
  headers/deltas (#142), alongside refreshed showcase stills, the `boot-reveal`
  APNG, elevated hero SVGs, and editorial `README.md`.

M19 (`065-terminal-workbench-identity-and-kinetic-ux`) is delivered in source
as of 2026-11-25 (PRs #144-#147). Feature 065 T009 records local verification
and the merged revision's hosted CI and CodeQL. The W05 baseline covers plain
and verified TLS on PostgreSQL 14-18 and a real Linux Unix socket. Native
hand use and the exact release-candidate gates remain open.
[Feature 065 tasks](../../specs/065-terminal-workbench-identity-and-kinetic-ux/tasks.md) and
[current evidence](../status/archive/2026-11.md#wave-71---roadmap-evidence-and-resource-boundaries---25-november-2026).

M20 (`066-optimistic-cell-concurrency-and-session-routing`) is delivered in
source on `main` as of 2026-11-26 (PR #193 `7d68ed5` and PR #194 `759f4f9`):

- [066 Optimistic Cell Concurrency and Session Role Routing](../../specs/066-optimistic-cell-concurrency-and-session-routing/spec.md)
  guards ordinary cell-to-`UPDATE` edits (`Ctrl+K u`) with `IS NULL` or
  bytewise `pg_catalog.format('%s', ...)` `C`-collation predicates using
  secret-bound `:__ignatius_old_value` and truthful `Some(0)` conflict notices
  without retrying (#194), and adds libpq-compatible `target_session_attrs`
  (`any`, `read-write`, `read-only`, `primary`, `standby`) across CLI, URI/kv,
  `pg_service.conf`, `PGTARGETSESSIONATTRS`, TOML profiles, `doctor`, and
  `Session::bootstrap()` using `transaction_read_only` and
  `pg_is_in_recovery()` without silent retry or downgrade (#193). Recorded in
  [Wave 116](../status/archive/2026-11.md#wave-116---m20-optimistic-cell-concurrency-guard-and-target_session_attrs-routing---26-november-2026).

M21 (`067-multi-column-chords-tabs-and-result-diff`) is delivered in source on
`main` as of 2026-11-26 (PR #195 `e28dfbb` and PR #196 `7c4cd15`):

- [067 Adaptive Multi-Column Chords, Tab Pinning/Renaming, and Result Snapshot Diffing](../../specs/067-multi-column-chords-tabs-and-result-diff/spec.md)
  adds adaptive 1/2/3-column layout to `render_chords` so all 58 `Ctrl+K`
  chords stay legible at `120x30+` in Unicode and ASCII alongside session buffer
  pinning (`Ctrl+K 9`) and renaming (`Ctrl+K 0`) with close refusal notices and
  exact tab hit-testing (#196), plus strictly in-memory `PinnedResult` snapshots
  (`pin-result`), the interactive `ResultDiff` A/B overlay (`compare-result`)
  with `SchemaDelta`, `Keyed` vs explicit `Positional` alignment, and offline
  `ignatius result-diff` (#195). Recorded in
  [Wave 117](../status/archive/2026-11.md#wave-117---m21-adaptive-multi-column-chords-tab-pinning-and-result-snapshot-diffing---26-november-2026).

M22 (`068-saved-query-collections-and-roadmap-alignment`) is delivered in source
on `main` as of 2026-11-27 (PR #197 `3111f0e` and PR #198 `ad14f6a`):

- [068 Saved Query Collections, Tag Metadata, Offline CLI, and Roadmap Alignment](../../specs/068-saved-query-collections-and-roadmap-alignment/spec.md)
  adds single-level `collection/name` folders under `queries_dir` with strict
  segment, symlink, regular-file, and 1 MiB bounds, `-- @tag:` / `-- @tags:` /
  `-- @description:` SQL header parsing, Saved Queries palette search and
  bounded SQL preview, and offline `ignatius queries list|show` (#197),
  alongside Spec-Kit, roadmap, status, compatibility, CHANGELOG, and README
  reconciliation (#198). Recorded in
  [Wave 118](../status/archive/2026-11.md#wave-118---m22-saved-query-collections-offline-cli-and-documentation-alignment---27-november-2026).

M23 (`069-multi-host-failover-and-session-timeouts`) is delivered in source on
`main` as of 2026-11-27 (PR #199 `6b159f3` and PR #200 `dc849e0`):

- [069 Multi-Host Failover and Session Timeouts](../../specs/069-multi-host-failover-and-session-timeouts/spec.md)
  adds libpq-compatible comma-separated `host`/`port` failover (`MAX_ENDPOINTS = 16`,
  bracketed IPv6, conservative `VerifyFull` default if any candidate host is
  non-local, per-endpoint `.pgpass` lookup, sequential failover alongside
  `target_session_attrs` without TLS downgrade or post-success retry, redacted
  endpoint diagnostics, and object-tree pinning in #199), plus configurable
  `statement_timeout` and `lock_timeout` (`0`, integer seconds, or
  `ms`/`s`/`m`/`h` up to 24h across CLI flags, URI/kv/service, TOML profiles,
  `[connection]` defaults, integer-millisecond `SET` startup enforcement, and
  `ConnectionPicker` / `doctor` surfaces in #200). Recorded in
  [Wave 119](../status/archive/2026-11.md#wave-119---m23-multi-host-failover-and-session-timeouts---27-november-2026).

M24 (`070-sql-editor-power-tools`) is delivered in source on `main` as of
2026-11-27 (PR #201 `d00c2a7` and PR #202 `f51f727`):

- [070 SQL Editor Power Tools](../../specs/070-sql-editor-power-tools/spec.md)
  adds UTF-8-safe, purely in-memory editor line operations (`toggle-comment`,
  `duplicate-line`, `move-line-up`, `move-line-down`, and non-mutating
  `jump-to-line` via `NamePurpose::JumpToLine` in #201) plus bounded literal
  Find & Replace (`MAX_FIND_MATCHES = 10_000`, `find-in-buffer`,
  `replace-in-buffer`, `find-next`, `find-prev`, `Alt+C`/`Alt+R`/`Alt+A`, atomic
  1-undo Replace All, buffer-switch cleanup, and `Theme`/`Token` bar and match
  highlighting in #202). Recorded in
  [Wave 120](../status/archive/2026-11.md#wave-120---m24-sql-editor-power-tools---27-november-2026).

M25 (`071-result-grid-quick-stats-sql-copy-and-docs`) is delivered in source on
`main` as of 2026-11-28 (PR #203 `de0728e` and PR 3B):

- [071 Result-Grid Quick-Stats, Query-Ready SQL & JSON Copy, and Docs Alignment](../../specs/071-result-grid-quick-stats-sql-copy-and-docs/spec.md)
  adds live column quick-stats (`ColumnQuickStats` capped at 10,000 distinct
  values with finite `f64` `NumericQuickStats`, `toggle-column-stats`, and a
  compact `Theme`/`Token` summary bar) and query-ready copy builders
  (`insert-where-clause`, `insert-in-list` capped at 200 distinct non-NULL
  values, and opt-in OSC 52 `copy-row-json` in #203), alongside M23-M25
  documentation reconciliation on `docs/m25-roadmap-and-readme-sync`. Recorded
  in [Wave 121](../status/archive/2026-11.md#wave-121---m25-result-grid-quick-stats-query-ready-sqljson-copy-and-docs-sync---28-november-2026).

M26 (`072-session-search-path-and-idle-tx-timeout`) is delivered in source on
`main` as of 2026-11-28 (PR #207 `6c3fdc0` and PR #208 `782a063`):

- [072 Session Search Path and Idle-in-Transaction Timeout](../../specs/072-session-search-path-and-idle-tx-timeout/spec.md)
  adds `--idle-in-transaction-session-timeout`, URI/kv/profile/`[connection]`
  configuration, and integer-millisecond startup enforcement (`#207`), plus
  configurable `search_path` (`MAX_SEARCH_PATH_SCHEMAS = 32`), `quote_identifier`
  startup/live `Session::set_search_path`, and the interactive `set-search-path`
  switcher (`#208`). Recorded in
  [Wave 122](../status/archive/2026-11.md#wave-122---m26-session-search_path-and-idle_in_transaction_session_timeout---28-november-2026).

M27 (`073-structured-result-filtering-and-object-quick-sql`) is delivered in
source on `main` as of 2026-11-28 (PR #209 `d9da4a5` and PR #210 `1b00fe4`):

- [073 Structured Result Filtering and Object Quick SQL](../../specs/073-structured-result-filtering-and-object-quick-sql/spec.md)
  adds `src/app/result_filter.rs` (`MAX_FILTER_TERMS = 16`, column predicates,
  negation, `col:null`, numeric ordering, unknown-column warning) and
  `filter-by-cell` (`#209`), plus pure quoted Object-Tree SQL builders in
  `src/query/object_sql.rs` (`object-select-preview`, `object-count-rows`,
  `object-insert-template`, `object-column-list`) with single-undo editor
  insertion and zero DB side effects (`#210`). Recorded in
  [Wave 123](../status/archive/2026-11.md#wave-123---m27-structured-result-filtering-and-object-quick-sql---28-november-2026).

M28 (`074-history-search-export-and-m26-m28-docs-sync`) is delivered in source
on `main` as of 2026-11-28 (PR #211 `b168270` and docs sync on
`docs/m28-roadmap-and-readme-sync`):

- [074 Local History Search/Export and M26-M28 Docs Sync](../../specs/074-history-search-export-and-m26-m28-docs-sync/spec.md)
  adds offline `ignatius history search|stats|export` with defense-in-depth
  credential exclusion and `redact_text` sanitization, `Palette::from_history_entries`
  Spotlight SQL preview and `@db:`/`@env:`/`@status:` filters (`#211`), and M26-M28
  documentation reconciliation. Recorded in
  [Wave 124](../status/archive/2026-11.md#wave-124---m28-offline-history-searchstatsexport-tui-preview-and-m26-m28-docs-sync---28-november-2026).

M29 (`075-first-run-studio-tuner-and-font-setup`) is delivered in source on
`main` as of 2026-11-30 (PR #213 `fe8f8b7`):

- [075 First-Run Studio Preference Tuner & Offline Font Setup](../../specs/075-first-run-studio-tuner-and-font-setup/spec.md)
  adds the 4-step interactive Studio Preference Tuner (`ignatius setup`,
  `Tune preferences`, `--no-setup` / `IGNATIUS_NO_SETUP=1`), bundled offline
  `SymbolsNerdFontMono-Regular.ttf` installation (`ignatius setup --install-font`,
  `src/platform/font.rs`), and atomic `[ui]` configuration writing. Recorded in
  [075 tasks](../../specs/075-first-run-studio-tuner-and-font-setup/tasks.md).

M30 (`076-guided-command-editing-and-workbench-qa`) is delivered in source on
`main` as of 2026-12-05 (through PR #287 `76fdec8`):

- [076 Guided Command Editing and Workbench QA](../../specs/076-guided-command-editing-and-workbench-qa/spec.md)
  delivers offline `psql` command name completion, intent-ranked **Prepare psql
  command**, caret-aware **Edit psql arguments** and repair, wrapped **Remove
  psql command**, reviewed `Save`/`Open`/`Remove` for saved queries and
  snippets, CRLF-safe editing and line moves, server-generated `INSERT` and
  64-parameter guards, crash-recovery slot ownership and Unix `SIGTERM` draft
  preservation, and 40x8 compact workbench QA (`T001-T061`). Recorded in
  [076 tasks](../../specs/076-guided-command-editing-and-workbench-qa/tasks.md)
  and [status](../status/archive/2026-12.md#find-and-confirm-guided-psql-edits-076-t061---5-december-2026).

M31 (`077-transaction-savepoints-and-tx-controls`) is delivered in source as of
2026-12-08:

- [077 Interactive Transaction Controls and Savepoints](../../specs/077-transaction-savepoints-and-tx-controls/spec.md)
  adds `begin-transaction`, `commit-transaction` (with `PROD` confirmation),
  `rollback-transaction`, `create-savepoint`, `rollback-to-savepoint`, and
  `release-savepoint` (`MAX_SAVEPOINTS = 64`, `MAX_SAVEPOINT_NAME_BYTES = 63`)
  via `src/query/tx.rs` and `Session::execute_transaction_control`, preserving
  editor drafts, retained results, and post-`BEGIN` `SET TRANSACTION` setup while
  surfacing `[sp: N]` in wide headers.

M32 (`078-sql-statement-outline-and-quick-jump`) is delivered in source as of
2026-12-08:

- [078 SQL Statement Outline and Quick Jump](../../specs/078-sql-statement-outline-and-quick-jump/spec.md)
  adds `statement-outline` (`src/query/outline.rs`, bounded at 1 MiB and 500
  statements) to list non-empty statements with `-- @name:` labels, line
  ranges, advisory keyword impacts, active-caret pre-selection, Spotlight SQL
  previews, and zero-mutation cursor jumps.

M33 (`079-result-copy-markdown-csv-and-row-insert`) is delivered in source as of
2026-12-08:

- [079 Result Copy Markdown/CSV and Row Insert SQL](../../specs/079-result-copy-markdown-csv-and-row-insert/spec.md)
  extends `src/query/copy_sql.rs` with `build_row_insert`, `build_row_csv`,
  and `build_markdown_table` (`MAX_MARKDOWN_COPY_ROWS = 200`, 1 MiB limit),
  wiring `insert-row-sql`, `copy-row-csv`, `copy-row-markdown`, and
  `copy-table-markdown` with single-undo editor insertion and value-free opt-in
  OSC 52 confirmation prompts.

M34 (`080-live-session-timeout-and-readonly-controls`) is delivered in source as
of 2026-12-08:

- [080 Live Session Timeout and Read-Only Controls](../../specs/080-live-session-timeout-and-readonly-controls/spec.md)
  adds live `set-statement-timeout`, `set-lock-timeout`,
  `set-idle-in-tx-timeout`, and autocommit `toggle-read-only` controls with
  server read-back, stale-generation guards, and explicit `[PROD]` review before
  disabling read-only safety.

M35 (`081-statement-editor-transforms`) is delivered in source as of 2026-12-08:

- [081 Statement-Level Editor Transforms](../../specs/081-statement-editor-transforms/spec.md)
  adds `src/query/statement_ops.rs` (`MAX_STATEMENT_OP_BYTES = 1 MiB`) and wires
  `format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, and
  opt-in OSC 52 `copy-statement-sql` cleanly offline with single-undo edits and
  neighbor/CRLF preservation.

```mermaid
flowchart LR
    %% Planning dependencies, not a runtime deployment.
    %% Assumption: the intended 012-024 feature scope remains accepted.
    %% Open inputs: native terminal access, controlled cloud accounts and release trust choices.
    M0["M0 Integrated source"] --> M1["M1 Correctness and platform proof"]
    M0 --> M2["M2 Daily-use acceptance"]
    Prep["W11/W13 Trust and support preparation"] --> M3["M3 Exact candidate evidence"]
    M1 --> M3
    M2 --> M3
    M3 --> M4["M4 Owner decision and authorized distribution"]
    M4 --> M5["M5 Maintenance and evidenced next slices"]
    M5 --> M6["M6 Full pgAdmin replacement parity (026-033)"]
    M6 --> M7["M7 Observability & Query Performance (034-037)"]
    M7 --> M8["M8 Data Sync, Masking & Seeding (038-040)"]
    M8 --> M9["M9 Multi-Buffer & Scratchpads (041-043)"]
    M9 --> M10["M10 Developer Workflow & CI (044-046)"]
    M10 --> M11["M11 Operational Data Lifecycle (047-049)"]
    M11 --> M12["M12 psql & Cluster/Replication Parity (050-052)"]
    M12 --> M13["M13 Live CRUD, Plan Diff & Analytics (053-055)"]
    M13 --> M14["M14 Benchmarks, Snapshots & Runbooks (056-058)"]
    M14 --> M15["M15 Structured Values, Plan History & Fleet Health (059-061)"]
    M15 --> M16["M16 Editorial TUI Aesthetic & Atelier/Paper Themes (062)"]
    M16 --> M17["M17 Living Surfaces (063)"]
    M17 --> M18["M18 Tactile Craft, Motion & DevSecOps (064)"]
    M18 --> M19["M19 Workbench Identity & Kinetic UX (065)"]
    M19 --> M20["M20 Optimistic Cell Guard & Session Routing (066)"]
    M20 --> M21["M21 3-Col Chords, Tab Pin/Rename & Result Diff (067)"]
    M21 --> M22["M22 Saved Query Collections & Roadmap Sync (068)"]
    M22 --> M23["M23 Multi-Host Failover & Session Timeouts (069)"]
    M23 --> M24["M24 SQL Editor Power Tools (070)"]
    M24 --> M25["M25 Grid Quick-Stats, SQL/JSON Copy & Docs Sync (071)"]
    M25 --> M26["M26 Session Search Path & Idle-in-Tx Timeout (072)"]
    M26 --> M27["M27 Structured Result Filtering & Object Quick SQL (073)"]
    M27 --> M28["M28 History Search/Export & M26-M28 Docs Sync (074)"]
    M28 --> M29["M29 Studio Preference Tuner & Font Setup (075)"]
    M29 --> M30["M30 Guided Command Editing & Workbench QA (076)"]
    M30 --> M31["M31 Interactive Transaction Controls & Savepoints (077)"]
    M31 --> M32["M32 SQL Statement Outline & Quick Jump (078)"]
    M32 --> M33["M33 Result Copy Markdown/CSV & Row Insert (079)"]
    M33 --> M34["M34 Live Session Timeout & Read-Only Controls (080)"]
    M34 --> M35["M35 Statement-Level Editor Transforms (081)"]
```

## Start here

Resume at the [current next actions](../status.md#next-actions-in-order).
Use the sequence below to identify which checks a change needs to repeat.

1. **W01/W02/W04/W10:** preserve the current integration baseline, close any
   remaining asynchronous connection-envelope gaps, probe generated-write
   privacy and repair local-state confinement/recovery defects. Recheck
   `docs/status.md` and actual source before reusing recorded evidence.
2. **W02-W07 and W10:** resolve correctness, privacy, native-platform and
   resource/recovery gaps. Assign shared runtime files to one integrator;
   use isolated auth and terminal scopes where parallel work is authorized.
3. **W08-W09:** run complete terminal, accessibility, first-use and daily-use
   journeys. Feedback may begin earlier; final acceptance follows the code it
   claims to validate.
4. **W11 and W13 preparation can proceed alongside those steps.** Prepare
   concrete trust, support, naming and governance decisions before owner review.
   Proceed to W12/W14 only when their dependencies and authority exist.
5. **Feature 025 US1-US10:** source implementation (`T001-T059`) and automated
   verification are merged on `main`. Final native terminal, OSC 11,
   screen-reader and participant evidence (`W08`/`W09`) stays open until the
   named platform and journey have actually been exercised by hand.

Use full feature directory slugs in assignments. The historical `007` collision
and old broad-theme numbers are documented in the inventory; neither justifies
renaming specifications or reusing a feature ID.

## Decisions and external dependencies

| Decision or access | Required before | Preparation owner | Authority |
| --- | --- | --- | --- |
| Inventory/SBOM, signing identity/custody, provenance and retention | Live supply-chain implementation and readiness claim | W11 | ADR-0008 and Feature 008 |
| Native Windows/Linux/WSL and screen-reader access | Corresponding platform acceptance | W06-W08 | Constitution VII/IX; foundation/plain-mode open tasks |
| Controlled Entra, AWS and GCP account/database access | Corresponding vendor-auth claim | W06 | Features 011/017; compatibility provider rows |
| Private vulnerability route and hosting enforcement | Public support/distribution claims | W13 | SECURITY, release guide and actual repository settings |
| Outstanding trademark/domain and distribution audience decision | Public distribution | W13/owner | Landscape naming record; no purchase or legal clearance implied |
| Exact tag, signature, workflow dispatch, push or publication operation | That external action | W14/owner | Existing explicit session authority or concrete owner approval |

Unavailable evidence leaves its row open while independent work continues.
Do not replace a mandatory gate with an assumption or ask the owner to choose
among unspecified alternatives.

## Risks that determine priority

| Risk | Consequence | Prevention and owner |
| --- | --- | --- |
| Shared-file feature chain is integrated incorrectly | Wrong target, stale result or lost behaviour | W01 scopes ownership; W02 tests combined transitions |
| Parameter/update/refresh interactions leak or repeat work | Disclosure, wrong write or false outcome | W03 semantics and W04 privacy; no replay and explicit review |
| Provider launch differs by OS | Supported cloud route fails before connecting | W06 reproduces actual launchers and retains security boundaries |
| Automated UI tests substitute for human use | Undiscoverable actions or broken terminal state | W07-W09 native harnesses, hand use and observed journeys |
| A row cap masks unbounded individual inputs | Memory exhaustion or an unresponsive client | W10 measures values, notices, catalogue and subprocess output |
| Old evidence is reused for changed code | Unsupported release claims | W05/W12 bind claims to source/build/target and retained bytes |
| Trust/support mechanisms remain unspecified | Package cannot be released or supported | W11/W13 prepare decisions before candidate freeze |
| Scope expansion overtakes verification | Product stays implemented but unproven | Finish M0-M3; W16 requires observed need and support cost |

## After the initial delivery

W15 makes maintenance part of the product: security/dependency review,
PostgreSQL support-window review, provider compatibility, regressions and
repeatable patch releases. W16 contains conditional opportunities for deeper
PostgreSQL workflows, concurrency protection, connection options and platform
convenience. Each needs evidence of a real job, a complete specification and
the same acceptance gates. No new feature is required merely to keep the
roadmap busy.

### Delivered pgAdmin replacement parity slices (M6 / Features 026-033)

Following the user directive to deliver a complete, terminal-native replacement
for pgAdmin 4 without GUI bloat or opaque mutations, Milestone 6 defines 8
vertical slices detailed in the [pgAdmin replacement parity plan](../architecture/pgadmin-parity-plan.md):

- **`026-schema-er-diagrams`** [Implemented]: Interactive terminal ER diagram canvas
  (`Ctrl+K m`), orthogonal Unicode/Braille/ASCII edge routing, 1-hop/2-hop neighbourhood
  filtering, and deterministic Mermaid/DOT/SVG/ASCII/Unicode diagram export (`ignatius diagram`).
  Its pure `src/diagram/` engine, `pg_catalog` foreign-key graph extractor
  (`Session::schema_graph`), CLI subcommand, and interactive TUI overlay are implemented on `main`.
- **`027-deep-catalog-and-ddl-generator`** [Implemented]: Full `pg_catalog` inspection across
  indexes, constraints, triggers, sequences, enums, composite types, partitions,
  FDWs and tablespaces, with deterministic `CREATE`/`ALTER`/`DROP` DDL generation
  into the editor buffer or CLI (`ignatius ddl`). Its pure `src/ddl/` engine,
  `Session::generate_ddl` extractor, CLI subcommand, and interactive `Ctrl+K d`
  DDL overlay (with Toggle DROP and Load in Editor) are implemented on `main`.
- **`028-data-import-export-and-backup`** [Implemented]: High-throughput streaming `COPY` import/export
  for CSV, TSV, JSONL, and SQL; interactive column-mapping import wizard (`Ctrl+K <` / `import-data`)
  with transactional rollback; scriptable CLI (`ignatius import`, `ignatius export`, `ignatius backup`,
  `ignatius restore`); and subprocess-isolated `pg_dump`/`pg_restore` orchestration with credential redaction.
  Its pure `src/transfer/` engine, `Session::execute_import` and `Session::execute_export` streaming extractors,
  CLI subcommands, and interactive TUI overlay are implemented on `main`.
- **`029-server-activity-and-locks-dashboard`** [Implemented]: Live server activity monitor
  (`pg_stat_activity`, `pg_locks`, `pg_stat_database`), hierarchical blocking PID
  tree, query age/wait event tracking, and guarded `pg_cancel_backend`/`pg_terminate_backend`
  actions with explicit multi-step review. Its pure `src/activity/` engine,
  `Session::server_activity` extractor, `ignatius activity` CLI subcommand, and interactive
  `Ctrl+K j` (`server-activity`) TUI dashboard overlay are implemented on `main`.
- **`030-visual-schema-designer-and-migrations`** [Implemented]: Form-driven TUI builder for tables,
  columns, indexes and constraints with live DDL preview; dual-environment schema
  diffing; and deterministic transactional migration script generation (`BEGIN; ... COMMIT;`).
  Its pure `src/migration/` engine, `Session::schema_snapshot` and `Session::schema_diff` extractors,
  `ignatius diff` CLI subcommand, and interactive `Ctrl+K k` (`schema-diff`) TUI overlay
  are implemented on `main`.
- **`031-roles-privileges-and-rls-auditor`** [Implemented]: Visual browser for role inheritance,
  object privilege ACL matrix, and Row-Level Security (`RLS`) policy auditing with
  missing-policy detection and reviewed `GRANT`/`REVOKE`/`POLICY` SQL generation.
  Its pure `src/audit/` engine, `Session::security_audit` extractor, `ignatius audit` CLI
  subcommand, and interactive `Ctrl+K t` (`security-audit`) TUI overlay are implemented on `main`.
- **`032-plpgsql-routine-runner-and-profiler`** [Implemented]: Routine signature discovery (`pg_proc`),
  typed parameter binding and validation, safe test harness execution inside transactional savepoint
  rollback (`BEGIN; SAVEPOINT ...; ROLLBACK;`), multi-set tabular result rendering, notice capture
  (`RAISE NOTICE`), `plpgsql_check` / static analysis profiling, scriptable CLI (`ignatius run-routine`,
  `ignatius profile-routine`), and interactive TUI overlay (`Ctrl+K (` / `routine-runner`).
- **`033-listen-notify-and-maintenance-ops`** [Implemented]: Dedicated asynchronous `LISTEN`/`NOTIFY`
  event stream monitor and guarded maintenance runner for `VACUUM (VERBOSE, ANALYZE)`, `VACUUM FULL`,
  `ANALYZE`, and `REINDEX CONCURRENTLY` with lock estimation, live progress telemetry from
  `pg_stat_progress_*`, scriptable CLI (`ignatius listen`, `ignatius notify`, `ignatius maintain`),
  and interactive TUI overlay (`Ctrl+K >` / `maintenance-ops`).

