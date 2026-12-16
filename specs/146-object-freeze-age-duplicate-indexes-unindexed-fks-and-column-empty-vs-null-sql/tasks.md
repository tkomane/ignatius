# Tasks: Object Tree Freeze Age, Duplicate Indexes, Unindexed FKs & Column Empty vs NULL SQL (`146`)

## Phase 1: Object Tree SQL Builders & Sidecar Unit Tests

- [x] T001 Implement `build_table_freeze_age_sql`, `build_table_duplicate_indexes_sql`, `build_table_unindexed_fks_sql`, and `build_column_empty_vs_null_sql` in `src/query/object_sql.rs` (+ sidecar unit tests in `src/query/object_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableFreezeAge, ObjectTableDuplicateIndexes, ObjectTableUnindexedFks, ObjectColumnEmptyVsNull}` and `ObjectQuickSqlKind::{TableFreezeAge, TableDuplicateIndexes, TableUnindexedFks, ColumnEmptyVsNull}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_freeze_age_duplicate_indexes_unindexed_fks_and_column_empty_vs_null_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
