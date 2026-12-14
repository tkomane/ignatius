# Implementation Plan: Object Tree Rules, Sequences, Dependencies & Column Percentiles SQL (`121`)

1. Pure Object SQL Builders (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Implement `build_table_rules_sql`, `build_table_sequences_sql`, `build_table_dependencies_sql`, and `build_column_percentiles_sql` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{ObjectTableRules, ObjectTableSequences, ObjectTableDependencies, ObjectColumnPercentiles}` and `ObjectQuickSqlKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `object_rules_sequences_dependencies_and_column_percentiles_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
