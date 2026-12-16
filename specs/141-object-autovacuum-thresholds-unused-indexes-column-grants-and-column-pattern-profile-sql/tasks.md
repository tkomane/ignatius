# Tasks: Object Tree Autovacuum Thresholds, Unused Indexes, Column Grants & Column Pattern Profile SQL (`141`)

**Input**: `specs/141-object-autovacuum-thresholds-unused-indexes-column-grants-and-column-pattern-profile-sql/{spec.md,plan.md}`

## Phase 1: Pure Object SQL Builders

- [x] T001 Implement `build_table_autovacuum_thresholds_sql`, `build_table_unused_indexes_sql`, `build_table_column_grants_sql`, and `build_column_pattern_profile_sql` in `src/query/object_sql.rs` (+ sidecar tests in `src/query/object_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableAutovacuumThresholds, ObjectTableUnusedIndexes, ObjectTableColumnGrants, ObjectColumnPatternProfile}` and `ObjectQuickSqlKind` variants across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_autovacuum_thresholds_unused_indexes_column_grants_and_column_pattern_profile_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
