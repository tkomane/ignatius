# Implementation Plan: Object Tree Autovacuum Thresholds, Unused Indexes, Column Grants & Column Pattern Profile SQL (`141`)

1. Pure Object SQL Builders (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Implement `build_table_autovacuum_thresholds_sql`, `build_table_unused_indexes_sql`, `build_table_column_grants_sql`, and `build_column_pattern_profile_sql` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{ObjectTableAutovacuumThresholds, ObjectTableUnusedIndexes, ObjectTableColumnGrants, ObjectColumnPatternProfile}` and `ObjectQuickSqlKind::{TableAutovacuumThresholds, TableUnusedIndexes, TableColumnGrants, ColumnPatternProfile}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `discovery/tests.rs` and `update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `object_autovacuum_thresholds_unused_indexes_column_grants_and_column_pattern_profile_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
