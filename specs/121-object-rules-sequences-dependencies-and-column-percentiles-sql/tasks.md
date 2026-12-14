# Tasks: Object Tree Rules, Sequences, Dependencies & Column Percentiles SQL (`121`)

**Input**: `specs/121-object-rules-sequences-dependencies-and-column-percentiles-sql/{spec.md,plan.md}`

## Phase 1: Pure Object SQL Builders & Live PG Verification

- [x] T001 Implement `build_table_rules_sql`, `build_table_sequences_sql`, `build_table_dependencies_sql`, and `build_column_percentiles_sql` in `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`)
- [x] T002 Add `object_rules_sequences_dependencies_and_column_percentiles_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectTableRules, ObjectTableSequences, ObjectTableDependencies, ObjectColumnPercentiles}` and `ObjectQuickSqlKind` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify` (3,165 tests across 56 suites against disposable PostgreSQL 18.7 plain TCP + TLS; Unix socket skipped locally), and `cargo --locked xtask security` (7 of 8 gates passed; `cargo-deny` skipped locally), then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
