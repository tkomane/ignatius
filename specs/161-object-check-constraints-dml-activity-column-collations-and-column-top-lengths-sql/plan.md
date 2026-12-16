# Implementation Plan: Object Tree Check Constraints, DML Activity, Column Collations & Column Top Lengths SQL (`161`)

1. Add `build_table_check_constraints_sql`, `build_table_dml_activity_sql`, `build_table_column_collations_sql`, and `build_column_top_lengths_sql` to `src/query/object_sql.rs` with sidecar unit tests in `src/query/object_sql/tests.rs`.
2. Wire `Action::{ObjectTableCheckConstraints, ObjectTableDmlActivity, ObjectTableColumnCollations, ObjectColumnTopLengths}` and `ObjectQuickSqlKind::{TableCheckConstraints, TableDmlActivity, TableColumnCollations, ColumnTopLengths}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
3. Add live PostgreSQL 18.7 integration test (`JobId(10143)`..=`JobId(10146)`) in `tests/postgres_integration.rs`.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and verify via `cargo --locked xtask verify`, `cargo --locked xtask security`, and hosted CI/CodeQL.
