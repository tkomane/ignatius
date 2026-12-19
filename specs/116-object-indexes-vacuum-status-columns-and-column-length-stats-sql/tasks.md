# Tasks: Object Tree Indexes, Vacuum Status, Columns & Column Length Stats SQL (`116`)

**Input**: `specs/116-object-indexes-vacuum-status-columns-and-column-length-stats-sql/{spec.md,plan.md}`

## Phase 1: Pure SQL Builders & Live PG Verification

- [x] T001 Implement `build_table_indexes_sql`, `build_table_vacuum_status_sql`, `build_table_columns_sql`, and `build_column_length_stats_sql` in `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`)
- [x] T002 Add `object_indexes_vacuum_columns_and_length_stats_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectTableIndexes, ObjectTableVacuumStatus, ObjectTableColumns, ObjectColumnLengthStats}` and `ObjectQuickSqlKind::{TableIndexes, TableVacuumStatus, TableColumns, ColumnLengthStats}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
