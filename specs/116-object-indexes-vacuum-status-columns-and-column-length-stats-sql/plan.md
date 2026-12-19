# Implementation Plan: Object Tree Indexes, Vacuum Status, Columns & Column Length Stats SQL (`116`)

1. Pure SQL Builders (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Implement `build_table_indexes_sql`, `build_table_vacuum_status_sql`, `build_table_columns_sql`, and `build_column_length_stats_sql` using `validate_table`, `validate_identifier`, `qualified_table`, `quote_identifier`, `regclass_literal(schema, name, true)`, and `check_byte_cap`.
2. TEA, Keymap, Discovery & Reducer (`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`):
   - Wire `Action::{ObjectTableIndexes, ObjectTableVacuumStatus, ObjectTableColumns, ObjectColumnLengthStats}` and `ObjectQuickSqlKind::{TableIndexes, TableVacuumStatus, TableColumns, ColumnLengthStats}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `object_indexes_vacuum_columns_and_length_stats_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
