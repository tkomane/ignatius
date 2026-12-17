# Implementation Plan: Object Tree Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL (`166`)

1. Add `build_table_exclusion_constraints_sql`, `build_table_generated_columns_sql`, `build_table_partial_indexes_sql`, and `build_column_prefix_distribution_sql` to `src/query/object_sql.rs` with sidecar unit tests in `src/query/object_sql/tests.rs`.
2. Wire `Action::{ObjectTableExclusionConstraints, ObjectTableGeneratedColumns, ObjectTablePartialIndexes, ObjectColumnPrefixDistribution}` and `ObjectQuickSqlKind::{TableExclusionConstraints, TableGeneratedColumns, TablePartialIndexes, ColumnPrefixDistribution}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
3. Add live PostgreSQL 18.7 integration test (`JobId(10159)`..=`JobId(10162)`) in `tests/postgres_integration.rs`.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and verify via `cargo --locked xtask verify`, `cargo --locked xtask security`, and hosted CI/CodeQL.
