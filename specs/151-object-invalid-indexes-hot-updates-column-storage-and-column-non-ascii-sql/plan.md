# Implementation Plan: M105 Object Tree Invalid Indexes, HOT Updates, Column Storage & Column Non-ASCII SQL (`151`)

1. Add `build_table_invalid_indexes_sql`, `build_table_hot_updates_sql`, `build_table_column_storage_sql`, and `build_column_non_ascii_sql` in `src/query/object_sql.rs` plus sidecar unit tests in `src/query/object_sql/tests.rs`.
2. Wire `Action::{ObjectTableInvalidIndexes, ObjectTableHotUpdates, ObjectTableColumnStorage, ObjectColumnNonAscii}` and `ObjectQuickSqlKind::{TableInvalidIndexes, TableHotUpdates, TableColumnStorage, ColumnNonAscii}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` with discovery and reducer tests.
3. Add `object_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs`.
4. Sync docs (`README.md`, `CHANGELOG.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes, run full verification + security gates, and open/merge the PR.
