# Implementation Plan: Object Tree Freeze Age, Duplicate Indexes, Unindexed FKs & Column Empty vs NULL SQL (`146`)

1. Implement `build_table_freeze_age_sql`, `build_table_duplicate_indexes_sql`, `build_table_unindexed_fks_sql`, and `build_column_empty_vs_null_sql` in `src/query/object_sql.rs` (+ unit tests in `src/query/object_sql/tests.rs`).
2. Wire `Action::{ObjectTableFreezeAge, ObjectTableDuplicateIndexes, ObjectTableUnindexedFks, ObjectColumnEmptyVsNull}` and `ObjectQuickSqlKind::{TableFreezeAge, TableDuplicateIndexes, TableUnindexedFks, ColumnEmptyVsNull}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, adding discovery and reducer tests.
3. Add `object_freeze_age_duplicate_indexes_unindexed_fks_and_column_empty_vs_null_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs` (`JobId(10096)`..`JobId(10099)`) and verify against disposable PostgreSQL 18.7.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and pass all verify, security, CI, and CodeQL gates.
