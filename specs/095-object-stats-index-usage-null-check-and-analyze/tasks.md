# Tasks: Object Tree Health Stats, Index Usage, NULL Check, and Analyze SQL (`095`)

**Input**: `specs/095-object-stats-index-usage-null-check-and-analyze/{spec.md,plan.md}`

## Phase 1: Pure SQL Builders & Live PG Test

- [x] T001 Add `escape_sql_string`, `build_table_stats_sql`, `build_index_usage_sql`, `build_column_null_check_sql`, and `build_analyze_template_sql` in `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`)
- [x] T002 Add `object_diagnostic_sql_builders_execute_cleanly_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectTableStats, ObjectIndexUsage, ObjectColumnNullCheck, ObjectAnalyzeTemplate}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
