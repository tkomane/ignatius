# Implementation Plan: Object Tree Replica Identity, Column Defaults, Bloat Estimate & Column Cardinality SQL (`136`)

1. Pure Object SQL Builders (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Implement `build_table_replica_identity_sql`, `build_table_column_defaults_sql`, `build_table_bloat_estimate_sql`, and `build_column_cardinality_sql` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{ObjectTableReplicaIdentity, ObjectTableColumnDefaults, ObjectTableBloatEstimate, ObjectColumnCardinality}` and `ObjectQuickSqlKind::{TableReplicaIdentity, TableColumnDefaults, TableBloatEstimate, ColumnCardinality}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `discovery/tests.rs` and `update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `object_replica_identity_defaults_bloat_and_column_cardinality_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
